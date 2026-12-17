//! Full declarations retain acquisition order, not physical grid order.
//! Each installed layer is encoded once by the Plot codec. Ownership travels
//! with its slot, so edits, sparse slots and draw order have a single source.

use std::{collections::HashSet, path::Path};

use toml_edit::{InlineTable, Item, Value};

use super::{
    order::{self, Side},
    FacetLayout, Faceted, PanelEdits,
};
use crate::{
    builder::{recipe::Blueprint as PlotBlueprint, PlotDescription},
    data::source::collect_source,
    elements::ViewTarget,
    guides::{CanvasLegendPolicy, LegendComposition},
    layout::{FacetAxes, FacetCell, FacetKey, FacetOrder, FacetScales, FacetSpace, RootRequest},
    operation::{self, OperationOptions},
    recipe::{
        capture::Capture,
        codec::{array_items, field, invalid, Codec},
        declaration::Inputs,
        resolve::Resolver,
        schema::{self as grammar, Schema},
        Recipe,
    },
    Plot, Result, Theme,
};

const WRAP: &[grammar::Field] = &[grammar::custom("wrap", true, |ctx| {
    grammar::with(
        ctx.reference::<usize>(),
        serde_json::json!({"not":{"const":0}}),
    )
})];

impl Codec for FacetLayout {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["row", "column", "grid"]),
            grammar::record(ctx, WRAP),
        ])
    }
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
    grammar::optional::<usize>("parent_axes"),
    grammar::optional::<bool>("parent_theme"),
    grammar::custom("parent_annotations", false, |ctx| {
        grammar::with(
            ctx.reference::<Vec<usize>>(),
            serde_json::json!({"uniqueItems":true}),
        )
    }),
];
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
    grammar::optional::<CanvasLegendPolicy>("legend_policy"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::optional::<RootRequest>("size"),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<Theme>("default_theme"),
    grammar::custom("panels", true, |ctx| {
        grammar::with(
            grammar::array(grammar::record(ctx, PANEL)),
            serde_json::json!({"minItems":1}),
        )
    }),
];

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Faceted", |ctx| grammar::record(ctx, FIELDS))
}

struct Panel {
    cell: FacetCell,
    plot: PlotBlueprint,
    edits: PanelEdits,
}

pub(crate) struct Blueprint {
    layout: FacetLayout,
    rows: Option<FacetOrder>,
    columns: Option<FacetOrder>,
    scales: FacetScales,
    axes: FacetAxes,
    space: FacetSpace,
    legend_policy: CanvasLegendPolicy,
    legend_composition: LegendComposition,
    size: RootRequest,
    theme: Option<Theme>,
    default_theme: Option<Theme>,
    panels: Vec<Panel>,
}

impl Blueprint {
    pub(crate) fn read(item: &Item, fallback: Option<&str>, inputs: &mut Inputs) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        if fields
            .get("scope")
            .is_some_and(|s| s.as_str() != Some("full"))
        {
            return Err(invalid("Faceted requires full scope"));
        }
        let layout = field(fields, "layout", None)?;
        let mut seen = HashSet::new();
        let items = fields
            .get("panels")
            .ok_or_else(|| invalid("missing faceted.panels"))?;
        let panels = collect_source(array_items(items)?.enumerate().map(|(index, item)| {
            let path = format!("faceted.panels[{index}]");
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
                axes: field(panel, "parent_axes", Some(0))?,
                theme: field(panel, "parent_theme", Some(false))?,
                annotation_slots: field(panel, "parent_annotations", Some(Vec::new()))?,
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
            Ok(Panel { cell, plot, edits })
        }))?;
        if panels.is_empty() {
            return Err(invalid("faceted.panels requires at least one plot"));
        }
        let order = |name: &str, side| {
            fields
                .get(name)
                .map(|item| {
                    order::resolve(
                        layout,
                        side,
                        panels.iter().map(|panel| &panel.cell),
                        array_items(item)?.map(|key| FacetKey::decode(key, None)),
                    )
                })
                .transpose()
        };
        Ok(Self {
            layout,
            rows: order("row_order", Side::Row)?,
            columns: order("column_order", Side::Column)?,
            panels,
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
            theme: field(fields, "theme", Some(None))?,
            default_theme: field(fields, "default_theme", Some(None))?,
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<Faceted> {
        let mut owners = Vec::new();
        let plots = collect_source(self.panels.into_iter().enumerate().map(|(index, panel)| {
            let Panel { cell, plot, edits } = panel;
            let source = plot
                .build_mounted_description(resolver, Some(&cell))
                .and_then(|source| {
                    edits.validate(&source, &cell)?;
                    Ok(source)
                })
                .map_err(|e| e.with_prefix(&format!("faceted.panels[{index}] {cell:?}")))?;
            if edits.axes != 0 || edits.theme || !edits.annotation_slots.is_empty() {
                owners.push((index, edits));
            }
            Ok((
                cell,
                Plot::<crate::kind::Any>::from_recipe_description(source),
            ))
        }))?;
        let mut root = Plot::facet_series(plots, self.layout)?
            .facet_axes(self.axes)
            .facet_space(self.space)
            .legend_policy(self.legend_policy)
            .legend_composition(self.legend_composition)
            .theme(self.theme)
            .default_theme(self.default_theme);
        root.canvas.root_size = self.size;
        for (ordinal, edits) in owners {
            let index = root.positions().authored[ordinal];
            root.edit_at(index, |_, owner| *owner = edits);
        }
        if self.scales != root.scales {
            root = root.facet_scales(self.scales)?;
        }
        root.apply_orders(self.rows, self.columns)
    }
}

impl PanelEdits {
    fn validate(&self, plot: &PlotDescription, cell: &FacetCell) -> Result<()> {
        if plot.local_axis_overrides_spec()[self.child_axis_count(plot)?..]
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
        if self.axes > 0 {
            panel.insert("parent_axes", self.axes.encode());
        }
        if self.theme {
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
        if self.mapping.is_some() {
            return Err(invalid(
                "faceted.draw: a function cannot be captured as a portable panel recipe",
            ));
        }
        let positions = self.positions();
        positions.validate_targets()?;
        self.canvas.root_size.validate()?;
        let mut fields = InlineTable::new();
        fields.insert("layout", self.layout.encode());
        for (name, keys) in [
            ("row_order", &self.row_order),
            ("column_order", &self.column_order),
        ] {
            if let Some(keys) = keys {
                fields.insert(name, keys.encode());
            }
        }
        fields.insert("scales", self.scales.encode());
        if positions.space != FacetSpace::Equal {
            fields.insert("space", positions.space.encode());
        }
        if positions.axes != FacetAxes::All {
            fields.insert("axes", positions.axes.encode());
        }
        if self.canvas.legend_policy != CanvasLegendPolicy::PerPlot {
            fields.insert("legend_policy", self.canvas.legend_policy.encode());
        }
        if self.canvas.legend_composition != LegendComposition::Combined {
            fields.insert(
                "legend_composition",
                self.canvas.legend_composition.encode(),
            );
        }
        fields.insert("size", self.canvas.root_size.encode());
        if let Some(theme) = self.get_theme() {
            fields.insert("theme", theme.encode());
        }
        if let Some(theme) = self.get_default_theme() {
            fields.insert("default_theme", theme.encode());
        }
        let mut panels = toml_edit::Array::new();
        for (ordinal, &index) in positions.authored.iter().enumerate() {
            operation::check()?;
            let cell = &positions.cells[index].cell;
            let path = format!("faceted.panels[{ordinal}]");
            let mut panel = InlineTable::new();
            panel.insert(
                "facet",
                cell.portable_value().map_err(|e| e.with_prefix(&path))?,
            );
            let plot = self.canvas.placements.plot(index).expect("occupied facet");
            let plot_path = format!("{path}.plot");
            plot.validate_recipe_components(&plot_path)?;
            let value = context
                .owner(&format!("facet_{ordinal}"), |context| {
                    plot.capture_recipe(context, &plot_path)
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

    fn capture(&self) -> Result<Recipe> {
        let mut context = Capture::new();
        let value = self.capture_recipe(&mut context)?;
        Recipe::from_capture("faceted", value, context)
    }

    /// Capture the full ordered declaration and each plot's input requirements.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }
    /// Capture a full recipe under the caller's cancellation options.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        operation::run(options, || self.capture())
    }
    /// Atomically publish the full declaration and return the same recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }
    /// Capture and write a full recipe in one cancellable operation.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = self.capture()?;
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }
}
