//! Secondary axes (converted via manual numeric transforms or independent measurements).

use std::fmt;
use std::sync::Arc;

use toml_edit::{InlineTable, Item, Value};

use crate::coordinates::{AxisInterval, AxisScale, AxisTick, MinorTicks, TickGeneration};
use crate::numeric::format::NumericFormat;
use crate::recipe::codec::{field, invalid, table, Codec};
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
        })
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
        let tbl = table(item, &["kind", "scale", "offset", "constant"])?;
        let kind: String = field(tbl, "kind", None)?;
        match kind.as_str() {
            "affine" => {
                let scale: f64 = field(tbl, "scale", None)?;
                let offset: f64 = field(tbl, "offset", Some(0.0))?;
                Self::affine(scale, offset)
            }
            "reciprocal" => {
                let constant: f64 = field(tbl, "constant", None)?;
                Self::reciprocal(constant)
            }
            other => Err(invalid(format!(
                "unknown secondary axis transform kind {other:?}"
            ))),
        }
    }
}

/// Complete presentation and domain options for a secondary or floating axis.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisOptions {
    /// Optional axis title.
    pub label: Option<Text>,
    /// Explicit strictly ascending numeric limits (only for independent axes).
    pub window: Option<(f64, f64)>,
    /// Continuous numeric scale (only for independent axes).
    pub scale: AxisScale,
    /// Visual direction reversal (only for independent axes).
    pub reversed: bool,
    /// Disjoint open-interval axis breaks (only for independent axes).
    pub breaks: Vec<AxisInterval>,
    /// Optional explicit tick positions and labels.
    pub exact_ticks: Option<Vec<AxisTick>>,
    /// Automatic tick generation policy.
    pub generation: TickGeneration,
    /// Optional numeric tick formatter (shared with `NumericTarget::secondary_tick` / `floating_tick`).
    pub format: Option<Arc<NumericFormat>>,
    /// Minor tick configuration (format shared with `*_minor_tick`).
    pub minor_ticks: MinorTicks,
    /// Whether this axis is rendered (hidden axes retain validation and overrides).
    pub visible: bool,
    /// Optional literal unit label annotation for converted/independent axis metadata.
    pub result_unit: Option<String>,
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
            generation: TickGeneration::automatic(),
            format: None,
            minor_ticks: MinorTicks::none(),
            visible: true,
            result_unit: None,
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
        self
    }

    /// Set strictly ascending finite limits.
    pub fn limits(mut self, min: f64, max: f64) -> Result<Self> {
        if !min.is_finite() || !max.is_finite() || min >= max {
            return Err(Error::Data(
                format!("axis limits must be finite with min < max; got ({min}, {max})").into(),
            ));
        }
        self.window = Some((min, max));
        Ok(self)
    }

    /// Set the axis continuous scale.
    #[must_use]
    pub fn scale(mut self, scale: AxisScale) -> Self {
        self.scale = scale;
        self
    }

    /// Reverse visual direction.
    #[must_use]
    pub const fn reversed(mut self, reversed: bool) -> Self {
        self.reversed = reversed;
        self
    }

    /// Set disjoint open finite breaks.
    pub fn breaks(mut self, breaks: impl IntoIterator<Item = AxisInterval>) -> Result<Self> {
        let raw: Vec<_> = breaks.into_iter().collect();
        self.breaks = crate::coordinates::scale::normalize_breaks(&raw, "secondary axis")?;
        Ok(self)
    }

    /// Set explicit ticks.
    #[must_use]
    pub fn ticks(mut self, ticks: Vec<AxisTick>) -> Self {
        self.exact_ticks = Some(ticks);
        self
    }

    /// Set tick generation policy.
    #[must_use]
    pub fn generation(mut self, generation: TickGeneration) -> Self {
        self.generation = generation;
        self
    }

    /// Set or clear major tick formatter.
    #[must_use]
    pub fn format(mut self, format: Option<NumericFormat>) -> Self {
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
        self
    }

    /// Set axis visibility.
    #[must_use]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Record a display unit label for this manual axis (`B08` metadata; no automatic unit engine).
    #[must_use]
    pub fn result_unit(mut self, unit: impl Into<String>) -> Self {
        self.result_unit = Some(unit.into());
        self
    }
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
        self.options.exact_ticks = Some(ticks);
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

    /// Validate internal consistency of this secondary axis declaration.
    pub fn validate(&self) -> Result<()> {
        match &self.kind {
            SecondaryAxisKind::Converted(transform) => {
                transform.validate()?;
                if self.options.window.is_some() {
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
                    let _ = self
                        .options
                        .scale
                        .validate_range((lo, hi), "secondary axis")?;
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
            grammar::optional::<String>("label"),
            grammar::custom("window", false, |ctx| grammar::pair(ctx.reference::<f64>())),
            grammar::custom("scale", false, |_| AxisScale::schema()),
            grammar::optional::<bool>("reversed"),
            grammar::custom(
                "breaks",
                false,
                |ctx| serde_json::json!({ "type": "array", "items": grammar::pair(ctx.reference::<f64>()) }),
            ),
            grammar::custom("generation", false, TickGeneration::schema),
            grammar::custom("format", false, NumericFormat::schema),
            grammar::custom("minor_ticks", false, |_| MinorTicks::schema()),
            grammar::custom("minor_format", false, NumericFormat::schema),
            grammar::optional::<bool>("visible"),
            grammar::optional::<String>("result_unit"),
        ];
        grammar::record(ctx, fields)
    }

    pub(crate) fn recipe_value(&self) -> Result<Value> {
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
            let text = label.as_str();
            if !text.is_empty() {
                out.insert("label", text.into());
            }
        }
        if let Some((lo, hi)) = self.options.window {
            out.insert("window", vec![lo, hi].encode());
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
        if !self.options.generation.is_automatic() {
            out.insert("generation", self.options.generation.recipe_value()?);
        }
        if let Some(fmt) = &self.options.format {
            out.insert("format", fmt.recipe_value()?);
        }
        if self.options.minor_ticks.is_enabled() || self.options.minor_ticks.labels_visible() {
            out.insert("minor_ticks", self.options.minor_ticks.recipe_value());
        }
        if let Some(mfmt) = &self.options.minor_ticks.format {
            out.insert("minor_format", mfmt.recipe_value()?);
        }
        if !self.options.visible {
            out.insert("visible", false.into());
        }
        if let Some(unit) = &self.options.result_unit {
            out.insert("result_unit", unit.as_str().into());
        }
        Ok(out.into())
    }

    pub(crate) fn from_recipe_item(item: &Item) -> Result<Self> {
        let tbl = table(
            item,
            &[
                "side",
                "kind",
                "transform",
                "label",
                "window",
                "scale",
                "reversed",
                "breaks",
                "generation",
                "format",
                "minor_ticks",
                "minor_format",
                "visible",
                "result_unit",
            ],
        )?;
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
            let text: String = Codec::decode(label, None)?;
            axis.options.label = Some(Text::from(text));
        }
        if let Some(win) = tbl.get("window") {
            let pair: Vec<f64> = Codec::decode(win, None)?;
            if pair.len() != 2 {
                return Err(invalid("secondary axis window requires [min, max]"));
            }
            axis = axis.limits(pair[0], pair[1])?;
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
        if let Some(gen) = tbl.get("generation") {
            axis.options.generation = TickGeneration::from_recipe_value(gen)?;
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
