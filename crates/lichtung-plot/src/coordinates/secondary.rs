//! Secondary axes (converted via manual numeric transforms or independent measurements).

use std::fmt;
use std::sync::Arc;

use toml_edit::{InlineTable, Item, Value};

use crate::coordinates::{
    AxisInterval, AxisScale, AxisTick, MinorTicks, ProjectionTransformId, TickGeneration,
};
use crate::numeric::format::NumericFormat;
use crate::recipe::codec::{field, invalid, table, Codec, Encode, TryEncode, Writer};
use crate::recipe::schema::{self as grammar, Schema};
use crate::{Error, Result, Text};

/// Four physical edges of a rectangular coordinate panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AxisSide {
    /// Lower horizontal edge (default primary x-axis).
    Bottom,
    /// Left vertical edge (default primary y-axis).
    Left,
    /// Upper horizontal edge.
    Top,
    /// Right vertical edge.
    Right,
}

impl AxisSide {
    /// Canonical lowercase edge name used in recipes and Python bindings.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Top => "top",
            Self::Right => "right",
        }
    }

    /// Parse a lowercase edge name (`"bottom"`, `"left"`, `"top"`, `"right"`).
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "bottom" => Ok(Self::Bottom),
            "left" => Ok(Self::Left),
            "top" => Ok(Self::Top),
            "right" => Ok(Self::Right),
            other => Err(Error::Data(
                format!("axis side must be 'bottom', 'left', 'top', or 'right'; got {other:?}")
                    .into(),
            )),
        }
    }

    /// Whether this side runs horizontally (`Bottom` or `Top`).
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Bottom | Self::Top)
    }
}

impl From<crate::layout::AxisSide> for AxisSide {
    fn from(side: crate::layout::AxisSide) -> Self {
        match side {
            crate::layout::AxisSide::Bottom => Self::Bottom,
            crate::layout::AxisSide::Left => Self::Left,
        }
    }
}

type TransformFn = dyn Fn(f64) -> Result<f64> + Send + Sync + 'static;

/// Opaque callback pair for a manual secondary axis transform, compared by pointer identity.
#[derive(Clone)]
pub struct TransformFunction {
    forward: Arc<TransformFn>,
    inverse: Arc<TransformFn>,
    identity: ProjectionTransformId,
}

impl PartialEq for TransformFunction {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.forward, &other.forward) && Arc::ptr_eq(&self.inverse, &other.inverse)
    }
}

impl Eq for TransformFunction {}

impl fmt::Debug for TransformFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransformFunction(..)")
    }
}

/// Manual numeric conversion between a primary axis and a converted secondary axis.
///
/// Physical unit registries are intentionally deferred until `0.7.0`; `UnitTransform`
/// expresses explicit numeric relationships without implicit unit lookup.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum UnitTransform {
    /// Affine mapping `secondary = scale * primary + offset` (`scale != 0`).
    Affine {
        /// Non-zero finite multiplicative factor.
        scale: f64,
        /// Finite additive offset.
        offset: f64,
    },
    /// Reciprocal mapping `secondary = constant / primary` (`constant != 0`, `primary != 0`).
    Reciprocal {
        /// Non-zero finite numerator constant.
        constant: f64,
    },
    /// Application-supplied monotonic forward/inverse numeric conversion (non-portable).
    Function(TransformFunction),
}

impl PartialEq for UnitTransform {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Affine {
                    scale: sa,
                    offset: oa,
                },
                Self::Affine {
                    scale: sb,
                    offset: ob,
                },
            ) => sa.to_bits() == sb.to_bits() && oa.to_bits() == ob.to_bits(),
            (Self::Reciprocal { constant: a }, Self::Reciprocal { constant: b }) => {
                a.to_bits() == b.to_bits()
            }
            (Self::Function(a), Self::Function(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for UnitTransform {}

impl UnitTransform {
    /// Construct an affine numeric transform `secondary = scale * primary + offset`.
    pub fn affine(scale: f64, offset: f64) -> Result<Self> {
        if !scale.is_finite() || scale == 0.0 {
            return Err(Error::Data(
                format!("affine transform scale must be finite and non-zero; got {scale}").into(),
            ));
        }
        if !offset.is_finite() {
            return Err(Error::Data(
                format!("affine transform offset must be finite; got {offset}").into(),
            ));
        }
        Ok(Self::Affine { scale, offset })
    }

    /// Construct a reciprocal numeric transform `secondary = constant / primary`.
    pub fn reciprocal(constant: f64) -> Result<Self> {
        if !constant.is_finite() || constant == 0.0 {
            return Err(Error::Data(
                format!(
                    "reciprocal transform constant must be finite and non-zero; got {constant}"
                )
                .into(),
            ));
        }
        Ok(Self::Reciprocal { constant })
    }

    /// Construct a custom forward/inverse transform pair (non-portable in recipes).
    pub fn function<F, I>(forward: F, inverse: I) -> Self
    where
        F: Fn(f64) -> Result<f64> + Send + Sync + 'static,
        I: Fn(f64) -> Result<f64> + Send + Sync + 'static,
    {
        Self::Function(TransformFunction {
            forward: Arc::new(forward),
            inverse: Arc::new(inverse),
            identity: ProjectionTransformId::new(),
        })
    }

    /// Opaque identity of this custom conversion, preserved across clones.
    #[must_use]
    pub fn transform_identity(&self) -> Option<&ProjectionTransformId> {
        match self {
            Self::Function(function) => Some(&function.identity),
            Self::Affine { .. } | Self::Reciprocal { .. } => None,
        }
    }

    /// Statically invert built-in conversions for projection prevalidation.
    ///
    /// Custom callbacks return `Ok(None)` and are evaluated exactly once later.
    pub(crate) fn evaluate_inverse_static(&self, secondary: f64) -> Result<Option<f64>> {
        if self.is_function() {
            Ok(None)
        } else {
            self.inverse(secondary).map(Some)
        }
    }

    /// Validate parameters of this transform.
    pub fn validate(&self) -> Result<()> {
        match *self {
            Self::Affine { scale, offset } => Self::affine(scale, offset).map(|_| ()),
            Self::Reciprocal { constant } => Self::reciprocal(constant).map(|_| ()),
            Self::Function(_) => Ok(()),
        }
    }

    /// Map a primary-axis value into secondary-axis units.
    pub fn forward(&self, primary: f64) -> Result<f64> {
        if !primary.is_finite() {
            return Err(Error::Data(
                format!("secondary axis transform requires finite input; got {primary}").into(),
            ));
        }
        let out = match self {
            Self::Affine { scale, offset } => scale * primary + offset,
            Self::Reciprocal { constant } => {
                if primary == 0.0 {
                    return Err(Error::Data(
                        "reciprocal secondary axis transform is undefined at 0".into(),
                    ));
                }
                constant / primary
            }
            Self::Function(func) => (func.forward)(primary)?,
        };
        if !out.is_finite() {
            return Err(Error::Data(
                format!("secondary axis forward({primary}) produced non-finite value {out}").into(),
            ));
        }
        Ok(out)
    }

    /// Map a secondary-axis value back into primary-axis units.
    pub fn inverse(&self, secondary: f64) -> Result<f64> {
        if !secondary.is_finite() {
            return Err(Error::Data(
                format!("secondary axis inverse requires finite input; got {secondary}").into(),
            ));
        }
        let out = match self {
            Self::Affine { scale, offset } => (secondary - offset) / scale,
            Self::Reciprocal { constant } => {
                if secondary == 0.0 {
                    return Err(Error::Data(
                        "reciprocal secondary axis inverse is undefined at 0".into(),
                    ));
                }
                constant / secondary
            }
            Self::Function(func) => (func.inverse)(secondary)?,
        };
        if !out.is_finite() {
            return Err(Error::Data(
                format!("secondary axis inverse({secondary}) produced non-finite value {out}")
                    .into(),
            ));
        }
        Ok(out)
    }

    /// Whether this transform uses application callbacks (non-portable).
    #[must_use]
    pub const fn is_function(&self) -> bool {
        matches!(self, Self::Function(_))
    }

    /// Ordered secondary endpoints of a primary display window.
    pub(crate) fn converted_range(&self, primary: (f64, f64)) -> Result<(f64, f64)> {
        let a = self.forward(primary.0)?;
        let b = self.forward(primary.1)?;
        Ok((a.min(b), a.max(b)))
    }

    /// Verify that this transform is finite, strictly monotonic (one-to-one), and has
    /// consistent finite inverse across the closed primary display domain `[lo, hi]` and
    /// any additional evaluated primary points.
    ///
    /// For `Affine` and `Reciprocal` this check is exact across the entire interval
    /// (including rejecting `0.0 ∈ [lo, hi]` for `Reciprocal`). For arbitrary `Function`
    /// closures, verification covers the endpoints, deterministic interior sample points,
    /// and all supplied evaluated points; it does not claim a formal global proof for
    /// black-box user programs.
    #[expect(
        clippy::too_many_lines,
        reason = "verifies affine, reciprocal singularity, and function monotonicity/inverse consistency in one pass"
    )]
    pub fn validate_domain(&self, range: (f64, f64), extra_primary: &[f64]) -> Result<()> {
        let (lo, hi) = range;
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return Err(Error::Data(
                format!(
                    "converted secondary axis requires finite ascending primary range; got ({lo}, {hi})"
                )
                .into(),
            ));
        }
        match self {
            Self::Affine { scale, offset } => {
                Self::affine(*scale, *offset)?;
                let fa = self.forward(lo)?;
                let fb = self.forward(hi)?;
                let _ = self.inverse(fa)?;
                let _ = self.inverse(fb)?;
                for &x in extra_primary {
                    if x.is_finite() {
                        let y = self.forward(x)?;
                        let _ = self.inverse(y)?;
                    }
                }
                Ok(())
            }
            Self::Reciprocal { constant } => {
                Self::reciprocal(*constant)?;
                if lo <= 0.0 && hi >= 0.0 {
                    return Err(Error::Data(
                        format!(
                            "reciprocal secondary axis transform has a singularity at 0 inside displayed domain [{lo}, {hi}]"
                        )
                        .into(),
                    ));
                }
                let fa = self.forward(lo)?;
                let fb = self.forward(hi)?;
                let _ = self.inverse(fa)?;
                let _ = self.inverse(fb)?;
                Ok(())
            }
            Self::Function(_) => {
                let mut pts = Vec::with_capacity(18 + extra_primary.len());
                pts.push(lo);
                if lo < hi {
                    for k in 1..16_u8 {
                        pts.push(lo + (f64::from(k) / 16.0) * (hi - lo));
                    }
                    pts.push(hi);
                }
                for &x in extra_primary {
                    if x.is_finite() && x >= lo && x <= hi {
                        pts.push(x);
                    }
                }
                pts.sort_by(f64::total_cmp);
                pts.dedup_by(|a, b| (*a - *b).abs() == 0.0);
                let mut mapped = Vec::with_capacity(pts.len());
                for &x in &pts {
                    let y = self.forward(x)?;
                    let back = self.inverse(y)?;
                    let tol = 1e-4 * x.abs().max(1.0);
                    if (back - x).abs() > tol {
                        return Err(Error::Data(
                            format!(
                                "converted secondary axis inverse(forward({x})) returned {back} (expected {x})"
                            )
                            .into(),
                        ));
                    }
                    mapped.push(y);
                }
                if mapped.len() >= 2 {
                    let first_diff = mapped[1] - mapped[0];
                    if first_diff == 0.0 {
                        return Err(Error::Data(
                            format!(
                                "converted secondary axis transform is not one-to-one on [{lo}, {hi}] (equal outputs at {} and {})",
                                pts[0], pts[1]
                            )
                            .into(),
                        ));
                    }
                    let increasing = first_diff > 0.0;
                    for i in 1..mapped.len() {
                        let d = mapped[i] - mapped[i - 1];
                        if (increasing && d <= 0.0) || (!increasing && d >= 0.0) {
                            return Err(Error::Data(
                                format!(
                                    "converted secondary axis transform is not strictly monotonic on [{lo}, {hi}] between {} ({}) and {} ({})",
                                    pts[i - 1],
                                    mapped[i - 1],
                                    pts[i],
                                    mapped[i]
                                )
                                .into(),
                            ));
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// Check that every evaluated secondary tick value has a finite inverse consistent with `forward`.
    pub(crate) fn validate_inverse_points(&self, sec_values: &[f64]) -> Result<()> {
        for &s in sec_values {
            let p = self.inverse(s)?;
            if self.is_function() {
                let back = self.forward(p)?;
                let tol = 1e-4 * s.abs().max(1.0);
                if (back - s).abs() > tol {
                    return Err(Error::Data(
                        format!(
                            "converted secondary axis forward(inverse({s})) returned {back} (expected {s})"
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn schema(_ctx: &mut Schema) -> serde_json::Value {
        serde_json::json!({
            "oneOf": [
                {
                    "type": "object",
                    "properties": {
                        "kind": { "const": "affine" },
                        "scale": { "type": "number" },
                        "offset": { "type": "number" }
                    },
                    "required": ["kind", "scale"],
                    "additionalProperties": false
                },
                {
                    "type": "object",
                    "properties": {
                        "kind": { "const": "reciprocal" },
                        "constant": { "type": "number" }
                    },
                    "required": ["kind", "constant"],
                    "additionalProperties": false
                }
            ]
        })
    }

    pub(crate) fn recipe_value(&self) -> Result<Value> {
        let mut fields = InlineTable::new();
        match *self {
            Self::Affine { scale, offset } => {
                fields.insert("kind", "affine".into());
                fields.insert("scale", scale.encode());
                if offset != 0.0 {
                    fields.insert("offset", offset.encode());
                }
            }
            Self::Reciprocal { constant } => {
                fields.insert("kind", "reciprocal".into());
                fields.insert("constant", constant.encode());
            }
            Self::Function(_) => {
                return Err(Error::Data(
                    "custom function secondary axis transform cannot be exported in a portable recipe"
                        .into(),
                ));
            }
        }
        Ok(fields.into())
    }

    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let raw_tbl = item
            .as_table_like()
            .ok_or_else(|| invalid("secondary axis transform must be a table"))?;
        let kind: String = field(raw_tbl, "kind", None)?;
        match kind.as_str() {
            "affine" => {
                let tbl = table(item, &["kind", "scale", "offset"])?;
                let scale: f64 = field(tbl, "scale", None)?;
                let offset: f64 = field(tbl, "offset", Some(0.0))?;
                Self::affine(scale, offset)
            }
            "reciprocal" => {
                let tbl = table(item, &["kind", "constant"])?;
                let constant: f64 = field(tbl, "constant", None)?;
                Self::reciprocal(constant)
            }
            other => Err(invalid(format!(
                "unknown secondary axis transform kind {other:?}"
            ))),
        }
    }
}

/// Explicit field-presence flags for [`AxisOptions`] so `axis_in` patches distinguish
/// omitted fields from explicit resets (such as `window = "auto"`, `reversed = false`,
/// `scale = Linear`, `breaks = []`, `format = None`, or `visible = true`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "compact field-presence bit flags mirroring AxisOptions members"
)]
pub(crate) struct AxisOptionsPatch {
    pub(crate) label: bool,
    pub(crate) window_auto: bool,
    pub(crate) scale: bool,
    pub(crate) reversed: bool,
    pub(crate) breaks: bool,
    pub(crate) exact_ticks_clear: bool,
    pub(crate) generation: bool,
    pub(crate) format_clear: bool,
    pub(crate) minor_ticks: bool,
    pub(crate) minor_format_clear: bool,
    pub(crate) visible: bool,
    pub(crate) result_unit_clear: bool,
    pub(crate) time_generation_clear: bool,
}

/// Presentation and domain options for an independent Canvas axis, secondary,
/// floating, or panel-local (`axis_in`) axis.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisOptions {
    /// Optional axis title.
    pub label: Option<Text>,
    /// Explicit strictly ascending numeric limits (only for independent/primary axes).
    pub window: Option<(f64, f64)>,
    /// Continuous numeric scale (only for independent/primary axes).
    pub scale: AxisScale,
    /// Visual direction reversal (only for independent/primary axes).
    pub reversed: bool,
    /// Disjoint open-interval axis breaks (only for independent/primary axes).
    pub breaks: Vec<AxisInterval>,
    /// Optional explicit numeric tick positions and labels.
    pub exact_ticks: Option<Vec<AxisTick>>,
    // An overlaid primary can carry declarations the public string field cannot represent.
    pub(crate) inherited_ticks: Option<Vec<crate::layout::DisplayTick>>,
    /// Automatic numeric tick generation policy.
    pub generation: TickGeneration,
    /// Optional numeric tick formatter (shared with `NumericTarget::secondary_tick` / `floating_tick`).
    pub format: Option<Arc<NumericFormat>>,
    /// Minor tick configuration (format shared with `*_minor_tick`).
    pub minor_ticks: MinorTicks,
    /// Whether this axis is rendered (hidden axes retain validation and overrides).
    pub visible: bool,
    /// Optional literal unit label annotation for converted/independent axis metadata.
    pub result_unit: Option<String>,
    /// Explicit typed temporal window (`Date`, `Instant`, or `Duration`) for temporal `axis_in`.
    pub(crate) temporal_window: Option<crate::coordinates::time::TemporalWindow>,
    /// Explicit typed temporal ticks for temporal `axis_in`.
    pub(crate) temporal_exact_ticks: Option<Vec<crate::coordinates::time::TemporalExactTick>>,
    /// Explicit temporal tick policy (`TimeTicks`) for temporal `axis_in`.
    pub(crate) time_generation: Option<crate::coordinates::TimeTicks>,
    /// Explicit field-presence / reset flags for patch merging (`axis_in` and `FloatingAxis`).
    pub(crate) patch: AxisOptionsPatch,
}

impl Default for AxisOptions {
    fn default() -> Self {
        Self {
            label: None,
            window: None,
            scale: AxisScale::Linear,
            reversed: false,
            breaks: Vec::new(),
            exact_ticks: None,
            inherited_ticks: None,
            generation: TickGeneration::automatic(),
            format: None,
            minor_ticks: MinorTicks::none(),
            visible: true,
            result_unit: None,
            temporal_window: None,
            temporal_exact_ticks: None,
            time_generation: None,
            patch: AxisOptionsPatch::default(),
        }
    }
}

impl AxisOptions {
    /// Create default visible linear axis options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the axis title.
    #[must_use]
    pub fn label(mut self, label: impl Into<Text>) -> Self {
        self.label = Some(label.into());
        self.patch.label = true;
        self
    }

    /// Set strictly ascending finite numeric limits.
    pub fn limits(mut self, min: f64, max: f64) -> Result<Self> {
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("axis limits must be finite with min < max; got ({min}, {max})").into(),
            ));
        }
        self.window = Some((min, max));
        self.temporal_window = None;
        self.patch.window_auto = false;
        Ok(self)
    }

    /// Explicitly reset an axis window to automatic (`window = "auto"` in `axis_in`).
    #[must_use]
    pub fn window_auto(mut self) -> Self {
        self.window = None;
        self.temporal_window = None;
        self.patch.window_auto = true;
        self
    }

    /// Set a typed temporal window (`AxisWindow`) for temporal `axis_in` edits.
    pub(crate) fn temporal_limits(
        mut self,
        window: crate::coordinates::time::TemporalWindow,
    ) -> Result<Self> {
        window.validate("axis")?;
        self.temporal_window = Some(window);
        self.window = None;
        self.patch.window_auto = false;
        Ok(self)
    }

    /// Set strictly ascending numeric or typed temporal limits (`Date`, `Timestamp`, or `Duration`).
    pub fn axis_limits(
        self,
        min: crate::coordinates::AxisValue,
        max: crate::coordinates::AxisValue,
    ) -> Result<Self> {
        use crate::coordinates::time::TemporalWindow;
        use crate::coordinates::AxisValue;
        match (min, max) {
            (AxisValue::Numeric(lo), AxisValue::Numeric(hi)) => self.limits(lo, hi),
            (AxisValue::Date(lo), AxisValue::Date(hi)) => {
                self.temporal_limits(TemporalWindow::Date(lo, hi))
            }
            (AxisValue::Instant(lo), AxisValue::Instant(hi)) => {
                self.temporal_limits(TemporalWindow::Instant(lo, hi))
            }
            (AxisValue::Duration(lo), AxisValue::Duration(hi)) => {
                self.temporal_limits(TemporalWindow::Duration(lo, hi))
            }
            (lo, hi) => Err(Error::Data(
                format!(
                    "axis window endpoints must have the same type; got {} and {}",
                    lo.type_name(),
                    hi.type_name()
                )
                .into(),
            )),
        }
    }

    /// Read the declared endpoints without converting temporal coordinates to numbers.
    pub fn get_axis_limits(&self) -> Option<(super::AxisValue, super::AxisValue)> {
        use super::time::TemporalWindow;
        match &self.temporal_window {
            Some(TemporalWindow::Date(a, b)) => Some(((*a).into(), (*b).into())),
            Some(TemporalWindow::Instant(a, b)) => Some((a.clone().into(), b.clone().into())),
            Some(TemporalWindow::Duration(a, b)) => Some(((*a).into(), (*b).into())),
            None => self.window.map(|(a, b)| (a.into(), b.into())),
        }
    }

    /// Read the declared generation policy even when exact ticks take precedence.
    pub fn get_tick_generation(&self) -> super::AxisTickPolicy {
        match &self.time_generation {
            Some(time) => time.clone().into(),
            None => self.generation.clone().into(),
        }
    }

    /// Set explicit numeric or typed temporal ticks (`AxisTick<AxisValue>`), rejecting mixed kinds.
    pub fn axis_ticks(self, ticks: Vec<AxisTick<crate::coordinates::AxisValue>>) -> Result<Self> {
        validate_homogeneous_axis_values(ticks.iter().map(|t| &t.position))?;
        if ticks[0].position.as_numeric().is_some() {
            let num = ticks
                .into_iter()
                .map(|t| AxisTick::new(t.position.as_numeric().expect("numeric"), t.label))
                .collect();
            Ok(self.ticks(num))
        } else {
            let temp = ticks
                .into_iter()
                .map(|t| crate::coordinates::time::TemporalExactTick::new(t.position, t.label))
                .collect();
            Ok(self.temporal_ticks(temp))
        }
    }

    /// Set the axis continuous scale.
    #[must_use]
    pub fn scale(mut self, scale: AxisScale) -> Self {
        self.scale = scale;
        self.patch.scale = true;
        self
    }

    /// Reverse visual direction.
    #[must_use]
    pub const fn reversed(mut self, reversed: bool) -> Self {
        self.reversed = reversed;
        self.patch.reversed = true;
        self
    }

    /// Set disjoint open finite breaks.
    pub fn breaks(mut self, breaks: impl IntoIterator<Item = AxisInterval>) -> Result<Self> {
        let raw: Vec<_> = breaks.into_iter().collect();
        self.breaks = crate::coordinates::scale::normalize_breaks(&raw, "secondary axis")?;
        self.patch.breaks = true;
        Ok(self)
    }

    /// Set explicit numeric ticks.
    #[must_use]
    pub fn ticks(mut self, ticks: Vec<AxisTick>) -> Self {
        self.exact_ticks = Some(ticks);
        self.temporal_exact_ticks = None;
        self.inherited_ticks = None;
        self.patch.exact_ticks_clear = false;
        self
    }

    /// Set explicit numeric or temporal major ticks with verbatim [`Text`] labels,
    /// rejecting empty or mixed-kind declarations.
    pub fn major(self, ticks: super::MajorTicks) -> Result<Self> {
        ticks.validate_declaration()?;
        Ok(ticks.apply_to_options(self))
    }

    /// Set explicit typed temporal ticks for temporal `axis_in`.
    pub(crate) fn temporal_ticks(
        mut self,
        ticks: Vec<crate::coordinates::time::TemporalExactTick>,
    ) -> Self {
        self.temporal_exact_ticks = Some(ticks);
        self.exact_ticks = None;
        self.inherited_ticks = None;
        self.patch.exact_ticks_clear = false;
        self
    }

    /// Explicitly clear exact ticks back to automatic/generated ticks.
    #[must_use]
    pub fn clear_ticks(mut self) -> Self {
        self.exact_ticks = None;
        self.temporal_exact_ticks = None;
        self.inherited_ticks = None;
        self.patch.exact_ticks_clear = true;
        self
    }

    /// Set numeric tick generation policy.
    #[must_use]
    pub fn generation(mut self, generation: TickGeneration) -> Self {
        self.generation = generation;
        self.patch.generation = true;
        self
    }

    /// Set temporal tick generation and formatting for an independent axis or `axis_in`.
    #[must_use]
    pub fn time_generation(mut self, generation: crate::coordinates::TimeTicks) -> Self {
        self.time_generation = Some(generation);
        self.patch.time_generation_clear = false;
        self
    }

    /// Set or clear major tick formatter.
    #[must_use]
    pub fn format(mut self, format: Option<NumericFormat>) -> Self {
        self.patch.format_clear = format.is_none();
        self.format = format.map(Arc::new);
        self
    }

    /// Set minor ticks (preserving existing minor format if `minor.format` is `None`).
    #[must_use]
    pub fn minor_ticks(mut self, mut minor: MinorTicks) -> Self {
        if minor.format.is_none() {
            minor.format.clone_from(&self.minor_ticks.format);
        }
        self.minor_ticks = minor;
        self.patch.minor_ticks = true;
        self
    }

    /// Set or clear minor tick formatter.
    #[must_use]
    pub fn minor_format(mut self, format: Option<NumericFormat>) -> Self {
        self.patch.minor_format_clear = format.is_none();
        self.minor_ticks.format = format.map(Arc::new);
        self
    }

    /// Set axis visibility.
    #[must_use]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self.patch.visible = true;
        self
    }

    /// Record a display unit label for this manual axis (`B08` metadata; no automatic unit engine).
    #[must_use]
    pub fn result_unit(mut self, unit: impl Into<String>) -> Self {
        self.result_unit = Some(unit.into());
        self.patch.result_unit_clear = false;
        self
    }

    /// Clear any recorded display unit label annotation (`result_unit = None` in `axis_in`).
    #[must_use]
    pub fn clear_result_unit(mut self) -> Self {
        self.result_unit = None;
        self.patch.result_unit_clear = true;
        self
    }

    /// Whether any explicit typed temporal option is configured on this edit.
    #[must_use]
    pub(crate) const fn has_temporal_fields(&self) -> bool {
        self.temporal_window.is_some()
            || self.temporal_exact_ticks.is_some()
            || self.time_generation.is_some()
    }

    /// Whether any explicit numeric-only option is configured on this edit.
    #[must_use]
    pub(crate) fn has_numeric_only_fields(&self) -> bool {
        self.patch.generation || self.has_category_conflict()
    }

    /// Whether any option conflicts with borrowing another panel's effective axis.
    /// Only presentation-only controls (`visible` and title `label`) may accompany a borrowed axis.
    #[must_use]
    pub(crate) fn has_borrowed_conflict(&self) -> bool {
        self.window.is_some()
            || self.patch.window_auto
            || self.scale.is_nonlinear()
            || self.patch.scale
            || self.reversed
            || self.patch.reversed
            || !self.breaks.is_empty()
            || self.patch.breaks
            || self.exact_ticks.is_some()
            || self.inherited_ticks.is_some()
            || self.patch.exact_ticks_clear
            || !self.generation.is_automatic()
            || self.patch.generation
            || self.format.is_some()
            || self.patch.format_clear
            || self.minor_ticks.is_enabled()
            || self.minor_ticks.labels_visible()
            || self.minor_ticks.get_format().is_some()
            || self.patch.minor_ticks
            || self.patch.minor_format_clear
            || self.result_unit.is_some()
            || self.patch.result_unit_clear
            || self.has_temporal_fields()
            || self.patch.time_generation_clear
    }

    // Unlike a temporal edit, a category axis permits explicit Automatic.
    pub(super) fn has_category_conflict(&self) -> bool {
        self.window.is_some()
            || self.exact_ticks.is_some()
            || self.inherited_ticks.is_some()
            || self.format.is_some()
            || self.patch.format_clear
            || self.scale.is_nonlinear()
            || self.patch.scale
            || !self.generation.is_automatic()
            || !self.breaks.is_empty()
            || self.patch.breaks
    }

    pub(crate) fn has_display_ticks(&self) -> bool {
        self.inherited_ticks.is_some() || self.temporal_exact_ticks.is_some()
    }

    pub(crate) fn display_labels(&self) -> impl Iterator<Item = &Text> + Clone {
        self.inherited_ticks
            .iter()
            .flatten()
            .map(|t| &t.label)
            .chain(self.temporal_exact_ticks.iter().flatten().map(|t| &t.label))
    }

    pub(crate) fn require_recipe_ticks(&self) -> Result<()> {
        for (index, label) in self.display_labels().enumerate() {
            label.recipe_tick(&format!("axis.exact_ticks[{index}]"))?;
        }
        Ok(())
    }

    /// Build full [`AxisOptions`] inheriting from an authored primary axis specification.
    pub(crate) fn from_authored_spec(
        spec: &crate::layout::panel::AuthoredAxisSpec,
        label: Option<Text>,
    ) -> Result<Self> {
        let mut opts = Self::default();
        if let Some(lbl) = label {
            opts = opts.label(lbl);
        }
        if let Some(win) = spec.window {
            opts = opts.limits(win.lower, win.upper)?;
        }
        if let Some(twin) = &spec.temporal_window {
            opts.temporal_window = Some(twin.clone());
        }
        if let Some(tticks) = &spec.temporal_exact_ticks {
            opts.temporal_exact_ticks = Some(tticks.clone());
        }
        if let Some(tgen) = &spec.time_generation {
            opts.time_generation = Some(tgen.clone());
        }
        if spec.scale.is_nonlinear() {
            opts = opts.scale(spec.scale.clone());
        }
        if spec.reversed {
            opts = opts.reversed(true);
        }
        if !spec.breaks.is_empty() {
            opts = opts.breaks(spec.breaks.iter().copied())?;
        }
        if let Some(ticks) = &spec.exact_ticks {
            if ticks.iter().all(|tick| tick.label.literal_tick()) {
                opts = opts.ticks(crate::data::source::collect_source(ticks.iter().map(
                    |t| {
                        Ok(AxisTick::new(
                            t.position,
                            crate::data::source::copy_source_string(
                                t.label.required_source("inherited tick")?,
                            )?,
                        ))
                    },
                ))?);
            } else {
                opts.inherited_ticks = Some(crate::data::source::collect_source(
                    ticks.iter().map(crate::layout::DisplayTick::try_copy),
                )?);
            }
        }
        if !spec.generation.is_automatic() {
            opts = opts.generation(spec.generation.clone());
        }
        if let Some(fmt) = &spec.format {
            opts.format = Some(Arc::clone(fmt));
        }
        if spec.minor_ticks != MinorTicks::none() {
            opts.minor_ticks = spec.minor_ticks.clone();
            opts.patch.minor_ticks = true;
        }
        Ok(opts)
    }

    /// Apply this `AxisOptions` patch onto a target [`crate::layout::panel::AuthoredAxisSpec`] and optional label.
    pub(crate) fn apply_to_authored(
        &self,
        dst: &mut crate::layout::panel::AuthoredAxisSpec,
        dst_label: &mut Option<Text>,
        dst_visible: &mut bool,
    ) {
        if self.patch.label || self.label.is_some() {
            dst_label.clone_from(&self.label);
        }
        if self.patch.window_auto {
            dst.window = None;
            dst.temporal_window = None;
        } else if let Some((lo, hi)) = self.window {
            dst.window = Some(crate::layout::RawWindow::from_pair((lo, hi)));
            dst.temporal_window = None;
        } else if let Some(tw) = &self.temporal_window {
            dst.temporal_window = Some(tw.clone());
            dst.window = None;
        }
        if self.patch.scale || self.scale.is_nonlinear() {
            dst.scale = self.scale.clone();
        }
        if self.patch.reversed || self.reversed {
            dst.reversed = self.reversed;
        }
        if self.patch.breaks || !self.breaks.is_empty() {
            dst.breaks.clone_from(&self.breaks);
        }
        if self.patch.exact_ticks_clear {
            dst.exact_ticks = None;
            dst.temporal_exact_ticks = None;
        } else if let Some(ticks) = &self.exact_ticks {
            dst.exact_ticks = Some(
                ticks
                    .iter()
                    .map(|t| crate::layout::DisplayTick::new(t.position, t.label.clone()))
                    .collect(),
            );
            dst.temporal_exact_ticks = None;
        } else if let Some(ticks) = &self.inherited_ticks {
            dst.exact_ticks = Some(ticks.clone());
            dst.temporal_exact_ticks = None;
        } else if let Some(tt) = &self.temporal_exact_ticks {
            dst.temporal_exact_ticks = Some(tt.clone());
            dst.exact_ticks = None;
        }
        if self.patch.generation || !self.generation.is_automatic() {
            dst.generation = self.generation.clone();
        }
        if self.patch.time_generation_clear {
            dst.time_generation = None;
        } else if let Some(tg) = &self.time_generation {
            dst.time_generation = Some(tg.clone());
        }
        if self.patch.format_clear {
            dst.format = None;
        } else if let Some(fmt) = &self.format {
            dst.format = Some(Arc::clone(fmt));
        }
        if self.patch.minor_ticks || self.minor_ticks != MinorTicks::none() {
            let prev_fmt = dst.minor_ticks.format.clone();
            dst.minor_ticks = self.minor_ticks.clone();
            if dst.minor_ticks.format.is_none() && !self.patch.minor_format_clear {
                dst.minor_ticks.format = prev_fmt;
            }
        }
        if self.patch.minor_format_clear {
            dst.minor_ticks.format = None;
        } else if let Some(mf) = &self.minor_ticks.format {
            dst.minor_ticks.format = Some(Arc::clone(mf));
        }
        if self.patch.visible || !self.visible {
            *dst_visible = self.visible;
        }
    }

    pub(crate) fn encode_exact_ticks(ticks: &[AxisTick]) -> Value {
        let mut arr = toml_edit::Array::new();
        for tick in ticks {
            let mut row = InlineTable::new();
            row.insert("position", tick.position.encode());
            row.insert("label", Value::from(tick.label.as_str()));
            arr.push(Value::from(row));
        }
        Value::from(arr)
    }
}

/// Validate that explicit tick positions are non-empty and share one [`crate::coordinates::AxisValue`] kind.
pub(super) fn validate_homogeneous_axis_values<'a>(
    mut positions: impl Iterator<Item = &'a crate::coordinates::AxisValue>,
) -> Result<()> {
    let Some(first) = positions.next() else {
        return Err(Error::Data("explicit ticks must not be empty".into()));
    };
    let first_disc = std::mem::discriminant(first);
    for (offset, position) in positions.enumerate() {
        if std::mem::discriminant(position) != first_disc {
            return Err(Error::Data(
                format!(
                    "explicit tick {} kind {} differs from tick 0 kind {}",
                    offset + 1,
                    position.type_name(),
                    first.type_name()
                )
                .into(),
            ));
        }
    }
    Ok(())
}

/// Validate explicit numeric ticks against a closed finite range `[lo, hi]` and open breaks.
pub(crate) fn validate_exact_numeric_ticks(
    ticks: &[AxisTick],
    range: (f64, f64),
    context: &str,
) -> Result<()> {
    if ticks.is_empty() {
        return Err(Error::Data(
            format!("{context}: explicit ticks must not be empty").into(),
        ));
    }
    let tol = 1e-12 * (range.1 - range.0).abs().max(1.0);
    let mut prev: Option<f64> = None;
    for (idx, tick) in ticks.iter().enumerate() {
        if !tick.position.is_finite() {
            return Err(Error::Data(
                format!("{context}: explicit tick {idx} position must be finite").into(),
            ));
        }
        if tick.position < range.0 - tol || tick.position > range.1 + tol {
            return Err(Error::Data(
                format!(
                    "{context}: explicit tick {idx} position {} lies outside [{}, {}]",
                    tick.position, range.0, range.1
                )
                .into(),
            ));
        }
        if let Some(p) = prev {
            if tick.position <= p {
                return Err(Error::Data(
                    format!(
                        "{context}: explicit ticks must be strictly ascending ({} after {p})",
                        tick.position
                    )
                    .into(),
                ));
            }
        }
        prev = Some(tick.position);
    }
    Ok(())
}

/// Ownership kind of a secondary axis.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SecondaryAxisKind {
    /// Derived deterministically from the parallel primary axis via [`UnitTransform`].
    Converted(UnitTransform),
    /// Independent measurement axis with its own window, scale, reversal, and breaks.
    Independent,
}

/// Declaration of one secondary panel axis on any physical side.
#[derive(Debug, Clone, PartialEq)]
pub struct SecondaryAxis {
    side: AxisSide,
    kind: SecondaryAxisKind,
    options: AxisOptions,
}

impl SecondaryAxis {
    /// Construct a secondary axis converted from the parallel primary axis.
    pub fn converted(side: AxisSide, transform: UnitTransform) -> Result<Self> {
        transform.validate()?;
        Ok(Self {
            side,
            kind: SecondaryAxisKind::Converted(transform),
            options: AxisOptions::default(),
        })
    }

    /// Construct an independent secondary measurement axis.
    #[must_use]
    pub fn independent(side: AxisSide) -> Self {
        Self {
            side,
            kind: SecondaryAxisKind::Independent,
            options: AxisOptions::default(),
        }
    }

    /// Replace all options on this secondary axis.
    pub fn options(mut self, options: AxisOptions) -> Result<Self> {
        self.options = options;
        self.validate()?;
        Ok(self)
    }

    /// Copy this declaration with replacement options without cloning the old option set.
    pub(crate) fn with_effective_options(&self, options: AxisOptions) -> Result<Self> {
        let axis = Self {
            side: self.side,
            kind: self.kind.clone(),
            options,
        };
        axis.validate()?;
        Ok(axis)
    }

    /// Set axis title.
    #[must_use]
    pub fn label(mut self, label: impl Into<Text>) -> Self {
        self.options.label = Some(label.into());
        self
    }

    /// Set explicit strictly ascending limits (independent axes only).
    pub fn limits(mut self, min: f64, max: f64) -> Result<Self> {
        if matches!(self.kind, SecondaryAxisKind::Converted(_)) {
            return Err(Error::Data(
                "converted secondary axis derives its limits from the primary axis".into(),
            ));
        }
        self.options = self.options.limits(min, max)?;
        Ok(self)
    }

    /// Set continuous axis scale (independent axes only).
    pub fn scale(mut self, scale: AxisScale) -> Result<Self> {
        if matches!(self.kind, SecondaryAxisKind::Converted(_)) && scale.is_nonlinear() {
            return Err(Error::Data(
                "converted secondary axis derives its scale from the primary axis and transform"
                    .into(),
            ));
        }
        scale.validate()?;
        self.options.scale = scale;
        Ok(self)
    }

    /// Reverse visual direction (independent axes only).
    pub fn reversed(mut self, reversed: bool) -> Result<Self> {
        if matches!(self.kind, SecondaryAxisKind::Converted(_)) && reversed {
            return Err(Error::Data(
                "converted secondary axis derives its direction from the primary axis and transform"
                    .into(),
            ));
        }
        self.options.reversed = reversed;
        Ok(self)
    }

    /// Set open-interval breaks (independent axes only).
    pub fn breaks(mut self, breaks: impl IntoIterator<Item = AxisInterval>) -> Result<Self> {
        if matches!(self.kind, SecondaryAxisKind::Converted(_)) {
            return Err(Error::Data(
                "converted secondary axis derives its breaks from the primary axis".into(),
            ));
        }
        self.options = self.options.breaks(breaks)?;
        Ok(self)
    }

    /// Set explicit ticks.
    #[must_use]
    pub fn ticks(mut self, ticks: Vec<AxisTick>) -> Self {
        self.options = self.options.ticks(ticks);
        self
    }

    /// Set tick generation policy.
    #[must_use]
    pub fn generation(mut self, generation: TickGeneration) -> Self {
        self.options.generation = generation;
        self
    }

    /// Set or clear major tick numeric format.
    #[must_use]
    pub fn format(mut self, format: Option<NumericFormat>) -> Self {
        self.options.format = format.map(Arc::new);
        self
    }

    /// Set minor tick specification.
    #[must_use]
    pub fn minor_ticks(mut self, minor: MinorTicks) -> Self {
        self.options = self.options.minor_ticks(minor);
        self
    }

    /// Toggle visibility without discarding overrides or validation.
    #[must_use]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.options.visible = visible;
        self
    }

    /// Set a display unit label annotation for this manual axis.
    #[must_use]
    pub fn result_unit(mut self, unit: impl Into<String>) -> Self {
        self.options.result_unit = Some(unit.into());
        self
    }

    /// Physical edge occupied by this secondary axis.
    #[must_use]
    pub const fn side(&self) -> AxisSide {
        self.side
    }

    /// Ownership kind (`Converted` or `Independent`).
    #[must_use]
    pub const fn kind(&self) -> &SecondaryAxisKind {
        &self.kind
    }

    /// Whether this axis is a converted axis.
    #[must_use]
    pub const fn is_converted(&self) -> bool {
        matches!(self.kind, SecondaryAxisKind::Converted(_))
    }

    /// Borrow the manual conversion transform if converted.
    #[must_use]
    pub const fn transform(&self) -> Option<&UnitTransform> {
        match &self.kind {
            SecondaryAxisKind::Converted(t) => Some(t),
            SecondaryAxisKind::Independent => None,
        }
    }

    /// Borrow full axis options.
    #[must_use]
    pub const fn get_options(&self) -> &AxisOptions {
        &self.options
    }

    /// Mutably borrow axis options.
    pub(crate) fn options_mut(&mut self) -> &mut AxisOptions {
        &mut self.options
    }

    pub(crate) fn validate_numeric_ticks(&self, range: (f64, f64), context: &str) -> Result<()> {
        if let Some(ticks) = &self.options.exact_ticks {
            validate_exact_numeric_ticks(ticks, range, context)?;
            if let SecondaryAxisKind::Converted(transform) = self.kind() {
                for tick in ticks {
                    transform.validate_inverse_points(&[tick.position])?;
                }
            }
        }
        if let Some(ticks) = &self.options.inherited_ticks {
            crate::layout::Axis::validate_ticks(ticks, range, context)?;
            if let SecondaryAxisKind::Converted(transform) = self.kind() {
                for tick in ticks {
                    transform.validate_inverse_points(&[tick.position])?;
                }
            }
        }
        Ok(())
    }

    /// Validate internal consistency of this secondary axis declaration.
    pub fn validate(&self) -> Result<()> {
        match &self.kind {
            SecondaryAxisKind::Converted(transform) => {
                transform.validate()?;
                if self.options.window.is_some() || self.options.temporal_window.is_some() {
                    return Err(Error::Data(
                        "converted secondary axis cannot declare explicit limits".into(),
                    ));
                }
                if self.options.scale.is_nonlinear() {
                    return Err(Error::Data(
                        "converted secondary axis cannot declare an independent nonlinear scale"
                            .into(),
                    ));
                }
                if self.options.reversed {
                    return Err(Error::Data(
                        "converted secondary axis cannot override direction".into(),
                    ));
                }
                if !self.options.breaks.is_empty() {
                    return Err(Error::Data(
                        "converted secondary axis cannot declare independent breaks".into(),
                    ));
                }
            }
            SecondaryAxisKind::Independent => {
                self.options.scale.validate()?;
                if let Some((lo, hi)) = self.options.window {
                    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
                        return Err(Error::Data(
                            format!(
                                "independent secondary axis limits must be finite with min < max; got ({lo}, {hi})"
                            )
                            .into(),
                        ));
                    }
                    if !self.options.scale.is_function() {
                        let _ = self
                            .options
                            .scale
                            .validate_range((lo, hi), "secondary axis")?;
                    }
                }
                if let Some(tw) = &self.options.temporal_window {
                    tw.validate("independent secondary axis")?;
                }
                let _ = crate::coordinates::scale::normalize_breaks(
                    &self.options.breaks,
                    "secondary axis",
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        let fields: &[grammar::Field] = &[
            grammar::custom(
                "side",
                true,
                |_| serde_json::json!({ "type": "string", "enum": ["bottom", "left", "top", "right"] }),
            ),
            grammar::custom(
                "kind",
                true,
                |_| serde_json::json!({ "type": "string", "enum": ["converted", "independent"] }),
            ),
            grammar::custom("transform", false, UnitTransform::schema),
            grammar::custom("label", false, Text::recipe_content_schema),
            grammar::custom("window", false, |ctx| {
                grammar::pair(crate::builder::recipe::axis_bound_schema(ctx))
            }),
            grammar::custom("scale", false, |_| AxisScale::schema()),
            grammar::optional::<bool>("reversed"),
            grammar::custom(
                "breaks",
                false,
                |ctx| serde_json::json!({ "type": "array", "items": grammar::pair(ctx.reference::<f64>()) }),
            ),
            grammar::custom("exact_ticks", false, |ctx| {
                serde_json::json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["position", "label"],
                        "properties": {
                            "position": crate::builder::recipe::axis_bound_schema(ctx),
                            "label": { "type": "string" }
                        }
                    }
                })
            }),
            grammar::custom("generation", false, TickGeneration::schema),
            grammar::custom(
                "time_generation",
                false,
                crate::coordinates::TimeTicks::schema,
            ),
            grammar::custom("format", false, NumericFormat::schema),
            grammar::custom("minor_ticks", false, |_| MinorTicks::schema()),
            grammar::custom("minor_format", false, NumericFormat::schema),
            grammar::optional::<bool>("visible"),
            grammar::optional::<String>("result_unit"),
        ];
        grammar::record(ctx, fields)
    }

    pub(crate) fn recipe_value(&self, mut writer: Writer<'_>) -> Result<Value> {
        self.validate()?;
        let mut out = InlineTable::new();
        out.insert("side", self.side.as_str().into());
        match &self.kind {
            SecondaryAxisKind::Converted(transform) => {
                out.insert("kind", "converted".into());
                out.insert("transform", transform.recipe_value()?);
            }
            SecondaryAxisKind::Independent => {
                out.insert("kind", "independent".into());
            }
        }
        if let Some(label) = &self.options.label {
            out.insert("label", label.try_encode(writer.as_deref_mut())?);
        }
        if let Some((lo, hi)) = self.options.window {
            out.insert("window", vec![lo, hi].encode());
        } else if let Some(tw) = &self.options.temporal_window {
            let mut arr = toml_edit::Array::new();
            let (a, b) = match tw {
                crate::coordinates::time::TemporalWindow::Date(lo, hi) => (
                    crate::coordinates::AxisValue::Date(*lo),
                    crate::coordinates::AxisValue::Date(*hi),
                ),
                crate::coordinates::time::TemporalWindow::Instant(lo, hi) => (
                    crate::coordinates::AxisValue::Instant(lo.clone()),
                    crate::coordinates::AxisValue::Instant(hi.clone()),
                ),
                crate::coordinates::time::TemporalWindow::Duration(lo, hi) => (
                    crate::coordinates::AxisValue::Duration(*lo),
                    crate::coordinates::AxisValue::Duration(*hi),
                ),
            };
            arr.push(crate::builder::recipe::encode_axis_value(&a)?);
            arr.push(crate::builder::recipe::encode_axis_value(&b)?);
            out.insert("window", Value::from(arr));
        }
        if self.options.scale.is_nonlinear() {
            out.insert("scale", self.options.scale.recipe_value()?);
        }
        if self.options.reversed {
            out.insert("reversed", true.into());
        }
        if !self.options.breaks.is_empty() {
            let mut arr = toml_edit::Array::new();
            for b in &self.options.breaks {
                arr.push(vec![b.lower(), b.upper()].encode());
            }
            out.insert("breaks", Value::from(arr));
        }
        self.options.require_recipe_ticks()?;
        if let Some(ticks) = &self.options.exact_ticks {
            out.insert("exact_ticks", AxisOptions::encode_exact_ticks(ticks));
        } else if let Some(tt) = &self.options.temporal_exact_ticks {
            let mut arr = toml_edit::Array::new();
            for tick in tt {
                let mut row = InlineTable::new();
                row.insert(
                    "position",
                    crate::builder::recipe::encode_axis_value(&tick.position)?,
                );
                row.insert("label", tick.label.as_str().into());
                arr.push(Value::from(row));
            }
            out.insert("exact_ticks", Value::from(arr));
        }
        if !self.options.generation.is_automatic() {
            out.insert("generation", self.options.generation.recipe_value()?);
        }
        if let Some(tg) = &self.options.time_generation {
            out.insert("time_generation", tg.recipe_value()?);
        }
        if let Some(fmt) = &self.options.format {
            out.insert("format", fmt.recipe_value(writer.as_deref_mut())?);
        }
        if self.options.minor_ticks.is_enabled() || self.options.minor_ticks.labels_visible() {
            out.insert("minor_ticks", self.options.minor_ticks.recipe_value());
        }
        if let Some(mfmt) = &self.options.minor_ticks.format {
            out.insert("minor_format", mfmt.recipe_value(writer)?);
        }
        if !self.options.visible {
            out.insert("visible", false.into());
        }
        if let Some(unit) = &self.options.result_unit {
            out.insert("result_unit", unit.as_str().into());
        }
        Ok(out.into())
    }

    fn apply_recipe_window(mut self, win: &Item) -> Result<Self> {
        let arr = win
            .as_array()
            .ok_or_else(|| invalid("secondary axis window requires [min, max]"))?;
        if arr.len() != 2 {
            return Err(invalid("secondary axis window requires [min, max]"));
        }
        let a = crate::builder::recipe::decode_axis_value(&Item::Value(
            arr.get(0).expect("window[0]").clone(),
        ))?;
        let b = crate::builder::recipe::decode_axis_value(&Item::Value(
            arr.get(1).expect("window[1]").clone(),
        ))?;
        match (a, b) {
            (
                crate::coordinates::AxisValue::Numeric(lo),
                crate::coordinates::AxisValue::Numeric(hi),
            ) => self.limits(lo, hi),
            (crate::coordinates::AxisValue::Date(lo), crate::coordinates::AxisValue::Date(hi)) => {
                self.options = self
                    .options
                    .temporal_limits(crate::coordinates::time::TemporalWindow::Date(lo, hi))?;
                Ok(self)
            }
            (
                crate::coordinates::AxisValue::Instant(lo),
                crate::coordinates::AxisValue::Instant(hi),
            ) => {
                self.options = self
                    .options
                    .temporal_limits(crate::coordinates::time::TemporalWindow::Instant(lo, hi))?;
                Ok(self)
            }
            (
                crate::coordinates::AxisValue::Duration(lo),
                crate::coordinates::AxisValue::Duration(hi),
            ) => {
                self.options = self
                    .options
                    .temporal_limits(crate::coordinates::time::TemporalWindow::Duration(lo, hi))?;
                Ok(self)
            }
            (lo, hi) => Err(invalid(format!(
                "secondary axis window endpoints must have matching types; got {} and {}",
                lo.type_name(),
                hi.type_name()
            ))),
        }
    }

    fn apply_recipe_exact_ticks(&mut self, ticks: &Item) -> Result<()> {
        let arr = ticks
            .as_array()
            .ok_or_else(|| invalid("secondary axis exact_ticks must be an array"))?;
        let mut decoded = Vec::with_capacity(arr.len());
        for entry in arr {
            let it = Item::Value(entry.clone());
            let row = table(&it, &["position", "label"])?;
            let pos = crate::builder::recipe::decode_axis_value(
                row.get("position")
                    .ok_or_else(|| invalid("secondary axis exact tick missing position"))?,
            )?;
            let lbl: String = field(row, "label", None)?;
            decoded.push((pos, lbl));
        }
        if decoded
            .iter()
            .all(|(p, _)| matches!(p, crate::coordinates::AxisValue::Numeric(_)))
        {
            let mut numeric = Vec::with_capacity(decoded.len());
            for (pos, label) in decoded {
                let value = pos.as_numeric().expect("numeric tick");
                if !value.is_finite() {
                    return Err(invalid("exact tick position must be finite"));
                }
                numeric.push(AxisTick::new(value, label));
            }
            self.options.exact_ticks = Some(numeric);
            return Ok(());
        }
        let first_disc = std::mem::discriminant(&decoded[0].0);
        if decoded
            .iter()
            .any(|(p, _)| std::mem::discriminant(p) != first_disc)
        {
            return Err(invalid(
                "secondary axis exact_ticks cannot mix numeric and different temporal value kinds",
            ));
        }
        self.options.temporal_exact_ticks = Some(
            decoded
                .into_iter()
                .map(|(position, label)| {
                    crate::coordinates::time::TemporalExactTick::new(position, label)
                })
                .collect(),
        );
        Ok(())
    }

    const RECIPE_FIELDS: &[&str] = &[
        "side",
        "kind",
        "transform",
        "label",
        "window",
        "scale",
        "reversed",
        "breaks",
        "exact_ticks",
        "generation",
        "time_generation",
        "format",
        "minor_ticks",
        "minor_format",
        "visible",
        "result_unit",
    ];

    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let tbl = table(item, Self::RECIPE_FIELDS)?;
        let side_str: String = field(tbl, "side", None)?;
        let side = AxisSide::parse(&side_str)?;
        let kind_str: String = field(tbl, "kind", None)?;
        let mut axis = match kind_str.as_str() {
            "converted" => {
                let t_item = tbl
                    .get("transform")
                    .ok_or_else(|| invalid("converted secondary axis requires transform"))?;
                Self::converted(side, UnitTransform::from_recipe_item(t_item)?)?
            }
            "independent" => {
                if tbl.contains_key("transform") {
                    return Err(invalid(
                        "independent secondary axis cannot specify transform",
                    ));
                }
                Self::independent(side)
            }
            other => {
                return Err(invalid(format!(
                    "secondary axis kind must be 'converted' or 'independent'; got {other:?}"
                )));
            }
        };
        if let Some(label) = tbl.get("label") {
            axis.options.label =
                Some(Text::decode(label, None)?.require_recipe_content("secondary axis title")?);
        }
        if let Some(win) = tbl.get("window") {
            axis = axis.apply_recipe_window(win)?;
        }
        if let Some(scale) = tbl.get("scale") {
            axis = axis.scale(AxisScale::from_recipe_item(scale)?)?;
        }
        if let Some(rev) = tbl.get("reversed") {
            let flag: bool = Codec::decode(rev, None)?;
            axis = axis.reversed(flag)?;
        }
        if let Some(breaks) = tbl.get("breaks") {
            let arr = breaks
                .as_array()
                .ok_or_else(|| invalid("secondary axis breaks must be an array"))?;
            let mut list = Vec::new();
            for entry in arr {
                let pair: Vec<f64> = Codec::decode(&Item::Value(entry.clone()), None)?;
                if pair.len() != 2 {
                    return Err(invalid("each axis break must be [lower, upper]"));
                }
                list.push(AxisInterval::open(pair[0], pair[1])?);
            }
            axis = axis.breaks(list)?;
        }
        if let Some(ticks) = tbl.get("exact_ticks") {
            axis.apply_recipe_exact_ticks(ticks)?;
        }
        if let Some(gen) = tbl.get("generation") {
            axis.options.generation = TickGeneration::from_recipe_value(gen)?;
        }
        if let Some(tg) = tbl.get("time_generation") {
            let policy = crate::coordinates::TimeTicks::from_recipe_value(tg).map_err(|err| {
                err.with_prefix(&format!("secondary axis {side_str}.time_generation"))
            })?;
            axis.options = axis.options.time_generation(policy);
        }
        if let Some(fmt) = tbl.get("format") {
            axis.options.format = Some(Arc::new(NumericFormat::from_recipe_value(fmt)?));
        }
        if let Some(minor) = tbl.get("minor_ticks") {
            axis.options.minor_ticks = MinorTicks::from_recipe_item(minor)?;
        }
        if let Some(mfmt) = tbl.get("minor_format") {
            axis.options.minor_ticks.format =
                Some(Arc::new(NumericFormat::from_recipe_value(mfmt)?));
        }
        if let Some(vis) = tbl.get("visible") {
            axis.options.visible = Codec::decode(vis, None)?;
        }
        if let Some(unit) = tbl.get("result_unit") {
            axis.options.result_unit = Some(Codec::decode(unit, None)?);
        }
        axis.validate()?;
        Ok(axis)
    }
}

#[cfg(test)]
mod tests {
    use super::{AxisSide, SecondaryAxis, UnitTransform};

    #[test]
    fn unit_transforms_invert_and_reject_singularities() {
        // Celsius -> Fahrenheit
        let c_to_f = UnitTransform::affine(1.8, 32.0).expect("valid affine");
        assert!((c_to_f.forward(100.0).expect("fwd") - 212.0).abs() < 1e-12);
        assert!((c_to_f.inverse(32.0).expect("inv") - 0.0).abs() < 1e-12);
        assert!(UnitTransform::affine(0.0, 1.0).is_err());

        // Wavelength -> wavenumber
        let recip = UnitTransform::reciprocal(10_000.0).expect("valid recip");
        assert!((recip.forward(500.0).expect("fwd") - 20.0).abs() < 1e-12);
        assert!(recip.forward(0.0).is_err());

        // Converted rejects explicit limits.
        let conv = SecondaryAxis::converted(AxisSide::Top, c_to_f).expect("conv");
        assert!(conv.limits(0.0, 100.0).is_err());
    }
}
