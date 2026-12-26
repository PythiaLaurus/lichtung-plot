//! Compare original, paired scores across groups at a single physical position.
//! Facets are already selected by the layer mask. Hue does not subdivide the comparison.
use super::{axis, results::StatDomainInput, RankField as F, StatFieldInfo, StatResult};
use crate::{
    data::{
        source::{collect_source, push_source, sort_source_by, ObservationLocation},
        AxisValues, DataPayload, DataRole, DataValue, DataValueType as Type, IntegerValues, RawKey,
        RawKeyValues, SourceMembers,
    },
    elements::{AuthoredLayer, ElementRef},
    operation,
    units::Unit,
    CategoryValues, Error, NumericValues, Result,
};
use num_traits::ToPrimitive;
use std::{collections::HashMap, sync::Arc};

/// How equal scores share places in a ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RankTies {
    /// Share the first place in the tied run (1, 1, 3).
    #[default]
    Min,
    /// Give consecutive places to distinct scores (1, 1, 2).
    Dense,
    /// Share the arithmetic mean of occupied places (1.5, 1.5, 3).
    Average,
    /// Break ties by each group's first appearance in this panel.
    Ordinal,
}

impl RankTies {
    /// Canonical spelling of the tie rule.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Dense => "dense",
            Self::Average => "average",
            Self::Ordinal => "ordinal",
        }
    }
    /// Read a named tie rule.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Min, Self::Dense, Self::Average, Self::Ordinal]
            .into_iter()
            .find(|v| v.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RankSpec {
    pub(super) ties: RankTies,
    pub(super) descending: bool,
    pub(super) omit_null: bool,
}

struct Position {
    x: RawKey,
    records: Vec<Record>,
}

struct Record {
    slot: usize,
    group: usize,
    score: Option<f64>,
    // Twice the one-based rank. Zero denotes an explicitly unranked record.
    twice: usize,
}

impl RankSpec {
    pub(super) fn outputs(self, layer: Option<&AuthoredLayer>) -> Arc<[StatFieldInfo<()>]> {
        let group = layer
            .and_then(|l| l.group.as_ref())
            .cloned()
            .map(AxisValues::Category);
        let score = layer.and_then(|l| l.y.as_ref()?.as_numeric()?.get_unit());
        let kind = if self.ties == RankTies::Average {
            Type::Numeric
        } else {
            Type::Integer
        };
        let mut fields = vec![
            axis::declaration(F::X.into(), layer.and_then(|l| l.x.as_ref())),
            axis::declaration(F::Group.into(), group.as_ref()),
            StatFieldInfo::builtin(F::Score.into(), Type::Numeric, score),
            StatFieldInfo::builtin(
                F::Rank.into(),
                kind,
                Some(&Unit::parse("1").expect("dimensionless unit")),
            ),
        ];
        if let Some(hue) = layer.and_then(|l| l.hue.as_ref()) {
            fields.push(axis::declaration(
                DataRole::Hue.into(),
                Some(&AxisValues::Category(hue.clone())),
            ));
        }
        for f in &mut fields {
            f.rank_row(self.omit_null);
        }
        fields.into()
    }

    /// Keep original key order for ties, independent of row order at later X.
    fn assign(self, records: &mut [Record]) -> Result<()> {
        let mut order = collect_source(
            records
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.score.map(|score| Ok((i, score)))),
        )?;
        // Exactly equal scores, including signed zeros, form one run.
        let compare = |a: f64, b: f64| a.partial_cmp(&b).expect("finite scores");
        sort_source_by(&mut order, |&(i, a), &(j, b)| {
            let scores = compare(a, b);
            (if self.descending {
                scores.reverse()
            } else {
                scores
            })
            .then_with(|| records[i].group.cmp(&records[j].group))
        })?;
        let mut first = 0;
        let mut dense = 0;
        while first < order.len() {
            operation::check()?;
            let mut end = first + 1;
            while end < order.len() && compare(order[end].1, order[first].1).is_eq() {
                operation::check()?;
                end += 1;
            }
            dense += 1;
            for (offset, &(i, _)) in order[first..end].iter().enumerate() {
                operation::check()?;
                records[i].twice = match self.ties {
                    RankTies::Min => 2 * (first + 1),
                    RankTies::Dense => 2 * dense,
                    RankTies::Average => first + 1 + end,
                    RankTies::Ordinal => 2 * (first + 1 + offset),
                };
            }
            first = end;
        }
        Ok(())
    }

    fn rank_column(self, records: &[Record]) -> Result<DataPayload> {
        let ranks = records.iter().map(|r| (r.twice != 0).then_some(r.twice));
        if self.ties == RankTies::Average {
            let values = collect_source(ranks.map(|v| {
                v.map(|n| {
                    let as_float = n.to_f64().expect("usize within floating-point range");
                    if as_float.to_usize() != Some(n) {
                        return Err(Error::Data(
                            "rank: average position is not exactly representable".into(),
                        ));
                    }
                    Ok(as_float / 2.)
                })
                .transpose()
            }))?;
            Ok(DataPayload::Numeric(
                NumericValues::nullable("rank", values).unit("1")?,
            ))
        } else {
            Ok(DataPayload::Integer(IntegerValues::nullable(
                "rank",
                ranks.map(|v| v.map(|n| (n / 2).into())),
            )?))
        }
    }

    fn ordered_records(
        self,
        x: &AxisValues,
        y: &NumericValues,
        group: &CategoryValues,
        layer: &AuthoredLayer,
        mask: Option<&[bool]>,
    ) -> Result<Vec<Record>> {
        let mut positions: Vec<Position> = Vec::new();
        let mut index = HashMap::new();
        let mut groups = HashMap::new();
        let location = |slot| {
            ObservationLocation::new(
                y.row_slot(slot).unwrap_or(slot),
                layer.source_rows.as_ref().and_then(|v| v.get(slot)),
            )
        };
        for slot in 0..x.len() {
            operation::check()?;
            if mask.is_some_and(|m| !m[slot]) {
                continue;
            }
            let valid = |role: &str, key: Option<RawKey>| match key {
                None | Some(RawKey::Unavailable(_)) => Err(Error::Data(
                    format!("rank: missing or unavailable {role} at {}", location(slot)).into(),
                )),
                Some(value) => Ok(value),
            };
            let time = valid("x", x.position_key(slot))?;
            let key = valid("group", group.key_at(slot))?;
            if matches!(key, RawKey::Float(n) if !n.is_finite()) {
                return Err(Error::Data(
                    format!("rank: non-finite group key at {}", location(slot)).into(),
                ));
            }
            if let Some(hue) = &layer.hue {
                let hue_key = valid("hue", hue.key_at(slot))?;
                if matches!(hue_key, RawKey::Float(n) if !n.is_finite()) {
                    return Err(Error::Data(
                        format!("rank: non-finite hue key at {}", location(slot)).into(),
                    ));
                }
            }
            if matches!((x,&time),(AxisValues::Numeric(_),RawKey::Float(n)) if !n.is_finite()) {
                return Err(Error::Data(
                    format!("rank: non-finite x at {}", location(slot)).into(),
                ));
            }
            let score = y.get(slot).flatten();
            if score.map_or(!self.omit_null, |v| !v.is_finite()) {
                return Err(Error::Data(
                    format!("rank: expected a finite score at {}", location(slot)).into(),
                ));
            }
            let id = intern(&mut index, x.position_identity(&time)?)?;
            if id == positions.len() {
                push_source(
                    &mut positions,
                    Position {
                        x: time,
                        records: Vec::new(),
                    },
                )?;
            }
            push_source(
                &mut positions[id].records,
                Record {
                    slot,
                    group: intern(&mut groups, key)?,
                    score,
                    twice: 0,
                },
            )?;
        }
        axis::sort_positions(x, &mut positions, |p| &p.x)?;
        for p in &mut positions {
            operation::check()?;
            sort_source_by(&mut p.records, |a, b| {
                a.group.cmp(&b.group).then(a.slot.cmp(&b.slot))
            })?;
            for pair in p.records.windows(2) {
                operation::check()?;
                if pair[0].group == pair[1].group {
                    return Err(Error::Data(
                        format!(
                            "rank: duplicate (x, group) at {} and {}",
                            location(pair[0].slot),
                            location(pair[1].slot)
                        )
                        .into(),
                    ));
                }
            }
            self.assign(&mut p.records)?;
        }
        collect_source(positions.into_iter().flat_map(|p| p.records).map(Ok))
    }

    pub(super) fn compute(
        self,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: &[DataValue],
        mask: Option<&[bool]>,
    ) -> Result<StatResult> {
        let (Some(x), Some(y), Some(group)) = (
            &layer.x,
            layer.y.as_ref().and_then(AxisValues::as_numeric),
            &layer.group,
        ) else {
            return Err(Error::Data(
                "rank requires x, numeric y scores and an explicit group".into(),
            ));
        };
        if layer.weights.is_some() || layer.sampling_units.is_some() || layer.compare_key.is_some()
        {
            return Err(Error::Data(
                "rank does not accept weights, sampling_units or compare_key".into(),
            ));
        }
        let records = self.ordered_records(x, y, group, layer, mask)?;
        let slots = collect_source(records.iter().map(|r| Ok(r.slot)))?;
        let mut columns = vec![
            (F::X.into(), axis::select(x, &slots)?),
            (
                F::Group.into(),
                axis::select(&AxisValues::Category(group.clone()), &slots)?,
            ),
            (F::Score.into(), DataPayload::Numeric(y.select(&slots)?)),
            (F::Rank.into(), self.rank_column(&records)?),
        ];
        if let Some(hue) = &layer.hue {
            columns.push((
                DataRole::Hue.into(),
                axis::select(&AxisValues::Category(hue.clone()), &slots)?,
            ));
        }
        let sources = collect_source(
            inputs
                .iter()
                .filter(|v| {
                    matches!(
                        v.info().role(),
                        Some(DataRole::X | DataRole::Y | DataRole::Group | DataRole::Hue)
                    )
                })
                .map(Ok),
        )?;
        let members = collect_source(
            slots
                .iter()
                .map(|&i| SourceMembers::from_slots(&sources, [i]).map(Some)),
        )?;
        let keys = RawKeyValues::new(
            "x_group",
            slots.iter().map(|&i| {
                RawKey::from((
                    x.position_key(i).expect("rank x"),
                    group.key_at(i).expect("rank group"),
                ))
            }),
        )?;
        let rows = layer
            .source_rows
            .as_ref()
            .map(|ids| ids.select(&slots))
            .transpose()?;
        let result = StatResult::from_domains(
            owner,
            [StatDomainInput {
                columns,
                members,
                keys: Some(keys),
                group: None,
                rows,
            }],
        )?;
        Ok(result.with_rank_rows(slots, self.omit_null))
    }
}

fn intern(index: &mut HashMap<RawKey, usize>, key: RawKey) -> Result<usize> {
    if let Some(&id) = index.get(&key) {
        return Ok(id);
    }
    index
        .try_reserve(1)
        .map_err(|e| Error::Render(format!("rank keys: {e}").into()))?;
    let id = index.len();
    index.insert(key, id);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinal_uses_panel_key_order_for_equal_scores_across_a_gap() -> Result<()> {
        let mut rows = [
            Record {
                slot: 3,
                group: 2,
                score: Some(-0.),
                twice: 0,
            },
            Record {
                slot: 4,
                group: 1,
                score: None,
                twice: 0,
            },
            Record {
                slot: 5,
                group: 0,
                score: Some(0.),
                twice: 0,
            },
            Record {
                slot: 6,
                group: 3,
                score: Some(-1.),
                twice: 0,
            },
        ];
        RankSpec {
            ties: RankTies::Ordinal,
            descending: false,
            omit_null: true,
        }
        .assign(&mut rows)?;
        assert_eq!(rows.map(|r| r.twice), [6, 0, 4, 2]);
        Ok(())
    }
}
