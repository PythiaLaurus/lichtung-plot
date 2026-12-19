//! Bitmap dependencies of a sealed, externally authored SVG input. Follow
//! resource references in their own document, including nested image inputs.
//! This is independent of whether a solid geometric outline is available.
use std::collections::{HashMap, HashSet};

use super::{css, read_data_uri, resources};
use crate::{operation, Result};

pub(crate) fn bitmap_paint(mime: &str, bytes: &[u8]) -> Result<Option<String>> {
    if mime != "image/svg+xml" {
        return raster(mime, bytes);
    }
    let mut nested = Vec::new();
    if let Some(mime) = document_bitmap(bytes, &mut nested)? {
        return Ok(Some(mime));
    }
    while let Some(image) = nested.pop() {
        operation::checkpoint()?;
        if let Some(mime) = document_bitmap(&image, &mut nested)? {
            return Ok(Some(mime));
        }
    }
    Ok(None)
}

// Check alpha without requiring a device colour conversion (e.g. ICC).
fn raster(mime: &str, bytes: &[u8]) -> Result<Option<String>> {
    if mime == "image/png" && super::png::metadata(bytes)?.coverage == super::png::Coverage::Empty {
        return Ok(None);
    }
    Ok(Some(mime.to_owned()))
}

fn document_bitmap(bytes: &[u8], nested: &mut Vec<Vec<u8>>) -> Result<Option<String>> {
    let doc = resources::parse(resources::utf8(bytes)?)?;
    let sheet = css::sheet(&doc);
    let mut ids = HashMap::new();
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        operation::check()?;
        if let Some(id) = node.attribute("id") {
            ids.insert(id, node);
        }
    }
    let mut pending = vec![doc.root_element()];
    let mut visited = HashSet::new();
    while let Some(node) = pending.pop() {
        operation::check()?;
        if !visited.insert(node.id()) {
            continue;
        }
        let declarations = css::declarations(node, &sheet);
        let property = |name| {
            declarations
                .iter()
                .rev()
                .find(|d| d.name == name)
                .map(|d| d.value)
                .or_else(|| node.attribute(name))
                .map(str::trim)
        };
        if property("display") == Some("none") || property("opacity").is_some_and(zero) {
            continue;
        }
        for name in [
            "fill",
            "stroke",
            "clip-path",
            "mask",
            "filter",
            "marker",
            "marker-start",
            "marker-mid",
            "marker-end",
        ] {
            if let Some(value) = property(name) {
                let id = svgtypes::FuncIRI::from_str(value)
                    .ok()
                    .map(|iri| iri.0)
                    .or_else(|| match svgtypes::Paint::from_str(value).ok()? {
                        svgtypes::Paint::FuncIRI(id, _) => Some(id),
                        _ => None,
                    });
                if let Some(target) = id.and_then(|id| ids.get(id)) {
                    pending.push(*target);
                }
            }
        }
        let tag = node.tag_name().name();
        if matches!(tag, "image" | "feImage" | "use" | "pattern" | "textPath") {
            if matches!(tag, "image" | "use")
                && (matches!(property("visibility"), Some("hidden" | "collapse"))
                    || ["width", "height"]
                        .iter()
                        .any(|&name| property(name).is_some_and(zero)))
            {
                continue;
            }
            let href = node
                .attribute("href")
                .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
                .unwrap_or_default()
                .trim();
            if let Some(target) = href.strip_prefix('#').and_then(|id| ids.get(id)) {
                pending.push(*target);
            } else if href.starts_with("data:") {
                let (mime, data) = read_data_uri(href)?;
                if mime == "image/svg+xml" {
                    nested.push(data);
                } else if let Some(bitmap) = raster(&mime, &data)? {
                    return Ok(Some(bitmap));
                }
            }
        }
        for child in node.children().filter(roxmltree::Node::is_element) {
            match child.tag_name().name() {
                "defs" | "symbol" | "marker" | "mask" | "clipPath" | "pattern" | "filter"
                | "linearGradient" | "radialGradient" | "metadata" | "title" | "desc" | "style" => {
                }
                _ => pending.push(child),
            }
        }
    }
    Ok(None)
}

fn zero(value: &str) -> bool {
    value
        .parse::<svgtypes::Length>()
        .is_ok_and(|length| length.number == 0.)
}
