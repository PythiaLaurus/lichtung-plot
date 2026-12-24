use lichtung_plot::{
    coordinates::Transform2D,
    elements::Path2D,
    output::{Format, PngSizing},
    style::{LinePattern, Stroke},
    text::PathAlign,
    Color, Element, Output, Plot, Result,
};

pub(super) fn png(out: &Output, width: u32) -> Result<resvg::tiny_skia::Pixmap> {
    Ok(resvg::tiny_skia::Pixmap::decode_png(
        &out.encode(Format::png().sizing(PngSizing::Width(width)))?,
    )
    .unwrap())
}

pub(super) fn pattern(out: &Output) -> Result<(String, Vec<f64>, f64)> {
    let svg = out.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let p = doc
        .descendants()
        .find(|n| n.has_attribute("stroke-dasharray"))
        .unwrap();
    let seq = p
        .attribute("stroke-dasharray")
        .unwrap()
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    Ok((
        p.attribute("d").unwrap().to_owned(),
        seq,
        p.attribute("stroke-dashoffset")
            .unwrap_or("0")
            .parse()
            .unwrap(),
    ))
}

#[test]
fn tiny_cycles_refuse_device_overflow_before_expansion() -> Result<()> {
    use lichtung_plot::errors::{BudgetResource, DiagnosticKind};
    let path = Path2D::new()
        .move_to(20., 20.)?
        .cubic_to(20., 120., 120., 120., 120., 20.)?;
    let plot = Plot::drawing().add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?
                    .pattern(LinePattern::dashes([0.00001, 0.00001], 0.)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let err = plot
        .add(Element::pathtext(road, "I").gap(1.)?)?
        .render()
        .unwrap_err();
    assert!(
        matches!(
            err.diagnostic().unwrap().kind(),
            DiagnosticKind::BudgetExceeded {
                resource: BudgetResource::RasterDashes,
                required: 10_000_000,
                limit: 1_000_000
            }
        ),
        "{err:?}"
    );
    Ok(())
}

#[test]
fn a_split_without_a_representable_raster_phase_is_rejected() -> Result<()> {
    let path = Path2D::new()
        .move_to(0., 10.)?
        .line_to(150., 10.)?
        .quad_to(160., 10., 160., 60.)?;
    let plot = Plot::drawing().size(180, 80).add_named(
        Element::path(path)
            .transform(Transform2D::figure_px())
            .stroke(
                Stroke::new(Color::rgb(0, 0, 0), 2.)?
                    .pattern(LinePattern::dashes([7.3, 4.7], 1.1)?),
            ),
        "road",
    )?;
    let road = plot.element_ref("road")?;
    let cut = |end: f64| {
        plot.clone()
            .add(
                Element::pathtext(&road, " ")
                    .align(PathAlign::End)
                    .at(end / 2.)?
                    .gap(end / 2.)?,
            )?
            .render()
    };
    // The fixed suffix 6.351 puts this end halfway between consecutive
    // stations. Neither adjacent f32 start can produce the old end.
    let err = cut(35.849).unwrap_err().to_string();
    assert!(err.contains("raster dash phase"), "{err}");
    Ok(())
}
