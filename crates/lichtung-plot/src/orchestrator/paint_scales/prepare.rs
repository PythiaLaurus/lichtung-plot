//! Scale-time collection and preparation of paint mapping color domains.

use super::{
    numeric_at, ContinuousPaintGuide, PaintGuideMaterial, PaintMappingPreparations,
    PreparedPaintGuide, PreparedPaintLeaf, PreparedPaintMapping,
};
use crate::data::{AxisValues, RawKey};
use crate::elements::mapping::{collect_paint_leaves, count_paint_leaves, PaintLeaf};
use crate::elements::{
    AestheticProperty, AuthoredLayer, Element, ElementKind, ElementMapping, MappingExpression,
    MappingInput, MappingTarget,
};
use crate::font::canonical::OperationContext;
use crate::orchestrator::registration::PlotRegistrationBuild;
use crate::orchestrator::scientific_overlay::ScientificOverlaySlot;
use crate::scales::ScaleChannel;
use crate::theme::{CategoryColors, ContinuousColorScale, ContinuousColors};
use crate::{Error, Result};
use std::collections::HashMap;
use std::sync::Arc;

fn input_field_name(input: &MappingInput) -> String {
    match input {
        MappingInput::Role(role) => role.as_str().to_owned(),
        MappingInput::Bound(reference) => reference.role().map_or_else(
            || {
                reference
                    .direct_axis()
                    .map_or("input", AxisValues::name)
                    .to_owned()
            },
            |role| role.as_str().to_owned(),
        ),
        MappingInput::Named(name) => name.clone(),
        MappingInput::Selector(selector) => match selector.get_key() {
            Some(RawKey::String(name)) => name.clone(),
            Some(key) => format!("{key:?}"),
            None => "selector".to_owned(),
        },
    }
}

enum ColumnKind {
    Categorical {
        keys: Vec<RawKey>,
        seen: std::collections::HashSet<RawKey>,
    },
    Numeric {
        values: Vec<f64>,
    },
}

struct ColumnBuilder {
    field: Arc<str>,
    kind: Option<ColumnKind>,
    unit: Option<crate::units::Unit>,
}

impl ColumnBuilder {
    fn new(field: String) -> Self {
        Self {
            field: Arc::from(field),
            kind: None,
            unit: None,
        }
    }

    fn kind_error(&self) -> Error {
        Error::Data(
            format!(
                "mapping field {} mixes categorical keys and numeric observations",
                self.field
            )
            .into(),
        )
    }

    fn ensure_categorical(&mut self) -> Result<()> {
        if self.kind.is_none() {
            self.kind = Some(ColumnKind::Categorical {
                keys: Vec::new(),
                seen: std::collections::HashSet::new(),
            });
        }
        match self.kind {
            Some(ColumnKind::Categorical { .. }) => Ok(()),
            _ => Err(self.kind_error()),
        }
    }

    fn ensure_numeric(&mut self) -> Result<()> {
        if self.kind.is_none() {
            self.kind = Some(ColumnKind::Numeric { values: Vec::new() });
        }
        match self.kind {
            Some(ColumnKind::Numeric { .. }) => Ok(()),
            _ => Err(self.kind_error()),
        }
    }

    fn push_key(&mut self, key: RawKey) -> Result<()> {
        self.ensure_categorical()?;
        let Some(ColumnKind::Categorical { keys, seen }) = &mut self.kind else {
            unreachable!("categorical kind validated")
        };
        if seen.insert(key.clone()) {
            keys.push(key);
        }
        Ok(())
    }

    fn push_number(&mut self, value: f64) -> Result<()> {
        self.ensure_numeric()?;
        let Some(ColumnKind::Numeric { values }) = &mut self.kind else {
            unreachable!("numeric kind validated")
        };
        values.push(value);
        Ok(())
    }

    fn push_axis_row(&mut self, axis: &AxisValues, row: usize) -> Result<()> {
        match axis {
            AxisValues::Numeric(values) => {
                if self.unit.is_none() {
                    self.unit = values.get_unit().cloned();
                }
                if let Some(value) = numeric_at(values, row, &self.field)? {
                    self.ensure_numeric()?;
                    self.push_number(value)?;
                }
            }
            AxisValues::Category(values) => {
                if let Some(key) = values.key_at(row) {
                    self.ensure_categorical()?;
                    self.push_key(key)?;
                }
            }
            AxisValues::Keys(values) => {
                if let Some(Some(key)) = values.get(row) {
                    self.ensure_categorical()?;
                    self.push_key(key.clone())?;
                }
            }
            AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
                return Err(Error::Data(
                    format!("mapping field {} cannot be mapped to a color", self.field).into(),
                ));
            }
        }
        Ok(())
    }

    fn collect_axis(&mut self, axis: &AxisValues, mask: Option<&[bool]>) -> Result<()> {
        match axis {
            AxisValues::Numeric(_) | AxisValues::Category(_) | AxisValues::Keys(_) => {
                for row in 0..axis.len() {
                    if mask.is_some_and(|mask| !mask.get(row).copied().unwrap_or(false)) {
                        continue;
                    }
                    self.push_axis_row(axis, row)?;
                }
            }
            AxisValues::Date(_) | AxisValues::Instant(_) | AxisValues::Duration(_) => {
                return Err(Error::Data(
                    format!("mapping field {} cannot be mapped to a color", self.field).into(),
                ));
            }
        }
        Ok(())
    }
}

fn resolve_continuous_selection(
    panel: &PlotRegistrationBuild<'_>,
    layer: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
) -> Result<ContinuousColorScale> {
    if let Some(scale) = panel
        .scope
        .scales
        .continuous_scale(slot, ScaleChannel::PointColor)
    {
        return Ok(scale.clone());
    }
    let scale = if let Some(scale) = layer.continuous_color_scale.as_ref() {
        scale.clone()
    } else if let Some(scale) = panel.source.continuous_color_scale_spec() {
        scale.clone()
    } else {
        ContinuousColorScale::sequential(None, None)?
    };
    scale.resolved_in(panel.appearance.color_scales())
}

fn prepare_categorical_leaf(
    panel: &PlotRegistrationBuild<'_>,
    layer: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
    field: Arc<str>,
    keys: Vec<RawKey>,
    hue_derived: bool,
    operation: &OperationContext,
) -> Result<PreparedPaintLeaf> {
    let hue_channel_matches = match layer.point_color.as_ref() {
        None
        | Some(crate::scales::ColorChannel::Fixed(_) | crate::scales::ColorChannel::Literal(_)) => {
            true
        }
        Some(crate::scales::ColorChannel::Categorical(point_color)) => layer
            .hue
            .as_ref()
            .is_some_and(|hue| point_color.raw_field() == hue.raw_field()),
        Some(_) => false,
    };
    if hue_derived && hue_channel_matches {
        if let Some(channel) =
            panel
                .scope
                .scales
                .categorical_channel(slot, ScaleChannel::PointColor, None)
        {
            let colors = channel.colors_arc();
            if keys.iter().all(|key| colors.color_key(key).is_ok()) {
                return Ok(PreparedPaintLeaf::Categorical {
                    field,
                    keys,
                    colors: Arc::clone(colors),
                });
            }
        }
    }
    let selected = panel
        .scope
        .scales
        .categorical_scale(slot, ScaleChannel::PointColor, None)
        .or(layer.categorical_color_scale.as_ref())
        .or_else(|| panel.source.categorical_color_scale_spec());
    let palette = panel.appearance.color_scales().get_qualitative();
    let raw_field = crate::data::category::RawField::new(&field)?;
    let domain = crate::data::category::CategoryDomain::from_raw_order(&raw_field, &keys)?;
    let colors =
        CategoryColors::resolve_domain_active(&domain, None, palette, selected, operation)?;
    Ok(PreparedPaintLeaf::Categorical {
        field,
        keys,
        colors: Arc::new(colors),
    })
}

fn prepare_numeric_leaf(
    panel: &PlotRegistrationBuild<'_>,
    layer: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
    field: Arc<str>,
    values: &[f64],
    unit: Option<crate::units::Unit>,
) -> Result<PreparedPaintLeaf> {
    let selection = resolve_continuous_selection(panel, layer, slot)?;
    let normalization = selection.get_normalization();
    for &value in values {
        normalization
            .validate_input(value)
            .map_err(|error| error.with_prefix(&format!("paint mapping field {field}")))?;
    }
    let missing = selection.get_extremes().missing;
    let domain = if let Some(explicit) = selection.get_domain() {
        let pair = explicit.as_pair();
        normalization.validate_domain(pair)?;
        Some(pair)
    } else if values.is_empty() {
        None
    } else {
        Some(
            selection
                .prepared_domain(values, &format!("paint mapping field {field}"))?
                .as_pair(),
        )
    };
    let colors = domain
        .map(|pair| ContinuousColors::selected(pair, &selection))
        .transpose()?
        .map(Box::new);
    Ok(PreparedPaintLeaf::Numeric {
        field,
        colors,
        missing,
        selection: Box::new(selection),
        domain,
        unit,
    })
}

fn prepare_leaf(
    panel: &PlotRegistrationBuild<'_>,
    layer: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
    builder: ColumnBuilder,
    hue_derived: bool,
    operation: &OperationContext,
) -> Result<PreparedPaintLeaf> {
    let field = Arc::clone(&builder.field);
    match builder.kind {
        Some(ColumnKind::Categorical { keys, .. }) => {
            prepare_categorical_leaf(panel, layer, slot, field, keys, hue_derived, operation)
        }
        Some(ColumnKind::Numeric { values }) => {
            prepare_numeric_leaf(panel, layer, slot, field, &values, builder.unit)
        }
        None => Err(Error::Data(
            format!("mapping field {field} has no usable column data").into(),
        )),
    }
}

struct MappingCatalog<'a> {
    keys: Vec<(
        (crate::data::InstanceId, AestheticProperty),
        MappingExpression,
    )>,
    sites: Vec<(usize, &'a AuthoredLayer, &'a ElementMapping)>,
}

fn catalog_mappings<'a>(views: &[&'a AuthoredLayer]) -> MappingCatalog<'a> {
    let mut catalog = MappingCatalog {
        keys: Vec::new(),
        sites: Vec::new(),
    };
    let mut seen = HashMap::new();
    for view in views {
        for element in &view.elements {
            if element.visible == Some(false) {
                continue;
            }
            for mapping in &element.mappings {
                let MappingTarget::Property(target) = mapping.target() else {
                    continue;
                };
                let key = (element.id.clone(), target);
                let index = if let Some(&index) = seen.get(&key) {
                    index
                } else {
                    let index = catalog.keys.len();
                    seen.insert(key.clone(), index);
                    catalog.keys.push((key, mapping.expression().clone()));
                    index
                };
                catalog.sites.push((index, view, mapping));
            }
        }
    }
    catalog
}

fn leaf_field_name(leaf: &PaintLeaf<'_>) -> String {
    match leaf {
        PaintLeaf::Input(input) => input_field_name(input),
        PaintLeaf::Stat(field) => field.name().to_owned(),
        PaintLeaf::Derived(expression) => {
            let mut name = None;
            expression.visit_fields(&mut |field| {
                if name.is_none() {
                    name = Some(field.name().to_owned());
                }
            });
            name.unwrap_or_else(|| "mapping".to_owned())
        }
    }
}

fn collect_projected_leaf(
    property: AestheticProperty,
    leaf_index: usize,
    leaf: &PaintLeaf<'_>,
    views: &[&AuthoredLayer],
) -> Result<ColumnBuilder> {
    let field = leaf_field_name(leaf);
    let mut builder = ColumnBuilder::new(field);
    let mut found = false;
    for view in views {
        found = true;
        let columns = view.paint_columns.get(&property).ok_or_else(|| {
            Error::Data(
                format!(
                    "paint mapping field {} was not prepared for {}",
                    builder.field,
                    property.as_str()
                )
                .into(),
            )
        })?;
        let axis = columns
            .get(leaf_index)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "paint mapping field {} leaf {leaf_index} was not computed",
                        builder.field
                    )
                    .into(),
                )
            })?;
        builder.collect_axis(axis, None)?;
    }
    if !found {
        return Err(Error::Data(
            format!(
                "paint mapping field {} has no prepared statistical views",
                builder.field
            )
            .into(),
        ));
    }
    Ok(builder)
}

enum PropertyDerivation {
    NotTarget,
    Inherit,
    Alpha(f64),
}

fn pure_property_alpha(
    expression: &MappingExpression,
    target: AestheticProperty,
) -> PropertyDerivation {
    match expression {
        MappingExpression::Property(property) if *property == target => PropertyDerivation::Inherit,
        MappingExpression::WithAlpha { value, alpha } => match pure_property_alpha(value, target) {
            PropertyDerivation::NotTarget => PropertyDerivation::NotTarget,
            PropertyDerivation::Inherit | PropertyDerivation::Alpha(_) => {
                PropertyDerivation::Alpha(*alpha)
            }
        },
        _ => PropertyDerivation::NotTarget,
    }
}

fn guide_leaf_at(expression: &MappingExpression, base: usize) -> Option<(usize, Option<f64>)> {
    match expression {
        MappingExpression::WithAlpha { value, alpha } => {
            guide_leaf_at(value, base).map(|(index, _)| (index, Some(*alpha)))
        }
        MappingExpression::Mix { .. }
        | MappingExpression::Property(_)
        | MappingExpression::Stage { .. } => None,
        _ => Some((base, None)),
    }
}

fn guide_selection(
    expression: &MappingExpression,
    target: AestheticProperty,
) -> Option<(usize, f64)> {
    if let MappingExpression::Stage {
        start,
        after_stat,
        after_scale,
    } = expression
    {
        let start_leaves = start.as_deref().map_or(0, count_paint_leaves);
        let (data, base) = match (after_stat.as_deref(), start.as_deref()) {
            (Some(branch), _) => (branch, start_leaves),
            (None, Some(branch)) => (branch, 0),
            (None, None) => return None,
        };
        let (leaf_index, data_alpha) = guide_leaf_at(data, base)?;
        let derivative_alpha = if let Some(branch) = after_scale.as_deref() {
            match pure_property_alpha(branch, target) {
                PropertyDerivation::NotTarget => return None,
                PropertyDerivation::Inherit => None,
                PropertyDerivation::Alpha(alpha) => Some(alpha),
            }
        } else {
            None
        };
        Some((leaf_index, derivative_alpha.or(data_alpha).unwrap_or(1.0)))
    } else {
        let (leaf_index, alpha) = guide_leaf_at(expression, 0)?;
        Some((leaf_index, alpha.unwrap_or(1.0)))
    }
}

fn source_property_alpha(
    element: &Element,
    property: AestheticProperty,
    mapping_alpha: f64,
) -> f64 {
    let local = element
        .local_record()
        .and_then(|record| match property {
            AestheticProperty::FillPaint | AestheticProperty::PointColor => {
                record.point_alpha.as_ref().or(record.fill_alpha.as_ref())
            }
            AestheticProperty::StrokePaint => {
                record.line_alpha.as_ref().or(record.edge_alpha.as_ref())
            }
            _ => None,
        })
        .and_then(crate::alpha::AlphaEncoding::get_fixed);
    (local.unwrap_or(mapping_alpha) * element.opacity.unwrap_or(1.0)).clamp(0.0, 1.0)
}

fn guide_material_channel(
    element: &Element,
    property: AestheticProperty,
) -> (PaintGuideMaterial, crate::scales::ScaleChannel) {
    match property {
        AestheticProperty::FillPaint => (
            PaintGuideMaterial::Fill,
            crate::scales::ScaleChannel::FillColor,
        ),
        AestheticProperty::StrokePaint => match element.kind {
            ElementKind::Line { .. }
            | ElementKind::Segment { .. }
            | ElementKind::Ribbon { .. }
            | ElementKind::Crossbar { .. } => (
                PaintGuideMaterial::Line,
                crate::scales::ScaleChannel::LineColor,
            ),
            ElementKind::Point { .. } => (
                PaintGuideMaterial::PointOutline,
                crate::scales::ScaleChannel::EdgeColor,
            ),
            _ => (
                PaintGuideMaterial::Fill,
                crate::scales::ScaleChannel::PointColor,
            ),
        },
        _ => (
            PaintGuideMaterial::Fill,
            crate::scales::ScaleChannel::PointColor,
        ),
    }
}

fn prepare_paint_guide(
    panel: &PlotRegistrationBuild<'_>,
    property: AestheticProperty,
    expression: &MappingExpression,
    leaves: &[Arc<PreparedPaintLeaf>],
    element: &Element,
    component: usize,
) -> Result<Option<PreparedPaintGuide>> {
    let Some((leaf_index, mapping_alpha)) = guide_selection(expression, property) else {
        return Ok(None);
    };
    let Some(leaf) = leaves.get(leaf_index).map(Arc::as_ref) else {
        return Ok(None);
    };
    let alpha = source_property_alpha(element, property, mapping_alpha);
    let (material, channel) = guide_material_channel(element, property);
    let title = crate::builder::PlotDescription::automatic_color_title(
        panel.source.get_labels(),
        Some(leaf.field()),
        match leaf {
            PreparedPaintLeaf::Numeric { unit, .. } => unit.as_ref(),
            PreparedPaintLeaf::Categorical { .. } => None,
        },
    )?;
    match leaf {
        PreparedPaintLeaf::Categorical { keys, colors, .. } => {
            let categorical = Some(
                crate::orchestrator::registration::prepare_paint_category_channel(
                    panel.source,
                    Arc::clone(colors),
                    keys,
                    alpha,
                )?,
            );
            Ok(Some(PreparedPaintGuide {
                property,
                title,
                material,
                channel,
                component,
                categorical,
                continuous: None,
            }))
        }
        PreparedPaintLeaf::Numeric {
            colors: Some(_),
            selection,
            domain: Some(domain),
            ..
        } => Ok(Some(PreparedPaintGuide {
            property,
            title,
            material,
            channel,
            component,
            categorical: None,
            continuous: Some(ContinuousPaintGuide {
                selection: selection.as_ref().clone(),
                domain: *domain,
                alpha,
            }),
        })),
        PreparedPaintLeaf::Numeric { .. } => Ok(None),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one mapping preparation receives its occurrence, catalog, element and mask context"
)]
fn prepare_mapping(
    panel: &PlotRegistrationBuild<'_>,
    original: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
    operation: &OperationContext,
    index: usize,
    property: AestheticProperty,
    expression: &MappingExpression,
    catalog: &MappingCatalog<'_>,
    row_mask: Option<&[bool]>,
    element: &Element,
) -> Result<PreparedPaintMapping> {
    let mut leaf_refs = Vec::new();
    collect_paint_leaves(expression, &mut leaf_refs);
    let views: Vec<&AuthoredLayer> = catalog
        .sites
        .iter()
        .filter(|(site, _, _)| *site == index)
        .map(|(_, view, _)| *view)
        .collect();
    let mut leaves = Vec::with_capacity(leaf_refs.len());
    let mut inputs = Vec::with_capacity(leaf_refs.len());
    for (leaf_index, leaf) in leaf_refs.into_iter().enumerate() {
        let (builder, hue_derived, column) = match &leaf {
            PaintLeaf::Input(input) => {
                let (role, axis) =
                    crate::elements::mapping::resolve_mapping_input(original, input)?;
                let mut builder = ColumnBuilder::new(input_field_name(input));
                builder.collect_axis(&axis, row_mask)?;
                (
                    builder,
                    role == Some(crate::data::DataRole::Hue),
                    Some(axis),
                )
            }
            PaintLeaf::Stat(_) | PaintLeaf::Derived(_) => {
                let hue = matches!(&leaf, PaintLeaf::Stat(field) if field.is_hue());
                (
                    collect_projected_leaf(property, leaf_index, &leaf, &views)?,
                    hue,
                    None,
                )
            }
        };
        inputs.push(column);
        let leaf = prepare_leaf(panel, original, slot, builder, hue_derived, operation)?;
        leaves.push(Arc::new(leaf));
    }
    let guide = prepare_paint_guide(
        panel,
        property,
        expression,
        &leaves,
        element,
        1000usize.saturating_add(index),
    )?;
    Ok(PreparedPaintMapping::from_parts(leaves, inputs, guide))
}

fn prepare_slot(
    panel: &PlotRegistrationBuild<'_>,
    original: &AuthoredLayer,
    slot: crate::elements::LayerSlot,
    row_mask: Option<&[bool]>,
    views: &[&AuthoredLayer],
    operation: &OperationContext,
) -> Result<PaintMappingPreparations> {
    let catalog = catalog_mappings(views);
    let mut entries = Vec::new();
    for (index, (key, expression)) in catalog.keys.iter().enumerate() {
        let element = catalog
            .sites
            .iter()
            .find(|(site, _, _)| *site == index)
            .and_then(|(_, view, _)| view.elements.iter().find(|element| element.id == key.0))
            .or_else(|| original.elements.iter().find(|element| element.id == key.0))
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "paint mapping element for {} was not found in the layer",
                        key.1.as_str()
                    )
                    .into(),
                )
            })?;
        let mapping = prepare_mapping(
            panel, original, slot, operation, index, key.1, expression, &catalog, row_mask, element,
        )?;
        entries.push((key.clone(), Arc::new(mapping)));
    }
    Ok(PaintMappingPreparations::from_entries(entries))
}

fn mapping_views<'a>(
    panel: &'a PlotRegistrationBuild<'_>,
    slot_index: usize,
    original: &'a AuthoredLayer,
) -> Vec<&'a AuthoredLayer> {
    if original.stat.is_none() {
        return vec![original];
    }
    let mut views = Vec::new();
    for overlay in &panel.scientific_overlays {
        if let ScientificOverlaySlot::Stat { slot, prepared } = overlay {
            if *slot == slot_index {
                views.extend(prepared.views.iter());
                break;
            }
        }
    }
    views
}

fn layer_matches_panel(
    original: &AuthoredLayer,
    content: &crate::builder::AddedLayerContent,
    facet_cell: Option<&crate::layout::FacetCell>,
    panel_path: &crate::layout::PanelPath,
) -> bool {
    let target = original
        .facet_target
        .as_ref()
        .or_else(|| content.facet_target());
    target.is_none_or(|target| target.matches_panel(facet_cell, panel_path))
}

pub(crate) fn prepare_panel_paint_mappings(
    panel: &mut PlotRegistrationBuild<'_>,
    operation: &OperationContext,
) -> Result<()> {
    let prepared = {
        let source = panel.source;
        let facet_cell = panel.scope.numeric_owner.original_facet.as_ref();
        let panel_path = panel.scope.local_panel_path();
        let mut slots = HashMap::new();
        for entry in source.added_layers_spec() {
            crate::operation::check()?;
            let Some(original) = entry.as_authored() else {
                continue;
            };
            if !layer_matches_panel(original, &entry.content, facet_cell, &panel_path) {
                continue;
            }
            let views = mapping_views(panel, entry.slot, original);
            if views.is_empty() {
                continue;
            }
            let slot = crate::elements::LayerSlot::Added(entry.slot);
            let row_mask = original.row_mask(facet_cell);
            let mappings = prepare_slot(
                panel,
                original,
                slot,
                row_mask.as_deref(),
                &views,
                operation,
            )?;
            slots.insert(slot, Arc::new(mappings));
        }
        slots
    };
    for (slot, mappings) in prepared {
        panel.scope.scales.set_paint_mappings(slot, mappings);
    }
    Ok(())
}
