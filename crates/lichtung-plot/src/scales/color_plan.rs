//! Operation-local continuous mapping constraints. Domain and mapping edges are
//! reconciled separately so a Domain receiver retains its own role selection.

use crate::{scales::ContinuousColorScale, theme::ContinuousColorRole, Error, Result};

#[derive(Default)]
pub(super) struct ContinuousMapping {
    area: Option<ContinuousColorScale>,
    point: Option<ContinuousColorScale>,
    explicit: Option<ContinuousColorScale>,
}

impl ContinuousMapping {
    pub(super) fn include(&mut self, selection: &ContinuousColorScale) -> Result<()> {
        let slot = match selection.resolved_default_role() {
            Some(ContinuousColorRole::Area) => &mut self.area,
            Some(ContinuousColorRole::Point) => &mut self.point,
            None => &mut self.explicit,
        };
        if let Some(previous) = slot {
            if !same_mapping(previous, selection)? {
                return Err(incompatible());
            }
        } else {
            *slot = Some(selection.without_domain());
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<ContinuousColorScale> {
        if let (Some(point), Some(area)) = (&self.point, &self.area) {
            if !point.same_builtin_default_definition(area) && !same_mapping(point, area)? {
                return Err(incompatible());
            }
        }
        if let Some(inherited) = self.point.or(self.area) {
            if let Some(explicit) = self.explicit {
                if !same_mapping(&inherited, &explicit)? {
                    return Err(incompatible());
                }
            }
            return Ok(inherited);
        }
        self.explicit
            .ok_or_else(|| Error::Render("continuous mapping has no member".into()))
    }
}

fn same_mapping(a: &ContinuousColorScale, b: &ContinuousColorScale) -> Result<bool> {
    Ok(a.without_domain().without_resolved_default()
        == b.without_domain().without_resolved_default()
        && a.stops()? == b.stops()?)
}

fn incompatible() -> Error {
    Error::Data(
        "incompatible continuous color mappings in full scale_group or shared continuous guide; use ScaleShare::Domain to share only the numeric domain"
            .into(),
    )
}
