use kurbo::{Point, Shape as _};
use lichtung_plot::composition::ImageAsset;
use lichtung_plot::coordinates::{DataClip, Transform2D};
use lichtung_plot::elements::{Path2D, PathCommand};
use lichtung_plot::layout::{Anchor, Rect};
use lichtung_plot::style::FillRule;
use lichtung_plot::text::{
    OutlineSpace, PathAlign, PathStation, TextAlignment, TextAnchor, TextLayout, TextOffset,
    TextOffsetFrame, TextRotation,
};
use lichtung_plot::{
    Color, Element, FormulaBox, Plot, Result, Text, TextRun, TextRunStyle, TextTarget, Theme,
};

const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xe0, 0x12, 0x91, 0xfb,
    0x0f, 0x00, 0x01, 0xa4, 0x01, 0x3c, 0x93, 0x8b, 0x0e, 0xb7, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn assert_same_bounds(lhs: &Path2D, rhs: &Path2D) {
    let (a, b) = (lhs.bounds().unwrap(), rhs.bounds().unwrap());
    let deltas = [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3];
    assert!(
        deltas.iter().all(|e| e.abs() < 1e-9),
        "{a:?} vs {b:?} ({deltas:?})"
    );
}

#[test]
fn shallow_curve_single_cluster_keeps_exact_frozen_start_frame() -> Result<()> {
    let label = Text::runs(vec![
        TextRun::from("H").style(TextRunStyle::default().font_size(32.)?)
    ]);
    let len = label.measure()?.lines()[0].advance();
    let sag = 8e-7;
    let road = Path2D::new().move_to(40., 70. + sag)?.quad_to(
        40. + len / 2.,
        70. - sag,
        40. + len,
        70. + sag,
    )?;
    let plot = Plot::drawing().size(180, 148).add_named(
        Element::pathtext(road, label).transform(Transform2D::figure_px()),
        "shallow",
    )?;
    let out = plot.render()?;
    let id = plot.element_ref("shallow")?;
    let (x0, y0) = out.text_metrics(&id)?.path().unwrap().page_samples()[0];
    let slope = -4. * sag / len;
    let (cos, sin) = (1. / slope.hypot(1.), slope / slope.hypot(1.));
    let back = out
        .text_outline_with(&id, OutlineSpace::Local)?
        .map_affine(|(x, y)| (x0 + cos * x - sin * y, y0 + sin * x + cos * y));
    assert_same_bounds(&out.text_outline(&id)?, &back);
    Ok(())
}

#[test]
fn near_corner_and_leading_empty_line_use_exact_frozen_edge() -> Result<()> {
    let tf = Transform2D::figure_px();
    let delta = 2_f64.powi(-44);
    let corner_cases = [
        ("before", 20. - delta, 1., 0.),
        ("corner", 20., 0., 1.),
        ("after", 20. + delta, 0., 1.),
    ];
    for closed in [false, true] {
        let road = Path2D::from_points([(40., 50.), (60., 50.), (60., 150.), (40., 150.)], closed)?;
        let mut plot = Plot::drawing().size(194, 186);
        for (name, station, _, _) in corner_cases {
            plot = plot.add_named(
                Element::pathtext(road.clone(), "H")
                    .at(PathStation::Px(station))?
                    .transform(tf.clone()),
                name,
            )?;
        }
        let out = plot.render()?;
        let mut expected_page = None;
        for (name, _, cos, sin) in corner_cases {
            let id = plot.element_ref(name)?;
            let (ox, oy) = out.text_metrics(&id)?.path().unwrap().page_samples()[0];
            let page = out.text_outline(&id)?;
            if let Some(first) = &expected_page {
                assert_eq!(first, &page);
            }
            let back = out
                .text_outline_with(&id, OutlineSpace::Local)?
                .map_affine(|(x, y)| (ox + x * cos - y * sin, oy + x * sin + y * cos));
            assert_same_bounds(&page, &back);
            expected_page = Some(page);
        }
    }

    let parts = Path2D::new()
        .move_to(160., 40.)?
        .line_to(80., 100.)?
        .move_to(40., 115.)?
        .quad_to(90., 75., 140., 115.)?;
    let label = Text::runs(vec![
        TextRun::from("\nH").style(TextRunStyle::default().font_size(24.)?)
    ]);
    let lead_plot = Plot::drawing().size(240, 180).add_named(
        Element::pathtext(parts, label)
            .line_parts([0, 1])?
            .align(PathAlign::Center)
            .upright(true)
            .transform(tf),
        "lead",
    )?;
    let lead_out = lead_plot.render()?;
    let lead_id = lead_plot.element_ref("lead")?;
    let blank = lead_out.text_metrics(&lead_id)?.lines()[0]
        .path()
        .unwrap()
        .clone();
    assert!(blank.units().is_empty() && blank.is_flipped());
    let (ox, oy) = blank.page_samples()[0];
    let lead_back = lead_out
        .text_outline_with(&lead_id, OutlineSpace::Local)?
        .map_affine(|(x, y)| (ox + 0.8 * x + 0.6 * y, oy - 0.6 * x + 0.8 * y));
    assert_same_bounds(&lead_out.text_outline(&lead_id)?, &lead_back);
    Ok(())
}

#[test]
fn transparent_overlap_and_curved_clip_produce_reusable_seamfree_outline() -> Result<()> {
    let tf = Transform2D::figure_px();
    let styled = |c| -> Result<Text> {
        Ok(Text::runs(vec![TextRun::from("O").style(
            TextRunStyle::default()
                .font_size(40.)?
                .strikethrough(true)
                .color(c),
        )]))
    };
    let mask = Path2D::new()
        .fill_rule(FillRule::EvenOdd)
        .move_to(50., 55.)?
        .quad_to(110., 85., 170., 55.)?
        .line_to(170., 145.)?
        .line_to(50., 145.)?
        .close();
    let clip = DataClip::path(mask)?.transform(tf.clone())?;
    let opaque = Element::text(styled(Color::rgb(20, 20, 20))?)
        .at((110., 100.), tf.clone())?
        .anchor(Anchor::Center)
        .clip(clip.clone());
    let ghost_el = Element::text(styled(Color::rgba(0, 0, 0, 0.0)?)?)
        .at((110., 100.), tf.clone())?
        .anchor(Anchor::Center)
        .clip(clip);
    let plot = Plot::drawing()
        .size(220, 180)
        .add_named(opaque, "opaque")?
        .add_named(Element::group([ghost_el]).opacity(0.)?, "ghost")?;
    let ghost = plot.element_ref("ghost")?;
    let out = plot.render()?;

    let outline = out.text_outline(&plot.element_ref("opaque")?)?;
    assert_eq!(outline.get_fill_rule(), FillRule::NonZero);
    assert!(outline
        .commands()
        .iter()
        .any(|c| matches!(c, PathCommand::QuadTo(..) | PathCommand::CubicTo(..))));
    assert!(out.text_metrics(&ghost)?.visible_bounds().is_none());
    assert_eq!(out.text_outline(&ghost)?, outline);

    let (bez, b) = (outline.to_kurbo(), outline.bounds().unwrap());
    let (cy, mut solid) = (0.5 * (b.1 + b.3), false);
    for i in 0..40 {
        let sx = b.0 + (b.2 - b.0) * (f64::from(i) + 0.5) / 40.0;
        let w = bez.winding(Point::new(sx, cy));
        assert!(w == 0 || w == 1, "overlap winding {w} at ({sx}, {cy})");
        solid |= w == 1;
    }
    assert!(solid);
    assert_eq!(
        bez.winding(Point::new(0.5 * (b.0 + b.2), b.1 + 0.25 * (b.3 - b.1))),
        0
    );

    Plot::drawing()
        .size(220, 180)
        .add(
            Element::path(Path2D::rect(0., 0., 220., 180.)?)
                .transform(tf.clone())
                .clip(DataClip::path(outline)?.transform(tf)?),
        )?
        .render()?;
    Ok(())
}

#[test]
fn mixed_formula_reports_the_bitmap_and_keeps_the_vector_target_reusable() -> Result<()> {
    let tf = Transform2D::figure_px();
    let vector = ImageAsset::from_svg_bytes(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12" viewBox="-2 1 20 12">
        <defs><path id="ring" fill-rule="evenodd" d="M0 0H20V12H0Z M5 3H15V9H5Z"/>
        <clipPath id="window"><rect x="2" width="16" height="12"/></clipPath></defs>
        <g transform="translate(-2 1)" clip-path="url(#window)">
          <use href="#ring"/><path d="M10 0V12" stroke="transparent" stroke-width="2"/>
        </g></svg>"##,
    )?;
    let symbol = TextRun::formula(FormulaBox::with_metrics(
        vector,
        60.,
        40.,
        8.,
        Rect::new(0., -40., 60., 48.)?,
    )?)
    .alt_text("symbol");
    let raster = ImageAsset::from_png_bytes(PNG_1X1)?;
    let formula = FormulaBox::with_metrics(raster, 16., 10., 2., Rect::new(0., -10., 16., 12.)?)?;
    let runs = Text::runs(vec![
        TextRun::from("x = "),
        symbol.clone(),
        TextRun::formula(formula).alt_text("bitmap"),
    ]);
    let bent = |guide| {
        Element::pathtext(guide, runs.clone())
            .transform(tf.clone())
            .bend(true)
    };
    let straight = Path2D::from_points([(20., 90.), (220., 90.)], false)?;
    Plot::drawing()
        .size(240, 160)
        .add(bent(straight))?
        .render()?
        .encode(lichtung_plot::output::Format::png())?;
    let failure = Plot::drawing()
        .size(240, 160)
        .add(bent(Path2D::circle(120., 80., 60.)?))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(failure.contains("bend(false)"), "{failure}");
    let plot = Plot::drawing()
        .size(240, 160)
        .title(Text::runs(vec![symbol]))
        .add_named(Element::text(runs).at((20., 90.), tf)?, "formula")?;
    let out = plot.render()?;
    let msg = out
        .text_outline(&plot.element_ref("formula")?)
        .unwrap_err()
        .to_string();
    assert!(
        [
            "FormulaBox",
            "raster PNG",
            "fragment 3",
            "bytes 7..10",
            "bitmap"
        ]
        .iter()
        .all(|s| msg.contains(s) && failure.contains(s)),
        "unexpected diagnostic: {msg} / {failure}"
    );
    let path = out
        .text_outline_with(TextTarget::title(), OutlineSpace::Local)?
        .to_kurbo();
    // Clipped edge, ring, hole, transparent stroke and stroke/ring overlap.
    for (x, y, expected) in [
        (3., -16., 0),
        (9., -16., 1),
        (21., -16., 0),
        (30., -16., 1),
        (30., -36., 1),
    ] {
        assert_eq!(path.winding(Point::new(x, y)), expected, "at {x}, {y}");
    }
    Ok(())
}

#[test]
fn standalone_outline_uses_the_first_pen_even_when_the_first_line_is_empty() -> Result<()> {
    let layout = TextLayout::default()
        .alignment(TextAlignment::Center)
        .rotation(TextRotation::degrees(35.)?)
        .anchor(TextAnchor::bottom_right())
        .offset(TextOffset::new(40., -20., TextOffsetFrame::Screen)?);
    let shifted = TextRunStyle::default()
        .offset(-8., 0.)?
        .color(Color::rgba(0, 0, 0, 0.)?);
    let label = Text::runs(vec![
        TextRun::from("\n"),
        TextRun::from("H").style(shifted),
        TextRun::Math(r"\frac{a}{b}".into()),
    ])
    .layout(layout);

    let standalone = label.outline()?;
    let theme = Theme::publication();
    let body = theme.typography().get_composition().get_body();
    let plot = Plot::drawing().size(360, 260).add_named(
        Element::text(label.style(body.clone())).at((180., 130.), Transform2D::figure_px())?,
        "placed",
    )?;
    let placed = plot
        .render()?
        .text_outline_with(&plot.element_ref("placed")?, OutlineSpace::Local)?;
    assert!(!standalone.is_empty());
    assert_eq!(standalone, placed);
    Ok(())
}
