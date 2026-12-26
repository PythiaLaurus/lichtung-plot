use lichtung_plot::{
    coordinates::{Aspect, AxisRef, AxisSide},
    layout::{LayoutRect, PanelOrder, PanelPath, RectRef},
    AlignmentEdges, AlignmentOptions, Canvas, NumericValues, Plot, Text,
};

const QUANTUM: f64 = 1.0 / 1024.0;

fn scatter(x: [f64; 2], y: [f64; 2]) -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(NumericValues::new("x", x), NumericValues::new("y", y))
}

fn approx(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= QUANTUM + 1e-9,
        "{a} and {b} differ by more than one layout quantum"
    );
}

fn relative_projection(
    frame: &lichtung_plot::elements::PickFrame,
    panel: &PanelPath,
    point: (f64, f64),
) -> (f64, f64) {
    let report = frame.output().layout_report().unwrap();
    let area = report.rect(&RectRef::plot_area(panel)).unwrap();
    let projected = frame.project_in(panel, point).unwrap().unwrap();
    (
        (projected.0 - area.left()) / area.width(),
        (projected.1 - area.top()) / area.height(),
    )
}

#[test]
fn overlapping_alignment_classes_constrain_geometry_without_sharing_science(
) -> lichtung_plot::Result<()> {
    let top = LayoutRect::fraction(0.0, 0.0, 0.55, 0.3)?;
    let middle = LayoutRect::fraction(0.0, 0.34, 0.55, 0.3)?;
    let bottom = LayoutRect::fraction(0.0, 0.68, 0.55, 0.3)?;
    let upper = scatter([0.0, 1.0], [0.0, 1.0])
        .x_limits(0.0, 1.0)
        .y_limits(0.0, 1.0);
    let center = scatter([10.0, 20.0], [-5.0, 5.0])
        .x_limits(10.0, 20.0)
        .y_limits(-5.0, 5.0)
        .y_label("center long y axis title");
    let lower = scatter([100.0, 200.0], [0.0, 4.0])
        .x_limits(100.0, 200.0)
        .y_limits(0.0, 4.0)
        .y_reversed(true);
    let base = Canvas::free()
        .size(700, 720)
        .panel_at(upper, ("upper", top))?
        .panel_at(center, ("middle", middle))?
        .panel_at(lower, ("lower", bottom))?;
    let aligned = base
        .clone()
        .align(AxisRef::X, ["upper", "middle"])?
        .align(AxisRef::X, ["middle", "lower"])?;
    assert_eq!(aligned.alignments().len(), 2);

    let base_frame = base.render_for_picking()?;
    let base_report = base_frame.output().layout_report()?;
    let base_upper = base_report.rect(&RectRef::plot_area("upper"))?;
    let frame = aligned.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let upper_path = PanelPath::from("upper");
    let middle_path = PanelPath::from("middle");
    let lower_path = PanelPath::from("lower");
    let upper_area = report.rect(&RectRef::plot_area(&upper_path))?;
    let middle_area = report.rect(&RectRef::plot_area(&middle_path))?;
    let lower_area = report.rect(&RectRef::plot_area(&lower_path))?;
    assert!(upper_area.width() < base_upper.width());
    for other in [&middle_area, &lower_area] {
        approx(upper_area.left(), other.left());
        approx(
            upper_area.left() + upper_area.width(),
            other.left() + other.width(),
        );
    }
    for (panel, point) in [
        (&upper_path, (0.25, 0.75)),
        (&middle_path, (12.5, -2.5)),
        (&lower_path, (150.0, 1.0)),
    ] {
        let base_rel = relative_projection(&base_frame, panel, point);
        let aligned_rel = relative_projection(&frame, panel, point);
        assert!((base_rel.0 - aligned_rel.0).abs() < 1e-4);
        assert!((base_rel.1 - aligned_rel.1).abs() < 1e-4);
    }
    let square = Canvas::free()
        .size(420, 360)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0])
                .x_limits(0.0, 1.0)
                .y_limits(0.0, 1.0)
                .aspect(Aspect::Equal),
            ("square", LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?),
        )?
        .render_for_picking()?;
    let square_report = square.output().layout_report()?;
    let square_area = square_report.rect(&RectRef::plot_area("square"))?;
    approx(square_area.width(), square_area.height());
    let square_path = PanelPath::from("square");
    let p0 = square.project_in(&square_path, (0.0, 0.0))?.unwrap();
    let p1 = square.project_in(&square_path, (0.25, 0.25))?.unwrap();
    approx((p1.0 - p0.0).abs(), (p1.1 - p0.1).abs());
    Ok(())
}

#[test]
fn alignment_tracks_canonical_free_panel_identity_and_edits() -> lichtung_plot::Result<()> {
    let free = Canvas::free()
        .size(520, 340)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("a", LayoutRect::fraction(0.0, 0.0, 0.5, 0.8)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("b", LayoutRect::fraction(0.1, 0.1, 0.5, 0.8)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("c", LayoutRect::fraction(0.3, 0.0, 0.5, 0.4)?),
        )?
        .align(AxisRef::X, ["a", "b"])?;
    let declared = free.alignments().to_vec();
    let moved = free.clone().move_free_panels(["b"], PanelOrder::Above)?;
    assert_eq!(moved.alignments(), declared.as_slice());
    let frame = moved.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area_a = report.rect(&RectRef::plot_area("a"))?;
    let area_b = report.rect(&RectRef::plot_area("b"))?;
    approx(area_a.left(), area_b.left());
    approx(
        area_a.left() + area_a.width(),
        area_b.left() + area_b.width(),
    );

    let independent = free
        .clone()
        .replace_free_panel("c", scatter([0., 1.], [0., 1.]))?
        .remove_free_panels(["c"])?;
    assert_eq!(independent.alignments(), declared);
    assert_eq!(independent.free_panels().len(), 2);
    assert!(free.clone().remove_free_panels(["a"]).is_err());
    assert!(free
        .clone()
        .replace_free_panel("b", scatter([0.0, 1.0], [0.0, 1.0]))
        .is_err());

    let grid = Canvas::grid(2, 2)?
        .size(640, 420)
        .panel(0, 0, scatter([0.0, 1.0], [0.0, 1.0]))?
        .panel(1, 0, scatter([0.0, 1.0], [0.0, 1.0]))?
        .panel(0, 1, scatter([0.0, 1.0], [0.0, 1.0]))?
        .align(AxisRef::X, [(0, 0), (1, 0)])?;
    assert!(grid
        .clone()
        .set_panel(1, 0, scatter([0.0, 1.0], [0.0, 1.0]))
        .is_err());
    assert!(grid
        .clone()
        .set_panel(0, 1, scatter([0.0, 1.0], [0.0, 1.0]))
        .is_ok());
    let mut covered = grid.clone();
    assert!(covered
        .place_panel(0, 0, 1, 2, scatter([0.0, 1.0], [0.0, 1.0]), true)
        .is_err());
    let grid_report = grid.layout_report()?;
    let first = grid_report.rect(&RectRef::plot_area((0, 0)))?;
    let second = grid_report.rect(&RectRef::plot_area((1, 0)))?;
    approx(first.left(), second.left());
    approx(first.left() + first.width(), second.left() + second.width());
    let readback = free.clone().clear_alignments().align_with(
        AxisRef::X,
        ["b", "a"],
        AlignmentOptions::center(),
    )?;
    assert_eq!(readback.alignments().len(), 1);
    assert_eq!(readback.alignments()[0].axis(), &AxisRef::X);
    assert_eq!(
        readback.alignments()[0].options(),
        AlignmentOptions::center()
    );
    assert_eq!(
        readback.alignments()[0].panels(),
        &[
            declared[0].panels()[1].clone(),
            declared[0].panels()[0].clone()
        ]
    );
    Ok(())
}

#[test]
fn infeasible_alignment_reports_members_and_clears_to_default_layout() -> lichtung_plot::Result<()>
{
    let fresh = Canvas::free()
        .size(500, 300)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("a", LayoutRect::fraction(0.0, 0.0, 0.5, 0.8)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("b", LayoutRect::fraction(0.25, 0.1, 0.5, 0.8)?),
        )?;
    let infeasible = fresh.clone().align(AxisRef::X, ["a", "b"])?;
    let error = infeasible.render().unwrap_err().to_string();
    assert!(error.contains("x-axis"), "{error}");
    assert!(
        error.contains("\"a\"") && error.contains("\"b\""),
        "{error}"
    );
    assert!(error.contains("hard minimum"), "{error}");
    // Capture records the constraints; feasibility belongs to layout.
    let recipe = infeasible.get_recipe()?;
    let values = NumericValues::new("value", [0., 1.]);
    let mut inputs = lichtung_plot::recipe::Bindings::new();
    for binding in recipe.bindings() {
        inputs = inputs.bind(binding.name(), &values)?;
    }
    let lichtung_plot::recipe::RecipeFigure::Canvas(rebuilt) = recipe.build_with(&inputs)? else {
        panic!("expected Canvas")
    };
    assert_eq!(rebuilt.alignments(), infeasible.alignments());
    assert!(rebuilt
        .render()
        .unwrap_err()
        .to_string()
        .contains("hard minimum"));
    let layout =
        infeasible.get_recipe_with_scope(lichtung_plot::recipe::CanvasRecipeScope::Layout)?;
    let lichtung_plot::recipe::RecipeFigure::Canvas(template) = layout.build()? else {
        panic!("expected Canvas")
    };
    assert!(template.alignments().is_empty() && template.free_panels().is_empty());
    assert!(infeasible
        .clone()
        .clear_alignment(&AxisRef::secondary(AxisSide::Top, 0))
        .is_err());
    assert!(infeasible
        .clone()
        .clear_alignment(&AxisRef::X)?
        .alignments()
        .is_empty());
    let recovered = infeasible.clear_alignments().render()?;
    let fresh_output = fresh.render()?;
    for id in ["a", "b"] {
        let area = RectRef::plot_area(id);
        assert_eq!(
            recovered.layout_report()?.rect(&area)?,
            fresh_output.layout_report()?.rect(&area)?
        );
    }
    Ok(())
}

#[test]
fn coupled_centers_sharing_one_left_edge_solve_jointly() -> lichtung_plot::Result<()> {
    let base = Canvas::free()
        .size(1400, 1230)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("a", LayoutRect::pixels(10.0, 10.0, 960.0, 270.0)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("b", LayoutRect::pixels(595.0, 304.0, 665.0, 270.0)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("c", LayoutRect::pixels(23.0, 603.0, 1080.0, 270.0)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("d", LayoutRect::pixels(615.0, 890.0, 715.0, 270.0)?),
        )?;
    let mut previous = None;
    for reverse in [false, true] {
        let layout = if reverse {
            base.clone()
                .align_with(AxisRef::X, ["d", "c"], AlignmentOptions::center())?
                .align_with(AxisRef::X, ["b", "a"], AlignmentOptions::center())?
                .align_with(AxisRef::X, ["c", "a"], AlignmentOptions::start())?
        } else {
            base.clone()
                .align_with(AxisRef::X, ["a", "c"], AlignmentOptions::start())?
                .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::center())?
                .align_with(AxisRef::X, ["c", "d"], AlignmentOptions::center())?
        };
        let report = layout.layout_report()?;
        let rect = |name: &str| report.rect(&RectRef::plot_area(name));
        let (a, b, c, d) = (rect("a")?, rect("b")?, rect("c")?, rect("d")?);
        let center = |r: &lichtung_plot::layout::Rect| r.left() + r.width() / 2.0;
        approx(a.left(), c.left());
        approx(center(&a), center(&b));
        approx(center(&c), center(&d));
        let placed = [a, b, c, d];
        if let Some(forward) = previous {
            assert_eq!(placed, forward);
        }
        previous = Some(placed);
        assert!(a.width() < c.width());
    }
    Ok(())
}

#[test]
fn allocated_grid_text_wraps_at_the_free_panels_width() -> lichtung_plot::Result<()> {
    let narrow = LayoutRect::fraction(0.25, 0.0, 0.25, 1.0)?;
    let page = Canvas::grid(1, 1)?
        .width(640)
        .panel(
            0,
            0,
            Text::new("station one station two station three station four station five"),
        )?
        .name_panel(0, 0, "body")?
        .panel_placement((
            "pin",
            lichtung_plot::composition::Placement::at(Text::new("A"), (8., 10.))?,
        ))?
        .panel_at(Text::new("key"), ("key", narrow))?;
    let before = page.layout_report()?.rect(&RectRef::panel("body"))?;
    let both = AlignmentOptions::allocated(AlignmentEdges::Both);
    assert!(page
        .clone()
        .align_with(AxisRef::X, ["body", "pin"], both)
        .is_err());
    let page = page.align_with(AxisRef::X, ["body", "key"], both)?;
    let output = page.render()?;
    let report = output.layout_report()?;
    let body = report.rect(&RectRef::panel("body"))?;
    assert_eq!(body, report.rect(&RectRef::panel("key"))?);
    assert!(body.height() > before.height());
    let metrics = output.text_metrics_in(
        &PanelPath::from("body"),
        lichtung_plot::TextTarget::text_panel_body(),
    )?;
    assert!(metrics.line_count() > 1);
    let xml = output.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&xml).unwrap()).unwrap();
    let words: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .flat_map(str::split_whitespace)
        .collect();
    assert_eq!(words.iter().filter(|w| **w == "station").count(), 5);
    for word in ["one", "two", "three", "four", "five"] {
        assert_eq!(words.iter().filter(|w| **w == word).count(), 1);
    }
    approx(body.width(), before.width() * 0.25);
    approx(report.grid_cells()[0].allocated().width(), before.width());
    assert_eq!(page.get_rect("key"), Some(narrow));
    Ok(())
}

#[test]
fn plot_area_alignment_uses_the_clipped_panel_allocation() -> lichtung_plot::Result<()> {
    let plot = scatter([0.0, 0.5], [0.0, 0.5])
        .source_rows(lichtung_plot::data::SourceRows::new([6, 31])?)
        .x_limits(0.0, 1.0)
        .y_limits(0.0, 1.0);
    let mut page = Canvas::free().size(760, 640);
    let a = page.place_panel_at(&plot, LayoutRect::pixels(20.0, 10.0, 600.0, 260.0)?)?;
    let b = page.place_panel_at(
        plot.y_label("depth"),
        LayoutRect::pixels(110.0, 300.0, 600.0, 260.0)?,
    )?;
    let page = page.align(AxisRef::X, [&a, &b])?.align_with(
        AxisRef::X,
        [&a, &b],
        AlignmentOptions::allocated(AlignmentEdges::Both),
    )?;
    let frame = page.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area(&a))?;
    for path in [&a, &b] {
        let panel = report.rect(&RectRef::panel(path))?;
        approx(panel.width(), 510.0);
        approx(panel.left(), report.rect(&RectRef::panel(&a))?.left());
        assert!(report
            .paint_order()
            .iter()
            .any(|batch| batch.owner() == path && batch.clips().contains(&panel)));
        let actual = report.rect(&RectRef::plot_area(path))?;
        approx(actual.left(), area.left());
        approx(actual.width(), area.width());
        let point = frame.project_in(path, (0.5, 0.5))?.unwrap();
        approx(point.0, area.left() + area.width() / 2.0);
        let hits = frame.hit_test(point)?;
        assert_eq!(hits[0].panel(), path);
        assert_eq!(hits[0].source_rows().unwrap().as_slice(), [31]);
    }
    Ok(())
}

#[test]
fn first_line_baselines_and_centers_share_one_allocation() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        layout::{BadgeLayout, TextPanel},
        AlignmentBox, Element, TextTarget,
    };

    let badge = Element::group([
        Element::rect(0., 0., 60., 12.)?.no_stroke(),
        Element::text("key"),
    ])
    .layout(BadgeLayout)?
    .at((0., 3.), Transform2D::local())?;
    let page = Canvas::free()
        .size(880, 430)
        .panel_at(
            TextPanel::new(Text::math(r"\frac{1}{2}"), "first\nsecond")?,
            ("note", LayoutRect::pixels(0., 14., 220., 330.)?),
        )?
        .panel_at(
            Text::new("sample"),
            ("label", LayoutRect::pixels(230., 80., 180., 260.)?),
        )?
        .panel_at(
            Element::text("unit"),
            ("unit", LayoutRect::pixels(420., 15., 140., 280.)?),
        )?
        .panel_at(badge, ("key", LayoutRect::pixels(580., 40., 160., 300.)?))?;
    let baseline = AlignmentOptions::baseline();
    let center = AlignmentOptions::allocated(AlignmentEdges::Center);
    let page = page
        .align_with(AxisRef::Y, ["note", "label", "key"], center)?
        .align_with(AxisRef::Y, ["note", "unit"], baseline)?
        .align_with(AxisRef::Y, ["unit", "label", "key"], baseline)?;
    let group = &page.alignments()[1];
    assert_eq!(group.get_box(), AlignmentBox::Allocated);
    assert_eq!(group.edges(), AlignmentEdges::Baseline);
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let title = out.text_metrics_in(&PanelPath::from("note"), TextTarget::text_panel_title())?;
    let y = title.lines()[0].page_baseline().unwrap()[0].1;
    let label = out.text_metrics_in(&PanelPath::from("label"), TextTarget::text_panel_body())?;
    approx(y, label.lines()[0].page_baseline().unwrap()[0].1);
    let mut elements = Vec::new();
    for reference in frame.elements().iter().filter_map(|item| item.reference()) {
        if let Ok(metrics) = out.text_metrics(reference) {
            approx(y, metrics.lines()[0].page_baseline().unwrap()[0].1);
            elements.push(reference.panel().clone());
        }
    }
    assert_eq!(elements.len(), 2);
    for name in ["unit", "key"] {
        assert!(elements.contains(&page.free_panel_path(name).unwrap()));
    }
    let note = report.rect(&RectRef::panel("note"))?;
    for name in ["label", "key"] {
        let other = report.rect(&RectRef::panel(name))?;
        approx(
            note.top() + note.height() / 2.,
            other.top() + other.height() / 2.,
        );
    }
    assert!(page.clear_alignment(&AxisRef::Y)?.alignments().is_empty());
    Ok(())
}

#[test]
fn baseline_requires_an_allocated_horizontal_line_and_enough_room() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        text::{TextLayout, TextOrientation, TextRotation},
        Element,
    };

    let baseline = AlignmentOptions::baseline();
    let mut page = Canvas::free()
        .size(650, 420)
        .panel_at(
            Text::new("label"),
            ("a", LayoutRect::pixels(0., 10., 150., 130.)?),
        )?
        .panel_at(
            Text::new("late"),
            ("b", LayoutRect::pixels(170., 210., 160., 120.)?),
        )?
        .panel_at(
            Element::rect(0., 0., 20., 20.)?,
            ("box", LayoutRect::pixels(350., 0., 90., 100.)?),
        )?
        .panel_at(
            Text::new("tilted").layout(
                TextLayout::default().orientation(TextOrientation::fixed(TextRotation::tilt_up())),
            ),
            ("tilt", LayoutRect::pixels(450., 0., 140., 220.)?),
        )?;
    assert!(page
        .place_alignment_with(AxisRef::X, ["a", "b"], baseline)
        .is_err());
    assert!(page
        .place_alignment_with(
            AxisRef::Y,
            ["a", "b"],
            AlignmentOptions::edges(AlignmentEdges::Baseline)
        )
        .is_err());
    assert!(page
        .place_alignment_with(AxisRef::Y, ["a", "box"], baseline)
        .is_err());
    assert!(page.alignments().is_empty());
    for name in ["tilt", "b"] {
        let aligned = page.clone().align_with(AxisRef::Y, ["a", name], baseline)?;
        let error = aligned.render().expect_err("invalid baseline").to_string();
        let expected = if name == "tilt" {
            "horizontal"
        } else {
            "hard minimum"
        };
        assert!(error.contains(expected), "{error}");
        assert!(
            error.contains("baseline") && error.contains(&format!("\"{name}\"")),
            "{error}"
        );
    }
    Ok(())
}
