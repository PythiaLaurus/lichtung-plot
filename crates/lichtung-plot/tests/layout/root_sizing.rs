use lichtung_plot::{
    coordinates::AxisRef,
    errors::{AddressRole, DiagnosticKind},
    guides::CanvasLegendPolicy,
    kind,
    layout::{GridGap, Insets, ReservedSlot, SizeUnit, TextPanel, TrackSize},
    output::Format,
    recipe::CanvasRecipeScope,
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
        "Measurements retain every observation and its scientific identity while complete explanatory prose reflows at the selected width without shrinking fonts omitting words or changing the requested geometry. ".repeat(8)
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
    let svg = selectable(&replaced);
    let document = roxmltree::Document::parse(&svg).unwrap();
    for source in [
        "First panel title",
        "Second panel title",
        "Shared scientific observations",
        "Control",
        "0.125% remains literal caller text.",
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
    let theme = compact_theme();
    let text = || {
        Canvas::grid(1, 1)
            .unwrap()
            .theme(theme.clone())
            .panel(0, 0, Text::new("station one station two station three"))
            .unwrap()
    };
    let natural = text()
        .column_track(0, TrackSize::natural())
        .unwrap()
        .render()
        .unwrap();
    let weighted = text()
        .column_track(0, TrackSize::weight(1.0).unwrap())
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(
        (weighted.width(), weighted.height()),
        (natural.width(), natural.height())
    );
    let preferred_height = natural.height();

    let natural = text()
        .width(160)
        .column_track(0, TrackSize::natural())
        .unwrap()
        .render()
        .unwrap();
    let weighted = text()
        .width(160)
        .column_track(0, TrackSize::weight(1.0).unwrap())
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(
        (weighted.width(), weighted.height()),
        (natural.width(), natural.height())
    );
    assert_eq!(cell_widths(&weighted), vec![160.0]);
    assert!(weighted.height() > preferred_height);
}

#[test]
fn natural_nested_and_header_tracks_keep_their_owners_and_reflow() {
    let theme = compact_theme();
    let natural = |width: u32| {
        Canvas::grid(1, 1)
            .unwrap()
            .theme(theme.clone())
            .width(width)
            .panel(0, 0, Text::new("word ".repeat(40)))
            .unwrap()
            .column_track(0, TrackSize::natural())
            .unwrap()
    };
    let wide = natural(500).render().unwrap();
    let narrow = natural(160).render().unwrap();
    assert!(narrow.height() > wide.height());
    assert_eq!(cell_widths(&narrow), vec![160.0]);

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
    let err = header.render().unwrap_err().to_string();
    assert!(err.contains("CanvasHeader"), "{err}");

    let child = Canvas::grid(1, 2)
        .unwrap()
        .theme(theme.clone())
        .reserve(0, 0, ReservedSlot::at_least(20.0, 20.0).unwrap())
        .unwrap()
        .reserve(0, 1, ReservedSlot::at_least(20.0, 20.0).unwrap())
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
    assert!((parent.render().unwrap().width() - 200.0).abs() < 0.001);
}

#[test]
fn minmax_bound_and_track_recipes_fail_explicitly() {
    let theme = compact_theme();
    let too_wide = Canvas::grid(1, 1)
        .unwrap()
        .theme(theme)
        .reserve(0, 0, ReservedSlot::at_least(90.0, 40.0).unwrap())
        .unwrap()
        .column_track(0, TrackSize::minmax(20.0, 80.0).unwrap())
        .unwrap();
    let err = too_wide.render().unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected layout conflict");
    };
    assert_eq!(
        reason.address.segments().last().unwrap().role,
        AddressRole::CanvasCell
    );

    let recipe = Canvas::grid(1, 1)
        .unwrap()
        .column_track(0, TrackSize::fixed(80.0).unwrap())
        .unwrap();
    assert!(recipe
        .get_recipe()
        .unwrap_err()
        .to_string()
        .contains("track"));
    assert!(recipe
        .get_recipe_with_scope(CanvasRecipeScope::Style)
        .unwrap_err()
        .to_string()
        .contains("track"));
}
