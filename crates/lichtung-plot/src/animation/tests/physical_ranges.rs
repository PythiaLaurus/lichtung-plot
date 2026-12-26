//! Shared frames link corresponding plots and Canvas ranges transitively.
use super::*;
use crate::{
    coordinates::TickGeneration,
    scales::RangeShare,
    units::{Equivalency, UnitTarget, UnitTargetDomain},
};

type Line = Plot<crate::kind::Line>;

fn pair(a: Line, b: Line) -> Result<Canvas> {
    Canvas::grid(1, 2)?
        .size(1040, 440)
        .panel(0, 0, a)?
        .panel(0, 1, b)
}

fn fraction(frame: &TimedOutput, path: impl Into<PanelPath>, y: f64) -> f64 {
    let view = projection(frame, path);
    let rect = view.panel_box();
    (view.project(1., y).1 - rect.y0) / rect.height()
}

#[test]
fn domain_keeps_local_windows_ticks_and_positions_across_frames() -> Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let chart = |slot, unit: &str, upper: f64| -> Result<_> {
        let count = calls.clone();
        Ok(distances([0., upper], unit)?
            .y_target_unit(unit)?
            .y_tick_generation(TickGeneration::function(move |view| {
                assert_eq!(view.domain().data_limits(), Some((0., upper)));
                count.fetch_or(1_usize << slot, Ordering::SeqCst);
                Ok(vec![0., upper * 0.5, upper].into())
            })))
    };
    // Only the first frame declares a range edge; the second supplies the window.
    let a = pair(chart(0, "mm", 50.)?, chart(1, "cm", 5.)?)?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])?;
    let b = pair(chart(2, "mm", 50.)?, chart(3, "cm", 5.)?.y_limits(0., 5.))?;
    let frames = Frames::from_figures([(&a, JAN), (&b, FEB)])?;
    for frame in frames.render()? {
        assert_eq!(y_unit(&frame, &(0, 0).into())?, "mm");
        assert_eq!(y_unit(&frame, &(0, 1).into())?, "cm");
        assert_eq!(projection(&frame, (0, 0)).y_range(), (0., 50.));
        assert_eq!(projection(&frame, (0, 1)).y_range(), (0., 5.));
        assert!((fraction(&frame, (0, 0), 20.) - fraction(&frame, (0, 1), 2.)).abs() < 1e-7);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0b1111);

    let window = |upper| {
        pair(
            chart(0, "mm", 50.)?.y_limits(0., upper),
            chart(1, "cm", 5.)?,
        )?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])
    };
    frames.clone().replace(0, window(50.)?)?.render()?;
    let error = frames.replace(0, window(5.)?)?.render().unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    assert!(
        error.to_string().contains("conflicting explicit windows"),
        "{error}"
    );
    Ok(())
}

#[test]
fn x_domain_and_ticks_form_different_components() -> Result<()> {
    let leaf = |unit: &str, upper| -> Result<_> {
        Plot::line(
            NumericValues::new("x", [0., upper]),
            NumericValues::new("y", [1., 2.]),
        )
        .x_unit(unit)
    };
    let page = |last| -> Result<_> {
        Canvas::grid(1, 3)?
            .size(1440, 420)
            .panel(0, 0, leaf("mm", 20.)?.x_target_unit("mm")?)?
            .panel(0, 1, leaf("cm", 3.)?)?
            .panel(0, 2, leaf("mm", last)?.x_target_unit("cm")?)
    };
    let a = page(20.)?.range_group(AxisRef::X, [(0, 0), (0, 1)])?;
    let b = page(80.)?.range_group_with(AxisRef::X, RangeShare::Ticks, [(0, 1), (0, 2)])?;
    for frame in Frames::from_figures([(a, JAN), (b, FEB)])?.render()? {
        let left = projection(&frame, (0, 0));
        let middle = projection(&frame, (0, 1));
        let right = projection(&frame, (0, 2));
        assert_eq!(middle.x_range(), right.x_range());
        assert!(left.x_range().1 >= 80. && middle.x_range().1 >= 8.);
        let x = |view: &Projection, value| {
            let rect = view.panel_box();
            (view.project(value, 1.).0 - rect.x0) / rect.width()
        };
        let (lo, hi) = left.x_range();
        let (a, b) = middle.x_range();
        assert!(
            (lo - 10. * a).abs() < 1e-10 && (hi - 10. * b).abs() < 1e-10,
            "{lo}..{hi} mm vs {a}..{b} cm"
        );
        // The projected position rounds to a spatial quantum in each panel.
        for other in [middle, right] {
            let width = left.panel_box().width().min(other.panel_box().width());
            assert!((x(left, 20.) - x(other, 2.)).abs() * width <= 1. / 1024.);
        }
    }
    let conflict = page(30.)?.range_group_with(AxisRef::X, RangeShare::Ticks, [(0, 0), (0, 2)])?;
    assert!(Frames::from_figures([(conflict, JAN), (page(20.)?, FEB)])?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn nested_domain_trains_each_policy_on_the_full_physical_component() -> Result<()> {
    let left = PanelPath::root().panel(0, 0).panel(0, 0);
    let page = |policy, high, window| -> Result<_> {
        let auto = distances([0., 2.], "mm")?.y_target_unit(policy)?;
        let child = Canvas::grid(1, 1)?
            .panel(0, 0, auto)?
            .name_panel(0, 0, "leaf")?;
        let fixed = distances([0., high], "cm")?.y_target_unit("cm")?;
        let canvas = Canvas::grid(1, 2)?
            .size(1100, 440)
            .subgrid(0, 0, child)?
            .panel(
                0,
                1,
                if window {
                    fixed.y_limits(0., 4.)
                } else {
                    fixed
                },
            )?;
        canvas.range_group(
            AxisRef::Y,
            [
                PanelPath::root().panel(0, 0).panel_named("leaf"),
                (0, 1).into(),
            ],
        )
    };
    for (mode, unit, position) in [
        (UnitTargetDomain::Training, "km", 0.00002),
        (UnitTargetDomain::Visible, "mm", 20.),
    ] {
        let policy = UnitTarget::automatic().domain(mode);
        let frames = Frames::from_figures([
            (page(policy.clone(), 1., false)?, JAN),
            (page(policy, 400_000., true)?, FEB),
        ])?;
        let local = frames.clone().domains(FrameDomains::PerFrame).render()?;
        assert_eq!(y_unit(&local[0], &left)?, "mm");
        assert_eq!(y_unit(&local[1], &left)?, unit);
        for frame in frames.render()? {
            assert_eq!(y_unit(&frame, &left)?, unit);
            assert_eq!(y_unit(&frame, &(0, 1).into())?, "cm");
            assert_eq!(projection(&frame, (0, 1)).y_range(), (0., 4.));
            assert!((fraction(&frame, &left, position) - 0.5).abs() < 1e-7);
        }
    }
    Ok(())
}

#[test]
fn zero_domains_require_a_common_reference_independent_of_order() -> Result<()> {
    let zero = |unit| distances([0., -0.], unit)?.y_target_unit(UnitTarget::automatic());
    for (a, b) in [("mm", "cm"), ("cm", "mm")] {
        let frames = Frames::from_figures([(zero(a)?, JAN), (zero(b)?, FEB)])?;
        for frame in frames.clone().render()? {
            assert_eq!(y_unit(&frame, &PanelPath::root())?, "m");
        }
        let local = frames.domains(FrameDomains::PerFrame).render()?;
        assert_eq!(y_unit(&local[0], &PanelPath::root())?, a);
        assert_eq!(y_unit(&local[1], &PanelPath::root())?, b);
        let canvas =
            pair(zero(a)?, distances([0., 0.], b)?)?.range_group(AxisRef::Y, [(0, 0), (0, 1)])?;
        for frame in Frames::from_figures([(&canvas, JAN), (&canvas, FEB)])?.render()? {
            assert_eq!(y_unit(&frame, &(0, 0).into())?, "m");
            assert_eq!(y_unit(&frame, &(0, 1).into())?, b);
        }
    }
    let err = Frames::from_figures([(zero("mm")?, JAN), (zero("ft")?, FEB)])?
        .render()
        .unwrap_err();
    assert!(
        err.to_string().contains("no common reference at zero"),
        "{err}"
    );
    let bare = Plot::line(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [0., 0.]),
    );
    let page = pair(zero("mm")?, bare)?.range_group(AxisRef::Y, [(0, 0), (0, 1)])?;
    assert!(Frames::from_figures([(&page, JAN), (&page, FEB)])?
        .render()
        .is_err());
    Ok(())
}

#[test]
fn domain_trains_on_the_selected_spectral_quantity_without_lending_the_relation() -> Result<()> {
    let page = |measured| {
        pair(
            measured,
            distances([1., 2.], "Hz")?.y_target_unit(UnitTarget::automatic())?,
        )?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])
    };
    let wave = distances([500., 600.], "nm")?;
    let related = page(
        wave.clone()
            .y_target_unit_with("Hz", Equivalency::spectral())?,
    )?;
    let frames = Frames::from_figures([(&related, JAN), (&related, FEB)])?;
    for frame in frames.clone().render()? {
        assert_eq!(y_unit(&frame, &(0, 0).into())?, "Hz");
        assert_eq!(y_unit(&frame, &(0, 1).into())?, "THz");
        assert!((fraction(&frame, (0, 0), 5e14) - fraction(&frame, (0, 1), 500.)).abs() < 1e-7);
    }
    assert!(frames.replace(1, page(wave)?)?.render().is_err());
    Ok(())
}

#[test]
fn mark_clearance_feedback_returns_to_each_frames_local_unit() -> Result<()> {
    let page = |radius| -> Result<_> {
        let points = |high, unit: &str, size| -> Result<_> {
            Ok(Plot::scatter(
                NumericValues::new("x", [0., 1.]),
                NumericValues::new("y", [0., high]),
            )
            .y_unit(unit)?
            .point_size(
                NumericValues::new("size", [2., size]),
                crate::scales::SizeScale::radius(2., 44.)?.domain(2., 44.)?,
            )
            .show_point_size_legend(false))
        };
        Canvas::grid(1, 2)?
            .size(1060, 400)
            .panel(0, 0, points(40., "mm", 4.)?)?
            .panel(0, 1, points(4., "cm", radius)?)?
            .range_group(AxisRef::Y, [(0, 0), (0, 1)])
    };
    let small = page(4.)?;
    let large = page(44.)?;
    let frames = Frames::from_figures([(&small, JAN), (&large, FEB)])?;
    let local = frames.clone().domains(FrameDomains::PerFrame).render()?;
    let before = projection(&local[0], (0, 0)).y_range();
    let shared = frames.render()?;
    let expected = projection(&shared[0], (0, 0)).y_range();
    assert!(
        expected.1 > before.1 && expected.1 < 80.,
        "{before:?} -> {expected:?}"
    );
    for frame in &shared {
        assert_eq!(projection(frame, (0, 0)).y_range(), expected);
        let (lo, hi) = projection(frame, (0, 1)).y_range();
        assert!((10. * lo - expected.0).abs() < 1e-10 && (10. * hi - expected.1).abs() < 1e-10);
        let right = projection(frame, (0, 1));
        assert!(right.panel_box().y1 - right.project(1., 4.).1 >= 44.);
    }
    Ok(())
}

#[test]
fn a_canvas_window_is_one_declaration_even_if_conversion_rounds() -> Result<()> {
    // 0.9 mm -> 0.09 cm -> 0.8999999999999999 mm in binary64.
    let page = pair(
        distances([0., 0.5], "mm")?.y_limits(0., 0.9),
        distances([0., 0.05], "cm")?,
    )?
    .range_group(AxisRef::Y, [(0, 0), (0, 1)])?;
    for frame in Frames::from_figures([(&page, JAN), (&page, FEB)])?.render()? {
        assert_eq!(projection(&frame, (0, 0)).y_range(), (0., 0.9));
        assert_eq!(projection(&frame, (0, 1)).y_range(), (0., 0.09));
    }
    Ok(())
}
