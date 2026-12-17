use lichtung_plot_polars::{
    data::{BindingSelector, DataRole, KeyValues},
    elements::{ElementQuery, ElementSnapshot, LayerSlot, PointLayerAdapter},
    layout::FacetBinding,
    AdapterError, Line,
};
use polars_core::prelude::{Column, DataFrame, IntoColumn, NamedFrom, Series};

#[test]
fn chunked_split_field_retains_original_slots_and_source() -> Result<(), AdapterError> {
    let mut site = Series::new("site".into(), ["B", "all"]);
    site.append(&Series::new("site".into(), ["B", "C"]))
        .unwrap();
    assert_eq!(site.n_chunks(), 2);
    let frame = DataFrame::new_infer_height(vec![
        Column::new("x".into(), [1., 2., 3., 4.]),
        Column::new("y".into(), [2., 3., 4., 5.]),
        site.into_column(),
    ])
    .unwrap();

    let adapter = PointLayerAdapter::from_data(&frame, "x", "y")?.split("site")?;
    let host = Line::from_data(&frame, "x", "y")?.point_layer(adapter);
    let target = host.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))?;
    let ElementSnapshot::Layer(layer) = host.read_element(&target)? else {
        panic!("expected added layer");
    };
    let KeyValues::Strings(values) = layer
        .get_point_split()
        .and_then(FacetBinding::get_wrap)
        .expect("wrapped split")
    else {
        panic!("expected string split keys");
    };
    assert_eq!(
        values.iter().collect::<Vec<_>>(),
        [Some("B"), Some("all"), Some("B"), Some("C")]
    );
    assert_eq!(
        (0..values.len())
            .map(|slot| values.source_slot(slot))
            .collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    let split_source = values.get_source();
    let x_source = layer.numeric(DataRole::X)?.get_source().clone();
    let selected = split_source
        .selected_indices()
        .expect("actual source selection");
    assert!(!selected.is_empty());
    assert_eq!(selected, &[2usize][..]);
    assert_eq!(
        split_source.selector(),
        Some(&BindingSelector::Key("site".into()))
    );
    assert_eq!(x_source.selected_indices(), Some(&[0usize][..]));
    assert!(split_source.reference().same_source(x_source.reference()));
    Ok(())
}
