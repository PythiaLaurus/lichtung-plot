use super::assets::sample;
use super::*;
use lichtung_plot::{
    composition::{ComposeOptions, Composite, ImageAsset, ImageRendering, ObjectFit, Placement},
    coordinates::{AxisScale, Coordinates, DataCoordinate},
    layout::{Anchor, PaintRole, PanelPath, PlacePoint, RectRef},
    output::Format,
    recipe::Bindings,
    scales::AccentPalette,
    text::{TextCoordinate, TextPosition},
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

fn image(width: u32, height: u32, pixel: [u8; 4]) -> ImageAsset {
    ImageAsset::from_png_bytes(&super::assets::rgba_png(
        width,
        height,
        &pixel.repeat(width as usize * height as usize),
    ))
    .unwrap()
}

fn color_near(
    pixels: &lichtung_plot::output::PixelBuffer,
    point: (f64, f64),
    color: [u8; 4],
) -> bool {
    (-3..=3).any(|dx| {
        (-3..=3).any(|dy| sample(pixels, point.0 + f64::from(dx), point.1 + f64::from(dy)) == color)
    })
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
fn expansion_reclips_frozen_marks_instead_of_their_enclosing_box() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::LayerSlot;

    let plot = Plot::scatter(
        NumericValues::new("x", [0.25, 0.75]),
        NumericValues::new("y", [0.5, 0.5]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .size(400, 300)
    .point_alpha(1.)?;
    let marks = plot
        .render()?
        .drawn_element(&plot.element_ref(LayerSlot::Primary)?)?;
    let base = image(40, 30, [255; 4]);
    let result = base.compose_with_options(
        [
            Placement::at(&marks, (-20.25, -10.5))?.size(32., 8.),
            // The centered crop sees only the gap between the two points.
            Placement::boxed(&marks, (-60., -50., 2., 2.))?.fit(ObjectFit::None),
        ],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    assert_eq!(result.base_origin_in_output(), (20.25, 10.5));
    assert_eq!((result.width(), result.height()), (60.25, 40.5));
    Ok(())
}

#[test]
fn expansion_ignores_transparent_paint_and_viewport_margins() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Path2D, layout::Rect, Color, Element};

    let patch = Element::group([
        Element::image_asset(image(30, 20, [0; 4])).offset(10., 20.)?,
        Element::path(Path2D::rect(18.25, 23.5, 8., 4.)?)
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke(),
    ])
    .opacity(0.5)?
    .viewport(Rect::new(10., 20., 30., 20.)?);
    let plan = lichtung_plot::composition::CompositionPlan::with_options(
        image(40, 30, [255; 4]),
        [Placement::at(patch, (-20., -10.))?],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    let result = plan.compose()?;
    assert_eq!(result.base_origin_in_output(), (11.75, 6.5));
    let frame = plan.render_for_picking()?;
    let hits = frame.hit_test((4., 2.))?;
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].element().unwrap().visible_bounds(),
        Some(Rect::new(0., 0., 8., 4.)?)
    );
    assert!(frame.hit_test((9., 2.))?.is_empty());
    Ok(())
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
fn nested_boundaries_restore_only_the_common_mounts() -> lichtung_plot::Result<()> {
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    );
    let inner = Canvas::grid(1, 1)?.panel(0, 0, &plot)?;
    let child = Canvas::grid(1, 3)?
        .panel(0, 0, plot)?
        .reserve(0, 1, (60., 40.))?
        .panel(0, 2, inner)?;
    let base = Canvas::grid(1, 2)?
        .size(1200, 400)
        .panel(0, 0, child)?
        .render()?;
    let report = base.layout_report()?;
    let child = PanelPath::from((0, 0));
    let inner = child.clone().panel(0, 2);
    let plot = inner.clone().panel(0, 0);
    let gaps = report.boundaries();
    let before = |owner: &PanelPath, role| {
        gaps.iter()
            .find(|gap| {
                gap.ahead()
                    .is_some_and(|batch| batch.owner() == owner && batch.role() == role)
            })
            .expect("closed gap before the requested batch")
    };
    let cross = before(&inner, PaintRole::PanelSurface);
    let local = before(&plot, PaintRole::Primary);
    let left = child.clone().panel(0, 0);
    assert_eq!(cross.behind().unwrap().owner(), &left);
    assert_eq!(local.behind().unwrap().role(), PaintRole::Grid);
    assert_eq!(cross.owner(), &child);
    assert_eq!(local.owner(), &plot);
    let first = gaps.first().unwrap();
    let last = gaps.last().unwrap();
    assert!(first.owner().is_root() && first.behind().is_none());
    assert!(last.owner().is_root() && last.ahead().is_none());

    let blue = [0, 0, 255, 255];
    let green = [0, 255, 0, 255];
    let flood = |color| {
        Placement::boxed(image(1, 1, color), (-40., -40., 1300., 500.))
            .map(|item| item.fit(ObjectFit::Fill))
    };
    let expand = ComposeOptions {
        expand_canvas: true,
    };
    // The common owner alone cannot identify this cross-panel gap.
    let err = image(1200, 400, [255; 4])
        .compose([flood(green)?.at_boundary(cross.clone())])
        .unwrap_err();
    let lichtung_plot::Error::Data(diagnostic) = err else {
        panic!("{err}")
    };
    assert_eq!(diagnostic.context().panel(), Some(&child));
    let message = diagnostic.message();
    assert!(message.contains("placement 0"));
    for batch in [cross.behind().unwrap(), cross.ahead().unwrap()] {
        assert!(
            message.contains(&format!("{:?} at {:?}", batch.role(), batch.owner())),
            "{message}"
        );
    }
    let composed = base.compose_with_options(
        [
            flood(green)?.at_boundary(local.clone()),
            flood(green)?.at_boundary(cross.clone()),
        ],
        expand,
    )?;
    assert_eq!(
        (composed.width(), composed.height()),
        (base.width(), base.height())
    );
    let extended = composed.compose_with_options(
        [
            flood(blue)?.at_boundary(cross.clone()),
            Placement::at(image(10, 10, blue), (-10., 0.))?.at_boundary(last.clone()),
        ],
        expand,
    )?;
    assert_eq!(extended.base_origin_in_output(), (10., 0.));
    let pixels = extended.pixels()?;
    let left = report.rect(&RectRef::panel(left))?;
    let right = report.rect(&RectRef::panel(&inner))?;
    let outer = report.rect(&RectRef::panel(&child))?;
    let y = right.top() + right.height() / 2.;
    let between = (left.left() + left.width() + right.left()) / 2.;
    assert_eq!(sample(&pixels, between + 10., y), blue);
    assert!(color_near(&pixels, (right.left() + 15., y), green));
    assert_eq!(
        sample(&pixels, outer.left() + outer.width() + 25., y),
        [255; 4]
    );
    Ok(())
}

#[test]
fn sealed_inset_clips_same_gap_placements_and_occludes_them_after_expansion(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::CompositionPlan, layout::LayoutRect, Color, Element};
    let chart = Plot::scatter(
        NumericValues::new("x", [0.3, 0.5, 0.7]),
        NumericValues::new("y", [0.6, 0.5, 0.4]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .point_alpha(1.)?;
    let parent = chart
        .clone()
        .inset(chart, LayoutRect::fraction(0.21, 0.27, 0.56, 0.63)?)?;
    let mut page = Canvas::free().size(1200, 890);
    let child = page
        .place_panel_at(parent, LayoutRect::fraction(0.08, 0.07, 0.83, 0.81)?)?
        .inset(0);
    let base = page.render()?;
    let report = base.layout_report()?;
    let clip = report.rect(&RectRef::panel(&child))?;
    let cut = report
        .boundaries()
        .iter()
        .find(|gap| {
            gap.owner() == &child
                && gap
                    .ahead()
                    .is_some_and(|batch| batch.role() == PaintRole::Primary)
        })
        .unwrap();
    let flood = |color| -> lichtung_plot::Result<_> {
        let block = Element::rect(0., 0., 1500., 1200.)?
            .fill_paint(color)
            .no_stroke();
        Ok(Placement::at(block, (-80., -25.))?.at_boundary(cut.clone()))
    };
    let plan = CompositionPlan::new(&base, [flood(Color::rgb(22, 25, 75))?])?.then_with_options(
        [
            flood(Color::rgb(24, 156, 90))?,
            Placement::at(image(10, 10, [255; 4]), (-60., -35.))?,
        ],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    let frame = plan.render_for_picking()?;
    let (x, y) = frame.project_in(&child, (0.5, 0.5))?.unwrap();
    for dx in [-2., 0., 2.] {
        assert!(
            frame.hit_test((x + dx, y))?.is_empty(),
            "sealed foreground at {dx}"
        );
    }
    let hits = frame.hit_test((x + 15., y))?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].placement_index(), Some(1));
    assert!(frame.hit_test((clip.left() + 55., y))?.is_empty());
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
fn responsive_element_group_placements_layout_and_freeze_through_placement(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::Path2D,
        errors::{AddressRole, DiagnosticKind, FitKind},
        layout::BadgeLayout,
        Color, Element,
    };
    let badge = || -> lichtung_plot::Result<Element> {
        Element::group([
            Element::path(Path2D::rect(0., 0., 12., 8.)?)
                .fill_paint(Color::rgb(255, 0, 0))
                .no_stroke(),
            Element::path(Path2D::rect(0., 0., 28., 8.)?)
                .fill_paint(Color::rgb(0, 0, 255))
                .no_stroke(),
        ])
        .layout(BadgeLayout)
    };
    let base = image(120, 80, [255; 4]);
    let p = base
        .compose([
            Placement::at(badge()?, (0., 0.))?,
            Placement::at(badge()?, (50., 0.))?.width(28.),
            Placement::boxed(badge()?, (0., 30., 28., 20.))?.fit(ObjectFit::Contain),
            Placement::boxed(badge()?, (50., 30., 64., 44.))?,
        ])?
        .pixels()?;
    assert_eq!(sample(&p, 1., 1.), [255, 0, 0, 255]);
    assert_eq!(sample(&p, 17., 1.), [0, 0, 255, 255]);
    assert_eq!(sample(&p, 51., 13.), [0, 0, 255, 255]);
    assert_eq!(sample(&p, 5., 38.), [255, 0, 0, 255]);
    assert_eq!(sample(&p, 8., 38.), [255, 255, 255, 255]);
    assert_eq!(sample(&p, 61., 49.), [255, 0, 0, 255]);
    assert_eq!(sample(&p, 59., 49.), [255, 255, 255, 255]);
    let err = base
        .compose([Placement::boxed(badge()?, (0., 0., 27., 44.))?])
        .unwrap_err();
    let Some(DiagnosticKind::LayoutConflict { reason }) = err
        .diagnostic()
        .map(lichtung_plot::errors::Diagnostic::kind)
    else {
        panic!("expected layout conflict");
    };
    let last = reason.address.segments().last().unwrap();
    assert_eq!(
        (reason.kind, last.role, last.slot_index),
        (FitKind::Constraint, AddressRole::ComponentChild, 1)
    );
    Ok(())
}

#[test]
fn standalone_axis_places_on_real_span_and_freezes_readback() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::compose,
        coordinates::{Axis, AxisOptions, AxisRef, MajorTicks, TickGeneration, Ticks},
        layout::{LayoutNode, LayoutRole},
        output::Format,
        TextTarget,
    };
    let spans = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&spans);
    let axis = Axis::bottom((0., 10.))?.options(AxisOptions::new().label("Time").generation(
        TickGeneration::function(move |ctx| {
            recorded.lock().unwrap().push(ctx.span());
            Ok(vec![0., 2., 10.].into())
        }),
    ));
    let solo = compose(&axis, [])?;
    let report = solo.output().layout_report()?;
    let panel = report
        .nodes()
        .iter()
        .flat_map(LayoutNode::children)
        .find(|node| node.role() == LayoutRole::AxisPanel)
        .expect("standalone axis panel");
    let spine_node = &panel.children()[0];
    assert_eq!(spine_node.role(), LayoutRole::AxisSpine);
    let spine = spine_node.allocated();
    let calls = spans.lock().unwrap().clone();
    assert!((*calls.last().expect("measured axis span") - spine.width()).abs() <= 1. / 1024.);
    assert!(report
        .paint_order()
        .iter()
        .any(|batch| batch.role() == PaintRole::Axes));
    let label = solo
        .output()
        .text_metrics(TextTarget::tick_label(AxisRef::X, 0))?;
    assert!(label.logical_bounds().width() > 0.);
    assert!(
        solo.output()
            .text_outline(TextTarget::tick_label(AxisRef::X, 1))?
            .filled_area()
            > 0.
    );
    let count = calls.len();
    let svg = solo.output().encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&svg).unwrap().contains("Time"));
    let _ = solo.output().pixels()?;
    assert_eq!(spans.lock().unwrap().len(), count);

    // A fixed near-end label used to fail at natural width before capture.
    let exact = Axis::bottom((0., 13.))?.major(MajorTicks::exact([
        (0., lichtung_plot::Text::new("start")),
        (2., lichtung_plot::Text::math("t_2")),
        (13., lichtung_plot::Text::new("end")),
    ]));
    let band = compose(Ticks::major(&exact), [])?;
    let ink = |i| {
        band.output()
            .text_metrics(TextTarget::tick_label(AxisRef::X, i))
            .map(|metrics| metrics.page_ink_bounds().expect("visible tick"))
    };
    let first = ink(0)?;
    assert!(first.left() >= 0. && first.left() + first.width() < ink(1)?.left());
    Ok(())
}

#[test]
fn frozen_output_borrowed_axis_and_tick_bands_reuse_primary_state_without_callbacks(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{Axis, AxisRef, AxisScale, MinorTicks, Ticks},
        layout::PanelPath,
        output::Format,
        Text, TextTarget,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let scaled = Arc::clone(&calls);
    let formatted = Arc::clone(&calls);
    let base = Plot::scatter(
        NumericValues::new("x", [1., 2., 7.]),
        NumericValues::new("y", [3., 1., 2.]),
    )
    .size(1400, 560)
    .x_limits(1., 7.)
    .x_reversed(true)
    .x_label("spin")
    .x_scale(AxisScale::function(
        move |value| {
            scaled.fetch_add(1, Ordering::Relaxed);
            Ok(value * value)
        },
        |value| Ok(value.sqrt()),
    ))
    .x_ticks(vec![
        (1., Text::new("A-start")),
        (3.125, Text::math("x^2").alt_text("curved-tick")),
        (7., Text::new("C-end")),
    ])
    .x_minor_ticks(
        MinorTicks::positions([2., 2.4])?
            .show_labels(true)
            .format(Some(
                lichtung_plot::NumericFormat::default().value_function(move |ctx| {
                    formatted.fetch_add(1, Ordering::Relaxed);
                    Ok(["mAA", "mBB"][ctx.index()].to_owned())
                }),
            )),
    )
    .render()?;
    let before = calls.load(Ordering::Relaxed);
    assert!(before > 0);
    let axis = Axis::from_panel(PanelPath::root(), AxisRef::X);
    let (major, minor) = (Ticks::major(&axis), Ticks::minor(&axis));
    let frozen = base.compose([
        Placement::boxed(&axis, (38., 20., 1100., 120.))?,
        Placement::boxed(&major, (38., 150., 1100., 93.))?,
        Placement::boxed(&minor, (38., 250., 1100., 64.))?,
    ])?;
    let svg = frozen.output().encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    let count = |label: &str| text.matches(label).count();
    assert_eq!(count("curved-tick"), 3);
    assert_eq!(count(">A-start</text>"), 3);
    assert_eq!(count(">C-end</text>"), 3);
    assert_eq!(count(">spin</text>"), 2);
    assert_eq!(calls.load(Ordering::Relaxed), before);

    // Visible frozen minor labels set natural spacing by actual ink bounds;
    // compositions must include them instead of passing while hidden.
    let ink = |index| {
        base.text_metrics(TextTarget::minor_tick_label(AxisRef::X, index))
            .unwrap()
            .page_ink_bounds()
            .expect("visible source minor label")
    };
    let inks = [ink(0), ink(1)];
    let x = |svg: &str, key: &str| {
        let (before, _) = svg.rsplit_once(&format!(">{key}</text>")).expect("label");
        let value = before.rsplit_once(" x=\"").expect("x").1;
        value.split('"').next().unwrap().parse::<f64>().unwrap()
    };
    let source_svg = base.encode(Format::svg().preserve_text(true))?;
    let source = std::str::from_utf8(&source_svg).unwrap();
    let source_x = [x(source, "mAA"), x(source, "mBB")];
    let left = usize::from(source_x[1] < source_x[0]);
    let right = 1 - left;
    let minimum = source_x[right] - source_x[left] + inks[left].left() + inks[left].width()
        - inks[right].left();
    assert!(minimum > 0.);
    let band = minor.show_labels(true);
    for output in [
        base.compose([Placement::at(&axis, (0., 75.))?])?,
        base.compose([Placement::at(&band, (25., 230.))?])?,
    ] {
        let svg = output.output().encode(Format::svg().preserve_text(true))?;
        let text = std::str::from_utf8(&svg).unwrap();
        let count = text.matches(">mAA</text>").count();
        assert_eq!((count, text.matches(">mBB</text>").count()), (2, 2));
        let values = [x(text, "mAA"), x(text, "mBB")];
        let distance = values[right] - values[left];
        assert!(distance >= minimum, "spacing {distance} < {minimum}");
    }
    assert_eq!(calls.load(Ordering::Relaxed), before);
    Ok(())
}

#[test]
fn local_anchor_preserves_original_local_origin_before_scaling() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::Path2D,
        layout::{Anchor, BadgeLayout, Rect},
        Color, Element,
    };
    let red = |x, y| -> lichtung_plot::Result<Element> {
        Ok(Element::path(Path2D::rect(x, y, 12., 8.)?)
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke())
    };
    let base = image(160, 100, [0, 255, 0, 255]);
    let viewport = Rect::new(-16., -12., 32., 24.)?;
    let p = base
        .compose([
            Placement::at(red(-12., -8.)?, (40., 60.))?
                .anchor(Anchor::local(0., 0.)?)
                .width(24.),
            Placement::at(
                Element::group([red(0., 0.)?])
                    .layout(BadgeLayout)?
                    .viewport(viewport),
                (120., 60.),
            )?
            .anchor(Anchor::local(0., 0.)?),
        ])?
        .pixels()?;
    assert_eq!(sample(&p, 17., 45.), [255, 0, 0, 255]);
    assert_eq!(sample(&p, 41., 61.), [0, 255, 0, 255]);
    assert_eq!(sample(&p, 121., 61.), [255, 0, 0, 255]);
    assert_eq!(sample(&p, 105., 49.), [0, 255, 0, 255]);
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

#[test]
fn mixed_axes_keep_direction_offset_and_recipe_target() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::PlacePoint;
    use lichtung_plot::recipe::{Bindings, Recipe};

    let base = image(100, 80, [255; 4]);
    let green = image(10, 10, [0, 255, 0, 255]);
    let blue = image(10, 10, [0, 0, 255, 255]);
    let viewport = RectRef::viewport();
    let x_from_rect = PlacePoint::axes(viewport.x(0.5)?, 60.)?.offset(15., -16.)?;
    let y_from_rect = PlacePoint::axes(12., viewport.y(0.5)?)?.offset(15., -16.)?;

    let placement = Placement::at(&green, x_from_rect)?;
    let recipe = placement.get_recipe()?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("placement.toml");
    recipe.write(&path)?;
    let declaration = std::fs::read_to_string(&path)?;
    let document: toml_edit::DocumentMut = declaration.parse().expect("recipe TOML");
    let at = &document["placements"][0]["at"];
    assert_eq!(at["y"].as_float(), Some(60.));
    assert_eq!(at["x"]["axis"].as_str(), Some("x"));
    assert_eq!(at["x"]["fraction"].as_float(), Some(0.5));
    let offset = at["offset"].as_array().expect("offset array");
    assert_eq!(
        offset.get(0).and_then(toml_edit::Value::as_float),
        Some(15.)
    );
    assert_eq!(
        offset.get(1).and_then(toml_edit::Value::as_float),
        Some(-16.)
    );

    let bindings = Bindings::new().bind("placement_0_asset", &green)?;
    let mut items = Recipe::read(&path)?.placements_with(&bindings)?;
    items.push(Placement::at(&blue, y_from_rect)?);
    let pixels = base.compose(items)?.pixels()?;
    assert_eq!(sample(&pixels, 70., 49.), [0, 255, 0, 255]);
    assert_eq!(sample(&pixels, 32., 29.), [0, 0, 255, 255]);
    Ok(())
}

#[test]
fn projected_points_follow_frozen_nonlinear_projection() -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::{AxisInterval, AxisScale};
    use lichtung_plot::layout::{Anchor, PanelPath, PlacePoint};

    let green = image(6, 6, [0, 255, 0, 255]);
    let frame = Plot::scatter(
        NumericValues::new("x", [1., 10., 100.]),
        NumericValues::new("y", [0., 1., 6.]),
    )
    .x_scale(AxisScale::Log10)
    .x_limits(1., 100.)
    .y_limits(0., 10.)
    .y_reversed(true)
    .y_breaks([AxisInterval::open(2., 4.)?])?
    .size(420, 260)
    .render_for_picking()?;
    let (px, py) = frame.project((10., 6.))?.expect("projected point");
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!((px - (area.left() + area.width() * 0.5)).abs() < 1.0);
    let raster = frame
        .output()
        .compose([
            Placement::at(&green, PlacePoint::project((10., 6.))?.offset(8., -6.)?)?
                .anchor(Anchor::Center),
        ])?
        .pixels()?;
    assert_eq!(sample(&raster, px + 8., py - 6.), [0, 255, 0, 255]);
    Ok(())
}

fn bind_placed_point<'a>(
    recipe: &lichtung_plot::recipe::Recipe,
    x: f64,
    y: f64,
) -> lichtung_plot::Result<Bindings<'a>> {
    let mut inputs = Bindings::new();
    for binding in recipe.bindings() {
        let role = binding.requirements()[0].role();
        let (name, value) = match role {
            "placements[0].layer.x" => ("x", x),
            "placements[0].layer.y" => ("y", y),
            "placements[0].projection_from.frozen" => continue,
            _ => panic!("unexpected point input {role}"),
        };
        inputs = inputs.bind(binding.name(), NumericValues::new(name, [value]))?;
    }
    Ok(inputs)
}

#[test]
fn external_output_projection_supplier_preserves_named_reversed_scale_and_recipe_boundary(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Layer, scales::ColorChannel, Color, Element};

    let supplier = Canvas::grid(1, 1)?
        .size(1380, 620)
        .panel(
            0,
            0,
            Plot::scatter(
                NumericValues::new("x", [1., 10.]),
                NumericValues::new("y", [1., 100.]),
            )
            .x_limits(1., 10.)
            .y_limits(0., 100.)
            .x_reversed(true)
            .x_scale(AxisScale::function(
                |value| Ok(value * value),
                |value| Ok(value.sqrt()),
            )),
        )?
        .name_panel(0, 0, "survey")?
        .render()?;
    let path = PanelPath::root().panel_named("survey");
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [2.]))?
        .y(NumericValues::new("y", [20.]))?
        .point_color(ColorChannel::fixed(Color::rgb(235, 7, 91)))?;
    let placement = Placement::boxed(&layer, (31., 39., 594., 360.))?
        .projection_from((&supplier, path))
        .fit(ObjectFit::Fill);
    let recipe = placement.get_recipe()?;
    let bindings = bind_placed_point(&recipe, 2., 20.)?;
    let err = recipe
        .placements_with(&bindings)
        .expect_err("supplier is required")
        .to_string();
    assert!(err.contains("projection_from.frozen"), "{err}");
    let placements =
        recipe.placements_with(&bindings.bind("placement_0_projection", &supplier)?)?;
    let base = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="780" height="480"><rect width="780" height="480" fill="lime"/></svg>"#,
    )?;
    let pixels = base.compose(placements)?.pixels()?;
    let px = 31. + 594. * (100. - 2. * 2.) / 99.;
    let py = 39. + 360. * (1. - 20. / 100.);
    assert_eq!(sample(&pixels, px, py), [235, 7, 91, 255]);
    Ok(())
}

#[test]
fn detached_primary_owns_its_row_edits_without_donor_callbacks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        elements::{
            CustomElementCallback, CustomElementScope, ElementEdit, ElementQuery, ElementRole,
            LayerSlot,
        },
        Color, Element, NumericFormat,
    };

    let scatter = || {
        Plot::scatter(
            NumericValues::new("x", [1., 2., 3.]),
            NumericValues::new("y", [1., 2., 3.]),
        )
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let ticks = Arc::clone(&calls);
    let sibling = Arc::clone(&calls);
    let donor = scatter()
        .source_rows(SourceRows::new([10, 52, 90])?)
        .title("donor title")
        .x_tick_format(NumericFormat::default().value_function(move |ctx| {
            ticks.fetch_add(1, Ordering::Relaxed);
            ctx.format_builtin()
        }))
        .add(Element::custom(
            CustomElementScope::Group,
            CustomElementCallback::new(move |_| {
                sibling.fetch_add(1, Ordering::Relaxed);
                Ok(vec![Element::text("donor sibling")])
            }),
        ))?;
    let root = donor.element_ref(LayerSlot::Primary)?;
    let points = donor.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    let donor = donor.edit_elements(
        [points.row_id(52)],
        [
            ElementEdit::point_color_fixed(Color::rgb(245, 7, 109)),
            ElementEdit::point_size(8.)?,
        ],
    )?;
    let primary = donor.read_element(&root)?;
    let base = Composite::new(&primary, [])?;
    let flat =
        image(400, 240, [255; 4]).compose([Placement::boxed(&primary, (0., 0., 400., 240.))?])?;
    for output in [base.output(), flat.output()] {
        let svg = output.encode(Format::svg().preserve_text(true))?;
        assert!(!String::from_utf8_lossy(&svg).contains("donor"));
        assert!(output
            .pixels()?
            .as_bytes()
            .chunks_exact(4)
            .any(|px| px[..3] == [245, 7, 109]));
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(donor.elements(ElementQuery::root())?.len(), 2);
    drop(donor);
    assert_eq!(Arc::strong_count(&calls), 1);
    let mounted = scatter().add(primary)?;
    assert_eq!(mounted.elements(ElementQuery::root())?.len(), 2);
    let installed = mounted.read_element(&mounted.element_ref(LayerSlot::Added(0))?)?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, installed)?;
    let root = page.element_ref(ElementQuery::root())?;
    let point = page.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    assert!(!page.render()?.drawn_element(&point.row_id(52))?.is_empty());
    Ok(())
}

#[test]
fn projected_scientific_layer_keeps_frozen_panel_geometry() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::TickGeneration,
        elements::{ElementQuery, LayerSlot},
        scales::ColorChannel,
    };

    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let frame = Plot::scatter(
        NumericValues::new("x", [1., 10.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_limits(1., 10.)
    .y_limits(0., 100.)
    .x_reversed(true)
    .x_scale(AxisScale::function(
        move |value| {
            seen.lock().unwrap().push(value);
            Ok(value * value)
        },
        |value| Ok(value.sqrt()),
    ))
    .size(820, 540)
    .render_for_picking()?;
    let expected = frame.project((2., 20.))?.expect("projected point");
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let mark = Plot::scatter(
        NumericValues::new("x", [2.]),
        NumericValues::new("y", [20.]),
    )
    .point_color(ColorChannel::fixed(lichtung_plot::Color::rgb(253, 7, 111)))
    .x_limits(0., 17.)
    .x_scale(AxisScale::function(
        |_| panic!("private donor scale must not run"),
        Ok,
    ))
    .x_tick_generation(TickGeneration::function(|_| {
        panic!("private donor locator must not run")
    }))
    .title("PRIVATE DONOR");
    let layer =
        mark.read_element(&mark.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    calls.lock().unwrap().clear();
    let composed = frame
        .output()
        .compose([Placement::boxed(&layer, area)?.projection_from(PanelPath::root())])?;
    let svg = composed.encode(Format::svg().preserve_text(true))?;
    let used = calls.lock().unwrap().clone();
    assert_eq!(used.len(), 1, "unexpected forward calls: {used:?}");
    assert_eq!(used[0].to_bits(), 2.0_f64.to_bits());
    assert!(!String::from_utf8_lossy(&svg).contains("PRIVATE DONOR"));
    assert!(color_near(
        &composed.pixels()?,
        expected,
        [253, 7, 111, 255]
    ));
    Ok(())
}

#[test]
fn projected_scientific_layer_reuses_frozen_temporal_axis() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{TimeValues, Timestamp},
        elements::{ElementQuery, LayerSlot},
        scales::ColorChannel,
    };

    let at = |offset: i128| Timestamp::from_unix_ns(1_844_993_112_999_999_993 + offset);
    let frame = Plot::scatter(
        TimeValues::new("t", [at(0)?, at(13)?])?,
        NumericValues::new("y", [0., 100.]),
    )
    .x_limits(at(0)?, at(13)?)
    .x_reversed(true)
    .y_limits(0., 100.)
    .size(420, 260)
    .render_for_picking()?;
    let output = frame.output();
    let area = output
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let mark = Plot::scatter(
        TimeValues::new("t", [at(2)?, at(9)?])?,
        NumericValues::new("y", [20., 80.]),
    )
    .point_color(ColorChannel::fixed(lichtung_plot::Color::rgb(253, 7, 111)));
    let layer =
        mark.read_element(&mark.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    let pixels = output
        .compose([Placement::boxed(&layer, area)?.projection_from(PanelPath::root())])?
        .pixels()?;
    for (ts, y) in [(at(2)?, 20.), (at(9)?, 80.)] {
        let expected = frame.project((ts, y))?.expect("projected instant point");
        assert!(color_near(&pixels, expected, [253, 7, 111, 255]));
    }
    let numeric = Plot::scatter(
        NumericValues::new("t", [2., 9.]),
        NumericValues::new("y", [20., 80.]),
    );
    let numeric_layer = numeric
        .read_element(&numeric.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    assert!(output
        .compose([Placement::boxed(&numeric_layer, area)?.projection_from(PanelPath::root())])
        .is_err());
    Ok(())
}

#[test]
fn projected_scientific_layer_maps_categories_by_original_key() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementQuery, LayerSlot};

    let frame = Plot::beeswarm(
        CategoryValues::new("category", ["first", "second", "third"])?,
        NumericValues::new("value", [1., 2., 3.]),
    )
    .x_limits(0., 10.)
    .size(420, 260)
    .render_for_picking()?;
    let output = frame.output();
    let area = output
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let mark = Plot::beeswarm_colored(
        CategoryValues::new("category", ["third", "first"])?,
        NumericValues::new("value", [7., 8.]),
        lichtung_plot::Color::rgb(253, 7, 111),
    );
    let layer =
        mark.read_element(&mark.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    let pixels = output
        .compose([Placement::boxed(&layer, area)?.projection_from(PanelPath::root())])?
        .pixels()?;
    for (x, key) in [(7., "third"), (8., "first")] {
        let expected = frame.project((x, key))?.expect("projected category point");
        assert!(color_near(&pixels, expected, [253, 7, 111, 255]));
    }
    let unknown = Plot::beeswarm_colored(
        CategoryValues::new("category", ["first", "absent"])?,
        NumericValues::new("value", [7., 8.]),
        lichtung_plot::Color::rgb(253, 7, 111),
    );
    let unknown_layer = unknown
        .read_element(&unknown.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    assert!(output
        .compose([Placement::boxed(&unknown_layer, area)?.projection_from(PanelPath::root())])
        .is_err());
    Ok(())
}

#[test]
fn layer_axis_borrows_only_that_side_of_the_frozen_panel() -> lichtung_plot::Result<()> {
    use lichtung_plot::{coordinates::AxisRef, scales::ColorChannel, Color, Element, Layer};
    let host = Plot::scatter(
        NumericValues::new("x", [0., 100.]),
        NumericValues::new("y", [0., 100.]),
    )
    .x_limits(0., 100.)
    .y_limits(0., 100.)
    .x_reversed(true)
    .render_for_picking()?;
    let base = host.output();
    let area = RectRef::plot_area(PanelPath::root());
    let layer = Layer::new([Element::point().point_radius(5.)?])
        .point_color(ColorChannel::fixed(Color::rgb(246, 27, 190)))?;
    let shared = NumericValues::new("shared", [20., 50., 80.]);
    let local = NumericValues::new("local", [1000., 1001., 1004.]);
    let x = layer
        .clone()
        .x(shared.clone())?
        .y(local.clone())?
        .x_axis(AxisRef::X)?;
    let y = layer.x(local)?.y(shared)?.y_axis(AxisRef::Y)?;
    // Look up actual projected locations. Only the donor X runs backwards.
    for (content, expected) in [
        (x, [(20., 0.), (50., 25.), (80., 100.)]),
        (y, [(100., 20.), (75., 50.), (0., 80.)]),
    ] {
        let pixels = base
            .compose([Placement::boxed(content, area.clone())?])?
            .pixels()?;
        for point in expected {
            assert!(color_near(
                &pixels,
                host.project(point)?.unwrap(),
                [246, 27, 190, 255]
            ));
        }
    }
    Ok(())
}

#[test]
fn projected_authored_layer_uses_selected_frozen_axis_without_unused_axis_callback(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, SecondaryAxis, Transform2D, UnitTransform},
        Element, Layer,
    };

    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let secondary = Arc::new(Mutex::new(Vec::new()));
    let retained = Arc::clone(&secondary);
    let frame = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_limits(0., 10.)
    .y_limits(0., 10.)
    .y_scale(AxisScale::function(
        move |value| {
            seen.lock().unwrap().push(value);
            Ok(value)
        },
        Ok,
    ))
    .secondary_axis(SecondaryAxis::converted(
        AxisSide::Top,
        UnitTransform::affine(2., 3.)?,
    )?)?
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .limits(0., 100.)?
            .scale(AxisScale::function(
                move |value| {
                    retained.lock().unwrap().push(value);
                    Ok(value)
                },
                Ok,
            ))?,
    )?
    .size(620, 400)
    .render_for_picking()?;
    let base = frame.output();
    let area = base
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    calls.lock().unwrap().clear();
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [11.]))?
        .y(NumericValues::new("y", [0.5]))?
        .transform(Transform2D::blend(
            Transform2D::data(),
            Transform2D::panel(),
        )?)?
        .point_color(lichtung_plot::scales::ColorChannel::fixed(
            lichtung_plot::Color::rgb(253, 7, 111),
        ))?;
    let placement = Placement::boxed(&layer, area)?
        .projection_from(PanelPath::root())
        .x_axis(lichtung_plot::coordinates::AxisRef::secondary(
            AxisSide::Top,
            0,
        ))?;
    let recipe = placement.get_recipe()?;
    let items = recipe.placements_with(&bind_placed_point(&recipe, 11., 0.5)?)?;
    let pixels = base.compose(items)?.pixels()?;
    assert!(calls.lock().unwrap().is_empty());
    let expected = (
        area.left() + area.width() * 0.4,
        area.top() + area.height() * 0.5,
    );
    assert!(color_near(&pixels, expected, [253, 7, 111, 255]));
    secondary.lock().unwrap().clear();
    let borrowed = layer
        .transform(Transform2D::data())?
        .x(NumericValues::new("x", [40.]))?
        .y(CategoryValues::new("category", ["alpha"])?)?
        .x_axis(lichtung_plot::coordinates::AxisRef::secondary(
            AxisSide::Top,
            1,
        ))?;
    let pixels = base
        .compose([Placement::boxed(borrowed, area)?])?
        .pixels()?;
    assert!(color_near(&pixels, expected, [253, 7, 111, 255]));
    assert_eq!(*secondary.lock().unwrap(), [40.]);
    assert!(calls.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn projected_primary_layer_runs_selected_converted_axis_once() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, SecondaryAxis, UnitTransform},
        elements::{ElementQuery, LayerSlot},
        scales::ColorChannel,
    };

    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let frame = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_limits(0., 10.)
    .y_limits(0., 10.)
    .y_reversed(true)
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .limits(1., 100.)?
            .scale(AxisScale::Log10)?,
    )?
    .secondary_axis(SecondaryAxis::converted(
        AxisSide::Right,
        UnitTransform::function(
            |value| Ok(3. * value + 7.),
            move |value| {
                seen.lock().unwrap().push(value);
                Ok((value - 7.) / 3.)
            },
        ),
    )?)?
    .size(420, 260)
    .render_for_picking()?;
    let base = frame.output();
    let area = base
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    calls.lock().unwrap().clear();
    let mark = Plot::scatter(
        NumericValues::new("x", [10., 100f64.sqrt().sqrt()]),
        NumericValues::new("y", [19., 28.]),
    )
    .point_color(ColorChannel::fixed(lichtung_plot::Color::rgb(253, 7, 111)));
    let layer =
        mark.read_element(&mark.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    let placement = Placement::boxed(&layer, area)?
        .projection_from(PanelPath::root())
        .x_axis(lichtung_plot::coordinates::AxisRef::secondary(
            AxisSide::Top,
            0,
        ))?
        .y_axis(lichtung_plot::coordinates::AxisRef::secondary(
            AxisSide::Right,
            0,
        ))?;
    let pixels = base.compose([placement.clone()])?.pixels()?;
    assert_eq!(*calls.lock().unwrap(), vec![19., 28.]);
    for (u, v) in [(0.5, 0.4), (0.25, 0.7)] {
        let expected = (
            area.left() + area.width() * u,
            area.top() + area.height() * v,
        );
        assert!(color_near(&pixels, expected, [253, 7, 111, 255]));
    }
    calls.lock().unwrap().clear();
    let page = Canvas::free()
        .size(600, 420)
        .panel_placement(placement.projection_from((base, PanelPath::root())))?;
    let root = page.element_ref(ElementQuery::root())?;
    assert!(calls.lock().unwrap().is_empty());
    let picked = page.render_for_picking()?;
    assert!(!picked.output().drawn_element(&root)?.is_empty());
    picked.output().pixels()?;
    assert_eq!(*calls.lock().unwrap(), vec![19., 28.]);
    Ok(())
}

#[test]
fn typed_temporal_projection_preserves_raw_value_and_recipe() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{TimeValues, TimeZone, Timestamp},
        layout::{Anchor, PanelPath, PlacePoint},
        recipe::{Bindings, Recipe},
    };

    let green = image(6, 6, [0, 255, 0, 255]);
    let zone = TimeZone::iana("America/New_York")?;
    let start = Timestamp::from_unix_ns(1_730_611_800_000_000_123)?.with_zone(Some(zone))?;
    let end = Timestamp::from_unix_ns(start.unix_ns() + 3_600_000_000_000)?;
    let middle = Timestamp::from_unix_ns(start.unix_ns() + 1_800_000_000_000)?;
    let out = Plot::scatter(
        TimeValues::new("t", [start.clone(), end.clone()])?,
        NumericValues::new("y", [0., 2.]),
    )
    .x_limits(start, end)
    .y_limits(0., 2.)
    .size(420, 260)
    .render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let placement =
        Placement::at(&green, PlacePoint::project((middle, 1.))?)?.anchor(Anchor::Center);
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("typed.toml");
    placement.get_recipe()?.write(&path)?;
    let rebuilt = Recipe::read(&path)?
        .placements_with(&Bindings::new().bind("placement_0_asset", &green)?)?;
    let pixels = out.compose(rebuilt)?.pixels()?;
    assert_eq!(
        sample(
            &pixels,
            area.left() + area.width() * 0.5,
            area.top() + area.height() * 0.5
        ),
        [0, 255, 0, 255]
    );
    Ok(())
}

#[test]
fn typed_category_projection_preserves_raw_keys_series_and_recipe() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::DataCoordinate,
        data::{KeyValues, RawKey, RawKeyValues},
        layout::{Anchor, PanelPath, PlacePoint},
        plots::BarInput,
        recipe::{Bindings, Recipe},
        CategoryValues,
    };

    let green = image(6, 6, [0, 255, 0, 255]);
    let keys = [
        RawKey::from(true),
        RawKey::from(1),
        RawKey::from("1"),
        RawKey::from((true, 1)),
    ];
    let categories = CategoryValues::new("cat", ["a", "b", "c", "d"])?
        .with_key_values(KeyValues::Raw(RawKeyValues::new("cat", keys.clone())?))?;
    let series = CategoryValues::new("series", ["s1", "s2", "s1", "s2"])?.with_key_values(
        KeyValues::Raw(RawKeyValues::new(
            "series",
            [
                RawKey::from(false),
                RawKey::from(2),
                RawKey::from(false),
                RawKey::from(2),
            ],
        )?),
    )?;
    let frame = Plot::bar(
        categories,
        BarInput::estimates(NumericValues::new("v", [2., 3., 4., 5.])),
    )
    .series(series)
    .y_limits(0., 6.)
    .size(480, 300)
    .render_for_picking()?;
    let output = frame.output();
    let area = output
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let root = PanelPath::root();
    let project = |coordinate: DataCoordinate| frame.project_in(&root, (coordinate, 3.));
    let number = project(DataCoordinate::key(keys[1].clone()))?.expect("integer key");
    let string = project(DataCoordinate::key(keys[2].clone()))?.expect("string key");
    assert!((number.0 - (area.left() + area.width() * 0.375)).abs() < 1.0);
    assert!((string.0 - (area.left() + area.width() * 0.625)).abs() < 1.0);
    let first = project(DataCoordinate::key_series(
        keys[0].clone(),
        RawKey::from(false),
    ))?
    .expect("first series");
    let second = project(DataCoordinate::key_series(keys[0].clone(), RawKey::from(2)))?
        .expect("second series");
    let slot_centre = area.left() + area.width() * 0.125;
    assert!(first.0 < slot_centre && slot_centre < second.0);
    let tuple = DataCoordinate::key_series(keys[3].clone(), RawKey::from(false));
    let expected = project(tuple.clone())?.expect("tuple series");
    let placement =
        Placement::at(&green, PlacePoint::project((tuple, 3.))?)?.anchor(Anchor::Center);
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("tuple.toml");
    placement.get_recipe()?.write(&path)?;
    let rebuilt = Recipe::read(&path)?
        .placements_with(&Bindings::new().bind("placement_0_asset", &green)?)?;
    let pixels = output.compose(rebuilt)?.pixels()?;
    assert_eq!(sample(&pixels, expected.0, expected.1), [0, 255, 0, 255]);
    let absent = PlacePoint::project((DataCoordinate::category("a"), 3.))?;
    assert!(output.compose([Placement::at(&green, absent)?]).is_err());
    Ok(())
}

#[test]
fn bare_segment_composes_in_local_space_without_data_binding_misclassification(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        style::{LineCap, Stroke},
        Color, Element,
    };

    let red = Color::rgb(255, 0, 0);
    let seg = Element::segment(-5., 0., 15., 0.)?.stroke(Stroke::new(red, 2.)?.cap(LineCap::Butt));
    let out = image(70, 40, [255; 4]).compose([Placement::at(seg, (5., 5.))?])?;
    let pixels = out.pixels()?;
    assert_eq!(sample(&pixels, 5.5, 5.5), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 24.5, 6.5), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 4.5, 5.5), [255, 255, 255, 255]);
    assert_eq!(sample(&pixels, 25.5, 5.5), [255, 255, 255, 255]);
    assert_eq!(sample(&pixels, 15.0, 7.5), [255, 255, 255, 255]);
    Ok(())
}

#[test]
fn mixed_text_projection_lands_recipe_output_without_perpendicular_callback(
) -> lichtung_plot::Result<()> {
    let callback_calls = Arc::new(AtomicUsize::new(0));
    let y_callback_calls = Arc::clone(&callback_calls);
    let output = Plot::scatter(
        NumericValues::new("x", [1., 100.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_limits(1., 100.)
    .y_limits(0., 10.)
    .x_scale(AxisScale::Log10)
    .y_scale(AxisScale::function(
        move |value| {
            y_callback_calls.fetch_add(1, Ordering::SeqCst);
            Ok(value)
        },
        Ok,
    ))
    .size(360, 220)
    .render()?;
    callback_calls.store(0, Ordering::SeqCst);

    let green = image(6, 6, [0, 255, 0, 255]);
    let position = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(10.)?),
        TextCoordinate::data_area_fraction(0.75)?,
    );
    let placement = Placement::at(&green, PlacePoint::project(position)?)?.anchor(Anchor::Center);
    let items = placement
        .get_recipe()?
        .placements_with(&Bindings::new().bind("placement_0_asset", &green)?)?;
    let pixels = output.compose(items)?.pixels()?;
    let area = output
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert_eq!(
        sample(
            &pixels,
            area.left() + area.width() * 0.5,
            area.top() + area.height() * 0.25,
        ),
        [0, 255, 0, 255]
    );
    assert_eq!(callback_calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn compose_shares_legend_build_once_across_sources_and_operations() -> lichtung_plot::Result<()> {
    use lichtung_plot::composition::compose;
    use lichtung_plot::guides::{LegendEntry, LegendGroup, LegendSymbol};
    use lichtung_plot::style::Paint;
    use lichtung_plot::{Color, Element};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let symbol = LegendSymbol::build(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Element::rect(-4., -3., 8., 6.)?.fill(Paint::solid(Color::rgb(20, 40, 60))))
    });
    let child = Canvas::grid(1, 1)?.size(250, 130).panel(
        0,
        0,
        LegendGroup::entries([LegendEntry::new("sample", symbol)])?,
    )?;
    let out = compose(
        child.clone(),
        [
            Placement::at(&child, (90., 30.))?,
            Placement::at(child.clone(), (100., 70.))?,
        ],
    )?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let svg = out.encode(Format::svg().preserve_text(true))?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        String::from_utf8_lossy(&svg)
            .matches(">sample</text>")
            .count(),
        3
    );
    compose(child, [])?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn joint_coordinates_reject_single_scientific_axis_mixed_with_fraction() -> lichtung_plot::Result<()>
{
    let green = image(6, 6, [0, 255, 0, 255]);
    let output = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_limits(0., 10.)
    .y_limits(0., 10.)
    .coordinates(Coordinates::affine([[1., 0.5], [0., 1.]], [0., 0.], None)?)
    .size(300, 240)
    .render()?;
    let position = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(5.)?),
        TextCoordinate::data_area_fraction(0.5)?,
    );
    assert!(matches!(
        output.compose([Placement::at(&green, PlacePoint::project(position)?)?]),
        Err(lichtung_plot::Error::Data(_))
    ));
    let layer = lichtung_plot::Layer::new([lichtung_plot::Element::point()])
        .x(NumericValues::new("x", [1., 7.]))?
        .y(NumericValues::new("y", [1., 7.]))?
        .x_axis(lichtung_plot::coordinates::AxisRef::X)?;
    let error = output
        .compose([Placement::at(layer, (0., 0.))?])
        .unwrap_err();
    assert!(error.to_string().contains("non-separable"), "{error}");
    Ok(())
}

#[test]
fn projected_secondary_prevalidates_and_rejects_fraction_axes() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{
            AxisRef as A, AxisSide as S, DataCoordinate as D, SecondaryAxis as SA,
            UnitTransform as U,
        },
        layout::PlacePoint as P,
        text::{TextCoordinate as TC, TextPosition as TP},
    };
    let green = image(6, 6, [0, 255, 0, 255]);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&calls);
    let u = U::function(
        |x| Ok(3. * x + 7.),
        move |q| {
            log.lock().unwrap().push(q);
            Ok((q - 7.) / 3.)
        },
    );
    let n = |name| NumericValues::new(name, [1., 9.]);
    let sx = SA::converted(S::Top, u)?;
    let sy = SA::independent(S::Right)
        .limits(1., 100.)?
        .scale(AxisScale::Log10)?;
    let out = Plot::scatter(n("x"), n("y"))
        .x_limits(1., 11.)
        .y_limits(1., 10.)
        .secondary_axis(sx)?
        .secondary_axis(sy)?
        .size(320, 220)
        .render()?;
    let (top, right) = (A::secondary(S::Top, 0), A::secondary(S::Right, 0));
    let mixed = TP::new(TC::data_area_fraction(0.3)?, TC::data(D::numeric(1.)?));
    let miss = A::secondary(S::Top, 222);
    assert!(P::project(mixed)?.x_axis(miss).is_err());
    let pure = TP::new(TC::figure_fraction(0.2)?, TC::figure_fraction(0.3)?);
    assert!(P::project(pure.clone())?.x_axis(top.clone()).is_err());
    let pure_pin = P::project(pure)?;
    assert!(out.compose([Placement::at(&green, pure_pin)?]).is_ok());
    calls.lock().unwrap().clear();
    let bad = P::project((19., -1.))?;
    let bad = bad.x_axis(top.clone())?.y_axis(right.clone())?;
    assert!(out.compose([Placement::at(&green, bad)?]).is_err());
    assert!(calls.lock().unwrap().is_empty());
    let ok = P::project((19., 2.))?.x_axis(top)?.y_axis(right)?;
    assert!(out.compose([Placement::at(&green, ok)?]).is_ok());
    assert_eq!(*calls.lock().unwrap(), vec![19.]);
    Ok(())
}

#[test]
fn projected_temporal_secondary_is_exact_after_reverse() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisRef as A, AxisSide as S},
        data::{Date, LocalTimestamp, TimeValues, TimeZone},
        elements::Overlay,
    };
    let green = image(6, 6, [0, 255, 0, 255]);
    let zone = TimeZone::iana("America/New_York")?;
    let day = Date::new(2024, 11, 3)?;
    let at = |ns| zone.resolve_local(LocalTimestamp::new(day, 1, 30, 0, ns)?, Some(0));
    let (start, mid, end) = (at(0)?, at(13)?, at(100)?);
    let tv = TimeValues::new("t", [start.clone(), end.clone()])?;
    let clock = Plot::line(tv, NumericValues::new("v", [0., 1.]));
    let clock = clock.x_limits(start, end).x_reversed(true);
    let n = |name| NumericValues::new(name, [0., 10.]);
    let mut plot = Plot::scatter(n("x"), n("y"));
    plot = plot.x_limits(0., 10.).y_limits(0., 10.);
    let out = plot
        .overlay_with(clock, Overlay::default().x_axis(S::Top))?
        .size(640, 420)
        .render()?;
    let report = out.layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let pin = PlacePoint::project((mid, 5.))?.x_axis(A::secondary(S::Top, 0))?;
    let comp = out.compose([Placement::at(&green, pin)?.anchor(Anchor::Center)])?;
    let pixels = comp.pixels()?;
    let px = area.left() + area.width() * (1. - 13. / 100.);
    let py = area.top() + area.height() * 0.5;
    assert_eq!(sample(&pixels, px, py), [0, 255, 0, 255]);
    Ok(())
}

#[test]
fn external_projection_validates_deep_authored_groups_iteratively() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Layer, scales::ColorChannel, Color, Element};

    let supplier = Plot::scatter(
        NumericValues::new("x", [0., 2.]),
        NumericValues::new("y", [0., 2.]),
    )
    .x_limits(0., 2.)
    .y_limits(0., 2.)
    .size(200, 160)
    .render()?;
    let mut nested = Element::point();
    for _ in 0..2048 {
        nested = Element::group([nested]);
    }
    let layer = Layer::new([nested])
        .x(NumericValues::new("x", [1.]))?
        .y(NumericValues::new("y", [1.]))?
        .point_color(ColorChannel::fixed(Color::rgb(255, 0, 0)))?;
    let placement = Placement::boxed(layer, (0., 0., 40., 30.))?
        .projection_from((&supplier, PanelPath::root()))
        .fit(ObjectFit::Fill);
    let base = image(40, 30, [0, 255, 0, 255]);
    let pixels = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || -> lichtung_plot::Result<_> { base.compose([placement])?.pixels() })
        .unwrap()
        .join()
        .unwrap()?;
    assert_eq!(sample(&pixels, 20., 15.), [255, 0, 0, 255]);
    Ok(())
}

#[test]
fn plot_floating_component_uses_plot_area_projection_and_component_readback(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisScale,
        layout::{BoxTarget, PlacePoint},
        Element,
    };

    let plot = Plot::scatter(
        NumericValues::new("x", [20., 80., 40.]),
        NumericValues::new("y", [0., 4., 1.]),
    )
    .x_scale(AxisScale::Log10)
    .x_limits(20., 80.)
    .y_limits(0., 4.)
    .size(300, 200);
    let green = image(20, 10, [0, 255, 0, 255]);
    let red = image(6, 6, [255, 0, 0, 255]);
    let placed = Placement::boxed(&green, (10., 10., 20., 10.))?
        .fit(ObjectFit::Fill)
        .image_rendering(ImageRendering::CrispEdges);
    let projected = Placement::at(&red, PlacePoint::project((40., 1.))?)?.anchor(Anchor::Center);
    let plot = plot.component(placed)?.component(projected)?;
    let components = plot.get_components();
    assert_eq!(components.len(), 2);
    assert!(components.get(0).unwrap().get_placement().is_some());
    assert!(components.get(1).unwrap().get_placement().is_some());
    let pick = plot.render_for_picking()?;
    let out = pick.output();
    let report = out.layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let pixels = out.pixels()?;
    assert_eq!(
        sample(&pixels, area.left() + 15., area.top() + 15.),
        [0, 255, 0, 255]
    );
    let center = (
        area.left() + area.width() * 0.5,
        area.top() + area.height() * 0.75,
    );
    assert_eq!(sample(&pixels, center.0, center.1), [255, 0, 0, 255]);
    assert!(pick.hit_test(center)?.is_empty());
    let reattached = plot.clone().component(components.get(0).unwrap())?;
    let again = reattached.render()?.pixels()?;
    assert_eq!(
        sample(&again, area.left() + 15., area.top() + 15.),
        [0, 255, 0, 255]
    );

    let element = Element::rect(0., 0., 5., 7.)?;
    let slot = RectRef::slot(0, 1);
    for rejected in [
        Placement::in_slot(&element, 0, 1)?,
        Placement::at(&element, PlacePoint::on(slot.clone(), Anchor::Center))?,
        Placement::at(&element, PlacePoint::axes(slot.x(0.5)?, 36.)?)?,
        Placement::boxed(
            &element,
            BoxTarget::corners(
                PlacePoint::xy(1., 1.)?,
                PlacePoint::axes(290., slot.y(0.7)?)?,
            ),
        )?,
    ] {
        assert!(plot.clone().component(rejected).is_err());
    }

    Ok(())
}

#[test]
fn plot_floating_native_children_release_and_report_stack_exhaustion() -> lichtung_plot::Result<()>
{
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| -> lichtung_plot::Result<()> {
            let base = Plot::scatter(
                NumericValues::new("x", [1., 2.]),
                NumericValues::new("y", [0., 1.]),
            )
            .size(860, 650);
            let mut tree = base.clone();
            for _ in 0..4000 {
                tree = base
                    .clone()
                    .component(Placement::boxed(tree, (0., 0., 740., 510.))?)?;
            }
            drop(tree);
            let mut tree = base.clone();
            for _ in 0..48 {
                tree = base
                    .clone()
                    .component(Placement::boxed(tree, (0., 0., 740., 510.))?)?;
            }
            let error = tree.render().unwrap_err();
            assert!(error.to_string().contains("thread stack"), "{error}");
            drop(tree);
            base.preflight()?;
            Ok(())
        })
        .unwrap()
        .join()
        .unwrap()?;
    Ok(())
}

#[test]
fn plot_floating_projection_distinguishes_host_from_named_local_supplier(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Axis,
        elements::{ElementQuery, LayerSlot},
        scales::ColorChannel,
        Color,
    };
    let base = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_limits(0., 10.)
    .y_limits(0., 10.);
    let mark = Plot::scatter(NumericValues::new("x", [2.]), NumericValues::new("y", [5.]))
        .point_color(ColorChannel::fixed(Color::rgb(253, 7, 111)));
    let layer =
        mark.read_element(&mark.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    let host = base
        .clone()
        .component(Axis::top((0., 100.))?)?
        .component(
            Placement::boxed(&layer, RectRef::plot_area(PanelPath::root()))?
                .projection_from(PanelPath::from("supplier"))
                .fit(ObjectFit::Fill),
        )?
        .component(
            Placement::at(
                image(8, 8, [7, 111, 253, 255]),
                PlacePoint::project((2., 5.))?,
            )?
            .anchor(Anchor::Center),
        )?;
    let mounted = |reversed| -> lichtung_plot::Result<_> {
        Canvas::grid(1, 2)?
            .panel(0, 0, &host)?
            .panel(0, 1, base.clone().x_reversed(reversed))?
            .name_panel(0, 1, "supplier")
    };
    let page = Canvas::grid(2, 1)?
        .size(1350, 900)
        .panel(0, 0, mounted(true)?)?
        .name_panel(0, 0, "supplier")?
        .panel(1, 0, mounted(false)?)?;
    let frame = page.render_for_picking()?;
    let pixels = frame.output().pixels()?;
    for row in 0..2 {
        let panel = PanelPath::root().panel(row, 0).panel(0, 0);
        let host_point = frame.project_in(&panel, (2., 5.))?.unwrap();
        assert_eq!(
            sample(&pixels, host_point.0, host_point.1),
            [7, 111, 253, 255]
        );
        let mirror = frame.project_in(&panel, (8., 5.))?.unwrap();
        assert_eq!(color_near(&pixels, mirror, [253, 7, 111, 255]), row == 0);
    }
    Ok(())
}

#[test]
fn pixel_extent_trains_with_or_without_a_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::PixelData, Element, Layer};

    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let field =
        PixelData::rgba8(2, 2, [red, red, blue, [0; 4]].concat())?.extent(11., 17., -2., 6.)?;
    let mark = Element::image(field);
    let frame = (10., 10., 32., 16.);
    let grid = Canvas::grid(1, 1)?
        .size(420, 200)
        .panel(0, 0, &mark)?
        .render()?;
    assert_eq!(sample(&grid.pixels()?, 55., 145.), blue);
    let placed = Canvas::free()
        .size(420, 200)
        .panel_placement((
            "field",
            Placement::boxed(Layer::new([mark.clone()]), frame)?,
        ))?
        .render_for_picking()?;
    let paper = [17, 119, 65, 255];
    let copy = image(420, 200, paper).compose([Placement::boxed(mark, frame)?])?;
    let composite = copy.pixels()?;
    assert_eq!(sample(&composite, 38., 22.), paper);
    let rect = placed
        .output()
        .layout_report()?
        .rect(&RectRef::panel("field"))?;
    let (x, y) = (rect.left(), rect.top());
    for (pixels, left, top) in [(placed.output().pixels()?, x, y), (composite, 10., 10.)] {
        assert_eq!(sample(&pixels, left + 2., top + 4.), red);
        assert_eq!(sample(&pixels, left + 2., top + 12.), blue);
    }
    assert!(!placed.hit_test((x + 2., y + 12.))?.is_empty());
    assert!(placed.hit_test((x + 28., y + 12.))?.is_empty());
    Ok(())
}

#[test]
fn bound_layer_trains_in_its_allocation_unless_object_fit_is_explicit() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::AxisRef,
        elements::{CustomElementCallback, CustomElementScope},
        output::PixelBuffer,
        scales::ColorChannel,
        Color, Drawing, Element, Layer,
    };

    let layer = Layer::new([Element::point().point_radius(6.)?])
        .x(CategoryValues::new("sex", ["male", "female", "female"])?)?
        .y(NumericValues::new("length", [39.1, 39.5, 40.3]))?
        .point_color(ColorChannel::fixed(Color::rgb(246, 27, 190)))?;
    let plot = Plot::scatter(
        NumericValues::new("time", [0., 1.]),
        NumericValues::new("amount", [2., 3.]),
    )
    .size(640, 420);
    let base = plot.render()?;
    let frame = (36., 32., 346., 164.);
    let pin = Placement::boxed(&layer, frame)?;
    let drawing = Drawing::new().add(layer.clone())?;
    let allocated = drawing.clone().size(346, 164).render()?;
    let natural = drawing.render()?;
    let markers = |pixels: PixelBuffer| {
        pixels
            .as_bytes()
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, p)| (p[..3] == [246, 27, 190]).then_some(i))
            .collect::<Vec<_>>()
    };
    let placed =
        |item| -> lichtung_plot::Result<_> { Ok(markers(base.compose([item])?.pixels()?)) };
    let expected = placed(Placement::boxed(&allocated, frame)?)?;
    assert!(!expected.is_empty());
    assert_eq!(placed(pin.clone())?, expected);
    assert_eq!(
        placed(Placement::at(&layer, (36., 32.))?.size(346., 164.))?,
        expected
    );
    let fitted = placed(Placement::boxed(&natural, frame)?.fit(ObjectFit::Fill))?;
    assert_ne!(fitted, expected);
    assert_eq!(placed(pin.clone().fit(ObjectFit::Fill))?, fitted);

    // Changing only the renderer must not switch from the layer's domain to the base's.
    let numeric = layer.clone().x(NumericValues::new("x", [10., 50., 90.]))?;
    let points = placed(Placement::boxed(&numeric, frame)?)?;
    assert!(!points.is_empty());
    let rows = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&rows);
    let custom = numeric.set_elements([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |ctx| {
            seen.lock().unwrap().push(ctx.source_rows[0]);
            Ok(vec![Element::point_at(
                ctx.x[0].unwrap(),
                ctx.y[0].unwrap(),
            )?
            .point_radius(6.)?])
        }),
    )])?;
    assert_eq!(placed(Placement::boxed(custom, frame)?)?, points);
    assert_eq!(*rows.lock().unwrap(), [0, 1, 2]);

    // The numeric supplier is incompatible only when the author selects it.
    for borrowed in [
        pin.clone().projection_from(PanelPath::root()),
        pin.clone().x_axis(AxisRef::X)?,
        pin.clone().projection_from((&base, PanelPath::root())),
    ] {
        let err = placed(borrowed).unwrap_err();
        assert!(err.to_string().contains("categorical"), "{err}");
    }
    let floated = plot.component(pin)?.render()?;
    assert!(!markers(floated.pixels()?).is_empty());
    assert_eq!(
        floated
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?,
        base.layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?
    );
    Ok(())
}

#[test]
fn excluded_reference_line_requires_a_unique_panel_or_explicit_supplier(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{coordinates::Transform2D, elements::GuideRangeEffect, Element};

    let line = Element::line_xy([15., 15.], [0., 1.])?
        .transform(Transform2D::blend(
            Transform2D::data(),
            Transform2D::panel(),
        )?)
        .range_effect(GuideRangeEffect::Exclude);
    let pin = Placement::boxed(line, (0., 0., 200., 140.))?;
    let flat = image(200, 140, [255; 4]);
    assert!(flat
        .compose([pin.clone()])
        .unwrap_err()
        .to_string()
        .contains("projection_from"));
    let plot = Plot::scatter(
        NumericValues::new("x", [10., 20.]),
        NumericValues::new("y", [1., 2.]),
    );
    let base = Canvas::grid(1, 2)?
        .size(960, 480)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?
        .render()?;
    assert!(base
        .compose([pin.clone()])
        .unwrap_err()
        .to_string()
        .contains("projection_from"));
    base.compose([pin.clone().projection_from(PanelPath::root().panel(0, 1))])?;
    plot.render()?.compose([pin])?;
    Ok(())
}

#[test]
fn composition_picks_follow_closed_cuts_and_the_expanded_base_origin() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        composition::CompositionPlan, coordinates::Inverse2D, data::SourceRows, Color, Element,
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [0.5, 1., 1.5]),
        NumericValues::new("y", [0.5, 1., 1.5]),
    )
    .source_rows(SourceRows::new([71, 904, 3])?)
    .x_limits(0., 2.)
    .y_limits(0., 2.)
    .size(600, 420)
    .point_alpha(1.)?;
    let base = plot.render()?;
    let report = base.layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let x = area.left() + area.width() / 2.;
    let y = area.top() + area.height() / 2.;
    let gap = report
        .boundaries()
        .iter()
        .find(|gap| {
            gap.ahead()
                .is_some_and(|batch| matches!(batch.role(), PaintRole::Primary | PaintRole::Body))
        })
        .unwrap();
    let child = Canvas::grid(1, 1)?.panel(0, 0, &plot)?.size(600, 420);
    let plan = CompositionPlan::new(
        &plot,
        [Placement::boxed(&child, (0., 0., 600., 420.))?.at_boundary(gap.clone())],
    )?
    .then_with_options(
        [Placement::at(image(5, 5, [255; 4]), (-20., -10.))?],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    let frame = plan.render_for_picking()?;
    let center = frame.project((1., 1.))?.unwrap();
    assert_eq!(center, (x + 20., y + 10.));
    let hits = frame.hit_test(center)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].placement_index(), None);
    assert_eq!(hits[0].source_rows().unwrap().as_slice(), [904]);
    assert!(
        matches!(frame.unproject(center)?,Inverse2D::Unique(p) if Some(&p)==hits[0].data_position())
    );
    let placed = frame
        .elements()
        .iter()
        .find(|el| {
            el.placement_index() == Some(0)
                && el
                    .source_rows()
                    .is_some_and(|rows| rows.as_slice() == [904])
        })
        .unwrap();
    assert_eq!(placed.panel(), &PanelPath::root().panel(0, 0));
    assert_eq!(placed.frame_id(), frame.frame_id());
    assert!(placed.draw_order() < hits[0].element().unwrap().draw_order());

    // At the same cut in a sealed base, the front ranges still occlude
    // the insertion but cannot supply the old observation as a hit.
    let patch = Element::rect(0., 0., 40., 20.)?
        .fill_paint(Color::rgb(5, 10, 15))
        .no_stroke();
    let sealed = CompositionPlan::new(
        &base,
        [Placement::at(patch, (x - 20., y - 10.))?.at_boundary(gap.clone())],
    )?
    .render_for_picking()?;
    assert!(sealed.hit_test((x, y))?.is_empty());
    assert_eq!(sealed.hit_test((x + 15., y))?[0].placement_index(), Some(0));
    Ok(())
}

#[test]
fn composition_picks_use_the_selected_emission_for_each_projected_row() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        composition::CompositionPlan,
        data::SourceRows,
        elements::{CustomElementCallback, CustomElementScope, LayerSlot, Path2D},
        Color, Element, Layer,
    };
    let base = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .render()?;
    let donor = Plot::scatter(
        NumericValues::new("x", [0.25]),
        NumericValues::new("y", [0.5]),
    )
    .source_rows(SourceRows::new([29])?);
    let primary = donor.read_element(&donor.element_ref(LayerSlot::Primary)?)?;
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let rows = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |ctx| {
            seen.fetch_add(1, Ordering::Relaxed);
            Ok(vec![Element::point_at(
                ctx.x[0].unwrap(),
                ctx.y[0].unwrap(),
            )?
            .point_radius(6.)?])
        }),
    )])
    .x(NumericValues::new("x", [0.75]))?
    .y(NumericValues::new("y", [0.5]))?
    .source_rows(SourceRows::new([432])?)?;
    let target = RectRef::plot_area(PanelPath::root());
    let veil = Element::path(Path2D::rect(-2., -3., 10., 10.)?)
        .fill_paint(Color::rgb(255, 0, 0))
        .no_stroke();
    let plan = CompositionPlan::new(
        &base,
        [
            Placement::boxed(primary, target.clone())?.projection_from(PanelPath::root()),
            Placement::boxed(rows, target.clone())?.projection_from(PanelPath::root()),
        ],
    )?
    .then([
        Placement::boxed(Element::group([veil.clone(), veil]).opacity(0.5)?, target)?
            .fit(ObjectFit::Fill),
    ])?;
    let frame = plan.render_for_picking()?;
    for (x, row, index) in [(0.25, 29, 0), (0.75, 432, 1)] {
        let hits = frame.hit_test(frame.project((x, 0.5))?.unwrap())?;
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].placement_index(), Some(2));
        assert!(hits[0].source_rows().is_none());
        assert_eq!(hits[1].placement_index(), Some(index));
        assert_eq!(hits[1].source_rows().unwrap().as_slice(), [row]);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        frame.output().encode(Format::svg())?,
        plan.compose()?.output().encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn frozen_member_instances_keep_their_capture_and_original_clip() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::CompositionPlan,
        data::SourceRows,
        elements::{ElementQuery, ElementRole, LayerSlot},
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [1., 1.]),
    )
    .source_rows(SourceRows::new([8, 904])?)
    .point_alpha(1.)?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let points = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    let base = plot.render()?;
    let marks = base.drawn_element(&points)?;
    let row = points.row_id(904);
    let plan = CompositionPlan::new(&base, [Placement::at(&row, (-5., 0.))?.size(10., 10.)])?
        .then_with_options(
            [Placement::at(&marks, (-10., 20.))?.size(80., 12.)],
            ComposeOptions {
                expand_canvas: true,
            },
        )?;
    let frame = plan.render_for_picking()?;
    assert!(frame.hit_test((8., 5.))?.is_empty());
    let hits = frame.hit_test((12., 5.))?;
    assert_eq!(hits.len(), 1);
    let el = hits[0].element().unwrap();
    assert_eq!(el.reference(), Some(&row));
    assert_eq!(el.source_rows().unwrap().as_slice(), [904]);
    assert_eq!(el.placement_index(), Some(0));
    assert!((el.visible_bounds().unwrap().left() - 10.).abs() < 1e-9);
    let members: Vec<_> = frame
        .elements()
        .iter()
        .filter(|el| el.placement_index() == Some(1))
        .map(|el| el.source_rows().unwrap().as_slice()[0])
        .collect();
    assert_eq!(members, [8, 904]);
    assert_eq!(frame.elements().len(), 3);
    Ok(())
}

#[test]
fn sealed_layers_only_occlude_where_their_alpha_survives() -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::CompositionPlan, elements::Path2D, Color, Element};
    let transparent = image(100, 60, [0; 4]);
    let mask = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="60">
            <path fill-rule="evenodd" d="M0 0H100V60H0Z M20 10H80V50H20Z"/>
        </svg>"#,
    )?;
    let sealed = CompositionPlan::new(&transparent, [Placement::at(mask, (0., 0.))?])?.compose()?;
    let rect = Element::path(Path2D::rect(-20., -5., 100., 60.)?)
        .fill_paint(Color::rgb(1, 2, 3))
        .no_stroke();
    let plan = CompositionPlan::new(
        &transparent,
        [
            Placement::at(&rect, (130., 0.))?,
            Placement::at(&rect, (0., 0.))?,
            Placement::at(&sealed, (0., 0.))?,
        ],
    )?
    .then([Placement::at(image(10, 10, [255; 4]), (45., 25.))?])?;
    let frame = plan.render_for_picking()?;
    assert_eq!(frame.elements().len(), 2);
    let clipped = &frame.elements()[0];
    assert_eq!(clipped.placement_index(), Some(0));
    assert!((clipped.ink_bounds().unwrap().left() - 130.).abs() < 1e-9);
    assert!(clipped.visible_bounds().is_none());
    for (x, visible) in [(10., false), (35., true), (50., false), (65., true)] {
        let hits = frame.hit_test((x, 30.))?;
        assert_eq!(hits.len(), usize::from(visible));
        if visible {
            assert_eq!(hits[0].placement_index(), Some(1));
        }
    }
    Ok(())
}

#[test]
fn clipped_stroke_reports_the_surviving_edge_after_stretch() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::CompositionPlan, layout::Rect, style::Stroke, Color, Element,
    };

    let line = Element::segment(10., 10., 40., 50.)?
        .stroke(Stroke::new(Color::rgb(220, 20, 10), 10.)?)
        .viewport(Rect::new(0., 0., 60., 60.)?);
    let pin = Placement::boxed(line, (-100., 45., 300., 120.))?.fit(ObjectFit::Fill);
    let frame = CompositionPlan::new(image(200, 180, [0; 4]), [pin])?.render_for_picking()?;
    let mark = &frame.elements()[0];
    // The pen extends by (4, 3) locally. At the page cut x=0, the
    // upper edge crosses (20, 15) in the source viewport.
    assert_eq!(mark.ink_bounds(), Some(Rect::new(-70., 59., 190., 92.)?));
    let visible = mark.visible_bounds().unwrap();
    assert!((visible.top() - 75.).abs() < 1e-9);
    assert!((visible.height() - 76.).abs() < 1e-9);
    Ok(())
}

#[test]
fn stretched_path_hit_radius_uses_the_page_normal() -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::CompositionPlan, elements::Path2D, Color, Drawing, Element};
    let triangle = Path2D::from_points([(0., 0.), (40., 0.), (40., 40.)], true)?;
    let shape = Element::path(triangle)
        .fill_paint(Color::rgb(20, 30, 40))
        .no_stroke();
    let pin = Placement::boxed(shape, (80., 80., 400., 40.))?.fit(ObjectFit::Fill);
    for frame in [
        Canvas::free()
            .size(640, 300)
            .panel_placement(pin.clone())?
            .render_for_picking()?,
        CompositionPlan::new(Drawing::new().size(640, 300), [pin])?.render_for_picking()?,
    ] {
        let b = frame.elements()[0].ink_bounds().unwrap();
        let (x, y) = (b.left() + 200., b.top() + 20.);
        // The diagonal's outward normal has a 1:10 component ratio after Fill.
        let step = 9.98 / 101_f64.sqrt();
        let point = (x - step, y + 10. * step);
        assert!(frame.hit_test_with_radius(point, 9.96)?.is_empty());
        assert_eq!(frame.hit_test_with_radius(point, 10.)?.len(), 1);
    }
    Ok(())
}

#[test]
fn guide_declarations_keep_identity_ink_and_receiver_axes() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementEdit, ElementQuery, ElementRole, GuideSpec};
    let spec = GuideSpec::vertical(3.)
        .pattern(lichtung_plot::style::LinePattern::Solid)
        .width(4.)?;
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 5.]),
        NumericValues::new("y", [0., 2.]),
    )
    .guide(spec.clone())
    .guide_x_band(2., 4.)?;
    let roots = plot.elements(ElementQuery::root())?;
    let line =
        plot.element_ref(ElementQuery::children(&roots[2]).role(ElementRole::ReferenceLine))?;
    let snapshot = plot.read_element(&line)?;
    let el = snapshot.get_element().unwrap();
    assert!(el.data_roles().is_empty());
    let tf = el.get_transform().unwrap();
    assert!(tf.uses_data_x() && !tf.uses_data_y());

    // A later band still paints behind the reference line.
    let frame = plot.render_for_picking()?;
    let hits = frame.hit_test(frame.project((3., 1.))?.unwrap())?;
    assert_eq!(hits[0].element().unwrap().reference(), Some(&line));
    let edited = plot.edit_elements([line.clone()], [ElementEdit::line_width(9.)?])?;
    let updated = edited.read_element(&line)?;
    assert_eq!(
        updated.get_element().unwrap().get_guide(),
        Some(&spec.clone().width(9.)?)
    );
    assert_eq!(el.get_guide(), Some(&spec));
    let receiver = Plot::drawing().x_limits(1., 9.).add(snapshot)?;
    assert!(!receiver.render_for_picking()?.elements().is_empty());
    Ok(())
}

#[test]
fn guide_ranges_visibility_and_facet_keys_survive_reuse() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{KeyValues, RawKey, RawKeyValues},
        elements::{ElementEdit, ElementQuery, ElementRole, GuideRangeEffect, GuideSpec},
        layout::{FacetScales, FacetSpec},
    };
    let panels = |a: RawKey, b: RawKey| -> lichtung_plot::Result<_> {
        let keys = RawKeyValues::new("site", [a.clone(), a, b.clone(), b])?;
        let sites = CategoryValues::new("site", ["left", "left", "right", "right"])?
            .with_key_values(KeyValues::Raw(keys))?;
        Ok(Plot::scatter(
            NumericValues::new("x", [0., 1., 0., 1.]),
            NumericValues::new("y", [0., 1., 0., 1.]),
        )
        .facet(FacetSpec::column(sites).scales(FacetScales::FreeY)))
    };
    let band = GuideSpec::y_band(20., 40.)?
        .facet(1)
        .range_effect(GuideRangeEffect::Include);
    let source = panels(1.into(), "1".into())?.guide(band);
    let root = &source.elements(ElementQuery::root())?[1];
    let leaf = source.element_ref(ElementQuery::children(root))?;
    let copy = panels("1".into(), 1.into())?.add(source.read_element(&leaf)?)?;
    let frame = copy.render_for_picking()?;
    let mut bands = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::ReferenceBand);
    let site = PanelPath::root().facet(RawKey::from(1));
    assert_eq!(bands.next().unwrap().panel(), &site);
    assert!(bands.next().is_none());
    let y = frame.project_in(&site, (0.5, 1.))?.unwrap().1;
    let other = PanelPath::root().facet(RawKey::from("1"));
    assert!(frame.project_in(&other, (0.5, 1.))?.unwrap().1 < y);
    let owner = &copy.elements(ElementQuery::root())?[1];
    let mounted = copy.element_ref(ElementQuery::children(owner))?;
    let hidden = copy
        .edit_elements([mounted], [ElementEdit::visible(false)])?
        .render_for_picking()?;
    assert!(hidden.project_in(&site, (0.5, 1.))?.unwrap().1 < y);
    Ok(())
}

#[test]
fn guide_paths_are_consumed_before_retargeting_a_selected_source() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementRole, GuideSpec, Overlay, ViewTarget},
        layout::{FacetSpec, PanelPath},
    };
    let host = Plot::scatter(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [0., 1., 0., 1.]),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["A", "A", "B", "B"],
    )?));
    let a = PanelPath::root().facet("A");
    let b = PanelPath::root().facet("B");
    let source = host
        .clone()
        .guide(GuideSpec::horizontal(0.5).target(ViewTarget::members([b.clone(), a.clone()])?))
        .guide(GuideSpec::vertical(0.25).facet("A"));
    let plot = host
        .overlay_with(source, Overlay::facet("A").source_view("B"))?
        .size(940, 440);
    let frame = plot.render_for_picking()?;
    let mut lines = frame
        .elements()
        .iter()
        .filter(|m| m.role() == ElementRole::ReferenceLine);
    assert_eq!(lines.next().unwrap().panel(), &a);
    assert!(lines.next().is_none());
    Ok(())
}

#[test]
fn guide_remount_distinguishes_one_tuple_from_a_grid_pair() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{KeyValues, RawKeyValues},
        elements::{ElementQuery, GuideSpec},
        layout::{FacetCell, FacetSpec},
    };
    let pair = ("N", "all");
    let base = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    );
    let sites = CategoryValues::new("site", ["a", "a"])?.with_key_values(KeyValues::Raw(
        RawKeyValues::new("site", [pair.into(), pair.into()])?,
    ))?;
    let line = GuideSpec::horizontal(0.5);
    let single = base
        .clone()
        .facet(FacetSpec::column(sites))
        .guide(line.clone().facet(FacetCell::single(pair)));
    let grid = base
        .facet(FacetSpec::grid(
            CategoryValues::new("row", ["N"; 2])?,
            CategoryValues::new("col", ["all"; 2])?,
        )?)
        .guide(line.facet(pair));
    for (source, receiver) in [(&single, &grid), (&grid, &single)] {
        let root = &source.elements(ElementQuery::root())?[1];
        let leaf = source.element_ref(ElementQuery::children(root))?;
        let remounted = receiver.clone().add(source.read_element(&leaf)?)?;
        assert!(matches!(
            remounted.render(),
            Err(lichtung_plot::Error::Data(_))
        ));
    }
    Ok(())
}

#[test]
fn guide_uses_selected_axis_and_skips_perpendicular_callbacks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisRef, AxisSide, SecondaryAxis, UnitTransform},
        elements::GuideSpec,
        style::LinePattern,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let base = Plot::drawing()
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .y_scale(AxisScale::function(
            move |y| {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(y)
            },
            Ok,
        ))
        .secondary_axis(SecondaryAxis::converted(
            AxisSide::Top,
            UnitTransform::affine(2., 3.)?,
        )?)?
        .render()?;
    let area = base
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let rule = GuideSpec::vertical(11.)
        .pattern(LinePattern::Solid)
        .width(4.)?;
    let pin = Placement::boxed(rule, area)?.x_axis(AxisRef::secondary(AxisSide::Top, 0))?;
    calls.store(0, Ordering::Relaxed);
    let frame =
        lichtung_plot::composition::CompositionPlan::new(&base, [pin])?.render_for_picking()?;
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    // Top-axis 11 corresponds to primary x = (11 - 3) / 2.
    let point = (
        area.left() + 0.4 * area.width(),
        area.top() + 0.5 * area.height(),
    );
    assert_eq!(frame.hit_test(point)?[0].placement_index(), Some(0));
    Ok(())
}

#[test]
fn guide_finite_and_infinite_lines_reclip_without_bridging_breaks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::CompositionPlan, coordinates::AxisInterval, elements::GuideSpec,
        style::LinePattern,
    };
    let base = Plot::drawing()
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .render()?;
    let area = base
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let line = GuideSpec::line((2., 3.), (8., 3.))?.pattern(LinePattern::Solid);
    let segment = GuideSpec::segment(2., 7., 8., 7.)
        .width(25.)?
        .pattern(LinePattern::Solid);
    let frame = CompositionPlan::new(
        &base,
        [
            Placement::boxed(line, area)?,
            Placement::boxed(segment, area)?,
        ],
    )?
    .render_for_picking()?;
    // Only the infinite definition extends beyond the two anchors.
    assert_eq!(
        frame.hit_test(frame.project((1., 3.))?.unwrap())?[0].placement_index(),
        Some(0)
    );
    assert!(frame
        .hit_test(frame.project((1., 7.))?.unwrap())?
        .is_empty());
    let (edge, y) = frame.project((4., 7.))?.unwrap();
    assert!(frame.hit_test((edge + 9., y))?.is_empty());
    for (y, index) in [(3., 0), (7., 1)] {
        let left = frame.project((3., y))?.unwrap();
        let right = frame.project((7., y))?.unwrap();
        assert_eq!(frame.hit_test(left)?[0].placement_index(), Some(index));
        assert_eq!(frame.hit_test(right)?[0].placement_index(), Some(index));
        assert!(frame
            .hit_test((left.0.midpoint(right.0), left.1))?
            .is_empty());
    }
    Ok(())
}

#[test]
fn guide_gaps_clip_band_fill_and_thick_caps() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisInterval, elements::GuideSpec, style::LinePattern, Color,
    };
    let red = Color::rgb(188, 17, 50);
    let plot = Plot::drawing()
        .size(910, 567)
        .x_limits(0., 10.)
        .y_limits(0., 10.)
        .x_breaks([AxisInterval::open(4., 6.)?])?
        .x_reversed(true)
        .y_breaks([AxisInterval::open(2., 3.)?])?
        .y_reversed(true)
        .guide(GuideSpec::x_band(3., 9.)?.fill(red).alpha(1.)?)
        .guide(
            GuideSpec::vertical(1.)
                .color(red)
                .width(25.)?
                .pattern(LinePattern::Solid),
        );
    let frame = plot.render_for_picking()?;
    let pixels = plot.render()?.pixels()?;
    let (x, y) = frame.project((1., 2.))?.unwrap();
    let (bx, by) = frame.project((7.5, 4.))?.unwrap();
    let gap_x = frame
        .project((4., 4.))?
        .unwrap()
        .0
        .midpoint(frame.project((6., 4.))?.unwrap().0);
    for (point, ink) in [
        ((bx, by), true),
        ((gap_x, by), false),
        ((bx, y + 9.), false),
        ((x, y - 2.), true),
        ((x, y + 9.), false),
    ] {
        assert_eq!(
            sample(&pixels, point.0, point.1) == [188, 17, 50, 255],
            ink,
            "{point:?}"
        );
        assert_eq!(!frame.hit_test(point)?.is_empty(), ink, "{point:?}");
    }
    Ok(())
}

#[test]
fn projected_quantities_follow_the_frozen_destination_and_round_trip() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::{AxisRef, AxisSide, SecondaryAxis},
        recipe::Recipe,
        units::{Quantity, UnitRegistry},
    };
    let base = Plot::scatter(
        NumericValues::new("time", [0., 20.]),
        NumericValues::new("height", [0., 10.]),
    )
    .x_unit("mm")?
    .x_limits(0., 20.)
    .x_target_unit("cm")?
    .y_unit("mm")?
    .y_limits(0., 10.)
    .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Top, "m")?)?
    .size(520, 340);
    let frozen = base.render()?;
    let _updated = base.x_target_unit("m")?;
    let path = PanelPath::root();
    let area = frozen.layout_report()?.rect(&RectRef::plot_area(&path))?;
    let center = (
        area.left() + area.width() * 0.5,
        area.top() + area.height() * 0.5,
    );
    let pin = PlacePoint::project((Quantity::new(10., "mm")?, Quantity::new(5., "mm")?))?
        .panel(path)?
        .offset(9., -6.)?;
    assert_eq!(pin.projected_units()[0].unwrap().expression(), "mm");
    let color = [1, 253, 81, 255];
    let mark = image(7, 7, color);
    let paint = |pin: PlacePoint| -> lichtung_plot::Result<_> {
        Placement::at(&mark, pin).map(|p| p.anchor(Anchor::Center))
    };
    let pixels = frozen.compose([paint(pin)?])?.pixels()?;
    assert_eq!(sample(&pixels, center.0 + 9., center.1 - 6.), color);

    let mixed = TextPosition::new(
        TextCoordinate::data(DataCoordinate::numeric(Quantity::new(1., "cm")?)?),
        TextCoordinate::data_area_fraction(0.5)?,
    );
    let pin = PlacePoint::project(mixed)?.x_axis(AxisRef::secondary(AxisSide::Top, 0))?;
    assert_eq!(pin.projected_units()[0].unwrap().expression(), "cm");
    let pixels = frozen.compose([paint(pin)?])?.pixels()?;
    assert_eq!(sample(&pixels, center.0, center.1), color);

    let pitch = UnitRegistry::standard()
        .define("lab_pitch", Quantity::new(0.5, "mm")?)?
        .parse("lab_pitch")?;
    let custom = PlacePoint::project((Quantity::new(20., pitch)?, 5.))?;
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("physical-pin.toml");
    paint(custom)?.get_recipe()?.write(&file)?;
    let recipe = Recipe::read(&file)?;
    let placements = recipe.placements_with(&Bindings::new().bind("placement_0_asset", &mark)?)?;
    let replay = frozen.compose(placements)?.pixels()?;
    assert_eq!(sample(&replay, center.0, center.1), color);
    let bad = PlacePoint::project((Quantity::new(1., "s")?, 5.))?;
    let error = frozen.compose([paint(bad)?]).expect_err("incompatible x");
    assert!(error.to_string().contains("projected x"), "{error}");
    let untyped = Plot::scatter(
        NumericValues::new("x", [0., 20.]),
        NumericValues::new("y", [0., 10.]),
    )
    .render()?;
    let restored = recipe.placements_with(&Bindings::new().bind("placement_0_asset", &mark)?)?;
    assert!(untyped.compose(restored).is_err());
    Ok(())
}

#[test]
fn projected_layers_use_the_frozen_reference_without_retraining() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementQuery, LayerSlot},
        scales::ColorChannel,
        Color, Element, Layer,
    };
    let panel = PanelPath::root();
    let base = Plot::scatter(
        NumericValues::new("x", [0., 20.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_unit("mm")?
    .x_limits(0., 20.)
    .x_target_unit("cm")?
    .y_unit("mm")?
    .y_limits(0., 10.)
    .size(520, 340);
    let frozen = base.render()?;
    let area = frozen.layout_report()?.rect(&RectRef::plot_area(&panel))?;
    let center = (
        area.left() + area.width() * 0.5,
        area.top() + area.height() * 0.5,
    );
    let ink = ColorChannel::fixed(Color::rgb(253, 7, 111));
    let source = Plot::scatter(
        NumericValues::new("x", [10.]),
        NumericValues::new("y", [0.5]),
    )
    .x_unit("mm")?
    .x_target_unit("m")?
    .y_unit("cm")?
    .point_color(ink.clone());
    let layer =
        source.read_element(&source.element_ref(ElementQuery::root().slot(LayerSlot::Primary))?)?;
    let placed =
        Placement::boxed(layer, RectRef::plot_area(&panel))?.projection_from(panel.clone());
    let displayed = frozen.compose([placed])?;
    assert!(color_near(&displayed.pixels()?, center, [253, 7, 111, 255]));
    assert_eq!(source.get_x_unit_declaration(), Some("mm"));
    let rows = |x: NumericValues| -> lichtung_plot::Result<_> {
        Layer::new([Element::point().point_radius(5.)?])
            .x(x)?
            .y(NumericValues::new("height", [5.]))?
            .point_color(ink.clone())
    };
    let untyped = NumericValues::new("distance", [10.]);
    for x in [
        untyped.clone(),
        NumericValues::new("distance", [0.01]).unit("m")?,
    ] {
        let added = Placement::boxed(rows(x)?, area)?.projection_from((&frozen, &panel));
        let displayed = frozen.compose([added])?;
        assert!(color_near(&displayed.pixels()?, center, [253, 7, 111, 255]));
    }
    let wrong =
        Placement::boxed(rows(untyped.clone().unit("kg")?)?, area)?.projection_from(panel.clone());
    assert!(frozen.compose([wrong]).is_err());
    let typed = Plot::scatter(
        NumericValues::new("x", [0., 20.]).unit("mm")?,
        NumericValues::new("y", [0., 10.]),
    )
    .x_target_unit("cm")?
    .y_unit("mm")?
    .render()?;
    let missing = Placement::boxed(rows(untyped)?, area)?.projection_from(panel);
    let error = typed
        .compose([missing])
        .expect_err("untyped source")
        .to_string();
    assert!(
        error.contains("source") && error.contains("distance"),
        "{error}"
    );
    Ok(())
}

#[test]
fn projected_piece_moves_on_the_destination_without_reprojecting_its_source(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::LayerSlot, scales::ColorChannel, units::Quantity, Color};
    let ink = [249, 9, 111, 255];
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let original = Plot::scatter(
        NumericValues::new("t", [1.]),
        NumericValues::new("mass", [2.]),
    )
    .x_unit("s")?
    .y_unit("kg")?
    .x_limits(0., 2.)
    .y_limits(0., 4.)
    .x_scale(AxisScale::function(
        move |x| {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(x)
        },
        Ok,
    ))
    .point_color(ColorChannel::fixed(Color::rgb(249, 9, 111)));
    let piece = original
        .render()?
        .drawn_element(&original.element_ref(LayerSlot::Primary)?)?;
    calls.store(0, Ordering::SeqCst);
    let destination = Plot::scatter(
        NumericValues::new("width", [0., 2.]),
        NumericValues::new("height", [0., 10.]),
    )
    .x_unit("cm")?
    .y_unit("mm")?
    .x_limits(0., 2.)
    .y_limits(0., 10.)
    .render()?;
    let area = destination
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let pin = PlacePoint::project((Quantity::new(10., "mm")?, Quantity::new(5., "mm")?))?;
    let placement = Placement::at(&piece, pin)?.anchor(Anchor::Center);
    let moved = destination.compose([placement])?.pixels()?;
    let center = (
        area.left() + area.width() / 2.,
        area.top() + area.height() / 2.,
    );
    assert!(color_near(&moved, center, ink));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn projected_box_uses_destination_quantities_and_a_separate_physical_supplier(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::BoxTarget, scales::ColorChannel, units::Quantity, Color, Element, Layer,
    };
    let plot = || {
        Plot::scatter(
            NumericValues::new("x", [0., 2.]),
            NumericValues::new("y", [0., 10.]),
        )
        .x_limits(0., 2.)
        .y_limits(0., 10.)
        .size(520, 340)
    };
    let supplier = plot().x_unit("s")?.y_unit("kg")?.render()?;
    let destination = plot().x_unit("cm")?.y_unit("mm")?.render()?;
    let area = destination
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let target = BoxTarget::corners(
        PlacePoint::project((Quantity::new(0., "mm")?, Quantity::new(1., "cm")?))?,
        PlacePoint::project((Quantity::new(20., "mm")?, 0.))?,
    );
    let layer = Layer::new([Element::point().point_radius(5.)?])
        .x(NumericValues::new("time", [1000.]).unit("ms")?)?
        .y(NumericValues::new("mass", [5000.]).unit("g")?)?
        .point_color(ColorChannel::fixed(Color::rgb(249, 9, 111)))?;
    let placement = Placement::boxed(&layer, target)?
        .projection_from((&supplier, PanelPath::root()))
        .fit(ObjectFit::Fill);
    let result = destination.compose([placement])?.pixels()?;
    let center = (
        area.left() + area.width() / 2.,
        area.top() + area.height() / 2.,
    );
    assert!(color_near(&result, center, [249, 9, 111, 255]));
    Ok(())
}

#[test]
fn projected_spectral_coordinates_use_only_the_frozen_axis_equivalency() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        elements::LayerSlot,
        scales::ColorChannel,
        units::{Equivalency, Quantity},
        Color, Element, Layer,
    };

    let panel = PanelPath::root();
    let source = Plot::scatter(
        NumericValues::new("wavelength", [400., 800.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_unit("nm")?
    .x_limits(400., 800.)
    .y_limits(0., 10.)
    .x_target_unit_with("Hz", Equivalency::spectral())?;
    let frozen = source.render()?;
    let _cleared = source.clear_x_target_unit()?;
    let area = frozen.layout_report()?.rect(&RectRef::plot_area(&panel))?;
    // 500 nm is 60% across the frequency window for 800 nm to 400 nm.
    let expected = (
        area.left() + area.width() * 0.6,
        area.top() + area.height() * 0.5,
    );
    let ink = [231, 17, 99, 255];
    let dot = image(7, 7, ink);
    for x in [
        Quantity::new(500., "nm")?,
        Quantity::new(599_584_916_000_000., "Hz")?,
    ] {
        let pin = PlacePoint::project((x, 5.))?;
        let placed = Placement::at(&dot, pin)?.anchor(Anchor::Center);
        assert_eq!(
            sample(&frozen.compose([placed])?.pixels()?, expected.0, expected.1),
            ink
        );
    }
    let color = ColorChannel::fixed(Color::rgb(231, 17, 99));
    let inline = Layer::new([Element::point_at(Quantity::new(0.5, "µm")?, 5.)?.point_radius(5.)?])
        .point_color(color.clone())?;
    let placed = Placement::boxed(inline.clone(), area)?.projection_from(panel.clone());
    assert!(color_near(
        &frozen.compose([placed])?.pixels()?,
        expected,
        ink
    ));
    let donor = Plot::scatter(
        NumericValues::new("wavelength", [0.5]),
        NumericValues::new("y", [5.]),
    )
    .x_unit("µm")?
    .point_color(color.clone());
    let primary = donor.read_element(&donor.element_ref(LayerSlot::Primary)?)?;
    let placement = Placement::boxed(primary, area)?.projection_from(panel.clone());
    assert!(color_near(
        &frozen.compose([placement])?.pixels()?,
        expected,
        ink
    ));
    let point = |values: NumericValues| -> lichtung_plot::Result<_> {
        Layer::new([Element::point().point_radius(5.)?])
            .x(values)?
            .y(NumericValues::new("y", [5.]))?
            .point_color(color.clone())
    };
    for values in [
        NumericValues::new("wavelength", [500.]),
        NumericValues::new("wavelength", [0.5]).unit("µm")?,
    ] {
        let placed = Placement::boxed(point(values)?, area)?.projection_from((&frozen, &panel));
        assert!(color_near(
            &frozen.compose([placed])?.pixels()?,
            expected,
            ink
        ));
    }
    let bad = Placement::boxed(point(NumericValues::new("x", [0.]))?, area)?
        .projection_from(panel.clone());
    assert!(frozen.compose([bad]).is_err());
    let unqualified = Plot::scatter(
        NumericValues::new("frequency", [1., 2.]),
        NumericValues::new("y", [0., 10.]),
    )
    .x_unit("Hz")?
    .render()?;
    let pin = PlacePoint::project((Quantity::new(500., "nm")?, 5.))?;
    assert!(unqualified.compose([Placement::at(&dot, pin)?]).is_err());
    let placed = Placement::boxed(inline, area)?.projection_from(panel);
    assert!(unqualified.compose([placed]).is_err());
    Ok(())
}

#[test]
fn projected_marks_resolve_default_layer_and_component_axes_separately() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::{AxisOptions, AxisRef, AxisSide, SecondaryAxis, Transform2D},
        scales::ColorChannel,
        units::Quantity,
        Color, Element, Layer,
    };
    let panel = PanelPath::root();
    let right = AxisRef::secondary(AxisSide::Right, 0);
    let converted = AxisRef::secondary(AxisSide::Right, 1);
    let base = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("temperature", [0., 40.]),
    )
    .x_limits(0., 10.)
    .y_unit("degC")?
    .y_limits(0., 40.)
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right).options(
            AxisOptions::new()
                .unit("mm")?
                .limits(0., 10.)?
                .target_unit("cm")?,
        )?,
    )?
    .secondary_axis(SecondaryAxis::converted_unit(AxisSide::Right, "degF")?)?
    .size(740, 480)
    .render()?;
    let area = base.layout_report()?.rect(&RectRef::plot_area(&panel))?;
    let ink = [231, 17, 99, 255];
    let marker_color = ColorChannel::fixed(Color::rgb(231, 17, 99));
    let layer = Layer::new([
        Element::point_at(2., Quantity::new(25., "mm")?)?,
        Element::point_at(4., Quantity::new(68., "degF")?)?
            .transform(Transform2D::data().y_axis(AxisRef::Y)),
        Element::point_at(6., Quantity::new(30., "degC")?)?
            .transform(Transform2D::data().y_axis(converted)),
    ])
    .point_color(marker_color.clone())?;
    let placement = Placement::boxed(layer, area)?
        .projection_from(panel.clone())
        .y_axis(right.clone())?;
    let pixels = base.compose([placement])?.pixels()?;
    for (x, y) in [(0.2, 0.25), (0.4, 0.5), (0.6, 0.75)] {
        let point = (
            area.left() + area.width() * x,
            area.top() + area.height() * (1. - y),
        );
        assert!(color_near(&pixels, point, ink), "missing mark at {x}, {y}");
    }

    // Live observation columns inherit the supplier's source default (mm).
    // A bare inline mark uses its display unit (cm) instead.
    let observations = Layer::new([Element::point(), Element::point_at(8., 5.)?])
        .x(NumericValues::new("x", [2.]))?
        .y(NumericValues::new("length", [50.]))?
        .y_axis(right)?
        .point_color(marker_color)?;
    let place = Placement::boxed(observations, area)?.projection_from(panel);
    let pixels = base.compose([place])?.pixels()?;
    for x in [0.2, 0.8] {
        let point = (
            area.left() + area.width() * x,
            area.top() + area.height() * 0.5,
        );
        assert!(color_near(&pixels, point, ink));
    }
    Ok(())
}
