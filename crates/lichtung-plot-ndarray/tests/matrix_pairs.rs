use lichtung_plot_ndarray::{
    data::{DataPayload, DataRole, MemberAddress, PanelData},
    layout::PanelPath,
    recipe::RecipeFigure,
    AdapterError, Matrix, Plot,
};
use ndarray::{array, s};

#[test]
fn detached_pair_rebinds_original_array_columns() -> Result<(), AdapterError> {
    let raw = array![[10., 20., 30.], [11., 21., 31.]];
    let matrix = Matrix::pairs_from_data(raw.view(), [2, 0], [0, 1])?
        .off_diagonal(|p: &PanelData| Ok(Plot::scatter(p.x()?, p.y()?)))?;
    let pair = matrix.get_panel(&PanelPath::root().matrix(2, 1))?;
    let recipe = pair.get_recipe()?;
    assert_eq!(pair.data(DataRole::X)?.numeric()?.source_slot(1), Some(2));
    let [binding] = recipe.bindings() else {
        panic!()
    };
    let replacement = array![[4., 5., 6.], [7., 8., 9.]];
    let RecipeFigure::Scatter(plot) = recipe.build_with([(binding.name(), replacement.view())])?
    else {
        panic!()
    };
    for (role, column, expected) in [(DataRole::X, 2, 9.), (DataRole::Y, 1, 8.)] {
        let data = plot.data(role)?;
        let values = data.numeric()?;
        assert_eq!(values.get(1), Some(Some(expected)));
        assert_eq!(values.source_slot(1), Some(1));
        assert_eq!(values.row_slot(1), Some(1));
        assert_eq!(
            data.members(1)?.unwrap().entries()[0].members().unwrap()[0].address(),
            &MemberAddress::Index(vec![1, column])
        );
    }
    Ok(())
}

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
