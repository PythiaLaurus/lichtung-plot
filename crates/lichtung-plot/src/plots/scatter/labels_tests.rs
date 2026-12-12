use crate::{
    data::{DataPayload, DataRole, KeyValues, MemberAddress, SourceRows, TextValues},
    elements::{ElementQuery, ElementRef, ElementRole, LayerSlot, PointLabels},
    recipe::{BindingValueType, Bindings, RecipeFigure},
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
    let recipe = plot.get_recipe()?;
    let projected = recipe.style()?;
    let input = recipe
        .bindings()
        .iter()
        .find(|b| b.name() == "labels_at")
        .unwrap();
    assert_eq!(
        input.requirements()[0].value_type(),
        BindingValueType::Category
    );
    let direct = plot.get_recipe_with_scope(crate::recipe::PlotRecipeScope::Style)?;
    for style in [direct, projected] {
        assert!(style.bindings().is_empty());
        let err = base()?.apply_style(&style).err().unwrap();
        assert!(err.to_string().contains("labels_at"), "{err}");
        let actual = base()?
            .labels_at(
                ["$x$", "literal", "z"],
                PointLabels::default().syntax(TextSyntax::Mathtext),
            )?
            .apply_style(&style)?;
        let snapshot = actual.read_element(&labels(&actual, LayerSlot::Primary)?)?;
        assert_eq!(
            snapshot.get_element().unwrap().get_point_labels(),
            Some(&options.clone().syntax(TextSyntax::Mathtext))
        );
        assert_eq!(
            snapshot.category(DataRole::Labels)?.get(0),
            Some(Some("$x$"))
        );
    }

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
    Ok(())
}

#[test]
fn native_label_input_requires_a_real_vector_and_keeps_the_selected_field() -> Result<()> {
    use crate::{
        data::{LabelValues, RawKey},
        recipe::BindingSelector,
    };
    let options = PointLabels::default().syntax(TextSyntax::Math);
    let plot = base()?.labels_at(
        [Text::new("a"), Text::new("b"), Text::new("c")],
        options.clone(),
    )?;
    let mut recipe = plot.get_recipe()?;
    let inputs = || -> Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", [0., 1.]))?
            .bind("y", NumericValues::new("y", [2., 1.]))?
            .bind("source_rows", SourceRows::new([4, 93])?)
    };
    for binding in [
        inputs()?,
        inputs()?.bind("labels_at", CategoryValues::new("t", ["a", "b"])?)?,
        inputs()?.bind("labels_at", TextValues::new("t", [Text::new("short")])?)?,
        inputs()?.bind(
            "labels_at",
            TextValues::new("t", [Text::new("ok"), Text::math(r"\bad")])?,
        )?,
    ] {
        let err = recipe.check_with(&binding).unwrap_err();
        assert!(err.to_string().contains("plot.labels_at.values"), "{err}");
    }
    let key = RawKey::from(12);
    recipe.set_selector("plot.labels_at.values", BindingSelector::Key(key.clone()))?;
    let values = TextValues::nullable("t", [None, Some(Text::new(r"\bad"))])?;
    let table = Bindings::new().bind(key.clone(), LabelValues::Text(values.clone()))?;
    let RecipeFigure::Scatter(rebuilt) =
        recipe.build_with(&inputs()?.bind("labels_at", &table)?)?
    else {
        panic!("expected scatter")
    };
    let snapshot = rebuilt.read_element(&labels(&rebuilt, LayerSlot::Primary)?)?;
    assert_eq!(
        snapshot.get_element().unwrap().get_point_labels(),
        Some(&options)
    );
    let original = snapshot.values(DataRole::Labels)?;
    let DataPayload::TextValues(actual) = original.value() else {
        panic!("missing native input")
    };
    assert_eq!(actual.field_key(), Some(&key));
    assert_eq!(actual.get(1), values.get(1));
    assert_eq!(actual.is_valid(0), Some(false));
    let recaptured = rebuilt.get_recipe()?;
    let role = recaptured
        .bindings()
        .iter()
        .flat_map(crate::recipe::BindingInfo::requirements)
        .find(|r| r.role() == "plot.labels_at.values")
        .unwrap();
    assert_eq!(role.selector(), &BindingSelector::Key(key));
    Ok(())
}

#[test]
fn invalid_labels_report_the_original_record_and_span() -> Result<()> {
    assert!(PointLabels::default().alpha(f64::NAN).is_err());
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

fn svg(out: &crate::Output) -> Result<String> {
    Ok(String::from_utf8(
        out.encode(crate::output::Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .unwrap())
}

fn label_edit_style(ink: &crate::TextRunStyle) -> Result<crate::recipe::Recipe> {
    use crate::{
        elements::ElementEdit,
        recipe::{PlotRecipeScope, Recipe},
        text::{TextLayout, TextRotation},
        TextRun, Theme,
    };
    let donor = base()?.labels_at(["old", "data", "here"], PointLabels::default())?;
    let group = labels(&donor, LayerSlot::Primary)?;
    let block = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone();
    let name = Text::runs(vec![TextRun::Math("x".into()).style(ink.clone())])
        .style(block.clone().font_size(12.)?)
        .layout(TextLayout::default().rotation(TextRotation::degrees(4.)?))
        .alt_text("donor");
    let donor = donor
        .edit_elements([group.clone()], [ElementEdit::text(name.clone())])?
        .edit_elements(
            [group.clone()],
            [
                ElementEdit::text_style(block.font_size(14.)?),
                ElementEdit::text_layout(
                    TextLayout::default().rotation(TextRotation::degrees(8.)?),
                ),
            ],
        )?
        .edit_elements(
            [group.clone()],
            [ElementEdit::font_size(18.)?, ElementEdit::rotation(13.)?],
        )?
        .edit_elements([group.row_id(71)], [ElementEdit::text(name)])?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("labels.toml");
    donor.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let bytes = std::fs::read_to_string(&path)?;
    for field in ["donor", "row_id", "row_slot", "runs ="] {
        assert!(!bytes.contains(field), "{field}");
    }
    donor.get_recipe()?.style()?.write(&path)?;
    assert_eq!(bytes, std::fs::read_to_string(&path)?);
    Recipe::read(&path)
}

#[test]
fn whole_label_style_requires_the_edit_and_keeps_member_text_and_input_separate() -> Result<()> {
    use crate::{
        builder::recipe::style::apply_plot_recipe,
        elements::{ElementEdit, ElementEditField},
        scales::ColorChannel,
        TextRunStyle,
    };
    let ink = TextRunStyle::default().color(Color::rgb(17, 51, 85));
    let style = label_edit_style(&ink)?;
    let mut receiver = base()?.labels_at(["one", "two", "three"], PointLabels::default())?;
    let group = labels(&receiver, LayerSlot::Primary)?;
    let member = group.row_id(93);
    receiver = receiver.edit_elements([member.clone()], [ElementEdit::text("member")])?;
    let missing = apply_plot_recipe(&mut receiver, &style)
        .unwrap_err()
        .to_string();
    assert!(
        missing.contains("element_overrides[0]") && missing.contains("properties.text"),
        "{missing}"
    );
    let mut ambiguous = receiver.clone().edit_elements(
        [group.clone()],
        [ElementEdit::text(Text::from_markup(
            "$a$ and $b$",
            TextSyntax::Mathtext,
        )?)],
    )?;
    let error = apply_plot_recipe(&mut ambiguous, &style)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("properties.text") && error.contains("ambiguous fragments.math"),
        "{error}"
    );
    assert!(ambiguous.get_theme().is_none());
    let xml = "<math><mi>v</mi></math>";
    let text = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("current");
    let color = ColorChannel::fixed(Color::rgb(33, 66, 88));
    let applied = receiver
        .edit_elements(
            [group.clone()],
            [
                ElementEdit::text(text),
                ElementEdit::text_color(Some(color.clone())),
            ],
        )?
        .apply_style(&style)?;
    let properties = applied.element_properties(&group)?;
    let styled = properties.text()?.unwrap();
    assert_eq!(styled.get_alt_text(), Some("current"));
    assert_eq!(styled.get_markup_source(), None);
    assert_eq!(styled.parts()[0].get_source(), Some(xml));
    assert_eq!(styled.parts()[0].get_style(), Some(&ink));
    assert_eq!(
        styled.get_style().unwrap().get_font_size().to_bits(),
        12_f64.to_bits()
    );
    assert_eq!(
        styled
            .get_layout()
            .unwrap()
            .get_orientation()
            .unwrap()
            .get_fixed_rotation(),
        Some(crate::text::TextRotation::degrees(4.)?)
    );
    assert_eq!(
        properties.text_color()?.unwrap().fixed_color(),
        color.fixed_color()
    );
    assert_eq!(properties.font_size()?, Some(18.));
    assert_eq!(properties.rotation()?, Some(13.));
    let cleared = applied.edit_elements(
        [group.clone()],
        [
            ElementEdit::clear(ElementEditField::Text),
            ElementEdit::clear(ElementEditField::FontSize),
            ElementEdit::clear(ElementEditField::Rotation),
        ],
    )?;
    let properties = cleared.element_properties(&group)?;
    assert_eq!(properties.text()?, None);
    assert_eq!(properties.font_size()?, Some(14.));
    assert_eq!(properties.rotation()?, Some(8.));
    let display = svg(&cleared.render()?)?;
    for text in ["one", "member", "three"] {
        assert!(display.contains(&format!(">{text}</text>")), "{text}");
    }
    Ok(())
}

#[test]
fn rich_edits_pick_and_replay_with_the_original_identity() -> Result<()> {
    use crate::elements::{ElementEdit, ElementEditField};
    let plot = base()?.size(500, 320).labels_at(
        [
            Some(Text::math("x_0").alt_text("old")),
            None,
            Some(Text::new("$x_2$")),
        ],
        PointLabels::default()
            .color(Color::rgba(17, 51, 85, 0.7)?)
            .alpha(0.345)?,
    )?;
    let reference = labels(&plot, LayerSlot::Primary)?;
    let first = reference.row_id(71);
    let invalid = plot
        .clone()
        .edit_elements(
            [reference.row_slot(0)],
            [ElementEdit::text(Text::math(r"\bad"))],
        )
        .err()
        .unwrap();
    assert_eq!(
        invalid.diagnostic().unwrap().context().member(),
        Some(&MemberAddress::RowId(71))
    );
    let old = plot.render()?;
    let plot = plot.edit_elements(
        [first.clone()],
        [
            ElementEdit::text(Text::math(r"\frac{11}{23}").alt_text("new")),
            ElementEdit::font_size(22.)?,
            ElementEdit::text_offset((24., 26.))?,
        ],
    )?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("labels.toml");
    plot.recipe(&path)?;
    let source = std::fs::read_to_string(&path)?;
    assert!(!source.contains("x_0") && !source.contains("$x_2$"));
    let recipe = crate::recipe::Recipe::read(&path)?;
    let inputs = |rows| -> Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", [2., 0., 1.]))?
            .bind("y", NumericValues::new("y", [0., 2., 1.]))?
            .bind("source_rows", SourceRows::new(rows)?)?
            .bind(
                "labels_at",
                TextValues::nullable(
                    "t",
                    [
                        Some(Text::new("$x_2$")),
                        Some(Text::math("x_3").alt_text("rebound")),
                        None,
                    ],
                )?,
            )
    };
    let err = recipe.check_with(&inputs([4, 99, 93])?).unwrap_err();
    assert!(err.to_string().contains("row_id 71"), "{err}");
    let RecipeFigure::Scatter(plot) = recipe.build_with(&inputs([4, 71, 93])?)? else {
        panic!("expected scatter")
    };
    let reference = labels(&plot, LayerSlot::Primary)?;
    let first = reference.row_id(71);
    let frame = plot.render_for_picking()?;
    let display = svg(frame.output())?;
    assert!(display.contains("aria-label=\"new\"") && !display.contains(r"\frac"));
    assert!(display.contains("$x_2$") && !display.contains("aria-label=\"old\""));
    let doc = roxmltree::Document::parse(&display).unwrap();
    let group = doc
        .descendants()
        .find(|n| n.attribute("aria-label") == Some("new"))
        .unwrap();
    assert!(
        group
            .descendants()
            .any(|n| n.attribute("fill") == Some("#113355")
                && n.attribute("fill-opacity") == Some("0.345")),
        "{display}"
    );
    assert_eq!(
        frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::Point)
            .count(),
        3
    );
    let picked = frame
        .elements()
        .iter()
        .find(|el| el.reference() == Some(&first))
        .unwrap();
    let bounds = picked.visible_bounds().unwrap();
    let point = frame.project((0., 2.))?.unwrap();
    assert!(bounds.left() > point.0 + 19. && bounds.top() > point.1);
    assert!(frame
        .hit_test_with_radius(
            (
                bounds.left() + bounds.width() / 2.,
                bounds.top() + bounds.height() / 2.
            ),
            4.
        )?
        .iter()
        .any(|h| h.element().and_then(|el| el.reference()) == Some(&first)));
    let piece = frame.output().drawn_element(&reference.row_slot(1))?;
    assert_eq!(piece.role(), ElementRole::DataLabel);
    let replay = Plot::drawing().size(500, 320).add(piece)?.render()?;
    assert!(svg(&replay)?.contains("aria-label=\"new\""));
    let restored = plot.edit_elements(
        [first.clone()],
        [ElementEdit::clear(ElementEditField::Text)],
    )?;
    assert!(svg(&restored.render()?)?.contains("aria-label=\"rebound\""));
    assert!(svg(&old)?.contains("aria-label=\"old\""));
    let hidden = restored.edit_elements([first], [ElementEdit::visible(false)])?;
    assert!(!svg(&hidden.render()?)?.contains("aria-label=\"rebound\""));
    Ok(())
}

#[test]
fn overlay_and_facets_keep_selected_slots_and_local_edits() -> Result<()> {
    use crate::{
        elements::{ElementEdit, Overlay},
        layout::FacetSpec,
    };
    let source = base()?
        .labels_at(
            ["aa_0", "bb_1", "aa_2"],
            PointLabels::default().syntax(TextSyntax::Math),
        )?
        .facet(FacetSpec::column(CategoryValues::new(
            "group",
            ["a", "b", "a"],
        )?));
    let frame = source.render_for_picking()?;
    let selected = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::DataLabel && e.source_rows().unwrap().get(0) == Some(93))
        .unwrap();
    let at = selected.reference().unwrap();
    assert!(at.is_occurrence_restricted());
    let declaration = at.declaration();
    let placed = frame.output().text_metrics(at)?;
    assert_eq!(placed, frame.output().text_metrics(declaration.row_id(93))?);
    assert_eq!(
        placed,
        frame
            .output()
            .text_metrics_in(at.panel(), declaration.row_slot(1))?
    );
    assert!(frame
        .output()
        .text_metrics_in(at.panel(), declaration.row_slot(0))
        .is_err());
    assert!(frame
        .output()
        .text_metrics_in(&crate::layout::PanelPath::root(), at)
        .is_err());
    let visible = source
        .clone()
        .edit_elements(
            [at.clone()],
            [ElementEdit::text(Text::math("y_1").alt_text("facet"))],
        )?
        .render()?;
    assert!(svg(&visible)?.contains("aria-label=\"facet\""));
    let over = base()?.overlay_with(source, Overlay::default().source_view("a"))?;
    let child = labels(&over, LayerSlot::Added(0))?;
    let snapshot = over.read_element(&child)?;
    assert_eq!(
        snapshot.category(DataRole::Labels)?.get(2),
        Some(Some("aa_2"))
    );
    let last = child.row_id(4);
    let over = over.edit_elements(
        [last.clone()],
        [ElementEdit::text(Text::math("z_2").alt_text("overlay"))],
    )?;
    let recipe = over.get_recipe()?;
    let projected = recipe.style()?;
    assert!(projected.bindings().is_empty());
    let x = NumericValues::new("x", [2., 0., 1.]);
    let y = NumericValues::new("y", [0., 2., 1.]);
    let ids = SourceRows::new([4, 71, 93])?;
    let inputs = Bindings::new()
        .bind("x", &x)?
        .bind("y", &y)?
        .bind("source_rows", &ids)?
        .bind("layer_0_x", &x)?
        .bind("layer_0_y", &y)?
        .bind("layer_0_source_rows", &ids)?
        .bind(
            "layer_0_facet_column",
            CategoryValues::new("group", ["a", "a", "b"])?,
        )?
        .bind(
            "layer_0_labels_at",
            CategoryValues::new("eq", ["u_0", "v_1", "w_2"])?,
        )?;
    let RecipeFigure::Scatter(over) = recipe.build_with(&inputs)? else {
        panic!("expected scatter")
    };
    let paint = PointLabels::default()
        .color(Color::rgb(48, 71, 94))
        .alpha(0.6)?;
    let donor = base()?.overlay(base()?.labels_at(["p", "q", "r"], paint.clone())?)?;
    let over = over.apply_style(&donor.get_recipe()?.style()?)?;
    let child = labels(&over, LayerSlot::Added(0))?;
    assert_eq!(
        over.read_element(&child)?
            .get_element()
            .unwrap()
            .get_point_labels(),
        Some(&paint.syntax(TextSyntax::Math))
    );
    assert_eq!(
        over.read_element(&child)?
            .category(DataRole::Labels)?
            .get(0),
        Some(Some("u_0"))
    );
    let last = child.row_id(4);
    let frame = over.render_for_picking()?;
    let display = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    let edited = doc
        .descendants()
        .find(|node| node.attribute("aria-label") == Some("overlay"))
        .unwrap();
    assert!(edited
        .descendants()
        .any(|node| node.attribute("fill") == Some("#30475E")
            && node.attribute("fill-opacity") == Some("0.6")));
    assert_eq!(
        frame
            .elements()
            .iter()
            .filter(|el| el.role() == ElementRole::DataLabel)
            .count(),
        2
    );
    assert!(frame
        .elements()
        .iter()
        .any(|el| el.reference() == Some(&last)));
    assert!(!frame.output().drawn_element(&last)?.is_empty());
    Ok(())
}

#[test]
fn layout_uses_the_actual_projection_and_filters_before_font_admission() -> Result<()> {
    use crate::{
        coordinates::{DataCoordinate, DataPosition},
        elements::ElementEdit,
        plots::LabelEndpoints,
        text::{TextFit, TextLayout, TextOrientation, TextVisibility},
    };
    let point = |x, y| -> Result<_> {
        Ok(DataPosition::new(
            DataCoordinate::numeric(x)?,
            DataCoordinate::numeric(y)?,
        ))
    };
    let direction = |x, y| -> Result<_> {
        Ok(
            TextLayout::default().orientation(TextOrientation::data_direction(
                point(1., 0.)?,
                point(x, y)?,
            )),
        )
    };
    let layout = direction(9876., 0.)?
        .fit(TextFit::range(19., 19.)?)
        .visibility(TextVisibility::every(2, 1, LabelEndpoints::None)?);
    let style = base()?
        .labels_at(["a", "b", "c"], PointLabels::default().layout(layout))?
        .get_recipe()?
        .style()?;
    let opts = PointLabels::default().layout(direction(1., 2.)?);
    let configured = base()?
        .size(480, 320)
        .hue(CategoryValues::new("hue", ["b", "a", "b"])?);
    let plain = configured.render_for_picking()?;
    let plot = configured
        .labels_at(["\u{10ffff}", "middle", "\u{10ffff}"], opts)?
        .apply_style(&style)?;
    let frame = plot.render_for_picking()?;
    assert_eq!(frame.project((1., 1.))?, plain.project((1., 1.))?);
    let svg = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let run = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("middle"))
        .unwrap();
    assert_eq!(run.attribute("font-size"), Some("19"));
    assert!(run
        .attribute("transform")
        .unwrap()
        .starts_with("rotate(-90,"));
    let window = base()?
        .x_limits(0.5, 1.5)
        .labels_at(["\u{10ffff}", "ok", "\u{10ffff}"], PointLabels::default())?;
    window.preflight()?;
    let failing = base()?.labels_at(["ok", "\u{10ffff}", "yes"], PointLabels::default())?;
    let err = failing.preflight().unwrap_err();
    let context = err.diagnostic().unwrap().context();
    assert_eq!(context.role(), Some(DataRole::Labels));
    assert_eq!(context.member(), Some(&MemberAddress::RowId(93)));
    let target = labels(&failing, LayerSlot::Primary)?.row_slot(1);
    failing
        .edit_elements([target], [ElementEdit::visible(false)])?
        .render()?;
    Ok(())
}

#[test]
fn overlaid_slots_use_their_own_revision_and_host_window() -> Result<()> {
    use crate::{
        coordinates::{AxisSide, SecondaryAxis},
        elements::{ElementEdit, Overlay},
    };
    let overlay = Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [1., 1., 1.]),
    )
    .labels_at(
        ["\u{10ffff}", "inside", "\u{10ffff}"],
        PointLabels::default(),
    )?;
    let secondary = base()?
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0.5, 1.5)?)?
        .overlay_with(overlay.clone(), Overlay::default().x_axis(AxisSide::Top))?;
    let frame = secondary.render_for_picking()?;
    assert_eq!(
        frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::DataLabel)
            .count(),
        1
    );
    let host = base()?.x_limits(0.5, 1.5).overlay(overlay)?;
    let reference = labels(&host, LayerSlot::Added(0))?.row_slot(1);
    let frame = host.render_for_picking()?;
    let picked = frame
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::DataLabel)
        .unwrap();
    assert_eq!(picked.reference(), Some(&reference));
    assert!(!frame.output().drawn_element(&reference)?.is_empty());
    let host = host.edit_elements([reference], [ElementEdit::text("changed")])?;
    assert!(svg(&host.render()?)?.contains("changed"));
    Ok(())
}

#[test]
fn shared_and_member_paint_and_clipped_layout_survive_extraction() -> Result<()> {
    use crate::{
        elements::ElementEdit,
        scales::AlphaEncoding,
        text::{TextAnchor, TextBounds, TextLayout, TextOverflow, TextRotation},
    };
    let plot = base()?.size(480, 320).point_alpha(0.)?.labels_at(
        ["start", "middle", "end"],
        PointLabels::default().alpha(0.25)?,
    )?;
    let shared = labels(&plot, LayerSlot::Primary)?;
    let member = shared.row_id(93);
    let layout = TextLayout::default()
        .anchor(TextAnchor::top_left())
        .bounds(TextBounds::new(Some(14.), None, None)?)
        .rotation(TextRotation::vertical_down())
        .overflow(TextOverflow::clip());
    let plot = plot
        .edit_elements([shared.clone()], [ElementEdit::font_size(15.)?])?
        .edit_elements(
            [member.clone()],
            [
                ElementEdit::text_layout(layout),
                ElementEdit::font_size(20.)?,
                ElementEdit::text_alpha(Some(AlphaEncoding::fixed(0.6)?)),
                ElementEdit::opacity(0.5)?,
            ],
        )?;
    let frame = plot.render_for_picking()?;
    let point = frame.project((1., 1.))?.unwrap();
    let metrics = frame.output().text_metrics(&member)?;
    let layer = plot.element_ref(LayerSlot::Primary)?;
    assert_eq!(metrics, frame.output().text_metrics(layer.row_slot(1))?);
    assert_eq!(metrics.font_size().to_bits(), 20_f64.to_bits());
    assert!(metrics.visible_bounds().unwrap().height() <= 14.);
    let piece = frame.output().drawn_element(&member)?;
    let bounds = piece.ink_bounds().unwrap();
    assert!(bounds.top() >= point.1 - 0.01 && bounds.top() + bounds.height() <= point.1 + 14.01);
    let display = svg(frame.output())?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    for (word, size, alpha) in [
        ("start", "15", "0.25"),
        ("middle", "20", "0.6"),
        ("end", "15", "0.25"),
    ] {
        let run = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(word))
            .unwrap();
        assert_eq!(run.attribute("font-size"), Some(size));
        assert_eq!(run.attribute("fill-opacity"), Some(alpha));
    }
    let drawing = Plot::drawing().size(480, 320).add(piece)?;
    let replay = drawing.render()?;
    let moved = replay
        .drawn_element(&drawing.element_ref(ElementQuery::root())?)?
        .ink_bounds()
        .unwrap();
    assert!((moved.height() - bounds.height()).abs() < 0.01);
    let display = svg(&replay)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("opacity") == Some("0.5")));
    let hidden = plot
        .edit_elements([member.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics(&member)?.is_hidden());
    assert!(hidden.drawn_element(&member).is_err());
    assert!(!hidden.drawn_element(&shared)?.is_empty());
    Ok(())
}

#[test]
fn guide_title_styles_require_their_own_mapped_channel() -> Result<()> {
    use crate::{
        recipe::PlotRecipeScope,
        scales::{ColorChannel, SizeScale},
        TextRun, TextRunStyle,
    };
    let values = || NumericValues::new("size", [1., 2., 3.]);
    let mapped = || ColorChannel::numeric(values());
    let size = |text: &str| {
        Text::runs(vec![
            TextRun::Math(text.into()).style(TextRunStyle::default().underline(true))
        ])
    };
    let colored = |text: &str| Text::new(text).alignment(crate::text::TextAlignment::End);
    let source = base()?
        .point_size(values(), SizeScale::default())
        .point_size_label(size("a"))
        .point_color(mapped())
        .color_label(colored("old color"));
    let target = base()?
        .point_size(values(), SizeScale::default())
        .point_size_label(Text::math("b"));
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        source.get_recipe()?.style()?,
    ] {
        let actual = target
            .clone()
            .point_color(mapped())
            .color_label("new color")
            .apply_style(&style)?;
        assert_eq!(actual.get_color_label(), Some(&colored("new color")));
        assert_eq!(actual.get_point_size_label(), Some(&size("b")));
        for (plot, role) in [
            (
                target
                    .clone()
                    .point_color(ColorChannel::fixed(Color::rgb(3, 4, 5))),
                "color_label",
            ),
            (base()?.point_color(mapped()), "point_size_label"),
        ] {
            let error = plot.apply_style(&style).err().unwrap();
            assert!(error.to_string().contains(role), "{error}");
        }
    }
    Ok(())
}
