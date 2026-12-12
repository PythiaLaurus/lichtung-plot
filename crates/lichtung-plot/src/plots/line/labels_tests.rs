use crate::{
    data::{DataPayload, DataRole, SourceRows},
    elements::{ElementQuery, ElementRef, LayerSlot, PointLabels, PointLayer},
    recipe::{BindingValueType, Bindings, RecipeFigure},
    CategoryValues, NumericValues, Plot, Result, Text,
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
    use crate::composition::{CompositionPlan, Placement};
    let old = CategoryValues::new("x", ["one", "two", "three"])?;
    let values = [
        Some(Text::new("first")),
        None,
        Some(Text::math("a_1").alt_text("last")),
    ];
    let rich = layer()
        .labels(old.clone())
        .labels_at(values.as_slice(), PointLabels::default())?;
    let plot = line().point_layer(rich.clone());
    let snapshot = plot.read_element(&reference(&plot)?)?;
    let value = snapshot.values(DataRole::Labels)?;
    assert!(value.source_rows().is_none());
    let DataPayload::TextValues(actual) = value.value() else {
        panic!("native source lost")
    };
    assert_eq!(actual.get(2), Some(values[2].as_ref()));
    assert_eq!(actual.is_valid(1), Some(false));
    let recipe = plot.get_recipe()?;
    let projected = recipe.style()?;
    let input = recipe
        .bindings()
        .iter()
        .find(|b| b.name() == "points_labels_at")
        .unwrap();
    assert_eq!(
        input.requirements()[0].value_type(),
        BindingValueType::TextValues
    );
    assert_eq!(
        input.requirements()[0].shape(),
        ["plot.point_layers[0].rows"]
    );
    let direct = plot.get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;

    let plan = CompositionPlan::new(Plot::drawing(), [Placement::at(&snapshot, (0., 0.))?])?;
    let plan = plan.get_recipe()?;
    assert_eq!(plan.bindings().len(), 1);
    assert_eq!(
        plan.bindings()[0].requirements()[0].value_type(),
        BindingValueType::Native
    );

    plan.check_with([(plan.bindings()[0].name(), &snapshot)])?;

    let literal = line().point_layer(rich.labels(old.clone()));
    literal.get_recipe()?;
    for style in [direct, projected] {
        assert!(style.bindings().is_empty());
        let applied = literal.clone().apply_style(&style)?;
        assert_eq!(
            applied
                .read_element(&reference(&applied)?)?
                .category(DataRole::Labels)?,
            old
        );
    }
    let restored = literal.read_element(&reference(&literal)?)?;
    assert_eq!(restored.category(DataRole::Labels)?, old);
    Ok(())
}

#[test]
fn bound_labels_use_line_positions_and_only_their_own_visible_slots() -> Result<()> {
    use crate::elements::ElementRole;
    let plot = line()
        .x_limits(3., 10.)
        .point_layer(layer().radius(7)?.labels_at(
            [Some("\u{10ffff}"), None, Some("same")],
            PointLabels::default(),
        )?)
        .point_layer(
            layer()
                .radius(7)?
                .labels(CategoryValues::new("x", ["outside", "other", "same"])?),
        );
    let root = reference(&plot)?;
    let frame = plot.render_for_picking()?;
    let visible = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::DataLabel && e.reference() == Some(&root.row_slot(2)))
        .unwrap();
    assert!(visible.source_rows().is_none());
    let last = frame.output().text_metrics(root.row_slot(2))?;
    assert_eq!(last, frame.output().text_metrics(&root)?);
    assert!(frame.output().text_metrics(root.row_slot(1)).is_err());
    assert!(frame.output().text_metrics(root.row_id(92)).is_err());
    assert!(!frame.output().drawn_element(&root.row_slot(1))?.is_empty());
    let bytes = frame
        .output()
        .encode(crate::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let positions: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.text() == Some("same"))
        .map(|n| (n.attribute("x").unwrap(), n.attribute("y").unwrap()))
        .collect();
    assert_eq!(positions.len(), 2);
    assert_eq!(positions[0], positions[1]);
    let literal = plot.element_ref(LayerSlot::Added(1))?;
    assert_eq!(last, frame.output().text_metrics(literal.row_slot(2))?);
    assert!(frame.output().text_metrics(literal.row_slot(0)).is_err());
    Ok(())
}

#[test]
fn overlaid_line_keeps_supplemental_labels_in_the_shared_frame_and_frozen_layer() -> Result<()> {
    use crate::{coordinates::AxisRef, layout::PanelPath, Canvas};
    let source = line().x_limits(0., 4.).point_layer(layer().labels_at(
        [None, None, Some(Text::math("x_2").alt_text("supplemental"))],
        PointLabels::default(),
    )?);
    let canvas = Canvas::grid(1, 2)?
        .size(1000, 400)
        .panel(0, 0, line().overlay(source)?)?
        .panel(0, 1, line())?
        .range_group(AxisRef::X, [(0, 0), (0, 1)])?;
    let recipe = canvas.get_recipe()?;
    assert!(recipe
        .style_in(PanelPath::root().panel(0, 0))?
        .bindings()
        .is_empty());
    recipe.style_in(PanelPath::root().panel(0, 1))?;
    let x = NumericValues::new("x", [0., 10.]);
    let rows = SourceRows::new([92, 17])?;
    let mut bindings = Bindings::new();
    for owner in ["panel_0_0", "panel_0_0_layer_0", "panel_0_1"] {
        bindings = bindings
            .bind(format!("{owner}_x"), &x)?
            .bind(format!("{owner}_y"), &x)?
            .bind(format!("{owner}_source_rows"), &rows)?;
    }
    let bindings = bindings
        .bind(
            "panel_0_0_layer_0_points_x",
            NumericValues::new("x", [2., 5., 8.]),
        )?
        .bind(
            "panel_0_0_layer_0_points_y",
            NumericValues::new("y", [4., 5., 6.]),
        )?
        .bind(
            "panel_0_0_layer_0_points_labels_at",
            crate::data::TextValues::nullable(
                "t",
                [None, None, Some(Text::math("y_3").alt_text("rebound"))],
            )?,
        )?;
    let RecipeFigure::Canvas(canvas) = recipe.build_with(&bindings)? else {
        panic!("expected canvas")
    };
    let overlay = canvas.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().panel(0, 0))
            .slot(LayerSlot::Added(0)),
    )?;
    let out = canvas.render()?;
    let piece = out.drawn_element(&overlay)?;
    let replay = Plot::drawing().size(1000, 400).add(piece)?.render()?;
    let bytes = replay.encode(crate::output::Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("aria-label=\"rebound\""));
    Ok(())
}

#[test]
fn reattaching_a_layer_rebases_its_edits_without_converting_labels_to_authored_text() -> Result<()>
{
    use crate::elements::ElementEdit;
    let source = line().point_layer(
        layer()
            .legend_label(Text::math("s_0").alt_text("whole layer"))
            .alpha(0.4)?
            .labels_at(["a", "b", "c"], PointLabels::default().alpha(0.7)?)?,
    );
    let root = reference(&source)?;
    let source = source.edit_elements(
        [root.row_slot(2)],
        [ElementEdit::text("edited"), ElementEdit::font_size(19.)?],
    )?;
    let host = line()
        .point_layer(layer())
        .add(source.read_element(&root)?)?;
    let coords = NumericValues::new("x", [2., 5., 8.]);
    let values = NumericValues::new("y", [4., 5., 6.]);
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [0., 10.]))?
        .bind("y", NumericValues::new("y", [0., 10.]))?
        .bind("source_rows", SourceRows::new([92, 17])?)?
        .bind("points_x", &coords)?
        .bind("points_y", &values)?
        .bind("points_x_2", &coords)?
        .bind("points_y_2", &values)?
        .bind(
            "points_labels_at",
            CategoryValues::new("labels", ["one", "two", "rebound"])?,
        )?;
    let RecipeFigure::Line(host) = host.get_recipe()?.build_with(&bindings)? else {
        panic!("expected line")
    };
    let new = host.element_ref(ElementQuery::root().slot(LayerSlot::Added(1)))?;
    assert_eq!(
        host.read_element(&new)?.category(DataRole::Labels)?.get(2),
        Some(Some("rebound"))
    );
    let out = host.render()?;
    assert!(out.text_metrics(&new).is_err());
    assert!(out.text_metrics(root.row_slot(2)).is_err());
    assert_eq!(
        out.text_metrics(new.row_slot(2))?.font_size().to_bits(),
        19_f64.to_bits()
    );
    let bytes = out.encode(crate::output::Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("aria-label") == Some("whole layer")));
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("edited"))
        .unwrap();
    assert_eq!(run.attribute("fill-opacity"), Some("0.7"));
    assert_eq!(run.attribute("font-size"), Some("19"));
    Ok(())
}

fn styled_formula(value: &str) -> Text {
    Text::runs(vec![
        crate::TextRun::Math(value.into()).style(crate::TextRunStyle::default().underline(true))
    ])
    .alignment(crate::text::TextAlignment::End)
}

#[test]
fn mapped_titles_series_and_supplemental_labels_have_independent_targets() -> Result<()> {
    use crate::{
        elements::LayerKey,
        recipe::{PlotRecipeScope, Recipe},
        scales::WidthScale,
        Color, TextSyntax,
    };
    let widths = || NumericValues::new("width", [3., 4.]);
    let options = PointLabels::default()
        .color(Color::rgb(10, 25, 30))
        .alpha(0.7)?;
    let source = line()
        .line_width(widths(), WidthScale::default())
        .line_width_label(styled_formula("w"))
        .series_key(LayerKey::Label(styled_formula("a").alt_text("previous")))
        .point_layer(layer().legend_label(styled_formula("b")).labels_at(
            [
                Some(styled_formula("raw").alt_text("old row")),
                None,
                Some(Text::new("old data")),
            ],
            options.clone(),
        )?);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    let direct = source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    for name in [
        "old row",
        "previous",
        "old data",
        "text_values",
        "syntax",
        "source_rows",
        "points_labels_at",
    ] {
        assert!(!bytes.contains(name), "{name}");
    }
    let projected = source.get_recipe()?.style()?;
    projected.write(&path)?;
    assert_eq!(std::fs::read_to_string(&path)?, bytes);
    let rows = CategoryValues::nullable("new", [Some("x_2"), None, Some("t")])?;
    let target = line()
        .line_width(widths(), WidthScale::default())
        .line_width_label(Text::math("v"))
        .series_key(LayerKey::Label(Text::math("y").alt_text("new key")))
        .point_layer(
            layer()
                .legend_label(Text::math("z").alt_text("new point"))
                .labels_at(&rows, PointLabels::default().syntax(TextSyntax::Math))?,
        );
    for style in [direct, projected, Recipe::read(&path)?] {
        assert!(style.bindings().is_empty());
        let applied = target.clone().apply_style(&style)?;
        assert_eq!(applied.get_line_width_label(), Some(&styled_formula("v")));
        assert_eq!(
            applied.get_series_key(),
            &LayerKey::Label(styled_formula("y").alt_text("new key"))
        );
        let point = &applied.description().point_layers()[0];
        assert_eq!(
            point.legend_content(),
            Some(&styled_formula("z").alt_text("new point"))
        );
        assert_eq!(
            point.get_point_labels(),
            Some(&options.clone().syntax(TextSyntax::Math))
        );
        assert_eq!(
            applied
                .read_element(&reference(&applied)?)?
                .category(DataRole::Labels)?,
            rows
        );
        for key in [LayerKey::Hidden, LayerKey::Auto] {
            let error = target
                .clone()
                .series_key(key)
                .apply_style(&style)
                .err()
                .unwrap();
            assert!(error.to_string().contains("series_key"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn label_style_keeps_data_directions_at_each_layout_owner() -> Result<()> {
    use crate::{
        coordinates::{DataCoordinate, DataPosition},
        elements::{ElementEdit, ElementEditField},
        recipe::{PlotRecipeScope, Recipe},
        text::{TextAlignment, TextLayout, TextOrientation},
        Color,
    };
    let point = |x, y| -> Result<_> {
        Ok(DataPosition::new(
            DataCoordinate::numeric(x)?,
            DataCoordinate::numeric(y)?,
        ))
    };
    let layout = |x, y| -> Result<_> {
        Ok(
            TextLayout::default().orientation(TextOrientation::data_direction(
                point(1., 1.)?,
                point(x, y)?,
            )),
        )
    };
    let rows = ["a", "b", "c"];
    let donor = layout(9876., 1.)?.alignment(TextAlignment::End);
    let ink = PointLabels::default().color(Color::rgb(53, 37, 77));
    let source = line()
        .x_tick_text_layout(donor.clone())
        .point_layer(
            layer()
                .label_text_layout(donor.clone())
                .labels_at(rows, ink.clone().layout(donor.clone()))?,
        )
        .point_layer(layer().labels_at(rows, ink.clone())?);
    let first = reference(&source)?;
    let source = source.edit_elements(
        [first],
        [ElementEdit::text_layout(
            donor.alignment(TextAlignment::Start),
        )],
    )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    assert!(!bytes.contains("9876"));
    source.get_recipe()?.style()?.write(&path)?;
    assert_eq!(std::fs::read_to_string(&path)?, bytes);
    let lower = layout(1., 3.)?;
    let upper = layout(2., 4.)?;
    let receiver = line()
        .x_tick_text_layout(upper.clone())
        .y_tick_text_layout(lower.clone())
        .point_layer(
            layer()
                .label_text_layout(lower.clone())
                .labels_at(rows, PointLabels::default())?,
        )
        .point_layer(
            layer()
                .label_text_layout(lower.clone())
                .labels_at(rows, PointLabels::default().layout(upper.clone()))?,
        );
    let first = reference(&receiver)?;
    let applied = receiver.apply_style(&Recipe::read(&path)?)?;
    let expected = lower.clone().alignment(TextAlignment::End);
    assert_eq!(
        applied.element_properties(&first)?.text_layout()?,
        Some(lower.clone().alignment(TextAlignment::Start))
    );
    let cleared =
        applied.edit_elements([first], [ElementEdit::clear(ElementEditField::TextLayout)])?;
    let plot = cleared.description();
    let points = plot.point_layers();
    assert_eq!(points[0].label_layout.as_ref(), Some(&expected));
    assert_eq!(
        points[0].get_point_labels(),
        Some(&ink.clone().layout(expected))
    );
    assert_eq!(
        points[1].get_point_labels(),
        Some(&ink.layout(upper.clone()))
    );
    assert_eq!(points[1].label_layout.as_ref(), Some(&lower));
    assert_eq!(
        plot.text_layouts().ticks,
        [Some(upper.alignment(TextAlignment::End)), Some(lower)]
    );
    Ok(())
}

#[test]
fn bound_label_style_rejects_replaced_slot_without_installing_a_key_edit() -> Result<()> {
    use crate::elements::LayerKey;
    let source = line()
        .series_key(LayerKey::Label(styled_formula("a")))
        .point_layer(layer().labels_at(["a", "b", "c"], PointLabels::default().alpha(0.2)?)?);
    let key = LayerKey::Label(Text::math("b"));
    let literal = layer()
        .labels_at(["a", "b", "c"], PointLabels::default().alpha(0.3)?)?
        .labels(CategoryValues::new("literal", ["a", "b", "c"])?);
    let mut target = line().series_key(key.clone()).point_layer(literal);
    let style = source.get_recipe()?.style()?;
    let error = crate::builder::recipe::style::apply_plot_recipe(&mut target, &style).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("point_layers[0]") && message.contains("labels_at"),
        "{message}"
    );
    assert_eq!(target.get_series_key(), &key);
    assert!(target.get_theme().is_none());
    assert!(target.description().point_layers()[0]
        .get_point_labels()
        .is_none());
    Ok(())
}

#[test]
fn named_attachments_style_only_the_effective_key_and_keep_receiver_policy() -> Result<()> {
    use crate::{
        elements::{Element, Layer, LayerKey, Overlay},
        recipe::{PlotRecipeScope, Recipe},
        TextSyntax,
    };
    let named = |name| Overlay::default().name(name);
    let keyed = |text| line().series_key(LayerKey::Label(text));
    let rect = || Ok::<_, crate::Error>(Layer::new(vec![Element::rect(0., 0., 1., 1.)?]));
    let outer = |text: Text| text.alignment(crate::text::TextAlignment::Start);
    let source = line()
        .overlay_with(keyed(styled_formula("a")), named("first"))?
        .overlay_with(
            keyed(styled_formula("b")),
            named("second").key(LayerKey::Label(outer(Text::new("former")))),
        )?
        .add_with(
            rect()?,
            named("shade").key(LayerKey::Label(styled_formula("c"))),
        )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("style.toml");
    let direct = source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    assert!(!bytes.contains("former"));
    let projected = source.get_recipe()?.style()?;
    projected.write(&path)?;
    assert_eq!(bytes, std::fs::read_to_string(&path)?);
    let xml = "<math><mi>v</mi></math>";
    let imported = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("own key");
    let target = line()
        .add_with(
            rect()?,
            named("shade").key(LayerKey::Label(Text::math("t"))),
        )?
        .overlay_with(keyed(imported.clone()), named("second"))?
        .overlay_with(
            line(),
            named("first").key(LayerKey::Label(imported.clone())),
        )?;
    for style in [direct, projected, Recipe::read(&path)?] {
        let applied = target.clone().apply_style(&style)?;
        let layers = applied.description().added_layers_spec();
        assert_eq!(
            layers[0].content.layer_key(),
            &LayerKey::Label(styled_formula("t"))
        );
        let second = layers[1].as_scientific().unwrap();
        assert!(!second.key_from_overlay);
        assert_eq!(
            second.source.payload.series_key,
            LayerKey::Label(outer(imported.clone()))
        );
        let first = layers[2].as_scientific().unwrap();
        assert!(first.key_from_overlay);
        let LayerKey::Label(key) = first.attachment_key() else {
            panic!("lost attachment key")
        };
        assert_eq!(key.get_alt_text(), Some("own key"));
        assert_eq!(key.get_markup_source(), None);
        assert_eq!(key.parts()[0].get_source(), Some(xml));
        assert_eq!(
            key.parts()[0].get_style(),
            styled_formula("v").parts()[0].get_style()
        );
        let wrong = line().overlay_with(keyed(imported.clone()), named("other"))?;
        let error = wrong.apply_style(&style).err().unwrap();
        assert!(error.to_string().contains("added_layers[0]"), "{error}");
    }
    Ok(())
}

#[test]
fn named_scientific_source_keeps_its_own_point_override_slots() -> Result<()> {
    use crate::{
        elements::{ElementEdit, Overlay},
        recipe::PlotRecipeScope,
    };
    let with_note = |text| -> Result<_> {
        let plot = line().point_layer(layer().labels_at(["a", "b", "c"], PointLabels::default())?);
        let root = reference(&plot)?;
        plot.edit_elements([root], [ElementEdit::text(text)])
    };
    let named = || Overlay::default().name("notes");
    let donor = line().overlay_with(with_note(styled_formula("x"))?, named())?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notes.toml");
    donor.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read(&path)?;
    donor.get_recipe()?.style()?.write(&path)?;
    assert_eq!(std::fs::read(&path)?, bytes);
    let host = with_note(Text::new("outer"))?;
    let outer = reference(&host)?;
    let host = host
        .overlay_with(with_note(Text::math("y"))?, named())?
        .apply_style(&crate::recipe::Recipe::read(&path)?)?;
    assert_eq!(
        host.element_properties(&outer)?.text()?,
        Some(Text::new("outer"))
    );
    let inner = &host.description().added_layers_spec()[0]
        .as_scientific()
        .unwrap()
        .source;
    let inner = Plot::<crate::kind::Line>::from_recipe_description(inner.clone());
    assert_eq!(
        inner.element_properties(&reference(&inner)?)?.text()?,
        Some(styled_formula("y"))
    );
    Ok(())
}

#[test]
fn overridden_keys_do_not_mask_the_independent_nested_point_role() -> Result<()> {
    use crate::{
        elements::{LayerKey, Overlay},
        recipe::PlotRecipeScope,
        TextRun,
    };
    let ambiguous = Text::runs(vec![
        styled_formula("b").parts()[0].clone(),
        TextRun::Math("x".into()),
    ]);
    let keyed = line().series_key(LayerKey::Label(ambiguous.clone()));
    let source = line().overlay(keyed.clone())?;
    for error in [
        source
            .get_recipe_with_scope(PlotRecipeScope::Style)
            .unwrap_err(),
        source.get_recipe()?.style().unwrap_err(),
    ] {
        let message = error.to_string();
        assert!(
            message.contains("added_layers[0]")
                && message.contains("layer_key")
                && message.contains("fragments.math"),
            "{message}"
        );
    }
    let source = keyed.point_layer(layer()).point_layer(
        layer()
            .legend_label(styled_formula("a"))
            .labels_at(["r", "s", "t"], PointLabels::default().alpha(0.4)?)?,
    );
    let target = |legend| {
        line().overlay(
            line()
                .series_key(LayerKey::Label("kept".into()))
                .point_layer(layer())
                .point_layer(
                    layer()
                        .legend_label(legend)
                        .labels_at(["u", "v", "w"], PointLabels::default())?,
                ),
        )
    };
    for key in [LayerKey::Auto, LayerKey::Hidden] {
        let host = line().overlay_with(source.clone(), Overlay::default().key(key))?;
        for style in [
            host.get_recipe_with_scope(PlotRecipeScope::Style)?,
            host.get_recipe()?.style()?,
        ] {
            let applied = target(Text::math("z"))?.apply_style(&style)?;
            let plot = &applied.description().added_layers_spec()[0]
                .as_scientific()
                .unwrap()
                .source;
            assert_eq!(plot.payload.series_key, LayerKey::Label("kept".into()));
            let point = &plot.point_layers()[1];
            assert_eq!(point.legend_content(), Some(&styled_formula("z")));
            assert_eq!(point.get_point_labels().unwrap().get_alpha(), Some(0.4));
            let error = target(ambiguous.clone())?
                .apply_style(&style)
                .err()
                .unwrap();
            let message = error.to_string();
            for path in [
                "added_layers[0]",
                "point_layers[1]",
                "legend_label",
                "fragments.math",
            ] {
                assert!(message.contains(path), "{message}");
            }
        }
    }
    Ok(())
}
