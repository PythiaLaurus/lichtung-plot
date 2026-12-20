//! Embed the retained OpenType face. Subsetting resolves collection
//! indices and composite dependencies, and converts CFF to CID-keyed CFF.
use super::{parse, Document, Face, GlyphId, GlyphRemapper, Name, PublicationFont, Str, UsedFace};
use crate::output::pdf::{
    count, data,
    writer::{
        types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap},
        Finish, Ref,
    },
};
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use ttf_parser::{name_id, Tag};

const CFF: Tag = Tag::from_bytes(b"CFF ");
const CFF2: Tag = Tag::from_bytes(b"CFF2");
const GLYF: Tag = Tag::from_bytes(b"glyf");

// A broken variation table must not turn into an apparently static
// default face. In particular, the outline parser tolerates missing fvar.
fn check_instance(face: &Face<'_>, weight: Option<f32>) -> Result<()> {
    let raw = face.raw_face();
    let declares = |tag| raw.table_records.into_iter().any(|r| r.tag == tag);
    let tables = face.tables();
    let variation_tables = [
        (b"fvar", tables.fvar.is_some()),
        (b"gvar", tables.gvar.is_some()),
        (b"avar", tables.avar.is_some()),
        (b"HVAR", tables.hvar.is_some()),
        (b"MVAR", tables.mvar.is_some()),
        (b"CFF2", tables.cff2.is_some()),
    ];
    if variation_tables
        .iter()
        .any(|(tag, parsed)| declares(Tag::from_bytes(tag)) && (!face.is_variable() || !parsed))
    {
        return Err(Error::Render(
            "missing or invalid font instance information".into(),
        ));
    }
    let mut weights = face
        .variation_axes()
        .into_iter()
        .filter(|a| a.tag == Tag::from_bytes(b"wght"));
    let valid = match (weights.next(), weight) {
        (Some(axis), Some(w)) => {
            (axis.min_value..=axis.max_value).contains(&w) && weights.next().is_none()
        }
        (None, None) => true,
        _ => false,
    };
    if !valid
        || face.variation_coordinates().len() != usize::from(face.variation_axes().len())
        || face.is_variable()
            && (declares(CFF)
                || declares(GLYF) == declares(CFF2)
                || declares(GLYF) && tables.gvar.is_none()
                || declares(CFF2) && tables.hvar.is_none())
    {
        return Err(Error::Render(
            "cannot verify retained font instance or outlines".into(),
        ));
    }
    Ok(())
}

fn static_subset(
    font: &PublicationFont,
    face: &Face<'_>,
    mapper: &GlyphRemapper,
) -> Result<Vec<u8>> {
    let bytes = face.raw_face().data;
    let index = font.face_index();
    let result = if face.is_variable() {
        let coordinate = font
            .weight_axis()
            .map(|w| (subsetter::Tag::new(b"wght"), w));
        subsetter::subset_with_variations(bytes, index, coordinate.as_slice(), mapper)
    } else {
        subsetter::subset(bytes, index, mapper)
    };
    result.map_err(|e| Error::Render(format!("font subset failed: {e}").into()))
}

impl UsedFace {
    pub(super) fn new(font: &PublicationFont, face: &Face<'_>, context: String) -> Result<Self> {
        if !face.is_outline_embedding_allowed() {
            return Err(Error::Render(
                "font permission prohibits embedding outlines".into(),
            ));
        }
        check_instance(face, font.weight_axis())?;
        let ttf = face.raw_face().table(GLYF).is_some();
        if !ttf && face.raw_face().table(CFF).is_none() && face.tables().cff2.is_none() {
            return Err(Error::Render(
                "font has neither TrueType nor CFF outlines".into(),
            ));
        }
        let subset = font.allows_subsetting().then(GlyphRemapper::new);
        if subset.is_none()
            && (!ttf
                || face.is_variable()
                || ttf_parser::fonts_in_collection(face.raw_face().data).is_some())
        {
            return Err(Error::Render(
                "font prohibits subsetting; cannot safely embed a collection, variable or CFF face whole"
                    .into(),
            ));
        }
        Ok(Self {
            font: font.clone(),
            context,
            subset,
            maps: Vec::new(),
        })
    }

    pub(super) fn write(&self, doc: &mut Document) -> Result<()> {
        let face = parse(&self.font)?;
        let bytes = face.raw_face().data;
        let subset;
        let program = if let Some(mapper) = &self.subset {
            subset = static_subset(&self.font, &face, mapper)?;
            &subset[..]
        } else {
            bytes
        };
        let cff = face.raw_face().table(CFF).is_some();
        let name = font_name(&face, self.subset.as_ref().map(|_| program))?;
        let base = Name(name.as_bytes());
        let stream = doc.id()?;
        if cff {
            let raw = ttf_parser::RawFace::parse(program, 0)
                .map_err(|_| Error::Render("invalid CFF subset".into()))?;
            let table = raw
                .table(CFF)
                .ok_or_else(|| Error::Render("missing CFF subset".into()))?;
            doc.pdf
                .stream(stream, data(table)?)
                .pair(Name(b"Subtype"), Name(b"CIDFontType0C"));
        } else {
            doc.pdf
                .stream(stream, data(program)?)
                .pair(Name(b"Length1"), count(program.len())?);
        }
        let descriptor = descriptor(doc, &face, base, stream, cff)?;
        let descendant = doc.id()?;
        let mut cid = doc.pdf.cid_font(descendant);
        cid.subtype(if cff {
            CidFontType::Type0
        } else {
            CidFontType::Type2
        })
        .base_font(base)
        .system_info(system(b"Identity"))
        .font_descriptor(descriptor);
        if !cff {
            cid.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        let scale = 1000. / f64::from(face.units_per_em());
        {
            // The first map owns every used CID; later maps only disambiguate
            // source sequences for those same outlines.
            let original = self
                .subset
                .as_ref()
                .map(|map| map.remapped_gids().collect::<Vec<_>>());
            let mut widths = cid.insert(Name(b"W")).array();
            for &code in self.maps[0].unicode.keys() {
                crate::operation::check()?;
                let gid = original.as_ref().map_or(code, |ids| ids[usize::from(code)]);
                let advance = face.glyph_hor_advance(GlyphId(gid)).ok_or_else(|| {
                    Error::Render(format!("missing width for glyph {gid}").into())
                })?;
                widths
                    .item(i32::from(code))
                    .item(i32::from(code))
                    .item(f64::from(advance) * scale);
            }
        }
        cid.finish();
        for map in &self.maps {
            let to_unicode = doc.id()?;
            let cmap_name = format!("Lichtung{}", map.id.get());
            let mut cmap = UnicodeCmap::<u16>::new(Name(cmap_name.as_bytes()), system(b"UCS"));
            for (&code, text) in &map.unicode {
                crate::operation::check()?;
                if !text.is_empty() {
                    cmap.pair_with_multiple(code, text.chars());
                }
            }
            let cmap = cmap.finish();
            doc.pdf.cmap(to_unicode, data(cmap.as_slice())?).finish();
            doc.pdf
                .type0_font(map.id)
                .base_font(base)
                .encoding_predefined(Name(b"Identity-H"))
                .descendant_font(descendant)
                .to_unicode(to_unicode);
        }
        Ok(())
    }
}

fn system(ordering: &'static [u8]) -> SystemInfo<'static> {
    SystemInfo {
        registry: Str(b"Adobe"),
        ordering: Str(ordering),
        supplement: 0,
    }
}

fn font_name(face: &Face<'_>, subset: Option<&[u8]>) -> Result<String> {
    let mut name = String::new();
    if let Some(program) = subset {
        for &byte in &Sha256::digest(program)[..6] {
            name.push(char::from(b'A' + byte % 26));
        }
        name.push('+');
    }
    let postscript = face
        .names()
        .into_iter()
        .filter(|n| n.name_id == name_id::POST_SCRIPT_NAME)
        .find_map(|n| n.to_string())
        .ok_or_else(|| Error::Render("font lacks a PostScript name".into()))?;
    name.push_str(&postscript);
    Ok(name)
}

fn descriptor(
    doc: &mut Document,
    face: &Face<'_>,
    base: Name<'_>,
    stream: Ref,
    cff: bool,
) -> Result<Ref> {
    let id = doc.id()?;
    let mut flags = FontFlags::SYMBOLIC;
    flags.set(FontFlags::FIXED_PITCH, face.is_monospaced());
    flags.set(FontFlags::ITALIC, face.is_italic());
    let scale = 1000. / f32::from(face.units_per_em());
    let bounds = face.global_bounding_box();
    let mut desc = doc.pdf.font_descriptor(id);
    desc.name(base)
        .flags(flags)
        .bbox(crate::output::pdf::writer::Rect::new(
            f32::from(bounds.x_min) * scale,
            f32::from(bounds.y_min) * scale,
            f32::from(bounds.x_max) * scale,
            f32::from(bounds.y_max) * scale,
        ))
        .italic_angle(face.italic_angle())
        .ascent(f32::from(face.ascender()) * scale)
        .descent(f32::from(face.descender()) * scale)
        .cap_height(f32::from(face.capital_height().unwrap_or_else(|| face.ascender())) * scale)
        .stem_v(80.);
    if cff {
        desc.font_file3(stream);
    } else {
        desc.font_file2(stream);
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::super::{Affine2D, Fonts, PublicationGlyph, PublicationItem, Stream};
    use super::*;
    use crate::font::canonical::{
        named_stack, tests::variable::rectangle, PreparedFontEnvironment, RequestedWeight,
        ShapingDirection,
    };

    fn selected(bytes: Vec<u8>, weight: RequestedWeight) -> PublicationFont {
        let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![bytes]);
        let pair = env
            .resolve_pair(0, &named_stack(&["Variable"]), weight, &['A'])
            .unwrap();
        PublicationFont::new(&env.materialized_snapshot_for_test(), pair.primary).unwrap()
    }

    #[test]
    fn both_variable_formats_embed_the_shaped_instance_as_static_truetype() {
        for cff2 in [false, true] {
            let env = PreparedFontEnvironment::synthetic_shaping_fonts(vec![rectangle(cff2, 0)]);
            let mut instances = Fonts::default();
            let mut next = 3;
            for (ordinal, weight, width) in [
                (0, RequestedWeight::Normal, 500),
                (1, RequestedWeight::Semibold, 540),
                (2, RequestedWeight::Bold, 560),
            ] {
                let pair = env
                    .resolve_pair(ordinal, &named_stack(&["Variable"]), weight, &['A'])
                    .unwrap();
                let shaped = env
                    .shape_run(
                        pair.primary,
                        "A",
                        ShapingDirection::LeftToRight,
                        rustybuzz::script::LATIN,
                    )
                    .unwrap();
                let glyph = &shaped.glyphs[0];
                assert_eq!(glyph.ink.unwrap().x_max, width);
                let advance = if cff2 { 600 + (width - 500) / 2 } else { 600 };
                assert_eq!(glyph.x_advance, i32::from(advance));
                let font =
                    PublicationFont::new(&env.materialized_snapshot_for_test(), pair.primary)
                        .unwrap();
                let glyphs = [PublicationGlyph {
                    glyph_id: glyph.glyph_id,
                    cluster: 0,
                    transform: Affine2D::identity(),
                    outline: crate::elements::Path2D::new().into(),
                }];
                let items = [PublicationItem::GlyphRun {
                    font: &font,
                    glyphs: &glyphs,
                    source: "A",
                    span: 0..1,
                    paint: crate::Color::rgb(0, 0, 0),
                    font_size: 12.,
                    layer: None,
                    bidi_level: 0,
                    construction_part: false,
                }];
                for page in [1, 2] {
                    instances
                        .show(
                            &mut Stream::default(),
                            &items,
                            Affine2D::identity(),
                            page,
                            &mut next,
                        )
                        .unwrap();
                }
                assert_eq!(instances.0.len(), ordinal as usize + 1);

                let face = parse(&font).unwrap();
                assert!(check_instance(&face, None).is_err());
                let mapper = instances.0[&font.identity].subset.as_ref().unwrap();
                let cid = GlyphId(mapper.get(glyph.glyph_id).unwrap());
                let bytes = static_subset(&font, &face, mapper).unwrap();
                let program = Face::parse(&bytes, 0).unwrap();
                assert!(!program.is_variable());
                assert!(
                    program.tables().glyf.is_some()
                        && program.tables().cff2.is_none()
                        && program.tables().gvar.is_none()
                );
                assert_eq!(program.glyph_bounding_box(cid).unwrap().x_max, width);
                assert_eq!(
                    i32::from(program.glyph_hor_advance(cid).unwrap()),
                    glyph.x_advance
                );
            }
        }
    }

    #[test]
    fn no_default_or_whole_file_escape_for_an_unavailable_instance() {
        for cff2 in [false, true] {
            let denied = selected(rectangle(cff2, 2), RequestedWeight::Normal);
            assert!(denied.embedding_bytes().is_none());
            assert!(parse(&denied).is_err());
            let whole = selected(rectangle(cff2, 256), RequestedWeight::Normal);
            assert!(UsedFace::new(&whole, &parse(&whole).unwrap(), String::new()).is_err());
            let mut broken = rectangle(cff2, 0);
            let offset = broken.windows(4).position(|w| w == b"fvar").unwrap();
            broken[offset..offset + 4].copy_from_slice(b"fvaa");
            let font = selected(broken, RequestedWeight::Normal);
            assert!(UsedFace::new(&font, &parse(&font).unwrap(), String::new()).is_err());
        }
    }
}
