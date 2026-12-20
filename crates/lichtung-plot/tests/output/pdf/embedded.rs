//! Embedded text must draw the actual frozen glyphs and retain source clusters.
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    output::{Format, Graphics, Pages, PdfText, PublicationItem},
    style::BlendMode,
    text::{font_families, FontFamily, FontStack},
    Element, Output, Plot, Result, Theme,
};

fn embedded() -> Format {
    Format::pdf()
        .text(PdfText::Embedded)
        .graphics(Graphics::VectorOnly)
}

// The ligature and bidi cases need a known face with these substitutions.
fn has_dejavu() -> Result<bool> {
    Ok(font_families()?.iter().any(|name| name == "DejaVu Sans"))
}

fn label(text: &str, group: bool) -> Result<Output> {
    let theme = if has_dejavu()? {
        Theme::publication()
            .customize()
            .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
            .build()?
    } else {
        Theme::publication()
    };
    let px = Transform2D::figure_px().after(Affine2D::matrix(1., 0.125, -0.125, 1., 5., -12.)?);
    let mut element = Element::text(text).at((210., 60.), px)?;
    if group {
        element = Element::group([element]).composite(0.6, BlendMode::Normal)?;
    }
    Plot::drawing()
        .size(480, 128)
        .theme(theme)
        .add(element)?
        .render()
}

#[test]
fn real_text_reuses_a_subset_across_pages_and_isolated_groups() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let a = label("Temperature – α", false)?;
    let b = label("Mapping: fi fl αβγ — 0123", true)?;
    let pages = Pages::new(&[&a, &b, &a])?;
    let pdf = pages.encode(embedded())?;
    let body = String::from_utf8_lossy(&pdf);
    assert_eq!(body.matches("/FontFile2 ").count(), 1);
    assert_eq!(body.matches("/Subtype /Type0").count(), 1);
    assert_eq!(body.matches("/Font <<").count(), 3);
    assert!(body.contains("/CIDFontType2") && body.contains("/ToUnicode"));
    assert!(body.contains("/Identity-H") && body.contains("/CIDToGIDMap /Identity"));
    assert!(body.contains("BT\n") && body.contains(" Tj\n"));
    assert!(!body.contains("3 Tr") && !body.contains("/Image"));
    let file = a.publication_page()?.fonts()[0]
        .embedding_bytes()
        .unwrap()
        .len();
    assert!(pdf.len() < file);
    let mut writer = Vec::new();
    pages.write_to(&mut writer, embedded())?;
    assert_eq!(&*pdf, writer);
    let outline = a.encode(Format::pdf())?;
    assert_eq!(outline, a.encode(Format::pdf().text(PdfText::Outline))?);
    assert!(!String::from_utf8_lossy(&outline).contains("/FontFile"));
    Ok(())
}

#[test]
fn distinct_unicode_sequences_can_share_one_design_glyph() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let out = label("fi ﬁ fl é e\u{301} x\u{301} 😀", false)?;
    let page = out.publication_page()?;
    let count: usize = page
        .items()
        .map(|item| match item {
            PublicationItem::GlyphRun { glyphs, .. } => glyphs.len(),
            _ => 0,
        })
        .sum();
    let pdf = out.encode(embedded())?;
    let body = String::from_utf8_lossy(&pdf);
    assert_eq!(body.matches(" Tj\n").count(), count);
    assert_eq!(body.matches("/FontFile2 ").count(), 1);
    assert!(body.matches("/ToUnicode ").count() >= 2);
    let upper = body.to_ascii_uppercase();
    for mapping in [
        "00660069", "FB01", "0066006C", "00E9", "00650301", "D83DDE00",
    ] {
        assert!(upper.contains(&format!("> <{mapping}>")), "{mapping}");
    }
    assert!(body.contains("/ActualText"));
    Ok(())
}

#[test]
fn rtl_clusters_preserve_ligatures_marks_and_mixed_numeric_runs() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let plain = label("שלום", false)?;
    let pdf = plain.encode(embedded())?;
    let body = String::from_utf8_lossy(&pdf).to_ascii_uppercase();
    for value in ["05E9", "05DC", "05D5", "05DD"] {
        assert!(body.contains(&format!("> <{value}>")));
    }
    for text in [
        "سلام",
        "ABC שלום 123",
        "سَلَام",
        "V = −12.5 m/s² سلام +23 μm H₂O",
        "سلام −12.5 m/s² +23 μm",
    ] {
        let complex = label(text, true)?;
        let pages = Pages::new(&[&plain, &complex, &complex])?;
        let mut bytes = Vec::new();
        pages.write_to(&mut bytes, embedded())?;
        assert_eq!(pages.encode(embedded())?.as_ref(), bytes);
        let body = String::from_utf8_lossy(&bytes);
        let upper = body.to_ascii_uppercase();
        if text.contains("سلام") {
            assert!(upper.contains("> <06440627>"));
            assert!(!upper.contains("> <06270644>"));
        }
        if text == "سَلَام" {
            for cluster in ["0633064E", "0644064E0627"] {
                assert!(upper.contains(&format!("/ACTUALTEXT <FEFF{cluster}>")));
            }
        } else {
            for line in upper.lines().filter(|s| s.contains("/ACTUALTEXT ")) {
                assert!(
                    line.contains("(+23)") || line.contains("<FEFF221200310032002E0035>"),
                    "{line}"
                );
            }
        }
        assert!(!body.contains("3 Tr"));
        assert!(!body.contains("> <>"));
        complex.encode(Format::pdf())?;
    }
    Ok(())
}

#[test]
fn assembled_math_retains_each_visible_part_and_one_symbol_per_construction() -> Result<()> {
    if !font_families()?.iter().any(|name| name == "DejaVu Serif") {
        return Ok(());
    }
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Serif")?])?)?
        .build()?;
    let formula =
        lichtung_plot::Text::math(r"\left(\begin{matrix}1\\2\\3\\4\\5\\6\\7\\8\end{matrix}\right)");
    let out = Plot::drawing()
        .size(480, 320)
        .theme(theme)
        .add(Element::text(formula).at((240., 160.), Transform2D::figure_px())?)?
        .render()?;
    let mut parts = 0;
    let mut count = 0;
    for item in out.publication_page()?.items() {
        if let PublicationItem::GlyphRun {
            glyphs,
            construction_part,
            ..
        } = item
        {
            count += glyphs.len();
            if construction_part {
                parts += glyphs.len();
            }
        }
    }
    assert!(parts > 4);
    let tagged = out.encode(embedded().tagged(true))?;
    assert_eq!(
        String::from_utf8_lossy(&tagged)
            .matches("/ActualText ")
            .count(),
        2
    );
    let pdf = out.encode(embedded())?;
    let body = String::from_utf8_lossy(&pdf);
    assert_eq!(body.matches(" Tj\n").count(), count);
    assert_eq!(body.matches("/ActualText ").count(), 2);
    for scalar in ["0028", "0029"] {
        assert_eq!(body.matches(&format!("> <{scalar}>")).count(), 1);
    }
    Ok(())
}

#[test]
fn embedded_text_uses_each_frozen_glyph_matrix_without_a_second_outline_pass() -> Result<()> {
    let out = label("AV", false)?;
    let pdf = out.encode(embedded())?;
    let body = String::from_utf8_lossy(&pdf);
    let (_, stream) = body.split_once("stream\n").unwrap();
    let (stream, _) = stream.split_once("endstream").unwrap();
    let matrices: Vec<Vec<f64>> = stream
        .lines()
        .filter_map(|line| line.strip_suffix(" Tm"))
        .map(|line| {
            line.split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect()
        })
        .collect();
    let mut expected = Vec::new();
    for item in out.publication_page()?.items() {
        if let PublicationItem::GlyphRun {
            font,
            glyphs,
            font_size,
            ..
        } = item
        {
            let face = ttf_parser::Face::parse(font.embedding_bytes().unwrap(), font.face_index())
                .unwrap();
            for glyph in glyphs {
                let [a, b, c, d, tx, ty] = glyph.transform.coeffs();
                let em = f64::from(face.units_per_em()) / font_size;
                expected.push(vec![a * em, b * em, c * em, d * em, tx, ty]);
            }
        }
    }
    assert_eq!(expected.len(), 2);
    assert_eq!(matrices, expected);
    assert!(!stream.lines().any(|line| line.ends_with(" c")));
    Ok(())
}

fn rejected_second_page(first: &Output, second: &Output, cause: &str) -> Result<()> {
    let pages = Pages::new(&[first, second])?;
    let mut bytes = b"prefix".to_vec();
    let error = pages
        .write_to(&mut bytes, embedded())
        .unwrap_err()
        .to_string();
    for key in ["page 2", "text=embedded", "layer", "source bytes", cause] {
        assert!(error.contains(key), "{error}");
    }
    assert_eq!(bytes, b"prefix");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("book.pdf");
    std::fs::write(&path, b"original")?;
    assert!(pages.save_with(&path, embedded()).is_err());
    assert_eq!(std::fs::read(path)?, b"original");
    pages.encode(Format::pdf())?;
    Ok(())
}

#[test]
fn reordered_runs_cannot_cross_distinct_paints_during_embedding() -> Result<()> {
    use lichtung_plot::{text::TextRunStyle, Color, Text, TextRun};
    if !has_dejavu()? {
        return Ok(());
    }
    let text = Text::runs(vec![
        TextRun::from("ABC שלום "),
        TextRun::from("123").style(TextRunStyle::default().color(Color::rgb(255, 0, 0))),
    ]);
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    let out = Plot::drawing()
        .size(480, 128)
        .theme(theme)
        .add(Element::text(text).at((210., 60.), Transform2D::figure_px())?)?
        .render()?;
    rejected_second_page(&label("ok", false)?, &out, "paint scopes")
}

#[test]
fn rtl_label_keeps_the_sign_and_digits_in_one_selectable_value() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    let out = Plot::drawing()
        .size(480, 128)
        .theme(theme)
        .add(Element::text("سلام −12.5 kg").at((210., 60.), Transform2D::figure_px())?)?
        .render()?;
    for tagged in [false, true] {
        let pdf = out.encode(embedded().tagged(tagged))?;
        let body = String::from_utf8_lossy(&pdf);
        assert_eq!(body.matches("/ActualText ").count(), 1);
        assert!(!body.contains("/ReversedChars BMC"));
        assert!(body
            .to_ascii_uppercase()
            .contains("/ACTUALTEXT <FEFF221200310032002E0035>"));
        assert!(body.contains("] TJ\n"));
        assert!(!body.contains("3 Tr"));
    }
    Ok(())
}

#[test]
fn terminal_rtl_embedding_keeps_the_ltr_prefix_and_word_boundaries() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    for input in ["ABC שלום 123", "x سلام 123", "V = 123 سلام"] {
        let page = label(input, false)?;
        for tagged in [false, true] {
            let pdf = page.encode(embedded().tagged(tagged))?;
            let body = String::from_utf8_lossy(&pdf);
            assert_eq!(body.matches("/Subtype /Form").count(), 1, "{input}");
            assert_eq!(body.matches(" Do\n").count(), 1);
            assert_eq!(
                body.matches("/ReversedChars BMC").count(),
                usize::from(input.contains("שלום"))
            );
            if input.contains("שלום") {
                let (_, tail) = body.split_once("/ReversedChars BMC").unwrap();
                let (word, _) = tail.split_once("EMC").unwrap();
                assert_eq!(word.matches(" Tj\n").count(), 1);
                assert!(!word.contains(" TJ\n"));
            }
            assert!(!body.contains("/ActualText ") && !body.contains("3 Tr"));
            assert_eq!(body.matches("/FontFile2 ").count(), 1);
        }
    }
    for input in ["ضغط الصوت 20 µPa", "درجة الحرارة −12.5 °C"] {
        let pdf = label(input, false)?.encode(embedded())?;
        let body = String::from_utf8_lossy(&pdf);
        assert_eq!(body.matches("/ReversedChars BMC").count(), 2, "{input}");
        assert_eq!(
            body.matches("/ActualText ").count(),
            usize::from(input.contains('−'))
        );
    }
    Ok(())
}

#[test]
fn arabic_reference_levels_preserve_micro_sign_and_reference_digits() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    for reference in ["dB re 20 µPa", "dB re 1 µPa"] {
        for input in [
            format!("سلام {reference}"),
            format!("{reference} سلام"),
            format!("ضغط الصوت {reference}"),
            format!("ضغط الصوت −12.5 {reference}"),
        ] {
            let out = Plot::drawing()
                .size(640, 320)
                .theme(theme.clone())
                .add(Element::text(input.as_str()).at((320., 160.), Transform2D::figure_px())?)?
                .render()?;
            let bytes = out.encode(embedded())?;
            let body = String::from_utf8_lossy(&bytes).to_ascii_uppercase();
            for c in reference.chars() {
                assert!(body.contains(&format!("> <{:04X}>", u32::from(c))), "{c}");
            }
            assert!(!body.contains("> <03BC>") && !body.contains("3 TR"));
            assert!(!body.contains("/ACTUALTEXT "), "{input}");
            if input.starts_with('ض') {
                assert!(body.contains("] TJ") && body.contains("/REVERSEDCHARS BMC"));
            }
        }
    }
    Ok(())
}

#[test]
fn combining_clusters_retain_the_following_source_space_once() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let bytes = label("x\u{301} q\u{323}\u{301} fi", false)?.encode(embedded())?;
    let body = String::from_utf8_lossy(&bytes).to_ascii_uppercase();
    for value in ["007803010020", "0071032303010020"] {
        assert_eq!(
            body.matches(&format!("/ACTUALTEXT <FEFF{value}>")).count(),
            1
        );
    }
    assert!(body.contains("> <0020>"));
    Ok(())
}

#[test]
fn degree_signs_follow_the_frozen_bidi_layout_and_keep_logical_spelling() -> Result<()> {
    if !has_dejavu()? {
        return Ok(());
    }
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    for (text, physical) in [
        ("الزاوية −45°", "°45−"),
        ("الزاوية \u{2066}−45°\u{2069}", "−45°"),
        ("درجة الحرارة −12.5 °C", "C°12.5−"),
        ("درجة الحرارة \u{2066}−12.5 °C\u{2069}", "−12.5°C"),
    ] {
        let out = Plot::drawing()
            .size(640, 320)
            .theme(theme.clone())
            .add(Element::text(text).at((320., 160.), Transform2D::figure_px())?)?
            .render()?;
        let mut origins = Vec::new();
        for item in out.publication_page()?.items() {
            if let PublicationItem::GlyphRun {
                font,
                glyphs,
                source,
                ..
            } = item
            {
                let face =
                    ttf_parser::Face::parse(font.embedding_bytes().unwrap(), font.face_index())
                        .unwrap();
                for g in glyphs {
                    let c = source[g.cluster as usize..].chars().next().unwrap();
                    if physical.contains(c) {
                        assert_eq!(face.glyph_index(c), Some(ttf_parser::GlyphId(g.glyph_id)));
                        origins.push((g.position().0, c));
                    }
                }
            }
        }
        origins.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(origins.iter().map(|p| p.1).collect::<String>(), physical);
        let pdf = out.encode(embedded())?;
        let body = String::from_utf8_lossy(&pdf).to_ascii_uppercase();
        assert!(body.contains("> <00B0>"));
        if text.contains('\u{2066}') {
            assert!(body.contains("> <2066>") && body.contains("> <2069>"));
            assert!(!body.contains("/ACTUALTEXT "));
        } else {
            assert_eq!(body.matches("/ACTUALTEXT ").count(), 1);
            let value = if text.ends_with('°') {
                "22120034003500B0"
            } else {
                "221200310032002E0035"
            };
            assert!(body.contains(&format!("/ACTUALTEXT <FEFF{value}>")));
        }
    }
    Ok(())
}
