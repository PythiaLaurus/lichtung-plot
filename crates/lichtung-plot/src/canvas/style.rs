//! Canvas appearance is matched to real content owners, independently of the grid size.

use std::{collections::HashSet, sync::Arc};

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::canvas::faceted::style as facets;
use crate::recipe::guide::ContentStyle;
use crate::{
    builder::recipe::{
        overrides::{declaration, local},
        style::PlotStyle,
    },
    composition::style::{FixedAppearance, PlacementStyle},
    coordinates::axis_recipe,
    operation::{self, OperationOptions},
    recipe::{
        codec::{array_items, field, invalid, table, Codec, Encode, TryEncode},
        guide::{Guide, GuideStyle},
        style::{is_style, prose, style_theme, ProseStyle},
        StyleSource,
    },
    text::{TextAlignment, TextLayout},
    Result, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    placement::Payload, Canvas, CanvasHeader, CanvasLegendPolicy, LegendComposition, PanelPath,
    PanelProse,
};

const TEXT_PANEL_STYLE: &[grammar::Field] = &[
    grammar::optional::<ProseStyle>("title"),
    grammar::optional::<ProseStyle>("body"),
];

const PANEL_ROLES: &[&str] = &[
    "plot", "canvas", "faceted", "text", "asset", "frozen", "axis", "ticks", "guide", "element",
    "layer",
];

const ADDRESS_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<String>>("name"),
    grammar::optional::<usize>("row"),
    grammar::optional::<usize>("column"),
];
const ROLE_FIELDS: &[grammar::Field] = &[
    grammar::custom("plot", false, |ctx| {
        crate::builder::recipe::style::schema(ctx, false)
    }),
    grammar::custom("faceted", false, |ctx| facets::schema(ctx, false)),
    grammar::custom("canvas", false, |ctx| schema(ctx, false)),
    grammar::custom("text", false, text_panel_schema),
    grammar::custom("axis", false, axis_recipe::axis_style_schema),
    grammar::custom("ticks", false, axis_recipe::ticks_style_schema),
    grammar::optional::<GuideStyle>("guide"),
    grammar::custom("element", false, declaration::element_style_schema),
    grammar::custom("layer", false, declaration::style_schema),
    grammar::custom("asset", false, crate::composition::style::fixed_schema),
    grammar::custom("frozen", false, crate::composition::style::fixed_schema),
];

const STYLE_HEADER: &[grammar::Field] = &[
    grammar::mandatory::<usize>("start"),
    grammar::optional::<usize>("span"),
    grammar::optional::<ProseStyle>("text"),
];

pub(crate) fn text_panel_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, TEXT_PANEL_STYLE)
}
fn panel_style_schema(ctx: &mut Schema) -> serde_json::Value {
    let shape = grammar::with(
        grammar::record(ctx, &[ADDRESS_FIELDS, ROLE_FIELDS].concat()),
        grammar::exclusive(PANEL_ROLES),
    );
    let names = ["name", "row", "column"];
    grammar::with(
        shape,
        grammar::one_of(
            [
                &["name"][..],
                &["name", "row", "column"],
                &["row", "column"],
            ]
            .into_iter()
            .map(|fields| grammar::exact_values(&names, fields)),
        ),
    )
}

pub(crate) fn schema(ctx: &mut Schema, root: bool) -> serde_json::Value {
    ctx.named(
        if root {
            "CanvasStyleRoot"
        } else {
            "CanvasStyleChild"
        },
        |ctx| {
            let shape = grammar::record(ctx, FIELDS);
            if root {
                grammar::with(shape, grammar::required(&["theme"]))
            } else {
                shape
            }
        },
    )
}

pub(crate) struct TextPanelStyle {
    title: Option<ProseStyle>,
    body: ProseStyle,
}
impl TextPanelStyle {
    pub(crate) fn read(item: &Item) -> Result<Self> {
        let fields = grammar::record_fields(item, TEXT_PANEL_STYLE)?;
        Ok(Self {
            title: fields
                .get("title")
                .map(|_| field(fields, "title", None))
                .transpose()?,
            body: ProseStyle::read(fields, "body")?,
        })
    }

    pub(crate) fn capture(panel: &PanelProse) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(title) = &panel.title {
            // An unstyled title still requests a real role and resets its local appearance.
            let style = ProseStyle::capture(title).map_err(|e| e.with_prefix("title"))?;
            fields.insert("title", style.try_encode(None)?);
        }
        ProseStyle::insert(&mut fields, "body", &panel.body)?;
        Ok(fields.into())
    }

    pub(crate) fn apply(self, target: &mut PanelProse) -> Result<()> {
        if let Some(style) = self.title {
            let title = target
                .title
                .as_mut()
                .ok_or_else(|| invalid("missing text panel title"))?;
            style.apply(title, "title")?;
        }
        self.body.apply(&mut target.body, "body")
    }
}

enum PanelAppearance {
    Axis(Box<axis_recipe::Style>),
    Plot(Box<PlotStyle>),
    Canvas(Box<CanvasStyle>),
    Faceted(Box<facets::FacetedStyle>),
    Text(TextPanelStyle),
    Guide(GuideStyle),
    Element(Box<local::Style>),
    Declaration(Box<declaration::Style>),
    Fixed(FixedAppearance),
}

enum FloatingStyle {
    Panel(PanelAppearance),
    Placement(PlacementStyle),
}
struct PanelStyle {
    address: PanelPath,
    content: PanelAppearance,
}

impl PanelStyle {
    fn read(item: &Item, path: &str) -> Result<Self> {
        let fields = grammar::record_fields(item, &[ADDRESS_FIELDS, ROLE_FIELDS].concat())?;
        let name: Option<String> = field(fields, "name", Some(None))?;
        let address = if let Some(name) = name {
            if name.is_empty() || fields.contains_key("row") != fields.contains_key("column") {
                return Err(invalid(
                    "a named style owner may include its complete original anchor",
                ));
            }
            if fields.contains_key("row") {
                field::<usize>(fields, "row", None)?;
                field::<usize>(fields, "column", None)?;
            }
            PanelPath::from(name.as_str())
        } else {
            PanelPath::from((
                field::<usize>(fields, "row", None)?,
                field::<usize>(fields, "column", None)?,
            ))
        };
        let content = PanelAppearance::read(fields, path)?;
        Ok(Self { address, content })
    }
}
impl PanelAppearance {
    fn read(fields: &dyn TableLike, path: &str) -> Result<Self> {
        let mut content = PANEL_ROLES
            .iter()
            .copied()
            .filter_map(|name| fields.get(name).map(|item| (name, item)));
        let (kind, item) = content
            .next()
            .ok_or_else(|| invalid("panel style is missing its content role"))?;
        if content.next().is_some() {
            return Err(invalid("panel style content roles are mutually exclusive"));
        }
        let content = match kind {
            "plot" => PanelAppearance::Plot(Box::new(PlotStyle::read(
                item,
                &format!("{path}.plot"),
                false,
            )?)),
            "faceted" => PanelAppearance::Faceted(Box::new(facets::FacetedStyle::read(
                item,
                &format!("{path}.faceted"),
                false,
            )?)),
            "canvas" => PanelAppearance::Canvas(Box::new(CanvasStyle::read(
                item,
                &format!("{path}.canvas"),
                false,
            )?)),
            "layer" | "element" if kind == "layer" || item.get("layer").is_some() => {
                PanelAppearance::Declaration(Box::new(declaration::Style::read(
                    item,
                    kind == "element",
                )?))
            }
            "element" => PanelAppearance::Element(Box::new(
                local::Style::read(item).map_err(|e| e.with_prefix(&format!("{path}.element")))?,
            )),
            "text" => PanelAppearance::Text(
                TextPanelStyle::read(item).map_err(|e| e.with_prefix(&format!("{path}.text")))?,
            ),
            "axis" | "ticks" => {
                PanelAppearance::Axis(Box::new(axis_recipe::Style::read(kind, item)?))
            }
            "guide" => PanelAppearance::Guide(
                GuideStyle::decode(item, None)
                    .map_err(|e| e.with_prefix(&format!("{path}.guide")))?,
            ),
            "asset" | "frozen" => {
                PanelAppearance::Fixed(FixedAppearance::read(item, kind == "frozen")?)
            }
            _ => unreachable!("current grid style roles"),
        };
        Ok(content)
    }
}

impl PanelStyle {
    fn apply(self, placements: &mut super::placement::Placements, index: usize) -> Result<()> {
        let target = placements
            .payload_mut(index)
            .ok_or_else(|| invalid("missing Canvas style target"))?;
        match (self.content, target) {
            (PanelAppearance::Plot(style), Payload::Plot(plot) | Payload::Table(plot))
                if plot.panel_root.is_none() =>
            {
                style
                    .apply(plot)
                    .map_err(|e| e.with_prefix(&format!("{:?}.plot", self.address)))?;
            }
            (PanelAppearance::Faceted(style), Payload::Canvas(child))
                if child.placements.facets.is_some() =>
            {
                style
                    .apply(Arc::make_mut(child))
                    .map_err(|e| e.with_prefix(&format!("{:?}.faceted", self.address)))?;
            }
            (PanelAppearance::Canvas(style), Payload::Canvas(child))
                if child.placements.facets.is_none() =>
            {
                style
                    .apply(Arc::make_mut(child))
                    .map_err(|e| e.with_prefix(&format!("{:?}.canvas", self.address)))?;
            }
            (PanelAppearance::Declaration(style), Payload::Plot(plot)) => style.apply(plot)?,
            (PanelAppearance::Element(style), Payload::Element(source)) => {
                style
                    .apply(Arc::make_mut(source).root_mut())
                    .map_err(|e| e.with_prefix(&format!("{:?}.element", self.address)))?;
            }
            (PanelAppearance::Text(style), Payload::Text(text)) => {
                style
                    .apply(text)
                    .map_err(|e| e.with_prefix(&format!("{:?}.text", self.address)))?;
            }
            (PanelAppearance::Axis(style), Payload::Axis(axis)) => style.apply(axis)?,
            (PanelAppearance::Guide(style), Payload::Legend(legend)) => style
                .apply_legend(legend)
                .map_err(|e| e.with_prefix(&format!("{:?}.guide", self.address)))?,
            (PanelAppearance::Guide(style), Payload::Symbol(symbol)) => style
                .apply_symbol(Arc::make_mut(symbol))
                .map_err(|e| e.with_prefix(&format!("{:?}.guide", self.address)))?,
            (PanelAppearance::Fixed(style), Payload::Fixed(fixed)) => return style.apply(fixed),
            _ => {
                return Err(invalid(format!(
                    "incompatible Canvas style owner {:?}",
                    self.address
                )))
            }
        }
        placements.set_content_origin(index, None);
        Ok(())
    }
}

struct HeaderStyle {
    start: usize,
    span: usize,
    text: ProseStyle,
}

fn capture_headers(headers: &[CanvasHeader], name: &str) -> Result<Value> {
    let values: toml_edit::Array = headers
        .iter()
        .map(|header| {
            let mut fields = InlineTable::new();
            fields.insert("start", header.start.encode());
            fields.insert("span", header.span.encode());
            ProseStyle::insert(&mut fields, "text", &header.text).map_err(|e| {
                e.with_prefix(&format!(
                    "{name}[start={},span={}]",
                    header.start, header.span
                ))
            })?;
            Ok(Value::from(fields))
        })
        .collect::<Result<_>>()?;
    Ok(values.into())
}

fn read_headers(fields: &dyn TableLike, name: &str) -> Result<Vec<HeaderStyle>> {
    let Some(item) = fields.get(name) else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    array_items(item)?
        .map(|item| {
            let fields = grammar::record_fields(item, STYLE_HEADER)?;
            let start: usize = field(fields, "start", None)?;
            let span: usize = field(fields, "span", Some(1))?;
            if span == 0
                || (name == "row_titles" && span != 1)
                || start.checked_add(span).is_none()
                || !seen.insert((start, span))
            {
                return Err(invalid(format!(
                    "{name}: invalid or duplicate header style role"
                )));
            }
            Ok(HeaderStyle {
                start,
                span,
                text: ProseStyle::read(fields, "text")
                    .map_err(|e| e.with_prefix(&format!("{name}[start={start},span={span}]")))?,
            })
        })
        .collect()
}

fn apply_headers(styles: Vec<HeaderStyle>, targets: &mut [CanvasHeader], name: &str) -> Result<()> {
    for style in styles {
        let target = targets
            .iter_mut()
            .find(|target| target.start == style.start && target.span == style.span)
            .ok_or_else(|| {
                invalid(format!(
                    "{name}: missing target header at {} spanning {}",
                    style.start, style.span
                ))
            })?;
        style.text.apply(
            &mut target.text,
            &format!("{name}[start={},span={}].text", style.start, style.span),
        )?;
    }
    Ok(())
}

type CanvasStyleEdit = Box<dyn FnOnce(&mut Canvas) -> Result<()>>;

pub(crate) struct CanvasStyle {
    theme: Option<Arc<Theme>>,
    configure: CanvasStyleEdit,
    panels: Vec<PanelStyle>,
    placements: Vec<FloatingStyle>,
}

fn read_config(fields: &dyn TableLike) -> Result<CanvasStyleEdit> {
    let title = ProseStyle::read(fields, "title")?;
    let subtitle = ProseStyle::read(fields, "subtitle")?;
    let caption = ProseStyle::read(fields, "caption")?;
    let x_label = ProseStyle::read(fields, "x_label")?;
    let y_label = ProseStyle::read(fields, "y_label")?;
    let content = ContentStyle::read(fields)?;
    let legend = field(fields, "legend_policy", Some(CanvasLegendPolicy::PerPlot))?;
    let composition = field(
        fields,
        "legend_composition",
        Some(LegendComposition::Combined),
    )?;
    let panel_title = field::<Option<TextAlignment>>(fields, "panel_title_alignment", Some(None))?;
    let panel_subtitle =
        field::<Option<TextAlignment>>(fields, "panel_subtitle_alignment", Some(None))?;
    let guides = read_guides(fields)?;
    for (layout, name) in guides.iter().zip(GUIDE_ROLES) {
        prose::check_layout(layout.as_ref(), name)
            .map_err(|e| e.with_prefix("guide_text_layouts"))?;
    }
    let rows = read_headers(fields, "row_headers")?;
    let columns = read_headers(fields, "column_headers")?;
    let titles = read_headers(fields, "row_titles")?;
    Ok(Box::new(move |canvas| {
        title.apply(&mut canvas.title, "title")?;
        subtitle.apply(&mut canvas.subtitle, "subtitle")?;
        caption.apply(&mut canvas.caption, "caption")?;
        x_label.apply(&mut canvas.x_label, "x_label")?;
        y_label.apply(&mut canvas.y_label, "y_label")?;
        canvas.legend_policy = legend;
        if let Some(style) = content {
            style.apply(&mut canvas.legend_content)?;
        }
        canvas.legend_composition = composition;
        canvas.panel_title_alignment = panel_title;
        canvas.panel_subtitle_alignment = panel_subtitle;
        for (target, mut layout) in canvas.guide_text_layouts.iter_mut().zip(guides) {
            prose::preserve_direction(&mut layout, target.as_ref(), None);
            *target = layout;
        }
        apply_headers(rows, &mut canvas.row_headers, "row_headers")?;
        apply_headers(columns, &mut canvas.column_headers, "column_headers")?;
        apply_headers(titles, &mut canvas.row_titles, "row_titles")
    }))
}

const GUIDE_ROLES: [&str; 3] = ["title", "entry", "number"];

fn read_guides(fields: &dyn TableLike) -> Result<[Option<TextLayout>; 3]> {
    let mut guides = [None, None, None];
    if let Some(item) = fields.get("guide_text_layouts") {
        let fields = table(item, &GUIDE_ROLES)?;
        for (slot, name) in guides.iter_mut().zip(GUIDE_ROLES) {
            *slot = field(fields, name, Some(None))?;
        }
    }
    Ok(guides)
}

fn capture_guides(fields: &mut InlineTable, layouts: &[Option<TextLayout>; 3]) -> Result<()> {
    let mut guides = InlineTable::new();
    for (name, layout) in GUIDE_ROLES.into_iter().zip(layouts) {
        if let Some(layout) = layout {
            guides.insert(
                name,
                prose::visual_layout(layout).encode_field(None, "guide_text_layouts")?,
            );
        }
    }
    if !guides.is_empty() {
        fields.insert("guide_text_layouts", guides.into());
    }
    Ok(())
}

const FIELDS: &[grammar::Field] = &[
    grammar::custom("scope", true, |_| grammar::literal("style")),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<ProseStyle>("title"),
    grammar::optional::<ProseStyle>("subtitle"),
    grammar::optional::<ProseStyle>("caption"),
    grammar::optional::<ProseStyle>("x_label"),
    grammar::optional::<ProseStyle>("y_label"),
    grammar::optional::<CanvasLegendPolicy>("legend_policy"),
    grammar::optional::<ContentStyle>("legend_content"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::optional::<Option<TextAlignment>>("panel_title_alignment"),
    grammar::optional::<Option<TextAlignment>>("panel_subtitle_alignment"),
    grammar::custom("guide_text_layouts", false, |ctx| {
        ctx.named("VisualGuideTextLayouts", |ctx| {
            grammar::object(
                GUIDE_ROLES.map(|name| (name, prose::optional_layout_schema(ctx))),
                &[],
            )
        })
    }),
    grammar::custom("row_headers", false, |ctx| {
        grammar::array(grammar::record(ctx, STYLE_HEADER))
    }),
    grammar::custom("column_headers", false, |ctx| {
        grammar::array(grammar::record(ctx, STYLE_HEADER))
    }),
    grammar::custom("row_titles", false, |ctx| {
        grammar::array(grammar::record(ctx, STYLE_HEADER))
    }),
    grammar::custom("panels", false, |ctx| {
        grammar::array(panel_style_schema(ctx))
    }),
    grammar::custom("placements", false, |ctx| {
        let panel = grammar::with(
            grammar::record(ctx, ROLE_FIELDS),
            grammar::exclusive(PANEL_ROLES),
        );
        grammar::array(grammar::one_of([
            crate::composition::style::schema(ctx),
            grammar::object([("panel", panel)], &["panel"]),
        ]))
    }),
];

impl CanvasStyle {
    pub(crate) fn read(item: &Item, path: &str, root: bool) -> Result<Self> {
        super::recipe::check_descent()?;
        let fields = grammar::record_fields(item, FIELDS)?;
        if !is_style(item) {
            return Err(invalid(format!("{path}: expected Canvas style scope")));
        }
        let theme = style_theme(fields, path, root)?;
        let configure = read_config(fields)?;
        let mut panels = Vec::new();
        let mut seen = HashSet::new();
        let mut anchors = HashSet::new();
        if let Some(item) = fields.get("panels") {
            for (index, item) in array_items(item)?.enumerate() {
                operation::check()?;
                let panel = PanelStyle::read(item, &format!("{path}.panels[{index}]"))?;
                if !seen.insert(panel.address.clone()) {
                    return Err(invalid("duplicate Canvas style panel address"));
                }
                if let Some(fields) = item
                    .as_table_like()
                    .filter(|fields| fields.contains_key("row"))
                {
                    let anchor = (
                        field::<usize>(fields, "row", None)?,
                        field::<usize>(fields, "column", None)?,
                    );
                    if !anchors.insert(anchor) {
                        return Err(invalid("duplicate original Canvas style anchor"));
                    }
                }
                panels.push(panel);
            }
        }
        let mut placements = Vec::new();
        if let Some(item) = fields.get("placements") {
            for (index, item) in array_items(item)?.enumerate() {
                operation::check()?;
                let path = format!("{path}.placements[{index}]");
                placements.push(if let Some(panel) = item.get("panel") {
                    table(item, &["panel"])?;
                    let fields = grammar::record_fields(panel, ROLE_FIELDS)?;
                    FloatingStyle::Panel(PanelAppearance::read(fields, &path)?)
                } else {
                    FloatingStyle::Placement(PlacementStyle::read(item, &path)?)
                });
            }
        }
        Ok(Self {
            theme,
            configure,
            panels,
            placements,
        })
    }

    pub(crate) fn apply(self, canvas: &mut Canvas) -> Result<()> {
        super::recipe::check_descent()?;
        let Self {
            theme,
            configure,
            panels,
            placements,
        } = self;
        canvas.theme = theme;
        configure(canvas)?;
        Self::apply_content(panels, placements, canvas)
    }

    fn apply_content(
        panels: Vec<PanelStyle>,
        floating: Vec<FloatingStyle>,
        canvas: &mut Canvas,
    ) -> Result<()> {
        if canvas.placements.free_count() != floating.len() {
            return Err(invalid(
                "Canvas style requires the corresponding ordered floating placements",
            ));
        }
        let placements = Arc::make_mut(&mut canvas.placements);
        if placements
            .slots()
            .filter(super::placement::PanelSlot::is_filled)
            .count()
            != panels.len()
        {
            return Err(invalid(
                "complete Canvas style requires matching populated panel roles",
            ));
        }
        let mut seen = HashSet::new();
        for panel in panels {
            operation::check()?;
            let [step] = panel.address.steps() else {
                return Err(invalid("Canvas styles require a direct panel address"));
            };
            let index = placements.resolve_step(step)?;
            if index >= placements.grid_len() || !seen.insert(index) {
                return Err(invalid(
                    "multiple style declarations address the same target panel",
                ));
            }
            panel.apply(placements, index)?;
        }
        for (order, style) in floating.into_iter().enumerate() {
            operation::check()?;
            let index = placements.grid_len() + order;
            match style {
                FloatingStyle::Panel(content) if placements.free_owners()[order].is_layout() => {
                    PanelStyle {
                        address: placements.owner_path(index),
                        content,
                    }
                    .apply(placements, index)
                }
                FloatingStyle::Placement(style) => {
                    let target = placements.free_owners_mut()[order]
                        .placement_mut()
                        .ok_or_else(|| {
                            invalid(format!("placements[{order}]: expected a Placement"))
                        })?;
                    style.apply(target)
                }
                FloatingStyle::Panel(_) => Err(invalid("expected a LayoutRect panel")),
            }
            .map_err(|error| error.with_prefix(&format!("placements[{order}]")))?;
        }
        Ok(())
    }
}

impl Canvas {
    fn capture_panel_style(payload: &Payload, fields: &mut InlineTable, path: &str) -> Result<()> {
        let (kind, appearance) = match payload {
            Payload::Plot(plot) if plot.panel_root.is_some() => {
                return declaration::Style::capture(plot, fields).map_err(|e| e.with_prefix(path));
            }
            Payload::Plot(plot) | Payload::Table(plot) => (
                "plot",
                plot.capture_style(false)
                    .map_err(|e| e.with_prefix(&format!("{path}.plot")))?,
            ),
            Payload::Text(text) => (
                "text",
                TextPanelStyle::capture(text)
                    .map_err(|e| e.with_prefix(&format!("{path}.text")))?,
            ),
            Payload::Legend(legend) => (
                "guide",
                Guide::Legend(legend)
                    .style()
                    .map_err(|e| e.with_prefix(&format!("{path}.guide")))?,
            ),
            Payload::Symbol(symbol) => (
                "guide",
                Guide::Symbol(symbol)
                    .style()
                    .map_err(|e| e.with_prefix(&format!("{path}.guide")))?,
            ),
            Payload::Element(source) => (
                "element",
                local::Style::capture(source.root())
                    .map_err(|e| e.with_prefix(&format!("{path}.element")))?,
            ),
            Payload::Fixed(fixed) => (
                if fixed.is_frozen() { "frozen" } else { "asset" },
                FixedAppearance::capture(fixed),
            ),
            Payload::Axis(axis) => axis_recipe::Style::capture(axis)?,
            Payload::Canvas(child) if child.placements.facets.is_some() => (
                "faceted",
                facets::capture(child, false)
                    .map_err(|e| e.with_prefix(&format!("{path}.faceted")))?,
            ),
            Payload::Canvas(child) => (
                "canvas",
                child
                    .capture_style(false)
                    .map_err(|e| e.with_prefix(&format!("{path}.canvas")))?,
            ),
            Payload::Vacant | Payload::Reserved(_) => unreachable!("populated content"),
        };
        fields.insert(kind, appearance);

        Ok(())
    }

    pub(crate) fn capture_style(&self, root: bool) -> Result<Value> {
        super::recipe::check_descent()?;
        if self.placements.facets.is_some() {
            return Err(invalid("a Faceted series requires its own style role"));
        }
        let mut fields = InlineTable::new();
        fields.insert("scope", "style".into());
        let fallback = Theme::publication();
        let theme = if root {
            Some(
                self.get_theme()
                    .or(self.get_default_theme())
                    .unwrap_or(&fallback),
            )
        } else {
            self.get_theme()
        };
        if let Some(theme) = theme {
            fields.insert("theme", theme.encode_field(None, "canvas style theme")?);
        }
        self.capture_style_config(&mut fields)?;
        let mut panels = toml_edit::Array::new();
        for (ordinal, slot) in self
            .placements
            .slots()
            .filter(super::placement::PanelSlot::is_filled)
            .enumerate()
        {
            operation::check()?;
            let mut fields = InlineTable::new();
            fields.insert("row", slot.row().encode());
            fields.insert("column", slot.column().encode());
            if let Some(name) = slot.name() {
                fields.insert("name", name.into());
            }
            let index = slot.row() * self.columns + slot.column();
            Self::capture_panel_style(
                self.placements
                    .payload(index)
                    .expect("actual populated owner"),
                &mut fields,
                &format!("panels[{ordinal}]"),
            )?;
            panels.push(Value::from(fields));
        }
        fields.insert("panels", panels.into());
        if self.placements.has_free_items() {
            let mut items = toml_edit::Array::new();
            for (order, owner) in self.placements.free_owners().iter().enumerate() {
                operation::check()?;
                let path = format!("placements[{order}]");
                items.push(match &owner.item {
                    super::placement::FreeItem::Placement(placement) => {
                        PlacementStyle::capture(placement).map_err(|e| e.with_prefix(&path))?
                    }
                    super::placement::FreeItem::Layout(layout) => {
                        let mut panel = InlineTable::new();
                        Self::capture_panel_style(&layout.payload, &mut panel, &path)?;
                        floating_panel_style(panel)
                    }
                });
            }
            fields.insert("placements", items.into());
        }
        Ok(fields.into())
    }

    fn capture_style_config(&self, fields: &mut InlineTable) -> Result<()> {
        for (name, text) in [
            ("title", &self.title),
            ("subtitle", &self.subtitle),
            ("caption", &self.caption),
            ("x_label", &self.x_label),
            ("y_label", &self.y_label),
        ] {
            ProseStyle::insert(fields, name, text)?;
        }
        self.legend_content.capture_content_style(fields)?;
        fields.insert("legend_policy", self.legend_policy.encode());
        fields.insert("legend_composition", self.legend_composition.encode());
        if let Some(alignment) = self.panel_title_alignment {
            fields.insert("panel_title_alignment", alignment.encode());
        }
        if let Some(alignment) = self.panel_subtitle_alignment {
            fields.insert("panel_subtitle_alignment", alignment.encode());
        }
        capture_guides(fields, &self.guide_text_layouts)?;
        for (name, headers) in [
            ("row_headers", &self.row_headers),
            ("column_headers", &self.column_headers),
            ("row_titles", &self.row_titles),
        ] {
            if !headers.is_empty() {
                fields.insert(name, capture_headers(headers, name)?);
            }
        }
        Ok(())
    }

    /// Apply compatible visual requests to this Canvas and its actual child owners.
    pub fn apply_style<'a>(self, source: impl Into<StyleSource<'a>>) -> Result<Self> {
        self.apply_style_with_operation(source, &OperationOptions::default())
    }

    /// Apply a complete Canvas style under the caller's cancellation options.
    pub fn apply_style_with_operation<'a>(
        mut self,
        source: impl Into<StyleSource<'a>>,
        options: &OperationOptions,
    ) -> Result<Self> {
        operation::run(options, || {
            source.into().with_recipe(|recipe| {
                recipe
                    .read_style("canvas", CanvasStyle::read)?
                    .apply(&mut self)
            })?;
            self.check_recipe_science()?;
            operation::checkpoint()?;
            Ok(self)
        })
    }
}

pub(crate) fn project(item: &Item, parent: Option<&Theme>, root: bool) -> Result<Value> {
    use crate::recipe::style::{
        copy_fields, effective_theme, project_existing_style, project_text,
    };
    super::recipe::check_descent()?;
    if is_style(item) {
        return Ok(project_existing_style(item, parent, root)?.into());
    }
    let source = item
        .as_table_like()
        .ok_or_else(|| invalid("expected a Canvas declaration"))?;
    if source.get("scope").and_then(Item::as_str) == Some("layout") {
        return Err(invalid("a layout recipe retains no previous content style"));
    }
    let mut style = InlineTable::new();
    style.insert("scope", "style".into());
    if root {
        style.insert(
            "theme",
            effective_theme(source, parent)?.encode_field(None, "canvas theme")?,
        );
    } else if let Some(theme) = field::<Option<Theme>>(source, "theme", Some(None))? {
        style.insert("theme", theme.encode_field(None, "canvas theme")?);
    }
    project_text(
        source,
        &mut style,
        &["title", "subtitle", "caption", "x_label", "y_label"],
    )?;
    copy_fields(
        source,
        &mut style,
        &[
            "legend_policy",
            "legend_composition",
            "panel_title_alignment",
            "panel_subtitle_alignment",
        ],
    )?;
    ContentStyle::project(source, &mut style)?;
    capture_guides(&mut style, &read_guides(source)?)?;
    for name in ["row_headers", "column_headers", "row_titles"] {
        if let Some(item) = source.get(name) {
            let headers = Vec::<CanvasHeader>::decode(item, None)?;
            style.insert(name, capture_headers(&headers, name)?);
        }
    }
    project_contents(source, &mut style)?;
    Ok(style.into())
}

fn floating_panel_style(panel: InlineTable) -> Value {
    let mut wrapper = InlineTable::new();
    wrapper.insert("panel", panel.into());
    wrapper.into()
}

fn project_contents(source: &dyn TableLike, style: &mut InlineTable) -> Result<()> {
    use crate::recipe::style::copy_fields;
    let mut panels = toml_edit::Array::new();
    let mut placements = toml_edit::Array::new();
    if let Some(items) = source.get("panels") {
        for (index, item) in array_items(items)?.enumerate() {
            operation::check()?;
            let source = item
                .as_table_like()
                .ok_or_else(|| invalid("expected a panel declaration"))?;
            if ["slot", "box", "at"]
                .iter()
                .any(|name| source.contains_key(name))
            {
                placements.push(
                    crate::composition::style::project_placement(item)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}]")))?,
                );
                continue;
            }
            if source.contains_key("reserve")
                || source.get("vacant").and_then(Item::as_bool) == Some(true)
            {
                continue;
            }
            let mut style = InlineTable::new();
            let rect = source.contains_key("rect");
            if !rect {
                copy_fields(source, &mut style, &["name", "row", "column"])?;
            }
            if let Some(plot) = source.get("plot") {
                style.insert(
                    "plot",
                    crate::builder::recipe::style::project(plot, None, false)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].plot")))?,
                );
            } else if let Some(child) = source.get("faceted") {
                style.insert(
                    "faceted",
                    facets::project(child, None, false)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].faceted")))?,
                );
            } else if let Some(canvas) = source.get("canvas") {
                style.insert(
                    "canvas",
                    project(canvas, None, false)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].canvas")))?,
                );
            } else if declaration::Style::project(source, &mut style)? {
                // Scientific root already projected.
            } else if let Some(element) = source.get("element") {
                style.insert(
                    "element",
                    local::Style::project(element)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].element")))?,
                );
            } else if let Some(text) = source.get("text") {
                style.insert(
                    "text",
                    TextPanelStyle::capture(&PanelProse::decode(text, None)?)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].text")))?,
                );
            } else if let Some((kind, appearance)) = axis_recipe::Style::project(source)? {
                style.insert(kind, appearance);
            } else if let Some(guide) = source.get("guide") {
                style.insert(
                    "guide",
                    GuideStyle::project(guide)
                        .map_err(|e| e.with_prefix(&format!("panels[{index}].guide")))?,
                );
            } else if let Some(kind) = ["asset", "frozen", "drawn"]
                .into_iter()
                .find(|name| source.contains_key(name))
            {
                let mut fixed = InlineTable::new();
                copy_fields(source, &mut fixed, &["fit", "position", "image_rendering"])?;
                let style_key = if kind == "drawn" { "frozen" } else { kind };
                style.insert(style_key, fixed.into());
            } else {
                return Err(invalid(format!("canvas.panels[{index}]: bound native content requires its actual configuration to extract style")));
            }
            if rect {
                placements.push(floating_panel_style(style));
            } else {
                panels.push(Value::from(style));
            }
        }
    }
    style.insert("panels", panels.into());
    if !placements.is_empty() {
        style.insert("placements", placements.into());
    }
    Ok(())
}
