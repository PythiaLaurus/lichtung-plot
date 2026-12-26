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
    FormulaBox, NumericValues, Plot, Result, Text, TextRun, TextRunStyle, TextTarget,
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
    let bytes = out.encode(Format::svg())?;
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
    let png = out.encode(Format::png())?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    // Check the interior and the transparent part of the original viewport.
    let red = |dx: f64, dy: f64| {
        let col = ((x + dx) * f64::from(info.width) / out.width()).floor();
        let row = ((y + dy) * f64::from(info.height) / out.height()).floor();
        let (_, scan) = (0..info.height)
            .zip(pixels.chunks_exact(info.line_size))
            .find(|(r, _)| f64::from(*r) == row)
            .unwrap();
        let (_, p) = (0..info.width)
            .zip(scan.chunks_exact(info.color_type.samples()))
            .find(|(c, _)| f64::from(*c) == col)
            .unwrap();
        p[..3] == [255, 0, 0]
    };
    assert!(red(3., -4.));
    assert!(!red(12., -4.));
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
    let local = text.layout(layout).measure()?;
    assert_eq!(local.line_count(), 2);
    assert!(local.lines().iter().all(|line| line.advance() == 31.));
    assert_eq!(local.first_baseline(), Some(14.));
    let fixed = Text::runs(vec![graphic(ImageAsset::from_svg_bytes(RED)?)?]).layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(8.), None, None)?)
            .fit(TextFit::shrink_to(3.)?),
    );
    let error = fixed.measure().unwrap_err();
    assert!(error.to_string().contains("layout fit"), "{error}");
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
    let child = plot.element_ref(
        ElementQuery::children(&owner).role(lichtung_plot::elements::ElementRole::Text),
    )?;
    assert!(hits(2.)?
        .iter()
        .filter_map(|h| h.element())
        .any(|e| e.reference() == Some(&child)));
    assert!(hits(9.)?.is_empty());
    Ok(())
}
