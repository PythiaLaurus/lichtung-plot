use crate::{
    data::{DataPayload, DataRole, KeyValues, MemberAddress, SourceRows, TextValues},
    elements::{ElementQuery, ElementRef, ElementRole, LayerSlot, PointLabels},
    CategoryValues, Color, NumericValues, Plot, Result, Text, TextSyntax,
};

fn base() -> Result<Plot<crate::kind::Scatter>> {
    Ok(Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [2., 1., 0.]),
    )
    .source_rows(SourceRows::new([71, 93, 4])?))
}

fn labels(plot: &Plot<crate::kind::Scatter>, slot: LayerSlot) -> Result<ElementRef> {
    let parent = plot.element_ref(ElementQuery::root().slot(slot))?;
    plot.element_ref(ElementQuery::children(&parent).role(ElementRole::DataLabel))
}

#[test]
fn binding_keeps_original_strings_and_typed_declarations() -> Result<()> {
    let raw = CategoryValues::nullable("eq", [Some("x_1"), None, Some("x_0")])?;
    let projection = CategoryValues::nullable("id", [Some("1"), None, Some("0")])?
        .with_key_values(KeyValues::Strings(raw))?;
    let options = PointLabels::default()
        .color(Color::rgb(1, 2, 3))
        .alpha(0.345)?
        .syntax(TextSyntax::Math);
    let plot = base()?.labels_at(&projection, options.clone())?;
    let reference = labels(&plot, LayerSlot::Primary)?;
    let snapshot = plot.read_element(&reference)?;
    let element = snapshot.get_element().unwrap();
    assert_eq!(element.get_point_labels(), Some(&options));
    assert_eq!(
        element.properties().text_alpha()?.unwrap().get_fixed(),
        options.get_alpha()
    );
    let root = plot.element_ref(ElementQuery::root())?;
    let point = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    assert!(!plot
        .element_info(&point)?
        .data_roles()
        .iter()
        .any(|r| r.role() == Some(DataRole::Labels)));
    assert_eq!(
        element
            .category(DataRole::Labels)?
            .iter()
            .collect::<Vec<_>>(),
        [Some("x_1"), None, Some("x_0")]
    );
    let values = element.values(DataRole::Labels)?;
    assert_eq!(values.source_rows().unwrap().get(2), Some(4));
    assert!(plot.get_recipe().is_err());
    assert!(plot
        .get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)
        .is_err());

    let typed = TextValues::nullable(
        "t",
        [
            Some(Text::new(r"\bad")),
            None,
            Some(Text::math("x_1").alt_text("term")),
        ],
    )?;
    let typed = crate::data::CapturedValue::retain(
        typed,
        crate::data::DataSourceInfo::direct(vec![3]),
        1,
        Some((crate::data::RawKey::from(12), "equation".into())),
    )?;
    let rebound = plot.labels_at(&typed, options)?;
    let current = rebound.read_element(&reference)?.values(DataRole::Labels)?;
    let DataPayload::TextValues(text) = current.value() else {
        panic!("missing native text")
    };
    assert_eq!(text.get(2), typed.get(2));
    assert_eq!(text.field_key(), Some(&crate::data::RawKey::from(12)));
    assert_eq!(text.is_valid(1), Some(false));
    assert_eq!(
        element.category(DataRole::Labels)?.get(0),
        Some(Some("x_1"))
    );
    base()?.labels_at(typed.iter().rev(), PointLabels::default())?;
    base()?.labels_at(
        [Some(""), None, Some("z")].as_slice(),
        PointLabels::default(),
    )?;
    Ok(())
}

#[test]
fn invalid_labels_report_the_original_record_and_span() -> Result<()> {
    for alpha in [f64::NAN, -0.1, 1.1] {
        assert!(PointLabels::default().alpha(alpha).is_err());
    }
    let err = base()?
        .labels_at(["a", "b"], PointLabels::default())
        .err()
        .unwrap();
    assert_eq!(
        err.diagnostic().unwrap().context().role(),
        Some(DataRole::Labels)
    );
    let raw_keys = crate::data::RawKeyValues::new(
        "key",
        [
            crate::data::RawKey::from("x_0"),
            crate::data::RawKey::from(7),
            crate::data::RawKey::from("x_2"),
        ],
    )?;
    let projection = CategoryValues::new("projection", ["first", "second", "third"])?
        .with_key_values(KeyValues::Raw(raw_keys))?;
    let err = base()?
        .labels_at(projection, PointLabels::default())
        .err()
        .unwrap();
    assert_eq!(
        err.diagnostic().unwrap().context().member(),
        Some(&MemberAddress::RowId(93))
    );
    for err in [
        base()?
            .labels_at(
                ["x", r"α+\bad", "z"],
                PointLabels::default().syntax(TextSyntax::Math),
            )
            .err()
            .unwrap(),
        base()?
            .labels_at(
                [Text::new("x"), Text::math(r"α+\bad"), Text::new("z")],
                PointLabels::default(),
            )
            .err()
            .unwrap(),
    ] {
        let context = err.diagnostic().unwrap().context();
        assert_eq!(context.role(), Some(DataRole::Labels));
        assert_eq!(context.member(), Some(&MemberAddress::RowId(93)));
        let span = context.span().unwrap();
        assert_eq!((span.start(), span.end()), (3, 7));
    }
    Ok(())
}
