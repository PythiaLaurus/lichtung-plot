use lichtung_plot::{
    coordinates::{Axis, AxisInterval, AxisOptions, AxisRef, AxisTick, MajorTicks, TickGeneration},
    layout::{GridCellState, LayoutNode, LayoutReport, LayoutRole, PaintRole, PanelPath, RectRef},
    output::Format,
    Canvas, Result, Text, TextTarget,
};

fn rulers(report: &LayoutReport) -> &[LayoutNode] {
    report
        .nodes()
        .iter()
        .flat_map(LayoutNode::children)
        .find(|n| n.role() == LayoutRole::Grid)
        .unwrap()
        .children()
}

#[test]
fn independent_spines_project_raw_values_and_place_text_outward() -> Result<()> {
    let range = (0., 10.);
    for (axis, reversed) in [
        (Axis::bottom(range)?, false),
        (Axis::top(range)?, true),
        (Axis::left(range)?, false),
        (Axis::right(range)?, true),
    ] {
        let horizontal = axis.side().is_horizontal();
        let axis = axis
            .major(MajorTicks::exact([
                AxisTick::new(0., "zero"),
                AxisTick::new(2., "two"),
                AxisTick::new(10., "ten"),
            ]))
            .options(AxisOptions::new().reversed(reversed).label("Time"));
        assert_eq!(axis.get_options().window, Some(range));
        let out = Canvas::grid(1, 1)?.panel(0, 0, &axis)?.render()?;
        let report = out.layout_report()?;
        let panel = &rulers(report)[0];
        assert_eq!(panel.role(), LayoutRole::AxisPanel);
        let spine = panel.children()[0].allocated();
        let (start, span, normal, coordinate) = if horizontal {
            (spine.left(), spine.width(), spine.top(), AxisRef::X)
        } else {
            (spine.top(), spine.height(), spine.left(), AxisRef::Y)
        };
        let svg = out.encode(Format::svg().preserve_text(true))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let ticks: Vec<_> = doc
            .descendants()
            .filter_map(|n| n.attribute("points"))
            .filter_map(|s| {
                let mut values = s.split([',', ' ']).map(|v| v.parse::<f64>().unwrap());
                let [x, y, u, v] = std::array::from_fn(|_| values.next().unwrap());
                if horizontal {
                    (x.to_bits() == u.to_bits()).then_some(x)
                } else {
                    (y.to_bits() == v.to_bits()).then_some(y)
                }
            })
            .collect();
        assert_eq!(ticks.len(), 3);
        for (pixel, fraction) in ticks.iter().zip([0., 0.2, 1.]) {
            let f = if horizontal == reversed {
                1. - fraction
            } else {
                fraction
            };
            assert!((pixel - (start + f * span)).abs() <= 1. / 1024.);
        }
        let title = TextTarget::axis_title(coordinate.clone());
        assert!(out.text_metrics(title.clone()).is_err());
        let bounds = |target| {
            out.text_metrics_in(panel.owner(), target)
                .unwrap()
                .page_ink_bounds()
                .unwrap()
        };
        let distance = |target| {
            let rect = bounds(target);
            let d = if horizontal {
                rect.top() + rect.height() / 2. - normal
            } else {
                normal - rect.left() - rect.width() / 2.
            };
            if reversed {
                -d
            } else {
                d
            }
        };
        let tick = distance(TextTarget::tick_label(coordinate, 1));
        assert!(tick > 0. && distance(title) > tick);
    }
    Ok(())
}

#[test]
fn named_axis_freezes_its_real_span_labels_and_callback_owner() -> Result<()> {
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let generated = Axis::top((0., 10.))?.options(AxisOptions::new().generation(
        TickGeneration::function(move |ctx| {
            assert_eq!(ctx.owner().canvas_cell(), Some((1, 0)));
            assert_eq!(ctx.axis(), AxisRef::X);
            assert_eq!(ctx.domain().data_limits(), Some((0., 10.)));
            recorded.lock().unwrap().push(ctx.span());
            Ok(vec![0., 2., 10.].into())
        }),
    ));
    let rich = Axis::bottom((0., 10.))?
        .options(AxisOptions::new().label("Time\n(seconds)"))
        .major(MajorTicks::exact([(
            2.,
            Text::math("x^2").alt_text("square"),
        )]));
    let mut page = Canvas::grid(2, 2)?
        .panel_span(0, 0, 1, 2, rich)?
        .name_panel(0, 0, "time")?
        .panel(1, 0, generated)?
        .size(720, 260);
    let too_short = page.clone().size(720, 90).render().unwrap_err().to_string();
    assert!(too_short.contains("AxisBottom"), "{too_short}");
    let out = page.render()?;
    let count = calls.lock().unwrap().len();
    let panel = PanelPath::from("time");
    let report = out.layout_report()?;
    let span = rulers(report)[1].children()[0].allocated().width();
    assert!(calls.lock().unwrap().contains(&span));
    assert_eq!(report.grid_cells()[1].state(), GridCellState::Covered);
    assert_eq!(
        report
            .paint_order()
            .iter()
            .filter(|b| b.role() == PaintRole::Axes)
            .count(),
        2
    );
    let target = TextTarget::axis_title(AxisRef::X);
    assert_eq!(out.text_metrics_in(&panel, target.clone())?.line_count(), 2);
    for cell in [(0, 1), (1, 0)] {
        assert!(out
            .text_metrics_in(&PanelPath::from(cell), target.clone())
            .is_err());
    }
    assert!(
        out.text_outline_in(&panel, TextTarget::tick_label(AxisRef::X, 0))?
            .filled_area()
            > 0.
    );
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&svg)
        .unwrap()
        .contains("aria-label=\"square\""));
    assert!(page.get_recipe().unwrap_err().to_string().contains("Axis"));
    let bad = Axis::left((0., 1.))?.major(MajorTicks::exact([AxisTick::new(2., "outside")]));
    assert!(page.place_panel_named("time", bad, true).is_err());
    let gap = Axis::right((0., 10.))?
        .options(AxisOptions::new().breaks([AxisInterval::open(4., 6.)?])?)
        .major(MajorTicks::exact([AxisTick::new(5., "gap")]));
    assert!(page.place_panel_named("time", gap, true).is_err());
    assert_eq!(
        page.layout_report()?.rect(&RectRef::panel("time"))?,
        report.rect(&RectRef::panel("time"))?
    );
    page.place_panel_named("time", Axis::right((0., 1.))?, true)?;
    let replaced = page.render()?;
    assert!(replaced.text_metrics_in(&panel, target).is_err());
    assert!(replaced
        .text_metrics_in(&panel, TextTarget::tick_label(AxisRef::Y, 0))
        .is_ok());
    let before = calls.lock().unwrap().len();
    assert!(before > count && count > 0);
    assert_eq!(out.encode(Format::svg().preserve_text(true))?, svg);
    out.encode(Format::png())?;
    assert_eq!(calls.lock().unwrap().len(), before);
    Ok(())
}
