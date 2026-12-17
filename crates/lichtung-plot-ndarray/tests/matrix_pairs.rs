use lichtung_plot_ndarray as nd;
use nd::data::{DataPayload, DataRole, RawKey};
use nd::Matrix;
use ndarray::{array, s};

#[test]
fn matrix_pairs_preserve_strided_validity_and_shared_capture() {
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
    let adapted = Matrix::pairs_from_data((values, present.view()), [2, 0], [0, 1])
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
    // Shared column 0: one capture, identical slots and validity across axes.
    assert_eq!(xs[1].values, ys[0].values);
    assert_eq!(xs[1].values.get_source(), ys[0].values.get_source());
    assert_eq!(
        (0..3)
            .map(|slot| ys[0].values.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(1), Some(3), Some(5)]
    );
    assert_eq!(xs[1].values.get(1), Some(Some(11.)));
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
}
