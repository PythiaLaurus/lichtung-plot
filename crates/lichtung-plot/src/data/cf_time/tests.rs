use super::*;
use crate::coordinates::{TimeTickPositions, TimeTicks};
use crate::data::TimeZone;
use crate::{NumericValues, Plot};

#[test]
fn offsets_retain_epoch_zone_and_integer_precision() -> Result<()> {
    let base = CfTimeReference::parse(
        "nanoseconds since 1970-01-01T05:30:00.000000001+0530",
        Some("gregorian"),
        Some("leap_seconds: none"),
    )?;
    assert_eq!(base.epoch().unix_ns(), 1);
    assert_eq!(base.epoch().offset_seconds(), Some(19_800));
    let t = 1_800_000_000_000_000_000_i128;
    let values = TimeValues::from_cf("clock", [Some(t), None, Some(t + 1)], base.clone())?;
    assert_eq!(
        values.default_display_zone(),
        TimeZone::fixed_offset(19_800)?
    );
    assert_eq!(values.cf_reference(), Some(&base));
    assert_eq!(values.get(1), Some(None));
    let last = values.get(2).flatten().unwrap();
    assert_eq!(last.unix_ns(), t + 2);
    assert_eq!(base.encode_integer(last)?, t + 1);
    let data = serde_json::to_string(&base).unwrap();
    assert_eq!(
        serde_json::from_str::<CfTimeReference>(&data).unwrap(),
        base
    );
    for bad in [
        data.replace("gregorian", "360_day"),
        data.replace("none", "utc"),
        data.replace("since", "after"),
    ] {
        assert!(serde_json::from_str::<CfTimeReference>(&bad).is_err());
    }
    Ok(())
}

#[test]
fn fractional_coordinates_are_elapsed_intervals_and_invert_from_exact_differences() -> Result<()> {
    let reference = CfTimeReference::parse("days since 1969-12-31 18:30:00 -5:30", None, None)?;
    assert_eq!(reference.epoch().unix_ns(), 0);
    assert_eq!(reference.decode(-0.5)?.unix_ns(), -43_200_000_000_000);
    let before = reference.decode_ratio(-1, 86_400_000_000_000)?;
    assert_eq!(before.unix_ns(), -1);
    assert!(reference.encode_integer(&before).is_err());
    assert_eq!(
        reference.encode(&before)?.to_bits(),
        (-1_f64 / 86_400_000_000_000.).to_bits()
    );
    let input = [Some(0.), None, Some(f64::NAN)];
    let err = TimeValues::from_cf("sample", input, reference)
        .unwrap_err()
        .to_string();
    assert!(err.contains("sample") && err.contains("row 2"), "{err}");
    Ok(())
}

#[test]
fn unsupported_calendar_scale_epoch_and_overflow_fail_explicitly() -> Result<()> {
    let units = "days since 2000-01-01";
    for calendar in [
        "360_day", "noleap", "julian", "all_leap", "utc", "tai", "none",
    ] {
        let e = CfTimeReference::parse(units, Some(calendar), None).unwrap_err();
        assert!(e.to_string().contains(calendar));
    }
    for scale in [
        "utc",
        "TAI",
        "leap_seconds: utc",
        "leap_seconds: unknown",
        "GPS",
    ] {
        let e = CfTimeReference::parse(units, None, Some(scale)).unwrap_err();
        assert!(e.to_string().contains(scale));
    }
    for bad in [
        "months since 2000-01-01",
        "years since 2000-01-01",
        "m since 2000-01-01",
        "s since 2023-02-29",
        "s since 2016-12-31 23:59:60Z",
        "s since 2000-01-01 12:34:56.0000000001",
        "s since 2000-01-01 12:00:00 +0260",
        "s since 2000-01-01 12:00:00 America/New_York",
        "s since 1582-10-10",
        "s since 1500-01-01",
        "s since 1582-10-15 00:00 +01",
        "s since 2000-01-01T",
        "s since 2000-01-01 12:00:00 +😶",
        "days",
        "days since",
    ] {
        assert!(CfTimeReference::parse(bad, None, None).is_err(), "{bad}");
    }
    let first = CfTimeReference::parse("ns since 1582-10-15", None, None)?;
    assert!(first.decode_integer(-1).is_err());
    assert!(first
        .encode(&Timestamp::from_unix_ns(first.epoch().unix_ns() - 1)?)
        .is_err());
    let proleptic =
        CfTimeReference::parse("days since 1500-01-01", Some("proleptic_gregorian"), None)?;
    assert_eq!(
        proleptic.encode_integer(&proleptic.decode_integer(-1)?)?,
        -1
    );
    assert!(proleptic.decode_integer(i128::MAX).is_err());
    assert!(proleptic.decode_integer(i128::from(i64::MAX)).is_err());
    assert!(proleptic.decode(f64::INFINITY).is_err());
    Ok(())
}

#[test]
fn cf_instants_enter_the_real_one_nanosecond_axis() -> Result<()> {
    let reference = CfTimeReference::parse("ns since 1970-01-01", None, None)?;
    let t = 1_800_000_000_000_000_000_i128;
    let values = TimeValues::from_cf("clock", [Some(t), Some(t + 1)], reference.clone())?;
    let seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let called = Arc::clone(&seen);
    let plot = Plot::scatter(values, NumericValues::new("signal", [1., 2.]));
    let x = plot.data(crate::data::DataRole::X)?;
    assert_eq!(x.info().cf_reference(), Some(&reference));
    plot.x_limits(
        reference.decode_integer(t)?,
        reference.decode_integer(t + 1)?,
    )
    .x_tick_generation(TimeTicks::function(move |ctx| {
        let (lo, hi) = ctx.instant_domain().unwrap();
        assert_eq!((lo.unix_ns(), hi.unix_ns()), (t, t + 1));
        called.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(TimeTickPositions::Instants(vec![lo.clone(), hi.clone()]))
    }))
    .render()?;
    assert!(seen.load(std::sync::atomic::Ordering::Relaxed));
    Ok(())
}

#[test]
fn fixed_epoch_offsets_disambiguate_repeated_local_times() -> Result<()> {
    use crate::data::LocalTimestamp;
    let zone = TimeZone::iana("America/New_York")?;
    let repeated = LocalTimestamp::new(Date::new(2024, 11, 3)?, 1, 30, 0, 0)?;
    let mut instants = Vec::new();
    for (fold, offset) in [(0, "-04"), (1, "-05:00")] {
        let reference = CfTimeReference::parse(
            &format!("minutes since 2024-11-03 01:30 {offset}"),
            None,
            None,
        )?;
        let instant = reference.decode_integer(0)?;
        assert_eq!(
            instant.unix_ns(),
            zone.resolve_local(repeated, Some(fold))?.unix_ns()
        );
        instants.push(instant);
    }
    assert_eq!(
        instants[1].unix_ns() - instants[0].unix_ns(),
        DurationUnit::Hour.nanoseconds()
    );
    let gap = LocalTimestamp::new(Date::new(2024, 3, 10)?, 2, 30, 0, 0)?;
    let error = TimeValues::local("clock", [None, Some(gap)], &zone).unwrap_err();
    assert!(error.to_string().contains("row 1"));
    Ok(())
}

#[test]
fn final_rounding_depends_on_the_absolute_nanosecond_grid() -> Result<()> {
    for (text, epoch) in [
        ("ns since 1969-12-31 23:59:59.999999999", -1),
        ("ns since 1970-01-01 00:00:00.000000001", 1),
    ] {
        let reference = CfTimeReference::parse(text, None, None)?;
        for (twice, delta) in [(-5, -3), (-3, -1), (-1, -1), (1, 1), (3, 1), (5, 3)] {
            let exact = reference.decode_ratio(i128::from(twice), 2)?;
            assert_eq!(exact.unix_ns(), epoch + delta);
            assert_eq!(reference.decode(f64::from(twice) / 2.)?, exact);
        }
        assert!(reference.decode_ratio(1, 3).is_err());
        assert!(reference.decode_ratio(-1, 3).is_err());
        assert!(reference.decode_ratio(1, 0).is_err());
    }
    let zero = CfTimeReference::parse("ns since 1970-01-01", None, None)?;
    for sign in [-1., 1.] {
        assert!(zero.decode(sign * 0.5).is_err());
        assert_eq!(zero.decode(sign * 1.5)?.unix_ns().unsigned_abs(), 2);
    }
    Ok(())
}

#[test]
fn cf_text_preserves_arbitrary_whitespace_and_cancellation() -> Result<()> {
    use crate::operation::{run, CancelToken, OperationOptions};
    let gap = "\t \u{2002}".repeat(10_000);
    let units = format!("{gap}days{gap}since{gap}1970-01-01{gap}01:00{gap}+01{gap}");
    let reference = CfTimeReference::parse(&units, None, None)?;
    assert_eq!(reference.units(), units);
    assert_eq!(reference.epoch().unix_ns(), 0);
    let token = CancelToken::new();
    let started = std::sync::atomic::AtomicBool::new(false);
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |_| {
            // The first checkpoint enters the operation; cancel during parsing.
            if started.swap(true, std::sync::atomic::Ordering::Relaxed) {
                token.cancel();
            }
            Ok(())
        });
    let result = run(&options, || CfTimeReference::parse(&units, None, None));
    assert!(matches!(result, Err(Error::Cancelled)));
    Ok(())
}
