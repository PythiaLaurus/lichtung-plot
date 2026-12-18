//! Axis-owned text slots. Only a primary exact list owns rich tick text;
//! AxisOptions owns a title and the explanations of its numeric formats.
use std::sync::Arc;

use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    builder::recipe::overrides::{self, LocalAxisOverride},
    coordinates::{AxisOptions, AxisRef, FloatingAxis, SecondaryAxis},
    elements::ViewTarget,
    layout::AuthoredAxisSpec,
    recipe::{
        codec::{array_items, choice, field, invalid, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
    },
    NumericFormat, Result, Text,
};

use super::{PlotDescription, ProseStyle, StyleEdit};

fn capture_ticks(spec: &AuthoredAxisSpec, primary: &mut InlineTable, key: &str) -> Result<()> {
    let mut common = None;
    for (index, label) in spec.exact_labels().enumerate() {
        if label.empty_tick() {
            continue;
        }
        let path = format!("axes.{key}.ticks[{index}].label");
        let style = ProseStyle::capture(label).map_err(|e| e.with_prefix(&path))?;
        if common.as_ref().is_some_and(|prev| prev != &style) {
            return Err(invalid(format!(
                "{path}: different exact tick appearances have no stable per-tick role"
            )));
        }
        common = Some(style);
    }
    if let Some(style) = common.filter(|style| !style.is_empty()) {
        primary
            .entry(key)
            .or_insert_with(|| InlineTable::new().into())
            .as_inline_table_mut()
            .expect("axis presentation table")
            .insert("tick_label", style.try_encode(None)?);
    }
    Ok(())
}

pub(super) fn apply_ticks(
    axis: &mut AuthoredAxisSpec,
    style: &ProseStyle,
    layout: Option<&crate::text::TextLayout>,
    key: &str,
) -> Result<()> {
    let mut found = false;
    for (index, label) in axis.exact_labels_mut().enumerate() {
        if !label.empty_tick() {
            style.apply_with_fallback(
                label,
                &format!("axes.{key}.tick_label: ticks[{index}].label"),
                layout,
            )?;
            found = true;
        }
    }
    if !found {
        return Err(invalid(format!(
            "axes.{key}.tick_label: missing nonempty exact tick labels"
        )));
    }
    Ok(())
}

pub(super) const FIELD: &str = "axis_text";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AxisTextRole {
    Label,
    Explanation,
    MinorExplanation,
}
choice!(AxisTextRole {Label=>"label",Explanation=>"explanation",MinorExplanation=>"minor_explanation"});

impl AxisTextRole {
    fn slot(self, options: &AxisOptions) -> Option<&Text> {
        let format = match self {
            Self::Label => return options.label.as_ref(),
            Self::Explanation => options.format.as_deref(),
            Self::MinorExplanation => options.minor_ticks.format.as_deref(),
        };
        format.map(NumericFormat::explanation_slot)
    }

    fn slot_mut(self, options: &mut AxisOptions) -> Option<&mut Text> {
        let format = match self {
            Self::Label => return options.label.as_mut(),
            Self::Explanation => options.format.as_mut(),
            Self::MinorExplanation => options.minor_ticks.format.as_mut(),
        };
        format.map(|f| Arc::make_mut(f).explanation_slot_mut())
    }

    fn declared(self, opts: &AxisOptions) -> bool {
        self.slot(opts).is_some()
            || match self {
                Self::Label => opts.patch.label,
                Self::Explanation => opts.patch.format_clear,
                Self::MinorExplanation => opts.patch.minor_format_clear,
            }
    }
}

const ROW: &[grammar::Field] = &[
    grammar::mandatory::<AxisRef>("axis"),
    grammar::optional::<bool>("converted"),
    grammar::custom("target", false, overrides::view_target_schema),
    grammar::mandatory::<AxisTextRole>("role"),
    grammar::mandatory::<ProseStyle>("appearance"),
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("AxisTextStyles", |ctx| {
        grammar::array(grammar::with(
            grammar::record(ctx, ROW),
            serde_json::json!({
                "allOf":[
                    {"if":{"properties":{"axis":{"type":"object","required":["side"]}}},
                     "then":{"required":["converted"],"properties":{"axis":{"required":["index"]}}},
                     "else":{"not":{"required":["converted"]}}},
                    {"if":{"properties":{"axis":{"type":"string"}}},"then":{"required":["target"]}}
                ]
            }),
        ))
    })
}

fn same_target(left: &ViewTarget, right: &ViewTarget) -> bool {
    match (left, right) {
        (ViewTarget::Members(a), ViewTarget::Members(b)) => {
            a.iter().all(|p| b.contains(p)) && b.iter().all(|p| a.contains(p))
        }
        _ => left == right,
    }
}

pub(super) fn masked(edits: &[LocalAxisOverride], axis: &AxisRef) -> bool {
    edits.iter().any(|(target, role, opts)| {
        role == axis
            && *target == ViewTarget::Each
            && (opts.patch.exact_ticks_clear
                || opts.exact_ticks.is_some()
                || opts.has_display_ticks())
    })
}

pub(super) fn capture(
    specs: &[AuthoredAxisSpec; 2],
    secondary: &[(AxisRef, &SecondaryAxis)],
    floating: &[FloatingAxis],
    edits: &[LocalAxisOverride],
    primary: &mut InlineTable,
    fields: &mut InlineTable,
) -> Result<()> {
    for ((key, axis), spec) in [("x", AxisRef::X), ("y", AxisRef::Y)]
        .into_iter()
        .zip(specs)
    {
        if spec.has_exact() && !masked(edits, &axis) {
            capture_ticks(spec, primary, key)?;
        }
    }
    let mut rows = Array::new();
    let mut push = |axis: Option<&AxisRef>,
                    target: Option<&ViewTarget>,
                    opts: &AxisOptions,
                    later: &[LocalAxisOverride],
                    path: &str|
     -> Result<()> {
        for role in [
            AxisTextRole::Label,
            AxisTextRole::Explanation,
            AxisTextRole::MinorExplanation,
        ] {
            let Some(text) = role.slot(opts) else {
                continue;
            };
            if role == AxisTextRole::Explanation
                && (opts.exact_ticks.is_some() || opts.has_display_ticks())
            {
                continue;
            }
            if later.iter().any(|(t, a, o)| {
                Some(a) == axis && target.is_some_and(|v| same_target(t, v)) && role.declared(o)
            }) {
                continue;
            }
            let style = ProseStyle::capture(text)
                .map_err(|e| e.with_prefix(&format!("{path}.{role:?}")))?;
            if style.is_empty() {
                continue;
            }
            let axis = axis.ok_or_else(|| {
                invalid(format!(
                    "{path}.{role:?}: floating axis style requires a name"
                ))
            })?;
            let mut row = InlineTable::new();
            row.insert("axis", axis.encode());
            if matches!(axis, AxisRef::Secondary { .. }) {
                let (_, sec) = secondary
                    .iter()
                    .find(|(role, _)| role == axis)
                    .ok_or_else(|| invalid(format!("{path}: missing {axis:?}")))?;
                row.insert("converted", sec.is_converted().into());
            }
            if let Some(target) = target {
                row.insert("target", overrides::encode_view_target(target)?);
            }
            row.insert("role", role.encode());
            row.insert("appearance", style.try_encode(None)?);
            rows.push(Value::from(row));
        }
        Ok(())
    };
    for (axis, sec) in secondary {
        push(
            Some(axis),
            None,
            sec.get_options(),
            &[],
            &format!("secondary_axes[{axis:?}]"),
        )?;
    }
    for (i, fa) in floating.iter().enumerate() {
        let axis = fa
            .name
            .as_ref()
            .filter(|n| !n.is_empty())
            .map(AxisRef::floating);
        push(
            axis.as_ref(),
            None,
            &fa.options,
            &[],
            &format!("floating_axes[{i}]"),
        )?;
    }
    for (i, (target, axis, opts)) in edits.iter().enumerate() {
        push(
            Some(axis),
            Some(target),
            opts,
            &edits[i + 1..],
            &format!("local_axis_overrides[{i}].options"),
        )?;
    }
    if !rows.is_empty() {
        fields.insert(FIELD, rows.into());
    }
    Ok(())
}

struct Request {
    axis: AxisRef,
    converted: Option<bool>,
    target: Option<ViewTarget>,
    role: AxisTextRole,
    appearance: ProseStyle,
}

impl Request {
    fn decode(item: &Item) -> Result<Self> {
        let row = grammar::record_fields(item, ROW)?;
        let axis = field(row, "axis", None)?;
        let converted = row
            .get("converted")
            .map(|i| bool::decode(i, None))
            .transpose()?;
        let target = row
            .get("target")
            .map(overrides::decode_view_target)
            .transpose()?;
        if matches!(axis, AxisRef::Secondary { .. }) != converted.is_some()
            || matches!(axis, AxisRef::Secondary { .. }) && item["axis"].get("index").is_none()
        {
            return Err(invalid(
                "secondary axis requires side, index and converted mode",
            ));
        }
        if matches!(axis, AxisRef::X | AxisRef::Y) && target.is_none() {
            return Err(invalid("primary axis options require a local target"));
        }
        Ok(Self {
            axis,
            converted,
            target,
            role: field(row, "role", None)?,
            appearance: field(row, "appearance", None)?,
        })
    }

    fn same_slot(&self, other: &Self) -> bool {
        self.role == other.role
            && self.axis == other.axis
            && match (&self.target, &other.target) {
                (Some(a), Some(b)) => same_target(a, b),
                (None, None) => true,
                _ => false,
            }
    }

    fn apply(self, plot: &mut PlotDescription, path: &str) -> Result<()> {
        let path = format!("{path}.{:?}.{:?}", self.axis, self.role);
        let slot = plot.secondary_axis_slot(&self.axis);
        if let Some(converted) = self.converted {
            if slot.is_none_or(|i| plot.secondary_axes_spec()[i].is_converted() != converted) {
                return Err(invalid(format!(
                    "{path}: missing secondary axis or incompatible mode"
                )));
            }
        }
        let options = if let Some(target) = &self.target {
            crate::elements::overlay::validate_view_target_against_host_plot(plot, target, &path)?;
            plot.payload_mut()
                .local_axis_overrides
                .iter_mut()
                .rev()
                .find(|(t, a, opts)| {
                    a == &self.axis && same_target(t, target) && self.role.declared(opts)
                })
                .map(|(_, _, opts)| opts)
        } else if let Some(i) = slot {
            Some(plot.payload_mut().secondary_axes[i].options_mut())
        } else if let AxisRef::Floating(name) = &self.axis {
            plot.payload_mut()
                .floating_axes
                .iter_mut()
                .find(|fa| fa.name.as_ref() == Some(name))
                .map(|fa| &mut fa.options)
        } else {
            None
        };
        let text = options
            .and_then(|opts| self.role.slot_mut(opts))
            .ok_or_else(|| invalid(format!("{path}: missing matching axis text slot")))?;
        self.appearance.apply(text, &path)
    }
}

pub(super) fn read(fields: &dyn TableLike) -> Result<StyleEdit> {
    let mut requests = Vec::new();
    if let Some(rows) = fields.get(FIELD) {
        for (index, item) in array_items(rows)?.enumerate() {
            let path = format!("{FIELD}[{index}]");
            let request = Request::decode(item).map_err(|e| e.with_prefix(&path))?;
            if requests.iter().any(|prev| request.same_slot(prev)) {
                return Err(invalid(format!("{path}: duplicate axis text role")));
            }
            requests.push(request);
        }
    }
    Ok(Box::new(move |plot| {
        for (index, request) in requests.into_iter().enumerate() {
            request.apply(plot, &format!("{FIELD}[{index}]"))?;
        }
        Ok(())
    }))
}
