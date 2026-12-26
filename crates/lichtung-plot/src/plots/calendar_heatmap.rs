//! Standalone Gregorian calendar heatmap family (`PlotKind::CalendarHeatmap`).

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
    with_clip, with_paint, Backend, FillStyle, LineStyle, Point2D, TextAnchor, TextStyle,
};
use crate::spec::{CalendarAggregate, PlotMeasureContext, PlotRenderResult, WeekStart};
use crate::theme::{ColorbarPaint, ContinuousColorScale, ContinuousColors, ResolvedTheme};
use crate::units::Unit;
use crate::{Color, Error, Result, Text};

/// Maximum spanned Gregorian years in a single calendar heatmap (protects against OOM).
const MAX_CALENDAR_YEARS: i32 = 100;
/// Subtle neutral fill for unobserved calendar days (distinct from missing-observation fill and true zero).
const UNOBSERVED_CELL_FILL: Color = Color::rgb(242, 244, 247);
/// Subtle outline for calendar day cells.
const CELL_OUTLINE_COLOR: Color = Color::rgb(226, 230, 236);
/// Stroke color for stepped Gregorian month borders.
const MONTH_BORDER_COLOR: Color = Color::rgb(68, 76, 86);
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
        let weekdays = std::array::from_fn(|i| DEFAULT_WEEKDAY_LABELS_MONDAY[(i + shift) % 7].to_owned());
        return Ok((months, weekdays));
    };
    let normalized = crate::coordinates::time::concise::validate_bcp47_locale(raw_locale)?;
    let parsed = normalized
        .parse::<Locale>()
        .map_err(|_| Error::Data(format!("invalid calendar locale {raw_locale:?}").into()))?;
    let prefs = DateTimeFormatterPreferences::from_locale_strict(&parsed)
        .map_err(|_| Error::Data(format!("unsupported calendar locale {raw_locale:?}").into()))?;

    let month_fmt =
        FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, fieldsets::M::short())
            .map_err(|_| {
                Error::Data(
                    format!("Gregorian month names unavailable for locale {raw_locale:?}").into(),
                )
            })?;
    let weekday_fmt =
        FixedCalendarDateTimeFormatter::<Gregorian, _>::try_new(prefs, fieldsets::E::short())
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
    colorbar_values:
        Option<Arc<crate::decorations::legend::descriptor::ContinuousTicks>>,
    pending_colorbar:
        Option<Arc<crate::decorations::legend::descriptor::PendingContinuous>>,
    color_format: Option<Arc<crate::numeric::format::NumericFormat>>,
    pub(crate) color_label: Text,
}

impl PreparedCalendarHeatmap {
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
            .then(|| -> Result<_> {
                Ok(crate::decorations::legend::descriptor::MissingKey {
                    fill: self.missing_cell_fill(theme),
                    outline: theme.marks.get_cells().get_cell_outline().cloned(),
                    label: crate::data::source::copy_source_string("Missing")?,
                })
            })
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

fn format_cell_value(v: f64) -> String {
    if (v - v.round()).abs() <= 1e-9 && v.abs() < 1e9 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked finite integer-valued f64 within (-1e9, 1e9)"
        )]
        let rounded = v.round() as i64;
        format!("{rounded}")
    } else {
        format!("{v:.2}")
    }
}

struct ObsRow {
    days: i64,
    date: Date,
    value: Option<f64>,
    slot: usize,
    row_id: Option<usize>,
    source_row: usize,
    alpha: ObservationAlpha,
}

struct DayAggregate {
    days: i64,
    value: Option<f64>,
    state: CalendarCellState,
    row_slot: Option<usize>,
    row_id: Option<usize>,
    member_rows: Option<Arc<SourceRows>>,
    source_members: Option<Arc<SourceMembers>>,
    alpha: Option<ObservationAlpha>,
}

fn compute_month_borders_for_year(
    year: i32,
    zero_days: i64,
) -> Result<Vec<CalendarMonthBorder>> {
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

pub(crate) fn prepare(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    selection: ContinuousColorScale,
    numeric: crate::numeric::source::NumericBinding<'_>,
    materialization: crate::orchestrator::registration::ContinuousMaterialization,
) -> Result<PreparedCalendarHeatmap> {
    prepare_internal(chart, data, selection, Some(numeric), materialization)
}

fn prepare_result(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<CalendarResult> {
    let selection = match chart.continuous_color_scale_spec() {
        Some(scale) => scale.clone(),
        None => ContinuousColorScale::sequential(None, None)?,
    };
    let prepared = prepare_internal(
        chart,
        data,
        selection,
        None,
        crate::orchestrator::registration::ContinuousMaterialization::Suppressed,
    )?;
    Ok(prepared.result)
}

#[expect(
    clippy::too_many_lines,
    reason = "single audited Gregorian calendar preparation validating timezone, aggregation, units, year bounds, month borders, and shared color scale"
)]
fn prepare_internal(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    selection: ContinuousColorScale,
    numeric: Option<crate::numeric::source::NumericBinding<'_>>,
    materialization: crate::orchestrator::registration::ContinuousMaterialization,
) -> Result<PreparedCalendarHeatmap> {
    let PlotInput::CalendarHeatmap {
        dates: input_dates,
        values: input_values,
    } = chart.input_ref()
    else {
        return Err(Error::Render(
            "CalendarHeatmap preparation requires CalendarHeatmap input".into(),
        ));
    };

    data.validate_row_source()?;
    validate_calendar_heatmap_input(input_dates, input_values)?;

    let week_start = chart.calendar_week_start_spec();
    let aggregate = chart.calendar_aggregate_spec();
    let month_borders_enabled = chart.calendar_month_borders_spec();
    let show_values = chart.calendar_show_values_spec();
    let (month_labels, weekday_labels) =
        localized_calendar_labels(chart.calendar_locale_spec(), week_start)?;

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

    let output_unit = match aggregate {
        Some(CalendarAggregate::Count) => None,
        _ => input_values.get_unit().cloned(),
    };

    let count = data.height();
    let source_rows = chart.source_row_map();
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
    let fill_alpha_spec =
        chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;

    let mut obs: Vec<ObsRow> = Vec::new();
    reserve_source(&mut obs, count)?;
    for row in 0..count {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let row_id = source_rows.and_then(|sr| sr.get(slot));
        let source_row = data.source_row(row);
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
        let alpha = ObservationAlpha::resolve(data, &fill_alpha_spec, row)?;
        push_source(
            &mut obs,
            ObsRow {
                days: obs_date.days_since_epoch(),
                date: obs_date,
                value: val,
                slot,
                row_id,
                source_row,
                alpha,
            },
        )?;
    }

    // Sort by (days, slot) using cancellable sort to group identical calendar dates deterministically.
    sort_source_by(&mut obs, |a, b| {
        a.days.cmp(&b.days).then_with(|| a.slot.cmp(&b.slot))
    })?;

    let mut day_entries: Vec<DayAggregate> = Vec::new();
    reserve_source(&mut day_entries, obs.len())?;

    let mut run_start = 0;
    while run_start < obs.len() {
        crate::operation::check()?;
        let run_days = obs[run_start].days;
        let run_date = obs[run_start].date;
        let mut run_end = run_start + 1;
        while run_end < obs.len() && obs[run_end].days == run_days {
            crate::operation::check()?;
            run_end += 1;
        }
        let group = &obs[run_start..run_end];
        if group.len() > 1 && aggregate.is_none() {
            return Err(Error::Data(
                format!(
                    "calendar_heatmap contains duplicate observations on date {run_date} (source rows {} and {}); specify aggregate (sum, mean, min, max, or count) to reduce duplicate dates",
                    group[0].source_row, group[1].source_row
                )
                .into(),
            ));
        }

        let (reduced_value, state) = match aggregate {
            None => match group[0].value {
                Some(v) => (Some(v), CalendarCellState::Observed),
                None => (None, CalendarCellState::Missing),
            },
            Some(CalendarAggregate::Count) => {
                let valid_count = group.iter().filter(|r| r.value.is_some()).count();
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "daily observation count fits within exact f64 integer range for bounded inputs"
                )]
                let c = valid_count as f64;
                (Some(c), CalendarCellState::Observed)
            }
            Some(agg) => {
                let mut valid_n = 0_usize;
                let mut sum = 0.0_f64;
                let mut min_v = f64::INFINITY;
                let mut max_v = f64::NEG_INFINITY;
                for r in group {
                    if let Some(v) = r.value {
                        valid_n += 1;
                        sum += v;
                        min_v = min_v.min(v);
                        max_v = max_v.max(v);
                    }
                }
                if valid_n == 0 {
                    (None, CalendarCellState::Missing)
                } else {
                    let out = match agg {
                        CalendarAggregate::Sum => sum,
                        #[expect(
                            clippy::cast_precision_loss,
                            reason = "daily observation count fits within exact f64 integer range"
                        )]
                        CalendarAggregate::Mean => sum / (valid_n as f64),
                        CalendarAggregate::Min => min_v,
                        CalendarAggregate::Max => max_v,
                        CalendarAggregate::Count => unreachable!("handled above"),
                    };
                    if !out.is_finite() {
                        return Err(Error::Data(
                            format!(
                                "calendar_heatmap {} aggregation overflowed finite numeric range on date {run_date}",
                                agg.as_str()
                            )
                            .into(),
                        ));
                    }
                    (Some(out), CalendarCellState::Observed)
                }
            }
        };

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
                days: run_days,
                value: reduced_value,
                state,
                row_slot,
                row_id,
                member_rows,
                source_members,
                alpha: Some(group[0].alpha),
            },
        )?;
        run_start = run_end;
    }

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

    // Collect finite values across all years for the shared global color domain.
    let mut finite_vals: Vec<f64> = Vec::new();
    reserve_source(&mut finite_vals, day_entries.len())?;
    for entry in &day_entries {
        if let Some(v) = entry.value {
            selection
                .get_normalization()
                .validate_input(v)
                .map_err(|err| err.with_prefix("calendar_heatmap"))?;
            push_source(&mut finite_vals, v)?;
        }
    }
    let shared_domain = data
        .scales()
        .numeric_domain(
            crate::elements::LayerSlot::Primary,
            crate::scales::ScaleChannel::FillColor,
            None,
        )
        .or_else(|| chart.shared_channel_domain(crate::scales::ScaleChannel::FillColor));
    let (dom_lo, dom_hi) = if let Some((lo, hi)) = shared_domain {
        (lo, hi)
    } else if let Some(domain) = selection.get_domain() {
        domain.as_pair()
    } else if !finite_vals.is_empty() {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for &v in &finite_vals {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if (hi - lo).abs() == 0.0 {
            (lo - 0.5, hi + 0.5)
        } else {
            (lo, hi)
        }
    } else {
        (0.0, 1.0)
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
    reserve_source(&mut res_states, est_days)?;
    reserve_source(&mut res_members, est_days)?;
    reserve_source(&mut cells, est_days)?;
    let years_usize = usize::try_from(span_years)
        .map_err(|_| Error::Data("calendar_heatmap year count overflowed".into()))?;
    reserve_source(&mut spanned_years, years_usize)?;
    reserve_source(&mut year_bounds, years_usize)?;

    let offset = week_start.offset_from_monday();
    let mut has_missing = false;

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

            let (val, state, fill, row_slot, row_id, member_rows, source_members, fill_alpha) =
                match found {
                    Some(entry) => {
                        match entry.state {
                            CalendarCellState::Observed => observed_days += 1,
                            CalendarCellState::Missing => {
                                missing_days += 1;
                                has_missing = true;
                            }
                            CalendarCellState::Unobserved => {}
                        }
                        let fill = entry
                            .value
                            .map(|v| resolved_scale.color_rgba(Some(v)))
                            .transpose()?;
                        (
                            entry.value,
                            entry.state,
                            fill,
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
                        None,
                    ),
                };

            let value_label = if show_values {
                val.map(format_cell_value)
            } else {
                None
            };

            push_source(&mut res_dates, cell_date)?;
            push_source(&mut res_year, year)?;
            push_source(&mut res_week, week)?;
            push_source(&mut res_weekday, weekday)?;
            push_source(&mut res_values, val)?;
            push_source(&mut res_states, state)?;
            push_source(&mut res_members, source_members.as_deref().cloned())?;
            push_source(
                &mut cells,
                PreparedCalendarCell {
                    date: cell_date,
                    year,
                    week,
                    weekday,
                    value: val,
                    state,
                    fill,
                    row_slot,
                    row_id,
                    member_rows,
                    source_members,
                    fill_alpha,
                    value_label,
                },
            )?;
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
    if let Some(numeric) = numeric {
        numeric.check_data(data)?;
    }
    let origin = if selection.get_domain().is_some() {
        crate::formatting::NumericRangeOrigin::Explicit
    } else {
        crate::formatting::NumericRangeOrigin::Automatic
    };
    let pending_colorbar = if defer_colorbar {
        numeric
            .map(|numeric| {
                crate::decorations::legend::descriptor::PendingContinuous::local(numeric, origin)
                    .map(Arc::new)
            })
            .transpose()?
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
                        .zip(numeric)
                        .map(|(format, numeric)| (format, numeric, origin)),
                )?,
            )
        }
    } else {
        None
    };
    let color_label =
        if aggregate == Some(CalendarAggregate::Count) && chart.color_label_spec().as_str().is_empty() {
            Text::from("Count")
        } else {
            chart.prepare_color_label(None)?
        };

    let result = CalendarResult {
        dates: Arc::from(res_dates),
        year: Arc::from(res_year),
        week: Arc::from(res_week),
        weekday: Arc::from(res_weekday),
        values: Arc::from(res_values),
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

#[derive(Debug, Clone)]
struct CalendarText {
    position: Point2D,
    text: String,
    style: TextStyle,
}

/// Measured calendar heatmap mark payload committed to the winning layout.
#[derive(Debug)]
pub(crate) struct CalendarHeatmapPayload {
    clip: PixelRect,
    cells: Vec<DrawnCalendarCell>,
    month_borders: Vec<Vec<Point2D>>,
    month_border_style: LineStyle,
    chrome_labels: Vec<CalendarText>,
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
    data_position: DataPosition,
    value_text: Option<CalendarText>,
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
                    backend.draw_text(label.position, &label.text, &label.style)?;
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
                        with_mark_tag(backend, &tag, |b| b.draw_polygon(&cell.corners, &cell.fill))?;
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
                            with_mark_tag(backend, &label_tag, |b| {
                                b.draw_text(text.position, &text.text, &text.style)
                            })?;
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

/// Intrinsic body minimum for multi-year Gregorian calendar heatmaps.
#[expect(
    clippy::cast_precision_loss,
    reason = "calendar year count is bounded by MAX_CALENDAR_YEARS"
)]
pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    _theme: &crate::text::TextRequestContext<'_, '_>,
) -> (f64, f64) {
    let Some(reg) = registered else {
        return (320.0, 120.0);
    };
    let crate::orchestrator::registration::FamilyRef::CalendarHeatmap(prepared) =
        reg.family.as_ref()
    else {
        return (320.0, 120.0);
    };
    let years = prepared.result.years().len().max(1);
    let max_weeks = prepared
        .result
        .year_bounds()
        .iter()
        .map(CalendarYearBounds::weeks)
        .max()
        .unwrap_or(53);
    // Minimum legible square cell >= 4px + left year/weekday gutter + per-year month header.
    let min_w = 72.0 + f64::from(max_weeks) * 4.5;
    let min_h = (years as f64) * (20.0 + 7.0 * 4.5) + ((years.saturating_sub(1)) as f64) * 10.0;
    (min_w, min_h)
}

#[expect(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "computes multi-year Gregorian layout, localized labels, cells, stepped month borders, and right colorbar guide"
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
        return Err(
            Error::Render("CalendarHeatmap measurement requires root-prepared marks".into()).into(),
        );
    };

    let scope = context.fit_scope();
    let panel = context.assignment.local.body;
    let (body, colorbar_plan) = if reg.policy.discrete_guide_use
        == crate::decorations::legend::discrete::scoped::GuideUse::Local
        && crate::orchestrator::registration::guide_descriptor(Some(reg))?.is_some()
    {
        let (min_w, _) = intrinsic_body_minimum(Some(reg), theme);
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
    let num_years = year_bounds.len().max(1);
    let max_weeks = year_bounds
        .iter()
        .map(CalendarYearBounds::weeks)
        .max()
        .unwrap_or(53);

    // Measure text budgets for left gutter (year + weekday labels) and top month headers.
    let tick_theme = &theme.typography.axes.tick_label;
    let label_font = (tick_theme.get_font_size() * 0.85).clamp(7.0, 11.0);
    let year_font = (tick_theme.get_font_size() * 0.95).clamp(8.0, 13.0);
    let tick_color = tick_theme.get_color();
    let family = tick_theme.get_stack().clone();
    let tick_weight = tick_theme.get_weight();

    let end_label_style = TextStyle {
        font_family: family.clone(),
        font_size: label_font,
        weight: tick_weight,
        color: tick_color,
        anchor: TextAnchor::End,
        rotation: 0.0,
    };
    let start_label_style = TextStyle {
        font_family: family.clone(),
        font_size: label_font,
        weight: tick_weight,
        color: tick_color,
        anchor: TextAnchor::Start,
        rotation: 0.0,
    };
    let year_style = TextStyle {
        font_family: family.clone(),
        font_size: year_font,
        weight: crate::spec::TextWeight::Bold,
        color: tick_color,
        anchor: TextAnchor::End,
        rotation: 0.0,
    };

    let left_gutter = (year_font * 3.4 + label_font * 3.0).clamp(58.0, 110.0);
    let month_header_h = (label_font * 1.45).clamp(12.0, 20.0);
    let year_gap = if num_years > 1 { 12.0 } else { 0.0 };

    let avail_w = (body.width() - left_gutter - 6.0).max(1.0);
    let total_headers = (num_years as f64) * month_header_h + ((num_years - 1) as f64) * year_gap;
    let avail_h = (body.height() - total_headers - 4.0).max(1.0);

    let cell_w = avail_w / f64::from(max_weeks);
    let cell_h = avail_h / ((num_years as f64) * 7.0);
    let cell_size = cell_w.min(cell_h).max(2.0);
    let grid_w = cell_size * f64::from(max_weeks);
    let block_h = month_header_h + cell_size * 7.0;
    let total_stack_h = (num_years as f64) * block_h + ((num_years - 1) as f64) * year_gap;

    let grid_x0 = body.x0 + left_gutter + ((avail_w - grid_w) * 0.5).max(0.0);
    // Top-down layout inside canvas coordinates (y0 is bottom, y1 is top in math coordinates?
    // Wait: check PixelRect convention in lichtung-plot!).
    let stack_top = body.y1 - ((body.height() - total_stack_h) * 0.5).max(0.0);

    let role_alpha = theme.marks.get_cells().get_fill_alpha();
    let missing_fill = prepared.missing_cell_fill(theme.theme);
    let contrast = theme.text_contrast()?;
    let value_font = (cell_size * 0.48).clamp(5.5, 10.0);

    let mut drawn_cells = Vec::new();
    reserve_source(&mut drawn_cells, prepared.cells.len())?;
    let mut drawn_borders = Vec::new();
    let mut chrome_labels = Vec::new();
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();

    let mut cell_cursor = 0_usize;
    for (yi, yb) in year_bounds.iter().enumerate() {
        crate::operation::check()?;
        let year_top = stack_top - (yi as f64) * (block_h + year_gap);
        let grid_top = year_top - month_header_h;
        let grid_bottom = grid_top - cell_size * 7.0;

        // Year label centered vertically to the left of the weekday column.
        let year_label_x = grid_x0 - (label_font * 3.0 + 8.0);
        let year_label_y = 0.5 * (grid_top + grid_bottom);
        push_source(
            &mut chrome_labels,
            CalendarText {
                position: Point2D::new(year_label_x, year_label_y),
                text: yb.year().to_string(),
                style: year_style.clone(),
            },
        )?;

        // Weekday labels on the left of each year grid (show all 7 if cell_size >= label_font * 0.95, else alternating).
        let show_all_weekdays = cell_size >= label_font * 0.95;
        for (wd, wd_label) in prepared.weekday_labels.iter().enumerate() {
            if !show_all_weekdays && wd % 2 == 1 {
                continue;
            }
            let cy = grid_top - (wd as f64 + 0.5) * cell_size;
            push_source(
                &mut chrome_labels,
                CalendarText {
                    position: Point2D::new(grid_x0 - 4.0, cy),
                    text: wd_label.clone(),
                    style: end_label_style.clone(),
                },
            )?;
        }

        // Localized month labels placed above each month's starting week column (avoiding horizontal overlap).
        let jan1 = yb.first_date();
        let lead = (weekday_monday_zero(jan1) - prepared.result.week_start().offset_from_monday())
            .rem_euclid(7);
        let zero_days = jan1.days_since_epoch() - lead;
        let mut last_month_x = f64::NEG_INFINITY;
        let min_month_gap = label_font * 2.2;
        for m in 1_u8..=12 {
            let m_first = Date::new(yb.year(), m, 1)?;
            let col = ((m_first.days_since_epoch() - zero_days) / 7) as f64;
            let mx = grid_x0 + col * cell_size;
            if mx - last_month_x >= min_month_gap {
                push_source(
                    &mut chrome_labels,
                    CalendarText {
                        position: Point2D::new(mx, grid_top + month_header_h * 0.35),
                        text: prepared.month_labels[usize::from(m - 1)].clone(),
                        style: start_label_style.clone(),
                    },
                )?;
                last_month_x = mx;
            }
        }

        let days_in_year =
            usize::try_from(yb.last_date().days_since_epoch() - yb.first_date().days_since_epoch() + 1)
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
                    Point2D::new(x0, y_bot),
                    Point2D::new(x0, y_top),
                    Point2D::new(x1, y_top),
                    Point2D::new(x1, y_bot),
                ];

                let fill_color = match cell.state {
                    CalendarCellState::Observed => {
                        let base = cell.fill.unwrap_or(missing_fill);
                        let alpha = cell
                            .fill_alpha
                            .and_then(|a| a.value)
                            .map_or(role_alpha, |v| v.alpha);
                        base.with_alpha((alpha * base.get_alpha()).clamp(0.0, 1.0))
                    }
                    CalendarCellState::Missing => missing_fill,
                    CalendarCellState::Unobserved => UNOBSERVED_CELL_FILL,
                };
                let fill_style = FillStyle::new(fill_color, CELL_OUTLINE_COLOR, 0.75);
                geometry.polygon(&corners, &fill_style, Some(body))?;

                let member_key = MemberKey::cell(i64::from(cell.year), RawKey::Date(cell.date))?;
                let y_coord = DataCoordinate::numeric(NumericCoordinate(
                    cell.value.unwrap_or(0.0),
                    prepared.result.unit().cloned(),
                ))?;
                let data_position = DataPosition {
                    x: DataCoordinate::date(cell.date),
                    y: y_coord,
                };

                let value_text = cell.value_label.as_ref().map(|txt| {
                    let appearance = contrast.select(fill_color);
                    CalendarText {
                        position: Point2D::new(0.5 * (x0 + x1), 0.5 * (y_bot + y_top)),
                        text: txt.clone(),
                        style: TextStyle {
                            font_family: family.clone(),
                            font_size: value_font,
                            weight: crate::spec::TextWeight::Normal,
                            color: appearance.get_color(),
                            anchor: TextAnchor::Middle,
                            rotation: 0.0,
                        },
                    }
                });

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
        color: MONTH_BORDER_COLOR,
        width: 1.25,
        pattern: crate::style::LinePattern::Solid,
    };
    for poly in &drawn_borders {
        geometry.line(poly, &month_border_style, Some(body))?;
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
        (0.0, (num_years as f64) * 7.0),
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
    );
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
