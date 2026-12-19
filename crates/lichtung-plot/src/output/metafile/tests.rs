//! Parse the delivered files, including all typed records and header metrics.
use crate::{
    composition::{read_data_uri, ImageAsset, Placement},
    coordinates::{DataClip, Transform2D},
    elements::Path2D,
    layout::Rect,
    output::{EmfOptions, ExportRegion, Format, Graphics, MetafileText, PngSizing, WmfOptions},
    recipe::codec::{Codec, Encode},
    render::pixel_field::encode_rgba8_png_data_uri,
    style::{FillRule, LineCap, LineJoin, LinePattern, OpaqueColor, Stroke},
    Color, Drawing, Element, Output, Result,
};
use emfsdk::{emf::EmfRecordData as Emr, wmf::WmfRecordData as Wmr, Metafile};

fn strict(bytes: &[u8]) -> Metafile {
    let mut file = Metafile::from_bytes_strict(bytes).unwrap();
    match &mut file {
        Metafile::Emf(emf) => {
            for record in &mut emf.records {
                *record = record.rebuild_typed().unwrap();
            }
        }
        Metafile::Wmf(wmf) => {
            for record in &mut wmf.records {
                *record = record.rebuild_typed().unwrap();
            }
        }
    }
    file.validate_strict().unwrap();
    assert_eq!(file.to_bytes().unwrap(), bytes);
    file
}

fn fill(path: Path2D, color: Color) -> Element {
    Element::path(path)
        .transform(Transform2D::figure_px())
        .fill_paint(color)
        .no_stroke()
}

fn sheet() -> Result<Output> {
    let line = Path2D::new().move_to(12., 24.)?.line_to(84., 24.)?;
    let curve = Path2D::new()
        .move_to(8., 80.)?
        .quad_to(45., 30., 88., 80.)?;
    let pen = Stroke::new(Color::rgb(255, 0, 0), 96. / 50.8)?;
    let ink = Stroke::new(Color::rgb(0, 0, 255), 2.)?
        .cap(LineCap::Square)
        .join(LineJoin::Bevel)
        .pattern(LinePattern::dashes([4., 2.], 0.)?);
    let px = Transform2D::figure_px();
    let ring = Path2D::rect(10., 100., 40., 40.)?
        .extend_path(&Path2D::rect(20., 110., 20., 20.)?)
        .fill_rule(FillRule::EvenOdd);
    Drawing::new()
        .size(96, 192)
        .add(Element::path(line).transform(px.clone()).stroke(pen))?
        .add(Element::path(curve).transform(px.clone()).stroke(ink))?
        .add(fill(ring, Color::rgb(0, 150, 0)))?
        .add(Element::text("O").at((60., 165.), px)?)?
        .render()
}

#[test]
fn classic_emf_frame_geometric_pens_curves_and_glyphs() -> Result<()> {
    let out = sheet()?;
    let data = out.encode(
        EmfOptions::default()
            .graphics(Graphics::VectorOnly)
            .text(MetafileText::Outline),
    )?;
    let Metafile::Emf(file) = strict(&data) else {
        panic!()
    };
    let records = file
        .records
        .iter()
        .map(|r| r.parse_data().unwrap())
        .collect::<Vec<_>>();
    let Emr::Header(h) = &records[0] else {
        panic!()
    };
    assert_eq!((h.frame.right, h.frame.bottom), (2540, 5080));
    assert_eq!(h.device.cx, 100 * h.millimeters.cx);
    assert_eq!(h.signature, 0x464d_4520);
    assert!(matches!(records.last(), Some(Emr::Eof(_))));
    assert!(records
        .iter()
        .any(|r| matches!(r,Emr::SetMapMode(m) if m.map_mode==1)));
    assert!(records.iter().any(|r|matches!(r,Emr::ExtCreatePen(p) if p.width==50 && p.color.red==255 && p.pen_style&0x0001_0000!=0)));
    assert!(records.iter().any(
        |r| matches!(r,Emr::ExtCreatePen(p) if p.pen_style==0x0001_1107 && p.style_entries.len()==2)
    ));
    assert!(records
        .iter()
        .any(|r| matches!(r,Emr::SetPolyFillMode(m) if m.polygon_fill_mode==1)));
    assert!(records
        .iter()
        .any(|r| matches!(r,Emr::PolyBezier(p) if p.points.len()==4 && p.points[3].x==2328)));
    assert!(records
        .iter()
        .any(|r| matches!(r,Emr::FillPath(p) if p.bounds.top>3800)));
    assert!(!records
        .iter()
        .any(|r| matches!(r, Emr::StretchDiBits(_) | Emr::ExtTextOutW(_))));
    Ok(())
}

#[test]
fn emf_miter_limits_are_integers_for_closed_and_open_strokes() -> Result<()> {
    let px = Transform2D::figure_px();
    let border = Element::rect(8., 8., 368., 272.)?
        .transform(px.clone())
        .no_fill()
        .stroke(Stroke::new(Color::rgb(20, 20, 20), 2.)?);
    let line = Path2D::from_points([(240., 210.), (300., 248.), (350., 200.)], false)?;
    let line = Element::path(line)
        .transform(px)
        .no_fill()
        .stroke(Stroke::new(Color::rgb(0, 114, 178), 3.)?.miter_limit(7.)?);
    let out = Drawing::new()
        .size(384, 288)
        .add(border)?
        .add(line)?
        .render()?;
    let Metafile::Emf(file) = strict(&out.encode(Format::emf().graphics(Graphics::VectorOnly))?)
    else {
        panic!()
    };
    let mut limit = None;
    let mut strokes = Vec::new();
    for record in file.records {
        match record.parse_data().unwrap() {
            Emr::SetMiterLimit(m) => limit = Some(m.miter_limit),
            Emr::StrokePath(_) => strokes.push(("path", limit)),
            Emr::Polyline(_) => strokes.push(("polyline", limit)),
            _ => {}
        }
    }
    assert_eq!(strokes, [("path", Some(4)), ("polyline", Some(7))]);
    Ok(())
}

#[test]
fn emf_outlines_fractional_and_extreme_miter_limits() -> Result<()> {
    for limit in [1.5, 10_000_000.] {
        let pen = Stroke::new(Color::rgb(20, 20, 20), 2.)?.miter_limit(limit)?;
        let out = Drawing::new()
            .size(64, 48)
            .add(
                Element::rect(8., 8., 48., 32.)?
                    .transform(Transform2D::figure_px())
                    .no_fill()
                    .stroke(pen),
            )?
            .render()?;
        let data = out.encode(
            Format::emf()
                .graphics(Graphics::VectorOnly)
                .transparent(true),
        )?;
        let Metafile::Emf(file) = strict(&data) else {
            panic!()
        };
        let records = file
            .records
            .iter()
            .map(|r| r.parse_data().unwrap())
            .collect::<Vec<_>>();
        assert!(!records.iter().any(|r| matches!(
            r,
            Emr::SetMiterLimit(_) | Emr::ExtCreatePen(_) | Emr::StretchDiBits(_)
        )));
        assert!(records.iter().any(|r| matches!(r, Emr::FillPath(_))));
    }
    Ok(())
}

#[test]
fn placeable_wmf_has_real_null_pen_and_compound_outlines() -> Result<()> {
    let out = sheet()?;
    let data = out.encode(WmfOptions::default().graphics(Graphics::VectorOnly))?;
    let Metafile::Wmf(file) = strict(&data) else {
        panic!()
    };
    let h = file.placeable_header.unwrap();
    assert_eq!(
        (h.key, h.inch, h.right, h.bottom),
        (0x9ac6_cdd7, 1440, 1440, 2880)
    );
    assert_eq!(
        data[..22]
            .chunks_exact(2)
            .fold(0_u16, |a, b| a ^ u16::from_le_bytes([b[0], b[1]])),
        0
    );
    assert_eq!(file.header.header_size_words, 9);
    let records = file
        .records
        .iter()
        .map(|r| r.parse_data().unwrap())
        .collect::<Vec<_>>();
    assert!(matches!(records.last(), Some(Wmr::Eof(_))));
    assert!(records
        .iter()
        .any(|r| matches!(r,Wmr::CreatePenIndirect(p) if p.pen.pen_style==5)));
    assert!(records.iter().any(|r|matches!(r,Wmr::Polygon(p) if p.points.iter().map(|p|p.y).min()==Some(346) && p.points.iter().map(|p|p.y).max()==Some(374))));
    assert!(records
        .iter()
        .any(|r| matches!(r,Wmr::PolyPolygon(p) if p.points_per_polygon.len()>2)));
    assert!(records
        .iter()
        .any(|r| matches!(r,Wmr::PolyPolygon(p) if p.points.iter().all(|p|p.y>2200))));
    assert!(!records
        .iter()
        .any(|r| matches!(r, Wmr::StretchDib(_) | Wmr::TextOut(_))));
    Ok(())
}

#[test]
fn wmf_wide_page_errors_preserve_destination_and_allow_retry() -> Result<()> {
    let wide = Drawing::new().size(4800, 96).render()?;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("plate.WMF");
    std::fs::write(&path, b"previous").unwrap();
    let err = wide
        .save_with(&path, Format::wmf())
        .unwrap_err()
        .to_string();
    assert!(err.contains("units_per_inch"), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), b"previous");
    let mut stream = vec![];
    assert!(wide.write_to(&mut stream, Format::wmf()).is_err());
    assert!(stream.is_empty());
    wide.save_with(&path, WmfOptions::default().units_per_inch(480))?;
    let Metafile::Wmf(file) = strict(&std::fs::read(&path).unwrap()) else {
        panic!()
    };
    let header = file.placeable_header.unwrap();
    assert_eq!((header.right, header.inch), (24000, 480));
    let Metafile::Emf(file) = strict(&wide.encode(Format::emf())?) else {
        panic!()
    };
    let Emr::Header(header) = file.records[0].parse_data().unwrap() else {
        panic!()
    };
    assert_eq!(header.frame.right, 127_000);
    Ok(())
}

#[test]
fn arbitrary_clip_retains_hole_in_both_vector_modes() -> Result<()> {
    let path = Path2D::rect(12., 12., 60., 60.)?
        .extend_path(&Path2D::rect(24., 24., 36., 36.)?)
        .fill_rule(FillRule::EvenOdd);
    let clip = DataClip::path(path)?.transform(Transform2D::figure_px())?;
    let out = Drawing::new()
        .size(96, 96)
        .add(fill(Path2D::rect(5., 5., 75., 75.)?, Color::rgb(10, 200, 20)).clip(clip))?
        .render()?;
    for format in [Format::emf(), Format::wmf()] {
        let bytes = out.encode(
            format
                .transparent(true)
                .graphics(Graphics::VectorOnly)
                .region(ExportRegion::rect(Rect::new(8., 8., 72., 72.)?)),
        )?;
        match strict(&bytes) {
            Metafile::Emf(file) => {
                let records = file
                    .records
                    .iter()
                    .map(|r| r.parse_data().unwrap())
                    .collect::<Vec<_>>();
                assert!(records
                    .iter()
                    .any(|r| matches!(r,Emr::SelectClipPath(m) if m.region_mode==1)));
                assert!(records
                    .iter()
                    .any(|r| matches!(r,Emr::IntersectClipRect(c) if c.rect.right==1905)));
            }
            Metafile::Wmf(file) => {
                let records = file
                    .records
                    .iter()
                    .map(|r| r.parse_data().unwrap())
                    .collect::<Vec<_>>();
                assert!(records
                    .iter()
                    .any(|r| matches!(r,Wmr::IntersectClipRect(c) if c.left==60 && c.right==960)));
                assert!(records
                    .iter()
                    .any(|r| matches!(r,Wmr::PolyPolygon(p) if p.points_per_polygon==[4,4])));
            }
        }
    }
    Ok(())
}

#[test]
fn mixed_sampling_composites_over_the_actual_mark_and_keeps_surrounding_vectors() -> Result<()> {
    let out = Drawing::new()
        .size(160, 96)
        .add(fill(
            Path2D::rect(4., 4., 136., 80.)?,
            Color::rgb(0, 0, 255),
        ))?
        .add(
            fill(
                Path2D::rect(8., 16., 96., 48.)?,
                Color::rgba(255, 0, 0, 0.5)?,
            )
            .name("overlay")?,
        )?
        .render()?;
    for format in [Format::emf(), Format::wmf()] {
        let mut stream = vec![];
        let err = out
            .write_to(&mut stream, format.clone().graphics(Graphics::VectorOnly))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("vector_only") && err.contains("paint item") && err.contains("layer"),
            "{err}"
        );
        assert!(stream.is_empty());
        out.write_to(
            &mut stream,
            format
                .clone()
                .raster_dpi(192.)
                .matte(OpaqueColor::rgb(0, 255, 0)),
        )?;
        let mut pictures = vec![];
        match strict(&stream) {
            Metafile::Emf(file) => {
                for rec in file.records {
                    if let Emr::StretchDiBits(dib) = rec.parse_data().unwrap() {
                        assert_eq!((dib.source.width, dib.source.height), (192, 96));
                        assert_eq!(dib.dest_size.cx, 2540);
                        pictures.push(dib.bitmap.bitmap_bits);
                    }
                }
            }
            Metafile::Wmf(file) => {
                for rec in file.records {
                    if let Wmr::StretchDib(dib) = rec.parse_data().unwrap() {
                        assert_eq!((dib.src_width, dib.src_height), (192, 96));
                        assert_eq!(dib.dest_width, 1440);
                        pictures.push(dib.dib[40..].to_vec());
                    }
                }
            }
        }
        assert_eq!(pictures.len(), 1);
        assert!(pictures[0]
            .chunks_exact(3)
            .all(|bgr| bgr[0].abs_diff(128) <= 1 && bgr[1] == 0 && bgr[2].abs_diff(128) <= 1));
    }
    Ok(())
}

#[test]
fn original_photo_is_local_and_strict_failure_precedes_writing() -> Result<()> {
    let uri = encode_rgba8_png_data_uri(2, 3, &[10, 20, 30, 255].repeat(6))?;
    let asset = ImageAsset::from_png_bytes(&read_data_uri(&uri)?.1)?;
    let out = Drawing::new()
        .size(96, 96)
        .render()?
        .compose([Placement::at(&asset, (24., 12.))?.size(20., 30.)])?;
    for format in [Format::emf(), Format::wmf()] {
        let strict_format = format.clone().graphics(Graphics::VectorOnly);
        let mut stream = vec![];
        assert!(out.write_to(&mut stream, strict_format.clone()).is_err());
        assert!(stream.is_empty());
        out.encode(strict_format.region(ExportRegion::rect(Rect::new(60., 60., 10., 10.)?)))?;
        let data = out.encode(format.raster_dpi(192.))?;
        match strict(&data){
            Metafile::Emf(file)=>assert!(file.records.iter().any(|r|matches!(r.parse_data().unwrap(),Emr::StretchDiBits(d) if d.source.width==2 && d.source.height==3 && d.dest.x==635))),
            Metafile::Wmf(file)=>assert!(file.records.iter().any(|r|matches!(r.parse_data().unwrap(),Wmr::StretchDib(d) if d.src_width==2 && d.src_height==3 && d.x_dest==360))),
        }
    }
    Ok(())
}

#[test]
fn metafile_recipe_admits_only_real_device_options() -> Result<()> {
    for format in [
        Format::from(EmfOptions::default().graphics(Graphics::VectorOnly)),
        Format::from(WmfOptions::default().units_per_inch(480).raster_dpi(120.)),
    ] {
        let mut item = toml_edit::Item::Value(format.encode());
        assert_eq!(Format::decode(&item, None)?, format);
        item.as_table_like_mut().unwrap().remove("device");
        let base = Format::from_path(format!("figure{}", format.suffix().to_uppercase()))?;
        assert_eq!(Format::decode(&item, Some(base))?, format);
    }
    for raw in [
        "device='emf'\ntext='embedded'",
        "device='wmf'\ntext='device'",
        "device='wmf'\nunits_per_inch=0",
        "device='wmf'\nunits_per_inch=65536",
        "device='emf'\nunits_per_inch=480",
        "device='wmf'\ngraphics='vector_only'\nraster_dpi=192",
    ] {
        let item = raw.parse::<toml_edit::DocumentMut>().unwrap();
        assert!(Format::decode(item.as_item(), None).is_err(), "{raw}");
    }
    assert!(Format::emf().sizing(PngSizing::Source).validate().is_err());
    Ok(())
}

#[test]
fn unknown_background_needs_a_matte_for_partial_alpha() -> Result<()> {
    let out = Drawing::new()
        .size(48, 24)
        .add(fill(
            Path2D::rect(6., 6., 24., 12.)?,
            Color::rgba(255, 0, 0, 0.5)?,
        ))?
        .render()?;
    for format in [Format::emf(), Format::wmf()] {
        let format = format.transparent(true);
        let mut bytes = vec![];
        let error = out
            .write_to(&mut bytes, format.clone())
            .unwrap_err()
            .to_string();
        assert!(error.contains("matte"), "{error}");
        assert!(bytes.is_empty());
        out.write_to(&mut bytes, format.matte(OpaqueColor::rgb(0, 0, 255)))?;
        strict(&bytes);
    }
    Ok(())
}

#[test]
fn dash_phase_is_baked_into_both_devices_without_a_cosmetic_pen() -> Result<()> {
    let stroke = Stroke::new(Color::rgb(255, 0, 0), 2.)?
        .cap(LineCap::Butt)
        .pattern(LinePattern::dashes([4., 2.], 2.)?);
    let line = Path2D::new().move_to(10., 12.)?.line_to(54., 12.)?;
    let out = Drawing::new()
        .size(64, 24)
        .add(
            Element::path(line)
                .transform(Transform2D::figure_px())
                .stroke(stroke),
        )?
        .render()?;
    for format in [Format::emf(), Format::wmf()] {
        let data = out.encode(format.graphics(Graphics::VectorOnly).transparent(true))?;
        match strict(&data) {
            Metafile::Emf(file) => {
                let records = file
                    .records
                    .iter()
                    .map(|r| r.parse_data().unwrap())
                    .collect::<Vec<_>>();
                assert!(!records.iter().any(|r| matches!(r, Emr::ExtCreatePen(_))));
                assert!(records
                    .iter()
                    .any(|r| matches!(r,Emr::LineTo(l) if l.point.x==318)));
            }
            Metafile::Wmf(file) => {
                let records = file
                    .records
                    .iter()
                    .map(|r| r.parse_data().unwrap())
                    .collect::<Vec<_>>();
                assert!(records.iter().any(
                    |r| matches!(r,Wmr::PolyPolygon(p) if p.points.iter().any(|point|point.x==180))
                ));
            }
        }
    }
    Ok(())
}
