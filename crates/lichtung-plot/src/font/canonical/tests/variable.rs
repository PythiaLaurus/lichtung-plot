//! A rectangular A: wght 400..800 moves the right edge from 500 to
//! 580 design units. The two outline formats describe the same shape.
use super::*;

pub(crate) fn rectangle(cff2: bool, permissions: u16) -> Vec<u8> {
    let mut tables = admission::tables(&build_test_font_with_coverage("Variable", &['A']));
    let os2 = &mut tables.iter_mut().find(|t| t.0 == *b"OS/2").unwrap().1;
    os2.resize(96, 0);
    set_u16(os2, 0, 4); // fsType subsetting flags require OS/2 v2 or later.
    set_u16(os2, 8, permissions);
    let mut fvar = vec![0, 1, 0, 0, 0, 16, 0, 2, 0, 1, 0, 20, 0, 0, 0, 8];
    fvar.extend_from_slice(b"wght");
    for weight in [400, 400, 800] {
        push_u32(&mut fvar, weight << 16);
    }
    fvar.extend_from_slice(&[0, 0, 1, 0]);
    tables.push((*b"fvar", fvar));
    if cff2 {
        // CFF2 has no phantom points. A's advance goes from 600 to 640.
        tables.push((
            *b"HVAR",
            vec![
                0, 1, 0, 0, 0, 0, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 12, 0,
                1, 0, 0, 0, 22, 0, 1, 0, 1, 0, 0, 64, 0, 64, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 40, 0,
            ],
        ));
        tables.retain(|(tag, _)| !matches!(tag, b"glyf" | b"loca"));
        tables.push((
            *b"CFF2",
            vec![
                // Header, Top DICT, empty Global Subrs, one variation region.
                2, 0, 5, 0, 7, 212, 12, 36, 187, 17, 155, 24, 0, 0, 0, 0, 0, 30, 0, 1, 0, 0, 0, 12,
                0, 1, 0, 0, 0, 22, 0, 1, 0, 1, 0, 0, 64, 0, 64, 0, 0, 0, 0, 0, 0, 1, 0, 0,
                // CharStrings INDEX: .notdef, A (rmoveto, blend twice, hlineto), space.
                0, 0, 0, 3, 1, 1, 1, 17, 17, 139, 139, 21, 248, 136, 219, 140, 16, 249, 80, 252,
                136, 59, 140, 16, 6, // One Font DICT with an empty Private DICT.
                0, 0, 0, 1, 1, 1, 4, 139, 222, 18,
            ],
        ));
    } else {
        tables.push((
            *b"gvar",
            vec![
                // One embedded peak tuple for glyph 1, all points including phantoms.
                0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 28, 0, 3, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0, 0, 9, 0,
                9, 128, 1, 0, 10, 0, 6, 128, 0, 64, 0, 0, 128, 1, 80, 80, 132, 135, 0,
            ],
        ));
    }
    let mut file = build_sfnt(tables);
    if cff2 {
        file[..4].copy_from_slice(b"OTTO");
    }
    file
}
