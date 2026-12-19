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
const GLYF: Tag = Tag::from_bytes(b"glyf");

impl UsedFace {
    pub(super) fn new(font: &PublicationFont, face: &Face<'_>, context: String) -> Result<Self> {
        if !face.is_outline_embedding_allowed() {
            return Err(Error::Render(
                "font permission prohibits embedding outlines".into(),
            ));
        }
        if face.is_variable() || face.raw_face().table(Tag::from_bytes(b"CFF2")).is_some() {
            return Err(Error::Render(
                "cannot guarantee the selected variation of a variable or CFF2 font".into(),
            ));
        }
        let ttf = face.raw_face().table(GLYF).is_some();
        if !ttf && face.raw_face().table(CFF).is_none() {
            return Err(Error::Render(
                "font has neither TrueType nor CFF outlines".into(),
            ));
        }
        let subset = font.allows_subsetting().then(GlyphRemapper::new);
        if subset.is_none()
            && (!ttf || ttf_parser::fonts_in_collection(face.raw_face().data).is_some())
        {
            return Err(Error::Render(
                "font prohibits subsetting; cannot safely embed a collection or CFF face whole"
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
            subset = subsetter::subset(bytes, self.font.face_index(), mapper)
                .map_err(|e| Error::Render(format!("font subset failed: {e}").into()))?;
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
