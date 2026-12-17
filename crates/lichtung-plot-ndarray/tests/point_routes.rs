use lichtung_plot_ndarray::{
    data::KeyValues,
    elements::{BarPointLayerAdapter, PointLayerAdapter, ViewTarget},
    layout::{FacetBinding, FacetCell},
    AdapterError,
};
use ndarray::array;

#[test]
fn point_adapters_route_and_read_back_their_own_source() -> Result<(), AdapterError> {
    let x = array![1., 2., 3.];
    let y = array![2., 3., 4.];
    let table = array![["B", "N", "a"], ["all", "S", "b"], ["B", "N", "a"]];

    let layer = PointLayerAdapter::from_data(table.view(), x.view(), y.view())?;
    let split = layer.clone().split(0)?;
    let KeyValues::Strings(values) = split
        .get_split()
        .and_then(FacetBinding::get_wrap)
        .expect("wrapped split")
    else {
        panic!("expected string split keys");
    };
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some("B"), Some("all"), Some("B")]
    );

    let grid = layer.split_grid(0, 2)?;
    let (rows, columns) = grid
        .get_split()
        .and_then(FacetBinding::get_grid)
        .expect("grid split");
    let KeyValues::Strings(rows) = rows else {
        panic!("expected string row keys");
    };
    let KeyValues::Strings(columns) = columns else {
        panic!("expected string column keys");
    };
    assert_eq!(
        rows.iter().collect::<Vec<_>>(),
        [Some("B"), Some("all"), Some("B")]
    );
    assert_eq!(
        columns.iter().collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("a")]
    );

    let facet = PointLayerAdapter::new(x.view(), y.view())?.facet(FacetCell::single("B"));
    assert_eq!(
        facet.get_target(),
        Some(&ViewTarget::facet(FacetCell::single("B")))
    );
    assert!(facet.get_split().is_none());
    let broadcast = PointLayerAdapter::new(x.view(), y.view())?.target(ViewTarget::each());
    assert_eq!(broadcast.get_target(), Some(&ViewTarget::each()));
    assert!(PointLayerAdapter::new(x.view(), y.view())?
        .split(array!["B"].view())
        .is_err());

    let bar = BarPointLayerAdapter::new(array!["A", "B", "A"].view(), y.view())?
        .split(array!["B", "all", "B"].view())?;
    assert!(bar.get_split().and_then(FacetBinding::get_wrap).is_some());
    Ok(())
}
