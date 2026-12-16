use lichtung_plot::{
    coordinates::AxisRef,
    errors::{AddressRole, DiagnosticKind},
    guides::CanvasLegendPolicy,
    kind,
    layout::{GridGap, Insets, PositionComponent, ReservedSlot, SizeUnit, TextPanel, TrackSize},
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

fn track_widths(canvas: &Canvas) -> Vec<f64> {
    let output = canvas.render().unwrap();
    output
        .layout_report()
        .unwrap()
        .grid_cells()
        .iter()
        .map(|cell| cell.allocated().width())
        .collect()
}

#[test]
fn weighted_fixed_and_minmax_tracks_preserve_burdens_and_bounds() {
    let theme = compact_theme();
    let weighted = Canvas::grid(1, 2)
        .unwrap()
        .theme(theme.clone())
        .size(560, 120)
        .reserve(0, 0, ReservedSlot::at_least(80.0, 40.0).unwrap())
        .unwrap()
        .reserve(0, 1, ReservedSlot::at_least(80.0, 40.0).unwrap())
        .unwrap()
        .column_track(0, TrackSize::weight(1.0).unwrap())
        .unwrap()
        .column_track(1, TrackSize::weight(3.0).unwrap())
        .unwrap();
    assert_eq!(track_widths(&weighted), vec![180.0, 380.0]);

    let fixed = Canvas::grid(1, 2)
        .unwrap()
        .theme(theme.clone())
        .width(300)
        .reserve(0, 0, ReservedSlot::at_least(20.0, 40.0).unwrap())
        .unwrap()
        .reserve(0, 1, ReservedSlot::at_least(20.0, 40.0).unwrap())
        .unwrap()
        .column_track(0, TrackSize::fixed(80.0).unwrap())
        .unwrap()
        .column_track(1, TrackSize::fixed(120.0).unwrap())
        .unwrap();
    assert_eq!(track_widths(&fixed), vec![80.0, 120.0]);
    assert!(fixed.clone().max_width(150).render().is_err());

    let capped = Canvas::grid(1, 2)
        .unwrap()
        .theme(theme.clone())
        .size(700, 1200)
        .panel(
            0,
            0,
            TextPanel::new("A", Text::new("word ".repeat(32))).unwrap(),
        )
        .unwrap()
        .reserve(0, 1, ReservedSlot::at_least(80.0, 40.0).unwrap())
        .unwrap()
        .column_track(0, TrackSize::minmax(50.0, 200.0).unwrap())
        .unwrap()
        .column_track(1, TrackSize::weight(1.0).unwrap())
        .unwrap();
    assert_eq!(track_widths(&capped), vec![200.0, 500.0]);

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
    assert_eq!(track_widths(&natural(160)), vec![160.0]);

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
fn track_declarations_validate_clear_reject_splits_and_recipes() {
    assert!(TrackSize::fixed(f64::NAN).is_err());
    assert!(TrackSize::weight(0.0).is_err());
    assert!(TrackSize::minmax(20.0, 10.0).is_err());
    let fixed = TrackSize::fixed(80.0).unwrap();
    let canvas = Canvas::grid(2, 2)
        .unwrap()
        .column_track(0, fixed)
        .unwrap()
        .row_track(1, TrackSize::weight(2.0).unwrap())
        .unwrap();
    assert_eq!(canvas.get_column_track(0), Some(fixed));
    assert_eq!(
        canvas.get_row_track(1),
        Some(TrackSize::weight(2.0).unwrap())
    );
    assert!(canvas.clone().column_track(2, fixed).is_err());
    assert!(Canvas::free().row_track(0, fixed).is_err());
    let cleared = canvas.clear_column_track(0).unwrap();
    assert_eq!(cleared.get_column_track(0), None);

    let split = Canvas::split([PositionComponent::fraction(0.5).unwrap()], []).unwrap();
    let err = split.column_track(0, fixed).err().unwrap().to_string();
    assert!(err.contains("x_cuts") && err.contains('0'), "{err}");
    let split = Canvas::split([], [PositionComponent::fraction(0.5).unwrap()]).unwrap();
    let err = split.row_track(0, fixed).err().unwrap().to_string();
    assert!(err.contains("y_cuts") && err.contains('0'), "{err}");

    let recipe = Canvas::grid(1, 1).unwrap().column_track(0, fixed).unwrap();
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
