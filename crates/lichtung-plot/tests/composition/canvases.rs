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

use lichtung_plot::{
    layout::{
        ComponentIntrinsicContext, ComponentLayout, ComponentMeasureContext, ComponentOutcome,
        ComponentPlan, Constraints, Requirements,
    },
    Element, Theme,
};
use std::sync::{Arc, Mutex};

fn flat_theme() -> lichtung_plot::Result<Theme> {
    use lichtung_plot::layout::{GridGap, Insets};
    let base = Theme::publication();
    let comp = base
        .composition()
        .clone()
        .root_padding(Insets::zero())?
        .canvas_grid_gap(GridGap::zero())?;
    base.customize().composition(comp).build()
}

fn red(x: f64, y: f64) -> lichtung_plot::Result<Element> {
    use lichtung_plot::{elements::Path2D, Color};
    Ok(Element::path(Path2D::rect(x, y, 12., 8.)?)
        .fill_paint(Color::rgb(255, 0, 0))
        .no_stroke())
}

fn grid_panel(group: Element, theme: Theme) -> lichtung_plot::Result<Canvas> {
    Canvas::grid(1, 1)?.theme(theme).panel(0, 0, group)
}

#[test]
fn responsive_badge_wraps_and_reports_real_hard_minimum() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        errors::{AddressRole, DiagnosticKind, FitKind},
        layout::{BadgeLayout, LayoutRect},
        Color,
    };
    let theme = flat_theme()?;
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
    let canvas = grid_panel(badge()?, theme.clone())?;
    let natural = canvas.clone().layout_report()?;
    assert_px(natural.viewport().width(), 44.0);
    assert_px(natural.viewport().height(), 8.0);
    let frame = canvas.clone().width(28).render_for_picking()?;
    assert_px(frame.output().layout_report()?.viewport().height(), 20.0);
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 1., 1.), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 1., 13.), [0, 0, 255, 255]);
    assert_eq!(frame.hit_test((1., 13.))?.len(), 1);

    let err = canvas.clone().size(27, 20).render().unwrap_err();
    let diagnostic = err.diagnostic().unwrap();
    assert!(diagnostic.message().contains("child 1") && diagnostic.message().contains("28"));
    let DiagnosticKind::LayoutConflict { reason } = diagnostic.kind() else {
        panic!("expected layout conflict");
    };
    assert_eq!(reason.kind, FitKind::Constraint);
    let last = reason.address.segments().last().unwrap();
    assert_eq!(
        (last.role, last.slot_index),
        (AddressRole::ComponentChild, 1)
    );
    let err = Canvas::free()
        .theme(theme)
        .size(28, 16)
        .panel_at(badge()?, LayoutRect::fraction(0., 0., 1., 1.)?)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(err.contains("CanvasFreePanel") && err.contains("child 1"));
    Ok(())
}

type PlanSlot = Arc<Mutex<Option<ComponentPlan>>>;
#[derive(Default)]
struct ProbeLayout {
    min: (f64, f64),
    overflow: bool,
    reuse: bool,
    child: PlanSlot,
    plan: PlanSlot,
}
impl ProbeLayout {
    fn new(min: (f64, f64)) -> Self {
        Self {
            min,
            ..Self::default()
        }
    }
}
impl ComponentLayout for ProbeLayout {
    fn intrinsic(
        &self,
        _: &mut ComponentIntrinsicContext<'_>,
    ) -> lichtung_plot::Result<Requirements> {
        Requirements::new((40., 24.), (40., 24.), false)
    }
    fn measure(
        &self,
        ctx: &mut ComponentMeasureContext<'_>,
        c: Constraints,
    ) -> lichtung_plot::Result<ComponentOutcome> {
        use lichtung_plot::errors::{AddressRole, FitKind};
        if self.reuse {
            if let Some(plan) = self.plan.lock().unwrap().clone() {
                return Ok(ComponentOutcome::Measured(plan));
            }
        }
        assert!(matches!(
            ctx.miss_child(ctx.len(), FitKind::Constraint, "x"),
            Err(lichtung_plot::Error::Data(_))
        ));
        if !ctx.is_empty() {
            assert!(matches!(
                ctx.miss_child(0, FitKind::Constraint, "x"),
                Ok(ComponentOutcome::Miss(miss))
                    if miss
                        .address()
                        .segments()
                        .last()
                        .map(|segment| (segment.role, segment.slot_index))
                        == Some((AddressRole::ComponentChild, 0))
            ));
        }
        let mut placements = Vec::new();
        for index in 0..ctx.len() {
            let min = if index == 0 { self.min } else { (0., 0.) };
            let child = match ctx.measure_child(
                index,
                Constraints::new(min.0, c.max_width, min.1, c.max_height)?,
            )? {
                ComponentOutcome::Measured(plan) => plan,
                ComponentOutcome::Miss(miss) => return Ok(ComponentOutcome::Miss(miss)),
            };
            if index == 0 {
                *self.child.lock().unwrap() = Some(child);
            }
            let x = if index == 0 { 5. } else { 25. };
            placements.push(ctx.place(index, (x, 3.))?);
        }
        let outcome = if self.overflow {
            let placement = placements[0].clone();
            ctx.finish((40., 24.), std::iter::repeat(placement))?
        } else {
            let mut iter = placements.into_iter();
            ctx.finish((40., 24.), std::iter::from_fn(move || iter.next()))?
        };
        if let ComponentOutcome::Measured(plan) = &outcome {
            *self.plan.lock().unwrap() = Some(plan.clone());
        }
        Ok(outcome)
    }
}

#[test]
fn responsive_layout_preserves_plan_origin_and_child_viewport() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::layout::{InkExtent, Rect};
    let theme = flat_theme()?;
    let red_px = [255, 0, 0, 255];
    let layout = ProbeLayout::new((0., 0.));
    let slot = Arc::clone(&layout.plan);
    let frame = grid_panel(
        Element::group([red(-7., -33.)?]).layout(layout)?,
        theme.clone(),
    )?
    .render_for_picking()?;
    let plan = slot.lock().unwrap().clone().unwrap();
    assert_eq!(plan.size(), (40., 24.));
    assert_eq!(plan.ink(), InkExtent::Bounds(Rect::new(5., 3., 12., 8.)?));
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 6., 4.), red_px);
    assert!(frame.hit_test((1., 1.))?.is_empty());
    assert_eq!(frame.hit_test((6., 4.))?.len(), 1);

    let layout = ProbeLayout::new((0., 0.));
    let child_slot = Arc::clone(&layout.child);
    let plan_slot = Arc::clone(&layout.plan);
    let child = Element::group([red(-7., -33.)?]).viewport(Rect::new(-10., -35., 18., 13.)?);
    let frame = grid_panel(Element::group([child]).layout(layout)?, theme)?.render_for_picking()?;
    let child_plan = child_slot.lock().unwrap().clone().unwrap();
    assert_eq!(child_plan.size(), (18., 13.));
    assert_eq!(
        child_plan.ink(),
        InkExtent::Bounds(Rect::new(3., 2., 12., 8.)?)
    );
    assert!(child_plan.clips().contains(&Rect::new(0., 0., 18., 13.)?));
    let plan = plan_slot.lock().unwrap().clone().unwrap();
    assert_eq!(plan.ink(), InkExtent::Bounds(Rect::new(8., 5., 12., 8.)?));
    let pixels = frame.output().pixels()?;
    assert_eq!(sample(&pixels, 9., 6.), red_px);
    assert_ne!(sample(&pixels, 7., 5.), red_px);
    assert!(frame.hit_test((7., 5.))?.is_empty());
    Ok(())
}

#[test]
fn responsive_finish_is_single_pass_and_rejects_stale_or_extra_placements(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::{InkExtent, Rect};
    let theme = flat_theme()?;
    let layout = ProbeLayout::new((20., 15.));
    let child_slot = Arc::clone(&layout.child);
    let plan_slot = Arc::clone(&layout.plan);
    let group = Element::group([red(0., 0.)?, red(0., 0.)?]).layout(layout)?;
    let canvas = grid_panel(group, theme.clone())?;
    let _ = canvas.render_for_picking()?;
    let child = child_slot.lock().unwrap().clone().unwrap();
    assert_eq!(child.size(), (20., 15.));
    assert_eq!(child.ink(), InkExtent::Bounds(Rect::new(0., 0., 12., 8.)?));
    assert_eq!(
        plan_slot.lock().unwrap().clone().unwrap().size(),
        (40., 24.)
    );

    let mut layout = ProbeLayout::new((0., 0.));
    layout.overflow = true;
    let overflow = grid_panel(
        Element::group([red(0., 0.)?]).layout(layout)?,
        theme.clone(),
    )?;
    let err = overflow.render().unwrap_err().to_string();
    assert!(err.contains("capacity"), "{err}");

    let mut layout = ProbeLayout::new((0., 0.));
    layout.reuse = true;
    let stale = grid_panel(Element::group([red(0., 0.)?]).layout(layout)?, theme)?;
    stale.clone().render()?;
    assert!(stale
        .render()
        .unwrap_err()
        .to_string()
        .contains("another host or constraints"));
    Ok(())
}

#[test]
fn responsive_text_uses_logical_advance_and_survives_freeze_in_badge_and_local_panel(
) -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        layout::{BadgeLayout, InkExtent},
        output::Format,
        Color,
    };
    let theme = flat_theme()?;
    let root = grid_panel(Element::text("Hello"), theme.clone())?.render_for_picking()?;
    let report = root.output().layout_report()?;
    let panel = &report.nodes()[0].children()[0].children()[0];
    let InkExtent::Bounds(panel_ink) = panel.ink() else {
        panic!("expected local text ink");
    };
    let reference = root
        .elements()
        .iter()
        .find_map(|entry| entry.reference())
        .expect("local text pick reference");
    let metrics = root.output().text_metrics(reference)?;
    assert!(report.viewport().width() >= metrics.logical_bounds().width());
    assert!(report.viewport().height() >= metrics.logical_bounds().height());
    assert!(metrics.logical_bounds().width() >= panel_ink.width());
    assert!(report.viewport().height() > panel_ink.height());
    assert!(root.output().drawn_element(reference)?.width() > 0.0);

    let badge = |width: u32| -> lichtung_plot::Result<lichtung_plot::Canvas> {
        let group = Element::group([
            Element::path(Path2D::rect(0., 0., 12., 8.)?)
                .fill_paint(Color::rgb(255, 0, 0))
                .no_stroke(),
            Element::text("Hello"),
        ])
        .layout(BadgeLayout)?;
        grid_panel(group, theme.clone()).map(|canvas| canvas.width(width))
    };
    let wide = badge(60)?.render_for_picking()?;
    let narrow = badge(45)?.render_for_picking()?;
    assert_px(wide.output().layout_report()?.viewport().width(), 60.0);
    assert_px(narrow.output().layout_report()?.viewport().width(), 45.0);
    assert!(
        narrow.output().layout_report()?.viewport().height()
            > wide.output().layout_report()?.viewport().height()
    );
    let pixels = narrow.output().pixels()?;
    assert_eq!(sample(&pixels, 1., 1.), [255, 0, 0, 255]);
    assert_eq!(sample(&pixels, 1., 9.), [255, 255, 255, 255]);
    let text_ref = narrow
        .elements()
        .iter()
        .filter_map(|entry| entry.reference())
        .find(|reference| narrow.output().text_metrics(*reference).is_ok())
        .expect("badge text child reference");
    assert!(narrow.output().drawn_element(text_ref)?.width() > 0.0);
    let svg = narrow.output().encode(Format::svg().preserve_text(true))?;
    assert!(String::from_utf8_lossy(&svg).contains("Hello"));
    Ok(())
}

#[test]
fn responsive_nested_group_wraps_misses_and_stays_stack_safe() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        errors::{AddressRole::ComponentChild, DiagnosticKind::LayoutConflict, FitKind},
        layout::BadgeLayout,
        Color, Result,
    };
    type Out = Result<ComponentOutcome>;
    struct ReturnChild;
    impl ComponentLayout for ReturnChild {
        fn intrinsic(&self, c: &mut ComponentIntrinsicContext<'_>) -> Result<Requirements> {
            BadgeLayout.intrinsic(c)
        }
        fn measure(&self, c: &mut ComponentMeasureContext<'_>, k: Constraints) -> Out {
            c.measure_child(0, k)
        }
    }

    let theme = flat_theme()?;
    let rect = |w, b| -> Result<Element> {
        let p = Path2D::rect(0., 0., w, 8.)?;
        Ok(Element::path(p).fill_paint(Color::rgb(0, 0, b)).no_stroke())
    };
    let inner = Element::group([red(0., 0.)?, rect(28., 255)?]).layout(BadgeLayout)?;
    let outer = Element::group([rect(8., 0)?, inner.clone()]).layout(BadgeLayout)?;
    let nested = grid_panel(outer, theme.clone())?;
    let frame = nested.clone().width(28).render_for_picking()?;
    assert_px(frame.output().layout_report()?.viewport().height(), 32.0);
    assert_eq!(sample(&frame.output().pixels()?, 1., 25.), [0, 0, 255, 255]);
    assert_eq!(frame.hit_test((1., 25.))?.len(), 1);
    let err = nested.width(27).render().unwrap_err();
    let LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected miss");
    };
    let segs = reason
        .address
        .segments()
        .filter(|s| s.role == ComponentChild);
    let chain: Vec<_> = segs.map(|s| s.slot_index).collect();
    assert_eq!((reason.kind, chain), (FitKind::Constraint, vec![1, 1]));

    let bad = Element::group([inner.clone()]).layout(ReturnChild)?;
    let e = grid_panel(bad, theme.clone())?.render().unwrap_err();
    assert!(e.to_string().contains("without finishing"));
    let plain = Element::group([Element::group([inner])]).layout(BadgeLayout)?;
    assert!(grid_panel(plain, theme.clone()).is_err());

    let mut safe = red(0., 0.)?;
    for _ in 0..32 {
        safe = Element::group([safe]).layout(BadgeLayout)?;
    }
    let builder = std::thread::Builder::new().stack_size(1024 * 1024);
    let job_theme = theme.clone();
    let job = move || {
        grid_panel(safe, job_theme)?
            .size(240, 180)
            .render_for_picking()
    };
    builder.spawn(job).unwrap().join().unwrap()?;

    let mut deep = red(0., 0.)?;
    for _ in 0..48 {
        deep = Element::group([deep]).layout(BadgeLayout)?;
    }
    let builder = std::thread::Builder::new().stack_size(8 * 1024 * 1024);
    let job_theme = theme.clone();
    let job = move || {
        grid_panel(deep, job_theme)?
            .size(240, 180)
            .render_for_picking()
    };
    builder.spawn(job).unwrap().join().unwrap()?;

    let mut stress = red(0., 0.)?;
    for _ in 0..400 {
        stress = Element::group([stress]).layout(BadgeLayout)?;
    }
    let builder = std::thread::Builder::new().stack_size(1024 * 1024);
    let job = move || {
        grid_panel(stress, theme)?
            .size(240, 180)
            .render_for_picking()
    };
    if let Err(error) = builder.spawn(job).unwrap().join().unwrap() {
        assert!(
            error
                .to_string()
                .contains("insufficient thread stack space"),
            "{error}"
        );
    }
    Ok(())
}
