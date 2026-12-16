use lichtung_plot::{
    coordinates::Inverse2D,
    elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot},
    formatting::NumericLabels,
    guides::{LegendContent, LegendGroup, LegendSymbol},
    layout::{InkExtent, LayoutRect, PaintRole, PanelPath, Rect, RectRef},
    output::Format,
    plots::HistogramInput,
    scales::AlphaMapping,
    AxisWindow2D, Canvas, Color, InsetOptions, NumericFormat, NumericValues, Plot,
};
use std::sync::{Arc, Mutex};

fn line(
    x: impl IntoIterator<Item = f64>,
    y: impl IntoIterator<Item = f64>,
) -> Plot<lichtung_plot::kind::Line> {
    Plot::line(NumericValues::new("x", x), NumericValues::new("y", y))
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 2.0 / 1024.0
}

fn same_rect(left: Rect, right: Rect) -> bool {
    close(left.left(), right.left())
        && close(left.top(), right.top())
        && close(left.width(), right.width())
        && close(left.height(), right.height())
}

#[test]
fn standalone_inset_matches_exact_geometry_projection_and_picking() -> lichtung_plot::Result<()> {
    let main = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(640, 480);
    let child = line([0., 1., 2.], [10., 20., 10.])
        .x_limits(0., 2.)
        .y_limits(0., 40.);
    let parent = main
        .clone()
        .inset(child, LayoutRect::fraction(0.5, 0.1, 0.4, 0.4)?)?;
    let plain = main.render()?;
    let frame = parent.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let parent_area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(same_rect(
        parent_area,
        plain
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?
    ));
    assert_eq!((out.width(), out.height()), (plain.width(), plain.height()));

    let child_path = PanelPath::root().inset(0);
    let child_panel = report.rect(&RectRef::panel(child_path.clone()))?;
    let expected = Rect::new(
        parent_area.left() + parent_area.width() * 0.5,
        parent_area.top() + parent_area.height() * 0.1,
        parent_area.width() * 0.4,
        parent_area.height() * 0.4,
    )?;
    assert!(same_rect(child_panel, expected));

    let child_area = report.rect(&RectRef::plot_area(child_path.clone()))?;
    let projected = frame.project_in(&child_path, (1.0, 20.0))?.unwrap();
    assert!(close(
        projected.0,
        child_area.left() + child_area.width() * 0.5
    ));
    assert!(close(
        projected.1,
        child_area.top() + child_area.height() * 0.5
    ));
    match frame.unproject_in(&child_path, projected)? {
        Inverse2D::Unique(point) => {
            let point = point.as_numeric().expect("numeric child inverse");
            assert!(close(point[0], 1.0));
            assert!(close(point[1], 20.0));
        }
        other => panic!("expected unique child inverse, got {other:?}"),
    }
    let hits = frame.hit_test_with_radius(projected, 8.0)?;
    assert_eq!(hits[0].panel(), &child_path);
    Ok(())
}

#[test]
fn composed_inset_keeps_nested_owner_paths_and_scientific_results() -> lichtung_plot::Result<()> {
    let main = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(1200, 900);
    let grand = line([0., 1.], [0., 2.]).x_limits(0., 1.).y_limits(0., 2.);
    let child = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "value",
        [1., 2., 3., 4.],
    )))
    .inset(grand, LayoutRect::fraction(0.25, 0.25, 0.5, 0.5)?)?;
    let parent = main.inset(child, LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?)?;
    let inner = Canvas::grid(1, 1)?.panel(0, 0, &parent)?;
    let canvas = Canvas::grid(1, 1)?.subgrid(0, 0, inner)?.size(1500, 1100);
    let rendered = canvas.render_with_results()?;
    let report = rendered.output().layout_report()?;
    let parent_path = PanelPath::root().panel(0, 0).panel(0, 0);
    let parent_area = report.rect(&RectRef::plot_area(&parent_path))?;
    let child_path = parent_path.inset(0);
    let child_layer = canvas.element_ref(
        ElementQuery::root()
            .panel(child_path.clone())
            .slot(LayerSlot::Primary),
    )?;
    let grand_path = child_path.clone().inset(0);
    let child_panel = report.rect(&RectRef::panel(child_path.clone()))?;
    let expected_child = Rect::new(
        parent_area.left() + parent_area.width() * 0.1,
        parent_area.top() + parent_area.height() * 0.1,
        parent_area.width() * 0.8,
        parent_area.height() * 0.8,
    )?;
    assert!(same_rect(child_panel, expected_child));

    let child_area = report.rect(&RectRef::plot_area(child_path.clone()))?;
    let grand_panel = report.rect(&RectRef::panel(grand_path.clone()))?;
    let expected_grand = Rect::new(
        child_area.left() + child_area.width() * 0.25,
        child_area.top() + child_area.height() * 0.25,
        child_area.width() * 0.5,
        child_area.height() * 0.5,
    )?;
    assert!(same_rect(grand_panel, expected_grand));
    let grand_area = report.rect(&RectRef::plot_area(&grand_path))?;
    assert!(grand_area.left() >= grand_panel.left());
    assert!(grand_area.top() >= grand_panel.top());
    assert!(
        grand_area.left() + grand_area.width() <= grand_panel.left() + grand_panel.width() + 1e-6
    );
    assert!(
        grand_area.top() + grand_area.height() <= grand_panel.top() + grand_panel.height() + 1e-6
    );
    assert_eq!(rendered.results().len(), 1);
    assert_eq!(rendered.results()[0].layers()[0], child_layer);
    assert_eq!(rendered.results()[0].layers()[0].panel(), &child_path);
    Ok(())
}

#[test]
fn inset_mount_identity_is_independent_and_stale_checked() -> lichtung_plot::Result<()> {
    let child = Plot::scatter(
        NumericValues::new("x", [2., 7., 12.]),
        NumericValues::new("y", [0., 5., 10.]),
    )
    .x_limits(0., 20.)
    .y_limits(0., 20.);
    let host = line([0., 10., 20.], [0., 10., 20.])
        .x_limits(0., 20.)
        .y_limits(0., 20.)
        .size(900, 700)
        .inset(&child, LayoutRect::fraction(0.1, 0.1, 0.5, 0.5)?)?;
    let canvas = Canvas::grid(1, 2)?
        .size(1600, 700)
        .panel(0, 0, &host)?
        .panel(0, 1, &host)?;
    let p0 = PanelPath::root().panel(0, 0).inset(0);
    let p1 = PanelPath::root().panel(0, 1).inset(0);
    let query = |panel: PanelPath| ElementQuery::root().panel(panel).slot(LayerSlot::Primary);
    let r0 = canvas.element_ref(query(p0.clone()))?;
    let r1 = canvas.element_ref(query(p1.clone()))?;
    assert_ne!(r0, r1);
    let pts0 = canvas.element_ref(ElementQuery::children(&r0).role(ElementRole::Point))?;
    let pts1 = canvas.element_ref(ElementQuery::children(&r1).role(ElementRole::Point))?;
    let edited = canvas
        .clone()
        .edit_elements([pts0.clone()], [ElementEdit::point_size(9.)?])?;
    assert_eq!(edited.element_properties(&pts0)?.point_size()?, Some(9.));
    assert_eq!(edited.element_properties(&pts1)?.point_size()?, None);
    assert!(!edited.data_roles_at(&pts0)?.is_empty());
    let frame = edited.render_for_picking()?;
    let hit = frame.project_in(&p0, (7., 5.))?.unwrap();
    assert!(frame
        .hit_test_with_radius(hit, 20.)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.declaration()) == Some(&pts0)));
    assert!(!frame.output().drawn_element(&pts0)?.is_empty());
    let replaced = canvas.clone().set_panel(0, 0, &host)?;
    assert!(replaced.element_info(&r0).is_err());
    Ok(())
}

#[test]
fn inset_numeric_owners_follow_each_mounted_occurrence() -> lichtung_plot::Result<()> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let format = NumericFormat::default().set_function(move |context| {
        assert!(!context.owner().is_shared());
        assert_eq!(context.owner().canvas_cell(), None);
        let mut log = log.lock().expect("owner log");
        let index = log.len();
        log.push((context.owner().is_shared(), context.owner().canvas_cell()));
        Ok(NumericLabels::new(vec![
            format!("insetLow{index}"),
            format!("insetHigh{index}"),
        ]))
    });
    let alpha = LegendGroup::alpha(
        AlphaMapping::Linear {
            domain: [1., 9.],
            range: [0.1, 0.9],
        },
        LegendSymbol::line(Color::rgb(70, 1, 103)),
    )?
    .examples([1., 9.])?
    .format(format);
    let base = Plot::scatter(
        NumericValues::new("x", [1., 3.]),
        NumericValues::new("y", [0., 1.]),
    )
    .x_limits(0., 4.)
    .y_limits(0., 1.);
    let grandchild = base.clone().legend_content(LegendContent::append(alpha)?);
    let child = base
        .clone()
        .inset(&grandchild, LayoutRect::fraction(0.05, 0.05, 0.9, 0.9)?)?;
    let parent = base
        .clone()
        .inset(&child, LayoutRect::fraction(0.02, 0.05, 0.46, 0.9)?)?
        .inset(&child, LayoutRect::fraction(0.52, 0.05, 0.46, 0.9)?)?
        .size(1800, 1100);
    let output = parent.render()?;
    assert_eq!(
        *seen.lock().expect("owner log"),
        [(false, None), (false, None)]
    );
    let svg = output.encode(Format::svg().preserve_text(true))?;
    let xml = std::str::from_utf8(&svg).expect("utf8 svg");
    for index in 0..2 {
        assert_eq!(xml.matches(&format!("insetHigh{index}")).count(), 1);
    }
    Ok(())
}

#[test]
fn inset_source_windows_and_connectors_follow_actual_projections() -> lichtung_plot::Result<()> {
    let parent = line([0., 10., 20., 30.], [0., 5., 15., 20.])
        .x_limits(0., 30.)
        .y_limits(0., 20.)
        .size(900, 600);
    let child = Plot::scatter(
        NumericValues::new("x", [8., 14., 22.]),
        NumericValues::new("y", [4., 9., 16.]),
    );
    let rect = LayoutRect::fraction(0.62, 0.08, 0.33, 0.32)?;
    let child_path = PanelPath::root().inset(0);
    let within = |a: f64, b: f64| (a - b).abs() < 1.0;

    let plain = parent.clone().inset(&child, rect)?.render()?;
    let plain_report = plain.layout_report()?;
    assert!(plain_report
        .paint_order()
        .iter()
        .all(|batch| batch.role() != PaintRole::Annotation));
    let plain_child_area = plain_report.rect(&RectRef::plot_area(&child_path))?;

    let frame = parent
        .clone()
        .inset_with(&child, rect, InsetOptions::default().connectors(true))?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let child_area = report.rect(&RectRef::plot_area(&child_path))?;
    let child_outer = report.rect(&RectRef::panel(&child_path))?;
    assert_eq!(child_area, plain_child_area);
    let inverse = |x: f64, y: f64| -> Option<[f64; 2]> {
        match frame.unproject_in(&child_path, (x, y)).ok()? {
            Inverse2D::Unique(point) => point.as_numeric(),
            _ => None,
        }
    };
    let mid_x = child_area.left() + child_area.width() * 0.5;
    let mid_y = child_area.top() + child_area.height() * 0.5;
    let x_low = inverse(child_area.left(), mid_y).unwrap()[0];
    let x_high = inverse(child_area.left() + child_area.width(), mid_y).unwrap()[0];
    let y_high = inverse(mid_x, child_area.top()).unwrap()[1];
    let y_low = inverse(mid_x, child_area.top() + child_area.height()).unwrap()[1];
    assert!(x_low < 8.0 && x_high > 22.0 && y_low < 4.0 && y_high > 16.0);
    let root = PanelPath::root();
    let source_tl = frame.project_in(&root, (x_low, y_high))?.unwrap();
    let source_br = frame.project_in(&root, (x_high, y_low))?.unwrap();
    let batch = report
        .paint_order()
        .iter()
        .position(|batch| batch.role() == PaintRole::Annotation)
        .expect("auto source annotation");
    assert!(
        batch
            < report
                .paint_order()
                .iter()
                .position(|batch| batch.owner() == &child_path)
                .expect("child paint")
    );
    let InkExtent::Bounds(ink) = report.paint_order()[batch].ink() else {
        panic!("frame ink must have reliable bounds");
    };
    assert!(within(ink.left(), source_tl.0.min(child_outer.left())));
    assert!(within(ink.top(), source_tl.1.min(child_outer.top())));
    assert!(within(
        ink.left() + ink.width(),
        source_br.0.max(child_outer.left() + child_outer.width())
    ));
    assert!(within(
        ink.top() + ink.height(),
        source_br.1.max(child_outer.top() + child_outer.height())
    ));

    let explicit = parent
        .clone()
        .inset_with(
            &child,
            rect,
            InsetOptions::default().source_window(AxisWindow2D::new((10., 20.), (5., 15.))?),
        )?
        .render_for_picking()?;
    let report = explicit.output().layout_report()?;
    assert_eq!(
        report.rect(&RectRef::plot_area(&root))?,
        plain_report.rect(&RectRef::plot_area(&root))?
    );
    let top_left = explicit.project_in(&root, (10., 15.))?.unwrap();
    let bottom_right = explicit.project_in(&root, (20., 5.))?.unwrap();
    let batch = report
        .paint_order()
        .iter()
        .find(|batch| batch.role() == PaintRole::Annotation)
        .cloned()
        .expect("explicit source annotation");
    let InkExtent::Bounds(ink) = batch.ink() else {
        panic!("explicit frame ink must have reliable bounds");
    };
    assert!(within(ink.left(), top_left.0));
    assert!(within(ink.top(), top_left.1));
    assert!(within(ink.left() + ink.width(), bottom_right.0));
    assert!(within(ink.top() + ink.height(), bottom_right.1));
    Ok(())
}
