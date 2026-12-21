//! Read back the delivered image payloads independently of page inspection.
use super::{Format, Graphics};
use crate::{
    composition::{decode_raster_rgba8, read_data_uri, ImageAsset, ObjectFit, Placement},
    coordinates::{Affine2D, DataClip, Transform2D},
    elements::{ImageSampling, InterpolationStage, Path2D, PixelData},
    layout::Rect,
    output::ExportRegion,
    render::pixel_field::encode_rgba8_png_data_uri,
    scales::{ColorDomain, ColorSpace, ColorStop, ContinuousColorScale, SequentialGradient},
    style::{FillRule, OpaqueColor, Paint},
    Color, Drawing, Element, Output, Result,
};

fn field(transform: Transform2D) -> Result<Element> {
    let gradient = SequentialGradient::new([
        ColorStop::new(0., OpaqueColor::rgb(0, 0, 0))?,
        ColorStop::new(1., OpaqueColor::rgb(255, 255, 255))?,
    ])?
    .in_space(ColorSpace::Srgb);
    let scale =
        ContinuousColorScale::sequential(Some(gradient), Some(ColorDomain::exact(0., 1.)?))?;
    let values = (0..192).map(|x| Some(f64::from(x % 2))).collect::<Vec<_>>();
    let pixels = PixelData::scalar(192, 1, values)?
        .color_scale(scale)?
        .extent(0., 96., 0., 48.)?
        .sampling(ImageSampling::Bilinear)
        .interpolation_stage(InterpolationStage::Values)?;
    Ok(Element::image(pixels).transform(transform))
}

fn strip() -> Result<Output> {
    Drawing::new()
        .size(96, 48)
        .add(field(Transform2D::figure_px())?.name("detector")?)?
        .render()
}

fn pngs(svg: &[u8]) -> Vec<Vec<u8>> {
    let text = std::str::from_utf8(svg).unwrap();
    let doc = roxmltree::Document::parse(text).unwrap();
    doc.descendants()
        .filter(|node| node.has_tag_name("image"))
        .filter_map(|n| n.attribute("href"))
        .filter(|s| s.starts_with("data:image/png;"))
        .map(|uri| read_data_uri(uri).unwrap().1)
        .collect()
}

fn dims(png: &[u8]) -> (u32, u32) {
    let reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    (reader.info().width, reader.info().height)
}

fn outside_png(svg: &[u8]) -> String {
    let text = std::str::from_utf8(svg).unwrap();
    let doc = roxmltree::Document::parse(text).unwrap();
    let mut cleaned = text.to_string();
    let ranges: Vec<_> = doc
        .descendants()
        .filter_map(|n| n.attribute_node("href"))
        .filter(|a| a.value().starts_with("data:image/png;"))
        .map(|a| a.range_value())
        .collect();
    for range in ranges.into_iter().rev() {
        cleaned.replace_range(range, "");
    }
    cleaned
}

#[test]
fn mixed_samples_the_field_not_its_preview_and_leaves_every_other_token_alone() -> Result<()> {
    let photo = encode_rgba8_png_data_uri(1, 1, &[2, 7, 11, 139])?;
    let bytes = read_data_uri(&photo)?.1;
    let asset = ImageAsset::from_png_bytes(&bytes)?;
    let px = Transform2D::figure_px();
    let out = Drawing::new()
        .size(180, 96)
        .add(field(px.clone())?)?
        .add(
            Element::path(Path2D::rect(110., 10., 30., 22.)?)
                .transform(px.clone())
                .fill_paint(Color::rgb(1, 2, 3)),
        )?
        .add(Element::text("label").at((109., 60.), px.clone())?)?
        .add(Element::image_asset(asset).at((160., 84.), px)?)?
        .render()?;
    for preserve in [false, true] {
        let svg = Format::svg().preserve_text(preserve);
        let default = out.encode(svg.clone())?;
        let initial = pngs(&default);
        assert_eq!(dims(&initial[0]), (300, 150));
        assert_eq!(initial[1], bytes);
        let mixed = svg.clone().graphics(Graphics::Mixed);
        assert_eq!(out.encode(mixed.clone())?, default);
        let format = mixed.raster_dpi(192.);
        let result = out.encode(format.clone())?;
        let payloads = pngs(&result);
        assert_eq!(dims(&payloads[0]), (192, 96));
        assert_eq!(payloads[1], bytes);
        let (_, _, pixels) = decode_raster_rgba8("png", &payloads[0])?;
        for (i, pixel) in pixels.chunks_exact(4).enumerate() {
            let v = if i % 2 == 0 { 0 } else { 255 };
            assert_eq!(pixel, [v, v, v, 255]);
        }
        assert_eq!(outside_png(&default), outside_png(&result));
        assert_eq!(outside_png(&default).contains("<text"), preserve);
        assert_eq!(result, out.encode(svg.clone().raster_dpi(192.))?);
        let mut writer = Vec::new();
        out.write_to(&mut writer, format.clone())?;
        assert_eq!(writer, result.as_ref());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("layer.svg");
        out.save_with(&path, format)?;
        assert_eq!(std::fs::read(path).unwrap(), writer);
        assert_eq!(out.encode(svg)?, default);
    }
    Ok(())
}

#[test]
fn nested_placements_sample_each_final_size_and_rotations_keep_local_axes() -> Result<()> {
    let out = strip()?;
    let base = Drawing::new().size(320, 160).render()?;
    let composed = base.compose([
        Placement::at(&out, (0., 0.))?.size(96., 48.),
        Placement::boxed(&out, Rect::new(110., 0., 144., 24.)?)?.fit(ObjectFit::Fill),
    ])?;
    let default = composed.encode(Format::svg())?;
    assert_eq!(
        pngs(&default).iter().map(|p| dims(p)).collect::<Vec<_>>(),
        [(300, 150), (450, 75)]
    );
    let format = Format::svg().raster_dpi(192.);
    let bytes = composed.encode(format.clone())?;
    let sizes = pngs(&bytes).iter().map(|p| dims(p)).collect::<Vec<_>>();
    assert_eq!(sizes, [(192, 96), (288, 48)]);
    let map = Affine2D::rotate_degrees(45.)?.then(Affine2D::translate(48., 10.)?)?;
    let rotated = Drawing::new()
        .size(180, 160)
        .add(field(Transform2D::figure_px().after(map))?)?
        .render()?;
    assert_eq!(dims(&pngs(&rotated.encode(format)?)[0]), (192, 96));
    Ok(())
}

#[test]
fn vector_only_rejects_before_writing_and_locates_the_painted_layer() -> Result<()> {
    let out = strip()?;
    let cover = Drawing::new().size(96, 48).render()?;
    let pages = crate::output::Pages::new(&[&cover, &out])?;
    let mut stream = b"prior".to_vec();
    let err = pages
        .write_to(&mut stream, Format::pdf().graphics(Graphics::VectorOnly))
        .unwrap_err()
        .to_string();
    for term in ["PDF", "page 2", "detector", "pixel field"] {
        assert!(err.contains(term), "{err}");
    }
    assert_eq!(stream, b"prior");
    let mixed = out.encode(Format::pdf().raster_dpi(192.))?;
    let text = String::from_utf8_lossy(&mixed);
    assert!(text.contains("/Width 192") && text.contains("/Height 96"));
    let strict = Format::svg().graphics(Graphics::VectorOnly);
    let mut bytes = b"header".to_vec();
    let error = out.write_to(&mut bytes, strict.clone()).unwrap_err();
    assert_eq!(
        error.diagnostic().unwrap().context().layer(),
        Some(crate::elements::LayerSlot::Added(0)),
        "{error}"
    );
    let error = error.to_string();
    for term in [
        "SVG",
        "vector_only",
        "page 1",
        "Added(0)",
        "detector",
        "pixel field",
    ] {
        assert!(error.contains(term), "{error} missing {term}");
    }
    assert_eq!(bytes, b"header");
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("page.svg");
    std::fs::write(&path, b"prior").unwrap();
    assert!(out.save_with(&path, strict.clone()).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"prior");
    let parent = Drawing::new()
        .size(200, 100)
        .render()?
        .compose([Placement::at(&out, (0., 0.))?])?;
    assert!(parent.encode(strict.clone()).is_err());
    parent.encode(strict.region(ExportRegion::rect(Rect::new(110., 0., 80., 80.)?)))?;
    Ok(())
}

#[test]
fn strict_distinguishes_vector_assets_unused_definitions_live_uses_and_tiles() -> Result<()> {
    let uri = encode_rgba8_png_data_uri(1, 1, &[1, 2, 3, 255])?;
    let png = ImageAsset::from_png_bytes(&read_data_uri(&uri)?.1)?;
    let strict = Format::svg().graphics(Graphics::VectorOnly);
    let base = Drawing::new().size(120, 96).render()?;
    let photo = base.compose([Placement::at(&png, (0., 0.))?])?;
    assert!(photo
        .encode(strict.clone())
        .unwrap_err()
        .to_string()
        .contains("image/png"));
    let tile = Paint::tile_image(png, (6., 8.))?;
    let painted = Drawing::new().size(120, 96).add(
        Element::path(Path2D::rect(10., 10., 30., 20.)?)
            .transform(Transform2D::figure_px())
            .fill_paint(tile),
    )?;
    let error = painted.encode(strict.clone()).unwrap_err();
    assert!(error.to_string().contains("pattern tile"));
    assert_eq!(
        error.diagnostic().unwrap().context().layer(),
        Some(crate::elements::LayerSlot::Added(0))
    );
    for live in [false, true] {
        let use_image = if live {
            r##"<use href="#photo"/>"##
        } else {
            ""
        };
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><defs><image id="photo" width="4" height="4" href="{uri}"/></defs><rect width="16" height="16"/>{use_image}</svg>"#
        );
        let asset = ImageAsset::from_svg_bytes(source.as_bytes())?;
        let figure = base.compose([Placement::at(&asset, (2., 2.))?])?;
        let pdf = figure.encode(Format::pdf().raster_dpi(192.))?;
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Width 40") && text.contains("/Height 40"));
        assert!(text.contains("/SMask"));
        let refusal = figure
            .encode(Format::pdf().graphics(Graphics::VectorOnly))
            .unwrap_err();
        assert!(refusal.to_string().contains("SVG asset"), "{refusal}");
        let result = figure.encode(strict.clone());
        if live {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("embedded image/png"));
        } else {
            assert_eq!(result?, figure.encode(Format::svg())?);
        }
    }
    Ok(())
}

#[test]
fn invalid_or_excessive_sampling_fails_only_the_request() -> Result<()> {
    use crate::errors::{BudgetResource, DiagnosticKind};
    use crate::Error;
    for dpi in [-1., 0., f64::NAN, f64::INFINITY] {
        assert!(Format::svg().raster_dpi(dpi).validate().is_err());
    }
    for format in [
        Format::png().graphics(Graphics::Mixed),
        Format::png().raster_dpi(96.),
        Format::svg()
            .graphics(Graphics::VectorOnly)
            .raster_dpi(192.),
        Format::svg().raster_dpi(96.).graphics(Graphics::VectorOnly),
    ] {
        assert!(format.validate().is_err());
    }
    let high = Format::svg().raster_dpi(40_000.);
    let out = strip()?;
    let mut writer = Vec::new();
    assert!(out.write_to(&mut writer, high.clone()).is_err());
    assert!(writer.is_empty());
    // The same frozen strip must survive rejected whole-page sampling requests.
    let spec = crate::output::PublicationSpec::custom(89.)?;
    for (width, expected) in [
        (32769, BudgetResource::RasterDimension),
        (15000, BudgetResource::Pixels),
    ] {
        assert!(matches!(
            out.publication_report(spec.raster_width_px(width)?),
            Err(Error::Render(d)) if matches!(d.kind(), DiagnosticKind::BudgetExceeded { resource, .. } if *resource == expected)
        ));
    }
    for dpi in [0.01, f64::MAX] {
        assert!(matches!(
            out.publication_report(spec.dpi(dpi)?),
            Err(Error::Render(_))
        ));
    }
    assert_eq!(
        out.publication_report(spec.raster_width_px(96)?)?
            .sample_height_px(),
        Some(48)
    );
    assert_eq!(dims(&pngs(&out.encode(Format::svg())?)[0]), (300, 150));
    let vector = Drawing::new()
        .size(120, 96)
        .add(Element::text("vector").at((40., 50.), Transform2D::figure_px())?)?
        .render()?;
    let default = vector.encode(Format::svg())?;
    assert_eq!(vector.encode(high)?, default);
    assert_eq!(
        vector.encode(Format::svg().graphics(Graphics::VectorOnly))?,
        default
    );
    Ok(())
}

#[test]
fn vector_only_skips_empty_and_clipped_images_and_reports_the_later_use() -> Result<()> {
    let px = Transform2D::figure_px();
    let mask = Path2D::rect(0., 0., 180., 100.)?
        .extend_path(&Path2D::rect(15., 15., 40., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(mask)?.transform(px.clone())?;
    let make = |alpha| -> Result<Element> {
        let data = PixelData::rgba8(1, 1, vec![10, 40, 90, alpha])?.extent(20., 45., 20., 45.)?;
        Ok(Element::image(data).transform(px.clone()))
    };
    let drawing = Drawing::new()
        .size(180, 100)
        .add(make(0)?)?
        .add(make(255)?.opacity(0.)?)?
        .add(make(255)?.clip(clip))?;
    let strict = Format::svg().graphics(Graphics::VectorOnly);
    drawing.encode(strict.clone())?;
    let error = drawing
        .add(make(255)?.name("active")?)?
        .encode(strict)
        .unwrap_err();
    assert_eq!(
        error.diagnostic().unwrap().context().layer(),
        Some(crate::elements::LayerSlot::Added(3)),
        "{error}"
    );
    assert!(error.to_string().contains("active"));
    Ok(())
}

#[test]
fn vector_only_checks_interpolated_values_even_when_the_preview_is_clear() -> Result<()> {
    let make = |alpha| -> Result<Output> {
        let scale = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0.3, 0.7)?))?
            .extremes(crate::scales::ColorExtremes::with(
                Some(Color::TRANSPARENT),
                Some(Color::TRANSPARENT),
                None,
            ))
            .alpha_range(Some((alpha, alpha)))?;
        let data = PixelData::scalar(2, 1, vec![Some(0.), Some(1.)])?
            .color_scale(scale)?
            .extent(0., 2., 0., 1.)?
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)?;
        Drawing::new()
            .size(96, 48)
            .add(
                Element::image(data)
                    .transform(Transform2D::figure_px())
                    .name("transition")?,
            )?
            .render()
    };
    let out = make(1.)?;
    let clear = make(0.)?;
    let painted = |format: Format| -> Result<bool> {
        let images = pngs(&out.encode(format)?);
        let (_, _, rgba) = decode_raster_rgba8("png", &images[0])?;
        Ok(rgba.chunks_exact(4).any(|p| p[3] != 0))
    };
    let page = out.publication_page()?;
    let (_, _, preview) = decode_raster_rgba8("png", page.images()[0].as_bytes())?;
    assert!(preview.chunks_exact(4).all(|pixel| pixel[3] == 0));
    assert!(painted(Format::svg())?);
    assert!(painted(Format::svg().raster_dpi(288.))?);
    let mut stream = b"prior".to_vec();
    for format in [Format::svg(), Format::pdf()] {
        let strict = format.graphics(Graphics::VectorOnly);
        clear.encode(strict.clone())?;
        out.encode(
            strict
                .clone()
                .region(ExportRegion::rect(Rect::new(10., 0., 40., 48.)?)),
        )?;
        let err = out.write_to(&mut stream, strict).unwrap_err().to_string();
        assert!(
            err.contains("transition") && err.contains("pixel field"),
            "{err}"
        );
        assert_eq!(stream, b"prior");
    }
    let pages = crate::output::Pages::new(&[&clear, &out])?;
    let err = pages
        .write_to(&mut stream, Format::pdf().graphics(Graphics::VectorOnly))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("page 2") && err.contains("transition"),
        "{err}"
    );
    assert_eq!(stream, b"prior");
    Ok(())
}

#[test]
fn pdf_document_properties_survive_recipe_encoding_and_reject_fractional_instants() -> Result<()> {
    use crate::{
        data::Timestamp,
        output::{DocumentMetadata, PdfOptions},
        recipe::codec::{Codec, Encode},
    };
    let time = Timestamp::from_unix(1_700_000_000, 0)?;
    let mut meta = DocumentMetadata {
        title: Some("月 • α".into()),
        keywords: vec!["a,b".into(), "c".into()],
        creation_time: Some(time),
        ..DocumentMetadata::default()
    };
    let format = Format::from(PdfOptions::default().metadata(meta.clone()));
    assert_eq!(Format::decode(&format.encode().into(), None)?, format);
    let out = Drawing::new().size(32, 32).render()?;
    let pdf = out.encode(format)?;
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/CreationDate (D:20231114221320Z)"));
    assert!(text.contains("月 • α"));
    meta.creation_time = Some(Timestamp::from_unix(1, 1)?);
    let mut stream = Vec::new();
    assert!(out
        .write_to(&mut stream, Format::pdf().metadata(meta))
        .is_err());
    assert!(stream.is_empty());
    Ok(())
}

#[test]
fn svg_anchors_wrap_named_paint_in_each_native_occurrence() -> Result<()> {
    let name = "a \"<& > 中文";
    let drawing = Drawing::new().size(128, 64).add(
        Element::text("label")
            .at((20., 30.), Transform2D::figure_px())?
            .name(name)?,
    )?;
    let child = drawing.render()?;
    let panels = crate::Canvas::grid(1, 2)?
        .panel(0, 0, drawing.clone())?
        .panel(0, 1, drawing)?
        .render()?;
    let out = Drawing::new().size(256, 64).render()?.compose([
        Placement::at(&child, (0., 0.))?,
        Placement::at(&child, (128., 0.))?,
    ])?;
    for out in [&panels, out.output()] {
        for preserve in [false, true] {
            let format = Format::svg().preserve_text(preserve);
            let default = out.encode(format.clone())?;
            assert!(!std::str::from_utf8(&default)
                .unwrap()
                .contains("data-lichtung-name"));
            let named = format.clone().emit_element_ids(true);
            let svg = out.encode(named.clone())?;
            assert_eq!(svg, out.encode(named)?);
            let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
            let groups = doc
                .descendants()
                .filter(|n| n.attribute("data-lichtung-name") == Some(name))
                .collect::<Vec<_>>();
            assert_eq!(groups.len(), 2);
            assert_ne!(groups[0].attribute("id"), groups[1].attribute("id"));
            for group in groups {
                assert!(group.has_tag_name("g"));
                assert!(group
                    .descendants()
                    .any(|node| node.has_tag_name(if preserve { "text" } else { "path" })));
            }
            assert_eq!(out.encode(format.emit_element_ids(false))?, default);
        }
    }
    Ok(())
}

#[test]
fn svgz_wraps_the_selected_svg_exactly_once() -> Result<()> {
    use crate::recipe::codec::{Codec, Encode};
    use std::io::Read;
    let out = Drawing::new()
        .size(128, 64)
        .add(field(Transform2D::figure_px())?.name("detector")?)?
        .add(Element::text("caption").at((30., 50.), Transform2D::figure_px())?)?
        .render()?;
    assert_eq!(Format::svgz().mime_type(), "image/svg+xml");
    assert_eq!(Format::svgz().content_encoding(), Some("gzip"));
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("plot.SVG.GZ");
    out.svgz(&path)?;
    assert_eq!(Format::from_path(&path)?, Format::svgz());
    assert_eq!(std::fs::read(&path)?, out.encode(Format::svgz())?.as_ref());
    out.svgz(directory.path().join("plot.svg"))?;
    assert!(directory.path().join("plot.svg.svgz").is_file());
    for (preserve, level) in [(true, 0), (false, 9)] {
        let policy = |f: Format| {
            f.preserve_text(preserve)
                .emit_element_ids(true)
                .graphics(Graphics::Mixed)
                .raster_dpi(192.)
        };
        let svg = out.encode(policy(Format::svg()))?;
        let format = policy(Format::svgz()).compression_level(level);
        assert_eq!(
            Format::decode(&toml_edit::Item::Value(format.encode()), None)?,
            format
        );
        let mut stream = Vec::new();
        out.write_to(&mut stream, format.clone())?;
        assert_eq!(stream, out.encode(format)?.as_ref());
        let mut gzip = flate2::bufread::GzDecoder::new(stream.as_slice());
        let header = gzip.header().unwrap();
        assert_eq!(header.mtime(), 0);
        assert!(header.filename().is_none());
        let mut bytes = Vec::new();
        gzip.read_to_end(&mut bytes)?;
        assert!(gzip.into_inner().is_empty());
        assert_eq!(bytes, svg.as_ref());
    }
    Ok(())
}

#[test]
fn rgba_is_headerless_straight_and_keeps_raw_suffix() -> Result<()> {
    use crate::output::{PixelOptions, PngSizing};
    let image=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="1" height="1" fill="red" fill-opacity="0.5"/><rect x="1" width="1" height="1" fill="lime"/><rect y="1" width="2" height="1" fill="blue"/></svg>"#)?;
    let scene = crate::composition::compose(&image, [])?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("pixels.RAW");
    assert_eq!(Format::from_path(&path)?, Format::rgba());
    let out = scene.save_with(&path, Format::rgba())?;
    let raw = std::fs::read(path)?;
    assert_eq!(
        raw,
        [255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255]
    );
    assert_eq!(raw, out.pixels()?.as_bytes());
    let sizing = PngSizing::Scale(2.);
    let region = ExportRegion::rect(Rect::new(0., 0., 2., 1.)?);
    let pixels = out.pixels_with_options(
        PixelOptions::default()
            .sizing(sizing)
            .region(region.clone()),
    )?;
    out.save_with(
        directory.path().join("rows.png"),
        Format::rgba().sizing(sizing).region(region),
    )?;
    assert_eq!(
        std::fs::read(directory.path().join("rows.png.rgba"))?,
        pixels.as_bytes()
    );
    let mut stream = Vec::new();
    for invalid in [
        Format::rgba().sizing(PngSizing::Dpi(96.)),
        Format::rgba().emit_element_ids(true),
        Format::svgz().compression_level(10),
        Format::svg().compression_level(6),
        Format::svgz().sizing(PngSizing::Source),
        Format::svgz()
            .graphics(Graphics::VectorOnly)
            .raster_dpi(96.),
    ] {
        assert!(out.write_to(&mut stream, invalid).is_err());
        assert!(stream.is_empty());
    }
    Ok(())
}

#[test]
fn semantic_publication_links_the_current_labels_to_real_content() -> Result<()> {
    use crate::{output::PdfText, Plot};
    let source = Plot::drawing()
        .size(280, 160)
        .title("Heading <α>")
        .alt_text("A & B");
    let out = source.render()?;
    for preserve in [false, true] {
        let bytes = out.encode(Format::svg().preserve_text(preserve))?;
        let svg = std::str::from_utf8(&bytes).unwrap();
        let tree = roxmltree::Document::parse(svg).unwrap();
        let root = tree.root_element();
        for (attr, tag, text) in [
            ("aria-labelledby", "title", "Heading <α>"),
            ("aria-describedby", "desc", "A & B"),
        ] {
            let id = root.attribute(attr).unwrap();
            let mut matches = tree
                .descendants()
                .filter(|node| node.attribute("id") == Some(id));
            let element = matches.next().unwrap();
            assert!(element.has_tag_name(tag));
            assert_eq!(element.text(), Some(text));
            assert!(matches.next().is_none());
        }
    }
    let plain = out.encode(Format::pdf())?;
    assert!(!String::from_utf8_lossy(&plain).contains("/StructTreeRoot"));
    for text in [PdfText::Outline, PdfText::Embedded] {
        let tagged = out.encode(Format::pdf().tagged(true).text(text))?;
        let file = String::from_utf8_lossy(&tagged);
        for entry in [
            "/StructTreeRoot",
            "/ParentTree",
            "/StructParents",
            "/H1",
            "/Figure",
            "/Alt",
            "/MCID",
            "BDC",
            "EMC",
        ] {
            assert!(file.contains(entry), "missing {entry}");
        }
    }
    assert!(out.encode(Format::svg().tagged(false)).is_err());
    Ok(())
}

#[test]
fn pict_field_fits_the_destination_grid_and_rejects_strict_output() -> Result<()> {
    let out = strip()?;
    let data = out.encode(Format::pict().raster_dpi(192.))?;
    let start = data
        .windows(6)
        .position(|w| w == [0, 154, 0, 0, 0, 255])
        .unwrap();
    assert_eq!(&data[start + 8..start + 16], &[0, 0, 0, 0, 0, 48, 0, 96]);
    assert_eq!(&data[start + 60..start + 68], &[0, 0, 0, 0, 0, 48, 0, 96]);
    // With 192 DPI the alternating detector samples average in pairs.
    // Changing the sampling phase must still affect the final grid.
    let other = out.encode(Format::pict().raster_dpi(144.))?;
    assert_ne!(&data[start + 70..], &other[start + 70..]);
    let error = out
        .encode(Format::pict().graphics(Graphics::VectorOnly))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("detector") && error.contains("pixel field"),
        "{error}"
    );
    Ok(())
}

#[test]
fn postscript_recipe_selects_the_same_device_and_validates_local_sampling() -> Result<()> {
    use crate::{
        output::{PrintOptions, PrintText},
        recipe::codec::{Codec, Encode},
    };
    let opts = PrintOptions::default()
        .graphics(Graphics::Mixed)
        .raster_dpi(192.)
        .text(PrintText::Embedded)
        .matte(OpaqueColor::rgb(12, 34, 56));
    for format in [opts.clone().ps(), opts.eps()] {
        assert_eq!(Format::decode(&format.encode().into(), None)?, format);
        let ext = format.suffix().to_ascii_uppercase();
        assert_eq!(
            Format::from_path(format!("plate{ext}"))?.suffix(),
            format.suffix()
        );
        assert_eq!(format.mime_type(), "application/postscript");
        let field = strip()?;
        let bytes = field.encode(format.clone())?;
        assert!(std::str::from_utf8(&bytes)
            .unwrap()
            .contains("/Width 192 /Height 96"));
        let mut stream = vec![];
        let error = field
            .write_to(
                &mut stream,
                Format::from_path(format!("plate{ext}"))?.graphics(Graphics::VectorOnly),
            )
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("detector") && error.contains("pixel field"),
            "{error}"
        );
        assert!(stream.is_empty());
    }
    Ok(())
}

#[test]
fn metafiles_sample_deferred_fields_at_the_requested_local_density() -> Result<()> {
    use emfsdk::{emf::EmfRecordData, wmf::WmfRecordData, Metafile};
    let out = strip()?;
    for format in [Format::emf(), Format::wmf()] {
        let err = out
            .encode(format.clone().graphics(Graphics::VectorOnly))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("detector") && err.contains("pixel field"),
            "{err}"
        );
        let data = out.encode(format.raster_dpi(192.))?;
        let mut sizes = vec![];
        match Metafile::from_bytes_strict(&data).unwrap() {
            Metafile::Emf(file) => {
                for r in file.records {
                    if let EmfRecordData::StretchDiBits(d) = r.parse_data().unwrap() {
                        sizes.push((d.source.width, d.source.height));
                    }
                }
            }
            Metafile::Wmf(file) => {
                for r in file.records {
                    if let WmfRecordData::StretchDib(d) = r.parse_data().unwrap() {
                        sizes.push((i32::from(d.src_width), i32::from(d.src_height)));
                    }
                }
            }
        }
        assert_eq!(sizes, [(192, 96)]);
    }
    Ok(())
}

#[test]
fn pictex_pages_recipe_uses_device_name_and_tex_inference() -> Result<()> {
    use crate::output::{PictexMode, PictexOptions};
    use crate::recipe::codec::{Codec, Encode};

    let item =
        toml_edit::Item::Value(r#"{mode="color_package", text="document"}"#.parse().unwrap());
    let inferred = Format::from_path("plates.TEX")?;
    let expected = Format::from(PictexOptions::default().mode(PictexMode::ColorPackage));
    assert_eq!(Format::decode_pages(&item, Some(inferred))?, expected);
    let explicit = toml_edit::Item::Value(expected.encode());
    assert_eq!(Format::decode_pages(&explicit, None)?, expected);
    assert_eq!(Format::decode(&explicit, None)?, expected);
    Ok(())
}

mod pgf;
