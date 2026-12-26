mod bookmarks;
mod embedded;
mod gradients;
mod patterns;

use lichtung_plot::{
    coordinates::Transform2D,
    elements::Path2D,
    layout::{Insets, Length, SizeUnit},
    output::{ExportRegion, Format, Pages},
    style::BlendMode,
    Color, Element, Plot, Result,
};

fn boxes(bytes: &[u8], key: &str) -> Vec<Vec<f64>> {
    String::from_utf8_lossy(bytes)
        .split(key)
        .skip(1)
        .map(|tail| {
            let (_, array) = tail.split_once('[').unwrap();
            array
                .split_once(']')
                .unwrap()
                .0
                .split_whitespace()
                .map(|s| s.parse().unwrap())
                .collect()
        })
        .collect()
}

#[test]
fn pdf_keeps_page_sizes_and_applies_group_opacity_once() -> Result<()> {
    let block = |x| -> Result<_> {
        Ok(Element::path(Path2D::rect(x, 10., 40., 30.)?)
            .transform(Transform2D::figure_px())
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke())
    };
    let group = Element::group([block(10.)?, block(35.)?]).composite(0.5, BlendMode::Normal)?;
    let a = Plot::drawing().size(96, 96).add(group)?.render()?;
    let b = Plot::drawing()
        .size_with_unit(210., 297., SizeUnit::Millimeter)?
        .add(block(20.)?)?;
    let pages = Pages::new(&[&a, &b, &a])?;
    let pdf = pages.encode(Format::pdf())?;
    assert!(pdf.starts_with(b"%PDF-"));
    let sizes = vec![
        vec![0., 0., 72., 72.],
        vec![0., 0., 75_600. / 127., 106_920. / 127.],
        vec![0., 0., 72., 72.],
    ];
    assert_eq!(boxes(&pdf, "/MediaBox"), sizes);
    assert_eq!(boxes(&pdf, "/CropBox"), sizes);
    let text = String::from_utf8_lossy(&pdf);
    assert!(
        text.contains("/Transparency")
            && text.contains("/Subtype /Form")
            && text.lines().any(|line| line.trim() == "/ca 0.5")
    );
    // Only the two occurrences of the grouped page use a graphics state.
    let ops: Vec<_> = text
        .split_whitespace()
        .filter(|word| matches!(*word, "gs" | "Do"))
        .collect();
    assert_eq!(ops, ["gs", "Do", "gs", "Do"]);
    assert!(!text.contains("/Image"));
    let mut bytes = Vec::new();
    pages.write_to(&mut bytes, Format::pdf())?;
    assert_eq!(&*pdf, bytes);
    let root = tempfile::tempdir()?;
    pages.pdf(root.path().join("book"))?;
    assert_eq!(std::fs::read(root.path().join("book.pdf"))?, bytes);
    let padded = ExportRegion::full().pad(Insets::all(Length::px(4.)?));
    let one = a.encode(Format::pdf().region(padded))?;
    assert_eq!(boxes(&one, "/MediaBox"), [vec![0., 0., 78., 78.]]);
    Ok(())
}

#[test]
fn rejected_pdf_request_leaves_stream_and_existing_file_intact() -> Result<()> {
    let source = Plot::drawing()
        .size(96, 96)
        .add(Element::path(Path2D::rect(2., 2., 6., 5.)?))?;
    let mut stream = b"before".to_vec();
    assert!(source
        .write_to(&mut stream, Format::pdf().preserve_text(true))
        .is_err());
    let bad = Format::pdf().region(ExportRegion::rect(lichtung_plot::layout::Rect::new(
        0., 0., 0.001, 10.,
    )?));
    assert!(source.write_to(&mut stream, bad.clone()).is_err());
    assert_eq!(&stream, b"before");
    let root = tempfile::tempdir()?;
    let target = root.path().join("old.pdf");
    std::fs::write(&target, b"before")?;
    assert!(source.save_with(&target, bad).is_err());
    assert_eq!(std::fs::read(&target)?, b"before");
    let out = source.pdf(&target)?;
    assert_eq!(std::fs::read(&target)?, &*out.encode(Format::pdf())?);
    Ok(())
}

#[test]
fn pdf_keeps_a_visible_group_when_placement_and_local_coordinates_cancel() -> Result<()> {
    use lichtung_plot::composition::{compose, ObjectFit, Placement};

    let paper = Plot::drawing().size(64, 64).render()?;
    let red = Element::path(Path2D::rect(32., 8., 28., 48.)?)
        .transform(Transform2D::figure_px())
        .fill_paint(Color::rgb(255, 0, 0))
        .no_stroke();
    let group = Element::group([red.clone(), red]).composite(0.5, BlendMode::Normal)?;
    let art = Plot::drawing().size(64, 64).add(group)?.render()?;
    let scale = 2_f64.powi(24);
    let inset = compose(
        &paper,
        [Placement::boxed(&art, (9. - 32. * scale, 4., 64. * scale, 48.))?.fit(ObjectFit::Fill)],
    )?;
    let page = compose(
        &paper,
        [Placement::boxed(inset.output(), (3., 6., 96., 48.))?.fit(ObjectFit::Fill)],
    )?;
    let frame = ExportRegion::rect(lichtung_plot::layout::Rect::new(-11., -7., 64., 45.)?);
    let data = page.encode(Format::pdf().region(frame))?;
    // The visible edge is 3+1.5*9 in page CSS space. In the unshifted
    // local space both Form edges round to 32 in binary32 readers.
    assert_eq!(boxes(&data, "/BBox"), [vec![0., 0., 53., 38.]]);
    let ops = String::from_utf8_lossy(&data);
    assert!(ops.contains("16.5 13.5 m"));
    // A very distant opposite edge also moves the first pixel in PDFium.
    assert!(!ops.contains("704643088.5"));
    Ok(())
}
