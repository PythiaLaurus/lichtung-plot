//! Measure the actual calendar strings before choosing a square grid.
use super::{CalendarYearBounds, PreparedCalendarHeatmap};
use crate::{
    data::{
        source::{collect_source, push_source},
        Date,
    },
    layout::{PhysicalTextAlignment as Align, ResolvedTextPlan},
    render::backend::{PlacedText, Point2D, TextAnchor},
    spec::TextWeight,
    text::TextRequestContext,
    theme::TextTheme,
    Result,
};

const EDGE: f64 = 1.;
const GAP: f64 = 4.;
const YEAR_GAP: f64 = 10.;
const MIN_CELL: f64 = 4.5;

pub(crate) fn styles(tick: &TextTheme) -> Result<[TextTheme; 3]> {
    let size = tick.get_font_size();
    Ok([
        tick.clone().font_size(0.85 * size)?,
        tick.clone().weight(TextWeight::Bold)?,
        tick.clone()
            .weight(TextWeight::Normal)?
            .font_size(0.60 * size)?,
    ])
}

pub(super) struct Labels {
    years: Vec<ResolvedTextPlan>,
    weekdays: Vec<ResolvedTextPlan>,
    months: Vec<ResolvedTextPlan>,
    pub(super) values: Vec<ResolvedTextPlan>,
    gutter: f64,
    header: f64,
    weekday_height: f64,
    min_pitch: f64,
    week_start: i64,
    weeks: f64,
    rows: f64,
}

pub(super) struct Grid {
    pub(super) x: f64,
    pub(super) top: f64,
    pub(super) pitch: f64,
    pub(super) step: f64,
}

fn width(plan: &ResolvedTextPlan) -> f64 {
    plan.occupied_size().0.max(plan.fit_width())
}

impl Labels {
    pub(super) fn new(
        prepared: &PreparedCalendarHeatmap,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<Self> {
        let [tick, year, value] = styles(&theme.typography.axes.tick_label)?;
        let years = collect_source(prepared.result.years().iter().map(|y| {
            theme.measure_text(&y.to_string(), &year, Align::End, "calendar year", false)
        }))?;
        let months =
            collect_source(prepared.month_labels.iter().map(|label| {
                theme.measure_text(label, &tick, Align::Start, "calendar month", false)
            }))?;
        let weekdays =
            collect_source(prepared.weekday_labels.iter().map(|label| {
                theme.measure_text(label, &tick, Align::End, "calendar weekday", false)
            }))?;
        let contrast = theme.text_contrast()?;
        let alpha = theme.marks.get_cells().get_fill_alpha();
        let mut values = Vec::new();
        let mut min_pitch = MIN_CELL;
        for cell in &prepared.cells {
            crate::operation::check()?;
            if let Some(text) = &cell.value_label {
                let fill = cell.observed_color(alpha).expect("label on a measured day");
                let ink = contrast.select(fill).get_color();
                let plan = theme.measure_text(
                    text,
                    &value.clone().color(ink)?,
                    Align::Center,
                    "calendar day value",
                    false,
                )?;
                min_pitch = min_pitch.max(width(&plan).max(plan.occupied_size().1) + 2. * EDGE);
                push_source(&mut values, plan)?;
            }
        }
        // The year shares the heading row with January; the weekday column
        // uses the same gutter. Leave half a line outside the extreme rows.
        let gutter = years.iter().chain(&weekdays).map(width).fold(0., f64::max) + GAP;
        let header = months
            .iter()
            .chain(&years)
            .map(|p| p.occupied_size().1)
            .fold(0., f64::max);
        let weekday_height = weekdays
            .iter()
            .map(|p| p.occupied_size().1)
            .fold(0., f64::max);
        let weeks = f64::from(
            prepared
                .result
                .year_bounds()
                .iter()
                .map(CalendarYearBounds::weeks)
                .max()
                .unwrap_or(53),
        );
        let rows = f64::from(
            u32::try_from(years.len())
                .expect("bounded calendar year count")
                .max(1),
        );
        min_pitch = min_pitch
            .max((weekday_height + 1.) / 6.)
            .max((width(&months[0]) + GAP) / weeks);
        let week_start = prepared.result.week_start().offset_from_monday();
        Ok(Self {
            years,
            weekdays,
            months,
            values,
            gutter,
            header,
            weekday_height,
            min_pitch,
            week_start,
            weeks,
            rows,
        })
    }

    fn overhead(&self) -> f64 {
        self.rows * (self.header + GAP + self.weekday_height)
            + (self.rows - 1.) * YEAR_GAP
            + 2. * EDGE
    }

    pub(super) fn minimum(&self) -> (f64, f64) {
        (
            self.gutter + self.min_pitch * self.weeks + 2. * EDGE,
            self.overhead() + self.rows * 7. * self.min_pitch,
        )
    }

    pub(super) fn grid(&self, body: crate::layout::PixelRect) -> Grid {
        let wide = body.width() - self.gutter - 2. * EDGE;
        let tall = body.height() - self.overhead();
        let pitch = (wide / self.weeks).min(tall / (7. * self.rows));
        let x = body.x0 + EDGE + self.gutter + (wide - pitch * self.weeks) / 2.;
        let top = body.y1
            - EDGE
            - (tall - 7. * self.rows * pitch) / 2.
            - self.header
            - GAP
            - self.weekday_height / 2.;
        let step = 7. * pitch + self.header + GAP + self.weekday_height + YEAR_GAP;
        Grid {
            x,
            top,
            pitch,
            step,
        }
    }

    pub(super) fn place(
        &self,
        grid: &Grid,
        index: usize,
        bounds: &CalendarYearBounds,
        out: &mut Vec<PlacedText>,
    ) -> Result<()> {
        let mut add = |plan: &ResolvedTextPlan, x, y, anchor| {
            push_source(
                out,
                PlacedText::middle(plan.clone(), Point2D::new(x, y), anchor, 0.)?,
            )
        };
        let heading = grid.top + GAP + self.header.midpoint(self.weekday_height);
        add(&self.years[index], grid.x - GAP, heading, TextAnchor::End)?;
        let mut last = f64::INFINITY;
        for (i, plan) in (0..7).zip(&self.weekdays) {
            let y = grid.top - (f64::from(i) + 0.5) * grid.pitch;
            if last - y >= self.weekday_height + 1. {
                add(plan, grid.x - GAP, y, TextAnchor::End)?;
                last = y;
            }
        }
        // Use a regular calendar cadence. An unusually wide localized name
        // must not overwrite the next month or the guide at the right.
        let mut starts = [0.; 12];
        let lead =
            (super::weekday_monday_zero(bounds.first_date()) - self.week_start).rem_euclid(7);
        for (month, x) in (1_u8..=12).zip(&mut starts) {
            let d = Date::new(bounds.year(), month, 1)?;
            let col = (d.days_since_epoch() - bounds.first_date().days_since_epoch() + lead) / 7;
            *x = grid.x + f64::from(u8::try_from(col).expect("week within one year")) * grid.pitch;
        }
        let edge = grid.x + f64::from(bounds.weeks()) * grid.pitch;
        for stride in [1, 2, 3, 4, 6, 12] {
            let mut next = grid.x;
            if (0..12).step_by(stride).all(|i| {
                let x = starts[i];
                let right = x + width(&self.months[i]);
                let fits = x >= next && right <= edge;
                next = right + GAP;
                fits
            }) {
                for i in (0..12).step_by(stride) {
                    add(&self.months[i], starts[i], heading, TextAnchor::Start)?;
                }
                break;
            }
        }
        Ok(())
    }
}
