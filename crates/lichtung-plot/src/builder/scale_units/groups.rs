//! Resolve connected Full groups before training any member. A member is
//! identified by the mounted occurrence, sparse layer slot and actual channel.
use super::{Channel, ColorChannel, PlotDescription, ScaleRef, Unit, UnitTarget};
use crate::scales::{resolve::DisjointSet, ScaleGroup, ScaleShare};
use crate::{Error, NumericValues, Result};
use std::collections::HashMap;

struct Member<'a> {
    plot: &'a PlotDescription,
    occurrence: usize,
    key: ScaleRef,
    values: &'a NumericValues,
}

impl Member<'_> {
    fn unit(&self) -> Option<&Unit> {
        self.plot.scale_column_unit(&self.key, self.values)
    }
}

#[derive(Default)]
pub(crate) struct ScalePlan<'a> {
    nodes: Vec<Member<'a>>,
    indices: HashMap<(usize, ScaleRef), usize>,
    edges: Vec<(usize, usize)>,
}

impl<'a> ScalePlan<'a> {
    pub(crate) fn plot(&mut self, occurrence: usize, plot: &'a PlotDescription) -> Result<()> {
        for group in plot.scale_groups_spec() {
            self.group(group, |key| Ok((occurrence, plot, key.clone())))?;
        }
        Ok(())
    }

    pub(crate) fn group(
        &mut self,
        group: &ScaleGroup,
        mut locate: impl FnMut(&ScaleRef) -> Result<(usize, &'a PlotDescription, ScaleRef)>,
    ) -> Result<()> {
        if group.share != ScaleShare::Full {
            return Ok(());
        }
        let mut first = Vec::new();
        for member in &group.members {
            crate::operation::check()?;
            let (occurrence, plot, key) = locate(member)?;
            let key = plot.normalize_color_scale_ref(&key);
            let color = key.channel() == Channel::PointColor && key.component_index().is_none();
            let components = if color {
                match plot.numeric_color(key.slot()) {
                    Some(ColorChannel::Components { scale, .. }) => Some(scale.arity()),
                    _ => None,
                }
            } else {
                None
            };
            for i in 0..components.unwrap_or(1) {
                let scalar = if components.is_some() {
                    key.clone().component(i)
                } else {
                    key.clone()
                };
                // Categorical and invalid members are diagnosed by the ordinary
                // scale resolver, including aliases, repeated members and arity.
                let Ok((_, values)) = plot.scale_input(&scalar) else {
                    continue;
                };
                if scalar.panel().steps().is_empty()
                    && plot.payload.scale_targets.iter().any(|(other, _)| {
                        !other.panel().steps().is_empty() && plot.shares_scale(other, &scalar)
                    })
                {
                    return Err(Error::Data(
                        format!("a facet-local target overlaps a full scale_group on {scalar:?}")
                            .into(),
                    ));
                }
                let idx = *self
                    .indices
                    .entry((occurrence, scalar.clone()))
                    .or_insert_with(|| {
                        self.nodes.push(Member {
                            plot,
                            occurrence,
                            key: scalar,
                            values,
                        });
                        self.nodes.len() - 1
                    });
                if let Some(&root) = first.get(i) {
                    self.edges.push((root, idx));
                } else {
                    first.push(idx);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn targets(self) -> Result<Vec<(usize, ScaleRef, Unit)>> {
        let mut components = DisjointSet::new(self.nodes.len());
        for (a, b) in self.edges {
            components.union(a, b);
        }
        let mut classes: HashMap<usize, Vec<Member<'a>>> = HashMap::new();
        for (i, node) in self.nodes.into_iter().enumerate() {
            classes.entry(components.find(i)).or_default().push(node);
        }
        let mut edits = Vec::new();
        for members in classes.values() {
            if let Some(unit) = target(members)? {
                for member in members {
                    edits.push((member.occurrence, member.key.clone(), unit.clone()));
                }
            }
        }
        Ok(edits)
    }
}

fn target(members: &[Member<'_>]) -> Result<Option<Unit>> {
    let Some(reference) = members
        .iter()
        .filter_map(Member::unit)
        .min_by_key(|u| u.expression())
    else {
        return Ok(None);
    };
    let mut policy: Option<&UnitTarget> = None;
    let mut mixed = false;
    for m in members {
        let source = m.unit().ok_or_else(|| {
            Error::Data(
                format!(
                    "full scale_group member {} {:?} has no source unit",
                    m.occurrence, m.key
                )
                .into(),
            )
        })?;
        mixed |= !source.same_representation(reference);
        if let Some(declared) = m.plot.inherited_scale_policy(&m.key) {
            if let Some(previous) = policy {
                if declared != previous
                    && !declared
                        .fixed_unit()
                        .zip(previous.fixed_unit())
                        .is_some_and(|(a, b)| a.same_representation(b))
                {
                    return Err(Error::Data(
                        format!(
                            "conflicting full scale_group unit targets at member {} {:?}",
                            m.occurrence, m.key
                        )
                        .into(),
                    ));
                }
            }
            policy = Some(declared);
        }
    }
    let Some(policy) = policy else {
        if mixed {
            return Err(Error::Data(
                "mixed units in full scale_group require a common unit target".into(),
            ));
        }
        return Ok(None);
    };
    if let Some(fixed) = policy.fixed_unit() {
        for m in members {
            m.unit()
                .expect("checked source")
                .converter_in(fixed, m.plot.inherited_relation(&m.key))
                .map_err(|e| {
                    e.with_prefix(&format!("scale_group member {} {:?}", m.occurrence, m.key))
                })?;
        }
        return Ok(Some(fixed.clone()));
    }
    let mut range: Option<(f64, f64)> = None;
    for m in members {
        if let Some(d) =
            m.plot
                .training_bounds(&m.key, m.values, policy, super::TrainingSlots::Resolve)?
        {
            let d = m
                .unit()
                .expect("checked source")
                .converter_to(reference)?
                .convert_interval(d)?;
            range = Some(range.map_or(d, |r| (r.0.min(d.0), r.1.max(d.1))));
        }
    }
    policy
        .resolve(reference, range.unwrap_or((0., 0.)))
        .map(Some)
}
