//! Exact coincidence cells and first-observation representatives.

use std::collections::HashMap;

use super::{
    results::StatDomainInput, stable_sum, CountPointsField as Field, StatField, StatResult,
};
use crate::{
    data::{
        source::{collect_source, reserve_source},
        AxisValues, DataPayload, DataRole, DataValue, IntegerValues, RawKey, SourceMembers,
    },
    elements::{AuthoredLayer, ElementRef},
    operation, Error, NumericValues, Result,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Reduction {
    Count { omit_null: bool },
    Unique,
}

// Each key position has a fixed column type. Dates, timestamps and durations
// stay on their native integer timelines, even far from the Unix epoch.
#[derive(Debug, Clone, Eq, PartialEq, Hash)]
enum Cell {
    Null,
    Number(u64),
    Key(RawKey),
    Time(i128),
    Paint([u8; 3], u64),
}

impl Cell {
    fn at(column: &AxisValues, slot: usize) -> Self {
        match column {
            AxisValues::Numeric(v) => v.get(slot).flatten().map(|n| {
                Self::Number(if n == 0. {
                    0
                } else if n.is_nan() {
                    f64::NAN.to_bits()
                } else {
                    n.to_bits()
                })
            }),
            AxisValues::Category(v) => v.key_at(slot).map(Self::Key),
            AxisValues::Keys(v) => v.get(slot).flatten().cloned().map(Self::Key),
            AxisValues::Date(v) => v
                .get(slot)
                .flatten()
                .map(|d| Self::Time(i128::from(d.days_since_epoch()))),
            AxisValues::Instant(v) => v.get(slot).flatten().map(|t| Self::Time(t.unix_ns())),
            AxisValues::Duration(v) => v.get(slot).flatten().map(|t| Self::Time(t.nanoseconds())),
        }
        .unwrap_or(Self::Null)
    }
}

fn push<T>(v: &mut Vec<T>, item: T) -> Result<()> {
    if v.len() == v.capacity() {
        reserve_source(v, v.len().max(1))?;
    }
    v.push(item);
    Ok(())
}

#[derive(Default)]
struct Partition {
    members: Vec<Vec<usize>>,
    representatives: Vec<usize>,
}

impl Reduction {
    pub(super) fn field(self, role: DataRole) -> Option<StatField> {
        match (self, role) {
            (Self::Unique, _) => Some(role.into()),
            (_, DataRole::X) => Some(Field::X.into()),
            (_, DataRole::Y) => Some(Field::Y.into()),
            (_, DataRole::Group) => Some(Field::Group.into()),
            (_, DataRole::Hue) => Some(Field::Hue.into()),
            (_, DataRole::Weights) => None,
            _ => Some(role.into()),
        }
    }

    pub(super) fn outputs(
        self,
        layer: Option<&AuthoredLayer>,
    ) -> std::sync::Arc<[super::StatFieldInfo<()>]> {
        use super::StatFieldInfo as Info;
        use crate::data::DataValueType as Type;
        let mut fields = Vec::new();
        let mut declare = |role, column: Option<&AxisValues>| {
            let Some(field) = self.field(role) else {
                return;
            };
            let kind = match column {
                None => Type::Axis,
                Some(AxisValues::Numeric(_)) => Type::Numeric,
                Some(AxisValues::Category(v)) => match v.key_values() {
                    crate::data::KeyValues::Strings(_) => Type::Category,
                    crate::data::KeyValues::Raw(_) => Type::RawKeys,
                },
                Some(AxisValues::Keys(_)) => Type::RawKeys,
                Some(AxisValues::Date(_)) => Type::Date,
                Some(AxisValues::Instant(_)) => Type::Instant,
                Some(AxisValues::Duration(_)) => Type::Duration,
            };
            fields.push(Info::builtin(
                field,
                kind,
                column
                    .and_then(AxisValues::as_numeric)
                    .and_then(NumericValues::get_unit),
            ));
        };
        declare(DataRole::X, layer.and_then(|l| l.x.as_ref()));
        declare(DataRole::Y, layer.and_then(|l| l.y.as_ref()));
        if let Some(layer) = layer {
            crate::builder::data_access::visit_auxiliary_columns(layer, |role, column| {
                declare(role, Some(&column));
            });
        } else {
            for role in [DataRole::Hue, DataRole::Group] {
                fields.push(Info::builtin(
                    self.field(role).expect("partition key"),
                    Type::Category,
                    None,
                ));
            }
        }
        if let Self::Count { .. } = self {
            fields.extend([
                Info::builtin(Field::Count.into(), Type::Integer, None),
                Info::builtin(
                    Field::WeightSum.into(),
                    Type::Numeric,
                    layer
                        .and_then(|l| l.weights.as_ref())
                        .and_then(NumericValues::get_unit),
                ),
                Info::builtin(Field::Prop.into(), Type::Numeric, None),
            ]);
        }
        fields.into()
    }

    fn partition(
        self,
        columns: &[(DataRole, AxisValues)],
        rows: usize,
        mask: Option<&[bool]>,
        paints: Option<&[crate::Color]>,
        ids: Option<&crate::data::SourceRows>,
    ) -> Result<Partition> {
        let mut indices = HashMap::<Vec<Cell>, usize>::new();
        let mut cells = Partition::default();
        let mut key = Vec::new();
        let key_len = columns.len() + usize::from(paints.is_some());
        reserve_source(&mut key, key_len)?;
        for slot in 0..rows {
            if slot.is_multiple_of(1024) {
                operation::checkpoint()?;
            }
            if mask.is_some_and(|m| m.get(slot) != Some(&true)) {
                continue;
            }
            let row = ids.and_then(|ids| ids.get(slot)).unwrap_or(slot);
            key.clear();
            let mut omit = false;
            for (role, column) in columns {
                let cell = Cell::at(column, slot);
                if matches!(role, DataRole::Hue | DataRole::Group) && cell == Cell::Null {
                    return Err(Error::Data(
                        format!("missing {} at source row {row}", role.as_str()).into(),
                    ));
                }
                if let Self::Count { omit_null } = self {
                    if cell == Cell::Null {
                        if !omit_null {
                            return Err(Error::Data(
                                format!("missing {} at source row {row}", role.as_str()).into(),
                            ));
                        }
                        omit = true;
                    }
                    if let AxisValues::Numeric(v) = column {
                        if let Some(n) = v.get(slot).flatten() {
                            if !n.is_finite() || (*role == DataRole::Weights && n < 0.) {
                                return Err(Error::Data(
                                    format!("invalid {} at source row {row}: {n}", role.as_str())
                                        .into(),
                                ));
                            }
                        }
                    }
                    if *role == DataRole::Weights {
                        continue;
                    }
                }
                key.push(cell);
            }
            if omit {
                continue;
            }
            if let Some(colors) = paints {
                let c = colors[slot];
                let alpha = c.get_alpha();
                key.push(Cell::Paint(
                    [c.red(), c.green(), c.blue()],
                    if alpha == 0. { 0 } else { alpha.to_bits() },
                ));
            }
            let index = if let Some(&index) = indices.get(&key) {
                index
            } else {
                indices
                    .try_reserve(1)
                    .map_err(|err| Error::Render(format!("point partition: {err}").into()))?;
                let index = cells.members.len();
                indices.insert(std::mem::take(&mut key), index);
                reserve_source(&mut key, key_len)?;
                push(&mut cells.representatives, slot)?;
                push(&mut cells.members, Vec::new())?;
                index
            };
            push(&mut cells.members[index], slot)?;
        }
        Ok(cells)
    }

    pub(super) fn compute(
        self,
        layer: &AuthoredLayer,
        owner: &ElementRef,
        inputs: &[DataValue],
        rows: usize,
        mask: Option<&[bool]>,
    ) -> Result<StatResult> {
        if layer.x.is_none() || layer.y.is_none() {
            return Err(Error::Data("point reductions require both x and y".into()));
        }
        if self != Self::Unique && layer.compare_key.is_some() {
            return Err(Error::Data("compare_key requires unique_rows".into()));
        }
        let mut columns = collect_source(inputs.iter().map(|v| {
            Ok((
                v.info()
                    .role()
                    .ok_or_else(|| Error::Data("unidentified statistical input".into()))?,
                v.axis()?,
            ))
        }))?;
        // Tuple colors and per-row paints also distinguish cells. Components
        // compare in source space, before the color scale combines them.
        let scalar_count = columns.len();
        let paints = match &layer.point_color {
            Some(crate::scales::ColorChannel::Literal(colors)) => Some(colors.as_slice()),
            Some(crate::scales::ColorChannel::Components { values, .. }) => {
                reserve_source(&mut columns, values.len())?;
                columns.extend(
                    values
                        .iter()
                        .map(|v| (DataRole::PointColor, AxisValues::Numeric(v.clone()))),
                );
                None
            }
            _ => None,
        };
        let cells = self.partition(&columns, rows, mask, paints, layer.source_rows.as_ref())?;
        columns.truncate(scalar_count);
        let slots = &cells.representatives;
        let mut output = Vec::new();
        for (role, column) in &columns {
            if let Some(field) = self.field(*role) {
                push(&mut output, (field, select(column, slots)?))?;
            }
        }
        let ids = if self == Self::Unique {
            layer
                .source_rows
                .as_ref()
                .map(|rows| rows.select(slots))
                .transpose()?
        } else {
            let (masses, shares) = cells.mass(layer)?;
            let counts = IntegerValues::new("count", cells.members.iter().map(|m| m.len().into()))?;
            output.extend([
                (Field::Count.into(), DataPayload::Integer(counts)),
                (Field::WeightSum.into(), DataPayload::Numeric(masses)),
                (Field::Prop.into(), DataPayload::Numeric(shares)),
            ]);
            None
        };
        let sources = collect_source(inputs.iter().map(Ok))?;
        let members = collect_source(
            cells
                .members
                .into_iter()
                .map(|slots| SourceMembers::from_slots(&sources, slots).map(Some)),
        )?;
        let value = StatResult::from_domains(
            owner,
            [StatDomainInput {
                columns: output,
                members,
                group: None,
                keys: None,
                rows: ids,
            }],
        )?;
        Ok(value.with_point_cells(cells.representatives, self == Self::Unique))
    }
}

fn select(column: &AxisValues, slots: &[usize]) -> Result<DataPayload> {
    Ok(match column {
        AxisValues::Numeric(v) => DataPayload::Numeric(v.select(slots)?),
        AxisValues::Category(v) => DataPayload::Category(v.select(slots)?),
        AxisValues::Keys(v) => DataPayload::RawKeys(v.select(slots)?),
        AxisValues::Date(v) => DataPayload::Date(v.select(slots)?),
        AxisValues::Instant(v) => DataPayload::Instant(v.select(slots)?),
        AxisValues::Duration(v) => DataPayload::Duration(v.select(slots)?),
    })
}

impl Partition {
    fn mass(&self, layer: &AuthoredLayer) -> Result<(NumericValues, NumericValues)> {
        let unit = layer.weights.as_ref().and_then(NumericValues::get_unit);
        if unit.is_some_and(|u| u.is_log_position() || u.may_be_temperature_point()) {
            return Err(Error::Data("weights must have additive units".into()));
        }
        let group = layer.group.as_ref().or(layer.hue.as_ref());
        let mut totals = HashMap::<Option<RawKey>, Vec<f64>>::new();
        let mut scratch = Vec::new();
        let masses = collect_source(self.members.iter().map(|members| {
            scratch.clear();
            reserve_source(&mut scratch, members.len())?;
            for &row in members {
                operation::check()?;
                scratch.push(
                    layer
                        .weights
                        .as_ref()
                        .map_or(1., |w| w.get(row).flatten().expect("validated weight")),
                );
            }
            let weight = stable_sum(&scratch)?;
            let key = group.and_then(|keys| keys.key_at(members[0]));
            totals
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("group totals: {e}").into()))?;
            push(totals.entry(key).or_default(), weight)?;
            Ok(weight)
        }))?;
        for weights in totals.values_mut() {
            let sum = stable_sum(weights)?;
            weights.clear();
            weights.push(sum);
        }
        let shares = collect_source(self.representatives.iter().zip(&masses).map(
            |(&slot, &mass)| {
                let key = group.and_then(|keys| keys.key_at(slot));
                let total = totals[&key][0];
                Ok((total > 0.).then(|| mass / total))
            },
        ))?;
        let mut weights = NumericValues::new("weight_sum", masses);
        if let Some(unit) = unit {
            weights = weights.unit(unit)?;
        }
        Ok((weights, NumericValues::nullable("prop", shares)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Date, LocalTimestamp, TimeValues, TimeZone, Timestamp};

    #[test]
    fn unique_rows_partition_null_nan_and_signed_zero_by_validity_and_value() -> Result<()> {
        let input = NumericValues::nullable(
            "qc",
            [
                None,
                Some(f64::NAN),
                None,
                Some(f64::from_bits(0x7ff8_0000_0000_0013)),
                Some(0.),
                Some(-0.),
            ],
        );
        let columns = [(DataRole::CompareKey, AxisValues::Numeric(input.clone()))];
        let cells = Reduction::Unique.partition(&columns, 6, None, None, None)?;
        assert_eq!(cells.members, [vec![0, 2], vec![1, 3], vec![4, 5]]);
        assert_eq!(cells.representatives, [0, 1, 4]);
        let reversed = input.select(&[5, 4, 3, 2, 1, 0])?;
        let cells = Reduction::Unique.partition(
            &[(DataRole::CompareKey, reversed.clone().into())],
            6,
            None,
            None,
            None,
        )?;
        let selected = reversed.select(&cells.representatives)?;
        assert!(selected.get(0).flatten().unwrap().is_sign_negative());
        assert!(selected.get(1).flatten().unwrap().is_nan());
        assert_eq!(selected.get(2), Some(None));
        Ok(())
    }

    #[test]
    fn coincident_instants_compare_exact_utc_nanoseconds() -> Result<()> {
        let day = Date::new(2024, 6, 1)?;
        let local = TimeZone::fixed_offset(8 * 3600)?
            .resolve_local(LocalTimestamp::new(day, 12, 0, 0, 0)?, None)?;
        let utc = TimeZone::utc().resolve_local(LocalTimestamp::new(day, 4, 0, 0, 0)?, None)?;
        let next = Timestamp::from_unix_ns(utc.unix_ns() + 1)?;
        let times = TimeValues::nullable("time", [Some(local), Some(utc), Some(next)])?;
        let cells = Reduction::Count { omit_null: false }.partition(
            &[(DataRole::X, AxisValues::Instant(times))],
            3,
            None,
            None,
            None,
        )?;
        assert_eq!(cells.members, [vec![0, 1], vec![2]]);
        Ok(())
    }

    #[test]
    fn explicit_groups_share_mass_across_hues_and_zero_total_has_no_share() -> Result<()> {
        let mut layer = AuthoredLayer::new(Vec::new());
        layer.weights = Some(NumericValues::new("mass", [1., 3., 2., 1., 0., 1.]).unit("g")?);
        layer.hue = Some(crate::CategoryValues::new(
            "method",
            ["red", "red", "blue", "red", "red", "red"],
        )?);
        layer.group = Some(crate::CategoryValues::new(
            "batch",
            ["A", "A", "A", "A", "B", "A"],
        )?);
        let columns = [
            (
                DataRole::X,
                NumericValues::new("x", [1., 1., 1., 1., 1., 1. + 2_f64.powi(-40)]).into(),
            ),
            (
                DataRole::Y,
                NumericValues::new("y", [5., 5., 5., 6., 5., 5.]).into(),
            ),
            (
                DataRole::Hue,
                AxisValues::Category(layer.hue.clone().unwrap()),
            ),
            (
                DataRole::Group,
                AxisValues::Category(layer.group.clone().unwrap()),
            ),
            (DataRole::Weights, layer.weights.clone().unwrap().into()),
        ];
        let cells =
            Reduction::Count { omit_null: false }.partition(&columns, 6, None, None, None)?;
        assert_eq!(cells.representatives, [0, 2, 3, 4, 5]);
        assert_eq!(cells.members[0], [0, 1]);
        let (masses, shares) = cells.mass(&layer)?;
        assert_eq!(
            masses.iter().flatten().collect::<Vec<_>>(),
            [4., 2., 1., 0., 1.]
        );
        assert_eq!(masses.get_unit().unwrap().expression(), "g");
        assert_eq!(
            shares.iter().collect::<Vec<_>>(),
            [Some(0.5), Some(0.25), Some(0.125), None, Some(0.125)]
        );
        layer.weights = None;
        assert_eq!(cells.mass(&layer)?.1.get(0), Some(Some(0.4)));
        Ok(())
    }

    #[test]
    fn omit_null_filters_selected_mass_but_rejects_negative_and_nonfinite_rows() -> Result<()> {
        let columns = [(
            DataRole::Weights,
            AxisValues::Numeric(NumericValues::nullable(
                "w",
                [None, Some(0.), Some(1.), Some(-1.), Some(f64::INFINITY)],
            )),
        )];
        let selected = [true, true, true, false, false];
        assert!(Reduction::Count { omit_null: false }
            .partition(&columns, 5, Some(&selected), None, None)
            .is_err());
        let op = Reduction::Count { omit_null: true };
        assert_eq!(
            op.partition(&columns, 5, Some(&selected), None, None)?
                .members,
            [vec![1, 2]]
        );
        let ids = crate::data::SourceRows::new([21, 22, 23, 987, 25])?;
        assert!(op
            .partition(&columns, 5, None, None, Some(&ids))
            .err()
            .unwrap()
            .to_string()
            .contains("source row 987"));
        assert!(op
            .partition(
                &columns,
                5,
                Some(&[false, false, false, false, true]),
                None,
                None
            )
            .is_err());
        Ok(())
    }
}
