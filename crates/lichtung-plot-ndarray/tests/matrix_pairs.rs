use lichtung_plot_ndarray as nd;
use nd::binding::{ArraySource, BindingMetadata, ColumnProjection};
use nd::data::{DataPayload, DataRole, RawKey};
use nd::formatting::NumericTarget;
use nd::{AdapterError, Matrix, NumericFormat};
use ndarray::{array, s};

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one adapter test covers rectangular axes, shared captures, labels, metadata and rejection paths"
)]
fn matrix_pairs_bind_ordered_axes_with_shared_capture_and_metadata() {
    let raw = array![
        [10., 20., 30., 99.],
        [11., 21., 31., 98.],
        [13., 22., 35., 97.],
    ];
    let values = raw.slice(s![..;-1, ..]);
    let present = array![
        [true, true, true, true],
        [true, false, true, true],
        [true, true, true, true],
    ];
    let adapted = Matrix::pairs_from_data((values, present.view()), [2, 0], [0, 1]).unwrap();
    let data = adapted.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(vars.len(), 3);
    let xs = vars.x_variables();
    let ys = vars.y_variables().collect::<Vec<_>>();
    assert_eq!(
        xs.iter().map(|v| v.key.clone()).collect::<Vec<_>>(),
        [
            RawKey::Integer(2usize.into()),
            RawKey::Integer(0usize.into())
        ]
    );
    assert_eq!(
        ys.iter().map(|v| v.key.clone()).collect::<Vec<_>>(),
        [
            RawKey::Integer(0usize.into()),
            RawKey::Integer(1usize.into())
        ]
    );
    // Column 0 is shared between axes: one capture and identical native values.
    assert_eq!(xs[1].values, ys[0].values);
    assert_eq!(xs[1].values.get_source(), ys[0].values.get_source());
    assert_eq!(
        (0..3)
            .map(|slot| ys[0].values.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(1), Some(3), Some(5)]
    );
    assert_eq!(xs[1].values.get(1), Some(Some(11.)));
    assert_eq!(xs[0].values.get(1), Some(Some(31.)));
    assert_eq!(ys[1].values.get(1), Some(None));
    assert_eq!(
        ys[1].values.iter().collect::<Vec<_>>(),
        [Some(22.), None, Some(20.)]
    );
    assert_eq!(
        xs[0].values.get_source().selected_indices(),
        Some(&[2, 0][..])
    );
    assert_eq!(
        ys[1].values.get_source().selected_indices(),
        Some(&[0, 1][..])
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
        .matrix_tick_format(2, format.clone())
        .unwrap()
        .column_labels(["Two", "Zero", "One"])
        .unwrap();
    assert_eq!(
        adapted
            .get_numeric_format(NumericTarget::matrix_tick(2))
            .unwrap(),
        Some(&format)
    );
    assert!(adapted.clone().matrix_tick_format(9, format).is_err());
    assert_eq!(adapted.get_labels().resolve(&names[0]).unwrap(), "Two");
    assert_eq!(adapted.get_labels().resolve(&names[2]).unwrap(), "One");

    let (native, metadata) = adapted.into_parts();
    let restored = Matrix::from_parts(native.clone(), metadata)
        .column_labels(["A", "B", "C"])
        .unwrap();
    assert_eq!(restored.get_labels().resolve(&names[2]).unwrap(), "C");
    let restored_metadata = BindingMetadata::restore_collection(&native)
        .unwrap()
        .unwrap();
    let restored = Matrix::from_parts(native, restored_metadata)
        .column_labels(["D", "E", "F"])
        .unwrap();
    assert_eq!(restored.get_labels().resolve(&names[1]).unwrap(), "E");

    assert!(matches!(
        Matrix::pairs_from_data(raw.view(), [] as [usize; 0], [0]),
        Err(AdapterError::Binding { .. })
    ));
    assert!(matches!(
        Matrix::pairs_from_data(raw.view(), [0, 0], [1]),
        Err(AdapterError::Binding { .. })
    ));
    assert!(Matrix::pairs_from_data(raw.view(), [4], [0]).is_err());
    assert!(Matrix::pairs_from_data(raw.view(), [2], [2])
        .unwrap()
        .preflight()
        .is_ok());

    let col4 = array![[1.], [2.], [4.]];
    let col7 = array![[5.], [6.], [8.]];
    let v4 = col4.view();
    let v7 = col7.view();
    let entries: [(usize, &dyn ArraySource); 2] = [(4, &v4), (7, &v7)];
    let projection = ColumnProjection::new((3, 10), &entries)
        .unwrap()
        .with_identities(&[(4, "alpha"), (7, "beta")])
        .unwrap();
    let adapted = Matrix::pairs_from_data(projection, [7usize, 4], [4usize]).unwrap();
    let data = adapted.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    assert_eq!(
        vars.x_variables()
            .iter()
            .map(|v| v.key.clone())
            .collect::<Vec<_>>(),
        [RawKey::from("beta"), RawKey::from("alpha")]
    );
    assert_eq!(
        vars.x_variables()[1].values,
        vars.y_variables().next().unwrap().values
    );
    assert_eq!(
        vars.x_variables()[0].values.get_source().selected_keys(),
        Some(&[RawKey::from("beta"), RawKey::from("alpha")][..])
    );
}
