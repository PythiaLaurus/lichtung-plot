use crate::{
    data::{DataPayload, DataRole, KeyValues, MemberAddress, SourceRows, TextValues},
    elements::{ElementQuery, ElementRef, ElementRole, LayerSlot, PointLabels},
    recipe::{Bindings, RecipeFigure},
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
fn invalid_labels_report_the_original_record_and_span() -> Result<()> {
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
    assert_eq!(
        cleared.element_properties(&member)?.text()?,
        Some(Text::new("member"))
    );
    assert_eq!(
        cleared
            .read_element(&group)?
            .category(DataRole::Labels)?
            .get(0),
        Some(Some("one"))
    );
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
    let restored = plot.edit_elements([first], [ElementEdit::clear(ElementEditField::Text)])?;
    assert!(svg(&restored.render()?)?.contains("aria-label=\"rebound\""));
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
    assert_eq!(
        over.read_element(&child)?
            .category(DataRole::Labels)?
            .get(2),
        Some(Some("aa_2"))
    );
    let last = child.row_id(4);
    let over = over.edit_elements(
        [last.clone()],
        [ElementEdit::text(Text::math("z_2").alt_text("overlay"))],
    )?;
    let frame = over.render_for_picking()?;
    assert!(svg(frame.output())?.contains("aria-label=\"overlay\""));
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

fn coincident() -> Result<Plot<crate::kind::Scatter>> {
    Ok(Plot::scatter(
        NumericValues::new("x", [1.; 3]),
        NumericValues::new("y", [1.; 3]),
    )
    .source_rows(SourceRows::new([71, 93, 4])?)
    .x_limits(0., 2.)
    .y_limits(0., 2.)
    .size(620, 290))
}

#[test]
fn repel_uses_final_frame_and_outlined_point_for_capture_and_picking() -> Result<()> {
    use crate::{
        style::Stroke,
        text::{LabelRepel, RepelDirection, TextFrame, TextLayout},
        Theme,
    };
    let theme = Theme::publication();
    let annotations = theme
        .annotations()
        .clone()
        .label_leader(Stroke::new(Color::rgb(1, 23, 45), 1.)?)?;
    let plot = coincident()?
        .theme(theme.customize().annotations(annotations).build()?)
        .point_outline_stroke(Stroke::new(Color::rgb(12, 34, 56), 8.)?)
        .labels_at(
            ["a", "much longer", "cc"],
            PointLabels::default()
                .layout(TextLayout::default().frame(TextFrame::square()))
                .repel(
                    LabelRepel::default()
                        .direction(RepelDirection::X)
                        .point_padding_px(12.)?,
                ),
        )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let decisions = out.layout_report()?.label_repels();
    assert_eq!(decisions.len(), 3);
    let root = labels(&plot, LayerSlot::Primary)?;
    let point = frame
        .elements()
        .iter()
        .find(|el| el.role() == ElementRole::Point)
        .unwrap()
        .ink_bounds()
        .unwrap();
    let mut boxes: Vec<crate::layout::Rect> = Vec::new();
    for (item, id) in decisions.iter().zip([71, 93, 4]) {
        assert_eq!(item.reference(), &root.row_id(id));
        let b = item.box_rect().unwrap();
        let actual = out
            .text_metrics(item.reference())?
            .page_ink_bounds()
            .unwrap();
        assert!(
            (actual.left() - b.left()).abs() < 0.002 && (actual.width() - b.width()).abs() < 0.002
        );
        assert!(item.offset().unwrap()[1].abs() < 1e-8);
        for other in &boxes {
            assert!(
                other.left() + other.width() + 6. <= b.left()
                    || b.left() + b.width() + 6. <= other.left()
            );
        }
        boxes.push(b);
    }
    let first = &decisions[0];
    let (sx, sy, ex, ey) = first.leader().unwrap().bounds().unwrap();
    assert!(
        (sx - point.left() - point.width()).abs() < 0.01 && (ex - boxes[0].left()).abs() < 0.002
    );
    assert!(ex - sx >= 14.99);
    // Coincident anchors share the horizontal ray. Only its last opaque
    // shaft contributes at the midpoint between marker and nearest frame.
    let top = decisions
        .iter()
        .rev()
        .find(|item| item.box_rect().unwrap().left() > sx)
        .unwrap();
    let hits = frame.hit_test_with_radius((sx.midpoint(ex), sy.midpoint(ey)), 0.)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].element().unwrap().reference(),
        Some(top.reference())
    );
    let piece = out.drawn_element(first.reference())?;
    assert!(svg(&Plot::drawing().size(400, 240).add(piece)?.render()?)?
        .to_ascii_lowercase()
        .contains("#01172d"));
    Ok(())
}

#[test]
fn repel_measures_all_ink_before_applying_the_panel_clip() -> Result<()> {
    use crate::text::{LabelRepel, TextLayout, TextOverflow, TextVisibility};
    let layout = TextLayout::default()
        .visibility(TextVisibility::all())
        .overflow(TextOverflow::clip());
    let plot = Plot::scatter(NumericValues::new("x", [2.]), NumericValues::new("y", [1.]))
        .x_limits(0., 2.)
        .y_limits(0., 2.)
        .labels_at(
            ["edge member"],
            PointLabels::default()
                .layout(layout)
                .repel(LabelRepel::default()),
        )?;
    let out = plot.render()?;
    let edge = &out.layout_report()?.label_repels()[0];
    let text = out.text_metrics(edge.reference())?;
    let bounds = edge.box_rect().unwrap();
    assert!(bounds.width() >= text.width());
    assert!(bounds.left() + bounds.width() < edge.anchor()[0]);
    assert_eq!(
        text.visible_bounds().unwrap(),
        text.page_ink_bounds().unwrap()
    );
    Ok(())
}

#[test]
fn repel_does_not_expand_the_window_or_discard_a_failed_member() -> Result<()> {
    use crate::{
        layout::LabelHideReason,
        text::{LabelRepel, RepelDirection, RepelFailure},
    };
    let policy = LabelRepel::default().direction(RepelDirection::X);
    let make = |rule| {
        coincident()?.size(260, 240).labels_at(
            [
                "unbreakable_label_that_cannot_fit_beside_the_point",
                "b",
                "c",
            ],
            PointLabels::default().repel(rule),
        )
    };
    let strict = make(policy.clone())?;
    let error = strict.render().err().unwrap();
    assert_eq!(
        error.diagnostic().unwrap().context().element(),
        Some(&labels(&strict, LayerSlot::Primary)?.row_id(71))
    );
    assert_eq!(
        error.diagnostic().unwrap().context().member(),
        Some(&MemberAddress::RowId(71)),
        "{error}"
    );
    let plot = make(policy.failure(RepelFailure::Hide))?;
    let out = plot.render()?;
    let decisions = out.layout_report()?.label_repels();
    assert_eq!(
        decisions[0].hide_reason(),
        Some(LabelHideReason::UnresolvedConflict)
    );
    assert!(out.text_metrics(decisions[0].reference())?.is_hidden());
    let opposing = decisions[0].conflicts();
    assert_eq!(opposing.len(), 3);
    let other = opposing[1].reference().unwrap();
    assert_eq!(other.role(), ElementRole::Point);
    assert_eq!(
        other.selection(),
        Some(&crate::elements::ElementSelection::RowId(93))
    );
    assert!(!decisions[1].hidden() && !decisions[2].hidden());
    let wider = plot.size(1100, 240).render()?;
    assert!(wider
        .layout_report()?
        .label_repels()
        .iter()
        .all(|p| !p.hidden()));
    Ok(())
}

#[test]
fn repel_detached_collection_keeps_the_anchor_rows_but_does_not_reinstall_points() -> Result<()> {
    use crate::{elements::ElementEdit, text::LabelRepel, Canvas};
    let source = coincident()?.labels_at(
        ["first", "middle", "last"],
        PointLabels::default().repel(LabelRepel::default().min_leader_px(0.)?),
    )?;
    let original = labels(&source, LayerSlot::Primary)?;
    let source = source.edit_elements([original.row_id(93)], [ElementEdit::font_size(21.)?])?;
    let collection = source.read_element(&original)?;
    let board = Canvas::grid(1, 1)?.panel(0, 0, collection)?.size(640, 350);
    let installed = board.element_ref(ElementQuery::root().role(ElementRole::DataLabel))?;
    assert_ne!(installed, original);
    assert!(board.element_info(&installed)?.parent().is_none());
    let frame = board.render_for_picking()?;
    let out = frame.output();
    let reports = out.layout_report()?.label_repels();
    assert_eq!(reports.len(), 3);
    assert!(!frame
        .elements()
        .iter()
        .any(|e| e.role() == ElementRole::Point));
    assert_eq!(reports[1].reference(), &installed.row_id(93));
    assert!(reports[1].leader().is_some());
    assert!(reports[1].box_rect().unwrap().height() > reports[0].box_rect().unwrap().height());
    assert!(!out.drawn_element(&installed.row_id(93))?.is_empty());
    let snapshot = board.read_element(&installed)?;
    let replaced = board.replace_element(&installed, snapshot)?;
    assert!(replaced.element_info(&installed).is_err());
    assert_eq!(
        replaced.element_ref(ElementQuery::root())?.role(),
        ElementRole::DataLabel
    );
    Ok(())
}
