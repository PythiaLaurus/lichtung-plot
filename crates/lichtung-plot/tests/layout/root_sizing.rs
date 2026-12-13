use lichtung_plot::{
    coordinates::AxisRef,
    guides::CanvasLegendPolicy,
    kind,
    layout::{SizeUnit, TextPanel},
    output::Format,
    Canvas, CategoryValues, NumericFormat, NumericValues, Output, Plot,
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

#[test]
fn automatic_roots_expand_for_complete_unbreakable_text_and_capped_width_refuses_it() {
    let heading = "W".repeat(96);
    let ordinary = scatter().title("Short heading").render().unwrap();
    let plot = scatter().title(&heading);
    let expanded = plot.render().unwrap();
    assert!(expanded.width() > ordinary.width());
    let svg = selectable(&expanded);
    assert_complete_source(&roxmltree::Document::parse(&svg).unwrap(), &heading);
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("unchanged.svg");
    std::fs::write(&destination, "existing destination").unwrap();
    let error = plot
        .max_width(300)
        .svg_preserve_text(&destination)
        .err()
        .unwrap();
    assert!(error.to_string().contains("layout fit"), "{error}");
    assert_eq!(
        std::fs::read_to_string(destination).unwrap(),
        "existing destination"
    );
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
