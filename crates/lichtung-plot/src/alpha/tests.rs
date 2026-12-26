use super::*;

#[test]
fn all_alpha_factories_check_the_same_coefficient_range() -> Result<()> {
    let direct = AlphaValues::new("actual", [0., 0.5, 128. / 255., 1.])?;
    assert_eq!(direct.values(), [0., 0.5, 128. / 255., 1.]);
    assert_eq!(direct.semantics(), AlphaSemantics::Undeclared);
    assert!(AlphaValues::new("invalid", [1.0_f64.next_up()]).is_err());
    assert!(AlphaValues::try_from(NumericValues::nullable("missing", [None])).is_err());

    let data = || NumericValues::new("confidence", [0.5]);
    // Unused endpoints and intervals still belong to the declaration.
    assert!(AlphaValues::linear(data(), (0., 1.), (0., -0.1)).is_err());
    assert!(AlphaValues::continuous(data(), (0., 1.), |_| f64::NAN).is_err());
    assert!(AlphaValues::threshold(data(), [0.], [1.5, 0.5]).is_err());
    let categories = CategoryValues::new("class", ["A"])?;
    assert!(AlphaValues::categorical(categories.clone(), |_| f64::INFINITY).is_err());
    let a = AlphaValues::categorical(categories.clone(), |_| 0.5)?;
    assert!(!a.same_declaration(&AlphaValues::categorical(categories, |_| 128. / 255.)?));
    Ok(())
}

#[test]
fn linear_alpha_preserves_coefficients_without_quantization() -> Result<()> {
    let domain = (0., 1.);
    let source = NumericValues::new("confidence", [-1., 0.25, 0.5, 2.]);
    let alpha = AlphaValues::linear(source, domain, (0.75, 0.25))?;
    assert_eq!(alpha.values(), [0.75, 0.625, 0.5, 0.25]);
    assert_eq!(alpha.semantics(), AlphaSemantics::Continuous);

    let linear = |x, lo, hi| AlphaValues::linear(NumericValues::new("x", [x]), (lo, hi), domain);
    // Literal subtraction overflows; dividing both endpoints by two first
    // instead would lose a subnormal midpoint.
    assert_eq!(
        linear(-f64::MAX / 2., -f64::MAX, f64::MAX)?.get(0),
        Some(0.25)
    );
    assert_eq!(
        linear(f64::from_bits(1), 0., f64::from_bits(2))?.get(0),
        Some(0.5)
    );
    let next = 1.0_f64.next_up();
    let adjacent = linear(1., 1., next)?;
    assert_eq!(adjacent.examples(), [(1., 0.), (next, 1.)]);
    assert_ne!(
        adjacent.declaration.labels[0],
        adjacent.declaration.labels[1]
    );
    assert!(linear(0., 1., 1.).is_err());
    assert!(linear(0., 1., 0.).is_err());
    assert!(linear(0., 0., f64::INFINITY).is_err());
    let fraction = crate::numeric::mapping::normalized_fraction;
    assert_eq!(fraction((-0., 0.), 10.)?.to_bits(), 0.5_f64.to_bits());
    assert!(fraction(domain, f64::NAN).is_err());
    assert!(fraction((1., 0.), 0.5).is_err());
    Ok(())
}

#[test]
fn log_alpha_maps_positive_coordinates_without_broadening_or_losing_clipped_members() -> Result<()>
{
    let raw = [0.1, 10., 1000., 100_000.];
    let alpha = AlphaValues::log10(NumericValues::new("quality", raw), (1., 10_000.), (0., 1.))?;
    assert_eq!(alpha.values(), [0., 0.25, 0.75, 1.]);
    assert!(alpha.get_numeric_source().unwrap().iter().eq(raw.map(Some)));
    assert_eq!(
        alpha.get_mapping(),
        &AlphaMapping::Log10 {
            domain: [1., 10_000.],
            range: [0., 1.]
        }
    );
    // The legend samples the original domain, including its arithmetic midpoint.
    assert!(alpha
        .examples()
        .iter()
        .map(|(x, _)| *x)
        .eq([1., 2500.75, 5000.5, 7500.25, 10_000.]));
    for domain in [(0., 1.), (f64::MAX.next_down(), f64::MAX)] {
        assert!(AlphaValues::log10(NumericValues::new("bad", []), domain, (0., 1.)).is_err());
    }
    let error = AlphaValues::log10(NumericValues::new("bad", [10., -0.]), (1., 100.), (0., 1.))
        .unwrap_err();
    assert!(
        matches!(error, Error::Data(_)) && error.to_string().contains("index 1"),
        "{error}"
    );
    Ok(())
}

#[test]
fn custom_continuous_materializes_each_sorted_clamped_coordinate_and_truthful_example_once(
) -> Result<()> {
    let mut calls = Vec::new();
    let source = NumericValues::new("reliability", [2., 0.125, -0., -1., 0.125, 0.5, 0.]);
    let alpha = AlphaValues::continuous(source, (0., 1.), |x| {
        calls.push(x.to_bits());
        if x < 0.5 {
            0.
        } else {
            0.875
        }
    })?;
    assert_eq!(
        calls,
        [0.0_f64, 0.125, 0.25, 0.5, 0.75, 1.].map(f64::to_bits)
    );
    assert_eq!(alpha.values(), [0.875, 0., 0., 0., 0., 0.875, 0.]);
    assert_eq!(
        alpha.examples(),
        [
            (0., 0.),
            (0.25, 0.),
            (0.5, 0.875),
            (0.75, 0.875),
            (1., 0.875)
        ]
    );
    let selected = alpha.select([2, 0, 2])?;
    assert_eq!(
        selected.get_mapping(),
        &AlphaMapping::Continuous {
            domain: [0., 1.],
            evaluated: vec![
                (0., 0.),
                (0.125, 0.),
                (0.25, 0.),
                (0.5, 0.875),
                (0.75, 0.875),
                (1., 0.875)
            ],
        }
    );
    let original = selected.get_numeric_source().unwrap();
    assert!(original
        .iter()
        .map(|x| x.unwrap().to_bits())
        .eq([-0.0_f64, 2., -0.].map(f64::to_bits)));
    let bad = NumericValues::new("bad", [0.25, f64::NAN]);
    let error =
        AlphaValues::continuous(bad, (0., 1.), |_| panic!("incomplete validation")).unwrap_err();
    assert!(
        matches!(error, Error::Data(_)) && error.to_string().contains("index 1"),
        "{error}"
    );
    Ok(())
}

#[test]
fn categorical_alpha_owns_first_observed_raw_categories_and_rejects_nulls_before_callbacks(
) -> Result<()> {
    let mut calls = Vec::new();
    let source = CategoryValues::new("method", ["A  B", "é", "A B", "e\u{301}", "A  B"])?;
    let alpha = AlphaValues::categorical(source, |raw| {
        calls.push(raw.to_owned());
        [0., 0.25, 0.5, 1.][calls.len() - 1]
    })?;
    assert_eq!(calls, ["A  B", "é", "A B", "e\u{301}"]);
    assert_eq!(alpha.semantics(), AlphaSemantics::Categorical);
    assert_eq!(alpha.values(), [0., 0.25, 0.5, 1., 0.]);
    let selected = alpha.select([3, 0, 3])?;
    assert_eq!(selected.values(), [1., 0., 1.]);
    let original = selected
        .get_category_source()
        .unwrap()
        .get_strings()
        .unwrap();
    assert!(original
        .iter()
        .eq(["e\u{301}", "A  B", "e\u{301}"].map(Some)));
    let expected = calls
        .into_iter()
        .map(RawKey::String)
        .zip([0., 0.25, 0.5, 1.])
        .collect();
    assert_eq!(selected.get_mapping(), &AlphaMapping::Categorical(expected));
    let bad = CategoryValues::nullable("bad", [Some("valid"), None])?;
    let error = AlphaValues::categorical(bad, |_| panic!("incomplete validation")).unwrap_err();
    assert!(
        matches!(error, Error::Data(_)) && error.to_string().contains("index 1"),
        "{error}"
    );
    Ok(())
}

#[test]
fn thresholds_assign_equality_to_the_right_and_store_distinct_whole_set_boundary_labels(
) -> Result<()> {
    let source = NumericValues::new("signal", [-1., -0., 0.5, 1.]);
    let alpha = AlphaValues::threshold(source, [0., 1.], [0., 0.25, 1.])?;
    assert_eq!(alpha.semantics(), AlphaSemantics::Threshold);
    assert_eq!(alpha.get_threshold_indices().unwrap(), [0, 1, 1, 2]);
    assert_eq!(alpha.declaration.labels, ["< 0", "[0, 1)", ">= 1"]);
    let selected = alpha.select([3, 0, 3])?;
    assert_eq!(selected.values(), [1., 0., 1.]);
    assert_eq!(selected.get_threshold_indices().unwrap(), [2, 0, 2]);
    assert_eq!(selected.get_mapping(), alpha.get_mapping());

    let empty = || NumericValues::new("signal", []);
    let single = AlphaValues::threshold(empty(), [], [0.25])?;
    assert_eq!(single.declaration.labels, ["all values"]);
    let next = 1.0_f64.next_up();
    let close = AlphaValues::threshold(empty(), [1., next], [0., 0.5, 1.])?;
    let [first, middle, last] = close.declaration.labels.as_slice() else {
        panic!("three intervals")
    };
    let lo = first.strip_prefix("< ").unwrap();
    let hi = last.strip_prefix(">= ").unwrap();
    assert_ne!(lo, hi);
    assert_eq!(middle, &format!("[{lo}, {hi})"));
    assert!(AlphaValues::threshold(empty(), [0.], [1.]).is_err());
    for boundaries in [[f64::NAN, 1.], [1., 0.], [-0., 0.]] {
        assert!(AlphaValues::threshold(empty(), boundaries, [0., 0.5, 1.]).is_err());
    }
    Ok(())
}

#[test]
fn alpha_guide_members_identify_declared_raw_samples_and_intervals() {
    let samples = AlphaValues::linear(
        NumericValues::new("quality", [0.0, 1.0, 2.0]),
        (0.0, 2.0),
        (0.5, 0.5),
    )
    .unwrap();
    let examples = samples
        .guide_examples([ResolvedAlpha {
            index: Some(0),
            alpha: 0.5,
        }])
        .unwrap();
    assert_eq!(
        examples
            .iter()
            .map(|example| example.key.clone())
            .collect::<Vec<_>>(),
        [0., 0.5, 1., 1.5, 2.].map(|raw| AlphaExampleKey::Sample(RawKey::Float(raw)))
    );
    assert!(examples
        .iter()
        .all(|example| example.alpha.to_bits() == 0.5_f64.to_bits()));

    let source = NumericValues::new("quality", [-1.0, 0.0, 1.0]);
    let alpha = AlphaValues::threshold(source.clone(), [-0.0, 1.0], [0.5; 3]).unwrap();
    let other = AlphaValues::threshold(source, [0.0, 1.0], [0.5; 3]).unwrap();
    assert!(!alpha.same_declaration(&other));
    let examples = alpha
        .guide_examples((0..3).map(|index| ResolvedAlpha {
            index: Some(index),
            alpha: 0.5,
        }))
        .unwrap();
    assert_eq!(
        examples[0].key,
        AlphaExampleKey::Interval {
            lower: None,
            upper: Some(RawKey::Float(-0.0)),
        }
    );
    assert_eq!(
        examples[1].key,
        AlphaExampleKey::Interval {
            lower: Some(RawKey::Float(-0.0)),
            upper: Some(RawKey::Float(1.0)),
        }
    );
    assert_eq!(
        examples[2].key,
        AlphaExampleKey::Interval {
            lower: Some(RawKey::Float(1.0)),
            upper: None,
        }
    );
}

#[test]
fn standalone_alpha_mapping_evaluates_sorted_samples_once_and_stops_on_errors() {
    let mut calls = Vec::new();
    let mapping = AlphaMapping::continuous((0., 1.), [0.5, 0.125, 0.5], |value| {
        calls.push(value);
        0.25 + value * 0.5
    })
    .unwrap();
    assert_eq!(calls, [0., 0.125, 0.25, 0.5, 0.75, 1.]);
    assert_eq!(
        mapping,
        AlphaMapping::Continuous {
            domain: [0., 1.],
            evaluated: [0., 0.125, 0.25, 0.5, 0.75, 1.]
                .map(|value| (value, 0.25 + value * 0.5))
                .to_vec(),
        }
    );

    let mut called = false;
    let error = AlphaMapping::continuous((0., 1.), [2.], |_| {
        called = true;
        0.5
    })
    .unwrap_err();
    assert!(matches!(error, Error::Data(_)) && !called);

    let mut seen = Vec::new();
    let error = AlphaMapping::continuous((0., 1.), [], |value| {
        seen.push(value);
        if value.to_bits() == 0.25_f64.to_bits() {
            1.5
        } else {
            0.5
        }
    })
    .unwrap_err();
    assert!(matches!(error, Error::Data(_)));
    assert_eq!(seen, [0., 0.25]);
}
