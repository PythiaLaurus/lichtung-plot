use lichtung_plot::{
    coordinates::{AxisInterval, AxisWindow2D, Inverse2D},
    data::SourceRows,
    elements::{ElementEdit, ElementQuery, ElementRole, LayerSlot},
    formatting::NumericLabels,
    guides::{LegendContent, LegendGroup, LegendSymbol},
    layout::{FacetEmpty, FacetSpec, InkExtent, LayoutRect, PaintRole, PanelPath, Rect, RectRef},
    output::Format,
    plots::HistogramInput,
    scales::AlphaMapping,
    stats::HistogramBins,
    Canvas, CategoryValues, Color, InsetOptions, NumericFormat, NumericValues, Plot,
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
        .show_markers(true)
        .source_rows(SourceRows::new([28, 14, 42])?)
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
    let hits = frame.hit_test(projected)?;
    assert_eq!(hits[0].panel(), &child_path);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [14]);
    assert_eq!(hits[0].element().unwrap().role(), ElementRole::Point);
    Ok(())
}

#[test]
fn inset_partition_keeps_empty_tracks_without_training_empty_cells() -> lichtung_plot::Result<()> {
    let split = FacetSpec::grid(
        CategoryValues::new("site", ["N", "S", "N", "S"])?,
        CategoryValues::new("trial", ["a", "b", "a", "b"])?,
    )?
    .empty(FacetEmpty::Keep);
    let values = NumericValues::new("v", [1., 101., 3., 103.]);
    let child = Plot::histogram(HistogramInput::samples(values))
        .bins(HistogramBins::Count(1))
        .source_rows(SourceRows::new([56, 12, 18, 4])?)
        .facet(split);
    let plot = line([0., 1.], [0., 1.])
        .size(1400, 1000)
        .inset(child, LayoutRect::fraction(0., 0., 1., 1.)?)?;
    let grid = PanelPath::root().inset(0);
    let hole = grid.clone().facet(("N", "b"));
    let frame = plot.render_for_picking()?;
    let report = frame.output().layout_report()?;
    report.rect(&RectRef::panel(&hole))?;
    assert!(frame.project_in(&hole, (2., 1.)).is_err());
    let south = grid.clone().facet(("S", "b"));
    let point = frame.project_in(&south, (102., 1.))?.unwrap();
    let hits = frame.hit_test(point)?;
    assert_eq!(hits[0].panel(), &south);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [12, 4]);
    let north = grid.facet(("N", "a"));
    let p = frame.project_in(&north, (2., 1.))?.unwrap();
    let hits = frame.hit_test(p)?;
    assert_eq!(hits[0].panel(), &north);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [56, 18]);
    Ok(())
}

#[test]
fn nested_insets_use_the_selected_producers_final_area() -> lichtung_plot::Result<()> {
    let rect = LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?;
    let split = FacetSpec::column(CategoryValues::new("site", ["A", "A", "B", "B"])?);
    let inner = line([0., 1.], [1., 2.]);
    let child = line([0., 1., 100., 101.], [1., 2., 1., 2.])
        .facet(split)
        .inset_with(&inner, rect, InsetOptions::default().facet("B"))?;
    let frame = inner
        .size(1500, 800)
        .inset(child, rect)?
        .render_for_picking()?;
    let grid = PanelPath::root().inset(0);
    let b = grid.clone().facet("B");
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area(&b))?;
    let nested = report.rect(&RectRef::panel(b.clone().inset(0)))?;
    assert!(same_rect(
        nested,
        Rect::new(
            area.left() + 0.1 * area.width(),
            area.top() + 0.1 * area.height(),
            0.8 * area.width(),
            0.8 * area.height()
        )?
    ));
    let path = b.clone().inset(0);
    let p = frame.project_in(&path, (0.5, 1.5))?.unwrap();
    assert_eq!(frame.hit_test(p)?[0].panel(), &path);
    let absent = grid.facet("A").inset(0);
    assert!(frame.project_in(&absent, (0., 1.)).is_err());
    // Both producers consume the shared domain, not just B's [100, 101].
    let mid = frame.project_in(&b, (50.5, 1.5))?.unwrap();
    assert!(close(mid.0, area.left() + area.width() * 0.5));
    Ok(())
}

#[test]
fn regional_inset_batch_uses_occupied_keys_and_one_original_slot() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ViewTarget;
    let a = NumericValues::new("a", [0., 1., 2.]);
    let b = NumericValues::new("b", [3., 5., 4.]);
    let grid = Plot::matrix(vec![a, b]).corner(true).size(1500, 1300);
    let native = PanelPath::root().matrix("a", "b");
    let masked = PanelPath::root().matrix("b", "a");
    let child = Plot::histogram(HistogramInput::samples(NumericValues::new("v", [1., 2.])));
    let rect = LayoutRect::fraction(0., 0., 1., 1.)?;
    let attach = |paths| {
        grid.clone()
            .inset_with(&child, rect, InsetOptions::default().target(paths))
    };
    assert!(attach(ViewTarget::members([native.clone(), masked])?).is_err());
    let plot = attach(ViewTarget::members([native.clone(), native.clone()])?)?;
    let run = plot.render_with_results()?;
    let path = native.clone().inset(0);
    assert_eq!(
        run.results().iter().filter(|r| r.panel() == &path).count(),
        1
    );
    let report = run.output().layout_report()?;
    assert!(same_rect(
        report.rect(&RectRef::plot_area(native))?,
        report.rect(&RectRef::panel(path))?
    ));
    Ok(())
}

#[test]
fn regional_inset_follows_the_drawing_but_retires_its_old_reference() -> lichtung_plot::Result<()> {
    use lichtung_plot::{data::PanelData, elements::ViewTarget, layout::MarginalRegion::Joint};
    let x = NumericValues::new("x", [0., 1., 2.]);
    let y = NumericValues::new("y", [2., 3., 1.]);
    let child = Plot::scatter(x.clone(), y.clone()).source_rows(SourceRows::new([60, 40, 80])?);
    let parent = Plot::marginal(x, y).size(920, 720);
    let rect = LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?;
    assert!(parent.clone().inset(&child, rect).is_err());
    let joint = PanelPath::root().marginal(Joint);
    let options = InsetOptions::default().target(ViewTarget::panel(joint.clone()));
    let plot = parent
        .inset_with(child, rect, options)?
        .joint(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)))?;
    let path = joint.inset(0);
    let query = ElementQuery::root().panel(path.clone());
    let old = plot.element_ref(query.clone())?;
    let rebound = plot.source_rows(SourceRows::new([6, 4, 8])?)?;
    assert!(rebound.element_info(&old).is_err());
    let new = rebound.element_ref(query)?;
    let frame = rebound.render_for_picking()?;
    let p = frame.project_in(&path, (1., 3.))?.unwrap();
    let hits = frame.hit_test(p)?;
    assert_eq!(hits[0].panel(), &path);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [40]);
    assert_ne!(old, new);
    Ok(())
}

#[test]
fn nested_composite_insets_keep_the_actual_mounted_owner() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::MarginalRegion::Joint;
    let x = NumericValues::new("x", [1., 2., 3.]);
    let y = NumericValues::new("y", [4., 5., 6.]);
    let points = Plot::scatter(x.clone(), y.clone()).source_rows(SourceRows::new([8, 6, 9])?);
    let matrix = Plot::matrix(vec![x.clone(), y.clone()]).lower(&points)?;
    let rect = LayoutRect::fraction(0.05, 0.05, 0.9, 0.9)?;
    let child = Plot::marginal(x, y).joint(points.inset(matrix, rect)?)?;
    let plot = line([0., 1.], [0., 1.])
        .inset(child, rect)?
        .size(1400, 1100);
    let outer = PanelPath::root().inset(0);
    assert!(plot.data_roles_in(&outer.clone().inset(0)).is_err());
    let path = outer.marginal(Joint).inset(0).matrix("x", "y");
    let layer = plot.element_ref(ElementQuery::root().panel(path.clone()))?;
    let frame = plot.render_for_picking()?;
    let p = frame.project_in(&path, (2., 5.))?.unwrap();
    let hit = &frame.hit_test(p)?[0];
    assert_eq!(hit.panel(), &path);
    assert_eq!(hit.source_rows().unwrap().as_slice(), [6]);
    let edited = plot.edit_elements([layer.row_id(6)], [ElementEdit::visible(false)])?;
    let after = edited.render_for_picking()?;
    let retained: Vec<_> = after
        .elements()
        .iter()
        .filter(|e| e.panel() == &path && e.role() == ElementRole::Point)
        .flat_map(|e| e.source_rows().unwrap().as_slice())
        .copied()
        .collect();
    assert_eq!(retained, [8, 9]);
    assert!(after.hit_test(p)?.iter().all(|hit| hit.panel() != &path));
    Ok(())
}

#[test]
fn composite_connectors_require_a_parent_window_even_with_a_joint() -> lichtung_plot::Result<()> {
    let x = NumericValues::new("x", [1., 2., 3.]);
    let y = NumericValues::new("y", [4., 5., 6.]);
    let matrix = Plot::matrix(vec![x.clone(), y.clone()]);
    let marginal = Plot::marginal(x, y);
    let parent = line([0., 10.], [0., 10.]).size(1200, 900);
    let rect = LayoutRect::pixels(500., 50., 950., 700.)?;
    for child in [matrix.erase(), marginal.erase()] {
        let options = InsetOptions::default().connectors(true);
        let attach = |options| parent.clone().inset_with(&child, rect, options);
        let error = attach(options.clone())?.preflight().unwrap_err();
        assert!(error.to_string().contains("source_window"));
        let explicit = options.source_window(AxisWindow2D::new((1., 3.), (2., 6.))?);
        let output = attach(explicit)?.render()?;
        let report = output.layout_report()?;
        let outer = report.rect(&RectRef::panel(PanelPath::root().inset(0)))?;
        let host = report.rect(&RectRef::plot_area(PanelPath::root()))?;
        assert!(same_rect(
            outer,
            Rect::new(host.left() + 500., host.top() + 50., 950., 700.)?
        ));
        assert!(report
            .paint_order()
            .iter()
            .any(|b| b.role() == PaintRole::Annotation && matches!(b.ink(), InkExtent::Bounds(_))));
    }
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
    assert_eq!(rendered.results()[0].panel(), &child_path);
    let lichtung_plot::stats::ScientificResult::Histogram(hist) = rendered.results()[0].value()
    else {
        panic!("wrong child result")
    };
    let lichtung_plot::data::DataPayload::Integer(counts) =
        hist.bins().values(lichtung_plot::stats::BinField::Count)?
    else {
        panic!("expected exact counts")
    };
    let entries: usize = counts.iter().map(|n| n.unwrap().to_usize().unwrap()).sum();
    assert_eq!(entries, 4);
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
    let width = |panel: &PanelPath,
                 expected: &lichtung_plot::elements::ElementRef|
     -> lichtung_plot::Result<f64> {
        let hit = frame.project_in(panel, (7., 5.))?.unwrap();
        let hits = frame.hit_test(hit)?;
        let el = hits[0].element().unwrap();
        assert_eq!(el.declaration(), Some(expected));
        Ok(el.visible_bounds().unwrap().width())
    };
    let enlarged = width(&p0, &pts0)?;
    let default = width(&p1, &pts1)?;
    assert!(enlarged > default);
    let ink = frame.output().drawn_element(&pts0)?;
    assert_eq!(ink.panel(), &p0);
    assert!(ink.ink_bounds().is_some());
    let replaced = canvas.clone().set_panel(0, 0, &host)?;
    assert!(replaced.element_info(&r0).is_err());
    replaced.element_info(&r1)?;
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
    assert_eq!(seen.lock().unwrap().len(), 2);
    let xml = std::str::from_utf8(&svg).expect("utf8 svg");
    for index in 0..2 {
        for name in ["Low", "High"] {
            assert_eq!(xml.matches(&format!("inset{name}{index}")).count(), 1);
        }
    }
    Ok(())
}

#[test]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "page pixel sampling addresses integral raster rows and columns"
)]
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
    let root = PanelPath::root();
    let path = root.clone().inset(0);

    let auto = parent
        .clone()
        .inset_with(&child, rect, InsetOptions::default().connectors(true))?
        .render_for_picking()?;
    let report = auto.output().layout_report()?;
    let child_area = report.rect(&RectRef::plot_area(&path))?;
    let child_outer = report.rect(&RectRef::panel(&path))?;
    let invert = |x: f64, y: f64| -> Option<[f64; 2]> {
        match auto.unproject_in(&path, (x, y)).ok()? {
            Inverse2D::Unique(point) => point.as_numeric(),
            _ => None,
        }
    };
    let mid_x = child_area.left() + child_area.width() * 0.5;
    let mid_y = child_area.top() + child_area.height() * 0.5;
    let x_low = invert(child_area.left(), mid_y).unwrap()[0];
    let x_high = invert(child_area.left() + child_area.width(), mid_y).unwrap()[0];
    let y_high = invert(mid_x, child_area.top()).unwrap()[1];
    let y_low = invert(mid_x, child_area.top() + child_area.height()).unwrap()[1];
    assert!(x_low < 8.0 && x_high > 22.0 && y_low < 4.0 && y_high > 16.0);
    let source_tl = auto.project_in(&root, (x_low, y_high))?.unwrap();
    let source_br = auto.project_in(&root, (x_high, y_low))?.unwrap();
    let InkExtent::Bounds(ink) = report
        .paint_order()
        .iter()
        .find(|batch| batch.role() == PaintRole::Annotation)
        .expect("auto source annotation")
        .ink()
    else {
        panic!("frame ink must have reliable bounds");
    };
    let bounds = [
        (ink.left(), source_tl.0.min(child_outer.left())),
        (ink.top(), source_tl.1.min(child_outer.top())),
        (
            ink.left() + ink.width(),
            source_br.0.max(child_outer.left() + child_outer.width()),
        ),
        (
            ink.top() + ink.height(),
            source_br.1.max(child_outer.top() + child_outer.height()),
        ),
    ];
    assert!(bounds
        .into_iter()
        .all(|(actual, expected)| (actual - expected).abs() < 1.0));

    let broken = line([0., 10.], [0., 10.])
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .size(1250, 810)
        .x_breaks([AxisInterval::open(2., 4.)?])?;
    let plain = broken.clone().inset(&child, rect)?.render_for_picking()?;
    assert!(plain
        .output()
        .layout_report()?
        .paint_order()
        .iter()
        .all(|batch| batch.role() != PaintRole::Annotation));
    let base_pixels = plain.output().pixels()?;
    for (lo, hi, edge_x) in [(1., 2., 2.), (4., 8., 4.)] {
        let marked = broken
            .clone()
            .inset_with(
                &child,
                rect,
                InsetOptions::default().source_window(AxisWindow2D::new((lo, hi), (1., 5.))?),
            )?
            .render_for_picking()?;
        let pixels = marked.output().pixels()?;
        let top = marked.project_in(&root, (edge_x, 5.))?.unwrap();
        let bottom = marked.project_in(&root, (edge_x, 1.))?.unwrap();
        let painted_rows = ((top.1 as usize + 4)..(bottom.1 as usize - 4))
            .filter(|&y| {
                let offset = y * pixels.stride() + 4 * (top.0 as usize - 2);
                base_pixels.as_bytes()[offset..offset + 20]
                    != pixels.as_bytes()[offset..offset + 20]
            })
            .count();
        let sampled = (bottom.1 as usize - top.1 as usize) - 8;
        assert!(
            sampled > 0 && painted_rows == sampled,
            "missing source edge at x={edge_x}"
        );
        assert_eq!(
            plain.project_in(&path, (14., 9.))?,
            marked.project_in(&path, (14., 9.))?
        );
    }
    Ok(())
}

#[test]
fn targeted_insets_keep_original_slots_and_follow_the_split_birth() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{Axis, AxisRef},
        elements::ViewTarget,
    };
    let split = || CategoryValues::new("station", ["A", "A", "B", "B"]).map(FacetSpec::column);
    let child = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    );
    let options = InsetOptions::default();
    let rect = LayoutRect::fraction(0.2, 0.2, 0.65, 0.65)?;
    let spec = split()?;
    let plot = line([1., 2., 3., 4.], [0., 1., 1., 0.])
        .facet(spec.clone())
        .inset_with(
            &child,
            LayoutRect::fraction(0., 0., 0.85, 0.19)?,
            options.clone().facet("A"),
        )?
        .inset_with(&child, rect, options.target(ViewTarget::Each))?;
    let point = |key: &str| -> lichtung_plot::Result<_> {
        let layer = plot.element_ref(
            ElementQuery::root()
                .panel(PanelPath::root().facet(key).inset(1))
                .slot(LayerSlot::Primary),
        )?;
        plot.element_ref(ElementQuery::children(&layer).role(ElementRole::Point))
    };
    let (a, b) = (point("A")?, point("B")?);
    let edited = plot
        .edit_elements([b.clone()], [ElementEdit::point_size(12.)?])?
        .facet(spec.column_order(["B", "A"])?);
    assert_eq!(edited.element_properties(&b)?.point_size()?, Some(12.));
    assert_eq!(edited.element_properties(&a)?.point_size()?, None);
    let page = Canvas::grid(2, 1)?.size(1800, 1520).panel(0, 0, &edited)?;
    let axis = |slot| Axis::from_panel(PanelPath::from((0, 0)).facet("B").inset(slot), AxisRef::X);
    assert!(page.clone().panel(1, 0, axis(0))?.render().is_err());
    let frame = page.panel(1, 0, axis(1))?.render_for_picking()?;
    let widths = |key: &str| {
        let path = PanelPath::from((0, 0)).facet(key).inset(1);
        frame
            .elements()
            .iter()
            .filter(|e| e.panel() == &path && e.role() == ElementRole::Point)
            .map(|e| e.visible_bounds().unwrap().width())
            .collect::<Vec<_>>()
    };
    let (smaller, larger) = (widths("A"), widths("B"));
    assert_eq!((smaller.len(), larger.len()), (2, 2));
    assert!(smaller.iter().zip(larger).all(|(a, b)| *a < b));
    assert!(edited.facet(split()?).element_properties(&b).is_err());
    Ok(())
}
