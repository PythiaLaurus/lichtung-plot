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
    let point = frame.project_in(&named, (1., 0.))?.unwrap();
    assert_eq!(Some(point), frame.project_in(&numeric, (1., 0.))?);
    let other = frame.project_in(&named, (0., 1.))?.unwrap();
    assert!(point.0 > other.0 && point.1 > other.1);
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
    let bar =
        Element::segment_xy(8., -4., 36., -4.)?.stroke(Stroke::new(red, 2.)?.cap(LineCap::Butt));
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
    let ink = out.drawn_element(&other)?.ink_bounds().unwrap();
    assert!(ink.left() >= 5. && ink.left() + ink.width() <= 65.);
    assert!(ink.top() >= 8. && ink.top() + ink.height() <= 48.);
    assert!(out
        .select_drawn(&DrawnSelector::new().role(ElementRole::Layer))
        .is_err());
    Ok(())
}

#[test]
fn local_record_picks_keep_the_original_slot_without_a_layer() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ElementQuery;
    let line = Element::segment_xy(0., 0., 12., 8.)?.visible(true);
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
fn cancelled_contours_do_not_widen_the_local_panel() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::Path2D, style::FillRule, Color};
    let repeated = Path2D::rect(-50., 0., 40., 30.)?;
    let path = repeated
        .clone()
        .extend_path(&repeated)
        .extend_path(&Path2D::rect(40., 5., 20., 16.)?)
        .fill_rule(FillRule::EvenOdd);
    let mark = Element::path(path)
        .fill_paint(Color::rgb(220, 30, 30))
        .no_stroke();
    let frame = grid_panel(mark, flat_theme()?)?.render_for_picking()?;
    let viewport = frame.output().layout_report()?.viewport();
    assert_px(viewport.width(), 20.);
    assert_px(viewport.height(), 16.);
    assert_eq!(frame.hit_test((10., 8.))?.len(), 1);
    Ok(())
}

use lichtung_plot::{
    layout::{
        ComponentIntrinsicContext, ComponentLayout, ComponentMeasureContext, ComponentOutcome,
        ComponentPlan, Constraints, Requirements,
    },
    Element, Theme,
};
use std::sync::Mutex;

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
    assert!(page.render_for_picking()?.hit_test((90., 50.))?.is_empty());
    let moved = page.move_free_panels(["copy"], PanelOrder::Below)?;
    let frame = moved.render_for_picking()?;
    let hits = frame.hit_test((90., 50.))?;
    assert_eq!(hits[0].element().unwrap().reference(), Some(&mark));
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
        Canvas::free().panel_at(flow, ("badges", LayoutRect::fraction(0., 0., 1., 1.)?))?;
    let page = Canvas::grid(1, 1)?
        .panel(0, 0, nested)?
        .theme(flat_theme()?)
        .size(180, 200)
        .row_track(0, TrackSize::fixed(100.)?)?
        .name_panel(0, 0, "flow")?
        .panel_at(&key, ("column", LayoutRect::pixels(10., 120., 28., 40.)?))?
        .panel_at(&key, ("key", LayoutRect::pixels(90., 86., 24., 104.)?))?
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
    // The extra row needs 8 pixels and the inter-row gap needs 4.
    assert_px(flow.height(), 20.);
    assert_px(flow.top() + 10., key.top() + key.height() / 2.);
    Ok(())
}

#[test]
fn a_component_cannot_reuse_a_plan_from_a_different_render() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::BadgeLayout;

    #[derive(Default)]
    struct Cached(Mutex<Option<ComponentPlan>>);

    impl ComponentLayout for Cached {
        fn intrinsic(
            &self,
            ctx: &mut ComponentIntrinsicContext<'_>,
        ) -> lichtung_plot::Result<Requirements> {
            BadgeLayout.intrinsic(ctx)
        }

        fn measure(
            &self,
            ctx: &mut ComponentMeasureContext<'_>,
            limits: Constraints,
        ) -> lichtung_plot::Result<ComponentOutcome> {
            let mut saved = self.0.lock().unwrap();
            if let Some(plan) = saved.clone() {
                return Ok(ComponentOutcome::Measured(plan));
            }
            let outcome = BadgeLayout.measure(ctx, limits)?;
            if let ComponentOutcome::Measured(plan) = &outcome {
                *saved = Some(plan.clone());
            }
            Ok(outcome)
        }
    }
    let group = Element::group([red(0., 0.)?]).layout(Cached::default())?;
    let page = grid_panel(group, flat_theme()?)?;
    page.clone().render()?;
    let error = page.render().unwrap_err();
    assert!(
        error.to_string().contains("another host or constraints"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_child_viewport_preserves_its_local_inset() -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::{BadgeLayout, Rect};
    // A negative local origin places the first painted pixel three
    // pixels from the left, two from the top.
    let child = Element::group([red(-7., -33.)?]).viewport(Rect::new(-10., -35., 18., 13.)?);
    let group = Element::group([child]).layout(BadgeLayout)?;
    let frame = grid_panel(group, flat_theme()?)?.render_for_picking()?;
    assert!(frame.hit_test((2., 3.))?.is_empty());
    assert!(frame.hit_test((4., 1.))?.is_empty());
    assert_eq!(frame.hit_test((4., 3.))?.len(), 1);
    Ok(())
}

#[test]
fn text_panels_reserve_the_logical_advance_past_the_last_ink() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ElementQuery;
    let page = grid_panel(Element::text("x   "), flat_theme()?)?;
    let reference = page.element_ref(ElementQuery::root())?;
    let output = page.render()?;
    let metrics = output.text_metrics(&reference)?;
    let advance = metrics.logical_bounds().width();
    assert!(advance > Text::new("x").measure()?.logical_bounds().width());
    assert!(output.layout_report()?.viewport().width() >= advance);
    Ok(())
}

#[test]
fn plot_component_gridline_roundtrip_keeps_breaks() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisInterval, AxisOptions, AxisTick, GridLines, MajorTicks},
        layout::PaintRole,
    };
    let gap = AxisInterval::open(3., 8.)?;
    let axis = Axis::bottom((0., 10.))?
        .options(AxisOptions::new().breaks([gap])?)
        .major(MajorTicks::exact([AxisTick::new(2., "two")]));
    let original = Plot::drawing().component(GridLines::major(&axis))?;
    let copy = Plot::drawing()
        .size(680, 420)
        .component(original.get_components().get(0).unwrap())?;
    assert_eq!(
        copy.get_grid_lines()[0].get_axis().get_options().breaks,
        [gap]
    );
    let report = copy.layout_report()?;
    let plot = report.rect(&RectRef::plot_area(PanelPath::root()))?;
    let grid = report
        .paint_order()
        .iter()
        .find(|b| b.role() == PaintRole::Grid)
        .unwrap();
    let InkExtent::Bounds(ink) = grid.ink() else {
        panic!("missing gridline")
    };
    // Two of the five unbroken data units precede the tick. Ignoring the
    // gap puts the line at one fifth of the panel instead.
    let fraction = (ink.left() + ink.width() / 2. - plot.left()) / plot.width();
    assert!((0.35..0.45).contains(&fraction), "{ink:?}, {plot:?}");
    Ok(())
}

#[test]
fn plot_component_rail_reports_its_own_unsatisfied_width() -> lichtung_plot::Result<()> {
    use lichtung_plot::errors::{AddressRole, DiagnosticKind};
    let rail = Element::group([
        Element::rect(0., 0., 100., 8.)?,
        Element::rect(0., 0., 150., 8.)?,
    ])
    .layout(lichtung_plot::layout::BadgeLayout)?;
    let error = rail_plot()
        .theme(flat_theme()?)
        .component_with(rail, ComponentOptions::side(AxisSide::Right))?
        .size(230, 200)
        .render()
        .unwrap_err();
    let DiagnosticKind::LayoutConflict { reason } = error.diagnostic().unwrap().kind() else {
        panic!("expected a layout conflict")
    };
    let last = reason.address.segments().last().unwrap();
    assert_eq!(
        (last.role, last.slot_index),
        (AddressRole::ComponentRail, 0)
    );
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
fn plot_component_replacement_retires_only_the_replaced_mount() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::ElementQuery;
    let plot = rail_plot().component_with(
        Element::text("signal").name("reading")?,
        ComponentOptions::side(AxisSide::Top),
    )?;
    let page = Canvas::grid(1, 2)?.panel(0, 0, &plot)?.panel(0, 1, &plot)?;
    let reading = |column| {
        page.element_ref(
            ElementQuery::root()
                .panel((0, column).into())
                .name("reading"),
        )
    };
    let left = reading(0)?;
    let right = reading(1)?;
    let replaced = page.set_panel(0, 0, plot)?;
    assert!(replaced.element_info(&left).is_err());
    let new_left =
        replaced.element_ref(ElementQuery::root().panel((0, 0).into()).name("reading"))?;
    let out = replaced.render()?;
    assert!(out.drawn_element(&left).is_err());
    for reference in [new_left, right] {
        assert!(!out.drawn_element(&reference)?.is_empty());
    }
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
fn plot_component_bottom_rail_measures_wrapped_text_at_the_assigned_width(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::layout::TextPanel;
    let panel = TextPanel::new(
        Text::new("Title"),
        Text::new("Panel body wraps over several words at the assigned width"),
    )?;
    let plot = rail_plot().component_with(panel, ComponentOptions::side(AxisSide::Bottom))?;
    let height = |width| -> lichtung_plot::Result<f64> {
        let report = plot.clone().size(width, 400).layout_report()?;
        Ok(component_rails(&report)[0].allocated().height())
    };
    assert!(height(340)? > height(720)?);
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
    match render_nested_on_stack(400, 1024 * 1024, theme) {
        Ok(deep) => assert_eq!(sample(&deep.output().pixels()?, 1., 1.), [255, 0, 0, 255]),
        Err(error) => assert!(matches!(error, lichtung_plot::Error::Render(_)), "{error}"),
    }
    Ok(())
}

#[test]
fn plot_component_frozen_rail_never_reopens_its_supplier() -> lichtung_plot::Result<()> {
    use lichtung_plot::NumericFormat;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let flag = Arc::clone(&calls);
    let supplier =
        rail_plot().x_tick_format(NumericFormat::default().value_function(move |context| {
            flag.fetch_add(1, Ordering::Relaxed);
            context.format_builtin()
        }));
    let frozen = supplier.render()?;
    let prepared = calls.load(Ordering::Relaxed);
    assert!(prepared > 0);
    let host = rail_plot().component_with(&frozen, ComponentOptions::side(AxisSide::Bottom))?;
    let out = host.render()?;
    assert_eq!(prepared, calls.load(Ordering::Relaxed));
    assert!(matches!(
        component_rails(out.layout_report()?)[0].ink(),
        InkExtent::Bounds(_)
    ));
    Ok(())
}

use lichtung_plot::{
    coordinates::{Axis, AxisRef, AxisSide, Ticks},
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
fn plot_component_left_tick_rail_clears_grid_y_title() -> lichtung_plot::Result<()> {
    let plot = rail_plot().component(Ticks::major(&Axis::left((1., 5.))?))?;
    let out = Canvas::grid(1, 1)?.panel(0, 0, plot)?.render()?;
    let rail = component_rails(out.layout_report()?)[0];
    let InkExtent::Bounds(ticks) = rail.ink() else {
        panic!("missing tick rail")
    };
    let rail = rail.allocated();
    let title = out
        .text_metrics_in(&(0, 0).into(), TextTarget::axis_title(AxisRef::Y))?
        .page_ink_bounds()
        .unwrap();
    assert!(rail.left() + rail.width() <= title.left());
    assert!(ticks.left() + ticks.width() <= title.left());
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
    assert_eq!(picked.source_rows().unwrap().as_slice(), [71]);
    let out = frame.output();
    let data = out.encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&data).unwrap()).unwrap();
    let labels: Vec<_> = svg
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(labels, ["a", "sample", "c"]);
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
    // Keep the end markers clear of the panel clip when measuring their centers.
    .x_limits(0.5, 6.)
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
    assert_eq!(hit.source_rows().unwrap().as_slice(), [52]);
    assert_eq!(frame.elements().len(), 3);
    assert!(page.element_ref("note").is_err());
    let center = |id| -> lichtung_plot::Result<f64> {
        let ink = frame
            .output()
            .drawn_element(&point.row_id(id))?
            .ink_bounds()
            .unwrap();
        Ok(ink.left() + ink.width() / 2.)
    };
    let x0 = center(10)?;
    let fraction = (center(52)? - x0) / (center(90)? - x0);
    assert!(
        (fraction - 2_f64.ln() / 3_f64.ln()).abs() < 1e-5,
        "{fraction}"
    );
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
fn element_rail_reordering_carries_the_gap_across_a_fixed_component() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::LayerOrder;
    let top = ComponentOptions::side(AxisSide::Top);
    let plot = rail_plot()
        .component_with(Element::text("first").name("first")?, top.gap(7.)?)?
        .component_with(Text::new("fixed"), top)?
        .component_with(Element::text("last").name("last")?, top.gap(2.)?)?;
    let first = plot.element_ref("first")?;
    let last = plot.element_ref("last")?;
    let moved = plot.move_elements([last.clone()], LayerOrder::before(&first))?;
    assert_eq!(moved.element_info(&last)?.order(), 0);
    assert_eq!(moved.element_info(&first)?.order(), 2);
    let rails = moved.get_components();
    assert!(rails.get(1).unwrap().get_text().is_some());
    assert_px(rails.get(0).unwrap().get_gap(), 2.);
    assert_px(rails.get(2).unwrap().get_gap(), 7.);
    Ok(())
}

#[test]
fn element_rail_copy_protects_its_original_child_when_the_parent_is_replaced(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::Placement, elements::ElementQuery};
    let group = Element::group([Element::text("label")]).name("badge")?;
    let plot = rail_plot().component_with(&group, ComponentOptions::side(AxisSide::Right))?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, plot)?;
    let parent = page.element_ref(ElementQuery::root().panel((0, 0).into()).name("badge"))?;
    let child = page.element_ref(ElementQuery::children(&parent))?;
    let linked = page.panel_placement(("copy", Placement::boxed(&child, (10., 10., 80., 40.))?))?;
    assert!(linked
        .clone()
        .replace_element(&parent, group.clone())
        .is_err());
    let replaced = linked
        .remove_free_panels(["copy"])?
        .replace_element(&parent, group)?;
    assert!(replaced.element_info(&child).is_err());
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
            let picked = frame
                .elements()
                .iter()
                .find(|p| p.reference() == Some(&row))
                .unwrap();
            assert_eq!(picked.source_rows().unwrap().as_slice(), [904]);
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
    let placed = frozen.render_for_picking()?;
    assert!(placed.elements().is_empty());
    let bytes = placed
        .output()
        .encode(lichtung_plot::output::Format::svg().preserve_text(true))?;
    let svg = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(
        svg.descendants()
            .filter(|n| n.has_tag_name("text"))
            .map(|n| n.text())
            .collect::<Vec<_>>(),
        [Some("b")]
    );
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
    .source_rows(SourceRows::new([10, 904, 90])?);
    let primary = plot.read_element(&plot.element_ref(LayerSlot::Primary)?)?;
    let provider = plot
        .x_reversed(true)
        .x_limits(0., 8.)
        .size(600, 440)
        .render()?;
    let layer = Layer::new([Element::point(), Element::text("")])
        .text(CategoryValues::new("labels", ["M"])?)?
        .x(NumericValues::new("x", [2.]))?
        .y(NumericValues::new("y", [4.]))?
        .source_rows(SourceRows::new([904])?)?;
    let mut page = Canvas::free().theme(flat_theme()?).size(950, 650);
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

        let (left, width, fraction) = match name {
            "borrowed" => (30., 380., 0.75),
            "trained" => (455., 380., 0.5),
            _ => (100., 600., 0.75),
        };
        assert!(
            (center.0 - left - width * fraction).abs() < 0.01,
            "{name} {center:?}"
        );
        let hits = frame.hit_test(center)?;
        assert!(
            hits.iter().any(|hit| hit.layer_slot().is_none()
                && hit.source_rows().is_some_and(|ids| ids.as_slice() == [904])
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
        let hits = frame.hit_test(center)?;
        assert_eq!(hits[0].element().unwrap().reference(), Some(&row));
        assert_eq!(hits[0].source_rows().unwrap().as_slice(), [904]);
        assert_eq!(
            frame
                .elements()
                .iter()
                .filter(|e| e.reference() == Some(&row))
                .count(),
            1
        );
    }
    Ok(())
}
