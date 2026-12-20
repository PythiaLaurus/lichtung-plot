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
fn calendar_second_fold_and_crossing_windows() -> Result<()> {
    let ticks = TimeTicks::calendar(CalendarUnit::Minute).step(15)?;
    for (zone, lo, hi, count) in [
        (
            "America/New_York",
            "2024-11-03T06:00:00Z",
            "2024-11-03T06:45:00Z",
            4,
        ),
        (
            "America/New_York",
            "2024-11-03T05:45:00Z",
            "2024-11-03T06:15:00Z",
            3,
        ),
        (
            "America/New_York",
            "2024-11-03T05:00:00Z",
            "2024-11-03T07:00:00Z",
            9,
        ),
        (
            "Australia/Lord_Howe",
            "2024-04-06T15:00:00Z",
            "2024-04-06T15:15:00Z",
            2,
        ),
        (
            "Australia/Lord_Howe",
            "2024-04-06T14:45:00Z",
            "2024-04-06T15:15:00Z",
            3,
        ),
    ] {
        let actual = positions(zone, lo, hi, &ticks)?;
        assert_eq!(
            actual,
            (0..count)
                .map(|i| utc(lo) + i * 15 * NS_PER_MIN)
                .collect::<Vec<_>>(),
            "{zone} {lo}"
        );
    }
    Ok(())
}

#[test]
fn calendar_apia_skipped_day_does_not_consume_capacity() -> Result<()> {
    let lo = "2011-12-29T10:00:00Z";
    let hi = "2011-12-31T09:59:00Z";
    let ticks = positions(
        "Pacific/Apia",
        lo,
        hi,
        &TimeTicks::calendar(CalendarUnit::Minute),
    )?;
    assert_eq!(ticks.len(), 2880);
    assert_eq!(ticks.last(), Some(&utc(hi)));
    assert!(ticks.windows(2).all(|pair| pair[1] - pair[0] == NS_PER_MIN));
    Ok(())
}

#[test]
fn calendar_midnight_gap_uses_real_start_of_day() -> Result<()> {
    for (zone, start, end, first) in [
        (
            "Asia/Kathmandu",
            "1985-12-31T18:00:00Z",
            "1985-12-31T21:00:00Z",
            "1985-12-31T18:30:00Z",
        ),
        (
            "Antarctica/Casey",
            "2016-10-21T15:00:00Z",
            "2016-10-21T17:00:00Z",
            "2016-10-21T16:00:00Z",
        ),
    ] {
        assert_eq!(
            positions(zone, start, end, &TimeTicks::calendar(CalendarUnit::Day))?,
            [utc(first)],
            "{zone}"
        );
    }
    Ok(())
}

#[test]
fn calendar_capacity_counts_only_unique_in_window_instants() -> Result<()> {
    let lo = utc("2011-12-29T10:00:00Z");
    let zone = TimeZone::iana("Pacific/Apia")?;
    let generate = |minutes: i128| {
        calendar_positions(
            TemporalKind::Instant,
            lo,
            lo + minutes * NS_PER_MIN,
            CalendarUnit::Minute,
            1,
            Some(&zone),
        )
    };
    assert_eq!(generate(4095)?.len(), MAX_GENERATED_TIME_TICKS);
    assert!(generate(4096).unwrap_err().to_string().contains("4096"));
    let ny = TimeZone::iana("America/New_York")?;
    let lo = utc("2024-11-03T05:00:00Z");
    let hi = utc("2024-11-03T06:00:00Z");
    let ticks = calendar_positions(
        TemporalKind::Instant,
        lo + 1,
        hi - 1,
        CalendarUnit::Minute,
        15,
        Some(&ny),
    )?;
    assert_eq!(
        ticks,
        [
            lo + 15 * NS_PER_MIN,
            lo + 30 * NS_PER_MIN,
            lo + 45 * NS_PER_MIN
        ]
    );
    Ok(())
}

#[test]
fn calendar_generated_values_retain_both_offsets_and_folds() -> Result<()> {
    let ny = TimeZone::iana("America/New_York")?;
    let lo = utc("2024-11-03T05:00:00Z");
    let hi = utc("2024-11-03T06:00:00Z");
    let axis = PreparedTemporalAxis::new(
        TemporalKind::Instant,
        None,
        Some((lo, hi)),
        Some(ny.clone()),
        None,
    )?;
    let policy = TimeTicks::calendar(CalendarUnit::Hour).format(TimeFormat::concise());
    let ticks = axis.fixed_positions(Some(&policy))?.unwrap();
    assert_eq!(ticks, [lo, hi]);
    let values = axis.maybe_axis_values(&ticks, Some(&policy), true)?;
    for (value, expected, offset, fold) in
        [(&values[0], lo, -14_400, 0), (&values[1], hi, -18_000, 1)]
    {
        let instant = value.as_instant().unwrap();
        assert_eq!(instant.unix_ns(), expected);
        assert_eq!(instant.zone(), Some(&ny));
        assert_eq!(instant.offset_seconds(), Some(offset));
        assert_eq!(instant.fold(), Some(fold));
    }
    Ok(())
}

#[test]
fn calendar_interrupt_propagates_from_fixed_and_automatic_walks() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let lo = utc("2024-11-03T05:00:00Z");
    let hi = utc("2024-11-03T06:00:00Z");
    let zone = TimeZone::iana("America/New_York")?;
    for automatic in [false, true] {
        let calls = AtomicUsize::new(0);
        let options =
            crate::operation::OperationOptions::default().with_interrupt_check(move |_| {
                if calls.fetch_add(1, Ordering::Relaxed) == 2 {
                    return Err(Error::Cancelled);
                }
                Ok(())
            });
        let result = crate::operation::run(&options, || {
            if automatic {
                automatic_positions(TemporalKind::Instant, lo, hi, Some(&zone), 4)
            } else {
                calendar_positions(
                    TemporalKind::Instant,
                    lo,
                    hi,
                    CalendarUnit::Minute,
                    1,
                    Some(&zone),
                )
            }
        });
        assert!(matches!(result, Err(Error::Cancelled)));
    }
    Ok(())
}

#[test]
fn calendar_large_steps_at_date_limits_and_irregular_clock_phase() -> Result<()> {
    for year in [i32::MIN, i32::MAX] {
        let lo = i128::from(Date::new(year, 1, 1)?.days_since_epoch());
        let hi = i128::from(Date::new(year, 12, 31)?.days_since_epoch());
        for unit in [
            CalendarUnit::Year,
            CalendarUnit::Quarter,
            CalendarUnit::Month,
        ] {
            let ticks = calendar_positions(TemporalKind::Date, lo, hi, unit, 1, None)?;
            assert_eq!(ticks.first(), Some(&lo));
            assert!(
                calendar_positions(TemporalKind::Date, lo, hi, unit, u32::MAX, None)?.len() <= 1
            );
        }
    }
    let zone = TimeZone::fixed_offset(30)?;
    assert_eq!(
        calendar_positions(
            TemporalKind::Instant,
            0,
            15 * NS_PER_SEC,
            CalendarUnit::Second,
            7,
            Some(&zone)
        )?,
        [0, 7 * NS_PER_SEC, 14 * NS_PER_SEC]
    );
    Ok(())
}

#[test]
fn calendar_fold_choices_filter_before_clipping_and_reject_only_visible_readings() -> Result<()> {
    use CalendarAmbiguous::{Earlier, Error, Later};
    let zone = "America/New_York";
    let start = "2024-11-03T05:00:00Z";
    let end = "2024-11-03T06:00:00Z";
    let ticks = TimeTicks::calendar(CalendarUnit::Hour);
    for (rule, instant) in [(Earlier, start), (Later, end)] {
        assert_eq!(
            positions(zone, start, end, &ticks.clone().ambiguous(rule)?)?,
            [utc(instant)]
        );
    }
    assert!(positions(
        zone,
        end,
        "2024-11-03T06:45:00Z",
        &ticks.clone().ambiguous(Earlier)?
    )?
    .is_empty());
    let strict = ticks.ambiguous(Error)?;
    assert!(positions(zone, end, "2024-11-03T06:45:00Z", &strict)
        .unwrap_err()
        .to_string()
        .contains("ambiguous"));
    assert!(positions(
        zone,
        "2024-11-03T05:01:00Z",
        "2024-11-03T05:59:00Z",
        &strict
    )?
    .is_empty());
    Ok(())
}

#[test]
fn calendar_gap_choices_handle_transition_at_window_edge_and_coincident_ticks() -> Result<()> {
    use CalendarNonexistent::{Error, NextValid, Skip};
    let zone = "Australia/Lord_Howe";
    let start = "2024-10-05T15:30:00Z"; // 02:00 jumps to 02:30.
    let end = "2024-10-05T16:00:00Z";
    let hourly = TimeTicks::calendar(CalendarUnit::Hour);
    assert_eq!(positions(zone, start, end, &hourly)?, [utc(end)]);
    assert_eq!(
        positions(zone, start, end, &hourly.clone().nonexistent(NextValid)?)?,
        [utc(start), utc(end)]
    );
    let strict = hourly.nonexistent(Error)?;
    assert!(positions(zone, start, end, &strict)
        .unwrap_err()
        .to_string()
        .contains("nonexistent"));
    assert_eq!(
        positions(zone, "2024-10-05T15:30:01Z", end, &strict)?,
        [utc(end)]
    );
    let step = TimeTicks::calendar(CalendarUnit::Minute)
        .step(15)?
        .nonexistent(NextValid)?;
    assert_eq!(
        positions(zone, start, end, &step)?,
        [utc(start), utc(start) + 15 * NS_PER_MIN, utc(end)]
    );
    let day = TimeTicks::calendar(CalendarUnit::Day);
    assert!(positions(
        "Asia/Kathmandu",
        "1985-12-31T18:00:00Z",
        "1985-12-31T21:00:00Z",
        &day.clone().nonexistent(Skip)?
    )?
    .is_empty());
    let lo = "2011-12-29T10:00:00Z";
    let hi = "2011-12-31T09:59:00Z";
    assert_eq!(
        positions("Pacific/Apia", lo, hi, &day)?,
        [utc(lo), utc(lo) + NS_PER_DAY]
    );
    assert!(positions("Pacific/Apia", lo, hi, &day.nonexistent(Error)?).is_err());
    Ok(())
}

#[test]
fn calendar_recipe_preserves_choices_and_rejects_unrelated_locators() -> Result<()> {
    let defaults = TimeTicks::calendar(CalendarUnit::Minute);
    let recipe = defaults.recipe_value()?.to_string();
    assert!(!recipe.contains("ambiguous") && !recipe.contains("nonexistent"));
    let policy = defaults
        .clone()
        .step(15)?
        .ambiguous(CalendarAmbiguous::Later)?
        .nonexistent(CalendarNonexistent::NextValid)?
        .zone(TimeZone::iana("America/New_York")?)?;
    let item = toml_edit::Item::Value(policy.recipe_value()?);
    assert_eq!(TimeTicks::from_recipe_value(&item)?, policy);
    let mut shared = defaults.clone();
    assert!(shared
        .merge_shared(&defaults.ambiguous(CalendarAmbiguous::Earlier)?, "shared")
        .is_err());
    for invalid in [
        "kind='automatic', ambiguous='later'",
        "kind='elapsed', elapsed_ns='60', nonexistent='skip'",
        "kind='calendar', unit='day', ambiguous='first'",
        "kind='calendar', unit='day', nonexistent='later'",
        "kind='calendar', unit='day', ambiguous=0",
        "kind='calendar', unit='day', nonexistent=false",
    ] {
        let doc = format!("ticks = {{ {invalid} }}")
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert!(
            TimeTicks::from_recipe_value(&doc["ticks"]).is_err(),
            "{invalid}"
        );
    }
    Ok(())
}

#[test]
fn calendar_week_anchor_pins_weekday_and_multiweek_phase_in_both_directions() -> Result<()> {
    let day = |d| Date::new(2024, 1, d).unwrap();
    let raw = |d| i128::from(day(d).days_since_epoch());
    let dates = |lo, ticks: &TimeTicks| -> Result<Vec<i128>> {
        let axis = PreparedTemporalAxis::new(
            TemporalKind::Date,
            None,
            Some((raw(lo), raw(31))),
            None,
            None,
        )?;
        Ok(axis.fixed_positions(Some(ticks))?.unwrap())
    };
    let default = TimeTicks::calendar(CalendarUnit::Week).step(2)?;
    assert_eq!(dates(1, &default)?, [raw(1), raw(15), raw(29)]);
    assert_eq!(dates(8, &default)?, [raw(8), raw(22)]);
    let anchored = default.week_anchor(day(21))?;
    assert_eq!(dates(1, &anchored)?, [raw(7), raw(21)]);
    assert_eq!(dates(8, &anchored)?, [raw(21)]);
    assert_eq!(anchored.get_week_anchor(), Some(day(21)));
    assert_eq!(
        TimeTicks::from_recipe_value(&toml_edit::Item::Value(anchored.recipe_value()?))?,
        anchored
    );
    let zoned = positions(
        "America/New_York",
        "2024-03-03T04:59:00Z",
        "2024-03-17T04:01:00Z",
        &TimeTicks::calendar(CalendarUnit::Week)
            .step(2)?
            .week_anchor(Date::new(2024, 3, 3)?)?,
    )?;
    assert_eq!(
        zoned,
        [utc("2024-03-03T05:00:00Z"), utc("2024-03-17T04:00:00Z")]
    );
    for invalid in [
        "kind='calendar', unit='day', week_anchor='2024-01-01'",
        "kind='calendar', unit='week', week_anchor='2024-02-30'",
        "kind='calendar', unit='week', week_anchor='2024-1-7'",
        "kind='automatic', week_anchor='2024-01-01'",
    ] {
        let doc = format!("ticks = {{ {invalid} }}")
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert!(
            TimeTicks::from_recipe_value(&doc["ticks"]).is_err(),
            "{invalid}"
        );
    }
    Ok(())
}
