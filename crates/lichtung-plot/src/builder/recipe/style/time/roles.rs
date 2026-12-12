//! Resolve the same ordered axis patches for live plots and unbound full recipes.
//! The portable address is the original panel selector and the actual AxisRef,
//! never a title, a layer number or an absolute index in secondary_axes.

use std::collections::{HashMap, HashSet};

use toml_edit::{Array, InlineTable, TableLike, Value};

use crate::{
    builder::{
        merge_axis_options,
        recipe::{
            self,
            overrides::{self, LocalAxisOverride},
        },
        PlotDescription,
    },
    coordinates::{time::TemporalKind, AxisOptions, AxisRef, SecondaryAxis, TimeTicks},
    elements::ViewTarget,
    layout::{AuthoredAxisSpec, FacetCell, PanelPath, PanelStep},
    recipe::{
        codec::{array_items, field, invalid, Codec},
        schema::{self as grammar, Schema},
    },
    spec::PlotKind,
    Result,
};

const FIELD: &str = "local_axis_overrides";
const ROW: &[grammar::Field] = &[
    grammar::custom("target", true, overrides::view_target_schema),
    grammar::custom("axis", true, |ctx| {
        grammar::with(
            ctx.reference::<AxisRef>(),
            serde_json::json!({
                "if": {"type":"object"}, "then":{"required":["side", "index"]}
            }),
        )
    }),
    grammar::custom("options", true, |ctx| grammar::record(ctx, OPTIONS)),
];

const OPTIONS: &[grammar::Field] = &[grammar::custom("time_generation", true, |ctx| {
    grammar::one_of([grammar::literal(false), super::schema(ctx)])
})];

pub(in super::super) fn local_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("LocalTimeStyles", |ctx| {
        let row = grammar::record(ctx, ROW);
        grammar::array(grammar::with(
            row,
            serde_json::json!({
                "if":{"properties":{"target":{"properties":{"kind":{"const":"each"}}}}},
                "then":{"properties":{
                    "axis":{"type":"object"},
                    "options":{"properties":{"time_generation":{"type":"object"}}}
                }}
            }),
        ))
    })
}

pub(in super::super) fn capture(
    source: &PlotDescription,
    primary: &mut InlineTable,
    fields: &mut InlineTable,
) -> Result<()> {
    collect(
        &source.payload.axes,
        source.secondary_axes_spec(),
        source.local_axis_overrides_spec(),
        primary,
        fields,
    )
}

pub(in super::super) fn project(
    source: &dyn TableLike,
    primary: &mut InlineTable,
    fields: &mut InlineTable,
) -> Result<()> {
    let specs = source
        .get("axes")
        .map(recipe::read_axes)
        .transpose()?
        .unwrap_or_default();
    let secondary = recipe::read_secondary_axes(source.get("secondary_axes"))?;
    let edits = overrides::read_local_axis_overrides(source)?;
    collect(&specs, &secondary, &edits, primary, fields)
}

fn collect(
    specs: &[AuthoredAxisSpec; 2],
    secondary: &[SecondaryAxis],
    edits: &[LocalAxisOverride],
    primary: &mut InlineTable,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut local = Array::new();
    for ((key, axis), spec) in [("x", AxisRef::X), ("y", AxisRef::Y)]
        .into_iter()
        .zip(specs)
    {
        if !has_time(spec.time_generation.as_ref(), &axis, edits) {
            continue;
        }
        if primary.contains_key(key) {
            return Err(invalid(format!(
                "axes.{key}: expected a temporal axis for time_generation"
            )));
        }
        let base = AxisOptions::from_authored_spec(spec, None)?;
        if let Some(value) = collect_axis(&axis, &base, edits, &mut local)? {
            let mut options = InlineTable::new();
            options.insert("time_generation", value);
            primary.insert(key, options.into());
        }
    }
    let mut indices = HashMap::new();
    for sec in secondary {
        let index = indices.entry(sec.side()).or_insert(0);
        let axis = AxisRef::secondary(sec.side(), *index);
        *index += 1;
        let base = sec.get_options();
        if !has_time(base.time_generation.as_ref(), &axis, edits) {
            continue;
        }
        if sec.is_converted() {
            return Err(invalid(format!(
                "{axis:?}: time style requires an independent secondary axis"
            )));
        }
        if let Some(value) = collect_axis(&axis, base, edits, &mut local)? {
            push_role(&mut local, &ViewTarget::Each, &axis, value)?;
        }
    }
    if !local.is_empty() {
        fields.insert(FIELD, local.into());
    }
    Ok(())
}

fn has_time(base: Option<&TimeTicks>, axis: &AxisRef, edits: &[LocalAxisOverride]) -> bool {
    base.is_some()
        || edits
            .iter()
            .any(|(_, role, opts)| role == axis && opts.time_generation.is_some())
}

fn push_role(local: &mut Array, target: &ViewTarget, axis: &AxisRef, style: Value) -> Result<()> {
    let mut row = InlineTable::new();
    row.insert("target", overrides::encode_view_target(target)?);
    row.insert("axis", axis.encode());
    let mut options = InlineTable::new();
    options.insert("time_generation", style);
    row.insert("options", options.into());
    local.push(Value::from(row));
    Ok(())
}

fn panel_facet(panel: &PanelPath) -> Option<&FacetCell> {
    panel.steps().iter().rev().find_map(|step| match step {
        PanelStep::Facet(cell) => Some(cell),
        _ => None,
    })
}

fn panels(target: &ViewTarget) -> Vec<PanelPath> {
    match target {
        ViewTarget::Each => Vec::new(),
        ViewTarget::Facet(cell) => vec![PanelPath::root().facet(cell.clone())],
        ViewTarget::Members(paths) => paths.clone(),
    }
}

fn panel_target(panel: PanelPath) -> ViewTarget {
    if let [PanelStep::Facet(cell)] = panel.steps() {
        ViewTarget::Facet(cell.clone())
    } else {
        ViewTarget::panel(panel)
    }
}

fn collect_axis(
    axis: &AxisRef,
    base: &AxisOptions,
    edits: &[LocalAxisOverride],
    local: &mut Array,
) -> Result<Option<Value>> {
    let relevant = edits.iter().filter(|(_, role, _)| role == axis);
    let resolve = |panel: &PanelPath| -> Result<Option<TimeTicks>> {
        let mut opts = base.clone();
        for (target, _, edit) in relevant.clone() {
            if target.matches_panel(panel_facet(panel), panel) {
                merge_axis_options(&mut opts, edit);
            }
        }
        if opts.temporal_exact_ticks.is_some()
            || opts.exact_ticks.is_some()
            || opts.inherited_ticks.is_some()
        {
            return Ok(None);
        }
        opts.time_generation
            .as_ref()
            .filter(|ticks| ticks.get_format().is_some() || ticks.get_zone().is_some())
            .map(|ticks| super::with_presentation(TimeTicks::automatic(), ticks))
            .transpose()
    };
    let default = resolve(&PanelPath::root())?;
    let mut seen = HashSet::new();
    for panel in relevant.clone().flat_map(|(target, _, _)| panels(target)) {
        if panel.is_root() || !seen.insert(panel.clone()) {
            continue;
        }
        let value = resolve(&panel)?;
        if value != default {
            // An exact or explicitly cleared panel opts out of the inherited
            // presentation. No positions or old text belong in this exception.
            push_role(
                local,
                &panel_target(panel),
                axis,
                value
                    .as_ref()
                    .map(super::presentation)
                    .transpose()?
                    .unwrap_or(Value::from(false)),
            )?;
        }
    }
    default.as_ref().map(super::presentation).transpose()
}

pub(in super::super) struct LocalStyle {
    axis: AxisRef,
    target: ViewTarget,
    style: Option<TimeTicks>,
}

pub(in super::super) fn read_local(
    fields: &dyn TableLike,
    kind: PlotKind,
) -> Result<Vec<LocalStyle>> {
    let Some(item) = fields.get(FIELD) else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    let mut roles = Vec::new();
    for (index, item) in array_items(item)?.enumerate() {
        let path = format!("{FIELD}[{index}]");
        let row = grammar::record_fields(item, ROW)?;
        let target = overrides::decode_view_target(
            row.get("target")
                .ok_or_else(|| invalid(format!("{path}: missing target")))?,
        )?;
        let axis: AxisRef = field(row, "axis", None)?;
        match &axis {
            AxisRef::Secondary { .. } if item["axis"].get("index").is_some() => (),
            AxisRef::X | AxisRef::Y if super::supported(kind) && target != ViewTarget::Each => (),
            _ => {
                return Err(invalid(format!(
                    "{path}: unsupported or ambiguous time axis {axis:?}"
                )))
            }
        }
        let options = grammar::record_fields(
            row.get("options")
                .ok_or_else(|| invalid(format!("{path}: missing options")))?,
            OPTIONS,
        )?;
        let value = options
            .get("time_generation")
            .ok_or_else(|| invalid(format!("{path}: missing time_generation")))?;
        let style = if value.as_bool() == Some(false) && target != ViewTarget::Each {
            None
        } else {
            Some(
                super::read(value)
                    .map_err(|err| err.with_prefix(&format!("{path}.options.time_generation")))?,
            )
        };
        let addresses = if target == ViewTarget::Each {
            vec![None]
        } else {
            panels(&target).into_iter().map(Some).collect()
        };
        for panel in addresses {
            if !seen.insert((axis.clone(), panel)) {
                return Err(invalid(format!(
                    "{path}: duplicate time style for {axis:?}"
                )));
            }
        }
        roles.push(LocalStyle {
            axis,
            target,
            style,
        });
    }
    Ok(roles)
}

fn kind_for(target: &PlotDescription, axis: &AxisRef, path: &str) -> Result<TemporalKind> {
    let kind = match axis {
        AxisRef::X | AxisRef::Y => target.temporal_axis_kind(*axis == AxisRef::X),
        AxisRef::Secondary { side, index } => {
            let address = format!("{path}: secondary_axes.{}[{index}]", side.as_str());
            let sec = target
                .get_secondary_axis_spec(axis)
                .ok_or_else(|| invalid(format!("{address}: missing secondary axis")))?;
            if sec.is_converted() {
                return Err(invalid(format!("{address}: expected an independent axis")));
            }
            return target
                .secondary_axis_temporal_kind(*side, *index)
                .ok_or_else(|| invalid(format!("{address}: expected a temporal axis")));
        }
        AxisRef::Floating(_) => None,
    };
    kind.ok_or_else(|| {
        invalid(format!(
            "{path}: target has no compatible temporal axis {axis:?}"
        ))
    })
}

pub(super) fn apply_default(
    target: &mut PlotDescription,
    axis: &AxisRef,
    style: &TimeTicks,
    path: &str,
) -> Result<()> {
    let kind = kind_for(target, axis, path)?;
    style.validate_for(kind, path)?;
    let slot = target.secondary_axis_slot(axis);
    let payload = target.payload_mut();
    let policy = match axis {
        AxisRef::X => &mut payload.axes[0].time_generation,
        AxisRef::Y => &mut payload.axes[1].time_generation,
        AxisRef::Secondary { .. } => {
            &mut payload.secondary_axes[slot.expect("validated secondary role")]
                .options_mut()
                .time_generation
        }
        AxisRef::Floating(_) => unreachable!("validated temporal role"),
    };
    *policy = Some(super::with_presentation(
        policy.take().unwrap_or_default(),
        style,
    )?);
    // A local locator shadows the default policy. Keep the locator itself
    // (including callbacks), but let it see the incoming display request.
    for (_, role, edit) in &mut payload.local_axis_overrides {
        if role == axis {
            if let Some(ticks) = edit.time_generation.take() {
                edit.time_generation = Some(super::with_presentation(ticks, style)?);
            }
        }
    }
    Ok(())
}

// Build panel edits against the receiver *before* installing a default. In
// particular, a suppressed source panel keeps the receiver's own presentation.
pub(in super::super) fn prepare_local(
    target: &PlotDescription,
    roles: Vec<LocalStyle>,
) -> Result<super::super::StyleEdit> {
    let mut patches = Vec::new();
    for (index, role) in roles.iter().enumerate() {
        let path = format!("{FIELD}[{index}].axis");
        let kind = kind_for(target, &role.axis, &path)?;
        crate::elements::overlay::validate_view_target_against_host_plot(
            target,
            &role.target,
            &path,
        )?;
        if let Some(style) = &role.style {
            style.validate_for(kind, &path)?;
        }
        for panel in panels(&role.target) {
            let facet = panel_facet(&panel);
            let policy = match &role.axis {
                AxisRef::X | AxisRef::Y => {
                    target
                        .effective_primary_axis_spec(
                            usize::from(role.axis == AxisRef::Y),
                            facet,
                            &panel,
                        )
                        .0
                        .time_generation
                }
                AxisRef::Secondary { index, .. } => target
                    .effective_secondary_axis(
                        target
                            .get_secondary_axis_spec(&role.axis)
                            .expect("validated secondary role"),
                        *index,
                        facet,
                        &panel,
                    )?
                    .get_options()
                    .time_generation
                    .clone(),
                AxisRef::Floating(_) => unreachable!("validated temporal role"),
            };
            let time_generation = match &role.style {
                Some(style) => Some(super::with_presentation(policy.unwrap_or_default(), style)?),
                None => policy,
            };
            let mut options = AxisOptions {
                time_generation,
                ..AxisOptions::default()
            };
            options.patch.time_generation_clear = options.time_generation.is_none();
            patches.push((panel, role.axis.clone(), options));
        }
    }
    Ok(Box::new(move |target| {
        for (index, role) in roles.iter().enumerate() {
            if let (ViewTarget::Each, Some(style)) = (&role.target, &role.style) {
                apply_default(target, &role.axis, style, &format!("{FIELD}[{index}].axis"))?;
            }
        }
        let edits = &mut target.payload_mut().local_axis_overrides;
        for (panel, axis, patch) in patches {
            let last = edits.iter_mut().rev().find(|(selector, role, opts)| {
                *role == axis
                    && (opts.time_generation.is_some() || opts.patch.time_generation_clear)
                    && selector.matches_panel(panel_facet(&panel), &panel)
            });
            let selector = panel_target(panel);
            // Replace an existing single-panel request in place. A broader
            // request must stay intact for the other panels it addresses.
            if let Some((_, _, edit)) = last.filter(|(prev, _, _)| *prev == selector) {
                merge_axis_options(edit, &patch);
            } else {
                edits.push((selector, axis, patch));
            }
        }
        Ok(())
    }))
}
