use lichtung_plot::{
    composition::{ImageAsset, PanelImage},
    coordinates::{Axis, AxisRef, Ticks},
    elements::{ElementQuery, LayerSlot},
    guides::{CanvasLegendPolicy, Legend, LegendGroup},
    layout::{
        CanvasCategoryLabels, LayoutRect, LayoutRole, PanelPath, PositionComponent, RectRef,
        SizeUnit, TextPanel,
    },
    output::Format,
    recipe::CanvasRecipeScope,
    scales::ScaleChannel,
    style::OpaqueColor,
    text::TextTarget,
    Canvas, CategoryValues, NumericValues, Plot, Text, Theme,
};

use super::assert_unique_svg_ids;

fn sample_scatter(xs: &[f64], ys: &[f64]) -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", xs.to_vec()),
        NumericValues::new("y", ys.to_vec()),
    )
}

fn colored_scatter(xs: &[f64], ys: &[f64], groups: &[&str]) -> Plot<lichtung_plot::kind::Scatter> {
    sample_scatter(xs, ys).hue(CategoryValues::new("group", groups.to_vec()).unwrap())
}

#[test]
fn free_canvas_identity_rect_crud_and_grid_rejections() {
    // LayoutRect validation for fraction and pixels (including binary64 complements like 0.2 + 0.8).
    assert!(LayoutRect::fraction(0.2, 0.1, 0.8, 0.9).is_ok());
    assert!(LayoutRect::fraction(-0.01, 0.0, 0.5, 0.5).is_err());
    assert!(LayoutRect::fraction(0.0, 0.0, 0.0, 0.5).is_err());
    assert!(LayoutRect::fraction(0.6, 0.0, 0.5, 0.5).is_err());
    assert!(LayoutRect::fraction(f64::NAN, 0.0, 0.5, 0.5).is_err());
    assert!(LayoutRect::pixels(0.0, 0.0, 100.0, 80.0).is_ok());
    assert!(LayoutRect::pixels(-1.0, 0.0, 100.0, 80.0).is_err());
    assert!(LayoutRect::pixels(0.0, 0.0, 0.0, 80.0).is_err());
    assert!(LayoutRect::pixels(0.0, 0.0, f64::INFINITY, 80.0).is_err());

    // Canvas::free() is infallible, exposes no fake grid slots, and rejects grid-only operations.
    let mut free = Canvas::free();
    assert!(free.slots().is_empty());
    assert!(free.free_panels().is_empty());
    assert!(free.preflight().is_err());
    assert!(free.clone().panel(0, 0, Text::new("x")).is_err());
    assert!(free.clone().panel_span(0, 0, 1, 1, Text::new("x")).is_err());
    assert!(free.clone().set_panel(0, 0, Text::new("x")).is_err());
    assert!(free.clone().reserve(0, 0, (40.0, 40.0)).is_err());
    assert!(free.clone().name_panel(0, 0, "a").is_err());
    assert!(free.clone().column_header(0, 1, "c").is_err());
    assert!(free.clone().row_header(0, 1, "r").is_err());
    assert!(free.clone().row_title(0, "t").is_err());

    // Unnamed free panels retain stable canonical PanelPath identity via place_panel_at / free_panels().
    let r0 = LayoutRect::fraction(0.0, 0.0, 0.5, 1.0).unwrap();
    let r1 = LayoutRect::pixels(20.0, 10.0, 140.0, 90.0).unwrap();
    let r1_next = LayoutRect::pixels(30.0, 15.0, 160.0, 100.0).unwrap();
    let unnamed_path = free.place_panel_at(Text::new("unnamed"), r0).unwrap();
    let named_path = free
        .place_panel_at(sample_scatter(&[0.0, 1.0], &[1.0, 2.0]), ("hero", r1))
        .unwrap();
    assert_ne!(unnamed_path, named_path);
    assert_eq!(free.slots().len(), 0);
    assert_eq!(free.free_panels().len(), 2);
    assert_eq!(free.free_panels()[0].path(), &unnamed_path);
    assert_eq!(free.free_panels()[0].name(), None);
    assert_eq!(free.free_panels()[1].path(), &named_path);
    assert_eq!(free.free_panels()[1].name(), Some("hero"));
    assert_eq!(free.get_rect(&unnamed_path), Some(r0));
    assert_eq!(free.get_rect("hero"), Some(r1));
    assert_eq!(free.get_rect(&named_path), Some(r1));
    assert_eq!(free.get_rect("missing"), None);
    assert_eq!(free.plot_anchor(&named_path), None);

    // FirstColumnPerRow is rejected on Canvas::free().
    assert!(free
        .clone()
        .category_labels(CanvasCategoryLabels::FirstColumnPerRow)
        .preflight()
        .is_err());

    // set_rect replaces declared LayoutRect without changing identity, order, or prior clones.
    let before_clone = free.clone();
    let updated = free.set_rect("hero", r1_next).unwrap();
    assert_eq!(updated.get_rect("hero"), Some(r1_next));
    assert_eq!(updated.get_rect(&named_path), Some(r1_next));
    assert_eq!(updated.free_panels()[1].path(), &named_path);
    assert_eq!(before_clone.get_rect("hero"), Some(r1));

    // Unified name uniqueness across grid and free panels + atomic failure.
    let mut mixed = Canvas::grid(1, 2)
        .unwrap()
        .panel(0, 0, sample_scatter(&[0.0, 1.0], &[0.0, 1.0]))
        .unwrap()
        .name_panel(0, 0, "grid_a")
        .unwrap()
        .panel_at(Text::new("note"), ("free_a", r0))
        .unwrap();
    assert!(mixed
        .clone()
        .panel_at(Text::new("dup"), ("grid_a", r0))
        .is_err());
    assert!(mixed
        .clone()
        .panel_at(Text::new("dup"), ("free_a", r0))
        .is_err());
    assert!(mixed
        .clone()
        .panel_at(Text::new("empty"), ("", r0))
        .is_err());
    assert!(mixed.clone().name_panel(0, 0, "free_a").is_err());
    assert!(mixed.clone().panel_named("free_a", Text::new("x")).is_err());
    assert_eq!(mixed.get_rect((0, 0)), None);
    assert_eq!(mixed.get_rect("grid_a"), None);
    assert!(mixed.set_panel_rect((0, 0), r1).is_err());
    assert!(mixed.set_panel_rect("grid_a", r1).is_err());
    assert_eq!(mixed.get_rect("free_a"), Some(r0));

    // Recipe capture (Full / Layout / Style) and apply_style explicitly reject free canvases and mixed free panels.
    for scope in [
        CanvasRecipeScope::Full,
        CanvasRecipeScope::Layout,
        CanvasRecipeScope::Style,
    ] {
        assert!(updated.get_recipe_with_scope(scope).is_err());
        assert!(mixed.get_recipe_with_scope(scope).is_err());
    }
    let grid_style = Canvas::grid(1, 1)
        .unwrap()
        .panel(0, 0, sample_scatter(&[0.0, 1.0], &[0.0, 1.0]))
        .unwrap()
        .get_recipe_with_scope(CanvasRecipeScope::Style)
        .unwrap();
    assert!(updated.clone().apply_style(&grid_style).is_err());
    assert!(mixed.clone().apply_style(&grid_style).is_err());
}

#[test]
fn free_canvas_real_measurement_quantization_and_hard_fit_rejection() {
    let prose = TextPanel::new(
        "Note",
        "Wrapping body text that occupies noticeably more vertical lines when the free canvas narrows.",
    )
    .unwrap();
    let box_rect = LayoutRect::fraction(0.1, 0.1, 0.4, 0.8).unwrap();
    let mut canvas = Canvas::free();
    let text_path = canvas.place_panel_at(prose, box_rect).unwrap();

    // Real natural measurement + constrained wrapping height under explicit width.
    let natural = canvas.render().unwrap();
    let nat_report = natural.layout_report().unwrap();
    assert!(nat_report.grid_cells().is_empty());
    assert!(nat_report.nodes()[0]
        .children()
        .iter()
        .all(|node| node.role() != LayoutRole::Grid));
    let wide = canvas.clone().width(760).render().unwrap();
    let narrow = canvas.clone().width(360).render().unwrap();
    assert!(
        narrow.height() > wide.height(),
        "narrower free canvas must wrap text into a taller derived height ({} vs {})",
        narrow.height(),
        wide.height()
    );
    // Narrower than the hard unbroken word width rejects explicitly rather than shrinking hard minimums.
    assert!(canvas.clone().width(160).preflight().is_err());

    // Exact size and physical size_with_unit place panels relative to parent content box.
    let fixed = canvas.clone().size(500, 320).render().unwrap();
    let fixed_report = fixed.layout_report().unwrap();
    let panel_rect = fixed_report.rect(&RectRef::panel(&text_path)).unwrap();
    let vp = fixed_report.viewport();
    assert!(panel_rect.left() > 0.0 && panel_rect.top() > 0.0);
    assert!(panel_rect.left() + panel_rect.width() < vp.width());
    assert!(panel_rect.top() + panel_rect.height() < vp.height());
    // Text metrics query resolves unnamed canonical free PanelPath.
    let metrics = fixed
        .text_metrics_in(&text_path, TextTarget::TextPanelTitle)
        .unwrap();
    assert!(metrics.page_ink_bounds().is_some());

    let mm_out = canvas
        .clone()
        .size_with_unit(120.0, 80.0, SizeUnit::Millimeter)
        .unwrap()
        .render()
        .unwrap();
    assert!(mm_out
        .layout_report()
        .unwrap()
        .rect(&RectRef::panel(&text_path))
        .is_ok());

    // Plot with local prose inside a fractional free box keeps plot_area inside its declared panel box.
    let plot_canvas = Canvas::free()
        .size(480, 320)
        .panel_at(
            sample_scatter(&[0.0, 10.0], &[0.0, 100.0]).title("Inset Plot"),
            ("chart", LayoutRect::fraction(0.15, 0.1, 0.7, 0.8).unwrap()),
        )
        .unwrap();
    let plot_out = plot_canvas.render().unwrap();
    let report = plot_out.layout_report().unwrap();
    let panel = report.rect(&RectRef::panel("chart")).unwrap();
    let area = report.rect(&RectRef::plot_area("chart")).unwrap();
    assert!(area.left() >= panel.left() && area.top() >= panel.top());
    assert!(area.left() + area.width() <= panel.left() + panel.width() + 1e-6);
    assert!(area.top() + area.height() <= panel.top() + panel.height() + 1e-6);
    assert!(plot_out
        .text_metrics_in(&PanelPath::from("chart"), TextTarget::Title)
        .unwrap()
        .page_ink_bounds()
        .is_some());

    // Fixed pixel box smaller than hard requirements rejects even under natural sizing (never shrinks hard minimums).
    let too_small = Canvas::free()
        .panel_at(
            sample_scatter(&[0.0, 1.0], &[0.0, 1.0]),
            LayoutRect::pixels(10.0, 10.0, 24.0, 24.0).unwrap(),
        )
        .unwrap();
    assert!(too_small.preflight().is_err());

    // Pixel box extending outside exact parent content box rejects.
    let outside = Canvas::free()
        .size(200, 180)
        .panel_at(
            Text::new("clip"),
            LayoutRect::pixels(10.0, 10.0, 200.0, 100.0).unwrap(),
        )
        .unwrap();
    assert!(outside.preflight().is_err());
}

#[test]
fn free_panels_cover_native_content_and_scientific_coordination() {
    let frac = |l, t, w, h| LayoutRect::fraction(l, t, w, h).unwrap();
    let svg_asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 40"><rect width="80" height="40" fill="steelblue"/></svg>"#,
    )
    .unwrap();
    let frozen = sample_scatter(&[0.0, 1.0], &[1.0, 0.0])
        .size(160, 120)
        .render()
        .unwrap();

    // Shared scientific registration: range_group, scale_group, Shared legend routed to free panel,
    // standalone Ticks, borrowed Axis::from_panel, authored LegendGroup, TextPanel, viewBox SVG in pixels, frozen Output.
    let mut canvas = Canvas::free()
        .size(760, 520)
        .legend_policy(CanvasLegendPolicy::Shared);
    let p_a = canvas
        .place_panel_at(
            colored_scatter(&[0.0, 2.0], &[1.0, 3.0], &["A", "B"]),
            ("a", frac(0.0, 0.0, 0.42, 0.48)),
        )
        .unwrap();
    let p_b = canvas
        .place_panel_at(
            colored_scatter(&[4.0, 6.0], &[2.0, 5.0], &["B", "C"]),
            frac(0.45, 0.0, 0.42, 0.48),
        )
        .unwrap();
    let shared_leg = canvas
        .place_panel_at(
            Legend::shared(),
            ("shared_leg", frac(0.88, 0.0, 0.12, 0.45)),
        )
        .unwrap();
    let borrowed_axis = canvas
        .place_panel_at(
            Axis::from_panel("a", AxisRef::X),
            frac(0.0, 0.50, 0.42, 0.14),
        )
        .unwrap();
    let standalone_axis = Axis::bottom((0.0, 10.0)).unwrap();
    let standalone_ticks = canvas
        .place_panel_at(Ticks::major(&standalone_axis), frac(0.45, 0.50, 0.42, 0.14))
        .unwrap();
    let authored_leg = canvas
        .place_panel_at(
            LegendGroup::swatches([OpaqueColor::rgb(20, 90, 160)])
                .unwrap()
                .labels(["Series"])
                .unwrap()
                .title("Manual"),
            frac(0.0, 0.68, 0.28, 0.28),
        )
        .unwrap();
    let note = canvas
        .place_panel_at(
            TextPanel::new("Note", "Free text panel").unwrap(),
            frac(0.30, 0.68, 0.28, 0.28),
        )
        .unwrap();
    let img = canvas
        .place_panel_at(
            PanelImage::new(&svg_asset),
            LayoutRect::pixels(440.0, 340.0, 100.0, 60.0).unwrap(),
        )
        .unwrap();
    let frozen_panel = canvas
        .place_panel_at(PanelImage::new(&frozen), frac(0.76, 0.68, 0.24, 0.30))
        .unwrap();

    let canvas = canvas
        .range_group(AxisRef::X, [PanelPath::from("a"), p_b.clone()])
        .unwrap()
        .scale_group(ScaleChannel::Color, [p_a.clone(), p_b.clone()])
        .unwrap();
    let rendered = canvas.render_with_results().unwrap();
    let svg_bytes = rendered.output().encode(Format::svg()).unwrap();
    assert_unique_svg_ids(std::str::from_utf8(&svg_bytes).unwrap());
    let report = rendered.output().layout_report().unwrap();
    assert!(report.grid_cells().is_empty());
    assert!(report.to_json().unwrap().contains("free_panel"));
    for path in [
        &p_a,
        &p_b,
        &shared_leg,
        &borrowed_axis,
        &standalone_ticks,
        &authored_leg,
        &note,
        &img,
        &frozen_panel,
    ] {
        assert!(report.rect(&RectRef::panel(path)).is_ok());
    }
    assert!(report.rect(&RectRef::plot_area("a")).is_ok());
    assert!(report.rect(&RectRef::plot_area(&p_b)).is_ok());
}

#[test]
fn free_canvas_shared_and_routed_legends_shrink_content_box() {
    // Legend::from_panel targeting a free plot in PerPlot mode.
    let routed_local = Canvas::free()
        .size(460, 260)
        .panel_at(
            colored_scatter(&[0.0, 1.0], &[1.0, 2.0], &["X", "Y"]),
            ("src", LayoutRect::fraction(0.0, 0.0, 0.72, 1.0).unwrap()),
        )
        .unwrap()
        .panel_at(
            Legend::from_panel("src"),
            ("dst", LayoutRect::fraction(0.75, 0.1, 0.25, 0.8).unwrap()),
        )
        .unwrap()
        .render()
        .unwrap();
    assert!(routed_local
        .layout_report()
        .unwrap()
        .rect(&RectRef::panel("dst"))
        .is_ok());

    // Outside Shared legend + root title shrink the parent content box before fractional LayoutRect placement.
    let outside_shared = Canvas::free()
        .title("Free Figure")
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel_at(
            colored_scatter(&[0.0, 1.0], &[1.0, 2.0], &["Alpha", "Beta"]),
            ("main", LayoutRect::fraction(0.0, 0.0, 1.0, 1.0).unwrap()),
        )
        .unwrap()
        .render()
        .unwrap();
    let out_report = outside_shared.layout_report().unwrap();
    let root_children = out_report.nodes()[0].children();
    assert!(root_children.iter().all(|n| n.role() != LayoutRole::Grid));
    let main_rect = out_report.rect(&RectRef::panel("main")).unwrap();
    let shared_node = root_children
        .iter()
        .find(|n| n.role() == LayoutRole::SharedLegend)
        .expect("outside shared legend node under Viewport");
    let title_node = root_children
        .iter()
        .find(|n| n.role() == LayoutRole::Title)
        .expect("root title node");
    assert!(
        main_rect.top() >= title_node.allocated().top() + title_node.allocated().height() - 1e-6
    );
    assert!(
        main_rect.left() + main_rect.width() <= shared_node.allocated().left() + 1e-6
            || main_rect.top()
                >= shared_node.allocated().top() + shared_node.allocated().height() - 1e-6
    );
}

#[test]
fn free_panels_stack_clip_and_pick_over_grid_and_split() {
    let base_plot = sample_scatter(&[0.0, 5.0, 10.0], &[0.0, 5.0, 10.0]).theme(Theme::science());
    let mid_plot = sample_scatter(&[0.0, 1.0], &[1.0, 0.0]).theme(Theme::publication());
    let top_plot = sample_scatter(&[0.0, 0.5, 1.0], &[0.5, 0.5, 0.5]).theme(Theme::nature());

    for make_base in [
        || Canvas::grid(1, 2).unwrap(),
        || Canvas::split([PositionComponent::fraction(0.55).unwrap()], []).unwrap(),
    ] {
        let mut canvas = make_base()
            .size(640, 360)
            .panel(0, 0, base_plot.clone())
            .unwrap()
            .name_panel(0, 0, "base")
            .unwrap()
            .panel(0, 1, Text::new("Right cell"))
            .unwrap();
        let mid_path = canvas
            .place_panel_at(
                mid_plot.clone(),
                ("mid", LayoutRect::fraction(0.18, 0.18, 0.45, 0.55).unwrap()),
            )
            .unwrap();
        let top_path = canvas
            .place_panel_at(
                top_plot.clone(),
                (
                    "top",
                    LayoutRect::pixels(180.0, 90.0, 220.0, 160.0).unwrap(),
                ),
            )
            .unwrap();

        let pick = canvas.render_for_picking().unwrap();
        let report = pick.output().layout_report().unwrap();
        assert_eq!(report.grid_cells().len(), 2);
        let root_children = report.nodes()[0].children();
        assert_eq!(root_children[0].role(), LayoutRole::Grid);
        assert!(root_children[1..]
            .iter()
            .any(|node| node.owner() == &mid_path));
        assert!(root_children[1..]
            .iter()
            .any(|node| node.owner() == &top_path));

        let top_panel = report.rect(&RectRef::panel("top")).unwrap();
        let top_area = report.rect(&RectRef::plot_area(&top_path)).unwrap();
        assert_eq!(
            report.rect(&RectRef::panel((0, 0))).unwrap(),
            report.rect(&RectRef::panel("base")).unwrap()
        );

        let batches = report.paint_order();
        let base_owner = PanelPath::root().panel(0, 0);
        let last_base = batches
            .iter()
            .rposition(|b| b.owner() == &base_owner)
            .unwrap();
        let first_mid = batches.iter().position(|b| b.owner() == &mid_path).unwrap();
        let last_mid = batches
            .iter()
            .rposition(|b| b.owner() == &mid_path)
            .unwrap();
        let first_top = batches.iter().position(|b| b.owner() == &top_path).unwrap();
        assert!(last_base < first_mid && last_mid < first_top);
        assert!(batches[first_top].clips().iter().any(|clip| {
            (clip.width() - top_panel.width()).abs() < 1e-3
                && (clip.height() - top_panel.height()).abs() < 1e-3
        }));

        let top_center = (
            top_area.left() + top_area.width() * 0.5,
            top_area.top() + top_area.height() * 0.5,
        );
        let top_hits = pick.hit_test_with_radius(top_center, 6.0).unwrap();
        assert!(!top_hits.is_empty());
        assert_eq!(top_hits[0].panel(), &top_path);

        let vis = pick
            .elements()
            .iter()
            .find(|el| el.panel() == &base_owner && el.visible_bounds().is_some())
            .unwrap()
            .visible_bounds()
            .unwrap();
        let base_hits = pick
            .hit_test_with_radius(
                (
                    vis.left() + vis.width() * 0.5,
                    vis.top() + vis.height() * 0.5,
                ),
                6.0,
            )
            .unwrap();
        assert!(base_hits.iter().any(|hit| hit.panel() == &base_owner));

        let top_elem = canvas
            .element_ref(
                ElementQuery::root()
                    .panel(top_path.clone())
                    .slot(LayerSlot::Primary),
            )
            .unwrap();
        assert_eq!(top_elem.panel(), &top_path);
        assert_eq!(canvas.plot_anchor(&base_owner), Some((0, 0)));
        assert_eq!(canvas.plot_anchor(&top_path), None);
    }
}
