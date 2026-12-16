use lichtung_plot::{
    coordinates::{AxisRef, AxisSide},
    layout::{LayoutRect, PanelPath, RectRef},
    output::Format,
    Canvas, NumericValues, Plot, Text, TextTarget,
};

fn scatter(x: [f64; 2], y: [f64; 2]) -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(NumericValues::new("x", x), NumericValues::new("y", y))
}

fn assert_same_horizontal_edges(a: &lichtung_plot::layout::Rect, b: &lichtung_plot::layout::Rect) {
    assert_eq!(a.left().to_bits(), b.left().to_bits());
    assert_eq!(a.width().to_bits(), b.width().to_bits());
}

fn assert_same_vertical_edges(a: &lichtung_plot::layout::Rect, b: &lichtung_plot::layout::Rect) {
    assert_eq!(a.top().to_bits(), b.top().to_bits());
    assert_eq!(a.height().to_bits(), b.height().to_bits());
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
fn align_x_uses_real_clearances_and_preserves_science_and_projection() -> lichtung_plot::Result<()>
{
    let upper_rect = LayoutRect::fraction(0.0, 0.0, 0.65, 0.42)?;
    let lower_rect = LayoutRect::fraction(0.0, 0.5, 0.65, 0.42)?;
    let upper = scatter([0.0, 1.0], [0.0, 10.0])
        .y_label("upper y title")
        .x_ticks(vec![
            lichtung_plot::coordinates::AxisTick::new(0.0, "upper-a"),
            lichtung_plot::coordinates::AxisTick::new(1.0, "upper-b"),
        ]);
    let lower = scatter([100.0, 200.0], [-5.0, 5.0])
        .y_label("lower very long y axis title")
        .y_reversed(true)
        .x_ticks(vec![
            lichtung_plot::coordinates::AxisTick::new(100.0, "lower-a"),
            lichtung_plot::coordinates::AxisTick::new(200.0, "lower-b"),
        ]);
    let base = Canvas::free()
        .size(620, 420)
        .panel_at(upper, ("upper", upper_rect))?
        .panel_at(lower, ("lower", lower_rect))?;
    let aligned = base.clone().align(AxisRef::X, ["upper", "lower"])?;

    let base_output = base.render()?;
    let base_report = base_output.layout_report()?;
    let base_upper = base_report.rect(&RectRef::plot_area("upper"))?;
    let base_lower = base_report.rect(&RectRef::plot_area("lower"))?;
    assert!(base_lower.left() > base_upper.left());

    let base_frame = base.render_for_picking()?;
    let aligned_frame = aligned.render_for_picking()?;
    let aligned_report = aligned_frame.output().layout_report()?;
    let upper_area = aligned_report.rect(&RectRef::plot_area("upper"))?;
    let lower_area = aligned_report.rect(&RectRef::plot_area("lower"))?;
    assert_same_horizontal_edges(&upper_area, &lower_area);
    assert!(upper_area.width() < base_upper.width());
    assert_eq!(lower_area.width().to_bits(), base_lower.width().to_bits());
    assert_ne!(upper_area.top().to_bits(), lower_area.top().to_bits());

    let upper_path = PanelPath::from("upper");
    let lower_path = PanelPath::from("lower");
    for (panel, point) in [(&upper_path, (0.25, 2.5)), (&lower_path, (150.0, 0.0))] {
        let base_rel = relative_projection(&base_frame, panel, point);
        let aligned_rel = relative_projection(&aligned_frame, panel, point);
        assert!((base_rel.0 - aligned_rel.0).abs() < 1e-4);
        assert!((base_rel.1 - aligned_rel.1).abs() < 1e-4);
        assert!((0.0..=1.0).contains(&aligned_rel.0));
        assert!((0.0..=1.0).contains(&aligned_rel.1));
    }

    for panel in [&upper_path, &lower_path] {
        assert!(aligned_frame
            .output()
            .text_metrics_in(panel, TextTarget::axis_title(AxisRef::Y))?
            .page_ink_bounds()
            .is_some());
        for index in 0..2 {
            assert!(aligned_frame
                .output()
                .text_metrics_in(panel, TextTarget::tick_label(AxisRef::X, index))?
                .page_ink_bounds()
                .is_some());
        }
    }
    let svg = String::from_utf8(
        aligned_frame
            .output()
            .encode(Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .unwrap();
    for label in ["upper-a", "upper-b", "lower-a", "lower-b"] {
        assert!(svg.contains(label), "missing preserved label {label}");
    }
    Ok(())
}

#[test]
fn align_y_and_spanning_grid_members_use_actual_plot_areas() -> lichtung_plot::Result<()> {
    let free_pair = Canvas::free()
        .size(760, 420)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("left", LayoutRect::fraction(0.05, 0.1, 0.4, 0.75)?),
        )?
        .panel_at(
            scatter([10.0, 20.0], [-5.0, 5.0])
                .x_label("a long horizontal x axis title that takes wrapped space"),
            ("right", LayoutRect::fraction(0.55, 0.1, 0.4, 0.75)?),
        )?;
    let base_report = free_pair.layout_report()?;
    let base_left = base_report.rect(&RectRef::plot_area("left"))?;
    let base_right = base_report.rect(&RectRef::plot_area("right"))?;
    assert_ne!(base_left.height().to_bits(), base_right.height().to_bits());

    let aligned = free_pair.clone().align(AxisRef::Y, ["left", "right"])?;
    let report = aligned.layout_report()?;
    let left = report.rect(&RectRef::plot_area("left"))?;
    let right = report.rect(&RectRef::plot_area("right"))?;
    assert_same_vertical_edges(&left, &right);
    assert!((left.height() < base_left.height()) || (right.height() < base_right.height()));
    assert_ne!(left.left().to_bits(), right.left().to_bits());

    let spanning = Canvas::grid(2, 2)?
        .size(800, 500)
        .panel(
            0,
            0,
            scatter([0.0, 1.0], [0.0, 1.0]).y_label("left axis title"),
        )?
        .panel_span(1, 0, 1, 2, scatter([0.0, 1.0], [0.0, 1.0]))?
        .align(AxisRef::X, [(0, 0), (1, 0)])?;
    let spanning_report = spanning.layout_report()?;
    let single = spanning_report.rect(&RectRef::plot_area((0, 0)))?;
    let across = spanning_report.rect(&RectRef::plot_area((1, 0)))?;
    assert_same_horizontal_edges(&single, &across);
    let across_panel = spanning_report.rect(&RectRef::panel((1, 0)))?;
    assert!(across_panel.width() > across.width());
    Ok(())
}

#[test]
fn nested_repeated_alignment_stays_local_and_keeps_parent_origins() -> lichtung_plot::Result<()> {
    let child = Canvas::free()
        .size(400, 300)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 10.0]),
            ("upper", LayoutRect::fraction(0.0, 0.0, 0.7, 0.42)?),
        )?
        .panel_at(
            scatter([100.0, 200.0], [-5.0, 5.0]).y_label("lower long y title"),
            ("lower", LayoutRect::fraction(0.0, 0.5, 0.7, 0.42)?),
        )?
        .align(AxisRef::X, ["upper", "lower"])?;
    assert_eq!(child.alignments().len(), 1);
    assert_eq!(child.alignments()[0].axis(), &AxisRef::X);
    assert_eq!(child.alignments()[0].panels().len(), 2);

    let parent = Canvas::free()
        .size(1000, 500)
        .panel_at(
            child.clone(),
            ("leftcopy", LayoutRect::fraction(0.0, 0.0, 0.5, 1.0)?),
        )?
        .panel_at(
            child,
            ("rightcopy", LayoutRect::fraction(0.5, 0.0, 0.5, 1.0)?),
        )?;
    assert!(parent.alignments().is_empty());
    let frame = parent.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let mut origin_left = 0.0;
    for copy in ["leftcopy", "rightcopy"] {
        let base = PanelPath::from(copy);
        let upper_path = base.clone().panel_named("upper");
        let lower_path = base.clone().panel_named("lower");
        let upper = report.rect(&RectRef::plot_area(&upper_path))?;
        let lower = report.rect(&RectRef::plot_area(&lower_path))?;
        assert_same_horizontal_edges(&upper, &lower);
        let upper_rel = relative_projection(&frame, &upper_path, (0.5, 5.0));
        let lower_rel = relative_projection(&frame, &lower_path, (150.0, 0.0));
        assert!((upper_rel.0 - lower_rel.0).abs() < 1e-4);
        assert!((upper_rel.1 - lower_rel.1).abs() < 1e-4);
        if copy == "leftcopy" {
            origin_left = upper.left();
        } else {
            assert!(upper.left() > origin_left);
        }
    }
    Ok(())
}

#[test]
fn alignments_merge_overlapping_classes_independently_and_clear() -> lichtung_plot::Result<()> {
    let merged = |reverse: bool| -> lichtung_plot::Result<Canvas> {
        let canvas = Canvas::grid(1, 3)?
            .size(720, 340)
            .panel(0, 0, scatter([0.0, 1.0], [0.0, 1.0]))?
            .panel(
                0,
                1,
                scatter([0.0, 1.0], [0.0, 1.0]).x_label("middle long x label wrapping"),
            )?
            .panel(0, 2, scatter([0.0, 1.0], [0.0, 1.0]))?;
        if reverse {
            Ok(canvas
                .align(AxisRef::Y, [(0, 1), (0, 2)])?
                .align(AxisRef::Y, [(0, 0), (0, 1)])?)
        } else {
            Ok(canvas
                .align(AxisRef::Y, [(0, 0), (0, 1)])?
                .align(AxisRef::Y, [(0, 1), (0, 2)])?)
        }
    };
    let forward = merged(false)?;
    let reverse = merged(true)?;
    assert_eq!(forward.alignments().len(), 2);
    let forward_report = forward.layout_report()?;
    let reverse_report = reverse.layout_report()?;
    assert_eq!(forward_report, reverse_report);
    let first = forward_report.rect(&RectRef::plot_area((0, 0)))?;
    let second = forward_report.rect(&RectRef::plot_area((0, 1)))?;
    let third = forward_report.rect(&RectRef::plot_area((0, 2)))?;
    assert_same_vertical_edges(&first, &second);
    assert_same_vertical_edges(&second, &third);

    let both = Canvas::free()
        .size(500, 320)
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("a", LayoutRect::fraction(0.05, 0.05, 0.6, 0.5)?),
        )?
        .panel_at(
            scatter([0.0, 1.0], [0.0, 1.0]),
            ("b", LayoutRect::fraction(0.05, 0.45, 0.6, 0.5)?),
        )?
        .align(AxisRef::X, ["a", "b"])?
        .align(AxisRef::Y, ["a", "b"])?;
    assert_eq!(both.alignments().len(), 2);
    let only_y = both.clone().clear_alignment(&AxisRef::X);
    assert_eq!(only_y.alignments().len(), 1);
    assert_eq!(only_y.alignments()[0].axis(), &AxisRef::Y);
    assert!(only_y.clear_alignments().alignments().is_empty());
    Ok(())
}

#[test]
fn alignment_statically_rejects_non_plots_aliases_secondary_and_recipes(
) -> lichtung_plot::Result<()> {
    let bad_members = Canvas::grid(1, 2)?
        .panel(0, 0, Text::new("not a Plot"))?
        .panel(0, 1, scatter([0.0, 1.0], [0.0, 1.0]))?;
    let error = bad_members
        .align(AxisRef::X, [(0, 0), (0, 1)])
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("not an actual Plot"), "{error}");
    let single = Canvas::grid(1, 1)?.panel(0, 0, scatter([0.0, 1.0], [0.0, 1.0]))?;
    assert!(single
        .clone()
        .align(AxisRef::X, [(0, 0)])
        .err()
        .unwrap()
        .to_string()
        .contains("at least two"));
    assert!(single
        .align(
            AxisRef::X,
            [
                PanelPath::root().panel(0, 0).panel(0, 0),
                PanelPath::from((0, 0))
            ]
        )
        .err()
        .unwrap()
        .to_string()
        .contains("direct panel address"));

    let named = Canvas::grid(2, 1)?
        .panel(0, 0, scatter([0.0, 1.0], [0.0, 1.0]))?
        .panel(1, 0, scatter([0.0, 1.0], [0.0, 1.0]))?
        .name_panel(0, 0, "upper")?
        .name_panel(1, 0, "lower")?;
    let alias_error = named
        .clone()
        .align(
            AxisRef::X,
            [
                PanelPath::from("upper"),
                PanelPath::from((0, 0)),
                PanelPath::from("lower"),
            ],
        )
        .err()
        .unwrap()
        .to_string();
    assert!(alias_error.contains("repeats panel"), "{alias_error}");
    assert!(alias_error.contains("upper"), "{alias_error}");
    let secondary_error = named
        .clone()
        .align(
            AxisRef::secondary(AxisSide::Bottom, 0),
            [PanelPath::from("upper"), PanelPath::from("lower")],
        )
        .err()
        .unwrap()
        .to_string();
    assert!(
        secondary_error.contains("primary x and y"),
        "{secondary_error}"
    );

    let aligned_pair = named.clone().align(AxisRef::X, ["upper", "lower"])?;
    assert!(aligned_pair
        .clone()
        .set_panel(0, 0, Text::new("replacement"))?
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("not an actual Plot"));
    assert!(aligned_pair
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("alignments"));
    assert!(aligned_pair
        .get_recipe_with_scope(lichtung_plot::recipe::CanvasRecipeScope::Layout)
        .unwrap_err()
        .to_string()
        .contains("alignments"));
    Ok(())
}

#[test]
fn alignment_reports_infeasible_range_and_clears_back_to_exact_default_layout(
) -> lichtung_plot::Result<()> {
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
    let recovered = infeasible.clear_alignments().render()?;
    let fresh_output = fresh.render()?;
    let fresh_report = fresh_output.layout_report()?;
    assert_eq!(recovered.layout_report()?, fresh_report);
    Ok(())
}
