use std::cell::Cell;

use super::*;

#[test]
fn binary64_quantum_rounding_is_exact_for_edges_and_ties() {
    for (value, rounding, expected) in [
        (1.0 / 2048.0, SpatialRounding::Floor, 0),
        (1.0 / 2048.0, SpatialRounding::Ceil, 1),
        (1.0 / 2048.0, SpatialRounding::NearestEven, 0),
        (3.0 / 2048.0, SpatialRounding::NearestEven, 2),
        (5.0 / 2048.0, SpatialRounding::NearestEven, 2),
        (-1.0 / 2048.0, SpatialRounding::Floor, -1),
        (-1.0 / 2048.0, SpatialRounding::Ceil, 0),
        (f64::from_bits(1), SpatialRounding::Ceil, 1),
        (-0.0, SpatialRounding::Floor, 0),
    ] {
        assert_eq!(
            LayoutScalar::from_css_pixels(value, rounding).unwrap(),
            LayoutScalar(expected)
        );
    }
    for invalid in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::from_bits(1141_u64 << 52),
    ] {
        assert!(LayoutScalar::from_css_pixels(invalid, SpatialRounding::NearestEven).is_err());
    }
}

#[test]
fn exact_root_prepares_measures_and_finalizes_once_with_assigned_dimensions() {
    let prepares = Cell::new(0);
    let measures = Cell::new(0);
    let finalizes = Cell::new(0);
    let payload = Box::new(17_u8);
    let measured_address = Cell::new(std::ptr::null::<u8>());
    let root = plan_root(
        RootRequest::size(317., 211.),
        |_| {
            prepares.set(prepares.get() + 1);
            Ok(23)
        },
        |prepared, assigned, round| {
            measures.set(measures.get() + 1);
            assert_eq!(*prepared, 23);
            assert_eq!(assigned.dimensions()?, (317.0, 211.0));
            round.observe_number(f64::from(*payload))?;
            let plan = payload.clone();
            measured_address.set(std::ptr::from_ref(plan.as_ref()));
            Ok(MeasuredLayout::new(assigned.assigned_size()?, plan))
        },
        |prepared, assigned, plan, _| {
            finalizes.set(finalizes.get() + 1);
            assert_eq!(*prepared, 23);
            assert_eq!(assigned.dimensions()?, (317.0, 211.0));
            assert_eq!(*plan, 17);
            assert_eq!(std::ptr::from_ref(plan.as_ref()), measured_address.get());
            Ok(plan)
        },
    )
    .unwrap();
    assert_eq!((prepares.get(), measures.get(), finalizes.get()), (1, 1, 1));
    assert_eq!(root.size().dimensions().unwrap(), (317.0, 211.0));
    assert_eq!(**root.plan(), 17);
    assert_eq!(
        std::ptr::from_ref(root.plan().as_ref()),
        measured_address.get()
    );
}

#[test]
fn feedback_cycles_exhaustion_and_unchanged_misses_never_finalize() {
    use crate::errors::{BudgetResource, DiagnosticKind, NonConvergenceReason};
    for policy in 0..3 {
        let address = ComponentAddress::root();
        let mut calls = 0;
        let result = plan_root(
            RootRequest::size(100., 100.),
            |_| Ok(()),
            |(), assigned, round| {
                calls += 1;
                let consumed = round.insets(&address, FeedbackKind::AxisGutter);
                let next = match policy {
                    0 => 1.0 - consumed[0],
                    1 => consumed[0] + 1.0,
                    _ => 1.0,
                };
                let request = round.request_insets(
                    &address,
                    &address,
                    FeedbackKind::AxisGutter,
                    [next, 0.0, 0.0, 0.0],
                )?;
                round.observe_number(consumed[0])?;
                round.miss(
                    &address,
                    FitKind::Tick,
                    &[request],
                    "unchanged gutter cannot resolve this fit",
                )?;
                Ok(MeasuredLayout::new(assigned.assigned_size()?, ()))
            },
            |(), _, (), _| -> Result<(), Error> { panic!("miss finalized") },
        );
        let error = result.err().unwrap();
        let diagnostic = error.diagnostic().unwrap();
        match policy {
            0 => assert!(matches!(diagnostic.kind(), DiagnosticKind::NonConvergence {
                iterations, reason: NonConvergenceReason::Cycle, ..
            } if *iterations == calls)),
            1 => {
                assert!(matches!(
                    diagnostic.kind(),
                    DiagnosticKind::BudgetExceeded {
                        resource: BudgetResource::LayoutRounds,
                        required: 9,
                        limit: 8
                    }
                ));
                assert_eq!(calls, 8);
            }
            _ => {
                assert!(
                    matches!(diagnostic.kind(), DiagnosticKind::LayoutConflict { reason }
                    if reason.kind == FitKind::Tick && reason.address == address)
                );
                assert_eq!(calls, 2);
            }
        }
    }
}

#[test]
fn automatic_axis_allocation_retains_only_the_measured_horizontal_band() {
    let owner = ComponentAddress::root();
    for automatic_height in [false, true] {
        let mut first = FeedbackRound::new(None, 0).unwrap();
        first
            .request_axis_gutters(&owner, &owner, [90., 10., 20., 5.], automatic_height)
            .unwrap();
        let first = first.finish();
        let mut second = FeedbackRound::new(Some(&first), 1).unwrap();
        second
            .request_axis_gutters(&owner, &owner, [81., 12., 18., 4.], automatic_height)
            .unwrap();
        let next = second.next_axis_gutters(&owner);
        let expected = [if automatic_height { 90. } else { 81. }, 12., 18., 4.];
        assert_eq!(next.map(f64::to_bits), expected.map(f64::to_bits));
        let second = second.finish();
        let third = FeedbackRound::new(Some(&second), 2).unwrap();
        assert_eq!(
            third.insets_quanta(&owner, FeedbackKind::AxisGutter),
            [81 * 1024, 12 * 1024, 18 * 1024, 4 * 1024]
        );
        assert_eq!(
            third.assigned_axis_gutters(&owner).map(f64::to_bits),
            next.map(f64::to_bits)
        );
    }
}

#[test]
fn content_roots_choose_width_once_and_freeze_eighth_round_content_height() {
    for request in [
        RootRequest::Natural,
        RootRequest::width(300.),
        RootRequest::MaxWidth(301),
    ] {
        let width = request.exact_width();
        let selected = request.select_width(317.25).unwrap();
        let mut calls = 0;
        let address = ComponentAddress::root();
        let root = plan_root(
            request,
            |_| Ok(()),
            |(), assigned, round| {
                calls += 1;
                let chosen = assigned.exact_width();
                assert!(assigned.automatic_height());
                assert_eq!(chosen, if calls == 1 { width } else { Some(selected) });
                let consumed = round.insets(&address, FeedbackKind::AxisGutter)[2];
                let next = (consumed + 1.0).min(7.0);
                round.request_insets(
                    &address,
                    &address,
                    FeedbackKind::AxisGutter,
                    [0.0, 0.0, next, 0.0],
                )?;
                let size = RootSize::new(
                    assigned.select_width(317.25 + consumed)?,
                    100 + u32::try_from(nearest_spatial_quanta(consumed)? / 1024).unwrap(),
                );
                Ok(MeasuredLayout::new(size, calls))
            },
            |(), assigned, plan, _| {
                assert_eq!(assigned.dimensions()?, (selected, 107.0));
                Ok(plan)
            },
        )
        .unwrap();
        assert_eq!(calls, 8);
        assert_eq!(*root.plan(), 8);
        assert_eq!(root.size().dimensions().unwrap(), (selected, 107.0));
    }
}

#[test]
fn post_estimate_axis_envelope_prevents_coupled_gutter_and_guide_cycles() -> crate::Result<()> {
    use crate::coordinates::{AxisSide, SecondaryAxis, UnitTransform};
    use crate::{CategoryValues, NumericValues, Plot, Theme};

    let owner = ComponentAddress::root();
    // Unchanged Round 2 must converge immediately without writing a spurious envelope.
    let mut r1 = FeedbackRound::new(None, 0)?;
    r1.request_axis_gutters(&owner, &owner, [79., 4., 52., 4.], false)?;
    let s1 = r1.finish();
    let mut r2_same = FeedbackRound::new(Some(&s1), 1)?;
    assert!(r2_same
        .request_axis_gutters(&owner, &owner, [79., 4., 52., 4.], false)?
        .is_none());
    assert!(r2_same.finish().feedback_unchanged());

    // Once a guttered Round 2 changes, all four sides enter AxisEnvelope so a
    // subsequent contraction records the smaller AxisGutter while keeping the
    // allocated band monotone and converging on the next round.
    let mut r2 = FeedbackRound::new(Some(&s1), 1)?;
    r2.request_axis_gutters(&owner, &owner, [79., 5., 69., 4.], false)?;
    let s2 = r2.finish();
    let mut r3 = FeedbackRound::new(Some(&s2), 2)?;
    r3.request_axis_gutters(&owner, &owner, [65., 4., 69., 4.], false)?;
    assert_eq!(
        r3.next_axis_gutters(&owner).map(f64::to_bits),
        [79., 5., 69., 4.].map(f64::to_bits)
    );
    let s3 = r3.finish();
    let mut r4 = FeedbackRound::new(Some(&s3), 3)?;
    assert_eq!(
        r4.insets_quanta(&owner, FeedbackKind::AxisGutter),
        [65 * 1024, 4 * 1024, 69 * 1024, 4 * 1024]
    );
    assert!(r4
        .request_axis_gutters(&owner, &owner, [65., 4., 69., 4.], false)?
        .is_none());
    assert!(r4.finish().feedback_unchanged());

    // End-to-end regressions for coupled 2-axis and outside-guide cycles.
    let stacked = Plot::stacked_bar(
        CategoryValues::new("site", ["S1", "S1", "S2", "S2"])?,
        NumericValues::new("area", [2.0, 3.0, 4.0, 1.5]).unit("m^2")?,
        CategoryValues::new("layer", ["L1", "L2", "L1", "L2"])?,
    )
    .theme(Theme::publication())
    .size(220, 280)
    .render()?;
    assert_eq!((stacked.width(), stacked.height()), (220.0, 280.0));

    for (theme, width, height) in [(Theme::nature(), 260, 280), (Theme::science(), 300, 300)] {
        let line = Plot::line(
            NumericValues::new("time", [0.0, 1.0, 2.0, 0.0, 1.0, 2.0]).unit("s")?,
            NumericValues::new("speed", [1.0, 2.5, 2.0, 1.5, 3.0, 2.8]).unit("m/s")?,
        )
        .hue(CategoryValues::new("arm", ["A", "A", "A", "B", "B", "B"])?)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(3.6, 0.0)?)?
                .result_unit("km/h")?,
        )?
        .theme(theme)
        .size(width, height)
        .render()?;
        assert_eq!(
            (line.width(), line.height()),
            (f64::from(width), f64::from(height))
        );
    }
    Ok(())
}
