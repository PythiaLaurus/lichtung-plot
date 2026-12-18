//! Native regions have a measured projection but no independent producer.
//! Draw-backed regions already own registered children and inherit insets there.

use super::{
    AddressRole, ChildArea, MarginalStrip, MeasuredPlotPlan, PendingInset, PixelRect,
    PlotRegistryBuilder,
};
use crate::{
    elements::OccurrenceIdentity,
    layout::{interior::MarkPayload, Projection},
    Error, Result,
};

#[derive(Clone, Copy)]
pub(super) enum NativeRegion {
    Matrix(usize),
    Marginal(MarginalStrip),
}

impl NativeRegion {
    pub(super) fn projection(self, parent: &MeasuredPlotPlan) -> Result<&Projection> {
        let payload = parent.result.marks.as_ref().map(|marks| &marks.payload);
        match (self, payload) {
            (Self::Matrix(i), Some(MarkPayload::Matrix(m))) => m.native_projection(i),
            (Self::Marginal(strip), Some(MarkPayload::Marginal(m))) => m
                .region_projections()
                .find_map(|(region, projection)| (strip.region() == region).then_some(projection)),
            _ => None,
        }
        .ok_or_else(|| Error::Render("missing native inset parent projection".into()))
    }
}

pub(super) fn parent_area(
    parent: &MeasuredPlotPlan,
    region: Option<NativeRegion>,
) -> Result<PixelRect> {
    match region {
        None => Ok(parent.result.layout.projection.panel_box()),
        // Matrix reserves a full variable track even when the native
        // diagonal density projects into a fraction of its height.
        Some(NativeRegion::Matrix(i)) => {
            let Some(MarkPayload::Matrix(m)) =
                parent.result.marks.as_ref().map(|marks| &marks.payload)
            else {
                return Err(Error::Render("missing Matrix inset track".into()));
            };
            Ok(m.child_area(i))
        }
        Some(region) => Ok(region.projection(parent)?.panel_box()),
    }
}

pub(super) fn pending<'src>(
    slot: usize,
    registry: &PlotRegistryBuilder<'src>,
    occurrence: &OccurrenceIdentity,
    stack: &mut Vec<PendingInset<'src>>,
) -> Result<()> {
    let parent = &registry.panels[slot];
    for inset in parent.source.insets_spec().iter().rev() {
        for (&[row, column], (path, birth)) in inset.regions.iter().rev() {
            crate::operation::check()?;
            if parent.source.region_drawing(path)?.is_some() {
                continue;
            }
            let (region, role, index, name) = if let Some(grid) = parent.source.matrix_variables() {
                let i = grid.cell_ordinal(row, column)?;
                (
                    NativeRegion::Matrix(i),
                    AddressRole::MatrixCell,
                    i,
                    format!("matrix-{i}"),
                )
            } else {
                let strip = MarginalStrip::ALL[column];
                let role = match strip {
                    MarginalStrip::Top => AddressRole::MarginalTop,
                    MarginalStrip::Right => AddressRole::MarginalRight,
                    MarginalStrip::Joint => AddressRole::MarginalCentral,
                };
                (
                    NativeRegion::Marginal(strip),
                    role,
                    0,
                    format!("marginal-{}", strip.field()),
                )
            };
            let owner = occurrence.child(occurrence.declaring_panel.prefixed(path), birth)?;
            crate::layout::fit::reserve_growth(stack, 1, "native regional insets")?;
            stack.push(PendingInset {
                area: ChildArea::Inset {
                    slot: inset.slot,
                    rect: inset.rect,
                    region: Some(region),
                },
                source: inset.edits.get(&path.steps()[0]).unwrap_or(&inset.child),
                source_window: inset.source_window.clone(),
                connectors: inset.connectors,
                occurrence: owner.inset_child(inset.slot, &inset.identity)?,
                parent_address: parent.scope.address.child(
                    role,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("Matrix cell index overflow".into()))?,
                )?,
                parent_appearance: parent.appearance.clone(),
                parent_render_name: Some(match &parent.scope.render_name {
                    Some(prefix) => format!("{prefix}-{name}"),
                    None => name,
                }),
            });
        }
    }
    Ok(())
}
