use super::assets::sample;
use super::*;
use lichtung_plot::{
    composition::{
        compose, ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, Placement,
    },
    layout::{Anchor, BoxTarget, GridCellState, PaintRole, PlacePoint, RectRef, ReservedSlot},
    output::Format,
    scales::AccentPalette,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn image(width: u32, height: u32, pixel: [u8; 4]) -> ImageAsset {
    ImageAsset::from_png_bytes(&super::assets::rgba_png(
        width,
        height,
        &pixel.repeat(width as usize * height as usize),
    ))
    .unwrap()
}

#[test]
fn flat_composition_keeps_the_first_origin_and_previous_viewport_clips() {
    let base = image(100, 60, [255, 255, 255, 255]);
    let red = image(20, 10, [255, 0, 0, 255]);
    let green = image(8, 8, [0, 255, 0, 255]);
    let expand = ComposeOptions {
        expand_canvas: true,
    };
    // The first annotation is partly clipped by the original output.
    let first = compose(&base, [Placement::at(&red, (-10., 0.)).unwrap()]).unwrap();
    let second = first
        .compose_with_options(
            [Placement::boxed(&red, (-20., -10., 20., 10.)).unwrap()],
            expand,
        )
        .unwrap();
    assert_eq!((second.width(), second.height()), (120., 70.));
    assert_eq!(second.base_origin_in_output(), (20., 10.));
    let final_page = compose(second.output(), [Placement::at(&green, (0., 0.)).unwrap()]).unwrap();
    assert_eq!(final_page.base_origin_in_output(), (20., 10.));
    let result = final_page.pixels().unwrap();
    assert_eq!(sample(&result, 5., 5.), [255, 0, 0, 255]);
    assert_eq!(sample(&result, 15., 15.), [0, 0, 0, 0]); // old red stays clipped
    assert_eq!(sample(&result, 21., 11.), [0, 255, 0, 255]);
    assert_eq!(sample(&result, 29., 15.), [255, 0, 0, 255]); // visible part survives
    assert_eq!(sample(&result, 40., 25.), [255; 4]);
}

#[test]
fn expansion_uses_actual_png_alpha_and_clipped_support() {
    let base = image(40, 30, [255; 4]);
    let mut data = [0u8; 16 * 4];
    data[60..64].copy_from_slice(&[200, 40, 10, 128]);
    let partial = ImageAsset::from_png_bytes(&super::assets::rgba_png(4, 4, &data)).unwrap();
    let empty = image(100, 100, [255, 0, 0, 0]);
    let expand = ComposeOptions {
        expand_canvas: true,
    };
    let result = Composite::with_options(
        &base,
        [
            Placement::at(&partial, (-4., -4.))
                .unwrap()
                .image_rendering(ImageRendering::CrispEdges),
            Placement::at(&empty, (-100., -100.)).unwrap(),
        ],
        expand,
    )
    .unwrap();
    assert_eq!(result.base_origin_in_output(), (1., 1.));
    assert_eq!((result.width(), result.height()), (41., 31.));
    let raster = result.pixels().unwrap();
    assert_eq!(sample(&raster, 0., 0.), [200, 40, 10, 128]);
    let smooth = base
        .compose_with_options([Placement::at(&partial, (-4., -4.)).unwrap()], expand)
        .unwrap();
    assert_eq!(smooth.base_origin_in_output(), (1.5, 1.5));
    let cropped = base
        .compose_with_options(
            [Placement::boxed(&partial, (-20., -20., 1., 1.))
                .unwrap()
                .fit(ObjectFit::None)
                .position(lichtung_plot::composition::ObjectPosition::top_left())
                .image_rendering(ImageRendering::CrispEdges)],
            expand,
        )
        .unwrap();
    assert_eq!(cropped.base_origin_in_output(), (0., 0.));
    assert_eq!((cropped.width(), cropped.height()), (40., 30.));
}

#[test]
fn actual_native_boundary_orders_insertions_without_inheriting_the_scientific_clip(
) -> lichtung_plot::Result<()> {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let theme = Theme::publication();
    let marks = theme
        .marks()
        .clone()
        .accents(AccentPalette::new([OpaqueColor::rgb(255, 0, 0)])?)?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0.5, 1., 1.5]),
        NumericValues::new("y", [0.5, 1., 1.5]),
    )
    .x_limits(0., 2.)
    .y_limits(0., 2.)
    .size(600, 420)
    .point_alpha(1.)?
    .theme(theme.customize().marks(marks).build()?)
    .x_tick_format(
        lichtung_plot::NumericFormat::default().value_function(move |context| {
            counter.fetch_add(1, Ordering::Relaxed);
            context.format_builtin()
        }),
    );
    let base = plot.render()?;
    let prepared = calls.load(Ordering::Relaxed);
    assert!(prepared > 0);
    let report = base.layout_report()?;
    let area = report.rect(&RectRef::plot_area(lichtung_plot::layout::PanelPath::root()))?;
    let center = (
        area.left() + area.width() / 2.,
        area.top() + area.height() / 2.,
    );
    let gap = report
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead()
                .is_some_and(|batch| matches!(batch.role(), PaintRole::Primary | PaintRole::Body))
        })
        .expect("boundary before marks")
        .clone();
    let green = image(1, 1, [0, 255, 0, 255]);
    let blue = image(1, 1, [0, 0, 255, 255]);
    let behind = base.compose([
        Placement::boxed(&green, area)?
            .fit(ObjectFit::Fill)
            .at_boundary(gap.clone()),
        Placement::at(&blue, (0., 0.))?
            .size(10., 10.)
            .at_boundary(gap),
    ])?;
    let raster = behind.pixels()?;
    assert_eq!(sample(&raster, center.0, center.1), [255, 0, 0, 255]);
    assert_eq!(
        sample(&raster, center.0 + 15., center.1 + 15.),
        [0, 255, 0, 255]
    );
    assert_eq!(sample(&raster, 2., 2.), [0, 0, 255, 255]);
    assert_eq!(calls.load(Ordering::Relaxed), prepared);
    Ok(())
}

#[test]
fn borrowing_a_spanning_slot_retains_its_actual_allocation_and_occupancy(
) -> lichtung_plot::Result<()> {
    let color = [23, 45, 67, 255];
    let photo = image(10, 10, color);
    let page = Canvas::grid(2, 2)?.size(440, 320).reserve(
        0,
        0,
        ReservedSlot::at_least(200., 180.)?.span(2, 2)?,
    )?;
    let err = page
        .clone()
        .panel_placement(Placement::in_slot(&photo, 1, 1)?)
        .err()
        .expect("covered cell")
        .to_string();
    assert!(
        err.contains("(1, 1) is not an actual reserved anchor"),
        "{err}"
    );
    let out = page
        .panel_placement(Placement::in_slot(&photo, 0, 0)?.fit(ObjectFit::Fill))?
        .render()?;
    let report = out.layout_report()?;
    assert_eq!(report.grid_cells()[0].state(), GridCellState::Reserved);
    let slot = RectRef::slot(0, 0);
    let rect = report.rect(&slot)?;
    // The same slot is still addressable in a frozen scene. Its components
    // must resolve across the entire span, not just the upper-left cell.
    let box_target = BoxTarget::corners(
        PlacePoint::axes(slot.x(0.75)?, slot.y(0.25)?)?,
        PlacePoint::on(slot, Anchor::BottomRight),
    );
    let green = [0, 255, 0, 255];
    let pixels = out
        .compose([Placement::boxed(image(1, 1, green), box_target)?.fit(ObjectFit::Fill)])?
        .pixels()?;
    let at = |x, y| {
        sample(
            &pixels,
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    assert_eq!(at(0.9, 0.1), color);
    assert_eq!(at(0.7, 0.9), color);
    assert_eq!(at(0.9, 0.9), green);
    Ok(())
}

#[test]
fn unknown_svg_ink_needs_the_final_union_of_visible_placements() -> lichtung_plot::Result<()> {
    let base = image(40, 30, [255; 4]);
    let blur = ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="14"><defs><filter id="blur"><feGaussianBlur stdDeviation="2"/></filter></defs><circle cx="9" cy="7" r="4" filter="url(#blur)"/></svg>"#)?;
    let expand = ComposeOptions {
        expand_canvas: true,
    };
    // Neither strip alone covers the uncertain corner. Only the union of
    // their contributions to the viewport can discharge the pending extent.
    let corner = Placement::at(&blur, (-18., -14.))?;
    let left = Placement::at(image(18, 1, [255; 4]), (-18., 0.))?;
    let top = |height: f64| Placement::at(image(1, 14, [255; 4]), (0., -height));
    let err = base
        .compose_with_options([left.clone(), corner.clone(), top(13.)?], expand)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("placement 1: cannot determine actual visible ink"),
        "{err}"
    );
    let covered = base.compose_with_options([left.clone(), corner.clone(), top(14.)?], expand)?;
    let known_first = base.compose_with_options([left, top(14.)?, corner], expand)?;
    assert_eq!(
        known_first.base_origin_in_output(),
        covered.base_origin_in_output()
    );
    assert_eq!(covered.base_origin_in_output(), (18., 14.));
    assert_eq!((covered.width(), covered.height()), (58., 44.));
    // An outer composition must use the same proof for its frozen child.
    let nested = base.compose_with_options([Placement::at(&covered, (-58., 0.))?], expand)?;
    assert_eq!(nested.base_origin_in_output(), (58., 0.));
    Ok(())
}

#[test]
fn responsive_placement_uses_actual_fractional_constraints() -> lichtung_plot::Result<()> {
    let base = image(500, 380, [255; 4]);
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [1., 2., 1.]),
    )
    .size(800, 600);
    let out = base.compose([Placement::boxed(&plot, (10., 20., 480.5, 340.25))?])?;
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    // The outer clip is offset; only the native child's own viewport starts at zero.
    assert!(doc.descendants().any(|node| node.has_tag_name("svg")
        && node.attribute("viewBox") == Some("0 0 480.5 340.25")
        && node.attribute("preserveAspectRatio") == Some("none")));
    Ok(())
}

#[test]
fn borrowed_slot_inherits_actual_parent_but_final_placement_keeps_its_own_theme(
) -> lichtung_plot::Result<()> {
    let theme = |color| {
        Theme::publication()
            .customize()
            .surfaces(lichtung_plot::theme::SurfaceTheme::new(color, color).unwrap())
            .build()
            .unwrap()
    };
    let parent = theme(lichtung_plot::Color::rgb(13, 67, 198));
    let child = theme(lichtung_plot::Color::rgb(203, 91, 24));
    let plot = child.with_context(|| {
        Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 0.]),
        )
    });
    let canvas = Canvas::grid(1, 1)?
        .theme(parent)
        .size(760, 540)
        .reserve(0, 0, (600., 400.))?;
    let item = Placement::in_slot(&plot, 0, 0)?;
    let editable = canvas.clone().panel_placement(item.clone())?;
    let borrowed = render_canvas(&editable, "borrowed-theme")?;
    let independent = canvas
        .compose([item])?
        .encode(Format::svg().preserve_text(true))?;
    let independent = std::str::from_utf8(&independent).unwrap();
    assert_eq!(borrowed.matches("<circle ").count(), 2);
    assert!(borrowed.contains("#0D43C6") && !borrowed.contains("#CB5B18"));
    assert!(independent.contains("#0D43C6") && independent.contains("#CB5B18"));
    Ok(())
}

#[test]
fn extending_a_native_chain_preserves_physical_size_until_viewport_changes(
) -> lichtung_plot::Result<()> {
    let base = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 0.]),
    )
    .title("Base")
    .size_with_unit(180., 120., lichtung_plot::layout::SizeUnit::Millimeter)?
    .render()?;
    let badge = image(20, 10, [10, 200, 55, 255]);
    let first = base.compose([Placement::at(&badge, (10., 10.))?])?;
    assert_eq!(first.output().physical_size(), base.physical_size());
    assert_eq!(
        (first.width(), first.height()),
        (base.width(), base.height())
    );
    let second = first.compose_with_options(
        [Placement::at(&badge, (-20., -10.))?],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    assert_eq!(second.base_origin_in_output(), (20., 10.));
    assert_eq!(
        (second.width(), second.height()),
        (base.width() + 20., base.height() + 10.)
    );
    assert!(second.output().physical_size().is_none());
    let target = lichtung_plot::TextTarget::title();
    let old = base.text_metrics(target.clone())?;
    let new = second.output().text_metrics(target)?;
    assert_eq!(new.logical_bounds(), old.logical_bounds());
    assert_eq!(
        new.lines()[0].page_baseline().unwrap(),
        old.lines()[0]
            .page_baseline()
            .unwrap()
            .map(|(x, y)| (x + 20., y + 10.))
    );
    assert_eq!(second.layout_report()?, base.layout_report()?);
    Ok(())
}
