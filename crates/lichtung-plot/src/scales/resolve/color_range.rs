//! Pool observations of explicitly linked color scales before merging guides.
//! Each mounted scale contributes at most once, even through overlapping groups.
use super::{check_units, translate_domain, DisjointSet, GlobalKey};
use crate::data::source::{reserve_source, sort_numeric_source};
use crate::scales::{ColorRange, ContinuousColorScale};
use crate::stats::distribution::sorted_quantile;
use crate::units::Unit;
use crate::{Error, NumericValues, Result};
use std::{collections::HashMap, sync::Arc};

type Inputs = HashMap<GlobalKey, (ContinuousColorScale, Arc<NumericValues>)>;
type Domain = Option<((f64, f64), bool)>;

#[derive(Default)]
struct Policy {
    probes: Option<(f64, f64)>,
    lower: Option<f64>,
    upper: Option<f64>,
    exact: bool,
}

fn merge<T: Copy + PartialEq>(target: &mut Option<T>, value: Option<T>, name: &str) -> Result<()> {
    if let Some(value) = value {
        if target.is_some_and(|old| old != value) {
            return Err(Error::Data(
                format!("conflicting color range {name}").into(),
            ));
        }
        *target = Some(value);
    }
    Ok(())
}

impl Policy {
    fn include(
        &mut self,
        scale: &ContinuousColorScale,
        from: Option<&Unit>,
        to: Option<&Unit>,
    ) -> Result<()> {
        let mut range = scale.get_color_range();
        if let (Some(a), Some(b)) = (from, to) {
            if !a.same_representation(b) {
                let mut converted = scale.clone();
                converted.convert_physical(a, b, None)?;
                range = converted.get_color_range();
            }
        }
        merge(&mut self.probes, range.quantile_probes(), "quantile rules")?;
        merge(&mut self.lower, range.get_lower(), "lower endpoints")?;
        merge(&mut self.upper, range.get_upper(), "upper endpoints")?;
        self.exact |= scale.get_domain().is_some();
        Ok(())
    }

    fn bounds(&self, mut values: Vec<f64>) -> Result<(f64, f64)> {
        if let (Some(lo), Some(hi)) = (self.lower, self.upper) {
            return Ok((lo, hi));
        }
        if values.is_empty() {
            return Err(Error::Data(
                "scale_group has no finite color observations; provide an exact domain".into(),
            ));
        }
        if let Some((lower, upper)) = self.probes {
            sort_numeric_source(&mut values)?;
            Ok((
                sorted_quantile(&values, lower),
                sorted_quantile(&values, upper),
            ))
        } else {
            crate::data::min_max(values, "scale_group")
        }
    }

    fn endpoints(&self) -> Result<ColorRange> {
        let mut range = ColorRange::auto();
        if let Some(lower) = self.lower {
            range = range.lower(lower)?;
        }
        if let Some(upper) = self.upper {
            range = range.upper(upper)?;
        }
        Ok(range)
    }
}

pub(super) fn train(
    dsu: &mut DisjointSet,
    keys: &[GlobalKey],
    units: &[Option<Unit>],
    domains: &mut [Domain],
    inputs: &Inputs,
) -> Result<()> {
    let mut groups = HashMap::<usize, Vec<usize>>::new();
    for (i, key) in keys.iter().enumerate() {
        if inputs.contains_key(key) {
            groups.entry(dsu.find(i)).or_default().push(i);
        }
    }
    for members in groups.values() {
        let selection = |i: usize| &inputs[&keys[i]].0;
        // Preserve ordinary envelope training and its existing diagnostics.
        let custom = members.iter().any(|&i| {
            selection(i).get_domain().is_none() && !selection(i).get_color_range().is_auto()
        });
        if !custom {
            continue;
        }
        let reference = members
            .iter()
            .filter_map(|&i| units[i].as_ref())
            .min_by_key(|u| u.expression());
        let mut policy = Policy::default();
        for &i in members {
            check_units(units[i].as_ref(), reference, false, "scale_group")?;
            policy
                .include(selection(i), units[i].as_ref(), reference)
                .map_err(|e| e.with_prefix(&format!("scale_group member {:?}", keys[i])))?;
        }
        let mut pooled = Vec::new();
        if policy.lower.is_none() || policy.upper.is_none() {
            for &i in members {
                let samples = &inputs[&keys[i]].1;
                reserve_source(&mut pooled, samples.len())?;
                let convert = match (units[i].as_ref(), reference) {
                    (Some(a), Some(b)) if !a.same_representation(b) => Some(a.converter_to(b)?),
                    _ => None,
                };
                for value in samples.iter().flatten() {
                    crate::operation::check()?;
                    if value.is_finite() {
                        selection(i).get_normalization().validate_input(value)?;
                        pooled.push(match &convert {
                            Some(c) => c.convert(value)?,
                            None => value,
                        });
                    }
                }
            }
        }
        if members.len() == 1 && pooled.is_empty() {
            // A guide contributor without observations has no envelope.
            continue;
        }
        let bounds = policy.bounds(pooled)?;
        let range = policy.endpoints()?;
        let mut envelope = (f64::INFINITY, f64::NEG_INFINITY);
        for &i in members {
            let mut scale = selection(i).clone();
            if let (Some(from), Some(to)) = (units[i].as_ref(), reference) {
                if !from.same_representation(to) {
                    scale.convert_physical(from, to, None)?;
                }
            }
            let scale = scale.color_range(range)?;
            let (lo, hi) = if let Some(exact) = scale.get_domain() {
                exact.as_pair()
            } else {
                scale.automatic_domain(bounds, "scale_group")?.as_pair()
            };
            envelope = (envelope.0.min(lo), envelope.1.max(hi));
        }
        for &i in members {
            domains[i] = Some((
                translate_domain(envelope, reference, units[i].as_ref())?,
                policy.exact,
            ));
        }
    }
    Ok(())
}
