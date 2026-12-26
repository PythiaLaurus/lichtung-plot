use lichtung_plot::{
    coordinates::AxisRef,
    errors::{AddressRole, DiagnosticKind},
    guides::CanvasLegendPolicy,
    kind,
    layout::{GridGap, Insets, RectRef, ReservedSlot, SizeUnit, TextPanel, TrackSize},
    output::Format,
    Canvas, CategoryValues, NumericFormat, NumericValues, Output, Plot, Text, Theme,
};

fn selectable(output: &Output) -> String {
    String::from_utf8(
        output
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

fn assert_complete_source(document: &roxmltree::Document<'_>, source: &str) {
    let words = document
        .descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| node.text())
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>();
    let required = source.split_whitespace().collect::<Vec<_>>();
    assert!(!required.is_empty());
    assert_eq!(
        words
            .windows(required.len())
            .filter(|words| *words == required)
            .count(),
        1,
        "the complete source must occur exactly once: {source}"
    );
}

fn caption() -> String {
    format!(
        "CaptionBegin {}CaptionEnd",
        "Measurements retain every observation and its scientific identity while complete explanatory prose reflows at the selected width without shrinking fonts omitting words or changing the requested geometry. ".repeat(2)
    )
}

fn scatter() -> Plot<kind::Scatter> {
    Plot::scatter(
        NumericValues::new("dose", [0.0, 1.0, 2.0, 3.0]),
        NumericValues::new("response", [1.0, 3.0, 2.0, 4.0]),
    )
}

#[test]
fn physical_pages_keep_exact_viewport_and_raster_rounding() {
    let output = scatter()
        .size_with_unit(210.0, 297.0, SizeUnit::Millimeter)
        .unwrap()
        .render()
        .unwrap();
    let physical = output.physical_size().unwrap();
    assert_eq!((physical.width(), physical.height()), (210.0, 297.0));
    assert_eq!(physical.unit(), SizeUnit::Millimeter);
    assert_eq!(
        (output.width(), output.height()),
        (100_800.0 / 127.0, 142_560.0 / 127.0)
    );
    let viewport = output.layout_report().unwrap().viewport();
    assert_eq!(
        (viewport.width(), viewport.height()),
        (output.width(), output.height())
    );
    let svg = selectable(&output);
    let document = roxmltree::Document::parse(&svg).unwrap();
    let root = document.root_element();
    assert_eq!(root.attribute("width"), Some("210mm"));
    assert_eq!(root.attribute("height"), Some("297mm"));
    assert_eq!(
        root.attribute("viewBox"),
        Some(format!("0 0 {} {}", output.width(), output.height()).as_str())
    );
    let png = output.encode(Format::png()).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().size(), (2480, 3508));
}

fn mixed_canvas(caption: &str, replace_children: bool) -> Canvas {
    let child = |name: &str| {
        let plot = scatter()
            .x_tick_format(NumericFormat::default().prefix(format!("{name}:")).unwrap())
            .hue(
                CategoryValues::new("treatment", ["Control", "Exposed", "Control", "Exposed"])
                    .unwrap(),
            )
            .title(format!("{name} panel title"));
        if replace_children {
            plot.size(0, 0).width(0).max_width(0)
        } else {
            plot
        }
    };
    Canvas::grid(2, 2)
        .unwrap()
        .panel(0, 0, child("First"))
        .unwrap()
        .panel_span(0, 1, 2, 1, child("Second"))
        .unwrap()
        .panel(
            1,
            0,
            TextPanel::new(
                "Interpretation",
                "A complete prose cell alongside two scientific panels. 0.125% remains literal caller text.",
            )
            .unwrap(),
        )
        .unwrap()
        .column_header(0, 2, "Shared scientific observations")
        .unwrap()
        .range_group(AxisRef::X, [(0, 0), (0, 1)])
        .unwrap()
        .legend_policy(CanvasLegendPolicy::Shared)
        .caption(caption)
}

#[test]
fn mixed_canvas_keeps_complete_content_and_ignores_standalone_child_requests() {
    let caption = caption();
    let render = |replace| {
        mixed_canvas(&caption, replace)
            .max_width(1101)
            .render()
            .unwrap()
    };
    let scene = render(false);
    let replaced = render(true);
    assert!(scene.width() <= 1101.0);
    assert_eq!(
        scene.layout_report().unwrap(),
        replaced.layout_report().unwrap()
    );
    assert!(
        replaced
            .text_metrics(lichtung_plot::TextTarget::caption())
            .unwrap()
            .line_count()
            > 1
    );
    let svg = selectable(&replaced);
    let document = roxmltree::Document::parse(&svg).unwrap();
    for source in [
        "First panel title",
        "Second panel title",
        "Shared scientific observations",
        "Control",
        "Exposed",
        "Interpretation",
        "A complete prose cell alongside two scientific panels. 0.125% remains literal caller text.",
        &caption,
    ] {
        assert_complete_source(&document, source);
    }
    assert!(svg.contains(">First:") && svg.contains(">Second:"));
}

fn compact_theme() -> Theme {
    let base = Theme::publication();
    let composition = base
        .composition()
        .clone()
        .root_padding(Insets::zero())
        .unwrap()
        .canvas_grid_gap(GridGap::zero())
        .unwrap();
    base.customize().composition(composition).build().unwrap()
}

fn cell_widths(output: &Output) -> Vec<f64> {
    output
        .layout_report()
        .unwrap()
        .grid_cells()
        .iter()
        .map(|cell| cell.allocated().width())
        .collect()
}

#[test]
fn weighted_tracks_raise_real_spans_equally_before_sharing_surplus() {
    let theme = compact_theme();
    let canvas = |width: u32| {
        Canvas::grid(2, 2)
            .unwrap()
            .theme(theme.clone())
            .size(width, 100)
            .reserve(0, 0, ReservedSlot::at_least(80.0, 40.0).unwrap())
            .unwrap()
            .reserve(0, 1, ReservedSlot::at_least(80.0, 40.0).unwrap())
            .unwrap()
            .reserve(
                1,
                0,
                ReservedSlot::at_least(320.0, 40.0)
                    .unwrap()
                    .span(1, 2)
                    .unwrap(),
            )
            .unwrap()
            .column_track(0, TrackSize::weight(1.0).unwrap())
            .unwrap()
            .column_track(1, TrackSize::weight(3.0).unwrap())
            .unwrap()
    };
    for (width, expected) in [(320, vec![160.0, 160.0]), (560, vec![220.0, 340.0])] {
        let output = canvas(width).render().unwrap();
        let widths = cell_widths(&output);
        assert_eq!(&widths[..2], expected.as_slice());
    }
}

#[test]
fn weighted_track_preserves_content_preference_and_shrinks() {
    let base = Canvas::grid(1, 1)
        .unwrap()
        .theme(compact_theme())
        .panel(0, 0, Text::new("station one station two station three"))
        .unwrap();
    let natural = base
        .clone()
        .column_track(0, TrackSize::natural())
        .unwrap()
        .render()
        .unwrap();
    let weighted = base
        .clone()
        .column_track(0, TrackSize::weight(1.0).unwrap())
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(
        (weighted.width(), weighted.height()),
        (natural.width(), natural.height())
    );

    let narrow = base
        .width(160)
        .column_track(0, TrackSize::weight(1.0).unwrap())
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(cell_widths(&narrow), vec![160.0]);
    assert!(narrow.height() > natural.height());
    let display = selectable(&narrow);
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert_complete_source(&doc, "station one station two station three");
}

#[test]
fn fixed_track_failures_keep_header_and_nested_owners() {
    let theme = compact_theme();
    let header = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme.clone())
        .reserve(0, 0, ReservedSlot::at_least(20.0, 40.0).unwrap())
        .unwrap()
        .column_track(0, TrackSize::fixed(80.0).unwrap())
        .unwrap()
        .column_header(
            0,
            1,
            "A very long column header that definitely cannot fit eighty pixels",
        )
        .unwrap();
    let err = header.render().unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected header layout conflict: {err}")
    };
    assert_eq!(
        reason.address.segments().last().unwrap().role,
        AddressRole::CanvasHeader
    );

    let child = Canvas::grid(1, 2)
        .unwrap()
        .theme(theme.clone())
        .reserve(0, 0, ReservedSlot::at_least(20.0, 20.0).unwrap())
        .unwrap()
        .reserve(0, 1, (20., 20.))
        .unwrap()
        .column_track(0, TrackSize::fixed(80.0).unwrap())
        .unwrap()
        .column_track(1, TrackSize::fixed(120.0).unwrap())
        .unwrap();
    let parent = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .subgrid(0, 0, child)
        .unwrap();
    let out = parent.clone().render().unwrap();
    assert!((out.width() - 200.0).abs() < 0.001);
    for (col, width) in [(0, 80_f64), (1, 120_f64)] {
        let slot = RectRef::slot(0, col).slot_owner((0, 0)).unwrap();
        assert_eq!(
            out.layout_report()
                .unwrap()
                .rect(&slot)
                .unwrap()
                .width()
                .to_bits(),
            width.to_bits()
        );
    }
    let err = parent.size(199, 100).render().unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected parent grid conflict: {err}")
    };
    assert_eq!(
        reason.address.segments().last().unwrap().role,
        AddressRole::CanvasGrid
    );
}

#[test]
fn aspect_track_uses_settled_opposite_and_rejects_content_hard_conflict(
) -> lichtung_plot::Result<()> {
    let base = Canvas::grid(1, 1)?
        .theme(compact_theme())
        .row_track(0, TrackSize::fixed(100.0)?)?
        .column_track(0, TrackSize::aspect(0, 2.0)?)?;
    let forward = base.clone().reserve(0, 0, (10.0, 10.0))?.render()?;
    assert_eq!(cell_widths(&forward), vec![200.0]);

    let err = base.reserve(0, 0, (250.0, 10.0))?.render().unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected layout conflict");
    };
    assert_eq!(
        reason.address.segments().last().unwrap().role,
        AddressRole::CanvasCell
    );
    Ok(())
}

#[test]
fn aspect_rows_share_one_provider_in_a_natural_span() -> lichtung_plot::Result<()> {
    let span = Canvas::grid(2, 1)?
        .theme(compact_theme())
        .row_track(0, TrackSize::aspect(0, 2.0)?)?
        .row_track(1, TrackSize::aspect(0, 2.0)?)?
        .reserve(0, 0, ReservedSlot::at_least(1.0, 100.0)?.span(2, 1)?)?;
    let natural = span.clone().render()?;
    assert_eq!((natural.width(), natural.height()), (100.0, 100.0));
    let assigned = span.size(110, 120).render()?;
    let both = assigned.layout_report()?.rect(&RectRef::slot(0, 0))?;
    assert_eq!((both.width(), both.height()), (110., 110.));
    let cells = assigned.layout_report()?.grid_cells();
    assert_eq!(
        (cells[0].allocated().height(), cells[1].allocated().height()),
        (55., 55.)
    );
    Ok(())
}

#[test]
fn aspect_span_preserves_total_height_at_the_rounding_boundary() -> lichtung_plot::Result<()> {
    // A+B=110, so the remaining row round(A/2) must fit exactly 20.
    let page = Canvas::grid(3, 2)?
        .theme(compact_theme())
        .size(110, 130)
        .column_track(0, TrackSize::weight(5.0)?)?
        .column_track(1, TrackSize::weight(1.0)?)?
        .row_track(0, TrackSize::aspect(0, 1.0)?)?
        .row_track(1, TrackSize::aspect(0, 2.0)?)?
        .row_track(2, TrackSize::aspect(1, 1.0)?)?
        .reserve(0, 0, ReservedSlot::at_least(110.0, 1.0)?.span(1, 2)?)?
        .reserve(2, 1, (50.0, 50.0))?;
    let quantum = 1.0 / 1024.0;
    let report = page
        .clone()
        .reserve(1, 0, (40.0 + quantum, 20.0))?
        .layout_report()?;
    let middle = report.rect(&RectRef::slot(1, 0))?;
    assert_eq!((middle.width(), middle.height()), (40.0 + quantum, 20.0));
    let err = page
        .reserve(1, 0, (40.0 + 2.0 * quantum, 20.0))?
        .layout_report()
        .unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected track conflict: {err}")
    };
    assert_eq!(
        reason.address.segments().last().unwrap().role,
        AddressRole::CanvasGrid
    );
    Ok(())
}

#[test]
fn overlapping_aspect_spans_can_share_the_middle_column() -> lichtung_plot::Result<()> {
    let mut page = Canvas::grid(3, 3)?.theme(compact_theme()).size(130, 190);
    for i in 0..3 {
        page = page
            .row_track(i, TrackSize::aspect(i, 1.0)?)?
            .column_track(i, TrackSize::weight(1.0)?)?;
    }
    let report = page
        .reserve(0, 0, ReservedSlot::at_least(1.0, 100.0)?.span(2, 1)?)?
        .reserve(1, 1, ReservedSlot::at_least(1.0, 100.0)?.span(2, 1)?)?
        .layout_report()?;
    assert!(report.rect(&RectRef::slot(0, 0))?.height() >= 100.0);
    assert!(report.rect(&RectRef::slot(1, 1))?.height() >= 100.0);
    let cells = report.grid_cells();
    let mut full = 0.;
    for index in [0, 4, 8] {
        let r = cells[index].allocated();
        assert_eq!(r.height().to_bits(), r.width().to_bits());
        full += r.width();
    }
    assert_eq!(f64::to_bits(full), 130_f64.to_bits());
    // Both covers need 100 units; 130 total leaves at least 70 shared.
    assert!(cells[4].allocated().width() >= 70.);
    Ok(())
}

#[test]
fn minmax_bound_reports_offending_child() {
    let track = |required| {
        Canvas::grid(1, 2)
            .unwrap()
            .theme(compact_theme())
            .reserve(0, 0, (20., 40.))
            .unwrap()
            .reserve(0, 1, ReservedSlot::at_least(required, 40.0).unwrap())
            .unwrap()
            .column_track(1, TrackSize::minmax(20.0, 80.0).unwrap())
            .unwrap()
    };
    assert_eq!(
        cell_widths(&track(80.).render().unwrap())[1].to_bits(),
        80_f64.to_bits()
    );
    let err = track(90.).render().unwrap_err();

    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected layout conflict");
    };
    let cell = reason.address.segments().last().unwrap();
    assert_eq!((cell.role, cell.slot_index), (AddressRole::CanvasCell, 1));
}

#[test]
fn canvas_axis_titles_reserve_outer_bands_without_replacing_child_titles(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::PanelPath,
        text::{TextFrame, TextLayout},
        TextTarget,
    };

    // The nested unwrapped preference exceeds the outer page width.
    let inner_title =
        "Hourly temperature measurements collected by the independent coastal stations";
    let child = scatter().x_label("Local dose").y_label("Local response");
    let inner = Canvas::grid(1, 1)?.panel(0, 0, child)?.x_label(inner_title);
    let x = Text::new("Elapsed time across every station")
        .layout(TextLayout::default().frame(TextFrame::pill()));
    let page = Canvas::grid(1, 1)?
        .panel(0, 0, inner)?
        .x_label(x)
        .y_label("Root response")
        .size(520, 500);
    let out = page.render()?;
    let axis = TextTarget::axis_title;
    let root_x = out.text_metrics(axis(AxisRef::X))?;
    let root_y = out.text_metrics(axis(AxisRef::Y))?;
    let panel = PanelPath::from((0, 0));
    let bounds = out.layout_report()?.rect(&RectRef::panel(panel.clone()))?;
    let bottom = root_x.page_ink_bounds().unwrap();
    let left = root_y.page_ink_bounds().unwrap();
    assert!(bottom.top() >= bounds.top() + bounds.height());
    assert!(left.left() + left.width() <= bounds.left());
    assert!(root_x.frame_bounds().is_some());
    assert!(left.height() > left.width());
    let inner_x = out.text_metrics_in(&panel, axis(AxisRef::X))?;
    assert!(inner_x.line_count() > 1);
    let nested = inner_x.page_ink_bounds().unwrap();
    assert!(nested.top() + nested.height() <= bottom.top());
    let raw = selectable(&out);
    let doc = roxmltree::Document::parse(&raw).unwrap();
    for label in [
        "Local dose",
        "Local response",
        inner_title,
        "Root response",
        "Elapsed time across every station",
    ] {
        assert_complete_source(&doc, label);
    }
    Ok(())
}

#[test]
fn height_uses_natural_width_and_replaces_the_page() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::SizeRequest;
    let natural = scatter().render()?;
    let plot = scatter()
        .size_with_unit(8., 6., SizeUnit::Inch)?
        .height(800);
    assert_eq!(plot.get_size(), Some(SizeRequest::Height(800.)));
    let output = plot.render()?;
    assert_eq!((output.width(), output.height()), (natural.width(), 800.));
    assert_eq!(output.physical_size(), None);
    assert!(plot.height(0).preflight().is_err());
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, scatter().height(0))?;
    let width = canvas.render()?.width();
    let canvas = canvas.size(0, 0).height(800);
    let output = canvas.render()?;
    assert_eq!((output.width(), output.height()), (width, 800.));
    assert_eq!(canvas.clear_size().get_size(), None);
    Ok(())
}
