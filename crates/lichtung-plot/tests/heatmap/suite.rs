use std::sync::atomic::{AtomicU64, Ordering};

use lichtung_plot::{
    scales::{ColorDomain, ContinuousColorScale},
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
        elements::{ElementEdit, ElementQuery, ElementRole, MemberKey},
        output::Format,
        plots::HeatmapNullRowAnnotation,
        style::{LineJoin, Paint, PathEffect, Stroke},
        theme::OutlineTheme,
        BooleanValues, Color, Theme,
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

    let patterned = HeatmapData::new(
        CategoryValues::new("column", ["A", "B", "C", "A", "B", "C", "A", "B", "C"]).unwrap(),
        CategoryValues::new(
            "row",
            ["r1", "r1", "r1", "r2", "r2", "r2", "r3", "r3", "r3"],
        )
        .unwrap(),
        NumericValues::new("value", [1., 2., 3., 4., 5., 6., 7., 8., 9.]),
    );
    let center_key = MemberKey::cell("r2", "B").unwrap();
    let highlight_center = |plot: Plot<lichtung_plot::kind::Heatmap>| {
        plot.size(800, 500).highlight_cells(BooleanValues::new(
            "highlight",
            [false, false, false, false, true, false, false, false, false],
        ))
    };
    let base = highlight_center(chart(&patterned));
    let base_frame = base.render_for_picking().unwrap();
    let base_cell = base_frame
        .elements()
        .iter()
        .find(|element| {
            element.role() == ElementRole::Cell && element.member_key() == Some(&center_key)
        })
        .unwrap()
        .visible_bounds()
        .unwrap();

    let hatch = Paint::hatch(45., 6., 1.5, Color::rgb(20, 120, 180))
        .unwrap()
        .background(Color::rgb(235, 245, 250))
        .unwrap();
    let root = base.element_ref(ElementQuery::root()).unwrap();
    let cells = base
        .element_ref(ElementQuery::children(&root).role(ElementRole::Cell))
        .unwrap();
    let center = cells.member(center_key.clone());
    let patterned_plot = base
        .clone()
        .edit_elements([center.clone()], [ElementEdit::fill_pattern(Some(hatch))])
        .unwrap();
    let patterned_out = patterned_plot.render().unwrap();
    let patterned_svg = String::from_utf8(
        patterned_out
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let patterned_marks = clipped_marks(&patterned_svg);
    assert_eq!(
        patterned_marks
            .lines()
            .filter(|line| line.starts_with("<path")
                && line.contains("fill-rule=\"evenodd\"")
                && !line.contains("stroke="))
            .count(),
        1
    );
    let hatch_fill = patterned_marks
        .lines()
        .find(|line| line.starts_with("<path") && line.contains("fill=\"url(#paint-"))
        .unwrap();
    assert!(!hatch_fill.contains("stroke="), "{hatch_fill}");
    assert!(!patterned_marks.contains("stroke-width=\"2.5\""));

    let patterned_frame = patterned_plot.render_for_picking().unwrap();
    let patterned_cell = patterned_frame
        .elements()
        .iter()
        .find(|element| {
            element.role() == ElementRole::Cell && element.member_key() == Some(&center_key)
        })
        .unwrap();
    let patterned_bounds = patterned_cell.ink_bounds().unwrap();
    for (actual, expected) in [
        (patterned_bounds.left(), base_cell.left()),
        (patterned_bounds.top(), base_cell.top()),
        (patterned_bounds.width(), base_cell.width()),
        (patterned_bounds.height(), base_cell.height()),
    ] {
        assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    }
    let center_point = (
        base_cell.left() + base_cell.width() / 2.,
        base_cell.top() + base_cell.height() / 2.,
    );
    assert!(patterned_frame
        .hit_test(center_point)
        .unwrap()
        .iter()
        .any(|hit| hit
            .element()
            .is_some_and(|element| element.member_key() == Some(&center_key))));

    let effect_stroke = PathEffect::stroke(
        Stroke::new(Color::rgb(200, 40, 40), 8.)
            .unwrap()
            .join(LineJoin::Round),
    );
    let shadow = PathEffect::shadow(Color::rgba(0, 140, 80, 0.5).unwrap(), (6., 8.)).unwrap();
    let effect_plot = base
        .clone()
        .edit_elements(
            [center.clone()],
            [
                ElementEdit::fill_pattern(Some(
                    Paint::hatch(45., 6., 1.5, Color::rgb(20, 120, 180)).unwrap(),
                )),
                ElementEdit::path_effects([PathEffect::Normal, effect_stroke, shadow]),
            ],
        )
        .unwrap();
    let effect_out = effect_plot.render().unwrap();
    let effect_svg = String::from_utf8(
        effect_out
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let effect_marks = clipped_marks(&effect_svg);
    assert_eq!(inner_rings(&effect_svg), 1);
    assert!(effect_marks.lines().any(|line| line.starts_with("<path")
        && line.contains("stroke=\"#C82828\"")
        && line.contains("stroke-width=\"8\"")));
    assert!(!effect_marks.contains("stroke-width=\"2.5\""));
    let effect_frame = effect_plot.render_for_picking().unwrap();
    let effect_cell = effect_frame
        .elements()
        .iter()
        .find(|element| {
            element.role() == ElementRole::Cell && element.member_key() == Some(&center_key)
        })
        .unwrap();
    let effect_bounds = effect_cell.ink_bounds().unwrap();
    assert!((effect_bounds.left() - (base_cell.left() - 4.)).abs() < 0.02);
    assert!((effect_bounds.top() - (base_cell.top() - 4.)).abs() < 0.02);
    assert!(
        (effect_bounds.left() + effect_bounds.width()
            - (base_cell.left() + base_cell.width() + 6.))
            .abs()
            < 0.02
    );
    assert!(
        (effect_bounds.top() + effect_bounds.height()
            - (base_cell.top() + base_cell.height() + 8.))
            .abs()
            < 0.02
    );
    let drawn = effect_out.drawn_element(&center).unwrap();
    let drawn_bounds = drawn.ink_bounds().unwrap();
    assert!((drawn_bounds.left() - effect_bounds.left()).abs() < 0.01);
    assert!((drawn_bounds.top() - effect_bounds.top()).abs() < 0.01);
    assert!((drawn_bounds.width() - effect_bounds.width()).abs() < 0.01);
    assert!((drawn_bounds.height() - effect_bounds.height()).abs() < 0.05);
    let frozen = Plot::drawing()
        .size(800, 500)
        .add(effect_out.drawn_element(&center).unwrap())
        .unwrap()
        .render()
        .unwrap();
    let frozen_svg = String::from_utf8(frozen.encode(Format::svg()).unwrap().to_vec()).unwrap();
    assert!(frozen_svg.contains("fill-rule=\"evenodd\""));
    assert!(frozen_svg.contains("stroke=\"#C82828\"") && frozen_svg.contains("stroke-width=\"8\""));
    assert!(!frozen_svg.contains("stroke-width=\"2.5\""));
    let left_outside = (base_cell.left() - 2., center_point.1);
    assert!(effect_frame
        .hit_test(left_outside)
        .unwrap()
        .iter()
        .any(|hit| hit
            .element()
            .is_some_and(|element| element.member_key() == Some(&center_key))));
    let far_outside = (base_cell.left() - 6., center_point.1);
    assert!(effect_frame
        .hit_test(far_outside)
        .unwrap()
        .iter()
        .all(|hit| hit
            .element()
            .is_none_or(|element| element.member_key() != Some(&center_key))));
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
