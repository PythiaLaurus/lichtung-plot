use super::*;

#[test]
fn bookmarks_project_the_original_title_and_target_occurrences() -> Result<()> {
    use lichtung_plot::{
        text::{FontFamily, FontStack, TextLayout, TextVisibility},
        Text, TextRun, TextRunStyle, TextSyntax,
    };
    let a = Plot::drawing().size(96, 96).render()?;
    let b = Plot::drawing().size(192, 96);
    let title = Text::from_markup("结果：<b>甲🧪</b>", TextSyntax::Html)?;
    let style = TextRunStyle::default()
        .family(FontStack::new([FontFamily::named(
            "Missing bookmark font",
        )?])?)
        .font_size(1_000_000.)?;
    let formula = Text::runs(vec![TextRun::Math(r"\frac{a}{b}".into()).style(style)])
        .layout(TextLayout::default().visibility(TextVisibility::hidden()));
    let book = Pages::new(&[&a, &b, &a])?
        .bookmark(2, title.clone())?
        .bookmark(0, formula.clone())?
        .bookmark(2, Text::math(r"\frac{a}{b}").alt_text("a 除以 b"))?
        .bookmark(1, "Overview (A)")?;
    assert_eq!(book.bookmarks()[0].title(), &title);
    assert_eq!(book.bookmarks()[1].title(), &formula);
    assert_eq!(
        book.bookmarks()
            .iter()
            .map(|m| (m.page(), m.logical_title()))
            .collect::<Vec<_>>(),
        [
            (2, "结果：甲🧪"),
            (0, "(a)/(b)"),
            (2, "a 除以 b"),
            (1, "Overview (A)")
        ]
    );
    let bytes = book.encode(Format::pdf())?;
    let pdf = String::from_utf8_lossy(&bytes);
    assert!(pdf.contains("/Outlines"));
    // UTF-16BE including the surrogate pair for the final symbol.
    assert!(pdf.contains("/Title <FEFF7ED3679CFF1A7532D83EDDEA>"));
    let kids = pdf
        .split_once("/Kids [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    let pages: Vec<_> = kids.split_terminator(" 0 R").map(str::trim).collect();
    assert_eq!(pages.len(), 3);
    assert_ne!(pages[0], pages[2]);
    let targets: Vec<_> = pdf
        .split("/Dest [")
        .skip(1)
        .map(|s| s.split_once(" 0 R /Fit]").unwrap().0)
        .collect();
    assert_eq!(targets, [pages[2], pages[0], pages[2], pages[1]]);
    assert!(book.clone().bookmark(3, "bad").is_err());
    assert!(book
        .clone()
        .bookmark(0, Text::math(r"\frac{a}").alt_text("covered"))
        .is_err());
    assert_eq!(
        book.clear_bookmarks().encode(Format::pdf())?,
        Pages::new(&[&a, &b, &a])?.encode(Format::pdf())?
    );
    Ok(())
}

#[test]
fn bookmark_reports_uncovered_formula_path() -> Result<()> {
    use lichtung_plot::{composition::ImageAsset, FormulaBox, Text, TextRun};
    let asset = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><rect width="12" height="6" fill="red"/></svg>"#)?;
    let graphic = TextRun::formula(FormulaBox::from_asset(asset, 8.)?);
    let title = Text::runs(vec![
        graphic.clone().alt_text("first"),
        TextRun::span(vec![graphic]),
    ]);
    let a = Plot::drawing().size(0, 0);
    let book = Pages::new(&[&a])?;
    let Err(e) = book.clone().bookmark(0, title.clone()) else {
        panic!("uncovered formula")
    };
    assert!(e.to_string().contains("text run [1, 0]"), "{e}");
    let book = book.bookmark(0, title.alt_text("whole"))?;
    assert_eq!(book.bookmarks()[0].logical_title(), "whole");
    Ok(())
}
