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
fn local_root_is_the_installed_element_in_grid_and_free_panels() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{DrawnSelector, ElementAttachment, ElementQuery, ElementRole, LayerSlot},
        layout::{LayoutRect, PanelPath},
    };
    let rect = Element::rect(0., 0., 12., 8.)?.name("mark")?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, rect)?;
    let mark = page.element_ref("mark")?;
    assert_eq!(
        page.element_ref(ElementQuery::root().panel(PanelPath::root().panel(0, 0)))?,
        mark
    );
    assert!(page.elements(LayerSlot::Added(0).into())?.is_empty());
    let info = page.element_info(&mark)?;
    assert_eq!(
        (info.role(), info.attachment()),
        (ElementRole::Rectangle, ElementAttachment::Panel)
    );
    assert!(info.parent().is_none() && info.layer_slot().is_none() && mark.layer_slot().is_none());
    let snapshot = page.read_element(&mark)?;
    assert!(snapshot.get_element().is_some());
    let remounted = Canvas::free()
        .size(120, 90)
        .panel_at(snapshot, ("place", LayoutRect::pixels(5., 8., 60., 40.)?))?;
    let other = remounted.element_ref(ElementQuery::root().panel("place".into()))?;
    let out = remounted.render()?;
    assert!(out.drawn_element(&mark).is_err());
    assert!(!out.drawn_element(&other)?.is_empty());
    assert!(out
        .select_drawn(&DrawnSelector::new().role(ElementRole::Layer))
        .is_err());
    Ok(())
}

#[test]
fn local_record_picks_keep_the_original_slot_without_a_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ElementQuery;
    let line = Element::segment(0., 0., 12., 8.)?.visible(true);
    let page = Canvas::grid(1, 1)?.size(120, 90).panel(0, 0, line)?;
    let root = page.element_ref(ElementQuery::root())?;
    let frame = page.render_for_picking()?;
    let record = frame.elements()[0].reference().unwrap();
    assert_eq!(record, &root.row_slot(0));
    assert_eq!(page.element_info(record)?.selection(), record.selection());
    assert_eq!(page.element_properties(&root)?.visible()?, Some(true));
    assert_eq!(page.element_properties(record)?.visible()?, None);
    assert!(page.read_element(record).is_err());
    assert!(page.element_info(&root.row_slot(1)).is_err());
    assert!(!frame.output().drawn_element(record)?.is_empty());
    Ok(())
}

#[test]
fn hidden_local_group_keeps_text_metadata_without_ink() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ElementQuery;
    let group = Element::group([Element::text("secret")]).visible(false);
    let page = Canvas::grid(1, 1)?.size(120, 90).panel(0, 0, group)?;
    let root = page.element_ref(ElementQuery::root())?;
    let label = page.element_ref(ElementQuery::children(&root))?;
    let frame = page.render_for_picking()?;
    assert!(frame.elements().is_empty());
    assert!(frame.output().text_metrics(&label)?.is_hidden());
    assert!(frame.output().text_outline(&label)?.is_empty());
    assert!(frame.output().drawn_element(&label).is_err());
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
    let page = Canvas::grid(1, 1)?.theme(theme.clone()).panel(
        0,
        0,
        Element::path(path).fill_paint(red).no_stroke(),
    )?;
    let mark = page.element_ref(lichtung_plot::elements::ElementQuery::root())?;
    let frame = page.render_for_picking()?;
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
    assert_eq!(hits[0].element().unwrap().declaration(), Some(&mark));
    assert!(hits[0].layer_slot().is_none());
    let frozen = frame.output().drawn_element(&mark)?;
    assert!(frozen.layer_slot().is_none());
    assert_px(frozen.width(), 20.0);
    assert_px(frozen.height(), 16.0);
    let duplicate = repeated
        .clone()
        .extend_path(&repeated)
        .fill_rule(FillRule::EvenOdd);
    let empty = Canvas::grid(1, 1)?.theme(theme).panel(
        0,
        0,
        Element::path(duplicate).fill_paint(red).no_stroke(),
    )?;
    let mark = empty.element_ref(lichtung_plot::elements::ElementQuery::root())?;
    let empty = empty.render_for_picking()?;
    assert!(empty.output().drawn_element(&mark)?.is_empty());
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
fn local_placement_reuses_the_selected_plan_and_mounted_children() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        elements::{ElementAttachment, ElementQuery},
        layout::{BadgeLayout, PanelPath, RectRef},
    };
    struct Badge(Arc<Mutex<Vec<Option<f64>>>>);
    impl ComponentLayout for Badge {
        fn intrinsic(
            &self,
            ctx: &mut ComponentIntrinsicContext<'_>,
        ) -> lichtung_plot::Result<Requirements> {
            BadgeLayout.intrinsic(ctx)
        }
        fn measure(
            &self,
            ctx: &mut ComponentMeasureContext<'_>,
            c: Constraints,
        ) -> lichtung_plot::Result<ComponentOutcome> {
            self.0.lock().unwrap().push(c.max_width);
            BadgeLayout.measure(ctx, c)
        }
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let badge = Element::group([
        red(-5., -1.)?.name("patch")?,
        Element::text("x").name("label")?,
    ])
    .layout(Badge(calls.clone()))?;
    let child = Canvas::free()
        .panel_placement((
            "key",
            Placement::boxed(&badge, (0., 0., 120., 48.))?.fit(ObjectFit::Fill),
        ))?
        .panel_placement(("note", Placement::at(badge, (0., 54.))?.width(18.)))?;
    let page = Canvas::grid(1, 2)?
        .size(400, 160)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let root = |column| {
        page.element_ref(
            ElementQuery::root().panel(PanelPath::from((0, column)).panel_named("key")),
        )
    };
    let group = root(1)?;
    let label = page.element_ref(ElementQuery::children(&group).name("label"))?;
    let info = page.element_info(&label)?;
    assert_eq!(info.attachment(), ElementAttachment::Panel);
    assert_eq!(info.parent(), Some(&group));
    assert!(page.read_element(&label)?.get_element().is_some());
    assert!(calls.lock().unwrap().is_empty());
    let out = page.render()?;
    let area = out.layout_report()?.rect(&RectRef::panel(group.panel()))?;
    let ink = out.text_metrics(&label)?.visible_bounds().unwrap();
    assert!(ink.left() > area.left() && ink.left() + ink.width() <= area.left() + area.width());
    assert!((out.text_outline(&label)?.bounds().unwrap().0 - ink.left()).abs() < 0.01);
    assert!((out.drawn_element(&label)?.width() - ink.width()).abs() < 0.01);
    let mut widths = std::mem::take(&mut *calls.lock().unwrap());
    widths.sort_by_key(Option::is_some);
    assert_eq!(widths, [None, None, Some(18.), Some(18.)]);
    let replaced = page.clone().set_panel(0, 0, child)?;
    assert!(replaced.element_info(&root(0)?).is_err());
    replaced.element_info(&label)?;
    Ok(())
}

#[test]
fn local_placement_live_copy_can_paint_below_its_supplier() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        elements::ElementQuery,
        layout::PanelOrder,
    };
    let page = Canvas::grid(1, 1)?
        .theme(flat_theme()?)
        .size(180, 100)
        .reserve(0, 0, (20., 20.))?
        .panel_placement((
            "source",
            Placement::in_slot(red(-3., -4.)?, 0, 0)?.fit(ObjectFit::Fill),
        ))?;
    let mark = page.element_ref(ElementQuery::root())?;
    let page = page.panel_placement(("copy", Placement::at(&mark, (0., 0.))?))?;
    assert!(page.clone().remove_free_panels(["source"]).is_err());
    assert!(page.render_for_picking()?.hit_test((90., 50.))?.is_empty());
    let moved = page.move_free_panels(["copy"], PanelOrder::Below)?;
    let frame = moved.render_for_picking()?;
    let hits = frame.hit_test((90., 50.))?;
    assert_eq!(hits[0].element().unwrap().reference(), Some(&mark));
    assert!(hits[0].layer_slot().is_none());
    let fragment = frame.output().drawn_element(&mark)?;
    assert_px(fragment.width(), 180.);
    let frozen = Canvas::free()
        .size(200, 120)
        .panel_placement(Placement::at(&fragment, (0., 0.))?)?;
    assert!(frozen.elements(ElementQuery::root())?.is_empty());
    let wrapped = grid_panel(Element::frozen(fragment), flat_theme()?)?;
    let fresh = wrapped.element_ref(ElementQuery::root())?;
    assert_ne!(mark, fresh);
    assert_px(wrapped.render()?.drawn_element(&fresh)?.width(), 180.);
    Ok(())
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

#[test]
fn allocated_center_keeps_a_flow_wrapped_at_the_aligned_width() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        layout::{BadgeLayout, LayoutRect, RectRef, TrackSize},
        AlignmentEdges, AlignmentOptions,
    };
    let flow = Element::group([red(0., 0.)?, Element::rect(0., 0., 28., 8.)?.no_stroke()])
        .layout(BadgeLayout)?;
    let key = Element::rect(0., 0., 5., 4.)?.no_stroke();
    let nested =
        Canvas::free().panel_at(&flow, ("badges", LayoutRect::fraction(0., 0., 1., 1.)?))?;
    let rows = Canvas::grid(2, 1)?
        .panel(0, 0, &nested)?
        .panel(1, 0, red(0., 0.)?)?;
    let grid = Canvas::grid(1, 1)?;
    for (page, needed, top) in [
        (grid.clone().panel(0, 0, flow)?, 20., 86.),
        (grid.clone().panel(0, 0, nested)?, 20., 86.),
        (grid.panel(0, 0, rows)?, 28., 84.),
    ] {
        let page = page
            .theme(flat_theme()?)
            .size(180, 200)
            .row_track(0, TrackSize::fixed(100.)?)?
            .name_panel(0, 0, "flow")?
            .panel_at(&key, ("column", LayoutRect::pixels(10., 120., 28., 40.)?))?
            .panel_at(&key, ("key", LayoutRect::pixels(90., top, 24., 104.)?))?
            .align_with(
                AxisRef::X,
                ["flow", "column"],
                AlignmentOptions::allocated(AlignmentEdges::Both),
            )?
            .align_with(
                AxisRef::Y,
                ["flow", "key"],
                AlignmentOptions::allocated(AlignmentEdges::Center),
            )?;
        let report = page.layout_report()?;
        let flow = report.rect(&RectRef::panel("flow"))?;
        let key = report.rect(&RectRef::panel("key"))?;
        assert_px(flow.width(), 28.);
        assert_px(flow.height(), needed);
        assert_px(
            flow.top() + flow.height() / 2.,
            key.top() + key.height() / 2.,
        );
    }
    Ok(())
}

#[test]
fn allocated_center_retains_a_measured_plan_but_can_adapt_to_less() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisRef,
        layout::{LayoutRect, RectRef, TrackSize},
        AlignmentEdges, AlignmentOptions,
    };

    struct Elastic(Arc<Mutex<Vec<Option<f64>>>>);
    impl ComponentLayout for Elastic {
        fn intrinsic(
            &self,
            _: &mut ComponentIntrinsicContext<'_>,
        ) -> lichtung_plot::Result<Requirements> {
            Requirements::new((12., 8.), (80., 50.), true)
        }

        fn measure(
            &self,
            ctx: &mut ComponentMeasureContext<'_>,
            limits: Constraints,
        ) -> lichtung_plot::Result<ComponentOutcome> {
            self.0.lock().unwrap().push(limits.max_height);
            assert_eq!(limits.max_width, Some(40.));
            if let ComponentOutcome::Miss(miss) = ctx.measure_child(0, limits)? {
                return Ok(ComponentOutcome::Miss(miss));
            }
            let height = limits.max_height.unwrap_or(20.).min(20.);
            let child = ctx.place(0, (0., height - 8.))?;
            ctx.finish((40., height), [child])
        }
    }

    for (fixed, top, height, expected) in [
        (false, 84., 20., vec![None]),
        (false, 92., 8., vec![None, Some(8.)]),
        (true, 92., 8., vec![Some(8.)]),
    ] {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flow = Element::group([red(0., 0.)?]).layout(Elastic(calls.clone()))?;
        let page = Canvas::grid(1, 1)?
            .theme(flat_theme()?)
            .row_track(0, TrackSize::fixed(100.)?)?
            .panel(0, 0, flow)?
            .name_panel(0, 0, "flow")?
            .panel_at(
                red(0., 0.)?,
                ("key", LayoutRect::pixels(0., top, 24., 120.)?),
            )?
            .panel_at(
                red(0., 0.)?,
                ("row", LayoutRect::pixels(0., 0., 24., 100.)?),
            )?
            .align_with(
                AxisRef::Y,
                ["flow", "row"],
                AlignmentOptions::allocated(AlignmentEdges::End),
            )?
            .align_with(
                AxisRef::Y,
                ["flow", "key"],
                AlignmentOptions::allocated(AlignmentEdges::Center),
            )?;
        let page = if fixed {
            page.size(40, 220)
        } else {
            page.width(40)
        };
        let report = page.layout_report()?;
        assert_px(report.rect(&RectRef::panel("flow"))?.height(), height);
        assert_eq!(*calls.lock().unwrap(), expected);
    }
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
    use lichtung_plot::elements::ElementQuery;
    use lichtung_plot::layout::{InkExtent, Rect};
    let theme = flat_theme()?;
    let layout = ProbeLayout::new((20., 15.));
    let child_slot = Arc::clone(&layout.child);
    let plan_slot = Arc::clone(&layout.plan);
    let item = red(0., 0.)?;
    let group = Element::group([item.clone(), item]).layout(layout)?;
    let canvas = grid_panel(group, theme.clone())?;
    let root = canvas.element_ref(ElementQuery::root())?;
    let children = canvas.elements(ElementQuery::children(&root))?;
    assert_ne!(children[0], children[1]);
    assert_eq!(canvas.element_info(&children[1])?.order(), 1);
    let copy = canvas.read_element(&root)?;
    assert!(plan_slot.lock().unwrap().is_none());
    let remounted = canvas.clone().set_panel(0, 0, copy)?;
    assert!(remounted.element_info(&children[1]).is_err());
    let _ = remounted.render_for_picking()?;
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
fn plot_component_gridline_roundtrip_keeps_breaks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{Axis, AxisInterval, AxisOptions, GridLines},
        output::Format,
        NumericValues, Plot,
    };
    let theme = flat_theme()?;
    let axis =
        Axis::bottom((0., 10.))?.options(AxisOptions::new().breaks([AxisInterval::open(3., 8.)?])?);
    let chart = || {
        Plot::scatter(
            NumericValues::new("x", [20., 40., 80.]),
            NumericValues::new("y", [0., 1., 4.]),
        )
        .theme(theme.clone())
        .size(680, 420)
    };
    let original = chart().component(GridLines::major(&axis))?;
    let copy = chart().component(original.get_components().get(0).unwrap())?;
    assert_eq!(
        original.render()?.encode(Format::svg())?,
        copy.render()?.encode(Format::svg())?
    );
    Ok(())
}

#[test]
fn plot_component_rail_cross_limits_reflow_and_preserve_failure_address(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisSide,
        errors::{AddressRole, DiagnosticKind, FitKind},
        layout::{BadgeLayout, ComponentOptions},
        Color, Element, NumericValues, Plot,
    };
    let theme = flat_theme()?;
    let el = |width: f64| -> lichtung_plot::Result<Element> {
        Ok(Element::rect(0., 0., width, 8.0)?
            .fill_paint(Color::rgb(253, 17, 31))
            .no_stroke())
    };
    let chart = || {
        Plot::scatter(
            NumericValues::new("x", [20., 40., 80.]),
            NumericValues::new("y", [0., 1., 4.]),
        )
        .theme(theme.clone())
    };
    let cross = chart()
        .component_with(
            Element::group([el(12.)?, el(28.)?]).layout(BadgeLayout)?,
            ComponentOptions::side(AxisSide::Right),
        )?
        .component_with(el(610.)?, ComponentOptions::side(AxisSide::Top))?;
    cross.clone().size(680, 420).layout_report()?;
    cross.clone().width(680).layout_report()?;
    let Err(err) = chart()
        .component_with(
            Element::group([el(100.)?, el(150.)?]).layout(BadgeLayout)?,
            ComponentOptions::side(AxisSide::Right),
        )?
        .size(230, 200)
        .render()
    else {
        panic!("constraint miss")
    };
    let DiagnosticKind::LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("layout")
    };
    assert_eq!(reason.kind, FitKind::Constraint);
    assert_eq!(
        reason
            .address
            .segments()
            .last()
            .map(|segment| (segment.role, segment.slot_index)),
        Some((AddressRole::ComponentRail, 0))
    );
    Ok(())
}

#[test]
fn plot_component_rail_fixed_right_track_stays_outside_plot() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        coordinates::AxisSide,
        layout::{ComponentOptions, LayoutRole, RectRef},
        Color, Element, NumericValues, Plot,
    };
    let theme = flat_theme()?;
    let rail = Element::rect(0., 0., 20., 10.0)?
        .fill_paint(Color::rgb(255, 0, 0))
        .no_stroke();
    let root = lichtung_plot::layout::PanelPath::root();
    let chart = || {
        Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .theme(theme.clone())
        .size(320, 240)
    };
    assert!(chart()
        .component(&rail)
        .err()
        .unwrap()
        .to_string()
        .contains("side"));
    let base = chart()
        .layout_report()?
        .rect(&RectRef::plot_area(root.clone()))?;
    let plot = chart().component_with(&rail, ComponentOptions::side(AxisSide::Right).gap(4.)?)?;
    let frame = plot.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let area = report.rect(&RectRef::plot_area(root))?;
    assert!((base.width() - area.width() - 24.0).abs() < 0.01);
    let rail = report.nodes()[0].children()[0]
        .children()
        .iter()
        .find(|node| node.role() == LayoutRole::ComponentRail)
        .expect("rail report")
        .allocated();
    assert!((rail.width() - 20.0).abs() < 0.01);
    assert!(rail.left() >= area.left() + area.width());
    assert_eq!(
        sample(&frame.output().pixels()?, rail.left() + 5., rail.top() + 5.),
        [255, 0, 0, 255]
    );
    Ok(())
}

#[test]
fn plot_component_rail_preserves_authored_element_identity() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisSide, Transform2D},
        elements::{ElementAttachment, ElementQuery, ElementRole, Layer, LayerSlot},
        layout::ComponentOptions,
        Element, NumericValues, Plot, Text,
    };
    let theme = flat_theme()?;
    let original = Element::text(Text::new("Original"))
        .transform(Transform2D::figure_px())
        .offset(85., 125.)?;
    let rail = Element::text(Text::new("RailText"));
    let plot = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .theme(theme)
    .size(320, 240)
    .add(Layer::new([original]))?
    .component_with(rail, ComponentOptions::side(AxisSide::Right))?;
    let roots = plot.elements(ElementQuery::root())?;
    assert_eq!(roots.len(), 3);
    assert_eq!(roots[0], plot.element_ref(LayerSlot::Primary)?);
    assert_eq!(roots[1], plot.element_ref(LayerSlot::Added(0))?);
    let text = plot.element_ref(ElementQuery::root().role(ElementRole::Text))?;
    assert_eq!(roots[2], text);
    let info = plot.element_info(&text)?;
    assert_eq!(info.attachment(), ElementAttachment::Component);
    assert_eq!(info.order(), 0);
    assert!(info.parent().is_none() && info.layer_slot().is_none());
    assert!(plot.read_element(&text)?.get_element().is_some());
    let frame = plot.render_for_picking()?;
    let refs: Vec<_> = frame
        .elements()
        .iter()
        .filter_map(|entry| entry.reference())
        .filter(|reference| frame.output().text_metrics(*reference).is_ok())
        .cloned()
        .collect();
    assert_eq!(refs.len(), 2);
    assert_ne!(refs[0], refs[1]);
    assert!(refs.contains(&text));
    for (index, reference) in refs.iter().enumerate() {
        let ink = frame
            .output()
            .drawn_element(reference)?
            .ink_bounds()
            .unwrap();
        let center = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
        let hits = frame.hit_test_with_radius(center, 3.0)?;
        assert!(hits
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(reference)));
        assert!(hits
            .iter()
            .all(|hit| { hit.element().and_then(|e| e.reference()) != Some(&refs[1 - index]) }));
    }
    let output = plot.render()?;
    for reference in &refs {
        assert_eq!(
            output.text_metrics(reference)?.visible_bounds(),
            frame.output().text_metrics(reference)?.visible_bounds()
        );
    }
    Ok(())
}

#[test]
fn grid_overwrite_cannot_retire_a_live_copy_through_a_covered_cell() -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::Placement, data::SourceRows, elements::ElementQuery};
    let child =
        Canvas::grid(1, 1)?.panel(0, 0, rail_plot().source_rows(SourceRows::new([7, 904])?))?;
    let page = Canvas::grid(1, 3)?
        .panel_span(0, 0, 1, 2, &child)?
        .panel(0, 2, &child)?;
    let source =
        page.element_ref(ElementQuery::root().panel(PanelPath::from((0, 0)).panel(0, 0)))?;
    let row = source.row_id(904);
    let mut page = page.panel_placement(("copy", Placement::at(&row, (12., 12.))?))?;
    page.place_panel(0, 2, 1, 1, &child, true)?;
    assert!(page.place_panel(0, 1, 1, 1, &child, true).is_err());
    page.element_info(&row)?;
    let page = page.remove_free_panels(["copy"])?.set_panel(0, 1, child)?;
    assert!(page.element_info(&row).is_err());
    Ok(())
}

#[test]
fn plot_component_members_follow_the_inset_mount_through_ancestor_replacement(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        elements::{ElementAttachment, ElementQuery, ElementRole},
        layout::{BadgeLayout, LayoutRect},
    };
    let badge = Element::group([
        Element::segment(0., 0., 16., 12.)?.visible(true),
        Element::text("signal").name("reading")?,
    ])
    .layout(BadgeLayout)?;
    let inset = rail_plot()
        .component_with(&badge, ComponentOptions::side(AxisSide::Right))?
        .component_with(Text::new("caption"), ComponentOptions::side(AxisSide::Left))?
        .component(Placement::boxed(&badge, (20., 24., 142., 58.))?.fit(ObjectFit::Fill))?
        .component_with(&badge, ComponentOptions::side(AxisSide::Top))?;
    let host = rail_plot().inset(inset, LayoutRect::fraction(0.08, 0.08, 0.86, 0.86)?)?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, host)?;
    let page = Canvas::grid(1, 2)?
        .size(1700, 860)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let frame = page.render_for_picking()?;
    let replaced = page.clone().set_panel(0, 0, child)?;
    let output = replaced.render()?;
    for column in 0..2 {
        let path = PanelPath::from((0, column)).panel(0, 0).inset(0);
        let roots = page.elements(ElementQuery::root().panel(path.clone()))?;
        assert_eq!(roots.len(), 4);
        assert_ne!(roots[1], roots[2]);
        for (group, order) in [(&roots[1], 0), (&roots[2], 2), (&roots[3], 3)] {
            assert_eq!(page.element_info(group)?.order(), order);
            assert!(page.read_element(group)?.get_element().is_some());
            let text = page.element_ref(ElementQuery::children(group).name("reading"))?;
            assert_eq!(text.panel(), &path);
            let info = page.element_info(&text)?;
            assert_eq!(info.parent(), Some(group));
            assert_eq!(info.attachment(), ElementAttachment::Component);
            assert_eq!(info.order(), 1);
            let line =
                page.element_ref(ElementQuery::children(group).role(ElementRole::Segment))?;
            let member = line.row_slot(0);
            assert_eq!(page.element_properties(&line)?.visible()?, Some(true));
            assert_eq!(page.element_info(&member)?.selection(), member.selection());
            assert!(page.read_element(&member).is_err());
            assert!(page.elements(ElementQuery::children(&member)).is_err());
            for r in [&member, &text] {
                assert!(frame.elements().iter().any(|e| e.reference() == Some(r)));
                assert!(!frame.output().drawn_element(r)?.is_empty());
                assert_eq!(replaced.element_info(r).is_ok(), column == 1);
                assert_eq!(output.drawn_element(r).is_ok(), column == 1);
            }
            let ink = frame
                .output()
                .text_metrics(&text)?
                .visible_bounds()
                .unwrap();
            let outline = frame.output().text_outline(&text)?.bounds().unwrap();
            assert!((outline.0 - ink.left()).abs() < 0.01);
            assert!((frame.output().drawn_element(&text)?.width() - ink.width()).abs() < 0.01);
            assert_eq!(output.text_metrics(&text).is_ok(), column == 1);
        }
    }
    Ok(())
}

#[test]
fn plot_component_rail_reflows_nested_responsive_group_in_nested_canvas(
) -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        coordinates::AxisSide,
        layout::{BadgeLayout, ComponentOptions, LayoutRole, PanelPath, RectRef},
        Color, Element, NumericValues, Plot,
    };
    let theme = flat_theme()?;
    let leaf = |width: f64| -> lichtung_plot::Result<Element> {
        Ok(Element::rect(0., 0., width, 8.0)?
            .fill_paint(Color::rgb(255, 0, 0))
            .no_stroke())
    };
    let inner = Element::group([leaf(20.)?, leaf(40.)?]).layout(BadgeLayout)?;
    let outer = Element::group([leaf(10.)?, inner]).layout(BadgeLayout)?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .theme(theme.clone())
    .component_with(outer, ComponentOptions::side(AxisSide::Right).gap(4.)?)?;
    let child = Canvas::grid(1, 1)?
        .theme(theme.clone())
        .panel(0, 0, plot)?
        .name_panel(0, 0, "plot")?;
    let parent = Canvas::grid(1, 1)?
        .theme(theme)
        .subgrid(0, 0, child)?
        .size(180, 240);
    let frame = parent.render_for_picking()?;
    let report = frame.output().layout_report()?;
    assert_px(report.viewport().width(), 180.0);
    let area = report.rect(&RectRef::plot_area(
        PanelPath::from((0, 0)).panel_named("plot"),
    ))?;
    let mut stack = vec![&report.nodes()[0]];
    let mut rail = None;
    while let Some(node) = stack.pop() {
        if node.role() == LayoutRole::ComponentRail {
            rail = Some(node.allocated());
        }
        stack.extend(node.children());
    }
    let rail = rail.expect("nested responsive rail");
    assert!(rail.width() < 72.0);
    assert!((rail.left() - (area.left() + area.width()) - 4.0).abs() < 0.01);
    assert_eq!(
        sample(&frame.output().pixels()?, rail.left() + 1., rail.top() + 1.),
        [255, 0, 0, 255]
    );
    Ok(())
}

use lichtung_plot::layout::{LayoutNode, LayoutReport, LayoutRole};

pub(super) fn nodes_by_role(report: &LayoutReport, role: LayoutRole) -> Vec<&LayoutNode> {
    fn visit<'a>(node: &'a LayoutNode, role: LayoutRole, out: &mut Vec<&'a LayoutNode>) {
        if node.role() == role {
            out.push(node);
        }
        for child in node.children() {
            visit(child, role, out);
        }
    }
    let mut nodes = Vec::new();
    for node in report.nodes() {
        visit(node, role, &mut nodes);
    }
    nodes
}

fn component_rails(report: &LayoutReport) -> Vec<&LayoutNode> {
    nodes_by_role(report, LayoutRole::ComponentRail)
}

#[test]
fn plot_component_text_rails_keep_labels_and_width_feedback() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::AxisSide,
        layout::{ComponentOptions, RectRef, TextPanel},
        output::Format,
        NumericValues, Plot, Text, TextTarget,
    };
    let theme = flat_theme()?;
    let chart = || {
        Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .theme(theme.clone())
    };
    let panel = TextPanel::new(
        Text::new("Panel title"),
        Text::new("Panel body wraps over several words at the assigned width"),
    )?;
    let output = chart()
        .component_with(
            Text::new("Side marker"),
            ComponentOptions::side(AxisSide::Right),
        )?
        .component_with(panel.clone(), ComponentOptions::side(AxisSide::Bottom))?
        .size(520, 360)
        .render()?;
    let report = output.layout_report()?;
    let rails = component_rails(report);
    assert_eq!(rails.len(), 2);
    let svg = output.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    for label in ["Side marker", "Panel title"] {
        let count = doc
            .descendants()
            .filter(|n| n.has_tag_name("text") && n.text() == Some(label))
            .count();
        assert_eq!(count, 1, "{label}");
    }
    for (rail, target) in [
        (rails[0], TextTarget::text_panel_body()),
        (rails[1], TextTarget::text_panel_title()),
        (rails[1], TextTarget::text_panel_body()),
    ] {
        let bounds = report.rect(&RectRef::panel(rail.owner().clone()))?;
        let ink = output
            .text_metrics_in(rail.owner(), target)?
            .page_ink_bounds()
            .unwrap();
        let quantum = 1.0 / 1024.0;
        assert!(ink.left() >= bounds.left() - quantum && ink.top() >= bounds.top() - quantum);
        assert!(
            ink.left() + ink.width() <= bounds.left() + bounds.width() + quantum
                && ink.top() + ink.height() <= bounds.top() + bounds.height() + quantum
        );
    }
    let rail_height = |width: u32| -> lichtung_plot::Result<f64> {
        let output = chart()
            .component_with(panel.clone(), ComponentOptions::side(AxisSide::Bottom))?
            .size(width, 400)
            .render()?;
        let report = output.layout_report()?;
        Ok(component_rails(report)
            .into_iter()
            .next()
            .expect("bottom rail")
            .allocated()
            .height())
    };
    assert!(rail_height(340)? > rail_height(720)?);
    Ok(())
}

#[test]
fn plot_component_guide_rails_key_owners_by_rail_and_plot_occurrence() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::AxisSide,
        formatting::NumericLabels,
        guides::{LegendGroup, LegendSymbol},
        layout::ComponentOptions,
        output::Format,
        scales::AlphaMapping,
        Canvas, Color, NumericFormat, NumericValues, Plot, TextTarget,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    let format = NumericFormat::default().set_function(move |_| {
        let call = seen.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(vec![
            format!("low{call}"),
            format!("high{call}"),
        ]))
    });
    let group = LegendGroup::alpha(
        AlphaMapping::Linear {
            domain: [1.0, 9.0],
            range: [0.1, 1.0],
        },
        LegendSymbol::line(Color::rgb(130, 0, 60)),
    )?
    .examples([1.0, 9.0])?
    .format(format);
    let plot = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [2.0, 3.0]),
    )
    .component_with(&group, ComponentOptions::side(AxisSide::Right).gap(6.0)?)?
    .component_with(&group, ComponentOptions::side(AxisSide::Left).gap(7.0)?)?;
    assert_eq!(
        plot.elements(lichtung_plot::elements::ElementQuery::root())?
            .len(),
        1
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let first = Canvas::grid(1, 1)?
        .panel(0, 0, &plot)?
        .name_panel(0, 0, "chart")?;
    let frame = Canvas::grid(2, 1)?
        .size(1200, 1010)
        .panel(0, 0, &first)?
        .panel(1, 0, &first)?
        .render_for_picking()?;
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    let output = frame.output();
    let svg = output.encode(Format::svg().preserve_text(true))?;
    let svg = String::from_utf8_lossy(&svg);
    for index in 0..4 {
        assert_eq!(svg.matches(&format!("high{index}")).count(), 1);
    }
    let report = output.layout_report()?;
    let rails = component_rails(report);
    assert_eq!(rails.len(), 4);
    for rail in rails {
        assert!(output
            .text_metrics_in(rail.owner(), TextTarget::guide_entry(0, 1))?
            .visible_bounds()
            .is_some());
    }
    Ok(())
}

#[test]
fn responsive_layout_moves_a_fixed_group_without_reflowing_its_labels() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::{Affine2D, Transform2D},
        layout::{BadgeLayout, Rect},
    };
    // The child transform doubles its local anchor, never the parent's
    // displacement when the stamp moves to the next line.
    let scaled = Transform2D::local().after(Affine2D::scale(2., 2.)?);
    let stamp = Element::group([
        Element::text("I").at((4., 8.), scaled)?,
        Element::text("Wide").at((8., 36.), Transform2D::local())?,
    ])
    .viewport(Rect::new(0., 0., 64., 48.)?);
    let badge = Element::group([red(0., 0.)?, stamp]).layout(BadgeLayout)?;
    let page = grid_panel(badge, flat_theme()?)?;
    let wide = page.clone().width(80).render_for_picking()?;
    let narrow = page.width(64).render()?;
    let mut widths = Vec::new();
    for id in wide.elements().iter().filter_map(|hit| hit.reference()) {
        let Ok(metrics) = wide.output().text_metrics(id) else {
            continue;
        };
        let a = metrics.page_logical_bounds().unwrap();
        let b = narrow.text_metrics(id)?.page_logical_bounds().unwrap();
        assert_px(a.left() - b.left(), 16.);
        assert_px(b.top() - a.top(), 12.);
        assert_px(a.width(), b.width());
        widths.push(b.width());
    }
    assert_eq!(widths.len(), 2);
    assert!(widths[0] < widths[1]);
    Ok(())
}

#[test]
fn local_path_label_keeps_its_curve_when_the_layout_wraps() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{ElementRole, Path2D},
        layout::{BadgeLayout, Rect},
        text::PathAlign,
    };
    let curve = Path2D::new()
        .move_to(0., 36.)?
        .quad_to(60., 12., 120., 36.)?;
    let label = Element::pathtext(curve, "Arch")
        .align(PathAlign::Center)
        .bend(true);
    let top = ComponentOptions::side(AxisSide::Top);
    // An implicit, host-dependent guide is not a local drawing.
    assert!(rail_plot()
        .component_with(Element::from(label.clone()), top)
        .is_err());
    let local = Element::from(label.transform(Transform2D::local()));
    let rail = rail_plot()
        .component_with(local.clone(), top)?
        .render_for_picking()?;
    let id = rail
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::PathText)
        .unwrap()
        .reference()
        .unwrap();
    let measured = rail.output().text_metrics(id)?;
    let path = measured.path().unwrap();
    assert!(path.length() > 120. && !path.units().is_empty());
    let badge = Element::group([red(0., 0.)?, local.viewport(Rect::new(0., 0., 120., 48.)?)])
        .layout(BadgeLayout)?;
    let page = grid_panel(badge, flat_theme()?)?;
    let wide = page.clone().width(136).render_for_picking()?;
    let narrow = page.width(120).render()?;
    let id = wide
        .elements()
        .iter()
        .find(|e| e.role() == ElementRole::PathText)
        .unwrap()
        .reference()
        .unwrap();
    let a = wide.output().text_metrics(id)?;
    let b = narrow.text_metrics(id)?;
    let a = a.path().unwrap();
    let b = b.path().unwrap();
    assert_eq!(a.interval(), path.interval());
    assert_eq!(a.interval(), b.interval());
    for ((x, y), (u, v)) in a.page_samples().into_iter().zip(b.page_samples()) {
        assert!((x - u - 16.).abs() < 0.001 && (v - y - 12.).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn responsive_nested_group_wraps_and_reports_real_miss_chain() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    use lichtung_plot::{
        elements::Path2D,
        errors::{AddressRole::ComponentChild, DiagnosticKind::LayoutConflict, FitKind},
        layout::BadgeLayout,
        Color,
    };
    let rect = |width: f64, blue: u8| -> lichtung_plot::Result<Element> {
        let path = Path2D::rect(0., 0., width, 8.)?;
        Ok(Element::path(path)
            .fill_paint(Color::rgb(0, 0, blue))
            .no_stroke())
    };
    let inner = Element::group([red(0., 0.)?, rect(28., 255)?]).layout(BadgeLayout)?;
    let outer = Element::group([rect(8., 0)?, inner]).layout(BadgeLayout)?;
    let nested = grid_panel(outer, flat_theme()?)?;
    let frame = nested.clone().width(28).render_for_picking()?;
    assert_px(frame.output().layout_report()?.viewport().height(), 32.0);
    assert_eq!(sample(&frame.output().pixels()?, 1., 25.), [0, 0, 255, 255]);
    assert_eq!(frame.hit_test((1., 25.))?.len(), 1);
    let err = nested.width(27).render().unwrap_err();
    let LayoutConflict { reason } = err.diagnostic().unwrap().kind() else {
        panic!("expected miss");
    };
    let chain: Vec<_> = reason
        .address
        .segments()
        .filter(|s| s.role == ComponentChild)
        .map(|s| s.slot_index)
        .collect();
    assert_eq!((reason.kind, chain), (FitKind::Constraint, vec![1, 1]));
    Ok(())
}

fn render_nested_on_stack(
    depth: usize,
    stack_bytes: usize,
    theme: Theme,
) -> lichtung_plot::Result<lichtung_plot::elements::PickFrame> {
    use lichtung_plot::layout::BadgeLayout;
    let mut element = red(0., 0.)?;
    for _ in 0..depth {
        element = Element::group([element]).layout(BadgeLayout)?;
    }
    let canvas = grid_panel(element, theme)?.size(240, 180);
    std::thread::Builder::new()
        .stack_size(stack_bytes)
        .spawn(move || canvas.render_for_picking())
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn responsive_nested_group_stack_failure_is_safe() -> lichtung_plot::Result<()> {
    use super::assets::sample;
    let theme = flat_theme()?;
    let frame = render_nested_on_stack(48, 8 * 1024 * 1024, theme.clone())?;
    assert_eq!(sample(&frame.output().pixels()?, 1., 1.), [255, 0, 0, 255]);
    if let Err(error) = render_nested_on_stack(400, 1024 * 1024, theme) {
        assert!(matches!(error, lichtung_plot::Error::Render(_)), "{error}");
    }
    Ok(())
}

#[test]
fn plot_component_fixed_rails_keep_viewport_readback_and_callback_counts(
) -> lichtung_plot::Result<()> {
    use super::assets::rgba_png;
    use lichtung_plot::{
        composition::{ComposeOptions, Composite, ImageAsset, Placement},
        coordinates::AxisSide,
        layout::{ComponentOptions, InkExtent, PaintRole},
        NumericFormat, Plot,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let theme = flat_theme()?;
    let chart = || {
        Plot::scatter(
            NumericValues::new("x", [0.0, 1.0]),
            NumericValues::new("y", [0.0, 1.0]),
        )
        .theme(theme.clone())
        .size(360, 240)
    };
    let base = ImageAsset::from_png_bytes(&rgba_png(20, 10, &[0, 255, 0, 255].repeat(200)))?;
    let chip = ImageAsset::from_png_bytes(&rgba_png(4, 4, &[0, 0, 255, 255].repeat(16)))?;
    let composite = Composite::with_options(
        &base,
        [Placement::at(&chip, (-3., -2.))?],
        ComposeOptions {
            expand_canvas: true,
        },
    )?;
    let plot = chart().component_with(
        &composite,
        ComponentOptions::side(AxisSide::Right).gap(4.0)?,
    )?;
    let view = plot.get_components().get(0).unwrap();
    assert_eq!(view.get_composite().map(Composite::width), Some(23.0));
    let carried = chart().component(view)?;
    let carried_view = carried.get_components().get(0).unwrap();
    assert_eq!(
        carried_view.get_composite().map(Composite::width),
        Some(23.0)
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let supplier = chart().x_tick_format(NumericFormat::default().value_function(move |context| {
        counter.fetch_add(1, Ordering::Relaxed);
        context.format_builtin()
    }));
    let frozen = supplier.render()?;
    let prepared = calls.load(Ordering::Relaxed);
    assert!(prepared > 0);
    let host =
        carried.component_with(&frozen, ComponentOptions::side(AxisSide::Bottom).gap(2.0)?)?;
    let output = host.render()?;
    assert_eq!(calls.load(Ordering::Relaxed), prepared);
    let report = output.layout_report()?;
    let rails = component_rails(report);
    assert_eq!(rails.len(), 2);
    assert_ne!(rails[0].owner(), rails[1].owner());
    assert!(rails
        .iter()
        .all(|rail| matches!(rail.ink(), InkExtent::Bounds(_))));
    for rail in rails {
        assert!(report.paint_order().iter().any(|batch| {
            batch.owner() == rail.owner() && batch.role() == PaintRole::FrozenPanel
        }));
    }
    Ok(())
}

#[test]
fn image_rail_renders_the_pixels_captured_at_attachment() -> lichtung_plot::Result<()> {
    use super::assets::rgba_png;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("rail.png");
    let blue = [0, 0, 255, 255];
    std::fs::write(&path, rgba_png(8, 4, &blue.repeat(32)))?;
    let plot = rail_plot()
        .size(420, 300)
        .component_with(&path, ComponentOptions::side(AxisSide::Left))?;
    std::fs::remove_file(path)?;
    let output = plot.render()?;
    let rails = component_rails(output.layout_report()?);
    let InkExtent::Bounds(rect) = rails[0].ink() else {
        panic!("missing image rail");
    };
    assert_eq!(
        super::assets::sample(&output.pixels()?, rect.left() + 4., rect.top() + 2.),
        blue
    );
    Ok(())
}

use lichtung_plot::{
    coordinates::{Axis, AxisOptions, AxisRef, AxisSide, AxisTick, AxisValue, MajorTicks, Ticks},
    guides::GuideHit,
    layout::{ComponentOptions, InkExtent, PanelPath, RectRef},
    Text, TextTarget,
};

fn rail_plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [100., 110.]),
        NumericValues::new("y", [1., 4.]),
    )
}

#[test]
fn plot_component_top_axis_picks_reversed_tick_on_final_span() -> lichtung_plot::Result<()> {
    let axis = Axis::top((0., 10.))?
        .options(AxisOptions::new().reversed(true))
        .major(MajorTicks::exact([
            AxisTick::new(0., "zero"),
            AxisTick::new(2., "two"),
            AxisTick::new(6., "six"),
            AxisTick::new(10., "ten"),
        ]));
    let frame = rail_plot()
        .component(axis)?
        .component_with(
            Text::new("reference"),
            ComponentOptions::side(AxisSide::Right),
        )?
        .size(740, 520)
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let area = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let spines = nodes_by_role(report, LayoutRole::AxisSpine);
    let [spine] = spines.as_slice() else {
        panic!("expected one rail spine")
    };
    assert_px(spine.allocated().left(), area.left());
    assert_px(spine.allocated().width(), area.width());

    let ink = out
        .text_metrics_in(spine.owner(), TextTarget::tick_label(AxisRef::X, 1))?
        .page_ink_bounds()
        .unwrap();
    let point = (
        area.left() + 0.8 * area.width(),
        ink.top() + ink.height() / 2.,
    );
    let tick = rail_tick(&frame, spine.owner(), point)?;
    assert!(!tick.is_minor() && tick.source_index() == 1);
    assert_eq!(tick.value(), Some(&AxisValue::Numeric(2.)));
    Ok(())
}

#[test]
fn plot_component_left_tick_rail_clears_grid_y_title() -> lichtung_plot::Result<()> {
    let plot = rail_plot().component(Ticks::major(&Axis::left((1., 5.))?))?;
    let out = Canvas::grid(1, 1)?.panel(0, 0, plot)?.render()?;
    let rail = component_rails(out.layout_report()?)[0].allocated();
    let title = out
        .text_metrics_in(&(0, 0).into(), TextTarget::axis_title(AxisRef::Y))?
        .page_ink_bounds()
        .unwrap();
    assert!(rail.left() + rail.width() <= title.left());
    Ok(())
}

#[test]
fn plot_component_axis_rails_share_both_endpoint_margins() -> lichtung_plot::Result<()> {
    let label = "A".repeat(40);
    let ticks = |left: &str, right: &str| {
        MajorTicks::exact([
            AxisTick::new(0., left),
            AxisTick::new(5., "middle"),
            AxisTick::new(10., right),
        ])
    };
    let out = rail_plot()
        .component(Axis::bottom((0., 10.))?.major(ticks(&label, "end")))?
        .component(Axis::top((0., 10.))?.major(ticks("start", &label)))?
        .render()?;
    let rails = component_rails(out.layout_report()?);
    assert_eq!(rails.len(), 2);
    for rail in rails {
        let track = rail.allocated();
        let InkExtent::Bounds(ink) = rail.ink() else {
            panic!("missing ruler ink")
        };
        assert!(ink.left() >= track.left());
        assert!(ink.left() + ink.width() <= track.left() + track.width());
    }
    Ok(())
}

pub(super) fn rail_tick(
    frame: &lichtung_plot::elements::PickFrame,
    owner: &PanelPath,
    point: (f64, f64),
) -> lichtung_plot::Result<lichtung_plot::guides::AxisTickHit> {
    let hits = frame.hit_test_with_radius(point, 2.)?;
    let hit = hits.iter().find(|hit| hit.panel() == owner).unwrap();
    let Some(GuideHit::AxisTick(tick)) = hit.guide() else {
        panic!("missing rail tick at {point:?}")
    };
    Ok(tick.clone())
}

#[test]
fn plot_component_borrows_later_plot_once_for_both_tick_levels() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{MinorTicks, TickGeneration},
        layout::LayoutRect,
    };
    use std::sync::{Arc, Mutex};

    let spans = Arc::new(Mutex::new(Vec::new()));
    let calls = spans.clone();
    let source = rail_plot()
        .x_limits(100., 110.)
        .x_reversed(true)
        .x_tick_generation(TickGeneration::function(move |ctx| {
            let mut selected = calls.lock().unwrap();
            assert!(
                !selected.contains(&ctx.span()),
                "repeated supplier selection"
            );
            selected.push(ctx.span());
            Ok(vec![100., 102., 110.].into())
        }))
        .x_minor_ticks(MinorTicks::positions([99., 103.])?);
    let axis = Axis::from_panel("source", AxisRef::X);
    let host = rail_plot()
        .component_with(&axis, ComponentOptions::side(AxisSide::Top).gap(5.)?)?
        .component(Ticks::minor(&axis))?;
    let page = Canvas::free()
        .size(1600, 700)
        .panel_at(host, ("host", LayoutRect::pixels(0., 0., 550., 560.)?))?
        .panel_at(
            source,
            ("source", LayoutRect::pixels(600., 0., 900., 560.)?),
        )?;
    assert!(page.clone().remove_free_panels(["source"]).is_err());
    assert!(page
        .clone()
        .replace_free_panel("source", rail_plot())
        .is_err());

    let frame = page.render_for_picking()?;
    let report = frame.output().layout_report()?;
    let host = report.rect(&RectRef::plot_area("host"))?;
    let source = report.rect(&RectRef::plot_area("source"))?;
    let calls = spans.lock().unwrap();
    assert!(calls.contains(&source.width()) && !calls.contains(&host.width()));
    let spines = nodes_by_role(report, LayoutRole::AxisSpine);
    let [major, minor] = spines.as_slice() else {
        panic!("expected both borrowed rails")
    };
    for (spine, fraction, value, offset) in [(*major, 0.8, 102., -2.), (*minor, 0.7, 103., 2.)] {
        let pt = (
            host.left() + host.width() * fraction,
            spine.allocated().top() + offset,
        );
        let tick = rail_tick(&frame, spine.owner(), pt)?;
        assert_eq!(tick.is_minor(), offset > 0.);
        assert_eq!(tick.source_index(), 1);
        assert_eq!(tick.value(), Some(&AxisValue::Numeric(value)));
    }
    Ok(())
}

#[test]
fn plot_component_borrows_inset_secondary_text_and_instant() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{TimeValues, Timestamp},
        elements::Overlay,
        layout::LayoutRect,
    };

    let at = |offset| Timestamp::from_unix_ns(1_830_000_000_000_000_000_i128 + offset);
    let top = AxisRef::secondary(AxisSide::Top, 0);
    let clock = Plot::line(
        TimeValues::new("time", [at(0)?, at(13)?])?,
        NumericValues::new("y", [1., 4.]),
    )
    .x_limits(at(0)?, at(13)?)
    .x_reversed(true)
    .x_ticks(vec![
        (at(0)?, Text::new("start")),
        (at(2)?, Text::math("t_2")),
    ]);
    let source = rail_plot().overlay_with(clock, Overlay::default().x_axis(top.clone()))?;
    let inner = Canvas::grid(1, 1)?.panel(
        0,
        0,
        rail_plot().inset(source, LayoutRect::fraction(0.02, 0.02, 0.96, 0.96)?)?,
    )?;
    let path = PanelPath::from("inner").panel(0, 0).inset(0);
    let axis = Axis::from_panel(&path, top.clone());
    let frame = Canvas::grid(1, 2)?
        .size(1600, 660)
        .panel(0, 0, inner)?
        .name_panel(0, 0, "inner")?
        .panel(0, 1, rail_plot().component(Ticks::major(&axis))?)?
        .render_for_picking()?;
    let out = frame.output();
    let report = out.layout_report()?;
    let host = report.rect(&RectRef::plot_area((0, 1)))?;
    let owner = component_rails(report)[0].owner();
    let target = TextTarget::tick_label(top.clone(), 1);
    let label = out.text_metrics_in(owner, target.clone())?;
    assert_eq!(
        label.logical_bounds(),
        out.text_metrics_in(&path, target)?.logical_bounds()
    );
    let ink = label.page_ink_bounds().unwrap();
    let pt = (
        host.left() + host.width() * 11. / 13.,
        ink.top() + ink.height() / 2.,
    );
    let tick = rail_tick(&frame, owner, pt)?;
    assert_eq!(tick.axis(), &top);
    assert_eq!(tick.value(), Some(&AxisValue::Instant(at(2)?)));
    Ok(())
}

#[test]
fn scientific_panel_reads_follow_surviving_children_and_current_bindings(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        elements::{ElementEdit, ElementQuery as Q, LayerOrder},
        scales::SizeScale,
        Layer,
    };
    let layer = Layer::new([Element::point().name("a")?, Element::point().name("b")?])
        .x(NumericValues::new("x", [1., 2.]))?
        .y(NumericValues::new("y", [2., 4.]))?
        .point_size(NumericValues::new("size", [3., 6.]), SizeScale::default())?;
    for canvas in [
        Canvas::grid(1, 1)?.panel(0, 0, &layer)?,
        Canvas::free().panel_placement(Placement::boxed(&layer, (10., 10., 300., 200.))?)?,
    ] {
        let head = canvas.element_ref(Q::root())?;
        let a = canvas.element_ref(Q::children(&head).name("a"))?;
        let b = canvas.element_ref(Q::children(&head).name("b"))?;
        assert!(canvas
            .read_element(&b)?
            .properties()
            .point_size_mapped()?
            .is_none());
        let moved = canvas
            .clone()
            .move_elements([b.clone()], LayerOrder::Below)?;
        assert_eq!(moved.element_info(&b)?.order(), 0);
        assert_eq!(canvas.element_info(&b)?.order(), 1);
        let unique = moved.remove_elements([a.clone()])?;
        assert!(unique.read_element(&a).is_err());
        let original = unique.read_element(&b)?;
        assert!(original.properties().point_size_mapped()?.is_some());
        let fixed = unique.edit_elements([b.clone()], ElementEdit::point_size(7.)?)?;
        let current = fixed.read_element(&b)?;
        let hidden = fixed.edit_elements([head.clone()], ElementEdit::visible(false))?;
        let detached = Plot::drawing()
            .add(original)?
            .add(current)?
            .add(hidden.read_element(&b)?)?;
        let layers = detached.elements(Q::root())?;
        assert!(detached
            .element_properties(&layers[0])?
            .point_size_mapped()?
            .is_some());
        let second = detached.element_properties(&layers[1])?;
        assert!(second.point_size_mapped()?.is_none());
        assert_eq!(second.point_size()?, Some(7.));
        assert_eq!(
            detached.element_properties(&layers[2])?.visible()?,
            Some(false)
        );
        assert!(hidden
            .remove_elements([head])?
            .elements(Q::root())?
            .is_empty());
    }
    Ok(())
}

#[test]
fn scientific_panel_layer_rows_follow_the_record_leaf_birth() -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::Placement, elements::ElementQuery as Q, Layer};
    let record = Element::segments([0., 1.], [1., 2.], [1., 2.], [2., 3.])?;
    let layer = Layer::new([record.clone()]);
    for canvas in [
        Canvas::grid(1, 1)?.panel(0, 0, &layer)?,
        Canvas::free().panel_placement(Placement::boxed(&layer, (10., 10., 300., 200.))?)?,
    ] {
        let head = canvas.element_ref(Q::root())?;
        let child = canvas.element_ref(Q::children(&head))?;
        let row = head.row_slot(1);
        canvas.element_info(&row)?;
        let changed = canvas.clone().replace_element(&child, record.clone())?;
        assert!(changed.element_info(&row).is_err());
        changed.element_info(&changed.element_ref(Q::root())?.row_slot(1))?;
        canvas.element_info(&row)?;
    }
    Ok(())
}

#[test]
fn trained_panel_keeps_the_supplied_root_and_its_real_text_rows() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        elements::{
            DrawnSelector, ElementAttachment, ElementEdit, ElementQuery, ElementRole, LayerSlot,
        },
        layout::LayoutRect,
        Layer,
    };
    let layer = Layer::new([Element::text("").name("caption")?])
        .x(NumericValues::new("x", [1., 2., 3.]))?
        .y(NumericValues::new("y", [2., 3., 5.]))?
        .text(CategoryValues::new("labels", ["a", "b", "c"])?)?
        .source_rows(SourceRows::new([3, 71, 2])?)?;
    let drawing = Plot::drawing().add(layer.clone())?;
    let sheet = Canvas::grid(1, 3)?
        .panel_span(0, 0, 1, 2, layer)?
        .panel(0, 2, drawing)?;
    let direct = ElementQuery::root().panel((0, 0).into());
    let root = sheet.element_ref(direct.clone())?;
    assert_eq!(sheet.plot_anchor(root.panel()), None);
    assert!(sheet.elements(direct.slot(LayerSlot::Added(0)))?.is_empty());
    assert!(sheet.read_element(&root)?.get_layer().is_some());
    let plotted = sheet.element_ref(ElementQuery::root().panel((0, 2).into()))?;
    assert_eq!(plotted.layer_slot(), Some(LayerSlot::Added(0)));
    assert_eq!(
        sheet.element_info(&plotted)?.attachment(),
        ElementAttachment::Scientific
    );
    let text = sheet.element_ref(ElementQuery::children(&root))?;
    assert_eq!(sheet.element_info(&text)?.parent(), Some(&root));
    sheet.get_recipe()?.style()?;

    let page = Canvas::free().size(480, 320).panel_at(
        sheet.read_element(&text)?,
        ("labels", LayoutRect::pixels(10., 10., 360., 220.)?),
    )?;
    page.get_recipe()?.style()?;
    let item = page.element_ref("caption")?;
    let info = page.element_info(&item)?;
    assert_eq!(
        (info.role(), info.attachment()),
        (ElementRole::Text, ElementAttachment::Panel)
    );
    assert!(info.parent().is_none() && item.layer_slot().is_none());
    assert!(!info.data_roles().is_empty());
    for role in page.data_roles()? {
        assert_eq!(role.reference().owner(), Some(&item));
        page.data(role.reference())?;
    }
    assert!(page.read_element(&item)?.get_element().is_some());
    let row = item.row_id(71);
    let page = page.edit_elements([row.clone()], [ElementEdit::text("sample")])?;
    let frame = page.render_for_picking()?;
    let picked = frame
        .elements()
        .iter()
        .find(|p| p.reference() == Some(&row))
        .unwrap();
    assert_eq!(picked.source_rows().unwrap().get(0), Some(71));
    let out = frame.output();
    assert!(!out.text_metrics(&row)?.is_hidden());
    assert!(!out.text_outline(&row)?.is_empty());
    assert!(!out.drawn_element(&row)?.is_empty());
    assert!(out
        .select_drawn(&DrawnSelector::new().role(ElementRole::Layer))
        .is_err());
    let replaced = page
        .clone()
        .replace_element(&item, page.read_element(&item)?)?;
    assert!(replaced.element_info(&row).is_err());
    let fresh = replaced.element_ref("caption")?;
    replaced.element_info(&fresh.row_id(71))?;
    let removed = page.remove_elements([item.clone()])?;
    assert!(removed.elements(ElementQuery::root())?.is_empty());
    assert!(removed.element_info(&item).is_err());
    Ok(())
}

#[test]
fn primary_snapshot_places_only_the_selected_family_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::SourceRows,
        elements::{ElementAttachment, ElementQuery, ElementRole, LayerSlot},
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 4., 8.]),
    )
    .x_scale(lichtung_plot::coordinates::AxisScale::Log10)
    .source_rows(SourceRows::new([10, 52, 90])?)
    .add_named(Element::text("sibling"), "note")?;
    let primary = plot.read_element(&plot.element_ref(LayerSlot::Primary)?)?;
    let page = Canvas::grid(1, 1)?.size(400, 250).panel(0, 0, primary)?;
    let root = page.element_ref(ElementQuery::root())?;
    assert!(page.elements(LayerSlot::Primary.into())?.is_empty());
    let point = page.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    assert_eq!(
        page.element_info(&point)?.attachment(),
        ElementAttachment::Panel
    );
    let frame = page.render_for_picking()?;
    let hit = frame
        .elements()
        .iter()
        .find(|p| p.reference() == Some(&point.row_id(52)))
        .unwrap();
    assert_eq!(hit.layer_slot(), None);
    assert_eq!(frame.output().drawn_element(&root)?.layer_slot(), None);
    assert!(!frame.output().drawn_element(&point.row_id(52))?.is_empty());
    Ok(())
}

#[test]
fn direct_root_replacement_keeps_the_mount_name_not_the_donor_name() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementQuery, LayerSlot},
        layout::LayoutRect,
        Layer,
    };

    let layer = Layer::new([Element::point().name("dot")?])
        .name("samples")?
        .x(NumericValues::new("x", [1., 2.]))?
        .y(NumericValues::new("y", [3., 4.]))?;
    let page = Canvas::free().panel_at(
        layer.clone(),
        ("chart", LayoutRect::pixels(0., 0., 300., 200.)?),
    )?;
    let root = page.element_ref("samples")?;
    let child = page.element_ref(ElementQuery::children(&root).name("dot"))?;
    let grid = Canvas::grid(1, 1)?.panel(0, 0, page.read_element(&child)?)?;
    let dot = grid.element_ref("dot")?;
    assert!(grid.clone().replace_element(&dot, layer.clone()).is_err());
    assert!(page
        .clone()
        .replace_element(&root, Element::point())
        .is_err());
    assert!(page.clone().replace_element(&root, Layer::new([])).is_err());
    let grid = grid.replace_element(&dot, Element::point_at(5., 6.)?.name("incoming")?)?;
    assert!(grid.element_info(&dot).is_err());
    let fresh = grid.element_ref("dot")?;
    assert_eq!(
        grid.read_element(&fresh)?.get_element().unwrap().get_name(),
        Some("dot")
    );

    let page = page.replace_element(&root, layer.name("donor")?)?;
    assert!(page.element_info(&root).is_err() && page.element_info(&child).is_err());
    let fresh = page.element_ref("samples")?;
    assert_eq!(fresh.panel(), root.panel());
    assert_eq!(
        page.read_element(&fresh)?.get_layer().unwrap().get_name(),
        Some("samples")
    );
    let scatter = Plot::scatter(
        NumericValues::new("x", [3., 4.]),
        NumericValues::new("y", [4., 5.]),
    );
    let primary = scatter.read_element(&scatter.element_ref(LayerSlot::Primary)?)?;
    let anonymous = Canvas::grid(1, 1)?.panel(0, 0, &primary)?;
    let original = anonymous.element_ref(ElementQuery::root())?;
    let replaced = anonymous.replace_element(&original, page.read_element(&fresh)?)?;
    let current = replaced.element_ref(ElementQuery::root())?;
    assert_eq!(replaced.element_info(&current)?.name(), None);
    let page = page.replace_element(&fresh, primary)?;
    let scientific = page.element_ref("samples")?;
    assert_eq!(scientific.layer_slot(), None);
    assert_eq!(
        page.read_element(&scientific)?
            .get_layer()
            .unwrap()
            .get_name(),
        Some("samples")
    );
    Ok(())
}

#[test]
fn floating_elements_move_with_their_targets_between_fixed_slots() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        elements::{ElementQuery as Q, LayerOrder},
        Color,
    };
    let patch = Element::rect(0., 0., 24., 16.)?
        .fill_paint(Color::rgb(10, 90, 120))
        .no_stroke();
    let side = ComponentOptions::side(AxisSide::Right);
    let plot = rail_plot()
        .component_with(Element::text("left"), side)?
        .component(Placement::at(&patch, (20., 20.))?)?
        .component(Placement::at(Text::new("fixed"), (90., 90.))?)?
        .component(Placement::boxed(&patch, (28., 20., 24., 16.))?)?
        .component_with(Element::text("right"), side)?;
    let roots = plot.elements(Q::root())?;
    let [_, rail, a, b, last] = roots.as_slice() else {
        panic!()
    };
    assert!(plot
        .clone()
        .move_elements([a.clone()], LayerOrder::after(rail))
        .is_err());
    assert!(plot
        .clone()
        .move_elements([rail.clone(), b.clone()], LayerOrder::Above)
        .is_err());
    let old = plot.render_for_picking()?;
    let moved = plot.move_elements([a.clone()], LayerOrder::Above)?;
    assert_eq!(moved.element_info(b)?.order(), 1);
    assert_eq!(moved.element_info(a)?.order(), 3);
    let new = moved.render_for_picking()?;
    for (frame, top) in [(&old, b), (&new, a)] {
        let area = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        let hit = frame.hit_test((area.left() + 32., area.top() + 26.))?;
        assert_eq!(hit[0].element().unwrap().reference(), Some(top));
        let ink = frame.output().drawn_element(a)?.ink_bounds().unwrap();
        assert_px(ink.left(), area.left() + 20.);
    }
    let short = moved.remove_elements([rail.clone()])?;
    assert_eq!(short.element_info(a)?.order(), 2);
    let short = short.remove_elements([b.clone()])?;
    assert_eq!(short.element_info(last)?.order(), 2);
    let frozen = Element::frozen(old.output().drawn_element(b)?);
    let edited = short
        .replace_element(last, frozen.clone())?
        .replace_element(a, frozen)?;
    let fresh = edited.elements(Q::root())?[1].clone();
    assert_eq!(edited.element_info(&fresh)?.order(), 1);
    assert!(edited.element_info(a).is_err() && old.output().drawn_element(&fresh).is_err());
    let out = edited.render()?;
    assert!(!out.drawn_element(&fresh)?.is_empty() && out.drawn_element(b).is_err());
    let rail = &edited.elements(Q::root())?[2];
    let bounds = out.drawn_element(rail)?.ink_bounds().unwrap();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    assert!(bounds.left() >= area.left() + area.width());
    assert_eq!((bounds.width(), bounds.height()), (24., 16.));
    Ok(())
}

#[test]
fn element_rail_roots_move_with_their_options_and_compact_without_rebinding(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{ElementQuery as Q, LayerOrder, LayerSlot};
    let a = Element::group([Element::text("reading")]).name("a")?;
    let plot = rail_plot()
        .component_with(&a, ComponentOptions::side(AxisSide::Left).gap(7.)?)?
        .component_with(
            Text::new("caption"),
            ComponentOptions::side(AxisSide::Bottom),
        )?
        .component_with(Element::text("b"), ComponentOptions::side(AxisSide::Right))?
        .component_with(Element::text("c"), ComponentOptions::side(AxisSide::Top))?;
    let roots = plot.elements(Q::root())?;
    let [primary, first, b, c] = roots.as_slice() else {
        panic!()
    };
    let old_child = plot.element_ref(Q::children(first))?;
    let old = plot.render()?;
    plot.clone().move_elements([], LayerOrder::before(first))?;
    assert!(plot
        .clone()
        .replace_element(
            first,
            Element::text("hosted").transform(lichtung_plot::coordinates::Transform2D::data())
        )
        .is_err());
    for order in [
        LayerOrder::before(primary),
        LayerOrder::after(LayerSlot::Primary),
        LayerOrder::after(first),
        LayerOrder::before(&old_child),
    ] {
        assert!(plot.clone().move_elements([first.clone()], order).is_err());
    }
    assert!(plot
        .clone()
        .remove_elements([first.clone(), old_child.clone()])
        .is_err());
    let moved = plot.move_elements([c.clone(), b.clone()], LayerOrder::before(first))?;
    assert_eq!(
        moved.elements(Q::root())?,
        [primary.clone(), b.clone(), c.clone(), first.clone()]
    );
    let views = moved.get_components();
    assert!(views.get(1).unwrap().get_text().is_some());
    assert_eq!(views.get(0).unwrap().get_side(), Some(AxisSide::Right));
    assert_eq!(views.get(2).unwrap().get_side(), Some(AxisSide::Top));
    assert_eq!(moved.element_info(first)?.order(), 3);
    assert_eq!(moved.element_info(&old_child)?.parent(), Some(first));
    let new = moved.replace_element(first, a.name("ignored")?)?;
    let fresh = new.element_ref("a")?;
    let fresh_child = new.element_ref(Q::children(&fresh))?;
    assert_ne!(fresh_child, old_child);
    assert!(new.element_info(first).is_err() && new.read_element(&old_child).is_err());
    assert_eq!(new.element_info(&fresh)?.order(), 3);
    assert!(new
        .clone()
        .move_elements([], LayerOrder::before(first))
        .is_err());
    let view = new.get_components().get(3).unwrap();
    assert_eq!(view.get_side(), Some(AxisSide::Left));
    assert_px(view.get_gap(), 7.);
    assert!(old.drawn_element(&old_child).is_ok() && old.drawn_element(&fresh_child).is_err());
    let short = new
        .remove_elements([c.clone(), b.clone()])?
        .component_with(
            Element::text("end").name("end")?,
            ComponentOptions::side(AxisSide::Top),
        )?;
    assert!(short.get_components().get(0).unwrap().get_text().is_some());
    assert_eq!(short.element_info(&fresh)?.order(), 1);
    assert_eq!(short.element_info(&short.element_ref("end")?)?.order(), 2);
    assert!(short.element_info(b).is_err() && short.element_info(c).is_err());
    let output = short.render()?;
    assert!(output
        .text_metrics(&fresh_child)?
        .visible_bounds()
        .is_some());
    assert!(output.drawn_element(&old_child).is_err());
    Ok(())
}

#[test]
fn element_component_inset_edits_share_the_scientific_transaction() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEdit as Edit, ElementQuery as Q, LayerOrder, LayerSlot},
        layout::{BadgeLayout, LayoutRect},
        output::Format,
        Layer,
    };
    let badge = Element::group([
        Element::segment(0., 0., 12., 6.)?,
        Element::text("before").name("label")?,
    ])
    .layout(BadgeLayout)?
    .name("badge")?;
    let inset = rail_plot()
        .add(Layer::new([Element::rect(101., 2., 1., 1.)?]))?
        .component_with(&badge, ComponentOptions::side(AxisSide::Right))?
        .component(lichtung_plot::composition::Placement::at(
            Element::text("note").name("note")?,
            (30., 40.),
        )?)?;
    let plot = rail_plot()
        .size(900, 600)
        .inset(inset, LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?)?;
    let query = Q::root().panel(PanelPath::root().inset(0));
    let layer = plot.element_ref(query.clone().slot(LayerSlot::Added(0)))?;
    let note = plot.element_ref(query.clone().name("note"))?;
    let badge = plot.element_ref(query.name("badge"))?;
    let kids = plot.elements(Q::children(&badge))?;
    let [line, text] = kids.as_slice() else {
        panic!()
    };
    assert!(plot
        .clone()
        .edit_elements(
            [text.clone(), note.clone(), layer.clone()],
            Edit::text("invalid")
        )
        .is_err());
    assert!(plot
        .clone()
        .edit_elements([badge.clone(), text.clone()], Edit::visible(false))
        .is_err());
    assert!(plot
        .clone()
        .remove_elements([note.clone(), layer.clone(), line.row_slot(0)])
        .is_err());
    let hidden = plot.clone().edit_elements(
        [note.clone(), layer.clone(), line.row_slot(0)],
        Edit::visible(false),
    )?;
    assert!(
        !hidden.element_info(&note)?.visible()
            && !hidden.element_info(&layer)?.visible()
            && !hidden.element_info(&line.row_slot(0))?.visible()
    );
    assert!(
        plot.element_info(&layer)?.visible() && plot.element_info(&line.row_slot(0))?.visible()
    );
    let edited = plot
        .edit_elements([text.clone()], [Edit::text("after"), Edit::font_size(18.)?])?
        .move_elements([text.clone()], LayerOrder::before(line))?;
    assert_eq!(edited.element_properties(text)?.font_size()?, Some(18.));
    assert_eq!(edited.element_info(text)?.order(), 0);
    let bytes = edited.render()?.encode(Format::svg().preserve_text(true))?;
    assert!(String::from_utf8_lossy(&bytes).contains(">after</text>"));
    let short = edited.remove_elements([line.clone(), layer.clone(), note.clone()])?;
    assert_eq!(short.element_ref(Q::children(&badge))?, *text);
    assert!(short.read_element(&layer).is_err() && short.read_element(&note).is_err());
    let replaced = short.replace_element(text, Element::text("new"))?;
    assert!(replaced.element_info(text).is_err());
    let fresh = replaced.element_ref(Q::children(&badge).name("label"))?;
    assert!(replaced
        .render()?
        .text_metrics(&fresh)?
        .visible_bounds()
        .is_some());
    Ok(())
}

#[test]
fn element_rail_links_resolve_against_the_actual_canvas_and_inset_mount(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        elements::{ElementEdit, ElementQuery as Q, LayerOrder, LayerSlot},
        layout::{BadgeLayout, LayoutRect},
    };
    let badge = Element::group([Element::rect(0., 0., 16., 8.)?, Element::text("live")])
        .layout(BadgeLayout)?
        .name("badge")?;
    let inset = rail_plot()
        .component_with(&badge, ComponentOptions::side(AxisSide::Top))?
        .component_with(
            Element::text("other"),
            ComponentOptions::side(AxisSide::Right),
        )?;
    let chart = rail_plot().inset(&inset, LayoutRect::fraction(0.1, 0.1, 0.8, 0.8)?)?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, chart)?;
    let inset_at = PanelPath::from((0, 0)).inset(0);
    let inner = child.elements(Q::root().panel(inset_at))?[2].clone();
    let child =
        child.panel_placement(("inner", Placement::boxed(&inner, (100., 10., 90., 45.))?))?;
    let page = Canvas::grid(1, 2)?
        .size(1600, 720)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let at = |col| Q::root().panel(PanelPath::from((0, col)).panel(0, 0).inset(0));
    let protected = page.elements(at(1))?[2].clone();
    assert!(page.clone().remove_elements([protected.clone()]).is_err());
    let left = page.element_ref(at(0).name("badge"))?;
    let right = page.element_ref(at(1).name("badge"))?;
    let kids = page.elements(Q::children(&left))?;
    let [icon, label] = kids.as_slice() else {
        panic!()
    };
    let other = page.elements(Q::children(&right))?[1].clone();
    let primary = page.element_ref(at(0).slot(LayerSlot::Primary))?;
    let edited = page.clone().edit_elements(
        [primary.clone(), label.clone()],
        ElementEdit::visible(false),
    )?;
    assert!(!edited.element_info(&primary)?.visible() && !edited.element_info(label)?.visible());
    assert!(edited.element_info(&other)?.visible());
    let page = page.panel_placement(("copy", Placement::boxed(label, (10., 10., 80., 40.))?))?;
    assert!(page
        .clone()
        .move_elements([left.clone()], LayerOrder::after(&right))
        .is_err());
    assert!(page.clone().replace_element(&left, badge.clone()).is_err());
    assert!(page
        .clone()
        .remove_elements([right.clone(), label.clone()])
        .is_err());
    let moved = page
        .move_elements([left.clone()], LayerOrder::Above)?
        .move_elements([label.clone()], LayerOrder::Below)?
        .remove_elements([icon.clone(), right.clone()])?;
    assert_eq!(moved.element_info(&left)?.order(), 1);
    assert!(moved.element_info(&other).is_err());
    assert_eq!(moved.element_info(&protected)?.order(), 0);
    moved.render()?;
    let unlinked = moved
        .remove_free_panels(["copy"])?
        .replace_element(&left, badge)?;
    assert!(unlinked.element_info(label).is_err());
    unlinked.render()?;
    Ok(())
}

#[test]
fn scientific_placement_binds_real_rows_and_freezes_the_selected_view() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        data::SourceRows,
        elements::{ElementAttachment, ElementQuery, LayerSlot},
        layout::PanelOrder,
        Layer,
    };
    let layer = Layer::new([Element::point(), Element::text("").name("caption")?])
        .name("obs")?
        .x(NumericValues::new("x", [1., 2., 3.]))?
        .y(NumericValues::new("y", [2., 3., 5.]))?
        .text(CategoryValues::new("labels", ["a", "b", "c"])?)?
        .source_rows(SourceRows::new([3, 904, 2])?)?;
    let child = Canvas::grid(1, 1)?
        .reserve(0, 0, (360., 240.))?
        .panel_placement(("data", Placement::in_slot(&layer, 0, 0)?))?;
    let root = child.element_ref("obs")?;
    assert!(child.elements(LayerSlot::Added(0).into())?.is_empty());
    let text = child.element_ref(ElementQuery::children(&root).name("caption"))?;
    assert_eq!(child.element_info(&text)?.parent(), Some(&root));
    let caption = child.read_element(&text)?;
    let child = child.panel_placement((
        "label",
        Placement::at(&caption, (30., 24.))?.size(250., 190.),
    ))?;
    let page = Canvas::grid(1, 2)?
        .size(1100, 480)
        .panel(0, 0, &child)?
        .panel(0, 1, &child)?;
    let frame = page.render_for_picking()?;
    let out = frame.output();
    let svg = out.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    assert_unique_svg_ids(std::str::from_utf8(&svg).unwrap());
    for column in 0..2 {
        for name in ["data", "label"] {
            let panel = PanelPath::from((0, column)).panel_named(name);
            let head = page.element_ref(ElementQuery::root().panel(panel.clone()))?;
            let leaf = if name == "data" {
                assert!(page.read_element(&head)?.get_layer().is_some());
                page.element_ref(ElementQuery::children(&head).name("caption"))?
            } else {
                assert!(page.read_element(&head)?.get_element().is_some());
                assert!(page.element_info(&head)?.parent().is_none());
                head.clone()
            };
            assert_eq!(
                page.element_info(&leaf)?.attachment(),
                ElementAttachment::Panel
            );
            assert_eq!(leaf.layer_slot(), None);
            let row = leaf.row_id(904);
            assert!(frame.elements().iter().any(|p| p.reference() == Some(&row)));
            let bounds = out.drawn_element(&row)?.ink_bounds().unwrap();
            let ink = out.text_metrics(&row)?.page_ink_bounds().unwrap();
            assert!((ink.left() - bounds.left()).abs() < 0.1);
            assert!(!out.text_outline(&row)?.is_empty());
            let slot = out.layout_report()?.rect(&RectRef::panel(panel))?;
            assert!(
                ink.left() >= slot.left() && ink.left() + ink.width() <= slot.left() + slot.width()
            );
            assert_eq!(out.drawn_element(&head)?.layer_slot(), None);
        }
    }
    let row = child
        .element_ref(ElementQuery::root().panel("label".into()))?
        .row_id(904);
    let live = child
        .clone()
        .panel_placement(("copy", Placement::at(&row, (0., 0.))?))?
        .move_free_panels(["copy"], PanelOrder::Below)?;
    assert!(live.clone().remove_free_panels(["label"]).is_err());
    let piece = live.render()?.drawn_element(&row)?;
    let replaced = child.replace_free_panel("label", &caption)?;
    assert!(replaced.element_info(&row).is_err());
    assert!(replaced.render()?.drawn_element(&row).is_err());
    let frozen = Canvas::free()
        .size(400, 300)
        .panel_placement(Placement::boxed(&piece, (50., 30., 230., 115.))?.fit(ObjectFit::Fill))?;
    assert!(frozen.elements(ElementQuery::root())?.is_empty());
    assert!(frozen.render_for_picking()?.elements().is_empty());
    Ok(())
}

#[test]
fn scientific_placement_reuses_the_selected_provider_and_original_primary_rows(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        data::SourceRows,
        elements::{ElementQuery, ElementRole, LayerSlot},
        Layer,
    };
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 4., 8.]),
    )
    .x_reversed(true)
    .source_rows(SourceRows::new([10, 904, 90])?);
    let primary = plot.read_element(&plot.element_ref(LayerSlot::Primary)?)?;
    let provider = plot.clone().size(600, 440).render()?;
    let layer = Layer::new([Element::point(), Element::text("")])
        .text(CategoryValues::new("labels", ["M"])?)?
        .x(NumericValues::new("x", [2.]))?
        .y(NumericValues::new("y", [4.]))?
        .source_rows(SourceRows::new([904])?)?;
    let mut page = Canvas::free().size(950, 650);
    for (name, source, x) in [("borrowed", &primary, 30.), ("trained", &primary, 455.)] {
        let mut pin = Placement::boxed(source, (x, 19., 380., 290.))?.fit(ObjectFit::Fill);
        if name == "borrowed" {
            pin = pin.projection_from((&provider, PanelPath::root()));
        }
        page = page.panel_placement((name, pin))?;
    }
    page = page.panel_placement((
        "authored",
        Placement::boxed(&layer, (100., 340., 600., 220.))?
            .projection_from((&provider, PanelPath::root()))
            .fit(ObjectFit::Fill),
    ))?;
    let frame = page.render_for_picking()?;
    let out = frame.output();
    for name in ["borrowed", "trained", "authored"] {
        let root = page.element_ref(ElementQuery::root().panel(name.into()))?;
        let point = page
            .element_ref(ElementQuery::children(&root).role(ElementRole::Point))?
            .row_id(904);
        let mark = out.drawn_element(&point)?.ink_bounds().unwrap();
        if name != "authored" {
            assert_eq!(
                out.drawn_element(&root.row_id(904))?.ink_bounds(),
                Some(mark)
            );
        }
        let center = (
            mark.left() + mark.width() / 2.,
            mark.top() + mark.height() / 2.,
        );
        let hits = frame.hit_test(center)?;
        assert!(
            hits.iter().any(|hit| hit.layer_slot().is_none()
                && hit.element().and_then(|e| e.reference()) == Some(&point)),
            "{name} {center:?}"
        );
        assert_eq!(out.drawn_element(&root)?.layer_slot(), None);
        if name == "authored" {
            let text = page
                .element_ref(ElementQuery::children(&root).role(ElementRole::Text))?
                .row_id(904);
            let ink = out.text_metrics(&text)?.page_ink_bounds().unwrap();
            assert!(
                (ink.left() - out.drawn_element(&text)?.ink_bounds().unwrap().left()).abs() < 0.1
            );
            assert!(!out.text_outline(&text)?.is_empty());
        }
    }
    Ok(())
}

#[test]
fn floating_layer_uses_its_own_rows_at_each_selected_panel() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::Placement,
        data::SourceRows,
        elements::{ElementQuery as Q, ViewTarget},
        layout::FacetSpec,
        Layer,
    };
    let layer = Layer::new([Element::point().name("sample")?])
        .name("detail")?
        .x(NumericValues::new("u", [0., 3., 10.]))?
        .y(NumericValues::new("v", [0., 7., 10.]))?
        .source_rows(SourceRows::new([1, 904, 8])?)?;
    let chart = Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [2., 3., 4.]),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "b", "c"],
    )?))
    .size(1860, 640);
    let path = |key: &str| PanelPath::root().facet(key);
    let target = ViewTarget::members([path("a"), path("c"), path("a")])?;
    let pin = Placement::boxed(layer, (10., 20., 260., 170.))?;
    let chart = chart.component_with(pin, target)?;
    let query = |key| Q::root().name("detail").panel(path(key));
    assert!(chart.elements(query("b"))?.is_empty());
    let sample = |key| {
        let head = chart.element_ref(query(key))?;
        chart.element_ref(Q::children(&head).name("sample"))
    };
    let a = sample("a")?;
    let c = sample("c")?;
    assert_eq!(a.declaration(), c.declaration());
    let frame = chart.render_for_picking()?;
    for point in [a, c] {
        let row = point.row_id(904);
        let ink = frame.output().drawn_element(&row)?.ink_bounds().unwrap();
        let center = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
        let area = frame
            .output()
            .layout_report()?
            .rect(&RectRef::plot_area(point.panel().clone()))?;
        assert!(center.0 > area.left() && center.0 < area.left() + area.width());
        assert_eq!(
            frame.hit_test(center)?[0].element().unwrap().reference(),
            Some(&row)
        );
    }
    Ok(())
}
