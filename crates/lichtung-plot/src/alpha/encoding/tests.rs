use super::*;
use crate::NumericValues;

fn unit_keys(pairs: &[(&str, &str)]) -> Vec<(RawKey, RawKey)> {
    pairs
        .iter()
        .map(|(field, value)| ((*field).into(), (*value).into()))
        .collect()
}

fn values(coefficients: impl IntoIterator<Item = f64>) -> AlphaValues {
    AlphaValues::new("confidence", coefficients).unwrap()
}

#[test]
fn fixed_alpha_is_not_a_single_bound_observation() {
    let fixed = AlphaEncoding::fixed(0.5).unwrap();
    assert_eq!(fixed.get_fixed(), Some(0.5));
    assert!(fixed.values().is_none());
    assert!(!fixed.is_theme());
    let single = AlphaEncoding::single(values([0.5])).unwrap();
    assert!(single.get_fixed().is_none());
    assert_eq!(single.values().unwrap().values(), &[0.5]);
    assert_ne!(fixed, single);
    let expected = Some(ResolvedAlpha {
        index: None,
        alpha: 0.5,
    });
    let rows = fixed
        .prepare(AlphaUnitKind::Observation, 2, &[], &[])
        .unwrap();
    assert_eq!(rows.observation(0, 10).unwrap(), expected);
    assert_eq!(rows.observation(1, 20).unwrap(), expected);
    assert!(rows.observation(2, 30).is_err());
    assert_eq!(
        fixed
            .prepare(AlphaUnitKind::Single, 0, &[], &[])
            .unwrap()
            .single()
            .unwrap(),
        expected
    );
    assert_eq!(
        fixed
            .prepare(AlphaUnitKind::Series, 0, &["group".into()], &[])
            .unwrap()
            .keyed(&unit_keys(&[("group", "A")]))
            .unwrap(),
        expected
    );
    assert_eq!(
        fixed
            .prepare(AlphaUnitKind::Bin, 0, &[], &[])
            .unwrap()
            .bin((0.0, 1.0), &[])
            .unwrap(),
        expected
    );
    for alpha in [-0.01, 1.01, 195.0, f64::NAN, f64::INFINITY] {
        assert!(AlphaEncoding::fixed(alpha).is_err());
    }
}

#[test]
fn keyed_alpha_canonicalizes_field_order_but_preserves_raw_tuple_value_associations() {
    let group = CategoryValues::new("group", ["A  B", "A B"]).unwrap();
    let facet = CategoryValues::new("experiment", ["left", "right"]).unwrap();
    let encoded = AlphaEncoding::keyed([facet, group], values([0., 0.75])).unwrap();
    let prepared = encoded
        .prepare(
            AlphaUnitKind::Series,
            2,
            &["group".into()],
            &["experiment".into()],
        )
        .unwrap();
    assert_eq!(
        prepared
            .keyed(&unit_keys(&[("group", "A B"), ("experiment", "right")]))
            .unwrap(),
        Some(ResolvedAlpha {
            index: Some(1),
            alpha: 0.75
        })
    );
    assert!(matches!(
        prepared.keyed(&unit_keys(&[("experiment", "left"), ("group", "A B")])),
        Err(Error::Data(_))
    ));
}

#[test]
fn bin_readback_retains_original_bounds_order_and_sign() {
    let encoded = AlphaEncoding::bins(
        Bounds::new(
            NumericValues::new("lower", [1., -0.]),
            NumericValues::new("upper", [2., 1.]),
        ),
        [],
        values([0.75, 0.25]),
    )
    .unwrap();
    let (bounds, facets, values) = encoded.get_bins().unwrap();
    assert!(facets.is_empty());
    assert_eq!(
        bounds.lower().get(1).flatten().unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(values.values(), &[0.75, 0.25]);
    let prepared = encoded.prepare(AlphaUnitKind::Bin, 0, &[], &[]).unwrap();
    assert_eq!(prepared.bin((0., 1.), &[]).unwrap().unwrap().index, Some(1));
}
