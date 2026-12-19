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
    builder.diagnostic_names = matches!(encoding, Encoding::Pgf | Encoding::PgfBundle);
    let page = builder.finish(output)?;
    if page.images().is_empty() {
        return Ok(());
    }
    let mut transform = Affine::IDENTITY;
    let mut visible = true;
    let mut scopes = Vec::new();
    let mut masks = Vec::new();
    for (index, item) in page.items().enumerate() {
        crate::operation::check()?;
        let saved = (transform, visible, masks.len());
        match item {
            Item::PushTransform(matrix) => {
                scopes.push(saved);
                transform *= Affine::new(matrix.coeffs());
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
                let (matrix, active, count) = scopes.pop().expect("balanced frozen page");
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
                && stroke_ink(path.curves(), style, transform, clip, &masks, encoding)?
                    != InkExtent::Empty =>
            {
                check_tile(tile, index, layer, encoding)?;
            }
            _ => {}
        }
    }
    Ok(())
}

// SVG uses a non-scaling pen in the page frame. PDF transforms the
// entire local stroke, including caps and dashes, with the placement.
fn stroke_ink(
    mut path: kurbo::BezPath,
    style: &super::PublicationStroke,
    transform: Affine,
    clip: crate::layout::Rect,
    masks: &[ClipPath],
    encoding: Encoding,
) -> Result<InkExtent> {
    use crate::render::ink::{dash_ink, stroke_outline};
    use crate::style::FillRule;

    let pen_map = if matches!(
        encoding,
        Encoding::Emf(_)
            | Encoding::Wmf(..)
            | Encoding::Pdf
            | Encoding::Pgf
            | Encoding::PgfBundle
            | Encoding::Pict
            | Encoding::Ps
            | Encoding::Eps
    ) {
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
        if pen.is_empty() && !run.is_empty() {
            return Ok(InkExtent::Unknown);
        }
        intersect_fill(
            &(pen_map * close_for_fill(&pen)),
            FillRule::NonZero,
            clip,
            masks,
        )
    };
    let full = measure(&path)?;
    if full == InkExtent::Empty || style.dashes.is_empty() {
        return Ok(full);
    }
    if style.dashes.contains(&0.) {
        // A zero-length interval may draw an isolated cap.
        return Ok(InkExtent::Unknown);
    }
    dash_ink(&path, style.dash_offset, &style.dashes, measure)
}

fn check_tile(
    tile: &super::PublicationTile,
    index: usize,
    layer: Option<&str>,
    encoding: Encoding,
) -> Result<()> {
    for item in tile.items() {
        match item {
            Item::Image { image, .. } => {
                check_image(image, index, layer, "pattern tile", encoding)?;
            }
            Item::Fill {
                paint: Paint::Tile(child),
                ..
            }
            | Item::Stroke {
                paint: Paint::Tile(child),
                ..
            } => check_tile(child, index, layer, encoding)?,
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
