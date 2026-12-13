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
fn shared_ranges_resolve_names_and_coordinates_to_the_same_actual_panels(
) -> lichtung_plot::Result<()> {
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
    let canvas = Canvas::grid(3, 1)?
        .size(640, 960)
        .panel(1, 0, child([0., 2.], "A", true))?
        .name_panel(1, 0, "overview")?
        .panel(0, 0, child([1., 4.], "B", true))?
        .panel(2, 0, child([10., 12.], "C", false))?;
    let group = |cell| {
        canvas.clone().range_group(
            AxisRef::X,
            [PanelPath::from("overview"), PanelPath::from(cell)],
        )
    };
    let err = group((1, 0)).err().expect("same anchor twice").to_string();
    assert!(err.contains("range group repeats panel (1, 0)"), "{err}");
    let svg = render_canvas(group((0, 0))?, "mixed-shared-domain")?;
    for label in ["A1", "A3", "B1", "B3", "C10", "C12"] {
        assert!(svg.contains(label), "{label}");
    }
    Ok(())
}

#[test]
fn reservations_are_real_spanning_minima_without_painted_content() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::{InkExtent, RectRef, ReservedSlot};
    let clear = lichtung_plot::Color::rgba(0, 0, 0, 0.)?;
    let theme = Theme::publication()
        .customize()
        .surfaces(lichtung_plot::theme::SurfaceTheme::new(clear, clear)?)
        .build()?;
    let canvas = Canvas::grid(2, 2)?.theme(theme).reserve(
        0,
        0,
        ReservedSlot::at_least(412., 180.)?.span(2, 2)?,
    )?;
    let report = canvas.layout_report()?;
    let slot = report.rect(&RectRef::slot(0, 0))?;
    assert!(slot.width() >= 412. && slot.height() >= 180.);
    assert_eq!(report.nodes()[0].ink(), InkExtent::Empty);
    assert!(report.paint_order().is_empty() && report.boundaries().is_empty());
    let err = canvas.clone().width(400).preflight().unwrap_err();
    assert!(
        err.to_string()
            .contains("assigned tracks cannot preserve their hard requirements"),
        "{err}"
    );
    let crossed = canvas
        .row_title(1, "Cannot split reserve")?
        .preflight()
        .unwrap_err();
    assert!(
        crossed
            .to_string()
            .contains("cut through a panel footprint"),
        "{crossed}"
    );
    Ok(())
}

#[test]
fn frozen_layout_report_retains_grid_ownership_and_closed_paint_order() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        elements::{LayerSlot, PointLayer},
        layout::{PaintRole, PanelPath, RectRef},
        TextTarget,
    };
    let plot = Plot::line(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [2., 3., 2.]),
    )
    .point_layer(PointLayer::new(
        NumericValues::new("x", [1.]),
        NumericValues::new("y", [2.5]),
    ));
    let output = Canvas::grid(1, 3)?
        .size(1000, 400)
        .column_header(2, 1, "Repeated")?
        .column_header(0, 2, "Repeated")?
        .panel_span(0, 0, 1, 2, plot)?
        .name_panel(0, 0, "overview")?
        .reserve(0, 2, (180., 150.))?
        .render()?;
    let report = output.layout_report()?;
    // Identical headers declared right-to-left still address track anchors, not ordinals.
    let header = |index| output.text_metrics(TextTarget::column_header(index));
    let bounds = report.rect(&RectRef::panel("overview"))?;
    let edge = bounds.left() + bounds.width();
    assert!(header(0)?.page_logical_bounds().unwrap().left() < edge);
    assert!(header(1).is_err());
    assert!(header(2)?.page_logical_bounds().unwrap().left() >= edge);

    // The span produces one closed pair of batches on the same actual owner.
    let owner = PanelPath::root().panel(0, 0);
    let area = report.rect(&RectRef::plot_area("overview"))?;
    let mut batches = report.paint_order().iter();
    let primary = batches
        .find(|batch| batch.owner() == &owner && batch.role() == PaintRole::Primary)
        .unwrap();
    let overlay = batches.next().expect("overlay immediately after primary");
    assert_eq!(overlay.owner(), &owner);
    assert_eq!(overlay.role(), PaintRole::Overlay);
    assert_eq!(overlay.reference().layer(), Some(LayerSlot::Added(0)));
    assert_eq!(primary.clips(), &[area]);
    assert_eq!(overlay.clips(), &[area]);
    assert!(report
        .boundaries()
        .iter()
        .any(|gap| gap.behind() == Some(primary.reference())
            && gap.ahead() == Some(overlay.reference())));
    Ok(())
}

#[test]
fn canvas_region_overwrite_frees_partial_owners_and_renders_only_replacement_anchors(
) -> lichtung_plot::Result<()> {
    let plot = |title| {
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 2.]),
        )
        .title(title)
    };
    let canvas = Canvas::grid(2, 3)?
        .panel_span(0, 0, 2, 2, plot("Removed A"))?
        .panel(
            0,
            2,
            lichtung_plot::layout::TextPanel::new("Removed B", "Body")?,
        )?
        .panel(1, 2, plot("Removed C"))?
        .set_panel(1, 1, plot("Removed X"))?
        // (0,0) lies outside X's footprint but was freed with the whole A owner.
        .panel(0, 0, plot("Edge neighbor"))?
        .set_panel_span(0, 1, 2, 2, plot("Joined replacement"))?;
    let svg = render_canvas(canvas, "region-overwrite")?;
    for removed in ["Removed A", "Removed B", "Removed C", "Removed X"] {
        assert!(!svg.contains(removed));
    }
    assert_eq!(svg.matches(">Edge neighbor</text>").count(), 1);
    assert_eq!(svg.matches(">Joined replacement</text>").count(), 1);
    Ok(())
}

#[test]
fn beeswarm_color_sources_share_only_actual_numeric_domains() -> lichtung_plot::Result<()> {
    use lichtung_plot::{guides::CanvasLegendPolicy, Color};
    let category = CategoryValues::new("category", ["A", "B"])?;
    let value = NumericValues::new("value", [0., 1.]);
    let mapped = |signal: [f64; 2]| {
        Plot::beeswarm_colored(
            category.clone(),
            value.clone(),
            NumericValues::new("signal", signal),
        )
        .color_label("Measured signal")
    };
    let fixed = Plot::beeswarm_colored(category.clone(), value.clone(), Color::hex("#1D457980")?);
    let page = Canvas::grid(1, 3)?
        .panel(0, 0, fixed)?
        .panel(0, 1, mapped([10., 20.]))?
        .panel(0, 2, mapped([20., 30.]))?
        .legend_policy(CanvasLegendPolicy::Shared)
        .size(1500, 500);
    let svg = render_canvas(page, "beeswarm-mixed-shared")?;
    assert_eq!(svg.matches(">Measured signal</text>").count(), 1);
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let colors = doc
        .descendants()
        .filter(|n| n.has_tag_name("circle"))
        .map(|n| n.attribute("fill").unwrap())
        .collect::<Vec<_>>();
    let [fixed_a, fixed_b, low, mid_left, mid_right, high] = colors.as_slice() else {
        panic!("{colors:?}")
    };
    assert_eq!((*fixed_a, *fixed_b), ("#1D4579", "#1D4579"));
    // 20 is the high endpoint in one source and the low endpoint in the other.
    assert_eq!(mid_left, mid_right);
    assert_ne!(mid_left, low);
    assert_ne!(mid_left, high);
    assert_ne!(low, high);
    Ok(())
}
