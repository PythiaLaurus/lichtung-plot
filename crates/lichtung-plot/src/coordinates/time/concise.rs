//! Contextual concise date/time formatting and fixed ICU4X 2.4.0 localization.

use std::collections::BTreeMap;
use std::fmt::{self, Write};

use icu_calendar::{Date as IcuDate, Gregorian};
use icu_datetime::fieldsets;
use icu_datetime::fieldsets::enums::{
    CalendarPeriodFieldSet as Period, CompositeDateTimeFieldSet as Fields,
    DateFieldSet as CalendarDate,
};
use icu_datetime::input::{DateTime as IcuDateTime, Time as IcuTime};
use icu_datetime::options::{SubsecondDigits, TimePrecision, YearStyle};
use icu_datetime::preferences::CalendarAlgorithm;
use icu_datetime::{DateTimeFormatterPreferences, FixedCalendarDateTimeFormatter};
use icu_locale::{LanguageIdentifier, Locale, LocaleCanonicalizer, LocaleExpander};

use super::{CalendarUnit, TemporalKind};
use crate::data::{Date, LocalTimestamp, TimeZone, Timestamp};
use crate::{Error, Result};

/// Temporal formatting granularity slot for [`super::TimeFormat::concise`].
///
/// [`CalendarUnit::Quarter`] maps to [`Self::Month`] and [`CalendarUnit::Week`]
/// maps to [`Self::Day`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimeGranularity {
    /// Whole calendar years (coarsest).
    Year,
    /// Calendar months (also used for quarter stepping).
    Month,
    /// Calendar days (also used for week stepping).
    Day,
    /// Local wall-clock hours.
    Hour,
    /// Local wall-clock minutes.
    Minute,
    /// Whole seconds.
    Second,
    /// Fractional seconds down to nanoseconds (finest).
    Subsecond,
}

impl TimeGranularity {
    /// All seven formatting granularities from coarsest to finest.
    pub const ALL: [Self; 7] = [
        Self::Year,
        Self::Month,
        Self::Day,
        Self::Hour,
        Self::Minute,
        Self::Second,
        Self::Subsecond,
    ];

    /// Canonical lowercase recipe/Python name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Day => "day",
            Self::Hour => "hour",
            Self::Minute => "minute",
            Self::Second => "second",
            Self::Subsecond => "subsecond",
        }
    }

    /// Parse canonical lowercase granularity name: `"year"`, `"month"`, `"day"`,
    /// `"hour"`, `"minute"`, `"second"`, or `"subsecond"`.
    pub fn parse(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|slot| slot.as_str() == name)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "unknown time granularity {name:?}; expected one of {}",
                        Self::ALL.map(Self::as_str).join(", ")
                    )
                    .into(),
                )
            })
    }

    /// Map a calendar stepping unit to its concise formatting granularity.
    #[must_use]
    pub const fn from_calendar_unit(unit: CalendarUnit) -> Self {
        match unit {
            CalendarUnit::Year => Self::Year,
            CalendarUnit::Quarter | CalendarUnit::Month => Self::Month,
            CalendarUnit::Week | CalendarUnit::Day => Self::Day,
            CalendarUnit::Hour => Self::Hour,
            CalendarUnit::Minute => Self::Minute,
            CalendarUnit::Second => Self::Second,
        }
    }
}

/// Concise contextual temporal format policy.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ConciseTimeFormat {
    /// Canonical validated BCP 47 locale tag, or `None` for invariant ISO-like formatting.
    pub(crate) locale: Option<String>,
    /// Whether to hoist common higher-order context into an axis-owned context note.
    pub(crate) show_context: bool,
    /// Per-granularity strftime/localized format overrides for normal ticks.
    pub(crate) formats: BTreeMap<TimeGranularity, String>,
    /// Per-granularity strftime/localized format overrides for boundary/transition ticks.
    pub(crate) zero_formats: BTreeMap<TimeGranularity, String>,
    /// Per-granularity strftime/localized format overrides for the axis context note.
    pub(crate) context_formats: BTreeMap<TimeGranularity, String>,
}

impl Default for ConciseTimeFormat {
    fn default() -> Self {
        Self {
            locale: None,
            show_context: true,
            formats: BTreeMap::new(),
            zero_formats: BTreeMap::new(),
            context_formats: BTreeMap::new(),
        }
    }
}

/// Result of formatting a complete ordered temporal tick sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormattedTemporalSet {
    pub(crate) labels: Vec<String>,
    pub(crate) context_note: Option<String>,
}

/// Validate a strftime-style format string (and reject unsupported display controls).
pub(crate) fn validate_pattern_string(pattern: &str, allow_empty: bool) -> Result<()> {
    if pattern.is_empty() {
        if allow_empty {
            return Ok(());
        }
        return Err(Error::Data("time format pattern must not be empty".into()));
    }
    crate::text::validate_for(pattern, "time format pattern")?;
    let epoch = chrono::DateTime::from_timestamp(0, 0).expect("epoch valid");
    let mut scratch = String::new();
    fmt::write(&mut scratch, format_args!("{}", epoch.format(pattern)))
        .map_err(|_| invalid_pattern_error(pattern))
}

fn invalid_pattern_error(pattern: &str) -> Error {
    use chrono::format::{Item, StrftimeItems};

    let message = format!("invalid time format pattern {pattern:?}");
    let mut fields = pattern.match_indices('%');
    while let Some((start, _)) = fields.next() {
        let rest = &pattern[start..];
        if rest.starts_with("%%") {
            fields.next();
            continue;
        }
        // Chrono's lenient parser returns the exact source text consumed
        // by an invalid directive. %#z parses successfully but is input-only.
        let len = if rest.starts_with("%#z") {
            "%#z".len()
        } else if let Some(Item::Literal(field)) = StrftimeItems::new_lenient(rest).next() {
            field.len()
        } else {
            continue;
        };
        return crate::errors::parse_error("strftime", pattern, start, start + len, message);
    }
    Error::Data(message.into())
}

/// Locale resolution must find Gregorian data in the installed bundle. ICU also
/// succeeds for unknown languages by falling back to root, so compare against
/// root's actual calendar names rather than guessing from a list of languages.
pub(super) fn validate_bcp47_locale(tag: &str) -> Result<String> {
    let unsupported =
        |reason: &str| Error::Data(format!("unsupported BCP 47 locale {tag:?}: {reason}").into());
    if tag.contains('_') {
        return Err(unsupported("expected hyphen-separated subtags"));
    }
    let mut locale = Locale::try_from_str(tag)
        .map_err(|_| Error::Data(format!("malformed BCP 47 locale tag {tag:?}").into()))?;
    LocaleCanonicalizer::new_extended().canonicalize(&mut locale);
    let id = &locale.id;
    if id.language.is_unknown() {
        return Err(unsupported("an explicit language is required"));
    }
    // Likely-subtags are not a region registry: und-GB, for example, can
    // stay und even though en-GB has a full set of localized date patterns.
    // Exclude the BCP 47 private-use and unknown placeholders; let ICU
    // perform language/region fallback for real locale preferences.
    if let Some(region) = id.region {
        let region = region.as_str();
        if matches!(region, "AA" | "ZZ")
            || ("QM"..="QZ").contains(&region)
            || ("XA"..="XZ").contains(&region)
        {
            return Err(unsupported("unknown or private-use region"));
        }
    }
    if let Some(script) = id.script {
        let mut probe = LanguageIdentifier::UNKNOWN;
        probe.script = Some(script);
        LocaleExpander::new_extended().maximize(&mut probe);
        if probe.language.is_unknown() || probe.script != Some(script) {
            return Err(unsupported("unrecognized script"));
        }
    }
    let extensions = &locale.extensions;
    if !extensions.transform.is_empty()
        || !extensions.private.is_empty()
        || !extensions.other.is_empty()
        || !extensions.unicode.attributes.is_empty()
        || extensions
            .unicode
            .keywords
            .iter()
            .any(|(key, _)| !matches!(key.as_str(), "ca" | "hc"))
    {
        return Err(unsupported(
            "only calendar and hour-cycle preferences are supported",
        ));
    }
    let prefs = DateTimeFormatterPreferences::from_locale_strict(&locale)
        .map_err(|_| unsupported("invalid datetime preference"))?;
    if !matches!(
        prefs.calendar_algorithm,
        None | Some(CalendarAlgorithm::Gregory | CalendarAlgorithm::Iso8601)
    ) {
        return Err(unsupported("temporal axes use the Gregorian calendar"));
    }
    let months = |prefs| {
        FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, fieldsets::M::long())
            .map_err(|_| unsupported("Gregorian month names unavailable"))
    };
    let localized = months(prefs)?;
    let root = months(DateTimeFormatterPreferences::default())?;
    if (1..=12).all(|month| {
        let date = IcuDate::try_new_gregorian(1970, month, 1).expect("first day of month");
        localized.format(&date).to_string() == root.format(&date).to_string()
    }) {
        return Err(unsupported("no localized Gregorian data in bundled ICU4X"));
    }
    Ok(locale.to_string())
}

struct Tick {
    local: LocalTimestamp,
    instant: Option<Timestamp>,
    // A local timestamp in either fold needs an offset, even if the other
    // occurrence is outside the selected window.
    ambiguous_offset: Option<i32>,
}

impl Tick {
    fn new(kind: TemporalKind, raw: i128, zone: Option<&TimeZone>) -> Result<Self> {
        match kind {
            TemporalKind::Date => {
                let days = i64::try_from(raw)
                    .map_err(|_| Error::Data("date tick exceeds day range".into()))?;
                Ok(Self {
                    local: LocalTimestamp::new(Date::from_days_since_epoch(days)?, 0, 0, 0, 0)?,
                    instant: None,
                    ambiguous_offset: None,
                })
            }
            TemporalKind::Instant => {
                let instant = Timestamp::from_unix_ns(raw)?;
                let (local, offset, fold) =
                    zone.expect("effective instant zone").to_local(&instant)?;
                Ok(Self {
                    local,
                    instant: Some(instant),
                    ambiguous_offset: fold.map(|_| offset),
                })
            }
            TemporalKind::Duration => Err(Error::Data(
                "concise formatting requires dates or instants".into(),
            )),
        }
    }
}

use TimeGranularity::{Day, Hour, Minute, Month, Second, Subsecond, Year};

/// First significant calendar field. Time-of-day is always shown together
/// from hours down, including a locale's day period and decimal separator.
fn first_change(a: LocalTimestamp, b: LocalTimestamp) -> TimeGranularity {
    if a.date().year() != b.date().year() {
        Year
    } else if a.date().month() != b.date().month() {
        Month
    } else if a.date() != b.date() {
        Day
    } else if a.hour() != b.hour() {
        Hour
    } else if a.minute() != b.minute() {
        Minute
    } else if a.second() != b.second() {
        Second
    } else {
        Subsecond
    }
}

fn precision(time: LocalTimestamp) -> TimeGranularity {
    if time.nanos() != 0 {
        Subsecond
    } else if time.second() != 0 {
        Second
    } else if time.minute() != 0 {
        Minute
    } else if time.hour() != 0 {
        Hour
    } else if time.date().day() != 1 {
        Day
    } else if time.date().month() != 1 {
        Month
    } else {
        Year
    }
}

fn granularity(ticks: &[Tick], calendar: Option<CalendarUnit>) -> TimeGranularity {
    // Respect the actual calendar lattice (including one tick, a 12-month
    // stride or a 23-hour local day). Never discard finer local fields.
    let hint = calendar.map_or_else(
        || if ticks.len() == 1 { Day } else { Year },
        TimeGranularity::from_calendar_unit,
    );
    ticks
        .iter()
        .map(|tick| precision(tick.local))
        .fold(hint, TimeGranularity::max)
}

fn is_boundary(
    level: TimeGranularity,
    time: LocalTimestamp,
    change: Option<TimeGranularity>,
) -> bool {
    if change.is_some_and(|field| field < level) {
        return true;
    }
    match level {
        Year => change.is_none(),
        Month => time.date().month() == 1,
        Day => time.date().day() == 1,
        Hour => time.hour() == 0,
        Minute => time.minute() == 0,
        Second => time.second() == 0,
        Subsecond => time.nanos() == 0,
    }
}

fn invariant(
    time: LocalTimestamp,
    start: TimeGranularity,
    end: TimeGranularity,
    digits: u8,
) -> String {
    let date = time.date();
    let mut label = String::new();
    if start == Year {
        let year = date.year();
        if year < 0 {
            label.push('-');
        }
        write!(label, "{:04}", year.unsigned_abs()).unwrap();
    }
    if start <= Month && end >= Month {
        if !label.is_empty() {
            label.push('-');
        }
        write!(label, "{:02}", date.month()).unwrap();
    }
    if start <= Day && end >= Day {
        if !label.is_empty() {
            label.push('-');
        }
        write!(label, "{:02}", date.day()).unwrap();
    }
    if end >= Hour {
        if !label.is_empty() {
            label.push(' ');
        }
        write!(label, "{:02}:{:02}", time.hour(), time.minute()).unwrap();
        if end >= Second {
            write!(label, ":{:02}", time.second()).unwrap();
        }
        if end == Subsecond {
            let fraction = format!("{:09}", time.nanos());
            write!(label, ".{}", &fraction[..usize::from(digits)]).unwrap();
        }
    }
    label
}

fn fields(start: TimeGranularity, end: TimeGranularity, digits: u8) -> Fields {
    use icu_datetime::fieldsets::enums::{DateAndTimeFieldSet as DT, TimeFieldSet};
    let prec = match end {
        Subsecond => {
            TimePrecision::Subsecond(SubsecondDigits::try_from_int(digits).expect("1..=9"))
        }
        Second => TimePrecision::Second,
        _ => TimePrecision::Minute,
    };
    match (start, end) {
        (_, Year) => Fields::CalendarPeriod(Period::Y(
            fieldsets::Y::medium().with_year_style(YearStyle::Full),
        )),
        (Year, Month) => Fields::CalendarPeriod(Period::YM(
            fieldsets::YM::medium().with_year_style(YearStyle::Full),
        )),
        (_, Month) => Fields::CalendarPeriod(Period::M(fieldsets::M::medium())),
        (Year, Day) => Fields::Date(CalendarDate::YMD(
            fieldsets::YMD::medium().with_year_style(YearStyle::Full),
        )),
        (Month, Day) => Fields::Date(CalendarDate::MD(fieldsets::MD::medium())),
        (_, Day) => Fields::Date(CalendarDate::D(fieldsets::D::short())),
        (Year, _) => Fields::DateTime(DT::YMDT(
            fieldsets::YMDT::medium()
                .with_year_style(YearStyle::Full)
                .with_time_precision(prec),
        )),
        (Month, _) => Fields::DateTime(DT::MDT(fieldsets::MDT::medium().with_time_precision(prec))),
        (Day, _) => Fields::DateTime(DT::DT(fieldsets::DT::short().with_time_precision(prec))),
        _ => Fields::Time(TimeFieldSet::T(
            fieldsets::T::short().with_time_precision(prec),
        )),
    }
}

/// Compile only field sets actually reached in this ordered tick set.
struct Localized {
    prefs: DateTimeFormatterPreferences,
    formatters: Vec<(Fields, FixedCalendarDateTimeFormatter<Gregorian, Fields>)>,
}

impl Localized {
    fn new(tag: &str) -> Result<Self> {
        let locale = Locale::try_from_str(tag)
            .map_err(|_| Error::Data(format!("invalid time locale {tag:?}").into()))?;
        Ok(Self {
            prefs: (&locale).into(),
            formatters: Vec::new(),
        })
    }

    fn format(&mut self, time: LocalTimestamp, fields: Fields) -> Result<String> {
        let date = time.date();
        let input = IcuDateTime {
            date: IcuDate::try_new_gregorian(date.year(), date.month(), date.day())
                .map_err(|err| Error::Data(format!("ICU4X Gregorian date {date}: {err}").into()))?,
            time: IcuTime::try_new(time.hour(), time.minute(), time.second(), time.nanos())
                .map_err(|err| Error::Data(format!("ICU4X time {time}: {err}").into()))?,
        };
        let formatter = if let Some((_, fmt)) =
            self.formatters.iter().find(|(set, _)| *set == fields)
        {
            fmt
        } else {
            let fmt = FixedCalendarDateTimeFormatter::try_new(self.prefs, fields)
                .map_err(|err| Error::Data(format!("ICU4X datetime formatter: {err}").into()))?;
            self.formatters.push((fields, fmt));
            &self.formatters.last().expect("inserted").1
        };
        Ok(formatter.format(&input).to_string())
    }

    fn expand(&mut self, time: LocalTimestamp, pattern: &str) -> Result<String> {
        let mut output = String::with_capacity(pattern.len());
        let mut chars = pattern.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                output.push(c);
                continue;
            }
            let token = chars.next().expect("validated strftime pattern");
            let fields = match token {
                'b' | 'h' => Fields::CalendarPeriod(Period::M(fieldsets::M::medium())),
                'B' => Fields::CalendarPeriod(Period::M(fieldsets::M::long())),
                'a' => Fields::Date(CalendarDate::E(fieldsets::E::medium())),
                'A' => Fields::Date(CalendarDate::E(fieldsets::E::long())),
                _ => {
                    output.push('%');
                    output.push(token);
                    continue;
                }
            };
            output.push_str(&self.format(time, fields)?.replace('%', "%%"));
        }
        Ok(output)
    }
}

struct Renderer<'a> {
    localized: Option<Localized>,
    zone: Option<&'a TimeZone>,
    digits: u8,
}

impl Renderer<'_> {
    fn render(
        &mut self,
        tick: &Tick,
        start: TimeGranularity,
        end: TimeGranularity,
        pattern: Option<&String>,
    ) -> Result<String> {
        if let Some(pattern) = pattern {
            let expanded;
            let pattern = if let Some(locale) = &mut self.localized {
                expanded = locale.expand(tick.local, pattern)?;
                &expanded
            } else {
                pattern
            };
            return match &tick.instant {
                Some(ts) => self
                    .zone
                    .expect("effective instant zone")
                    .format_instant(ts, pattern),
                None => super::format_date_pattern(tick.local.date(), pattern),
            };
        }
        if let Some(locale) = &mut self.localized {
            locale.format(tick.local, fields(start, end, self.digits))
        } else {
            Ok(invariant(tick.local, start, end, self.digits))
        }
    }
}

/// A custom note can only justify eliding a contiguous prefix of calendar
/// fields. Literal text, escaped percents and two-digit years prove nothing.
fn context_start(pattern: &str) -> TimeGranularity {
    use chrono::format::{Fixed, Item, Numeric, StrftimeItems};
    let (mut year, mut month, mut day) = (false, false, false);
    for item in StrftimeItems::new(pattern) {
        match item {
            Item::Numeric(Numeric::Year, _) => year = true,
            Item::Numeric(Numeric::Month, _)
            | Item::Fixed(Fixed::LongMonthName | Fixed::ShortMonthName) => month = true,
            Item::Numeric(Numeric::Day, _) => day = true,
            _ => {}
        }
    }
    if !year {
        Year
    } else if !month {
        Month
    } else if !day {
        Day
    } else {
        Hour
    }
}

pub(super) fn format_concise_ticks(
    kind: TemporalKind,
    positions: &[i128],
    zone: Option<&TimeZone>,
    spec: &ConciseTimeFormat,
    calendar: Option<CalendarUnit>,
) -> Result<FormattedTemporalSet> {
    let ticks = positions
        .iter()
        .map(|&raw| Tick::new(kind, raw, zone))
        .collect::<Result<Vec<_>>>()?;
    let Some(first) = ticks.first() else {
        return Ok(FormattedTemporalSet {
            labels: Vec::new(),
            context_note: None,
        });
    };
    let level = granularity(&ticks, calendar);
    let mut renderer = Renderer {
        localized: spec.locale.as_deref().map(Localized::new).transpose()?,
        zone,
        digits: ticks
            .iter()
            .map(|t| {
                let mut n = t.local.nanos();
                let mut digits = 9;
                while digits > 1 && n.is_multiple_of(10) {
                    n /= 10;
                    digits -= 1;
                }
                digits
            })
            .max()
            .expect("nonempty ticks"),
    };
    let context = spec.context_formats.get(&level);
    let show = spec.show_context && context.is_none_or(|p| !p.is_empty());
    let start = if show {
        ticks
            .iter()
            .map(|t| first_change(first.local, t.local))
            .fold(level.min(Hour), TimeGranularity::min)
    } else {
        Year
    };
    let start = context.map_or(start, |pat| start.min(context_start(pat)));
    let zone = zone.filter(|z| level >= Hour || **z != TimeZone::utc());
    let mut note = String::new();
    if show {
        if let Some(pattern) = context {
            note = renderer.render(first, Year, level, Some(pattern))?;
        } else {
            let common = match start {
                Year => None,
                Month => Some(Year),
                Day => Some(Month),
                _ => Some(Day),
            };
            if let Some(end) = common {
                note = renderer.render(first, Year, end, None)?;
            }
            if let Some(zone) = zone {
                if !note.is_empty() {
                    note.push(' ');
                }
                write!(note, "{zone}").unwrap();
            }
        }
    }
    let mut labels = Vec::with_capacity(ticks.len());
    let mut previous = None;
    for tick in &ticks {
        let change = previous.map(|prev| first_change(prev, tick.local));
        let lead = change.unwrap_or(start).min(level).min(Hour);
        let transition = lead < level.min(Hour);
        let boundary = transition || is_boundary(level, tick.local, change);
        let pattern = if transition {
            spec.zero_formats.get(&level)
        } else if boundary {
            spec.zero_formats
                .get(&level)
                .or_else(|| spec.formats.get(&level))
        } else {
            spec.formats.get(&level)
        };
        let mut label = renderer.render(tick, lead, level, pattern)?;
        if let Some(offset) = tick.ambiguous_offset {
            let offset = chrono::FixedOffset::east_opt(offset)
                .expect("actual UTC offset")
                .to_string();
            if !label.contains(&offset) && !label.contains(&offset.replace(':', "")) {
                label.push_str(&offset);
            }
        }
        if previous.is_none() && !show {
            if let Some(zone) = zone {
                write!(label, " {zone}").unwrap();
            }
        }
        previous = Some(tick.local);
        labels.push(label);
    }
    Ok(FormattedTemporalSet {
        labels,
        context_note: (!note.is_empty()).then_some(note),
    })
}
