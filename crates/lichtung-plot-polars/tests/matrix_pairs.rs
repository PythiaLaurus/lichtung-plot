use lichtung_plot_polars as pl;
use pl::data::{BindingSelector, DataPayload, DataRole, RawKey};
use pl::Matrix;
use polars_core::prelude::df;

#[test]
fn matrix_pairs_share_named_capture_and_keep_axis_selectors() {
    let frame = df!(
        "A" => [Some(10.), None, Some(13.)],
        "B" => [Some(20.), Some(21.), Some(22.)],
        "C" => [Some(30.), Some(31.), Some(35.)],
        "label" => ["x", "y", "z"],
    )
    .unwrap();
    let adapted = Matrix::pairs_from_data(&frame, ["C", "A"], ["A", "B"])
        .unwrap()
        .corner(true);
    let data = adapted.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(vars.len(), 3);
    assert!(vars.is_corner());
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
    // Shared field A: one capture, identical slots and original selector metadata.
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
}
