use super::{Format, Graphics};
use crate::{
    coordinates::Transform2D,
    elements::{ImageSampling, InterpolationStage, PixelData},
    output::{PgfOptions, PgfText},
    scales::{ColorDomain, ColorExtremes, ContinuousColorScale},
    Color, Drawing, Element, Result,
};

#[test]
fn strict_pdf_reports_the_second_page_field_before_writing_the_first() -> Result<()> {
    let cover = Drawing::new().size(96, 48).render()?;
    let pixels = PixelData::rgba8(1, 1, vec![0, 0, 0, 255])?.extent(0., 10., 0., 10.)?;
    let image = Element::image(pixels)
        .transform(Transform2D::figure_px())
        .name("detector")?;
    let out = Drawing::new().size(96, 48).add(image)?.render()?;
    let pages = crate::output::Pages::new(&[&cover, &out])?;
    let mut stream = b"prior".to_vec();
    let error = pages
        .write_to(&mut stream, Format::pdf().graphics(Graphics::VectorOnly))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("page 2") && error.contains("detector"),
        "{error}"
    );
    assert_eq!(stream, b"prior");
    Ok(())
}

#[test]
fn transparent_samples_can_paint_a_visible_transition_in_vector_only_output() -> Result<()> {
    // Both endpoints are clear. Interpolation before the color scale puts
    // the center inside the opaque range.
    let scale =
        ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0.3, 0.7)?))?.extremes(
            ColorExtremes::with(Some(Color::TRANSPARENT), Some(Color::TRANSPARENT), None),
        );
    let field = PixelData::scalar(2, 1, vec![Some(0.), Some(1.)])?
        .color_scale(scale)?
        .extent(0., 2., 0., 1.)?
        .sampling(ImageSampling::Bilinear)
        .interpolation_stage(InterpolationStage::Values)?;
    let drawing = Drawing::new()
        .size(2, 1)
        .add(Element::image(field).transform(Transform2D::figure_px()))?;
    let err = drawing
        .encode(Format::svg().graphics(Graphics::VectorOnly))
        .unwrap_err();
    assert!(err.to_string().contains("pixel field"), "{err}");
    Ok(())
}

#[test]
fn outlined_svg_links_escaped_accessible_labels_to_unique_elements() -> Result<()> {
    let out = crate::Plot::drawing()
        .size(280, 160)
        .title("Heading <α>")
        .alt_text("A & B")
        .render()?;
    let bytes = out.encode(Format::svg())?;
    let tree = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    for (attr, tag, text) in [
        ("aria-labelledby", "title", "Heading <α>"),
        ("aria-describedby", "desc", "A & B"),
    ] {
        let id = tree.root_element().attribute(attr).unwrap();
        let mut matches = tree.descendants().filter(|n| n.attribute("id") == Some(id));
        let label = matches.next().unwrap();
        assert!(label.has_tag_name(tag));
        assert_eq!(label.text(), Some(text));
        assert!(matches.next().is_none());
    }
    Ok(())
}

#[test]
fn document_text_cannot_inject_a_tex_command() -> Result<()> {
    let text = Element::text(r"\input^^41").at((24., 16.), Transform2D::figure_px())?;
    let pgf = Drawing::new()
        .size(96, 32)
        .add(text)?
        .encode(PgfOptions::default().text(PgfText::Document))?;
    let source = std::str::from_utf8(&pgf).unwrap();
    assert!(source.contains(r"\textbackslash{}input"));
    assert!(!source.contains(r"\input") && !source.contains("^^"));
    Ok(())
}

#[test]
fn inferred_tex_pages_apply_the_declared_color_mode() -> Result<()> {
    use crate::output::{PictexMode, PictexOptions};
    let item = toml_edit::Item::Value(r#"{mode="color_package"}"#.parse().unwrap());
    let inferred = Format::from_path("plates.TEX")?;
    let expected = Format::from(PictexOptions::default().mode(PictexMode::ColorPackage));
    assert_eq!(Format::decode_pages(&item, Some(inferred))?, expected);
    Ok(())
}
