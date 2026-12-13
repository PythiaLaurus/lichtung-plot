use std::rc::Rc;

use ndarray::{array, Array2};

use crate::{formatting::Labels, kind, layout::FacetScales, AdapterError, Line, Plot, Scatter};

#[test]
fn source_free_pair_outlives_source_and_restores_validated_lookup() {
    let (plot, metadata) = {
        let source = array![[0., 1.], [1., 0.]];
        let adapted = Scatter::from_data(source.view(), 0, 1).unwrap();
        let lookup = Rc::downgrade(adapted.source.as_ref().unwrap());
        let pair = adapted.into_parts();
        assert!(lookup.upgrade().is_none());
        pair
    };
    let restored = Scatter::from_parts(plot, metadata);
    assert!(matches!(
        restored.clone().hue(0usize),
        Err(AdapterError::MissingSource { role: "hue", .. })
    ));
    let groups = array!["a", "b"];
    assert!(restored.clone().hue(groups.view()).is_ok());
    let (plot, metadata) = restored.into_parts();

    let values = Array2::<f64>::zeros((2, 2));
    let wrong_validity = Array2::from_elem((1, 4), true);
    assert!(matches!(
        Scatter::from_parts_with_data(
            plot.clone(),
            metadata.clone(),
            (values.view(), wrong_validity.view()),
        ),
        Err(AdapterError::Shape { expected, actual, .. })
            if expected == [2, 2] && actual == [1, 4]
    ));

    // Source restoration itself does not impose the old observation count.
    let longer = array![["a"], ["b"], ["c"]];
    let restored =
        Scatter::from_parts_with_data(plot.clone(), metadata.clone(), longer.view()).unwrap();
    assert!(matches!(
        restored.hue(0usize),
        Err(AdapterError::Native(crate::Error::Data(_)))
    ));
    let lookup = array![["a"], ["b"]];
    let restored = Scatter::from_parts_with_data(plot, metadata, lookup.view())
        .unwrap()
        .hue(0usize)
        .unwrap();
    assert_eq!(restored.kind(), crate::plots::PlotKind::Scatter);
}

#[test]
fn restored_policy_caches_keep_replacements_and_native_validation() {
    let source = array![[0., 1., 4.], [5., 2., 5.], [20., 3., 6.]];
    let adapted = Line::from_data(source.view(), 0, [2, 1])
        .unwrap()
        .labels(Labels::humanized().alias("discarded", "Old"))
        .column_labels(["Old right", "Old left"])
        .unwrap()
        .facet_columns_row()
        .unwrap();
    let (plot, metadata) = adapted.into_parts();
    let adapted = Line::from_parts(plot, metadata)
        .facet_scales(FacetScales::FreeY)
        .unwrap()
        .labels(Labels::raw().alias("retained", "Kept"));
    let (plot, metadata) = adapted.into_parts();
    let replacement = array![Some("a"), None, Some("b")];
    let adapted = Line::from_parts(plot, metadata)
        .column_labels(["Right", "Left"])
        .unwrap()
        .facet_column(replacement.view())
        .unwrap();
    assert_eq!(
        adapted.bindings.labels,
        Labels::raw().alias("retained", "Kept").aliases([
            (crate::source::name(2), "Right"),
            (crate::source::name(1), "Left"),
        ])
    );
    let (plot, metadata) = adapted.into_parts();
    let adapted = Line::from_parts(plot, metadata)
        .facet_scales(FacetScales::FreeX)
        .unwrap();
    // Changing scales must keep the replacement facet, not resurrect the old
    // generated one. Nullable facet applicability remains a native error.
    let native: Plot<kind::Line> = adapted.into();
    assert!(
        matches!(native.preflight(), Err(crate::Error::Data(detail)) if detail.message().contains("facet") && detail.message().contains("null"))
    );
}

#[test]
fn original_data_roles_retain_adapter_lookup_and_own_values() {
    use crate::{
        data::{DataRole, MemberAddress},
        elements::LayerSlot,
    };
    let data = array![[1., 7., 3.], [2., 9., 4.]];
    let adapter = crate::Line::from_data(data.view(), 0usize, &[2usize, 1][..]).unwrap();
    let layer = adapter
        .read_element(&adapter.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let y = layer.values(DataRole::Y).unwrap();
    let x = adapter.data(DataRole::X).unwrap();
    assert_eq!(x.info().domain(), y.info().domain());
    assert_eq!(x.info().source(), y.info().source());
    assert_eq!(
        y.numeric().unwrap().iter().collect::<Vec<_>>(),
        vec![Some(3.), Some(7.), Some(4.), Some(9.)]
    );
    let entries = y.members(1usize).unwrap().unwrap();
    assert_eq!(
        entries.entries()[0].members().unwrap()[0].address(),
        &MemberAddress::Index(vec![0, 1])
    );
    let adapter = adapter.point_alpha(0.5).unwrap();
    assert!(adapter.data(DataRole::PointAlpha).is_err());
    let adapter = adapter.hue(0usize);
    // Numeric arrays cannot implicitly supply a string hue.
    assert!(adapter.is_err());
    drop(adapter);
    drop(data);
    assert_eq!(layer.numeric(DataRole::Y).unwrap().get(3), Some(Some(9.)));
}
