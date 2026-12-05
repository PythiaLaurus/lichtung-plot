//! Exact visible support for fixed raster samples and simple static sources.
//! A report's enclosing rectangle is never used as a positive ink proof.

use crate::layout::{InkExtent, Rect};
use crate::Result;

use super::ImageRendering;

pub(super) fn map_rect(rect: Rect, source: Rect, target: Rect) -> Result<Rect> {
    let sx = target.width() / source.width();
    let sy = target.height() / source.height();
    Rect::new(
        target.left() + (rect.left() - source.left()) * sx,
        target.top() + (rect.top() - source.top()) * sy,
        rect.width() * sx,
        rect.height() * sy,
    )
}

pub(super) fn map_ink(ink: InkExtent, source: Rect, target: Rect) -> Result<InkExtent> {
    match ink {
        InkExtent::Bounds(bounds) => Ok(InkExtent::Bounds(map_rect(bounds, source, target)?)),
        other => Ok(other),
    }
}

pub(super) fn png_ink(
    samples: &super::PngSamples,
    object: Rect,
    clip: Rect,
    rendering: ImageRendering,
) -> Result<InkExtent> {
    let width = f64::from(samples.width);
    let height = f64::from(samples.height);
    let source = Rect::new(0., 0., width, height)?;
    let clip = map_rect(clip, object, source)?;
    let margin = if rendering == ImageRendering::CrispEdges {
        0.
    } else {
        0.5
    };
    let mut result = InkExtent::Empty;
    for (row, pixels) in samples
        .rgba
        .chunks_exact(samples.width as usize)
        .enumerate()
    {
        crate::operation::checkpoint()?;
        let y = f64::from(u32::try_from(row).expect("validated image rows"));
        let top = (y - margin).max(0.);
        let bottom = (y + 1. + margin).min(height);
        if bottom <= clip.top() || top >= clip.top() + clip.height() {
            continue;
        }
        for (column, pixel) in pixels.iter().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let x = f64::from(u32::try_from(column).expect("validated image columns"));
            let left = (x - margin).max(0.);
            let right = (x + 1. + margin).min(width);
            let support = Rect::new(left, top, right - left, bottom - top)?;
            if let Some(bounds) = support.intersection(clip) {
                result = result.union(InkExtent::Bounds(bounds));
            }
        }
    }
    map_ink(result, source, object)
}

/// Proofs for solid axis-aligned rectangles and ellipses. Other source
/// programs keep their drawing behavior even when a tight bound is unknown.
pub(super) fn simple_svg_ink(source: &str, viewport: Rect, clip: Rect) -> Result<InkExtent> {
    let document = super::asset::parse_svg(source)?;
    let root = document.root_element();
    let allowed_root = |name: &str| {
        matches!(
            name,
            "width" | "height" | "version" | "id" | "viewBox" | "preserveAspectRatio"
        )
    };
    if root.attributes().any(|attr| !allowed_root(attr.name()))
        || document
            .descendants()
            .any(|node| node.has_tag_name("style"))
    {
        return Ok(InkExtent::Unknown);
    }
    let mapping = svg_viewport_mapping(root, viewport)?;
    let Some((coordinates, mapped)) = mapping else {
        return Ok(InkExtent::Unknown);
    };
    let mut ink = InkExtent::Empty;
    for node in root.children().filter(roxmltree::Node::is_element) {
        crate::operation::check()?;
        if node.tag_name().namespace() != root.tag_name().namespace() {
            return Ok(InkExtent::Unknown);
        }
        if matches!(
            node.tag_name().name(),
            "title" | "desc" | "metadata" | "defs"
        ) {
            continue;
        }
        ink = ink.union(solid_svg_ink(node, coordinates, mapped, clip)?);
    }
    Ok(ink)
}

fn svg_viewport_mapping(
    root: roxmltree::Node<'_, '_>,
    viewport: Rect,
) -> Result<Option<(Rect, Rect)>> {
    let Some(view) = root.attribute("viewBox") else {
        return Ok(Some((viewport, viewport)));
    };
    let Ok(view) = view.parse::<svgtypes::ViewBox>() else {
        return Ok(None);
    };
    let coordinates = Rect::new(view.x, view.y, view.w, view.h)?;
    let aspect = root
        .attribute("preserveAspectRatio")
        .unwrap_or("xMidYMid meet");
    let Ok(aspect) = aspect.parse::<svgtypes::AspectRatio>() else {
        return Ok(None);
    };
    if aspect.align == svgtypes::Align::None {
        return Ok(Some((coordinates, viewport)));
    }
    let scale = if aspect.slice {
        (viewport.width() / view.w).max(viewport.height() / view.h)
    } else {
        (viewport.width() / view.w).min(viewport.height() / view.h)
    };
    let width = view.w * scale;
    let height = view.h * scale;
    let (x, y) = match aspect.align {
        svgtypes::Align::XMinYMin => (0., 0.),
        svgtypes::Align::XMidYMin => (0.5, 0.),
        svgtypes::Align::XMaxYMin => (1., 0.),
        svgtypes::Align::XMinYMid => (0., 0.5),
        svgtypes::Align::XMidYMid => (0.5, 0.5),
        svgtypes::Align::XMaxYMid => (1., 0.5),
        svgtypes::Align::XMinYMax => (0., 1.),
        svgtypes::Align::XMidYMax => (0.5, 1.),
        svgtypes::Align::XMaxYMax => (1., 1.),
        svgtypes::Align::None => unreachable!(),
    };
    let mapped = Rect::new(
        viewport.left() + (viewport.width() - width) * x,
        viewport.top() + (viewport.height() - height) * y,
        width,
        height,
    )?;
    Ok(Some((coordinates, mapped)))
}

fn opaque_support(node: roxmltree::Node<'_, '_>) -> Option<bool> {
    if node.attribute("display") == Some("none")
        || matches!(node.attribute("visibility"), Some("hidden" | "collapse"))
    {
        return Some(false);
    }
    for name in ["opacity", "fill-opacity"] {
        let alpha = node
            .attribute(name)
            .unwrap_or("1")
            .parse::<svgtypes::Length>()
            .ok()?;
        if !matches!(
            alpha.unit,
            svgtypes::LengthUnit::None | svgtypes::LengthUnit::Percent
        ) || !alpha.number.is_finite()
        {
            return None;
        }
        if alpha.number <= 0. {
            return Some(false);
        }
    }
    let fill = node.attribute("fill").unwrap_or("black");
    match svgtypes::Paint::from_str(fill).ok()? {
        svgtypes::Paint::None => Some(false),
        svgtypes::Paint::Color(color) if color.alpha > 0 => Some(true),
        svgtypes::Paint::Color(_)
            if fill == "transparent"
                || (fill.starts_with('#') && fill.ends_with("00") && fill.len() == 9)
                || (fill.starts_with('#') && fill.ends_with('0') && fill.len() == 5) =>
        {
            Some(false)
        }
        _ => None,
    }
}

fn solid_svg_ink(
    node: roxmltree::Node<'_, '_>,
    coordinates: Rect,
    mapped: Rect,
    clip: Rect,
) -> Result<InkExtent> {
    let tag = node.tag_name().name();
    if !matches!(tag, "rect" | "circle" | "ellipse")
        || node.children().any(|child| child.is_element())
    {
        return Ok(InkExtent::Unknown);
    }
    if node.attributes().any(|attr| {
        let name = attr.name();
        let geometry = match tag {
            "rect" => matches!(name, "x" | "y" | "width" | "height"),
            "circle" => matches!(name, "cx" | "cy" | "r"),
            _ => matches!(name, "cx" | "cy" | "rx" | "ry"),
        };
        !geometry
            && !matches!(
                name,
                "id" | "fill" | "fill-opacity" | "opacity" | "stroke" | "visibility" | "display"
            )
    }) || node
        .attribute("stroke")
        .is_some_and(|value| value != "none")
    {
        return Ok(InkExtent::Unknown);
    }
    match opaque_support(node) {
        Some(false) => return Ok(InkExtent::Empty),
        Some(true) => {}
        None => return Ok(InkExtent::Unknown),
    }
    let length = |name: &str, relative: f64| -> Option<f64> {
        let value = node
            .attribute(name)
            .unwrap_or("0")
            .parse::<svgtypes::Length>()
            .ok()?;
        match value.unit {
            svgtypes::LengthUnit::None | svgtypes::LengthUnit::Px => Some(value.number),
            svgtypes::LengthUnit::Percent => Some(value.number * relative / 100.),
            _ => None,
        }
    };
    let (w, h) = (coordinates.width(), coordinates.height());
    if tag == "rect" {
        let (Some(x), Some(y), Some(w), Some(h)) = (
            length("x", w),
            length("y", h),
            length("width", w),
            length("height", h),
        ) else {
            return Ok(InkExtent::Unknown);
        };
        if w <= 0. || h <= 0. {
            return Ok(InkExtent::Empty);
        }
        let bounds = map_rect(Rect::new(x, y, w, h)?, coordinates, mapped)?;
        return Ok(bounds
            .intersection(clip)
            .map_or(InkExtent::Empty, InkExtent::Bounds));
    }
    let (Some(cx), Some(cy)) = (length("cx", w), length("cy", h)) else {
        return Ok(InkExtent::Unknown);
    };
    let radius = if tag == "circle" {
        let r = length("r", w.hypot(h) / 2_f64.sqrt());
        (r, r)
    } else {
        (length("rx", w), length("ry", h))
    };
    let (Some(rx), Some(ry)) = radius else {
        return Ok(InkExtent::Unknown);
    };
    if rx <= 0. || ry <= 0. {
        return Ok(InkExtent::Empty);
    }
    let bounds = map_rect(
        Rect::new(cx - rx, cy - ry, 2. * rx, 2. * ry)?,
        coordinates,
        mapped,
    )?;
    ellipse_ink(bounds, clip)
}

fn ellipse_ink(bounds: Rect, clip: Rect) -> Result<InkExtent> {
    let Some(clip) = bounds.intersection(clip) else {
        return Ok(InkExtent::Empty);
    };
    let (rx, ry) = (bounds.width() / 2., bounds.height() / 2.);
    let (cx, cy) = (bounds.left() + rx, bounds.top() + ry);
    let dx = (cx - cx.clamp(clip.left(), clip.left() + clip.width())) / rx;
    let dy = (cy - cy.clamp(clip.top(), clip.top() + clip.height())) / ry;
    if dx.hypot(dy) >= 1. {
        return Ok(InkExtent::Empty);
    }
    let x_span = rx * (1. - dy * dy).max(0.).sqrt();
    let y_span = ry * (1. - dx * dx).max(0.).sqrt();
    let visible = Rect::new(cx - x_span, cy - y_span, 2. * x_span, 2. * y_span)?;
    Ok(visible
        .intersection(clip)
        .map_or(InkExtent::Empty, InkExtent::Bounds))
}
