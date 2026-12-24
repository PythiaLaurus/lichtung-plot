//! Public recursive mapping declarations, stage/target types and visitors.

use super::function::MappingFunction;
use super::value::{Arithmetic, MappingOp, MappingValue, ValueType};
use crate::{
    data::{source::source_arc, AxisValues, BindingSelector, DataRole, DataRoleRef},
    stats::{DistributionScope, Stat, StatField},
    CategoryValues, Error, NumericValues, Result,
};
use std::sync::Arc;

/// A native base visual property readable at the `after_scale` stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AestheticProperty {
    /// Main stroke paint, preserving complete gradient and texture structure.
    StrokePaint,
    /// Main fill paint, preserving complete gradient and texture structure.
    FillPaint,
    /// Point fill color.
    PointColor,
    /// Point size in its declared area/radius meaning.
    PointSize,
    /// Marker shape.
    PointShape,
    /// Effective point alpha coefficient.
    PointAlpha,
    /// Independent point outline stroke.
    PointOutline,
    /// Main line width in CSS pixels.
    LineWidth,
    /// Main line dash pattern.
    LinePattern,
    /// Effective line alpha coefficient.
    LineAlpha,
    /// Fill texture/pattern paint.
    FillPattern,
    /// Effective fill alpha coefficient.
    FillAlpha,
    /// Independent edge color.
    EdgeColor,
    /// Independent edge width.
    EdgeWidth,
    /// Effective edge alpha coefficient.
    EdgeAlpha,
    /// Text color.
    TextColor,
    /// Effective text alpha coefficient.
    TextAlpha,
    /// Font size.
    FontSize,
    /// Rotation in degrees.
    Rotation,
    /// Hatch pattern spacing.
    HatchSpacing,
    /// Mapped vector length.
    VectorLength,
    /// Physical tube radius.
    TubeRadius,
    /// Mapped flow width.
    FlowWidth,
}

impl AestheticProperty {
    /// Canonical snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StrokePaint => "stroke_paint",
            Self::FillPaint => "fill_paint",
            Self::PointColor => "point_color",
            Self::PointSize => "point_size",
            Self::PointShape => "point_shape",
            Self::PointAlpha => "point_alpha",
            Self::PointOutline => "point_outline",
            Self::LineWidth => "line_width",
            Self::LinePattern => "line_pattern",
            Self::LineAlpha => "line_alpha",
            Self::FillPattern => "fill_pattern",
            Self::FillAlpha => "fill_alpha",
            Self::EdgeColor => "edge_color",
            Self::EdgeWidth => "edge_width",
            Self::EdgeAlpha => "edge_alpha",
            Self::TextColor => "text_color",
            Self::TextAlpha => "text_alpha",
            Self::FontSize => "font_size",
            Self::Rotation => "rotation",
            Self::HatchSpacing => "hatch_spacing",
            Self::VectorLength => "vector_length",
            Self::TubeRadius => "tube_radius",
            Self::FlowWidth => "flow_width",
        }
    }

    /// Resolve a canonical spelling at a typed language bridge.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "stroke_paint" => Self::StrokePaint,
            "fill_paint" => Self::FillPaint,
            "point_color" => Self::PointColor,
            "point_size" => Self::PointSize,
            "point_shape" => Self::PointShape,
            "point_alpha" => Self::PointAlpha,
            "point_outline" => Self::PointOutline,
            "line_width" => Self::LineWidth,
            "line_pattern" => Self::LinePattern,
            "line_alpha" => Self::LineAlpha,
            "fill_pattern" => Self::FillPattern,
            "fill_alpha" => Self::FillAlpha,
            "edge_color" => Self::EdgeColor,
            "edge_width" => Self::EdgeWidth,
            "edge_alpha" => Self::EdgeAlpha,
            "text_color" => Self::TextColor,
            "text_alpha" => Self::TextAlpha,
            "font_size" => Self::FontSize,
            "rotation" => Self::Rotation,
            "hatch_spacing" => Self::HatchSpacing,
            "vector_length" => Self::VectorLength,
            "tube_radius" => Self::TubeRadius,
            "flow_width" => Self::FlowWidth,
            _ => return None,
        })
    }

    pub(crate) const fn is_paint(self) -> bool {
        matches!(self, Self::StrokePaint | Self::FillPaint | Self::PointColor)
    }
}

/// The actual slot written by one element mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MappingTarget {
    /// A coordinate or non-visual slot in the mark's schema.
    Data(DataRole),
    /// A native base visual property.
    Property(AestheticProperty),
}

impl MappingTarget {
    /// Canonical spelling for portable files and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Data(role) => role.as_str(),
            Self::Property(property) => property.as_str(),
        }
    }

    /// Whether this target writes a native visual property.
    #[must_use]
    pub const fn is_property(self) -> bool {
        matches!(self, Self::Property(_))
    }
}

impl From<DataRole> for MappingTarget {
    fn from(value: DataRole) -> Self {
        Self::Data(value)
    }
}

impl From<AestheticProperty> for MappingTarget {
    fn from(value: AestheticProperty) -> Self {
        Self::Property(value)
    }
}

/// The start input of a staged or template mapping.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[allow(
    clippy::large_enum_variant,
    reason = "public mapping inputs keep the declared DataRoleRef payload without an extra allocation"
)]
pub enum MappingInput {
    /// Actual bound role reference of the owning layer.
    Bound(DataRoleRef),
    /// Fixed conceptual role inherited from the owning declaration.
    Role(DataRole),
    /// Unclosed authored source column name.
    Named(String),
    /// Captured table selector.
    Selector(BindingSelector),
}

impl MappingInput {
    /// Bind a natural typed input value.
    #[must_use]
    pub fn new(value: impl Into<Self>) -> Self {
        value.into()
    }
}

/// The concrete node carried by a [`MappingExpression`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MappingExpressionKind {
    /// Original input column/role.
    Input,
    /// Statistical producer field.
    Stat,
    /// Fixed typed scalar.
    Literal,
    /// Base visual property.
    Property,
    /// Arithmetic operation over aligned values.
    Binary,
    /// Process-local row function.
    Function,
    /// Peak normalization within a scope.
    NormalizeMax,
    /// Material alpha proportion transform.
    WithAlpha,
    /// Two solid-color interpolation.
    Mix,
    /// Stage-specific expression selection.
    Stage,
}

impl MappingExpressionKind {
    /// Canonical snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Stat => "stat",
            Self::Literal => "literal",
            Self::Property => "property",
            Self::Binary => "binary",
            Self::Function => "function",
            Self::NormalizeMax => "normalize_max",
            Self::WithAlpha => "with_alpha",
            Self::Mix => "mix",
            Self::Stage => "stage",
        }
    }

    /// Resolve a canonical spelling at a typed bridge.
    #[doc(hidden)]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "input" => Self::Input,
            "stat" => Self::Stat,
            "literal" => Self::Literal,
            "property" => Self::Property,
            "binary" => Self::Binary,
            "function" => Self::Function,
            "normalize_max" => Self::NormalizeMax,
            "with_alpha" => Self::WithAlpha,
            "mix" => Self::Mix,
            "stage" => Self::Stage,
            _ => return None,
        })
    }
}

/// An immutable recursive mapping expression shared by coordinates and paints.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
#[allow(
    clippy::large_enum_variant,
    reason = "the public recursive expression preserves the declared input and literal payload layout"
)]
pub enum MappingExpression {
    /// Start input column or role.
    Input(MappingInput),
    /// A column of the layer's actual producer.
    Stat(StatField),
    /// A fixed typed operand.
    Literal(MappingValue),
    /// A base visual property of the same element.
    Property(AestheticProperty),
    /// Arithmetic over aligned statistical values.
    Binary {
        /// Operation in the represented units.
        op: MappingOp,
        /// Left operand.
        left: Arc<Self>,
        /// Right operand.
        right: Arc<Self>,
    },
    /// A process-local mapping evaluated on aligned cells.
    Function {
        /// Ordered inputs on the same domain.
        inputs: Arc<[Self]>,
        /// The mark slot for which the function was declared.
        output: MappingTarget,
        /// Shared function identity, retained across snapshots.
        function: MappingFunction,
    },
    /// Ratio to the observed maximum.
    NormalizeMax {
        /// Unnormalized expression.
        value: Arc<Self>,
        /// Keys defining a shared maximum.
        scope: DistributionScope,
    },
    /// Apply a material alpha proportion while preserving spatial structure.
    WithAlpha {
        /// Inner expression.
        value: Box<Self>,
        /// Finite coefficient in [0, 1].
        alpha: f64,
    },
    /// Interpolate two usable solid colors.
    Mix {
        /// Left color.
        left: Box<Self>,
        /// Right color.
        right: Box<Self>,
        /// Finite fraction in [0, 1].
        fraction: f64,
    },
    /// Per-stage declarations on one mapping.
    Stage {
        /// Start-stage expression.
        start: Option<Box<Self>>,
        /// Post-statistic expression.
        after_stat: Option<Box<Self>>,
        /// Post-scale expression.
        after_scale: Option<Box<Self>>,
    },
}

impl MappingExpression {
    /// Construct an input expression from a natural start argument.
    #[must_use]
    pub fn input(input: impl Into<MappingInput>) -> Self {
        Self::Input(input.into())
    }

    /// Select an output field by its declaration.
    #[must_use]
    pub fn stat(field: impl Into<StatField>) -> Self {
        Self::Stat(field.into())
    }

    /// Select a base visual property.
    #[must_use]
    pub const fn property(property: AestheticProperty) -> Self {
        Self::Property(property)
    }

    /// Use a fixed operand; its type is independent of the selected columns.
    #[must_use]
    pub fn literal(value: impl Into<MappingValue>) -> Self {
        Self::Literal(value.into())
    }

    /// Combine two operands in their common row domain.
    pub fn binary(op: MappingOp, left: Self, right: Self) -> Result<Self> {
        let expression = Self::Binary {
            op,
            left: source_arc(left)?,
            right: source_arc(right)?,
        };
        expression.validate_tree()?;
        Ok(expression)
    }

    /// Divide by the largest defined value in each selected population.
    pub fn normalize_max(self, scope: DistributionScope) -> Result<Self> {
        let expression = Self::NormalizeMax {
            value: source_arc(self)?,
            scope,
        };
        expression.validate_tree()?;
        Ok(expression)
    }

    /// Apply a material alpha proportion in [0, 1].
    pub fn with_alpha(self, alpha: f64) -> Result<Self> {
        check_fraction(alpha, "with_alpha alpha")?;
        Ok(Self::WithAlpha {
            value: Box::new(self),
            alpha,
        })
    }

    /// Interpolate two usable solid colors at a fraction in [0, 1].
    pub fn mix(self, other: impl Into<MappingExpression>, fraction: f64) -> Result<Self> {
        let other = other.into();
        check_fraction(fraction, "mix fraction")?;
        Ok(Self::Mix {
            left: Box::new(self),
            right: Box::new(other),
            fraction,
        })
    }

    /// Build a stage expression with the given optional branches.
    #[must_use]
    pub fn staged(
        start: Option<MappingExpression>,
        after_stat: Option<MappingExpression>,
        after_scale: Option<MappingExpression>,
    ) -> Self {
        Self::Stage {
            start: start.map(Box::new),
            after_stat: after_stat.map(Box::new),
            after_scale: after_scale.map(Box::new),
        }
    }

    /// Add or replace the post-statistic branch of a stage expression.
    #[must_use]
    pub fn after_stat(self, branch: MappingExpression) -> Self {
        match self {
            Self::Stage {
                start,
                after_stat: _,
                after_scale,
            } => Self::Stage {
                start,
                after_stat: Some(Box::new(branch)),
                after_scale,
            },
            other => Self::Stage {
                start: Some(Box::new(other)),
                after_stat: Some(Box::new(branch)),
                after_scale: None,
            },
        }
    }

    /// Add or replace the post-scale branch of a stage expression.
    #[must_use]
    pub fn after_scale(self, branch: MappingExpression) -> Self {
        match self {
            Self::Stage {
                start,
                after_stat,
                after_scale: _,
            } => Self::Stage {
                start,
                after_stat,
                after_scale: Some(Box::new(branch)),
            },
            other => Self::Stage {
                start: Some(Box::new(other)),
                after_stat: None,
                after_scale: Some(Box::new(branch)),
            },
        }
    }

    /// Inspect the concrete node kind.
    #[must_use]
    pub const fn kind(&self) -> MappingExpressionKind {
        match self {
            Self::Input(_) => MappingExpressionKind::Input,
            Self::Stat(_) => MappingExpressionKind::Stat,
            Self::Literal(_) => MappingExpressionKind::Literal,
            Self::Property(_) => MappingExpressionKind::Property,
            Self::Binary { .. } => MappingExpressionKind::Binary,
            Self::Function { .. } => MappingExpressionKind::Function,
            Self::NormalizeMax { .. } => MappingExpressionKind::NormalizeMax,
            Self::WithAlpha { .. } => MappingExpressionKind::WithAlpha,
            Self::Mix { .. } => MappingExpressionKind::Mix,
            Self::Stage { .. } => MappingExpressionKind::Stage,
        }
    }

    /// Read a direct input node.
    pub const fn get_input(&self) -> Option<&MappingInput> {
        if let Self::Input(input) = self {
            Some(input)
        } else {
            None
        }
    }

    /// Read a direct statistical field node.
    pub const fn get_stat(&self) -> Option<&StatField> {
        if let Self::Stat(field) = self {
            Some(field)
        } else {
            None
        }
    }

    /// Direct literal, if present.
    pub const fn get_literal(&self) -> Option<&MappingValue> {
        if let Self::Literal(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// Read a direct base property node.
    pub const fn get_property(&self) -> Option<AestheticProperty> {
        if let Self::Property(property) = self {
            Some(*property)
        } else {
            None
        }
    }

    /// Direct arithmetic node with its original operands.
    pub fn get_binary(&self) -> Option<(MappingOp, &Self, &Self)> {
        if let Self::Binary { op, left, right } = self {
            Some((*op, left, right))
        } else {
            None
        }
    }

    /// Direct peak normalization with the original population choice.
    pub fn get_normalize_max(&self) -> Option<(&Self, &DistributionScope)> {
        if let Self::NormalizeMax { value, scope } = self {
            Some((value, scope))
        } else {
            None
        }
    }

    /// Read a direct alpha transform.
    pub fn get_with_alpha(&self) -> Option<(&Self, f64)> {
        match self {
            Self::WithAlpha { value, alpha } => Some((value, *alpha)),
            _ => None,
        }
    }

    /// Read a direct color mix.
    pub fn get_mix(&self) -> Option<(&Self, &Self, f64)> {
        match self {
            Self::Mix {
                left,
                right,
                fraction,
            } => Some((left, right, *fraction)),
            _ => None,
        }
    }

    /// Read a direct stage declaration.
    pub fn get_stage(&self) -> Option<(Option<&Self>, Option<&Self>, Option<&Self>)> {
        match self {
            Self::Stage {
                start,
                after_stat,
                after_scale,
            } => Some((
                start.as_deref(),
                after_stat.as_deref(),
                after_scale.as_deref(),
            )),
            _ => None,
        }
    }

    /// Visit this declaration and each subexpression in operand order.
    pub fn visit(&self, visit: &mut impl FnMut(&Self)) {
        visit(self);
        match self {
            Self::Input(_) | Self::Stat(_) | Self::Literal(_) | Self::Property(_) => {}
            Self::Binary { left, right, .. } => {
                left.visit(visit);
                right.visit(visit);
            }
            Self::Function { inputs, .. } => {
                for input in inputs.iter() {
                    input.visit(visit);
                }
            }
            Self::NormalizeMax { value, .. } => value.visit(visit),
            Self::WithAlpha { value, .. } => value.visit(visit),
            Self::Mix { left, right, .. } => {
                left.visit(visit);
                right.visit(visit);
            }
            Self::Stage {
                start,
                after_stat,
                after_scale,
            } => {
                if let Some(start) = start {
                    start.visit(visit);
                }
                if let Some(branch) = after_stat {
                    branch.visit(visit);
                }
                if let Some(branch) = after_scale {
                    branch.visit(visit);
                }
            }
        }
    }

    /// Visit every statistical field selected by this expression.
    pub(crate) fn visit_fields(&self, visit: &mut impl FnMut(&StatField)) {
        self.visit(&mut |node| {
            if let Self::Stat(field) = node {
                visit(field);
            }
        });
    }

    pub(super) fn validate_tree(&self) -> Result<()> {
        // Bound both stack depth and work for shared subtrees reused on
        // both sides of an operator or repeated in a recipe.
        fn check(expr: &MappingExpression, depth: usize, remaining: &mut usize) -> Result<()> {
            if depth == 0 || *remaining == 0 {
                return Err(Error::Data(
                    "mapping expression exceeds the nesting or operand limit".into(),
                ));
            }
            *remaining -= 1;
            match expr {
                MappingExpression::Literal(MappingValue::Key(_) | MappingValue::Boolean(_)) => {
                    return Err(Error::Data(
                        "expected a numeric or temporal mapping literal".into(),
                    ))
                }
                MappingExpression::Literal(v) => {
                    v.declaration()?;
                }
                MappingExpression::Binary { left, right, .. } => {
                    check(left, depth - 1, remaining)?;
                    check(right, depth - 1, remaining)?;
                }
                MappingExpression::NormalizeMax { value, .. } => {
                    check(value, depth - 1, remaining)?;
                }
                MappingExpression::Function { inputs, .. } => {
                    if inputs.is_empty() {
                        return Err(Error::Data(
                            "a mapping function needs at least one operand".into(),
                        ));
                    }
                    for input in inputs.iter() {
                        check(input, depth - 1, remaining)?;
                    }
                }
                MappingExpression::WithAlpha { value, alpha } => {
                    check_fraction(*alpha, "with_alpha alpha")?;
                    check(value, depth - 1, remaining)?;
                }
                MappingExpression::Mix {
                    left,
                    right,
                    fraction,
                } => {
                    check_fraction(*fraction, "mix fraction")?;
                    check(left, depth - 1, remaining)?;
                    check(right, depth - 1, remaining)?;
                }
                MappingExpression::Stage {
                    start,
                    after_stat,
                    after_scale,
                } => {
                    for branch in [start, after_stat, after_scale].into_iter().flatten() {
                        check(branch, depth - 1, remaining)?;
                    }
                }
                MappingExpression::Input(_)
                | MappingExpression::Stat(_)
                | MappingExpression::Property(_) => (),
            }
            Ok(())
        }
        let mut remaining = 4096;
        check(self, 64, &mut remaining)
    }

    /// Declared output type on one statistical coordinate target.
    pub(super) fn output(&self, stat: &Stat, target: DataRole) -> Result<ValueType> {
        match self {
            Self::Stat(field) => {
                let info = super::declared_output(stat, target, field)?;
                Ok(ValueType {
                    kind: info.value_type(),
                    unit: info.get_unit().cloned(),
                })
            }
            Self::Literal(value) => value.declaration(),
            Self::Function { inputs, output, .. } => {
                super::function::declaration(stat, target, inputs, *output)
            }
            Self::Binary { op, left, right } => Ok(Arithmetic::new(
                *op,
                &left.output(stat, target)?,
                &right.output(stat, target)?,
            )?
            .output),
            Self::NormalizeMax { value, .. } => value.output(stat, target)?.normalized(),
            Self::Input(_)
            | Self::Property(_)
            | Self::WithAlpha { .. }
            | Self::Mix { .. }
            | Self::Stage { .. } => Err(Error::Data(
                "a statistical coordinate mapping requires a data-stage expression".into(),
            )),
        }
    }

    /// Declared output type of one data-stage leaf inside a paint mapping.
    pub(super) fn paint_output(
        &self,
        stat: &Stat,
        installed: AestheticProperty,
    ) -> Result<ValueType> {
        match self {
            Self::Stat(field) => {
                let info = super::declared_paint_output(stat, installed, field)?;
                Ok(ValueType {
                    kind: info.value_type(),
                    unit: info.get_unit().cloned(),
                })
            }
            Self::Literal(value) => value.declaration(),
            Self::Function { inputs, output, .. } => {
                super::function::paint_declaration(stat, installed, inputs, *output)
            }
            Self::Binary { op, left, right } => Ok(Arithmetic::new(
                *op,
                &left.paint_output(stat, installed)?,
                &right.paint_output(stat, installed)?,
            )?
            .output),
            Self::NormalizeMax { value, .. } => value.paint_output(stat, installed)?.normalized(),
            Self::Input(_)
            | Self::Property(_)
            | Self::WithAlpha { .. }
            | Self::Mix { .. }
            | Self::Stage { .. } => Err(Error::Data(
                "paint data expressions must be scalar statistical operations".into(),
            )),
        }
    }
}

fn check_fraction(value: f64, label: &str) -> Result<()> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(Error::Data(
            format!("{label} must be finite in [0, 1]; got {value}").into(),
        ))
    }
}

/// One data-bearing color leaf in canonical expression order (left to right).
#[derive(Clone, Copy, Debug)]
pub(crate) enum PaintLeaf<'a> {
    /// Original layer input selected at the start stage.
    Input(&'a MappingInput),
    /// Direct statistical field selection.
    Stat(&'a StatField),
    /// Compound statistical data expression evaluated as one color value.
    Derived(&'a MappingExpression),
}

/// Count data leaves in the same order used by runtime evaluation.
pub(crate) fn count_paint_leaves(expression: &MappingExpression) -> usize {
    match expression {
        MappingExpression::Input(_)
        | MappingExpression::Stat(_)
        | MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => 1,
        MappingExpression::Property(_) => 0,
        MappingExpression::WithAlpha { value, .. } => count_paint_leaves(value),
        MappingExpression::Mix { left, right, .. } => {
            count_paint_leaves(left) + count_paint_leaves(right)
        }
        MappingExpression::Stage {
            start,
            after_stat,
            after_scale,
        } => [start, after_stat, after_scale]
            .into_iter()
            .flatten()
            .map(|branch| count_paint_leaves(branch))
            .sum(),
    }
}

/// Collect data leaves in canonical expression order.
pub(crate) fn collect_paint_leaves<'a>(
    expression: &'a MappingExpression,
    out: &mut Vec<PaintLeaf<'a>>,
) {
    match expression {
        MappingExpression::Input(input) => out.push(PaintLeaf::Input(input)),
        MappingExpression::Stat(field) => out.push(PaintLeaf::Stat(field)),
        MappingExpression::Property(_) => {}
        MappingExpression::Literal(_)
        | MappingExpression::Binary { .. }
        | MappingExpression::Function { .. }
        | MappingExpression::NormalizeMax { .. } => out.push(PaintLeaf::Derived(expression)),
        MappingExpression::WithAlpha { value, .. } => collect_paint_leaves(value, out),
        MappingExpression::Mix { left, right, .. } => {
            collect_paint_leaves(left, out);
            collect_paint_leaves(right, out);
        }
        MappingExpression::Stage {
            start,
            after_stat,
            after_scale,
        } => {
            if let Some(branch) = start {
                collect_paint_leaves(branch, out);
            }
            if let Some(branch) = after_stat {
                collect_paint_leaves(branch, out);
            }
            if let Some(branch) = after_scale {
                collect_paint_leaves(branch, out);
            }
        }
    }
}

/// Whether a paint mapping contains statistical data leaves requiring projection.
pub(crate) fn paint_has_projected_leaves(expression: &MappingExpression) -> bool {
    let mut leaves = Vec::new();
    collect_paint_leaves(expression, &mut leaves);
    leaves
        .iter()
        .any(|leaf| !matches!(leaf, PaintLeaf::Input(_)))
}

/// Select an output by its declaration, independently of input column names.
#[must_use]
pub fn after_stat(field: impl Into<StatField>) -> MappingExpression {
    MappingExpression::Stat(field.into())
}

/// Select the element's resolved base visual property.
#[must_use]
pub const fn after_scale(property: AestheticProperty) -> MappingExpression {
    MappingExpression::Property(property)
}

/// Declare a staged mapping beginning with start.
#[must_use]
pub fn stage(start: impl Into<MappingExpression>) -> MappingExpression {
    MappingExpression::Stage {
        start: Some(Box::new(start.into())),
        after_stat: None,
        after_scale: None,
    }
}

impl From<DataRole> for MappingInput {
    fn from(value: DataRole) -> Self {
        Self::Role(value)
    }
}
impl From<DataRoleRef> for MappingInput {
    fn from(value: DataRoleRef) -> Self {
        Self::Bound(value)
    }
}
impl From<BindingSelector> for MappingInput {
    fn from(value: BindingSelector) -> Self {
        Self::Selector(value)
    }
}
impl From<String> for MappingInput {
    fn from(value: String) -> Self {
        Self::Named(value)
    }
}
impl From<&str> for MappingInput {
    fn from(value: &str) -> Self {
        Self::Named(value.to_owned())
    }
}
impl From<AxisValues> for MappingInput {
    fn from(value: AxisValues) -> Self {
        Self::Bound(DataRoleRef::direct(value))
    }
}
impl From<CategoryValues> for MappingInput {
    fn from(value: CategoryValues) -> Self {
        Self::Bound(DataRoleRef::direct(AxisValues::Category(value)))
    }
}
impl From<NumericValues> for MappingInput {
    fn from(value: NumericValues) -> Self {
        Self::Bound(DataRoleRef::direct(AxisValues::Numeric(value)))
    }
}
impl From<&AxisValues> for MappingInput {
    fn from(value: &AxisValues) -> Self {
        Self::Bound(DataRoleRef::direct(value.clone()))
    }
}
impl From<&CategoryValues> for MappingInput {
    fn from(value: &CategoryValues) -> Self {
        Self::Bound(DataRoleRef::direct(AxisValues::Category(value.clone())))
    }
}
impl From<&NumericValues> for MappingInput {
    fn from(value: &NumericValues) -> Self {
        Self::Bound(DataRoleRef::direct(AxisValues::Numeric(value.clone())))
    }
}

impl From<DataRole> for MappingExpression {
    fn from(value: DataRole) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<DataRoleRef> for MappingExpression {
    fn from(value: DataRoleRef) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<BindingSelector> for MappingExpression {
    fn from(value: BindingSelector) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<String> for MappingExpression {
    fn from(value: String) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<&str> for MappingExpression {
    fn from(value: &str) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<AxisValues> for MappingExpression {
    fn from(value: AxisValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<CategoryValues> for MappingExpression {
    fn from(value: CategoryValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<NumericValues> for MappingExpression {
    fn from(value: NumericValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<&AxisValues> for MappingExpression {
    fn from(value: &AxisValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<&CategoryValues> for MappingExpression {
    fn from(value: &CategoryValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<&NumericValues> for MappingExpression {
    fn from(value: &NumericValues) -> Self {
        Self::Input(MappingInput::from(value))
    }
}
impl From<&MappingExpression> for MappingExpression {
    fn from(value: &MappingExpression) -> Self {
        value.clone()
    }
}
