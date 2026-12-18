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
