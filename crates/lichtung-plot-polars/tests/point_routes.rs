use lichtung_plot_polars::{
    data::KeyValues,
    elements::{BarPointLayerAdapter, PointLayerAdapter, ViewTarget},
    layout::{FacetBinding, FacetCell},
    AdapterError,
};
use polars_core::prelude::{Column, DataFrame};

#[test]
fn point_adapters_route_and_read_back_their_own_source() -> Result<(), AdapterError> {
    let frame = DataFrame::new_infer_height(vec![
        Column::new("x".into(), [1., 2., 3.]),
        Column::new("y".into(), [2., 3., 4.]),
        Column::new("site".into(), ["B", "all", "B"]),
        Column::new("row".into(), ["N", "S", "N"]),
        Column::new("col".into(), ["a", "b", "a"]),
    ])
    .unwrap();

    let layer = PointLayerAdapter::from_data(&frame, "x", "y")?;
    let split = layer.clone().split("site")?;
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

    let grid = layer.split_grid("row", "col")?;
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
        [Some("N"), Some("S"), Some("N")]
    );
    assert_eq!(
        columns.iter().collect::<Vec<_>>(),
        [Some("a"), Some("b"), Some("a")]
    );

    let facet = PointLayerAdapter::from_data(&frame, "x", "y")?.facet(FacetCell::single("B"));
    assert_eq!(
        facet.get_target(),
        Some(&ViewTarget::facet(FacetCell::single("B")))
    );
    let broadcast = PointLayerAdapter::from_data(&frame, "x", "y")?.target(ViewTarget::each());
    assert_eq!(broadcast.get_target(), Some(&ViewTarget::each()));
    let short = Column::new("short".into(), ["B"]);
    assert!(PointLayerAdapter::from_data(&frame, "x", "y")?
        .split(&short)
        .is_err());

    let bar = BarPointLayerAdapter::from_data(&frame, "site", "y")?.split_grid("row", "col")?;
    assert!(bar.get_split().and_then(FacetBinding::get_grid).is_some());
    Ok(())
}
