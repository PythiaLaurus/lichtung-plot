//! Typed scientific fields/categories, literal domains and supplemental layers.
//! Display aliases never participate in raw identity or domain coordination.

use std::sync::Arc;

use crate::data::category::{shared_text, RawCategory, RawField};
use crate::{stats::RegressionBand, Error, Result};

/// Identity is the source tree, independent of block appearance. Merge
/// separately checks the complete displayed request and mark key.
#[derive(Debug, Clone, Eq)]
pub(crate) struct RawLayerLabel(Arc<crate::Text>);

impl PartialEq for RawLayerLabel {
    fn eq(&self, other: &Self) -> bool {
        self.0.parts() == other.0.parts()
            && self.0.get_markup_source() == other.0.get_markup_source()
            && self.0.get_alt_text() == other.0.get_alt_text()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PrimaryTitleIdentity {
    Field(RawField),
    Pair { group: RawField, hue: RawField },
    Series,
    BarSign,
}

impl PrimaryTitleIdentity {
    pub(crate) fn resolved_text(&self, labels: &crate::formatting::Labels) -> Result<String> {
        match self {
            Self::Field(field) => labels.resolve(field.as_str()),
            Self::Pair { group, hue } => join(
                labels.resolve(group.as_str())?,
                " × ",
                &labels.resolve(hue.as_str())?,
            ),
            Self::Series => crate::data::source::copy_source_string("series"),
            Self::BarSign => crate::data::source::copy_source_string("Change"),
        }
    }
}

/// Original member identity is independent of its position in the declaration.
#[derive(Debug, Clone)]
pub(crate) struct AlphaGuideMember {
    pub(crate) key: crate::alpha::AlphaExampleKey,
    pub(crate) ordinal: u32,
}
impl PartialEq for AlphaGuideMember {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for AlphaGuideMember {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GuideEntryIdentity {
    Authored(u32),
    Category {
        field: RawField,
        value: RawCategory,
    },
    Pair {
        group_field: RawField,
        group_value: RawCategory,
        hue_field: RawField,
        hue_value: RawCategory,
    },
    BarSign {
        decreasing: bool,
    },
    Horizon {
        label: Arc<str>,
    },
    Dependence {
        label: Arc<str>,
        average: bool,
    },
    DumbbellEndpoint {
        label: Arc<str>,
    },
    RegressionObservation,
    RegressionFit {
        band: RegressionBand,
    },
    SupplementalLayer {
        label: RawLayerLabel,
    },
    AlphaMember(AlphaGuideMember),
}

impl GuideEntryIdentity {
    pub(crate) fn category(field: RawField, value: RawCategory) -> Self {
        Self::Category { field, value }
    }

    pub(crate) fn pair(
        group_field: RawField,
        group_value: RawCategory,
        hue_field: RawField,
        hue_value: RawCategory,
    ) -> Self {
        Self::Pair {
            group_field,
            group_value,
            hue_field,
            hue_value,
        }
    }

    pub(crate) const fn bar_sign(decreasing: bool) -> Self {
        Self::BarSign { decreasing }
    }

    pub(crate) fn horizon(label: &str) -> Result<Self> {
        Ok(Self::Horizon {
            label: shared_text(label)?,
        })
    }
    pub(crate) fn dependence(label: &str, average: bool) -> Result<Self> {
        Ok(Self::Dependence {
            label: shared_text(label)?,
            average,
        })
    }
    pub(crate) fn endpoint(label: &str) -> Result<Self> {
        Ok(Self::DumbbellEndpoint {
            label: shared_text(label)?,
        })
    }

    pub(crate) fn supplemental(label: &crate::Text) -> Result<Self> {
        Ok(Self::SupplementalLayer {
            label: RawLayerLabel(crate::data::source::source_arc(label.try_copy()?)?),
        })
    }

    pub(crate) fn primary_title(&self) -> Option<PrimaryTitleIdentity> {
        Some(match self {
            Self::Category { field, .. } => PrimaryTitleIdentity::Field(field.clone()),
            Self::Pair {
                group_field,
                hue_field,
                ..
            } => PrimaryTitleIdentity::Pair {
                group: group_field.clone(),
                hue: hue_field.clone(),
            },
            Self::BarSign { .. } => PrimaryTitleIdentity::BarSign,
            Self::Horizon { .. }
            | Self::Dependence { .. }
            | Self::DumbbellEndpoint { .. }
            | Self::RegressionObservation
            | Self::RegressionFit { .. } => PrimaryTitleIdentity::Series,
            Self::Authored(_) | Self::SupplementalLayer { .. } | Self::AlphaMember(_) => {
                return None
            }
        })
    }

    pub(crate) fn resolved_label(
        &self,
        labels: &crate::formatting::Labels,
        layer_context: Option<super::source::LayerLabelContext>,
    ) -> Result<crate::Text> {
        let literal = crate::data::source::copy_source_string;
        let resolve_value = |value: &RawCategory| -> Result<String> {
            if let Some(alias) = labels.alias_display(value.as_str()) {
                let display = crate::data::source::copy_source_string(alias)?;
                crate::text::validate_for(&display, "label")?;
                return Ok(display);
            }
            if !matches!(value.key(), crate::data::RawKey::String(_)) {
                let display = crate::labels::format_raw_key_display(value.key());
                if crate::formatting::Labels::is_internal_token(value.as_str())
                    || value.as_str() == display
                {
                    crate::text::validate_for(&display, "label")?;
                    return Ok(display);
                }
            }
            labels.resolve(value.as_str())
        };
        match self {
            Self::Category { value, .. } => resolve_value(value),
            Self::Pair {
                group_value,
                hue_value,
                ..
            } => join(
                resolve_value(group_value)?,
                ", ",
                &resolve_value(hue_value)?,
            ),
            Self::BarSign { decreasing } => literal(if *decreasing {
                "Decreasing"
            } else {
                "Nondecreasing"
            }),
            Self::Horizon { label }
            | Self::Dependence { label, .. }
            | Self::DumbbellEndpoint { label } => literal(label),
            Self::RegressionObservation => literal("Observations"),
            Self::RegressionFit { band } => literal(band.legend_label()),
            Self::SupplementalLayer { label } => {
                let text = &label.0;
                let context = layer_context.ok_or_else(|| {
                    Error::Render("supplemental guide requires its source label context".into())
                })?;
                // Only a literal label is a category name. Never humanize
                // formula bodies, markup or authored runs.
                if context == super::source::LayerLabelContext::Categorical && !text.needs_prose() {
                    return text.try_copy_with_source(labels.resolve(text.as_str())?);
                }
                return text.try_copy();
            }
            Self::Authored(_) => Err(Error::Render(
                "authored guide labels have no mapping".into(),
            )),
            Self::AlphaMember(_) => Err(Error::Render(
                "alpha labels belong to their declared section".into(),
            )),
        }
        .map(crate::Text::from)
    }
}

fn join(mut first: String, separator: &str, second: &str) -> Result<String> {
    let additional = separator
        .len()
        .checked_add(second.len())
        .ok_or_else(|| Error::Render("guide label length overflow".into()))?;
    crate::data::source::reserve_source_string(&mut first, additional)?;
    first.push_str(separator);
    first.push_str(second);
    Ok(first)
}

#[test]
fn categorical_guide_entries_preserve_original_fields_and_keys() {
    use super::discrete::{GuideSectionIdentity, PreparedGuide};
    use crate::data::{KeyValues, RawKey, RawKeyValues};
    use crate::Plot;
    let field = RawKey::Tuple(vec![RawKey::from("cohort"), RawKey::Integer(7.into())]);
    let first = RawKey::Integer(crate::data::ExactInteger::from(1_i64));
    let second = RawKey::from("1");
    let values = crate::CategoryValues::new("private_field", ["private_a", "private_b"])
        .unwrap()
        .with_field_key(field.clone(), "cohort")
        .with_key_values(KeyValues::Raw(
            RawKeyValues::new("cohort", [first.clone(), second.clone()]).unwrap(),
        ))
        .unwrap();
    let plot = Plot::scatter(
        crate::NumericValues::new("x", [1.0, 2.0]),
        crate::NumericValues::new("y", [3.0, 4.0]),
    )
    .hue(values)
    .labels(
        crate::formatting::Labels::raw()
            .alias("private_field", "cohort")
            .alias("private_a", "same")
            .alias("private_b", "same"),
    )
    .erase();
    let appearance = crate::Theme::publication().resolve().unwrap();
    let service = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&appearance, &service);
    let descriptor =
        PreparedGuide::prepare_for_test(&plot, &theme, crate::guides::LegendComposition::Combined)
            .unwrap()
            .unwrap();
    let section = &descriptor.sections[0];
    let GuideSectionIdentity::Combined(PrimaryTitleIdentity::Field(actual)) = &section.identity
    else {
        panic!("actual single categorical field");
    };
    assert_eq!(actual.key(), &field);
    let keys = section
        .entries()
        .iter()
        .map(|entry| {
            assert_eq!(entry.display_label.as_str(), "same");
            let GuideEntryIdentity::Category {
                field: actual,
                value,
            } = &entry.identity
            else {
                panic!("actual categorical entry");
            };
            assert_eq!(actual.key(), &field);
            value.key().clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(keys, [first, second]);
}
