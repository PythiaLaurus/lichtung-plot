//! Add the logical title and description only to the public SVG. The frozen
//! drawing remains reusable by raster encoders and nested placements.
use super::EscapedText;
use crate::{
    operation,
    output::{AccessibilityReport, AccessibilityRole as Role},
    Error, Result,
};
use std::{fmt::Write, sync::Arc};

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.trim().is_empty())
}

fn element(markup: &mut String, kind: &str, value: &str) -> Result<()> {
    if value.chars().any(
        |c| matches!(c,'\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}'),
    ) {
        return Err(Error::Data(
            "SVG description contains a character unavailable in XML".into(),
        ));
    }
    let _ = writeln!(
        markup,
        "<{kind} id=\"lichtung-{kind}\">{}</{kind}>",
        EscapedText(value)
    );
    Ok(())
}

pub(crate) fn describe(bytes: Arc<[u8]>, report: &AccessibilityReport) -> Result<Arc<[u8]>> {
    let root = report.root();
    let title = root
        .children()
        .iter()
        .map(|&i| &report.nodes()[i])
        .filter(|n| n.role() == Role::Heading)
        .find_map(|n| nonempty(n.label()));
    let alt = nonempty(root.alt_text());
    let mut desc = String::new();
    let mut pending = root.children().iter().rev().copied().collect::<Vec<_>>();
    while let Some(index) = pending.pop() {
        operation::checkpoint()?;
        let node = &report.nodes()[index];
        let description = nonempty(node.alt_text()).or_else(|| match node.role() {
            Role::Heading
            | Role::Subtitle
            | Role::Caption
            | Role::AxisTitle
            | Role::GuideTitle
            | Role::Header
            | Role::Explanation
            | Role::Annotation => nonempty(node.label()),
            _ => None,
        });
        if let Some(description) = description.filter(|v| Some(*v) != title && Some(*v) != alt) {
            if !desc.is_empty() {
                desc.push('\n');
            }
            desc.push_str(description);
        }
        pending.extend(node.children().iter().rev());
    }
    let mut heading = title.or(alt);
    if heading.is_none() && desc.is_empty() {
        return Ok(bytes);
    }
    let mut text = String::new();
    if alt != heading {
        if let Some(alt) = alt {
            text.push_str(alt);
        }
    }
    if !desc.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&desc);
    }
    if heading.is_none() {
        heading = Some(&text);
    }
    let mut extra = String::from(" aria-labelledby=\"lichtung-title\"");
    let description = nonempty(Some(&text)).filter(|v| Some(*v) != heading);
    if description.is_some() {
        extra.push_str(" aria-describedby=\"lichtung-desc\"");
    }
    extra.push_str(">\n");
    element(
        &mut extra,
        "title",
        heading.expect("a description or title"),
    )?;
    if let Some(value) = description {
        element(&mut extra, "desc", value)?;
    }
    // emit_svg_root always writes the outer viewport first, with numeric
    // attributes and fixed strings only. Resource IDs use separate prefixes.
    let at = bytes
        .iter()
        .position(|&b| b == b'>')
        .ok_or_else(|| Error::Render("missing SVG root".into()))?;
    let len = bytes
        .len()
        .checked_add(extra.len())
        .ok_or_else(|| Error::Render("SVG description overflow".into()))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|err| Error::Render(format!("SVG description: {err}").into()))?;
    buf.extend_from_slice(&bytes[..at]);
    buf.extend_from_slice(extra.as_bytes());
    buf.extend_from_slice(&bytes[at + 1..]);
    Ok(buf.into())
}
