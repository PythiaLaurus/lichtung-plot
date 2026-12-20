use super::*;
use crate::render::backend::{Backend, PlannedTextPlacement, Point2D, TextAnchor};
use crate::render::svg_backend::SvgBackend;
use canonical::MetricSource;

mod glyph_paint;

/// Change only generated fonts, through the existing retained-font test entry.
pub(crate) fn font(
    family: &str,
    coverage: &[char],
    typo: Option<(i16, i16)>,
    hhea: (i16, i16),
) -> Vec<u8> {
    let generated = PreparedFontEnvironment::synthetic_faces(&[(family, coverage)]);
    let mut database = fontdb::Database::new();
    generated.populate_database(&mut database).unwrap();
    let id = database.faces().next().unwrap().id;
    database
        .with_face_data(id, |bytes, index| {
            let raw = ttf_parser::RawFace::parse(bytes, index).unwrap();
            let tables = raw
                .table_records
                .into_iter()
                .filter_map(|record| {
                    let tag = record.tag.0.to_be_bytes();
                    let mut data = raw.table(record.tag).unwrap().to_vec();
                    let set = |data: &mut [u8], offset, value: i16| {
                        data[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
                    };
                    match &tag {
                        b"OS/2" => {
                            let (a, d) = typo?;
                            set(&mut data, 68, a);
                            set(&mut data, 70, d);
                        }
                        b"hhea" => {
                            set(&mut data, 4, hhea.0);
                            set(&mut data, 6, hhea.1);
                        }
                        _ => {}
                    }
                    Some((tag, data))
                })
                .collect();
            super::shaping_tests::sfnt(tables)
        })
        .unwrap()
}

fn plan(
    environment: &PreparedFontEnvironment,
    source: &str,
    names: &[&str],
) -> Result<ResolvedTextPlan, TextPlanError> {
    let stack = canonical::named_stack(names);
    let mut input = super::tests::input(source, i64::MAX, PhysicalTextAlignment::Start);
    input.stack = &stack;
    environment.plan_text(input)
}

fn scene(
    environment: &PreparedFontEnvironment,
    plan: &ResolvedTextPlan,
) -> crate::scene::RenderedScene {
    let mut backend = SvgBackend::in_memory_with_fonts(160.0, 120.0, environment);
    backend.begin(160.0, 120.0).unwrap();
    backend
        .draw_planned_text(
            PlannedTextPlacement::baseline(Point2D::new(20.0, 50.0), TextAnchor::Start, 0.0),
            plan,
        )
        .unwrap();
    backend.end().unwrap();
    crate::scene::RenderedScene::new(
        crate::layout::RootSize::new(160, 120),
        backend.into_output(),
    )
    .unwrap()
}

fn alter(bytes: &[u8], mut edit: impl FnMut([u8; 4], &mut Vec<u8>)) -> Vec<u8> {
    let raw = ttf_parser::RawFace::parse(bytes, 0).unwrap();
    super::shaping_tests::sfnt(
        raw.table_records
            .into_iter()
            .map(|record| {
                let tag = record.tag.0.to_be_bytes();
                let mut data = raw.table(record.tag).unwrap().to_vec();
                edit(tag, &mut data);
                (tag, data)
            })
            .collect(),
    )
}

fn check_output(environment: &PreparedFontEnvironment, measured: &ResolvedTextPlan) {
    let before = canonical::planning_counts();
    let scene = scene(environment, measured);
    let outlined = scene.svg_with_text_as_paths().unwrap();
    let png = scene
        .png_bytes(&crate::output::PngOptions {
            sizing: crate::output::PngSizing::Source,
            ..crate::output::PngOptions::default()
        })
        .unwrap();
    let actual = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    // The same frozen paths, not an independently shaped text scene, must
    // determine the raster's geometry. The independent 8-bit compositor may
    // differ by one sample when overlapping glyph coverage rounds separately.
    let tree = resvg::usvg::Tree::from_data(&outlined, &resvg::usvg::Options::default()).unwrap();
    let mut expected = resvg::tiny_skia::Pixmap::new(160, 120).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut expected.as_mut(),
    );
    assert_eq!(
        (actual.width(), actual.height()),
        (expected.width(), expected.height())
    );
    let largest_sample_difference = actual
        .data()
        .iter()
        .zip(expected.data())
        .map(|(&actual, &expected)| actual.abs_diff(expected))
        .max()
        .unwrap();
    assert!(
        largest_sample_difference <= 1,
        "PNG samples differ beyond device rounding"
    );
    assert!(
        actual
            .pixels()
            .iter()
            .zip(expected.pixels())
            .all(|(actual, expected)| {
                (actual.alpha() == 0) == (expected.alpha() == 0)
                    && (actual.alpha() == 255) == (expected.alpha() == 255)
            }),
        "PNG must preserve the frozen outlined scene's painted and fully covered pixels"
    );
    assert_eq!(canonical::planning_counts(), before);
}

#[test]
fn double_zero_nominal_metrics_can_render_from_actual_ink() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
        "Zero",
        &[' ', 'A'],
        Some((0, 0)),
        (0, 0),
    )]);
    let measured = plan(&environment, "A", &["Zero"]).unwrap();
    let run = &measured.lines[0].runs[0];
    assert_eq!(run.metric_source, MetricSource::InkOnly);
    assert_eq!((run.ascender_quanta, run.descender_quanta), (0, 0));
    assert_eq!(measured.height_quanta, 7 * 1024);
    assert_eq!(measured.first_baseline_quanta, Some(7 * 1024));
    assert_eq!(
        measured.first_line_font_extents_quanta(),
        Some((7 * 1024, 0))
    );
    assert_eq!(
        measured.first_line_center_above_baseline_quanta(),
        Some(7 * 1024 / 2)
    );
    assert_eq!(measured.first_line_center_from_middle_quanta(), Some(0));
    let scene = scene(&environment, &measured);
    let outlined = scene.svg_with_text_as_paths().unwrap();
    assert!(!outlined.windows(5).any(|bytes| bytes == b"<text"));
    assert!(outlined.windows(5).any(|bytes| bytes == b"<path"));
    let png = scene
        .png_bytes(&crate::output::PngOptions::default())
        .unwrap();
    let pixels = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert!(pixels.pixels().iter().any(|pixel| pixel.alpha() != 0));
    assert!(matches!(
        plan(&environment, "\u{200d}", &["Zero"]),
        Err(TextPlanError::NoTextHeight { .. })
    ));
}

#[test]
fn pure_blank_lines_use_leading_for_total_height_and_frozen_output() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
        "Zero",
        &[' '],
        Some((0, 0)),
        (0, 0),
    )]);
    // Both struts are zero. Only the distance between baselines gives
    // the block positive height; a first-line check would reject it.
    let measured = plan(&environment, "\n", &["Zero"]).unwrap();
    assert_eq!(measured.height_quanta, 12 * 1024);
    assert_eq!(measured.first_baseline_quanta, Some(0));
    assert_eq!(measured.last_baseline_quanta, Some(12 * 1024));
    assert_eq!(measured.first_line_font_extents_quanta(), Some((0, 0)));
    assert_eq!(
        measured.first_line_center_from_middle_quanta(),
        Some(6 * 1024)
    );
    environment.operation().unwrap().seal_fonts().unwrap();
    let frozen = scene(&environment, &measured);
    let png = frozen
        .png_bytes(&crate::output::PngOptions::default())
        .unwrap();
    let pixels = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert!(pixels.pixels().iter().all(|pixel| pixel.alpha() == 0));
}

#[test]
fn zero_height_error_identifies_used_faces_not_unused_primary_or_fallback() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![
        font("Primary", &['X'], Some((0, 0)), (0, 0)),
        font("Used", &[' '], Some((0, 0)), (0, 0)),
        font("Unused", &[' '], Some((800, -200)), (900, -300)),
    ]);
    let stack = canonical::named_stack(&["Primary", "Used", "Unused"]);
    let error = plan(&environment, " ", &["Primary", "Used", "Unused"]).unwrap_err();
    let pair = environment
        .prepared_pair(&stack, RequestedWeight::Normal)
        .unwrap()
        .unwrap();
    let TextPlanError::NoTextHeight { faces, .. } = error else {
        panic!("selected blank is not replaced by another font")
    };
    assert_eq!(faces, [pair.provenance.candidates[1]]);
    let error = plan(&environment, "", &["Primary", "Used", "Unused"]).unwrap_err();
    let TextPlanError::NoTextHeight { faces, .. } = error else {
        panic!("empty block uses primary metrics")
    };
    assert_eq!(faces, [pair.primary]);
}

#[test]
fn metric_pairs_preserve_zero_endpoints_and_use_one_same_face_source() {
    for (typo, hhea, expected, values) in [
        (
            Some((800, 0)),
            (900, -300),
            MetricSource::Typographic,
            (800, 0),
        ),
        (
            Some((0, -200)),
            (900, -300),
            MetricSource::Typographic,
            (0, -200),
        ),
        (Some((0, 0)), (900, -300), MetricSource::Hhea, (900, -300)),
        (
            Some((100, 200)),
            (900, -300),
            MetricSource::Hhea,
            (900, -300),
        ),
        (None, (900, -300), MetricSource::Hhea, (900, -300)),
    ] {
        let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
            "Metric",
            &[' '],
            typo,
            hhea,
        )]);
        let measured = plan(&environment, " ", &["Metric"]).unwrap();
        let run = &measured.lines[0].runs[0];
        assert_eq!(run.metric_source, expected);
        assert_eq!((run.design_ascender, run.design_descender), values);
        assert_eq!(
            measured.first_baseline_quanta,
            Some(i64::from(values.0.max(0)) * 1024 / 100)
        );
        assert_eq!(
            measured.height_quanta,
            i64::from(values.0 - values.1) * 1024 / 100
        );
    }
}

#[test]
fn extreme_metrics_round_outward_and_reject_overflow() {
    let metrics = DesignMetrics {
        units_per_em: 1001,
        ascender: i16::MAX,
        descender: i16::MIN,
        source: MetricSource::Typographic,
    };
    // Even the smallest positive size must enclose both sides of the baseline.
    assert_eq!(scaled_metrics(metrics, f64::from_bits(1)).unwrap(), (1, -1));
    // Scale each signed endpoint by 10 * 1024 / 1001 before rounding.
    assert_eq!(scaled_metrics(metrics, 10.0).unwrap(), (335_199, -335_210));
    assert!(matches!(
        scaled_metrics(metrics, f64::MAX),
        Err(TextPlanError::Arithmetic(_))
    ));
}

#[test]
fn only_actual_fallback_and_blank_lines_require_their_own_metrics() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![
        font("Blank", &[' '], Some((0, -200)), (900, -300)),
        font("Fallback", &['A'], Some((800, 0)), (900, -300)),
    ]);
    let names = ["Blank", "Fallback"];
    canonical::FONT_METRIC_QUERIES.with(|queries| queries.borrow_mut().clear());
    let full = plan(&environment, "A", &names).unwrap();
    canonical::FONT_METRIC_QUERIES
        .with(|queries| assert!(queries.borrow().is_empty(), "no eager primary metric query"));
    assert_eq!(full.height_quanta, 8 * 1024);

    // Only the empty paragraph can contribute the primary's descent.
    let mixed = plan(&environment, "A\n\nA", &names).unwrap();
    assert_eq!(mixed.first_baseline_quanta, Some(8 * 1024));
    assert_eq!(mixed.last_baseline_quanta, Some(32 * 1024));
    assert_eq!(mixed.height_quanta, 34 * 1024);
}

#[test]
fn positioned_ink_expands_zero_nominal_ascent_and_descent() {
    let bytes = super::shaping_tests::contextual_fonts().remove(0);
    let bytes = alter(&bytes, |tag, data| match &tag {
        b"OS/2" => data[68..72].fill(0),
        b"hhea" => data[4..8].fill(0),
        // Give all contextual glyphs the generated rectangle's real outline.
        b"glyf" => *data = data.repeat(8),
        b"loca" => {
            *data = [0_u16, 0, 17, 34, 51, 68, 85, 102, 119, 136]
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect();
        }
        _ => {}
    });
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![bytes]);
    let measured = plan(&environment, "A\u{301}", &["First"]).unwrap();
    let glyph = &measured.lines[0].runs[0].glyphs[0];
    assert_eq!(
        (glyph.glyph_id, glyph.design_x_offset, glyph.design_y_offset),
        (4, -17, 23)
    );
    let ink = measured.lines[0].ink_quanta.unwrap();
    assert_eq!(measured.first_baseline_quanta, Some(ink.top));
    assert_eq!(ink.top, (723 * 1024 + 99) / 100);
    // Below-baseline ink must likewise expand a zero nominal descent.
    let bytes = alter(
        &font("Below", &['A'], Some((800, 0)), (900, -300)),
        |tag, data| {
            if tag == *b"glyf" {
                data[4..6].copy_from_slice(&(-200_i16).to_be_bytes());
                data[8..10].copy_from_slice(&500_i16.to_be_bytes());
                data[26..28].copy_from_slice(&(-200_i16).to_be_bytes());
            } else if tag == *b"head" {
                data[38..40].copy_from_slice(&(-200_i16).to_be_bytes());
                data[42..44].copy_from_slice(&500_i16.to_be_bytes());
            }
        },
    );
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![bytes]);
    let measured = plan(&environment, "A", &["Below"]).unwrap();
    assert_eq!(measured.height_quanta, 10 * 1024);
    assert_eq!(measured.lines[0].ink_quanta.unwrap().bottom, -2 * 1024);
}
