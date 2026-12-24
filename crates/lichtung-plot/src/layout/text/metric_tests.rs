use super::*;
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

#[test]
fn ink_supplies_the_baseline_when_both_metric_tables_are_zero() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
        "Zero",
        &['A'],
        Some((0, 0)),
        (0, 0),
    )]);
    let measured = plan(&environment, "A", &["Zero"]).unwrap();
    assert_eq!(
        measured.lines[0].runs[0].metric_source,
        MetricSource::InkOnly
    );
    assert_eq!(measured.first_baseline_quanta, Some(7 * 1024));
    assert_eq!(measured.height_quanta, 7 * 1024);
}

#[test]
fn two_blank_lines_have_height_even_with_zero_struts() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
        "Zero",
        &[' '],
        Some((0, 0)),
        (0, 0),
    )]);
    let measured = plan(&environment, "\n", &["Zero"]).unwrap();
    assert_eq!(measured.first_baseline_quanta, Some(0));
    assert_eq!(measured.height_quanta, 12 * 1024);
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
}

#[test]
fn zero_typographic_descent_does_not_borrow_from_hhea() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![font(
        "Metric",
        &[' '],
        Some((800, 0)),
        (900, -300),
    )]);
    let measured = plan(&environment, " ", &["Metric"]).unwrap();
    assert_eq!(measured.first_baseline_quanta, Some(8 * 1024));
    assert_eq!(measured.height_quanta, 8 * 1024);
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
fn positioned_ink_accounts_for_the_shaped_vertical_offset() {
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
}
