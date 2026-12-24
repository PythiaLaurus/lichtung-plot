use super::*;

fn utc(value: &str) -> i128 {
    i128::from(
        value
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
            .timestamp(),
    ) * NS_PER_SEC
}

fn positions(zone: &str, start: &str, end: &str, ticks: &TimeTicks) -> Result<Vec<i128>> {
    let axis = PreparedTemporalAxis::new(
        TemporalKind::Instant,
        None,
        Some((utc(start), utc(end))),
        Some(TimeZone::iana(zone)?),
        None,
    )?;
    Ok(axis.fixed_positions(Some(ticks))?.unwrap())
}

#[test]
fn a_half_hour_fold_preserves_both_sides_in_instant_order() -> Result<()> {
    let ticks = positions(
        "Australia/Lord_Howe",
        "2024-04-06T14:45:00Z",
        "2024-04-06T15:15:00Z",
        &TimeTicks::calendar(CalendarUnit::Minute).step(15)?,
    )?;
    // Local time goes from 01:45 back to 01:30, then repeats 01:45.
    assert_eq!(
        ticks,
        [
            "2024-04-06T14:45:00Z",
            "2024-04-06T15:00:00Z",
            "2024-04-06T15:15:00Z"
        ]
        .map(utc)
    );
    Ok(())
}

#[test]
fn a_skipped_midnight_starts_the_day_at_the_first_real_instant() -> Result<()> {
    assert_eq!(
        positions(
            "Asia/Kathmandu",
            "1985-12-31T18:00:00Z",
            "1985-12-31T21:00:00Z",
            &TimeTicks::calendar(CalendarUnit::Day)
        )?,
        [utc("1985-12-31T18:30:00Z")]
    );
    Ok(())
}

#[test]
fn a_cancelled_calendar_search_cannot_fall_back_to_a_coarser_step() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let options = crate::operation::OperationOptions::default().with_interrupt_check(move |_| {
        if calls.fetch_add(1, Ordering::Relaxed) == 2 {
            return Err(Error::Cancelled);
        }
        Ok(())
    });
    let zone = TimeZone::iana("America/New_York")?;
    let lo = utc("2024-11-03T05:00:00Z");
    let result = crate::operation::run(&options, || {
        automatic_positions(TemporalKind::Instant, lo, lo + NS_PER_HOUR, Some(&zone), 4)
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    Ok(())
}

#[test]
fn last_quarter_does_not_require_a_representable_following_year() -> Result<()> {
    let day = |month, day| {
        Date::new(i32::MAX, month, day).map(|date| i128::from(date.days_since_epoch()))
    };
    let start = day(10, 1)?;
    assert_eq!(
        calendar_positions(
            TemporalKind::Date,
            start,
            day(12, 31)?,
            CalendarUnit::Quarter,
            1,
            None
        )?,
        [start]
    );
    Ok(())
}

#[test]
fn clipping_out_the_earlier_fold_does_not_select_the_later_one() -> Result<()> {
    let ticks = TimeTicks::calendar(CalendarUnit::Hour).ambiguous(CalendarAmbiguous::Earlier)?;
    assert!(positions(
        "America/New_York",
        "2024-11-03T06:00:00Z",
        "2024-11-03T06:45:00Z",
        &ticks
    )?
    .is_empty());
    Ok(())
}

#[test]
fn moving_gap_ticks_onto_an_existing_boundary_emits_it_once() -> Result<()> {
    let start = "2024-10-05T15:30:00Z";
    let ticks = TimeTicks::calendar(CalendarUnit::Minute)
        .step(15)?
        .nonexistent(CalendarNonexistent::NextValid)?;
    assert_eq!(
        positions("Australia/Lord_Howe", start, "2024-10-05T15:45:00Z", &ticks)?,
        [utc(start), utc(start) + 15 * NS_PER_MIN]
    );
    Ok(())
}

#[test]
fn a_fortnight_anchor_retains_its_phase_before_the_anchor_date() -> Result<()> {
    let ticks = TimeTicks::calendar(CalendarUnit::Week)
        .step(2)?
        .week_anchor(Date::new(2024, 3, 17)?)?;
    let dates = positions(
        "America/New_York",
        "2024-03-01T00:00:00Z",
        "2024-03-17T05:00:00Z",
        &ticks,
    )?;
    assert_eq!(
        dates,
        [utc("2024-03-03T05:00:00Z"), utc("2024-03-17T04:00:00Z")]
    );
    Ok(())
}
