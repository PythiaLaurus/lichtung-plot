//! Statistical expression declarations and their complete field dependencies.
use super::value::{Arithmetic, ValueType};
use super::{declared_output, MappingExpression as Expr, MappingOp, MappingValue};
use crate::{
    data::{source::source_arc, DataRole},
    stats::{DistributionScope, Stat, StatField},
    Error, Result,
};

impl Expr {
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

    /// Direct literal, if present.
    pub const fn get_literal(&self) -> Option<&MappingValue> {
        if let Self::Literal(value) = self {
            Some(value)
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

    /// Visit the declaration itself and each subexpression in operand order.
    pub fn visit(&self, visit: &mut impl FnMut(&Self)) {
        visit(self);
        match self {
            Self::Stat(_) | Self::Literal(_) => (),
            Self::Function { inputs, .. } => {
                for input in inputs.iter() {
                    input.visit(visit);
                }
            }
            Self::Binary { left, right, .. } => {
                left.visit(visit);
                right.visit(visit);
            }
            Self::NormalizeMax { value, .. } => value.visit(visit),
        }
    }

    pub(super) fn visit_fields(&self, visit: &mut impl FnMut(&StatField)) {
        self.visit(&mut |node| {
            if let Self::Stat(field) = node {
                visit(field);
            }
        });
    }

    pub(super) fn validate_tree(&self) -> Result<()> {
        // Bound both stack depth and work for shared subtrees reused on
        // both sides of an operator. Check before descending into operands.
        fn check(expr: &Expr, depth: usize, remaining: &mut usize) -> Result<()> {
            if depth == 0 || *remaining == 0 {
                return Err(Error::Data(
                    "mapping expression exceeds the nesting or operand limit".into(),
                ));
            }
            *remaining -= 1;
            match expr {
                Expr::Literal(MappingValue::Key(_) | MappingValue::Boolean(_)) => {
                    return Err(Error::Data(
                        "expected a numeric or temporal mapping literal".into(),
                    ))
                }
                Expr::Literal(v) => {
                    v.declaration()?;
                }
                Expr::Binary { left, right, .. } => {
                    check(left, depth - 1, remaining)?;
                    check(right, depth - 1, remaining)?;
                }
                Expr::NormalizeMax { value, .. } => check(value, depth - 1, remaining)?,
                Expr::Function { inputs, .. } => {
                    if inputs.is_empty() {
                        return Err(Error::Data(
                            "a mapping function needs at least one operand".into(),
                        ));
                    }
                    for input in inputs.iter() {
                        check(input, depth - 1, remaining)?;
                    }
                }
                Expr::Stat(_) => (),
            }
            Ok(())
        }
        let mut remaining = 4096;
        check(self, 64, &mut remaining)
    }

    pub(super) fn output(&self, stat: &Stat, target: DataRole) -> Result<ValueType> {
        match self {
            Self::Stat(field) => {
                let info = declared_output(stat, target, field)?;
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
        }
    }
}
