//! Full declarations retain acquisition order, not physical grid order.
//! Each installed layer is encoded once by the Plot codec. Ownership travels
//! with its slot, so edits, sparse slots and draw order have a single source.

pub(super) mod regions;

use std::{collections::HashSet, path::Path};

use toml_edit::{InlineTable, Item, Value};

use super::{
    mapping::recipe as mapped,
    order::{self, Side},
    FacetLayout, Faceted, PanelEdits,
};
use crate::{
    builder::{recipe::Blueprint as PlotBlueprint, PlotDescription},
    data::source::collect_source,
    elements::{PlotTextAnnotation, ViewTarget},
    guides::{CanvasLegendPolicy, LegendComposition},
    layout::{
        FacetAxes, FacetCell, FacetEmpty, FacetKey, FacetOrder, FacetScales, FacetSpace,
        RootRequest,
    },
    operation::{self, OperationOptions},
    recipe::{
        capture::Capture,
        codec::{array_items, field, invalid, optional_at, Codec, Encode, TryEncode},
        declaration::Inputs,
        resolve::Resolver,
        schema::{self as grammar, Schema},
        PlotRecipeScope, Recipe,
    },
    Canvas, Plot, Result, Theme,
};

const WRAP: &[grammar::Field] = &[grammar::custom("wrap", true, |ctx| {
    grammar::with(
        ctx.reference::<usize>(),
        serde_json::json!({"not":{"const":0}}),
    )
})];

impl Encode for FacetLayout {
    fn encode(&self) -> Value {
        match self {
            Self::Row => "row".into(),
            Self::Column => "column".into(),
            Self::Grid => "grid".into(),
            Self::Wrap(n) => {
                let mut table = InlineTable::new();
                table.insert("wrap", n.get().encode());
                table.into()
            }
        }
    }
}

impl Codec for FacetLayout {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["row", "column", "grid"]),
            grammar::record(ctx, WRAP),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("row") => Ok(Self::Row),
            Some("column") => Ok(Self::Column),
            Some("grid") => Ok(Self::Grid),
            Some(_) => Err(invalid("unknown faceted.layout")),
            None => Self::wrap(field(grammar::record_fields(item, WRAP)?, "wrap", None)?),
        }
    }
}

const PANEL: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    grammar::custom("plot", true, crate::builder::recipe::schema),
    regions::FIELD,
    grammar::optional::<usize>("parent_axes"),
    grammar::optional::<bool>("parent_theme"),
    grammar::custom("parent_annotations", false, |ctx| {
        grammar::with(
            ctx.reference::<Vec<usize>>(),
            serde_json::json!({"uniqueItems":true}),
        )
    }),
];
const EMPTY_PANEL: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<Vec<PlotTextAnnotation>>("annotations"),
];

struct EmptyPanel {
    cell: FacetCell,
    theme: Option<Theme>,
    notes: Vec<PlotTextAnnotation>,
}

fn read_empty_panels(
    item: &Item,
    path: &str,
    panels: Option<&[Panel]>,
    mut seen: HashSet<FacetCell>,
) -> Result<Vec<EmptyPanel>> {
    let mut rows = HashSet::new();
    let mut columns = HashSet::new();
    for panel in panels.into_iter().flatten() {
        operation::check()?;
        let (r, c) = panel.cell.grid_levels().expect("grid key");
        rows.insert(r);
        columns.insert(c);
    }
    collect_source(array_items(item)?.enumerate().map(|(index, entry)| {
        let fields = grammar::record_fields(entry, EMPTY_PANEL)?;
        let cell: FacetCell = field(fields, "facet", None)?;
        if !cell
            .grid_levels()
            .is_some_and(|(r, c)| panels.is_none() || rows.contains(r) && columns.contains(c))
            || !seen.insert(cell.try_copy()?)
        {
            return Err(invalid(format!(
                "{path}.empty_panels: expected a unique unoccupied crossing, got {cell:?}"
            )));
        }
        let theme = optional_at::<Option<Theme>>(
            fields,
            &format!("{path}.empty_panels[{index}]"),
            "theme",
        )?
        .flatten();
        let notes: Vec<PlotTextAnnotation> = field(fields, "annotations", Some(Vec::new()))?;
        if theme.is_none() && notes.is_empty() {
            return Err(invalid(format!(
                "{path}.empty_panels requires a theme or annotations"
            )));
        }
        for note in &notes {
            if note.get_target().is_some() {
                return Err(invalid("empty panel annotation already has a destination"));
            }
            crate::spec::validate_empty_note(&cell, note.position(), note.get_text())?;
        }
        Ok(EmptyPanel { cell, theme, notes })
    }))
}

const FIELDS: &[grammar::Field] = &[
    grammar::custom("scope", false, |_| grammar::literal("full")),
    grammar::mandatory::<FacetLayout>("layout"),
    grammar::custom(
        "row_order",
        false,
        crate::layout::recipe::facet_order_schema,
    ),
    grammar::custom(
        "column_order",
        false,
        crate::layout::recipe::facet_order_schema,
    ),
    grammar::optional::<FacetScales>("scales"),
    grammar::optional::<FacetAxes>("axes"),
    grammar::optional::<FacetSpace>("space"),
    grammar::optional::<FacetEmpty>("empty"),
    grammar::custom("empty_panels", false, |ctx| {
        grammar::array(grammar::record(ctx, EMPTY_PANEL))
    }),
    grammar::optional::<CanvasLegendPolicy>("legend_policy"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::optional::<RootRequest>("size"),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<Theme>("default_theme"),
    grammar::custom("map", false, mapped::Blueprint::schema),
    grammar::custom("panels", false, |ctx| {
        grammar::with(
            grammar::array(grammar::record(ctx, PANEL)),
            serde_json::json!({"minItems":1}),
        )
    }),
];

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Faceted", |ctx| {
        grammar::with(
            grammar::record(ctx, FIELDS),
            serde_json::json!({"oneOf":[{"required":["panels"]},{"required":["map"]}]}),
        )
    })
}

struct Panel {
    cell: FacetCell,
    plot: PlotBlueprint,
    edits: PanelEdits,
    regions: Vec<regions::Region>,
}

enum Source {
    Panels(Vec<Panel>),
    Mapped(Box<mapped::Blueprint>),
}

enum Order {
    Explicit(FacetOrder),
    Bound(Vec<FacetKey>),
}

pub(crate) struct Blueprint {
    path: String,
    layout: FacetLayout,
    rows: Option<Order>,
    columns: Option<Order>,
    scales: FacetScales,
    axes: FacetAxes,
    space: FacetSpace,
    empty: FacetEmpty,
    empty_panels: Vec<EmptyPanel>,
    legend_policy: CanvasLegendPolicy,
    legend_composition: LegendComposition,
    size: RootRequest,
    theme: Option<Theme>,
    default_theme: Option<Theme>,
    source: Source,
}

impl Blueprint {
    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        crate::canvas::recipe::check_descent()?;
        let fields = grammar::record_fields(item, FIELDS).map_err(|e| e.with_prefix(path))?;
        if fields
            .get("scope")
            .is_some_and(|s| s.as_str() != Some("full"))
        {
            return Err(invalid(format!("{path}: Faceted requires full scope")));
        }
        let layout = field(fields, "layout", None).map_err(|e| e.with_prefix(path))?;
        let (source, seen) = match (fields.get("panels"), fields.get("map")) {
            (Some(items), None) => read_panels(layout, items, path, fallback, inputs)?,
            (None, Some(item)) => (
                Source::Mapped(Box::new(mapped::Blueprint::read(
                    item, layout, path, fallback, inputs,
                )?)),
                HashSet::new(),
            ),
            _ => {
                return Err(invalid(format!(
                    "{path} requires exactly one of panels or map"
                )))
            }
        };
        let panels = match &source {
            Source::Panels(panels) => Some(panels.as_slice()),
            Source::Mapped(_) => None,
        };
        let order = |name: &str, side| {
            fields
                .get(name)
                .map(|item| {
                    let keys = array_items(item)?.map(|key| FacetKey::decode(key, None));
                    if let Some(panels) = panels {
                        order::resolve(layout, side, panels.iter().map(|panel| &panel.cell), keys)
                            .map(Order::Explicit)
                    } else {
                        let keys = collect_source(keys)?;
                        if keys.is_empty() {
                            return Err(invalid(format!("{name} cannot be empty")));
                        }
                        Ok(Order::Bound(keys))
                    }
                })
                .transpose()
        };
        let empty = field(fields, "empty", Some(FacetEmpty::Drop))?;
        let empty_panels = match fields.get("empty_panels") {
            None => Vec::new(),
            Some(item) if layout == FacetLayout::Grid && empty == FacetEmpty::Keep => {
                read_empty_panels(item, path, panels, seen)?
            }
            Some(_) => {
                return Err(invalid(format!(
                    "{path}.empty_panels requires a grid with empty = keep"
                )))
            }
        };
        Ok(Self {
            path: path.to_owned(),
            layout,
            empty,
            empty_panels,
            rows: order("row_order", Side::Row)?,
            columns: order("column_order", Side::Column)?,
            source,
            scales: field(fields, "scales", Some(FacetScales::Fixed))?,
            axes: field(fields, "axes", Some(FacetAxes::All))?,
            space: field(fields, "space", Some(FacetSpace::Equal))?,
            legend_policy: field(fields, "legend_policy", Some(CanvasLegendPolicy::PerPlot))?,
            legend_composition: field(
                fields,
                "legend_composition",
                Some(LegendComposition::Combined),
            )?,
            size: field(fields, "size", Some(RootRequest::Natural))?,
            theme: optional_at::<Option<Theme>>(fields, path, "theme")?.flatten(),
            default_theme: optional_at::<Option<Theme>>(fields, path, "default_theme")?.flatten(),
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<Faceted> {
        crate::canvas::recipe::check_descent()?;
        let mut root = match self.source {
            Source::Panels(panels) => build_panels(self.layout, panels, &self.path, resolver)?,
            Source::Mapped(map) => map.build(self.layout, &self.path, resolver)?,
        }
        .facet_axes(self.axes)
        .facet_space(self.space)
        .facet_empty(self.empty)?
        .legend_policy(self.legend_policy)
        .legend_composition(self.legend_composition)
        .theme(self.theme)
        .default_theme(self.default_theme);
        root.canvas.root_size = self.size;
        if !self.empty_panels.is_empty() {
            let levels = super::empty::Levels::new(&root.canvas.placements)?;
            for panel in &self.empty_panels {
                if levels.slot(&panel.cell).is_none()
                    || root.positions().slots.contains_key(&panel.cell)
                {
                    return Err(invalid(format!(
                        "{}.empty_panels: absent or occupied crossing {:?}",
                        self.path, panel.cell
                    )));
                }
            }
        }
        for panel in self.empty_panels {
            root.edit_empty(panel.cell, |edit| {
                edit.theme = panel.theme.map(std::sync::Arc::new);
                for note in panel.notes {
                    edit.add(note)?;
                }
                Ok(())
            })?;
        }
        if self.scales != root.positions().scales {
            root = root.facet_scales(self.scales)?;
        }
        let resolve = |item: Option<Order>, side| {
            item.map(|entry| match entry {
                Order::Explicit(order) => Ok(order),
                Order::Bound(keys) => root.resolve_order(side, keys),
            })
            .transpose()
        };
        let rows = resolve(self.rows, Side::Row)?;
        let columns = resolve(self.columns, Side::Column)?;
        root.apply_orders(rows, columns)
    }
}

fn read_panels(
    layout: FacetLayout,
    items: &Item,
    owner: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<(Source, HashSet<FacetCell>)> {
    let mut seen = HashSet::new();
    let panels = collect_source(array_items(items)?.enumerate().map(|(index, item)| {
        let path = format!("{owner}.panels[{index}]");
        let panel = grammar::record_fields(item, PANEL).map_err(|e| e.with_prefix(&path))?;
        let cell: FacetCell = field(panel, "facet", None).map_err(|e| e.with_prefix(&path))?;
        if (layout == FacetLayout::Grid) != cell.grid_levels().is_some() {
            return Err(invalid(format!(
                "{path}: facet {cell:?} does not match {layout:?} layout"
            )));
        }
        if !seen.insert(cell.clone()) {
            return Err(invalid(format!("{path}: duplicate facet {cell:?}")));
        }
        let plot = PlotBlueprint::read(
            panel
                .get("plot")
                .ok_or_else(|| invalid(format!("{path}.plot is required")))?,
            &format!("{path}.plot"),
            fallback,
            inputs,
        )?;
        let mut edits = PanelEdits {
            root: super::Controls {
                axes: field(panel, "parent_axes", Some(0))?,
                theme: field(panel, "parent_theme", Some(false))?,
            },
            annotation_slots: field(panel, "parent_annotations", Some(Vec::new()))?,
            ..PanelEdits::default()
        };
        edits.annotation_slots.sort_unstable();
        if edits
            .annotation_slots
            .windows(2)
            .any(|pair| pair[0] == pair[1])
        {
            return Err(invalid(format!(
                "{path}: duplicate parent_annotations slot"
            )));
        }
        let regions = regions::read(panel.get("regions"), &path, inputs)?;
        Ok(Panel {
            cell,
            plot,
            edits,
            regions,
        })
    }))?;
    if panels.is_empty() {
        return Err(invalid(format!(
            "{owner}.panels requires at least one plot"
        )));
    }
    Ok((Source::Panels(panels), seen))
}

fn build_panels(
    layout: FacetLayout,
    panels: Vec<Panel>,
    owner: &str,
    resolver: &mut Resolver<'_>,
) -> Result<Faceted> {
    let mut owners = Vec::new();
    let plots = collect_source(panels.into_iter().enumerate().map(|(index, panel)| {
        let Panel {
            cell,
            plot,
            edits,
            regions,
        } = panel;
        let source = plot
            .build_mounted_description(resolver, Some(&cell))
            .and_then(|source| {
                edits.validate(&source, &cell)?;
                Ok(source)
            })
            .map_err(|e| e.with_prefix(&format!("{owner}.panels[{index}] {cell:?}")))?;
        if edits.root.axes != 0
            || edits.root.theme
            || !edits.annotation_slots.is_empty()
            || !regions.is_empty()
        {
            owners.push((index, edits, regions));
        }
        Ok((
            cell,
            Plot::<crate::kind::Any>::from_recipe_description(source),
        ))
    }))?;
    let mut root = Plot::facet_series(plots, layout)?;
    for (ordinal, edits, regions) in owners {
        let index = root.positions().authored[ordinal];
        root.edit_at(index, |_, owner| *owner = edits);
        root = regions::apply(root, index, regions, resolver)?;
    }
    Ok(root)
}

impl PanelEdits {
    fn validate(&self, plot: &PlotDescription, cell: &FacetCell) -> Result<()> {
        if plot.local_axis_overrides_spec()[self.root.child_axis_count(plot)?..]
            .iter()
            .any(|(target, _, _)| !matches!(target, ViewTarget::Each))
        {
            return Err(invalid("parent_axes must address this occurrence"));
        }
        let mut owned = 0;
        for entry in plot.added_layers_spec() {
            let target = if entry.content.is_panel_note() {
                entry.content.facet_target()
            } else {
                entry
                    .guide()
                    .and_then(crate::elements::GuideSpec::get_target)
            };
            let parent = self.owns_annotation(entry.slot);
            let targeted = matches!(target, Some(ViewTarget::Facet(key)) if key == cell);
            // Replacing a guide or note can clear its selector without
            // changing its owning slot. A targeted layer needs that owner.
            let annotation = entry.content.is_panel_note() || entry.guide().is_some();
            if (targeted && !parent) || (parent && !annotation) {
                return Err(invalid(format!(
                    "parent_annotations disagrees with layer slot {}",
                    entry.slot
                )));
            }
            owned += usize::from(parent);
        }
        if owned != self.annotation_slots.len() {
            return Err(invalid("parent_annotations contains absent slots"));
        }
        Ok(())
    }

    fn capture(&self, plot: &PlotDescription, panel: &mut InlineTable) {
        if self.root.axes > 0 {
            panel.insert("parent_axes", self.root.axes.encode());
        }
        if self.root.theme {
            panel.insert("parent_theme", true.into());
        }
        // Removed layers no longer have a declaration, even if the slot was reserved.
        let slots: Vec<_> = plot
            .added_layers_spec()
            .iter()
            .filter(|entry| self.owns_annotation(entry.slot))
            .map(|entry| entry.slot)
            .collect();
        if !slots.is_empty() {
            panel.insert("parent_annotations", slots.encode());
        }
    }
}

impl Faceted {
    pub(crate) fn capture_recipe(&self, context: &mut Capture) -> Result<Value> {
        self.canvas.capture_faceted(context, "faceted")
    }
}

impl Canvas {
    pub(super) fn capture_empty(
        &self,
        positions: &super::FacetPositions,
        fields: &mut InlineTable,
    ) -> Result<()> {
        if positions.retained.mode == FacetEmpty::Drop {
            return Ok(());
        }
        fields.insert("empty", positions.retained.mode.encode());
        let edits = &positions.retained.edits;
        if edits.is_empty() {
            return Ok(());
        }
        let levels = super::empty::Levels::new(&self.placements)?;
        let mut entries = collect_source(
            edits
                .iter()
                .map(|(key, edit)| Ok((levels.slot(key), key, edit))),
        )?;
        crate::data::source::sort_source_by(&mut entries, |a, b| a.0.cmp(&b.0))?;
        let mut panels = toml_edit::Array::new();
        for (_, key, edit) in entries {
            operation::check()?;
            let mut panel = InlineTable::new();
            panel.insert("facet", key.portable_value()?);
            if let Some(theme) = &edit.theme {
                panel.insert("theme", theme.try_encode(None)?);
            }
            if !edit.notes.is_empty() {
                let notes = collect_source(
                    edit.notes
                        .iter()
                        .map(crate::orchestrator::elements_draw::empty_notes::Note::declaration),
                )?;
                panel.insert(
                    "annotations",
                    crate::recipe::codec::try_array(&notes, None)?,
                );
            }
            panels.push(Value::from(panel));
        }
        fields.insert("empty_panels", panels.into());
        Ok(())
    }

    pub(crate) fn capture_faceted(&self, context: &mut Capture, owner: &str) -> Result<Value> {
        crate::canvas::recipe::check_descent()?;
        context.with_nested_plot(|ctx| self.capture_faceted_body(ctx, owner))
    }

    fn capture_faceted_body(&self, context: &mut Capture, owner: &str) -> Result<Value> {
        let positions = self.placements.facets.as_deref().expect("facet root");
        positions
            .validate_targets()
            .map_err(|e| e.with_prefix(owner))?;
        self.root_size.validate()?;
        let mut fields = InlineTable::new();
        fields.insert("layout", positions.layout.encode());
        for (name, keys) in [
            ("row_order", &positions.row_order),
            ("column_order", &positions.column_order),
        ] {
            if let Some(keys) = keys {
                fields.insert(name, keys.encode());
            }
        }
        fields.insert("scales", positions.scales.encode());
        self.capture_empty(positions, &mut fields)?;
        if positions.space != FacetSpace::Equal {
            fields.insert("space", positions.space.encode());
        }
        if positions.axes != FacetAxes::All {
            fields.insert("axes", positions.axes.encode());
        }
        if self.legend_policy != CanvasLegendPolicy::PerPlot {
            fields.insert("legend_policy", self.legend_policy.encode());
        }
        if self.legend_composition != LegendComposition::Combined {
            fields.insert("legend_composition", self.legend_composition.encode());
        }
        fields.insert("size", self.root_size.encode());
        if let Some(theme) = self.get_theme() {
            fields.insert("theme", theme.try_encode(None)?);
        }
        if let Some(theme) = self.get_default_theme() {
            fields.insert("default_theme", theme.try_encode(None)?);
        }
        if let Some(mapping) = &positions.mapping {
            fields.insert("map", mapping.capture(self, owner, context)?);
            return Ok(fields.into());
        }
        let mut panels = toml_edit::Array::new();
        for (ordinal, &index) in positions.authored.iter().enumerate() {
            operation::check()?;
            let cell = &positions.cells[index].cell;
            let path = format!("{owner}.panels[{ordinal}]");
            let mut panel = InlineTable::new();
            panel.insert(
                "facet",
                cell.portable_value().map_err(|e| e.with_prefix(&path))?,
            );
            let plot = self.placements.plot(index).expect("occupied facet");
            let mut child = plot.clone();
            if let Some(edits) = positions.edits.get(&index) {
                edits.strip_region_axes(&mut child)?;
                regions::capture(edits, plot, None, &path, &mut panel)?;
            }
            let plot_path = format!("{path}.plot");
            let value = context
                .owner(&format!("facet_{ordinal}"), |context| {
                    child.capture_recipe(context, &plot_path)
                })
                .map_err(|e| e.with_prefix(&format!("{path} {cell:?}")))?;
            panel.insert("plot", value);
            if let Some(edits) = positions.edits.get(&index) {
                edits.capture(plot, &mut panel);
            }
            panels.push(Value::from(panel));
        }
        fields.insert("panels", panels.into());
        Ok(fields.into())
    }
}

impl Faceted {
    fn capture(&self, scope: PlotRecipeScope) -> Result<Recipe> {
        let mut context = Capture::new();
        let value = match scope {
            PlotRecipeScope::Full => self.capture_recipe(&mut context)?,
            PlotRecipeScope::Style => super::style::capture(&self.canvas, true)?,
        };
        Recipe::from_capture("faceted", value, context)
    }

    /// Extract the native declaration and original binding requirements.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }

    /// Extract the declaration under one cancellable operation.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        self.get_recipe_with_scope_and_operation(PlotRecipeScope::Full, options)
    }

    /// Capture the requested full or visual declaration.
    pub fn get_recipe_with_scope(&self, scope: PlotRecipeScope) -> Result<Recipe> {
        self.get_recipe_with_scope_and_operation(scope, &OperationOptions::default())
    }

    /// Capture a selected declaration under one cancellable operation.
    pub fn get_recipe_with_scope_and_operation(
        &self,
        scope: PlotRecipeScope,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || self.capture(scope))
    }

    /// Write the declaration and return that same independent Recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }

    /// Extract and write the declaration under one operation.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        self.recipe_with_scope_and_operation(path, PlotRecipeScope::Full, options)
    }

    /// Write the chosen declaration and return that same independent Recipe.
    pub fn recipe_with_scope(
        &self,
        path: impl AsRef<Path>,
        scope: PlotRecipeScope,
    ) -> Result<Recipe> {
        self.recipe_with_scope_and_operation(path, scope, &OperationOptions::default())
    }

    /// Extract and atomically write a selected declaration under one operation.
    pub fn recipe_with_scope_and_operation(
        &self,
        path: impl AsRef<Path>,
        scope: PlotRecipeScope,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = self.capture(scope)?;
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }
}
