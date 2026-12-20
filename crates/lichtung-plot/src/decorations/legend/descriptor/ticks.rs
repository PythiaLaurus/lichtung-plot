//! Numeric colorbar sources. Prepare semantic anchors and optional candidates
//! together before font admission. Only the measured projection reduces density.

use super::{same_value, ContinuousTicks};
use crate::numeric::format::NumericFormat;
use crate::theme::{ContinuousColorScale, Normalization};
use crate::{Error, Result};
use std::sync::Arc;

fn fraction(
    domain: (f64, f64),
    selection: Option<&ContinuousColorScale>,
    value: f64,
) -> Result<f64> {
    if value < domain.0 || value > domain.1 {
        return Err(Error::Data(
            "colorbar position is outside the trained domain".into(),
        ));
    }
    if same_value(domain.0, domain.1) {
        return Ok(0.5);
    }
    if same_value(value, domain.0) {
        return Ok(0.);
    }
    if same_value(value, domain.1) {
        return Ok(1.);
    }
    let norm = selection.map_or(
        &Normalization::Linear,
        ContinuousColorScale::get_normalization,
    );
    match norm {
        Normalization::Linear | Normalization::Binned { .. } | Normalization::Cyclic { .. } => {
            crate::numeric::mapping::normalized_fraction(domain, value)
        }
        _ => crate::numeric::mapping::normalized_fraction(
            norm.guide_span(domain)?,
            norm.normalize_unclamped(domain, value)?,
        ),
    }
}

pub(crate) fn domain_tick_values_and_fractions(
    domain: (f64, f64),
    center: Option<f64>,
    selection: Option<&ContinuousColorScale>,
) -> Result<(Vec<f64>, Vec<f64>)> {
    let norm = selection.map(ContinuousColorScale::get_normalization);
    let vals = if let Some(values) = selection.and_then(ContinuousColorScale::get_tick_positions) {
        crate::data::source::collect_source(values.iter().copied().map(Ok))?
    } else if same_value(domain.0, domain.1) {
        if selection
            .and_then(ContinuousColorScale::get_tick_count)
            .is_some_and(|n| n > 1)
        {
            return Err(Error::Data(
                "a constant color scale has only one tick".into(),
            ));
        }
        vec![domain.0]
    } else if let Some(count) = selection.and_then(ContinuousColorScale::get_tick_count) {
        crate::layout::panel::count_positions(
            domain,
            None,
            (
                count,
                crate::coordinates::TickSpace::Data,
                crate::coordinates::TickSingleton::Midpoint,
            ),
            false,
        )?
        .coordinates
    } else if let Some(Normalization::Binned { boundaries, .. }) = norm {
        crate::data::source::collect_source(boundaries.iter().copied().map(Ok))?
    } else {
        let mid = center.or(match norm {
            Some(Normalization::TwoSlope { vcenter }) => Some(*vcenter),
            _ => None,
        });
        let mut values = vec![domain.0];
        if let Some(mid) = mid.filter(|m| *m > domain.0 && *m < domain.1) {
            values.push(mid);
        }
        values.push(domain.1);
        values
    };
    let fractions =
        crate::data::source::collect_source(vals.iter().map(|&v| fraction(domain, selection, v)))?;
    if fractions.iter().any(|v| !(0.0..=1.0).contains(v)) {
        return Err(Error::Data(
            "continuous guide ticks must project onto the colorbar".into(),
        ));
    }
    Ok((vals, fractions))
}

fn automatic_candidates(domain: (f64, f64), norm: &Normalization) -> Result<Vec<f64>> {
    if matches!(norm, Normalization::Log { .. }) {
        let lo = crate::numeric::log10(domain.0)?;
        let hi = crate::numeric::log10(domain.1)?;
        // Above one decade, prefer powers of ten. Short spans can also
        // display 2 and 5; sub-decade views use a local data-space lattice.
        if hi - lo >= 1. {
            let mut candidates = Vec::new();
            let factors: &[f64] = if hi - lo < 4. { &[1., 2., 5.] } else { &[1.] };
            let step = ((hi - lo) / 10.).ceil().max(1.);
            for exponent in -323..=308 {
                let e = f64::from(exponent);
                if e < lo.floor() || e > hi || e.rem_euclid(step) != 0. {
                    continue;
                }
                let decade = crate::layout::panel::decimal_power(exponent);
                for factor in factors {
                    candidates.push(decade * factor);
                }
            }
            return Ok(candidates);
        }
    }
    Ok(
        crate::layout::panel::adaptive_positions(domain, 10, usize::MAX, false)?
            .unwrap_or_default(),
    )
}

fn enrich(
    domain: (f64, f64),
    sel: &ContinuousColorScale,
    values: &mut Vec<f64>,
    fractions: &mut Vec<f64>,
) -> Result<Vec<usize>> {
    if values.len() < 2
        || sel.get_tick_positions().is_some()
        || sel.get_tick_count().is_some()
        || matches!(
            sel.get_normalization(),
            Normalization::Binned { .. }
                | Normalization::Function(_)
                | Normalization::ControlPoints { .. }
        )
    {
        return Ok(Vec::new());
    }
    let anchors = values.clone();
    let candidates = automatic_candidates(domain, sel.get_normalization())?;
    for value in candidates {
        if !(domain.0 < value && value < domain.1) {
            continue;
        }
        let pos = fraction(domain, Some(sel), value)?;
        if !(0. < pos && pos < 1.) {
            continue;
        }
        let i = fractions.partition_point(|&f| f < pos);
        if fractions[i] - pos <= f64::EPSILON || pos - fractions[i - 1] <= f64::EPSILON {
            continue;
        }
        fractions.insert(i, pos);
        values.insert(i, value);
    }
    Ok(anchors
        .into_iter()
        .map(|v| values.partition_point(|&value| value < v))
        .collect())
}

pub(crate) fn domain_presentation_for_selection(
    domain: (f64, f64),
    center: Option<f64>,
    selection: Option<&ContinuousColorScale>,
    format: Option<(
        &NumericFormat,
        crate::numeric::source::NumericBinding<'_>,
        crate::formatting::NumericRangeOrigin,
    )>,
) -> Result<Arc<ContinuousTicks>> {
    let (mut values, mut fractions) = domain_tick_values_and_fractions(domain, center, selection)?;
    // A whole-set callback owns its exact membership and is never retried for layout.
    let mandatory = if let Some(sel) = selection.filter(|_| format.is_none()) {
        enrich(domain, sel, &mut values, &mut fractions)?
    } else {
        Vec::new()
    };
    let numeric = if format.is_none() {
        let members = crate::data::source::collect_source(
            values
                .iter()
                .map(|&v| Ok(crate::numeric::operand::Operand::number(v, false))),
        )?;
        let (labels, precision) =
            crate::numeric::profiles::format_automatic_operands(&members, false)?
                .ok_or_else(|| Error::Data("colorbar labels are indistinguishable".into()))?;
        crate::numeric::set::FormattedSet {
            members,
            labels,
            precision,
            ..Default::default()
        }
    } else {
        crate::numeric::set::guide_presentation_with_domain(
            &values,
            format.map(|(format, binding, origin)| {
                (
                    format,
                    binding,
                    origin,
                    crate::formatting::NumericRole::ContinuousColor,
                )
            }),
            Some(domain),
        )?
    };
    crate::data::source::source_arc(ContinuousTicks {
        numeric,
        fractions,
        mandatory,
    })
}

impl ContinuousTicks {
    pub(crate) fn selected(
        &self,
        extents: &[f64],
        length: f64,
        gap: f64,
        em: f64,
    ) -> Result<Vec<usize>> {
        if self.mandatory.is_empty() {
            return crate::data::source::collect_source((0..extents.len()).map(Ok));
        }
        // Within each compulsory interval, maximize readable labels. For
        // equally dense sets prefer zero and minimize the sum of squared
        // gaps, which minimizes spacing variance for a fixed span.
        let mut selected = Vec::new();
        let mut paths = vec![None; extents.len()];
        for anchors in self.mandatory.windows(2) {
            let (start, end) = (anchors[0], anchors[1]);
            paths[start] = Some((0usize, false, 0_f64, start));
            for b in start + 1..=end {
                let zero = self.numeric.members[b].binary64()? == 0.;
                for a in start..b {
                    let Some((count, has_zero, cost, _)) = paths[a] else {
                        continue;
                    };
                    let delta = self.fractions[b] - self.fractions[a];
                    let minimum = (extents[a] + extents[b] + gap).max(2.5 * em);
                    if delta * length < minimum && (a != start || b != end) {
                        continue;
                    }
                    let score = (count + 1, zero || has_zero);
                    let variance = delta.mul_add(delta, cost);
                    if paths[b].is_none_or(|(n, z, v, _)| {
                        score > (n, z) || (score == (n, z) && variance < v)
                    }) {
                        paths[b] = Some((score.0, score.1, variance, a));
                    }
                }
            }
            let offset = selected.len();
            let mut index = end;
            while index > start {
                index = paths[index].expect("mandatory endpoints always connect").3;
                selected.push(index);
            }
            selected[offset..].reverse();
        }
        selected.push(extents.len() - 1);
        Ok(selected)
    }
}
