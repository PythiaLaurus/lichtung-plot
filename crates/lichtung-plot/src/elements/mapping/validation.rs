//! Semantic validation of coordinate expressions and native paint mappings.

use super::{Element, ElementMapping, MappingTarget};
use crate::data::{DataRole, DataValueType};
use crate::elements::{AestheticProperty, AuthoredLayer, ElementKind};
use crate::stats::{Stat, StatField};
use crate::style::StyleOverride;
use crate::{Error, Result};

mod expression;
use expression::analyze_mapping;

fn supported_target(element: &Element, property: AestheticProperty) -> bool {
    match &element.kind {
        ElementKind::Point { .. } => matches!(
            property,
            AestheticProperty::StrokePaint
                | AestheticProperty::FillPaint
                | AestheticProperty::PointColor
        ),
        ElementKind::Line { .. } | ElementKind::Segment { .. } => {
            property == AestheticProperty::StrokePaint
        }
        ElementKind::Ribbon { .. } | ElementKind::Crossbar { .. } => matches!(
            property,
            AestheticProperty::StrokePaint | AestheticProperty::FillPaint
        ),
        _ => false,
    }
}

fn target_material_enabled(element: &Element, property: AestheticProperty) -> bool {
    match property {
        AestheticProperty::StrokePaint => match &element.kind {
            ElementKind::Point { .. } => {
                !(matches!(element.point_outline, StyleOverride::Disabled)
                    || matches!(element.point_outline, StyleOverride::Inherited)
                        && matches!(element.stroke, StyleOverride::Disabled))
            }
            ElementKind::Line { .. }
            | ElementKind::Segment { .. }
            | ElementKind::Ribbon { .. }
            | ElementKind::Crossbar { .. } => !matches!(element.stroke, StyleOverride::Disabled),
            _ => false,
        },
        AestheticProperty::FillPaint | AestheticProperty::PointColor => {
            !matches!(element.fill, StyleOverride::Disabled)
                && matches!(
                    element.kind,
                    ElementKind::Point { .. }
                        | ElementKind::Ribbon { .. }
                        | ElementKind::Crossbar { .. }
                )
        }
        _ => false,
    }
}

pub(super) fn element_reads_property(
    element: &Element,
    property: AestheticProperty,
    mapping: &ElementMapping,
) -> bool {
    let target = mapping.target();
    match property {
        AestheticProperty::StrokePaint => match &element.kind {
            ElementKind::Line { .. } | ElementKind::Segment { .. } => {
                !matches!(element.stroke, StyleOverride::Disabled)
            }
            ElementKind::Ribbon { .. } | ElementKind::Crossbar { .. } => {
                if matches!(element.stroke, StyleOverride::Disabled) {
                    return false;
                }
                matches!(element.stroke, StyleOverride::Set(_))
                    || element.mappings.iter().any(|m| {
                        m.target() == MappingTarget::Property(AestheticProperty::StrokePaint)
                            && m.target() != target
                    })
            }
            ElementKind::Point { .. } => {
                if matches!(element.point_outline, StyleOverride::Disabled) {
                    return false;
                }
                matches!(element.point_outline, StyleOverride::Set(_))
                    || (!matches!(element.stroke, StyleOverride::Disabled)
                        && matches!(element.stroke, StyleOverride::Set(_)))
                    || element.mappings.iter().any(|m| {
                        m.target() == MappingTarget::Property(AestheticProperty::StrokePaint)
                            && m.target() != target
                    })
            }
            _ => false,
        },
        AestheticProperty::FillPaint => {
            if matches!(element.fill, StyleOverride::Disabled) {
                return false;
            }
            matches!(
                &element.kind,
                ElementKind::Point { .. }
                    | ElementKind::Ribbon { .. }
                    | ElementKind::Crossbar { .. }
            )
        }
        AestheticProperty::PointColor => {
            if matches!(element.fill, StyleOverride::Disabled) {
                return false;
            }
            matches!(&element.kind, ElementKind::Point { .. })
        }
        _ => false,
    }
}

fn validate_stat_field(
    stat: &Stat,
    property: AestheticProperty,
    field: &StatField,
    complete: bool,
) -> Result<bool> {
    if !complete && stat.may_bind(field) {
        return Ok(true);
    }
    let output = super::declared_paint_output(stat, property, field)?;
    if !complete && output.value_type() == DataValueType::Axis {
        return Ok(true);
    }
    let usable = matches!(
        output.value_type(),
        DataValueType::Numeric
            | DataValueType::Integer
            | DataValueType::Category
            | DataValueType::RawKeys
    );
    if !usable {
        return Err(Error::Data(
            format!(
                "paint mapping cannot use {} field {}",
                output.value_type().as_str(),
                field.name()
            )
            .into(),
        ));
    }
    Ok(false)
}

fn validate_property_mapping(
    layer: &AuthoredLayer,
    element: &Element,
    mapping: &ElementMapping,
    stat: Option<&Stat>,
    complete: bool,
) -> Result<()> {
    let MappingTarget::Property(target_property) = mapping.target() else {
        return Ok(());
    };
    if !supported_target(element, target_property) {
        return Err(Error::Data(
            format!(
                "{} is not an enabled paint property of this element",
                target_property.as_str()
            )
            .into(),
        ));
    }
    if !target_material_enabled(element, target_property) {
        return Err(Error::Data(
            format!(
                "{} mapping requires an enabled material slot",
                target_property.as_str()
            )
            .into(),
        ));
    }
    let report = analyze_mapping(
        mapping.expression(),
        layer,
        element,
        mapping,
        stat,
        complete,
    )?;
    if mapping.is_color_only()
        && report
            .reads
            .iter()
            .any(|property| *property != AestheticProperty::PointColor)
    {
        return Err(Error::Data(
            "color channel accepts colors, not a complete paint material; use fill for complete paints"
                .into(),
        ));
    }
    let mut unresolved = false;
    for field in &report.stat_fields {
        let Some(stat) = stat else {
            return Err(Error::Data(
                format!(
                    "after_stat field {} requires a statistical producer on this layer",
                    field.name()
                )
                .into(),
            ));
        };
        unresolved |= validate_stat_field(stat, target_property, field, complete)?;
    }
    if let Some(stat) = stat {
        if !unresolved {
            // Re-run output validation on each data leaf so arithmetic types,
            // function targets and literal types are checked even without
            // inspecting every node kind in the phase analyzer.
            expression::validate_data_leaves(
                mapping.expression(),
                stat,
                target_property,
                complete,
            )?;
        }
    }
    Ok(())
}

fn validate_data_mapping(
    element: &Element,
    stat: &Stat,
    mapping: &ElementMapping,
    target: DataRole,
    complete: bool,
) -> Result<()> {
    let required = element.required_roles()?;
    if target == DataRole::Group {
        if !matches!(element.kind, ElementKind::Line { .. })
            || !matches!(
                mapping.stat_field(),
                Some(StatField::Rank(crate::stats::RankField::Group))
            )
            || stat.coordinate(target).as_ref() != mapping.stat_field()
        {
            return Err(Error::Data(
                "a ranked line connects records by RankField::Group".into(),
            ));
        }
        return Ok(());
    }
    let size = target == DataRole::PointSize && matches!(element.kind, ElementKind::Point { .. });
    if !size && !required.contains(&target) {
        return Err(Error::Data(
            format!("{} is not a coordinate of this element", target.as_str()).into(),
        ));
    }
    // Some declarations depend on original columns which can still be bound on
    // a detached layer. Validate all other leaves now.
    let mut unresolved = false;
    let mut seen = Vec::new();
    mapping
        .expression()
        .visit_fields(&mut |field| seen.push(field.clone()));
    for field in &seen {
        if !complete && stat.may_bind(field) {
            unresolved = true;
            continue;
        }
        let output = super::declared_output(stat, target, field)?;
        unresolved |= !complete && output.value_type() == DataValueType::Axis;
    }
    if !unresolved && (complete || mapping.stat_field().is_some()) {
        let output = mapping.expression().output(stat, target)?;
        super::validate_type(target, &output, mapping.stat_field())?;
    }
    Ok(())
}

fn validate_element_mappings(
    layer: &AuthoredLayer,
    element: &Element,
    stat: &Stat,
    complete: bool,
) -> Result<()> {
    let required = element.required_roles()?;
    for mapping in &element.mappings {
        mapping.expression().validate_tree()?;
        match mapping.target() {
            MappingTarget::Property(_) => {
                validate_property_mapping(layer, element, mapping, Some(stat), complete)?;
            }
            MappingTarget::Data(target) => {
                validate_data_mapping(element, stat, mapping, target, complete)?;
            }
        }
    }
    let fields = element.fields(stat)?;
    if element.uses_intervals() {
        if !matches!(
            element.kind,
            ElementKind::Ribbon { .. } | ElementKind::Segment { .. }
        ) {
            return Err(Error::Data(
                "interval fields require a ribbon or segment".into(),
            ));
        }
        if fields
            .iter()
            .any(|field| !matches!(field, StatField::Interval(_)))
        {
            return Err(Error::Data(
                "after_stat: summary and interval fields belong to different result domains; use separate marks"
                    .into(),
            ));
        }
    }
    if complete {
        for &role in required {
            if element.coordinate(stat, role).is_none() {
                return Err(Error::Data(
                    format!(
                        "statistical element requires an output mapping for {}",
                        role.as_str()
                    )
                    .into(),
                ));
            }
        }
        if fields.is_empty() {
            return Err(Error::Data(
                "a statistical mark needs an actual output domain".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_authored_mappings(layer: &AuthoredLayer, complete: bool) -> Result<()> {
    for element in &layer.elements {
        if let Some(stat) = &layer.stat {
            validate_element_mappings(layer, element, stat, complete)?;
        } else {
            for mapping in &element.mappings {
                mapping.expression().validate_tree()?;
                if matches!(mapping.target(), MappingTarget::Property(_)) {
                    validate_property_mapping(layer, element, mapping, None, complete)?;
                } else {
                    return Err(Error::Data(
                        "after_stat requires a statistical producer on this layer".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}
