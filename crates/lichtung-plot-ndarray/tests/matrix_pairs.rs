use lichtung_plot_ndarray::{
    data::{DataPayload, DataRole},
    Matrix,
};
use ndarray::{array, s};

#[test]
fn matrix_pairs_preserve_strided_validity_and_shared_capture() {
    let raw = array![[10., 20., 30.], [11., 21., 31.], [13., 22., 35.]];
    let valid = array![[true, false, true], [true, true, true], [true, true, true]];
    let source = (raw.slice(s![..;-1, ..]), valid.slice(s![..;-1, ..]));
    let plot = Matrix::pairs_from_data(source, [2, 0], [0, 1]).unwrap();
    let data = plot.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    let xs = vars.x_variables();
    let ys = vars.y_variables().collect::<Vec<_>>();
    assert_eq!(xs[1].values.get(0), Some(Some(13.)));
    assert_eq!(xs[1].values.get_source(), ys[0].values.get_source());
    assert_eq!(ys[0].values.source_slot(2), Some(5));
    assert_eq!(
        ys[1].values.iter().collect::<Vec<_>>(),
        [Some(22.), Some(21.), None]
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
