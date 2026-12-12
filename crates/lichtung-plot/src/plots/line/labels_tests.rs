use crate::{
    data::{DataPayload, DataRole, MemberAddress, SourceRows},
    elements::{ElementQuery, ElementRef, LayerSlot, PointLabels, PointLayer},
    CategoryValues, NumericValues, Plot, Result, Text, TextSyntax,
};

fn line() -> Plot<crate::kind::Line> {
    Plot::line(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .source_rows(SourceRows::new([92, 17]).unwrap())
    .size(600, 400)
}
fn layer() -> PointLayer {
    PointLayer::new(
        NumericValues::new("x", [2., 5., 8.]),
        NumericValues::new("y", [4., 5., 6.]),
    )
}
fn reference(plot: &Plot<crate::kind::Line>) -> Result<ElementRef> {
    plot.element_ref(ElementQuery::root().slot(LayerSlot::Added(0)))
}

#[test]
fn label_binding_belongs_to_the_supplemental_layer_and_replaces_literals() -> Result<()> {
    let old = CategoryValues::new("x", ["one", "two", "three"])?;
    let options = PointLabels::default().syntax(TextSyntax::Math);
    let values = [
        Some(Text::new(r"\unknown")),
        None,
        Some(Text::math("a_1").alt_text("last")),
    ];
    let rich = layer()
        .labels(old.clone())
        .labels_at(values.as_slice(), options.clone())?;
    let plot = line().point_layer(rich.clone());
    let snapshot = plot.read_element(&reference(&plot)?)?;
    assert_eq!(
        snapshot.get_layer().unwrap().get_point_labels(),
        Some(&options)
    );
    let value = snapshot.values(DataRole::Labels)?;
    assert!(value.source_rows().is_none());
    let DataPayload::TextValues(actual) = value.value() else {
        panic!("native source lost")
    };
    assert_eq!(actual.get(2), Some(values[2].as_ref()));
    assert_eq!(actual.is_valid(1), Some(false));
    assert!(plot.get_recipe().is_err());
    assert!(plot
        .get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)
        .is_err());

    let literal = line().point_layer(rich.labels(old.clone()));
    let restored = literal.read_element(&reference(&literal)?)?;
    assert!(restored.get_layer().unwrap().get_point_labels().is_none());
    assert_eq!(restored.category(DataRole::Labels)?, old);
    literal.get_recipe()?;
    literal.get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;
    Ok(())
}

#[test]
fn strict_literals_still_validate_during_preflight_and_bound_labels_report_local_slots(
) -> Result<()> {
    let missing = CategoryValues::nullable("x", [Some("ok"), None, Some("end")])?;
    let strict = line().point_layer(layer().labels(missing.clone()));
    assert!(strict.preflight().unwrap_err().to_string().contains("null"));
    let short = CategoryValues::new("labels", ["one", "two"])?;
    assert!(line()
        .point_layer(layer().labels(short.clone()))
        .preflight()
        .is_err());
    assert!(layer().labels_at(short, PointLabels::default()).is_err());
    let nullable = line().point_layer(layer().labels_at(&missing, PointLabels::default())?);
    assert_eq!(
        nullable
            .read_element(&reference(&nullable)?)?
            .category(DataRole::Labels)?,
        missing
    );
    let err = layer()
        .labels_at(
            ["a", r"α+\bad", "c"],
            PointLabels::default().syntax(TextSyntax::Math),
        )
        .unwrap_err();
    let context = err.diagnostic().unwrap().context();
    assert_eq!(context.role(), Some(DataRole::Labels));
    assert_eq!(context.member(), Some(&MemberAddress::Slot(1)));
    let span = context.span().unwrap();
    assert_eq!((span.start(), span.end()), (3, 7));
    Ok(())
}
