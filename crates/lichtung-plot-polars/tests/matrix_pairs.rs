use lichtung_plot_polars as pl;
use pl::data::{BindingSelector, DataPayload, DataRole, RawKey};
use pl::formatting::NumericTarget;
use pl::{AdapterError, Matrix, NumericFormat};
use polars_core::prelude::{df, NamedFrom, Series};

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one adapter test covers named axes, validity, corner, labels, metadata and discovery policy"
)]
fn matrix_pairs_bind_named_axes_with_validity_keys_and_discovery_metadata() {
    let frame = df!(
        "A" => [Some(10.), None, Some(13.)],
        "B" => [Some(20.), Some(21.), Some(22.)],
        "C" => [Some(30.), Some(31.), Some(35.)],
        "label" => ["x", "y", "z"],
    )
    .unwrap();
    let adapted = Matrix::pairs_from_data(&frame, ["C", "A"], ["A", "B"]).unwrap();
    let data = adapted.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(vars.len(), 3);
    let xs = vars.x_variables();
    let ys = vars.y_variables().collect::<Vec<_>>();
    assert_eq!(
        xs.iter().map(|v| v.key.clone()).collect::<Vec<_>>(),
        [RawKey::from("C"), RawKey::from("A")]
    );
    assert_eq!(
        ys.iter().map(|v| v.key.clone()).collect::<Vec<_>>(),
        [RawKey::from("A"), RawKey::from("B")]
    );
    // Field A appears on both axes: one materialization, identical values and slots.
    assert_eq!(xs[1].values, ys[0].values);
    assert_eq!(xs[1].values.get_source(), ys[0].values.get_source());
    assert_eq!(
        (0..3)
            .map(|slot| ys[0].values.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(1), Some(3), Some(5)]
    );
    assert_eq!(xs[1].values.get(1), Some(None));
    assert_eq!(
        ys[1].values.iter().collect::<Vec<_>>(),
        [Some(20.), Some(21.), Some(22.)]
    );
    assert_eq!(
        xs[1].values.get_source().selector(),
        Some(&BindingSelector::Keys(vec![
            RawKey::from("C"),
            RawKey::from("A")
        ]))
    );
    assert_eq!(
        ys[1].values.get_source().selector(),
        Some(&BindingSelector::Keys(vec![
            RawKey::from("A"),
            RawKey::from("B")
        ]))
    );

    let adapted = adapted.corner(true);
    let data = adapted.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert!(vars.is_corner());
    let names = vars
        .variables()
        .iter()
        .map(|v| v.values.raw_name().to_owned())
        .collect::<Vec<_>>();
    let format = NumericFormat::default().prefix("x:").unwrap();
    let adapted = adapted
        .matrix_tick_format("A", format.clone())
        .unwrap()
        .column_labels(["See", "Ay", "Bee"])
        .unwrap();
    assert_eq!(
        adapted
            .get_numeric_format(NumericTarget::matrix_tick("A"))
            .unwrap(),
        Some(&format)
    );
    assert!(adapted
        .clone()
        .matrix_tick_format("missing", format)
        .is_err());
    assert_eq!(adapted.get_labels().resolve(&names[0]).unwrap(), "See");
    assert_eq!(adapted.get_labels().resolve(&names[2]).unwrap(), "Bee");
    let (plot, metadata) = adapted.into_parts();
    let restored = Matrix::from_parts(plot, metadata)
        .column_labels(["A1", "B1", "C1"])
        .unwrap();
    assert_eq!(restored.get_labels().resolve(&names[1]).unwrap(), "B1");

    assert!(matches!(
        Matrix::pairs_from_data(&frame, [] as [&str; 0], ["A"]),
        Err(AdapterError::Binding { .. })
    ));
    assert!(matches!(
        Matrix::pairs_from_data(&frame, ["A", "A"], ["B"]),
        Err(AdapterError::Binding { .. })
    ));
    assert!(Matrix::pairs_from_data(&frame, ["missing"], ["A"]).is_err());
    assert!(Matrix::pairs_from_data(&frame, .., ..).is_err());
    assert!(Matrix::pairs_from_data(&frame, ["C"], ["C"])
        .unwrap()
        .preflight()
        .is_ok());
    let other = Series::new("A".into(), [1., 1., 1.]);
    assert!(Matrix::pairs_from_data(&frame, ["A"], [&other])
        .unwrap()
        .preflight()
        .is_err());

    // Explicit square discovery still uses its original dynamic numeric policy.
    let discovered = Matrix::numeric_from_data(&frame).unwrap();
    let data = discovered.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(vars.len(), 3);
    assert_eq!(
        vars.x_variables()[0].values.get_source().selector(),
        Some(&BindingSelector::NumericOnly)
    );
}
