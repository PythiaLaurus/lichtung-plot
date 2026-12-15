use super::*;

#[test]
fn text_only_canvas_reserves_its_local_clip_inside_the_panel_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::TextPanel,
        output::Format,
        text::{TextBounds, TextLayout, TextOverflow},
        Text,
    };
    let body = Text::new("Unbroken").layout(
        TextLayout::default()
            .bounds(TextBounds::new(Some(10.), None, None)?)
            .overflow(TextOverflow::clip()),
    );
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, TextPanel::new("Title", body)?)?;
    let data = canvas.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&data).unwrap()).unwrap();
    for (source, clipped) in [("Title", false), ("Unbroken", true)] {
        let node = svg
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(source))
            .unwrap();
        assert_eq!(
            node.ancestors().any(|n| n.has_attribute("clip-path")),
            clipped
        );
    }
    Ok(())
}

fn assert_px(actual: f64, expected: f64) {
    assert_eq!(
        actual.to_bits(),
        expected.to_bits(),
        "expected {expected} px, got {actual} px"
    );
}

#[test]
fn canvas_split_midpoint_origin_quantization_and_span() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{PositionComponent, RectRef},
        Text,
    };

    // Content width 412 (444 - 32 padding), central 0.5 cut, default 12px gap ->
    // [16, 200], [228, 200], and a 2-column span covering the full 412px including the gap.
    let report = Canvas::split(
        [PositionComponent::fraction(0.5)?],
        [PositionComponent::fraction(0.5)?],
    )?
    .size(444, 240)
    .panel(0, 0, Text::new("Left"))?
    .panel(0, 1, Text::new("Right"))?
    .panel_span(1, 0, 1, 2, Text::new("Across"))?
    .layout_report()?;
    let left = report.rect(&RectRef::panel((0, 0)))?;
    let right = report.rect(&RectRef::panel((0, 1)))?;
    let span = report.rect(&RectRef::panel((1, 0)))?;
    assert_px(left.left(), 16.0);
    assert_px(left.width(), 200.0);
    assert_px(right.left(), 228.0);
    assert_px(right.width(), 200.0);
    assert_px(span.left(), 16.0);
    assert_px(span.width(), 412.0);
    Ok(())
}

#[test]
fn named_canvas_projection_resolves_through_frozen_report() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::PanelPath;

    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    );
    let frame = Canvas::grid(1, 2)?
        .size(600, 300)
        .panel_span(0, 0, 1, 2, plot)?
        .name_panel(0, 0, "nano")?
        .render_for_picking()?;
    let named = PanelPath::from("nano");
    let numeric = PanelPath::from((0, 0));
    let point = frame.project_in(&named, (0.5, 0.5))?;
    assert!(point.is_some());
    assert_eq!(point, frame.project_in(&numeric, (0.5, 0.5))?);
    assert!(frame
        .project_in(&named.panel_named("child"), (0.5, 0.5))
        .is_err());
    Ok(())
}

#[test]
fn canvas_split_natural_bounds_keep_inactive_upper_bound_exact() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        layout::{GridGap, Insets, PositionComponent, RectRef, ReservedSlot},
        Theme,
    };

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let canvas = Canvas::split(
        [
            PositionComponent::fraction(0.5)?,
            PositionComponent::new(0.5 - f64::EPSILON, 200.0)?,
        ],
        [],
    )?
    .theme(theme)
    .reserve(0, 0, ReservedSlot::at_least(110.0, 60.0)?)?
    .reserve(0, 1, ReservedSlot::at_least(120.0, 20.0)?)?
    .reserve(0, 2, ReservedSlot::at_least(115.0, 60.0)?)?;

    let natural = canvas.layout_report()?;
    assert_px(natural.viewport().width(), 630.0);
    assert_px(natural.rect(&RectRef::slot(0, 1))?.width(), 200.0);

    let fixed = canvas.size(640, 240).layout_report()?;
    assert_px(fixed.viewport().width(), 640.0);
    assert_px(fixed.rect(&RectRef::slot(0, 1))?.width(), 200.0);
    Ok(())
}

#[test]
fn standalone_local_element_sizes_from_negative_ink_and_translates_origin_and_holes(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::Polygon,
        layout::{GridGap, Insets, LayoutRole},
        style::{LineCap, Stroke},
        Color, Element, Theme,
    };

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let red = Color::rgb(220, 30, 30);

    let ring = Element::polygon(
        Polygon::new([(-8., -5.), (4., -5.), (4., 3.), (-8., 3.)])?.holes([[
            (-5., -3.),
            (1., -3.),
            (1., 1.),
            (-5., 1.),
        ]])?,
    )
    .fill_paint(red)
    .no_stroke();
    let bar = Element::segment(8., -4., 36., -4.)?.stroke(Stroke::new(red, 2.)?.cap(LineCap::Butt));
    let group = Element::group([ring, bar]);
    let canvas = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, group)?;

    let frame = canvas.render_for_picking()?;
    let report = frame.output().layout_report()?;
    assert_px(report.viewport().width(), 44.0);
    assert_px(report.viewport().height(), 8.0);
    let panel = &report.nodes()[0].children()[0].children()[0];
    assert_eq!(panel.role(), LayoutRole::Panel);
    assert!(panel.children().is_empty());

    let solid_hit = frame.hit_test((1., 4.))?;
    assert_eq!(solid_hit.len(), 1);
    assert_eq!(frame.hit_test((24., 1.))?.len(), 1);
    assert!(frame.hit_test((6., 4.))?.is_empty());
    let picked_ref = solid_hit[0].element().unwrap().reference().unwrap();
    let frozen = frame.output().drawn_element(picked_ref)?;
    assert_px(frozen.width(), 12.0);
    assert_px(frozen.height(), 8.0);
    Ok(())
}

#[test]
fn non_local_canvas_tracks_keep_the_em_preference_floor() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ImageAsset, PanelImage},
        elements::Path2D,
        layout::{GridGap, Insets, PositionComponent, ReservedSlot},
        Color, Element, Theme,
    };

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let image = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="red"/></svg>"#,
    )?;
    let canvases = [
        Canvas::grid(1, 1)?
            .theme(theme.clone())
            .reserve(0, 0, ReservedSlot::at_least(4., 2.)?)?,
        Canvas::grid(1, 1)?.theme(theme.clone()).panel(
            0,
            0,
            PanelImage::new(image).size(4., 2.),
        )?,
    ];
    for canvas in canvases {
        let report = canvas.layout_report()?;
        assert_px(report.viewport().width(), 20.0);
        assert_px(report.viewport().height(), 20.0);
    }

    let red = Color::rgb(220, 30, 30);
    let small = || {
        Element::path(Path2D::rect(0., 0., 4., 2.).unwrap())
            .fill_paint(red)
            .no_stroke()
    };
    let split = Canvas::split([PositionComponent::fraction(0.5)?], [])?
        .theme(theme)
        .panel(0, 0, small())?
        .panel(0, 1, small())?
        .layout_report()?;
    assert_px(split.viewport().width(), 8.0);
    assert_px(split.viewport().height(), 2.0);
    Ok(())
}

#[test]
fn standalone_local_evenodd_fill_uses_actual_ink_for_sizing_and_fragments(
) -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        layout::{GridGap, InkExtent, Insets, PaintRole},
        style::FillRule,
        Color, Element, Theme,
    };
    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let red = Color::rgb(220, 30, 30);
    let repeated = Path2D::rect(-50., 0., 40., 30.)?;
    let path = repeated
        .clone()
        .extend_path(&repeated)
        .extend_path(&Path2D::rect(40., 5., 20., 16.)?)
        .fill_rule(FillRule::EvenOdd);
    let frame = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, Element::path(path).fill_paint(red).no_stroke())?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    assert_px(report.viewport().width(), 20.0);
    assert_px(report.viewport().height(), 16.0);
    let panel = &report.nodes()[0].children()[0].children()[0];
    let InkExtent::Bounds(panel_ink) = panel.ink() else {
        panic!("local element panel has no ink bounds");
    };
    assert_px(panel_ink.width(), 20.0);
    assert_px(panel_ink.height(), 16.0);
    let batch = report
        .paint_order()
        .iter()
        .find(|batch| batch.role() == PaintRole::Annotation)
        .expect("local element paint batch");
    assert_eq!(batch.owner(), panel.owner());
    let InkExtent::Bounds(batch_ink) = batch.ink() else {
        panic!("local element paint batch has no ink bounds");
    };
    assert_px(batch_ink.width(), 20.0);
    assert_px(batch_ink.height(), 16.0);
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 0., 0.), [220, 30, 30, 255]);
    let hits = frame.hit_test((5., 5.))?;
    assert_eq!(hits.len(), 1);
    let frozen = frame
        .output()
        .drawn_element(hits[0].element().unwrap().reference().unwrap())?;
    assert_px(frozen.width(), 20.0);
    assert_px(frozen.height(), 16.0);
    let duplicate = repeated
        .clone()
        .extend_path(&repeated)
        .fill_rule(FillRule::EvenOdd);
    let empty = Canvas::grid(1, 1)?
        .theme(theme)
        .panel(0, 0, Element::path(duplicate).fill_paint(red).no_stroke())?
        .render_for_picking()?;
    let empty_report = empty.output().layout_report()?;
    let empty_panel = &empty_report.nodes()[0].children()[0].children()[0];
    assert_eq!(empty_panel.ink(), InkExtent::Empty);
    assert!(empty_report
        .paint_order()
        .iter()
        .all(|batch| batch.owner() != empty_panel.owner()));
    assert!(empty.elements().is_empty());
    Ok(())
}

#[test]
fn responsive_badge_group_measures_natural_wrap_and_fit_miss() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        layout::{BadgeLayout, GridGap, Insets},
        Color, Element, Theme,
    };

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let badge = Element::group([
        Element::path(Path2D::rect(0., 0., 12., 8.)?)
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke(),
        Element::path(Path2D::rect(0., 0., 28., 8.)?)
            .fill_paint(Color::rgb(0, 0, 255))
            .no_stroke(),
    ])
    .layout(BadgeLayout)?;
    let canvas = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, badge)?;

    let natural = canvas.clone().layout_report()?;
    assert_px(natural.viewport().width(), 44.0);
    assert_px(natural.viewport().height(), 8.0);
    let wrapped = canvas.clone().width(28).layout_report()?;
    assert_px(wrapped.viewport().width(), 28.0);
    assert_px(wrapped.viewport().height(), 20.0);
    let frame = canvas.clone().width(28).render_for_picking()?;
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 1., 1.), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 1., 13.), [0, 0, 255, 255]);
    assert_eq!(frame.hit_test((1., 1.))?.len(), 1);
    assert_eq!(frame.hit_test((1., 13.))?.len(), 1);

    let err = canvas.clone().size(27, 20).render().unwrap_err();
    let diagnostic = err.diagnostic().unwrap();
    assert!(diagnostic.message().contains("child 1"));
    assert!(diagnostic.message().contains("28"));
    assert!(canvas.clone().size(44, 8).render().is_ok());
    let explicit = canvas.clone().size(28, 20).render()?;
    assert_px(explicit.width(), 28.0);
    assert_px(explicit.height(), 20.0);
    let short = canvas.clone().size(28, 16).render().unwrap_err();
    let diagnostic = short.diagnostic().unwrap();
    assert!(diagnostic.message().contains("child 1"));
    let split = Canvas::split(
        [lichtung_plot::layout::PositionComponent::fraction(0.5)?],
        [],
    )?
    .theme(theme.clone())
    .width(56)
    .panel(
        0,
        0,
        Element::group([
            Element::path(Path2D::rect(0., 0., 12., 8.)?)
                .fill_paint(Color::rgb(255, 0, 0))
                .no_stroke(),
            Element::path(Path2D::rect(0., 0., 28., 8.)?)
                .fill_paint(Color::rgb(0, 0, 255))
                .no_stroke(),
        ])
        .layout(BadgeLayout)?,
    )?
    .render_for_picking()?;
    let split_report = split.output().layout_report()?;
    assert_px(split_report.viewport().width(), 56.0);
    assert_px(split_report.viewport().height(), 20.0);
    let pixels = split.output().pixels()?;
    assert_eq!(sample(&pixels, 1., 13.), [0, 0, 255, 255]);
    Ok(())
}

#[test]
fn responsive_badge_group_preserves_negative_origin_child_identity_and_group_effects(
) -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        coordinates::{Affine2D, DataClip, Transform2D},
        elements::Path2D,
        layout::{BadgeLayout, GridGap, Insets},
        Color, Element, Theme,
    };

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let badge = Element::group([
        Element::path(Path2D::rect(-5., -3., 12., 8.)?)
            .fill_paint(red)
            .no_stroke(),
        Element::path(Path2D::rect(0., 0., 28., 8.)?)
            .fill_paint(blue)
            .no_stroke(),
    ])
    .layout(BadgeLayout)?;
    let frame = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, badge)?
        .width(28)
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    assert_px(report.viewport().width(), 28.0);
    assert_px(report.viewport().height(), 20.0);
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 1., 1.), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 1., 13.), [0, 0, 255, 255]);
    let first = frame.hit_test((1., 1.))?;
    let second = frame.hit_test((1., 13.))?;
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    let first = frame
        .output()
        .drawn_element(first[0].element().unwrap().reference().unwrap())?;
    let second = frame
        .output()
        .drawn_element(second[0].element().unwrap().reference().unwrap())?;
    assert_px(first.width(), 12.0);
    assert_px(first.height(), 8.0);
    assert_px(second.width(), 28.0);
    assert_px(second.height(), 8.0);

    let clipped = Element::path(Path2D::rect(0., 0., 44., 8.)?)
        .fill_paint(red)
        .no_stroke()
        .clip(DataClip::path(Path2D::rect(0., 0., 12., 8.)?)?);
    let effects = Element::group([
        clipped,
        Element::path(Path2D::rect(16., 0., 28., 8.)?)
            .fill_paint(blue)
            .no_stroke(),
    ])
    .layout(BadgeLayout)?
    .transform(Transform2D::local().after(Affine2D::translate(7., 5.)?))
    .opacity(0.5)?;
    let out = Canvas::grid(1, 1)?
        .theme(theme)
        .size(44, 8)
        .panel(0, 0, effects)?
        .render()?;
    let pixels = out.pixels()?;
    assert_eq!(sample(&pixels, 1., 1.), [255, 128, 128, 255]);
    assert_eq!(sample(&pixels, 20., 1.), [128, 128, 255, 255]);
    assert_eq!(sample(&pixels, 14., 1.), [255, 255, 255, 255]);
    assert_eq!(sample(&pixels, 20., 7.), [128, 128, 255, 255]);
    Ok(())
}

struct StalePlan(std::sync::Mutex<Option<lichtung_plot::layout::ComponentPlan>>);

impl lichtung_plot::layout::ComponentLayout for StalePlan {
    fn intrinsic(
        &self,
        ctx: &mut lichtung_plot::layout::ComponentIntrinsicContext<'_>,
    ) -> lichtung_plot::Result<lichtung_plot::layout::Requirements> {
        lichtung_plot::layout::ComponentLayout::intrinsic(&lichtung_plot::layout::BadgeLayout, ctx)
    }

    fn measure(
        &self,
        ctx: &mut lichtung_plot::layout::ComponentMeasureContext<'_>,
        constraints: lichtung_plot::layout::Constraints,
    ) -> lichtung_plot::Result<lichtung_plot::layout::ComponentOutcome> {
        if let Some(plan) = self.0.lock().unwrap().clone() {
            return Ok(lichtung_plot::layout::ComponentOutcome::Measured(plan));
        }
        let outcome = lichtung_plot::layout::ComponentLayout::measure(
            &lichtung_plot::layout::BadgeLayout,
            ctx,
            constraints,
        )?;
        if let lichtung_plot::layout::ComponentOutcome::Measured(plan) = &outcome {
            *self.0.lock().unwrap() = Some(plan.clone());
        }
        Ok(outcome)
    }
}

#[test]
fn responsive_component_lifecycle_reuses_frozen_plans_without_callback_reentry(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::Path2D,
        layout::{
            BadgeLayout, ComponentIntrinsicContext, ComponentLayout, ComponentMeasureContext,
            ComponentOutcome, Constraints, GridGap, Insets, Requirements,
        },
        output::Format,
        Color, Element, Theme,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct CountingLayout {
        intrinsic: Arc<AtomicUsize>,
        measure: Arc<AtomicUsize>,
    }
    impl ComponentLayout for CountingLayout {
        fn intrinsic(
            &self,
            ctx: &mut ComponentIntrinsicContext<'_>,
        ) -> lichtung_plot::Result<Requirements> {
            self.intrinsic.fetch_add(1, Ordering::Relaxed);
            BadgeLayout.intrinsic(ctx)
        }

        fn measure(
            &self,
            ctx: &mut ComponentMeasureContext<'_>,
            constraints: Constraints,
        ) -> lichtung_plot::Result<ComponentOutcome> {
            self.measure.fetch_add(1, Ordering::Relaxed);
            BadgeLayout.measure(ctx, constraints)
        }
    }

    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    let theme = base.customize().composition(comp).build()?;
    let intrinsic = Arc::new(AtomicUsize::new(0));
    let measure = Arc::new(AtomicUsize::new(0));
    let group = Element::group([
        Element::path(Path2D::rect(0., 0., 12., 8.)?).fill_paint(Color::rgb(1, 2, 3)),
        Element::path(Path2D::rect(0., 0., 28., 8.)?).fill_paint(Color::rgb(4, 5, 6)),
    ])
    .layout(CountingLayout {
        intrinsic: Arc::clone(&intrinsic),
        measure: Arc::clone(&measure),
    })?;
    let canvas = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, group)?;
    let frame = canvas.render_for_picking()?;
    assert_eq!(intrinsic.load(Ordering::Relaxed), 1);
    assert_eq!(measure.load(Ordering::Relaxed), 1);
    let hits = frame.hit_test((1., 1.))?;
    assert!(!hits.is_empty());
    let _ = frame
        .output()
        .drawn_element(hits[0].element().unwrap().reference().unwrap())?;
    let _ = frame.output().layout_report()?;
    let _ = frame.output().pixels()?;
    let _ = frame.output().encode(Format::svg())?;
    assert_eq!(intrinsic.load(Ordering::Relaxed), 1);
    assert_eq!(measure.load(Ordering::Relaxed), 1);
    let _ = canvas.render()?;
    assert_eq!(intrinsic.load(Ordering::Relaxed), 2);
    assert_eq!(measure.load(Ordering::Relaxed), 2);
    assert!(Element::path(Path2D::rect(0., 0., 1., 1.)?)
        .layout(BadgeLayout)
        .is_err());

    let stale = Canvas::grid(1, 1)?.theme(theme.clone()).panel(
        0,
        0,
        Element::group([Element::path(Path2D::rect(0., 0., 12., 8.)?)])
            .layout(StalePlan(std::sync::Mutex::new(None)))?,
    )?;
    stale.clone().render()?;
    let error = stale.render().unwrap_err().to_string();
    assert!(error.contains("another host or constraints"), "{error}");
    Ok(())
}

#[test]
fn responsive_component_rejects_unsupported_hosts_and_text_children() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Path2D, layout::BadgeLayout, Element};

    let group =
        Element::group([Element::path(Path2D::rect(0., 0., 4., 4.)?)]).layout(BadgeLayout)?;
    assert!(Plot::drawing().add(group.clone()).is_err());
    let canvas = Canvas::grid(1, 1)?.panel(0, 0, group)?;
    assert!(canvas.get_recipe().is_err());
    let text = Element::group([Element::text("x")]).layout(BadgeLayout)?;
    assert!(Canvas::grid(1, 1)?.panel(0, 0, text).is_err());
    let nested = Element::group([
        Element::group([Element::path(Path2D::rect(0., 0., 4., 4.)?)]).layout(BadgeLayout)?,
    ])
    .layout(BadgeLayout)?;
    assert!(Canvas::grid(1, 1)?.panel(0, 0, nested).is_err());
    Ok(())
}
