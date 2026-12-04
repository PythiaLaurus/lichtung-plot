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
#[expect(
    clippy::too_many_lines,
    reason = "one exact binding witness covers canonical keys, invalid schema and distinct Unicode identity"
)]
#[expect(
    clippy::float_cmp,
    reason = "the retained coefficient must equal the authored value exactly"
)]
fn keyed_alpha_canonicalizes_field_order_but_preserves_raw_tuple_value_associations() {
    let group = CategoryValues::new("group", ["A  B", "A B", "unused"]).unwrap();
    let facet = CategoryValues::new("experiment", ["left", "right", "pooled"]).unwrap();
    let encoded = AlphaEncoding::keyed(
        [group.clone(), facet.clone()],
        values([0.0, 230.0 / 255.0, 17.0 / 255.0]),
    )
    .unwrap();
    let (keys, _) = encoded.get_keyed().unwrap();
    assert_eq!(keys.columns()[0].key, crate::data::RawKey::from("group"));
    assert_eq!(
        keys.columns()[1].key,
        crate::data::RawKey::from("experiment")
    );
    assert_eq!(
        encoded,
        AlphaEncoding::keyed([facet, group], values([0.0, 230.0 / 255.0, 17.0 / 255.0])).unwrap()
    );
    let prepared = encoded
        .prepare(
            AlphaUnitKind::Series,
            100,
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
            alpha: 230.0 / 255.0
        })
    );
    assert_eq!(
        prepared
            .keyed(&unit_keys(&[
                ("experiment", "left"),
                ("group", "A  B"),
                ("group", "A  B")
            ]))
            .unwrap(),
        Some(ResolvedAlpha {
            index: Some(0),
            alpha: 0.0
        })
    );
    assert!(matches!(
        prepared.keyed(&unit_keys(&[("experiment", "left"), ("group", "A B")])),
        Err(Error::Data(_))
    ));
    assert!(prepared
        .keyed(&unit_keys(&[
            ("experiment", "left"),
            ("group", "A  B"),
            ("group", "A B")
        ]))
        .is_err());
    assert!(prepared.keyed(&unit_keys(&[("group", "A B")])).is_err());
    assert!(encoded
        .prepare(
            AlphaUnitKind::Series,
            100,
            &["unknown".into()],
            &["experiment".into(), "group".into()]
        )
        .is_err());
    assert!(encoded
        .prepare(AlphaUnitKind::Aggregate, 100, &["group".into()], &[])
        .is_err());
    assert!(AlphaEncoding::keyed([], values([])).is_err());
    assert!(AlphaEncoding::keyed(
        [CategoryValues::new("group", ["A", "A"]).unwrap()],
        values([0.0, 1.0])
    )
    .is_err());
    assert!(AlphaEncoding::keyed(
        [
            CategoryValues::new("group", ["A"]).unwrap(),
            CategoryValues::new("group", ["B"]).unwrap()
        ],
        values([17.0 / 255.0])
    )
    .is_err());
    assert!(AlphaEncoding::keyed(
        [CategoryValues::nullable("group", [Some("A"), None]).unwrap()],
        values([0.0, 1.0])
    )
    .is_err());
    assert!(
        AlphaEncoding::keyed([CategoryValues::new("group", ["A"]).unwrap()], values([])).is_err()
    );
    let empty = AlphaEncoding::keyed(
        [CategoryValues::new("group", std::iter::empty::<&str>()).unwrap()],
        values([]),
    )
    .unwrap();
    let empty = empty
        .prepare(AlphaUnitKind::Aggregate, 100, &["group".into()], &[])
        .unwrap();
    assert!(empty.keyed(&unit_keys(&[("group", "A")])).is_err());
    let unicode = AlphaEncoding::keyed(
        [CategoryValues::new("group", ["é", "e\u{301}"]).unwrap()],
        values([90.0 / 255.0, 170.0 / 255.0]),
    )
    .unwrap()
    .prepare(AlphaUnitKind::Aggregate, 100, &["group".into()], &[])
    .unwrap();
    assert_eq!(
        unicode
            .keyed(&unit_keys(&[("group", "é")]))
            .unwrap()
            .unwrap()
            .alpha,
        90.0 / 255.0
    );
    assert_eq!(
        unicode
            .keyed(&unit_keys(&[("group", "e\u{301}")]))
            .unwrap()
            .unwrap()
            .alpha,
        170.0 / 255.0
    );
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
