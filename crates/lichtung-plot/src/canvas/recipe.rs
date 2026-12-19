//! Native Canvas declarations, independent of a measured or frozen layout.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    builder::recipe::overrides::{connector, local},
    composition::{
        recipe::{
            capture_fixed_panel, read_content, FixedOptions, SupplyContent, CONTENT_FIELDS,
            FIXED_FIELDS,
        },
        DeclaredContent,
    },
    layout::{
        CollectAxes, LayoutRect, PanelStep, PanelTagKind, PanelTagSequence, ReadingDirection,
        TagNesting,
    },
    recipe::{
        capture::Capture,
        codec::{
            array, array_items, choice, field, invalid, table, Codec, Encode, TryEncode, Writer,
        },
        declaration::{BindingRequirement, Inputs},
        resolve::Resolver,
        tracks, CanvasRecipeScope,
    },
    scales::RangeShare,
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    placement, AlignmentBox, AlignmentEdges, AlignmentOptions, Arc, AxisRef, Canvas,
    CanvasCategoryLabels, CanvasHeader, CanvasLegendPolicy, LegendComposition, PanelPath,
    PanelProse, ReservedSlot, TextPanel, Theme, ZoomRegion,
};

// Nested declarations share the caller's operation and synchronously
// enter the same plot codecs as a standalone owner.
pub(super) fn check_descent() -> Result<()> {
    crate::operation::check()?;
    crate::orchestrator::RenderStack::CanvasPlots.check()
}

choice!(CanvasCategoryLabels {EveryPlot=>"every_plot",FirstColumnPerRow=>"first_column_per_row"});
choice!(AlignmentBox {PlotArea=>"plot_area", Allocated=>"allocated"});
choice!(AlignmentEdges {Both=>"both", Start=>"start", End=>"end", Center=>"center", Baseline=>"baseline"});
choice!(CollectAxes {None=>"none", X=>"x", Y=>"y", Both=>"both"});
choice!(CanvasLegendPolicy {PerPlot=>"per_plot",Shared=>"shared",Hidden=>"hidden"});

choice!(PanelTagKind {LowerAlpha=>"lower_alpha", UpperAlpha=>"upper_alpha", Decimal=>"decimal", LowerRoman=>"lower_roman", UpperRoman=>"upper_roman"});
choice!(ReadingDirection {LeftToRight=>"left_to_right", RightToLeft=>"right_to_left"});
choice!(TagNesting {Flatten=>"flatten", Restart=>"restart"});

const TAG_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<PanelTagKind>("kind"),
    grammar::custom("start", false, |ctx| {
        grammar::with(ctx.reference::<usize>(), serde_json::json!({"minimum":1}))
    }),
    grammar::optional::<String>("prefix"),
    grammar::optional::<String>("suffix"),
    grammar::optional::<ReadingDirection>("direction"),
    grammar::optional::<TagNesting>("nested"),
];

impl Encode for PanelTagSequence {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        t.insert("kind", self.kind().encode());
        t.insert("start", self.get_start().encode());
        t.insert("prefix", self.get_prefix().into());
        t.insert("suffix", self.get_suffix().into());
        t.insert("direction", self.get_direction().encode());
        t.insert("nested", self.get_nested().encode());
        t.into()
    }
}

impl Codec for PanelTagSequence {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, TAG_FIELDS),
            serde_json::json!({
                "if":{"properties":{"kind":{"enum":["lower_roman","upper_roman"]}}},
                "then":{"properties":{"start":{"type":"integer","maximum":3999}}}
            }),
        )
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = grammar::record_fields(item, TAG_FIELDS)?;
        Self::new(field(t, "kind", None)?)
            .prefix(field(t, "prefix", Some(String::new()))?)
            .suffix(field(t, "suffix", Some(String::new()))?)
            .direction(field(t, "direction", Some(ReadingDirection::default()))?)
            .nested(field(t, "nested", Some(TagNesting::default()))?)
            .start(field(t, "start", Some(1))?)
    }
}

const TEXT_PANEL_FIELDS: &[grammar::Field] = &[
    grammar::custom("title", false, crate::Text::recipe_content_schema),
    grammar::custom("body", true, crate::Text::recipe_content_schema),
];

impl TryEncode for PanelProse {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(title) = &self.title {
            fields.insert("title", title.encode_field(writer.as_deref_mut(), "title")?);
        }
        fields.insert("body", self.body.encode_field(writer, "body")?);
        Ok(fields.into())
    }
}

impl Codec for PanelProse {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, TEXT_PANEL_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, TEXT_PANEL_FIELDS)?;
        let body = field::<crate::Text>(fields, "body", None)?;
        if fields.contains_key("title") {
            TextPanel::new(field::<crate::Text>(fields, "title", None)?, body).map(Into::into)
        } else {
            Self::body_only(body)
        }
    }
}

const HEADER_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<usize>("start"),
    grammar::optional::<usize>("span"),
    grammar::custom("text", true, crate::Text::recipe_content_schema),
];

impl TryEncode for CanvasHeader {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("start", self.start.encode());
        fields.insert("span", self.span.encode());
        fields.insert("text", self.text.encode_field(writer, "text")?);
        Ok(fields.into())
    }
}

impl Codec for CanvasHeader {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, HEADER_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, HEADER_FIELDS)?;
        Ok(Self {
            start: field(fields, "start", None)?,
            span: field(fields, "span", Some(1))?,
            text: field(fields, "text", None)?,
        })
    }
}

struct PanelBuild {
    footprint: placement::Footprint,
    source: SupplyContent,
    fixed: FixedOptions,
    path: String,
}

pub(crate) struct Blueprint {
    formulas: crate::recipe::boxes::Formulas,
    canvas: Canvas,
    connectors: Vec<connector::Connector>,
    panels: Panels,
    scale_groups: Vec<crate::scales::ScaleGroup>,
    tree_ranges: Vec<TreeRange>,
    zoom_regions: Vec<ZoomRegion>,
}

struct Floating {
    name: Option<String>,
    id: usize,
    source: FloatingSource,
    path: String,
}

enum FloatingSource {
    Rect(LayoutRect, Box<SupplyContent>, FixedOptions),
    Placement(crate::composition::recipe::SupplyPlacement),
}

const FREE_ADDRESS: &[grammar::Field] = &[
    grammar::optional::<String>("name"),
    grammar::optional::<u32>("free_panel"),
];

impl Floating {
    fn read(
        item: &Item,
        path: &str,
        ordinal: usize,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let source = if item.get("rect").is_some() {
            let mut allowed = grammar::names(FREE_ADDRESS);
            allowed.push("rect");
            allowed.extend(CONTENT_FIELDS);
            allowed.extend(FIXED_FIELDS);
            let fields = table(item, &allowed)?;
            let fixed = panel_options(fields, path)?;
            FloatingSource::Rect(
                field(fields, "rect", None)?,
                Box::new(read_content(fields, path, fallback, inputs)?),
                fixed,
            )
        } else {
            FloatingSource::Placement(crate::composition::recipe::read_ordinary(
                item,
                path,
                fallback,
                inputs,
                FREE_ADDRESS,
            )?)
        };
        let fields = item.as_table_like().expect("validated free panel");
        let name = fields
            .get("name")
            .map(|v| String::decode(v, None))
            .transpose()?;
        let id = fields
            .get("free_panel")
            .map(|v| u32::decode(v, None))
            .transpose()?
            .map_or(ordinal, |id| id as usize);
        Ok(Self {
            name,
            id,
            source,
            path: path.to_owned(),
        })
    }
}

struct TreeRange {
    axis: AxisRef,
    share: RangeShare,
    paths: Vec<PanelPath>,
}

// Retain binding order while resolving anchors independently of that order.
#[derive(Default)]
struct Panels {
    floating: Vec<Floating>,
    free_index: std::collections::HashMap<PanelStep, usize>,
    ordered: Vec<PanelBuild>,
    by_anchor: std::collections::HashMap<usize, usize>,
}

impl Panels {
    fn push(&mut self, columns: usize, panel: PanelBuild) -> Result<()> {
        let index = panel.footprint.row * columns + panel.footprint.column;
        super::reserve_canvas_range_map(&mut self.by_anchor, 1, "Canvas recipe panel index")?;
        crate::layout::fit::reserve_growth(&mut self.ordered, 1, "Canvas recipe panels")?;
        self.by_anchor.insert(index, self.ordered.len());
        self.ordered.push(panel);
        Ok(())
    }

    fn source<'a>(
        &'a self,
        canvas: &Canvas,
        step: &PanelStep,
    ) -> Result<Option<&'a SupplyContent>> {
        if let Some(&order) = self.free_index.get(step) {
            return match &self.floating[order].source {
                FloatingSource::Rect(_, source, _) => Ok(Some(source)),
                FloatingSource::Placement(_) => {
                    Err(invalid(format!("expected a native panel at {step:?}")))
                }
            };
        }
        let index = canvas.placements.resolve_step(step)?;
        Ok(self.by_anchor.get(&index).map(|&i| &self.ordered[i].source))
    }

    // Occupied grid panels are still placeholders during admission. Descend
    // through the actual child blueprints, then use native reservation rules.
    fn check_reservation<'a>(
        &'a self,
        mut canvas: &'a Canvas,
        owner: &PanelPath,
        row: usize,
        column: usize,
    ) -> Result<()> {
        let mut panels = self;
        for step in owner.steps() {
            crate::operation::check()?;
            match panels.source(canvas, step)? {
                Some(SupplyContent::Canvas(child)) => {
                    canvas = &child.canvas;
                    panels = &child.panels;
                }
                // Check the actual reservation after binding all free panels.
                Some(source @ SupplyContent::Bound(_)) if source.permits_native_layout() => {
                    return Ok(())
                }
                _ => {
                    return Err(invalid(format!(
                        "slot owner {owner:?} is not a nested Canvas"
                    )))
                }
            }
        }
        canvas.resolve_reserved_slot(&PanelPath::root(), row, column)?;
        Ok(())
    }

    fn validate_floating(&mut self, canvas: &Canvas) -> Result<()> {
        // Scan grid names once, even when placements precede the grid.
        let mut names = std::collections::HashSet::new();
        if self.floating.iter().any(|f| f.name.is_some()) {
            for index in 0..canvas.placements.grid_len() {
                crate::operation::check()?;
                if let Some(name) = canvas.placements.owner_name(index) {
                    names
                        .try_reserve(1)
                        .map_err(|e| invalid(format!("Canvas recipe panel names: {e}")))?;
                    names.insert(name);
                }
            }
        }
        for (order, f) in self.floating.iter().enumerate() {
            super::reserve_canvas_range_map(
                &mut self.free_index,
                2,
                "Canvas free panel addresses",
            )?;
            if self
                .free_index
                .insert(PanelStep::Free(f.id), order)
                .is_some()
            {
                return Err(invalid(format!(
                    "{}: duplicate free_panel {}",
                    f.path, f.id
                )));
            }
            if let Some(name) = &f.name {
                if name.is_empty()
                    || names.contains(name.as_str())
                    || self
                        .free_index
                        .insert(
                            PanelStep::Named(crate::data::source::copy_source_string(name)?),
                            order,
                        )
                        .is_some()
                {
                    return Err(invalid(format!(
                        "{}: empty or duplicate free panel name {name:?}",
                        f.path
                    )));
                }
            }
        }
        for f in &self.floating {
            crate::operation::check()?;
            let FloatingSource::Placement(source) = &f.source else {
                continue;
            };
            if let Some((owner, row, column)) = source
                .editable_slot_target()
                .map_err(|e| e.with_prefix(&f.path))?
            {
                self.check_reservation(canvas, owner, row, column)
                    .map_err(|e| e.with_prefix(&f.path))?;
            }
        }
        Ok(())
    }

    fn validate_topology(
        &self,
        canvas: &mut Canvas,
        alignments: Option<&Item>,
        path: &str,
    ) -> Result<()> {
        let grid = canvas.placements.clone();
        if let Some(alignments) = alignments {
            // As with vacant grid anchors, validate aliases before binding.
            // Alignment groups store canonical paths, independent of paint order.
            for f in &self.floating {
                if let FloatingSource::Rect(rect, ..) = &f.source {
                    Arc::make_mut(&mut canvas.placements).insert_free(
                        f.name.clone(),
                        Some(f.id),
                        *rect,
                        placement::Payload::Vacant,
                    )?;
                }
            }
            read_alignments(alignments, canvas, path)?;
        }

        canvas.validate_recipe_topology()?;
        canvas.placements = grid;
        Ok(())
    }

    fn check_range_path<'a>(&'a self, mut canvas: &'a Canvas, path: &PanelPath) -> Result<()> {
        let mut panels = self;
        let mut steps = path.steps();
        while let Some((step, rest)) = steps.split_first() {
            crate::operation::check()?;
            match panels.source(canvas, step)? {
                Some(SupplyContent::Canvas(child)) => {
                    canvas = &child.canvas;
                    panels = &child.panels;
                    steps = rest;
                }
                Some(SupplyContent::Faceted(_)) if matches!(rest, [PanelStep::Facet(_)]) => {
                    return Ok(())
                }
                Some(SupplyContent::Plot(_)) if matches!(rest, [] | [PanelStep::Facet(_)]) => {
                    return Ok(())
                }
                Some(source @ SupplyContent::Bound(_)) if source.permits_plot() => {
                    // A native binding can supply the whole child grid. Only
                    // its path grammar is known before that source arrives.
                    let mounts = match rest {
                        [mounts @ .., PanelStep::Facet(_)] => mounts,
                        _ => rest,
                    };
                    for step in mounts {
                        crate::operation::check()?;
                        if !matches!(
                            step,
                            PanelStep::Cell(..) | PanelStep::Named(_) | PanelStep::Free(_)
                        ) {
                            return Err(invalid(format!(
                                "canvas.range_groups: expected a grid path at {path:?}"
                            )));
                        }
                    }
                    return Ok(());
                }
                None if rest.is_empty()
                    && canvas
                        .placements
                        .vacant(canvas.placements.resolve_step(step)?) =>
                {
                    return Ok(())
                }
                _ => break,
            }
        }
        Err(invalid(format!(
            "canvas.range_groups: shared scientific axes require Plot content or a vacant slot at {path:?}"
        )))
    }

    fn check_zoom_path<'a>(&'a self, canvas: &'a Canvas, path: &PanelPath) -> Result<()> {
        let mut panels = self;
        let mut canvas = canvas;
        let mut steps = path.steps();
        if steps.is_empty() {
            return Err(invalid("canvas.zoom_regions: zoom requires a plot path"));
        }
        while let Some((step, rest)) = steps.split_first() {
            crate::operation::check()?;
            match panels.source(canvas, step)? {
                Some(SupplyContent::Canvas(child)) if !rest.is_empty() => {
                    canvas = &child.canvas;
                    panels = &child.panels;
                    steps = rest;
                }
                Some(SupplyContent::Faceted(_)) if matches!(rest, [PanelStep::Facet(_)]) => {
                    return Ok(())
                }
                Some(SupplyContent::Plot(_)) if rest.is_empty() => return Ok(()),
                Some(source @ SupplyContent::Bound(_)) if source.permits_plot() => {
                    // A native binding can supply the whole child grid or plot.
                    // Only the path grammar is known before that source arrives.
                    let mounts = match rest {
                        [mounts @ .., PanelStep::Facet(_)] => mounts,
                        _ => rest,
                    };
                    if mounts.iter().all(|step| {
                        matches!(
                            step,
                            PanelStep::Cell(..) | PanelStep::Named(_) | PanelStep::Free(_)
                        )
                    }) {
                        return Ok(());
                    }
                    break;
                }
                _ => break,
            }
        }
        Err(invalid(format!(
            "canvas.zoom_regions: zoom requires a plot at {path:?}"
        )))
    }
}

fn read_alignments(item: &Item, canvas: &mut Canvas, path: &str) -> Result<()> {
    for (index, item) in array_items(item)?.enumerate() {
        crate::operation::check()?;
        let entry_path = format!("{path}.alignments[{index}]");
        let fields = grammar::record_fields(item, ALIGNMENT_FIELDS)
            .map_err(|error| error.with_prefix(&entry_path))?;
        let axis: AxisRef =
            field(fields, "axis", None).map_err(|error| error.with_prefix(&entry_path))?;
        let panels: Vec<PanelPath> =
            field(fields, "panels", None).map_err(|error| error.with_prefix(&entry_path))?;
        let target: AlignmentBox = field(fields, "box", Some(AlignmentBox::default()))
            .map_err(|error| error.with_prefix(&entry_path))?;
        let edges: AlignmentEdges = field(fields, "edges", Some(AlignmentEdges::default()))
            .map_err(|error| error.with_prefix(&entry_path))?;
        let options = match target {
            AlignmentBox::PlotArea => AlignmentOptions::edges(edges),
            AlignmentBox::Allocated => AlignmentOptions::allocated(edges),
        };
        canvas
            .place_recipe_alignment(axis, options, panels)
            .map_err(|error| error.with_prefix(&entry_path))?;
    }
    Ok(())
}

fn read_range_groups(item: &Item, canvas: &mut Canvas, panels: &Panels) -> Result<Vec<TreeRange>> {
    let mut deferred = Vec::new();
    for item in array_items(item)? {
        let fields = grammar::record_fields(item, RANGE_GROUP_FIELDS)?;
        let axis: AxisRef = field(fields, "axis", Some(AxisRef::X))?;
        let mode: String = field(fields, "mode", Some("domain".to_owned()))?;
        let share = RangeShare::parse(&mode)?;
        let paths: Vec<PanelPath> = field(fields, "panels", None)?;
        for path in &paths {
            panels.check_range_path(canvas, path)?;
        }
        if paths
            .iter()
            .all(|p| matches!(p.steps(),[step] if !panels.free_index.contains_key(step)))
        {
            canvas.declare_range_group(axis, share, paths)?;
        } else {
            // Resolve actual mounts and facet occupancy after binding.
            deferred.push(TreeRange { axis, share, paths });
        }
    }
    Ok(deferred)
}

fn read_zoom_regions(item: &Item, canvas: &Canvas, panels: &Panels) -> Result<Vec<ZoomRegion>> {
    let regions = super::zoom::recipe::decode_list(item, "canvas.zoom_regions")?;
    for (index, region) in regions.iter().enumerate() {
        crate::operation::check()?;
        for (role, path) in [
            ("context", region.get_context()),
            ("zoom", region.get_zoom()),
        ] {
            panels.check_zoom_path(canvas, path).map_err(|error| {
                error.with_prefix(&format!("canvas.zoom_regions[{index}].{role}"))
            })?;
        }
        if regions[..index].iter().any(|previous| {
            previous.get_context() == region.get_context()
                && previous.get_zoom() == region.get_zoom()
        }) {
            return Err(invalid(format!(
                "canvas.zoom_regions[{index}]: duplicate zoom relationship for the same context and zoom panels"
            )));
        }
    }
    Ok(regions)
}

const FIELDS: &[grammar::Field] = &[
    grammar::custom("scope", false, |_| grammar::choices(&["full", "layout"])),
    grammar::custom("free", false, |_| grammar::literal(true)),
    grammar::optional::<usize>("rows"),
    grammar::optional::<usize>("columns"),
    grammar::optional::<crate::layout::RootRequest>("size"),
    grammar::optional::<Vec<crate::layout::PositionComponent>>("x_cuts"),
    grammar::optional::<Vec<crate::layout::PositionComponent>>("y_cuts"),
    grammar::custom("row_tracks", false, tracks::list),
    grammar::custom("column_tracks", false, tracks::list),
    grammar::optional::<Option<Theme>>("theme"),
    grammar::optional::<Option<Theme>>("default_theme"),
    grammar::optional::<crate::Text>("title"),
    grammar::optional::<crate::Text>("subtitle"),
    grammar::optional::<crate::Text>("caption"),
    grammar::optional::<crate::Text>("x_label"),
    grammar::optional::<crate::Text>("y_label"),
    grammar::optional::<CanvasLegendPolicy>("legend_policy"),
    grammar::optional::<crate::guides::LegendContent>("legend_content"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::custom(
        "labels",
        false,
        crate::builder::recipe::non_grid_labels_schema,
    ),
    grammar::optional::<CanvasCategoryLabels>("category_labels"),
    grammar::optional::<PanelTagSequence>("auto_panel_tags"),
    grammar::optional::<CollectAxes>("collect_axes"),
    grammar::optional::<CollectAxes>("collect_axis_titles"),
    grammar::optional::<Option<crate::text::TextAlignment>>("panel_title_alignment"),
    grammar::optional::<Option<crate::text::TextAlignment>>("panel_subtitle_alignment"),
    grammar::custom("guide_text_layouts", false, guide_layouts_schema),
    grammar::optional::<Vec<CanvasHeader>>("row_headers"),
    grammar::optional::<Vec<CanvasHeader>>("column_headers"),
    grammar::optional::<Vec<CanvasHeader>>("row_titles"),
    grammar::custom("range_groups", false, |ctx| {
        grammar::array(grammar::record(ctx, RANGE_GROUP_FIELDS))
    }),
    grammar::custom("alignments", false, alignments_schema),
    super::zoom::recipe::LIST,
    grammar::custom(
        "scale_groups",
        false,
        crate::builder::recipe::overrides::scale_groups_schema,
    ),
    grammar::custom("panels", false, |_| grammar::primitive("array")),
    connector::LIST,
];

const RESERVE_FIELDS: &[grammar::Field] = &[
    grammar::optional::<f64>("min_width"),
    grammar::optional::<f64>("min_height"),
];

const PANEL_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<String>>("name"),
    grammar::mandatory::<usize>("row"),
    grammar::mandatory::<usize>("column"),
    grammar::optional::<usize>("row_span"),
    grammar::optional::<usize>("column_span"),
    grammar::custom("reserve", false, |ctx| grammar::record(ctx, RESERVE_FIELDS)),
    grammar::optional::<bool>("vacant"),
];

const RANGE_GROUP_FIELDS: &[grammar::Field] = &[
    grammar::optional::<AxisRef>("axis"),
    grammar::custom("mode", false, |_| grammar::choices(&["domain", "ticks"])),
    grammar::mandatory::<Vec<PanelPath>>("panels"),
];

const ALIGNMENT_FIELDS: &[grammar::Field] = &[
    grammar::custom("axis", true, |_| grammar::choices(&["x", "y"])),
    grammar::custom("panels", true, |ctx| {
        grammar::with(
            grammar::array(ctx.reference::<PanelPath>()),
            serde_json::json!({"minItems":2,"uniqueItems":true}),
        )
    }),
    grammar::optional::<AlignmentBox>("box"),
    grammar::optional::<AlignmentEdges>("edges"),
];

fn alignments_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::with(
        grammar::record(ctx, ALIGNMENT_FIELDS),
        serde_json::json!({
            "if":{"required":["edges"],"properties":{"edges":{"const":"baseline"}}},
            "then":{
                "required":["axis","box"],
                "properties":{"axis":{"const":"y"},"box":{"const":"allocated"}}
            }
        }),
    ))
}

const GUIDE_LAYOUT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<crate::text::TextLayout>>("title"),
    grammar::optional::<Option<crate::text::TextLayout>>("entry"),
    grammar::optional::<Option<crate::text::TextLayout>>("number"),
];

pub(crate) fn guide_layouts_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("GuideTextLayouts", |ctx| {
        grammar::record(ctx, GUIDE_LAYOUT_FIELDS)
    })
}

const LAYOUT_REMOVED: &[&str] = &[
    "legend_content",
    "connectors",
    "title",
    "subtitle",
    "caption",
    "x_label",
    "y_label",
    "labels",
    "row_headers",
    "column_headers",
    "row_titles",
    "scale_groups",
    "zoom_regions",
];

fn panel_schema(ctx: &mut Schema, layout: bool) -> serde_json::Value {
    use crate::composition::recipe::{
        content_names, content_properties, fixed_properties, ordinary_schema, FIXED_FIELDS,
    };
    let mut geometry = grammar::record(ctx, PANEL_FIELDS);
    let reserved =
        serde_json::json!({"required":["reserve","vacant"],"properties":{"vacant":{"const":true}}});
    if layout {
        geometry["properties"]["canvas"] = grammar::with(
            schema(ctx),
            serde_json::json!({
                "required":["scope"], "properties":{"scope":{"const":"layout"}}
            }),
        );
        return grammar::with(
            geometry,
            serde_json::json!({
                "not":{"anyOf":[reserved, {"required":["reserve","canvas"]},
                    {"required":["vacant","canvas"],"properties":{"vacant":{"const":true}}}]}
            }),
        );
    }
    let mut properties = PANEL_FIELDS
        .iter()
        .map(|field| (field.name, geometry["properties"][field.name].clone()))
        .collect::<Vec<_>>();
    properties.extend(content_properties(ctx));
    properties.extend(fixed_properties(ctx, true));
    let names = content_names();
    let empty = serde_json::json!({"not":{"anyOf":names.iter().chain(FIXED_FIELDS).chain(std::iter::once(&"binding_map")).map(|name|grammar::required(&[name])).collect::<Vec<_>>() }});
    let filled = serde_json::json!({"allOf":[
        grammar::exclusive(&names),
        {"not":{"required":["reserve"]}},
        {"properties":{"vacant":{"const":false}}},
        {"dependentRequired":{"binding_map":["use"]}},
        {"if":{"anyOf":FIXED_FIELDS.iter().map(|name|grammar::required(&[name])).collect::<Vec<_>>()},
         "then":{"anyOf":[{"required":["asset"]},{"required":["frozen"]},{"required":["use"]}]}}
    ]});
    let vacant = serde_json::json!({"required":["vacant"],"properties":{"vacant":{"const":true}},"not":{"required":["reserve"]}});
    let rect = ctx.named("CanvasRectPanel", |ctx| {
        let mut fields = content_properties(ctx);
        fields.extend(fixed_properties(ctx, true));
        fields.extend([
            ("name", ctx.reference::<String>()),
            ("free_panel", ctx.reference::<u32>()),
            ("rect", ctx.reference::<LayoutRect>()),
        ]);
        grammar::with(grammar::object(fields, &["rect"]), filled.clone())
    });
    let solid = grammar::with(
        grammar::object(properties, &["row", "column"]),
        grammar::one_of([
            filled,
            serde_json::json!({"allOf":[empty.clone(),{"required":["reserve"],"properties":{"vacant":{"const":false}}}]}),
            serde_json::json!({"allOf":[empty,vacant]}),
        ]),
    );
    let floating = ctx.named("CanvasPlacement", |ctx| {
        grammar::with(
            ordinary_schema(ctx, FREE_ADDRESS),
            serde_json::json!({
                "properties":{"boundary":{"const":false}}
            }),
        )
    });
    grammar::one_of([solid, rect, floating])
}

const GRID_ONLY: &[&str] = &[
    "rows",
    "columns",
    "x_cuts",
    "y_cuts",
    "row_tracks",
    "column_tracks",
    "row_headers",
    "column_headers",
    "row_titles",
];

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Canvas", |ctx| {
        grammar::one_of([false, true].into_iter().map(|layout| {
            let fields = FIELDS
                .iter()
                .copied()
                .filter(|field| !layout || !LAYOUT_REMOVED.contains(&field.name))
                .collect::<Vec<_>>();
            let mut shape = grammar::record(ctx, &fields);
            grammar::declare_property(
                &mut shape,
                "scope",
                grammar::literal(if layout { "layout" } else { "full" }),
            );
            grammar::declare_property(
                &mut shape,
                "panels",
                grammar::array(panel_schema(ctx, layout)),
            );
            let shape=grammar::with(shape,serde_json::json!({
                "if":{"required":["free"]},
                "then":{"allOf":[grammar::forbidden(GRID_ONLY),{"properties":{"panels":{"items":grammar::forbidden(&["row","column"])}}}]},
                "else":{"required":["rows","columns"]}
            }));
            if layout {
                grammar::with(shape, grammar::required(&["scope"]))
            } else {
                shape
            }
        }))
    })
}

fn read_grid(fields: &dyn toml_edit::TableLike) -> Result<Canvas> {
    if fields.contains_key("free") {
        if !field::<bool>(fields, "free", None)? {
            return Err(invalid("free must be true"));
        }
        if let Some(key) = GRID_ONLY.iter().find(|key| fields.contains_key(key)) {
            return Err(invalid(format!("free Canvas cannot declare {key}")));
        }
        return Ok(Canvas::free());
    }
    let rows = field(fields, "rows", None)?;
    let columns = field(fields, "columns", None)?;
    let mut canvas = if fields.contains_key("x_cuts") || fields.contains_key("y_cuts") {
        let x = field::<Vec<crate::layout::PositionComponent>>(fields, "x_cuts", Some(Vec::new()))?;
        let y = field::<Vec<crate::layout::PositionComponent>>(fields, "y_cuts", Some(Vec::new()))?;
        if columns != x.len() + 1 || rows != y.len() + 1 {
            return Err(invalid(
                "x_cuts and y_cuts must partition the declared columns and rows",
            ));
        }
        Canvas::split(x, y)?
    } else {
        Canvas::grid(rows, columns)?
    };
    for (i, size) in tracks::read(fields, "row_tracks")? {
        canvas = canvas.row_track(i, size)?;
    }
    for (i, size) in tracks::read(fields, "column_tracks")? {
        canvas = canvas.column_track(i, size)?;
    }
    Ok(canvas)
}

impl Blueprint {
    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        requirements: &mut Inputs,
    ) -> Result<Self> {
        check_descent()?;
        let formulas = crate::recipe::boxes::ReadScope::begin();
        let fields = grammar::record_fields(item, FIELDS)?;
        let layout = match field::<String>(fields, "scope", Some("full".to_owned()))?.as_str() {
            "full" => false,
            "layout" => true,
            _ => return Err(invalid("Canvas recipe requires full or layout scope")),
        };
        let mut canvas = read_grid(fields).map_err(|e| e.with_prefix(path))?;
        canvas.theme = field::<Option<Theme>>(fields, "theme", Some(None))?.map(Arc::new);
        canvas.default_theme =
            field::<Option<Theme>>(fields, "default_theme", Some(None))?.map(Arc::new);
        canvas.root_size = field(fields, "size", Some(crate::layout::RootRequest::Natural))?;
        let bindings = &mut requirements.bindings;
        read_configuration(&mut canvas, fields, path, fallback, bindings, layout)?;
        let mut panels = Panels::default();

        if let Some(items) = fields.get("panels") {
            for (index, item) in array_items(items)?.enumerate() {
                crate::operation::check()?;
                let panel_path = format!("{path}.panels[{index}]");
                if item.get("rect").is_some()
                    || item.get("slot").is_some()
                    || item.get("box").is_some()
                    || item.get("at").is_some()
                {
                    if layout {
                        return Err(invalid(format!(
                            "{panel_path}: layout scope cannot contain floating content"
                        )));
                    }
                    let floating = &mut panels.floating;
                    crate::layout::fit::reserve_growth(floating, 1, "Canvas floating panels")?;
                    floating.push(
                        Floating::read(item, &panel_path, floating.len(), fallback, requirements)
                            .map_err(|e| e.with_prefix(&panel_path))?,
                    );
                } else if !canvas.placements.is_grid() {
                    return Err(invalid(format!(
                        "{panel_path}: a free Canvas has no grid cells"
                    )));
                } else if let Some(panel) = read_panel(
                    item,
                    &mut canvas,
                    &panel_path,
                    fallback,
                    requirements,
                    layout,
                )? {
                    panels.push(canvas.columns, panel)?;
                }
            }
        }
        panels.validate_floating(&canvas)?;
        let tree_ranges = fields
            .get("range_groups")
            .map(|groups| read_range_groups(groups, &mut canvas, &panels))
            .transpose()?
            .unwrap_or_default();
        let scale_groups = fields
            .get("scale_groups")
            .map(crate::builder::recipe::overrides::decode_scale_groups)
            .transpose()?
            .unwrap_or_default();
        let zoom_regions = fields
            .get("zoom_regions")
            .map(|regions| read_zoom_regions(regions, &canvas, &panels))
            .transpose()?
            .unwrap_or_default();
        if canvas.category_labels == CanvasCategoryLabels::FirstColumnPerRow {
            for panel in &panels.ordered {
                if !panel.source.permits_plot() {
                    return Err(invalid(format!(
                        "{}: shared scientific axes require Plot content",
                        panel.path
                    )));
                }
            }
        }
        // Header cuts and occupancy are checked without opening bound data.
        panels.validate_topology(&mut canvas, fields.get("alignments"), path)?;
        let connectors = connector::read_list(fields.get("connectors"), path, requirements)?;
        Ok(Self {
            connectors,
            formulas: formulas.finish(item, path, &mut requirements.bindings)?,
            canvas,
            panels,
            scale_groups,
            tree_ranges,
            zoom_regions,
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<Canvas> {
        check_descent()?;
        self.formulas.resolve(resolver)?;
        let mut canvas = self.canvas;
        for panel in self.panels.ordered {
            crate::operation::check()?;
            let (payload, origin) =
                build_panel(panel.source, panel.fixed, &panel.path, &canvas, resolver)?;
            let placements = Arc::make_mut(&mut canvas.placements);
            placements.insert(panel.footprint, payload)?;
            placements.set_content_origin(
                panel.footprint.row * canvas.columns + panel.footprint.column,
                origin,
            );
        }
        for f in self.panels.floating {
            crate::operation::check()?;
            match f.source {
                FloatingSource::Rect(rect, source, fixed) => {
                    let (payload, origin) =
                        build_panel(*source, fixed, &f.path, &canvas, resolver)?;
                    let placements = Arc::make_mut(&mut canvas.placements);
                    placements
                        .insert_free(f.name, Some(f.id), rect, payload)
                        .map_err(|e| e.with_prefix(&f.path))?;
                    placements.set_content_origin(placements.len() - 1, origin);
                }
                FloatingSource::Placement(source) => {
                    let placement = source.build(resolver).map_err(|e| e.with_prefix(&f.path))?;
                    Arc::make_mut(&mut canvas.placements)
                        .insert_free_placement(f.name, Some(f.id), placement)
                        .map_err(|e| e.with_prefix(&f.path))?;
                }
            }
        }
        // A borrower can precede the rect-mounted Canvas owning its slot.
        canvas.validate_free_placements()?;
        for group in self.tree_ranges {
            canvas
                .declare_range_group(group.axis, group.share, group.paths)
                .map_err(|error| error.with_prefix("canvas.range_groups"))?;
        }
        for sg in self.scale_groups {
            canvas = canvas.scale_group_with(sg.share, sg.members)?;
        }
        canvas.validate_recipe_topology()?;
        canvas = super::zoom::recipe::install(canvas, self.zoom_regions, "canvas.zoom_regions")?;
        for link in self.connectors {
            canvas = link.install(resolver, |link| canvas.add_connector(link))?;
        }
        Ok(canvas)
    }
}

fn build_panel(
    source: SupplyContent,
    fixed: FixedOptions,
    path: &str,
    canvas: &Canvas,
    resolver: &mut Resolver<'_>,
) -> Result<(placement::Payload, Option<crate::data::DataSourceInfo>)> {
    let source = source.build(resolver)?;
    let payload = match source.0 {
        DeclaredContent::Plot(plot) => placement::PanelContent::plot(*plot).0,
        DeclaredContent::Text(text) => placement::Payload::Text(text),
        DeclaredContent::Fixed(source) => placement::Payload::Fixed(fixed.admit(source)?),
        DeclaredContent::Drawn(piece) => {
            let drawn = crate::composition::FixedSource::from_drawn(&piece)?;
            placement::Payload::Fixed(fixed.admit(drawn)?)
        }
        DeclaredContent::Panel(panel) => placement::Payload::Plot(panel.host.clone()),
        DeclaredContent::Local(source) => placement::Payload::Element(Arc::new(
            super::element_panel::ElementPanelSource::new(source.root().clone())?,
        )),
        DeclaredContent::Element(snapshot) => placement::PanelContent::try_from(*snapshot)?.0,
        DeclaredContent::DrawnRef(_) => {
            return Err(invalid(format!(
                "{path}: process-local ElementRef cannot be placed as a Canvas recipe panel"
            )))
        }
        DeclaredContent::Canvas(child) => placement::Payload::Canvas(Arc::from(child)),
        DeclaredContent::Faceted(root) => placement::PanelContent::try_from(*root)?.0,
        DeclaredContent::Guide(guide) => match guide {
            crate::composition::GuideSource::Legend(legend) => {
                placement::PanelContent::from(legend).0
            }
            crate::composition::GuideSource::Symbol(symbol) => {
                placement::PanelContent::try_from(symbol)?.0
            }
            crate::composition::GuideSource::Frozen(_) => {
                return Err(invalid(format!(
                    "{path}: expected a native guide declaration"
                )))
            }
        },
        DeclaredContent::Axis(axis) => {
            axis.category_ticks(canvas.labels.as_ref())?;
            placement::Payload::Axis(axis)
        }
    };

    Ok((payload, source.1))
}

fn read_configuration(
    canvas: &mut Canvas,
    fields: &dyn toml_edit::TableLike,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    layout: bool,
) -> Result<()> {
    canvas.legend_policy = field(fields, "legend_policy", Some(CanvasLegendPolicy::PerPlot))?;
    canvas.legend_composition = field(
        fields,
        "legend_composition",
        Some(LegendComposition::Combined),
    )?;
    canvas.panel_tags = fields
        .get("auto_panel_tags")
        .map(|item| PanelTagSequence::decode(item, None).map(Arc::new))
        .transpose()?;
    canvas.collect_axes = field(fields, "collect_axes", Some(CollectAxes::None))?;
    canvas.collect_axis_titles = field(fields, "collect_axis_titles", Some(CollectAxes::None))?;
    canvas.category_labels = field(
        fields,
        "category_labels",
        Some(CanvasCategoryLabels::EveryPlot),
    )?;
    if layout {
        if let Some(key) = LAYOUT_REMOVED.iter().find(|key| fields.contains_key(key)) {
            return Err(invalid(format!(
                "{path}.{key}: not allowed in layout scope"
            )));
        }
    }
    canvas.legend_content = field(
        fields,
        "legend_content",
        Some(crate::guides::LegendContent::default()),
    )?;
    canvas.title = field(fields, "title", Some(crate::Text::UNSET))?;
    canvas.subtitle = field(fields, "subtitle", Some(crate::Text::UNSET))?;
    canvas.caption = field(fields, "caption", Some(crate::Text::UNSET))?;
    canvas.x_label = field(fields, "x_label", Some(crate::Text::UNSET))?;
    canvas.y_label = field(fields, "y_label", Some(crate::Text::UNSET))?;
    canvas.panel_title_alignment = field(fields, "panel_title_alignment", Some(None))?;
    canvas.panel_subtitle_alignment = field(fields, "panel_subtitle_alignment", Some(None))?;
    if let Some(labels) = fields.get("labels") {
        canvas.labels = Some(
            crate::builder::recipe::read_labels(labels, path, fallback, false, requirements)?.0,
        );
    }
    if let Some(item) = fields.get("guide_text_layouts") {
        let fields = grammar::record_fields(item, GUIDE_LAYOUT_FIELDS)?;
        for (slot, role) in canvas
            .guide_text_layouts
            .iter_mut()
            .zip(["title", "entry", "number"])
        {
            *slot = field(fields, role, Some(None))?;
        }
    }
    for header in field::<Vec<CanvasHeader>>(fields, "column_headers", Some(Vec::new()))? {
        *canvas = canvas
            .clone()
            .column_header(header.start, header.span, header.text)?;
    }
    for header in field::<Vec<CanvasHeader>>(fields, "row_headers", Some(Vec::new()))? {
        *canvas = canvas
            .clone()
            .row_header(header.start, header.span, header.text)?;
    }
    for header in field::<Vec<CanvasHeader>>(fields, "row_titles", Some(Vec::new()))? {
        if header.span != 1 {
            return Err(invalid("row title spans exactly one row"));
        }
        *canvas = canvas.clone().row_title(header.start, header.text)?;
    }
    Ok(())
}

fn panel_options(fields: &dyn toml_edit::TableLike, location: &str) -> Result<FixedOptions> {
    if FIXED_FIELDS.iter().any(|key| fields.contains_key(key))
        && !(fields.contains_key("asset") || fields.contains_key("frozen"))
    {
        return Err(invalid(format!(
            "{location}: fixed-frame options require fixed content"
        )));
    }
    FixedOptions::read(fields)
}

fn read_panel(
    item: &Item,
    canvas: &mut Canvas,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
    layout: bool,
) -> Result<Option<PanelBuild>> {
    let mut allowed = grammar::names(PANEL_FIELDS);
    allowed.extend(CONTENT_FIELDS);
    allowed.extend(FIXED_FIELDS);
    let fields = table(item, &allowed)?;
    let footprint = placement::Footprint {
        row: field(fields, "row", None)?,
        column: field(fields, "column", None)?,
        row_span: field(fields, "row_span", Some(1))?,
        column_span: field(fields, "column_span", Some(1))?,
    };
    let name: Option<String> = field(fields, "name", Some(None))?;
    let content = CONTENT_FIELDS.iter().any(|key| fields.contains_key(key));
    let fixed = FIXED_FIELDS.iter().any(|key| fields.contains_key(key));
    let vacant = field(fields, "vacant", Some(false))?;
    let reserve = fields.get("reserve");
    let location = format!(
        "{path} {:?} ({}, {})",
        name.as_deref(),
        footprint.row,
        footprint.column
    );
    let reservation = if let Some(item) = reserve {
        let fields = grammar::record_fields(item, RESERVE_FIELDS)?;
        let width = field(fields, "min_width", Some(0.))?;
        let height = field(fields, "min_height", Some(0.))?;
        ReservedSlot::at_least(width, height)?;
        Some((width, height))
    } else {
        None
    };
    if layout
        && content
        && fields
            .get("canvas")
            .and_then(|c| c.get("scope"))
            .and_then(Item::as_str)
            != Some("layout")
    {
        return Err(invalid(format!(
            "{location}: layout panels may only contain a nested layout Canvas"
        )));
    }
    if (reservation.is_some() || vacant) && (content || fixed) || (vacant && reservation.is_some())
    {
        return Err(invalid(format!(
            "{location}: a vacant or reserved slot cannot have content"
        )));
    }
    let options = panel_options(fields, &location)?;
    if reservation.is_none() && !vacant && !layout && !content {
        return Err(invalid(format!(
            "{location}: a full panel requires content"
        )));
    }
    let placements = Arc::make_mut(&mut canvas.placements);
    placements
        .insert(
            footprint,
            reservation.map_or(placement::Payload::Vacant, placement::Payload::Reserved),
        )
        .map_err(|error| error.with_prefix(&location))?;
    if let Some(name) = name {
        placements.name(footprint.row, footprint.column, &name)?;
    }
    if content {
        Ok(Some(PanelBuild {
            footprint,
            source: read_content(fields, path, fallback, requirements)?,
            fixed: options,
            path: path.to_owned(),
        }))
    } else {
        Ok(None)
    }
}

fn capture_slot(slot: &super::PanelSlot) -> InlineTable {
    let mut panel = InlineTable::new();
    for (key, value) in [
        ("row", slot.row()),
        ("column", slot.column()),
        ("row_span", slot.row_span()),
        ("column_span", slot.column_span()),
    ] {
        panel.insert(key, value.encode());
    }
    if let Some(name) = slot.name() {
        panel.insert("name", Value::from(name));
    }
    panel
}

fn validate_panel_payload(
    payload: &placement::Payload,
    origin: Option<&crate::data::DataSourceInfo>,
    layout: bool,
    panel_path: &str,
) -> Result<()> {
    if let placement::Payload::Plot(plot) = payload {
        if let Some(root) = &plot.panel_root {
            if layout || origin.is_none() {
                if plot.has_element_root() {
                    if let Some(element) = plot
                        .added_layers_spec()
                        .first()
                        .and_then(|entry| entry.as_authored())
                        .and_then(|layer| layer.elements.first())
                    {
                        local::check_programs(element, &format!("{panel_path}.element"))?;
                    }
                }
                return Err(invalid(format!(
                    "{panel_path}: direct Canvas {root:?} panels cannot be exported in a portable recipe"
                )));
            }
        }
        plot.validate_recipe_components(panel_path)?;
    }

    Ok(())
}

fn capture_panel_payload(
    zoom: Option<(&super::zoom::recipe::SourceGroups, PanelPath)>,
    payload: &placement::Payload,
    origin: Option<&crate::data::DataSourceInfo>,
    layout: bool,
    panel: &mut InlineTable,
    context: &mut Capture,
    panel_path: &str,
) -> Result<()> {
    match payload {
        placement::Payload::Vacant => {
            panel.insert("vacant", true.into());
        }
        placement::Payload::Plot(_)
        | placement::Payload::Table(_)
        | placement::Payload::Text(_)
        | placement::Payload::Legend(_)
        | placement::Payload::Symbol(_)
        | placement::Payload::Element(_)
        | placement::Payload::Axis(_)
        | placement::Payload::Canvas(_)
            if !layout && origin.is_some() =>
        {
            panel.insert(
                "native",
                context.content_reference(
                    origin.expect("actual content binding"),
                    "native",
                    &format!("{panel_path}.native"),
                )?,
            );
        }
        placement::Payload::Plot(plot) | placement::Payload::Table(plot) => {
            panel.insert(
                "plot",
                context.zoom_owner(zoom.and_then(|(groups, path)| groups.group(&path)), |ctx| {
                    plot.capture_recipe(ctx, &format!("{panel_path}.plot"))
                })?,
            );
        }
        placement::Payload::Axis(axis) => axis.capture_recipe(panel, context, panel_path)?,
        placement::Payload::Text(text) => {
            panel.insert(
                "text",
                crate::recipe::boxes::capture(context, |_, writer| text.try_encode(writer))?,
            );
        }
        placement::Payload::Legend(legend) => {
            panel.insert(
                "guide",
                crate::recipe::guide::Guide::Legend(legend).capture(context, panel_path)?,
            );
        }
        placement::Payload::Symbol(symbol) => {
            panel.insert(
                "guide",
                crate::recipe::guide::Guide::Symbol(symbol).capture(context, panel_path)?,
            );
        }
        placement::Payload::Element(source) => {
            panel.insert(
                "element",
                local::capture(source.root(), context, &format!("{panel_path}.element"))?,
            );
        }
        placement::Payload::Fixed(fixed) => {
            capture_fixed_panel(fixed, panel, context, origin, panel_path)?;
        }
        placement::Payload::Canvas(child) if child.placements.facets.is_some() => {
            // Layout retains only the enclosing refillable footprint.
            if !layout {
                panel.insert(
                    "faceted",
                    child.capture_faceted(context, &format!("{panel_path}.faceted"))?,
                );
            }
        }
        placement::Payload::Canvas(child) => {
            let scope = if layout {
                CanvasRecipeScope::Layout
            } else {
                CanvasRecipeScope::Full
            };
            panel.insert(
                "canvas",
                child.capture_with_zoom(context, &format!("{panel_path}.canvas"), scope, zoom)?,
            );
        }
        placement::Payload::Reserved(_) => unreachable!("actual reservation"),
    }
    Ok(())
}

impl Canvas {
    fn validate_recipe_topology(&self) -> Result<()> {
        self.root_size.validate()?;
        // The structural checks for empty owners are shared with ordinary
        // preparation. An empty grid may be a legitimate editable layout.
        if self.placements.slots().next().is_some() || self.placements.has_free_items() {
            self.validate_structure()?;
        }
        Ok(())
    }

    fn append_free_panels(
        &self,
        context: &mut Capture,
        path: &str,
        panels: &mut toml_edit::Array,
        zoom: Option<&(&super::zoom::recipe::SourceGroups, PanelPath)>,
    ) -> Result<()> {
        for (index, owner) in self.placements.free_owners().iter().enumerate() {
            crate::operation::check()?;
            let panel_path = format!("{path}.panels[{}]", panels.len());
            let mut value =
                context.owner(&format!("placement_{index}"), |context| match &owner.item {
                    placement::FreeItem::Placement(placement) => {
                        placement.capture_recipe(context, &panel_path)
                    }
                    placement::FreeItem::Layout(layout) => {
                        validate_panel_payload(
                            &layout.payload,
                            owner.content_origin.as_ref(),
                            false,
                            &panel_path,
                        )?;
                        let mut panel = InlineTable::new();
                        panel.insert("rect", layout.rect.encode());
                        capture_panel_payload(
                            zoom.map(|(groups, parent)| {
                                (
                                    *groups,
                                    self.placements.owner_path_prefixed(
                                        parent,
                                        self.placements.grid_len() + index,
                                    ),
                                )
                            }),
                            &layout.payload,
                            owner.content_origin.as_ref(),
                            false,
                            &mut panel,
                            context,
                            &panel_path,
                        )?;
                        Ok(panel.into())
                    }
                })?;
            let fields = value.as_inline_table_mut().expect("placement table");
            fields.insert("free_panel", owner.decl_id.encode());
            if let Some(name) = &owner.name {
                fields.insert("name", name.as_ref().into());
            }
            panels.push(value);
        }
        Ok(())
    }

    pub(crate) fn capture_recipe(
        &self,
        context: &mut Capture,
        path: &str,
        scope: CanvasRecipeScope,
    ) -> Result<Value> {
        self.capture_with_zoom(context, path, scope, None)
    }

    fn capture_with_zoom(
        &self,
        context: &mut Capture,
        path: &str,
        scope: CanvasRecipeScope,
        zoom: Option<(&super::zoom::recipe::SourceGroups, PanelPath)>,
    ) -> Result<Value> {
        if scope == CanvasRecipeScope::Style {
            return self.capture_style(true);
        }
        check_descent()?;
        let layout = scope == CanvasRecipeScope::Layout;
        self.validate_alignments()
            .map_err(|error| error.with_prefix(&format!("{path}.alignments")))?;
        if !layout {
            self.validate_recipe_text()?;
        }
        let mut fields = crate::recipe::boxes::capture(context, |context, writer| {
            self.capture_recipe_configuration(writer, context, path, layout)
        })?;
        if layout {
            fields.insert("scope", "layout".into());
        }
        let groups;
        let zoom = if !layout && zoom.is_none() && !self.zoom_regions.is_empty() {
            groups = super::zoom::recipe::SourceGroups::collect(self)?;
            Some((&groups, PanelPath::root()))
        } else {
            zoom
        };
        let mut panels = toml_edit::Array::new();
        for slot in self.placements.slots() {
            crate::operation::check()?;
            let index = slot.row() * self.columns + slot.column();
            let prefix = slot.name().map_or_else(
                || format!("panel_{}_{}", slot.row(), slot.column()),
                str::to_owned,
            );
            let panel_path = format!("{path}.panels[{}]", panels.len());
            let payload = self.placements.payload(index).expect("actual panel owner");
            validate_panel_payload(
                payload,
                self.placements.content_origin(index),
                layout,
                &panel_path,
            )?;
            let mut panel = capture_slot(&slot);
            if let Some((width, height)) = slot.reservation() {
                let mut reserved = InlineTable::new();
                reserved.insert("min_width", width.encode());
                reserved.insert("min_height", height.encode());
                panel.insert("reserve", reserved.into());
            } else if !layout || matches!(payload, placement::Payload::Canvas(_)) {
                context.owner(&prefix, |context| {
                    capture_panel_payload(
                        zoom.as_ref().map(|(groups, parent)| {
                            (*groups, self.placements.owner_path_prefixed(parent, index))
                        }),
                        payload,
                        self.placements.content_origin(index),
                        layout,
                        &mut panel,
                        context,
                        &panel_path,
                    )
                })?;
            }
            panels.push(Value::from(panel));
        }
        if !layout {
            self.append_free_panels(context, path, &mut panels, zoom.as_ref())?;
            connector::capture_list(&mut fields, context, path, self.connectors.iter())?;
        }
        fields.insert("panels", panels.into());
        Ok(fields.into())
    }

    // Tree ranges are indexed by canonical coordinates. Recover each
    // mount's own slot names and retain any original facet key in Full.
    fn recipe_range_path(&self, path: &PanelPath, layout: bool) -> Result<Option<Value>> {
        let mut canvas = self;
        let mut steps = Vec::new();
        crate::layout::fit::reserve(&mut steps, path.steps().len(), "Canvas recipe range path")?;
        for step in path.steps() {
            crate::operation::check()?;
            let PanelStep::Cell(row, column) = step else {
                if layout {
                    return Ok(None);
                }
                if let PanelStep::Free(id) = step {
                    if let Some(child) = canvas
                        .placements
                        .free_index_by_id(*id)
                        .and_then(|index| canvas.placements.canvas(index))
                    {
                        canvas = child;
                    }
                }
                steps.push(step.try_clone()?);
                continue;
            };
            let index = row * canvas.columns + column;
            let slot = canvas.placements.slot(index);
            if layout
                && slot
                    .as_ref()
                    .is_none_or(|slot| slot.reservation().is_some())
            {
                return Ok(None);
            }
            steps.push(match slot.as_ref().and_then(super::PanelSlot::name) {
                Some(name) => PanelStep::Named(crate::data::source::copy_source_string(name)?),
                None => step.try_clone()?,
            });
            if let Some(child) = canvas.placements.canvas(index) {
                canvas = child;
            }
        }
        Ok(Some(PanelPath::from_steps_owned(steps).encode()))
    }

    fn append_range_group<P: std::borrow::Borrow<PanelPath>>(
        &self,
        groups: &mut toml_edit::Array,
        layout: bool,
        axis: &AxisRef,
        share: RangeShare,
        paths: impl Iterator<Item = P>,
    ) -> Result<()> {
        let mut encoded = toml_edit::Array::new();
        for path in paths {
            let Some(value) = self.recipe_range_path(path.borrow(), layout)? else {
                // A discarded endpoint removes the entire group.
                return Ok(());
            };
            encoded.push(value);
        }
        let mut fields = InlineTable::new();
        fields.insert("axis", axis.encode());
        fields.insert("mode", Value::from(share.as_str()));
        fields.insert("panels", encoded.into());
        groups.push(Value::from(fields));
        Ok(())
    }

    fn encode_range_groups(&self, layout: bool) -> Result<toml_edit::Array> {
        let mut groups = toml_edit::Array::new();
        let direct = |&index: &usize| self.placements.owner_path(index);
        for (group, &share) in self
            .range_groups
            .x_groups
            .iter()
            .zip(&self.range_groups.x_shares)
        {
            self.append_range_group(
                &mut groups,
                layout,
                &AxisRef::X,
                share,
                group.iter().map(direct),
            )?;
        }
        for (axis, share, group) in &self.range_groups.extra_groups {
            self.append_range_group(&mut groups, layout, axis, *share, group.iter().map(direct))?;
        }
        if let Some(tree) = self.range_groups.tree.as_deref() {
            for (axis, share, paths) in tree.declarations() {
                self.append_range_group(&mut groups, layout, axis, share, paths)?;
            }
        }
        Ok(groups)
    }

    fn capture_display_policies(&self, fields: &mut InlineTable) {
        fields.insert("legend_policy", self.legend_policy.encode());
        fields.insert("legend_composition", self.legend_composition.encode());
        fields.insert("category_labels", self.category_labels.encode());
        if let Some(rule) = self.get_auto_panel_tags() {
            fields.insert("auto_panel_tags", rule.encode());
        }
        if self.collect_axes != CollectAxes::None {
            fields.insert("collect_axes", self.collect_axes.encode());
        }
        if self.collect_axis_titles != CollectAxes::None {
            fields.insert("collect_axis_titles", self.collect_axis_titles.encode());
        }
        if let Some(value) = self.panel_title_alignment {
            fields.insert("panel_title_alignment", value.encode());
        }
        if let Some(value) = self.panel_subtitle_alignment {
            fields.insert("panel_subtitle_alignment", value.encode());
        }
    }

    fn encode_alignments(&self, layout: bool) -> Result<toml_edit::Array> {
        let mut alignments = toml_edit::Array::new();
        for group in self.alignments() {
            crate::operation::check()?;
            if layout
                && group
                    .panels()
                    .iter()
                    .any(|panel| matches!(panel.steps(), [PanelStep::Free(_)]))
            {
                continue;
            }
            let mut fields = InlineTable::new();
            fields.insert("axis", group.axis().encode());
            fields.insert("box", group.get_box().encode());
            fields.insert("edges", group.edges().encode());
            fields.insert("panels", array(group.panels()));
            alignments.push(Value::from(fields));
        }
        Ok(alignments)
    }

    fn capture_recipe_configuration(
        &self,
        mut writer: Writer<'_>,
        context: &mut Capture,
        path: &str,
        layout: bool,
    ) -> Result<InlineTable> {
        let mut fields = InlineTable::new();
        if self.placements.is_grid() {
            fields.insert("rows", self.rows.encode());
            fields.insert("columns", self.columns.encode());
        } else {
            fields.insert("free", true.into());
        }
        for (name, cuts) in [("x_cuts", &self.x_cuts), ("y_cuts", &self.y_cuts)] {
            if !cuts.is_empty() {
                fields.insert(name, cuts.encode());
            }
        }
        tracks::capture(&mut fields, "row_tracks", &self.row_tracks)?;
        tracks::capture(&mut fields, "column_tracks", &self.column_tracks)?;
        fields.insert("size", self.root_size.encode());
        for (name, theme) in [
            ("theme", &self.theme),
            ("default_theme", &self.default_theme),
        ] {
            if let Some(theme) = theme {
                let key = format!("{path}.{name}");
                fields.insert(name, theme.encode_field(writer.as_deref_mut(), &key)?);
            }
        }
        self.capture_display_policies(&mut fields);
        let mut guides = InlineTable::new();
        for (role, layout) in ["title", "entry", "number"]
            .into_iter()
            .zip(&self.guide_text_layouts)
        {
            if let Some(layout) = layout {
                let key = format!("{path}.guide_text_layouts.{role}");
                guides.insert(role, layout.encode_field(writer.as_deref_mut(), &key)?);
            }
        }
        if !guides.is_empty() {
            fields.insert("guide_text_layouts", guides.into());
        }
        if !layout {
            self.legend_content
                .capture_content(&mut fields, writer.as_deref_mut(), path)?;
            for (key, value) in [
                ("title", &self.title),
                ("subtitle", &self.subtitle),
                ("caption", &self.caption),
                ("x_label", &self.x_label),
                ("y_label", &self.y_label),
            ] {
                if value != &crate::Text::UNSET {
                    fields.insert(
                        key,
                        value.encode_field(writer.as_deref_mut(), &format!("canvas.{key}"))?,
                    );
                }
            }
            if let Some(labels) = &self.labels {
                fields.insert(
                    "labels",
                    crate::builder::recipe::encode_labels(labels, context, path)?,
                );
            }
            for (key, headers) in [
                ("column_headers", &self.column_headers),
                ("row_headers", &self.row_headers),
                ("row_titles", &self.row_titles),
            ] {
                if !headers.is_empty() {
                    fields.insert(
                        key,
                        crate::recipe::codec::try_array(headers, writer.as_deref_mut())?,
                    );
                }
            }
        }
        let groups = self.encode_range_groups(layout)?;
        if !groups.is_empty() {
            fields.insert("range_groups", groups.into());
        }
        let alignments = self.encode_alignments(layout)?;
        if !alignments.is_empty() {
            fields.insert("alignments", alignments.into());
        }
        if !layout && !self.zoom_regions.is_empty() {
            fields.insert("zoom_regions", super::zoom::recipe::encode_list(self)?);
        }
        if !layout && !self.scale_groups.is_empty() {
            fields.insert(
                "scale_groups",
                crate::builder::recipe::overrides::encode_scale_groups(&self.scale_groups),
            );
        }
        Ok(fields)
    }
}
impl Canvas {
    /// Capture the complete editable native grid without preparing layout.
    pub fn get_recipe(&self) -> Result<crate::recipe::Recipe> {
        self.get_recipe_with_operation(&crate::operation::OperationOptions::default())
    }
    /// Capture the native grid under one cancellable operation.
    pub fn get_recipe_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::recipe::Recipe> {
        self.get_recipe_with_scope_and_operation(CanvasRecipeScope::Full, options)
    }
    /// Extract the chosen complete or fillable native declaration.
    pub fn get_recipe_with_scope(&self, scope: CanvasRecipeScope) -> Result<crate::recipe::Recipe> {
        self.get_recipe_with_scope_and_operation(
            scope,
            &crate::operation::OperationOptions::default(),
        )
    }
    /// Extract the chosen declaration under one cancellable operation.
    pub fn get_recipe_with_scope_and_operation(
        &self,
        scope: CanvasRecipeScope,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::recipe::Recipe> {
        crate::operation::run(options, || {
            let mut context = Capture::new();
            let value = self.capture_recipe(&mut context, "canvas", scope)?;
            crate::recipe::Recipe::from_capture("canvas", value, context)
        })
    }
    /// Write the complete native declaration and return that same Recipe.
    pub fn recipe(&self, path: impl AsRef<std::path::Path>) -> Result<crate::recipe::Recipe> {
        self.recipe_with_operation(path, &crate::operation::OperationOptions::default())
    }
    /// Write under the caller's cancellation options.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<std::path::Path>,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::recipe::Recipe> {
        self.recipe_with_scope_and_operation(path, CanvasRecipeScope::Full, options)
    }
    /// Write the specified native declaration scope.
    pub fn recipe_with_scope(
        &self,
        path: impl AsRef<std::path::Path>,
        scope: CanvasRecipeScope,
    ) -> Result<crate::recipe::Recipe> {
        self.recipe_with_scope_and_operation(
            path,
            scope,
            &crate::operation::OperationOptions::default(),
        )
    }
    /// Extract and atomically write one scoped declaration.
    pub fn recipe_with_scope_and_operation(
        &self,
        path: impl AsRef<std::path::Path>,
        scope: CanvasRecipeScope,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::recipe::Recipe> {
        crate::operation::run(options, || {
            let mut context = Capture::new();
            let value = self.capture_recipe(&mut context, "canvas", scope)?;
            let recipe = crate::recipe::Recipe::from_capture("canvas", value, context)?;
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }
}
