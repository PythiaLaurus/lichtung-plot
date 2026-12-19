//! Strict vector admission uses final marks and their actual paint scopes.
//! A resource in a library or an unrelated region is not a painted image.
use kurbo::Affine;

use super::{build::Builder, PublicationImage, PublicationItem as Item, PublicationPaint as Paint};
use crate::output::format::Encoding;
use crate::{
    errors::{Diagnostic, ErrorContext, OperationPhase},
    layout::InkExtent,
    output::RegionPlan,
    render::ink::geometry::{close_for_fill, intersect_fill, masked_rectangle, ClipPath},
    Error, Output, Result,
};

pub(in crate::output) fn validate_vector(
    output: &Output,
    frame: RegionPlan,
    encoding: Encoding,
) -> Result<()> {
    let Some(clip) = frame.selected.intersection(frame.viewport) else {
        return Ok(());
    };
    let mut builder = Builder::default();
    builder.source_assets = true;
    builder.diagnostic_names = true;
    let page = builder.finish(output)?;
    if page.images().is_empty() {
        return Ok(());
    }
    let mut transform = Affine::IDENTITY;
    let mut visible = true;
    let mut scale_pen = !matches!(encoding, Encoding::Svg | Encoding::Svgz);
    let mut scopes = Vec::new();
    let mut masks = Vec::new();
    for (index, item) in page.items().enumerate() {
        crate::operation::check()?;
        let saved = (transform, visible, masks.len(), scale_pen);
        match item {
            Item::PushTransform(matrix) => {
                scopes.push(saved);
                transform *= Affine::new(matrix.coeffs());
                scale_pen |= matches!(&page.0.items[index].op, super::Op::FixedTransform(_));
            }
            Item::PushGroup { opacity, .. } => {
                scopes.push(saved);
                visible &= opacity > 0.;
            }
            Item::PushClip { path, rule } => {
                scopes.push(saved);
                masks.push(ClipPath {
                    path: transform * close_for_fill(&path.0.to_kurbo()),
                    rule,
                });
            }
            Item::Pop => {
                let (matrix, active, count, scaled) = scopes.pop().expect("balanced frozen page");
                scale_pen = scaled;
                transform = matrix;
                visible = active;
                masks.truncate(count);
            }
            Item::Image {
                image, rect, layer, ..
            } if visible => {
                if masked_rectangle(rect, transform, clip, &masks)? != InkExtent::Empty {
                    check_image(image, index, layer, "image", encoding)?;
                }
            }
            Item::Fill {
                path,
                rule,
                paint: Paint::Tile(tile),
                layer,
                ..
            } if visible => {
                let shape = transform * close_for_fill(&path.0.to_kurbo());
                if intersect_fill(&shape, rule, clip, &masks)? != InkExtent::Empty {
                    check_tile(tile, index, layer, encoding)?;
                }
            }
            Item::Stroke {
                path,
                paint: Paint::Tile(tile),
                style,
                layer,
                ..
            } if visible
                && style.width > 0.
                && stroke_ink(path.curves(), style, transform, clip, &masks, scale_pen)?
                    != InkExtent::Empty =>
            {
                check_tile(tile, index, layer, encoding)?;
            }
            _ => {}
        }
    }
    Ok(())
}

// Only the native SVG root uses a non-scaling pen. Fixed native
// fragments scale caps and dashes with the path (emit_native_fragment).
fn stroke_ink(
    mut path: kurbo::BezPath,
    style: &super::PublicationStroke,
    transform: Affine,
    clip: crate::layout::Rect,
    masks: &[ClipPath],
    scale_pen: bool,
) -> Result<InkExtent> {
    use crate::render::ink::stroke_outline;
    use crate::style::{FillRule, LineCap};

    let pen_map = if scale_pen {
        transform
    } else {
        path.apply_affine(transform);
        Affine::IDENTITY
    };
    let measure = |run: &kurbo::BezPath| {
        let pen = stroke_outline(
            run.iter(),
            style.width,
            style.cap,
            style.join,
            style.miter_limit,
        );
        if pen.is_empty() {
            return Ok(if style.cap == LineCap::Butt || run.is_empty() {
                InkExtent::Empty
            } else {
                InkExtent::Unknown
            });
        }
        intersect_fill(
            &(pen_map * close_for_fill(&pen)),
            FillRule::NonZero,
            clip,
            masks,
        )
    };
    if style.dashes.is_empty() {
        return measure(&path);
    }
    // A dash cap can extend beyond a bevel or round join. Only butt
    // dashes are contained in the continuous stroke at every turn.
    if style.cap == LineCap::Butt && measure(&path)? == InkExtent::Empty {
        return Ok(InkExtent::Empty);
    }
    if style.cap != LineCap::Butt && style.dashes.iter().step_by(2).any(|&d| d == 0.) {
        // Isolated caps cannot be recovered from positive runs alone.
        // A square cap can project beyond both sides of a bevel.
        use kurbo::Shape;
        let radius = style.width * std::f64::consts::FRAC_1_SQRT_2;
        let bounds = path.bounding_box().inflate(radius, radius);
        let envelope = pen_map * bounds.to_path(0.001);
        if intersect_fill(&envelope, FillRule::NonZero, clip, masks)? != InkExtent::Empty {
            return Ok(InkExtent::Unknown);
        }
    }
    style.dash_ink(&path, measure)
}

fn check_tile(
    tile: &super::PublicationTile,
    index: usize,
    layer: Option<&str>,
    encoding: Encoding,
) -> Result<()> {
    // Cell paths are already in local coordinates. The cell's own clip
    // applies before repetition, independently of the outer path.
    let cell = crate::layout::Rect::new(0., 0., tile.size.0, tile.size.1)?;
    for item in tile.items() {
        crate::operation::check()?;
        match item {
            Item::Image { image, .. } => {
                check_image(image, index, layer, "pattern tile", encoding)?;
            }
            Item::Fill {
                path,
                rule,
                paint: Paint::Tile(child),
                ..
            } => {
                let shape = close_for_fill(&path.curves());
                if intersect_fill(&shape, rule, cell, &[])? != InkExtent::Empty {
                    check_tile(child, index, layer, encoding)?;
                }
            }
            Item::Stroke {
                path,
                style,
                paint: Paint::Tile(child),
                ..
            } if style.width > 0.
                && stroke_ink(path.curves(), style, Affine::IDENTITY, cell, &[], true)?
                    != InkExtent::Empty =>
            {
                check_tile(child, index, layer, encoding)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_image(
    image: &PublicationImage,
    index: usize,
    layer: Option<&str>,
    kind: &str,
    encoding: Encoding,
) -> Result<()> {
    let bitmap = if let Some(field) = image.field() {
        if !field.may_paint()? {
            return Ok(());
        }
        format!("deferred pixel field ({})", image.mime_type())
    } else if matches!(
        encoding,
        Encoding::Emf(_)
            | Encoding::Wmf(..)
            | Encoding::Pdf
            | Encoding::Pgf
            | Encoding::PgfBundle
            | Encoding::Pict
            | Encoding::Ps
            | Encoding::Eps
    ) && image.mime_type() == "image/svg+xml"
    {
        "rendering of an external SVG asset".to_owned()
    } else {
        let Some(mime) = crate::composition::bitmap_paint(image.mime_type(), image.as_bytes())?
        else {
            return Ok(());
        };
        if image.mime_type() == "image/svg+xml" {
            format!("embedded {mime} in SVG asset")
        } else {
            mime
        }
    };
    let mut context = ErrorContext::new().with_operation(OperationPhase::Write);
    let location = if let Some(owner) = image.owner() {
        context = context.with_element(owner.reference.clone());
        let slot = owner
            .reference
            .layer_slot()
            .map_or_else(|| "panel".to_owned(), |slot| format!("{slot:?}"));
        let name = owner
            .name
            .as_deref()
            .or(layer)
            .map_or_else(String::new, |name| format!(" {name:?}"));
        format!("{slot}{name} in {:?}", owner.reference.panel())
    } else {
        layer.unwrap_or("page").to_owned()
    };
    let message = format!(
        "graphics=vector_only: layer {location}, paint item {}: {kind} uses raster {bitmap}; select graphics=mixed",
        index+1
    );
    Err(Error::Render(
        Diagnostic::from(message).with_context(context),
    ))
}
