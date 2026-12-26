#![allow(
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "centralized ScaleRef resolution, compatibility checking, and transitive training"
)]
//! Actual `ScaleRef` resolution, alias disambiguation, `Full` vs `Domain` compatibility
//! checking, transitive overlapping-group training, and `RangeShare::Ticks` validation (`08`/`B08`).

use crate::units::Unit;
use std::collections::{HashMap, HashSet};

use crate::alpha::{AlphaSemantics, AlphaTarget};
use crate::builder::PlotDescription;
use crate::coordinates::{AxisOptions, SecondaryAxis, SecondaryAxisKind};
use crate::data::DataColumn;
use crate::elements::LayerSlot;
use crate::layout::AuthoredAxisSpec;
use crate::orchestrator::coordinates_extras::finite_numeric_domain;
use crate::scales::{
    CategoricalColorScale, ColorChannel, ComponentColorScale, ContinuousColorScale, ScaleChannel,
    ScaleGroup, ScaleRef, ScaleShare, SizeScale, WidthScale,
};
use crate::spec::PlotKind;
use crate::theme::normalization::Normalization;
use crate::{Error, Result};

/// Concrete normalized panel-local key used to store trained shared domains per `Scope`.
/// `ScaleChannel` here is NEVER a convenience alias (`Color`/`Size`/`Width`).
pub(crate) type SharedScaleKey = (LayerSlot, ScaleChannel, Option<usize>);

/// Full panel-path-scoped scale identity so distinct facet/composite sub-panels never collide.
pub(crate) type ScopedScaleKey = (
    crate::layout::PanelPath,
    LayerSlot,
    ScaleChannel,
    Option<usize>,
);

/// Resolved actual aesthetic scale metadata for one `ScaleRef` on one `PlotDescription`.
#[derive(Debug, Clone)]
pub(crate) enum ScaleDescriptor {
    ContinuousColor {
        observations: std::sync::Arc<crate::NumericValues>,
        domain: Option<(f64, f64)>,
        explicit: bool,
        scale: ContinuousColorScale,
        unit: Option<Unit>,
    },
    CategoricalColor {
        categories: Vec<crate::data::RawKey>,
        scale: Option<CategoricalColorScale>,
    },
    ComponentColorFull {
        scale: ComponentColorScale,
        domains: Vec<Option<(f64, f64)>>,
        explicits: Vec<bool>,
        units: Vec<Option<Unit>>,
    },
    ComponentColorSlice {
        normalization: Normalization,
        domain: Option<(f64, f64)>,
        explicit: bool,
        unit: Option<Unit>,
    },
    Size {
        unit: Option<Unit>,
        domain: Option<(f64, f64)>,
        explicit: bool,
        scale: SizeScale,
    },
    Width {
        unit: Option<Unit>,
        domain: Option<(f64, f64)>,
        explicit: bool,
        scale: WidthScale,
    },
    Alpha {
        unit: Option<Unit>,
        domain: Option<(f64, f64)>,
        explicit: bool,
        semantics: AlphaSemantics,
        values: crate::alpha::AlphaValues,
    },
}

impl ScaleDescriptor {
    /// Return the scalar numeric domain `(domain, is_explicit)` if this scale has one.
    pub(crate) const fn scalar_domain(&self) -> Option<((f64, f64), bool)> {
        match self {
            Self::ContinuousColor {
                domain: Some(d),
                explicit,
                ..
            }
            | Self::ComponentColorSlice {
                domain: Some(d),
                explicit,
                ..
            }
            | Self::Size {
                domain: Some(d),
                explicit,
                ..
            }
            | Self::Width {
                domain: Some(d),
                explicit,
                ..
            }
            | Self::Alpha {
                domain: Some(d),
                explicit,
                ..
            } => Some((*d, *explicit)),
            _ => None,
        }
    }

    /// Resolve a scale that has no shared domain. Grouped channels train
    /// together in `color_range::train` instead.
    pub(crate) fn local_domain(&self) -> Result<Option<(f64, f64)>> {
        if let Self::ContinuousColor {
            scale,
            observations,
            ..
        } = self
        {
            if scale.get_domain().is_none() && !scale.get_color_range().is_auto() {
                let finite = crate::data::source::collect_source(
                    observations
                        .iter()
                        .flatten()
                        .filter(|v| v.is_finite())
                        .map(Ok),
                )?;
                return if finite.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(
                        scale
                            .prepared_domain(&finite, "continuous color channel")?
                            .as_pair(),
                    ))
                };
            }
        }
        Ok(self.scalar_domain().map(|(domain, _)| domain))
    }

    fn unit(&self) -> Option<&Unit> {
        match self {
            Self::ContinuousColor { unit, .. }
            | Self::ComponentColorSlice { unit, .. }
            | Self::Size { unit, .. }
            | Self::Width { unit, .. }
            | Self::Alpha { unit, .. } => unit.as_ref(),
            _ => None,
        }
    }

    const fn kind_label(&self) -> &'static str {
        match self {
            Self::ContinuousColor { .. } => "continuous color",
            Self::CategoricalColor { .. } => "categorical color",
            Self::ComponentColorFull { .. } => "multi-component color",
            Self::ComponentColorSlice { .. } => "color scale component",
            Self::Size { .. } => "point size",
            Self::Width { .. } => "line width",
            Self::Alpha { .. } => "opacity",
        }
    }
}

/// Output of resolving a `ScaleRef` against a single `PlotDescription`.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedPlotScale {
    pub(crate) key: SharedScaleKey,
    pub(crate) scoped_key: ScopedScaleKey,
    pub(crate) descriptor: ScaleDescriptor,
    pub(crate) ordered_point_use: Option<crate::theme::ordered_color::OrderedPointUse>,
}

fn default_continuous_scale() -> ContinuousColorScale {
    ContinuousColorScale::sequential(None, None).expect("default sequential scale")
}

#[inline]
fn pair_numeric_eq(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0) == 0.0 && (a.1 - b.1) == 0.0
}

fn first_seen_keys(
    cv: &crate::CategoryValues,
    rows: Option<&[usize]>,
    labels: &crate::formatting::Labels,
) -> Vec<crate::data::RawKey> {
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |i: usize| {
        if let Some(key) = cv.key_at(i).or_else(|| {
            cv.get(i)
                .flatten()
                .and_then(|raw| labels.captured_identity(raw).map(|(k, _)| k.clone()))
        }) {
            if seen.insert(key.clone()) {
                order.push(key);
            }
        }
    };
    if let Some(selected) = rows {
        for &i in selected {
            push(i);
        }
    } else {
        for i in 0..cv.len() {
            push(i);
        }
    }
    order
}

fn continuous_descriptor(
    values: &crate::NumericValues,
    unit: Option<&Unit>,
    rows: Option<&[usize]>,
    scale: ContinuousColorScale,
) -> Result<ScaleDescriptor> {
    let observations = crate::data::source::source_arc(match rows {
        Some(rows) => values.select(rows)?,
        None => values.clone(),
    })?;
    let (domain, explicit) = if let Some(domain) = scale.get_domain() {
        (Some(domain.as_pair()), true)
    } else {
        // Quantiles and one-sided bounds depend on the complete population.
        // Computing them here would validate a partial domain before discovering
        // the other members of a scale group.
        let domain = if scale.get_color_range().is_auto() {
            finite_numeric_domain(&observations)
                .map(|bounds| scale.automatic_domain(bounds, "continuous color channel"))
                .transpose()?
        } else {
            None
        };
        (domain.map(|domain| domain.as_pair()), false)
    };
    Ok(ScaleDescriptor::ContinuousColor {
        observations,
        domain,
        explicit,
        scale,
        unit: unit.or_else(|| values.get_unit()).cloned(),
    })
}

/// Preserve the scientific input. Only the color training population is filtered.
fn native_color_descriptor(
    source: &PlotDescription,
    values: &crate::NumericValues,
    rows: Option<&[usize]>,
    selection: ContinuousColorScale,
) -> Result<ScaleDescriptor> {
    if source.kind() == PlotKind::CalendarHeatmap {
        let days = crate::plots::calendar_heatmap::color_samples(source, rows)?;
        return continuous_descriptor(&days, None, None, selection);
    }
    let Some(DataColumn::Boolean(mask)) = source
        .display_mask_col()
        .and_then(|key| source.data_column(key))
    else {
        return continuous_descriptor(values, None, rows, selection);
    };
    if mask.len() != values.len() {
        return Err(Error::Data(
            "heatmap: display_mask length must match fill".into(),
        ));
    }
    let mut selected = Vec::new();
    let count = rows.map_or(values.len(), <[usize]>::len);
    crate::data::source::reserve_source(&mut selected, count)?;
    for index in 0..count {
        crate::operation::check()?;
        let slot = rows.map_or(index, |slots| slots[index]);
        if let Some(value) = values.get(slot).flatten() {
            selection
                .get_normalization()
                .validate_input(value)
                .map_err(|error| {
                    let row = source
                        .source_row_map()
                        .and_then(|ids| ids.get(slot))
                        .unwrap_or(slot);
                    error.with_prefix(&format!("heatmap: fill at source row {row}"))
                })?;
        }
        match mask.get(slot).flatten() {
            Some(true) => {}
            Some(false) => selected.push(slot),
            None => {
                return Err(Error::Data(
                    format!("heatmap: invalid display_mask at slot {slot}").into(),
                ))
            }
        }
    }
    continuous_descriptor(values, None, Some(&selected), selection)
}

/// The heatmap families and Beeswarm have addressable native colorbar
/// sections. Scatter's separate channel guides do not create this relationship.
pub(crate) fn native_colorbar_member(
    source: &PlotDescription,
    path: &crate::layout::PanelPath,
    rows: Option<&[usize]>,
    channel: ScaleChannel,
) -> Result<ResolvedPlotScale> {
    let values = source
        .input_ref()
        .continuous_color()
        .ok_or_else(|| Error::Render("native colorbar mount has no numeric color column".into()))?;
    let selection = source
        .continuous_color_scale_spec()
        .cloned()
        .unwrap_or_else(default_continuous_scale);
    Ok(ResolvedPlotScale {
        key: (LayerSlot::Primary, channel, None),
        scoped_key: (path.clone(), LayerSlot::Primary, channel, None),
        descriptor: native_color_descriptor(source, values, rows, selection)?,
        ordered_point_use: None,
    })
}

fn finite_numeric_domain_rows(
    nv: &crate::NumericValues,
    rows: Option<&[usize]>,
) -> Option<(f64, f64)> {
    let Some(selected) = rows else {
        return finite_numeric_domain(nv);
    };
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &i in selected {
        if let Some(v) = nv.get(i).flatten() {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

fn facet_cell_from_panel(panel: &crate::layout::PanelPath) -> Option<&crate::layout::FacetCell> {
    panel.steps().iter().find_map(|step| match step {
        crate::layout::PanelStep::Facet(cell) => Some(cell),
        _ => None,
    })
}

fn default_hue_channel(kind: PlotKind) -> ScaleChannel {
    match kind {
        PlotKind::Line
        | PlotKind::Step
        | PlotKind::PartialDependence
        | PlotKind::SummaryLine
        | PlotKind::Trajectory
        | PlotKind::LinePath
        | PlotKind::Stem
        | PlotKind::Errorbar
        | PlotKind::Interaction
        | PlotKind::Ecdf
        | PlotKind::Rugplot
        | PlotKind::Eventplot => ScaleChannel::LineColor,
        PlotKind::Bar
        | PlotKind::Timeline
        | PlotKind::DataEllipse
        | PlotKind::CovarianceEllipse
        | PlotKind::Ohlc
        | PlotKind::Stackplot
        | PlotKind::Horizon
        | PlotKind::Area
        | PlotKind::Ribbon
        | PlotKind::FillBetween
        | PlotKind::StackedBar
        | PlotKind::HorizontalBar
        | PlotKind::StackedHorizontalBar
        | PlotKind::Boxplot
        | PlotKind::Boxenplot
        | PlotKind::Violin
        | PlotKind::Ridgeline
        | PlotKind::Raincloud
        | PlotKind::Histogram
        | PlotKind::Density
        | PlotKind::Stairs
        | PlotKind::Waffle
        | PlotKind::Waterfall
        | PlotKind::StageFunnel
        | PlotKind::Heatmap
        | PlotKind::ConfusionMatrix
        | PlotKind::CalendarHeatmap => ScaleChannel::FillColor,
        _ => ScaleChannel::PointColor,
    }
}

fn color_channel_to_descriptor(
    ch: &ColorChannel,
    component: Option<usize>,
    cont_scale: Option<&ContinuousColorScale>,
    cat_scale: Option<&CategoricalColorScale>,
    rows: Option<&[usize]>,
    labels: &crate::formatting::Labels,
) -> Result<Option<ScaleDescriptor>> {
    match ch {
        ColorChannel::Fixed(_) | ColorChannel::Literal(_) => Ok(None),
        ColorChannel::Numeric { values, unit } => {
            if let Some(idx) = component {
                return Err(Error::Data(
                    format!(
                        "component index {idx} is only valid on a multi-component color scale, not a scalar numeric color channel"
                    )
                    .into(),
                ));
            }
            let scale = cont_scale.cloned().unwrap_or_else(default_continuous_scale);
            continuous_descriptor(values, unit.as_ref(), rows, scale).map(Some)
        }
        ColorChannel::Categorical(cats) => {
            if let Some(idx) = component {
                return Err(Error::Data(
                    format!(
                        "component index {idx} is only valid on a multi-component color scale, not a categorical color channel"
                    )
                    .into(),
                ));
            }
            let categories = first_seen_keys(cats, rows, labels);
            Ok(Some(ScaleDescriptor::CategoricalColor {
                categories,
                scale: cat_scale.cloned(),
            }))
        }
        ColorChannel::Components { values, scale, .. } => {
            let arity = scale.arity();
            if let Some(idx) = component {
                if idx >= arity {
                    return Err(Error::Data(
                        format!(
                            "component index {idx} out of bounds for multi-component color scale with {arity} components"
                        )
                        .into(),
                    ));
                }
            }
            let n = values.first().map_or(0, crate::NumericValues::len);
            let bounds = if let Some(selected) = rows {
                scale
                    .joint_numeric_bounds(values, selected.iter().copied().filter(|&row| row < n))?
            } else {
                scale.joint_numeric_bounds(values, 0..n)?
            };
            if let Some(idx) = component {
                let (domain, explicit) = scale.component_domain(idx, bounds[idx])?;
                let normalization = scale
                    .get_component_normalization(idx)
                    .cloned()
                    .unwrap_or(Normalization::Linear);
                let unit = values[idx].get_unit().cloned();
                Ok(Some(ScaleDescriptor::ComponentColorSlice {
                    normalization,
                    domain,
                    explicit,
                    unit,
                }))
            } else {
                let mut domains = Vec::with_capacity(arity);
                let mut explicits = Vec::with_capacity(arity);
                for (idx, bounds) in bounds.into_iter().enumerate() {
                    let (domain, explicit) = scale.component_domain(idx, bounds)?;
                    domains.push(domain);
                    explicits.push(explicit);
                }
                Ok(Some(ScaleDescriptor::ComponentColorFull {
                    scale: scale.clone(),
                    domains,
                    explicits,
                    units: values.iter().map(|v| v.get_unit().cloned()).collect(),
                }))
            }
        }
    }
}

fn alpha_descriptor(
    desc: &PlotDescription,
    target: AlphaTarget,
    component: Option<usize>,
    rows: Option<&[usize]>,
) -> Result<Option<ScaleDescriptor>> {
    let enc = desc.payload.alpha.get(target);
    let Some(values) = enc.mapped_values() else {
        return Ok(None);
    };
    if let Some(idx) = component {
        return Err(Error::Data(
            format!("component index {idx} is not valid on an opacity scale").into(),
        ));
    }
    let semantics = values.semantics();
    if semantics == AlphaSemantics::Undeclared {
        return Ok(None);
    }
    let domain = values
        .get_numeric_source()
        .and_then(|nv| finite_numeric_domain_rows(nv, rows));
    Ok(Some(ScaleDescriptor::Alpha {
        unit: values
            .get_numeric_source()
            .and_then(crate::NumericValues::get_unit)
            .cloned(),
        domain,
        explicit: false,
        semantics,
        values: values.clone(),
    }))
}

// A ScaleRef can be resolved before registration (including on a staged
// Canvas). Match the original facet keys, never display ranks or row IDs.
fn primary_facet_slots(
    desc: &PlotDescription,
    cell: &crate::layout::FacetCell,
) -> Result<Vec<usize>> {
    let spec = desc.facet_spec().expect("validated facet path");
    let mut slots = Vec::new();
    for slot in 0..desc.row_count() {
        if slot.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        if spec.original_cell_at(slot).as_ref() == Some(cell) {
            crate::layout::fit::reserve_growth(&mut slots, 1, "facet scale slots")?;
            slots.push(slot);
        }
    }
    Ok(slots)
}

/// Use the registered partition for automatic panel-side defaults. A reconciled
/// group (including a Plot-root group) always takes precedence over a local fit.
pub(crate) fn install_facet_channels(
    desc: &PlotDescription,
    scope: &mut crate::orchestrator::registration::Scope,
) -> Result<()> {
    use std::collections::hash_map::Entry;
    let Some((slots, _)) = scope.rows.selected() else {
        return Ok(());
    };
    let scales = &mut scope.scales;
    if !desc.payload.primary_present
        || (desc.primary_color_spec().is_none()
            && desc.point_size_spec().is_none()
            && desc.line_width_spec().is_none())
    {
        return Ok(());
    }
    let primary = LayerSlot::Primary;
    let candidates = collect_slot_candidates(desc, primary, None, None, Some(slots))?;
    for (channel, candidate) in candidates {
        // Native family guides and hue retain their own registration policies.
        let key = (primary, channel, None);
        match candidate {
            ScaleDescriptor::CategoricalColor { categories, .. }
                if desc.primary_color_spec().is_some() =>
            {
                if let Entry::Vacant(entry) = scales.categorical_orders.entry(key) {
                    entry.insert(crate::data::source::source_arc(categories)?);
                }
            }
            ScaleDescriptor::ComponentColorFull { domains, .. } => {
                for (idx, domain) in domains.into_iter().enumerate() {
                    if let Entry::Vacant(entry) =
                        scales.numeric_domains.entry((primary, channel, Some(idx)))
                    {
                        entry.insert(domain.ok_or_else(|| {
                            let message = format!(
                                "component {idx} has no jointly valid observations in this facet"
                            );
                            Error::Data(message.into())
                        })?);
                    }
                }
            }
            descriptor @ ScaleDescriptor::ContinuousColor { .. } => {
                if let Entry::Vacant(entry) = scales.numeric_domains.entry(key) {
                    entry.insert(descriptor.local_domain()?.ok_or_else(|| {
                        Error::Data(
                            "facet has no finite point colors; provide an explicit color domain"
                                .into(),
                        )
                    })?);
                }
            }
            ScaleDescriptor::Size {
                domain: Some(domain),
                ..
            }
            | ScaleDescriptor::Width {
                domain: Some(domain),
                ..
            } => {
                scales.numeric_domains.entry(key).or_insert(domain);
            }
            _ => {}
        }
    }
    Ok(())
}

fn collect_slot_candidates(
    desc: &PlotDescription,
    slot: LayerSlot,
    component: Option<usize>,
    panel: Option<&crate::layout::PanelPath>,
    rows: Option<&[usize]>,
) -> Result<Vec<(ScaleChannel, ScaleDescriptor)>> {
    let facet_cell = panel.and_then(facet_cell_from_panel);
    let mut out = Vec::new();
    match slot {
        LayerSlot::Primary => {
            if !desc.payload.primary_present {
                return Err(Error::Data(
                    "ScaleRef addresses removed primary layer slot".into(),
                ));
            }
            // Scientific overlays enter with their own selection and no host panel.
            let selected = facet_cell
                .map(|cell| primary_facet_slots(desc, cell))
                .transpose()?;
            let rows = selected.as_deref().or(rows);
            if let Some(ch) = desc.primary_color_spec() {
                let selected_colors = desc.path_color_rows(rows)?;
                let rows = selected_colors.as_deref().or(rows);
                if let Some(d) = color_channel_to_descriptor(
                    ch,
                    component,
                    desc.continuous_color_scale_spec(),
                    desc.categorical_color_scale_spec(),
                    rows,
                    desc.get_labels(),
                )? {
                    out.push((desc.primary_color_channel(), d));
                }
            } else if let Some(col) = desc.color_col() {
                let concrete = desc.primary_color_channel();
                if let Some(DataColumn::Numeric(nv)) = desc.data_column(col) {
                    if let Some(idx) = component {
                        return Err(Error::Data(
                            format!(
                                "component index {idx} is only valid on a multi-component color scale"
                            )
                            .into(),
                        ));
                    }
                    let scale = desc
                        .continuous_color_scale_spec()
                        .cloned()
                        .unwrap_or_else(default_continuous_scale);
                    out.push((concrete, native_color_descriptor(desc, nv, rows, scale)?));
                }
            } else if let Some(col) = desc.hue_col().or_else(|| desc.group_col()) {
                if let Some(DataColumn::Category(cv)) = desc.data_column(col) {
                    if component.is_none() {
                        let categories = first_seen_keys(cv, rows, desc.get_labels());
                        out.push((
                            default_hue_channel(desc.kind()),
                            ScaleDescriptor::CategoricalColor {
                                categories,
                                scale: desc.categorical_color_scale_spec().cloned(),
                            },
                        ));
                    }
                }
            }

            if let Some((vals, scale)) = desc.point_size_spec() {
                if component.is_none() {
                    let (domain, explicit) = if let Some(explicit_dom) = scale.get_domain() {
                        (Some(explicit_dom), true)
                    } else {
                        (finite_numeric_domain_rows(vals, rows), false)
                    };
                    out.push((
                        ScaleChannel::PointSize,
                        ScaleDescriptor::Size {
                            unit: vals.get_unit().cloned(),
                            domain,
                            explicit,
                            scale: scale.clone(),
                        },
                    ));
                }
            }

            if let Some((vals, scale)) = desc.line_width_spec() {
                if component.is_none() {
                    let (domain, explicit) = if let Some(explicit_dom) = scale.get_domain() {
                        (Some(explicit_dom), true)
                    } else {
                        (finite_numeric_domain_rows(vals, rows), false)
                    };
                    out.push((
                        ScaleChannel::LineWidth,
                        ScaleDescriptor::Width {
                            unit: vals.get_unit().cloned(),
                            domain,
                            explicit,
                            scale: scale.clone(),
                        },
                    ));
                }
            }

            for (ch, target) in [
                (ScaleChannel::PointAlpha, AlphaTarget::Point),
                (ScaleChannel::LineAlpha, AlphaTarget::Line),
                (ScaleChannel::FillAlpha, AlphaTarget::Fill),
            ] {
                if let Some(d) = alpha_descriptor(desc, target, None, rows)? {
                    out.push((ch, d));
                }
            }
        }
        LayerSlot::Added(slot_id) => {
            if let Some(entry) = desc.payload.added_layers.iter().find(|e| e.slot == slot_id) {
                match &entry.content {
                    crate::builder::AddedLayerContent::Scientific(sci) => {
                        let sel = crate::orchestrator::scientific_overlay::build_row_selection(
                            sci, facet_cell, None,
                        )?;
                        let empty: [usize; 0] = [];
                        let child_rows = match &sel {
                            Some(rs) => rs.selected().map(|(slots, _)| slots),
                            None => Some(empty.as_slice()),
                        };
                        return collect_slot_candidates(
                            &sci.source,
                            LayerSlot::Primary,
                            component,
                            None,
                            child_rows,
                        );
                    }
                    crate::builder::AddedLayerContent::Authored(layer) => {
                        let row_mask = layer.row_mask(facet_cell);
                        let mask_indices: Option<Vec<usize>> = row_mask.as_deref().map(|m| {
                            m.iter()
                                .enumerate()
                                .filter_map(|(i, &keep)| keep.then_some(i))
                                .collect()
                        });
                        let child_rows = mask_indices.as_deref();
                        let cont_scale = layer
                            .continuous_color_scale
                            .as_ref()
                            .or_else(|| desc.continuous_color_scale_spec());
                        let cat_scale = layer
                            .categorical_color_scale
                            .as_ref()
                            .or_else(|| desc.categorical_color_scale_spec());
                        if let Some(ch) = layer.point_color.as_ref() {
                            if let Some(d) = color_channel_to_descriptor(
                                ch,
                                component,
                                cont_scale,
                                cat_scale,
                                child_rows,
                                desc.get_labels(),
                            )? {
                                out.push((ScaleChannel::PointColor, d));
                            }
                        } else if let Some(hue) = layer.hue.as_ref() {
                            if component.is_none() {
                                let categories =
                                    first_seen_keys(hue, child_rows, desc.get_labels());
                                out.push((
                                    ScaleChannel::PointColor,
                                    ScaleDescriptor::CategoricalColor {
                                        categories,
                                        scale: cat_scale.cloned(),
                                    },
                                ));
                            }
                        }
                        if let Some((vals, scale)) = layer.point_size.as_ref() {
                            if component.is_none() {
                                let (domain, explicit) =
                                    if let Some(explicit_dom) = scale.get_domain() {
                                        (Some(explicit_dom), true)
                                    } else {
                                        (finite_numeric_domain_rows(vals, child_rows), false)
                                    };
                                out.push((
                                    ScaleChannel::PointSize,
                                    ScaleDescriptor::Size {
                                        unit: vals.get_unit().cloned(),
                                        domain,
                                        explicit,
                                        scale: scale.clone(),
                                    },
                                ));
                            }
                        }
                        if let Some((vals, scale)) = layer.line_width.as_ref() {
                            if component.is_none() {
                                let (domain, explicit) =
                                    if let Some(explicit_dom) = scale.get_domain() {
                                        (Some(explicit_dom), true)
                                    } else {
                                        (finite_numeric_domain_rows(vals, child_rows), false)
                                    };
                                out.push((
                                    ScaleChannel::LineWidth,
                                    ScaleDescriptor::Width {
                                        unit: vals.get_unit().cloned(),
                                        domain,
                                        explicit,
                                        scale: scale.clone(),
                                    },
                                ));
                            }
                        }
                    }
                }
            } else if desc
                .payload
                .point_layer_slots
                .iter()
                .position(|&s| s == slot_id)
                .is_some()
            {
                // Legacy PointLayer carries fixed point styling and no aesthetic data scale.
            } else if let Some(pos) = desc
                .payload
                .bar_point_layer_slots
                .iter()
                .position(|&s| s == slot_id)
            {
                let layer = &desc.payload.bar_point_layers[pos];
                if let Some(series) = layer.series_values() {
                    if component.is_none() {
                        let slots = facet_cell
                            .map(|_| {
                                crate::data::source::collect_source(
                                    layer.route.slots(panel, layer.values().len())?.map(Ok),
                                )
                            })
                            .transpose()?;
                        let categories =
                            first_seen_keys(series, slots.as_deref(), desc.get_labels());
                        out.push((
                            ScaleChannel::PointColor,
                            ScaleDescriptor::CategoricalColor {
                                categories,
                                scale: desc.categorical_color_scale_spec().cloned(),
                            },
                        ));
                    }
                }
            } else {
                return Err(Error::Data(
                    format!("ScaleRef addresses nonexistent layer slot {slot_id}").into(),
                ));
            }
        }
    }
    Ok(out)
}

/// Resolve a participant against the appearance at its actual mount.
pub(crate) fn resolve_mounted_continuous(
    member: &mut ResolvedPlotScale,
    plot: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
) -> Result<()> {
    use crate::builder::AddedLayerContent;

    if !matches!(
        member.descriptor,
        ScaleDescriptor::ContinuousColor { .. } | ScaleDescriptor::ComponentColorFull { .. }
    ) {
        return Ok(());
    }
    let local = plot
        .payload
        .panel_themes
        .get(&member.scoped_key.0)
        .map(|explicit| crate::orchestrator::facets::panel_appearance(plot, theme, Some(explicit)))
        .transpose()?;
    let theme = local.as_ref().unwrap_or(theme);
    let plot = plot.scale_view(&member.scoped_key.0);
    let content = match member.key.0 {
        LayerSlot::Added(slot) => plot
            .added_layers_spec()
            .iter()
            .find(|entry| entry.slot == slot)
            .map(|entry| &entry.content),
        LayerSlot::Primary => None,
    };
    let overlay = if let Some(AddedLayerContent::Scientific(layer)) = content {
        Some(crate::orchestrator::scientific_overlay::resolve_overlay_appearance(layer, theme)?)
    } else {
        None
    };
    let appearance = overlay.as_ref().unwrap_or(theme);
    match &mut member.descriptor {
        ScaleDescriptor::ContinuousColor { scale, .. } => {
            let role = if member.key.1 == ScaleChannel::FillColor {
                crate::theme::ContinuousColorRole::Area
            } else {
                crate::theme::ContinuousColorRole::Point
            };
            *scale = scale.resolved_for(appearance.color_scales(), role)?;
            member.ordered_point_use = match content {
                Some(AddedLayerContent::Scientific(layer)) => {
                    let destination = (!plot.kind().uses_heatmap()
                        && plot.payload.element_overrides.is_empty())
                    .then_some(theme);
                    super::color_plan::native_point_use(
                        scale,
                        &layer.source,
                        appearance,
                        destination,
                    )
                }
                Some(AddedLayerContent::Authored(layer))
                    if scale.resolved_default_role() == Some(role) =>
                {
                    super::color_plan::authored_point_use(scale, plot, layer, Some(theme))
                }
                None if member.key.0 == LayerSlot::Primary => {
                    super::color_plan::native_point_use(scale, plot, theme, Some(theme))
                }
                _ => None,
            };
        }
        ScaleDescriptor::ComponentColorFull { scale, .. } => {
            scale.apply_theme_locks(appearance.color_scales());
        }
        _ => unreachable!("validated numeric color descriptor"),
    }
    Ok(())
}

/// Enumerate active mappings using exactly the same channel descriptors as
/// explicit Plot and Canvas scale groups. Do not materialize a palette here.
pub(crate) fn frame_scales(
    desc: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
) -> Result<Vec<ResolvedPlotScale>> {
    let mut scales = Vec::new();
    let root = crate::layout::PanelPath::root();
    let slots = desc
        .payload
        .primary_present
        .then_some(LayerSlot::Primary)
        .into_iter()
        .chain(
            desc.added_layers_spec()
                .iter()
                .filter(|entry| entry.visible())
                .map(|entry| LayerSlot::Added(entry.slot)),
        )
        .chain(
            desc.payload
                .bar_point_layer_slots
                .iter()
                .copied()
                .map(LayerSlot::Added),
        );
    for slot in slots {
        for (channel, mut descriptor) in collect_slot_candidates(desc, slot, None, None, None)? {
            // Literal NumericFormat text is not measurement metadata.
            if let ScaleDescriptor::CategoricalColor { scale, .. } = &mut descriptor {
                scale.get_or_insert_with(|| {
                    CategoricalColorScale::from_palette(
                        theme.color_scales().get_qualitative().clone(),
                    )
                });
            }
            let mut member = ResolvedPlotScale {
                key: (slot, channel, None),
                scoped_key: (root.clone(), slot, channel, None),
                descriptor,
                ordered_point_use: None,
            };
            resolve_mounted_continuous(&mut member, desc, theme)?;
            scales.push(member);
        }
    }
    Ok(scales)
}

/// Strictly resolve a [`ScaleRef`] against `desc`, normalizing convenience aliases
/// (`Color`, `Size`, `Width`) to their unique concrete channel and validating
/// panel path, layer slot existence, active mapping, and component index.
pub(crate) fn resolve_plot_scale(
    desc: &PlotDescription,
    reference: &ScaleRef,
) -> Result<ResolvedPlotScale> {
    desc.check_panel(reference.panel().steps())?;
    resolve_plot_scale_in_panel(desc, reference.panel(), reference)
}

/// Resolve a [`ScaleRef`] whose panel path has already been reduced to the plot-local
/// panel path (for example after resolving a Canvas ancestor prefix).
pub(crate) fn resolve_plot_scale_in_panel(
    desc: &PlotDescription,
    local_panel: &crate::layout::PanelPath,
    reference: &ScaleRef,
) -> Result<ResolvedPlotScale> {
    let desc = desc.scale_view(local_panel);
    let slot = reference.slot();
    let req_ch = reference.channel();
    let comp = reference.component_index();
    if let Some(idx) = comp {
        if matches!(
            req_ch,
            ScaleChannel::PointSize
                | ScaleChannel::Size
                | ScaleChannel::LineWidth
                | ScaleChannel::Width
                | ScaleChannel::PointAlpha
                | ScaleChannel::LineAlpha
                | ScaleChannel::FillAlpha
        ) {
            return Err(Error::Data(format!(
                "component index {idx} is only valid on a multi-component color scale, not {req_ch:?}"
            ).into()));
        }
    }
    let candidates = collect_slot_candidates(desc, slot, comp, Some(local_panel), None)?;

    let matched: Vec<(ScaleChannel, ScaleDescriptor)> = match req_ch {
        ScaleChannel::Color => candidates
            .into_iter()
            .filter(|(c, _)| {
                matches!(
                    c,
                    ScaleChannel::PointColor
                        | ScaleChannel::LineColor
                        | ScaleChannel::FillColor
                        | ScaleChannel::EdgeColor
                        | ScaleChannel::TextColor
                )
            })
            .collect(),
        ScaleChannel::Size => candidates
            .into_iter()
            .filter(|(c, _)| matches!(c, ScaleChannel::PointSize))
            .collect(),
        ScaleChannel::Width => candidates
            .into_iter()
            .filter(|(c, _)| matches!(c, ScaleChannel::LineWidth))
            .collect(),
        concrete => candidates
            .into_iter()
            .filter(|(c, _)| *c == concrete)
            .collect(),
    };

    match matched.len() {
        0 => Err(Error::Data(
            format!(
                "no active {:?} scale on {:?} at panel {:?}",
                req_ch,
                slot,
                reference.panel()
            )
            .into(),
        )),
        1 => {
            let (concrete, descriptor) = matched.into_iter().next().expect("single match");
            if let Some(idx) = comp {
                if !matches!(descriptor, ScaleDescriptor::ComponentColorSlice { .. }) {
                    return Err(Error::Data(
                        format!(
                            "component index {idx} is only valid on a multi-component color scale, not {}",
                            descriptor.kind_label()
                        )
                        .into(),
                    ));
                }
            }
            Ok(ResolvedPlotScale {
                key: (slot, concrete, comp),
                scoped_key: (local_panel.clone(), slot, concrete, comp),
                descriptor,
                ordered_point_use: None,
            })
        }
        _ => {
            let names: Vec<&str> = matched.iter().map(|(c, _)| c.as_str()).collect();
            Err(Error::Data(
                format!(
                    "ambiguous {:?} scale alias on {:?}; specify an explicit channel from [{}]",
                    req_ch,
                    slot,
                    names.join(", ")
                )
                .into(),
            ))
        }
    }
}

fn translate_domain(
    domain: (f64, f64),
    source: Option<&Unit>,
    target: Option<&Unit>,
) -> Result<(f64, f64)> {
    match (source, target) {
        (Some(from), Some(to)) if !from.same_representation(to) => {
            from.converter_to(to)?.convert_interval(domain)
        }
        _ => Ok(domain),
    }
}

fn check_units(a: Option<&Unit>, b: Option<&Unit>, full: bool, ctx: &str) -> Result<()> {
    let compatible = match (a, b) {
        (None, None) => true,
        (Some(left), Some(right)) if full => left.same_representation(right),
        (Some(left), Some(right)) => left.is_compatible(right),
        _ => false,
    };
    if compatible {
        return Ok(());
    }
    Err(Error::Data(
        format!(
            "{ctx} has conflicting units {:?} and {:?}",
            a.map(Unit::expression),
            b.map(Unit::expression)
        )
        .into(),
    ))
}

pub(crate) fn check_mounted_full_pair_compat(
    left: &ScaleDescriptor,
    right: &ScaleDescriptor,
) -> Result<()> {
    if matches!(
        (left, right),
        (
            ScaleDescriptor::ContinuousColor { .. },
            ScaleDescriptor::ContinuousColor { .. }
        )
    ) {
        // A complete continuous component chooses its mapping only after all
        // of its inherited roles and explicit gradients have been collected.
        check_units(
            left.unit(),
            right.unit(),
            true,
            "full continuous color mapping",
        )
    } else {
        check_full_pair_compat(left, right)
    }
}

pub(crate) fn check_full_pair_compat(a: &ScaleDescriptor, b: &ScaleDescriptor) -> Result<()> {
    check_units(a.unit(), b.unit(), true, "full scale_group")?;
    match (a, b) {
        (ScaleDescriptor::Size { scale: sa, .. }, ScaleDescriptor::Size { scale: sb, .. }) => {
            if sa.mode() != sb.mode() {
                return Err(Error::Data(
                    format!(
                        "full scale_group cannot merge incompatible SizeScale modes {:?} and {:?}; use ScaleShare::Domain",
                        sa.mode(),
                        sb.mode()
                    )
                    .into(),
                ));
            }
            if !pair_numeric_eq(sa.radius_range(), sb.radius_range()) {
                return Err(Error::Data(
                    format!(
                        "full scale_group cannot merge SizeScale radius ranges {:?} and {:?}; use ScaleShare::Domain",
                        sa.radius_range(),
                        sb.radius_range()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        (ScaleDescriptor::Width { scale: wa, .. }, ScaleDescriptor::Width { scale: wb, .. }) => {
            if !pair_numeric_eq(wa.width_range(), wb.width_range()) {
                return Err(Error::Data(
                    format!(
                        "full scale_group cannot merge WidthScale ranges {:?} and {:?}; use ScaleShare::Domain",
                        wa.width_range(),
                        wb.width_range()
                    )
                    .into(),
                ));
            }
            Ok(())
        }
        (
            ScaleDescriptor::ContinuousColor { scale: sa, .. },
            ScaleDescriptor::ContinuousColor { scale: sb, .. },
        ) => super::color_plan::check_declarations(sa, sb),
        (
            ScaleDescriptor::CategoricalColor { scale: sa, .. },
            ScaleDescriptor::CategoricalColor { scale: sb, .. },
        ) => {
            if let (Some(ca), Some(cb)) = (sa, sb) {
                if ca != cb {
                    return Err(Error::Data(
                        "full scale_group requires compatible categorical color scales".into(),
                    ));
                }
            }
            Ok(())
        }
        (
            ScaleDescriptor::ComponentColorFull {
                scale: sa,
                units: ua,
                ..
            },
            ScaleDescriptor::ComponentColorFull {
                scale: sb,
                units: ub,
                ..
            },
        ) => {
            if sa.arity() != sb.arity() {
                return Err(Error::Data(
                    format!(
                        "full scale_group cannot merge multi-component color scales of arity {} and {}",
                        sa.arity(),
                        sb.arity()
                    )
                    .into(),
                ));
            }
            for (i, (u0, u1)) in ua.iter().zip(ub.iter()).enumerate() {
                check_units(
                    u0.as_ref(),
                    u1.as_ref(),
                    true,
                    &format!("full scale_group component {i}"),
                )?;
            }
            if sa.without_domains() != sb.without_domains() {
                return Err(Error::Data(
                    "full scale_group requires identical multi-component color scale definitions (kind, LUT/scales, sampling, space, shape, outside, missing, normalizations)"
                        .into(),
                ));
            }
            Ok(())
        }
        (
            ScaleDescriptor::ComponentColorSlice {
                normalization: na, ..
            },
            ScaleDescriptor::ComponentColorSlice {
                normalization: nb, ..
            },
        ) => {
            if na != nb {
                return Err(Error::Data(
                    "full scale_group across color scale components requires identical normalizations; use ScaleShare::Domain"
                        .into(),
                ));
            }
            Ok(())
        }
        (
            ScaleDescriptor::Alpha {
                semantics: sema,
                values: left,
                ..
            },
            ScaleDescriptor::Alpha {
                semantics: semb,
                values: right,
                ..
            },
        ) => {
            // Equal endpoints in the display unit do not imply equal
            // interpolation (e.g. linear in mW versus linear in dBm).
            if sema != semb
                || left.get_mapping() != right.get_mapping()
                || left.examples() != right.examples()
            {
                return Err(Error::Data(
                    "full scale_group requires identical alpha mapping declarations".into(),
                ));
            }
            Ok(())
        }
        _ => Err(Error::Data(
            format!(
                "full scale_group cannot merge {} with {}; use ScaleShare::Domain",
                a.kind_label(),
                b.kind_label()
            )
            .into(),
        )),
    }
}

fn check_domain_pair_compat(a: &ScaleDescriptor, b: &ScaleDescriptor) -> Result<()> {
    match (a, b) {
        (ScaleDescriptor::CategoricalColor { .. }, ScaleDescriptor::CategoricalColor { .. }) => {
            Ok(())
        }
        (ScaleDescriptor::CategoricalColor { .. }, other)
        | (other, ScaleDescriptor::CategoricalColor { .. }) => Err(Error::Data(
            format!(
                "scale_group cannot share domain between categorical color and {}",
                other.kind_label()
            )
            .into(),
        )),
        (
            ScaleDescriptor::ComponentColorFull {
                scale: sa,
                units: ua,
                ..
            },
            ScaleDescriptor::ComponentColorFull {
                scale: sb,
                units: ub,
                ..
            },
        ) => {
            if sa.arity() != sb.arity() {
                return Err(Error::Data(
                    format!(
                        "domain scale_group cannot merge multi-component color scales of arity {} and {}",
                        sa.arity(),
                        sb.arity()
                    )
                    .into(),
                ));
            }
            for (i, (u0, u1)) in ua.iter().zip(ub.iter()).enumerate() {
                check_units(
                    u0.as_ref(),
                    u1.as_ref(),
                    false,
                    &format!("scale_group component {i}"),
                )?;
            }
            Ok(())
        }
        (ScaleDescriptor::ComponentColorFull { .. }, other)
        | (other, ScaleDescriptor::ComponentColorFull { .. }) => Err(Error::Data(
            format!(
                "scale_group cannot merge whole multi-component color scale with {}; address an explicit component with ScaleRef::component(index)",
                other.kind_label()
            )
            .into(),
        )),
        _ => {
            check_units(a.unit(), b.unit(), false, "scale_group")?;
            Ok(())
        }
    }
}

/// Union-find helper for transitive overlapping scale groups.
pub(crate) struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    pub(crate) fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    pub(crate) fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    pub(crate) fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CategoricalFullMember {
    occurrence: usize,
    scoped_key: ScopedScaleKey,
    explicit_scale: Option<CategoricalColorScale>,
}

#[derive(Debug, Clone)]
pub(crate) struct CategoricalFullGroup {
    representative: usize,
    members: Vec<CategoricalFullMember>,
    union_len: usize,
    selected: Option<std::sync::Arc<CategoricalColorScale>>,
    auxiliary_cue: bool,
}

pub(crate) struct CategoricalMount<'a> {
    pub(crate) plot: &'a PlotDescription,
    pub(crate) theme: &'a crate::theme::ResolvedTheme,
    pub(crate) shared_guide_theme: Option<&'a crate::theme::ResolvedTheme>,
    pub(crate) guide_hidden: bool,
}

/// Trained outputs across one or more plots (indexed by plot occurrence id, `0` for standalone `Plot`).
#[derive(Debug, Default)]
pub(crate) struct ReconciledScales {
    pub(crate) numeric_domains: HashMap<usize, HashMap<ScopedScaleKey, (f64, f64)>>,
    pub(crate) categorical_orders:
        HashMap<usize, HashMap<ScopedScaleKey, std::sync::Arc<Vec<crate::data::RawKey>>>>,
    pub(crate) full_groups: HashMap<usize, HashMap<ScopedScaleKey, usize>>,
    pub(crate) categorical_full_groups: HashMap<usize, CategoricalFullGroup>,
    pub(crate) continuous_scales:
        HashMap<usize, HashMap<ScopedScaleKey, std::sync::Arc<ContinuousColorScale>>>,
}

fn insert_panel_value<K, V>(
    map: &mut HashMap<usize, HashMap<K, V>>,
    panel_idx: usize,
    key: K,
    value: V,
) -> Result<()>
where
    K: Eq + std::hash::Hash,
{
    crate::operation::check()?;
    if !map.contains_key(&panel_idx) {
        map.try_reserve(1).map_err(|error| {
            Error::Render(format!("shared scale panel map reservation: {error}").into())
        })?;
    }
    let entries = map.entry(panel_idx).or_default();
    entries.try_reserve(1).map_err(|error| {
        Error::Render(format!("shared scale entry map reservation: {error}").into())
    })?;
    entries.insert(key, value);
    Ok(())
}

impl ReconciledScales {
    pub(crate) fn numeric_domain(
        &self,
        panel_idx: usize,
        key: &ScopedScaleKey,
    ) -> Option<(f64, f64)> {
        self.numeric_domains.get(&panel_idx)?.get(key).copied()
    }

    pub(crate) fn categorical_full_scale(
        &self,
        group: usize,
    ) -> Option<&std::sync::Arc<CategoricalColorScale>> {
        self.categorical_full_groups.get(&group)?.selected.as_ref()
    }

    pub(crate) fn categorical_full_auxiliary_cue(&self, group: usize) -> bool {
        self.categorical_full_groups
            .get(&group)
            .is_some_and(|group| group.auxiliary_cue)
    }

    pub(crate) fn resolve_categorical_defaults<'a, F>(
        &mut self,
        mut mount_for: F,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<()>
    where
        F: FnMut(usize) -> Option<CategoricalMount<'a>>,
    {
        for group in self.categorical_full_groups.values_mut() {
            crate::operation::check()?;
            resolve_categorical_full_group(group, &mut mount_for, operation)?;
        }
        Ok(())
    }
}

/// Validate all declared [`ScaleGroup`]s and train final shared numeric domains / categorical
/// category unions transitively across overlapping groups. Pure/atomic: mutates nothing on error.
pub(crate) fn reconcile_scale_groups<F>(
    groups: &[ScaleGroup],
    mut resolve: F,
) -> Result<ReconciledScales>
where
    F: FnMut(&ScaleRef) -> Result<(usize, ResolvedPlotScale)>,
{
    let mut pre = Vec::with_capacity(groups.len());
    for group in groups {
        if group.members.len() < 2 {
            return Err(Error::Data(
                "scale_group requires at least two ScaleRef members".into(),
            ));
        }
        let mut members = Vec::with_capacity(group.members.len());
        for m in &group.members {
            members.push((m.clone(), resolve(m)?));
        }
        pre.push((group.share, members));
    }
    reconcile_resolved_groups(pre)
}

pub(crate) type ResolvedScaleGroup = (ScaleShare, Vec<(ScaleRef, (usize, ResolvedPlotScale))>);

pub(crate) fn reconcile_resolved_groups(
    groups: Vec<ResolvedScaleGroup>,
) -> Result<ReconciledScales> {
    reconcile_groups(groups, Vec::new(), false)
}

/// Reconcile mounted mappings after their theme defaults are known. Native
/// guide members enter both graphs, alongside explicit and cross-frame groups.
pub(crate) fn reconcile_mounted_groups(
    groups: Vec<ResolvedScaleGroup>,
    guides: Vec<ResolvedScaleGroup>,
) -> Result<ReconciledScales> {
    reconcile_groups(groups, guides, true)
}

type GlobalKey = (usize, ScopedScaleKey);
mod color_range;

fn reconcile_groups(
    groups: Vec<ResolvedScaleGroup>,
    guides: Vec<ResolvedScaleGroup>,
    mounted: bool,
) -> Result<ReconciledScales> {
    let mut training = HashMap::new();
    let mut guide_edges = Vec::new();
    let mut node_index: HashMap<GlobalKey, usize> = HashMap::new();
    let mut node_keys: Vec<GlobalKey> = Vec::new();
    let mut node_descs: Vec<ScaleDescriptor> = Vec::new();
    let mut scalar_edges: Vec<(usize, usize)> = Vec::new();
    let mut cat_edges: Vec<(usize, usize)> = Vec::new();
    let mut full_key_index: HashMap<GlobalKey, usize> = HashMap::new();
    let mut full_keys: Vec<GlobalKey> = Vec::new();
    let mut full_edges: Vec<(usize, usize)> = Vec::new();
    let mut continuous = HashMap::new();
    let mut guide_keys = HashSet::new();

    let mut intern_full = |gkey: GlobalKey| -> usize {
        if let Some(&idx) = full_key_index.get(&gkey) {
            idx
        } else {
            let idx = full_keys.len();
            full_key_index.insert(gkey.clone(), idx);
            full_keys.push(gkey);
            idx
        }
    };

    let mut intern = |gkey: GlobalKey, desc: ScaleDescriptor| -> usize {
        if let Some(&idx) = node_index.get(&gkey) {
            idx
        } else {
            let idx = node_keys.len();
            node_index.insert(gkey.clone(), idx);
            node_keys.push(gkey);
            node_descs.push(desc);
            idx
        }
    };

    let mut scalar_key_index: HashMap<GlobalKey, usize> = HashMap::new();
    let mut scalar_keys: Vec<GlobalKey> = Vec::new();
    let mut scalar_vals: Vec<Option<((f64, f64), bool)>> = Vec::new();
    let mut scalar_units: Vec<Option<Unit>> = Vec::new();
    let mut intern_scalar =
        |gkey: GlobalKey, dom: Option<((f64, f64), bool)>, unit: Option<Unit>| -> Result<usize> {
            if let Some(&idx) = scalar_key_index.get(&gkey) {
                check_units(
                    scalar_units[idx].as_ref(),
                    unit.as_ref(),
                    true,
                    "scale_group",
                )?;
                return Ok(idx);
            }
            let idx = scalar_keys.len();
            scalar_key_index.insert(gkey.clone(), idx);
            scalar_keys.push(gkey);
            scalar_vals.push(dom);
            scalar_units.push(unit);
            Ok(idx)
        };

    for (guide, (share, raw_members)) in groups
        .into_iter()
        .map(|group| (false, group))
        .chain(guides.into_iter().map(|group| (true, group)))
    {
        if raw_members.len() < if guide { 1 } else { 2 } {
            return Err(Error::Data(
                "scale_group requires at least two ScaleRef members".into(),
            ));
        }
        let mut resolved_members: Vec<(GlobalKey, ScaleDescriptor)> =
            Vec::with_capacity(raw_members.len());
        let mut seen_in_group: HashSet<GlobalKey> = HashSet::with_capacity(raw_members.len());
        for (m, (panel_idx, res)) in raw_members {
            crate::operation::check()?;
            let gkey = (panel_idx, res.scoped_key);
            if !seen_in_group.insert(gkey.clone()) {
                return Err(Error::Data(
                    format!("scale_group repeats resolved member {m:?}").into(),
                ));
            }
            if guide {
                guide_keys.insert(gkey.clone());
            }
            if let ScaleDescriptor::ContinuousColor {
                scale,
                observations,
                ..
            } = &res.descriptor
            {
                // A guide-only member is a singleton until the guide edges
                // are joined. Its local domain must still be validated.
                training
                    .entry(gkey.clone())
                    .or_insert_with(|| (scale.clone(), observations.clone()));
                if mounted || (share == ScaleShare::Full && scale.has_gradient()) {
                    continuous
                        .entry(gkey.clone())
                        .or_insert_with(|| (scale.clone(), res.ordered_point_use));
                }
            }
            resolved_members.push((gkey, res.descriptor));
        }
        // Fixed definitions agree pair-wise; mapping choices and optional
        // constraints are also checked over their complete connected classes.
        let (first, canonical) = &resolved_members[0];
        for (key, member) in resolved_members.iter().skip(1) {
            crate::operation::check()?;
            match share {
                ScaleShare::Full if mounted => check_mounted_full_pair_compat(canonical, member),
                ScaleShare::Full => check_full_pair_compat(canonical, member),
                ScaleShare::Domain => check_domain_pair_compat(canonical, member),
            }
            .map_err(|e| e.with_prefix(&format!("scale_group {first:?} and {key:?}")))?;
        }
        if share == ScaleShare::Full {
            let fa = intern_full(resolved_members[0].0.clone());
            for (gk, _) in resolved_members.iter().skip(1) {
                let fb = intern_full(gk.clone());
                full_edges.push((fa, fb));
            }
        }
        let first_key = resolved_members[0].0.clone();
        let first_desc = resolved_members[0].1.clone();
        match &first_desc {
            ScaleDescriptor::CategoricalColor { .. } => {
                let a = intern(first_key, first_desc);
                for (gk, d) in resolved_members.into_iter().skip(1) {
                    let b = intern(gk, d);
                    cat_edges.push((a, b));
                }
            }
            ScaleDescriptor::ComponentColorFull {
                domains: d0,
                explicits: e0,
                units: u0,
                ..
            } => {
                let arity = d0.len();
                let mut first_nodes = Vec::with_capacity(arity);
                for i in 0..arity {
                    let ck = (
                        first_key.0,
                        (
                            first_key.1 .0.clone(),
                            first_key.1 .1,
                            first_key.1 .2,
                            Some(i),
                        ),
                    );
                    first_nodes.push(intern_scalar(ck, d0[i].map(|d| (d, e0[i])), u0[i].clone())?);
                }
                for (gk, d) in resolved_members.into_iter().skip(1) {
                    if let ScaleDescriptor::ComponentColorFull {
                        domains,
                        explicits,
                        units,
                        ..
                    } = d
                    {
                        for i in 0..arity {
                            let ck = (gk.0, (gk.1 .0.clone(), gk.1 .1, gk.1 .2, Some(i)));
                            let bn = intern_scalar(
                                ck,
                                domains[i].map(|dom| (dom, explicits[i])),
                                units[i].clone(),
                            )?;
                            scalar_edges.push((first_nodes[i], bn));
                            if share == ScaleShare::Full {
                                let fc0 = intern_full((
                                    first_key.0,
                                    (
                                        first_key.1 .0.clone(),
                                        first_key.1 .1,
                                        first_key.1 .2,
                                        Some(i),
                                    ),
                                ));
                                let fcb = intern_full((
                                    gk.0,
                                    (gk.1 .0.clone(), gk.1 .1, gk.1 .2, Some(i)),
                                ));
                                full_edges.push((fc0, fcb));
                            }
                        }
                    }
                }
            }
            _ => {
                let a = intern_scalar(
                    first_key,
                    first_desc.scalar_domain(),
                    first_desc.unit().cloned(),
                )?;
                for (gk, d) in resolved_members.into_iter().skip(1) {
                    let b = intern_scalar(gk, d.scalar_domain(), d.unit().cloned())?;
                    if guide {
                        guide_edges.push((a, b));
                    } else {
                        scalar_edges.push((a, b));
                    }
                }
            }
        }
    }

    // A parent-scope declaration applies to its row partitions. Connect
    // those concrete colorbar sources to that declaration even though the
    // guide also addresses them individually (e.g. a scoped facet reference).
    for (index, key) in scalar_keys.iter().enumerate() {
        if key.1 .0.steps().is_empty() || !guide_keys.contains(key) {
            continue;
        }
        let parent = (
            key.0,
            (
                crate::layout::PanelPath::root(),
                key.1 .1,
                key.1 .2,
                key.1 .3,
            ),
        );
        if let Some(&parent_index) = scalar_key_index.get(&parent) {
            guide_edges.push((parent_index, index));
            if let (Some(&parent_full), Some(&facet_full)) =
                (full_key_index.get(&parent), full_key_index.get(key))
            {
                check_units(
                    scalar_units[parent_index].as_ref(),
                    scalar_units[index].as_ref(),
                    true,
                    "full continuous color mapping",
                )?;
                full_edges.push((parent_full, facet_full));
            }
        }
    }

    let mut out = ReconciledScales::default();

    if !full_keys.is_empty() {
        let mut dsu = DisjointSet::new(full_keys.len());
        for &(a, b) in &full_edges {
            crate::operation::check()?;
            dsu.union(a, b);
        }
        let mut categorical_groups: HashMap<usize, CategoricalFullGroup> = HashMap::new();
        for (i, gkey) in full_keys.iter().enumerate() {
            crate::operation::check()?;
            let Some(&node_idx) = node_index.get(gkey) else {
                continue;
            };
            let ScaleDescriptor::CategoricalColor { scale, .. } = &node_descs[node_idx] else {
                continue;
            };
            let root = dsu.find(i);
            if !categorical_groups.contains_key(&root) {
                categorical_groups.try_reserve(1).map_err(|error| {
                    Error::Render(
                        format!("shared scale categorical map reservation: {error}").into(),
                    )
                })?;
                categorical_groups.insert(
                    root,
                    CategoricalFullGroup {
                        representative: gkey.0,
                        members: Vec::new(),
                        union_len: 0,
                        selected: None,
                        auxiliary_cue: false,
                    },
                );
            }
            let group = categorical_groups.get_mut(&root).expect("inserted group");
            crate::layout::fit::reserve_growth(
                &mut group.members,
                1,
                "categorical full group members",
            )?;
            group.members.push(CategoricalFullMember {
                occurrence: gkey.0,
                scoped_key: gkey.1.clone(),
                explicit_scale: scale.clone(),
            });
            if let Some(scale) = scale {
                if let Some(previous) = &group.selected {
                    if previous.as_ref() != scale {
                        return Err(Error::Data(
                            "full scale_group requires compatible categorical color scales".into(),
                        ));
                    }
                } else {
                    group.selected = Some(std::sync::Arc::new(scale.clone()));
                }
            }
        }
        out.categorical_full_groups = categorical_groups;
        let mut mappings = HashMap::<usize, super::color_plan::ContinuousMapping>::new();
        if mounted {
            for (i, key) in full_keys.iter().enumerate() {
                if let Some((scale, point_use)) = continuous.get(key) {
                    mappings
                        .entry(dsu.find(i))
                        .or_default()
                        .include(scale, *point_use)?;
                }
            }
        } else {
            let mut declared = HashMap::new();
            for (i, key) in full_keys.iter().enumerate() {
                crate::operation::check()?;
                if let Some((scale, _)) = continuous.remove(key) {
                    // An inherited member can connect two explicit declarations.
                    // Validate the known gradients even through that bridge.
                    let group = dsu.find(i);
                    if let Some(previous) = declared.get(&group) {
                        super::color_plan::check_declarations(previous, &scale)?;
                    } else {
                        declared.insert(group, scale);
                    }
                }
            }
        }
        let selected = mappings
            .into_iter()
            .map(|(id, mapping)| Ok((id, mapping.finish()?)))
            .collect::<Result<HashMap<_, _>>>()?;
        for (i, gkey) in full_keys.into_iter().enumerate() {
            crate::operation::check()?;
            let group = dsu.find(i);
            if let Some(scale) = selected.get(&group) {
                continuous
                    .get_mut(&gkey)
                    .expect("continuous Full member")
                    .0
                    .use_mapping(scale);
            }
            insert_panel_value(&mut out.full_groups, gkey.0, gkey.1, group)?;
        }
    }

    // Train scalar connected components.
    if !scalar_keys.is_empty() {
        let mut dsu = DisjointSet::new(scalar_keys.len());
        for &(a, b) in &scalar_edges {
            dsu.union(a, b);
        }
        // A guide-only relationship must still check the envelope of each
        // trained domain. It must never add observations to a quantile group.
        color_range::train(
            &mut dsu,
            &scalar_keys,
            &scalar_units,
            &mut scalar_vals,
            &training,
        )?;
        for (a, b) in guide_edges {
            dsu.union(a, b);
        }
        let mut buckets: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..scalar_keys.len() {
            buckets.entry(dsu.find(i)).or_default().push(i);
        }
        for members in buckets.values() {
            let mut explicit_dom: Option<(usize, (f64, f64))> = None;
            let mut auto_union: Option<(f64, f64)> = None;
            let mut guide_automatic: Option<(f64, f64)> = None;
            let reference = members
                .iter()
                .filter_map(|&idx| scalar_units[idx].as_ref())
                .min_by_key(|u| u.expression());
            for &idx in members {
                crate::operation::check()?;
                let unit = scalar_units[idx].as_ref();
                check_units(unit, reference, false, "scale_group")?;
                if let Some((dom, is_explicit)) = scalar_vals[idx] {
                    let dom = translate_domain(dom, unit, reference)?;
                    if is_explicit {
                        if let Some((prior, prev)) = explicit_dom {
                            if !pair_numeric_eq(prev, dom) {
                                return Err(Error::Data(
                                    format!(
                                        "scale_group members {:?} and {:?} declare conflicting explicit domains ({}, {}) and ({}, {})",
                                        scalar_keys[prior],scalar_keys[idx], prev.0, prev.1, dom.0, dom.1
                                    )
                                    .into(),
                                ));
                            }
                        }
                        explicit_dom = Some((idx, dom));
                    }
                    if !is_explicit && guide_keys.contains(&scalar_keys[idx]) {
                        guide_automatic = Some(
                            guide_automatic.map_or(dom, |acc| (acc.0.min(dom.0), acc.1.max(dom.1))),
                        );
                    }
                    auto_union =
                        Some(auto_union.map_or(dom, |acc| (acc.0.min(dom.0), acc.1.max(dom.1))));
                }
            }
            if let (Some((_, exact)), Some(automatic)) = (explicit_dom, guide_automatic) {
                if automatic.0 < exact.0 || automatic.1 > exact.1 {
                    return Err(Error::Data(
                        "shared continuous guide exact domain excludes an automatic contributor"
                            .into(),
                    ));
                }
            }
            if let Some(resolved) = explicit_dom.map(|(_, d)| d).or(auto_union) {
                for &idx in members {
                    crate::operation::check()?;
                    let gkey = scalar_keys[idx].clone();
                    let local = translate_domain(resolved, reference, scalar_units[idx].as_ref())?;
                    if let Some((scale, _)) = continuous.get(&gkey) {
                        crate::theme::ContinuousColors::selected(local, scale)?;
                    }
                    insert_panel_value(&mut out.numeric_domains, gkey.0, gkey.1, local)?;
                }
            }
        }
    }

    for ((occurrence, key), (scale, _)) in continuous {
        if out
            .full_groups
            .get(&occurrence)
            .is_some_and(|groups| groups.contains_key(&key))
        {
            insert_panel_value(
                &mut out.continuous_scales,
                occurrence,
                key,
                std::sync::Arc::new(scale),
            )?;
        }
    }

    // Train categorical connected components (stable declaration/first-seen RawKey union).
    if !node_keys.is_empty() {
        let mut dsu = DisjointSet::new(node_keys.len());
        for &(a, b) in &cat_edges {
            crate::operation::check()?;
            dsu.union(a, b);
        }
        let mut buckets: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..node_keys.len() {
            crate::operation::check()?;
            let root = dsu.find(i);
            if let Some(members) = buckets.get_mut(&root) {
                crate::layout::fit::reserve_growth(members, 1, "categorical scale domain members")?;
                members.push(i);
            } else {
                buckets.try_reserve(1).map_err(|error| {
                    Error::Render(format!("categorical scale domain buckets: {error}").into())
                })?;
                let mut members = Vec::new();
                crate::layout::fit::reserve_growth(
                    &mut members,
                    1,
                    "categorical scale domain members",
                )?;
                members.push(i);
                buckets.insert(root, members);
            }
        }
        for members in buckets.values() {
            let mut union_order: Vec<crate::data::RawKey> = Vec::new();
            let mut seen: HashSet<&crate::data::RawKey> = HashSet::new();
            for &idx in members {
                crate::operation::check()?;
                if let ScaleDescriptor::CategoricalColor { categories, .. } = &node_descs[idx] {
                    for cat in categories {
                        crate::operation::check()?;
                        seen.try_reserve(1).map_err(|error| {
                            Error::Render(
                                format!("categorical scale seen keys reservation: {error}").into(),
                            )
                        })?;
                        if seen.insert(cat) {
                            crate::layout::fit::reserve_growth(
                                &mut union_order,
                                1,
                                "categorical scale union order",
                            )?;
                            union_order.push(cat.clone());
                        }
                    }
                }
            }
            let shared_order = crate::data::source::source_arc(union_order)?;
            let order_len = shared_order.len();
            for &idx in members {
                crate::operation::check()?;
                let gkey = node_keys[idx].clone();
                if let Some(&gid) = out
                    .full_groups
                    .get(&gkey.0)
                    .and_then(|groups| groups.get(&gkey.1))
                {
                    if let Some(group) = out.categorical_full_groups.get_mut(&gid) {
                        group.union_len = group.union_len.max(order_len);
                    }
                }
                insert_panel_value(
                    &mut out.categorical_orders,
                    gkey.0,
                    gkey.1,
                    std::sync::Arc::clone(&shared_order),
                )?;
            }
        }
    }

    Ok(out)
}

fn resolve_member_layer_appearance(
    plot: &PlotDescription,
    slot: LayerSlot,
    host_theme: &crate::theme::ResolvedTheme,
) -> Result<Option<crate::theme::ResolvedTheme>> {
    use crate::builder::AddedLayerContent;

    match slot {
        LayerSlot::Primary => Ok(None),
        LayerSlot::Added(slot_id) => {
            let Some(entry) = plot
                .added_layers_spec()
                .iter()
                .find(|entry| entry.slot == slot_id)
            else {
                return Ok(None);
            };
            match &entry.content {
                AddedLayerContent::Scientific(sci) => Ok(Some(
                    crate::orchestrator::scientific_overlay::resolve_overlay_appearance(
                        sci, host_theme,
                    )?,
                )),
                AddedLayerContent::Authored(_) => Ok(None),
            }
        }
    }
}

fn collect_member_host_themes(
    plot: &PlotDescription,
    panel_path: &crate::layout::PanelPath,
    base_theme: &crate::theme::ResolvedTheme,
) -> Result<Vec<(crate::layout::PanelPath, crate::theme::ResolvedTheme)>> {
    if !panel_path.steps().is_empty()
        || !plot.has_facets()
        || plot.payload.panel_themes.entries().is_empty()
    {
        let resolved = plot
            .payload
            .panel_themes
            .get(panel_path)
            .map(|explicit| {
                crate::orchestrator::facets::panel_appearance(plot, base_theme, Some(explicit))
            })
            .transpose()?
            .unwrap_or_else(|| base_theme.clone());
        return Ok(vec![(panel_path.clone(), resolved)]);
    }
    let mut out = Vec::new();
    crate::orchestrator::facets::visit_frame_rows(plot, |_, cell| {
        let path = crate::layout::PanelPath::root().facet(cell.clone());
        let resolved = plot
            .payload
            .panel_themes
            .get(&path)
            .map(|explicit| {
                crate::orchestrator::facets::panel_appearance(plot, base_theme, Some(explicit))
            })
            .transpose()?
            .unwrap_or_else(|| base_theme.clone());
        crate::data::source::reserve_source(&mut out, 1)?;
        out.push((path, resolved));
        Ok(())
    })?;
    if out.is_empty() {
        out.push((panel_path.clone(), base_theme.clone()));
    }
    Ok(out)
}

fn resolve_categorical_full_group<'a, F>(
    group: &mut CategoricalFullGroup,
    mount_for: &mut F,
    operation: &crate::font::canonical::OperationContext,
) -> Result<()>
where
    F: FnMut(usize) -> Option<CategoricalMount<'a>>,
{
    let mut locked: Option<CategoricalColorScale> = group.selected.as_deref().cloned();
    let mut representative_palette: Option<crate::theme::QualitativePalette> = None;
    let mut common_palette: Option<crate::theme::QualitativePalette> = None;
    let mut palettes_compatible = true;
    let mut all_conditions_eligible = true;
    let mut conditions = Vec::new();

    for member in &group.members {
        crate::operation::check()?;
        let Some(mount) = mount_for(member.occurrence) else {
            all_conditions_eligible = false;
            continue;
        };
        let host_themes =
            collect_member_host_themes(mount.plot, &member.scoped_key.0, mount.theme)?;
        for (panel_path, host_theme) in host_themes {
            let scoped_plot = mount.plot.scale_view(&panel_path);
            let overlay_theme =
                resolve_member_layer_appearance(scoped_plot, member.scoped_key.1, &host_theme)?;
            let appearance = overlay_theme.as_ref().unwrap_or(&host_theme);
            let palette = appearance.color_scales().get_qualitative();
            if member.occurrence == group.representative && representative_palette.is_none() {
                representative_palette = Some(palette.clone());
            }

            let member_constraint = if let Some(explicit) = &member.explicit_scale {
                Some(explicit.clone())
            } else if appearance.color_scales().origins.qualitative.is_none() {
                Some(CategoricalColorScale::from_palette(palette.clone()))
            } else {
                None
            };
            if let Some(constraint) = member_constraint {
                if let Some(previous) = &locked {
                    if previous != &constraint {
                        return Err(Error::Data(
                            "full scale_group requires compatible categorical color scales".into(),
                        ));
                    }
                } else {
                    locked = Some(constraint);
                }
                continue;
            }

            if let Some(common) = &common_palette {
                if common != palette {
                    palettes_compatible = false;
                }
            } else {
                common_palette = Some(palette.clone());
            }

            if !all_conditions_eligible {
                continue;
            }
            let shared_guide_theme = mount.shared_guide_theme.or_else(|| {
                (mount.plot.has_facets() && member.scoped_key.0.steps().is_empty())
                    .then_some(mount.theme)
            });
            if let Some(sample) = crate::orchestrator::registration::member_categorical_conditions(
                scoped_plot,
                member.scoped_key.1,
                member.scoped_key.2,
                &host_theme,
                appearance,
                shared_guide_theme,
                mount.guide_hidden,
                false,
            ) {
                crate::data::source::reserve_source(&mut conditions, 1)?;
                conditions.push(sample);
            } else {
                all_conditions_eligible = false;
            }
        }
    }

    if let Some(scale) = locked {
        group.selected = Some(std::sync::Arc::new(scale));
        group.auxiliary_cue = false;
        return Ok(());
    }

    if operation.frame.is_none()
        && group.union_len > 0
        && palettes_compatible
        && all_conditions_eligible
        && !conditions.is_empty()
    {
        if let Some(palette) = common_palette
            .as_ref()
            .filter(|p| p.capacity() == crate::theme::PaletteCapacity::Extendable)
        {
            let (scale, auxiliary_cue) = crate::theme::select_automatic_categorical_scale(
                palette,
                group.union_len,
                &conditions,
                operation,
            )?;
            group.selected = Some(std::sync::Arc::new(scale));
            group.auxiliary_cue = auxiliary_cue;
            return Ok(());
        }
    }

    if let Some(palette) = representative_palette.or(common_palette) {
        group.selected = Some(std::sync::Arc::new(CategoricalColorScale::from_palette(
            palette,
        )));
    }
    group.auxiliary_cue = false;
    Ok(())
}

/// Reconcile and reinstall all intra-plot `scale_groups` on `desc` atomically.
pub(crate) fn refresh_plot_scale_groups(desc: &mut PlotDescription) -> Result<()> {
    if !desc.scale_groups_spec().is_empty() {
        if let Some(measured) = desc.measured_scale_copy()? {
            desc.payload_mut()
                .shared_channel_domains
                .clone_from(&measured.payload.shared_channel_domains);
            return Ok(());
        }
    }
    refresh_prepared_groups(desc)
}

pub(crate) fn refresh_prepared_groups(desc: &mut PlotDescription) -> Result<()> {
    if desc.payload.scale_groups.is_empty() {
        if !desc.payload.shared_channel_domains.is_empty() {
            desc.payload_mut().shared_channel_domains.clear();
        }
        return Ok(());
    }
    let reconciled = reconcile_scale_groups(&desc.payload.scale_groups, |sref| {
        resolve_plot_scale(desc, sref).map(|r| (0, r))
    })?;
    let payload = desc.payload_mut();
    payload.shared_channel_domains.clear();
    for entries in reconciled.numeric_domains.into_values() {
        for ((panel, slot, ch, comp), dom) in entries {
            if panel.steps().is_empty() {
                payload.shared_channel_domains.insert((slot, ch, comp), dom);
            }
        }
    }
    Ok(())
}

/// Validate that two primary axis declarations are compatible for `RangeShare::Ticks`.
pub(crate) fn validate_primary_ticks_compatible(
    axis_label: &str,
    a: &AuthoredAxisSpec,
    b: &AuthoredAxisSpec,
    zone_a: Option<&crate::data::TimeZone>,
    zone_b: Option<&crate::data::TimeZone>,
) -> Result<()> {
    if a.scale != b.scale {
        return Err(Error::Data(
            format!(
                "canvas {axis_label}-range group with mode='ticks' requires identical axis scales"
            )
            .into(),
        ));
    }
    if a.breaks != b.breaks {
        return Err(Error::Data(
            format!("canvas {axis_label}-range group with mode='ticks' requires identical breaks")
                .into(),
        ));
    }
    if a.reversed != b.reversed {
        return Err(Error::Data(
            format!(
                "canvas {axis_label}-range group with mode='ticks' requires identical direction"
            )
            .into(),
        ));
    }
    if zone_a != zone_b {
        return Err(Error::Data(
            format!(
                "canvas {axis_label}-range group with mode='ticks' requires matching temporal display zones ({zone_a:?} vs {zone_b:?})"
            )
            .into(),
        ));
    }
    Ok(())
}

/// Validate that two secondary axes are compatible for `Domain` or `Ticks` sharing.
pub(crate) fn validate_secondary_axes_compatible(
    a: &SecondaryAxis,
    b: &SecondaryAxis,
    share_ticks: bool,
) -> Result<()> {
    match (a.kind(), b.kind()) {
        (SecondaryAxisKind::Independent, SecondaryAxisKind::Independent) => {
            let oa = a.get_options();
            let ob = b.get_options();
            if share_ticks && oa.scale != ob.scale {
                return Err(Error::Data(
                    "canvas secondary range group with mode='ticks' requires identical scales on independent secondary axes"
                        .into(),
                ));
            }
            if share_ticks {
                validate_secondary_options_ticks(oa, ob)?;
            }
            Ok(())
        }
        (SecondaryAxisKind::Converted(_), SecondaryAxisKind::Converted(_))
        | (SecondaryAxisKind::ConvertedUnit(_), SecondaryAxisKind::ConvertedUnit(_)) => {
            if a.get_transform() != b.get_transform()
                || a.get_input_unit() != b.get_input_unit()
                || a.get_equivalency() != b.get_equivalency()
                || (a.get_transform().is_some() && a.get_result_unit() != b.get_result_unit())
                || (share_ticks && a.mapping()? != b.mapping()?)
            {
                return Err(Error::Data(
                    "canvas secondary range group cannot merge converted axes with different transforms"
                        .into(),
                ));
            }
            let oa = a.get_options();
            let ob = b.get_options();
            if share_ticks {
                validate_secondary_options_ticks(oa, ob)?;
            }
            Ok(())
        }
        _ => Err(Error::Data(
            "canvas secondary range group cannot mix converted and independent secondary axes"
                .into(),
        )),
    }
}

fn validate_secondary_options_ticks(a: &AxisOptions, b: &AxisOptions) -> Result<()> {
    if a.breaks != b.breaks {
        return Err(Error::Data(
            "canvas secondary range group with mode='ticks' requires identical breaks".into(),
        ));
    }
    if a.reversed != b.reversed {
        return Err(Error::Data(
            "canvas secondary range group with mode='ticks' requires identical direction".into(),
        ));
    }
    if a.get_result_unit() != b.get_result_unit() {
        return Err(Error::Data(
            "canvas secondary range group with mode='ticks' requires identical result_unit labels"
                .into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
