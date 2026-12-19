//! Styles of facet-owned physical axes and keyed regional controls.
use crate::builder::recipe::mounted::ThemeEdit;
use std::{collections::HashSet, sync::Arc};
use toml_edit::{Array, InlineTable, TableLike, Value};

use super::super::{controls::region_mut, Canvas, Controls, FacetCell, Faceted};
use crate::{
    builder::{
        recipe::{overrides, style::time},
        PlotDescription,
    },
    coordinates::{AxisOptions, AxisRef, TimeTicks},
    layout::{PanelPath, PanelStep},
    numeric::format::NumericFormatStyle,
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
        style::{copy_fields, ProseStyle},
    },
    NumericFormat, Result, Theme,
};

const AXIS: &[grammar::Field] = &[
    grammar::mandatory::<AxisRef>("axis"),
    grammar::optional::<ProseStyle>("label"),
    grammar::optional::<ProseStyle>("tick_label"),
    grammar::optional::<bool>("visible"),
    grammar::custom("format", false, NumericFormat::style_schema),
    grammar::custom("minor_format", false, NumericFormat::style_schema),
    grammar::custom("time", false, time::schema),
];
pub(in crate::canvas::faceted) const AXES: grammar::Field = grammar::custom("axes", false, |ctx| {
    grammar::array(grammar::record(ctx, AXIS))
});
pub(in crate::canvas::faceted) const OVERRIDES: grammar::Field =
    grammar::custom("element_overrides", false, |ctx| {
        overrides::element_overrides_schema(ctx, true)
    });
const REGION: &[grammar::Field] = &[
    grammar::custom("panel", true, |ctx| {
        grammar::with(
            ctx.reference::<PanelPath>(),
            serde_json::json!({"minItems":1,"maxItems":1,"items":{"oneOf":[{"required":["matrix"]},{"required":["marginal"]}]}}),
        )
    }),
    grammar::optional::<Option<Theme>>("theme"),
    AXES,
    OVERRIDES,
];
pub(in crate::canvas::faceted) const REGIONS: grammar::Field =
    grammar::custom("regions", false, |ctx: &mut Schema| {
        grammar::array(grammar::record(ctx, REGION))
    });

pub(in crate::canvas::faceted) struct AxisStyle {
    axis: AxisRef,
    label: Option<ProseStyle>,
    ticks: Option<ProseStyle>,
    visible: Option<bool>,
    format: Option<NumericFormatStyle>,
    minor: Option<NumericFormatStyle>,
    time: Option<TimeTicks>,
}

fn capture_axis(axis: &AxisRef, opts: &AxisOptions) -> Result<Option<Value>> {
    let mut fields = InlineTable::new();
    if opts.patch.visible {
        fields.insert("visible", opts.visible.encode());
    }
    if let Some(text) = &opts.label {
        fields.insert("label", ProseStyle::capture(text)?.try_encode(None)?);
    }
    let mut common = None;
    for label in opts.display_labels().filter(|label| !label.empty_tick()) {
        let appearance = ProseStyle::capture(label)?;
        if common.as_ref().is_some_and(|old| old != &appearance) {
            return Err(invalid(
                "different tick styles have no shared facet axis role",
            ));
        }
        common = Some(appearance);
    }
    if let Some(style) = common.filter(|s| !s.is_empty()) {
        fields.insert("tick_label", style.try_encode(None)?);
    }
    for (key, fmt) in [
        ("format", &opts.format),
        ("minor_format", &opts.minor_ticks.format),
    ] {
        if let Some(fmt) = fmt {
            fields.insert(key, fmt.style_recipe_value(false)?);
        }
    }
    if let Some(ticks) = &opts.time_generation {
        if ticks.get_format().is_some() || ticks.get_zone().is_some() {
            fields.insert(
                "time",
                time::presentation(&time::with_presentation(TimeTicks::automatic(), ticks)?)?,
            );
        }
    }
    if fields.is_empty() {
        return Ok(None);
    }
    fields.insert("axis", axis.encode());
    Ok(Some(fields.into()))
}

pub(in crate::canvas::faceted) fn project_axes(
    source: &dyn TableLike,
    key: &str,
    out: &mut InlineTable,
) -> Result<()> {
    let Some(items) = source.get(key) else {
        return Ok(());
    };
    let mut entries = Array::new();
    for row in array_items(items)? {
        let axis = AxisRef::decode(
            row.get("axis")
                .ok_or_else(|| invalid("missing mounted axis"))?,
            None,
        )?;
        let opts = overrides::decode_axis_options_portable(
            row.get("options")
                .ok_or_else(|| invalid("missing mounted options"))?,
        )?;
        if let Some(value) = capture_axis(&axis, &opts)? {
            entries.push(value);
        }
    }
    if !entries.is_empty() {
        out.insert("axes", entries.into());
    }
    Ok(())
}

pub(in crate::canvas::faceted) fn axes(fields: &dyn TableLike) -> Result<Vec<AxisStyle>> {
    let mut requests = Vec::new();
    if let Some(rows) = fields.get("axes") {
        for row in array_items(rows)? {
            let fields = grammar::record_fields(row, AXIS)?;
            let axis = field(fields, "axis", None)?;
            if fields.len() == 1 || requests.iter().any(|a: &AxisStyle| a.axis == axis) {
                return Err(invalid("empty or duplicate mounted axis style"));
            }
            requests.push(AxisStyle {
                axis,
                label: fields
                    .get("label")
                    .map(|v| ProseStyle::decode(v, None))
                    .transpose()?,
                ticks: fields
                    .get("tick_label")
                    .map(|v| ProseStyle::decode(v, None))
                    .transpose()?,
                visible: field(fields, "visible", Some(None))?,
                format: fields
                    .get("format")
                    .map(NumericFormat::from_style_value)
                    .transpose()?,
                minor: fields
                    .get("minor_format")
                    .map(NumericFormat::from_style_value)
                    .transpose()?,
                time: fields.get("time").map(time::read).transpose()?,
            });
        }
    }
    Ok(requests)
}

pub(in crate::canvas::faceted) fn apply_axes(
    styles: Vec<AxisStyle>,
    plot: &mut PlotDescription,
    controls: &Controls,
) -> Result<()> {
    let start = controls.child_axis_count(plot)?;
    for request in styles {
        let mut matches = plot.payload_mut().local_axis_overrides[start..]
            .iter_mut()
            .filter(|(_, a, _)| *a == request.axis);
        let (_, _, opts) = matches
            .next()
            .ok_or_else(|| invalid(format!("missing mounted axis {:?}", request.axis)))?;
        if matches.next().is_some() {
            return Err(invalid("ambiguous mounted axis style"));
        }
        if let Some(v) = request.visible {
            opts.visible = v;
            opts.patch.visible = true;
        }
        if let Some(style) = request.label {
            style.apply(
                opts.label
                    .as_mut()
                    .ok_or_else(|| invalid("missing mounted axis title"))?,
                "label",
            )?;
        }
        if let Some(style) = request.ticks {
            let mut found = false;
            for text in opts
                .inherited_ticks
                .iter_mut()
                .flatten()
                .map(|t| &mut t.label)
                .chain(
                    opts.temporal_exact_ticks
                        .iter_mut()
                        .flatten()
                        .map(|t| &mut t.label),
                )
                .filter(|t| !t.empty_tick())
            {
                style.apply(text, "tick_label")?;
                found = true;
            }
            if !found {
                return Err(invalid("missing mounted tick label"));
            }
        }
        if let Some(fmt) = request.format {
            opts.format =
                NumericFormat::apply_recipe_style(Some(fmt), opts.format.as_deref())?.map(Arc::new);
            opts.patch.format_clear = false;
        }
        if let Some(fmt) = request.minor {
            opts.minor_ticks.format =
                NumericFormat::apply_recipe_style(Some(fmt), opts.minor_ticks.format.as_deref())?
                    .map(Arc::new);
            opts.patch.minor_format_clear = false;
        }
        if let Some(style) = request.time {
            let target = opts
                .time_generation
                .take()
                .ok_or_else(|| invalid("missing mounted temporal axis policy"))?;
            opts.time_generation = Some(time::with_presentation(target, &style)?);
        }
    }
    Ok(())
}

pub(in crate::canvas::faceted) struct Region {
    pub(in crate::canvas::faceted) panel: PanelPath,
    theme: ThemeEdit,
    axes: Vec<AxisStyle>,
    pub(in crate::canvas::faceted) edits: Vec<overrides::PortableOverrideEntry>,
}

pub(in crate::canvas::faceted) fn read(fields: &dyn TableLike) -> Result<Vec<Region>> {
    let mut regions = Vec::new();
    let mut seen = HashSet::new();
    if let Some(items) = fields.get("regions") {
        for row in array_items(items)? {
            let row = grammar::record_fields(row, REGION)?;
            let panel: PanelPath = field(row, "panel", None)?;
            if !matches!(
                panel.steps(),
                [PanelStep::Matrix(..) | PanelStep::Marginal(_)]
            ) || !seen.insert(panel.clone())
                || row.len() == 1
            {
                return Err(invalid(format!(
                    "invalid or duplicate facet region {panel:?}"
                )));
            }
            regions.push(Region {
                panel,
                axes: axes(row)?,
                theme: row
                    .get("theme")
                    .map(|v| {
                        Option::<Theme>::decode(v, None)
                            .map(|theme| ThemeEdit::Set(theme.map(Arc::new)))
                    })
                    .transpose()?
                    .unwrap_or_default(),
                edits: row
                    .get("element_overrides")
                    .map(|v| overrides::decode_element_overrides(v, true))
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
    }
    Ok(regions)
}

pub(in crate::canvas::faceted) fn project(
    source: &dyn TableLike,
    out: &mut InlineTable,
) -> Result<()> {
    let Some(items) = source.get("regions") else {
        return Ok(());
    };
    let mut regions = Array::new();
    for item in array_items(items)? {
        let row = item
            .as_table_like()
            .ok_or_else(|| invalid("expected a mounted region"))?;
        let mut fields = InlineTable::new();
        copy_fields(row, &mut fields, &["theme"])?;
        project_axes(row, "local_axis_overrides", &mut fields)?;
        if let Some(value) = overrides::project_style_overrides_from_source(row)? {
            fields.insert("element_overrides", value);
        }
        if !fields.is_empty() {
            copy_fields(row, &mut fields, &["panel"])?;
            regions.push(Value::from(fields));
        }
    }
    if !regions.is_empty() {
        out.insert("regions", regions.into());
    }
    Ok(())
}

pub(in crate::canvas::faceted) fn apply(
    regions: Vec<Region>,
    canvas: &mut Canvas,
    index: usize,
    key: &FacetCell,
) -> Result<()> {
    for region in regions {
        let (plot, owner) = Arc::make_mut(&mut canvas.placements).facet_edit(index);
        let child = region_mut(plot, &region.panel)?;
        let controls = &mut owner
            .regions
            .entry(region.panel.clone())
            .or_default()
            .controls;
        if let ThemeEdit::Set(theme) = region.theme {
            controls.set_theme(child, theme);
        }
        apply_axes(region.axes, child, controls)?;
        if !region.edits.is_empty() {
            let target = PanelPath::root()
                .facet(key.try_copy()?)
                .prefixed(&region.panel);
            let root = Faceted {
                canvas: canvas.clone(),
            };
            *canvas = crate::recipe::style::with_style_resolver(|resolver| {
                overrides::apply_mount_edits(
                    root,
                    &target,
                    region.edits,
                    resolver,
                    Faceted::elements,
                    |root, r, edit| root.edit_elements([r], [edit]),
                )
            })?
            .canvas;
        }
    }
    Ok(())
}
