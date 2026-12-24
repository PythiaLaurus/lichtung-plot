//! Construction is the only application-function boundary. All consumers retain
//! final coefficients, scientific membership, numeric text and complete mapping recipes.

use super::{
    collect_input, numeric_key, validated_alpha, AlphaDeclaration, AlphaMapping, AlphaMembers,
    AlphaValues,
};
use crate::data::source::{collect_source, copy_source_string, reserve_source, sort_source_by};
use crate::data::RawKey;
use crate::numeric::{mapping::normalized_fraction, set::guide_presentation};
use crate::{CategoryValues, Error, NumericValues, Result};

fn domain(domain: (f64, f64)) -> Result<(f64, f64)> {
    if !domain.0.is_finite() || !domain.1.is_finite() || domain.0 >= domain.1 {
        return Err(Error::Data(
            "alpha domain endpoints must be finite and strictly ascending".into(),
        ));
    }
    Ok((
        f64::from_bits(numeric_key(domain.0)),
        f64::from_bits(numeric_key(domain.1)),
    ))
}

fn numeric_members(source: &NumericValues, positive: bool) -> Result<Vec<u64>> {
    collect_source((0..source.len()).map(|index| {
        let value = source.get(index).flatten().ok_or_else(|| {
            Error::Data(
                format!(
                    "alpha source {:?} is missing at index {index}",
                    source.name()
                )
                .into(),
            )
        })?;
        if !value.is_finite() || (positive && value <= 0.0) {
            return Err(Error::Data(
                format!(
                    "alpha source {:?} at index {index} must be {}finite",
                    source.name(),
                    if positive {
                        "strictly positive and "
                    } else {
                        ""
                    },
                )
                .into(),
            ));
        }
        Ok(numeric_key(value))
    }))
}

fn representatives(domain: (f64, f64)) -> Result<Vec<f64>> {
    let midpoint = f64::midpoint(domain.0, domain.1);
    let mut values = collect_source(
        [
            domain.0,
            f64::midpoint(domain.0, midpoint),
            midpoint,
            f64::midpoint(midpoint, domain.1),
            domain.1,
        ]
        .into_iter()
        .map(|value| Ok(f64::from_bits(numeric_key(value)))),
    )?;
    values.dedup_by(|a, b| a.to_bits() == b.to_bits());
    Ok(values)
}

fn clamped_key(member: u64, domain: (f64, f64)) -> u64 {
    numeric_key(f64::from_bits(member).clamp(domain.0, domain.1))
}

fn evaluations(
    members: &[u64],
    representatives: &[f64],
    domain: (f64, f64),
    mut evaluate: impl FnMut(f64) -> Result<f64>,
) -> Result<Vec<(u64, f64)>> {
    let mut keys = collect_source(
        members
            .iter()
            .map(|&member| Ok(clamped_key(member, domain))),
    )?;
    reserve_source(&mut keys, representatives.len())?;
    keys.extend(representatives.iter().map(|&value| numeric_key(value)));
    sort_source_by(&mut keys, |a, b| {
        f64::from_bits(*a).total_cmp(&f64::from_bits(*b))
    })?;
    keys.dedup();
    collect_source(
        keys.iter()
            .map(|&key| Ok((key, evaluate(f64::from_bits(key))?))),
    )
}

fn evaluated(table: &[(u64, f64)], key: u64) -> f64 {
    let index = table
        .binary_search_by(|(value, _)| f64::from_bits(*value).total_cmp(&f64::from_bits(key)))
        .expect("validated materialized alpha coordinate");
    table[index].1
}

fn interpolate(fraction: f64, range: (f64, f64)) -> Result<f64> {
    let value = if fraction <= 0.0 || range.0.to_bits() == range.1.to_bits() {
        range.0
    } else if fraction >= 1.0 {
        range.1
    } else {
        (1.0 - fraction) * range.0 + fraction * range.1
    };
    validated_alpha(value)
}

fn continuous_coordinates(domain: (f64, f64), logarithmic: bool) -> Result<(f64, f64)> {
    Ok(if logarithmic {
        if domain.0 <= 0.0 {
            return Err(Error::Data(
                "log10 alpha domain must be strictly positive".into(),
            ));
        }
        let coordinates = (
            crate::numeric::log10(domain.0)?,
            crate::numeric::log10(domain.1)?,
        );
        if !coordinates.0.is_finite()
            || !coordinates.1.is_finite()
            || coordinates.0 >= coordinates.1
        {
            return Err(Error::Data(
                "log10 alpha domain coordinates must be finite and distinguishable".into(),
            ));
        }
        coordinates
    } else {
        domain
    })
}

fn evaluate_builtin_sample(
    domain: (f64, f64),
    coordinates: (f64, f64),
    range: (f64, f64),
    logarithmic: bool,
    value: f64,
) -> Result<f64> {
    let fraction = if value <= domain.0 {
        0.0
    } else if value >= domain.1 {
        1.0
    } else {
        let coordinate = if logarithmic {
            crate::numeric::log10(value)?
        } else {
            value
        };
        normalized_fraction(coordinates, coordinate)?
    };
    interpolate(fraction, range)
}

pub(super) fn builtin(
    source: &NumericValues,
    raw_domain: (f64, f64),
    range: (f64, f64),
    logarithmic: bool,
) -> Result<AlphaValues> {
    let domain = domain(raw_domain)?;
    let range = (validated_alpha(range.0)?, validated_alpha(range.1)?);
    let name = copy_source_string(source.raw_name())?;
    let coordinates = continuous_coordinates(domain, logarithmic)?;
    let members = numeric_members(source, logarithmic)?;
    let examples = guide_presentation(&representatives(domain)?, None)?;
    let example_values = collect_source(
        examples
            .members
            .iter()
            .map(crate::numeric::operand::Operand::binary64),
    )?;
    let table = evaluations(&members, &example_values, domain, |value| {
        evaluate_builtin_sample(domain, coordinates, range, logarithmic, value)
    })?;
    let rule = if logarithmic {
        AlphaMapping::Log10 {
            domain: [raw_domain.0, raw_domain.1],
            range: [range.0, range.1],
        }
    } else {
        AlphaMapping::Linear {
            domain: [raw_domain.0, raw_domain.1],
            range: [range.0, range.1],
        }
    };
    finish_continuous(
        source,
        name,
        &members,
        domain,
        |_| Ok(rule),
        examples,
        table,
    )
}

pub(super) fn continuous(
    source: &NumericValues,
    raw_domain: (f64, f64),
    mut f: impl FnMut(f64) -> f64,
) -> Result<AlphaValues> {
    let domain = domain(raw_domain)?;
    let name = copy_source_string(source.raw_name())?;
    let members = numeric_members(source, false)?;
    let representatives = representatives(domain)?;
    let examples = guide_presentation(&representatives, None)?;
    let table = evaluations(&members, &representatives, domain, |value| {
        validated_alpha(f(value))
    })?;
    finish_continuous(
        source,
        name,
        &members,
        domain,
        |table| {
            Ok(AlphaMapping::Continuous {
                domain: [raw_domain.0, raw_domain.1],
                evaluated: collect_source(
                    table
                        .into_iter()
                        .map(|(key, alpha)| Ok((f64::from_bits(key), alpha))),
                )?,
            })
        },
        examples,
        table,
    )
}

fn finish_continuous(
    source: &NumericValues,
    name: String,
    members: &[u64],
    domain: (f64, f64),
    rule: impl FnOnce(Vec<(u64, f64)>) -> Result<AlphaMapping>,
    examples: crate::numeric::set::FormattedSet,
    table: Vec<(u64, f64)>,
) -> Result<AlphaValues> {
    let values = collect_source(
        members
            .iter()
            .map(|&member| Ok(evaluated(&table, clamped_key(member, domain)))),
    )?;
    let samples = collect_source(examples.members.iter().map(|value| {
        let value = value.binary64()?;
        Ok((value, evaluated(&table, numeric_key(value))))
    }))?;
    AlphaValues::from_parts(
        name,
        values,
        AlphaMembers::Numeric(source.clone()),
        AlphaDeclaration {
            reference: None,
            mapping: rule(table)?,
            examples: samples,
            labels: examples.labels,
        },
    )
}

pub(super) fn categorical(
    source: &CategoryValues,
    mut f: impl FnMut(&str) -> f64,
) -> Result<AlphaValues> {
    let original = source.key_values();
    let values = original
        .get_strings()
        .ok_or_else(|| Error::Data("categorical alpha requires actual string categories".into()))?;
    // Check the complete actual source before invoking application code.
    for (index, value) in values.iter().enumerate() {
        crate::operation::check()?;
        if value.is_none() {
            return Err(Error::Data(
                format!(
                    "alpha source {:?} is missing at index {index}",
                    source.name()
                )
                .into(),
            ));
        }
    }
    let entries = collect_source(values.levels().iter().map(|category| {
        Ok((
            RawKey::String(copy_source_string(category)?),
            validated_alpha(f(category))?,
        ))
    }))?;
    AlphaValues::from_declared_categories(source, entries)
}

fn validate_continuous_entries(domain: (f64, f64), entries: &[(f64, f64)]) -> Result<()> {
    for &(coordinate, alpha) in entries {
        crate::operation::check()?;
        if !coordinate.is_finite() || coordinate < domain.0 || coordinate > domain.1 {
            return Err(Error::Data(
                "alpha evaluated coordinate lies outside its domain".into(),
            ));
        }
        validated_alpha(alpha)?;
    }
    if entries.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(Error::Data(
            "alpha evaluated coordinates must be unique and ascending".into(),
        ));
    }
    for coordinate in representatives(domain)? {
        if entries
            .binary_search_by(|(value, _)| {
                f64::from_bits(numeric_key(*value)).total_cmp(&coordinate)
            })
            .is_err()
        {
            return Err(Error::Data(
                format!("alpha mapping has no declared value for {coordinate}").into(),
            ));
        }
    }
    Ok(())
}

fn category_indices(entries: &[(RawKey, f64)]) -> Result<std::collections::HashMap<&str, usize>> {
    let mut indices = std::collections::HashMap::new();
    indices.try_reserve(entries.len()).map_err(|error| {
        Error::Render(format!("alpha category index reservation: {error}").into())
    })?;
    for (index, (key, alpha)) in entries.iter().enumerate() {
        let RawKey::String(key) = key else {
            return Err(Error::Data(
                "categorical alpha mapping requires string keys".into(),
            ));
        };
        validated_alpha(*alpha)?;
        if indices.insert(key.as_str(), index).is_some() {
            return Err(Error::Data("duplicate categorical alpha key".into()));
        }
    }

    Ok(indices)
}

impl AlphaValues {
    // An evaluated table is an actual finite mapping, never an interpolation
    // rule or a serialized application function. New coordinates must belong
    // to the retained declaration (after the original clamping rule).
    pub(crate) fn from_declared_continuous(
        source: &NumericValues,
        raw_domain: (f64, f64),
        entries: &[(f64, f64)],
    ) -> Result<Self> {
        let domain = domain(raw_domain)?;
        let members = numeric_members(source, false)?;
        let name = copy_source_string(source.raw_name())?;
        validate_continuous_entries(domain, entries)?;
        let table =
            collect_source(entries.iter().map(|&(coordinate, alpha)| {
                Ok((numeric_key(coordinate), validated_alpha(alpha)?))
            }))?;
        let representatives = representatives(domain)?;
        for &member in &members {
            crate::operation::check()?;
            let key = clamped_key(member, domain);
            if table
                .binary_search_by(|(value, _)| {
                    f64::from_bits(*value).total_cmp(&f64::from_bits(key))
                })
                .is_err()
            {
                return Err(Error::Data(
                    format!(
                        "alpha mapping has no declared value for {}",
                        f64::from_bits(key)
                    )
                    .into(),
                ));
            }
        }
        let examples = guide_presentation(&representatives, None)?;
        finish_continuous(
            source,
            name,
            &members,
            domain,
            |table| {
                Ok(AlphaMapping::Continuous {
                    domain: [raw_domain.0, raw_domain.1],
                    evaluated: table
                        .into_iter()
                        .map(|(key, alpha)| (f64::from_bits(key), alpha))
                        .collect(),
                })
            },
            examples,
            table,
        )
    }

    pub(crate) fn from_declared_categories(
        source: &CategoryValues,
        mut entries: Vec<(RawKey, f64)>,
    ) -> Result<Self> {
        let name = copy_source_string(source.name())?;
        let original = source.key_values();
        let values = original.get_strings().ok_or_else(|| {
            Error::Data("categorical alpha requires actual string categories".into())
        })?;
        let indices = category_indices(&entries)?;
        let members = collect_source(values.iter().enumerate().map(|(index, key)| {
            let key = key.ok_or_else(|| {
                Error::Data(format!("alpha source {name:?} is missing at index {index}").into())
            })?;
            indices.get(key).copied().ok_or_else(|| {
                Error::Data(format!("alpha mapping has no declared value for {key:?}").into())
            })
        }))?;
        drop(indices);
        for (_, alpha) in &mut entries {
            *alpha = validated_alpha(*alpha)?;
        }
        let values = collect_source(members.iter().map(|&index| Ok(entries[index].1)))?;
        Self::from_parts(
            name,
            values,
            AlphaMembers::Categorical(original, members),
            AlphaDeclaration {
                reference: None,
                mapping: AlphaMapping::Categorical(entries),
                examples: Vec::new(),
                labels: Vec::new(),
            },
        )
    }
}

fn validate_thresholds(boundaries: &[f64], alphas: &[f64]) -> Result<()> {
    for &value in boundaries {
        crate::operation::check()?;
        if !value.is_finite() {
            return Err(Error::Data(
                "alpha thresholds must be finite and strictly ascending".into(),
            ));
        }
    }
    if boundaries.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(Error::Data(
            "alpha thresholds must be finite and strictly ascending".into(),
        ));
    }
    if boundaries.len().checked_add(1) != Some(alphas.len()) {
        return Err(Error::Data(
            "alpha thresholds require one more coefficient than boundaries".into(),
        ));
    }
    for &alpha in alphas {
        crate::operation::check()?;
        validated_alpha(alpha)?;
    }
    Ok(())
}

pub(super) fn threshold(
    source: &NumericValues,
    boundaries: impl IntoIterator<Item = f64>,
    alphas: impl IntoIterator<Item = f64>,
) -> Result<AlphaValues> {
    let name = copy_source_string(source.raw_name())?;
    let boundaries = collect_input(boundaries)?;
    let alphas = collect_source(alphas.into_iter().map(validated_alpha))?;
    validate_thresholds(&boundaries, &alphas)?;
    let source_members = numeric_members(source, false)?;
    let members = collect_source(
        source_members
            .iter()
            .map(|&key| Ok(boundaries.partition_point(|&bound| f64::from_bits(key) >= bound))),
    )?;
    let values = collect_source(members.iter().map(|&index| Ok(alphas[index])))?;
    let display_boundaries = collect_source(
        boundaries
            .iter()
            .map(|&value| Ok(f64::from_bits(numeric_key(value)))),
    )?;
    let display_boundaries = guide_presentation(&display_boundaries, None)?;
    let labels = super::threshold_labels(&display_boundaries.labels)?;
    AlphaValues::from_parts(
        name,
        values,
        AlphaMembers::Threshold(source.clone(), members),
        AlphaDeclaration {
            reference: None,
            mapping: AlphaMapping::Threshold { boundaries, alphas },
            examples: Vec::new(),
            labels,
        },
    )
}
fn validate_category_key(key: &RawKey) -> Result<()> {
    crate::operation::check()?;
    match key {
        RawKey::Unavailable(value) => Err(Error::Data(
            format!(
                "categorical alpha mapping contains unavailable key: {}",
                value.reason()
            )
            .into(),
        )),
        RawKey::Float(value) if !value.is_finite() => Err(Error::Data(
            format!("categorical alpha mapping key must be finite; got {value}").into(),
        )),
        RawKey::Tuple(keys) => keys.iter().try_for_each(validate_category_key),
        RawKey::Interval(interval) => {
            validate_category_key(interval.left())?;
            validate_category_key(interval.right())
        }
        _ => Ok(()),
    }
}

fn validate_authored_categories(entries: &[(RawKey, f64)]) -> Result<()> {
    if entries.is_empty() {
        return Err(Error::Data(
            "categorical alpha mapping requires at least one entry".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    seen.try_reserve(entries.len()).map_err(|error| {
        Error::Render(format!("alpha category index reservation: {error}").into())
    })?;
    for (key, alpha) in entries {
        validate_category_key(key)?;
        validated_alpha(*alpha)?;
        if !seen.insert(key) {
            return Err(Error::Data("duplicate categorical alpha key".into()));
        }
    }
    Ok(())
}

fn lookup_evaluated(entries: &[(f64, f64)], value: f64) -> Option<f64> {
    let target = f64::from_bits(numeric_key(value));
    let index = entries
        .binary_search_by(|(coord, _)| f64::from_bits(numeric_key(*coord)).total_cmp(&target))
        .ok()?;
    Some(entries[index].1)
}

impl AlphaMapping {
    pub(crate) fn has_numeric_guide(&self) -> bool {
        match self {
            Self::Linear { .. } | Self::Log10 { .. } | Self::Continuous { .. } => true,
            Self::Threshold { boundaries, .. } => !boundaries.is_empty(),
            Self::Categorical(_) | Self::Undeclared => false,
        }
    }

    pub(crate) fn validate_declaration(&self) -> Result<()> {
        match self {
            Self::Undeclared => Ok(()),
            Self::Linear {
                domain: [a, b],
                range,
            }
            | Self::Log10 {
                domain: [a, b],
                range,
            } => {
                let domain = domain((*a, *b))?;
                continuous_coordinates(domain, matches!(self, Self::Log10 { .. }))?;
                validated_alpha(range[0])?;
                validated_alpha(range[1])?;
                Ok(())
            }
            Self::Continuous {
                domain: [a, b],
                evaluated,
            } => validate_continuous_entries(domain((*a, *b))?, evaluated),
            Self::Categorical(entries) => category_indices(entries).map(|_| ()),
            Self::Threshold { boundaries, alphas } => validate_thresholds(boundaries, alphas),
        }
    }

    /// Validate a complete authored alpha mapping without training values.
    ///
    /// Rejects `Undeclared`; validates domains, thresholds, category keys and
    /// coefficients anywhere in the complete declaration.
    pub fn validate_authored(&self) -> Result<()> {
        match self {
            Self::Undeclared => Err(Error::Data(
                "alpha legend group requires a declared alpha mapping".into(),
            )),
            Self::Categorical(entries) => validate_authored_categories(entries),
            Self::Linear { .. }
            | Self::Log10 { .. }
            | Self::Continuous { .. }
            | Self::Threshold { .. } => self.validate_declaration(),
        }
    }

    /// Materialize a continuous mapping from the domain representatives plus
    /// explicit in-domain samples.
    ///
    /// The callback runs once per distinct sorted coordinate in the union of
    /// the native representatives and `samples`; each returned coefficient is
    /// validated immediately and the first error stops evaluation. No callback
    /// is retained, and the mapping keeps its exact original domain and table.
    pub fn continuous(
        domain: (f64, f64),
        samples: impl IntoIterator<Item = f64>,
        mut f: impl FnMut(f64) -> f64,
    ) -> Result<Self> {
        let checked = self::domain(domain)?;
        let samples = collect_source(samples.into_iter().map(|value| {
            crate::operation::check()?;
            if !value.is_finite() || value < checked.0 || value > checked.1 {
                return Err(Error::Data(
                    format!(
                        "alpha sample {value} must be finite and within [{}, {}]",
                        checked.0, checked.1
                    )
                    .into(),
                ));
            }
            Ok(value)
        }))?;
        let mut coordinates = representatives(checked)?;
        reserve_source(&mut coordinates, samples.len())?;
        coordinates.extend(samples);
        let table = evaluations(&[], &coordinates, checked, |value| {
            validated_alpha(f(value))
        })?;
        let mapping = Self::Continuous {
            domain: [domain.0, domain.1],
            evaluated: collect_source(
                table
                    .into_iter()
                    .map(|(key, alpha)| Ok((f64::from_bits(key), alpha))),
            )?,
        };
        mapping.validate_authored()?;
        Ok(mapping)
    }

    pub(crate) fn continuous_domain(&self) -> Result<(f64, f64)> {
        match self {
            Self::Linear { domain: [a, b], .. }
            | Self::Log10 { domain: [a, b], .. }
            | Self::Continuous { domain: [a, b], .. } => domain((*a, *b)),
            Self::Categorical(_) | Self::Threshold { .. } | Self::Undeclared => Err(Error::Data(
                "continuous alpha domain requires a continuous alpha mapping".into(),
            )),
        }
    }

    pub(crate) fn default_continuous_examples(&self) -> Result<Vec<f64>> {
        representatives(self.continuous_domain()?)
    }

    pub(crate) fn validate_explicit_examples(
        &self,
        samples: impl IntoIterator<Item = f64>,
    ) -> Result<Vec<f64>> {
        let bounds = match self {
            Self::Linear { .. } | Self::Log10 { .. } | Self::Continuous { .. } => {
                self.continuous_domain()?
            }
            Self::Categorical(_) | Self::Threshold { .. } | Self::Undeclared => {
                return Err(Error::Data(
                    "examples require a continuous alpha mapping".into(),
                ));
            }
        };
        let samples = collect_source(samples.into_iter().map(Ok))?;
        if samples.is_empty() {
            return Err(Error::Data(
                "alpha legend examples require at least one sample".into(),
            ));
        }
        for &value in &samples {
            crate::operation::check()?;
            if !value.is_finite() || value < bounds.0 || value > bounds.1 {
                return Err(Error::Data(
                    format!(
                        "alpha legend example {value} must be finite and within [{}, {}]",
                        bounds.0, bounds.1
                    )
                    .into(),
                ));
            }
            if let Self::Continuous { evaluated, .. } = self {
                if lookup_evaluated(evaluated, value).is_none() {
                    return Err(Error::Data(
                        format!("alpha mapping has no declared value for {value}").into(),
                    ));
                }
            }
        }
        Ok(samples)
    }

    pub(crate) fn evaluate_continuous_samples(&self, samples: &[f64]) -> Result<Vec<f64>> {
        let bounds = match self {
            Self::Linear { .. } | Self::Log10 { .. } | Self::Continuous { .. } => {
                self.continuous_domain()?
            }
            Self::Categorical(_) | Self::Threshold { .. } | Self::Undeclared => {
                return Err(Error::Render(
                    "continuous alpha sample evaluation requires a continuous mapping".into(),
                ));
            }
        };
        let check_sample = |value: f64| -> Result<f64> {
            if !value.is_finite() || value < bounds.0 || value > bounds.1 {
                return Err(Error::Data(
                    "alpha legend sample lies outside its declared domain".into(),
                ));
            }
            Ok(value)
        };
        match self {
            Self::Linear { range, .. } | Self::Log10 { range, .. } => {
                let logarithmic = matches!(self, Self::Log10 { .. });
                let coordinates = continuous_coordinates(bounds, logarithmic)?;
                let range = (validated_alpha(range[0])?, validated_alpha(range[1])?);
                collect_source(samples.iter().map(|&value| {
                    evaluate_builtin_sample(
                        bounds,
                        coordinates,
                        range,
                        logarithmic,
                        check_sample(value)?,
                    )
                }))
            }
            Self::Continuous { evaluated, .. } => collect_source(samples.iter().map(|&value| {
                let value = check_sample(value)?;
                let alpha = lookup_evaluated(evaluated, value).ok_or_else(|| {
                    Error::Data(format!("alpha mapping has no declared value for {value}").into())
                })?;
                validated_alpha(alpha)
            })),
            Self::Categorical(_) | Self::Threshold { .. } | Self::Undeclared => unreachable!(),
        }
    }
}
