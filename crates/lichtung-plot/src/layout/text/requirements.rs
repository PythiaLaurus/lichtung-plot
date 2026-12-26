//! Canonically ordered text and font-pair preparation requirements.

use std::borrow::Cow;

use super::inline::Prose;
use crate::builder::PlotDescription;
use crate::font::canonical::RequestedWeight;
use crate::font::canonical::{
    self, CensusSource, FontPairPreparationRequest, FontStack, PreparedFontEnvironment,
};
use crate::layout::kernel::ComponentAddress;
#[cfg(test)]
use crate::theme::TextTheme;
use crate::{plots::PlotKind, text::TextWeight, Color, Error};
use std::sync::Arc;

const SCALAR_MAP_WORDS: usize = 0x11_0000 / u64::BITS as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PreparedTextRole {
    Title,
    Subtitle,
    Caption,
    AxisTitle,
    TickLabel,
    SignificanceLabel,
    LegendTitle,
    LegendLabel,
    Header,
    Annotation,
    Body,
    PreferenceMetric,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedTextRequirement {
    pub(crate) component_address: ComponentAddress,
    pub(crate) text_role: PreparedTextRole,
    pub(crate) local_index: u32,
    pub(crate) source: String,
    pub(crate) prose: Option<Arc<Prose>>,
    label_record: Option<crate::elements::point_labels::LabelRecord>,
    pub(crate) generated_alphabet: Box<[char]>,
    pub(crate) stack: FontStack,
    pub(crate) weight: RequestedWeight,
    pub(crate) pair_ordinal: u32,
}

impl PreparedTextRequirement {
    pub(crate) fn annotate(&self, error: Error) -> Error {
        match self.label_record {
            Some(record) => record.annotate(error),
            None => error,
        }
    }

    /// Role-local `ch` metrics are known actual sources, prepared along with
    /// authored text before bounded layout starts.
    pub(crate) fn append_preference_metrics(
        requirements: &mut Vec<Self>,
        theme: &crate::text::TextRequestContext<'_, '_>,
        owner: &ComponentAddress,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<(), Error> {
        for (index, appearance) in [
            &theme.typography.root.title,
            &theme.typography.root.subtitle,
            &theme.typography.root.caption,
            &theme.typography.axes.tick_label,
            &theme.typography.guides.legend_title,
            &theme.typography.guides.legend_label,
            &theme.typography.composition.composition_header,
            &theme.typography.composition.text_panel_title,
            &theme.typography.composition.facet_header,
            &theme.typography.composition.body,
        ]
        .into_iter()
        .enumerate()
        {
            let mut used = false;
            for requirement in requirements.iter() {
                if requirement.weight == appearance.weight.into()
                    && requirement.stack.same(&appearance.stack)
                {
                    used = true;
                    break;
                }
            }
            if !used {
                continue;
            }
            let address = owner.child(
                crate::layout::AddressRole::PreferenceMetric,
                u32::try_from(index).map_err(|_| {
                    Error::Render("preference metric census address overflowed".into())
                })?,
            )?;
            Self::push_into(
                requirements,
                address,
                PreparedTextRole::PreferenceMetric,
                0,
                "0",
                &[],
                appearance,
                Some(stage),
            )
            .map_err(|error| Error::from(error).with_prefix("preference metric census"))?;
        }
        Ok(())
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "admission receives the complete borrowed text identity"
    )]
    pub(crate) fn push_into<'a, 'b>(
        requirements: &mut Vec<Self>,
        address: ComponentAddress,
        role: PreparedTextRole,
        local_index: u32,
        source: impl Into<CensusSource<'a>>,
        generated_alphabet: &[char],
        appearance: impl Into<crate::text::TextAppearance<'b>>,
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<(), PreparedTextCensusError> {
        let appearance = appearance.into();
        if appearance.hidden() {
            return Ok(());
        }
        #[cfg(not(test))]
        if prepared_stage.is_none() {
            return Err(PreparedTextCensusError::MissingPreparedStage);
        }
        reserve_census_vec(
            requirements,
            1,
            "prepared text requirements",
            prepared_stage.as_deref_mut(),
        )?;
        requirements.push(Self::new_with_stage(
            address,
            role,
            local_index,
            source,
            generated_alphabet,
            (&appearance.theme.stack, appearance.theme.weight.into()),
            prepared_stage,
        )?);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn new<'a>(
        component_address: ComponentAddress,
        text_role: PreparedTextRole,
        local_index: u32,
        source: impl Into<CensusSource<'a>>,
        generated_alphabet: &[char],
        appearance: &TextTheme,
    ) -> Result<Self, PreparedTextCensusError> {
        Self::new_with_stage(
            component_address,
            text_role,
            local_index,
            source,
            generated_alphabet,
            (&appearance.stack, appearance.weight.into()),
            None,
        )
    }

    fn new_with_stage<'a>(
        component_address: ComponentAddress,
        text_role: PreparedTextRole,
        local_index: u32,
        source: impl Into<CensusSource<'a>>,
        generated_alphabet: &[char],
        (stack_source, weight): (&FontStack, RequestedWeight),
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<Self, PreparedTextCensusError> {
        if generated_alphabet.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(PreparedTextCensusError::GeneratedAlphabetOrder);
        }
        let source = source.into();

        let (source, formatted) = match source {
            CensusSource::Text(source) => (source, false),
            CensusSource::Formatted(arguments) => (
                Cow::Owned(canonical::format_census_source(
                    arguments,
                    prepared_stage.as_deref_mut(),
                )?),
                true,
            ),
        };
        crate::text::validate(&source).map_err(|error| {
            canonical::FontError::UnsupportedControl {
                scalar: error.scalar,
            }
        })?;
        let retained_source = match source {
            Cow::Borrowed(source) => {
                let mut retained = String::new();
                reserve_census_string(
                    &mut retained,
                    source.len(),
                    "prepared text source",
                    prepared_stage.as_deref_mut(),
                )?;
                retained.push_str(source);
                retained
            }
            Cow::Owned(mut source) => {
                // Semantic display producers already own this string; transfer it,
                // rather than allocating a second census copy.
                if let Some(stage) = prepared_stage.as_deref_mut().filter(|_| !formatted) {
                    stage
                        .reserve_prepared_string(&mut source, 0, "prepared semantic text source")
                        .map_err(PreparedTextCensusError::Native)?;
                }
                source
            }
        };
        let mut retained_alphabet = Vec::new();
        reserve_census_vec(
            &mut retained_alphabet,
            generated_alphabet.len(),
            "prepared generated alphabet",
            prepared_stage.as_deref_mut(),
        )?;
        let stack = stack_source.copy_with_stage(prepared_stage)?;
        retained_alphabet.extend_from_slice(generated_alphabet);
        Ok(Self {
            component_address,
            text_role,
            local_index,
            source: retained_source,
            generated_alphabet: retained_alphabet.into_boxed_slice(),
            stack,
            weight,
            prose: None,
            label_record: None,
            pair_ordinal: u32::MAX,
        })
    }

    fn scalar_occurrence_count(&self) -> Result<u64, PreparedTextCensusError> {
        self.source
            .chars()
            .count()
            .checked_add(usize::from(self.source.contains('\u{00AD}')))
            .and_then(|count| count.checked_add(self.generated_alphabet.len()))
            .and_then(|count| u64::try_from(count).ok())
            .ok_or(PreparedTextCensusError::Arithmetic(
                "prepared text scalar occurrences",
            ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedFontPairRequirement {
    pub(crate) pair_ordinal: u32,
    pub(crate) stack: FontStack,
    pub(crate) weight: RequestedWeight,
    pub(crate) required_scalars: Vec<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PreparedTextCensusCounts {
    pub(crate) requirements: u128,
    pub(crate) pairs: u128,
    pub(crate) structural_addresses: u128,
    pub(crate) scalar_occurrences: u128,
    pub(crate) unique_pair_scalars: u128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedTextCensus {
    pub(crate) requirements: Vec<PreparedTextRequirement>,
    pub(crate) pairs: Vec<PreparedFontPairRequirement>,
    pub(crate) counts: PreparedTextCensusCounts,
}

impl PreparedTextCensus {
    pub(crate) fn structural_address_count(
        requirements: &[PreparedTextRequirement],
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<u128, PreparedTextCensusError> {
        // Literal columns share an address, but each authored row can own
        // many spans. Count the unsorted topology without a prefix scan per span.
        let groups = || requirements.chunk_by(|a, b| a.component_address == b.component_address);
        let mut addresses = Vec::new();
        reserve_census_vec(
            &mut addresses,
            groups().count(),
            "prepared text addresses",
            Some(stage),
        )?;
        addresses.extend(groups().map(|group| &group[0].component_address));
        crate::data::source::sort_source_by(&mut addresses, Ord::cmp)
            .map_err(PreparedTextCensusError::Native)?;
        addresses.dedup();
        Ok(addresses.len() as u128)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the census reserves all pair shells before assigning canonical first-use ordinals"
    )]
    pub(crate) fn materialize(
        mut requirements: Vec<PreparedTextRequirement>,
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
        scalar_presence: Option<&mut [u64]>,
    ) -> Result<Self, PreparedTextCensusError> {
        #[cfg(not(test))]
        if prepared_stage.is_none() {
            return Err(PreparedTextCensusError::MissingPreparedStage);
        }

        requirements.sort_unstable_by(|left, right| {
            left.component_address
                .canonical_text_cmp(&right.component_address)
                .then_with(|| left.text_role.cmp(&right.text_role))
                .then_with(|| left.local_index.cmp(&right.local_index))
        });
        if requirements.windows(2).any(|pair| {
            pair[0].component_address == pair[1].component_address
                && pair[0].text_role == pair[1].text_role
                && pair[0].local_index == pair[1].local_index
        }) {
            return Err(PreparedTextCensusError::DuplicateIdentity);
        }
        let mut pair_count = 0;
        for index in 0..requirements.len() {
            if pair_first_use(&requirements, index) {
                pair_count += 1;
            }
        }
        let mut first_use_indices = Vec::new();
        reserve_census_vec(
            &mut first_use_indices,
            pair_count,
            "prepared font pair first uses",
            prepared_stage.as_deref_mut(),
        )?;
        for index in 0..requirements.len() {
            if pair_first_use(&requirements, index) {
                first_use_indices.push(index);
            }
        }
        let mut retained_stacks = Vec::new();
        reserve_census_vec(
            &mut retained_stacks,
            pair_count,
            "prepared font pair retained stacks",
            prepared_stage.as_deref_mut(),
        )?;
        for index in &first_use_indices {
            retained_stacks.push(retain_family_stack(
                &requirements[*index].stack,
                prepared_stage.as_deref_mut(),
            )?);
        }
        let mut pairs: Vec<PreparedFontPairRequirement> = Vec::new();
        reserve_census_vec(
            &mut pairs,
            pair_count,
            "prepared font pairs",
            prepared_stage.as_deref_mut(),
        )?;
        for (pair_index, (&requirement_index, stack)) in
            first_use_indices.iter().zip(retained_stacks).enumerate()
        {
            let requirement = &requirements[requirement_index];
            pairs.push(PreparedFontPairRequirement {
                pair_ordinal: u32::try_from(pair_index)
                    .map_err(|_| PreparedTextCensusError::Arithmetic("font pair ordinal"))?,
                stack,
                weight: requirement.weight,
                required_scalars: Vec::new(),
            });
        }
        for requirement_index in 0..requirements.len() {
            let mut pair_index = None;
            for (ordinal, index) in first_use_indices.iter().enumerate() {
                if requirements[*index].weight == requirements[requirement_index].weight
                    && requirements[*index]
                        .stack
                        .same(&requirements[requirement_index].stack)
                {
                    pair_index = Some(ordinal);
                    break;
                }
            }
            let pair_index = pair_index.ok_or(PreparedTextCensusError::MissingPair)?;
            requirements[requirement_index].pair_ordinal = u32::try_from(pair_index)
                .map_err(|_| PreparedTextCensusError::Arithmetic("font pair ordinal"))?;
        }
        let unique_pair_scalars = if let Some(presence) = scalar_presence {
            reserve_required_scalar_capacities(&requirements, &mut pairs, presence, prepared_stage)?
        } else {
            0
        };

        if pairs.len() != pair_count {
            return Err(PreparedTextCensusError::Arithmetic(
                "prepared font pair count/materialization mismatch",
            ));
        }
        // Materialization has already sorted by canonical component address.
        let structural_addresses = requirements
            .chunk_by(|a, b| a.component_address == b.component_address)
            .count() as u128;
        let scalar_occurrences = requirements.iter().try_fold(0_u128, |total, requirement| {
            total
                .checked_add(u128::from(requirement.scalar_occurrence_count()?))
                .ok_or(PreparedTextCensusError::Arithmetic(
                    "prepared text scalar occurrences",
                ))
        })?;

        Ok(Self {
            counts: PreparedTextCensusCounts {
                requirements: requirements.len() as u128,
                pairs: pairs.len() as u128,
                structural_addresses,
                scalar_occurrences,
                unique_pair_scalars,
            },
            requirements,
            pairs,
        })
    }

    pub(crate) fn pair_ordinal(
        &self,
        stack: &FontStack,
        weight: TextWeight,
    ) -> Result<u32, PreparedTextCensusError> {
        for pair in &self.pairs {
            if pair.weight == weight.into() && pair.stack.same(stack) {
                return Ok(pair.pair_ordinal);
            }
        }
        Err(PreparedTextCensusError::MissingPair)
    }

    pub(crate) fn prepare_system_fonts(
        &mut self,
        mut presence: Vec<u64>,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<PreparedFontEnvironment, PreparedTextCensusError> {
        self.materialize_required_scalars(&mut presence, Some(prepared_stage))?;
        let environment =
            PreparedFontEnvironment::discover_for_operation(presence, prepared_stage)?;
        self.prepare_pairs_in(&environment, Some(prepared_stage))?;
        Ok(environment)
    }

    fn scalar_occurrence_count(&self) -> Result<u64, PreparedTextCensusError> {
        u64::try_from(self.counts.scalar_occurrences)
            .map_err(|_| PreparedTextCensusError::Arithmetic("prepared text scalar occurrences"))
    }

    fn materialize_required_scalars(
        &mut self,
        presence: &mut [u64],
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<(), PreparedTextCensusError> {
        if presence.len() != SCALAR_MAP_WORDS {
            return Err(PreparedTextCensusError::Arithmetic(
                "Unicode scalar presence map",
            ));
        }
        let mut capacities = Vec::new();
        reserve_census_vec(
            &mut capacities,
            self.pairs.len(),
            "required pair scalar capacities",
            prepared_stage.as_deref_mut(),
        )?;
        let mut unique_pair_scalars = 0_u128;
        for pair in &self.pairs {
            presence.fill(0);
            let mut unique_count = 0_usize;
            visit_pair_scalars(&self.requirements, pair.pair_ordinal, |scalar| {
                let value = scalar as usize;
                let word = &mut presence[value / u64::BITS as usize];
                let bit = 1_u64 << (value % u64::BITS as usize);
                if *word & bit == 0 {
                    *word |= bit;
                    unique_count =
                        unique_count
                            .checked_add(1)
                            .ok_or(PreparedTextCensusError::Arithmetic(
                                "prepared text unique scalars",
                            ))?;
                }
                Ok(())
            })?;
            unique_pair_scalars = unique_pair_scalars
                .checked_add(unique_count as u128)
                .ok_or(PreparedTextCensusError::Arithmetic(
                    "prepared text unique scalars",
                ))?;
            capacities.push(unique_count);
        }
        if capacities.len() != self.pairs.len() {
            return Err(PreparedTextCensusError::Arithmetic(
                "required pair scalar capacity count/materialization mismatch",
            ));
        }
        for (pair, unique_count) in self.pairs.iter_mut().zip(&capacities) {
            if pair.required_scalars.capacity() - pair.required_scalars.len() >= *unique_count {
                continue;
            }
            if let Some(stage) = prepared_stage.as_deref_mut() {
                stage
                    .reserve_prepared(
                        &mut pair.required_scalars,
                        *unique_count,
                        "required pair scalars",
                    )
                    .map_err(PreparedTextCensusError::Native)?;
            } else {
                crate::operation::check().map_err(PreparedTextCensusError::Native)?;
                pair.required_scalars
                    .try_reserve_exact(*unique_count)
                    .map_err(|_| PreparedTextCensusError::Allocation("required pair scalars"))?;
            }
        }
        for (pair, unique_count) in self.pairs.iter_mut().zip(capacities) {
            presence.fill(0);
            visit_pair_scalars(&self.requirements, pair.pair_ordinal, |scalar| {
                let value = scalar as usize;
                let word = &mut presence[value / u64::BITS as usize];
                let bit = 1_u64 << (value % u64::BITS as usize);
                if *word & bit == 0 {
                    *word |= bit;
                    pair.required_scalars.push(scalar);
                }
                Ok(())
            })?;
            if pair.required_scalars.len() != unique_count {
                return Err(PreparedTextCensusError::Arithmetic(
                    "prepared scalar count/materialization mismatch",
                ));
            }
        }
        self.counts.unique_pair_scalars = unique_pair_scalars;
        Ok(())
    }

    fn prepare_fonts_in(
        &mut self,
        environment: &PreparedFontEnvironment,
        presence: &mut [u64],
    ) -> Result<(), PreparedTextCensusError> {
        self.materialize_required_scalars(presence, None)?;
        self.prepare_pairs_in(environment, None)
    }

    // Pair preparation aggregates scalars across all owners. Attribute
    // missing resources only to the first requirement that actually used it.
    fn pair_error(&self, error: canonical::FontError) -> PreparedTextCensusError {
        use canonical::FontError;
        let mut cause = &error;
        while let FontError::Admission { source, .. } = cause {
            cause = source;
        }
        let first = self.requirements.iter().find(|r| match cause {
            FontError::MissingFamily { pair_ordinal } => *pair_ordinal == r.pair_ordinal,
            FontError::MissingGlyph {
                pair_ordinal,
                scalar,
            } if *pair_ordinal == r.pair_ordinal => char::from_u32(*scalar).is_some_and(|c| {
                r.source.contains(c)
                    || r.generated_alphabet.contains(&c)
                    || (c == '-' && r.source.contains('\u{00ad}'))
            }),
            _ => false,
        });
        if let Some(record) = first.and_then(|r| r.label_record) {
            return PreparedTextCensusError::Native(record.annotate(error.into()));
        }
        error.into()
    }

    fn prepare_pairs_in(
        &self,
        environment: &PreparedFontEnvironment,
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<(), PreparedTextCensusError> {
        environment
            .prepare_pairs(
                self.pairs.iter().map(|pair| {
                    FontPairPreparationRequest::new(
                        pair.pair_ordinal,
                        &pair.stack,
                        pair.weight,
                        &pair.required_scalars,
                    )
                }),
                prepared_stage.as_deref_mut(),
            )
            .map_err(|error| self.pair_error(error))?;
        for requirement in &self.requirements {
            environment
                .admit_text(
                    &requirement.stack,
                    requirement.weight,
                    &requirement.source,
                    prepared_stage.as_deref_mut(),
                )
                .map_err(|error| match requirement.label_record {
                    Some(record) => PreparedTextCensusError::Native(record.annotate(error.into())),
                    None => error.into(),
                })?;
        }
        Ok(())
    }
}

fn pair_first_use(requirements: &[PreparedTextRequirement], index: usize) -> bool {
    let requirement = &requirements[index];
    for earlier in &requirements[..index] {
        if earlier.weight == requirement.weight && earlier.stack.same(&requirement.stack) {
            return false;
        }
    }
    true
}

fn reserve_census_vec<T>(
    values: &mut Vec<T>,
    additional: usize,
    payload: &'static str,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), PreparedTextCensusError> {
    if let Some(stage) = prepared_stage {
        stage
            .reserve_prepared(values, additional, payload)
            .map_err(PreparedTextCensusError::Native)
    } else {
        crate::operation::check().map_err(PreparedTextCensusError::Native)?;
        values
            .try_reserve_exact(additional)
            .map_err(|_| PreparedTextCensusError::Allocation(payload))
    }
}

fn reserve_census_string(
    value: &mut String,
    additional: usize,
    payload: &'static str,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), PreparedTextCensusError> {
    if let Some(stage) = prepared_stage {
        stage
            .reserve_prepared_string(value, additional, payload)
            .map_err(PreparedTextCensusError::Native)
    } else {
        crate::operation::check().map_err(PreparedTextCensusError::Native)?;
        value
            .try_reserve_exact(additional)
            .map_err(|_| PreparedTextCensusError::Allocation(payload))
    }
}

fn retain_family_stack(
    source: &FontStack,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<FontStack, PreparedTextCensusError> {
    Ok(source.copy_with_stage(prepared_stage)?)
}

fn reserve_required_scalar_capacities(
    requirements: &[PreparedTextRequirement],
    pairs: &mut [PreparedFontPairRequirement],
    presence: &mut [u64],
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<u128, PreparedTextCensusError> {
    if presence.len() != SCALAR_MAP_WORDS {
        return Err(PreparedTextCensusError::Arithmetic(
            "Unicode scalar presence map",
        ));
    }
    let mut capacities = Vec::new();
    reserve_census_vec(
        &mut capacities,
        pairs.len(),
        "required pair scalar capacities",
        prepared_stage.as_deref_mut(),
    )?;
    let mut unique_pair_scalars = 0_u128;
    for pair in pairs.iter() {
        presence.fill(0);
        let mut unique_count = 0_usize;
        visit_pair_scalars(requirements, pair.pair_ordinal, |scalar| {
            let value = scalar as usize;
            let word = &mut presence[value / u64::BITS as usize];
            let bit = 1_u64 << (value % u64::BITS as usize);
            if *word & bit == 0 {
                *word |= bit;
                unique_count =
                    unique_count
                        .checked_add(1)
                        .ok_or(PreparedTextCensusError::Arithmetic(
                            "prepared text unique scalars",
                        ))?;
            }
            Ok(())
        })?;
        unique_pair_scalars = unique_pair_scalars
            .checked_add(unique_count as u128)
            .ok_or(PreparedTextCensusError::Arithmetic(
                "prepared text unique scalars",
            ))?;
        capacities.push(unique_count);
    }
    for (pair, capacity) in pairs.iter_mut().zip(capacities) {
        reserve_census_vec(
            &mut pair.required_scalars,
            capacity,
            "required pair scalars",
            prepared_stage.as_deref_mut(),
        )?;
    }
    Ok(unique_pair_scalars)
}

fn prepared_address_child(
    base: &ComponentAddress,
    role: crate::layout::kernel::AddressRole,
    slot_index: u32,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<ComponentAddress, Error> {
    prepared_stage.ok_or_else(|| {
        Error::Render(
            PreparedTextCensusError::MissingPreparedStage
                .to_string()
                .into(),
        )
    })?;
    base.child(role, slot_index)
}

#[expect(
    clippy::similar_names,
    clippy::too_many_arguments,
    reason = "the closed text census keeps both axis policies and canonical producer order explicit"
)]
pub(crate) fn foundational_plot_requirements(
    plots: Option<&[crate::orchestrator::registration::PlotRegistration<'_>]>,
    root_guide: Option<&std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
    plot: &PlotDescription,
    kind: PlotKind,
    theme: &crate::text::TextRequestContext<'_, '_>,
    base: &ComponentAddress,
    include_caption: bool,
    filter_point_label_x_to_limits: bool,
    filter_point_label_y_to_limits: bool,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    rails: Option<(
        &crate::canvas::plot_rail::PlotRailSet,
        &[crate::orchestrator::registration::PlotRegistration<'_>],
    )>,
) -> Result<Vec<PreparedTextRequirement>, Error> {
    let mut requirements = Vec::new();
    PreparedTextRequirement::append_plot(
        plots,
        root_guide,
        &mut requirements,
        plot,
        kind,
        theme,
        base,
        include_caption,
        filter_point_label_x_to_limits,
        filter_point_label_y_to_limits,
        prepared_stage,
        rails,
    )?;
    Ok(requirements)
}

impl PreparedTextRequirement {
    #[expect(
        clippy::similar_names,
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "the closed producer traversal preserves axis policies and visible source identities"
    )]
    pub(crate) fn append_plot(
        plots: Option<&[crate::orchestrator::registration::PlotRegistration<'_>]>,
        root_guide: Option<&std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
        requirements: &mut Vec<Self>,
        plot: &PlotDescription,
        kind: PlotKind,
        theme: &crate::text::TextRequestContext<'_, '_>,
        base: &ComponentAddress,
        include_caption: bool,
        filter_point_label_x_to_limits: bool,
        filter_point_label_y_to_limits: bool,
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
        rails: Option<(
            &crate::canvas::plot_rail::PlotRailSet,
            &[crate::orchestrator::registration::PlotRegistration<'_>],
        )>,
    ) -> Result<(), Error> {
        use crate::layout::kernel::AddressRole;

        if prepared_stage.is_none() {
            return Err(Error::Render(
                PreparedTextCensusError::MissingPreparedStage
                    .to_string()
                    .into(),
            ));
        }
        let title_address = prepared_address_child(
            base,
            AddressRole::RootTitle,
            0,
            prepared_stage.as_deref_mut(),
        )?;
        Self::push_authored(
            requirements,
            title_address,
            PreparedTextRole::Title,
            plot.prose()[0],
            &theme.typography.root.title,
            true,
            prepared_stage.as_deref_mut(),
        )?;
        let subtitle_address = prepared_address_child(
            base,
            AddressRole::RootSubtitle,
            0,
            prepared_stage.as_deref_mut(),
        )?;
        Self::push_authored(
            requirements,
            subtitle_address,
            PreparedTextRole::Subtitle,
            plot.prose()[1],
            &theme.typography.root.subtitle,
            true,
            prepared_stage.as_deref_mut(),
        )?;
        if kind != PlotKind::Matrix {
            let labels = crate::orchestrator::registration::prepare_axis_labels(
                plot,
                plots.unwrap_or_default(),
            )?;
            let labels = labels.each_ref().map(Option::as_ref);
            let mut push_pair = |owner: &ComponentAddress,
                                 labels: [Option<&crate::Text>; 2],
                                 theme: &crate::theme::ResolvedTheme|
             -> Result<(), Error> {
                for (role, title) in [AddressRole::AxisBottom, AddressRole::AxisLeft]
                    .into_iter()
                    .zip(labels)
                {
                    if title.is_some() {
                        Self::push_authored(
                            requirements,
                            owner.child(role, 0)?,
                            PreparedTextRole::AxisTitle,
                            title,
                            &theme.typography.axes.axis_title,
                            false,
                            prepared_stage.as_deref_mut(),
                        )?;
                    }
                }
                Ok(())
            };
            if plot.has_facets() || plots.is_none() {
                push_pair(base, labels, theme)?;
            }
            if let Some(plots) = plots {
                for registered in plots {
                    registered.retain_axis_labels(labels)?;
                    let owner = if plot.has_facets() {
                        &registered.scope.address
                    } else {
                        base
                    };
                    push_pair(
                        owner,
                        [registered.axes.label(0), registered.axes.label(1)],
                        &registered.appearance,
                    )?;
                }
            }
            push_plot_axis_ticks(
                plots,
                requirements,
                plot,
                kind,
                theme,
                base,
                prepared_stage.as_deref_mut(),
            )?;
            if matches!(
                crate::layout::interior::InteriorRoute::classify(kind),
                crate::layout::interior::InteriorRoute::StandardCoordinate(_)
            ) {
                let address = prepared_address_child(
                    base,
                    AddressRole::PanelInterior,
                    0,
                    prepared_stage.as_deref_mut(),
                )?;
                push_owned(
                    requirements,
                    address,
                    PreparedTextRole::TickLabel,
                    0,
                    "0",
                    &[],
                    &theme.typography.axes.tick_label,
                    prepared_stage.as_deref_mut(),
                )?;
                let address = prepared_address_child(
                    base,
                    AddressRole::PanelInterior,
                    1,
                    prepared_stage.as_deref_mut(),
                )?;
                push_owned(
                    requirements,
                    address,
                    PreparedTextRole::TickLabel,
                    0,
                    "0.5",
                    &[],
                    &theme.typography.axes.tick_label,
                    prepared_stage.as_deref_mut(),
                )?;
            }
        }

        if let Some(plots) = plots {
            for registered in plots {
                crate::orchestrator::coordinates_extras::titles::append_requirements(
                    registered,
                    requirements,
                    prepared_stage.as_deref_mut().expect("prepared stage"),
                )?;
            }
        }

        let significance = theme.effective_significance(plot.significance_mark_style_override())?;
        let mut local = std::collections::HashMap::new();
        if !plot.significance_annotations().is_empty()
            && !plot.payload.panel_themes.entries().is_empty()
        {
            let panels = plots.unwrap_or_default();
            local
                .try_reserve(panels.len())
                .map_err(|e| Error::Render(format!("facet label census: {e}").into()))?;
            for panel in panels {
                if let Some(cell) = &panel.scope.numeric_owner.original_facet {
                    local.insert(cell, &panel.appearance);
                }
            }
        }
        let packing = plot.payload.significance_layout.unwrap_or_default();
        for (index, annotation) in plot.significance_annotations().iter().enumerate() {
            if kind == PlotKind::Coefficient || packing.hides(annotation) {
                continue;
            }
            let override_style = annotation
                .facet_cell()
                .and_then(|key| local.get(key))
                .map(|appearance| {
                    appearance.effective_significance(plot.significance_mark_style_override())
                })
                .transpose()?;
            let significance = override_style.as_ref().unwrap_or(&significance);
            let eligible = crate::data::source::collect_source(
                plot.significance_annotations()
                    .iter()
                    .enumerate()
                    .filter(|(_, other)| {
                        other.endpoints().is_some() == annotation.endpoints().is_some()
                            && !packing.hides(other)
                    })
                    .map(|(index, _)| Ok(index)),
            )?;
            if !crate::text::TextAppearance::from(&significance.label)
                .layout(theme.text_layouts.significance.as_ref())
                .includes(index, &eligible)
            {
                continue;
            }
            let address = prepared_address_child(
                base,
                AddressRole::Annotation,
                u32::try_from(index)
                    .map_err(|_| Error::Render("significance census index overflowed".into()))?,
                prepared_stage.as_deref_mut(),
            )?;
            push_owned(
                requirements,
                address,
                PreparedTextRole::SignificanceLabel,
                0,
                annotation.mark().glyph()?,
                &[],
                crate::text::TextAppearance::from(&significance.label)
                    .layout(theme.text_layouts.significance.as_ref()),
                prepared_stage.as_deref_mut(),
            )?;
        }
        if crate::orchestrator::registration::discrete_guide_use(
            plot,
            plots.and_then(|plots| plots.first()),
        ) == crate::decorations::legend::discrete::scoped::GuideUse::Local
        {
            if let Some(plots) = plots {
                if plot.has_facets() && kind.has_colorbar_track() {
                    for (index, panel) in plots.iter().enumerate() {
                        if let Some(guide) = &panel.guide.descriptor {
                            let index = u32::try_from(index).map_err(|_| {
                                Error::Render("native guide facet index overflow".into())
                            })?;
                            let owner = base
                                .child(AddressRole::FacetCell, index)?
                                .child(AddressRole::OutsideGuideRight, 0)?;
                            guide.append_requirements(
                                requirements,
                                &crate::text::TextRequestContext::new(
                                    &panel.appearance,
                                    theme.text,
                                ),
                                &owner,
                                prepared_stage.as_deref_mut(),
                            )?;
                        }
                    }
                } else if let Some(guide) = root_guide {
                    let guide_parent = if plot.has_facets()
                        || matches!(
                            base.leaf_role(),
                            AddressRole::CanvasCell
                                | AddressRole::CanvasFreePanel
                                | AddressRole::Inset
                        ) {
                        base.clone()
                    } else {
                        base.child(AddressRole::PlotBody, 0)?
                    };
                    let role = if kind == PlotKind::Matrix {
                        AddressRole::InsideGuide
                    } else if kind.has_colorbar_track() {
                        AddressRole::OutsideGuideRight
                    } else {
                        crate::decorations::legend::address_role(plot.legend_position_spec())
                    };
                    guide.append_requirements(
                        requirements,
                        theme,
                        &guide_parent.child(role, 0)?,
                        prepared_stage.as_deref_mut(),
                    )?;
                }
            }
        }
        push_deferred_plot_requirements(
            plots,
            requirements,
            plot,
            kind,
            theme,
            base,
            filter_point_label_x_to_limits,
            filter_point_label_y_to_limits,
            prepared_stage.as_deref_mut(),
        )?;
        if let Some((rails, registrations)) = rails {
            let rail_base = plots
                .and_then(|plots| plots.first())
                .map_or(base, |registered| &registered.scope.address);
            rails.append_requirements(
                registrations,
                theme,
                rail_base,
                requirements,
                prepared_stage.as_deref_mut().expect("prepared stage"),
            )?;
        }
        if include_caption {
            let caption_address = prepared_address_child(
                base,
                AddressRole::RootCaption,
                0,
                prepared_stage.as_deref_mut(),
            )?;
            Self::push_authored(
                requirements,
                caption_address,
                PreparedTextRole::Caption,
                plot.prose()[2],
                &theme.typography.root.caption,
                true,
                prepared_stage,
            )?;
        }
        Ok(())
    }
}

#[expect(
    clippy::similar_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one closed plot-kind match keeps both range filters and every deferred T5b/T5e census source auditable"
)]
fn push_deferred_plot_requirements(
    plots: Option<&[crate::orchestrator::registration::PlotRegistration<'_>]>,
    requirements: &mut Vec<PreparedTextRequirement>,
    plot: &PlotDescription,
    kind: PlotKind,
    theme: &crate::text::TextRequestContext<'_, '_>,
    base: &ComponentAddress,
    filter_point_label_x_to_limits: bool,
    filter_point_label_y_to_limits: bool,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    use crate::layout::kernel::AddressRole;

    let body_address = prepared_address_child(
        base,
        AddressRole::SpecializedInterior,
        0,
        prepared_stage.as_deref_mut(),
    )?;
    let mut body_index = 0_u32;

    if plot.has_facets() {
        crate::orchestrator::facet_text_census_labels(
            plot,
            plots,
            theme.theme,
            |label, header| {
                push_deferred_body(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    &[],
                    header,
                    prepared_stage.as_deref_mut(),
                )
            },
        )?;
    }
    crate::orchestrator::elements_draw::collect_plot_authored_layer_text_requirements(
        plots,
        plot,
        kind,
        theme.theme,
        requirements,
        &body_address,
        &mut body_index,
        prepared_stage.as_deref_mut(),
    )?;
    if let Some(plots) = plots {
        for registered in plots {
            use crate::orchestrator::coordinates_extras::{
                channel_titles, collect_channel_guide_census_texts,
            };
            if let Some(tag) = &registered.policy.auto_tag {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    tag.get_text().expect("automatic identifier"),
                    &registered.appearance.typography.annotations.panel_tag,
                    prepared_stage.as_deref_mut(),
                )?;
            }
            let filter = [
                filter_point_label_x_to_limits,
                filter_point_label_y_to_limits,
            ];
            let mut collect_labels =
                |owner: &crate::orchestrator::registration::PlotRegistration<'_>| {
                    let mut push = |record, text: &crate::Text, role: &crate::theme::TextTheme| {
                        let start = requirements.len();
                        push_annotation(
                            requirements,
                            &body_address,
                            &mut body_index,
                            text,
                            role,
                            prepared_stage.as_deref_mut(),
                        )?;
                        for item in &mut requirements[start..] {
                            item.label_record = Some(record);
                        }
                        Ok(())
                    };
                    crate::plots::scatter::label_census(registered, owner, filter, &mut push)?;
                    crate::plots::line::label_census(registered, owner, filter, push)
                };
            collect_labels(registered)?;
            for overlay in registered
                .scientific_overlays
                .iter()
                .filter_map(|slot| slot.prepared())
            {
                if overlay.has_visible_target(registered) {
                    collect_labels(&overlay.registration)?;
                }
            }
            // Attached Heatmaps borrow the host's paper, while the text and
            // fills still belong to the layer.
            for overlay in registered
                .scientific_overlays
                .iter()
                .filter_map(|slot| slot.prepared())
            {
                if let crate::orchestrator::registration::PreparedFamily::Heatmap(marks) =
                    &overlay.registration.family
                {
                    if overlay.has_visible_target(registered) {
                        let layer = &overlay.registration.appearance;
                        push_heatmap_annotations(
                            requirements,
                            &body_address,
                            &mut body_index,
                            marks,
                            layer,
                            &layer.text_contrast_over(&registered.appearance)?,
                            prepared_stage.as_deref_mut(),
                        )?;
                    }
                }
            }
            collect_channel_guide_census_texts(registered, |value, alphabet| {
                let text = match value {
                    channel_titles::ChannelText::Title(title, slot, kind, component) => {
                        channel_titles::append_requirements(
                            registered,
                            title,
                            slot,
                            kind,
                            component,
                            requirements,
                            prepared_stage.as_deref_mut(),
                        )?;
                        // The numbers still use the tick stack, even when the
                        // author has replaced every font in the title.
                        ""
                    }
                    channel_titles::ChannelText::Literal(text) => text,
                };
                push_deferred_body(
                    requirements,
                    &body_address,
                    &mut body_index,
                    text,
                    alphabet,
                    &registered.appearance.typography.axes.tick_label,
                    prepared_stage.as_deref_mut(),
                )
            })?;
        }
    }
    if kind == PlotKind::Matrix {
        let grid = plot.matrix_variables().expect("Matrix variables");
        let prepared = plots
            .and_then(|plots| plots.first())
            .and_then(|registered| registered.axes.matrix());
        let labels = plots
            .and_then(|plots| plots.first())
            .map_or(plot.get_labels(), |registered| &registered.policy.labels);
        for (index, variable) in grid.columns().enumerate() {
            let [x, y] = grid.directions(index);
            let resolved = prepared
                .and_then(|axes| axes.get(index))
                .and_then(Option::as_ref)
                .and_then(|axis| axis.label.get());
            for (role, active) in [y, x].into_iter().enumerate() {
                if !active {
                    continue;
                }
                let appearance =
                    crate::text::TextAppearance::from(&theme.typography.axes.axis_title)
                        .layout(theme.text_layouts.matrix[role].as_ref());
                if let Some(label) = resolved {
                    let axis_role = if role == 0 {
                        AddressRole::AxisLeft
                    } else {
                        AddressRole::AxisBottom
                    };
                    PreparedTextRequirement::push_authored(
                        requirements,
                        body_address.child(axis_role, body_index)?,
                        PreparedTextRole::AxisTitle,
                        Some(label),
                        appearance,
                        false,
                        prepared_stage.as_deref_mut(),
                    )?;
                } else {
                    let variable = variable.raw_name();
                    let address = body_address.clone();
                    push_owned(
                        requirements,
                        address,
                        PreparedTextRole::AxisTitle,
                        body_index,
                        labels.resolve(variable)?,
                        &[],
                        appearance,
                        prepared_stage.as_deref_mut(),
                    )?;
                }
                body_index = body_index
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("deferred text census index overflowed".into()))?;
            }
        }
        push_owned(
            requirements,
            body_address,
            PreparedTextRole::TickLabel,
            body_index,
            String::new(),
            &[],
            &theme.typography.axes.tick_label,
            prepared_stage,
        )?;
    } else if matches!(
        kind,
        PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar
    ) && plot.bar_labels_spec().is_some()
    {
        let bars = plots
            .filter(|_| {
                matches!(
                    plot.kind(),
                    PlotKind::Bar
                        | PlotKind::HorizontalBar
                        | PlotKind::StackedBar
                        | PlotKind::StackedHorizontalBar
                )
            })
            .ok_or_else(|| {
                Error::Render("bar label census requires root-prepared semantics".into())
            })?;
        for registered in bars {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::Bars { marks, .. } =
                &registered.family
            else {
                continue;
            };
            let facet_panel = registered
                .scope
                .numeric_owner
                .original_facet
                .as_ref()
                .map(|_| registered.scope.local_panel_path());
            crate::plots::bar_data::labels::census_labels(
                registered.source,
                marks,
                theme,
                facet_panel.as_ref(),
                |text, role| {
                    push_annotation(
                        requirements,
                        &body_address,
                        &mut body_index,
                        text,
                        role,
                        prepared_stage.as_deref_mut(),
                    )
                },
            )?;
        }
    } else if kind == PlotKind::Indicator {
        let indicators = plots
            .filter(|_| plot.kind() == PlotKind::Indicator)
            .ok_or_else(|| {
                Error::Render("indicator census requires root-prepared semantics".into())
            })?;
        for registered in indicators {
            let crate::orchestrator::registration::PreparedFamily::Indicator(marks) =
                &registered.family
            else {
                continue;
            };
            crate::plots::indicator::append_text_requirements(
                registered,
                marks,
                requirements,
                &body_address,
                &mut body_index,
                prepared_stage.as_deref_mut(),
            )?;
        }
    } else if kind == PlotKind::Waterfall {
        let waterfall = plots
            .filter(|_| plot.kind() == PlotKind::Waterfall)
            .ok_or_else(|| {
                Error::Render("waterfall census requires root-prepared semantics".into())
            })?;
        for registered in waterfall {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::Waterfall(marks) =
                &registered.family
            else {
                continue;
            };
            let role =
                crate::text::TextAppearance::from(&theme.typography.annotations.waterfall_total)
                    .layout(theme.text_layouts.total.as_ref());
            for label in marks.total_font_sources(theme.text_layouts.total.as_ref()) {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    role,
                    prepared_stage.as_deref_mut(),
                )?;
            }
            for label in marks.total_explanations() {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    &theme.typography.annotations.waterfall_total,
                    prepared_stage.as_deref_mut(),
                )?;
            }
        }
    } else if kind == PlotKind::Euler {
        for registered in plots.into_iter().flatten() {
            if let crate::orchestrator::registration::PreparedFamily::Euler(marks) =
                &registered.family
            {
                for label in marks.labels() {
                    push_owned(
                        requirements,
                        body_address.clone(),
                        PreparedTextRole::TickLabel,
                        body_index,
                        label.to_owned(),
                        &[],
                        registered.appearance.typography.get_axes().get_tick_label(),
                        prepared_stage.as_deref_mut(),
                    )?;
                    body_index += 1;
                }
            }
        }
    } else if kind == PlotKind::Upset {
        let upset_plots = plots
            .filter(|_| plot.kind() == PlotKind::Upset)
            .ok_or_else(|| Error::Render("upset census requires root-prepared semantics".into()))?;
        for registered in upset_plots {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::Upset(marks) =
                &registered.family
            else {
                continue;
            };
            let (tick_labels, titles) = marks.font_census_labels();
            for label in tick_labels {
                push_owned(
                    requirements,
                    body_address.clone(),
                    PreparedTextRole::TickLabel,
                    body_index,
                    label,
                    &[],
                    theme.typography.get_axes().get_tick_label(),
                    prepared_stage.as_deref_mut(),
                )?;
                body_index = body_index
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("upset text census index overflowed".into()))?;
            }
            for title in titles {
                push_owned(
                    requirements,
                    body_address.clone(),
                    PreparedTextRole::AxisTitle,
                    body_index,
                    title,
                    &[],
                    theme.typography.get_axes().get_axis_title(),
                    prepared_stage.as_deref_mut(),
                )?;
                body_index = body_index
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("upset text census index overflowed".into()))?;
            }
        }
    } else if kind == PlotKind::CalendarHeatmap {
        for panel in plots.unwrap_or_default() {
            let crate::orchestrator::registration::PreparedFamily::CalendarHeatmap(calendar) =
                &panel.family
            else {
                continue;
            };
            let [tick, year, value] = crate::plots::calendar_heatmap::label_styles(
                &panel.appearance.typography.axes.tick_label,
            )?;
            for (text, appearance) in calendar.text_sources(&tick, &year, &value) {
                crate::operation::check()?;
                push_owned(
                    requirements,
                    body_address.clone(),
                    PreparedTextRole::Annotation,
                    body_index,
                    text,
                    &[],
                    appearance,
                    prepared_stage.as_deref_mut(),
                )?;
                body_index = body_index
                    .checked_add(1)
                    .ok_or_else(|| Error::Render("calendar text index overflowed".into()))?;
            }
        }
    } else if kind == PlotKind::StageFunnel {
        let funnel = plots
            .filter(|_| plot.kind() == PlotKind::StageFunnel)
            .ok_or_else(|| {
                Error::Render("stage_funnel census requires root-prepared semantics".into())
            })?;
        for registered in funnel {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::StageFunnel(marks) =
                &registered.family
            else {
                continue;
            };
            let contrast_roles = theme.typography.get_annotations().get_contrast();
            let contrast = theme.text_contrast()?;
            for label in marks.label_font_sources() {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    contrast_roles.get_light(),
                    prepared_stage.as_deref_mut(),
                )?;
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    contrast_roles.get_dark(),
                    prepared_stage.as_deref_mut(),
                )?;
            }
            for label in marks.label_explanations() {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    label,
                    contrast.select(Color::TRANSPARENT),
                    prepared_stage.as_deref_mut(),
                )?;
            }
        }
    } else if kind.uses_heatmap() {
        let heatmap = plots
            .filter(|_| plot.kind().uses_heatmap())
            .ok_or_else(|| {
                Error::Render("heatmap census requires root-prepared semantics".into())
            })?;
        for registered in heatmap {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::Heatmap(marks) =
                &registered.family
            else {
                continue;
            };
            let contrast = theme.text_contrast()?;
            if let Some(text) = marks.numeric_explanation() {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    text,
                    contrast.select(Color::TRANSPARENT),
                    prepared_stage.as_deref_mut(),
                )?;
            }
            push_heatmap_annotations(
                requirements,
                &body_address,
                &mut body_index,
                marks,
                theme,
                &contrast,
                prepared_stage.as_deref_mut(),
            )?;
        }
    } else if matches!(
        kind,
        PlotKind::Coefficient | PlotKind::Forest | PlotKind::PointInterval
    ) {
        let estimates = plots
            .filter(|_| {
                matches!(
                    plot.kind(),
                    PlotKind::Coefficient | PlotKind::Forest | PlotKind::PointInterval
                )
            })
            .ok_or_else(|| {
                Error::Render("estimate detail census requires root-prepared semantics".into())
            })?;
        for registered in estimates {
            let theme = &registered.appearance;
            let crate::orchestrator::registration::PreparedFamily::Estimate { marks, .. } =
                &registered.family
            else {
                continue;
            };
            if let Some(text) = marks.numeric_explanation() {
                push_annotation(
                    requirements,
                    &body_address,
                    &mut body_index,
                    text,
                    &theme.typography.annotations.estimate_detail,
                    prepared_stage.as_deref_mut(),
                )?;
            }
            let significance =
                theme.effective_significance(plot.significance_mark_style_override())?;
            for (index, source, is_significance) in marks.text_occurrences() {
                let eligible = crate::data::source::collect_source(
                    marks
                        .text_occurrences()
                        .filter(|(_, _, significance)| *significance == is_significance)
                        .map(|(index, _, _)| Ok(index)),
                )?;
                let selected = crate::text::TextAppearance::from(if is_significance {
                    &significance.label
                } else {
                    &theme.typography.annotations.estimate_detail
                });
                let selected = selected.layout(if is_significance {
                    theme.text_layouts.significance.as_ref()
                } else {
                    theme.text_layouts.estimate.as_ref()
                });
                if !selected.includes(index, &eligible) {
                    continue;
                }
                push_deferred_body(
                    requirements,
                    &body_address,
                    &mut body_index,
                    source,
                    &[],
                    selected,
                    prepared_stage.as_deref_mut(),
                )?;
            }
        }
    }

    Ok(())
}

fn push_heatmap_annotations(
    requirements: &mut Vec<PreparedTextRequirement>,
    body_address: &ComponentAddress,
    body_index: &mut u32,
    marks: &crate::plots::heatmap::HeatmapData,
    theme: &crate::theme::ResolvedTheme,
    contrast: &crate::theme::contrast::TextContrast<'_>,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    let cells = || marks.annotation_labels(theme.marks.get_cells().get_fill_alpha());
    let eligible = crate::data::source::collect_source(cells().map(|(index, _, _)| Ok(index)))?;
    for (index, label, fill) in cells() {
        let appearance = crate::text::TextAppearance::from(contrast.select(fill))
            .layout(theme.text_layouts.value.as_ref());
        if appearance.includes(index, &eligible) {
            push_deferred_body(
                requirements,
                body_address,
                body_index,
                label,
                &[],
                appearance,
                prepared_stage.as_deref_mut(),
            )?;
        }
    }

    let eligible =
        crate::data::source::collect_source(marks.null_row_sources().map(|(index, _)| Ok(index)))?;
    if eligible.is_empty() {
        return Ok(());
    }
    let role = crate::text::TextAppearance::from(contrast.select(marks.missing_cell_fill(theme)))
        .layout(theme.text_layouts.null_row.as_ref());
    for (index, annotation) in marks.null_row_sources() {
        if annotation.appearance(role).includes(index, &eligible) {
            push_annotation(
                requirements,
                body_address,
                body_index,
                annotation,
                role,
                prepared_stage.as_deref_mut(),
            )?;
        }
    }

    Ok(())
}

// Each occurrence owns a separate address: its local indices enumerate
// prepared spans, even when several labels share the same string view.
pub(crate) fn push_annotation<'a>(
    requirements: &mut Vec<PreparedTextRequirement>,
    body_address: &ComponentAddress,
    body_index: &mut u32,
    text: &'a crate::Text,
    role: impl Into<crate::text::TextAppearance<'a>>,
    stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    PreparedTextRequirement::push_authored(
        requirements,
        body_address.child(crate::layout::AddressRole::Annotation, *body_index)?,
        PreparedTextRole::Annotation,
        Some(text),
        role,
        false,
        stage,
    )?;
    *body_index = body_index
        .checked_add(1)
        .ok_or_else(|| Error::Render("annotation census index overflowed".into()))?;
    Ok(())
}

/// Collect standalone scientific-layer labels under the same canonical font
/// requirements used for attached overlays.
pub(crate) fn append_standalone_scientific_requirements(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    requirements: &mut Vec<PreparedTextRequirement>,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    let body_address = prepared_address_child(
        &crate::layout::ComponentAddress::root(),
        crate::layout::AddressRole::SpecializedInterior,
        0,
        prepared_stage.as_deref_mut(),
    )?;
    let mut body_index = 0_u32;
    let mut push = |record, text: &crate::Text, role: &crate::theme::TextTheme| {
        let start = requirements.len();
        push_annotation(
            requirements,
            &body_address,
            &mut body_index,
            text,
            role,
            prepared_stage.as_deref_mut(),
        )?;
        for item in &mut requirements[start..] {
            item.label_record = Some(record);
        }
        Ok(())
    };
    crate::plots::scatter::label_census(registered, registered, [false, false], &mut push)?;
    crate::plots::line::label_census(registered, registered, [false, false], push)?;
    if let crate::orchestrator::registration::PreparedFamily::Heatmap(marks) = &registered.family {
        let theme = &registered.appearance;
        push_heatmap_annotations(
            requirements,
            &body_address,
            &mut body_index,
            marks,
            theme,
            &theme.text_contrast()?,
            prepared_stage,
        )?;
    }
    Ok(())
}

pub(crate) fn push_deferred_body<'a, 'b>(
    requirements: &mut Vec<PreparedTextRequirement>,
    body_address: &ComponentAddress,
    body_index: &mut u32,
    source: impl Into<CensusSource<'a>>,
    generated: &[char],
    appearance: impl Into<crate::text::TextAppearance<'b>>,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    let address = body_address.clone();
    push_owned(
        requirements,
        address,
        PreparedTextRole::Body,
        *body_index,
        source,
        generated,
        appearance,
        prepared_stage,
    )?;
    *body_index = body_index
        .checked_add(1)
        .ok_or_else(|| Error::Render("deferred text census index overflowed".into()))?;
    Ok(())
}

impl PreparedTextRequirement {
    pub(crate) fn push_authored<'a>(
        requirements: &mut Vec<PreparedTextRequirement>,
        address: ComponentAddress,
        role: PreparedTextRole,
        source: Option<&'a crate::Text>,
        appearance: impl Into<crate::text::TextAppearance<'a>>,
        preferred_width_metric: bool,
        mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> Result<(), Error> {
        if let Some(source) = source {
            let selected = source.appearance(appearance);
            if selected.hidden() {
                return Ok(());
            }
            let appearance = selected.theme;
            if source.needs_prose() {
                let prose = Arc::new(Prose::new(source, appearance)?);
                for (index, (value, stack, weight)) in prose.requirements().enumerate() {
                    reserve_census_vec(
                        requirements,
                        1,
                        "prepared prose spans",
                        prepared_stage.as_deref_mut(),
                    )?;
                    let mut span = Self::new_with_stage(
                        address.clone(),
                        role,
                        u32::try_from(index).map_err(|_| {
                            PreparedTextCensusError::Arithmetic("inline span index")
                        })?,
                        value,
                        &[],
                        (stack, weight),
                        prepared_stage.as_deref_mut(),
                    )?;
                    if index == 0 {
                        span.prose = Some(prose.clone());
                    }
                    requirements.push(span);
                }
                // An overridden block family is only needed if the
                // natural-width program actually reaches its ch probe.
                return Ok(());
            }
            let metric_address = preferred_width_metric
                .then(|| address.child(crate::layout::AddressRole::PreferenceMetric, 0))
                .transpose()?;
            push_owned(
                requirements,
                address,
                role,
                0,
                source.as_str(),
                &[],
                appearance,
                prepared_stage.as_deref_mut(),
            )?;
            if let Some(address) = metric_address {
                push_owned(
                    requirements,
                    address,
                    PreparedTextRole::PreferenceMetric,
                    0,
                    "0",
                    &[],
                    appearance,
                    prepared_stage,
                )?;
            }
        }
        Ok(())
    }
}

fn push_plot_axis_ticks(
    plots: Option<&[crate::orchestrator::registration::PlotRegistration<'_>]>,
    requirements: &mut Vec<PreparedTextRequirement>,
    plot: &PlotDescription,
    kind: PlotKind,
    theme: &crate::text::TextRequestContext<'_, '_>,
    base: &ComponentAddress,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    let axis_side = |side| {
        if side == 0 {
            crate::layout::AxisSide::Bottom
        } else {
            crate::layout::AxisSide::Left
        }
    };
    if let Some(plots) = plots {
        for (index, registered) in plots.iter().enumerate() {
            let Some(axes) = registered.axes.coordinate() else {
                continue;
            };
            let owner = if plot.has_facets() {
                base.child(
                    crate::layout::AddressRole::FacetCell,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("facet axis census address overflow".into()))?,
                )?
            } else {
                base.clone()
            };
            for side in 0..2 {
                if plot.text_layouts().ticks[side]
                    .as_ref()
                    .is_some_and(crate::text::TextLayout::hidden)
                {
                    continue;
                }
                let (spec, visible) = registered.effective_ticks(side);
                if !visible {
                    continue;
                }
                let address = owner.child(
                    if side == 0 {
                        crate::layout::AddressRole::AxisBottom
                    } else {
                        crate::layout::AddressRole::AxisLeft
                    },
                    0,
                )?;
                let categories =
                    axes.categories(side)
                        .map(|labels| {
                            crate::data::source::collect_source(
                                labels.ticks.iter().map(|tick| {
                                    crate::data::source::copy_source_string(&tick.label)
                                }),
                            )
                        })
                        .transpose()?;
                push_axis_ticks(
                    requirements,
                    &address,
                    &spec,
                    categories,
                    registered.appearance.tick_text_appearance(axis_side(side)),
                    prepared_stage.as_deref_mut(),
                )?;
            }
        }
    } else {
        for (side, spec) in [plot.x_axis_spec(), plot.y_axis_spec()]
            .into_iter()
            .enumerate()
        {
            if plot.text_layouts().ticks[side]
                .as_ref()
                .is_some_and(crate::text::TextLayout::hidden)
            {
                continue;
            }
            let address = base.child(
                if side == 0 {
                    crate::layout::AddressRole::AxisBottom
                } else {
                    crate::layout::AddressRole::AxisLeft
                },
                0,
            )?;
            push_axis_ticks(
                requirements,
                &address,
                spec,
                automatic_category_labels(plot, kind, side == 0)?,
                theme.tick_text_appearance(axis_side(side)),
                prepared_stage.as_deref_mut(),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn push_tick_labels<'a>(
    requirements: &mut Vec<PreparedTextRequirement>,
    axis: &ComponentAddress,
    labels: impl IntoIterator<Item = (usize, &'a crate::Text)>,
    role: crate::text::TextAppearance<'_>,
    mut stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    for (index, label) in labels {
        let slot = u32::try_from(index)
            .map_err(|_| Error::Render("exact tick census index overflowed".into()))?;
        PreparedTextRequirement::push_authored(
            requirements,
            axis.child(crate::layout::AddressRole::Text, slot)?,
            PreparedTextRole::TickLabel,
            Some(label),
            role,
            false,
            stage.as_deref_mut(),
        )
        .map_err(|error| {
            error.with_prefix(&format!("{:?} tick label {index}", axis.leaf_role()))
        })?;
    }
    Ok(())
}

pub(crate) fn push_axis_ticks<'a>(
    requirements: &mut Vec<PreparedTextRequirement>,
    axis: &ComponentAddress,
    spec: &crate::layout::AuthoredAxisSpec,
    automatic_categories: Option<Vec<String>>,
    appearance: impl Into<crate::text::TextAppearance<'a>>,
    mut prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    let appearance = appearance.into();
    let policy = appearance
        .layout
        .and_then(|request| request.instructions().visibility.as_ref());
    // Exact temporal labels own the same verbatim source contract. Generated
    // calendar/context strings are admitted at the actual assigned view.
    if spec.has_exact() {
        push_tick_labels(
            requirements,
            axis,
            crate::layout::DisplayTick::visible_labels(spec.exact_labels(), appearance)?,
            appearance,
            prepared_stage,
        )?;
    } else if let Some(categories) = automatic_categories {
        let count = categories.len();
        let eligible =
            crate::data::source::collect_source(spec.category_labels.indices(count).map(Ok))?;
        for (index, category) in categories.into_iter().enumerate() {
            if !spec.category_labels.includes(index, count)
                || policy.is_some_and(|policy| !policy.includes(index, &eligible))
            {
                continue;
            }
            let address = axis.clone();
            push_owned(
                requirements,
                address,
                PreparedTextRole::TickLabel,
                u32::try_from(index).map_err(|_| {
                    Error::Render("categorical tick census index overflowed".into())
                })?,
                category,
                &[],
                appearance,
                prepared_stage.as_deref_mut(),
            )?;
        }
    } else {
        let address = axis.clone();
        push_owned(
            requirements,
            address,
            PreparedTextRole::TickLabel,
            0,
            String::new(),
            &[],
            appearance,
            prepared_stage,
        )?;
    }
    Ok(())
}

fn automatic_category_labels(
    plot: &PlotDescription,
    kind: PlotKind,
    x_axis: bool,
) -> Result<Option<Vec<String>>, Error> {
    if plot
        .native_positions()
        .is_some_and(|(_, i)| x_axis == (i == 0))
    {
        return Ok(None);
    }
    if kind == PlotKind::Raincloud && x_axis {
        if let Some(input) = plot.raincloud_geometry_input() {
            return plot
                .resolve_label_domain(
                    "x-axis categories",
                    input.data.category.groups(false)?.iter().flatten(),
                )
                .map(Some);
        }
    }
    if let Some(values) = plot.automatic_axis_category_values(kind, x_axis) {
        let normalized = matches!(
            (kind, x_axis),
            (
                PlotKind::Trajectory | PlotKind::Heatmap | PlotKind::ConfusionMatrix,
                true
            ) | (
                PlotKind::Dumbbell
                    | PlotKind::PointInterval
                    | PlotKind::Heatmap
                    | PlotKind::ConfusionMatrix,
                false
            )
        );
        let levels = if normalized {
            Cow::Owned(
                values
                    .levels()
                    .iter()
                    .map(|value| crate::data::collapse_whitespace(value))
                    .collect::<Vec<_>>(),
            )
        } else {
            Cow::Borrowed(values.levels())
        };
        return plot
            .resolve_label_domain(
                if x_axis {
                    "x-axis categories"
                } else {
                    "y-axis categories"
                },
                levels.iter().map(String::as_str),
            )
            .map(Some);
    }
    if let Some(keys) = plot.automatic_axis_raw_keys(x_axis) {
        let names = crate::data::source::collect_source(
            keys.levels()
                .iter()
                .map(|key| Ok(crate::labels::format_raw_key_display(key))),
        )?;
        let entries = crate::data::source::collect_source(
            names
                .iter()
                .zip(keys.levels())
                .map(|(name, key)| Ok((name.as_str(), key, None, true))),
        )?;
        let domain = if x_axis {
            "x-axis categories"
        } else {
            "y-axis categories"
        };
        return plot
            .get_labels()
            .resolve_key_domain(domain, &entries)
            .map(Some);
    }
    Ok(None)
}

#[expect(
    clippy::too_many_arguments,
    reason = "one census insertion keeps the complete structural text identity explicit"
)]
fn push_owned<'a, 'b>(
    requirements: &mut Vec<PreparedTextRequirement>,
    address: ComponentAddress,
    role: PreparedTextRole,
    local_index: u32,
    source: impl Into<CensusSource<'a>>,
    generated_alphabet: &[char],
    appearance: impl Into<crate::text::TextAppearance<'b>>,
    prepared_stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<(), Error> {
    PreparedTextRequirement::push_into(
        requirements,
        address,
        role,
        local_index,
        source,
        generated_alphabet,
        appearance,
        prepared_stage,
    )
    .map_err(|error| Error::from(error).with_prefix("prepared text census"))
}

fn visit_pair_scalars(
    requirements: &[PreparedTextRequirement],
    pair_ordinal: u32,
    mut visit: impl FnMut(char) -> Result<(), PreparedTextCensusError>,
) -> Result<(), PreparedTextCensusError> {
    for requirement in requirements
        .iter()
        .filter(|requirement| requirement.pair_ordinal == pair_ordinal)
    {
        let mut needs_hyphen = false;
        for scalar in requirement.source.chars() {
            needs_hyphen |= scalar == '\u{00AD}';
            visit(scalar)?;
        }
        // A selected discretionary break paints this scalar in the owning pair.
        // Keep its occurrence in admission even if an explicit alphabet repeats it.
        if needs_hyphen {
            visit('-')?;
        }
        for &scalar in &requirement.generated_alphabet {
            visit(scalar)?;
        }
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum PreparedTextCensusError {
    #[error("production text census requires the root prepared stage")]
    MissingPreparedStage,
    #[error(transparent)]
    Font(#[from] canonical::FontError),
    #[error("prepared generated text alphabet must be strictly ascending")]
    GeneratedAlphabetOrder,
    #[error("prepared text census contains a duplicate address/role/index identity")]
    DuplicateIdentity,
    #[error("prepared text census is missing the requested font stack/weight pair")]
    MissingPair,
    #[error("prepared text census arithmetic overflow while calculating {0}")]
    Arithmetic(&'static str),
    #[error("prepared text census could not reserve {0}")]
    Allocation(&'static str),
    #[error("{0}")]
    Native(crate::Error),
}

impl From<PreparedTextCensusError> for Error {
    fn from(error: PreparedTextCensusError) -> Self {
        match error {
            PreparedTextCensusError::Font(error) => error.into(),
            PreparedTextCensusError::Native(error) => error,
            error => Error::Render(error.to_string().into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Color;

    #[test]
    fn census_resolves_each_pair_once_with_its_complete_scalar_union() {
        use canonical::FONT_PAIR_RESOLUTION_CALLS as calls;
        use PreparedTextRole::{SignificanceLabel, Subtitle, Title};

        let stack = canonical::test_sans_stack();
        let paint = Color::rgb(0, 0, 0);
        let requirement = |role, source: &str, weight| {
            let theme = TextTheme::new(stack.clone(), paint, 12., weight, 1.2).unwrap();
            PreparedTextRequirement::new(ComponentAddress::root(), role, 0, source, &[], &theme)
                .unwrap()
        };
        let mut census = PreparedTextCensus::materialize(
            vec![
                requirement(Title, "A", TextWeight::Normal),
                requirement(SignificanceLabel, "A ", TextWeight::Normal),
                requirement(Subtitle, "A", TextWeight::Bold),
            ],
            None,
            None,
        )
        .unwrap();
        let environment = PreparedFontEnvironment::synthetic();
        calls.with(|count| count.set(0));
        census
            .prepare_fonts_in(&environment, &mut vec![0; SCALAR_MAP_WORDS])
            .unwrap();
        let pair = |weight| environment.prepared_pair(stack, weight).unwrap().unwrap();
        assert_eq!(pair(RequestedWeight::Normal).selected_scalars.len(), 2);
        assert_eq!(pair(RequestedWeight::Bold).provenance.pair_ordinal, 1);
        calls.with(|count| assert_eq!(count.get(), 2));

        let plan = |source| {
            environment.plan_text(crate::layout::TextPlanInput {
                frame: None,
                size_trace: None,
                direction: crate::text::TextDirection::Auto,
                source,
                stack,
                weight: TextWeight::Normal,
                font_size: 10.,
                line_height: crate::layout::TextLineHeight::Multiplier(1.2),
                maximum_width_quanta: i64::MAX,
                alignment: crate::layout::PhysicalTextAlignment::Start,
                paint,
                provenance: crate::layout::TextPlanProvenance {
                    pair_ordinal: u32::MAX,
                    owner: "prepared census test".into(),
                },
                exact_override: false,
            })
        };
        plan("A ").unwrap();
        environment.operation().unwrap().seal_fonts().unwrap();
        // Alef exists in the synthetic font, but was never admitted to this pair.
        assert!(matches!(
            plan("א"),
            Err(crate::layout::TextPlanError::Font(
                canonical::FontError::PreparedPairAfterSeal { pair_ordinal: 0 }
            ))
        ));
        calls.with(|count| assert_eq!(count.get(), 2));
    }
}
