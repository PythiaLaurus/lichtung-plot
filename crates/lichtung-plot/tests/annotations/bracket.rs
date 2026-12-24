use lichtung_plot::{
    coordinates::{Affine2D, AxisScale, IntoDataPosition, Transform2D},
    elements::{
        BracketShape, BracketSide, ElementEdit as Edit, ElementEditField as Field, ElementQuery,
    },
    output::Format,
    Element, Plot, Result,
};

#[test]
fn bracket_dimensions_use_the_projected_directed_chord() -> Result<()> {
    use kurbo::{BezPath, PathEl, Point};
    let pair = [
        (10., 2.).into_data_position()?,
        (1000., 8.).into_data_position()?,
    ];
    for (width, side, sign) in [(400, BracketSide::Left, 1.), (800, BracketSide::Right, -1.)] {
        let plot = Plot::drawing()
            .size(width, 300)
            .x_limits(1., 10000.)
            .x_scale(AxisScale::Log10)
            .y_limits(0., 10.)
            .add_named(
                Element::bracket(&pair[0], &pair[1])?
                    .bracket_shape(BracketShape::Square)?
                    .bracket_side(side)?
                    .bracket_depth_px(15.)?
                    .bracket_offset_px(-3.)?,
                "span",
            )?;
        let layer = plot.element_ref("span")?;
        let leaf = plot.element_ref(ElementQuery::children(&layer))?;
        let plot = plot.edit_elements([layer], [Edit::line_width(2.)?])?;
        let props = plot.element_properties(&leaf)?;
        assert_eq!(
            (
                props.bracket_depth_px()?,
                props.bracket_offset_px()?,
                props.line_width()?
            ),
            (Some(15.), Some(-3.), Some(2.))
        );
        let out = plot.render()?;
        let bytes = out.encode(Format::svg())?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let ink = doc
            .descendants()
            .find(|n| {
                n.has_tag_name("path")
                    && n.attribute("stroke-width")
                        .and_then(|s| s.parse::<f64>().ok())
                        == Some(2.)
            })
            .unwrap();
        let path = BezPath::from_svg(ink.attribute("d").unwrap()).unwrap();
        let [PathEl::MoveTo(a), PathEl::LineTo(b), PathEl::LineTo(c), PathEl::LineTo(d)] =
            *path.elements()
        else {
            panic!("{path:?}")
        };
        // log10 maps the original x positions to 1/4 and 3/4 of this axisless page.
        let start = Point::new(f64::from(width) / 4., 240.);
        let end = Point::new(f64::from(width) * 0.75, 60.);
        let normal = (end - start).normalize().turn_90() * -sign;
        assert!(
            a.distance(start - normal * 3.) < 1e-6 && d.distance(end - normal * 3.) < 1e-6,
            "{path:?}"
        );
        assert!(b.distance(start + normal * 12.) < 1e-6 && c.distance(end + normal * 12.) < 1e-6);
        let reset = plot.edit_elements(
            [leaf.clone()],
            [
                Edit::clear(Field::BracketDepthPx),
                Edit::clear(Field::BracketOffsetPx),
            ],
        )?;
        let props = reset.element_properties(&leaf)?;
        assert_eq!(
            (
                props.bracket_depth_px()?,
                props.bracket_offset_px()?,
                props.line_width()?
            ),
            (None, None, Some(2.))
        );
        let snapshot = reset.read_element(&leaf)?;
        assert_eq!(
            snapshot
                .get_element()
                .unwrap()
                .get_bracket()
                .unwrap()
                .endpoints
                .as_ref(),
            Some(&pair)
        );
    }
    Ok(())
}

#[test]
fn bracket_labels_share_the_original_record_and_frozen_ink() -> Result<()> {
    use lichtung_plot::{data::SourceRows, elements::Layer, CategoryValues, NumericValues};
    // The first record is missing. The retained record runs right-to-left,
    // so its left cusp is 15 px *below* the chord, and the label reads upright.
    let layer = Layer::new([Element::bracket_template()])
        .endpoints(
            NumericValues::new("start", [f64::NAN, 8.]),
            NumericValues::new("from", [3., 5.]),
            NumericValues::new("end", [7., 2.]),
            NumericValues::new("to", [4., 5.]),
        )?
        .text(CategoryValues::new("label", ["missing", "native"])?)?
        .source_rows(SourceRows::new([55, 0])?)?;
    let plot = Plot::drawing()
        .size(400, 300)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .add_named(layer, "link")?;
    let root = plot.element_ref("link")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let row = leaf.row_id(0);
    let plot = plot.edit_elements(
        [row.clone()],
        [Edit::font_size(24.)?, Edit::bracket_offset_px(-3.)?],
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(root.row_slot(1))?;
    assert!((metrics.font_size() - 24.).abs() < 1e-6);
    let bounds = metrics.page_logical_bounds().unwrap();
    assert!(
        bounds.top() >= 162. - 0.01 && (bounds.left() + bounds.width() / 2. - 200.).abs() < 1.,
        "{bounds:?}"
    );
    assert!(out.text_metrics(leaf.row_id(55)).is_err());
    let text = out.text_outline(&row)?;
    let (x, y, _, _) = text.bounds().unwrap();
    assert!(y >= 162. && x > 80., "{:?}", text.bounds());
    let fragment = out.drawn_element(&row)?;
    assert!(fragment.height() > bounds.height() && fragment.width() >= 240.);
    let hit = |point| -> Result<bool> {
        Ok(frame
            .hit_test(point)?
            .iter()
            .filter_map(|h| h.element())
            .any(|h| h.reference() == Some(&row) && h.source_rows().unwrap().as_slice() == [0]))
    };
    // Probe just inside the cusp (its exact extreme is a paint boundary)
    // and in the actual glyph region, independent of font outlines.
    assert!(hit((200., 161.9))?);
    let mut glyph = false;
    for dx in 0..12 {
        if hit((x + f64::from(dx), y + bounds.height() / 2.))? {
            glyph = true;
            break;
        }
    }
    assert!(glyph);
    // Detaching the declaration must keep the row ID address, not just
    // bake the edited style into the first surviving stroke.
    let copy = Plot::drawing().add_named(plot.read_element(&leaf)?, "copy")?;
    let copied = copy
        .element_ref(ElementQuery::children(&copy.element_ref("copy")?))?
        .row_id(0);
    assert_eq!(
        copy.element_properties(&copied)?.bracket_offset_px()?,
        Some(-3.)
    );
    let copy = copy.edit_elements([copied.clone()], [Edit::clear(Field::BracketOffsetPx)])?;
    assert_eq!(copy.element_properties(&copied)?.bracket_offset_px()?, None);
    let changed = plot.edit_elements([leaf.clone()], [Edit::text("replacement")])?;
    let reset = changed.edit_elements([leaf.clone()], [Edit::clear(Field::Text)])?;
    assert!(reset.element_properties(&leaf)?.text()?.is_none());
    let encode = |out: &lichtung_plot::Output| -> Result<String> {
        Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
    };
    // Distinct source positions can collapse only after projection. The
    // diagnostic and recovery must still use the original record identity.
    let flat = Transform2D::data().after(Affine2D::scale(0., 1.)?);
    let collapsed = reset.edit_elements([row.clone()], [Edit::transform(flat)])?;
    let err = collapsed.render().unwrap_err().to_string();
    assert!(
        err.contains("link") && err.contains("row_id(0)") && err.contains("coincident"),
        "{err}"
    );
    let recovered = collapsed.edit_elements([row], [Edit::clear(Field::Transform)])?;
    assert!(encode(&recovered.render()?)?.contains("native"));
    assert!(!encode(out)?.contains("missing"));
    Ok(())
}

fn bracket_recipe_roundtrip(
    recipe: &lichtung_plot::recipe::Recipe,
) -> Result<(lichtung_plot::recipe::Recipe, String)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bracket.toml");
    recipe.write(&path)?;
    let source = std::fs::read_to_string(&path)?;
    Ok((lichtung_plot::recipe::Recipe::read(&path)?, source))
}

#[test]
fn bracket_recipe_keeps_typed_endpoints_and_formula_binding() -> Result<()> {
    use lichtung_plot::{
        composition::ImageAsset,
        recipe::{Bindings, RecipeFigure},
        FormulaBox, Text, TextRun,
    };
    let measured = |width| -> Result<FormulaBox> {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='12'/>");
        FormulaBox::from_asset(ImageAsset::from_svg_bytes(svg.as_bytes())?, 8.)
    };
    let pair = [
        (2., 1.).into_data_position()?,
        (9., 8.).into_data_position()?,
    ];
    let text = Text::runs(vec![TextRun::formula(measured(20)?)]);
    let recipe = Plot::drawing()
        .add_named(
            Element::bracket(&pair[0], &pair[1])?.bracket_text(text)?,
            "b",
        )?
        .get_recipe()?;
    let (stored, toml) = bracket_recipe_roundtrip(&recipe)?;
    assert!(toml.contains("kind = \"bracket\""), "{toml}");
    let binding = stored
        .bindings()
        .iter()
        .find(|binding| {
            binding
                .requirements()
                .iter()
                .any(|req| req.role().ends_with(".elements[0].text.runs[0].formula"))
        })
        .expect("formula binding")
        .name()
        .to_owned();
    let RecipeFigure::Drawing(plot) =
        stored.build_with(&Bindings::new().bind(binding.as_str(), measured(40)?)?)?
    else {
        panic!("expected drawing")
    };
    let leaf = plot.element_ref(ElementQuery::children(&plot.element_ref("b")?))?;
    let snapshot = plot.read_element(&leaf)?;
    let spec = snapshot.get_element().unwrap().get_bracket().unwrap();
    assert_eq!(spec.endpoints.as_ref(), Some(&pair));
    let formula = spec.get_text().unwrap().parts()[0].get_formula().unwrap();
    assert_eq!(formula.advance().to_bits(), 40_f64.to_bits());
    assert!(recipe.style()?.bindings().is_empty());
    Ok(())
}

#[test]
fn bracket_style_keeps_receiver_science_body_and_rejects_wrong_role() -> Result<()> {
    use lichtung_plot::{
        data::DataRole, elements::Layer, CategoryValues, NumericValues, Text, Theme,
    };
    let title = Theme::publication()
        .typography()
        .get_root()
        .get_title()
        .clone()
        .font_size(21.)?;
    let layer = |element, label: &str, x0: f64| -> Result<Layer> {
        Layer::new([element])
            .endpoints(
                NumericValues::new("x0", [x0]),
                NumericValues::new("y0", [2.]),
                NumericValues::new("x1", [8.]),
                NumericValues::new("y1", [7.]),
            )?
            .text(CategoryValues::new("label", [label])?)
    };
    let styled = Element::bracket_template()
        .bracket_shape(BracketShape::Square)?
        .bracket_side(BracketSide::Right)?
        .bracket_depth_px(22.)?
        .bracket_offset_px(-5.)?
        .bracket_text(Text::new("SECRET").style(title))?;
    let source = Plot::drawing().add_named(layer(styled, "SOURCE", 12345.678)?, "link")?;
    let full = source.get_recipe()?;
    let (style, toml) = bracket_recipe_roundtrip(&full.style()?)?;
    assert!(style.bindings().is_empty() && toml.contains("role = \"bracket\""));
    for excluded in ["SECRET", "SOURCE", "endpoints", "12345.678", "x0"] {
        assert!(!toml.contains(excluded), "{excluded}: {toml}");
    }
    let target = Plot::drawing()
        .size(400, 300)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .add_named(
            layer(Element::bracket_template(), "TARGET_BODY", 2.)?,
            "link",
        )?;
    let applied = target.apply_style(&style)?;
    let root = applied.element_ref("link")?;
    let leaf = applied.element_ref(ElementQuery::children(&root))?;
    let snapshot = applied.read_element(&leaf)?;
    let spec = snapshot.get_element().unwrap().get_bracket().unwrap();
    assert!(spec.endpoints.is_none());
    assert_eq!(
        (spec.shape, spec.side),
        (BracketShape::Square, BracketSide::Right)
    );
    assert_eq!(
        (spec.bracket_depth_px, spec.bracket_offset_px),
        (Some(22.), Some(-5.))
    );
    let layer = applied.read_element(&root)?;
    assert_eq!(layer.numeric(DataRole::X0)?.get(0).unwrap(), Some(2.));
    assert_eq!(
        layer.category(DataRole::Text)?.get(0),
        Some(Some("TARGET_BODY"))
    );
    let out = applied.render()?;
    let svg =
        String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).expect("UTF-8");
    assert!(svg.contains("TARGET_BODY") && !svg.contains("SECRET"));
    assert!((out.text_metrics(root.row_slot(0))?.font_size() - 21.).abs() < 1e-6);
    let wrong = Plot::drawing().add_named(Element::segment_xy(0., 0., 1., 1.)?, "link")?;
    let err = wrong
        .apply_style(&style)
        .err()
        .expect("role mismatch")
        .to_string();
    assert!(err.contains("bracket") && err.contains("segment"), "{err}");
    Ok(())
}

#[test]
fn bracket_recipe_rejects_legacy_aliases_and_wrong_fields() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bad.toml");
    for (body, needle) in [
        ("kind=\"bracket\",width_px=2", "unknown declaration field"),
        ("kind=\"bracket\",offset_px=-2", "unknown declaration field"),
        ("kind=\"segment\",bracket_offset_px=-1", "bracket field"),
        ("kind=\"bracket\",bracket_depth_px=0", "bracket_depth_px"),
    ] {
        std::fs::write(
            &path,
            format!("recipe_version=\"0.7.0\"\n[plot]\nkind=\"drawing\"\ninput.blank={{}}\nprimary_present=false\n[[plot.added_layers]]\nslot=0\nelements=[{{ {body} }}]\n"),
        )?;
        let err = lichtung_plot::recipe::Recipe::read(&path)
            .expect_err("invalid recipe")
            .to_string();
        assert!(err.contains(needle), "{body}: {err}");
    }
    Ok(())
}
