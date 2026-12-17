use lichtung_plot_ndarray::{
    binding::{ArraySource, ColumnProjection},
    data::{BindingSelector, DataRole, KeyValues},
    elements::{ElementQuery, ElementSnapshot, LayerSlot, PointLayerAdapter},
    layout::FacetBinding,
    AdapterError, Line,
};
use ndarray::{array, s};

#[test]
fn negative_stride_crossed_split_keeps_selected_source_relation() -> Result<(), AdapterError> {
    let x = array![[1.], [2.], [3.]];
    let y = array![[2.], [3.], [4.]];
    let site = array![["B"], ["all"], ["C"]];
    let x_view = x.view();
    let y_view = y.view();
    let site_view = site.view();
    let columns: [(usize, &dyn ArraySource); 3] = [
        (0, &x_view as &dyn ArraySource),
        (1, &y_view),
        (2, &site_view),
    ];
    let identities = [(0, "x"), (1, "y"), (2, "site")];
    let source = ColumnProjection::new((3, 3), &columns)?.with_identities(&identities)?;
    let external = array!["a", "b", "c"];
    let reversed = external.slice(s![..;-1]);

    let adapter = PointLayerAdapter::from_data(source, 0usize, 1usize)?
        .split_grid(2usize, reversed.view())?;
    let host = Line::new(array![0., 1.].view(), array![0., 1.].view())?.point_layer(adapter);
    let target = host.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))?;
    let ElementSnapshot::Layer(layer) = host.read_element(&target)? else {
        panic!("expected added layer");
    };
    let (rows, columns) = layer
        .get_point_split()
        .and_then(FacetBinding::get_grid)
        .expect("grid split");
    let KeyValues::Strings(rows) = rows else {
        panic!("expected selected string row keys");
    };
    let KeyValues::Strings(columns) = columns else {
        panic!("expected direct string column keys");
    };
    assert_eq!(
        rows.iter().collect::<Vec<_>>(),
        [Some("B"), Some("all"), Some("C")]
    );
    assert_eq!(
        columns.iter().collect::<Vec<_>>(),
        [Some("c"), Some("b"), Some("a")]
    );
    let row_source = rows.get_source();
    let x_source = layer.numeric(DataRole::X)?.get_source().clone();
    assert_eq!(row_source.selected_indices(), Some(&[2usize][..]));
    assert_eq!(row_source.selector(), Some(&BindingSelector::Index(2)));
    assert!(row_source.reference().same_source(x_source.reference()));
    assert!(!columns
        .get_source()
        .reference()
        .same_source(row_source.reference()));
    Ok(())
}
