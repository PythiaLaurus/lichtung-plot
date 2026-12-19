//! Plot rails retain the exact fixed media value for component readback.
//! Only the image/frozen role participates in visual matching.
use super::{invalid, Capture, InlineTable, Result};
use crate::{
    builder::description::PlotFixedComponent,
    composition::{recipe::capture_content, CompositionSource, PlotFixedSource},
};

pub(super) fn check_role(rail: &PlotFixedComponent, image: bool) -> Result<()> {
    if matches!(rail.source, PlotFixedSource::Image(_)) != image {
        return Err(invalid("incompatible fixed rail media type"));
    }
    Ok(())
}

pub(super) fn capture(
    rail: &PlotFixedComponent,
    row: &mut InlineTable,
    path: &str,
    full: Option<&mut Capture>,
) -> Result<()> {
    if let Some(ctx) = full {
        let mut content = match &rail.source {
            PlotFixedSource::Image(image) => CompositionSource::from(image),
            PlotFixedSource::Output(output) => output.into(),
            PlotFixedSource::Composite(composite) => composite.into(),
            PlotFixedSource::Drawn(piece) => piece.into(),
        };
        content.1.clone_from(&rail.origin);
        capture_content(&content, row, ctx, path)?;
    } else {
        let key = if matches!(rail.source, PlotFixedSource::Image(_)) {
            "asset"
        } else {
            "frozen"
        };
        row.insert(key, InlineTable::new().into());
    }
    Ok(())
}
