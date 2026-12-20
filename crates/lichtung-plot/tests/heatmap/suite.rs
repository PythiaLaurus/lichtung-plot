use std::sync::atomic::{AtomicU64, Ordering};

use lichtung_plot::{
    scales::{ColorDomain, ColorStop, ContinuousColorScale, SequentialGradient},
    style::OpaqueColor,
    CategoryValues, NumericValues, Plot,
};

static TEST_DIRECTORY_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct HeatmapData {
    column: CategoryValues,
    row: CategoryValues,
    value: NumericValues,
}

impl HeatmapData {
    fn new(column: CategoryValues, row: CategoryValues, value: NumericValues) -> Self {
        Self { column, row, value }
    }
}

fn chart(data: &HeatmapData) -> Plot<lichtung_plot::kind::Heatmap> {
    Plot::heatmap(data.column.clone(), data.row.clone(), data.value.clone()).size(560, 360)
}

#[test]
fn default_cell_and_merged_row_outlines_are_absent_but_highlights_and_missing_keys_remain() {
    use lichtung_plot::{
        plots::HeatmapNullRowAnnotation, theme::OutlineTheme, BooleanValues, Color, Theme,
    };

    let data = HeatmapData::new(
        CategoryValues::new("column", ["A", "B", "C", "A", "B", "C"]).unwrap(),
        CategoryValues::new(
            "row",
            [
                "Observed", "Observed", "Observed", "Absent", "Absent", "Absent",
            ],
        )
        .unwrap(),
        NumericValues::nullable("value", [Some(1.0), Some(2.0), None, None, None, None]),
    );
    let configure = |plot: Plot<lichtung_plot::kind::Heatmap>| {
        plot.size(800, 500)
            .highlight_cells(BooleanValues::new(
                "highlight",
                [true, false, false, false, false, false],
            ))
            .heatmap_null_row_annotation(
                HeatmapNullRowAnnotation::new("Absent", "No observations").unwrap(),
            )
    };
    let default = render(&data, configure).unwrap();
    let cell_outlines = |svg: &str| {
        let mut cells = 0;
        let mut outlines = 0;
        for line in clipped_marks(svg)
            .lines()
            .filter(|line| line.starts_with("<polygon"))
        {
            cells += 1;
            if line.contains("stroke-width=\"0.5\"") {
                outlines += 1;
            }
            assert!(!line.contains("stroke-width=\"2.5\""));
        }
        assert_eq!(cells, 4);
        outlines
    };
    assert_eq!(cell_outlines(&default), 0);
    let inner_rings = |svg: &str| {
        clipped_marks(svg)
            .lines()
            .filter(|line| line.starts_with("<path") && line.contains("fill-rule=\"evenodd\""))
            .count()
    };
    assert_eq!(inner_rings(&default), 1);
    let missing_highlighted = render(&data, |plot| {
        configure(plot).highlight_cells(BooleanValues::new(
            "highlight",
            [true, false, true, false, false, false],
        ))
    })
    .unwrap();
    assert_eq!(inner_rings(&missing_highlighted), 2);
    assert_eq!(
        clipped_marks(&missing_highlighted)
            .matches("stroke=\"#787878\"")
            .count(),
        2
    );
    assert!(default.contains(">No observations</text>"));
    assert!(default.contains(">Missing</text>"));
    assert_eq!(
        clipped_marks(&default)
            .matches("stroke=\"#787878\"")
            .count(),
        2
    );
    assert!(default
        .lines()
        .any(|line| line.contains("fill=\"#E0E0E0\"") && line.contains("stroke=\"#787878\"")));

    let theme = Theme::publication();
    let outline = OutlineTheme::new(Color::rgb(255, 255, 255), 0.5).unwrap();
    let marks = theme
        .marks()
        .clone()
        .cells(
            theme
                .marks()
                .get_cells()
                .clone()
                .cell_outline(Some(outline.clone()))
                .unwrap()
                .missing_row_outline(Some(outline))
                .unwrap(),
        )
        .unwrap();
    let restored = theme.customize().marks(marks).build().unwrap();
    let svg = render(&data, |plot| configure(plot).theme(restored)).unwrap();
    assert_eq!(cell_outlines(&svg), 3);
    assert_eq!(inner_rings(&svg), 1);
    assert_eq!(clipped_marks(&svg).matches("stroke=\"#787878\"").count(), 2);
}

#[test]
fn highlighted_cells_keep_inward_rings_with_hatch_and_effects() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole, MemberKey},
        output::Format,
        style::{LineCap, LineJoin, LinePattern, Paint, PathEffect, Stroke},
        BooleanValues, Color,
    };

    let rows = ["r1", "r1", "r1", "r2", "r2", "r2", "r3", "r3", "r3"];
    let data = HeatmapData::new(
        CategoryValues::new("column", ["A", "B", "C", "A", "B", "C", "A", "B", "C"])?,
        CategoryValues::new("row", rows)?,
        NumericValues::new("value", [1., 2., 3., 4., 5., 6., 7., 8., 9.]),
    );
    let mut flags = [false; 9];
    flags[4] = true;
    let plot = chart(&data)
        .size(800, 500)
        .highlight_cells(BooleanValues::new("highlight", flags));
    let root = plot.element_ref(ElementQuery::root())?;
    let cells = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Cell))?;
    let center_key = MemberKey::cell("r2", "B")?;
    let center = cells.member(center_key.clone());
    let hatch = Paint::hatch(45., 6., 2., Color::rgb(255, 0, 255))?;
    let outline = Stroke::new(Paint::hatch(30., 4., 1., Color::rgb(0, 255, 255))?, 4.)?
        .pattern(LinePattern::dashes([8., 4.], 3.)?.gap_paint(Color::rgb(255, 165, 0)))
        .cap(LineCap::Round)
        .join(LineJoin::Bevel);
    let stroke = PathEffect::stroke(Stroke::new(Color::rgb(0, 255, 0), 2.)?.join(LineJoin::Round));
    let shadow = PathEffect::shadow(Color::rgba(0, 0, 255, 0.5)?, (6., 8.))?;
    let edits = [
        ElementEdit::fill_pattern(Some(hatch)),
        ElementEdit::outline(outline),
        ElementEdit::path_effects([shadow, PathEffect::Normal, stroke]),
    ];
    let plot = plot.edit_elements([center.clone()], edits)?;

    let frame = plot.render_for_picking()?;
    let cell_bounds = |key: &MemberKey| {
        frame
            .elements()
            .iter()
            .find(|e| e.role() == ElementRole::Cell && e.member_key() == Some(key))
            .unwrap()
            .visible_bounds()
            .unwrap()
    };
    let left_key = MemberKey::cell("r2", "A")?;
    let left = cell_bounds(&left_key);
    let center_bounds = cell_bounds(&center_key);
    let (cell_left, cell_right) = (left.left() + left.width(), left.left() + 2. * left.width());
    let (cell_top, cell_bottom) = (left.top(), left.top() + left.height());
    let close = |a: f64, b: f64| assert!((a - b).abs() < 0.05, "{a} != {b}");
    let right_edge = center_bounds.left() + center_bounds.width();
    let bottom_edge = center_bounds.top() + center_bounds.height();
    close(center_bounds.left(), cell_left - 1.);
    close(center_bounds.top(), cell_top - 1.);
    close(right_edge, cell_right + 6.);
    close(bottom_edge, cell_bottom + 8.);
    let mid = (cell_left + left.width() / 2., cell_top + left.height() / 2.);
    let left_point = (f64::midpoint(left.left(), cell_left), mid.1);
    for (point, key) in [(mid, &center_key), (left_point, &left_key)] {
        assert!(frame.hit_test(point)?.iter().any(|hit| hit
            .element()
            .is_some_and(|element| element.member_key() == Some(key))));
    }

    let out = frame.output();
    let check_svg = |svg: &str| {
        let dashed = svg
            .lines()
            .find(|l| l.contains("dasharray=\"8 4\""))
            .unwrap();
        assert!(dashed.contains("dashoffset=\"3\"") && dashed.contains("linecap=\"round\""));
        assert!(dashed.contains("linejoin=\"bevel\"") && dashed.contains("stroke=\"url(#paint-"));
        assert!(svg.contains("stroke=\"#FFA500\"") && svg.contains("dasharray=\"4 8\""));
        assert!(svg.contains("dashoffset=\"7\""));
    };
    let png = b"\x89PNG\r\n\x1a\n";
    let svg = String::from_utf8_lossy(&out.encode(Format::svg().preserve_text(true))?).into_owned();
    check_svg(&svg);
    assert!(out.encode(Format::png())?.starts_with(png));

    let element = out.drawn_element(&center)?;
    let drawn = element.ink_bounds().unwrap();
    close(drawn.left(), center_bounds.left());
    close(drawn.top(), center_bounds.top());
    close(drawn.left() + drawn.width(), right_edge);
    close(drawn.top() + drawn.height(), bottom_edge);
    let replay = Plot::drawing().size(800, 500).add(element)?.render()?;
    let replay_bytes = replay.encode(Format::svg().preserve_text(true))?;
    check_svg(&String::from_utf8_lossy(&replay_bytes));
    assert!(replay.encode(Format::png())?.starts_with(png));
    Ok(())
}

fn render(
    data: &HeatmapData,
    configure: impl FnOnce(Plot<lichtung_plot::kind::Heatmap>) -> Plot<lichtung_plot::kind::Heatmap>,
) -> Result<String, String> {
    let directory = std::env::temp_dir().join(format!(
        "lichtung-heatmap-{}-{}",
        std::process::id(),
        TEST_DIRECTORY_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let output = directory.join("plot.svg");
    let plot = configure(chart(data));
    let result = plot
        .svg_preserve_text(&output)
        .map(|_| std::fs::read_to_string(&output).unwrap())
        .map_err(|error| error.to_string());
    std::fs::remove_dir_all(directory).unwrap();
    result
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "keeps Heatmap area defaults, explicit gradients, alpha and guide clearance checks together"
)]
fn asymmetric_diverging_guide_preserves_numeric_center_clearance_and_raster_colors() {
    let data = HeatmapData::new(
        CategoryValues::new("column", ["low", "center", "half", "high"]).unwrap(),
        CategoryValues::new("row", ["row"; 4]).unwrap(),
        NumericValues::new("value", [-1.0, 0.0, 9.0, 19.0]),
    );
    let directory = std::env::temp_dir().join(format!(
        "lichtung-asymmetric-guide-{}-{}",
        std::process::id(),
        TEST_DIRECTORY_COUNTER.fetch_add(1, Ordering::Relaxed),
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let svg_path = directory.join("plot.svg");
    let png_path = directory.join("plot.png");
    chart(&data)
        .size(560, 600)
        .continuous_color_scale(
            ContinuousColorScale::diverging(
                0.0,
                None,
                Some(ColorDomain::exact(-1.0, 19.0).unwrap()),
            )
            .unwrap(),
        )
        .svg_preserve_text(&svg_path)
        .unwrap()
        .png_preview(&png_path)
        .unwrap();
    let svg = std::fs::read_to_string(svg_path).unwrap();
    let png = std::fs::read(png_path).unwrap();
    let gradient = svg
        .lines()
        .find(|line| line.starts_with("<linearGradient id=\"linear-gradient-0\""))
        .unwrap();
    let (x, low, high) = (
        attr(gradient, "x1"),
        attr(gradient, "y1"),
        attr(gradient, "y2"),
    );
    let clip = svg
        .lines()
        .find(|line| line.starts_with("<clipPath "))
        .unwrap();
    let y = attr(clip, "y");
    let height = attr(clip, "height");
    assert!((high - y).abs() <= 1. / 1024. && (low - y - height).abs() <= 1. / 1024.);
    assert!((high - low).abs() >= 250.0);
    let fraction = (text_attr(&svg, "-1", "y") - text_attr(&svg, "0", "y"))
        / (text_attr(&svg, "-1", "y") - text_attr(&svg, "19", "y"));
    assert!((fraction - 0.05).abs() < 1.0 / 1024.0);
    assert!(svg.contains("<stop offset=\"0.050000\" stop-color=\"#F7F7F7\"/>"));
    assert_eq!(decoded_cell_pixel(&svg, &png, "#F7F7F7"), [247, 247, 247]);
    let center = decoded_png_pixel(&png, x, low + (high - low) * 0.05);
    assert!(center
        .into_iter()
        .all(|channel| channel.abs_diff(247) <= 10));
    let half = decoded_png_pixel(&png, x, f64::midpoint(low, high));
    assert!(half.into_iter().any(|channel| channel.abs_diff(247) > 20));
    std::fs::remove_dir_all(directory).unwrap();

    // Area defaults retain the original full ranges for both sequential and
    // diverging Heatmap cells and their attached guides.
    let sequential = HeatmapData::new(
        CategoryValues::new("column", ["low", "high"]).unwrap(),
        CategoryValues::new("row", ["row", "row"]).unwrap(),
        NumericValues::new("value", [0.0, 1.0]),
    );
    let svg = render(&sequential, |chart| chart).unwrap();
    let marks = clipped_marks(&svg);
    assert!(marks.contains("fill=\"#F7FBFF\""));
    assert!(marks.contains("fill=\"#08306B\""));
    assert!(svg.contains("<stop offset=\"0.000000\" stop-color=\"#F7FBFF\"/>"));
    assert!(svg.contains("<stop offset=\"1.000000\" stop-color=\"#08306B\""));

    let diverging = HeatmapData::new(
        CategoryValues::new("column", ["low", "center", "high"]).unwrap(),
        CategoryValues::new("row", ["row"; 3]).unwrap(),
        NumericValues::new("value", [-1.0, 0.0, 1.0]),
    );
    let svg = render(&diverging, |chart| {
        chart.continuous_color_scale(
            ContinuousColorScale::diverging(
                0.0,
                None,
                Some(ColorDomain::exact(-1.0, 1.0).unwrap()),
            )
            .unwrap(),
        )
    })
    .unwrap();
    let marks = clipped_marks(&svg);
    assert!(marks.contains("fill=\"#3182BD\""));
    assert!(marks.contains("fill=\"#F7F7F7\""));
    assert!(marks.contains("fill=\"#DE2D26\""));
    assert!(svg.contains("stop-color=\"#3182BD\""));
    assert!(svg.contains("stop-color=\"#F7F7F7\""));
    assert!(svg.contains("stop-color=\"#DE2D26\""));

    // Explicitly supplied gradients and alpha ranges bypass role defaults.
    let custom = SequentialGradient::new([
        ColorStop::new(0.0, OpaqueColor::hex("#E8F1F8").unwrap()).unwrap(),
        ColorStop::new(1.0, OpaqueColor::hex("#1D4E89").unwrap()).unwrap(),
    ])
    .unwrap();
    let explicit = HeatmapData::new(
        CategoryValues::new("column", ["low", "high"]).unwrap(),
        CategoryValues::new("row", ["row", "row"]).unwrap(),
        NumericValues::new("value", [0.0, 1.0]),
    );
    let svg = render(&explicit, |chart| {
        chart.continuous_color_scale(
            ContinuousColorScale::sequential(
                Some(custom),
                Some(ColorDomain::exact(0.0, 1.0).unwrap()),
            )
            .unwrap()
            .alpha_range(Some((0.25, 0.75)))
            .unwrap(),
        )
    })
    .unwrap();
    assert!(svg.contains("stop-color=\"#E8F1F8\""));
    assert!(svg.contains("stop-color=\"#1D4E89\""));
    assert!(svg.contains("fill-opacity=\"0.25\""));
    assert!(svg.contains("fill-opacity=\"0.75\""));

    let close = HeatmapData::new(
        CategoryValues::new("column", ["low", "center", "high"]).unwrap(),
        CategoryValues::new("row", ["row"; 3]).unwrap(),
        NumericValues::new("value", [-0.01, 0.0, 100.0]),
    );
    let failure = render(&close, |chart| {
        chart.continuous_color_scale(
            ContinuousColorScale::diverging(
                0.0,
                None,
                Some(ColorDomain::exact(-0.01, 100.0).unwrap()),
            )
            .unwrap(),
        )
    })
    .unwrap_err();
    assert!(failure.contains("LegendOrGuide"), "{failure}");
}

fn decoded_cell_pixel(svg: &str, png: &[u8], fill: &str) -> [u8; 3] {
    let polygon = clipped_marks(svg)
        .lines()
        .find(|line| line.starts_with("<polygon") && line.contains(&format!("fill=\"{fill}\"")))
        .unwrap();
    let points = polygon
        .split_once("points=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let corners = points
        .split_whitespace()
        .map(|point| {
            let (x, y) = point.split_once(',').unwrap();
            (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
        })
        .collect::<Vec<_>>();
    let x = f64::midpoint(corners[0].0, corners[1].0);
    let y = f64::midpoint(corners[0].1, corners[2].1);
    decoded_png_pixel(png, x, y)
}

fn decoded_png_pixel(png: &[u8], x: f64, y: f64) -> [u8; 3] {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert!(x >= 0.0 && x < f64::from(info.width));
    assert!(y >= 0.0 && y < f64::from(info.height));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sample the interior of a checked finite positive pixel rectangle"
    )]
    let (x, y) = (x as usize, y as usize);
    let stride = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => panic!("unexpected Heatmap PNG color type: {other:?}"),
    };
    let index = (y * info.width as usize + x) * stride;
    pixels[index..index + 3].try_into().unwrap()
}

fn clipped_marks(svg: &str) -> &str {
    svg.split_once("<g clip-path=\"url(#clip-0)\">")
        .unwrap()
        .1
        .split_once("</g>")
        .unwrap()
        .0
}

fn text_tag<'a>(svg: &'a str, text: &str) -> &'a str {
    let needle = format!(">{text}</text>");
    let end = svg.find(&needle).unwrap();
    let start = svg[..end].rfind("<text ").unwrap();
    &svg[start..end]
}

fn text_attr(svg: &str, text: &str, name: &str) -> f64 {
    attr(text_tag(svg, text), name)
}

fn attr(tag: &str, name: &str) -> f64 {
    tag.split_once(&format!("{name}=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .parse()
        .unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one regression fixture covers automatic local sizing and its explicit fixed-width and layout boundaries"
)]
fn automatic_sizing_fits_visible_labels_and_preserves_explicit_limits() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::CategoryLabelSelection,
        elements::{ElementRole, MemberKey},
        guides::LegendPolicy,
        output::Format,
        text::{TextLayout, TextRotation, TextVisibility, TextWrapping},
        Theme,
    };

    let square = |side: usize, labels: Vec<String>| {
        let columns = (0..side * side)
            .map(|index| labels[index % side].clone())
            .collect::<Vec<_>>();
        let rows = (0..side * side)
            .map(|index| format!("Row {}", index / side + 1))
            .collect::<Vec<_>>();
        let values = (0..side * side)
            .map(|index| f64::from(u32::try_from(index).expect("bounded fixture")))
            .collect::<Vec<_>>();
        Plot::heatmap(
            CategoryValues::new("column", columns).unwrap(),
            CategoryValues::new("row", rows).unwrap(),
            NumericValues::new("value", values),
        )
    };
    let svg = |plot: Plot<lichtung_plot::kind::Heatmap>| -> lichtung_plot::Result<String> {
        let out = plot.render()?;
        Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
    };

    for side in [2usize, 3, 4, 6, 8, 12] {
        let columns = (0..side)
            .map(|index| format!("Column {}", index + 1))
            .collect();
        let display = svg(square(side, columns))?;
        for index in 1..=side {
            assert!(
                display.contains(&format!(">Column {index}</text>")),
                "side {side}"
            );
            assert!(
                display.contains(&format!(">Row {index}</text>")),
                "side {side}"
            );
        }
    }

    let local = Plot::heatmap(
        CategoryValues::new("column", ["A", "Very very very long column label", "B"])?,
        CategoryValues::new("row", ["R", "R", "R"])?,
        NumericValues::new("value", [1., 2., 3.]),
    )
    .legend(LegendPolicy::Hidden);
    let display = String::from_utf8(
        local
            .clone()
            .render()?
            .encode(Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .unwrap();
    assert!(display.contains(">Very very very long column label</text>"));
    let frame = local.render_for_picking()?;
    let width = |key: MemberKey| {
        frame
            .elements()
            .iter()
            .find(|element| {
                element.role() == ElementRole::Cell && element.member_key() == Some(&key)
            })
            .unwrap()
            .visible_bounds()
            .unwrap()
            .width()
    };
    let short = width(MemberKey::cell("R", "A")?);
    let long = width(MemberKey::cell("R", "Very very very long column label")?);
    assert!(
        long > short * 2.5,
        "local column preferences: {short} vs {long}"
    );
    assert!((width(MemberKey::cell("R", "B")?) - short).abs() < 1e-3);

    let ambiguous = square(2, vec!["Column 1".into(), "Column 2".into()])
        .legend(LegendPolicy::Hidden)
        .width(180);
    let error = ambiguous.render().unwrap_err().to_string();
    assert!(
        error.contains("text views become ambiguous after ellipsis"),
        "{error}"
    );
    let fixed = square(2, vec!["Alpha one".into(), "Beta two".into()])
        .legend(LegendPolicy::Hidden)
        .width(220);
    let fixed_out = fixed.render()?;
    assert_eq!(fixed_out.width().to_bits(), 220_f64.to_bits());
    let fixed_display = String::from_utf8(
        fixed_out
            .encode(Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .unwrap();
    assert!(fixed_display.contains("..."), "{fixed_display}");
    let wide = square(2, vec!["Alpha one".into(), "Beta two".into()])
        .legend(LegendPolicy::Hidden)
        .size(900, 500);
    let wide_display = svg(wide)?;
    assert!(
        wide_display.contains(">Alpha one</text>") && wide_display.contains(">Beta two</text>")
    );

    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    let hidden_display =
        svg(square(2, vec!["Column 1".into(), "Column 2".into()]).x_tick_text_layout(hidden))?;
    assert!(!hidden_display.contains("Column 1") && !hidden_display.contains("Column 2"));

    let sparse_labels = (1..=6)
        .map(|index| format!("Long column label {index}"))
        .collect();
    let sparse_display =
        svg(square(6, sparse_labels).x_category_labels(CategoryLabelSelection::every(2)?))?;
    for index in 1..=6 {
        assert_eq!(
            sparse_display.contains(&format!(">Long column label {index}</text>")),
            index % 2 == 1,
            "sparse label {index}"
        );
    }

    for layout in [
        TextLayout::default().wrapping(TextWrapping::Legal),
        TextLayout::default().rotation(TextRotation::degrees(90.)?),
    ] {
        let labels = vec![
            "Long column label one".into(),
            "Short".into(),
            "Long column label two".into(),
        ];
        let display = svg(square(3, labels).x_tick_text_layout(layout))?;
        assert!(
            display.contains(">Long column label one</text>")
                && display.contains(">Long column label two</text>")
        );
    }

    let theme = Theme::publication();
    let outline =
        lichtung_plot::theme::OutlineTheme::new(lichtung_plot::Color::rgb(0, 0, 0), 18.0)?;
    let marks = theme.marks().clone().cells(
        theme
            .marks()
            .get_cells()
            .clone()
            .cell_outline(Some(outline))?,
    )?;
    let restored = theme.customize().marks(marks).build()?;
    let marks_display = svg(square(2, vec!["A".into(), "B".into()])
        .legend(LegendPolicy::Hidden)
        .theme(restored))?;
    assert!(marks_display.contains("<polygon"));

    let large_labels = (0..32)
        .map(|index| format!("Column {}", index + 1))
        .collect();
    let large = svg(square(32, large_labels))?;
    assert!(large.contains(">Column 1</text>") && large.contains(">Column 32</text>"));
    Ok(())
}
