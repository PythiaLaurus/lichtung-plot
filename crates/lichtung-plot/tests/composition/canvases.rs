use super::*;

#[test]
fn text_only_canvas_reserves_its_local_clip_inside_the_panel_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::TextPanel,
        output::Format,
        text::{TextBounds, TextLayout, TextOverflow},
        Text,
    };
    let body = Text::new("Unbroken").layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(10.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, TextPanel::new("Title", body)?)?;
    canvas.preflight()?;
    let data = canvas.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&data).unwrap()).unwrap();
    for (source, clipped) in [("Title", false), ("Unbroken", true)] {
        let node = svg
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(source))
            .unwrap();
        assert_eq!(
            node.ancestors().any(|n| n.has_attribute("clip-path")),
            clipped
        );
    }
    Ok(())
}

#[test]
fn named_slots_select_the_same_owner_and_fill_the_declared_span() {
    use lichtung_plot::{
        elements::{ElementQuery, LayerSlot},
        layout::{PanelPath, ReservedSlot, TextPanel},
    };
    let plot = |title| {
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 2.]),
        )
        .title(title)
    };
    let at = |panel| ElementQuery::root().panel(panel).slot(LayerSlot::Primary);
    let coordinate = PanelPath::root().panel(0, 0);
    let name = PanelPath::root().panel_named("overview");
    let canvas = Canvas::grid(2, 2)
        .unwrap()
        .panel_span(0, 0, 2, 1, plot("Overview"))
        .unwrap()
        .reserve(
            0,
            1,
            ReservedSlot::at_least(220., 160.)
                .unwrap()
                .span(2, 1)
                .unwrap(),
        )
        .unwrap()
        .name_panel(0, 1, "detail")
        .unwrap();
    let reference = canvas.element_ref(at(coordinate.clone())).unwrap();
    let named = canvas.clone().name_panel(0, 0, "overview").unwrap();
    assert_eq!(named.element_ref(at(name)).unwrap(), reference);
    assert!(named.read_element(&reference).is_ok());
    assert_eq!(canvas.slots()[0].name(), None);

    let slots = named.slots();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].name(), Some("overview"));
    assert!(slots[0].is_filled());
    assert_eq!(slots[1].name(), Some("detail"));
    assert_eq!(
        (
            slots[1].row(),
            slots[1].column(),
            slots[1].row_span(),
            slots[1].column_span()
        ),
        (0, 1, 2, 1)
    );
    assert!(!slots[1].is_filled());
    assert_eq!(slots[1].reservation(), Some((220., 160.)));
    let covered = named.clone().name_panel(1, 0, "covered").err().unwrap();
    assert!(covered.to_string().contains("anchor (0, 0)"));
    assert!(named.clone().name_panel(0, 1, "overview").is_err());
    assert!(named
        .clone()
        .panel_named("overview", plot("Conflict"))
        .is_err());
    assert!(named.clone().panel(1, 1, plot("Covered")).is_err());

    let filled = named.clone().panel_named("detail", plot("Detail")).unwrap();
    assert_eq!(filled.slots()[1].row_span(), 2);
    assert!(filled.slots()[1].is_filled());
    assert_eq!(filled.slots()[1].reservation(), None);
    assert!(!named.slots()[1].is_filled());
    let by_anchor = named.clone().panel(0, 1, plot("Detail")).unwrap();
    assert_eq!(filled.slots(), by_anchor.slots());
    let svg = render_canvas(&filled, "named-grid").unwrap();
    assert_eq!(svg.matches(">Overview</text>").count(), 1);
    assert_eq!(svg.matches(">Detail</text>").count(), 1);

    let replaced = filled
        .set_panel_named("overview", TextPanel::new("Replacement", "Text").unwrap())
        .unwrap();
    assert_eq!(replaced.slots()[0].name(), Some("overview"));
    assert_eq!(replaced.slots()[0].row_span(), 2);
    assert!(replaced.read_element(&reference).is_err());
    let svg = render_canvas(replaced, "named-text-replacement").unwrap();
    assert!(svg.contains(">Replacement</text>"));
    assert!(!svg.contains(">Overview</text>"));
}

#[test]
fn shared_ranges_resolve_names_and_coordinates_to_the_same_actual_panels() {
    use lichtung_plot::{
        coordinates::{AxisRef, TickGeneration},
        formatting::NumericRangeOrigin,
        layout::PanelPath,
        NumericFormat,
    };

    let child = |x, prefix, shared| {
        Plot::scatter(
            NumericValues::new("x", x),
            NumericValues::new("y", [1., 2.]),
        )
        .x_tick_format(NumericFormat::default().prefix(prefix).unwrap())
        .x_tick_generation(TickGeneration::function(move |context| {
            let (lower, upper) = context.domain().data_limits().unwrap();
            if shared {
                assert_eq!(
                    context.domain().origin(),
                    NumericRangeOrigin::ParentResolved
                );
                assert!(lower <= 0. && (4. ..10.).contains(&upper));
                Ok(vec![1., 3.].into())
            } else {
                assert_eq!(context.domain().origin(), NumericRangeOrigin::Automatic);
                assert!(lower > 4. && lower <= 10. && upper >= 12.);
                Ok(vec![10., 12.].into())
            }
        }))
    };
    for (overview, detail) in [(0, 1), (1, 0)] {
        let canvas = Canvas::grid(3, 1)
            .unwrap()
            .size(640, 960)
            .panel(overview, 0, child([0., 2.], "A", true))
            .unwrap()
            .name_panel(overview, 0, "overview")
            .unwrap()
            .panel(detail, 0, child([1., 4.], "B", true))
            .unwrap()
            .name_panel(detail, 0, "detail")
            .unwrap()
            .panel(2, 0, child([10., 12.], "C", false))
            .unwrap();
        let named = canvas
            .clone()
            .range_group(AxisRef::X, ["overview", "detail"])
            .unwrap();
        let numeric = canvas
            .clone()
            .range_group(AxisRef::X, [(overview, 0), (detail, 0)])
            .unwrap();
        let svg = render_canvas(&named, "named-shared-domain").unwrap();
        assert_eq!(
            svg,
            render_canvas(numeric, "numeric-shared-domain").unwrap()
        );
        for label in ["A1", "A3", "B1", "B3", "C10", "C12"] {
            assert!(svg.contains(label), "{label}");
        }
        assert!(canvas.clone().range_group(AxisRef::X, ["unknown"]).is_err());
        assert!(canvas
            .clone()
            .range_group(
                AxisRef::X,
                [PanelPath::from("overview"), PanelPath::from((overview, 0)),]
            )
            .is_err());
        assert!(named.range_group(AxisRef::X, [(detail, 0)]).is_err());
        assert!(canvas.clone().range_group(AxisRef::Y, ["overview"]).is_ok());
        assert!(canvas
            .range_group(AxisRef::Floating("aux".into()), ["overview"])
            .is_err());
    }
    let declared_first = Canvas::grid(2, 1)
        .unwrap()
        .range_group(AxisRef::X, [(0, 0), (1, 0)])
        .unwrap()
        .panel(0, 0, child([0., 2.], "A", true))
        .unwrap()
        .panel(1, 0, child([1., 4.], "B", true))
        .unwrap();
    declared_first.preflight().unwrap();
}

#[test]
fn reservations_are_real_spanning_minima_without_painted_content() {
    use lichtung_plot::layout::{InkExtent, ReservedSlot};
    let canvas = Canvas::grid(2, 2)
        .unwrap()
        .reserve(
            0,
            0,
            ReservedSlot::at_least(412., 180.)
                .unwrap()
                .span(2, 2)
                .unwrap(),
        )
        .unwrap();
    let frozen = canvas.render().unwrap();
    assert!(frozen.width() >= 412. && frozen.height() >= 180.);
    let svg = render_canvas(&canvas, "blank-spanning-reservation").unwrap();
    assert!(!svg.contains("<text") && !svg.contains("<circle"));
    assert!(canvas
        .elements(lichtung_plot::elements::ElementQuery::root())
        .unwrap()
        .is_empty());
    assert!(canvas.clone().size(400, 180).preflight().is_err());
    let transparent = lichtung_plot::Color::rgba(0, 0, 0, 0.).unwrap();
    let transparent_theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let empty = canvas
        .clone()
        .theme(transparent_theme.clone())
        .layout_report()
        .unwrap();
    assert_eq!(empty.nodes()[0].ink(), InkExtent::Empty);
    assert!(empty.paint_order().is_empty());
    assert!(empty.boundaries().is_empty());
    let header = canvas
        .clone()
        .theme(transparent_theme)
        .column_header(0, 2, "Only header")
        .unwrap()
        .layout_report()
        .unwrap();
    assert!(matches!(
        header.nodes()[0].children()[0].ink(),
        InkExtent::Bounds(_)
    ));
    assert_eq!(header.paint_order().len(), 1);
    let crossed = canvas
        .row_title(1, "Cannot split reserve")
        .unwrap()
        .preflight()
        .unwrap_err();
    assert!(crossed
        .to_string()
        .contains("cut through a panel footprint"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one accepted Canvas witnesses allocation, occupancy, paint adjacency and immutable readback"
)]
fn frozen_layout_report_retains_grid_ownership_and_closed_paint_order() {
    use lichtung_plot::{
        elements::{LayerSlot, PointLayer},
        guides::{LegendPolicy, LegendPosition},
        layout::{
            GridCellState, InkExtent, LayoutRole, PaintRole, PanelPath, Rect, RectRef,
            ReservedSlot, TextPanel,
        },
        TextTarget,
    };
    let plot = Plot::line(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [2., 3., 2.]),
    )
    .point_layer(
        PointLayer::new(
            NumericValues::new("x", [1.]),
            NumericValues::new("y", [2.5]),
        )
        .legend_label("Observed"),
    )
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRight));
    let canvas = Canvas::grid(2, 3)
        .unwrap()
        .size(1200, 800)
        .title("Report title")
        .column_header(2, 1, "Report header")
        .unwrap()
        .column_header(0, 2, "Report header")
        .unwrap()
        .row_header(1, 1, "Detail")
        .unwrap()
        .panel_span(0, 0, 1, 2, plot)
        .unwrap()
        .name_panel(0, 0, "overview")
        .unwrap()
        .reserve(
            0,
            2,
            ReservedSlot::at_least(180., 300.)
                .unwrap()
                .span(2, 1)
                .unwrap(),
        )
        .unwrap()
        .name_panel(0, 2, "photo")
        .unwrap()
        .panel(1, 0, TextPanel::new("Notes", "Independent prose.").unwrap())
        .unwrap();
    let output = canvas.render().unwrap();
    let report = output.layout_report().unwrap();
    assert_eq!(
        report.viewport(),
        Rect::new(0., 0., output.width(), output.height()).unwrap()
    );
    assert_eq!(
        report.rect(&RectRef::viewport()).unwrap(),
        report.viewport()
    );
    assert_eq!(
        report
            .grid_cells()
            .iter()
            .map(lichtung_plot::layout::GridCellReport::state)
            .collect::<Vec<_>>(),
        [
            GridCellState::Filled,
            GridCellState::Covered,
            GridCellState::Reserved,
            GridCellState::Filled,
            GridCellState::Empty,
            GridCellState::Covered,
        ]
    );
    let owner = PanelPath::root().panel(0, 0);
    let allocation = report.rect(&RectRef::panel("overview")).unwrap();
    assert_eq!(
        allocation,
        report.rect(&RectRef::panel(owner.clone())).unwrap()
    );
    let area = report.rect(&RectRef::plot_area("overview")).unwrap();
    assert!(area.width() < allocation.width());
    let grid = &report.nodes()[0].children()[0];
    let legend = grid.children()[0]
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::Legend)
        .unwrap();
    assert_eq!(
        report.rect(legend.rect_ref().unwrap()).unwrap(),
        legend.allocated()
    );
    assert!(legend.allocated().left() > area.left() + area.width());
    // The report keeps declaration order, while text targets use the
    // Canvas getters' track anchors even for identical, reversed headers.
    let bounds = |target| {
        output
            .text_metrics(target)
            .unwrap()
            .page_logical_bounds()
            .unwrap()
    };
    assert!(
        bounds(TextTarget::column_header(0)).left() < bounds(TextTarget::column_header(2)).left()
    );
    assert!(canvas.get_column_header(1).is_none());
    assert!(output.text_metrics(TextTarget::column_header(1)).is_err());
    assert!(canvas.get_row_header(0).is_none());
    assert!(output.text_metrics(TextTarget::row_header(0)).is_err());
    assert!(output.text_metrics(TextTarget::row_header(1)).is_ok());
    let header = grid
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::ColumnHeader)
        .unwrap();
    assert!(header.allocated().top() < allocation.top());
    assert_eq!(
        report.rect(header.rect_ref().unwrap()).unwrap(),
        header.allocated()
    );
    assert!(report.nodes()[0]
        .children()
        .iter()
        .any(|node| node.role() == LayoutRole::Title));
    let slot = report.rect(&RectRef::slot(0, 2)).unwrap();
    assert!(slot.width() >= 180. && slot.height() >= 300.);
    let reserved = &report.nodes()[0].children()[0].children()[1];
    assert_eq!(reserved.role(), LayoutRole::ReservedSlot);
    assert_eq!(reserved.measured(), Some((180., 300.)));
    assert_eq!(reserved.ink(), InkExtent::Empty);
    assert!(reserved.clips().is_empty());
    assert!(report
        .rect(&RectRef::slot(1, 2))
        .unwrap_err()
        .to_string()
        .contains("anchor (0, 2)"));
    assert!(report.rect(&RectRef::slot(1, 1)).is_err());
    assert!(report.rect(&RectRef::panel("photo")).is_err());
    let batches = report.paint_order();
    assert_eq!(batches[0].role(), PaintRole::RootSurface);
    let primary = batches
        .iter()
        .position(|batch| batch.owner() == &owner && batch.role() == PaintRole::Primary)
        .unwrap();
    let overlay = &batches[primary + 1];
    assert_eq!(overlay.owner(), &owner);
    assert_eq!(overlay.role(), PaintRole::Overlay);
    assert_eq!(overlay.reference().layer(), Some(LayerSlot::Added(0)));
    assert_eq!(batches[primary].clips(), overlay.clips());
    assert_eq!(batches[primary].clips(), &[area]);
    assert!(report.boundaries().iter().any(|boundary| {
        boundary.behind() == Some(batches[primary].reference())
            && boundary.ahead() == Some(overlay.reference())
    }));
    assert!(!batches
        .iter()
        .any(|batch| batch.owner() == &PanelPath::root().panel(0, 2)));
    assert_eq!(canvas.layout_report().unwrap(), *report);
    let changed = canvas.name_panel(0, 0, "changed").unwrap();
    assert!(changed
        .layout_report()
        .unwrap()
        .rect(&RectRef::panel("overview"))
        .is_err());
    assert_eq!(
        report.rect(&RectRef::panel("overview")).unwrap(),
        allocation
    );
}

#[test]
fn canvas_region_overwrite_frees_partial_owners_and_renders_only_replacement_anchors() {
    let plot = |title| {
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 2.]),
        )
        .title(title)
    };
    let canvas = Canvas::grid(2, 3)
        .unwrap()
        .panel_span(0, 0, 2, 2, plot("Removed A"))
        .unwrap()
        .panel(
            0,
            2,
            lichtung_plot::layout::TextPanel::new("Removed B", "Body").unwrap(),
        )
        .unwrap()
        .panel(1, 2, plot("Removed C"))
        .unwrap()
        .set_panel(1, 1, plot("Removed X"))
        .unwrap()
        // (0,0) lies outside X's footprint but was freed with the whole A owner.
        .panel(0, 0, plot("Edge neighbor"))
        .unwrap()
        .set_panel_span(0, 1, 2, 2, plot("Joined replacement"))
        .unwrap();
    let svg = render_canvas(canvas, "region-overwrite").unwrap();
    for removed in ["Removed A", "Removed B", "Removed C", "Removed X"] {
        assert!(!svg.contains(removed));
    }
    assert_eq!(svg.matches(">Edge neighbor</text>").count(), 1);
    assert_eq!(svg.matches(">Joined replacement</text>").count(), 1);
    assert_unique_svg_ids(&svg);
}

#[test]
fn beeswarm_color_sources_share_only_actual_numeric_domains() {
    use lichtung_plot::{guides::CanvasLegendPolicy, scales::AccentPalette, Color};

    let category = CategoryValues::new("category", ["A", "A", "B"]).unwrap();
    let value = NumericValues::new("value", [0., 1., 2.]);
    let base = Theme::publication();
    let marks = base
        .marks()
        .clone()
        .accents(AccentPalette::new([OpaqueColor::rgb(21, 97, 149)]).unwrap())
        .unwrap();
    let theme = base.customize().marks(marks).build().unwrap();
    let plain = Plot::beeswarm(category.clone(), value.clone()).theme(theme);
    let fixed = Plot::beeswarm_colored(
        category.clone(),
        value.clone(),
        Color::hex("#1D457980").unwrap(),
    );
    let mapped = Plot::beeswarm_colored(
        category,
        value,
        NumericValues::new("signal", [0., 50., 100.]),
    )
    .color_label("Measured signal");

    let plain_svg = render_svg(&plain, "beeswarm-theme").unwrap();
    let fixed_svg = render_svg(&fixed, "beeswarm-fixed").unwrap();
    let mapped_svg = render_svg(&mapped, "beeswarm-mapped").unwrap();
    for svg in [&plain_svg, &fixed_svg, &mapped_svg] {
        assert_eq!(svg.matches("<circle ").count(), 3);
    }
    assert_eq!(plain_svg.matches("fill=\"#156195\"").count(), 3);
    assert_eq!(fixed_svg.matches("fill=\"#1D4579\"").count(), 3);
    assert!(fixed_svg.contains("fill-opacity=\"0.5019607843137255\""));
    assert!(!plain_svg.contains("<linearGradient"));
    assert!(!fixed_svg.contains("<linearGradient"));
    assert_eq!(mapped_svg.matches("<linearGradient").count(), 1);
    assert_eq!(mapped_svg.matches(">Measured signal</text>").count(), 1);
    assert!(plain
        .clone()
        .color_label("Absent color")
        .preflight()
        .is_err());

    let page = Canvas::grid(1, 3)
        .unwrap()
        .panel(0, 0, plain)
        .unwrap()
        .panel(0, 1, fixed)
        .unwrap()
        .legend_policy(CanvasLegendPolicy::Shared)
        .size(1800, 650);
    let unmapped = render_canvas(&page, "beeswarm-unmapped-shared").unwrap();
    assert_eq!(unmapped.matches("<circle ").count(), 6);
    assert!(!unmapped.contains("<linearGradient"));
    let svg = render_canvas(page.panel(0, 2, mapped).unwrap(), "beeswarm-mixed-shared").unwrap();
    assert_eq!(svg.matches("<circle ").count(), 9);
    assert_eq!(svg.matches("<linearGradient").count(), 1);
    assert_eq!(svg.matches(">Measured signal</text>").count(), 1);
    assert_eq!(svg.matches("fill=\"#156195\"").count(), 3);
    assert_eq!(svg.matches("fill=\"#1D4579\"").count(), 3);
}
