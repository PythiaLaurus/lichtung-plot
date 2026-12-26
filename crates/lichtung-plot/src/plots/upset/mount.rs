//! Mounted UpSet attribute sub-panels using `PanelDraw` and `PanelData`.

use std::collections::HashSet;

use crate::{
    builder::PlotDescription,
    data::{
        set_membership::{format_intersection_label, SetMembershipKind},
        PanelColumn, PanelData, PanelDraw, PanelDrawKind, PanelInputs, PanelRows, RawKey,
        RawKeyValues,
    },
    input::PlotInput,
    layout::PanelPath,
    CategoryValues, Error, Result,
};

#[derive(Clone)]
pub(crate) struct UpsetAttributeBinding {
    pub(crate) index: usize,
    pub(crate) draw: PanelDraw,
}

pub(crate) type UpsetAttributePanel = crate::builder::mount::MountedPanel<UpsetAttributeBinding>;

impl UpsetAttributePanel {
    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        self.release(pending).draw.take_recursive_contents(pending);
    }

    pub(crate) fn bind(chart: &PlotDescription, index: usize, draw: PanelDraw) -> Result<Self> {
        let PlotInput::Upset {
            membership,
            weights,
            spec,
        } = chart.payload.input.as_ref()
        else {
            return Err(Error::Data("expected an UpSet parent".into()));
        };

        let path = PanelPath::root().upset_attribute(index);
        let prefix = format!("upset.attribute_panel[{index}]");

        // Supplied counts/mass have NO individual observations and MUST reject
        // projected functions/recipes that attempt to expand them into fake samples.
        if membership.kind() != SetMembershipKind::Indicators && draw.kind() != PanelDrawKind::Plot
        {
            return Err(Error::Data(
                format!(
                    "{prefix}: supplied {} have no individual observations and cannot be expanded into an attribute panel callback or recipe; supply an independent Plot instead",
                    membership.kind().as_str()
                )
                .into(),
            ));
        }

        let project = || {
            Self::project(chart, membership, weights.as_ref(), spec, &draw, &path).map_err(
                |error| {
                    let mut error = error.with_prefix(&prefix);
                    if let Error::Data(d) = &mut error {
                        *d = d
                            .clone()
                            .with_context(d.context().clone().with_panel(path.clone()));
                    }
                    error
                },
            )
        };

        let child = draw.generate(project)?.into_description();
        if !child.is_single_scientific_area() {
            return Err(Error::Data(
                format!("{prefix} requires a child plot with one scientific area").into(),
            ));
        }

        let previous = chart.payload.upset_attributes.get(index);
        let same_recipe = draw.kind() == PanelDrawKind::Recipe
            && previous.is_some_and(|p| p.binding.draw.same_declaration(&draw));
        let mut panel = Self::acquire(
            child,
            UpsetAttributeBinding { index, draw },
            None,
            previous,
            same_recipe,
        )
        .map_err(|e| e.with_prefix(&prefix))?;
        chart.install_region_insets(&path, &mut panel.child)?;
        Ok(panel)
    }

    fn project(
        chart: &PlotDescription,
        membership: &crate::data::SetMembership,
        weights: Option<&crate::NumericValues>,
        spec: &super::UpsetSpec,
        draw: &PanelDraw,
        path: &PanelPath,
    ) -> Result<PanelData> {
        let n = membership.observation_count().ok_or_else(|| {
            Error::Data("supplied counts or mass have no individual observation rows".into())
        })?;
        let evaluated = membership.evaluate(
            weights,
            spec.missing,
            spec.intersection_mode,
            spec.sort_by,
            spec.min_intersection.as_ref(),
            spec.max_intersections,
            spec.include_outside,
            spec.include_empty_subsets,
        )?;

        // Collect (displayed_intersection_index, original_observation_row) pairs in display order.
        let mut row_slots: Vec<usize> = Vec::new();
        let mut intersection_raw_keys: Vec<RawKey> = Vec::new();
        let mut intersection_labels: Vec<String> = Vec::new();

        // Build unique display tokens for displayed intersections (disambiguating same-text different-type keys).
        let mut label_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut displayed_tokens: Vec<(usize, RawKey, String)> = Vec::new();
        for (idx, item) in evaluated.intersections.iter().enumerate() {
            if !item.displayed {
                continue;
            }
            let base = format_intersection_label(&item.keys);
            let count = label_counts.entry(base.clone()).or_insert(0);
            *count += 1;
            let token = if *count == 1 {
                base
            } else {
                format!("{base} #{count}")
            };
            displayed_tokens.push((idx, RawKey::Tuple(item.keys.to_vec()), token));
        }

        for (inter_idx, raw_tuple, token) in &displayed_tokens {
            let item = &evaluated.intersections[*inter_idx];
            if let Some(rows) = &item.member_rows {
                for &r in rows {
                    crate::operation::check()?;
                    row_slots.push(r);
                    intersection_raw_keys.push(raw_tuple.clone());
                    intersection_labels.push(token.clone());
                }
            }
        }

        if row_slots.is_empty() {
            return Err(Error::Data(
                "no observations belong to the displayed intersections".into(),
            ));
        }

        // Validate every attached field's length against the original n observations BEFORE projecting.
        let mut seen_slots = HashSet::with_capacity(row_slots.len());
        let all_distinct = row_slots.iter().all(|&r| seen_slots.insert(r));

        let inter_raw = RawKeyValues::new("intersection", intersection_raw_keys)?;
        let inter_category = CategoryValues::new("intersection", intersection_labels)?
            .with_raw_key_values(inter_raw)?;

        let mut inputs = PanelInputs::new().category("intersection", inter_category)?;

        if all_distinct {
            if let Some(sr) = &chart.payload.source_rows {
                if sr.len() != n {
                    return Err(Error::Data(
                        format!(
                            "source_rows length {} does not match {n} indicator observations",
                            sr.len()
                        )
                        .into(),
                    ));
                }
                inputs = inputs.source_rows(sr.select(&row_slots)?)?;
            }
        }

        let panel_rows = if all_distinct {
            PanelRows::from_slots(row_slots.clone())?
        } else {
            PanelRows::from_slots_allowing_repeats(row_slots.clone())?
        };

        for (selector, column) in draw.fields() {
            crate::operation::check()?;
            let col_len = column.len();
            if col_len != n {
                return Err(Error::Data(
                    format!(
                        "attached attribute field has {col_len} rows, expected {n} indicator observations"
                    )
                    .into(),
                ));
            }
            if matches!(column, PanelColumn::Measures(..)) {
                return Err(Error::Data(
                    "waterfall measures are not a valid UpSet attribute column".into(),
                ));
            }
            let projected = column.project(&row_slots, &panel_rows)?;
            inputs = inputs.bind(selector, projected)?;
        }

        let all_indices: Vec<usize> = (0..row_slots.len()).collect();
        inputs.project(path.clone(), &all_indices)
    }
}

impl PlotDescription {
    pub(crate) fn mounted_upset_attribute(&self, path: &PanelPath) -> Option<&UpsetAttributePanel> {
        match path.steps() {
            [crate::layout::PanelStep::UpsetAttribute(index)] => {
                self.payload.upset_attributes.get(*index)
            }
            _ => None,
        }
    }

    /// Re-bind all mounted UpSet attribute panels after display/source option updates.
    pub(crate) fn refresh_upset_attributes(&mut self) -> Result<()> {
        if self.payload.upset_attributes.is_empty() {
            return Ok(());
        }
        let draws: Vec<PanelDraw> = self
            .payload
            .upset_attributes
            .iter()
            .map(|p| p.binding.draw.clone())
            .collect();
        let mut rebuilt = Vec::with_capacity(draws.len());
        for (index, draw) in draws.into_iter().enumerate() {
            rebuilt.push(UpsetAttributePanel::bind(self, index, draw)?);
        }
        self.payload_mut().upset_attributes = rebuilt;
        Ok(())
    }
}
