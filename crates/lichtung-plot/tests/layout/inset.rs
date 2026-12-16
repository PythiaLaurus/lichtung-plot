use lichtung_plot::{
    coordinates::{AxisRef, Inverse2D},
    layout::{FacetSpec, LayoutRect, PanelPath, Rect, RectRef},
    output::Format,
    plots::HistogramInput,
    recipe::PlotRecipeScope,
    Canvas, CategoryValues, Color, NumericValues, Plot, TextTarget, Theme,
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

fn selectable(out: &lichtung_plot::Output) -> String {
    String::from_utf8(
        out.encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

fn expect_error<T>(result: lichtung_plot::Result<T>) -> lichtung_plot::Error {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected an explicit error"),
    }
}

fn contains_color(svg: &str, color: Color) -> bool {
    let (red, green, blue) = (color.red(), color.green(), color.blue());
    svg.contains(&format!("#{red:02x}{green:02x}{blue:02x}"))
        || svg.contains(&format!("rgb({red},{green},{blue})"))
        || svg.contains(&format!("rgb({red}, {green}, {blue})"))
}

fn standalone_geometry() -> lichtung_plot::Result<()> {
    let main = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(640, 480);
    let child = line([0., 1., 2.], [10., 20., 10.])
        .x_limits(0., 2.)
        .y_limits(0., 40.)
        .size(2000, 1500)
        .title("Detail");
    let changed = child.clone().title("Changed");
    let rect = LayoutRect::fraction(0.5, 0.1, 0.4, 0.4)?;
    let parent = main
        .clone()
        .inset(&child, rect)?
        .theme(Theme::publication());
    let plain = main.render()?;
    let frame = parent.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let plain_report = plain.layout_report()?;
    assert_eq!((out.width(), out.height()), (plain.width(), plain.height()));
    let parent_area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let plain_area = plain_report.rect(&RectRef::plot_area(PanelPath::root()))?;
    assert_eq!(parent_area, plain_area);

    let child_path = PanelPath::root().inset(0);
    let child_panel = report.rect(&RectRef::panel(child_path.clone()))?;
    let child_area = report.rect(&RectRef::plot_area(child_path.clone()))?;
    assert!(close(
        child_panel.left(),
        parent_area.left() + parent_area.width() * 0.5
    ));
    assert!(close(
        child_panel.top(),
        parent_area.top() + parent_area.height() * 0.1
    ));
    assert!(close(child_panel.width(), parent_area.width() * 0.4));
    assert!(close(child_panel.height(), parent_area.height() * 0.4));
    assert!(child_area.left() >= child_panel.left());
    assert!(child_area.top() >= child_panel.top());
    assert!(
        child_area.left() + child_area.width() <= child_panel.left() + child_panel.width() + 1e-6
    );
    assert!(
        child_area.top() + child_area.height() <= child_panel.top() + child_panel.height() + 1e-6
    );

    let child_point = frame.project_in(&child_path, (1.0, 20.0))?.unwrap();
    assert!(
        child_point.0 >= child_area.left()
            && child_point.0 <= child_area.left() + child_area.width()
    );
    assert!(
        child_point.1 >= child_area.top()
            && child_point.1 <= child_area.top() + child_area.height()
    );
    assert!(matches!(
        frame.unproject_in(&child_path, child_point)?,
        Inverse2D::Unique(_)
    ));
    let parent_point = frame.project_in(&PanelPath::root(), (1.0, 20.0))?.unwrap();
    assert!((parent_point.0 - child_point.0).abs() > 1.0);
    assert!(out
        .text_metrics_in(&child_path, TextTarget::title())
        .is_ok());
    assert!(out
        .text_metrics_in(&child_path, TextTarget::tick_label(AxisRef::X, 0))
        .is_ok());
    assert!(out
        .text_metrics_in(&PanelPath::root(), TextTarget::tick_label(AxisRef::X, 0))
        .is_ok());
    let hits = frame.hit_test_with_radius(child_point, 8.0)?;
    assert!(hits.iter().any(|hit| hit.panel() == &child_path));

    let batches: Vec<_> = report
        .paint_order()
        .iter()
        .filter(|batch| batch.owner() == &child_path)
        .collect();
    assert!(!batches.is_empty());
    assert!(batches.iter().any(|batch| batch
        .clips()
        .iter()
        .any(|clip| same_rect(*clip, child_panel))));
    let child_first = report
        .paint_order()
        .iter()
        .position(|b| b.owner() == &child_path)
        .unwrap();
    let parent_last = report
        .paint_order()
        .iter()
        .rposition(|b| b.owner() == &PanelPath::root())
        .unwrap();
    assert!(
        child_first > parent_last,
        "inset paints after its parent content"
    );

    let svg = selectable(out);
    assert!(svg.contains("Detail"));
    assert!(!svg.contains("Changed"));
    let _ = changed;
    Ok(())
}

fn theme_chain() -> lichtung_plot::Result<()> {
    let (nature, science, chi) = (Theme::nature(), Theme::science(), Theme::chi());
    let nature_ink = nature.typography().get_axes().get_tick_label().get_color();
    let science_ink = science.typography().get_axes().get_tick_label().get_color();
    let chi_ink = chi.typography().get_axes().get_tick_label().get_color();
    assert_ne!(nature_ink, science_ink);
    assert_ne!(nature_ink, chi_ink);
    assert_ne!(science_ink, chi_ink);

    let inherited = line([0., 1., 2.], [0., 1., 0.])
        .x_limits(0., 2.)
        .y_limits(0., 2.)
        .default_theme(chi);
    let explicit = line([0., 1., 2.], [0., 1., 0.])
        .x_limits(0., 2.)
        .y_limits(0., 2.)
        .theme(science);
    let parent = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(1000, 800)
        .default_theme(nature)
        .inset(&inherited, LayoutRect::fraction(0.05, 0.05, 0.35, 0.35)?)?
        .inset(&explicit, LayoutRect::fraction(0.55, 0.55, 0.35, 0.35)?)?;
    let out = parent.render()?;
    let svg = selectable(&out);
    assert!(contains_color(&svg, nature_ink));
    assert!(contains_color(&svg, science_ink));
    assert!(!contains_color(&svg, chi_ink));
    let report = out.layout_report()?;
    assert!(report
        .rect(&RectRef::plot_area(PanelPath::root().inset(0)))
        .is_ok());
    assert!(report
        .rect(&RectRef::plot_area(PanelPath::root().inset(1)))
        .is_ok());
    Ok(())
}

fn canvas_nested_recursive() -> lichtung_plot::Result<()> {
    let main = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(1400, 1000);
    let plain_inner = Canvas::grid(1, 1)?.panel(0, 0, main.clone())?;
    let plain = Canvas::grid(1, 1)?
        .subgrid(0, 0, plain_inner)?
        .size(1500, 1100)
        .render()?;
    let plain_report = plain.layout_report()?;
    let parent_path = PanelPath::root().panel(0, 0).panel(0, 0);
    let plain_area = plain_report.rect(&RectRef::plot_area(&parent_path))?;

    let grand = line([0., 1.], [0., 2.]).x_limits(0., 1.).y_limits(0., 2.);
    let detail = line([0., 1., 2.], [10., 20., 10.])
        .x_limits(0., 2.)
        .y_limits(0., 40.)
        .inset(grand, LayoutRect::fraction(0.25, 0.25, 0.5, 0.5)?)?;
    let parent = main.inset(&detail, LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?)?;
    let inner = Canvas::grid(1, 1)?.panel(0, 0, &parent)?;
    let nested = Canvas::grid(1, 1)?.subgrid(0, 0, inner)?.size(1500, 1100);
    let frame = nested.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    assert_eq!(report.rect(&RectRef::plot_area(&parent_path))?, plain_area);
    let parent_area = report.rect(&RectRef::plot_area(&parent_path))?;
    let child_path = parent_path.clone().inset(0);
    let grand_path = child_path.clone().inset(0);
    let child_panel = report.rect(&RectRef::panel(child_path.clone()))?;
    let child_area = report.rect(&RectRef::plot_area(child_path.clone()))?;
    assert!(close(
        child_panel.left(),
        parent_area.left() + parent_area.width() * 0.1
    ));
    assert!(close(
        child_panel.top(),
        parent_area.top() + parent_area.height() * 0.1
    ));
    let grand_panel = report.rect(&RectRef::panel(grand_path.clone()))?;
    let grand_area = report.rect(&RectRef::plot_area(grand_path.clone()))?;
    assert!(close(
        grand_panel.left(),
        child_area.left() + child_area.width() * 0.25
    ));
    assert!(close(
        grand_panel.top(),
        child_area.top() + child_area.height() * 0.25
    ));
    assert!(grand_area.left() >= grand_panel.left());
    let point = frame.project_in(&child_path, (0.2, 12.0))?.unwrap();
    assert!(point.0 >= child_area.left() && point.0 <= child_area.left() + child_area.width());
    let hits = frame.hit_test_with_radius(point, 4.0)?;
    assert!(hits.iter().any(|hit| hit.panel() == &child_path));
    assert!(out
        .text_metrics_in(&child_path, TextTarget::tick_label(AxisRef::X, 0))
        .is_ok());
    assert!(out
        .text_metrics_in(&grand_path, TextTarget::tick_label(AxisRef::Y, 0))
        .is_ok());
    assert!(frame.project_in(&grand_path, (0.5, 1.0))?.is_some());
    Ok(())
}

fn pixels_results_rejections() -> lichtung_plot::Result<()> {
    let main = line([0., 10., 20., 30.], [0., 10., 20., 30.])
        .x_limits(0., 30.)
        .y_limits(0., 30.)
        .size(900, 700);
    let child = Plot::histogram(HistogramInput::samples(NumericValues::new(
        "value",
        [1., 2., 3., 4.],
    )));
    let fraction = LayoutRect::fraction(0.5, 0.1, 0.4, 0.4)?;
    let pixels = LayoutRect::pixels(30., 30., 400., 300.)?;
    let parent = main.clone().inset(child.clone(), pixels)?;
    let out = parent.render_with_results()?;
    let report = out.output().layout_report()?;
    let parent_area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let child_path = PanelPath::root().inset(0);
    let child_panel = report.rect(&RectRef::panel(child_path.clone()))?;
    assert!(close(child_panel.left(), parent_area.left() + 30.0));
    assert!(close(child_panel.top(), parent_area.top() + 30.0));
    assert!(close(child_panel.width(), 400.0));
    assert!(close(child_panel.height(), 300.0));
    assert_eq!(out.results().len(), 1);
    assert_eq!(out.results()[0].layers()[0].panel(), &child_path);

    let snapshot = main.clone().inset(child.clone(), fraction)?;
    let full = expect_error(snapshot.clone().get_recipe()).to_string();
    let style = expect_error(snapshot.get_recipe_with_scope(PlotRecipeScope::Style)).to_string();
    assert!(full.to_lowercase().contains("inset"));
    assert!(style.to_lowercase().contains("inset"));
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, snapshot)?.size(900, 700);
    let canvas_error = expect_error(canvas.get_recipe()).to_string().to_lowercase();
    assert!(canvas_error.contains("inset"));

    let group = CategoryValues::new("g", ["a", "a", "a", "a"])?;
    let faceted = child.clone().facet(FacetSpec::column(group.clone()));
    let child_error = expect_error(main.clone().inset(faceted, fraction)).to_string();
    assert!(child_error.to_lowercase().contains("inset"));
    let faceted_parent = main.clone().facet(FacetSpec::column(group));
    let parent_error = expect_error(faceted_parent.inset(child.clone(), fraction)).to_string();
    assert!(parent_error.to_lowercase().contains("inset"));
    let late_facet = main
        .clone()
        .inset(child, fraction)?
        .facet(FacetSpec::column(CategoryValues::new(
            "g",
            ["a", "a", "a", "a"],
        )?));
    let late_error = expect_error(late_facet.preflight())
        .to_string()
        .to_lowercase();
    assert!(late_error.contains("inset"));
    Ok(())
}

#[test]
fn standalone_inset_foundation() -> lichtung_plot::Result<()> {
    standalone_geometry()?;
    theme_chain()
}

#[test]
fn composed_inset_foundation() -> lichtung_plot::Result<()> {
    canvas_nested_recursive()?;
    pixels_results_rejections()
}
