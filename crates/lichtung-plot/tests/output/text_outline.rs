use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use kurbo::{Affine, BezPath, Point, Shape, Vec2};
use lichtung_plot::composition::{ComposeOptions, ImageAsset, Placement};
use lichtung_plot::coordinates::{DataClip, Transform2D};
use lichtung_plot::elements::{AngleUnit, ArcEnd, ElementQuery, ElementRole, Path2D, PathCommand};
use lichtung_plot::errors::OperationPhase;
use lichtung_plot::layout::{Anchor, PanelPath, Rect};
use lichtung_plot::operation::{CancelToken, OperationOptions};
use lichtung_plot::output::Format;
use lichtung_plot::style::{FillRule, Paint};
use lichtung_plot::text::{
    OutlineSpace, PathAlign, PathStation, TextBounds, TextElision, TextEllipsis, TextFailure,
    TextLayout, TextOverflow, TextRotation, TextVisibility,
};
use lichtung_plot::{
    Canvas, Color, Element, Error, FormulaBox, Plot, Result, Text, TextRun, TextRunStyle,
    TextTarget,
};

fn has_curve(path: &Path2D) -> bool {
    path.commands()
        .iter()
        .any(|c| matches!(c, PathCommand::QuadTo(..) | PathCommand::CubicTo(..)))
}

fn winding(path: &Path2D, x: f64, y: f64) -> i32 {
    path.to_kurbo().winding(Point::new(x, y))
}

fn transform_bez(path: &Path2D, affine: Affine) -> BezPath {
    affine * path.to_kurbo()
}

fn rect_close(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), tol: f64) {
    assert!(
        (a.0 - b.0).abs() <= tol
            && (a.1 - b.1).abs() <= tol
            && (a.2 - b.2).abs() <= tol
            && (a.3 - b.3).abs() <= tol,
        "bounds mismatch: {a:?} vs {b:?} (tol={tol})"
    );
}

fn assert_local_matches_frame(page: &Path2D, local: &Path2D, origin: Point, dir: Vec2, tol: f64) {
    let page_to_local = Affine::new([dir.x, -dir.y, dir.y, dir.x, 0., 0.])
        * Affine::translate((-origin.x, -origin.y));
    let expected = transform_bez(page, page_to_local).bounding_box();
    rect_close(
        local.bounds().unwrap(),
        (expected.x0, expected.y0, expected.x1, expected.y1),
        tol,
    );
}

fn solid_png_asset(color: Color) -> Result<ImageAsset> {
    let tf = Transform2D::figure_px();
    let plot = Plot::drawing().size(64, 64).add(
        Element::path(Path2D::rect(0., 0., 64., 64.)?)
            .transform(tf)
            .fill(Paint::from(color)),
    )?;
    let pixels = plot.render()?.pixels()?;
    ImageAsset::from_pixels(&pixels)
}

#[test]
fn page_and_local_frames_cover_rotation_composition_and_panel_disambiguation() -> Result<()> {
    let tf = Transform2D::figure_px();
    let label = Text::runs(vec![
        TextRun::from("O").style(TextRunStyle::default().font_size(36.)?),
        TextRun::Math(r"\frac{a}{b}".into()).style(TextRunStyle::default().font_size(28.)?),
    ])
    .layout(TextLayout::default().rotation(TextRotation::degrees(35.)?));

    let plot = Plot::drawing().size(300, 220).add_named(
        Element::text(label)
            .at((120., 120.), tf.clone())?
            .anchor(Anchor::Center),
        "rot",
    )?;
    let out = plot.render()?;
    let id = plot.element_ref("rot")?;

    let metrics = out.text_metrics(&id)?;
    let [b0, b1] = metrics.lines()[0].page_baseline().unwrap();
    let dir = Vec2::new(b1.0 - b0.0, b1.1 - b0.1).normalize();
    let page = out.text_outline(&id)?;
    let local = out.text_outline_with(&id, OutlineSpace::Local)?;

    assert_eq!(page.get_fill_rule(), FillRule::NonZero);
    assert_eq!(local.get_fill_rule(), FillRule::NonZero);
    assert!(has_curve(&page) && has_curve(&local));

    let vis = metrics.visible_bounds().unwrap();
    let page_box = page.bounds().unwrap();
    assert!(
        page_box.0 >= vis.left() - 1e-3
            && page_box.1 >= vis.top() - 1e-3
            && page_box.2 <= vis.left() + vis.width() + 1e-3
            && page_box.3 <= vis.top() + vis.height() + 1e-3,
        "outline bounds {page_box:?} escaped visible_bounds {vis:?}"
    );
    let ink = metrics.ink_bounds().unwrap();
    let base_y = metrics.lines()[0].baseline();
    let base_x = metrics.lines()[0].logical_bounds().left();
    rect_close(
        local.bounds().unwrap(),
        (
            ink.left() - base_x,
            ink.top() - base_y,
            ink.left() + ink.width() - base_x,
            ink.top() + ink.height() - base_y,
        ),
        0.05,
    );
    assert_local_matches_frame(&page, &local, Point::from(b0), dir, 1e-4);
    assert!((page.filled_area() - local.filled_area()).abs() <= 1e-4);

    // Reusing extracted Path2D as a geometric clip and filled path works directly.
    let reused = Plot::drawing()
        .size(300, 220)
        .add(
            Element::path(Path2D::rect(0., 0., 300., 220.)?)
                .transform(tf.clone())
                .clip(DataClip::path(page.clone())?.transform(tf.clone())?),
        )?
        .add(Element::path(local.clone()).transform(tf))?
        .render()?;
    assert!(!reused.encode(Format::svg())?.is_empty());

    // DF11 composition shifts Page once and leaves Local invariant.
    let badge = solid_png_asset(Color::rgb(40, 80, 120))?;
    let expanded = out.compose_with_options(
        [Placement::at(&badge, (-24., -14.))?.size(10., 10.)],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    assert_eq!(expanded.base_origin_in_output(), (24., 14.));
    let comp_page = expanded.output().text_outline(&id)?;
    let comp_local = expanded
        .output()
        .text_outline_with(&id, OutlineSpace::Local)?;
    rect_close(
        comp_page.bounds().unwrap(),
        (
            page_box.0 + 24.,
            page_box.1 + 14.,
            page_box.2 + 24.,
            page_box.3 + 14.,
        ),
        1e-4,
    );
    assert_eq!(comp_local, local);

    check_panel_disambiguation()
}

fn check_panel_disambiguation() -> Result<()> {
    let left = Plot::drawing().size(160, 120).title("Left O");
    let right = Plot::drawing().size(160, 120).title("Right H");
    let canvas = Canvas::grid(1, 2)?
        .size(360, 140)
        .title("Root Title")
        .panel(0, 0, left)?
        .panel(0, 1, right)?
        .render()?;
    let root_outline = canvas.text_outline(TextTarget::title())?;
    let panel_left = PanelPath::root().panel(0, 0);
    let panel_right = PanelPath::root().panel(0, 1);
    let left_outline = canvas.text_outline_in(&panel_left, TextTarget::title())?;
    let right_outline = canvas.text_outline_in(&panel_right, TextTarget::title())?;
    let right_local =
        canvas.text_outline_in_with(&panel_right, TextTarget::title(), OutlineSpace::Local)?;
    assert!(left_outline.bounds().unwrap().2 < right_outline.bounds().unwrap().0);
    assert!(root_outline.bounds().unwrap().1 < left_outline.bounds().unwrap().1);
    let right_metrics = canvas.text_metrics_in(&panel_right, TextTarget::title())?;
    let [right_origin, _] = right_metrics.lines()[0].page_baseline().unwrap();
    assert_local_matches_frame(
        &right_outline,
        &right_local,
        Point::from(right_origin),
        Vec2::new(1., 0.),
        1e-4,
    );
    assert!(canvas.text_outline(TextTarget::subtitle()).is_err());
    Ok(())
}

#[test]
fn curved_pathtext_local_frame_uses_frozen_reading_start_corners_and_leading_empty_line(
) -> Result<()> {
    let tf = Transform2D::figure_px();

    // Right-to-left lower circular arc (center (150, 120), R = 80, sweep 20° -> 160°):
    // upright=true flips reading to left->right starting at samples[2] with exact curve tangent.
    let center = Point::new(150., 120.);
    let arc = Path2D::arc(
        (center.x, center.y),
        80.,
        20.,
        ArcEnd::stop(160.),
        AngleUnit::Degree,
    )?;
    let curved_text = Text::runs(vec![
        TextRun::from("OHIO").style(TextRunStyle::default().font_size(22.)?.underline(true))
    ]);
    let plot = Plot::drawing().size(300, 260).add_named(
        Element::pathtext(arc, curved_text)
            .align(PathAlign::Center)
            .upright(true)
            .transform(tf.clone()),
        "arc_label",
    )?;
    let out = plot.render()?;
    let id = plot.element_ref("arc_label")?;
    let pm = out.text_metrics(&id)?.path().unwrap().clone();
    assert!(pm.is_flipped());
    let start_pt = Point::from(pm.page_samples()[2]);
    let radial = start_pt - center;
    let start_dir = Vec2::new(radial.y, -radial.x).normalize();
    let mid_dir = Vec2::new(-pm.tangent().0, -pm.tangent().1);
    assert!((start_dir - mid_dir).hypot() > 0.3);

    let page = out.text_outline(&id)?;
    let local = out.text_outline_with(&id, OutlineSpace::Local)?;
    assert!(has_curve(&local));
    assert_local_matches_frame(&page, &local, start_pt, start_dir, 1e-3);

    // Confirm the arc stays curved in Local space (not straightened onto y = 0).
    let last_end = Point::from(pm.units().last().unwrap().page_baseline()[1]);
    let delta = last_end - start_pt;
    let last_local_y = -start_dir.y * delta.x + start_dir.x * delta.y;
    assert!(last_local_y.abs() > 8.0);

    check_corner_start_frames(&tf)?;
    check_leading_empty_and_single_unit_curved(&tf)
}

fn check_corner_start_frames(tf: &Transform2D) -> Result<()> {
    // Normal departing arm at 90° corner: (40, 200) -> (140, 200) -> (140, 60).
    let open_l = Path2D::new()
        .move_to(40., 200.)?
        .line_to(140., 200.)?
        .line_to(140., 60.)?;
    let plot = Plot::drawing().size(260, 240).add_named(
        Element::pathtext(
            open_l,
            Text::runs(vec![
                TextRun::from("HI").style(TextRunStyle::default().font_size(24.)?)
            ]),
        )
        .at(PathStation::Px(100.))?
        .align(PathAlign::Start)
        .upright(false)
        .transform(tf.clone()),
        "corner",
    )?;
    let out = plot.render()?;
    let id = plot.element_ref("corner")?;
    assert_local_matches_frame(
        &out.text_outline(&id)?,
        &out.text_outline_with(&id, OutlineSpace::Local)?,
        Point::new(140., 200.),
        Vec2::new(0., -1.),
        1e-3,
    );

    // Upright-flipped arriving arm at 90° corner: (220, 80) -> (120, 80) -> (120, 180).
    let flipped_l = Path2D::new()
        .move_to(220., 80.)?
        .line_to(120., 80.)?
        .line_to(120., 180.)?;
    let flipped_plot = Plot::drawing().size(260, 220).add_named(
        Element::pathtext(
            flipped_l,
            Text::runs(vec![
                TextRun::from("HI").style(TextRunStyle::default().font_size(24.)?)
            ]),
        )
        .at(PathStation::Px(100.))?
        .align(PathAlign::End)
        .upright(true)
        .transform(tf.clone()),
        "flipped_corner",
    )?;
    let flipped_out = flipped_plot.render()?;
    let flipped_id = flipped_plot.element_ref("flipped_corner")?;
    assert!(flipped_out
        .text_metrics(&flipped_id)?
        .path()
        .unwrap()
        .is_flipped());
    assert_local_matches_frame(
        &flipped_out.text_outline(&flipped_id)?,
        &flipped_out.text_outline_with(&flipped_id, OutlineSpace::Local)?,
        Point::new(120., 80.),
        Vec2::new(1., 0.),
        1e-3,
    );
    Ok(())
}

fn check_leading_empty_and_single_unit_curved(tf: &Transform2D) -> Result<()> {
    // Leading empty line on part 0 (60, 150) -> (60, 50) anchors Local space for line 1 "H".
    let two_parts = Path2D::new()
        .move_to(60., 150.)?
        .line_to(60., 50.)?
        .move_to(120., 100.)?
        .line_to(240., 100.)?;
    let empty_lead = Plot::drawing().size(280, 200).add_named(
        Element::pathtext(
            two_parts,
            Text::runs(vec![
                TextRun::from("\nH").style(TextRunStyle::default().font_size(24.)?)
            ]),
        )
        .line_parts([0, 1])?
        .align(PathAlign::Start)
        .upright(false)
        .transform(tf.clone()),
        "empty_lead",
    )?;
    let empty_out = empty_lead.render()?;
    let empty_id = empty_lead.element_ref("empty_lead")?;
    assert_local_matches_frame(
        &empty_out.text_outline(&empty_id)?,
        &empty_out.text_outline_with(&empty_id, OutlineSpace::Local)?,
        Point::new(60., 150.),
        Vec2::new(0., -1.),
        1e-3,
    );

    // Single-unit curved math `\frac{a+b}{c+d}` (rigid=true for 1 unit, curved guide):
    // Local must still use the real start station & curve tangent, never midpoint tangent.
    let steep_arc = Path2D::arc(
        (140., 140.),
        55.,
        -145.,
        ArcEnd::stop(-35.),
        AngleUnit::Degree,
    )?;
    let frac_plot = Plot::drawing().size(280, 200).add_named(
        Element::pathtext(
            steep_arc,
            Text::runs(vec![TextRun::Math(r"\frac{a+b}{c+d}".into())
                .style(TextRunStyle::default().font_size(26.)?)]),
        )
        .align(PathAlign::Center)
        .upright(false)
        .transform(tf.clone()),
        "frac_arc",
    )?;
    let frac_out = frac_plot.render()?;
    let frac_id = frac_plot.element_ref("frac_arc")?;
    let fpm = frac_out.text_metrics(&frac_id)?.path().unwrap().clone();
    assert_eq!(fpm.units().len(), 1);
    let frac_start = Point::from(fpm.page_samples()[0]);
    let frac_radial = frac_start - Point::new(140., 140.);
    let start_tangent = Vec2::new(-frac_radial.y, frac_radial.x).normalize();
    let mid_tangent = Vec2::from(fpm.tangent());
    assert!((start_tangent - mid_tangent).hypot() > 0.2);
    assert_local_matches_frame(
        &frac_out.text_outline(&frac_id)?,
        &frac_out.text_outline_with(&frac_id, OutlineSpace::Local)?,
        frac_start,
        start_tangent,
        1e-3,
    );
    Ok(())
}

#[test]
fn transparent_paint_zero_opacity_clips_and_empty_cases() -> Result<()> {
    let tf = Transform2D::figure_px();
    let opaque_text = Text::runs(vec![
        TextRun::from("OO").style(TextRunStyle::default().font_size(40.)?.underline(true))
    ]);
    let transparent_text = Text::runs(vec![TextRun::from("OO").style(
        TextRunStyle::default()
            .font_size(40.)?
            .underline(true)
            .color(Color::rgba(0, 0, 0, 0.0)?),
    )]);
    let holed_mask = Path2D::new()
        .fill_rule(FillRule::EvenOdd)
        .move_to(20., 40.)?
        .quad_to(110., 68., 200., 40.)?
        .line_to(200., 160.)?
        .line_to(20., 160.)?
        .close()
        .move_to(102., 75.)?
        .line_to(118., 75.)?
        .line_to(118., 125.)?
        .line_to(102., 125.)?
        .close();
    let clip = DataClip::path(holed_mask)?.transform(tf.clone())?;
    let short_arc = Path2D::arc(
        (110., 210.),
        60.,
        -115.,
        ArcEnd::stop(-65.),
        AngleUnit::Degree,
    )?;
    let long_opaque = Text::runs(vec![
        TextRun::from("MMMMMM").style(TextRunStyle::default().font_size(24.)?)
    ])
    .layout(TextLayout::default().overflow(TextOverflow::clip()));
    let long_transparent = Text::runs(vec![TextRun::from("MMMMMM").style(
        TextRunStyle::default()
            .font_size(24.)?
            .color(Color::rgba(0, 0, 0, 0.0)?),
    )])
    .layout(TextLayout::default().overflow(TextOverflow::clip()));

    let plot = Plot::drawing()
        .size(300, 260)
        .add_named(
            Element::text(opaque_text)
                .at((110., 100.), tf.clone())?
                .anchor(Anchor::Center)
                .clip(clip.clone()),
            "opaque",
        )?
        .add_named(
            Element::text(transparent_text)
                .at((110., 100.), tf.clone())?
                .anchor(Anchor::Center)
                .clip(clip),
            "transparent",
        )?
        .add_named(
            Element::pathtext(short_arc.clone(), long_opaque)
                .align(PathAlign::Center)
                .transform(tf.clone()),
            "arc_opaque",
        )?
        .add_named(
            Element::pathtext(short_arc, long_transparent)
                .align(PathAlign::Center)
                .transform(tf.clone()),
            "arc_transparent",
        )?;

    let out = plot.render()?;
    let opaque_out = out.text_outline(&plot.element_ref("opaque")?)?;
    let transparent_id = plot.element_ref("transparent")?;
    assert!(out
        .text_metrics(&transparent_id)?
        .visible_bounds()
        .is_none());
    assert!(!opaque_out.is_empty());
    assert_eq!(opaque_out, out.text_outline(&transparent_id)?);
    assert_eq!(winding(&opaque_out, 110., 100.), 0);

    let arc_transparent_id = plot.element_ref("arc_transparent")?;
    assert!(out
        .text_metrics(&arc_transparent_id)?
        .visible_bounds()
        .is_none());
    assert_eq!(
        out.text_outline(&arc_transparent_id)?,
        out.text_outline(&plot.element_ref("arc_opaque")?)?
    );

    check_elided_and_empty_cases(&tf)?;
    check_zero_opacity_and_seams(&tf)
}

fn check_elided_and_empty_cases(tf: &Transform2D) -> Result<()> {
    let elided = Text::runs(vec![
        TextRun::from("WWWWWWWWWWWW").style(TextRunStyle::default().font_size(24.)?)
    ])
    .layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(60.), None, Some(1))?)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::End),
                TextFailure::Error,
            )),
    );
    let full_w = Text::runs(vec![
        TextRun::from("WWWWWWWWWWWW").style(TextRunStyle::default().font_size(24.)?)
    ]);
    let plot = Plot::drawing()
        .size(300, 260)
        .add_named(Element::text(elided).at((20., 220.), tf.clone())?, "elided")?
        .add_named(Element::text(full_w).at((20., 220.), tf.clone())?, "full_w")?
        .add_named(
            Element::text(
                Text::from("hidden")
                    .layout(TextLayout::default().visibility(TextVisibility::hidden())),
            )
            .at((20., 20.), tf.clone())?,
            "hidden",
        )?
        .add_named(Element::text("   ").at((20., 20.), tf.clone())?, "space")?
        .add_named(
            Element::text(Text::runs(vec![TextRun::Math(r"\phantom{Hello}".into())]))
                .at((20., 20.), tf.clone())?,
            "phantom",
        )?
        .add_named(
            Element::text("Clipped")
                .at((20., 20.), tf.clone())?
                .clip(DataClip::path(Path2D::rect(200., 200., 20., 20.)?)?.transform(tf.clone())?),
            "clipped_empty",
        )?;

    let out = plot.render()?;
    let elided_box = out
        .text_outline(&plot.element_ref("elided")?)?
        .bounds()
        .unwrap();
    let full_box = out
        .text_outline(&plot.element_ref("full_w")?)?
        .bounds()
        .unwrap();
    assert!(elided_box.2 - elided_box.0 < (full_box.2 - full_box.0) * 0.5);

    for name in ["hidden", "space", "phantom", "clipped_empty"] {
        assert!(
            out.text_outline(&plot.element_ref(name)?)?.is_empty(),
            "{name}"
        );
    }
    assert!(out.text_metrics(&plot.element_ref("phantom")?)?.lines()[0].advance() > 0.0);
    Ok(())
}

fn check_zero_opacity_and_seams(tf: &Transform2D) -> Result<()> {
    let single_o = Text::runs(vec![
        TextRun::from("O").style(TextRunStyle::default().font_size(40.)?)
    ]);
    let plain_plot = Plot::drawing().size(300, 260).add_named(
        Element::text(single_o.clone())
            .at((110., 100.), tf.clone())?
            .anchor(Anchor::Center),
        "plain_o",
    )?;
    let plain_o = plain_plot
        .render()?
        .text_outline(&plain_plot.element_ref("plain_o")?)?;
    let ob = plain_o.bounds().unwrap();
    let cx = 0.5 * (ob.0 + ob.2);
    let cy = 0.5 * (ob.1 + ob.3);
    assert_eq!(
        winding(&plain_o, cx, cy),
        0,
        "counter of O must remain hollow"
    );

    // Zero-opacity ancestor group retains the identical repaintable outline.
    let zg_plot = Plot::drawing().size(300, 260).add_named(
        Element::group([Element::text(single_o)
            .at((110., 100.), tf.clone())?
            .anchor(Anchor::Center)])
        .opacity(0.)?,
        "zg",
    )?;
    let zg_root = zg_plot.element_ref("zg")?;
    let zg_group =
        zg_plot.element_ref(ElementQuery::children(&zg_root).role(ElementRole::Group))?;
    let ghost_id =
        zg_plot.element_ref(ElementQuery::children(&zg_group).role(ElementRole::Text))?;
    let zg_out = zg_plot.render()?;
    assert!(zg_out.text_metrics(&ghost_id)?.visible_bounds().is_none());
    assert_eq!(zg_out.text_outline(&ghost_id)?, plain_o);

    // Repeated gid doubles area; overlapping strikethrough merges with winding strictly {0, 1}.
    let seam_plot = Plot::drawing()
        .size(300, 260)
        .add_named(
            Element::text(Text::runs(vec![
                TextRun::from("OO").style(TextRunStyle::default().font_size(40.)?)
            ]))
            .at((110., 100.), tf.clone())?
            .anchor(Anchor::Center),
            "double_o",
        )?
        .add_named(
            Element::text(Text::runs(vec![TextRun::from("O")
                .style(TextRunStyle::default().font_size(40.)?.strikethrough(true))]))
            .at((110., 100.), tf.clone())?
            .anchor(Anchor::Center),
            "struck_o",
        )?;
    let seam_out = seam_plot.render()?;
    let double_o = seam_out.text_outline(&seam_plot.element_ref("double_o")?)?;
    assert!((double_o.filled_area() - 2.0 * plain_o.filled_area()).abs() <= 1e-2);
    let struck_o = seam_out.text_outline(&seam_plot.element_ref("struck_o")?)?;
    assert!(struck_o.filled_area() > plain_o.filled_area());
    let sb = struck_o.bounds().unwrap();
    let mut saw_solid = false;
    for step in 0..40 {
        let sx = sb.0 + (sb.2 - sb.0) * (f64::from(step) + 0.5) / 40.0;
        let w = winding(&struck_o, sx, cy);
        assert!(
            w == 0 || w == 1,
            "unexpected overlap winding {w} at ({sx}, {cy})"
        );
        saw_solid |= w == 1;
    }
    assert!(saw_solid);
    Ok(())
}

#[test]
fn formula_box_and_flat_output_fail_explicitly_without_breaking_frozen_output() -> Result<()> {
    let tf = Transform2D::figure_px();
    let png_asset = solid_png_asset(Color::rgb(10, 20, 30))?;
    let png_box = FormulaBox::with_metrics(
        png_asset.clone(),
        16.,
        10.,
        2.,
        Rect::new(0., -10., 16., 12.)?,
    )?;
    let svg_asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="12"><rect width="16" height="12" fill="black"/></svg>"#,
    )?;
    let svg_box =
        FormulaBox::with_metrics(svg_asset, 16., 10., 2., Rect::new(0., -10., 16., 12.)?)?;

    let plot = Plot::drawing()
        .size(260, 180)
        .title("Reusable Title")
        .add_named(
            Element::text(Text::runs(vec![
                TextRun::from("x = "),
                TextRun::formula(png_box).alt_text("bitmap formula"),
            ]))
            .at((20., 80.), tf.clone())?,
            "raster_formula",
        )?
        .add_named(
            Element::text(Text::runs(vec![
                TextRun::from("y = "),
                TextRun::formula(svg_box).alt_text("vector formula"),
            ]))
            .at((20., 130.), tf)?,
            "svg_formula",
        )?;

    let out = plot.render()?;
    let raster_msg = out
        .text_outline(&plot.element_ref("raster_formula")?)
        .unwrap_err()
        .to_string();
    assert!(
        raster_msg.contains("FormulaBox")
            && raster_msg.contains("raster PNG")
            && raster_msg.contains("bitmap formula"),
        "unexpected raster FormulaBox error: {raster_msg}"
    );
    let svg_msg = out
        .text_outline(&plot.element_ref("svg_formula")?)
        .unwrap_err()
        .to_string();
    assert!(
        svg_msg.contains("FormulaBox")
            && svg_msg.contains("SVG")
            && svg_msg.contains("vector formula"),
        "unexpected SVG FormulaBox error: {svg_msg}"
    );

    // Failures leave the frozen Output reusable for other targets and publications.
    assert!(!out.text_outline(TextTarget::title())?.is_empty());
    assert!(!out.encode(Format::svg())?.is_empty());
    assert!(!out.encode(Format::png())?.is_empty());

    // Flat output has no native text targets.
    let flat = png_asset.compose([Placement::at(&png_asset, (0., 0.))?])?;
    let flat_err = flat.output().text_outline(TextTarget::title()).unwrap_err();
    assert!(flat_err.to_string().contains("flat output"));
    Ok(())
}

#[test]
fn text_outline_with_operation_honors_midflight_cancellation() -> Result<()> {
    let plot = Plot::drawing()
        .size(280, 140)
        .title("Cancellable Outline Query");
    let out = plot.render()?;

    let token = CancelToken::new();
    token.cancel();
    let pre = out.text_outline_with_operation(
        TextTarget::title(),
        OutlineSpace::Page,
        &OperationOptions::default().cancellation(token),
    );
    assert!(matches!(pre, Err(Error::Cancelled)));

    let token = CancelToken::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let mid_token = token.clone();
    let mid = out.text_outline_with_operation(
        TextTarget::title(),
        OutlineSpace::Page,
        &OperationOptions::default()
            .cancellation(token)
            .with_interrupt_check(move |phase| {
                if phase == OperationPhase::Write && seen.fetch_add(1, Ordering::Relaxed) >= 4 {
                    mid_token.cancel();
                }
                Ok(())
            }),
    );
    assert!(matches!(mid, Err(Error::Cancelled)));
    assert!(calls.load(Ordering::Relaxed) >= 5);

    assert!(!out
        .text_outline_in_with_operation(
            &PanelPath::root(),
            TextTarget::title(),
            OutlineSpace::Page,
            &OperationOptions::default(),
        )?
        .is_empty());
    Ok(())
}
