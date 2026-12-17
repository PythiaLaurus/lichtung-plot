//! Ownerless coverage for one closed serializer interval. A one-pixel resvg
//! target also limits the intermediate layers in *each* nested clip's local
//! coordinates. After several layer-origin shifts that can cull the probe.
//! Keep the scopes in the pick scene and sample only their flat paint runs.
use super::super::{
    OpenGroupKind, PickClipKind, PickGroup, PickImageSource, PickLeaf, PickLeafGeom, PickNode,
    PickSceneBuilder,
};
use crate::layout::fit::reserve_growth;
use crate::render::raster::{parse_svg_transform_attr, parse_svg_viewport_transform};
use crate::style::{BlendMode, FillRule, Isolation};
use crate::{Error, Result};
use kurbo::{Affine, BezPath, Rect as KRect, Shape};
use roxmltree::Node;
use std::collections::HashMap;

fn number(node: Node<'_, '_>, name: &str, fallback: f64) -> Result<f64> {
    node.attribute(name).map_or(Ok(fallback), |value| {
        value
            .parse()
            .map_err(|_| Error::Render(format!("invalid sealed SVG {name}").into()))
    })
}

fn rect(node: Node<'_, '_>, transform: Affine) -> Result<PickClipKind> {
    let origin = (number(node, "x", 0.)?, number(node, "y", 0.)?);
    let size = (number(node, "width", 0.)?, number(node, "height", 0.)?);
    let rect = KRect::from_origin_size(origin, size);
    let [_, shear_y, shear_x, ..] = transform.as_coeffs();
    if shear_x == 0. && shear_y == 0. {
        Ok(PickClipKind::Rect(transform.transform_rect_bbox(rect)))
    } else {
        Ok(PickClipKind::path(
            transform * rect.to_path(0.),
            FillRule::NonZero,
        ))
    }
}

fn clip(node: Node<'_, '_>, transform: Affine) -> Result<PickClipKind> {
    if node.has_tag_name("rect") {
        return rect(node, transform);
    }
    let data = node
        .attribute("d")
        .ok_or_else(|| Error::Render("missing sealed path geometry".into()))?;
    let path = BezPath::from_svg(data)
        .map_err(|error| Error::Render(format!("sealed clip path: {error}").into()))?;
    let rule = if node.attribute("clip-rule") == Some("evenodd") {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    };
    Ok(PickClipKind::path(transform * path, rule))
}

fn scope(
    node: Node<'_, '_>,
    mut transform: Affine,
    clips: &HashMap<&str, Node<'_, '_>>,
    origin: Affine,
) -> Result<(PickGroup, Affine)> {
    if let Some(raw) = node.attribute("transform") {
        transform *= Affine::new(parse_svg_transform_attr(raw)?.coeffs());
    }
    let mask = if node.has_tag_name("svg") {
        // The frame clips in the parent space, before mapping the viewBox.
        let frame = rect(node, origin * transform)?;
        transform *= Affine::new(parse_svg_viewport_transform(node)?.coeffs());
        Some(frame)
    } else if let Some(url) = node.attribute("clip-path") {
        let shape = url
            .strip_prefix("url(#")
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|id| clips.get(id))
            .ok_or_else(|| Error::Render("missing sealed clip path".into()))?;
        Some(clip(*shape, origin * transform)?)
    } else {
        None
    };
    let style = node.attribute("style").unwrap_or_default();
    let blend = style
        .split(';')
        .find_map(|s| s.strip_prefix("mix-blend-mode:"))
        .map(|name| BlendMode::parse_str(&name.replace('-', "_")))
        .transpose()?
        .unwrap_or(BlendMode::Normal);
    let isolation = if style.contains("isolation:isolate") {
        Isolation::Isolate
    } else {
        Isolation::Auto
    };
    Ok((
        PickGroup {
            opacity: number(node, "opacity", 1.)?,
            blend,
            isolation,
            clip: mask,
            bounds: None,
            children: Vec::new(),
        },
        transform,
    ))
}

fn paint(
    header: &str,
    defs: &str,
    run: &str,
    transform: Affine,
    bounds: KRect,
) -> Result<PickLeaf> {
    let [xx, yx, xy, yy, dx, dy] = transform.as_coeffs();
    let defs = if run.contains("url(#") { defs } else { "" };
    let svg = format!(
        r#"{header}{defs}<g transform="matrix({xx} {yx} {xy} {yy} {dx} {dy})">{run}</g></svg>"#
    );
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &resvg::usvg::Options::default())
        .map_err(|error| Error::Render(format!("sealed pick range: {error}").into()))?;
    Ok(PickLeaf {
        op_order: 0,
        owner: None,
        bounds,
        geom: PickLeafGeom::Image {
            x: bounds.x0,
            y: bounds.y0,
            w: bounds.width(),
            h: bounds.height(),
            inv_transform: None,
            source: PickImageSource::Sealed(Box::new(tree)),
        },
    })
}

pub(super) fn append(roots: &mut Vec<PickNode>, svg: &str, bounds: KRect) -> Result<()> {
    let doc = roxmltree::Document::parse(svg)
        .map_err(|e| Error::Render(format!("sealed pick outline: {e}").into()))?;
    let root = doc.root_element();
    let mut clips = HashMap::new();
    let header = &svg[..root
        .first_element_child()
        .expect("native stroke style")
        .range()
        .end];
    let mut defs = String::from("<defs>");
    for (index, node) in root.descendants().filter(Node::is_element).enumerate() {
        if index.is_multiple_of(256) {
            crate::operation::check()?;
        }
        if node.has_tag_name("clipPath") {
            if let (Some(id), Some(shape)) = (node.attribute("id"), node.first_element_child()) {
                clips.insert(id, shape);
            }
        } else if node
            .parent_element()
            .is_some_and(|p| p.has_tag_name("defs"))
        {
            crate::data::source::reserve_source_string(&mut defs, node.range().len())?;
            defs.push_str(&svg[node.range()]);
        }
    }
    defs.push_str("</defs>");
    let mut builder = PickSceneBuilder::new(None);
    let mut stack = Vec::new();
    let mut transform = Affine::IDENTITY;
    let origin = Affine::translate((bounds.x0, bounds.y0));
    let mut next = root.first_element_child();
    loop {
        crate::operation::check()?;
        let Some(node) = next else {
            let Some((resume, parent)) = stack.pop() else {
                break;
            };
            builder.pop_group()?;
            next = resume;
            transform = parent;
            continue;
        };
        next = node.next_sibling_element();
        match node.tag_name().name() {
            "style" | "defs" | "clipPath" => {}
            "g" | "svg" => {
                if node.attribute("display") == Some("none") {
                    continue;
                }
                let (group, local) = scope(node, transform, &clips, origin)?;
                builder.push_group(OpenGroupKind::Layer, group)?;
                reserve_growth(&mut stack, 1, "sealed coverage scopes")?;
                stack.push((next, transform));
                transform = local;
                next = node.first_element_child();
            }
            _ => {
                let mut range = node.range();
                while let Some(sibling) = next.filter(|n| {
                    !matches!(
                        n.tag_name().name(),
                        "g" | "svg" | "style" | "defs" | "clipPath"
                    )
                }) {
                    range.end = sibling.range().end;
                    next = sibling.next_sibling_element();
                }
                builder.push_leaf(paint(header, &defs, &svg[range], transform, bounds)?);
            }
        }
    }
    reserve_growth(roots, builder.body.len(), "sealed coverage")?;
    roots.extend(builder.body);
    Ok(())
}
