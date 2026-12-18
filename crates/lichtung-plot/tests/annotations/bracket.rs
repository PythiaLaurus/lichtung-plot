use lichtung_plot::{
    coordinates::{AxisScale, IntoDataPosition},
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
        let p = Point::new(f64::from(width) / 4., 240.);
        let q = Point::new(f64::from(width) * 0.75, 60.);
        let n = (q - p).normalize().turn_90() * -sign;
        assert!(
            a.distance(p - n * 3.) < 1e-6 && d.distance(q - n * 3.) < 1e-6,
            "{path:?}"
        );
        assert!(b.distance(p + n * 12.) < 1e-6 && c.distance(q + n * 12.) < 1e-6);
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
