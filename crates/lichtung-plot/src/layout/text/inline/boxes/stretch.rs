//! The MATH construction belongs to one admitted face. Keep all design
//! choices here so changing size never performs another family search.
use super::{
    canonical, text, Accent, Attachment, Error, FaceIdentity, FontScale, Id,
    PreparedFontEnvironment, Result, Source, Style, TextPlanError, TextRun, TextSourceSpan, Q,
};
use crate::data::source::reserve_source;
use std::sync::Arc;
use ttf_parser::{math, Face, GlyphId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Left,
    Middle,
    Right,
    Radical,
    Operator,
    Accent(Accent),
}

impl Role {
    fn horizontal(self) -> bool {
        matches!(self, Self::Accent(_))
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Left | Self::Middle | Self::Right => "delimiter",
            Self::Radical => "radical",
            Self::Operator => "display operator",
            Self::Accent(_) => "accent",
        }
    }
}

// One entry per painted glyph. Repeated extenders have the same table index
// but distinct offsets. All lengths here are in this face's design units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Record {
    Base,
    Variant(u16),
    Part(u16),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    pub character: char,
    pub role: Role,
    pub base: u16,
    pub record: Record,
    pub offset: i64,
    pub overlap: u16,
    pub length: u16,
    pub target: i64,
    pub extent: i64,
    pub italic: i16,
}

pub(super) struct Symbol {
    character: char,
    pub role: Role,
    pub source: Arc<Source>,
    pub template: canonical::ShapedRun,
    group: text::ItemGroup,
    base: Fixed,
    variants: Vec<Fixed>,
    parts: Vec<Part>,
    minimum: u16,
    assembly: Attachment,
}

struct Fixed {
    amount: u16,
    gid: u16,
    glyph: Option<canonical::ShapedGlyph>,
    attachment: Attachment,
}

struct Part {
    gid: u16,
    glyph: Option<canonical::ShapedGlyph>,
    link: Link,
}
#[derive(Clone, Copy)]
struct Link {
    start: u16,
    end: u16,
    length: u16,
    extend: bool,
}

pub(super) struct Selection {
    pub extent: i64,
    pub pieces: Vec<Piece>,
}
pub(super) struct Piece {
    pub glyph: canonical::ShapedGlyph,
    pub origin: Origin,
}

impl Symbol {
    pub fn prepare(
        env: &PreparedFontEnvironment,
        style: &Style,
        run: &TextRun,
        node: Id,
        role: Role,
        c: char,
    ) -> Result<Self> {
        let pair = env
            .prepared_pair(&style.stack, style.request())?
            .ok_or(TextPlanError::MissingPreparedPair)?;
        let rtl = super::rtl(run) && !role.horizontal();
        let mirror = super::mirror::paired(c).filter(|_| rtl);
        let (face, ch, gid) = select_base(
            env,
            style,
            &pair,
            role,
            mirror.unwrap_or(c),
            rtl && mirror.is_none(),
        )?;
        if style.native_alphabet.is_some()
            && !env.inspect_face(face, |f| f.is_bold() || f.weight().to_number() >= 700)?
        {
            return Err(Error::Render(
                format!("mathematical bold operator {ch:?} requires real bold in {face:?}").into(),
            )
            .into());
        }
        let display = ch.to_string();
        let pair_ordinal = env.admit_text(&style.stack, style.request(), &display, None)?;
        let span = TextSourceSpan::new(0, display.len())?;
        let group = text::ItemGroup {
            shape: 0,
            pair_ordinal,
            span,
            face,
            script: unicode_script::Script::Common,
        };
        let source = Arc::new(Source {
            declaration: run.clone(),
            display,
            atoms: vec![(0, node, 0)],
            pairs: vec![pair.provenance],
        });
        let template = canonical::ShapedRun {
            identity: face,
            direction: if rtl {
                canonical::ShapingDirection::RightToLeft
            } else {
                canonical::ShapingDirection::LeftToRight
            },
            script: rustybuzz::script::COMMON,
            metrics: env.face_metrics(face)?,
            glyphs: Vec::new(),
        };
        env.inspect_face(face, |font| {
            let base = Fixed::read(font, face, gid, None, role)?;
            let mut result = Self {
                character: c,
                role,
                source,
                template,
                group,
                base,
                variants: Vec::new(),
                parts: Vec::new(),
                minimum: 0,
                assembly: Attachment::default(),
            };
            if let Some((table, minimum)) = construction(font, role, gid) {
                result.minimum = minimum;
                reserve_source(&mut result.variants, table.variants.len().into())?;
                for v in table.variants {
                    crate::operation::check()?;
                    result.variants.push(Fixed::read(
                        font,
                        face,
                        v.variant_glyph,
                        Some(v.advance_measurement),
                        role,
                    )?);
                }
                if let Some(assembly) = table.assembly {
                    result.assembly.italic = assembly.italics_correction.value;
                    reserve_source(&mut result.parts, assembly.parts.len().into())?;
                    for p in assembly.parts {
                        crate::operation::check()?;
                        result.parts.push(Part {
                            gid: p.glyph_id.0,
                            glyph: read_glyph(font, p.glyph_id),
                            link: Link {
                                start: p.start_connector_length,
                                end: p.end_connector_length,
                                length: p.full_advance,
                                extend: p.part_flags.extender(),
                            },
                        });
                    }
                }
            }
            Ok(result)
        })?
    }

    pub fn unit(&self, scale: FontScale<'_>) -> Result<Q> {
        text::scale_design(1, scale, self.template.metrics.units_per_em)
    }
    pub fn attachment(&self, selection: &Selection) -> &Attachment {
        match selection.pieces[0].origin.record {
            Record::Base => &self.base.attachment,
            Record::Variant(i) => &self.variants[usize::from(i)].attachment,
            Record::Part(_) => &self.assembly,
        }
    }
    fn error(&self, target: i64, reason: &str) -> TextPlanError {
        Error::Render(
            format!(
                "math {} {:?} (glyph {} in {:?}) needs {target} design units: {reason}",
                self.role.label(),
                self.source.display,
                self.base.gid,
                self.template.identity
            )
            .into(),
        )
        .into()
    }

    pub fn select(&self, target: i64) -> Result<Selection> {
        let mut fixed = None;
        if target > 0 {
            for (i, v) in self.variants.iter().enumerate() {
                crate::operation::check()?;
                if i64::from(v.amount) >= target
                    && fixed.is_none_or(|(_, prev): (_, &Fixed)| v.amount < prev.amount)
                {
                    fixed = Some((
                        Record::Variant(
                            u16::try_from(i)
                                .map_err(|_| TextPlanError::Arithmetic("variant index"))?,
                        ),
                        v,
                    ));
                }
            }
        }
        if target == 0 || (self.variants.is_empty() && i64::from(self.base.amount) >= target) {
            fixed = Some((Record::Base, &self.base));
        }
        if let Some((record, fixed)) = fixed {
            let extent = i64::from(fixed.amount);
            let glyph = fixed.glyph.ok_or_else(|| {
                self.error(
                    target,
                    &format!("invalid glyph {} or missing outline", fixed.gid),
                )
            })?;
            let origin = Origin {
                character: self.character,
                role: self.role,
                base: self.base.gid,
                record,
                offset: 0,
                overlap: 0,
                length: fixed.amount,
                target,
                extent,
                italic: fixed.attachment.italic,
            };
            return Ok(Selection {
                extent,
                pieces: vec![Piece { glyph, origin }],
            });
        }
        self.assemble(target)
    }

    fn assemble(&self, target: i64) -> Result<Selection> {
        let AssemblySize {
            count,
            extent,
            compression,
            capacity,
        } = assembly_size(&self.parts, self.minimum, target).ok_or_else(|| {
            self.error(target, "no adequate variant or usable assembly connectors")
        })?;
        let total = self
            .parts
            .iter()
            .try_fold(0usize, |n, p| {
                n.checked_add(if p.link.extend {
                    usize::try_from(count).ok()?
                } else {
                    1
                })
            })
            .ok_or(TextPlanError::Arithmetic("assembly part count"))?;
        let mut pieces = Vec::new();
        reserve_source(&mut pieces, total)?;
        let mut end = 0_i64;
        let mut previous = None;
        let mut remaining = capacity;
        let mut extra = compression;
        for (i, p) in self.parts.iter().enumerate() {
            let record = Record::Part(
                u16::try_from(i).map_err(|_| TextPlanError::Arithmetic("MATH part index"))?,
            );
            for _ in 0..if p.link.extend { count } else { 1 } {
                crate::operation::check()?;
                let glyph = p.glyph.ok_or_else(|| {
                    self.error(
                        target,
                        &format!("invalid assembly glyph {} or missing outline", p.gid),
                    )
                })?;
                let overlap = if let Some(prev) = previous {
                    let room = joint(prev, p.link)
                        .checked_sub(self.minimum)
                        .ok_or_else(|| {
                            self.error(target, "connector shorter than MinConnectorOverlap")
                        })?;
                    // Distribute compression across all joints, including both
                    // arms of a brace. Each link remains in its own range.
                    let take = if remaining == 0 {
                        0
                    } else {
                        u16::try_from(
                            (i128::from(extra) * i128::from(room) + i128::from(remaining) / 2)
                                / i128::from(remaining),
                        )
                        .map_err(|_| TextPlanError::Arithmetic("connector overlap"))?
                    };
                    extra -= i64::from(take);
                    remaining -= i64::from(room);
                    self.minimum + take
                } else {
                    0
                };
                let offset = end - i64::from(overlap);
                let origin = Origin {
                    character: self.character,
                    role: self.role,
                    base: self.base.gid,
                    record,
                    offset,
                    overlap,
                    length: p.link.length,
                    target,
                    extent,
                    italic: self.assembly.italic,
                };
                pieces.push(Piece { glyph, origin });
                end = offset
                    .checked_add(i64::from(p.link.length))
                    .ok_or(TextPlanError::Arithmetic("assembly length"))?;
                previous = Some(p.link);
            }
        }
        if end != extent || end < target || pieces.is_empty() {
            return Err(self.error(target, "invalid assembly length"));
        }
        Ok(Selection { extent, pieces })
    }

    pub fn scale(
        &self,
        piece: &Piece,
        style: &Arc<Style>,
        block: FontScale<'_>,
        x: &Q,
        y: &Q,
    ) -> Result<text::BuiltRun> {
        let offset = text::scale_design(
            piece.origin.offset,
            style.scale(block),
            self.template.metrics.units_per_em,
        )?;
        let (x, y) = if self.role.horizontal() {
            (x.add(&offset, "math part x")?, y.clone())
        } else {
            (x.clone(), y.add(&offset, "math part y")?)
        };
        text::scale_run(
            &self.template,
            text::PaintPiece {
                group: self.group,
                span: self.group.span,
                style: Some(style),
                glyphs: std::slice::from_ref(&piece.glyph),
            },
            block,
            &x,
            &y,
            u8::from(self.template.direction == canonical::ShapingDirection::RightToLeft),
        )
    }
}

fn joint(a: Link, b: Link) -> u16 {
    // Some connector lengths exceed the part advance (e.g. DejaVu Math's
    // radical cap). A legal joint must still leave a positive step.
    a.end
        .min(b.start)
        .min(a.length.saturating_sub(1))
        .min(b.length.saturating_sub(1))
}

struct AssemblySize {
    count: i64,
    extent: i64,
    compression: i64,
    capacity: i64,
}

// OpenType parts run bottom-to-top or left-to-right. First try zero
// extenders, then one copy per extender. Further copies grow linearly.
fn assembly_size(parts: &[Part], minimum: u16, target: i64) -> Option<AssemblySize> {
    let mut gain = 0_i64;
    let mut room = 0_i64;
    for extend in [false, true] {
        let mut maximum = 0_i64;
        let mut capacity = 0_i64;
        let mut previous = None;
        let mut valid = true;
        for p in parts.iter().map(|part| part.link) {
            if p.extend && !extend {
                continue;
            }
            if p.length == 0 {
                return None;
            }
            if let Some(prev) = previous {
                let Some(extra) = joint(prev, p).checked_sub(minimum) else {
                    valid = false;
                    break;
                };
                capacity += i64::from(extra);
                maximum -= i64::from(minimum);
            }
            maximum += i64::from(p.length);
            previous = Some(p);
        }
        if !valid || previous.is_none() {
            continue;
        }
        let mut count = i64::from(extend);
        if maximum < target {
            if !extend {
                continue;
            }
            for p in parts.iter().map(|part| part.link).filter(|p| p.extend) {
                gain += i64::from(p.length.checked_sub(minimum)?);
                room += i64::from(joint(p, p).checked_sub(minimum)?);
            }
            if gain == 0 {
                return None;
            }
            let more = 1 + (target - maximum - 1) / gain;
            count = count.checked_add(more)?;
            maximum = maximum.checked_add(gain.checked_mul(more)?)?;
            capacity = capacity.checked_add(room.checked_mul(more)?)?;
        }
        let compression = capacity.min(maximum - target);
        return Some(AssemblySize {
            count,
            extent: maximum - compression,
            compression,
            capacity,
        });
    }
    None
}

fn construction<'a>(
    font: &Face<'a>,
    role: Role,
    gid: GlyphId,
) -> Option<(math::GlyphConstruction<'a>, u16)> {
    let variants = font.tables().math?.variants?;
    let table = if role.horizontal() {
        variants.horizontal_constructions
    } else {
        variants.vertical_constructions
    };
    Some((table.get(gid)?, variants.min_connector_overlap))
}

// Prefer the combining forms carrying MATH records. The AST still owns
// the command spelling; Source::display records the admitted scalar.
fn spellings(role: Role) -> Option<&'static [char]> {
    Some(match role {
        Role::Accent(Accent::Wide('ˆ') | Accent::Short('ˆ')) => &['\u{302}', 'ˆ'],
        Role::Accent(Accent::Wide('˜') | Accent::Short('˜')) => &['\u{303}', '˜'],
        Role::Accent(Accent::Wide('¯')) => &['\u{305}', '\u{304}', '¯'],
        Role::Accent(Accent::Short('→')) => &['\u{20d7}', '→'],
        Role::Accent(Accent::Short('¯')) => &['\u{304}', '¯'],
        Role::Accent(Accent::Short('´')) => &['\u{301}', '´'],
        Role::Accent(Accent::Short('`')) => &['\u{300}', '`'],
        Role::Accent(Accent::Short('˙')) => &['\u{307}', '˙'],
        Role::Accent(Accent::Short('¨')) => &['\u{308}', '¨'],
        Role::Accent(Accent::Short('˘')) => &['\u{306}', '˘'],
        Role::Accent(Accent::Short('ˇ')) => &['\u{30c}', 'ˇ'],
        Role::Accent(Accent::Short('˚')) => &['\u{30a}', '˚'],
        _ => return None,
    })
}

impl Fixed {
    fn read(
        font: &Face<'_>,
        face: FaceIdentity,
        gid: GlyphId,
        amount: Option<u16>,
        role: Role,
    ) -> Result<Self> {
        let glyph = read_glyph(font, gid);
        let amount = amount.unwrap_or_else(|| {
            glyph.and_then(|g| g.ink).map_or(0, |ink| {
                if role.horizontal() {
                    ink.x_max.abs_diff(ink.x_min)
                } else {
                    ink.y_max.abs_diff(ink.y_min)
                }
            })
        });
        Ok(Self {
            amount,
            gid: gid.0,
            glyph,
            attachment: Attachment::from_font(font, face, gid.0)?,
        })
    }
}

pub(super) struct Outline;
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

fn read_glyph(font: &Face<'_>, gid: GlyphId) -> Option<canonical::ShapedGlyph> {
    if gid.0 == 0 || gid.0 >= font.number_of_glyphs() {
        return None;
    }
    let b = font.outline_glyph(gid, &mut Outline)?;
    if b.x_min >= b.x_max || b.y_min >= b.y_max {
        return None;
    }
    Some(canonical::ShapedGlyph {
        glyph_id: gid.0,
        cluster: 0,
        unsafe_to_break: false,
        x_advance: i32::from(font.glyph_hor_advance(gid)?),
        y_advance: 0,
        x_offset: 0,
        y_offset: 0,
        ink: Some(canonical::GlyphInk {
            x_min: b.x_min,
            x_max: b.x_max,
            y_min: b.y_min,
            y_max: b.y_max,
        }),
    })
}

// Resolve a native alternate before looking for MATH records. Variants
// and assembly parts are physical glyph IDs and never go through GSUB.
fn native_base(
    env: &PreparedFontEnvironment,
    style: &Style,
    face: FaceIdentity,
    role: Role,
    ch: char,
) -> Result<Option<GlyphId>> {
    let shape = |direction| -> Result<GlyphId> {
        let shaped = env.shape_run_with_context(
            face,
            ch.encode_utf8(&mut [0; 4]),
            direction,
            rustybuzz::script::COMMON,
            canonical::ShapingContext {
                language: style.language.as_ref().map(|lang| lang.as_str()),
                features: &style.features,
                ..Default::default()
            },
        )?;
        let [glyph] = &shaped.glyphs[..] else {
            return Err(Error::Render(
                format!(
                    "math {} {ch:?} has no single base glyph in {face:?}",
                    role.label()
                )
                .into(),
            )
            .into());
        };
        Ok(GlyphId(glyph.glyph_id))
    };
    let gid = shape(canonical::ShapingDirection::RightToLeft)?;
    // A radical must join the rule on its left. A default substitution
    // common to both directions is not a directional radical.
    if role == Role::Radical && gid == shape(canonical::ShapingDirection::LeftToRight)? {
        return Ok(None);
    }
    Ok(Some(gid))
}

fn select_base(
    env: &PreparedFontEnvironment,
    style: &Style,
    pair: &canonical::ResolvedFontPair,
    role: Role,
    c: char,
    rtl: bool,
) -> Result<(FaceIdentity, char, GlyphId)> {
    let mut fallback = None;
    for &face in &pair.provenance.candidates {
        crate::operation::check()?;
        let found = env.inspect_face(face, |font| -> Result<_> {
            for &ch in spellings(role).unwrap_or(std::slice::from_ref(&c)) {
                let Some(gid) = font.glyph_index(ch).filter(|g| g.0 != 0) else {
                    continue;
                };
                let gid = if rtl {
                    let Some(gid) = native_base(env, style, face, role, ch)? else {
                        continue;
                    };
                    gid
                } else {
                    gid
                };
                let key = (face, ch, gid);
                fallback.get_or_insert(key);
                if matches!(role, Role::Accent(Accent::Short(_)))
                    || construction(font, role, gid).is_some()
                {
                    return Ok(Some(key));
                }
            }
            Ok(None)
        })??;
        if let Some(selected) = found {
            return Ok(selected);
        }
    }
    fallback
        .ok_or_else(|| {
            Error::Render(
                format!(
                    "math {} {c:?} has no {}glyph in {:?} (primary {:?})",
                    role.label(),
                    if rtl { "RTL " } else { "" },
                    style.stack,
                    pair.primary
                )
                .into(),
            )
        })
        .map_err(Into::into)
}
