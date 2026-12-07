//! Exact temporal axis bounds, windows, calendar/elapsed locators and integer-difference projection.

use std::fmt;
use std::sync::Arc;

use chrono::{Duration as ChronoDuration, NaiveDate, NaiveDateTime, NaiveTime};

use crate::coordinates::{AxisRef, TickGeneration};
use crate::data::{
    AxisValueType, Date, Duration, DurationUnit, LocalTimestamp, TimeZone, Timestamp,
};
use crate::formatting::NumericOwner;
use crate::{Error, Result};

/// Discriminant for the three exact temporal axis families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TemporalKind {
    /// Proleptic Gregorian calendar days.
    Date,
    /// Exact UTC instants with optional source/display timezone metadata.
    Instant,
    /// Signed elapsed nanosecond durations.
    Duration,
}

impl TemporalKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::Instant => "instant",
            Self::Duration => "duration",
        }
    }
}

/// One typed coordinate position along a continuous or temporal axis.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum AxisValue {
    /// Continuous numeric value.
    Numeric(f64),
    /// Proleptic Gregorian calendar day.
    Date(Date),
    /// Exact UTC instant.
    Instant(Timestamp),
    /// Signed elapsed duration.
    Duration(Duration),
}

impl From<f64> for AxisValue {
    fn from(value: f64) -> Self {
        Self::Numeric(value)
    }
}

impl From<Date> for AxisValue {
    fn from(value: Date) -> Self {
        Self::Date(value)
    }
}

impl From<Timestamp> for AxisValue {
    fn from(value: Timestamp) -> Self {
        Self::Instant(value)
    }
}

impl From<Duration> for AxisValue {
    fn from(value: Duration) -> Self {
        Self::Duration(value)
    }
}

impl AxisValue {
    /// Exact value type discriminant.
    #[must_use]
    pub const fn value_type(&self) -> AxisValueType {
        match self {
            Self::Numeric(_) => AxisValueType::Numeric,
            Self::Date(_) => AxisValueType::Date,
            Self::Instant(_) => AxisValueType::Instant,
            Self::Duration(_) => AxisValueType::Duration,
        }
    }

    pub(crate) const fn type_name(&self) -> &'static str {
        match self {
            Self::Numeric(_) => "numeric",
            Self::Date(_) => "date",
            Self::Instant(_) => "instant",
            Self::Duration(_) => "duration",
        }
    }

    pub(crate) const fn temporal_kind(&self) -> Option<TemporalKind> {
        match self {
            Self::Numeric(_) => None,
            Self::Date(_) => Some(TemporalKind::Date),
            Self::Instant(_) => Some(TemporalKind::Instant),
            Self::Duration(_) => Some(TemporalKind::Duration),
        }
    }

    /// Borrow numeric value when present.
    #[must_use]
    pub const fn as_numeric(&self) -> Option<f64> {
        match self {
            Self::Numeric(value) => Some(*value),
            _ => None,
        }
    }

    /// Borrow Gregorian date when present.
    #[must_use]
    pub const fn as_date(&self) -> Option<Date> {
        match self {
            Self::Date(value) => Some(*value),
            _ => None,
        }
    }

    /// Borrow exact instant when present.
    #[must_use]
    pub const fn as_instant(&self) -> Option<&Timestamp> {
        match self {
            Self::Instant(value) => Some(value),
            _ => None,
        }
    }

    /// Borrow exact duration when present.
    #[must_use]
    pub const fn as_duration(&self) -> Option<Duration> {
        match self {
            Self::Duration(value) => Some(*value),
            _ => None,
        }
    }

    pub(crate) const fn exact_temporal(&self) -> Option<i128> {
        match self {
            Self::Numeric(_) => None,
            Self::Date(date) => Some(date.days_since_epoch() as i128),
            Self::Instant(instant) => Some(instant.unix_ns()),
            Self::Duration(duration) => Some(duration.nanoseconds()),
        }
    }

    pub(crate) fn from_exact_temporal(kind: TemporalKind, raw: i128) -> Result<Self> {
        match kind {
            TemporalKind::Date => {
                let days = i64::try_from(raw).map_err(|_| {
                    Error::Data("date position exceeds signed 64-bit day range".into())
                })?;
                Ok(Self::Date(Date::from_days_since_epoch(days)?))
            }
            TemporalKind::Instant => Ok(Self::Instant(Timestamp::from_unix_ns(raw)?)),
            TemporalKind::Duration => Ok(Self::Duration(Duration::from_nanos(raw))),
        }
    }
}

/// One typed endpoint for an explicit axis window.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisBound(pub(crate) AxisValue);

impl AxisBound {
    /// Inspect the underlying typed coordinate value.
    #[must_use]
    pub const fn value(&self) -> &AxisValue {
        &self.0
    }
}

impl From<f64> for AxisBound {
    fn from(value: f64) -> Self {
        Self(AxisValue::Numeric(value))
    }
}

impl From<Date> for AxisBound {
    fn from(value: Date) -> Self {
        Self(AxisValue::Date(value))
    }
}

impl From<Timestamp> for AxisBound {
    fn from(value: Timestamp) -> Self {
        Self(AxisValue::Instant(value))
    }
}

impl From<Duration> for AxisBound {
    fn from(value: Duration) -> Self {
        Self(AxisValue::Duration(value))
    }
}

impl From<AxisValue> for AxisBound {
    fn from(value: AxisValue) -> Self {
        Self(value)
    }
}

/// Validated strictly ascending explicit axis window.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisWindow {
    pub(crate) lower: AxisValue,
    pub(crate) upper: AxisValue,
}

impl AxisWindow {
    /// Construct a finite strictly ascending numeric window.
    pub fn numeric(lower: f64, upper: f64) -> Result<Self> {
        if !lower.is_finite() || !upper.is_finite() || lower >= upper {
            return Err(Error::Data(
                format!("numeric axis window must be finite and strictly ascending; got {lower}..{upper}")
                    .into(),
            ));
        }
        Ok(Self {
            lower: AxisValue::Numeric(lower),
            upper: AxisValue::Numeric(upper),
        })
    }

    /// Construct a strictly ascending Gregorian date window.
    pub fn dates(lower: Date, upper: Date) -> Result<Self> {
        if lower.days_since_epoch() >= upper.days_since_epoch() {
            return Err(Error::Data(
                format!("date axis window must be strictly ascending; got {lower}..{upper}").into(),
            ));
        }
        Ok(Self {
            lower: AxisValue::Date(lower),
            upper: AxisValue::Date(upper),
        })
    }

    /// Construct a strictly ascending exact UTC instant window.
    pub fn time(lower: Timestamp, upper: Timestamp) -> Result<Self> {
        if lower.unix_ns() >= upper.unix_ns() {
            return Err(Error::Data(
                format!(
                    "instant axis window must be strictly ascending; got {}..{} ns",
                    lower.unix_ns(),
                    upper.unix_ns()
                )
                .into(),
            ));
        }
        Ok(Self {
            lower: AxisValue::Instant(lower),
            upper: AxisValue::Instant(upper),
        })
    }

    /// Construct a strictly ascending signed elapsed duration window.
    pub fn durations(lower: Duration, upper: Duration) -> Result<Self> {
        if lower.nanoseconds() >= upper.nanoseconds() {
            return Err(Error::Data(
                format!(
                    "duration axis window must be strictly ascending; got {}..{} ns",
                    lower.nanoseconds(),
                    upper.nanoseconds()
                )
                .into(),
            ));
        }
        Ok(Self {
            lower: AxisValue::Duration(lower),
            upper: AxisValue::Duration(upper),
        })
    }

    /// Construct a strictly ascending window from two typed bounds of the same kind.
    pub fn from_bounds(lower: AxisBound, upper: AxisBound) -> Result<Self> {
        match (lower.0, upper.0) {
            (AxisValue::Numeric(a), AxisValue::Numeric(b)) => Self::numeric(a, b),
            (AxisValue::Date(a), AxisValue::Date(b)) => Self::dates(a, b),
            (AxisValue::Instant(a), AxisValue::Instant(b)) => Self::time(a, b),
            (AxisValue::Duration(a), AxisValue::Duration(b)) => Self::durations(a, b),
            (a, b) => Err(Error::Data(
                format!(
                    "axis window endpoints must have matching types; got {} and {}",
                    a.type_name(),
                    b.type_name()
                )
                .into(),
            )),
        }
    }

    /// Lower endpoint of the window.
    #[must_use]
    pub const fn lower(&self) -> &AxisValue {
        &self.lower
    }

    /// Upper endpoint of the window.
    #[must_use]
    pub const fn upper(&self) -> &AxisValue {
        &self.upper
    }
}

/// Exact authored temporal window stored on `AuthoredAxisSpec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TemporalWindow {
    Date(Date, Date),
    Instant(Timestamp, Timestamp),
    Duration(Duration, Duration),
}

impl TemporalWindow {
    pub(crate) const fn kind(&self) -> TemporalKind {
        match self {
            Self::Date(_, _) => TemporalKind::Date,
            Self::Instant(_, _) => TemporalKind::Instant,
            Self::Duration(_, _) => TemporalKind::Duration,
        }
    }

    pub(crate) const fn exact_pair(&self) -> (i128, i128) {
        match self {
            Self::Date(a, b) => (a.days_since_epoch() as i128, b.days_since_epoch() as i128),
            Self::Instant(a, b) => (a.unix_ns(), b.unix_ns()),
            Self::Duration(a, b) => (a.nanoseconds(), b.nanoseconds()),
        }
    }

    pub(crate) fn validate(&self, axis: &str) -> Result<()> {
        let (lo, hi) = self.exact_pair();
        if lo >= hi {
            return Err(Error::Data(
                format!(
                    "{axis} {} limits must be strictly ascending",
                    self.kind().label()
                )
                .into(),
            ));
        }
        Ok(())
    }
}

/// Exact authored temporal major ticks stored on `AuthoredAxisSpec`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TemporalExactTick {
    pub(crate) position: AxisValue,
    pub(crate) label: String,
}

impl Eq for TemporalExactTick {}

/// Calendar stepping unit for [`TimeTicks::calendar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarUnit {
    /// Whole calendar years.
    Year,
    /// Calendar quarters (3 months).
    Quarter,
    /// Calendar months.
    Month,
    /// Calendar weeks (7 days, Monday aligned).
    Week,
    /// Calendar days.
    Day,
    /// Local wall-clock hours.
    Hour,
    /// Local wall-clock minutes.
    Minute,
    /// Whole seconds.
    Second,
}

impl CalendarUnit {
    /// Canonical lowercase recipe/Python name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Quarter => "quarter",
            Self::Month => "month",
            Self::Week => "week",
            Self::Day => "day",
            Self::Hour => "hour",
            Self::Minute => "minute",
            Self::Second => "second",
        }
    }

    /// Parse canonical lowercase name.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "year" => Ok(Self::Year),
            "quarter" => Ok(Self::Quarter),
            "month" => Ok(Self::Month),
            "week" => Ok(Self::Week),
            "day" => Ok(Self::Day),
            "hour" => Ok(Self::Hour),
            "minute" => Ok(Self::Minute),
            "second" => Ok(Self::Second),
            _ => Err(Error::Data(
                format!("unknown calendar unit {name:?}").into(),
            )),
        }
    }
}

/// Explicit temporal label format specification.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TimeFormat {
    pattern: String,
}

impl TimeFormat {
    /// Format temporal ticks with an explicit strftime-style pattern string.
    pub fn pattern(pattern: impl Into<String>) -> Result<Self> {
        let pattern = pattern.into();
        if pattern.is_empty() {
            return Err(Error::Data("time format pattern must not be empty".into()));
        }
        // Probe format validity on Unix epoch immediately so bad specifiers fail at construction.
        let epoch = chrono::DateTime::from_timestamp(0, 0).expect("epoch valid");
        let mut scratch = String::new();
        fmt::write(&mut scratch, format_args!("{}", epoch.format(&pattern)))
            .map_err(|_| Error::Data(format!("invalid time format pattern {pattern:?}").into()))?;
        Ok(Self { pattern })
    }

    /// Borrow the explicit pattern string.
    #[must_use]
    pub fn get_pattern(&self) -> Option<&str> {
        Some(&self.pattern)
    }
}

/// Return value of a custom [`TimeTicks::function`] locator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeTickPositions {
    /// Exact proleptic Gregorian dates.
    Dates(Vec<Date>),
    /// Exact UTC instants.
    Instants(Vec<Timestamp>),
    /// Exact signed elapsed durations.
    Durations(Vec<Duration>),
}

impl TimeTickPositions {
    pub(crate) const fn kind(&self) -> TemporalKind {
        match self {
            Self::Dates(_) => TemporalKind::Date,
            Self::Instants(_) => TemporalKind::Instant,
            Self::Durations(_) => TemporalKind::Duration,
        }
    }

    pub(crate) fn exact_values(&self) -> Vec<i128> {
        match self {
            Self::Dates(values) => values
                .iter()
                .map(|d| i128::from(d.days_since_epoch()))
                .collect(),
            Self::Instants(values) => values.iter().map(Timestamp::unix_ns).collect(),
            Self::Durations(values) => values.iter().map(|d| d.nanoseconds()).collect(),
        }
    }
}

/// Borrowed immutable view passed to a custom [`TimeTicks::function`] locator.
pub struct TimeTickContext<'a> {
    axis: AxisRef,
    owner: NumericOwner<'a>,
    span_pixels: f64,
    display_zone: Option<&'a TimeZone>,
    lower: AxisValue,
    upper: AxisValue,
}

impl<'a> TimeTickContext<'a> {
    pub(crate) fn new(
        axis: AxisRef,
        owner: NumericOwner<'a>,
        span_pixels: f64,
        display_zone: Option<&'a TimeZone>,
        lower: AxisValue,
        upper: AxisValue,
    ) -> Self {
        Self {
            axis,
            owner,
            span_pixels,
            display_zone,
            lower,
            upper,
        }
    }

    /// Target coordinate axis.
    #[must_use]
    pub fn axis(&self) -> AxisRef {
        self.axis.clone()
    }

    /// Native panel ownership context.
    #[must_use]
    pub const fn owner(&self) -> NumericOwner<'a> {
        NumericOwner(self.owner.0)
    }

    /// Assigned parallel CSS pixel span of this axis.
    #[must_use]
    pub const fn span_pixels(&self) -> f64 {
        self.span_pixels
    }

    /// Effective display timezone for instant axes; `None` for dates and durations.
    #[must_use]
    pub const fn display_zone(&self) -> Option<&'a TimeZone> {
        self.display_zone
    }

    /// Exact typed domain endpoints `(lower, upper)`.
    #[must_use]
    pub fn domain(&self) -> (&AxisValue, &AxisValue) {
        (&self.lower, &self.upper)
    }

    /// Exact date domain endpoints when this axis carries dates.
    #[must_use]
    pub const fn date_domain(&self) -> Option<(Date, Date)> {
        match (&self.lower, &self.upper) {
            (AxisValue::Date(a), AxisValue::Date(b)) => Some((*a, *b)),
            _ => None,
        }
    }

    /// Exact instant domain endpoints when this axis carries UTC instants.
    #[must_use]
    pub const fn instant_domain(&self) -> Option<(&Timestamp, &Timestamp)> {
        match (&self.lower, &self.upper) {
            (AxisValue::Instant(a), AxisValue::Instant(b)) => Some((a, b)),
            _ => None,
        }
    }

    /// Exact duration domain endpoints when this axis carries signed durations.
    #[must_use]
    pub const fn duration_domain(&self) -> Option<(Duration, Duration)> {
        match (&self.lower, &self.upper) {
            (AxisValue::Duration(a), AxisValue::Duration(b)) => Some((*a, *b)),
            _ => None,
        }
    }
}

type TimeLocatorFn =
    dyn for<'a> Fn(&TimeTickContext<'a>) -> Result<TimeTickPositions> + Send + Sync + 'static;

#[derive(Clone)]
pub(crate) struct TimeLocator(Arc<TimeLocatorFn>);

impl TimeLocator {
    fn new<F>(function: F) -> Self
    where
        F: for<'a> Fn(&TimeTickContext<'a>) -> Result<TimeTickPositions> + Send + Sync + 'static,
    {
        Self(Arc::new(function))
    }

    pub(crate) fn call(&self, context: &TimeTickContext<'_>) -> Result<TimeTickPositions> {
        (self.0)(context)
    }

    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0).cast::<()>() as usize
    }
}

impl PartialEq for TimeLocator {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}
impl Eq for TimeLocator {}

impl fmt::Debug for TimeLocator {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "TimeLocator({:#x})", self.identity())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TimeTickKind {
    Automatic,
    Calendar { unit: CalendarUnit, step: u32 },
    Elapsed(Duration),
    Function(TimeLocator),
}

/// Generated tick policy for `Date`, `Instant`, and `Duration` axes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeTicks {
    kind: TimeTickKind,
    zone: Option<TimeZone>,
    format: Option<TimeFormat>,
}

impl Default for TimeTicks {
    fn default() -> Self {
        Self::automatic()
    }
}

impl TimeTicks {
    /// Renderer-chosen automatic calendar or elapsed tick spacing.
    #[must_use]
    pub const fn automatic() -> Self {
        Self {
            kind: TimeTickKind::Automatic,
            zone: None,
            format: None,
        }
    }

    /// Calendar-aligned stepping with default `step = 1`, effective axis zone and default format.
    #[must_use]
    pub const fn calendar(unit: CalendarUnit) -> Self {
        Self {
            kind: TimeTickKind::Calendar { unit, step: 1 },
            zone: None,
            format: None,
        }
    }

    /// Fixed positive elapsed duration stepping.
    pub fn elapsed(duration: Duration) -> Result<Self> {
        if duration.nanoseconds() <= 0 {
            return Err(Error::Data(
                "elapsed tick duration must be strictly positive".into(),
            ));
        }
        Ok(Self {
            kind: TimeTickKind::Elapsed(duration),
            zone: None,
            format: None,
        })
    }

    /// Custom temporal locator callback invoked during preparation with exact endpoints.
    pub fn function<F>(locator: F) -> Self
    where
        F: for<'a> Fn(&TimeTickContext<'a>) -> Result<TimeTickPositions> + Send + Sync + 'static,
    {
        Self {
            kind: TimeTickKind::Function(TimeLocator::new(locator)),
            zone: None,
            format: None,
        }
    }

    /// Set positive step multiplier for a [`Self::calendar`] locator.
    pub fn step(mut self, step: u32) -> Result<Self> {
        if step == 0 {
            return Err(Error::Data(
                "calendar tick step must be strictly positive".into(),
            ));
        }
        match &mut self.kind {
            TimeTickKind::Calendar { step: slot, .. } => {
                *slot = step;
                Ok(self)
            }
            _ => Err(Error::Data(
                "step applies only to calendar TimeTicks".into(),
            )),
        }
    }

    /// Override the display timezone used by both locator and formatter on instant axes.
    pub fn zone(mut self, zone: TimeZone) -> Result<Self> {
        zone.resolve_zone()?;
        self.zone = Some(zone);
        Ok(self)
    }

    /// Override the label pattern used when rendering generated temporal tick positions.
    #[must_use]
    pub fn format(mut self, format: TimeFormat) -> Self {
        self.format = Some(format);
        self
    }

    /// Calendar unit if configured via [`Self::calendar`].
    #[must_use]
    pub const fn get_calendar_unit(&self) -> Option<CalendarUnit> {
        match self.kind {
            TimeTickKind::Calendar { unit, .. } => Some(unit),
            _ => None,
        }
    }

    /// Calendar step multiplier if configured via [`Self::calendar`].
    #[must_use]
    pub const fn get_step(&self) -> Option<u32> {
        match self.kind {
            TimeTickKind::Calendar { step, .. } => Some(step),
            _ => None,
        }
    }

    /// Elapsed duration step if configured via [`Self::elapsed`].
    #[must_use]
    pub const fn get_elapsed(&self) -> Option<Duration> {
        match self.kind {
            TimeTickKind::Elapsed(duration) => Some(duration),
            _ => None,
        }
    }

    /// Explicit display timezone override, if any.
    #[must_use]
    pub const fn get_zone(&self) -> Option<&TimeZone> {
        self.zone.as_ref()
    }

    /// Explicit time format override, if any.
    #[must_use]
    pub const fn get_format(&self) -> Option<&TimeFormat> {
        self.format.as_ref()
    }

    /// Whether this policy uses an application callback.
    #[must_use]
    pub const fn is_function(&self) -> bool {
        matches!(self.kind, TimeTickKind::Function(_))
    }

    /// Whether this policy carries no explicit rule, zone, or format override.
    #[must_use]
    pub const fn is_automatic(&self) -> bool {
        matches!(self.kind, TimeTickKind::Automatic) && self.zone.is_none() && self.format.is_none()
    }

    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<()> {
        match &self.kind {
            TimeTickKind::Automatic => round.observe_count(0)?,
            TimeTickKind::Calendar { unit, step } => {
                round.observe_count(1)?;
                round.observe_count(*unit as usize)?;
                round.observe_count(*step as usize)?;
            }
            TimeTickKind::Elapsed(duration) => {
                round.observe_count(2)?;
                let ns = duration.nanoseconds();
                round.observe_count(usize::from(ns < 0))?;
                let abs = ns.unsigned_abs();
                round.observe_count((abs & 0xffff_ffff) as usize)?;
                round.observe_count(((abs >> 32) & 0xffff_ffff) as usize)?;
                round.observe_count(((abs >> 64) & 0xffff_ffff) as usize)?;
                round.observe_count(((abs >> 96) & 0xffff_ffff) as usize)?;
            }
            TimeTickKind::Function(locator) => {
                round.observe_count(3)?;
                round.observe_count(locator.identity())?;
            }
        }
        match &self.zone {
            None => round.observe_count(0)?,
            Some(TimeZone::FixedOffset(offset)) => {
                round.observe_count(1)?;
                round.observe_count(usize::from(*offset < 0))?;
                round.observe_count(offset.unsigned_abs() as usize)?;
            }
            Some(TimeZone::Iana(name)) => {
                round.observe_count(2)?;
                round.observe_string(name)?;
            }
        }
        match &self.format {
            None => round.observe_count(0),
            Some(format) => {
                round.observe_count(1)?;
                round.observe_string(&format.pattern)
            }
        }
    }

    /// Validate that this policy matches a specific temporal axis kind.
    pub(crate) fn validate_for(&self, kind: TemporalKind, axis: &str) -> Result<()> {
        if self.zone.is_some() && kind != TemporalKind::Instant {
            return Err(Error::Data(
                format!(
                    "{axis}: display timezone override is only valid on instant axes, not {} axes",
                    kind.label()
                )
                .into(),
            ));
        }
        match (&self.kind, kind) {
            (TimeTickKind::Calendar { unit, .. }, TemporalKind::Date)
                if matches!(
                    unit,
                    CalendarUnit::Hour | CalendarUnit::Minute | CalendarUnit::Second
                ) =>
            {
                Err(Error::Data(
                    format!(
                        "{axis}: sub-day calendar unit {:?} is invalid on a date axis",
                        unit.as_str()
                    )
                    .into(),
                ))
            }
            (TimeTickKind::Calendar { .. }, TemporalKind::Duration) => Err(Error::Data(
                format!("{axis}: calendar TimeTicks cannot be used on a duration axis; use TimeTicks::elapsed")
                    .into(),
            )),
            (TimeTickKind::Elapsed(duration), TemporalKind::Date) => {
                const DAY_NS: i128 = 86_400 * 1_000_000_000;
                if duration.nanoseconds() % DAY_NS != 0 {
                    return Err(Error::Data(
                        format!("{axis}: elapsed TimeTicks on a date axis must be a whole positive number of days")
                            .into(),
                    ));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn schema(ctx: &mut crate::recipe::schema::Schema) -> serde_json::Value {
        use crate::recipe::schema::{self as grammar, Field};
        let _ = ctx;
        let units = [
            "year", "quarter", "month", "week", "day", "hour", "minute", "second",
        ];
        let zone_schema = serde_json::json!({
            "oneOf": [
                { "type": "string", "minLength": 1 },
                { "type": "integer", "minimum": -86399, "maximum": 86399 }
            ]
        });
        let fields: &[Field] = &[
            grammar::optional::<String>("mode"),
            grammar::optional::<String>("unit"),
            grammar::optional::<u32>("step"),
            grammar::optional::<String>("elapsed_ns"),
            grammar::optional::<String>("format"),
        ];
        let _ = fields;
        serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "kind": { "type": "string", "enum": ["automatic", "calendar", "elapsed"] },
                "unit": { "type": "string", "enum": units },
                "step": { "type": "integer", "minimum": 1 },
                "elapsed_ns": { "type": "string", "pattern": "^[1-9][0-9]*$" },
                "zone": zone_schema,
                "format": { "type": "string", "minLength": 1 }
            }
        })
    }

    pub(crate) fn recipe_value(&self) -> Result<toml_edit::Value> {
        let mut table = toml_edit::InlineTable::new();
        match &self.kind {
            TimeTickKind::Automatic => {
                table.insert("kind", toml_edit::Value::from("automatic"));
            }
            TimeTickKind::Calendar { unit, step } => {
                table.insert("kind", toml_edit::Value::from("calendar"));
                table.insert("unit", toml_edit::Value::from(unit.as_str()));
                if *step != 1 {
                    table.insert("step", toml_edit::Value::from(i64::from(*step)));
                }
            }
            TimeTickKind::Elapsed(duration) => {
                table.insert("kind", toml_edit::Value::from("elapsed"));
                table.insert(
                    "elapsed_ns",
                    toml_edit::Value::from(duration.nanoseconds().to_string()),
                );
            }
            TimeTickKind::Function(_) => {
                return Err(Error::Data(
                    "custom TimeTicks callback function cannot be exported to a portable recipe"
                        .into(),
                ));
            }
        }
        if let Some(zone) = &self.zone {
            match zone {
                TimeZone::Iana(name) => {
                    table.insert("zone", toml_edit::Value::from(name.as_str()));
                }
                TimeZone::FixedOffset(seconds) => {
                    table.insert("zone", toml_edit::Value::from(i64::from(*seconds)));
                }
            }
        }
        if let Some(format) = &self.format {
            table.insert("format", toml_edit::Value::from(format.pattern.as_str()));
        }
        Ok(toml_edit::Value::InlineTable(table))
    }

    pub(crate) fn from_recipe_value(item: &toml_edit::Item) -> Result<Self> {
        let table = item
            .as_table_like()
            .ok_or_else(|| Error::Data("time tick generation must be a table".into()))?;
        for (key, _) in table.iter() {
            if !matches!(
                key,
                "kind" | "unit" | "step" | "elapsed_ns" | "zone" | "format"
            ) {
                return Err(Error::Data(
                    format!("unknown time tick generation field {key:?}").into(),
                ));
            }
        }
        let kind = table
            .get("kind")
            .and_then(toml_edit::Item::as_str)
            .unwrap_or("automatic");
        let mut ticks = match kind {
            "automatic" => {
                if table.get("unit").is_some()
                    || table.get("step").is_some()
                    || table.get("elapsed_ns").is_some()
                {
                    return Err(Error::Data(
                        "automatic time ticks do not accept unit, step, or elapsed_ns".into(),
                    ));
                }
                Self::automatic()
            }
            "calendar" => {
                if table.get("elapsed_ns").is_some() {
                    return Err(Error::Data(
                        "calendar time ticks do not accept elapsed_ns".into(),
                    ));
                }
                let unit_name = table
                    .get("unit")
                    .and_then(toml_edit::Item::as_str)
                    .ok_or_else(|| Error::Data("calendar time ticks require unit".into()))?;
                let mut t = Self::calendar(CalendarUnit::parse(unit_name)?);
                if let Some(step_item) = table.get("step") {
                    let step_raw = step_item.as_integer().ok_or_else(|| {
                        Error::Data("calendar tick step must be an integer".into())
                    })?;
                    let step = u32::try_from(step_raw)
                        .map_err(|_| Error::Data("calendar tick step out of range".into()))?;
                    t = t.step(step)?;
                }
                t
            }
            "elapsed" => {
                if table.get("unit").is_some() || table.get("step").is_some() {
                    return Err(Error::Data(
                        "elapsed time ticks do not accept unit or step".into(),
                    ));
                }
                let raw = table
                    .get("elapsed_ns")
                    .and_then(toml_edit::Item::as_str)
                    .ok_or_else(|| {
                        Error::Data("elapsed time ticks require elapsed_ns string".into())
                    })?;
                let ns = raw.parse::<i128>().map_err(|_| {
                    Error::Data(format!("invalid elapsed_ns integer {raw:?}").into())
                })?;
                Self::elapsed(Duration::from_nanos(ns))?
            }
            other => {
                return Err(Error::Data(
                    format!("unknown time tick generation kind {other:?}").into(),
                ));
            }
        };
        if let Some(zone_item) = table.get("zone") {
            let zone = if let Some(name) = zone_item.as_str() {
                TimeZone::iana(name)?
            } else if let Some(offset) = zone_item.as_integer() {
                let offset = i32::try_from(offset)
                    .map_err(|_| Error::Data("fixed timezone offset out of range".into()))?;
                TimeZone::fixed_offset(offset)?
            } else {
                return Err(Error::Data(
                    "time tick zone must be an IANA string or integer offset in seconds".into(),
                ));
            };
            ticks = ticks.zone(zone)?;
        }
        if let Some(fmt_item) = table.get("format") {
            let pattern = fmt_item
                .as_str()
                .ok_or_else(|| Error::Data("time tick format must be a pattern string".into()))?;
            ticks = ticks.format(TimeFormat::pattern(pattern)?);
        }
        Ok(ticks)
    }
}

/// Unified argument accepted by `x_tick_generation` and `y_tick_generation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxisTickPolicy {
    /// Numeric tick generation policy.
    Numeric(TickGeneration),
    /// Temporal tick generation policy.
    Time(TimeTicks),
}

impl From<TickGeneration> for AxisTickPolicy {
    fn from(value: TickGeneration) -> Self {
        Self::Numeric(value)
    }
}

impl From<TimeTicks> for AxisTickPolicy {
    fn from(value: TimeTicks) -> Self {
        Self::Time(value)
    }
}

/// Exact integer-difference projection frame for one prepared temporal axis.
#[derive(Debug, Clone)]
pub(crate) struct PreparedTemporalAxis {
    pub(crate) kind: TemporalKind,
    /// Reference origin subtracted in exact `i128` before converting to `f64`.
    pub(crate) origin: i128,
    /// `1.0` when span <= `2^53` (bit-for-bit exact `f64`), else exact positive scale divisor.
    pub(crate) divisor: f64,
    /// Exact prepared domain lower bound (after explicit window or auto range).
    pub(crate) lower: i128,
    /// Exact prepared domain upper bound (strictly greater than `lower`).
    pub(crate) upper: i128,
    /// Inherited default display timezone for instant axes.
    pub(crate) default_zone: Option<TimeZone>,
    /// Authored unit hint for duration axes.
    pub(crate) duration_unit: Option<DurationUnit>,
}

const MAX_EXACT_F64_INT: i128 = 1_i128 << 53;

impl PreparedTemporalAxis {
    #[expect(
        clippy::cast_precision_loss,
        reason = "divisor is only > 1.0 when span exceeds 2^53, after exact i128 subtraction"
    )]
    pub(crate) fn new(
        kind: TemporalKind,
        data_bounds: Option<(i128, i128)>,
        explicit_window: Option<(i128, i128)>,
        default_zone: Option<TimeZone>,
        duration_unit: Option<DurationUnit>,
    ) -> Result<Self> {
        let (lower, upper) = if let Some((lo, hi)) = explicit_window {
            if lo >= hi {
                return Err(Error::Data(
                    format!("{} axis window must be strictly ascending", kind.label()).into(),
                ));
            }
            (lo, hi)
        } else if let Some((min_v, max_v)) = data_bounds {
            if min_v == max_v {
                let half_pad: i128 = match kind {
                    TemporalKind::Date => 1,
                    TemporalKind::Instant => 1_000_000_000,
                    TemporalKind::Duration => duration_unit.map_or(1, DurationUnit::nanoseconds),
                };
                let lo = min_v.saturating_sub(half_pad);
                let hi = max_v.saturating_add(half_pad);
                if lo >= hi {
                    return Err(Error::Data(
                        format!(
                            "{} singleton domain overflows exact integer range",
                            kind.label()
                        )
                        .into(),
                    ));
                }
                (lo, hi)
            } else {
                let span = max_v.checked_sub(min_v).ok_or_else(|| {
                    Error::Data(
                        format!("{} axis span overflows exact integer range", kind.label()).into(),
                    )
                })?;
                let pad = (span / 20).max(0);
                let lo = min_v.saturating_sub(pad);
                let hi = max_v.saturating_add(pad);
                (lo, hi)
            }
        } else {
            return Err(Error::Data(
                format!(
                    "{} axis has no valid observations or explicit window",
                    kind.label()
                )
                .into(),
            ));
        };
        let span = upper.checked_sub(lower).ok_or_else(|| {
            Error::Data(format!("{} axis span overflows exact integer range", kind.label()).into())
        })?;
        let divisor = if span <= MAX_EXACT_F64_INT {
            1.0
        } else {
            span as f64
        };
        Ok(Self {
            kind,
            origin: lower,
            divisor,
            lower,
            upper,
            default_zone,
            duration_unit,
        })
    }

    /// Convert an exact temporal coordinate to its relative display `f64` using
    /// exact integer subtraction first (never converting absolute timestamps to `f64`).
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer difference relative to origin is taken first in i128"
    )]
    pub(crate) fn to_display(&self, value: i128) -> Result<f64> {
        let diff = if let Some(d) = value.checked_sub(self.origin) {
            d as f64
        } else {
            // Extreme signed i128 duration difference outside i128: compute in BigInt-free halves.
            let half = (value / 2) - (self.origin / 2);
            let rem = (value % 2) - (self.origin % 2);
            (half as f64) * 2.0 + (rem as f64)
        };
        let out = if self.divisor.to_bits() == 1.0_f64.to_bits() {
            diff
        } else {
            diff / self.divisor
        };
        if !out.is_finite() {
            return Err(Error::Data(
                format!(
                    "{} axis coordinate overflows display projection",
                    self.kind.label()
                )
                .into(),
            ));
        }
        Ok(out)
    }

    pub(crate) fn display_extent(&self) -> Result<(f64, f64)> {
        Ok((self.to_display(self.lower)?, self.to_display(self.upper)?))
    }

    pub(crate) const fn exact_bounds(&self) -> (i128, i128) {
        (self.lower, self.upper)
    }

    pub(crate) fn with_bounds(&self, lower: i128, upper: i128) -> Self {
        Self {
            kind: self.kind,
            origin: self.origin,
            divisor: self.divisor,
            lower,
            upper,
            default_zone: self.default_zone.clone(),
            duration_unit: self.duration_unit,
        }
    }

    /// Reconstruct exact `(lower, upper)` domain matching an assigned display extent
    /// (supporting shared `range_group` shifts while keeping exact `i128` for unshifted axes).
    pub(crate) fn effective_bounds(&self, assigned: (f64, f64)) -> (i128, i128) {
        let base = self.display_extent().unwrap_or((0.0, 1.0));
        if assigned.0.to_bits() == base.0.to_bits() && assigned.1.to_bits() == base.1.to_bits() {
            return (self.lower, self.upper);
        }
        let lo = self
            .display_to_nearest_exact(assigned.0)
            .unwrap_or(self.lower);
        let hi = self
            .display_to_nearest_exact(assigned.1)
            .unwrap_or(self.upper);
        if lo < hi {
            (lo, hi)
        } else {
            (self.lower, self.upper)
        }
    }

    pub(crate) fn effective_zone<'a>(&'a self, policy: Option<&'a TimeTicks>) -> Option<TimeZone> {
        if self.kind != TemporalKind::Instant {
            return None;
        }
        if let Some(zone) = policy.and_then(TimeTicks::get_zone) {
            return Some(zone.clone());
        }
        Some(self.default_zone.clone().unwrap_or_else(TimeZone::utc))
    }

    /// Invert a relative display `f64` coordinate back to the nearest exact `i128` temporal unit
    /// (`days_since_epoch` for `Date`, `unix_ns` for `Instant`, `nanoseconds` for `Duration`).
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "rounds finite relative offset back to nearest exact integer step after origin rebase"
    )]
    pub(crate) fn display_to_nearest_exact(&self, display: f64) -> Option<i128> {
        if !display.is_finite() {
            return None;
        }
        if display == 0.0 {
            return Some(self.origin);
        }
        if let Ok((lo_d, hi_d)) = self.display_extent() {
            if display.to_bits() == lo_d.to_bits() {
                return Some(self.lower);
            }
            if display.to_bits() == hi_d.to_bits() {
                return Some(self.upper);
            }
        }
        let scaled = if self.divisor.to_bits() == 1.0_f64.to_bits() {
            display
        } else {
            display * self.divisor
        };
        if !scaled.is_finite() {
            return None;
        }
        let rounded = scaled.round();
        if rounded < (i128::MIN as f64) || rounded >= 1.701_411_834_604_692_3e38_f64 {
            return None;
        }
        self.origin.checked_add(rounded as i128)
    }
}

/// Deterministic merge state for default display timezone across contributing instant sources.
///
/// Mirrors `TimeValues::default_display_zone`: a single unique explicit `TimeZone` across all
/// observed valid instants is inherited (winter/summer offsets of one IANA zone share the same
/// `TimeZone`); any unzoned Unix instant or mixed distinct zones fall back to UTC.
#[derive(Debug, Clone, Default)]
pub(crate) enum ZoneMergeState {
    #[default]
    Empty,
    Unique(TimeZone),
    UtcFallback,
}

impl ZoneMergeState {
    pub(crate) fn observe(&mut self, zone: Option<&TimeZone>) {
        match (&*self, zone) {
            (Self::UtcFallback, _) => {}
            (Self::Empty, Some(z)) => *self = Self::Unique(z.clone()),
            (Self::Unique(existing), Some(z)) if existing == z => {}
            (_, None) | (Self::Unique(_), Some(_)) => *self = Self::UtcFallback,
        }
    }

    pub(crate) fn merge_from(&mut self, other: &Self) {
        match other {
            Self::Empty => {}
            Self::Unique(z) => self.observe(Some(z)),
            Self::UtcFallback => *self = Self::UtcFallback,
        }
    }

    pub(crate) fn finish(&self) -> TimeZone {
        match self {
            Self::Unique(z) => z.clone(),
            Self::Empty | Self::UtcFallback => TimeZone::utc(),
        }
    }
}

/// Accumulates exact `i128` temporal bounds, kind compatibility, display zone, and duration unit
/// across all participating sources sharing one axis before any `f64` conversion.
#[derive(Debug, Clone, Default)]
pub(crate) struct TemporalDomainCollector {
    pub(crate) kind: Option<TemporalKind>,
    pub(crate) bounds: Option<(i128, i128)>,
    pub(crate) zone_state: ZoneMergeState,
    pub(crate) duration_unit: Option<DurationUnit>,
}

impl TemporalDomainCollector {
    pub(crate) fn observe_kind(&mut self, kind: TemporalKind, axis_name: &str) -> Result<()> {
        match self.kind {
            None => {
                self.kind = Some(kind);
                Ok(())
            }
            Some(existing) if existing == kind => Ok(()),
            Some(existing) => Err(Error::Data(
                format!(
                    "{axis_name}: cannot mix {} and {} temporal sources on one axis",
                    existing.label(),
                    kind.label()
                )
                .into(),
            )),
        }
    }

    fn include(&mut self, value: i128) {
        self.bounds = Some(match self.bounds {
            None => (value, value),
            Some((lo, hi)) => (lo.min(value), hi.max(value)),
        });
    }

    pub(crate) fn observe_axis_values(
        &mut self,
        values: &crate::input::AxisValues,
        selected_slots: Option<&[usize]>,
        row_mask: Option<&[bool]>,
        include_bounds: bool,
        axis_name: &str,
    ) -> Result<bool> {
        let Some(kind) = values.temporal_kind() else {
            return Ok(false);
        };
        self.observe_kind(kind, axis_name)?;
        if let crate::input::AxisValues::Duration(durations) = values {
            self.duration_unit.get_or_insert(durations.unit());
        }
        let len = values.len();
        let mut visit = |idx: usize| {
            if row_mask.is_some_and(|m| !m.get(idx).copied().unwrap_or(false)) {
                return;
            }
            match values {
                crate::input::AxisValues::Date(dates) => {
                    if let Some(day) = dates.get(idx).flatten() {
                        if include_bounds {
                            self.include(i128::from(day.days_since_epoch()));
                        }
                    }
                }
                crate::input::AxisValues::Instant(times) => {
                    if let Some(inst) = times.get(idx).flatten() {
                        self.zone_state.observe(inst.zone());
                        if include_bounds {
                            self.include(inst.unix_ns());
                        }
                    }
                }
                crate::input::AxisValues::Duration(durations) => {
                    if let Some(dur) = durations.get(idx).flatten() {
                        if include_bounds {
                            self.include(dur.nanoseconds());
                        }
                    }
                }
                _ => {}
            }
        };
        if let Some(slots) = selected_slots {
            for &idx in slots {
                if idx < len {
                    visit(idx);
                }
            }
        } else {
            for idx in 0..len {
                visit(idx);
            }
        }
        Ok(true)
    }

    pub(crate) fn merge_from(
        &mut self,
        other: &Self,
        merge_zone: bool,
        axis_name: &str,
    ) -> Result<()> {
        if let Some(kind) = other.kind {
            self.observe_kind(kind, axis_name)?;
        }
        if let Some((lo, hi)) = other.bounds {
            self.include(lo);
            self.include(hi);
        }
        if merge_zone {
            self.zone_state.merge_from(&other.zone_state);
        }
        if self.duration_unit.is_none() {
            self.duration_unit = other.duration_unit;
        }
        Ok(())
    }

    pub(crate) fn build(
        &self,
        explicit_window: Option<(i128, i128)>,
    ) -> Result<Option<PreparedTemporalAxis>> {
        let Some(kind) = self.kind else {
            return Ok(None);
        };
        let default_zone = (kind == TemporalKind::Instant).then(|| self.zone_state.finish());
        let duration_unit = (kind == TemporalKind::Duration)
            .then(|| self.duration_unit.unwrap_or(DurationUnit::Nanosecond));
        PreparedTemporalAxis::new(
            kind,
            self.bounds,
            explicit_window,
            default_zone,
            duration_unit,
        )
        .map(Some)
    }
}

impl PreparedTemporalAxis {
    /// Generate exact relative-positioned, formatted `AxisTick<f64>` entries.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches validated Function, Calendar, Elapsed, and Automatic temporal tick generation"
    )]
    pub(crate) fn generate_ticks(
        &self,
        axis_ref: AxisRef,
        owner: NumericOwner<'_>,
        span_pixels: f64,
        assigned_extent: (f64, f64),
        policy: Option<&TimeTicks>,
        max_ticks_hint: usize,
    ) -> Result<Vec<crate::layout::AxisTick>> {
        let axis_name = match &axis_ref {
            AxisRef::X => "x-axis",
            AxisRef::Y => "y-axis",
            AxisRef::Secondary { .. } => "secondary-axis",
            AxisRef::Floating(_) => "floating-axis",
        };
        let (lo, hi) = self.effective_bounds(assigned_extent);
        let zone = self.effective_zone(policy);
        let explicit_format = policy.and_then(TimeTicks::get_format);
        let span = hi.saturating_sub(lo).max(1);

        let positions: Vec<i128> = match policy.map(|p| &p.kind) {
            Some(TimeTickKind::Function(locator)) => {
                let lower_val = AxisValue::from_exact_temporal(self.kind, lo)?;
                let upper_val = AxisValue::from_exact_temporal(self.kind, hi)?;
                let context = TimeTickContext::new(
                    axis_ref,
                    owner,
                    span_pixels,
                    zone.as_ref(),
                    lower_val,
                    upper_val,
                );
                let result = locator.call(&context)?;
                if result.kind() != self.kind {
                    return Err(Error::Data(
                        format!(
                            "{axis_name}: time tick locator returned {} positions for {} axis",
                            result.kind().label(),
                            self.kind().label()
                        )
                        .into(),
                    ));
                }
                let vals = result.exact_values();
                for (i, &pos) in vals.iter().enumerate() {
                    if pos < lo || pos > hi {
                        return Err(Error::Data(
                            format!(
                                "{axis_name}: time tick locator position at index {i} lies outside axis bounds"
                            )
                            .into(),
                        ));
                    }
                    if i > 0 && pos <= vals[i - 1] {
                        return Err(Error::Data(
                            format!(
                                "{axis_name}: time tick locator positions must be strictly increasing"
                            )
                            .into(),
                        ));
                    }
                }
                vals
            }
            Some(TimeTickKind::Calendar { unit, step }) => {
                calendar_positions(self.kind, lo, hi, *unit, *step, zone.as_ref())?
            }
            Some(TimeTickKind::Elapsed(duration)) => {
                elapsed_positions(self.kind, lo, hi, duration.nanoseconds())?
            }
            Some(TimeTickKind::Automatic) | None => {
                let target = if axis_ref == AxisRef::X && span_pixels.is_finite() {
                    let sample = format_temporal_tick(
                        self.kind,
                        lo,
                        span,
                        zone.as_ref(),
                        explicit_format,
                        self.duration_unit,
                    )?;
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "small formatted tick length used only to bound horizontal tick density"
                    )]
                    let per_tick = ((sample.len() as f64) * 11.0 + 28.0).max(80.0);
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "clamped positive horizontal tick count"
                    )]
                    let fit = (span_pixels.max(0.0) / per_tick).floor() as usize;
                    fit.min(max_ticks_hint).clamp(2, 8)
                } else {
                    max_ticks_hint.clamp(2, 8)
                };
                automatic_positions(self.kind, lo, hi, zone.as_ref(), target)?
            }
        };

        let mut ticks = Vec::new();
        crate::data::source::reserve_source(&mut ticks, positions.len())?;
        for raw in positions {
            let pos = self.to_display(raw)?;
            let label = format_temporal_tick(
                self.kind,
                raw,
                span,
                zone.as_ref(),
                explicit_format,
                self.duration_unit,
            )?;
            ticks.push(crate::layout::AxisTick::new(pos, label));
        }
        Ok(ticks)
    }

    pub(crate) fn probe_labels(&self, policy: Option<&TimeTicks>) -> Result<Vec<String>> {
        let zone = self.effective_zone(policy);
        let explicit_format = policy.and_then(TimeTicks::get_format);
        let span = self.upper.saturating_sub(self.lower).max(1);
        let mid = self.lower + span / 2;
        let mut labels = Vec::with_capacity(3);
        for raw in [self.lower, mid, self.upper] {
            labels.push(format_temporal_tick(
                self.kind,
                raw,
                span,
                zone.as_ref(),
                explicit_format,
                self.duration_unit,
            )?);
        }
        Ok(labels)
    }

    /// Validated non-empty, strictly ascending, in-window check in exact native precision.
    pub(crate) fn validate_exact_ticks(
        &self,
        ticks: &[TemporalExactTick],
        bounds: (i128, i128),
        axis: &str,
    ) -> Result<Vec<crate::layout::AxisTick>> {
        if ticks.is_empty() {
            return Err(Error::Data(
                format!("{axis} exact ticks must not be empty").into(),
            ));
        }
        let mut previous: Option<i128> = None;
        let mut projected = Vec::new();
        crate::data::source::reserve_source(&mut projected, ticks.len())?;
        for (index, tick) in ticks.iter().enumerate() {
            let actual_kind = tick.position.temporal_kind();
            if actual_kind != Some(self.kind) {
                return Err(Error::Data(
                    format!(
                        "{axis} exact tick {index} has type {}, expected {}",
                        tick.position.type_name(),
                        self.kind.label()
                    )
                    .into(),
                ));
            }
            let raw = tick.position.exact_temporal().expect("temporal tick");
            if raw < bounds.0 || raw > bounds.1 {
                return Err(Error::Data(
                    format!(
                        "{axis} exact tick {index} lies outside the closed {} window",
                        self.kind.label()
                    )
                    .into(),
                ));
            }
            if let Some(prev) = previous {
                if raw <= prev {
                    return Err(Error::Data(
                        format!("{axis} exact ticks must be strictly increasing at index {index}")
                            .into(),
                    ));
                }
            }
            previous = Some(raw);
            let label = crate::data::source::copy_source_string(&tick.label)?;
            projected.push(crate::layout::AxisTick::new(self.to_display(raw)?, label));
        }
        Ok(projected)
    }

    pub(crate) const fn kind(&self) -> TemporalKind {
        self.kind
    }
}

const MAX_GENERATED_TIME_TICKS: usize = 4096;
const NS_PER_SEC: i128 = 1_000_000_000;
const NS_PER_MIN: i128 = 60 * NS_PER_SEC;
const NS_PER_HOUR: i128 = 3_600 * NS_PER_SEC;
const NS_PER_DAY: i128 = 86_400 * NS_PER_SEC;
const NS_PER_WEEK: i128 = 7 * NS_PER_DAY;

fn elapsed_positions(kind: TemporalKind, lo: i128, hi: i128, step_ns: i128) -> Result<Vec<i128>> {
    let step = match kind {
        TemporalKind::Date => step_ns / NS_PER_DAY,
        TemporalKind::Instant | TemporalKind::Duration => step_ns,
    };
    if step <= 0 {
        return Err(Error::Data("elapsed tick step must be positive".into()));
    }
    let rem = lo.rem_euclid(step);
    let first = if rem == 0 {
        lo
    } else {
        lo.checked_add(step - rem)
            .ok_or_else(|| Error::Data("elapsed tick lattice overflows exact range".into()))?
    };
    if first > hi {
        return Ok(Vec::new());
    }
    let count = ((hi - first) / step) + 1;
    if count.cast_unsigned() > MAX_GENERATED_TIME_TICKS as u128 {
        return Err(Error::Data(
            format!("elapsed time tick step produces {count} ticks, exceeding limit {MAX_GENERATED_TIME_TICKS}")
                .into(),
        ));
    }
    let mut out = Vec::new();
    let count_usize = usize::try_from(count).unwrap_or(MAX_GENERATED_TIME_TICKS);
    crate::data::source::reserve_source(&mut out, count_usize)?;
    let mut cur = first;
    while cur <= hi {
        out.push(cur);
        match cur.checked_add(step) {
            Some(next) if next > cur => cur = next,
            _ => break,
        }
    }
    Ok(out)
}

#[expect(
    clippy::too_many_lines,
    reason = "single calendar tick walker across date and zone-aware instant units"
)]
fn calendar_positions(
    kind: TemporalKind,
    lo: i128,
    hi: i128,
    unit: CalendarUnit,
    step: u32,
    zone: Option<&TimeZone>,
) -> Result<Vec<i128>> {
    let step_i32 = i32::try_from(step)
        .map_err(|_| Error::Data("calendar tick step exceeds signed 32-bit range".into()))?;
    match kind {
        TemporalKind::Date => {
            let lo_days = i64::try_from(lo)
                .map_err(|_| Error::Data("date lower bound exceeds day range".into()))?;
            let hi_days = i64::try_from(hi)
                .map_err(|_| Error::Data("date upper bound exceeds day range".into()))?;
            let start = Date::from_days_since_epoch(lo_days)?;
            let mut cur = align_date(start, unit, step_i32)?;
            let mut out = Vec::new();
            while cur.days_since_epoch() <= hi_days {
                let d = cur.days_since_epoch();
                if d >= lo_days {
                    if out.len() >= MAX_GENERATED_TIME_TICKS {
                        return Err(Error::Data(
                            "calendar tick step produces too many ticks for the axis window".into(),
                        ));
                    }
                    out.push(i128::from(d));
                }
                cur = advance_date(cur, unit, step_i32)?;
            }
            Ok(out)
        }
        TemporalKind::Instant => {
            let tz = zone.cloned().unwrap_or_else(TimeZone::utc);
            match unit {
                CalendarUnit::Second => {
                    elapsed_positions(kind, lo, hi, i128::from(step) * NS_PER_SEC)
                }
                CalendarUnit::Minute => {
                    let start_ts = Timestamp::from_unix_ns(lo)?;
                    let (local, _, _) = tz.to_local(&start_ts)?;
                    let base_date = local.date().to_naive_date()?;
                    let aligned_min = (u32::from(local.minute()) / step) * step;
                    let mut cur = NaiveDateTime::new(
                        base_date,
                        NaiveTime::from_hms_opt(u32::from(local.hour()), aligned_min.min(59), 0)
                            .expect("valid minute"),
                    );
                    let mut out = Vec::new();
                    let delta = ChronoDuration::minutes(i64::from(step));
                    for _ in 0..(MAX_GENERATED_TIME_TICKS + 120) {
                        let local_ts = LocalTimestamp::from_naive(cur)?;
                        if let Ok(ts) = tz.resolve_local(local_ts, Some(0)) {
                            let ns = ts.unix_ns();
                            if ns > hi {
                                break;
                            }
                            if ns >= lo && out.last().copied() != Some(ns) {
                                if out.len() >= MAX_GENERATED_TIME_TICKS {
                                    return Err(Error::Data(
                                        "calendar minute ticks exceed limit for window".into(),
                                    ));
                                }
                                out.push(ns);
                            }
                        }
                        cur += delta;
                    }
                    Ok(out)
                }
                CalendarUnit::Hour => {
                    // Step in wall-clock / UTC hours respecting DST transitions when fixed offset or IANA.
                    let start_ts = Timestamp::from_unix_ns(lo)?;
                    let (local, _, _) = tz.to_local(&start_ts)?;
                    let base_date = local.date().to_naive_date()?;
                    let aligned_hour = (u32::from(local.hour()) / step) * step;
                    let mut cur = NaiveDateTime::new(
                        base_date,
                        NaiveTime::from_hms_opt(aligned_hour.min(23), 0, 0).expect("valid hour"),
                    );
                    let mut out = Vec::new();
                    let delta = ChronoDuration::hours(i64::from(step));
                    // Walk at most MAX_GENERATED_TIME_TICKS + 48 wall-clock steps.
                    for _ in 0..(MAX_GENERATED_TIME_TICKS + 48) {
                        let local_ts = LocalTimestamp::from_naive(cur)?;
                        // During DST fall-back, emit the first (fold 0) occurrence; skip spring-forward gaps.
                        if let Ok(ts) = tz.resolve_local(local_ts, Some(0)) {
                            let ns = ts.unix_ns();
                            if ns > hi {
                                break;
                            }
                            if ns >= lo && out.last().copied() != Some(ns) {
                                if out.len() >= MAX_GENERATED_TIME_TICKS {
                                    return Err(Error::Data(
                                        "calendar hour ticks exceed limit for window".into(),
                                    ));
                                }
                                out.push(ns);
                            }
                        }
                        cur += delta;
                    }
                    Ok(out)
                }
                CalendarUnit::Day
                | CalendarUnit::Week
                | CalendarUnit::Month
                | CalendarUnit::Quarter
                | CalendarUnit::Year => {
                    let start_ts = Timestamp::from_unix_ns(lo)?;
                    let (local, _, _) = tz.to_local(&start_ts)?;
                    let mut cur = align_date(local.date(), unit, step_i32)?;
                    let mut out = Vec::new();
                    for _ in 0..(MAX_GENERATED_TIME_TICKS + 8) {
                        let midnight = LocalTimestamp::new(cur, 0, 0, 0, 0)?;
                        let resolved = tz.resolve_local(midnight, Some(0)).or_else(|_| {
                            // Some zones spring forward at 00:00 -> advance 1 hour to 01:00.
                            tz.resolve_local(LocalTimestamp::new(cur, 1, 0, 0, 0)?, Some(0))
                        });
                        if let Ok(ts) = resolved {
                            let ns = ts.unix_ns();
                            if ns > hi {
                                break;
                            }
                            if ns >= lo {
                                if out.len() >= MAX_GENERATED_TIME_TICKS {
                                    return Err(Error::Data(
                                        "calendar ticks exceed limit for window".into(),
                                    ));
                                }
                                out.push(ns);
                            }
                        }
                        cur = advance_date(cur, unit, step_i32)?;
                    }
                    Ok(out)
                }
            }
        }
        TemporalKind::Duration => Err(Error::Data(
            "calendar stepping is not valid on a duration axis".into(),
        )),
    }
}

fn align_date(date: Date, unit: CalendarUnit, step: i32) -> Result<Date> {
    match unit {
        CalendarUnit::Year => {
            let y = date.year().div_euclid(step) * step;
            Date::new(y, 1, 1)
        }
        CalendarUnit::Quarter => {
            let q = (i32::from(date.month()) - 1) / 3;
            let total_q = date.year() * 4 + q;
            let aligned = total_q.div_euclid(step) * step;
            let y = aligned.div_euclid(4);
            let m = u8::try_from(aligned.rem_euclid(4) * 3 + 1)
                .expect("quarter start month is in 1..=10");
            Date::new(y, m, 1)
        }
        CalendarUnit::Month => {
            let total_m = date.year() * 12 + (i32::from(date.month()) - 1);
            let aligned = total_m.div_euclid(step) * step;
            let y = aligned.div_euclid(12);
            let m = u8::try_from(aligned.rem_euclid(12) + 1).expect("calendar month is in 1..=12");
            Date::new(y, m, 1)
        }
        CalendarUnit::Week => {
            // Monday-aligned: 1970-01-01 was Thursday (offset +3 from Monday 1969-12-29).
            let days = date.days_since_epoch();
            let monday_offset = (days + 3).rem_euclid(7);
            Date::from_days_since_epoch(days - monday_offset)
        }
        CalendarUnit::Day => {
            let days = date.days_since_epoch();
            let step64 = i64::from(step);
            Date::from_days_since_epoch(days.div_euclid(step64) * step64)
        }
        CalendarUnit::Hour | CalendarUnit::Minute | CalendarUnit::Second => {
            Err(Error::Data("sub-day calendar unit invalid for date".into()))
        }
    }
}

fn advance_date(date: Date, unit: CalendarUnit, step: i32) -> Result<Date> {
    match unit {
        CalendarUnit::Year => {
            let y = date
                .year()
                .checked_add(step)
                .ok_or_else(|| Error::Data("calendar year overflow".into()))?;
            Date::new(y, 1, 1)
        }
        CalendarUnit::Quarter => advance_months(date, step.saturating_mul(3)),
        CalendarUnit::Month => advance_months(date, step),
        CalendarUnit::Week => Date::from_days_since_epoch(
            date.days_since_epoch()
                .checked_add(i64::from(step) * 7)
                .ok_or_else(|| Error::Data("calendar week overflow".into()))?,
        ),
        CalendarUnit::Day => Date::from_days_since_epoch(
            date.days_since_epoch()
                .checked_add(i64::from(step))
                .ok_or_else(|| Error::Data("calendar day overflow".into()))?,
        ),
        CalendarUnit::Hour | CalendarUnit::Minute | CalendarUnit::Second => {
            Err(Error::Data("sub-day calendar unit invalid for date".into()))
        }
    }
}

fn advance_months(date: Date, months: i32) -> Result<Date> {
    let total = i64::from(date.year()) * 12 + i64::from(date.month() - 1) + i64::from(months);
    let y = i32::try_from(total.div_euclid(12))
        .map_err(|_| Error::Data("calendar year overflow".into()))?;
    let m = u8::try_from(total.rem_euclid(12) + 1).expect("calendar month is in 1..=12");
    Date::new(y, m, 1)
}

#[expect(
    clippy::too_many_lines,
    reason = "single automatic temporal step table covering dates, instants and durations"
)]
fn automatic_positions(
    kind: TemporalKind,
    lo: i128,
    hi: i128,
    zone: Option<&TimeZone>,
    target: usize,
) -> Result<Vec<i128>> {
    let span = hi.saturating_sub(lo).max(1);
    let target_i = i128::try_from(target.max(2)).unwrap_or(5);
    match kind {
        TemporalKind::Date => {
            let candidates: &[(CalendarUnit, u32, i128)] = &[
                (CalendarUnit::Day, 1, 1),
                (CalendarUnit::Day, 2, 2),
                (CalendarUnit::Day, 5, 5),
                (CalendarUnit::Week, 1, 7),
                (CalendarUnit::Week, 2, 14),
                (CalendarUnit::Month, 1, 30),
                (CalendarUnit::Month, 2, 60),
                (CalendarUnit::Quarter, 1, 91),
                (CalendarUnit::Month, 6, 182),
                (CalendarUnit::Year, 1, 365),
                (CalendarUnit::Year, 2, 730),
                (CalendarUnit::Year, 5, 1826),
                (CalendarUnit::Year, 10, 3652),
                (CalendarUnit::Year, 20, 7305),
                (CalendarUnit::Year, 50, 18_262),
                (CalendarUnit::Year, 100, 36_525),
            ];
            let approx = (span / target_i).max(1);
            for &(unit, step, est) in candidates {
                if est >= approx {
                    let ticks = calendar_positions(kind, lo, hi, unit, step, None)?;
                    if ticks.len() >= 2 && ticks.len() <= target + 3 {
                        return Ok(ticks);
                    }
                    if ticks.len() >= 2 {
                        return Ok(ticks);
                    }
                }
            }
            let raw_step = nice_integer_step(span, target_i);
            let ticks = elapsed_positions(kind, lo, hi, raw_step.saturating_mul(NS_PER_DAY))?;
            Ok(if ticks.is_empty() {
                vec![lo, hi]
            } else {
                ticks
            })
        }
        TemporalKind::Instant => {
            if span < NS_PER_SEC {
                let intervals = (target_i - 1).max(1);
                let step = nice_integer_step(span, intervals);
                let ticks = elapsed_positions(kind, lo, hi, step)?;
                return Ok(if ticks.len() >= 2 && ticks.len() <= target.max(2) {
                    ticks
                } else {
                    vec![lo, hi]
                });
            }
            let candidates: &[(CalendarUnit, u32, i128)] = &[
                (CalendarUnit::Second, 1, NS_PER_SEC),
                (CalendarUnit::Second, 2, 2 * NS_PER_SEC),
                (CalendarUnit::Second, 5, 5 * NS_PER_SEC),
                (CalendarUnit::Second, 10, 10 * NS_PER_SEC),
                (CalendarUnit::Second, 15, 15 * NS_PER_SEC),
                (CalendarUnit::Second, 30, 30 * NS_PER_SEC),
                (CalendarUnit::Minute, 1, NS_PER_MIN),
                (CalendarUnit::Minute, 2, 2 * NS_PER_MIN),
                (CalendarUnit::Minute, 5, 5 * NS_PER_MIN),
                (CalendarUnit::Minute, 10, 10 * NS_PER_MIN),
                (CalendarUnit::Minute, 15, 15 * NS_PER_MIN),
                (CalendarUnit::Minute, 30, 30 * NS_PER_MIN),
                (CalendarUnit::Hour, 1, NS_PER_HOUR),
                (CalendarUnit::Hour, 2, 2 * NS_PER_HOUR),
                (CalendarUnit::Hour, 3, 3 * NS_PER_HOUR),
                (CalendarUnit::Hour, 6, 6 * NS_PER_HOUR),
                (CalendarUnit::Hour, 12, 12 * NS_PER_HOUR),
                (CalendarUnit::Day, 1, NS_PER_DAY),
                (CalendarUnit::Day, 2, 2 * NS_PER_DAY),
                (CalendarUnit::Week, 1, NS_PER_WEEK),
                (CalendarUnit::Week, 2, 2 * NS_PER_WEEK),
                (CalendarUnit::Month, 1, 30 * NS_PER_DAY),
                (CalendarUnit::Quarter, 1, 91 * NS_PER_DAY),
                (CalendarUnit::Month, 6, 182 * NS_PER_DAY),
                (CalendarUnit::Year, 1, 365 * NS_PER_DAY),
                (CalendarUnit::Year, 2, 730 * NS_PER_DAY),
                (CalendarUnit::Year, 5, 1826 * NS_PER_DAY),
                (CalendarUnit::Year, 10, 3652 * NS_PER_DAY),
            ];
            let approx = (span / target_i).max(1);
            for &(unit, step, est) in candidates {
                if est >= approx {
                    if let Ok(ticks) = calendar_positions(kind, lo, hi, unit, step, zone) {
                        if ticks.len() >= 2 {
                            return Ok(ticks);
                        }
                    }
                }
            }
            let step = nice_integer_step(span, target_i);
            let ticks = elapsed_positions(kind, lo, hi, step)?;
            Ok(if ticks.len() >= 2 {
                ticks
            } else {
                vec![lo, hi]
            })
        }
        TemporalKind::Duration => {
            let candidates: &[i128] = &[
                1,
                2,
                5,
                10,
                20,
                50,
                100,
                200,
                500,
                1_000,
                2_000,
                5_000,
                10_000,
                20_000,
                50_000,
                100_000,
                200_000,
                500_000,
                1_000_000,
                2_000_000,
                5_000_000,
                10_000_000,
                20_000_000,
                50_000_000,
                100_000_000,
                200_000_000,
                500_000_000,
                NS_PER_SEC,
                2 * NS_PER_SEC,
                5 * NS_PER_SEC,
                10 * NS_PER_SEC,
                15 * NS_PER_SEC,
                30 * NS_PER_SEC,
                NS_PER_MIN,
                2 * NS_PER_MIN,
                5 * NS_PER_MIN,
                10 * NS_PER_MIN,
                15 * NS_PER_MIN,
                30 * NS_PER_MIN,
                NS_PER_HOUR,
                2 * NS_PER_HOUR,
                3 * NS_PER_HOUR,
                6 * NS_PER_HOUR,
                12 * NS_PER_HOUR,
                NS_PER_DAY,
                2 * NS_PER_DAY,
                5 * NS_PER_DAY,
                NS_PER_WEEK,
                2 * NS_PER_WEEK,
                4 * NS_PER_WEEK,
            ];
            let approx = (span / target_i).max(1);
            for &step in candidates {
                if step >= approx {
                    let ticks = elapsed_positions(kind, lo, hi, step)?;
                    if ticks.len() >= 2 {
                        return Ok(ticks);
                    }
                }
            }
            let step = nice_integer_step(span, target_i);
            let ticks = elapsed_positions(kind, lo, hi, step)?;
            Ok(if ticks.len() >= 2 {
                ticks
            } else {
                vec![lo, hi]
            })
        }
    }
}

fn nice_integer_step(span: i128, target: i128) -> i128 {
    let raw = (span / target.max(1)).max(1);
    let mut base: i128 = 1;
    while let Some(next) = base.checked_mul(10) {
        if next <= raw {
            base = next;
        } else {
            break;
        }
    }
    for mult in [1_i128, 2, 5, 10] {
        if let Some(candidate) = base.checked_mul(mult) {
            if candidate >= raw {
                return candidate;
            }
        }
    }
    raw
}

#[expect(
    clippy::too_many_lines,
    reason = "single formatter covering automatic and pattern-based date, instant and duration labels"
)]
fn format_temporal_tick(
    kind: TemporalKind,
    raw: i128,
    span: i128,
    zone: Option<&TimeZone>,
    explicit: Option<&TimeFormat>,
    duration_unit: Option<DurationUnit>,
) -> Result<String> {
    match kind {
        TemporalKind::Date => {
            let days = i64::try_from(raw)
                .map_err(|_| Error::Data("date tick exceeds day range".into()))?;
            let date = Date::from_days_since_epoch(days)?;
            if let Some(format) = explicit {
                let naive = date.to_naive_date()?;
                let mut out = String::new();
                fmt::write(&mut out, format_args!("{}", naive.format(&format.pattern))).map_err(
                    |_| {
                        Error::Data(
                            format!("invalid date format pattern {:?}", format.pattern).into(),
                        )
                    },
                )?;
                Ok(out)
            } else if span >= 730 && date.month() == 1 && date.day() == 1 {
                Ok(format!("{:04}", date.year()))
            } else if span >= 120 && date.day() == 1 {
                Ok(format!("{:04}-{:02}", date.year(), date.month()))
            } else {
                Ok(date.to_string())
            }
        }
        TemporalKind::Instant => {
            let ts = Timestamp::from_unix_ns(raw)?;
            let tz = zone.cloned().unwrap_or_else(TimeZone::utc);
            if let Some(format) = explicit {
                return tz.format_instant(&ts, &format.pattern);
            }
            let (local, _, _) = tz.to_local(&ts)?;
            if span < 1_000 {
                Ok(format!(
                    "{:02}:{:02}:{:02}.{:09}",
                    local.hour(),
                    local.minute(),
                    local.second(),
                    local.nanos()
                ))
            } else if span < 1_000_000 {
                Ok(format!(
                    "{:02}:{:02}:{:02}.{:06}",
                    local.hour(),
                    local.minute(),
                    local.second(),
                    local.nanos() / 1_000
                ))
            } else if span < NS_PER_SEC {
                Ok(format!(
                    "{:02}:{:02}:{:02}.{:03}",
                    local.hour(),
                    local.minute(),
                    local.second(),
                    local.nanos() / 1_000_000
                ))
            } else if span < 2 * NS_PER_DAY {
                if local.nanos() != 0 {
                    let frac = format!("{:09}", local.nanos());
                    let trimmed = frac.trim_end_matches('0');
                    Ok(format!(
                        "{:02}:{:02}:{:02}.{trimmed}",
                        local.hour(),
                        local.minute(),
                        local.second()
                    ))
                } else if local.second() != 0 || span < 2 * NS_PER_MIN {
                    Ok(format!(
                        "{:02}:{:02}:{:02}",
                        local.hour(),
                        local.minute(),
                        local.second()
                    ))
                } else {
                    Ok(format!("{:02}:{:02}", local.hour(), local.minute()))
                }
            } else if local.hour() == 0
                && local.minute() == 0
                && local.second() == 0
                && local.nanos() == 0
            {
                Ok(local.date().to_string())
            } else {
                Ok(format!(
                    "{} {:02}:{:02}",
                    local.date(),
                    local.hour(),
                    local.minute()
                ))
            }
        }
        TemporalKind::Duration => {
            if let Some(format) = explicit {
                let sign = if raw < 0 { "-" } else { "" };
                let abs = raw.unsigned_abs();
                let secs = abs / (NS_PER_SEC as u128);
                let nanos = u32::try_from(abs % NS_PER_SEC.cast_unsigned())
                    .expect("subsecond nanoseconds < 1e9");
                let hours = secs / 3600;
                let mins = (secs % 3600) / 60;
                let rem_s = secs % 60;
                let rendered = format
                    .pattern
                    .replace("%H", &format!("{hours:02}"))
                    .replace("%M", &format!("{mins:02}"))
                    .replace("%S", &format!("{rem_s:02}"))
                    .replace("%f", &format!("{nanos:09}"));
                return Ok(format!("{sign}{rendered}"));
            }
            Ok(format_duration_auto(raw, span, duration_unit))
        }
    }
}

fn format_duration_auto(raw: i128, span: i128, hint: Option<DurationUnit>) -> String {
    if raw == 0 {
        let suffix = match hint {
            Some(DurationUnit::Nanosecond) => "ns",
            Some(DurationUnit::Microsecond) => "us",
            Some(DurationUnit::Millisecond) => "ms",
            Some(DurationUnit::Second) | None => "s",
            Some(DurationUnit::Minute) => "m",
            Some(DurationUnit::Hour) => "h",
            Some(DurationUnit::Day) => "d",
            Some(DurationUnit::Week) => "w",
        };
        return format!("0{suffix}");
    }
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let (divisor, suffix): (u128, &str) = if span >= 2 * NS_PER_WEEK {
        (NS_PER_WEEK as u128, "w")
    } else if span >= 2 * NS_PER_DAY {
        (NS_PER_DAY as u128, "d")
    } else if span >= 2 * NS_PER_HOUR {
        (NS_PER_HOUR as u128, "h")
    } else if span >= 2 * NS_PER_MIN {
        (NS_PER_MIN as u128, "m")
    } else if span >= NS_PER_SEC {
        (NS_PER_SEC as u128, "s")
    } else if span >= 1_000_000 {
        (1_000_000, "ms")
    } else if span >= 1_000 {
        (1_000, "us")
    } else {
        (1, "ns")
    };
    let whole = abs / divisor;
    let rem = abs % divisor;
    if rem == 0 {
        format!("{sign}{whole}{suffix}")
    } else {
        #[expect(
            clippy::cast_precision_loss,
            reason = "fractional display formatting only when non-integral"
        )]
        let value = (abs as f64) / (divisor as f64);
        let text = format!("{value:.3}");
        let trimmed = text.trim_end_matches('0').trim_end_matches('.');
        format!("{sign}{trimmed}{suffix}")
    }
}

/// Suppress unused import warnings when compiling without extra date helpers.
const _: fn() -> Option<NaiveDate> = || NaiveDate::from_ymd_opt(1970, 1, 1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_hinnant_round_trips_negative_leap_and_epoch() {
        for (y, m, d, expected) in [
            (1970, 1, 1, 0),
            (1969, 12, 31, -1),
            (2000, 2, 29, 11_016),
            (2024, 4, 3, 19_816),
            (1900, 3, 1, -25_508),
            (-44, 3, 15, -735_525),
        ] {
            let date = Date::new(y, m, d).unwrap();
            assert_eq!(date.days_since_epoch(), expected);
            assert_eq!(Date::from_days_since_epoch(expected).unwrap(), date);
        }
    }

    #[test]
    fn unix_ns_floors_negative_nanoseconds() {
        let ts = Timestamp::from_unix_ns(-1).unwrap();
        assert_eq!(ts.seconds(), -1);
        assert_eq!(ts.nanos(), 999_999_999);
        assert_eq!(ts.unix_ns(), -1);
        let ts2 = Timestamp::from_unix_ns(-1_000_000_001).unwrap();
        assert_eq!(ts2.seconds(), -2);
        assert_eq!(ts2.nanos(), 999_999_999);
        assert!(Timestamp::from_unix_ns(i128::MAX).is_err());
    }

    #[test]
    fn dst_fallback_and_spring_forward_behave_exactly() {
        let ny = TimeZone::iana("America/New_York").unwrap();
        // 2024-11-03 01:30 occurred twice in America/New_York (EDT -04:00 then EST -05:00).
        let repeated = LocalTimestamp::new(Date::new(2024, 11, 3).unwrap(), 1, 30, 0, 0).unwrap();
        assert!(ny.resolve_local(repeated, None).is_err());
        let first = ny.resolve_local(repeated, Some(0)).unwrap();
        let second = ny.resolve_local(repeated, Some(1)).unwrap();
        assert_eq!(second.unix_ns() - first.unix_ns(), 3_600 * NS_PER_SEC);
        assert_eq!(first.offset_seconds(), Some(-4 * 3600));
        assert_eq!(second.offset_seconds(), Some(-5 * 3600));

        // 2024-03-10 02:30 did not exist in America/New_York.
        let gap = LocalTimestamp::new(Date::new(2024, 3, 10).unwrap(), 2, 30, 0, 0).unwrap();
        assert!(ny.resolve_local(gap, None).is_err());
        assert!(ny.resolve_local(gap, Some(0)).is_err());
    }

    #[test]
    fn integer_difference_projection_preserves_one_nanosecond_at_modern_epoch() {
        let t: i128 = 1_800_000_000_000_000_000;
        let axis = PreparedTemporalAxis::new(
            TemporalKind::Instant,
            Some((t, t + 2)),
            Some((t, t + 2)),
            Some(TimeZone::utc()),
            None,
        )
        .unwrap();
        assert_eq!(axis.to_display(t).unwrap().to_bits(), 0.0_f64.to_bits());
        assert_eq!(axis.to_display(t + 1).unwrap().to_bits(), 1.0_f64.to_bits());
        assert_eq!(axis.to_display(t + 2).unwrap().to_bits(), 2.0_f64.to_bits());
        let extent = axis.display_extent().unwrap();
        assert_eq!(extent.0.to_bits(), 0.0_f64.to_bits());
        assert_eq!(extent.1.to_bits(), 2.0_f64.to_bits());
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "groups seven compact end-to-end B07 precision time contract assertions"
    )]
    fn scatter_line_callback_range_group_and_recipe_contracts() {
        use crate::coordinates::AxisTick;
        use crate::data::{DateValues, DurationValues, TimeValues};
        use crate::{Canvas, NumericFormat, NumericValues, Plot};
        use std::sync::atomic::{AtomicUsize, Ordering};

        // 1. Modern-epoch 1 ns callback + 0 replay on Output + non-portable recipe rejection.
        let t: i128 = 1_800_000_000_000_000_000;
        let t0 = Timestamp::from_unix_ns(t).unwrap();
        let t1 = Timestamp::from_unix_ns(t + 1).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen_diff = Arc::new(std::sync::Mutex::new(Vec::new()));
        let calls_ref = Arc::clone(&calls);
        let diff_ref = Arc::clone(&seen_diff);
        let plot = Plot::scatter(
            TimeValues::unix_ns("t", [Some(t), Some(t + 1)]).unwrap(),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .x_limits(t0.clone(), t1.clone())
        .x_tick_generation(TimeTicks::function(move |ctx| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            let (lo, hi) = ctx.instant_domain().expect("instant domain");
            diff_ref.lock().unwrap().push(hi.unix_ns() - lo.unix_ns());
            Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
        }))
        .size(600, 320);
        assert!(plot.get_recipe().is_err());
        let out = plot.render().unwrap();
        let before = calls.load(Ordering::SeqCst);
        assert!(before >= 1);
        assert!(seen_diff.lock().unwrap().iter().all(|&d| d == 1));
        let _ = out.encode(crate::output::PngOptions::default()).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), before);

        // 2. Empty Vec::<AxisTick>::new() compiles with default P = f64 and fails preflight.
        let empty: Vec<AxisTick> = Vec::new();
        assert!(Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .x_ticks(empty)
        .render()
        .is_err());

        // 3. 12:00+08:00 == 04:00Z rejected as duplicate x on Line; default display zone rules.
        let d = Date::new(2024, 6, 1).unwrap();
        let plus8 = TimeZone::fixed_offset(8 * 3600)
            .unwrap()
            .resolve_local(LocalTimestamp::new(d, 12, 0, 0, 0).unwrap(), None)
            .unwrap();
        let utc = TimeZone::utc()
            .resolve_local(LocalTimestamp::new(d, 4, 0, 0, 0).unwrap(), None)
            .unwrap();
        assert_eq!(plus8.compare_instant(&utc), std::cmp::Ordering::Equal);
        assert!(Plot::line(
            TimeValues::nullable("t", [Some(plus8.clone()), Some(utc.clone())]).unwrap(),
            NumericValues::new("y", [1.0, 2.0]),
        )
        .render()
        .is_err());
        let ny = TimeZone::iana("America/New_York").unwrap();
        let winter = ny
            .resolve_local(
                LocalTimestamp::new(Date::new(2024, 1, 15).unwrap(), 9, 0, 0, 0).unwrap(),
                None,
            )
            .unwrap();
        let summer = ny
            .resolve_local(
                LocalTimestamp::new(Date::new(2024, 7, 15).unwrap(), 9, 0, 0, 0).unwrap(),
                None,
            )
            .unwrap();
        assert_eq!(
            TimeValues::nullable("t", [Some(winter), Some(summer)])
                .unwrap()
                .default_display_zone(),
            ny
        );
        assert_eq!(
            TimeValues::nullable("t", [Some(plus8), Some(utc)])
                .unwrap()
                .default_display_zone(),
            TimeZone::utc()
        );

        // 4. Line exact i128 ordering & distinctness even when span > 2^53.
        let wide_t = TimeValues::unix_ns(
            "t",
            [Some(t + 10_000_000_000_000_000), Some(t + 1), Some(t)],
        )
        .unwrap();
        assert!(Plot::line(wide_t, NumericValues::new("y", [3.0, 2.0, 1.0]))
            .size(600, 320)
            .render()
            .is_ok());

        // 5. NumericFormat rejected on temporal axis.
        let dates = DateValues::ymd("day", [(2024, 1, 1), (2024, 3, 1)]).unwrap();
        assert!(
            Plot::scatter(dates.clone(), NumericValues::new("y", [1.0, 2.0]))
                .x_tick_format(Some(NumericFormat::default()))
                .render()
                .is_err()
        );

        // 6. Canvas temporal range_group exact union succeeds and mixed kinds fail.
        let p1 = Plot::scatter(
            DateValues::ymd("d", [(2024, 1, 1), (2024, 1, 10)]).unwrap(),
            NumericValues::new("y", [1.0, 2.0]),
        );
        let p2 = Plot::scatter(
            DateValues::ymd("d", [(2024, 1, 5), (2024, 1, 20)]).unwrap(),
            NumericValues::new("y", [2.0, 3.0]),
        );
        let canvas = Canvas::grid(1, 2)
            .unwrap()
            .panel(0, 0, p1)
            .unwrap()
            .panel(0, 1, p2)
            .unwrap()
            .range_group(AxisRef::X, [(0, 0), (0, 1)])
            .unwrap();
        canvas.size(960, 420).render().unwrap();

        let mixed = Canvas::grid(1, 2)
            .unwrap()
            .panel(
                0,
                0,
                Plot::scatter(dates.clone(), NumericValues::new("y", [1.0, 2.0])),
            )
            .unwrap()
            .panel(
                0,
                1,
                Plot::scatter(
                    DurationValues::from_units("dur", [Some(0), Some(10)], DurationUnit::Second)
                        .unwrap(),
                    NumericValues::new("y", [1.0, 2.0]),
                ),
            )
            .unwrap()
            .range_group(AxisRef::X, [(0, 0), (0, 1)])
            .unwrap();
        assert!(mixed.size(800, 360).render().is_err());

        // 7. Portable recipe round-trip for calendar TimeTicks & temporal window.
        let recipe = Plot::scatter(dates, NumericValues::new("y", [1.0, 2.0]))
            .x_limits(
                Date::new(2024, 1, 1).unwrap(),
                Date::new(2024, 3, 1).unwrap(),
            )
            .x_tick_generation(
                TimeTicks::calendar(CalendarUnit::Month)
                    .step(1)
                    .unwrap()
                    .format(TimeFormat::pattern("%Y-%m").unwrap()),
            )
            .get_recipe()
            .unwrap();
        let path = std::env::temp_dir().join("lichtung_b07_time_recipe_test.toml");
        recipe.write(&path).unwrap();
        let toml = std::fs::read_to_string(&path).unwrap();
        let reread = crate::recipe::Recipe::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(toml.contains("calendar"));
        assert!(toml.contains("2024-01-01"));
        assert!(!reread.bindings().is_empty());
    }
}
