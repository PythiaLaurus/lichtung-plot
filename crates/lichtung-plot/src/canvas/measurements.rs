//! A shared range is expressed in one member's physical reference, then
//! mapped back to each panel. Tick sharing additionally requires one unit.
use super::Canvas;
use crate::{
    builder::PlotDescription,
    coordinates::AxisRef,
    data::source::collect_source,
    scales::RangeShare,
    units::{Unit, UnitTarget, UnitTargetDomain},
    Error, Result,
};
use std::collections::HashMap;

type Targets = HashMap<usize, [Option<Unit>; 2]>;

impl Canvas {
    pub(super) fn measurement_targets(&self) -> Result<Targets> {
        let mut targets = Targets::new();
        let declarations = &self.range_groups;
        let xs = declarations
            .x_groups
            .iter()
            .zip(&declarations.x_shares)
            .map(|(indices, &share)| (0, share, indices));
        let ys = declarations
            .extra_groups
            .iter()
            .filter_map(|(axis, share, indices)| {
                (*axis == AxisRef::Y).then_some((1, *share, indices))
            });
        for (side, share, indices) in xs.chain(ys) {
            let policy = |i| {
                self.placements.plot(i)?.payload.axes[side]
                    .units
                    .as_ref()?
                    .target
                    .as_ref()
            };
            let ticks = share == RangeShare::Ticks;
            if !indices
                .iter()
                .filter_map(|&i| policy(i))
                .any(|t| ticks || t.target_domain().is_some())
            {
                continue;
            }
            let plots = collect_source(
                indices
                    .iter()
                    .filter_map(|&i| self.placements.plot(i).map(Ok)),
            )?;
            super::reserve_canvas_range_map(
                &mut targets,
                indices.len(),
                "Canvas measurement targets",
            )?;
            if ticks {
                if let Some(unit) = PlotDescription::shared_axis_target(&plots, side)? {
                    for &i in indices {
                        targets.entry(i).or_default()[side] = Some(unit.clone());
                    }
                }
                continue;
            }
            // Sharing a domain leaves the display policy local. Each
            // requested policy still trains on the complete physical group.
            for domain in [UnitTargetDomain::Training, UnitTargetDomain::Visible] {
                let requesting = |i| policy(i).and_then(UnitTarget::target_domain) == Some(domain);
                if !indices.iter().copied().any(requesting) {
                    continue;
                }
                let automatic = UnitTarget::Automatic(domain);
                let unit = PlotDescription::resolve_axis_target(&plots, side, Some(&automatic))?;
                for &i in indices {
                    if requesting(i) {
                        targets.entry(i).or_default()[side].clone_from(&unit);
                    }
                }
            }
        }
        Ok(targets)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Domain {
    pub(crate) range: (f64, f64),
    pub(crate) unit: Option<Unit>,
}

impl Domain {
    pub(crate) fn in_unit(&self, to: Option<&Unit>) -> Result<(f64, f64)> {
        translate(self.range, self.unit.as_ref(), to)
    }
}

pub(crate) fn translate(
    range: (f64, f64),
    from: Option<&Unit>,
    to: Option<&Unit>,
) -> Result<(f64, f64)> {
    match (from, to) {
        (None, None) => Ok(range),
        (Some(a), Some(b)) if a.same_representation(b) => Ok(range),
        (Some(a), Some(b)) => a.converter_to(b)?.convert_interval(range),
        _ => Err(Error::Data(
            "cannot share a physical range with an axis missing its measurement unit".into(),
        )),
    }
}

pub(super) fn validate(
    from: Option<&Unit>,
    to: Option<&Unit>,
    share: RangeShare,
    exponent: bool,
) -> Result<()> {
    match (from,to) {
        (None,None)=>Ok(()),
        (Some(a),Some(b)) if a.same_representation(b)=>Ok(()),
        (Some(a),Some(b)) if share == RangeShare::Domain && !exponent=>a.converter_to(b).map(|_|()),
        (Some(a), Some(b))=>Err(Error::Data(format!("shared ticks or logarithmic Forest exponents require a common target; found {} and {}",a.expression(),b.expression()).into())),
        _=>Err(Error::Data("cannot share a physical range with an axis missing its measurement unit".into())),
    }
}
