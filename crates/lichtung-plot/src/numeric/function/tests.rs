use std::sync::Arc;

use crate::numeric::source::NumericBinding;
use crate::{
    formatting::{NumericLabels, NumericOperand, NumericPurpose, NumericRole},
    NumericFormat,
};

fn with_source<T>(visit: impl FnOnce(NumericBinding<'_>) -> T) -> T {
    let plot = crate::Plot::scatter(
        crate::NumericValues::new("x", [0.0, 1.0]),
        crate::NumericValues::new("y", [0.0, 1.0]),
    )
    .erase();
    let operation = crate::font::canonical::OperationContext::new();
    let scope = crate::orchestrator::registration::Scope::new(
        plot.description(),
        &operation,
        0,
        crate::layout::ComponentAddress::root()
            .child(crate::layout::AddressRole::PlotBody, 0)
            .unwrap(),
        crate::orchestrator::registration::RowSelection::Full,
        None,
        None,
    )
    .unwrap();
    let rows = crate::data::source::RowSourceContext::new(plot.description(), &scope, &operation);
    visit(
        scope
            .numeric_binding(plot.description(), &rows, &operation)
            .unwrap(),
    )
}

#[test]
fn equal_operands_still_receive_separate_callback_indices() {
    with_source(|source| {
        let context = source
            .indexed(
                &[1., 1.].map(|v| crate::numeric::operand::Operand::number(v, false)),
                NumericRole::XAxis,
                NumericPurpose::ActualSet,
                None,
            )
            .unwrap();
        let format = NumericFormat::default().value_function(|ctx| Ok(ctx.index().to_string()));
        let set = format
            .materialize(source.operation, context, true)
            .unwrap()
            .unwrap();
        assert_eq!(set.labels, ["0", "1"]);
    });
}

#[test]
fn a_short_callback_result_cannot_truncate_the_tick_set() {
    with_source(|source| {
        let context = source
            .indexed(
                &[1., 2.].map(|v| crate::numeric::operand::Operand::number(v, false)),
                NumericRole::XAxis,
                NumericPurpose::ActualSet,
                None,
            )
            .unwrap();
        let short =
            NumericFormat::default().set_function(|_| Ok(NumericLabels::new(vec!["one".into()])));
        assert!(matches!(
            short.materialize(source.operation, context, true),
            Err(crate::Error::Data(_))
        ));
    });
}

#[test]
fn integer_annotations_preserve_adjacent_values_and_distinguish_explicit_precision() {
    use crate::data::ExactInteger;
    use crate::numeric::{operand::Operand, set::NumericPresentation};

    with_source(|source| {
        let members = [
            Operand::from(ExactInteger::from(1_u64 << 53)),
            Operand::from(ExactInteger::from((1_u64 << 53) + 1)),
        ];
        let context = source
            .indexed(
                &members,
                NumericRole::XAxis,
                NumericPurpose::ActualSet,
                None,
            )
            .unwrap();
        let omitted = NumericPresentation::annotations(None, source, context.clone()).unwrap();
        assert_eq!(omitted.set.labels, ["9007199254740992", "9007199254740993"]);
        let explicit = NumericPresentation::annotations(
            Some(&Arc::new(NumericFormat::default())),
            source,
            context,
        )
        .unwrap();
        assert_eq!(
            explicit.set.labels,
            ["9007199254740992.00", "9007199254740993.00"]
        );
    });
}

#[test]
fn integer_callback_and_signed_prefix_carry_see_the_same_low_bit() {
    use crate::data::ExactInteger;
    use crate::formatting::{NumericPrefixes, NumericPromotion, NumericRounding, NumericSelection};
    use crate::numeric::operand::Operand;

    with_source(|source| {
        let format = NumericFormat::from_specifier(".0f")
            .unwrap()
            .prefixes(
                NumericPrefixes::si(
                    NumericSelection::WholeSet,
                    NumericPromotion::PromoteOnRounding,
                )
                .unwrap(),
            )
            .unwrap()
            .rounding(NumericRounding::Floor)
            .unwrap()
            .set_function(|context| {
                let NumericOperand::Integer(value) = context.values()[0].operand() else {
                    panic!("lost exact integer");
                };
                let suffix = context.common_factors().unwrap().suffix();
                let builtin = context.format_builtin()?;
                Ok(NumericLabels::new(vec![format!(
                    "{}:{suffix}:{}",
                    value.to_i128().unwrap(),
                    builtin.labels()[0]
                )]))
            });
        // Both inputs would be identical as binary64. Only the second crosses
        // the signed floor boundary, even with the same occurrence and policy.
        let label = |value: i64| {
            let context = source
                .indexed(
                    &[Operand::from(ExactInteger::from(value))],
                    NumericRole::XAxis,
                    NumericPurpose::ActualSet,
                    None,
                )
                .unwrap();
            format
                .materialize(source.operation, context, false)
                .unwrap()
                .unwrap()
                .labels
        };
        assert_eq!(
            label(-999_000_000_000_000_000),
            ["-999000000000000000:P:-999P"]
        );
        assert_eq!(
            label(-999_000_000_000_000_001),
            ["-999000000000000001:E:-1E"]
        );
    });
}
