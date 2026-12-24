use polars_core::prelude::*;

use crate::{binding::ColumnProjection, kind, Plot};

#[test]
fn direct_cell_errors_use_row_major_ids_even_with_a_taller_lookup_table() {
    let names = ["Variable", "Variable_"];
    let columns = [
        Column::new("same".into(), [1., 2.]),
        Column::new("same".into(), [3., 4.]),
        Column::new("".into(), [5., 6.]),
    ];
    let direct = ColumnProjection::from_direct(&names, &columns).unwrap();
    // Retained lookup height is deliberately three, not the direct grid's two.
    let lookup = df!("Variable" => [0.; 3], "Variable_" => [0.; 3]).unwrap();
    let (plot, metadata) = crate::Heatmap::new(&direct)
        .unwrap()
        .x_labels(["A", "B", "C"])
        .unwrap()
        .into_parts();
    let grid = crate::Heatmap::from_parts_with_data(plot, metadata, &lookup);
    let highlights = [
        Column::new("flag".into(), [Some(true), Some(false)]),
        Column::new("flag".into(), [None, Some(true)]),
        Column::new("".into(), [Some(false), Some(false)]),
    ];
    let highlights = ColumnProjection::from_direct(&names, &highlights).unwrap();
    let ids = [
        Column::new("id".into(), [101u32, 104]),
        Column::new("id".into(), [102u32, 105]),
        Column::new("".into(), [103u32, 106]),
    ];
    let ids = ColumnProjection::from_direct(&names, &ids).unwrap();
    let native: Plot<kind::Heatmap> = grid
        .highlight_cells(&highlights)
        .unwrap()
        .source_rows(&ids)
        .unwrap()
        .into();
    // The nullable Boolean is row 0 / column 1: row-major ID 102, not 103.
    assert!(matches!(
        native.preflight(),
        Err(crate::Error::Data(detail))
            if detail.message().contains("null") && detail.message().contains("source row 102")
    ));
}
