use super::*;
use crate::{
    layout::{PanelPath, Projection},
    CategoryValues, NumericFormat, NumericValues,
};
use std::sync::atomic::{AtomicUsize, Ordering};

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
    assert_eq!(frames.frame("1")?.duration(), Duration::from_nanos(1));
    assert_eq!(frames.frame(1)?.duration(), FEB);
    assert!(frames.frame("0").is_err());
    let frames = frames.replace("1", &changed)?;
    for (index, changed) in [(0, true), (1, false), (2, false)] {
        let FrameItem::Configured(item) = frames.frame(index)? else {
            panic!()
        };
        assert_eq!(item.get_plot().unwrap().get_title().is_some(), changed);
        assert!(item.get_canvas().is_none());
    }
    assert_eq!(frames.frame("1")?.duration().as_nanos(), 1);
    let replacement = ConfiguredFrame::from_figure(&changed, JAN)?;
    let frames = frames.replace_frame("1", replacement)?;
    assert_eq!(frames.frame("1")?.duration(), JAN);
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
    let rendered = frames.clone().render()?;
    assert_eq!(
        rendered
            .iter()
            .map(TimedOutput::duration)
            .collect::<Vec<_>>(),
        [JAN, FEB]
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
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let format = NumericFormat::default().set_function(move |context| {
        assert_eq!(context.domain().unwrap().data_limits(), Some((1., 9.)));
        count.fetch_add(1, Ordering::SeqCst);
        context.format_builtin()
    });
    let heatmap = |values: [f64; 2]| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("column", ["a", "b"])?,
            CategoryValues::new("row", ["r", "r"])?,
            NumericValues::new("color", values),
        )
        .size(640, 420)
        .color_label_format(format.clone()))
    };
    let frames = Frames::from_figures([
        (heatmap([1., 4.])?, JAN),
        (heatmap([9., 4.])?.title("B"), FEB),
    ])?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let preparations = || crate::plots::shared_x::AXIS_PREPARATIONS.with(std::cell::Cell::get);
    let before = preparations();
    let rendered = frames.render()?;
    assert_eq!(preparations() - before, 2);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    // Both cells occupy the interior of the panel at one and three quarters.
    // Read the frozen RGBA bytes, including the common observation at 4.
    let colors = |frame: &TimedOutput| -> Result<_> {
        let pixels = frame.output().pixels()?;
        let panel = projection(frame, PanelPath::root()).panel_box();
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
    let [low, middle] = colors(&rendered[0])?;
    let [high, same] = colors(&rendered[1])?;
    assert_eq!(middle, same);
    assert_ne!(low, high);
    assert_ne!(middle, low);
    assert_ne!(middle, high);
    let frozen = Frames::from_outputs(rendered.clone()).render()?;
    assert_eq!(preparations() - before, 2);
    for (a, b) in frozen.iter().zip(&rendered) {
        assert!(std::ptr::eq(a.output().scene(), b.output().scene()));
        assert_eq!(a.duration(), b.duration());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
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
    assert_eq!(calls.load(Ordering::SeqCst), 2);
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
            crate::scales::ColorChannel::numeric(NumericValues::new("color", [0., 1.])).unit(unit),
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
    assert_eq!(swapped[0].duration(), JAN);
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
