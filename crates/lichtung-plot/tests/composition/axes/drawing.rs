use super::{panel_tick_hit, rulers, tick_positions};
use lichtung_plot::{
    composition::Placement,
    coordinates::{
        Axis, AxisOptions, AxisRef, AxisScale, AxisSide, AxisTick, AxisValue, GridLines,
        MajorTicks, MinorTicks, SecondaryAxis, Ticks,
    },
    data::{KeyValues, RawKeyValues, TimeValues, Timestamp},
    elements::{Element, Path2D, ViewTarget},
    layout::{PaintRole, PanelPath, RectRef},
    output::Format,
    style::Paint,
    Canvas, CategoryValues, Color, Plot, Result, Text,
};

#[test]
fn drawing_single_axis_copies_scaled_positions_without_callback_replay() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let source = Plot::drawing()
        .axes([AxisRef::X])?
        .x_limits(1., 7.)
        .x_scale(AxisScale::function(
            move |x| {
                calls.fetch_add(1, Relaxed);
                Ok(x * x)
            },
            |s| Ok(s.sqrt()),
        ))
        .x_reversed(true)
        .x_ticks(vec![(3., Text::new("raw-three"))])
        .x_minor_ticks(MinorTicks::positions([5.])?);
    let x = Axis::from_panel((0, 0), AxisRef::X);
    let y = Axis::from_panel((0, 0), AxisRef::Y);
    let target = Plot::drawing().component(GridLines::major(&x))?;
    let frame = Canvas::grid(2, 2)?
        .size(1100, 560)
        .panel(0, 0, &source)?
        .panel(1, 0, &x)?
        .panel(0, 1, target)?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let spine = rulers(report)
        .iter()
        .find(|n| n.owner() == &PanelPath::from((1, 0)))
        .unwrap()
        .children()[0]
        .allocated();
    let hit = panel_tick_hit(
        &frame,
        (1, 0),
        (spine.left() + spine.width() * 5. / 6., spine.top() + 2.),
        1.,
    )?;
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(3.)));
    assert_eq!(hit.axis(), &AxisRef::X);
    let minor_hit = panel_tick_hit(
        &frame,
        (1, 0),
        (spine.left() + spine.width() * 0.5, spine.top() + 1.),
        1.,
    )?;
    assert!(minor_hit.is_minor());
    assert_eq!(minor_hit.value(), Some(&AxisValue::Numeric(5.)));
    let area = report.rect(&RectRef::plot_area((0, 1)))?;
    assert!(report
        .paint_order()
        .iter()
        .any(|b| b.owner() == &PanelPath::from((0, 1))
            && b.role() == PaintRole::Grid
            && b.clips().contains(&area)));
    let before = count.load(Relaxed);
    let frozen = out.compose([
        Placement::boxed(Ticks::major(&x), (10., 20., 480., 80.))?,
        Placement::boxed(Ticks::minor(&x), (10., 120., 480., 80.))?,
    ])?;
    let svg = frozen.output().encode(Format::svg().preserve_text(true))?;
    let xs = tick_positions(&svg, true);
    let &[major, minor] = xs.last_chunk().unwrap();
    assert!(
        (major - 400.).abs() < 0.01 && (minor - 240.).abs() < 0.01,
        "{xs:?}"
    );
    assert!(before > 0);
    assert_eq!(count.load(Relaxed), before);
    let error = out
        .compose([Placement::boxed(&y, (0., 0., 80., 250.))?])
        .err()
        .unwrap();
    assert!(error.to_string().contains("no declared primary axis"));
    Ok(())
}

#[test]
fn drawing_undeclared_and_hidden_axes_have_distinct_component_contracts() -> Result<()> {
    let a = Axis::from_panel(PanelPath::root(), AxisRef::X);
    let paper = Plot::drawing().x_limits(1., 2.);
    let error = paper.component(&a)?.render().unwrap_err();
    assert!(
        error.to_string().contains("no declared primary axis"),
        "{error}"
    );
    let hidden = Plot::drawing()
        .axes([AxisRef::X])?
        .x_limits(0., 1.)
        .x_tick_generation(lichtung_plot::coordinates::TickGeneration::function(|_| {
            panic!("hidden locator")
        }))
        .axis_in(
            ViewTarget::each(),
            AxisRef::X,
            AxisOptions::new().visible(false),
        )?;
    let paper = hidden.component(&a)?.render()?;
    assert!(tick_positions(&paper.encode(Format::svg())?, true).is_empty());
    Ok(())
}

#[test]
fn axisless_drawing_projects_into_the_body_below_its_title() -> Result<()> {
    let drawing = Plot::drawing().x_limits(11., 17.).y_limits(-2., 6.);
    let direct = drawing.clone().size(32, 16).render_for_picking()?;
    assert_eq!(direct.project((11., 6.))?, Some((0., 0.)));
    assert_eq!(direct.project((17., -2.))?, Some((32., 16.)));

    let titled = drawing.title("Observations").render_for_picking()?;
    let report = titled.output().layout_report()?;
    let body = report.rect(&RectRef::panel(PanelPath::root()))?;
    assert!(body.top() > 0.);
    assert_eq!(report.rect(&RectRef::plot_area(PanelPath::root()))?, body);
    assert_eq!(titled.project((11., 6.))?, Some((body.left(), body.top())));
    Ok(())
}

#[test]
fn axisless_drawing_honors_the_selected_root_theme() -> Result<()> {
    use lichtung_plot::{
        layout::{Insets, Length, Rect},
        Theme,
    };
    let padding = Insets::zero()
        .left(Length::px(39.)?)
        .top(Length::px(7.)?)
        .right(Length::px(5.)?)
        .bottom(Length::px(20.)?);
    let base = Theme::publication();
    let composition = base.composition().clone().root_padding(padding)?;
    let theme = base.customize().composition(composition).build()?;
    let captured = theme.with_context(Plot::drawing);
    for drawing in [
        Plot::drawing().theme(theme.clone()),
        Plot::drawing().default_theme(theme),
        captured.theme(Theme::nature()).theme(None),
    ] {
        let output = drawing.size(351, 219).render()?;
        assert_eq!(
            output
                .layout_report()?
                .rect(&RectRef::plot_area(PanelPath::root()))?,
            Rect::new(39., 7., 307., 192.)?
        );
    }
    Ok(())
}

#[test]
fn drawing_pixel_extent_is_not_a_secondary_domain() -> Result<()> {
    use lichtung_plot::coordinates::UnitTransform;

    let top = Axis::from_panel(PanelPath::root(), AxisRef::secondary(AxisSide::Top, 0));
    for secondary in [
        SecondaryAxis::independent(AxisSide::Top),
        SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(2., 10.)?)?,
    ] {
        let source = Plot::drawing().size(720, 380).secondary_axis(secondary)?;
        let error = source.clone().component(&top)?.render().unwrap_err();
        assert!(
            error.to_string().contains("no scientific domain"),
            "{error}"
        );
        let placement = Placement::boxed(&top, (10., 10., 480., 80.))?;
        let error = source
            .render()?
            .compose([placement])
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains("secondary axis top[0]") && error.contains("not projectable"),
            "{error}"
        );
        let out = source.x_limits(0., 10.).component(&top)?.render()?;
        assert!(!tick_positions(&out.encode(Format::svg())?, true).is_empty());
    }
    Ok(())
}

#[test]
fn drawing_secondary_only_grid_retains_hidden_declaration_indices() -> Result<()> {
    let second = AxisRef::secondary(AxisSide::Top, 1);
    let a = Axis::from_panel(PanelPath::root(), second.clone());
    let source = Plot::drawing()
        .size(640, 340)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .options(AxisOptions::new().limits(0., 1.)?.visible(false))?,
        )?
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top).options(
                AxisOptions::new()
                    .limits(0., 10.)?
                    .major(MajorTicks::exact([AxisTick::new(2., "calibrated")]))?,
            )?,
        )?
        .component(GridLines::major(&a))?;
    let out = source.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let copy = out.compose([Placement::boxed(&a, (10., 10., 480., 80.))?])?;
    let svg = copy.output().encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert_eq!(text.matches(">calibrated</text>").count(), 2);
    let doc = roxmltree::Document::parse(text).unwrap();
    let grid = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("grid"))
        .unwrap();
    let xs = tick_positions(&svg[grid.range()], true);
    assert_eq!(xs.len(), 1);
    assert!((xs[0] - area.left() - area.width() * 0.2).abs() < 0.01);
    let b = Axis::from_panel((0, 0), second.clone());
    let frame = Canvas::grid(1, 2)?
        .size(960, 420)
        .panel(0, 0, source)?
        .panel(0, 1, b)?
        .render_for_picking()?;
    let spine = rulers(frame.output().layout_report()?)
        .iter()
        .find(|n| n.owner() == &PanelPath::from((0, 1)))
        .unwrap()
        .children()[0]
        .allocated();
    let hit = panel_tick_hit(
        &frame,
        (0, 1),
        (spine.left() + 0.2 * spine.width(), spine.top() - 2.),
        1.,
    )?;
    assert_eq!(hit.axis(), &second);
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(2.)));
    Ok(())
}

#[test]
fn drawing_uses_trained_temporal_and_typed_category_axes() -> Result<()> {
    let base = 1_800_000_000_000_000_123_i128;
    let at = |delta: i128| Timestamp::from_unix_ns(base + delta);
    let cat = CategoryValues::new("y", ["red", "blue"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("y", [true.into(), 8.into()])?,
    ))?;
    let markers = Element::markers(
        TimeValues::unix_ns("t", [Some(base), Some(base + 10)])?,
        cat,
        Element::path(Path2D::circle(0., 0., 2.5)?).fill(Paint::solid(Color::rgb(200, 0, 0))),
    )?;
    let source = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(markers)?
        .x_ticks(vec![(at(2)?, Text::new("nano"))])
        .x_reversed(true);
    let x = Axis::from_panel((0, 0), AxisRef::X);
    let y = Axis::from_panel((0, 0), AxisRef::Y);
    let frame = Canvas::grid(2, 2)?
        .size(1150, 620)
        .panel(0, 0, source)?
        .panel(1, 0, &x)?
        .panel(0, 1, &y)?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let spine = |panel| {
        rulers(report)
            .iter()
            .find(|n| n.owner() == &PanelPath::from(panel))
            .unwrap()
            .children()[0]
            .allocated()
    };
    let h = spine((1, 0));
    let hit = panel_tick_hit(
        &frame,
        (1, 0),
        (h.left() + h.width() * 0.8, h.top() + 2.),
        1.,
    )?;
    assert_eq!(hit.value(), Some(&AxisValue::Instant(at(2)?)));
    let v = spine((0, 1));
    let hit = panel_tick_hit(
        &frame,
        (0, 1),
        (v.left() - 2., v.top() + v.height() * 0.75),
        1.,
    )?;
    assert_eq!(hit.category_key(), Some(&true.into()));
    let other = panel_tick_hit(
        &frame,
        (0, 1),
        (v.left() - 2., v.top() + v.height() * 0.25),
        1.,
    )?;
    assert_eq!(other.category_key(), Some(&8.into()));
    assert_eq!(other.axis(), &AxisRef::Y);
    let copy = frame.output().compose([
        Placement::boxed(&x, (0., 0., 480., 90.))?,
        Placement::boxed(&y, (10., 10., 90., 300.))?,
    ])?;
    let svg = copy.output().encode(Format::svg().preserve_text(true))?;
    assert_eq!(
        std::str::from_utf8(&svg)
            .unwrap()
            .matches(">nano</text>")
            .count(),
        3
    );
    Ok(())
}
