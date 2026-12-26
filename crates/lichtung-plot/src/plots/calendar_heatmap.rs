//! Standalone Gregorian calendar heatmap family (`PlotKind::CalendarHeatmap`).

mod labels;

pub(crate) use labels::styles as label_styles;
use std::sync::Arc;

use icu_calendar::{Date as IcuDate, Gregorian};
use icu_datetime::{fieldsets, DateTimeFormatterPreferences, FixedCalendarDateTimeFormatter};
use icu_locale::Locale;

use crate::alpha::{marks::ObservationAlpha, AlphaTarget, AlphaUnitKind};
use crate::builder::PlotDescription;
use crate::coordinates::{DataCoordinate, DataPosition, NumericCoordinate};
use crate::data::source::{push_source, reserve_source, sort_source_by};
use crate::data::{
    AxisValues, DataRole, Date, PlotData, RawKey, SourceMembers, SourceRows, TimeZone,
};
use crate::elements::model::{ElementRole, MemberKey};
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::input::calendar::validate_calendar_heatmap_input;
use crate::input::samples::SampleSources;
use crate::input::PlotInput;
use crate::layout::fit::PlanError;
use crate::layout::{Layout, PixelRect, Projection};
use crate::render::backend::{
    with_clip, with_paint, Backend, FillStyle, LineStyle, PlacedText, Point2D, TextAnchor,
};
use crate::spec::{CalendarAggregate, PlotMeasureContext, PlotRenderResult, WeekStart};
use crate::theme::{ColorbarPaint, ContinuousColorScale, ContinuousColors, ResolvedTheme};
use crate::units::Unit;
use crate::{Color, Error, Result, Text};

/// Maximum spanned Gregorian years in a single calendar heatmap (protects against OOM).
const MAX_CALENDAR_YEARS: i32 = 100;
/// Default English short Gregorian month labels (Jan..Dec).
const DEFAULT_MONTH_LABELS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
/// Default English short Gregorian weekday labels starting on Monday (Mon..Sun).
const DEFAULT_WEEKDAY_LABELS_MONDAY: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Distinct scientific state of one real Gregorian calendar day inside a spanned year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarCellState {
    /// At least one valid finite observation (or count) on this date (includes true zero `0.0`).
    Observed,
    /// At least one observation fell on this date, but all values were missing (`None`).
    Missing,
    /// No observation fell on this date within the spanned year.
    Unobserved,
}

impl CalendarCellState {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Missing => "missing",
            Self::Unobserved => "unobserved",
        }
    }
}

/// One stepped Gregorian month-boundary polyline inside a year grid.
///
/// Vertices are `(week_col, weekday_row)` grid corner coordinates separating `month` (`1..=11`)
/// from `month + 1` along actual cell edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarMonthBorder {
    year: i32,
    month: u8,
    points: Vec<(u8, u8)>,
}

impl CalendarMonthBorder {
    /// Gregorian year owning this boundary.
    #[must_use]
    pub const fn year(&self) -> i32 {
        self.year
    }

    /// Earlier month (`1..=11`) separated from `month + 1`.
    #[must_use]
    pub const fn month(&self) -> u8 {
        self.month
    }

    /// Ordered `(week_col, weekday_row)` grid vertex coordinates along cell edges.
    #[must_use]
    pub fn points(&self) -> &[(u8, u8)] {
        &self.points
    }
}

/// Summary bounds for one Gregorian year panel in a calendar heatmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarYearBounds {
    year: i32,
    weeks: u8,
    first_date: Date,
    last_date: Date,
    observed_days: usize,
    missing_days: usize,
}

impl CalendarYearBounds {
    /// Gregorian year number.
    #[must_use]
    pub const fn year(&self) -> i32 {
        self.year
    }

    /// Number of week columns spanned by this year (`53` or `54`).
    #[must_use]
    pub const fn weeks(&self) -> u8 {
        self.weeks
    }

    /// First civil date of the year (`YYYY-01-01`).
    #[must_use]
    pub const fn first_date(&self) -> Date {
        self.first_date
    }

    /// Last civil date of the year (`YYYY-12-31`).
    #[must_use]
    pub const fn last_date(&self) -> Date {
        self.last_date
    }

    /// Count of dates in this year with finite observed values.
    #[must_use]
    pub const fn observed_days(&self) -> usize {
        self.observed_days
    }

    /// Count of dates in this year with observed-missing (`None`) values.
    #[must_use]
    pub const fn missing_days(&self) -> usize {
        self.missing_days
    }
}

/// Prepared Gregorian calendar heatmap scientific result returned by `render_with_results()`.
#[derive(Debug, Clone)]
pub struct CalendarResult {
    dates: Arc<[Date]>,
    year: Arc<[i32]>,
    week: Arc<[u8]>,
    weekday: Arc<[u8]>,
    values: Arc<[Option<f64>]>,
    valid_counts: Arc<[usize]>,
    states: Arc<[CalendarCellState]>,
    members: Arc<[Option<SourceMembers>]>,
    years: Arc<[i32]>,
    empty_years: Arc<[i32]>,
    year_bounds: Arc<[CalendarYearBounds]>,
    month_borders: Arc<[CalendarMonthBorder]>,
    week_start: WeekStart,
    aggregate: Option<CalendarAggregate>,
    timezone: Option<TimeZone>,
    unit: Option<Unit>,
}

impl CalendarResult {
    /// All active civil dates across spanned years (365/366 per year; excludes inactive partial-week padding).
    #[must_use]
    pub fn dates(&self) -> &[Date] {
        &self.dates
    }

    /// Gregorian year for each active cell.
    #[must_use]
    pub fn year(&self) -> &[i32] {
        &self.year
    }

    /// Zero-based week column index (`0..weeks`) for each active cell relative to `week_start`.
    #[must_use]
    pub fn week(&self) -> &[u8] {
        &self.week
    }

    /// Zero-based weekday row index (`0..7`) for each active cell relative to `week_start`.
    #[must_use]
    pub fn weekday(&self) -> &[u8] {
        &self.weekday
    }

    /// Aggregated or raw finite value for each active cell (`None` for unobserved or missing days).
    #[must_use]
    pub fn values(&self) -> &[Option<f64>] {
        &self.values
    }

    /// Number of present finite measurements on each date before reduction.
    /// Use [`Self::states`] to distinguish a missing day from a day without rows.
    #[must_use]
    pub fn valid_counts(&self) -> &[usize] {
        &self.valid_counts
    }

    /// Cell state (`Observed`, `Missing`, or `Unobserved`) for each active cell.
    #[must_use]
    pub fn states(&self) -> &[CalendarCellState] {
        &self.states
    }

    /// Contributing source row relations for the cell at `index`.
    #[must_use]
    pub fn members(&self, index: usize) -> Option<&SourceMembers> {
        self.members.get(index).and_then(Option::as_ref)
    }

    /// Ordered Gregorian years spanned by this calendar heatmap.
    #[must_use]
    pub fn years(&self) -> &[i32] {
        &self.years
    }

    /// Spanned Gregorian years containing zero observations.
    #[must_use]
    pub fn empty_years(&self) -> &[i32] {
        &self.empty_years
    }

    /// Per-year structural bounds and observation counts.
    #[must_use]
    pub fn year_bounds(&self) -> &[CalendarYearBounds] {
        &self.year_bounds
    }

    /// Exact stepped month-boundary polylines in `(week_col, weekday_row)` coordinates.
    #[must_use]
    pub fn month_borders(&self) -> &[CalendarMonthBorder] {
        &self.month_borders
    }

    /// Starting weekday used to lay out columns and rows.
    #[must_use]
    pub const fn week_start(&self) -> WeekStart {
        self.week_start
    }

    /// Daily aggregation rule, or `None` when duplicate dates are rejected.
    #[must_use]
    pub const fn aggregate(&self) -> Option<CalendarAggregate> {
        self.aggregate
    }

    /// Effective timezone used to resolve `Instant` inputs (`None` for civil `DateValues`).
    #[must_use]
    pub const fn timezone(&self) -> Option<&TimeZone> {
        self.timezone.as_ref()
    }

    /// Output value unit (`None` when `aggregate == Some(CalendarAggregate::Count)` or unitless).
    #[must_use]
    pub const fn unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }
}

/// Weekday relative to Monday (`0 = Monday .. 6 = Sunday`) for any Gregorian `Date`.
///
/// `1970-01-01` (epoch day `0`) was a Thursday (`3`).
#[inline]
const fn weekday_monday_zero(date: Date) -> i64 {
    (date.days_since_epoch() + 3).rem_euclid(7)
}

/// Validate a BCP-47 locale tag against bundled ICU4X Gregorian calendar data and format
/// localized short month names (`Jan..Dec`) and short weekday names rotated by `week_start`.
pub(crate) fn localized_calendar_labels(
    locale: Option<&str>,
    week_start: WeekStart,
) -> Result<([String; 12], [String; 7])> {
    let shift = match week_start {
        WeekStart::Monday => 0_usize,
        WeekStart::Sunday => 6_usize,
    };
    let Some(raw_locale) = locale else {
        let months = DEFAULT_MONTH_LABELS.map(str::to_owned);
        let weekdays =
            std::array::from_fn(|i| DEFAULT_WEEKDAY_LABELS_MONDAY[(i + shift) % 7].to_owned());
        return Ok((months, weekdays));
    };
    let normalized = crate::coordinates::time::concise::validate_bcp47_locale(raw_locale)?;
    let parsed = normalized
        .parse::<Locale>()
        .map_err(|_| Error::Data(format!("invalid calendar locale {raw_locale:?}").into()))?;
    let prefs = DateTimeFormatterPreferences::from_locale_strict(&parsed)
        .map_err(|_| Error::Data(format!("unsupported calendar locale {raw_locale:?}").into()))?;

    let month_fmt =
        FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, fieldsets::M::medium())
            .map_err(|_| {
                Error::Data(
                    format!("Gregorian month names unavailable for locale {raw_locale:?}").into(),
                )
            })?;
    let weekday_fmt =
        FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, fieldsets::E::medium())
            .map_err(|_| {
                Error::Data(
                    format!("Gregorian weekday names unavailable for locale {raw_locale:?}").into(),
                )
            })?;

    let mut months: Vec<String> = Vec::with_capacity(12);
    for m in 1_u8..=12 {
        let date = IcuDate::try_new_gregorian(2024, m, 1)
            .map_err(|_| Error::Render("Gregorian reference month invalid".into()))?;
        months.push(month_fmt.format(&date).to_string());
    }
    // 2024-01-01 was a Monday -> Jan 1..7 gives Monday..Sunday.
    let mut monday_weekdays: Vec<String> = Vec::with_capacity(7);
    for day in 1_u8..=7 {
        let date = IcuDate::try_new_gregorian(2024, 1, day)
            .map_err(|_| Error::Render("Gregorian reference weekday invalid".into()))?;
        monday_weekdays.push(weekday_fmt.format(&date).to_string());
    }
    let months_arr: [String; 12] = months
        .try_into()
        .map_err(|_| Error::Render("expected 12 calendar month names".into()))?;
    let weekdays_arr: [String; 7] =
        std::array::from_fn(|i| monday_weekdays[(i + shift) % 7].clone());
    Ok((months_arr, weekdays_arr))
}

#[derive(Debug, Clone)]
struct PreparedCalendarCell {
    date: Date,
    year: i32,
    week: u8,
    weekday: u8,
    value: Option<f64>,
    state: CalendarCellState,
    fill: Option<Color>,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    member_rows: Option<Arc<SourceRows>>,
    source_members: Option<Arc<SourceMembers>>,
    fill_alpha: Option<ObservationAlpha>,
    value_label: Option<String>,
}

/// Prepared Gregorian calendar heatmap data shared across layout measurement and rendering.
#[derive(Debug, Clone)]
pub(crate) struct PreparedCalendarHeatmap {
    result: CalendarResult,
    cells: Vec<PreparedCalendarCell>,
    month_labels: [String; 12],
    weekday_labels: [String; 7],
    month_borders_enabled: bool,
    has_missing: bool,
    color_domain: (f64, f64),
    color_selection: ContinuousColorScale,
    color_scale: ContinuousColors,
    colorbar_paint: ColorbarPaint,
    colorbar_values: Option<Arc<crate::decorations::legend::descriptor::ContinuousTicks>>,
    pending_colorbar: Option<Arc<crate::decorations::legend::descriptor::PendingContinuous>>,
    color_format: Option<Arc<crate::numeric::format::NumericFormat>>,
    pub(crate) color_label: Text,
}

pub(crate) fn missing_key(
    fill: Color,
    theme: &ResolvedTheme,
) -> Result<crate::decorations::legend::descriptor::MissingKey> {
    Ok(crate::decorations::legend::descriptor::MissingKey {
        fill,
        outline: theme.marks.get_cells().get_cell_outline().cloned(),
        label: crate::data::source::copy_source_string("Missing")?,
    })
}

impl PreparedCalendarHeatmap {
    pub(crate) fn text_sources<'a>(
        &'a self,
        tick: &'a crate::theme::TextTheme,
        year: &'a crate::theme::TextTheme,
        value: &'a crate::theme::TextTheme,
    ) -> impl Iterator<Item = (String, &'a crate::theme::TextTheme)> + 'a {
        self.month_labels
            .iter()
            .chain(&self.weekday_labels)
            .map(move |s| (s.clone(), tick))
            .chain(
                self.result
                    .years()
                    .iter()
                    .map(move |y| (y.to_string(), year)),
            )
            .chain(
                self.cells
                    .iter()
                    .filter_map(move |cell| cell.value_label.as_ref().map(|v| (v.clone(), value))),
            )
    }

    /// Borrow the prepared scientific [`CalendarResult`].
    pub(crate) const fn result(&self) -> &CalendarResult {
        &self.result
    }

    pub(crate) fn missing_cell_fill(&self, theme: &ResolvedTheme) -> Color {
        self.color_scale
            .missing_color()
            .unwrap_or_else(|| theme.marks.get_cells().get_missing_fill())
    }

    pub(crate) fn guide_descriptor(
        &self,
        field: crate::data::category::RawField,
        theme: &ResolvedTheme,
    ) -> Result<Option<crate::decorations::legend::descriptor::ContinuousDescriptor>> {
        let Some(values) = &self.colorbar_values else {
            return Ok(None);
        };
        let missing = self
            .has_missing
            .then(|| missing_key(self.missing_cell_fill(theme), theme))
            .transpose()?;
        Ok(Some(
            crate::decorations::legend::descriptor::ContinuousDescriptor {
                mapping: Some((
                    field,
                    crate::data::source::source_arc(self.color_label.try_copy()?)?,
                )),
                paint: self.colorbar_paint.clone(),
                center: self.color_selection.get_center(),
                selection: self.color_selection.clone(),
                missing,
                domain: self.color_domain,
                exact: self.color_selection.get_domain().is_some(),
                format: self.color_format.clone(),
                ticks: values.clone(),
                channel: Some(crate::scales::ScaleChannel::FillColor),
                sources: Arc::default(),
                pending: self.pending_colorbar.clone(),
            },
        ))
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let outline = theme.marks.get_cells().get_cell_outline().cloned();
        let fill = crate::theme::FixedFillTheme::new(
            Color::rgb(0, 0, 0).with_alpha(theme.marks.get_cells().get_fill_alpha()),
            outline,
        )?
        .backend_style();
        for cell in &self.cells {
            if let Some(alpha) = cell.fill_alpha {
                guide.fill(
                    AlphaGlyphRole::Fill,
                    AlphaUnitKind::Observation,
                    AlphaUnit::observation(alpha),
                    alpha.value,
                    fill.clone(),
                    false,
                )?;
            }
        }
        Ok(())
    }
}

impl PreparedCalendarCell {
    fn observed_color(&self, role_alpha: f64) -> Option<Color> {
        let base = self.fill?;
        let alpha = self
            .fill_alpha
            .and_then(|a| a.value)
            .map_or(role_alpha, |v| v.alpha);
        Some(base.with_alpha((alpha * base.get_alpha()).clamp(0., 1.)))
    }
}

struct ObsRow {
    days: i64,
    date: Date,
    value: Option<f64>,
    slot: usize,
    row_id: Option<usize>,
    source_row: usize,
    row: usize,
}

struct DayAggregate {
    valid_count: usize,
    days: i64,
    value: Option<f64>,
    state: CalendarCellState,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    member_rows: Option<Arc<SourceRows>>,
    source_members: Option<Arc<SourceMembers>>,
    alpha: Option<ObservationAlpha>,
}

fn compute_month_borders_for_year(year: i32, zero_days: i64) -> Result<Vec<CalendarMonthBorder>> {
    let mut borders = Vec::new();
    reserve_source(&mut borders, 11)?;
    for month in 1_u8..=11 {
        let next_first = Date::new(year, month + 1, 1)?;
        let delta = next_first
            .days_since_epoch()
            .checked_sub(zero_days)
            .ok_or_else(|| Error::Data("calendar month border offset overflowed".into()))?;
        let col = u8::try_from(delta / 7)
            .map_err(|_| Error::Data("calendar month column overflowed".into()))?;
        let row = u8::try_from(delta % 7)
            .map_err(|_| Error::Data("calendar month row overflowed".into()))?;
        let points = if row == 0 {
            vec![(col, 0), (col, 7)]
        } else {
            vec![(col + 1, 0), (col + 1, row), (col, row), (col, 7)]
        };
        push_source(
            &mut borders,
            CalendarMonthBorder {
                year,
                month,
                points,
            },
        )?;
    }
    Ok(borders)
}

struct DailySeries {
    observations: Vec<ObsRow>,
    timezone: Option<TimeZone>,
    unit: Option<Unit>,
}

// One definition of local date and input selection for statistics, drawing
// and color training. A source row ID is never a slot into the value column.
fn daily_series(
    chart: &PlotDescription,
    slots: impl ExactSizeIterator<Item = usize>,
) -> Result<DailySeries> {
    let PlotInput::CalendarHeatmap {
        dates: input_dates,
        values: input_values,
    } = chart.input_ref()
    else {
        return Err(Error::Render(
            "CalendarHeatmap preparation requires CalendarHeatmap input".into(),
        ));
    };

    validate_calendar_heatmap_input(input_dates, input_values)?;

    let effective_timezone = match input_dates {
        AxisValues::Date(_) => {
            if chart.calendar_timezone_spec().is_some() {
                return Err(Error::Data(
                    "calendar_heatmap timezone applies to instant timestamps, not civil DateValues"
                        .into(),
                ));
            }
            None
        }
        AxisValues::Instant(tv) => Some(
            chart
                .calendar_timezone_spec()
                .cloned()
                .unwrap_or_else(|| tv.default_display_zone()),
        ),
        _ => unreachable!("validated by validate_calendar_heatmap_input"),
    };

    let output_unit = match chart.calendar_aggregate_spec() {
        Some(CalendarAggregate::Count) => None,
        Some(CalendarAggregate::Sum)
            if input_values.get_unit().is_some_and(|u| !u.is_additive()) =>
        {
            return Err(Error::Data("calendar_heatmap: a daily sum requires additive units; use temperature differences or linear measurements".into()));
        }
        _ => input_values.get_unit().cloned(),
    };

    if slots.len() == 0 {
        return Err(Error::Data(
            "calendar_heatmap has no observations in this panel".into(),
        ));
    }
    let source_rows = chart.source_row_map();
    let mut obs = Vec::new();
    reserve_source(&mut obs, slots.len())?;
    for (row, slot) in slots.enumerate() {
        crate::operation::check()?;
        let row_id = source_rows.and_then(|sr| sr.get(slot));
        let source_row = row_id.unwrap_or(slot);
        let obs_date = match input_dates {
            AxisValues::Date(dv) => dv.get(slot).flatten().ok_or_else(|| {
                Error::Data(
                    format!("calendar_heatmap dates contains null at source row {source_row}")
                        .into(),
                )
            })?,
            AxisValues::Instant(tv) => {
                let ts = tv.get(slot).flatten().ok_or_else(|| {
                    Error::Data(
                        format!("calendar_heatmap dates contains null at source row {source_row}")
                            .into(),
                    )
                })?;
                let zone = effective_timezone
                    .as_ref()
                    .expect("instant input has effective timezone");
                zone.to_local(ts)?.0.date()
            }
            _ => unreachable!("validated by validate_calendar_heatmap_input"),
        };
        let val = match input_values.get(slot).flatten() {
            Some(v) if !v.is_finite() => {
                return Err(Error::Data(
                    format!(
                        "calendar_heatmap values contains non-finite value at source row {source_row}"
                    )
                    .into(),
                ));
            }
            other => other,
        };
        obs.push(ObsRow {
            days: obs_date.days_since_epoch(),
            date: obs_date,
            value: val,
            slot,
            row_id,
            source_row,
            row,
        });
    }
    // Sort by (days, slot) using cancellable sort to group identical calendar dates deterministically.
    sort_source_by(&mut obs, |a, b| {
        a.days.cmp(&b.days).then_with(|| a.slot.cmp(&b.slot))
    })?;

    Ok(DailySeries {
        observations: obs,
        timezone: effective_timezone,
        unit: output_unit,
    })
}

// Count valid measurements in the same pass as the selected reduction.
// All input slots, including missing readings, remain in the provenance.
fn reduce_day(
    group: &[ObsRow],
    aggregate: Option<CalendarAggregate>,
) -> Result<(Option<f64>, usize)> {
    let run_date = group[0].date;
    if group.len() > 1 && aggregate.is_none() {
        return Err(Error::Data(
                format!(
                    "calendar_heatmap contains duplicate observations on date {run_date} (source rows {} and {}); specify aggregate (sum, mean, min, max, or count) to reduce duplicate dates",
                    group[0].source_row, group[1].source_row
                )
                .into(),
            ));
    }

    let Some(op) = aggregate else {
        return Ok((group[0].value, usize::from(group[0].value.is_some())));
    };
    let mut n = 0_usize;
    let mut sum = crate::numeric::binary::BinarySum::new();
    let mut extreme: Option<f64> = None;
    for row in group {
        crate::operation::check()?;
        let Some(v) = row.value else { continue };
        n += 1;
        match op {
            CalendarAggregate::Sum | CalendarAggregate::Mean => sum.add_value(v),
            CalendarAggregate::Min => extreme = Some(extreme.map_or(v, |x| x.min(v))),
            CalendarAggregate::Max => extreme = Some(extreme.map_or(v, |x| x.max(v))),
            CalendarAggregate::Count => {}
        }
    }
    if op == CalendarAggregate::Count {
        #[expect(
            clippy::cast_precision_loss,
            reason = "count of the present values in one in-memory day"
        )]
        return Ok((Some(n as f64), n));
    }
    if n == 0 || matches!(op, CalendarAggregate::Min | CalendarAggregate::Max) {
        return Ok((extreme, n));
    }
    let divisor = if op == CalendarAggregate::Mean { n } else { 1 };
    crate::numeric::binary::signed_ratio(sum.finish(), num_bigint::BigUint::from(divisor) << 1074)
        .map(|v| (Some(v), n))
        .map_err(|_| {
            Error::Data(
                format!(
                    "calendar_heatmap {} exceeds finite range on date {run_date}",
                    op.as_str()
                )
                .into(),
            )
        })
}

/// Shared scales train on one reduced quantity per observed date.
pub(crate) fn color_samples(
    chart: &PlotDescription,
    rows: Option<&[usize]>,
) -> Result<crate::NumericValues> {
    let PlotInput::CalendarHeatmap { values, .. } = chart.input_ref() else {
        return Err(Error::Render(
            "calendar color training requires calendar input".into(),
        ));
    };
    let mut samples = Vec::new();
    let map = chart.payload.calendar_color_map.as_ref();
    let unit = if chart.calendar_aggregate_spec() == Some(CalendarAggregate::Count) {
        None
    } else {
        map.map(crate::units::Converter::target)
            .or_else(|| values.get_unit())
    };
    let mut train = |slots: Option<&[usize]>| -> Result<()> {
        let n = slots.map_or(values.len(), <[usize]>::len);
        if n == 0 {
            return Ok(());
        }
        let daily = daily_series(chart, (0..n).map(|i| slots.map_or(i, |rows| rows[i])))?;
        reserve_source(&mut samples, n)?;
        for group in daily.observations.chunk_by(|a, b| a.days == b.days) {
            let (v, _) = reduce_day(group, chart.calendar_aggregate_spec())?;
            samples.push(display_value(map, v)?);
        }
        Ok(())
    };
    // Equal dates in distinct facets are independent populations.
    if rows.is_none() && chart.has_facets() {
        crate::orchestrator::facets::visit_frame_rows(chart, |frame, _| {
            train(frame.selected().map(|(slots, _)| slots))
        })?;
    } else {
        train(rows)?;
    }
    let values = crate::NumericValues::nullable(values.name(), samples);
    match unit {
        Some(unit) => values.unit(unit.clone()),
        None => Ok(values),
    }
}

fn display_value(map: Option<&crate::units::Converter>, value: Option<f64>) -> Result<Option<f64>> {
    match (map, value) {
        (Some(map), Some(v)) => map.convert(v).map(Some),
        _ => Ok(value),
    }
}

fn prepare_result(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<CalendarResult> {
    Ok(prepare_grid(chart, data, false)?.0)
}

fn calendar_entries(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    obs: &[ObsRow],
    draw: bool,
) -> Result<Vec<DayAggregate>> {
    let root_panel = crate::layout::PanelPath::root();
    let root_owner = crate::elements::ElementRef::layer(
        &chart.identity,
        &crate::elements::AncestorChain::EMPTY,
        &chart.identity,
        &chart.identity,
        crate::elements::LayerSlot::Primary,
        &root_panel,
        &root_panel,
    );
    let originals = chart.primary_layer_data(&root_owner.declaration());
    let sample_sources = SampleSources::new(&originals, &[DataRole::Time, DataRole::Value])?;
    let fill_alpha_spec = draw
        .then(|| chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[]))
        .transpose()?;

    let mut day_entries = Vec::new();
    reserve_source(&mut day_entries, obs.len())?;
    for group in obs.chunk_by(|a, b| a.days == b.days) {
        let (reduced_value, valid_count) = reduce_day(group, chart.calendar_aggregate_spec())?;
        let state = if reduced_value.is_some() {
            CalendarCellState::Observed
        } else {
            CalendarCellState::Missing
        };
        let mut alpha: Option<ObservationAlpha> = None;
        if let Some(spec) = &fill_alpha_spec {
            for entry in group {
                let next = ObservationAlpha::resolve(data, spec, entry.row)?;
                if alpha
                    .is_some_and(|old| old.value.map(|v| v.alpha) != next.value.map(|v| v.alpha))
                {
                    return Err(Error::Data(
                        format!(
                            "calendar_heatmap: conflicting fill alpha on date {}",
                            entry.date
                        )
                        .into(),
                    ));
                }
                alpha.get_or_insert(next);
            }
        }
        let members = sample_sources.members(group.iter().map(|r| r.slot))?;
        let source_members = Some(crate::data::source::source_arc(members)?);
        let (row_slot, row_id, member_rows) = if group.len() == 1 {
            (group[0].slot.into(), group[0].row_id, None)
        } else {
            let ids: Option<Vec<usize>> = group.iter().map(|r| r.row_id).collect();
            let member_rows = match ids {
                Some(raw_ids) => Some(crate::data::source::source_arc(SourceRows::new(raw_ids)?)?),
                None => None,
            };
            (None, None, member_rows)
        };

        push_source(
            &mut day_entries,
            DayAggregate {
                days: group[0].days,
                valid_count,
                value: reduced_value,
                state,
                row_slot,
                row_id,
                member_rows,
                source_members,
                alpha,
            },
        )?;
    }
    Ok(day_entries)
}

#[expect(
    clippy::too_many_lines,
    reason = "civil day order is shared by result fields, source members, and optional drawing cells"
)]
fn prepare_grid(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    draw: bool,
) -> Result<(CalendarResult, Vec<PreparedCalendarCell>)> {
    data.validate_row_source()?;
    let week_start = chart.calendar_week_start_spec();
    let aggregate = chart.calendar_aggregate_spec();
    let DailySeries {
        observations: obs,
        timezone: effective_timezone,
        unit: output_unit,
    } = daily_series(chart, (0..data.height()).map(|row| data.row_index(row)))?;
    let min_year = obs.first().expect("non-empty").date.year();
    let max_year = obs.last().expect("non-empty").date.year();
    let span_years = max_year
        .checked_sub(min_year)
        .and_then(|d| d.checked_add(1))
        .ok_or_else(|| Error::Data("calendar_heatmap year span overflowed".into()))?;
    if span_years > MAX_CALENDAR_YEARS {
        return Err(Error::Data(
            format!(
                "calendar_heatmap spans {span_years} years ({min_year}..={max_year}), exceeding the safety limit of {MAX_CALENDAR_YEARS} years"
            )
            .into(),
        ));
    }

    let day_entries = calendar_entries(chart, data, &obs, draw)?;
    // Build exact Gregorian year grids, CalendarResult arrays, cells, and month borders.
    let est_days = usize::try_from(span_years)
        .ok()
        .and_then(|y| y.checked_mul(366))
        .ok_or_else(|| Error::Data("calendar_heatmap cell capacity overflowed".into()))?;
    let mut res_dates = Vec::new();
    let mut res_year = Vec::new();
    let mut res_week = Vec::new();
    let mut res_weekday = Vec::new();
    let mut res_values = Vec::new();
    let mut valid_counts = Vec::new();
    let mut res_states = Vec::new();
    let mut res_members = Vec::new();
    let mut cells = Vec::new();
    let mut spanned_years = Vec::new();
    let mut empty_years = Vec::new();
    let mut year_bounds = Vec::new();
    let mut all_borders = Vec::new();
    reserve_source(&mut res_dates, est_days)?;
    reserve_source(&mut res_year, est_days)?;
    reserve_source(&mut res_week, est_days)?;
    reserve_source(&mut res_weekday, est_days)?;
    reserve_source(&mut res_values, est_days)?;
    reserve_source(&mut valid_counts, est_days)?;
    reserve_source(&mut res_states, est_days)?;
    reserve_source(&mut res_members, est_days)?;
    if draw {
        reserve_source(&mut cells, est_days)?;
    }
    let years_usize = usize::try_from(span_years)
        .map_err(|_| Error::Data("calendar_heatmap year count overflowed".into()))?;
    reserve_source(&mut spanned_years, years_usize)?;
    reserve_source(&mut year_bounds, years_usize)?;

    let offset = week_start.offset_from_monday();

    for year in min_year..=max_year {
        crate::operation::check()?;
        let jan1 = Date::new(year, 1, 1)?;
        let dec31 = Date::new(year, 12, 31)?;
        let jan1_days = jan1.days_since_epoch();
        let dec31_days = dec31.days_since_epoch();
        let lead = (weekday_monday_zero(jan1) - offset).rem_euclid(7);
        let zero_days = jan1_days
            .checked_sub(lead)
            .ok_or_else(|| Error::Data("calendar year week origin overflowed".into()))?;
        let total_days = dec31_days
            .checked_sub(jan1_days)
            .and_then(|d| d.checked_add(1))
            .ok_or_else(|| Error::Data("calendar year day count overflowed".into()))?;
        let num_weeks = u8::try_from((lead + total_days - 1) / 7 + 1)
            .map_err(|_| Error::Data("calendar week column count overflowed".into()))?;

        let mut observed_days = 0_usize;
        let mut missing_days = 0_usize;

        for day_num in jan1_days..=dec31_days {
            crate::operation::check()?;
            let cell_date = Date::from_days_since_epoch(day_num)?;
            let delta = day_num - zero_days;
            let week = u8::try_from(delta / 7)
                .map_err(|_| Error::Data("calendar week index overflowed".into()))?;
            let weekday = u8::try_from(delta % 7)
                .map_err(|_| Error::Data("calendar weekday index overflowed".into()))?;

            let found = day_entries
                .binary_search_by_key(&day_num, |e| e.days)
                .ok()
                .map(|idx| &day_entries[idx]);

            let (val, state, row_slot, row_id, member_rows, source_members, fill_alpha) =
                match found {
                    Some(entry) => {
                        match entry.state {
                            CalendarCellState::Observed => observed_days += 1,
                            CalendarCellState::Missing => {
                                missing_days += 1;
                            }
                            CalendarCellState::Unobserved => {}
                        }
                        (
                            entry.value,
                            entry.state,
                            entry.row_slot,
                            entry.row_id,
                            entry.member_rows.clone(),
                            entry.source_members.clone(),
                            entry.alpha,
                        )
                    }
                    None => (
                        None,
                        CalendarCellState::Unobserved,
                        None,
                        None,
                        None,
                        None,
                        None,
                    ),
                };

            push_source(&mut res_dates, cell_date)?;
            push_source(&mut res_year, year)?;
            push_source(&mut res_week, week)?;
            push_source(&mut res_weekday, weekday)?;
            push_source(&mut res_values, val)?;
            push_source(&mut valid_counts, found.map_or(0, |e| e.valid_count))?;
            push_source(&mut res_states, state)?;
            push_source(&mut res_members, source_members.as_deref().cloned())?;
            if draw {
                push_source(
                    &mut cells,
                    PreparedCalendarCell {
                        date: cell_date,
                        year,
                        week,
                        weekday,
                        value: val,
                        state,
                        fill: None,
                        row_slot,
                        row_id,
                        member_rows,
                        source_members,
                        fill_alpha,
                        value_label: None,
                    },
                )?;
            }
        }

        push_source(&mut spanned_years, year)?;
        if observed_days == 0 && missing_days == 0 {
            push_source(&mut empty_years, year)?;
        }
        push_source(
            &mut year_bounds,
            CalendarYearBounds {
                year,
                weeks: num_weeks,
                first_date: jan1,
                last_date: dec31,
                observed_days,
                missing_days,
            },
        )?;
        for border in compute_month_borders_for_year(year, zero_days)? {
            push_source(&mut all_borders, border)?;
        }
    }

    let result = CalendarResult {
        dates: Arc::from(res_dates),
        year: Arc::from(res_year),
        week: Arc::from(res_week),
        weekday: Arc::from(res_weekday),
        values: Arc::from(res_values),
        valid_counts: Arc::from(valid_counts),
        states: Arc::from(res_states),
        members: Arc::from(res_members),
        years: Arc::from(spanned_years),
        empty_years: Arc::from(empty_years),
        year_bounds: Arc::from(year_bounds),
        month_borders: Arc::from(all_borders),
        week_start,
        aggregate,
        timezone: effective_timezone,
        unit: output_unit,
    };

    Ok((result, cells))
}

#[expect(
    clippy::too_many_lines,
    reason = "one mounted color scale supplies day cells, guide and formatting"
)]
pub(crate) fn prepare(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    selection: ContinuousColorScale,
    numeric: crate::numeric::source::NumericBinding<'_>,
    materialization: crate::orchestrator::registration::ContinuousMaterialization,
) -> Result<PreparedCalendarHeatmap> {
    let (result, mut cells) = prepare_grid(chart, data, true)?;
    let (month_labels, weekday_labels) =
        localized_calendar_labels(chart.calendar_locale_spec(), result.week_start())?;
    let month_borders_enabled = chart.calendar_month_borders_spec();
    let has_missing = result.states().contains(&CalendarCellState::Missing);
    // Collect finite values across all years for the shared global color domain.
    let mut finite_vals: Vec<f64> = Vec::new();
    reserve_source(&mut finite_vals, result.dates().len())?;
    for &raw in result.values().iter().flatten() {
        crate::operation::check()?;
        let v = chart
            .payload
            .calendar_color_map
            .as_ref()
            .map_or(Ok(raw), |map| map.convert(raw))?;
        selection
            .get_normalization()
            .validate_input(v)
            .map_err(|err| err.with_prefix("calendar_heatmap"))?;
        push_source(&mut finite_vals, v)?;
    }
    let shared_domain = data
        .scales()
        .numeric_domain(
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::FillColor,
            None,
        )
        .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::FillColor));
    let (dom_lo, dom_hi) = match shared_domain {
        Some(pair) => pair,
        None => selection
            .prepared_domain(&finite_vals, "calendar_heatmap")?
            .as_pair(),
    };
    let resolved_scale = ContinuousColors::selected((dom_lo, dom_hi), &selection)
        .map_err(|err| err.with_prefix("calendar_heatmap"))?;
    let local_colorbar =
        materialization == crate::orchestrator::registration::ContinuousMaterialization::Local;
    let content = chart.legend_content_spec();
    let suppress_colorbar = local_colorbar && content.is_replace() && !content.has_native_refs();
    let defer_colorbar = local_colorbar
        && (content.has_edits() || (content.is_replace() && content.has_native_refs()));
    let colorbar_paint = if local_colorbar && !suppress_colorbar {
        resolved_scale.guide_paint(finite_vals.iter().copied())?
    } else {
        ColorbarPaint::Gradient(Arc::default())
    };

    // The scale and optional value labels share the same converted daily
    // quantities, in calendar order, including zero and excluding missing days.
    let mut labels = if chart.calendar_show_values_spec() {
        crate::numeric::profiles::format_automatic_values(&finite_vals)?.into_iter()
    } else {
        Vec::new().into_iter()
    };
    for (cell, &value) in cells
        .iter_mut()
        .filter(|cell| cell.value.is_some())
        .zip(&finite_vals)
    {
        crate::operation::check()?;
        cell.fill = Some(resolved_scale.color_rgba(Some(value))?);
        cell.value_label = labels.next();
    }
    // Prepare continuous colorbar ticks matching Heatmap's native guide pipeline.
    let color_format = data
        .scales()
        .color_format(
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::FillColor,
            None,
        )
        .cloned()
        .or_else(|| chart.color_label_format_spec().cloned());
    numeric.check_data(data)?;
    let origin = if selection.get_domain().is_some() {
        crate::formatting::NumericRangeOrigin::Explicit
    } else {
        crate::formatting::NumericRangeOrigin::Automatic
    };
    let pending_colorbar = if defer_colorbar {
        Some(Arc::new(
            crate::decorations::legend::descriptor::PendingContinuous::local(numeric, origin)?,
        ))
    } else {
        None
    };
    let colorbar_values = if local_colorbar {
        if suppress_colorbar {
            None
        } else if defer_colorbar {
            pending_colorbar.as_ref().map(|_| Arc::default())
        } else {
            Some(
                crate::decorations::legend::descriptor::domain_presentation_for_selection(
                    (dom_lo, dom_hi),
                    selection.get_center(),
                    Some(&selection),
                    color_format
                        .as_deref()
                        .map(|format| (format, numeric, origin)),
                )?,
            )
        }
    } else {
        None
    };
    let color_label = chart.prepare_color_label(None)?;
    Ok(PreparedCalendarHeatmap {
        result,
        cells,
        month_labels,
        weekday_labels,
        month_borders_enabled,
        has_missing,
        color_domain: (dom_lo, dom_hi),
        color_selection: selection,
        color_scale: resolved_scale,
        colorbar_paint,
        colorbar_values,
        pending_colorbar,
        color_format,
        color_label,
    })
}

/// Measured calendar heatmap mark payload committed to the winning layout.
#[derive(Debug)]
pub(crate) struct CalendarHeatmapPayload {
    clip: PixelRect,
    cells: Vec<DrawnCalendarCell>,
    month_borders: Vec<Vec<Point2D>>,
    month_border_style: LineStyle,
    chrome_labels: Vec<PlacedText>,
    colorbar: Option<crate::decorations::legend::LegendDrawPlan>,
}

#[derive(Debug, Clone)]
struct DrawnCalendarCell {
    corners: [Point2D; 4],
    fill: FillStyle,
    member_key: MemberKey,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    member_rows: Option<Arc<SourceRows>>,
    source_members: Option<Arc<SourceMembers>>,
    data_position: Option<DataPosition>,
    value_text: Option<PlacedText>,
}

impl CalendarHeatmapPayload {
    pub(crate) fn legend_draw(&self) -> Option<&crate::decorations::legend::LegendDrawPlan> {
        self.colorbar.as_ref()
    }

    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        backend: &mut dyn Backend,
    ) -> Result<()> {
        use crate::{elements::LayerSlot, layout::PaintRole};

        // Chrome labels (year labels, weekday labels, month labels) outside cell clip.
        with_mark_tag(backend, &PrimaryMarkTag::chrome(), |backend| {
            with_paint(backend, owner, PaintRole::Axes, None, |backend| {
                for label in &self.chrome_labels {
                    label.draw(backend)?;
                }
                Ok(())
            })
        })?;

        with_paint(
            backend,
            owner,
            PaintRole::Primary,
            Some(LayerSlot::Primary),
            |backend| {
                with_clip(backend, self.clip, |backend| {
                    for cell in &self.cells {
                        let tag = PrimaryMarkTag::calendar_cell(
                            ElementRole::Cell,
                            cell.member_key.clone(),
                            cell.row_slot,
                            cell.row_id,
                            cell.member_rows.clone(),
                            cell.source_members.clone(),
                            cell.data_position.clone(),
                        );
                        with_mark_tag(backend, &tag, |b| {
                            b.draw_polygon(&cell.corners, &cell.fill)
                        })?;
                        if let Some(text) = &cell.value_text {
                            let label_tag = PrimaryMarkTag::calendar_cell(
                                ElementRole::DataLabel,
                                cell.member_key.clone(),
                                cell.row_slot,
                                cell.row_id,
                                cell.member_rows.clone(),
                                cell.source_members.clone(),
                                cell.data_position.clone(),
                            );
                            label_tag.draw_label(backend, text)?;
                        }
                    }
                    if !self.month_borders.is_empty() {
                        let path_tag = PrimaryMarkTag::role_only(ElementRole::Path);
                        with_mark_tag(backend, &path_tag, |b| {
                            for poly in &self.month_borders {
                                b.draw_line(poly, &self.month_border_style)?;
                            }
                            Ok(())
                        })?;
                    }
                    Ok(())
                })
            },
        )?;

        if let Some(bar) = &self.colorbar {
            with_mark_tag(backend, &PrimaryMarkTag::chrome(), |backend| {
                with_paint(backend, owner, PaintRole::Legend, None, |backend| {
                    bar.draw(backend)
                })
            })?;
        }
        Ok(())
    }
}

/// Reserve the actual year and weekday gutter, heading and square day grid.
pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let Some(crate::orchestrator::registration::FamilyRef::CalendarHeatmap(prepared)) =
        registered.map(|reg| reg.family.as_ref())
    else {
        return Ok((320., 120.));
    };
    Ok(labels::Labels::new(prepared, theme)?.minimum())
}

#[expect(
    clippy::too_many_lines,
    reason = "freeze a calendar's measured day marks, boundaries and local colorbar together"
)]
pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::CalendarHeatmap(prepared) =
        reg.family.as_ref()
    else {
        return Err(Error::Render(
            "CalendarHeatmap measurement requires root-prepared marks".into(),
        )
        .into());
    };

    let scope = context.fit_scope();
    let labels = labels::Labels::new(prepared, theme)?;
    let (min_w, min_h) = labels.minimum();
    let panel = context.assignment.local.body;
    let (body, colorbar_plan) = if reg.policy.discrete_guide_use
        == crate::decorations::legend::discrete::scoped::GuideUse::Local
        && crate::orchestrator::registration::guide_descriptor(Some(reg))?.is_some()
    {
        let (shrunk, guide) = crate::plots::heatmap::guide::measure(
            Some(reg),
            panel,
            min_w,
            theme,
            &scope.child(crate::layout::AddressRole::OutsideGuideRight, 0)?,
            context.assignment.local.content_height.then_some(context),
        )?;
        let draw_plan = crate::plots::heatmap::guide::select(&guide, shrunk)?;
        (shrunk, Some(draw_plan))
    } else {
        (panel, None)
    };

    let year_bounds = prepared.result.year_bounds();
    let num_years = u32::try_from(year_bounds.len().max(1)).expect("bounded calendar year count");
    let max_weeks = year_bounds
        .iter()
        .map(CalendarYearBounds::weeks)
        .max()
        .unwrap_or(53);

    if body.width() < min_w || body.height() < min_h {
        return Err(scope.failure(crate::layout::fit::FitKind::SpecializedGeometry,
            "calendar_heatmap: insufficient space for the calendar and its labels; increase chart size or hide day values"
        ).into());
    }
    let mut grid = labels.grid(body);
    let cell_size = grid.pitch;
    let grid_x0 = grid.x;
    let mut values = labels.values.iter();
    let marks = theme.marks.get_cells();
    let role_alpha = marks.get_fill_alpha();
    let missing_fill = prepared.missing_cell_fill(theme.theme);
    let ink = theme.typography.axes.tick_label.get_color();
    let unobserved = ink.with_alpha(ink.get_alpha() * 0.055);
    // A narrow paper channel separates consecutive days when the cell theme
    // requests no outline. Month boundaries stay on the true grid edges.
    let inset = if marks.get_cell_outline().is_some() {
        0.
    } else {
        0.35
    };
    let mut drawn_cells = Vec::new();
    reserve_source(&mut drawn_cells, prepared.cells.len())?;
    let mut drawn_borders = Vec::new();
    let mut chrome_labels = Vec::new();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();

    let mut cell_cursor = 0_usize;
    for (yi, yb) in year_bounds.iter().enumerate() {
        crate::operation::check()?;
        labels.place(&grid, yi, yb, &mut chrome_labels)?;
        let grid_top = grid.top;
        grid.top -= grid.step;

        let days_in_year = usize::try_from(
            yb.last_date().days_since_epoch() - yb.first_date().days_since_epoch() + 1,
        )
        .map_err(|_| Error::Render("calendar year day count invalid".into()))?;
        let year_cells = &prepared.cells[cell_cursor..cell_cursor + days_in_year];
        cell_cursor += days_in_year;

        let primary_visible = chart.primary_present_spec() && chart.primary_visible_spec();
        if primary_visible {
            for cell in year_cells {
                crate::operation::check()?;
                let x0 = grid_x0 + f64::from(cell.week) * cell_size;
                let x1 = x0 + cell_size;
                let y_top = grid_top - f64::from(cell.weekday) * cell_size;
                let y_bot = y_top - cell_size;
                let corners = [
                    Point2D::new(x0 + inset, y_bot + inset),
                    Point2D::new(x0 + inset, y_top - inset),
                    Point2D::new(x1 - inset, y_top - inset),
                    Point2D::new(x1 - inset, y_bot + inset),
                ];

                let fill_color = match cell.state {
                    CalendarCellState::Observed => {
                        cell.observed_color(role_alpha).unwrap_or(missing_fill)
                    }
                    CalendarCellState::Missing => missing_fill,
                    CalendarCellState::Unobserved => unobserved,
                };
                let fill_style = marks.get_cell_outline().map_or_else(
                    || FillStyle::new(fill_color, Color::TRANSPARENT, 0.),
                    |outline| outline.backend_style(fill_color),
                );
                geometry.polygon(&corners, &fill_style, Some(body))?;

                let member_key = MemberKey::cell(i64::from(cell.year), RawKey::Date(cell.date))?;
                let data_position = cell
                    .value
                    .map(|value| -> Result<_> {
                        Ok(DataPosition {
                            x: DataCoordinate::date(cell.date),
                            y: DataCoordinate::numeric(NumericCoordinate(
                                value,
                                prepared.result.unit().cloned(),
                            ))?,
                        })
                    })
                    .transpose()?;

                let value_text = if cell.value_label.is_some() {
                    let plan = values.next().expect("measured day label").clone();
                    let placed = PlacedText::middle(
                        plan,
                        Point2D::new(0.5 * (x0 + x1), 0.5 * (y_bot + y_top)),
                        TextAnchor::Middle,
                        0.,
                    )?;
                    geometry.text(placed.placement, &placed.plan, Some(body))?;
                    Some(placed)
                } else {
                    None
                };

                push_source(
                    &mut drawn_cells,
                    DrawnCalendarCell {
                        corners,
                        fill: fill_style,
                        member_key,
                        row_slot: cell.row_slot,
                        row_id: cell.row_id,
                        member_rows: cell.member_rows.clone(),
                        source_members: cell.source_members.clone(),
                        data_position,
                        value_text,
                    },
                )?;
            }

            if prepared.month_borders_enabled {
                for border in prepared
                    .result
                    .month_borders()
                    .iter()
                    .filter(|b| b.year() == yb.year())
                {
                    let mut pts = Vec::new();
                    reserve_source(&mut pts, border.points().len())?;
                    for &(col, row) in border.points() {
                        push_source(
                            &mut pts,
                            Point2D::new(
                                grid_x0 + f64::from(col) * cell_size,
                                grid_top - f64::from(row) * cell_size,
                            ),
                        )?;
                    }
                    push_source(&mut drawn_borders, pts)?;
                }
            }
        }
    }

    let month_border_style = LineStyle {
        color: ink,
        width: 1.25,
        pattern: crate::style::LinePattern::Solid,
    };
    for poly in &drawn_borders {
        geometry.line(poly, &month_border_style, Some(body))?;
    }

    for label in &chrome_labels {
        geometry.text(label.placement, &label.plan, Some(body))?;
    }
    let payload = CalendarHeatmapPayload {
        clip: body,
        cells: drawn_cells,
        month_borders: drawn_borders,
        month_border_style,
        chrome_labels,
        colorbar: colorbar_plan,
    };

    let projection = Projection::new(
        (0.0, f64::from(max_weeks)),
        (0.0, f64::from(num_years) * 7.0),
        (body.x0, body.x1, body.y0, body.y1),
    );
    let empty_axis = || crate::layout::Axis {
        label: None,
        ticks: Vec::new(),
        minor_ticks: Vec::new(),
        minor_numeric: None,
        tick_labels_visible: false,
        category_labels: crate::coordinates::CategoryLabelSelection::all(),
        explicit_ticks: false,
        assigned_tick_width: None,
        assigned_cells: None,
        source: crate::layout::TickSource::SUPPLIED,
        numeric: None,
        temporal_context: None,
    };
    let layout = Layout {
        projection,
        x_axis: empty_axis(),
        y_axis: empty_axis(),
    };
    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(reg))?,
    )
    // Year, weekday and month tracks and the local guide are frozen in the mark plan.
    .with_self_managed_decorations();
    result.x_domain = crate::spec::AxisDomain::Categorical;
    result.y_domain = crate::spec::AxisDomain::Categorical;
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::CalendarHeatmap(payload),
            geometry,
        },
    )?);
    Ok(result)
}

crate::orchestrator::science::stat_result_api!(
    CalendarHeatmap,
    CalendarResult,
    |source, data, _layer| { prepare_result(source, data) }
);
