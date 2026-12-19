//! A static page embeds exactly the outlined, self-contained SVG. No script,
//! external resources, or link from the document back to the source is needed.
use std::sync::Arc;

use crate::{Error, Output, Result};

use super::Format;

impl Output {
    /// Save this frozen figure as an offline, script-free HTML page.
    pub fn html(&self, path: impl AsRef<std::path::Path>) -> Result<Self> {
        self.save_with(path, Format::html())
    }
}

pub(super) fn document(svg: &[u8], output: &Output) -> Result<Arc<[u8]>> {
    const HEAD: &str = r#"<!doctype html>
<html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>"#;
    const BODY: &str = r#"</title>
<style>body{margin:0}main>svg{display:block;max-width:100%;height:auto;margin-inline:auto}</style>
</head><body><main>
"#;
    const END: &str = "\n</main></body></html>\n";
    let root = output.accessibility().root();
    let label = root
        .alt_text()
        .or_else(|| root.label())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Figure");
    let title = quick_xml::escape::escape(label);
    let sections = [
        HEAD.as_bytes(),
        title.as_bytes(),
        BODY.as_bytes(),
        svg,
        END.as_bytes(),
    ];
    let len = sections
        .iter()
        .try_fold(0usize, |n, s| n.checked_add(s.len()))
        .ok_or_else(|| Error::Render("HTML page length overflow".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|e| Error::Render(format!("HTML page: {e}").into()))?;
    for section in sections {
        crate::operation::checkpoint()?;
        bytes.extend_from_slice(section);
    }
    Ok(bytes.into())
}
