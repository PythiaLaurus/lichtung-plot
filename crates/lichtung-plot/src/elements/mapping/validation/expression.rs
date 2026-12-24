//! Phase-aware validation of recursive coordinate and paint mapping expressions.

use super::super::input::validate_mapping_input;
use super::super::{AuthoredLayer, MappingExpression};
use super::{element_reads_property, Element, ElementMapping};
use crate::data::DataValueType;
use crate::elements::AestheticProperty;
use crate::stats::{Stat, StatField};
use crate::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Start,
    Stat,
    Scale,
}

impl Phase {
    const fn label(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stat => "after_stat",
            Self::Scale => "after_scale",
        }
    }
}

#[derive(Default)]
pub(super) struct ExpressionReport {
    pub(super) stat_fields: Vec<StatField>,
    pub(super) reads: Vec<AestheticProperty>,
}

impl ExpressionReport {
    fn append(&mut self, other: Self) {
        self.stat_fields.extend(other.stat_fields);
        self.reads.extend(other.reads);
    }
}

fn top_level_phase(expression: &MappingExpression) -> Result<Phase> {
    match expression {
        MappingExpression::Input(_) => Ok(Phase::Start),
        MappingExpression::Stat(_)
        | MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => Ok(Phase::Stat),
        MappingExpression::Property(_) => Ok(Phase::Scale),
        MappingExpression::WithAlpha { value, .. } => top_level_phase(value),
        MappingExpression::Mix { left, right, .. } => {
            let left = top_level_phase(left)?;
            let right = top_level_phase(right)?;
            if left != right {
                return Err(Error::Data(
                    "mix operands must belong to the same mapping stage".into(),
                ));
            }
            Ok(left)
        }
        MappingExpression::Stage { .. } => Err(Error::Data(
            "stage must be declared at the top level of a mapping".into(),
        )),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one phase dispatcher validates every recursive coordinate and paint branch"
)]
fn analyze_color_phase(
    expression: &MappingExpression,
    phase: Phase,
    layer: &AuthoredLayer,
    element: &Element,
    mapping: &ElementMapping,
    stat: Option<&Stat>,
    complete: bool,
) -> Result<ExpressionReport> {
    match expression {
        MappingExpression::Stage { .. } => Err(Error::Data(
            "nested stage is not valid; declare one stage at the mapping root".into(),
        )),
        MappingExpression::Input(input) => {
            if phase != Phase::Start {
                return Err(Error::Data(
                    format!(
                        "mapping input is only valid at the start stage, not {}",
                        phase.label()
                    )
                    .into(),
                ));
            }
            if complete {
                validate_mapping_input(layer, input)?;
            }
            Ok(ExpressionReport::default())
        }
        MappingExpression::Stat(field) => {
            if phase != Phase::Stat {
                return Err(Error::Data(
                    format!(
                        "statistical field {} is only valid at the after_stat stage, not {}",
                        field.name(),
                        phase.label()
                    )
                    .into(),
                ));
            }
            if stat.is_none() {
                return Err(Error::Data(
                    format!(
                        "after_stat field {} requires a statistical producer on this layer",
                        field.name()
                    )
                    .into(),
                ));
            }
            Ok(ExpressionReport {
                stat_fields: vec![field.clone()],
                reads: Vec::new(),
            })
        }
        MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => {
            if phase != Phase::Stat {
                return Err(Error::Data(
                    format!(
                        "statistical mapping expression is only valid at the after_stat stage, not {}",
                        phase.label()
                    )
                    .into(),
                ));
            }
            let Some(_) = stat else {
                return Err(Error::Data(
                    "after_stat requires a statistical producer on this layer".into(),
                ));
            };
            let mut report = ExpressionReport::default();
            expression.visit_fields(&mut |field| report.stat_fields.push(field.clone()));
            Ok(report)
        }
        MappingExpression::Property(property) => {
            if phase != Phase::Scale {
                return Err(Error::Data(
                    format!(
                        "base property {} is only valid at the after_scale stage, not {}",
                        property.as_str(),
                        phase.label()
                    )
                    .into(),
                ));
            }
            if !property.is_paint() {
                return Err(Error::Data(
                    format!(
                        "after_scale {} does not produce a paint or color value",
                        property.as_str()
                    )
                    .into(),
                ));
            }
            if !element_reads_property(element, *property, mapping) {
                let material = match property {
                    AestheticProperty::StrokePaint => "stroke",
                    AestheticProperty::FillPaint => "fill",
                    AestheticProperty::PointColor => "point fill",
                    _ => "material",
                };
                return Err(Error::Data(
                    format!(
                        "after_scale {} requires an enabled {material} material on this element",
                        property.as_str()
                    )
                    .into(),
                ));
            }
            Ok(ExpressionReport {
                stat_fields: Vec::new(),
                reads: vec![*property],
            })
        }
        MappingExpression::WithAlpha { value, .. } => {
            analyze_color_phase(value, phase, layer, element, mapping, stat, complete)
        }
        MappingExpression::Mix { left, right, .. } => {
            let mut report =
                analyze_color_phase(left, phase, layer, element, mapping, stat, complete)?;
            let right = analyze_color_phase(right, phase, layer, element, mapping, stat, complete)?;
            report.append(right);
            Ok(report)
        }
    }
}

fn analyze_data_leaf(
    leaf: &MappingExpression,
    stat: &Stat,
    property: AestheticProperty,
    complete: bool,
) -> Result<()> {
    if !complete && expression_may_bind(leaf, stat) {
        return Ok(());
    }
    let output = leaf.paint_output(stat, property)?;
    let usable = matches!(
        output.kind,
        DataValueType::Numeric
            | DataValueType::Integer
            | DataValueType::Category
            | DataValueType::RawKeys
    );
    if !usable {
        return Err(Error::Data(
            format!(
                "paint mapping requires numeric or categorical color data, not {}",
                output.kind.as_str()
            )
            .into(),
        ));
    }
    Ok(())
}

fn expression_may_bind(expression: &MappingExpression, stat: &Stat) -> bool {
    let mut may = false;
    expression.visit(&mut |node| {
        if let MappingExpression::Stat(field) = node {
            may |= stat.may_bind(field);
        }
    });
    may
}

pub(super) fn validate_data_leaves(
    expression: &MappingExpression,
    stat: &Stat,
    property: AestheticProperty,
    complete: bool,
) -> Result<()> {
    let mut leaf = Ok(());
    expression.visit(&mut |node| {
        if leaf.is_err() {
            return;
        }
        match node {
            MappingExpression::Stat(_)
            | MappingExpression::Literal(_)
            | MappingExpression::Binary { .. }
            | MappingExpression::Function { .. }
            | MappingExpression::NormalizeMax { .. } => {
                leaf = analyze_data_leaf(node, stat, property, complete);
            }
            _ => {}
        }
    });
    leaf
}

pub(super) fn analyze_mapping(
    expression: &MappingExpression,
    layer: &AuthoredLayer,
    element: &Element,
    mapping: &ElementMapping,
    stat: Option<&Stat>,
    complete: bool,
) -> Result<ExpressionReport> {
    if let MappingExpression::Stage {
        start,
        after_stat,
        after_scale,
    } = expression
    {
        if start.is_none() && after_stat.is_none() && after_scale.is_none() {
            return Err(Error::Data(
                "stage requires at least one declared branch".into(),
            ));
        }
        let mut report = ExpressionReport::default();
        if let Some(start) = start {
            let MappingExpression::Input(input) = start.as_ref() else {
                return Err(Error::Data(
                    "stage start branch must select an original mapping input".into(),
                ));
            };
            if complete {
                validate_mapping_input(layer, input)?;
            }
        }
        if let Some(branch) = after_stat {
            report.append(analyze_color_phase(
                branch,
                Phase::Stat,
                layer,
                element,
                mapping,
                stat,
                complete,
            )?);
        }
        if let Some(branch) = after_scale {
            report.append(analyze_color_phase(
                branch,
                Phase::Scale,
                layer,
                element,
                mapping,
                stat,
                complete,
            )?);
        }
        return Ok(report);
    }
    let phase = top_level_phase(expression)?;
    if phase == Phase::Start {
        return Err(Error::Data(
            "mapping input must be declared in stage(start=...)".into(),
        ));
    }
    analyze_color_phase(expression, phase, layer, element, mapping, stat, complete)
}
