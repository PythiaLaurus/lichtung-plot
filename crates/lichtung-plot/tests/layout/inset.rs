use lichtung_plot::{
    coordinates::Inverse2D,
    layout::{LayoutRect, PanelPath, Rect, RectRef},
    plots::HistogramInput,
    Canvas, NumericValues, Plot,
};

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
    assert_eq!(rendered.results()[0].layers()[0].panel(), &child_path);
    Ok(())
}
