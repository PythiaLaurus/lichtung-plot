use super::*;

fn svg() -> Vec<u8> {
    let document = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><g id="glyph1"><rect width="1" height="1" fill="red"/></g><g id="glyph3"><rect width="1" height="1" fill="red"/></g></svg>"#;
    let mut table = Vec::new();
    table.extend(0_u16.to_be_bytes());
    table.extend(10_u32.to_be_bytes()); // document list
    table.extend(0_u32.to_be_bytes()); // reserved
    table.extend(2_u16.to_be_bytes());
    for glyph in [1_u16, 3] {
        table.extend(glyph.to_be_bytes());
        table.extend(glyph.to_be_bytes());
        table.extend(26_u32.to_be_bytes());
        table.extend(u32::try_from(document.len()).unwrap().to_be_bytes());
    }
    table.extend(document);
    table
}

// The font's visible B and its empty space have the same default advances
// as usual. Only A (glyph 3) relies on the optional SVG table for its ink.
fn image_font() -> Vec<u8> {
    let base = font("Image", &[' ', 'A', 'B'], Some((800, -200)), (800, -200));
    let bytes = alter(&base, |tag, data| match &tag {
        b"cmap" => {
            for group in data[28..].chunks_exact_mut(12) {
                if group[..4] == u32::from('A').to_be_bytes() {
                    group[8..12].copy_from_slice(&3_u32.to_be_bytes());
                }
            }
        }
        b"maxp" => data[4..6].copy_from_slice(&4_u16.to_be_bytes()),
        b"hhea" => data[34..36].copy_from_slice(&4_u16.to_be_bytes()),
        b"hmtx" => data.extend([0x02, 0x58, 0, 0]),
        b"loca" => data.extend(17_u16.to_be_bytes()),
        _ => {}
    });
    let raw = ttf_parser::RawFace::parse(&bytes, 0).unwrap();
    let mut tables: Vec<_> = raw
        .table_records
        .into_iter()
        .map(|record| {
            (
                record.tag.0.to_be_bytes(),
                raw.table(record.tag).unwrap().to_vec(),
            )
        })
        .collect();
    tables.push((*b"SVG ", svg()));
    super::super::shaping_tests::sfnt(tables)
}

#[test]
fn an_svg_only_glyph_cannot_silently_move_to_a_fallback_face() {
    let fallback = font("Fallback", &['A'], Some((800, -200)), (800, -200));
    let environment =
        PreparedFontEnvironment::synthetic_shaping_fonts(vec![image_font(), fallback]);
    let error = plan(&environment, "A", &["Image", "Fallback"]).unwrap_err();
    assert!(matches!(
        error,
        TextPlanError::Font(FontError::UnsupportedGlyphPaint {
            glyph_id: 3,
            paint: canonical::GlyphPaint::SvgImage,
            ..
        })
    ));
}

#[test]
fn a_real_outline_is_usable_despite_an_optional_svg_image() {
    let environment = PreparedFontEnvironment::synthetic_shaping_fonts(vec![image_font()]);
    let measured = plan(&environment, "B", &["Image"]).unwrap();
    assert!(measured.lines[0].ink_quanta.is_some());
}
