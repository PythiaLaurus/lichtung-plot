//! Keep independent operands for inspection and rebinding. Only the working
//! columns used by the observation renderer share a contiguous row space.

use super::{AxisValues, PlotInput};
use crate::{
    data::{
        source::{collect_source, reserve_source},
        RawKey, RawKeyValues,
    },
    Error, NumericValues, Result,
};
use std::sync::Arc;

pub(crate) type PathSeries = (RawKey, AxisValues, AxisValues);

#[derive(Clone, Debug)]
pub(crate) enum PathLayout {
    Rows,
    Series(Arc<[PathSeries]>),
    Columns(super::paired::Pairing),
}

impl PlotInput {
    pub(crate) fn path_series(parts: impl Iterator<Item = PathSeries>) -> Result<Self> {
        let parts = collect_source(parts.map(Ok))?;
        if parts.is_empty() {
            return Err(Error::Data("line_path requires at least one series".into()));
        }
        let mut seen = std::collections::HashSet::new();
        seen.try_reserve(parts.len())
            .map_err(|e| Error::Data(format!("line_path series: {e}").into()))?;
        let mut keys = Vec::new();
        for (key, x, y) in &parts {
            if !seen.insert(key) {
                return Err(Error::Data(
                    format!("line_path duplicate series {key:?}").into(),
                ));
            }
            if x.len() != y.len() || x.is_empty() {
                return Err(Error::Data(format!("line_path series {key:?}: expected matching nonempty coordinates, got x length {} and y length {}", x.len(), y.len()).into()));
            }
            reserve_source(&mut keys, x.len())?;
            for _ in 0..x.len() {
                crate::operation::check()?;
                keys.push(key.clone());
            }
        }
        let x = join_coordinates(parts.iter().map(|(k, x, _)| (k, x)), "x")?;
        let y = join_coordinates(parts.iter().map(|(k, _, y)| (k, y)), "y")?;
        Ok(Self::LinePath {
            x,
            y,
            group: Some(RawKeyValues::new("series", keys)?.to_categories()?),
            layout: PathLayout::Series(Arc::from(parts)),
        })
    }
}

/// Numeric coordinates must agree up to affine changes of units. Exact
/// temporal inputs stay in their native representation across series.
pub(crate) fn join_coordinates<'a>(
    parts: impl Iterator<Item = (&'a RawKey, &'a AxisValues)> + Clone,
    role: &str,
) -> Result<AxisValues> {
    let (_, first) = parts.clone().next().expect("nonempty series");
    for (key, axis) in parts.clone() {
        if first.temporal_kind() != axis.temporal_kind()
            || matches!(axis, AxisValues::Category(_) | AxisValues::Keys(_))
        {
            return Err(Error::Data(
                format!("series {key:?}: incompatible {role} coordinate kind").into(),
            ));
        }
    }
    let name = first.name();
    Ok(match first {
        AxisValues::Numeric(_) => join_numeric(
            parts.map(|(key, v)| (key, v.get_numeric().expect("validated numeric series"))),
            role,
        )?
        .into(),
        AxisValues::Date(_) => crate::data::DateValues::nullable(
            name,
            parts.flat_map(|(_, x)| x.get_date().expect("validated dates").iter()),
        )?
        .into(),
        AxisValues::Instant(_) => crate::data::TimeValues::nullable(
            name,
            parts.flat_map(|(_, x)| {
                x.get_instant()
                    .expect("validated instants")
                    .iter()
                    .map(Option::<&crate::data::Timestamp>::cloned)
            }),
        )?
        .into(),
        AxisValues::Duration(d) => crate::data::DurationValues::nullable(
            name,
            d.unit(),
            parts.flat_map(|(_, x)| x.get_duration().expect("validated durations").iter()),
        )?
        .into(),
        _ => unreachable!("validated quantitative coordinate"),
    })
}

pub(super) fn join_numeric<'a>(
    parts: impl Iterator<Item = (&'a RawKey, &'a NumericValues)> + Clone,
    role: &str,
) -> Result<NumericValues> {
    let (_, target) = parts.clone().next().expect("nonempty series");
    let name = target.name();
    let mut values = Vec::new();
    for (key, n) in parts {
        let converted;
        let actual = match (target.get_unit(), n.get_unit()) {
            (None, None) => n,
            (Some(to), Some(from)) if to.same_representation(from) => n,
            (Some(to), Some(from)) if from.converter_to(to)?.is_affine() => {
                converted = n.converted(to.clone())?;
                &converted
            }
            _ => {
                let msg = format!("series {key:?}: {role} coordinates must agree on measured units and use affine conversions");
                return Err(Error::Data(msg.into()));
            }
        };
        reserve_source(&mut values, actual.len())?;
        for value in actual.iter() {
            crate::operation::check()?;
            values.push(value);
        }
    }
    let joined = NumericValues::nullable(name, values);
    match target.get_unit() {
        Some(unit) => joined.unit(unit.clone()),
        None => Ok(joined),
    }
}

/// The observation renderer addresses one contiguous row space. Resolve each
/// picked route against the original operands once, before collecting members.
#[derive(Debug)]
pub(crate) struct CoordinateSources {
    axes: Vec<(usize, [crate::data::DataDomainInfo; 2])>,
}

impl CoordinateSources {
    pub(crate) fn for_picking(
        context: &crate::spec::PlotMeasureContext<'_, '_>,
    ) -> Result<Option<Self>> {
        use crate::data::DataRole;
        let registered = context.registered;
        let chart = registered.source;
        if context.operation.pick_collector.is_none() || !chart.primary_present_spec() {
            return Ok(None);
        }
        let parts = match chart.input_ref() {
            PlotInput::LinePath {
                layout: PathLayout::Series(parts),
                ..
            } => Some(parts),
            PlotInput::LinePath {
                layout: PathLayout::Columns(_),
                ..
            } => None,
            _ => return Ok(None),
        };
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        let inputs = chart.primary_layer_data(&owner.declaration());
        let Some(parts) = parts else {
            return Self::rectangular(&inputs).map(Some);
        };
        let roles = |role| {
            inputs
                .iter()
                .filter(move |input| input.info().role() == Some(role))
        };
        let mut pairs = roles(DataRole::X).zip(roles(DataRole::Y));
        let mut offset = 0;
        let axes = collect_source(parts.iter().map(|(key, x, _)| {
            let (a, b) = pairs
                .next()
                .ok_or_else(|| Error::Render("missing path operands".into()))?;
            let domain = |v: &crate::data::DataValue| -> Result<crate::data::DataDomainInfo> {
                let info = v.info();
                let [d] = info.domains() else {
                    return Err(Error::Render("expected a single path domain".into()));
                };
                if info
                    .reference()
                    .group_key()
                    .and_then(crate::data::GroupKey::get_single)
                    != Some(key)
                    || d.shape() != [x.len()]
                {
                    return Err(Error::Render("inconsistent path key or length".into()));
                }
                Ok(d.clone())
            };
            let entry = (offset, [domain(a)?, domain(b)?]);
            offset += x.len();
            Ok(entry)
        }))?;
        Ok(Some(Self { axes }))
    }

    pub(crate) fn rectangular(inputs: &[crate::data::DataValue]) -> Result<Self> {
        use crate::data::DataRole;
        let axis = |role| {
            inputs
                .iter()
                .find(|v| v.info().role() == Some(role))
                .and_then(|v| v.info().domains().first())
                .cloned()
                .ok_or_else(|| Error::Render("missing coordinate domain".into()))
        };
        Ok(Self {
            axes: vec![(0, [axis(DataRole::X)?, axis(DataRole::Y)?])],
        })
    }

    pub(crate) fn members(&self, slots: &[usize]) -> Result<Option<crate::data::SourceMembers>> {
        let Some(&first) = slots.first() else {
            return Ok(None);
        };
        let index = self.axes.partition_point(|(offset, _)| *offset <= first) - 1;
        let (offset, [x, y]) = &self.axes[index];
        let range = *offset..*offset + x.shape()[0];
        if slots.iter().any(|i| !range.contains(i)) {
            return Err(Error::Render("segment crosses independent paths".into()));
        }
        crate::data::SourceMembers::from_domains(&[x, y], slots.iter().map(|i| i - offset))
            .map(Some)
    }
}
