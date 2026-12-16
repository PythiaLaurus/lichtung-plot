use lichtung_plot::{
    coordinates::{Aspect, AxisRef, AxisSide},
    layout::{LayoutRect, PanelOrder, PanelPath, RectRef},
    AlignmentEdges, AlignmentOptions, Canvas, NumericValues, Plot,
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

    assert!(free.clone().remove_free_panels(["c"]).is_ok());
    assert!(free
        .clone()
        .replace_free_panel("c", scatter([0.0, 1.0], [0.0, 1.0]))
        .is_ok());
    assert!(free.clone().remove_free_panels(["a"]).is_err());
    assert!(free
        .clone()
        .replace_free_panel("b", scatter([0.0, 1.0], [0.0, 1.0]))
        .is_err());
    assert_eq!(free.free_panels().len(), 3);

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
    assert!(infeasible.get_recipe().is_err());
    assert!(infeasible
        .clone()
        .clear_alignment(&AxisRef::secondary(AxisSide::Top, 0))
        .is_err());
    assert_eq!(infeasible.alignments().len(), 1);
    assert!(infeasible
        .clone()
        .clear_alignment(&AxisRef::X)?
        .alignments()
        .is_empty());
    let recovered = infeasible.clear_alignments().render()?;
    let fresh_output = fresh.render()?;
    assert_eq!(recovered.layout_report()?, fresh_output.layout_report()?);
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one focused option regression covers readback, physical directions, mixed constraints, aspect and diagnostics"
)]
#[test]
fn alignment_options_cover_single_edges_centers_mixed_and_aspect() -> lichtung_plot::Result<()> {
    let base = Canvas::free()
        .size(1200, 800)
        .panel_at(
            scatter([0., 1.], [0., 1.]),
            ("a", LayoutRect::fraction(0.05, 0.05, 0.68, 0.70)?),
        )?
        .panel_at(
            scatter([0., 1.], [0., 1.]),
            ("b", LayoutRect::fraction(0.08, 0.12, 0.60, 0.66)?),
        )?
        .panel_at(
            scatter([0., 1.], [0., 1.]),
            ("c", LayoutRect::fraction(0.14, 0.17, 0.52, 0.60)?),
        )?;
    let readback = base
        .clone()
        .align_with(AxisRef::X, ["b", "a"], AlignmentOptions::start())?
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::start())?
        .align_with(AxisRef::Y, ["b", "a"], AlignmentOptions::center())?;
    assert_eq!(readback.alignments().len(), 3);
    let groups = readback.alignments();
    assert_eq!(groups[0].axis(), &AxisRef::X);
    assert_eq!(groups[0].options(), AlignmentOptions::start());
    assert_eq!(groups[0].edges(), AlignmentEdges::Start);
    assert_eq!(groups[1].options(), AlignmentOptions::start());
    assert_eq!(groups[2].edges(), AlignmentEdges::Center);
    assert_eq!(groups[0].panels()[0], groups[1].panels()[1]);
    assert_eq!(groups[0].panels()[1], groups[1].panels()[0]);
    let cleared = readback.clone().clear_alignment(&AxisRef::X);
    assert_eq!(cleared.alignments().len(), 1);
    assert_eq!(cleared.alignments()[0].edges(), AlignmentEdges::Center);
    assert_eq!(readback.alignments().len(), 3);

    for (axis, edges) in [
        (AxisRef::X, AlignmentEdges::Start),
        (AxisRef::X, AlignmentEdges::End),
        (AxisRef::X, AlignmentEdges::Center),
        (AxisRef::Y, AlignmentEdges::Start),
        (AxisRef::Y, AlignmentEdges::End),
        (AxisRef::Y, AlignmentEdges::Center),
    ] {
        let aligned =
            base.clone()
                .align_with(axis.clone(), ["a", "b"], AlignmentOptions::edges(edges))?;
        let frame = aligned.render_for_picking()?;
        let report = frame.output().layout_report()?;
        let a = report.rect(&RectRef::plot_area("a"))?;
        let b = report.rect(&RectRef::plot_area("b"))?;
        let (a_lo, a_hi, b_lo, b_hi) = match axis {
            AxisRef::X => (
                a.left(),
                a.left() + a.width(),
                b.left(),
                b.left() + b.width(),
            ),
            AxisRef::Y => (a.top() + a.height(), a.top(), b.top() + b.height(), b.top()),
            _ => unreachable!(),
        };
        match (axis, edges) {
            (AxisRef::X, AlignmentEdges::Start) | (AxisRef::Y, AlignmentEdges::End) => {
                approx(a_lo, b_lo);
            }
            (AxisRef::X, AlignmentEdges::End) | (AxisRef::Y, AlignmentEdges::Start) => {
                approx(a_hi, b_hi);
            }
            (_, AlignmentEdges::Center) => {
                approx(f64::midpoint(a_lo, a_hi), f64::midpoint(b_lo, b_hi));
            }
            (_, _) => unreachable!(),
        }
        assert!((a_lo - b_lo).abs() > 1e-3 || (a_hi - b_hi).abs() > 1e-3);
    }

    let mixed = base
        .clone()
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::start())?
        .align_with(AxisRef::X, ["b", "c"], AlignmentOptions::end())?
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::both())?;
    let frame = mixed.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let a = report.rect(&RectRef::plot_area("a"))?;
    let b = report.rect(&RectRef::plot_area("b"))?;
    let c = report.rect(&RectRef::plot_area("c"))?;
    approx(a.left(), b.left());
    approx(a.left() + a.width(), b.left() + b.width());
    approx(b.left() + b.width(), c.left() + c.width());
    assert!((c.left() - b.left()).abs() > 1e-3);

    let both_center = base
        .clone()
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::both())?
        .align_with(AxisRef::X, ["b", "c"], AlignmentOptions::center())?;
    let frame = both_center.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let a = report.rect(&RectRef::plot_area("a"))?;
    let b = report.rect(&RectRef::plot_area("b"))?;
    let c = report.rect(&RectRef::plot_area("c"))?;
    approx(a.left(), b.left());
    approx(a.left() + a.width(), b.left() + b.width());
    approx(
        f64::midpoint(b.left(), b.left() + b.width()),
        f64::midpoint(c.left(), c.left() + c.width()),
    );

    let reversed = Canvas::free()
        .size(800, 560)
        .panel_at(
            scatter([0., 1.], [0., 1.]).x_reversed(true),
            ("a", LayoutRect::fraction(0.1, 0.1, 0.55, 0.7)?),
        )?
        .panel_at(
            scatter([0., 1.], [0., 1.]).x_reversed(true),
            ("b", LayoutRect::fraction(0.2, 0.1, 0.45, 0.7)?),
        )?;
    let end = reversed
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::end())?
        .render_for_picking()?;
    let report = end.output().layout_report()?;
    let a = report.rect(&RectRef::plot_area("a"))?;
    let b = report.rect(&RectRef::plot_area("b"))?;
    approx(a.left() + a.width(), b.left() + b.width());
    assert!((a.left() - b.left()).abs() > 1e-3);

    let aspect_base = Canvas::free()
        .size(1200, 800)
        .panel_at(
            scatter([0., 1.], [0., 1.]).aspect(Aspect::Equal),
            ("a", LayoutRect::fraction(0.05, 0.1, 0.60, 0.7)?),
        )?
        .panel_at(
            scatter([0., 1.], [0., 1.]).aspect(Aspect::Equal),
            ("b", LayoutRect::fraction(0.12, 0.1, 0.52, 0.7)?),
        )?;
    for (edges, align_edge) in [
        (AlignmentEdges::Start, true),
        (AlignmentEdges::Center, false),
    ] {
        let frame = aspect_base
            .clone()
            .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::edges(edges))?
            .render_for_picking()?;
        let report = frame.output().layout_report()?;
        let a = report.rect(&RectRef::plot_area("a"))?;
        let b = report.rect(&RectRef::plot_area("b"))?;
        approx(a.width(), a.height());
        approx(b.width(), b.height());
        if align_edge {
            approx(a.left(), b.left());
        } else {
            approx(
                f64::midpoint(a.left(), a.left() + a.width()),
                f64::midpoint(b.left(), b.left() + b.width()),
            );
        }
    }

    let tight = Canvas::free()
        .size(800, 600)
        .panel_at(
            scatter([0., 1.], [0., 1.]),
            ("a", LayoutRect::fraction(0.0, 0.0, 0.30, 0.30)?),
        )?
        .panel_at(
            scatter([0., 1.], [0., 1.]),
            ("b", LayoutRect::fraction(0.60, 0.60, 0.30, 0.30)?),
        )?;
    let error = tight
        .clone()
        .align_with(AxisRef::X, ["a", "b"], AlignmentOptions::start())?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("hard minimum")
            && error.contains("left")
            && error.contains("\"a\"")
            && error.contains("\"b\""),
        "{error}"
    );
    let error = tight
        .align_with(AxisRef::Y, ["a", "b"], AlignmentOptions::center())?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("center")
            && error.contains("top")
            && error.contains("bottom")
            && error.contains("hard minimum"),
        "{error}"
    );
    assert!(
        error.contains("\"a\"") && error.contains("\"b\""),
        "{error}"
    );
    Ok(())
}
