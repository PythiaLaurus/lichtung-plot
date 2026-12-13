//! Inspect reached source nodes before normalization. In particular, usvg can
//! discard a subtree for an empty mask or an unresolved reference.
use std::collections::HashMap;

use resvg::usvg;
use roxmltree::{Node, NodeId};

use super::{css, raster_svg, read_data_uri, resources, AssetView};
use crate::{operation, Error, Result};

impl AssetView {
    pub(in crate::composition) fn outline_tree(&self) -> Result<usvg::Tree> {
        let href = self.href(true)?;
        if self.outlined.is_some() {
            // Freezing foreign text may already have normalized the document.
            inspect(&read_data_uri(&self.preserved)?.1, false)?;
        }
        let (_, bytes) = read_data_uri(href)?;
        inspect(&bytes, true)?;
        // The same static, offline tree as the foreign image device, with
        // neither font discovery nor a preserved-text fallback.
        raster_svg(&bytes)
    }
}

struct Source<'a, 'input> {
    ids: HashMap<&'a str, Node<'a, 'input>>,
    sheet: simplecss::StyleSheet<'a>,
    finished: HashMap<NodeId, bool>,
    outlined: bool,
}

fn inspect(bytes: &[u8], outlined: bool) -> Result<()> {
    let doc = resources::parse(resources::utf8(bytes)?)?;
    let mut source = Source {
        ids: HashMap::new(),
        sheet: css::sheet(&doc),
        finished: HashMap::new(),
        outlined,
    };
    for node in doc.descendants().filter(Node::is_element) {
        operation::check()?;
        if let Some(id) = node.attribute("id") {
            source.ids.insert(id, node);
        }
    }
    source.visit(doc.root_element(), 0)
}

impl<'a, 'input> Source<'a, 'input> {
    fn visit(&mut self, node: Node<'a, 'input>, depth: usize) -> Result<()> {
        operation::check()?;
        match self.finished.get(&node.id()) {
            Some(true) => return Ok(()),
            None if depth <= 128 => {}
            _ => {
                return Err(Error::Render(
                    "recursive or excessively nested SVG geometry".into(),
                ))
            }
        }
        self.finished.insert(node.id(), false);
        let declarations = css::declarations(node, &self.sheet);
        let property = |name| {
            declarations
                .iter()
                .rev()
                .find(|d| d.name == name)
                .map(|d| d.value)
                .or_else(|| node.attribute(name))
                .map(str::trim)
        };
        if property("display") == Some("none") {
            self.finished.insert(node.id(), true);
            return Ok(());
        }
        if let Some(value) = property("transform").filter(|v| *v != "none") {
            value
                .parse::<svgtypes::Transform>()
                .map_err(|e| Error::Render(format!("unsupported SVG transform: {e}").into()))?;
        }
        for name in ["filter", "mask", "mask-image", "vector-effect"] {
            if property(name).is_some_and(|v| v != "none") {
                return Err(Error::Render(
                    format!("SVG {name} cannot be represented by a solid vector outline").into(),
                ));
            }
        }
        for name in ["fill", "stroke"] {
            let Some(value) = property(name) else {
                continue;
            };
            let paint = svgtypes::Paint::from_str(value)
                .map_err(|e| Error::Render(format!("unsupported SVG {name}: {e}").into()))?;
            if let svgtypes::Paint::FuncIRI(id, fallback) = paint {
                let supported = self.ids.get(id).map_or(fallback.is_some(), |n| {
                    matches!(n.tag_name().name(), "linearGradient" | "radialGradient")
                });
                if !supported {
                    return Err(Error::Render(
                        format!("unsupported SVG {name} paint server #{id}").into(),
                    ));
                }
            }
        }
        for (name, kind) in [
            ("clip-path", "clipPath"),
            ("marker", "marker"),
            ("marker-start", "marker"),
            ("marker-mid", "marker"),
            ("marker-end", "marker"),
        ] {
            let Some(value) = property(name).filter(|v| *v != "none") else {
                continue;
            };
            let target = svgtypes::FuncIRI::from_str(value)
                .ok()
                .and_then(|iri| self.ids.get(iri.0))
                .filter(|n| n.has_tag_name(kind))
                .ok_or_else(|| {
                    Error::Render(format!("unsupported or unresolved SVG {name} {value:?}").into())
                })?;
            self.visit(*target, depth + 1)?;
        }
        self.geometry(node, depth)?;
        self.finished.insert(node.id(), true);
        Ok(())
    }

    fn geometry(&mut self, node: Node<'a, 'input>, depth: usize) -> Result<()> {
        let shape = |tag| {
            matches!(
                tag,
                "path" | "rect" | "circle" | "ellipse" | "polygon" | "polyline" | "line" | "text"
            )
        };
        let href = || {
            node.attribute(("http://www.w3.org/1999/xlink", "href"))
                .or_else(|| node.attribute("href"))
        };
        match node.tag_name().name() {
            "image" => {
                let (mime, nested) = read_data_uri(href().unwrap_or_default())?;
                if mime != "image/svg+xml" {
                    return Err(Error::Render(
                        format!("embedded raster image {mime} has no vector geometry").into(),
                    ));
                }
                inspect(&nested, self.outlined)?;
            }
            "use" => {
                let target = href()
                    .and_then(|v| v.strip_prefix('#'))
                    .and_then(|id| self.ids.get(id))
                    .ok_or_else(|| {
                        Error::Render(format!("unresolved SVG use {:?}", href()).into())
                    })?;
                if node
                    .parent_element()
                    .is_some_and(|p| p.has_tag_name("clipPath"))
                    && !shape(target.tag_name().name())
                {
                    return Err(Error::Render(
                        "unsupported indirect SVG clipPath use".into(),
                    ));
                }
                self.visit(*target, depth + 1)?;
            }
            "text" | "tspan" | "textPath" if self.outlined => {
                return Err(Error::Render("missing frozen SVG text outlines".into()));
            }
            // Check effects on spans before the frozen glyph paths lose their ancestry.
            "svg" | "g" | "a" | "symbol" | "clipPath" | "marker" | "text" | "tspan"
            | "textPath" => {
                for child in node.children().filter(Node::is_element) {
                    let name = child.tag_name().name();
                    // Definition content is checked at a reference, not at declaration.
                    match name {
                        "defs" | "symbol" | "marker" | "clipPath" | "mask" | "filter"
                        | "pattern" | "linearGradient" | "radialGradient" | "style" | "title"
                        | "desc" | "metadata" => continue,
                        _ if node.has_tag_name("clipPath") && name != "use" && !shape(name) => {
                            return Err(Error::Render(
                                format!("unsupported SVG clipPath child {name}").into(),
                            ));
                        }
                        _ => {}
                    }
                    self.visit(child, depth + 1)?;
                }
            }
            "path" => {
                if let Some(d) = node.attribute("d") {
                    for segment in svgtypes::PathParser::from(d) {
                        operation::check()?;
                        segment
                            .map_err(|e| Error::Render(format!("invalid SVG path: {e}").into()))?;
                    }
                }
            }
            tag if shape(tag) => {}
            tag => {
                return Err(Error::Render(
                    format!("unsupported SVG {tag} geometry").into(),
                ))
            }
        }
        Ok(())
    }
}
