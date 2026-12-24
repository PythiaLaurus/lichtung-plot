use super::*;
use crate::{
    coordinates::{AxisRef, AxisSide, SecondaryAxis},
    elements::{projection::CapturedSecondaryProjection, Overlay},
    layout::{PanelPath, Projection},
    CategoryValues, NumericFormat, NumericValues,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

mod physical_ranges;

const JAN: Duration = Duration::from_millis(200);
const FEB: Duration = Duration::from_millis(350);

fn scatter(low: f64) -> Plot<crate::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [low, low + 1.]),
        NumericValues::new("y", [low, low + 2.]),
    )
}

fn projection(frame: &TimedOutput, path: impl Into<PanelPath>) -> &Projection {
    &frame
        .output()
        .scene()
        .drawn_registry()
        .unwrap()
        .panel_projection(&path.into())
        .unwrap()
        .projection
        .0
}

#[test]
fn rational_seconds_survive_replacement_freezing_and_checked_addition() -> Result<()> {
    let plot = scatter(3.);
    let dt = FrameDuration::from_ratio(2, 60)?;
    assert_eq!((dt.numerator(), dt.denominator()), (1, 30));
    assert!(dt.to_duration().is_err());
    assert_eq!(
        FrameDuration::from(Duration::MAX).to_duration()?,
        Duration::MAX
    );
    assert!(FrameDuration::from_ratio(0, 1).is_err());
    assert!(FrameDuration::from_ratio(1, 0).is_err());
    assert!(FrameDuration::from_ratio(u128::MAX, u64::MAX).is_err());
    let mut frames = Frames::from_figures([(&plot, dt)])?.replace(0, &plot)?;
    frames.push(&plot, Duration::from_millis(5))?;
    let frozen = Frames::from_outputs(frames.render()?);
    assert_eq!(frozen.frame(0)?.duration(), dt);
    assert_eq!(frozen.frame(1)?.duration().as_nanos()?, 5_000_000);
    // A common denominator of 24e18 exceeds u64; the reduced sum fits.
    let first = FrameDuration::from_ratio(1, 8_000_000_000_000_000_000)?;
    let second = FrameDuration::from_ratio(1, 12_000_000_000_000_000_000)?;
    assert_eq!(
        first.checked_add(second),
        Some(FrameDuration::from_ratio(1, 4_800_000_000_000_000_000)?)
    );
    let mut large = Frames::from_figures([(&plot, FrameDuration::from_ratio(1, u64::MAX)?)])?;
    assert!(large.push(&plot, FrameDuration::from_ratio(1, 2)?).is_err());
    assert_eq!(large.len(), 1);
    Ok(())
}

#[test]
fn owned_occurrences_keep_exact_times_names_and_family() -> Result<()> {
    let mut frames = Frames::new();
    assert!(frames.render().is_err());
    let plot = scatter(0.).size(620, 420);
    assert!(frames.push(&plot, Duration::ZERO).is_err());
    assert!(frames.is_empty());
    frames.push_named("1", &plot, Duration::from_nanos(1))?;
    frames.push(&plot, FEB)?;
    assert!(frames.push_named("1", &plot, JAN).is_err());
    let changed = plot.title("Later");
    let first = frames.frame("1")?.clone();
    frames.push_frame(first)?;
    assert_eq!(
        frames.frame("1")?.duration().to_duration()?,
        Duration::from_nanos(1)
    );
    assert_eq!(frames.frame(1)?.duration().to_duration()?, FEB);
    assert!(frames.frame("0").is_err());
    let frames = frames.replace("1", &changed)?;
    for (index, changed) in [(0, true), (1, false), (2, false)] {
        let FrameItem::Configured(item) = frames.frame(index)? else {
            panic!()
        };
        assert_eq!(item.get_plot().unwrap().get_title().is_some(), changed);
        assert!(item.get_canvas().is_none());
    }
    assert_eq!(frames.frame("1")?.duration().as_nanos()?, 1);
    let replacement = ConfiguredFrame::from_figure(&changed, JAN)?;
    let frames = frames.replace_frame("1", replacement)?;
    assert_eq!(frames.frame("1")?.duration().to_duration()?, JAN);
    let mut full = Frames::from_figures([(&changed, Duration::MAX)])?;
    assert!(full.push(&changed, JAN).is_err());
    assert_eq!(full.len(), 1);
    Ok(())
}

#[test]
fn fixed_layout_reserves_prose_and_shared_axes_cover_both_frames() -> Result<()> {
    let jan = scatter(-4.).size(640, 420);
    let feb = scatter(10.)
        .size(640, 420)
        .title("February")
        .subtitle("More observations")
        .y_tick_format(NumericFormat::default().prefix("distance: ")?);
    let frames = Frames::from_figures([(&jan, JAN), (&feb, FEB)])?;
    let mut previous = std::sync::Weak::new();
    let spec = crate::output::PublicationSpec::custom(89.)?.without_sampling();
    let reports = frames.map_frames(|_, _, frame| {
        assert!(previous.upgrade().is_none());
        previous = frame.output().weak_scene();
        frame.output().publication_report_inner(spec)
    })?;
    assert!(previous.upgrade().is_none());
    let rendered = frames.clone().render()?;
    for (frame, report) in rendered.iter().zip(reports) {
        assert_eq!(report, frame.output().publication_report(spec)?);
    }
    assert_eq!(
        rendered
            .iter()
            .map(TimedOutput::duration)
            .collect::<Vec<_>>(),
        [JAN.into(), FEB.into()]
    );
    let a = projection(&rendered[0], PanelPath::root());
    let b = projection(&rendered[1], PanelPath::root());
    assert_eq!(a.x_range(), b.x_range());
    assert_eq!(a.y_range(), b.y_range());
    assert!(a.x_range().0 <= -4. && a.x_range().1 >= 11.);
    assert!(a.y_range().0 <= -4. && a.y_range().1 >= 12.);
    assert_eq!(a.panel_box(), b.panel_box());
    let independent = frames
        .layout(FrameLayout::PerFrame)
        .domains(FrameDomains::PerFrame)
        .render()?;
    let a = projection(&independent[0], PanelPath::root());
    let b = projection(&independent[1], PanelPath::root());
    assert_ne!(a.x_range(), b.x_range());
    assert_ne!(a.panel_box(), b.panel_box());
    Ok(())
}

#[test]
fn automatic_size_and_canvas_groups_are_coordinated_across_occurrences() -> Result<()> {
    let canvas = |x| {
        Canvas::grid(1, 2)?
            .panel(0, 0, scatter(x))?
            .panel(0, 1, scatter(30.))
    };
    let a = canvas(0.)?.range_group(crate::coordinates::AxisRef::X, [(0, 0), (0, 1)])?;
    let b = canvas(10.)?.title("Two sites");
    let rendered = Frames::from_figures([(&a, JAN), (&b, FEB)])?.render()?;
    assert_eq!(
        rendered[0].output().width().to_bits(),
        rendered[1].output().width().to_bits()
    );
    assert_eq!(
        rendered[0].output().height().to_bits(),
        rendered[1].output().height().to_bits()
    );
    for path in [(0, 0), (0, 1)] {
        let a = projection(&rendered[0], path);
        let b = projection(&rendered[1], path);
        assert_eq!(a.panel_box(), b.panel_box());
        assert_eq!(a.x_range(), b.x_range());
        assert!(a.x_range().0 <= 0. && a.x_range().1 >= 31.);
    }
    Ok(())
}

#[test]
fn shared_color_guides_run_once_and_frozen_outputs_never_retrain() -> Result<()> {
    use crate::guides::CanvasLegendPolicy;
    let calls = Arc::new(AtomicUsize::new(0));
    let shared_calls = Arc::new(AtomicUsize::new(0));
    let shared_count = Arc::clone(&shared_calls);
    let count = calls.clone();
    let format = NumericFormat::default().set_function(move |context| {
        assert_eq!(context.domain().unwrap().data_limits(), Some((1., 9.)));
        count.fetch_add(1, Ordering::SeqCst);
        if context.owner().is_shared() {
            shared_count.fetch_add(1, Ordering::SeqCst);
        }
        context.format_builtin()
    });
    let heatmap = |values: [f64; 2]| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("column", ["a", "b"])?,
            CategoryValues::new("row", ["r", "r"])?,
            NumericValues::new("color", values),
        )
        .color_label_format(format.clone()))
    };
    let canvas = |policy, a, b| {
        crate::Canvas::grid(1, 2)?
            .size(1100, 480)
            .legend_policy(policy)
            .panel(0, 0, heatmap(a)?)?
            .panel(0, 1, heatmap(b)?)
    };
    let frames = Frames::from_figures([
        (canvas(CanvasLegendPolicy::Shared, [1., 4.], [4., 5.])?, JAN),
        (
            canvas(CanvasLegendPolicy::PerPlot, [6., 4.], [4., 9.])?,
            FEB,
        ),
    ])?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let preparations = || crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    let before = preparations();
    let rendered = frames.render()?;
    assert_eq!(preparations() - before, 4);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(shared_calls.load(Ordering::SeqCst), 1);
    // Both cells occupy the interior of the panel at one and three quarters.
    // Read the frozen RGBA bytes, including the common observation at 4.
    let colors = |frame: &TimedOutput, column| -> Result<_> {
        let pixels = frame.output().pixels()?;
        let panel = projection(frame, (0, column)).panel_box();
        let center = |fraction: f64| {
            let x = panel.x0 + fraction * panel.width();
            let y = f64::from(pixels.height()) - panel.y0.midpoint(panel.y1);
            let col = (0..pixels.width()).find(|i| f64::from(*i) >= x).unwrap();
            let row = (0..pixels.height()).find(|i| f64::from(*i) >= y).unwrap();
            let offset = row as usize * pixels.stride() + col as usize * 4;
            <[u8; 4]>::try_from(&pixels.as_bytes()[offset..offset + 4]).unwrap()
        };
        Ok([center(0.25), center(0.75)])
    };
    let [low, middle] = colors(&rendered[0], 0)?;
    let [shared, _] = colors(&rendered[0], 1)?;
    let [_, next_left] = colors(&rendered[1], 0)?;
    let [next_right, high] = colors(&rendered[1], 1)?;
    assert_eq!([shared, next_left, next_right], [middle; 3]);
    assert_ne!(low, high);
    assert_ne!(middle, low);
    assert_ne!(middle, high);
    let frozen = Frames::from_outputs(rendered.clone()).render()?;
    assert_eq!(preparations() - before, 4);
    for (a, b) in frozen.iter().zip(&rendered) {
        assert!(std::ptr::eq(a.output().scene(), b.output().scene()));
        assert_eq!(a.duration(), b.duration());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(shared_calls.load(Ordering::SeqCst), 1);
    let out = frozen[0].output();
    assert!(TimedOutput::new(out.clone(), Duration::ZERO).is_err());
    assert!(Frames::from_outputs([
        TimedOutput::new(out.clone(), Duration::MAX)?,
        frozen[1].clone()
    ])
    .render()
    .is_err());
    let mut mixed = Frames::from_outputs(frozen);
    mixed.push(scatter(0.), JAN)?;
    assert!(mixed.render().is_err());
    assert_eq!(
        mixed
            .domains(FrameDomains::PerFrame)
            .layout(FrameLayout::PerFrame)
            .render()?
            .len(),
        3
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(shared_calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn explicit_windows_and_root_constraints_are_checked_independently() -> Result<()> {
    let a = scatter(0.).x_limits(-1., 3.).size(640, 400);
    let b = scatter(0.).x_limits(-1., 7.).size(640, 400);
    let frames = Frames::from_figures([(&a, JAN), (&b, FEB)])?;
    let error = frames.clone().render().unwrap_err();
    assert!(error.to_string().contains("x-axis"));
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    let independent = frames.domains(FrameDomains::PerFrame).render()?;
    assert_eq!(
        projection(&independent[0], PanelPath::root()).x_range(),
        (-1., 3.)
    );
    assert_eq!(
        projection(&independent[1], PanelPath::root()).x_range(),
        (-1., 7.)
    );
    let c = scatter(0.).size(800, 400);
    let frames = Frames::from_figures([(&a, JAN), (&c, FEB)])?;
    assert!(frames.clone().render().is_err());
    let shared = frames.layout(FrameLayout::PerFrame).render()?;
    assert_eq!(
        projection(&shared[1], PanelPath::root()).x_range(),
        (-1., 3.)
    );
    Ok(())
}

#[test]
fn temporal_training_precedes_projection_and_keeps_nanosecond_offsets() -> Result<()> {
    use crate::data::{TimeValues, Timestamp};
    let base = 1_844_993_112_999_999_993_i128;
    let plot = |offset| -> Result<_> {
        Ok(Plot::scatter(
            TimeValues::new(
                "clock",
                [
                    Timestamp::from_unix_ns(base + offset)?,
                    Timestamp::from_unix_ns(base + offset + 2)?,
                ],
            )?,
            NumericValues::new("y", [0., 1.]),
        )
        .x_ticks(vec![crate::coordinates::AxisTick::new(
            Timestamp::from_unix_ns(base + 7)?,
            "common",
        )])
        .size(900, 480))
    };
    let outputs = Frames::from_figures([(plot(0)?, JAN), (plot(11)?, FEB)])?.render()?;
    for frame in outputs {
        let panel = frame
            .output()
            .scene()
            .drawn_registry()
            .unwrap()
            .panel_projection(&PanelPath::root())?;
        let axis = panel.metadata.temporal[0].as_ref().unwrap();
        assert_eq!(axis.exact_bounds(), (base, base + 13));
        assert_eq!(axis.to_display(base + 2)?.to_bits(), 2.0_f64.to_bits());
    }
    Ok(())
}

#[test]
fn incompatible_units_do_not_enter_joint_layout() -> Result<()> {
    use crate::formatting::{NumericUnit, NumericUnitPlacement};
    let plot = |unit| -> Result<_> {
        Ok(scatter(0.).x_tick_format(
            NumericFormat::default()
                .unit(Some(NumericUnit::new(unit, NumericUnitPlacement::PerLabel)))?,
        ))
    };
    let frames = Frames::from_figures([(plot("kg")?, JAN), (plot("s")?, FEB)])?;
    let error = frames.render().unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    assert!(error.to_string().contains("conflicting units"));
    let colored = |unit| {
        scatter(0.).point_color(
            crate::scales::ColorChannel::numeric(NumericValues::new("color", [0., 1.]))
                .unit(unit)
                .unwrap(),
        )
    };
    let frames = Frames::from_figures([(colored("m"), JAN), (colored("km"), FEB)])?;
    let error = frames.render().unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    assert!(error.to_string().contains("unit"), "{error}");
    Ok(())
}

#[test]
fn each_distinct_tick_view_sees_the_joint_domain_once() -> Result<()> {
    let chart = |start| {
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        scatter(start).size(660, 400).x_tick_generation(
            crate::coordinates::TickGeneration::function(move |view| {
                let limits = view.domain().data_limits().unwrap();
                assert!(limits.0 <= 0. && limits.1 >= 11., "{limits:?}");
                assert!(seen.lock().unwrap().insert((
                    limits.0.to_bits(),
                    limits.1.to_bits(),
                    view.span().to_bits()
                )));
                Ok(vec![0., 5., 11.].into())
            }),
        )
    };
    let a = chart(0.);
    let b = chart(10.).y_tick_format(NumericFormat::default().prefix("distance: ")?);
    let out = Frames::from_figures([(&a, JAN), (&b, FEB)])?.render()?;
    assert_eq!(
        projection(&out[0], PanelPath::root()).panel_box(),
        projection(&out[1], PanelPath::root()).panel_box()
    );
    Ok(())
}

#[test]
fn incompatible_color_domains_identify_both_occurrences_before_callbacks() -> Result<()> {
    use crate::scales::{ColorDomain, ContinuousColorScale};
    let chart = |limit| -> Result<_> {
        Ok(scatter(0.)
            .point_color(crate::scales::ColorChannel::numeric(NumericValues::new(
                "values",
                [0., 1.],
            )))
            .continuous_color_scale(ContinuousColorScale::diverging(
                0.,
                None,
                Some(ColorDomain::exact(-1., limit)?),
            )?)
            .color_label_format(
                NumericFormat::default().set_function(|_| panic!("incompatible domains")),
            ))
    };
    let frames = Frames::from_figures([(chart(4.)?, JAN), (chart(9.)?, FEB)])?;
    let err = frames.render().unwrap_err();
    assert_eq!(err.diagnostic().unwrap().context().frame(), Some(1));
    assert!(err.to_string().contains("frame index 0"), "{err}");
    assert!(
        err.to_string().contains("conflicting explicit domains"),
        "{err}"
    );
    Ok(())
}

#[test]
fn native_faceted_snapshots_and_frozen_page_replacements_keep_their_owners() -> Result<()> {
    let faceted = |low| -> Result<_> {
        let plot = scatter(low)
            .point_color(crate::scales::ColorChannel::numeric(NumericValues::new(
                "temperature",
                [low, low + 1.],
            )))
            .color_label_format(NumericFormat::default().set_function(|context| {
                assert_eq!(context.domain().unwrap().data_limits(), Some((0., 11.)));
                context.format_builtin()
            }));
        Ok(
            Plot::facet_series([("Site", &plot)], crate::layout::FacetLayout::row())?
                .size(720, 480),
        )
    };
    let mut frames = Frames::new();
    frames.push_named("start", faceted(0.)?, JAN)?;
    frames.push(faceted(10.)?, FEB)?;
    let FrameItem::Configured(first) = frames.frame("start")? else {
        panic!()
    };
    assert!(first.get_faceted().is_some());
    let outputs = frames.render()?;
    let site = PanelPath::root().facet("Site");
    let a = projection(&outputs[0], site.clone());
    let b = projection(&outputs[1], site);
    assert_eq!(a.x_range(), b.x_range());
    assert!(a.x_range().0 <= 0. && a.x_range().1 >= 11.);
    assert_eq!(a.panel_box(), b.panel_box());
    let frozen = frames
        .replace("start", outputs[1].output())?
        .replace(1, outputs[0].output())?;
    let swapped = frozen.render()?;
    assert_eq!(swapped[0].duration().to_duration()?, JAN);
    assert!(std::ptr::eq(
        swapped[0].output().scene(),
        outputs[1].output().scene()
    ));
    assert!(std::ptr::eq(
        swapped[1].output().scene(),
        outputs[0].output().scene()
    ));
    Ok(())
}

#[test]
fn impossible_fixed_layout_preserves_frame_diagnostic() -> Result<()> {
    let a = scatter(0.).size(420, 300);
    let b = scatter(10.)
        .size(420, 300)
        .y_tick_format(NumericFormat::default().prefix("W".repeat(200))?);
    let error = Frames::from_figures([(a, JAN), (b, FEB)])?
        .render()
        .unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    Ok(())
}

fn secondary<'a>(
    frame: &'a TimedOutput,
    path: impl Into<PanelPath>,
    axis: &AxisRef,
) -> &'a CapturedSecondaryProjection {
    let panel = frame
        .output()
        .scene()
        .drawn_registry()
        .unwrap()
        .panel_projection(&path.into())
        .unwrap();
    &panel
        .metadata
        .secondary
        .iter()
        .find(|item| item.axis == *axis)
        .unwrap()
        .projection
}

fn secondary_range(frame: &TimedOutput, path: impl Into<PanelPath>, axis: &AxisRef) -> (f64, f64) {
    let CapturedSecondaryProjection::Independent { range, .. } = secondary(frame, path, axis)
    else {
        panic!()
    };
    *range
}

fn with_top(low: f64) -> Result<Plot<crate::kind::Scatter>> {
    scatter(0.)
        .size(820, 520)
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top))?
        .overlay_with(
            Plot::scatter(
                NumericValues::new("alt", [low, low + 5.]),
                NumericValues::new("y", [0., 2.]),
            ),
            Overlay::default().x_axis(AxisSide::Top),
        )
}

#[test]
fn independent_secondary_shares_overlay_extent_and_keeps_fixed_frame() -> Result<()> {
    let frames =
        Frames::from_figures([(with_top(10.)?, JAN), (with_top(80.)?.title("Later"), FEB)])?;
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let ranges =
        |out: &[TimedOutput]| [0, 1].map(|i| secondary_range(&out[i], PanelPath::root(), &axis));
    let out = frames.clone().render()?;
    let [a, b] = ranges(&out);
    assert_eq!(a, b);
    assert!(a.0 <= 10. && a.1 >= 85.);
    assert_eq!(
        projection(&out[0], PanelPath::root()).panel_box(),
        projection(&out[1], PanelPath::root()).panel_box()
    );
    let [a, b] = ranges(&frames.domains(FrameDomains::PerFrame).render()?);
    assert!(a.1 < b.0);
    Ok(())
}

fn matrix(low: f64) -> Plot<crate::kind::Matrix> {
    Plot::matrix(vec![
        NumericValues::new("one", [low, low + 1., low + 2., low + 3.]),
        NumericValues::new("two", [100. - low, 102. - low, 101. - low, 106. - low]),
    ])
    .size(980, 760)
}

#[test]
fn matrix_joint_ranges_and_fixed_cell_geometry_use_both_directions() -> Result<()> {
    let frames = Frames::from_figures([
        (matrix(0.), JAN),
        (
            matrix(25.)
                .title("February")
                .matrix_tick_format("one", NumericFormat::default().prefix("distance: ")?)?,
            FEB,
        ),
    ])?;
    let out = frames.clone().render()?;
    for frame in &out {
        assert_eq!(
            (
                frame.output().width().to_bits(),
                frame.output().height().to_bits()
            ),
            (980.0_f64.to_bits(), 760.0_f64.to_bits())
        );
    }
    let cell = |i, x: &str, y: &str| projection(&out[i], PanelPath::root().matrix(x, y));
    let a = cell(0, "one", "two");
    let b = cell(1, "one", "two");
    assert_eq!(a.panel_box(), b.panel_box());
    assert_eq!(a.x_range(), b.x_range());
    assert_eq!(a.y_range(), b.y_range());
    assert_eq!(a.x_range(), cell(1, "two", "one").y_range());
    let diagonal = cell(1, "two", "two");
    assert_eq!(a.y_range(), diagonal.x_range());
    assert_ne!(a.y_range(), diagonal.y_range());
    assert_eq!(a.y_range(), cell(1, "two", "one").x_range());
    assert!(a.x_range().0 <= 0. && a.x_range().1 >= 28.);
    assert!(a.y_range().0 <= 75. && a.y_range().1 >= 106.);
    let separate = frames.domains(FrameDomains::PerFrame).render()?;
    let path = PanelPath::root().matrix("one", "two");
    assert_ne!(
        projection(&separate[0], path.clone()).x_range(),
        projection(&separate[1], path).x_range()
    );
    Ok(())
}

#[test]
fn matrix_fixed_layout_tracks_actual_cells() -> Result<()> {
    let a = matrix(0.);
    let b = matrix(0.)
        .title("Tall heading")
        .matrix_tick_format("two", NumericFormat::default().prefix("distance: ")?)?;
    let out = Frames::from_figures([(a, JAN), (b, FEB)])?.render()?;
    for (x, y) in [("one", "two"), ("two", "one"), ("one", "one")] {
        let path = PanelPath::root().matrix(x, y);
        assert_eq!(
            projection(&out[0], path.clone()).panel_box(),
            projection(&out[1], path).panel_box()
        );
    }
    Ok(())
}

#[test]
fn secondary_identity_includes_side_index_and_canvas_range_group() -> Result<()> {
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let paired = |low: f64| -> Result<_> {
        with_top(low)?
            .secondary_axis(SecondaryAxis::independent(AxisSide::Right).limits(-1., 1.)?)?
            .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(300., 350.)?)
    };
    let canvas = |left, right| -> Result<_> {
        Canvas::grid(1, 2)?
            .size(1400, 650)
            .panel(0, 0, paired(left)?)?
            .panel(0, 1, paired(right)?)
    };
    let a = canvas(10., 20.)?.range_group(axis.clone(), [(0, 0), (0, 1)])?;
    let b = canvas(0., 80.)?;
    let out = Frames::from_figures([(a, JAN), (b, FEB)])?.render()?;
    let shared = secondary_range(&out[0], (0, 0), &axis);
    assert!(shared.0 <= 0. && shared.1 >= 85.);
    for frame in out {
        for path in [(0, 0), (0, 1)] {
            assert_eq!(secondary_range(&frame, path, &axis), shared);
            assert_eq!(
                secondary_range(&frame, path, &AxisRef::secondary(AxisSide::Top, 1)),
                (300., 350.)
            );
            assert_eq!(
                secondary_range(&frame, path, &AxisRef::secondary(AxisSide::Right, 0)),
                (-1., 1.)
            );
        }
    }
    Ok(())
}

#[test]
fn secondary_windows_and_units_respect_domain_policy() -> Result<()> {
    let plot = |max, unit| -> Result<_> {
        scatter(0.).size(820, 520).secondary_axis(
            SecondaryAxis::independent(AxisSide::Top).options(
                crate::coordinates::AxisOptions::new()
                    .limits(0., max)?
                    .unit(unit)?,
            )?,
        )
    };
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let shared =
        Frames::from_figures([(with_top(10.)?, JAN), (plot(100., "kg")?, FEB)])?.render()?;
    for frame in shared {
        assert_eq!(
            secondary_range(&frame, PanelPath::root(), &axis),
            (0., 100.)
        );
    }
    for (other, reason) in [(plot(120., "kg")?, "windows"), (plot(100., "s")?, "units")] {
        let frames = Frames::from_figures([(plot(100., "kg")?, JAN), (other, FEB)])?;
        let error = frames.clone().render().unwrap_err();
        assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
        assert!(error.to_string().contains(reason), "{error}");
        frames.domains(FrameDomains::PerFrame).render()?;
    }
    Ok(())
}

#[test]
fn secondary_time_keeps_joint_integer_origin() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, MajorTicks},
        data::Timestamp,
    };
    let origin = 1_844_993_112_999_999_993_i128;
    let at = |offset| Timestamp::from_unix_ns(origin + offset);
    let plot = |opts| -> Result<_> {
        scatter(0.)
            .size(880, 520)
            .secondary_axis(SecondaryAxis::independent(AxisSide::Top).options(opts)?)
    };
    let ticks =
        AxisOptions::new().major(MajorTicks::exact([(at(2)?, crate::Text::new("early"))]))?;
    let limits = AxisOptions::new().axis_limits(at(0)?.into(), at(13)?.into())?;
    let out = Frames::from_figures([(plot(ticks)?, JAN), (plot(limits)?, FEB)])?.render()?;
    for frame in out {
        let CapturedSecondaryProjection::Independent {
            temporal: Some(axis),
            ..
        } = secondary(
            &frame,
            PanelPath::root(),
            &AxisRef::secondary(AxisSide::Top, 0),
        )
        else {
            panic!()
        };
        assert_eq!(axis.exact_bounds(), (origin, origin + 13));
        assert_eq!(axis.to_display(origin + 2)?.to_bits(), 2.0_f64.to_bits());
    }
    Ok(())
}

#[test]
fn matrix_reordering_requires_separate_layout_but_shares_by_key() -> Result<()> {
    let b = Plot::matrix(vec![
        NumericValues::new("two", [120., 121., 122., 123.]),
        NumericValues::new("one", [25., 26., 27., 28.]),
    ])
    .size(980, 760);
    let frames = Frames::from_figures([(matrix(0.), JAN), (b, FEB)])?;
    let err = frames.clone().render().unwrap_err();
    assert_eq!(err.diagnostic().unwrap().context().frame(), Some(1));
    assert!(err.to_string().contains("variable order"), "{err}");
    let out = frames.layout(FrameLayout::PerFrame).render()?;
    let path = PanelPath::root().matrix("one", "two");
    let a = projection(&out[0], path.clone());
    let b = projection(&out[1], path);
    assert_eq!(a.x_range(), b.x_range());
    assert_eq!(a.y_range(), b.y_range());
    assert!(a.x_range().1 >= 28. && a.x_range().1 < a.y_range().0 && a.y_range().1 >= 123.);
    assert_ne!(a.panel_box(), b.panel_box());
    Ok(())
}

#[test]
fn matrix_children_share_explicit_measurements_and_real_track_reserves() -> Result<()> {
    use crate::{coordinates::AxisOptions, data::PanelData, elements::ViewTarget};
    let path = PanelPath::root().matrix("one", "two");
    let plot = |low, opts| -> Result<_> {
        matrix(low)
            .pair_mark("one", "two", |p: &PanelData| {
                Ok(Plot::scatter(p.x()?, p.y()?))
            })?
            .axis_in(ViewTarget::panel(path.clone()), AxisRef::Y, opts)
    };
    let a = plot(0., AxisOptions::new())?;
    let b = plot(25., AxisOptions::new().limits(60., 120.)?.label("Altitude"))?;
    let frames = Frames::from_figures([(a, JAN), (b.clone(), FEB)])?;
    let out = frames.clone().render()?;
    let cell = |i| projection(&out[i], path.clone());
    assert_eq!(cell(0).panel_box(), cell(1).panel_box());
    assert_eq!(cell(0).y_range(), (60., 120.));
    assert_eq!(cell(0).x_range(), cell(1).x_range());
    for frame in &out {
        assert_eq!(
            projection(frame, PanelPath::root().matrix("two", "one")).x_range(),
            (60., 120.)
        );
    }
    let local = frames.layout(FrameLayout::PerFrame).render()?;
    assert_ne!(
        projection(&local[0], path.clone()).panel_box(),
        projection(&local[1], path.clone()).panel_box()
    );
    let conflict = plot(0., AxisOptions::new().limits(50., 120.)?)?;
    let frames = Frames::from_figures([(conflict, JAN), (b, FEB)])?;
    let err = frames.clone().render().unwrap_err();
    assert_eq!(err.diagnostic().unwrap().context().frame(), Some(1));
    assert!(err.to_string().contains("windows"), "{err}");
    frames.domains(FrameDomains::PerFrame).render()?;
    Ok(())
}

#[test]
fn matrix_units_follow_variables_across_physical_directions() -> Result<()> {
    use crate::formatting::{NumericUnit, NumericUnitPlacement};
    let unit = |s| {
        NumericFormat::default().unit(Some(NumericUnit::new(s, NumericUnitPlacement::PerLabel)))
    };
    let a = Plot::matrix_pairs(
        vec![NumericValues::new("v", [0., 1.])],
        vec![NumericValues::new("a", [10., 12.])],
    )
    .matrix_tick_format("v", unit("m")?)?
    .size(720, 510);
    let b = |name| -> Result<_> {
        Ok(Plot::matrix_pairs(
            vec![NumericValues::new("b", [20., 23.])],
            vec![NumericValues::new("v", [40., 45.])],
        )
        .matrix_tick_format("v", unit(name)?)?
        .size(720, 510))
    };
    let frames =
        |name| -> Result<_> {
            Ok(Frames::from_figures([(a.clone(), JAN), (b(name)?, FEB)])?
                .layout(FrameLayout::PerFrame))
        };
    let err = frames("kg")?.render().unwrap_err();
    assert!(err.to_string().contains("conflicting units"), "{err}");
    let out = frames("m")?.render()?;
    let x = projection(&out[0], PanelPath::root().matrix("v", "a")).x_range();
    let y = projection(&out[1], PanelPath::root().matrix("b", "v")).y_range();
    assert_eq!(x, y);
    assert!(x.0 <= 0. && x.1 >= 45.);
    Ok(())
}

#[test]
fn matrix_variables_are_local_to_each_canvas_mount() -> Result<()> {
    let canvas = |offset| -> Result<_> {
        Canvas::grid(1, 2)?
            .size(1860, 820)
            .panel(0, 0, matrix(offset))?
            .panel(0, 1, matrix(offset + 1000.))
    };
    let out = Frames::from_figures([(canvas(0.)?, JAN), (canvas(25.)?, FEB)])?.render()?;
    let cell =
        |frame: usize, col| projection(&out[frame], PanelPath::from((0, col)).matrix("one", "two"));
    for col in 0..2 {
        assert_eq!(cell(0, col).x_range(), cell(1, col).x_range());
        assert_eq!(cell(0, col).panel_box(), cell(1, col).panel_box());
    }
    assert!(cell(0, 0).x_range().1 < cell(0, 1).x_range().0);
    Ok(())
}

fn y_unit(frame: &TimedOutput, path: &PanelPath) -> Result<String> {
    fn find<'a>(
        nodes: &'a [crate::layout::LayoutNode],
        path: &PanelPath,
    ) -> Option<&'a crate::units::Unit> {
        nodes.iter().find_map(|node| {
            node.y_unit()
                .filter(|_| node.owner() == path)
                .or_else(|| find(node.children(), path))
        })
    }
    Ok(find(frame.output().layout_report()?.nodes(), path)
        .expect("physical panel")
        .expression()
        .to_owned())
}

fn distances(values: [f64; 2], unit: &str) -> Result<Plot<crate::kind::Line>> {
    Ok(Plot::line(
        NumericValues::new("time", [1., 2.]),
        NumericValues::new("distance", values).unit(unit)?,
    ))
}

#[test]
fn measured_frames_preserve_physical_positions_and_configurations() -> Result<()> {
    use crate::{output::Format, units::UnitTarget};
    let first = distances([10., 20.], "mm")?.y_limits(0., 25.);
    let second = distances([1., 2.], "cm")?.y_limits(0., 2.5);
    for policy in [UnitTarget::fixed("cm")?, UnitTarget::automatic()] {
        let a = first.clone().y_target_unit(&policy)?;
        let b = second.clone().y_target_unit(&policy)?;
        let holds = [
            FrameDuration::from_ratio(1, 30)?,
            FrameDuration::from_ratio(1001, 30000)?,
        ];
        let frames = Frames::from_figures([(&a, holds[0]), (&b, holds[1])])?;
        let _changed = a.y_target_unit("m")?;
        let out = frames.render()?;
        let unit = y_unit(&out[0], &PanelPath::root())?;
        let image = out[0].output().encode(Format::png())?;
        for frame in &out[1..] {
            assert_eq!(y_unit(frame, &PanelPath::root())?, unit);
            assert_eq!(
                projection(frame, PanelPath::root()).y_range(),
                projection(&out[0], PanelPath::root()).y_range()
            );
            assert!(frame.output().encode(Format::png())? == image);
        }
        let FrameItem::Configured(key) = frames.frame(0)? else {
            panic!()
        };
        assert_eq!(key.get_plot().unwrap().get_y_unit_declaration(), Some("mm"));
        assert_eq!(
            out.iter().map(TimedOutput::duration).collect::<Vec<_>>(),
            holds
        );
        let saved = Frames::from_outputs(out).render()?;
        assert_eq!(saved[1].duration(), holds[1]);
        assert_eq!(y_unit(&saved[1], &PanelPath::root())?, unit);
    }
    Ok(())
}

#[test]
fn measured_frame_auto_uses_the_full_domain_and_per_frame_keeps_individual_units() -> Result<()> {
    use crate::units::UnitTarget;
    let small = distances([-2., 2.], "mm")?.y_target_unit(UnitTarget::automatic())?;
    let large = distances([0., 300.], "cm")?.y_target_unit(UnitTarget::automatic())?;
    let frames = Frames::from_figures([(&small, JAN), (&large, FEB)])?;
    let shared = frames.render()?;
    let panel = PanelPath::root();
    for frame in &shared {
        assert_eq!(y_unit(frame, &panel)?, "m");
        let (low, high) = projection(frame, &panel).y_range();
        assert!(low <= -0.002 && (3.0..10.0).contains(&high));
    }
    let independent = frames.domains(FrameDomains::PerFrame).render()?;
    assert_eq!(y_unit(&independent[0], &panel)?, "mm");
    assert_eq!(y_unit(&independent[1], &panel)?, "m");
    let a = small.clone().y_target_unit("cm")?;
    let b = large.y_target_unit("m")?;
    let conflict = Frames::from_figures([(&a, JAN), (&b, FEB), (&a, JAN)])?;
    let error = conflict.clone().render().unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    assert!(error.to_string().contains("y axis"), "{error}");
    let separate = conflict.domains(FrameDomains::PerFrame).render()?;
    assert_eq!(y_unit(&separate[1], &panel)?, "m");
    let seconds = distances([1., 2.], "s")?.y_target_unit(UnitTarget::automatic())?;
    let incompatible = Frames::from_figures([(&small, JAN), (&seconds, FEB)])?;
    assert!(incompatible.render().is_err());
    Ok(())
}

#[test]
fn measured_frame_shared_target_does_not_share_equivalency() -> Result<()> {
    use crate::units::Equivalency;
    let wavelengths = distances([500., 600.], "nm")?.y_limits(400., 800.);
    let converted = wavelengths
        .clone()
        .y_target_unit_with("Hz", Equivalency::spectral())?;
    let frequencies = distances([599_584_916_000_000., 499_654_096_666_666.7], "Hz")?
        .y_limits(374_740_572_500_000., 749_481_145_000_000.);
    let frames = Frames::from_figures([(&converted, JAN), (&frequencies, FEB)])?;
    let shared = frames.render()?;
    let panel = PanelPath::root();
    for frame in &shared {
        assert_eq!(y_unit(frame, &panel)?, "Hz");
        assert_eq!(
            projection(frame, &panel).y_range(),
            (374_740_572_500_000., 749_481_145_000_000.)
        );
    }

    let mixed = frames.replace(1, &wavelengths)?;
    let error = mixed.render().unwrap_err();
    assert_eq!(error.diagnostic().unwrap().context().frame(), Some(1));
    let separate = mixed.domains(FrameDomains::PerFrame).render()?;
    assert_eq!(y_unit(&separate[0], &panel)?, "Hz");
    assert_eq!(y_unit(&separate[1], &panel)?, "nm");
    Ok(())
}

#[test]
fn measured_frame_targets_cross_canvas_links_by_mount() -> Result<()> {
    use crate::units::UnitTarget;
    let canvas = |length: f64| -> Result<_> {
        let plot = |value| distances([0., value], "mm")?.y_target_unit(UnitTarget::automatic());
        Canvas::grid(1, 3)?
            .size(1440, 420)
            .panel(0, 0, plot(2.)?)?
            .panel(0, 1, plot(length)?)?
            .panel(0, 2, plot(4.)?)?
            .range_group(AxisRef::Y, [(0, 0), (0, 1)])
    };
    let frames = Frames::from_figures([(canvas(10.)?, JAN), (canvas(2000.)?, FEB)])?;
    for frame in frames.render()? {
        for index in 0..2 {
            assert_eq!(y_unit(&frame, &(0, index).into())?, "m");
        }
        assert_eq!(y_unit(&frame, &(0, 2).into())?, "mm");
    }
    Ok(())
}

#[test]
fn measured_frame_recipe_retrains_from_the_rebound_physical_values() -> Result<()> {
    use crate::{
        recipe::{Bindings, RecipeDocument},
        units::UnitTarget,
    };
    let make = |unit| -> Result<_> {
        Plot::line(
            NumericValues::new("time", [1., 2.]),
            NumericValues::new("distance", [1., 2.]),
        )
        .y_unit(unit)?
        .y_target_unit(UnitTarget::automatic())
    };
    let frames = Frames::from_figures([(make("mm")?, JAN), (make("cm")?, FEB)])?;
    let mut bindings = Bindings::new();
    for (index, distances) in [[1000., 2000.], [100., 200.]].into_iter().enumerate() {
        bindings = bindings
            .bind(
                format!("frame_{index}_x"),
                NumericValues::new("time", [1., 2.]),
            )?
            .bind(
                format!("frame_{index}_y"),
                NumericValues::new("distance", distances),
            )?;
    }
    let RecipeDocument::Frames(rebuilt) = frames.get_recipe()?.build_document_with(&bindings)?
    else {
        panic!()
    };
    for (index, unit) in ["mm", "cm"].into_iter().enumerate() {
        let FrameItem::Configured(key) = rebuilt.frame(index)? else {
            panic!()
        };
        assert_eq!(key.get_plot().unwrap().get_y_unit_declaration(), Some(unit));
    }
    let result = rebuilt.render()?;
    assert_eq!(result.len(), 2);
    for frame in &result {
        assert_eq!(y_unit(frame, &PanelPath::root())?, "m");
    }
    Ok(())
}

#[test]
fn measured_nested_ranges_resolve_named_paths_to_the_actual_mounts() -> Result<()> {
    use crate::units::UnitTarget;
    let canvas = |value| -> Result<_> {
        let panel = |y| distances([0., y], "mm")?.y_target_unit(UnitTarget::automatic());
        let child = Canvas::grid(1, 1)?
            .panel(0, 0, panel(value)?)?
            .name_panel(0, 0, "leaf")?;
        Canvas::grid(1, 2)?
            .size(1080, 420)
            .subgrid(0, 0, child)?
            .panel(0, 1, panel(2.)?)?
            .range_group(
                AxisRef::Y,
                [
                    PanelPath::root().panel(0, 0).panel_named("leaf"),
                    (0, 1).into(),
                ],
            )
    };
    let output = Frames::from_figures([(canvas(2.)?, JAN), (canvas(2000.)?, FEB)])?.render()?;
    for frame in output {
        assert_eq!(y_unit(&frame, &(0, 1).into())?, "m");
        assert_eq!(
            y_unit(&frame, &PanelPath::root().panel(0, 0).panel(0, 0))?,
            "m"
        );
    }
    Ok(())
}
