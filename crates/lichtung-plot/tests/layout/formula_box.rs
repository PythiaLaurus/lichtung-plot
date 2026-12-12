//! A graphic has a pen and actual support, but no synthetic text source.
#![expect(
    clippy::float_cmp,
    reason = "exact integral CSS pixels and frozen quantum positions"
)]
use lichtung_plot::{
    composition::ImageAsset,
    layout::Rect,
    output::Format,
    text::{TextBounds, TextFit, TextLayout, TextWrapping},
    FormulaBox, NumericValues, Plot, Result, Text, TextRun, TextRunStyle, TextSyntax, TextTarget,
};

const RED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><rect x="2" y="3" width="12" height="6" fill="red"/></svg>"#;

fn scatter() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
}

fn graphic(asset: ImageAsset) -> Result<TextRun> {
    Ok(TextRun::formula(FormulaBox::with_metrics(
        asset,
        31.,
        11.,
        4.,
        Rect::new(-5., -10., 20., 12.)?,
    )?))
}

#[test]
fn dimensions_and_edits_use_the_asset_not_the_empty_projection() -> Result<()> {
    let ratio = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 2"/>"#,
    )?;
    assert!(FormulaBox::from_asset(ratio.clone(), 2.).is_err());
    let blank = FormulaBox::from_asset_with_width(ratio.clone(), 7., 20.)?;
    assert_eq!(blank, FormulaBox::from_asset_with_height(ratio, 7., 10.)?);
    let empty = Text::runs(vec![TextRun::formula(blank)]).measure()?;
    assert_eq!(empty.lines()[0].advance(), 20.);
    assert_eq!(empty.first_baseline(), Some(7.));
    assert_eq!(empty.ink_bounds(), None);
    let asset = ImageAsset::from_svg_bytes(RED)?;
    assert!(FormulaBox::from_asset(asset.clone(), 13.).is_err());
    assert!(FormulaBox::from_asset(asset.clone(), f64::NAN).is_err());
    let run = graphic(asset)?.alt_text("red bar");
    assert!(run.get_source().is_none());
    assert_eq!(run.get_formula().unwrap().advance(), 31.);
    let original = Text::from_markup("a $x$", TextSyntax::Mathtext)?.alt_text("old");
    let edited = original.clone().replace_run([1], run.clone())?;
    assert_eq!(edited.as_str(), "a ");
    assert_eq!(edited.semantic_text()?, "a red bar");
    assert!(edited.get_markup_source().is_none() && edited.get_alt_text().is_none());
    assert!(original.get_markup_source().is_some());
    let wrapped =
        Text::runs(vec![TextRun::span(vec![run.clone()]).alt_text("inner")]).alt_text("outer");
    let styled = wrapped
        .clone()
        .replace_run([0, 0], run.style(TextRunStyle::default().offset(1., 2.)?))?;
    assert_eq!(styled.semantic_text()?, "outer");
    let other = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="4" cy="4" r="2"/></svg>"#,
    )?;
    let other = graphic(other)?.alt_text("red bar");
    assert_ne!(styled.parts()[0].children()[0].clone().clear_style(), other);
    let changed = styled.replace_run([0, 0], other)?;
    assert_ne!(wrapped, changed);
    assert!(changed.get_alt_text().is_none() && changed.parts()[0].get_alt_text().is_none());
    assert!(scatter()
        .title(changed)
        .get_recipe()
        .err()
        .unwrap()
        .to_string()
        .contains("FormulaBox"));
    Ok(())
}

#[test]
fn frozen_negative_bearing_and_tail_match_svg_and_png_after_file_removal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("bar.svg");
    std::fs::write(&file, RED)?;
    let run = graphic(ImageAsset::from_path(&file)?)?;
    let text = Text::runs(vec![run]);
    assert_eq!(text.as_str(), "");
    assert!(text.semantic_text().is_err());
    let local = text.measure()?;
    assert_eq!(local.first_baseline(), Some(11.));
    assert_eq!(local.height(), 15.);
    assert_eq!(local.width(), 12.);
    assert_eq!(local.lines()[0].advance(), 31.);
    assert_eq!(local.logical_bounds().left(), 3.);
    assert_eq!(local.ink_bounds(), Some(Rect::new(0., 4., 12., 6.)?));
    let out = scatter().title(text).render()?;
    std::fs::remove_file(file)?;
    let placed = out.text_metrics(TextTarget::title())?;
    let [(x, y), end] = placed.lines()[0].page_baseline().unwrap();
    assert_eq!(end, (x + 31., y));
    assert_eq!(
        placed.page_ink_bounds(),
        Some(Rect::new(x - 3., y - 7., 12., 6.)?)
    );
    assert_eq!(placed.visible_bounds(), placed.page_ink_bounds());
    for preserve in [true, false] {
        let bytes = out.encode(Format::svg().preserve_text(preserve))?;
        let svg = std::str::from_utf8(&bytes).unwrap();
        let doc = roxmltree::Document::parse(svg).unwrap();
        let image = doc.descendants().find(|n| n.has_tag_name("image")).unwrap();
        let coord = |key: &str| image.attribute(key).unwrap().parse::<f64>().unwrap();
        assert_eq!((coord("x"), coord("y")), (x - 5., y - 10.));
        assert!(image
            .attribute("href")
            .unwrap()
            .starts_with("data:image/svg+xml;"));
        assert!(image
            .ancestors()
            .any(|a| a.attribute("data-missing-semantics") == Some("true")));
        assert!(!svg.contains('\u{fffc}'));
    }
    let png = out.encode(Format::png())?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert!(pixels
        .chunks_exact(info.color_type.samples())
        .any(|p| p[..3] == [255, 0, 0]));
    assert_eq!(out.text_metrics(TextTarget::title())?, placed);
    Ok(())
}

#[test]
fn isolated_images_keep_fixed_geometry_offsets_and_line_breaks() -> Result<()> {
    let run = graphic(ImageAsset::from_svg_bytes(RED)?)?.alt_text("A");
    let shifted = run
        .clone()
        .style(TextRunStyle::default().font_size(48.)?.offset(2., 3.)?);
    let text = Text::runs(vec![shifted, run]);
    let layout = TextLayout::default()
        .bounds(TextBounds::new(Some(32.), None, None)?)
        .wrapping(TextWrapping::Legal);
    let local = text.clone().layout(layout).measure()?;
    assert_eq!(local.line_count(), 2);
    assert!(local.lines().iter().all(|line| line.advance() == 31.));
    assert_eq!(local.first_baseline(), Some(14.));
    let out = scatter().title(text).render()?;
    let m = out.text_metrics(TextTarget::title())?;
    let (x, y) = m.lines()[0].page_baseline().unwrap()[0];
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    let images: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("image"))
        .map(|n| {
            let coord = |key: &str| n.attribute(key).unwrap().parse::<f64>().unwrap();
            (coord("x"), coord("y"))
        })
        .collect();
    assert_eq!(images, [(x - 3., y - 13.), (x + 26., y - 10.)]);
    assert_eq!(svg.matches("aria-label=\"AA\"").count(), 1);
    let fixed = Text::runs(vec![graphic(ImageAsset::from_svg_bytes(RED)?)?]).layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(8.), None, None)?)
            .fit(TextFit::shrink_to(3.)?),
    );
    assert!(fixed.measure().is_err());
    Ok(())
}

#[test]
fn logical_order_survives_visual_reversal_and_mixed_prose() -> Result<()> {
    use lichtung_plot::text::TextDirection;
    let first = TextRun::formula(FormulaBox::from_asset(
        ImageAsset::from_svg_bytes(RED)?,
        9.,
    )?)
    .alt_text("one");
    let second = graphic(ImageAsset::from_svg_bytes(RED)?)?.alt_text("two");
    let text = Text::runs(vec![first.clone(), second])
        .layout(TextLayout::default().direction(TextDirection::RightToLeft));
    let caption = Text::runs(vec!["before".into(), first, "after".into()]);
    let out = scatter().title(text).caption(caption).render()?;
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let group = |alt: &str| {
        doc.descendants()
            .find(|n| n.attribute("aria-label") == Some(alt))
            .unwrap()
    };
    let xs: Vec<_> = group("onetwo")
        .descendants()
        .filter(|n| n.has_tag_name("image"))
        .map(|n| n.attribute("x").unwrap().parse::<f64>().unwrap())
        .collect();
    let (x, _) = out.text_metrics(TextTarget::title())?.lines()[0]
        .page_baseline()
        .unwrap()[0];
    assert_eq!(xs, [x + 31., x - 5.]);
    let nodes: Vec<_> = group("beforeoneafter")
        .descendants()
        .filter(|n| n.has_tag_name("image") || n.has_tag_name("text"))
        .map(|n| n.text())
        .collect();
    assert_eq!(nodes, [Some("before"), None, Some("after")]);
    out.encode(Format::png())?;
    Ok(())
}

#[test]
fn rotated_clip_and_pick_follow_the_same_frozen_image() -> Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{Element, ElementQuery},
        text::{TextAnchor, TextOverflow, TextRotation},
    };
    let text = Text::runs(vec![graphic(ImageAsset::from_svg_bytes(RED)?)?]).layout(
        TextLayout::default()
            .anchor(TextAnchor::top_left())
            .rotation(TextRotation::vertical_down())
            .bounds(TextBounds::new(Some(5.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let plot = Plot::drawing().size(320, 180).add(
        Element::text(text)
            .transform(Transform2D::figure_px())
            .offset(150., 90.)?,
    )?;
    let owner = plot.element_ref(ElementQuery::root())?;
    let frame = plot.render_for_picking()?;
    let metrics = frame.output().text_metrics(&owner)?;
    let full = metrics.page_ink_bounds().unwrap();
    let visible = metrics.visible_bounds().unwrap();
    assert!(
        (full.height() - 12.).abs() < 0.002 && (visible.height() - 5.).abs() < 0.002,
        "{metrics:?}"
    );
    let hits = |dy| frame.hit_test((visible.left() + 3., visible.top() + dy));
    assert!(!hits(2.)?.is_empty());
    assert!(hits(9.)?.is_empty());
    let piece = frame.output().drawn_element(&owner)?;
    let replay = Plot::drawing().size(320, 180).add(piece)?.render()?;
    assert!(replay
        .encode(Format::svg())?
        .windows(6)
        .any(|s| s == b"<image"));
    Ok(())
}

#[test]
fn foreign_glyph_failure_is_local_to_devices_that_need_outlines() -> Result<()> {
    let asset=ImageAsset::from_svg_bytes("<svg xmlns='http://www.w3.org/2000/svg' width='32' height='24'><text x='0' y='18' font-size='16'>\u{10fffd}</text></svg>".as_bytes())?;
    let text = Text::runs(vec![
        TextRun::formula(FormulaBox::from_asset(asset, 18.)?).alt_text("symbol")
    ]);
    let out = scatter().title(text).render()?;
    for format in [Format::svg(), Format::png()] {
        let error = out.encode(format).unwrap_err().to_string();
        assert!(error.contains("glyph"), "{error}");
    }
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("aria-label=\"symbol\""));
    Ok(())
}
