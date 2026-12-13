//! Logical native text and painted rules share a replacement range per line.
//! Only a preserve-text publication requires a selectable mapping.
use super::{
    primitives::{CanonicalImage, CanonicalRule, CanonicalTextPayload, Unit},
    CanonicalPlannedText, Error, EscapedAttribute, EscapedText, FontWeight, PlannedLineOutline,
    ReplacementKind, SvgPaint, SvgSerializer, SvgSink,
};
use crate::layout::text::inline::boxes::{stretch::Record, Fragment};

fn assembly(fragment: &Fragment) -> bool {
    fragment
        .construction
        .is_some_and(|origin| matches!(origin.record, Record::Part(_)))
}

pub(super) fn validate_selectable(outline: &PlannedLineOutline) -> Result<(), Error> {
    if let Some(path) = outline.text.0.text.paths.get(outline.line_index) {
        if path.bent_logical.is_some() {
            return Err(Error::Render(
                "preserve_text cannot express continuously bent pathtext; use outlined SVG or PNG"
                    .into(),
            ));
        }
        if path.split_join {
            return Err(Error::Render("preserve_text cannot split a connected pathtext group across styled runs; use outlined SVG or PNG".into()));
        }
    }
    let line = &outline.text.0.text.lines[outline.line_index];
    for image in &outline.text.0.lines[outline.line_index].images {
        image.graphic.content.validate_preserve_text()?;
    }
    for fragment in line.objects.iter().flat_map(|object| &object.runs) {
        crate::operation::check()?;
        if assembly(fragment) {
            let origin = fragment.construction.expect("assembly origin");
            return Err(Error::Render(format!(
                "preserve_text cannot represent the assembled {} token {:?} (MATH glyph {}, node {}); use outlined SVG or PNG",
                origin.role.label(), fragment.source.display, origin.base, fragment.node
            ).into()));
        }
    }
    Ok(())
}

fn transform<S: SvgSink>(out: &mut S, text: &CanonicalTextPayload, unit: Option<Unit>) {
    if unit.is_some() {
        let [xx, yx, xy, yy, dx, dy] = text.transform(unit).as_coeffs();
        let _ = write!(out, " transform=\"matrix({xx} {yx} {xy} {yy} {dx} {dy})\"");
    } else if text.rotation.is_rotated() {
        let _ = write!(
            out,
            " transform=\"rotate({},{},{})\"",
            text.rotation, text.center.x, text.center.y
        );
    }
}

// Unit masks live outside the native/outline replacement range. Both
// paint orders reference them in page space, before the token transform.
fn masks<S: SvgSink>(
    out: &mut S,
    text: &CanonicalTextPayload,
    identity: usize,
    line: usize,
) -> Result<(), Error> {
    if let Some(path) = text.text.paths.get(line) {
        for i in 0..path.unit_clips.len() {
            crate::operation::check()?;
            if let Some(mask) = text.unit_clip(Some((line, i))).filter(|p| !p.is_empty()) {
                let _ = writeln!(
                    out,
                    r#"<clipPath id="__lichtung_port_{identity}_{i}"><path d="{}"/></clipPath>"#,
                    mask.to_svg()
                );
            }
        }
    }
    out.check()
}

pub(super) fn begin_unit<S: SvgSink>(
    out: &mut S,
    text: &CanonicalTextPayload,
    identity: usize,
    unit: Option<Unit>,
) -> bool {
    let Some((line, i)) = unit else { return false };
    let Some(Some(mask)) = text.text.paths[line].unit_clips.get(i) else {
        return false;
    };
    if mask.0.is_empty() {
        let _ = writeln!(out, r#"<g display="none">"#);
    } else {
        let _ = writeln!(
            out,
            r#"<g clip-path="url(#__lichtung_port_{identity}_{i})">"#
        );
    }
    true
}

pub(super) fn end_unit<S: SvgSink>(out: &mut S, wrapped: bool) {
    if wrapped {
        let _ = writeln!(out, "</g>");
    }
}

pub(super) fn image<S: SvgSink>(
    out: &mut S,
    text: &CanonicalTextPayload,
    image: &CanonicalImage,
    policy: super::ReplayPolicy<'_>,
    identity: usize,
    index: usize,
) -> Result<(), Error> {
    crate::operation::check()?;
    let wrapped = begin_unit(out, text, identity, image.unit);
    let bounds = image.viewport;
    let href = match image.graphic.content.href(policy.outline) {
        Err(Error::Render(_)) if policy.unknown_images => image.graphic.content.href(false)?,
        result => result?,
    };
    let _ = write!(
        out,
        r#"<image id="__lichtung_formula_{identity}_{index}" x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="{}""#,
        bounds.x, bounds.y, bounds.width, bounds.height, href
    );
    transform(out, text, image.unit);
    let _ = writeln!(out, "/>");
    end_unit(out, wrapped);
    out.check()
}

pub(super) fn rule<S: SvgSink>(
    out: &mut S,
    text: &CanonicalTextPayload,
    rule: &CanonicalRule,
    identity: usize,
) -> Result<(), Error> {
    crate::operation::check()?;
    let fill = SvgPaint::from(rule.paint).attributes("fill");
    let super::primitives::RuleGeometry::Rectangle { bounds, unit } = rule.geometry else {
        let path = rule.path(text);
        let groups = rule.groups(text);
        if let Some(groups) = groups {
            for alpha in groups.open.iter().rev() {
                let _ = writeln!(out, r#"<g opacity="{alpha}">"#);
            }
        }
        if !path.is_empty() {
            let _ = writeln!(out, r#"<path d="{}" {fill}/>"#, path.to_svg());
        }
        if let Some(groups) = groups {
            for _ in 0..groups.close {
                let _ = writeln!(out, "</g>");
            }
        }
        return out.check();
    };
    let wrapped = begin_unit(out, text, identity, unit);
    let _ = write!(
        out,
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {fill}",
        bounds.x, bounds.y, bounds.width, bounds.height
    );
    transform(out, text, unit);
    let _ = writeln!(out, "/>");
    end_unit(out, wrapped);
    out.check()
}

impl<S: SvgSink> SvgSerializer<S> {
    pub(super) fn draw_prose(
        &mut self,
        text: &CanonicalPlannedText,
        description: &crate::text::value::Reading,
    ) -> Result<(), Error> {
        let reading = &description.text;
        if let Some(ch) = reading
            .chars()
            .find(|&ch| matches!(ch, '\0'..='\u{8}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}'))
        {
            return Err(Error::Data(
                format!(
                    "text description contains an unsupported XML character U+{:04X}",
                    ch as u32
                )
                .into(),
            ));
        }
        let _ = write!(self.buf(), "<g role=\"img\"");
        if description.missing {
            let _ = write!(self.buf(), " data-missing-semantics=\"true\"");
        }
        if !description.missing || !reading.is_empty() {
            let _ = write!(self.buf(), " aria-label=\"{}\"", EscapedAttribute(reading));
        }
        let _ = writeln!(self.buf(), ">");
        for (line_index, geometry) in text.0.lines.iter().enumerate() {
            let identity = self.replacement_count;
            let policy = super::ReplayPolicy::new(false);
            let preserve = self.buf();
            masks(preserve, &text.0, identity, line_index)?;
            // Keep the line scope outside the native/outline replacement.
            let strip = text.0.travel_clip(line_index);
            if let Some(path) = &strip {
                let _ = writeln!(
                    preserve,
                    r#"<clipPath id="__lichtung_travel_{identity}"><path d="{}"/></clipPath><g clip-path="url(#__lichtung_travel_{identity})">"#,
                    path.to_svg()
                );
            }
            let start = preserve.len();
            // The range must also exist for a rule-only line or an assembly
            // whose individual parts have no selectable text.
            let _ = writeln!(preserve, "<g>");
            let mut rules = geometry.rules.iter().peekable();
            let mut images = geometry
                .image_order
                .iter()
                .map(|&i| (i, &geometry.images[i]))
                .peekable();
            let line = &text.0.text.lines[line_index];
            for (slot, &index) in geometry.order.iter().enumerate() {
                let key = geometry.runs[index].reading_key(line);
                while let Some((i, item)) = images.next_if(|(_, item)| item.reading < key) {
                    image(preserve, &text.0, item, policy, identity, i)?;
                }
                while let Some(r) = rules.next_if(|r| r.before_run == slot) {
                    rule(preserve, &text.0, r, identity)?;
                }
                let wrapped = begin_unit(preserve, &text.0, identity, geometry.runs[index].unit);
                token(preserve, &text.0, line_index, index)?;
                end_unit(preserve, wrapped);
            }
            for (i, item) in images {
                image(preserve, &text.0, item, policy, identity, i)?;
            }
            for r in rules {
                rule(preserve, &text.0, r, identity)?;
            }
            let _ = writeln!(preserve, "</g>");
            preserve.check()?;
            self.append_replacement(
                start,
                ReplacementKind::Text((!S::COUNTING).then(|| PlannedLineOutline {
                    text: text.clone(),
                    line_index,
                    identity,
                })),
            )?;
            if strip.is_some() {
                let _ = writeln!(self.buf(), "</g>");
            }
        }
        let _ = writeln!(self.buf(), "</g>");
        self.buf().check()
    }
}

fn token<S: SvgSink>(
    out: &mut S,
    text: &CanonicalTextPayload,
    line_index: usize,
    index: usize,
) -> Result<(), Error> {
    crate::operation::check()?;
    let line = &text.text.lines[line_index];
    let geometry = &text.lines[line_index].runs[index];
    let Some(origin) = geometry.origin else {
        return Ok(());
    };
    let fragment = geometry.fragment(line);
    if fragment.is_some_and(assembly) {
        return Ok(());
    }
    let display = fragment.map_or(text.text.source.as_str(), |f| f.source.display.as_str());
    let run = geometry.shaped(line);
    let style = run.style.as_deref();
    let root = &text.text.style;
    let family = EscapedAttribute(geometry.family.as_deref().unwrap_or(&root.stack_source));
    let fill = SvgPaint::from(style.map_or(root.paint, |s| s.paint)).attributes("fill");
    let weight = FontWeight(style.map_or(root.weight, |s| s.weight));
    let slant = style.map_or("normal", |s| s.slant.as_str());
    let (direction, anchor) = if run.bidi_level.is_multiple_of(2) {
        ("ltr", "start")
    } else {
        ("rtl", "end")
    };
    let _ = write!(out,
        "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\"{} font-style=\"{}\" xml:space=\"preserve\" {fill} direction=\"{direction}\" unicode-bidi=\"bidi-override\" text-anchor=\"{anchor}\"",
        origin.x, origin.y, geometry.font_size, weight, slant);
    if let Some(language) = style.and_then(|s| s.language.as_ref()) {
        let _ = write!(out, " xml:lang=\"{}\"", EscapedAttribute(language));
    }
    if let Some(style) = style.filter(|s| !s.features.is_empty()) {
        let _ = out.write_str(" style=\"font-feature-settings:");
        for (i, (tag, value)) in style.features.iter().enumerate() {
            if i > 0 {
                let _ = out.write_str(",");
            }
            let _ = out.write_str("'");
            // Printable ASCII tags can include CSS and XML delimiters.
            for byte in tag.bytes() {
                let _ = write!(out, "\\{byte:x} ");
            }
            let _ = write!(out, "' {value}");
        }
        let _ = out.write_str("\"");
    }
    transform(out, text, geometry.unit);
    let start = geometry.span.start_byte as usize;
    let end = geometry.span.end_byte as usize;
    if let Some(soft) = line.selected_soft_hyphen.filter(|s| {
        fragment.is_none()
            && s.start_byte >= geometry.span.start_byte
            && s.end_byte <= geometry.span.end_byte
    }) {
        let _ = writeln!(
            out,
            ">{}-{}</text>",
            EscapedText(&display[start..soft.start_byte as usize]),
            EscapedText(&display[soft.end_byte as usize..end])
        );
    } else {
        let _ = writeln!(out, ">{}</text>", EscapedText(&display[start..end]));
    }
    out.check()
}
