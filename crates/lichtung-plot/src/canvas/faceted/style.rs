//! Independent series retain scientific owner identities, never grid coordinates.
use std::{collections::HashSet, sync::Arc};

use toml_edit::{Array, InlineTable, Item, Value};

use super::{Canvas, FacetCell, Faceted};
use crate::{
    builder::recipe::style::{self as plot, PlotStyle},
    guides::{CanvasLegendPolicy, LegendComposition},
    operation::{self, OperationOptions},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
        style::{copy_fields, effective_theme, is_style, project_existing_style, style_theme},
        StyleSource,
    },
    Result, Theme,
};

const PANEL: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    grammar::custom("plot", true, |ctx| plot::schema(ctx, false)),
];

const EMPTY: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    grammar::mandatory::<Theme>("theme"),
];

const FIELDS: &[grammar::Field] = &[
    grammar::custom("scope", true, |_| grammar::literal("style")),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<CanvasLegendPolicy>("legend_policy"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::custom("panels", true, |ctx| {
        grammar::with(
            grammar::array(grammar::record(ctx, PANEL)),
            serde_json::json!({"minItems":1}),
        )
    }),
    grammar::custom("empty_panels", false, |ctx| {
        grammar::array(grammar::record(ctx, EMPTY))
    }),
];

pub(crate) fn schema(ctx: &mut Schema, root: bool) -> serde_json::Value {
    ctx.named(
        if root {
            "FacetedStyleRoot"
        } else {
            "FacetedStyleChild"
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

pub(crate) struct FacetedStyle {
    theme: Option<Arc<Theme>>,
    policy: CanvasLegendPolicy,
    composition: LegendComposition,
    panels: Vec<(FacetCell, PlotStyle)>,
    empty: Vec<(FacetCell, Theme)>,
}

const MAPPED: &str = "Faceted.map: dynamic draws cannot be projected as independent panel styles";
const REGIONS: &str = "Faceted regions require mounted style declarations";
const NOTES: &str = "Faceted empty panel annotations cannot be projected reliably";

fn series(canvas: &Canvas) -> Result<&super::FacetPositions> {
    let positions = canvas
        .placements
        .facets
        .as_deref()
        .ok_or_else(|| invalid("expected a Faceted series"))?;
    if positions.mapping.is_some() {
        return Err(invalid(MAPPED));
    }
    positions.validate_targets()?;
    if positions
        .edits
        .values()
        .any(|edit| !edit.regions.is_empty())
    {
        return Err(invalid(REGIONS));
    }
    Ok(positions)
}

impl FacetedStyle {
    pub(crate) fn read(item: &Item, path: &str, root: bool) -> Result<Self> {
        crate::canvas::recipe::check_descent()?;
        let fields = grammar::record_fields(item, FIELDS)?;
        if !is_style(item) {
            return Err(invalid(format!("{path}: expected Faceted style scope")));
        }
        let theme = style_theme(fields, root)?;
        let mut seen = HashSet::new();
        let mut panels = Vec::new();
        let mut grid = None;
        for (i, panel) in array_items(
            fields
                .get("panels")
                .ok_or_else(|| invalid("missing Faceted style panels"))?,
        )?
        .enumerate()
        {
            operation::check()?;
            let fields = grammar::record_fields(panel, PANEL)?;
            let key: FacetCell = field(fields, "facet", None)?;
            let crossed = key.grid_levels().is_some();
            if grid.replace(crossed).is_some_and(|old| old != crossed)
                || !seen.insert(key.try_copy()?)
            {
                return Err(invalid(format!(
                    "{path}.panels[{i}]: duplicate or incompatible facet {key:?}"
                )));
            }
            let plot = fields
                .get("plot")
                .ok_or_else(|| invalid("missing facet plot style"))?;
            panels.push((
                key,
                PlotStyle::read(plot, &format!("{path}.panels[{i}].plot"), false)?,
            ));
        }
        if panels.is_empty() {
            return Err(invalid("Faceted style requires occupied panels"));
        }
        let mut empty = Vec::new();
        if let Some(items) = fields.get("empty_panels") {
            let mut rows = HashSet::new();
            let mut columns = HashSet::new();
            for (key, _) in &panels {
                if let Some((r, c)) = key.grid_levels() {
                    rows.insert(r);
                    columns.insert(c);
                }
            }
            for item in array_items(items)? {
                operation::check()?;
                let fields = grammar::record_fields(item, EMPTY)?;
                let key: FacetCell = field(fields, "facet", None)?;
                if !key
                    .grid_levels()
                    .is_some_and(|(r, c)| rows.contains(r) && columns.contains(c))
                    || !seen.insert(key.try_copy()?)
                {
                    return Err(invalid(format!(
                        "{path}.empty_panels: invalid crossing {key:?}"
                    )));
                }
                empty.push((key, field(fields, "theme", None)?));
            }
        }
        Ok(Self {
            theme,
            panels,
            empty,
            policy: field(fields, "legend_policy", Some(CanvasLegendPolicy::PerPlot))?,
            composition: field(
                fields,
                "legend_composition",
                Some(LegendComposition::Combined),
            )?,
        })
    }

    pub(crate) fn apply(self, canvas: &mut Canvas) -> Result<()> {
        crate::canvas::recipe::check_descent()?;
        let positions = series(canvas)?;
        if positions.authored.len() != self.panels.len() {
            return Err(invalid("Faceted style requires matching occupied keys"));
        }
        let edit_empty = !self.empty.is_empty() || !positions.retained.edits.is_empty();
        let placements = Arc::make_mut(&mut canvas.placements);
        for (key, style) in self.panels {
            operation::check()?;
            let index = *placements
                .facets
                .as_ref()
                .expect("series")
                .slots
                .get(&key)
                .ok_or_else(|| invalid(format!("missing Faceted style key {key:?}")))?;
            style
                .apply_mounted(
                    placements.plot_mut(index).expect("occupied facet"),
                    Some(&key),
                )
                .map_err(|e| e.with_prefix(&format!("facet {key:?}")))?;
        }
        if edit_empty {
            let retained = &mut Arc::make_mut(placements.facets.as_mut().expect("series")).retained;
            if !self.empty.is_empty() && retained.mode != crate::layout::FacetEmpty::Keep {
                return Err(invalid("Faceted style requires retained empty crossings"));
            }
            // Keep the target's occurrence identity and notes when a theme changes.
            for edit in retained.edits.values_mut() {
                edit.theme = None;
            }
            for (key, theme) in self.empty {
                operation::check()?;
                retained.edit(key, |edit| {
                    edit.theme = Some(Arc::new(theme));
                    Ok(())
                })?;
            }
            retained
                .edits
                .retain(|_, edit| edit.theme.is_some() || !edit.notes.is_empty());
        }
        canvas.theme = self.theme;
        canvas.legend_policy = self.policy;
        canvas.legend_composition = self.composition;
        Ok(())
    }
}

pub(crate) fn capture(canvas: &Canvas, root: bool) -> Result<Value> {
    crate::canvas::recipe::check_descent()?;
    let positions = series(canvas)?;
    let mut fields = InlineTable::new();
    fields.insert("scope", "style".into());
    let fallback = Theme::publication();
    let theme = if root {
        Some(
            canvas
                .get_theme()
                .or(canvas.get_default_theme())
                .unwrap_or(&fallback),
        )
    } else {
        canvas.get_theme()
    };
    if let Some(theme) = theme {
        fields.insert("theme", theme.try_encode(None)?);
    }
    fields.insert("legend_policy", canvas.legend_policy.encode());
    fields.insert("legend_composition", canvas.legend_composition.encode());
    if positions
        .retained
        .edits
        .values()
        .any(|edit| !edit.notes.is_empty())
    {
        return Err(invalid(NOTES));
    }
    canvas.capture_empty(positions, &mut fields)?;
    fields.remove("empty");
    let mut panels = Array::new();
    for &index in &positions.authored {
        operation::check()?;
        let key = &positions.cells[index].cell;
        let mut panel = InlineTable::new();
        panel.insert("facet", key.portable_value()?);
        let plot = canvas.placements.plot(index).expect("occupied facet");
        panel.insert(
            "plot",
            plot.capture_style(false)
                .map_err(|e| e.with_prefix(&format!("facet {key:?}")))?,
        );
        panels.push(Value::from(panel));
    }
    fields.insert("panels", panels.into());
    Ok(fields.into())
}

pub(crate) fn project(item: &Item, parent: Option<&Theme>, root: bool) -> Result<Value> {
    crate::canvas::recipe::check_descent()?;
    if is_style(item) {
        return Ok(project_existing_style(item, parent, root)?.into());
    }
    let source = item
        .as_table_like()
        .ok_or_else(|| invalid("expected Faceted declaration"))?;
    let mut fields = InlineTable::new();
    fields.insert("scope", "style".into());
    copy_fields(
        source,
        &mut fields,
        &["legend_policy", "legend_composition", "theme"],
    )?;
    if root {
        fields.insert("theme", effective_theme(source, parent)?.try_encode(None)?);
    }
    if let Some(items) = source.get("empty_panels") {
        for item in array_items(items)? {
            if item.get("annotations").is_some() {
                return Err(invalid(NOTES));
            }
        }
        copy_fields(source, &mut fields, &["empty_panels"])?;
    }
    let mut panels = Array::new();
    for panel in array_items(source.get("panels").ok_or_else(|| invalid(MAPPED))?)? {
        operation::check()?;
        let mut entry = InlineTable::new();
        let key = FacetCell::decode(
            panel.get("facet").ok_or_else(|| invalid("missing facet"))?,
            None,
        )?;
        entry.insert("facet", key.portable_value()?);
        entry.insert(
            "plot",
            project_panel(panel, None, false)
                .map_err(|e| e.with_prefix(&format!("facet {key:?}")))?,
        );
        panels.push(Value::from(entry));
    }
    fields.insert("panels", panels.into());
    Ok(fields.into())
}

fn project_panel(panel: &Item, parent: Option<&Theme>, root: bool) -> Result<Value> {
    if panel.get("regions").is_some() {
        return Err(invalid(REGIONS));
    }
    plot::project(
        panel
            .get("plot")
            .ok_or_else(|| invalid("missing facet plot"))?,
        parent,
        root,
    )
}

pub(crate) fn select(item: &Item, key: &FacetCell, parent: Option<&Theme>) -> Result<Value> {
    let fields = item
        .as_table_like()
        .ok_or_else(|| invalid("expected Faceted declaration"))?;
    let theme = effective_theme(fields, parent)?;
    for panel in array_items(fields.get("panels").ok_or_else(|| invalid(MAPPED))?)? {
        operation::check()?;
        if FacetCell::decode(
            panel.get("facet").ok_or_else(|| invalid("missing facet"))?,
            None,
        )? == *key
        {
            return project_panel(panel, Some(&theme), true);
        }
    }
    Err(invalid(format!("missing occupied facet {key:?}")))
}

impl Faceted {
    /// Borrow installed legend and rail declarations for binding callback ownership.
    #[doc(hidden)]
    #[must_use]
    pub fn mounted_guides(
        &self,
        path: &crate::layout::PanelPath,
    ) -> Option<(
        &crate::guides::LegendContent,
        crate::layout::PlotComponents<'_>,
    )> {
        let (content, components) = self.canvas.mounted_guides(path)?;
        Some((content, components?))
    }

    /// Apply a complete series style by original key.
    pub fn apply_style<'a>(self, source: impl Into<StyleSource<'a>>) -> Result<Self> {
        self.apply_style_with_operation(source, &OperationOptions::default())
    }

    /// Apply a key-matched visual declaration under one cancellable operation.
    pub fn apply_style_with_operation<'a>(
        mut self,
        source: impl Into<StyleSource<'a>>,
        options: &OperationOptions,
    ) -> Result<Self> {
        operation::run(options, || {
            source.into().with_recipe(|recipe| {
                recipe
                    .read_style("faceted", FacetedStyle::read)?
                    .apply(&mut self.canvas)
            })?;
            self.canvas.check_recipe_science()?;
            operation::checkpoint()?;
            Ok(self)
        })
    }
}
