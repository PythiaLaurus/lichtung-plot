//! Floating scientific declarations share the Plot's address, never its layer slots.
use lichtung_plot::{
    composition::{ObjectFit, Placement},
    coordinates::{AxisRef, AxisSide, SecondaryAxis},
    data::SourceRows,
    elements::{
        ElementAttachment, ElementEdit, ElementQuery as Q, ElementRole, LayerOrder, LayerSlot,
    },
    layout::{ComponentOptions, LayoutRect, PanelPath, RectRef},
    Canvas, CategoryValues, Element, Layer, NumericValues, Plot, Result,
};

fn plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0., 5., 10.]),
        NumericValues::new("y", [0., 5., 10.]),
    )
    .x_limits(0., 10.)
    .y_limits(0., 10.)
    .size(800, 560)
}

fn grouped_plot() -> Result<Plot<lichtung_plot::kind::Scatter>> {
    let layer = Layer::new([Element::group([Element::point().name("mark")?]).name("group")?])
        .name("samples")?
        .x(NumericValues::new("x", [2., 4., 6.]))?
        .y(NumericValues::new("y", [2., 4., 6.]))?
        .source_rows(SourceRows::new([7, 904, 3])?)?;
    plot()
        .component_with(
            Element::text("rail"),
            ComponentOptions::side(AxisSide::Right),
        )?
        .component(Placement::at(&layer, (10., 10.))?.size(340., 240.))
}

#[test]
fn scientific_float_birth_order_and_closed_rows_survive_reinstallation() -> Result<()> {
    let base = grouped_plot()?;
    let first = base.element_ref("samples")?;
    let group = base.element_ref(Q::children(&first).name("group"))?;
    let leaf = base.element_ref(Q::children(&group).name("mark"))?;
    assert_eq!(base.element_info(&leaf.row_id(904))?.parent(), Some(&group));
    assert!(base.element_properties(&leaf.row_id(0)).is_err());
    assert!(base.read_element(&leaf.row_id(904)).is_err());
    let closed = base.read_element(&leaf)?;
    let base = base
        .edit_elements([leaf.clone()], ElementEdit::point_size(6.)?)?
        .edit_elements([leaf.row_id(904)], ElementEdit::point_size(11.)?)?;
    let copy = base
        .clone()
        .component(base.get_components().get(1).unwrap())?
        .component(Placement::boxed(
            &closed,
            RectRef::plot_area(PanelPath::root()),
        )?)?;
    let heads = copy.elements(Q::root().name("samples"))?;
    assert_eq!(heads.len(), 2);
    assert_eq!(heads[0], first);
    assert_ne!(heads[0], heads[1]);
    assert!(copy.element_ref("samples").is_err());
    assert_eq!(copy.elements(Q::root().role(ElementRole::Layer))?.len(), 3);
    assert!(copy.element_ref(LayerSlot::Added(0)).is_err());
    assert_eq!(copy.data_roles()?.len(), plot().data_roles()?.len());
    for (index, head) in heads.iter().enumerate() {
        let info = copy.element_info(head)?;
        assert_eq!(info.attachment(), ElementAttachment::Component);
        assert_eq!(info.order(), index + 1);
        let group = copy.element_ref(Q::children(head))?;
        let point = copy.element_ref(Q::children(&group))?;
        assert_eq!(copy.element_properties(&point)?.point_size()?, Some(6.));
        assert_eq!(
            copy.element_properties(&point.row_id(904))?.point_size()?,
            Some(11.)
        );
        assert!(info.parent().is_none() && info.layer_slot().is_none());
        assert_eq!(
            copy.read_element(head)?.get_layer().unwrap().reference(),
            head
        );
        let roles = copy.data_roles_at(head)?;
        assert!(roles.iter().all(|r| r.reference().owner() == Some(head)));
        assert!(copy
            .read_element(&heads[1 - index])?
            .values(roles[0].reference())
            .is_err());
    }
    let point = copy.element_ref(Q::root().role(ElementRole::Point))?;
    assert_eq!(copy.element_info(&point)?.order(), 3);
    assert!(copy.element_info(&point.row_id(904))?.parent().is_none());
    assert!(!copy.element_info(&point)?.editable_fields().is_empty());
    let copy = copy.edit_elements([point.row_id(904)], ElementEdit::point_size(8.)?)?;
    let rail = copy.element_ref(Q::root().role(ElementRole::Text))?;
    let copy = copy.remove_elements([rail])?;
    assert_eq!(copy.element_info(&point)?.order(), 2);
    let page = Canvas::grid(1, 1)?.panel(0, 0, &closed)?;
    let direct = page.element_ref(Q::root())?;
    assert_eq!(
        page.element_info(&direct)?.attachment(),
        ElementAttachment::Panel
    );
    assert!(copy.element_info(&direct).is_err() && page.element_info(&point).is_err());
    let frame = copy.render_for_picking()?;
    assert!(frame
        .elements()
        .iter()
        .any(|p| p.layer_slot() == Some(LayerSlot::Primary)));
    assert_eq!(
        frame
            .output()
            .drawn_element(&leaf.row_slot(1))?
            .ink_bounds(),
        frame
            .output()
            .drawn_element(&first.row_id(904))?
            .ink_bounds()
    );
    let center = frame.project((4., 4.))?.unwrap();
    let row = point.row_id(904);
    assert!(frame
        .hit_test(center)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&row)));
    assert!(!frame.output().drawn_element(&leaf.row_id(904))?.is_empty());
    assert!(frame.output().drawn_element(&direct).is_err());

    Ok(())
}

#[test]
fn scientific_float_closed_subtree_owns_its_bindings() -> Result<()> {
    let base = grouped_plot()?;
    let group = base.element_ref(Q::children(&base.element_ref("samples")?))?;
    let closed_group = base.read_element(&group)?;
    let subtree = plot().component(Placement::boxed(
        &closed_group,
        RectRef::plot_area(PanelPath::root()),
    )?)?;
    let owner = subtree.element_ref("group")?;
    let nested = subtree.element_ref(Q::children(&owner).name("mark"))?;
    assert!(subtree.element_info(&owner)?.parent().is_none());
    assert_eq!(subtree.element_info(&nested)?.parent(), Some(&owner));
    let roles = subtree.data_roles_at(&nested)?;
    assert!(!roles.is_empty());
    assert!(roles.iter().all(|r| r.reference().owner() == Some(&owner)));
    let frozen = subtree.render()?;
    let edited = subtree.edit_elements([nested.row_id(904)], ElementEdit::point_size(14.)?)?;
    let replaced = edited.replace_element(&owner, closed_group)?;
    let fresh = replaced.element_ref("group")?;
    assert_ne!(owner, fresh);
    assert!(replaced.element_info(&nested).is_err());
    assert!(replaced
        .render()?
        .drawn_element(&nested.row_id(904))
        .is_err());
    assert!(!frozen.drawn_element(&nested.row_id(904))?.is_empty());
    assert!(replaced
        .remove_elements([fresh])?
        .get_components()
        .is_empty());
    Ok(())
}

#[test]
fn scientific_float_selected_axes_and_primary_occlusion_use_the_host_path() -> Result<()> {
    let mark = Plot::scatter(
        NumericValues::new("x", [50.]),
        NumericValues::new("y", [5.]),
    )
    .source_rows(SourceRows::new([904])?);
    let primary = mark.read_element(&mark.element_ref(LayerSlot::Primary)?)?;
    let area = RectRef::plot_area(PanelPath::root());
    let layer = Layer::new([Element::point().point_radius(5.)?])
        .x(NumericValues::new("shared", [2., 3., 8.]))?
        .y(NumericValues::new("local", [100., 101., 104.]))?
        .source_rows(SourceRows::new([8, 904, 2])?)?
        .x_axis(AxisRef::X)?
        .name("one")?;
    let host = plot()
        .x_reversed(true)
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 100.)?)?
        .component(
            Placement::boxed(&primary, area.clone())?
                .x_axis(AxisRef::secondary(AxisSide::Top, 0))?
                .fit(ObjectFit::Fill),
        )?
        .component(Placement::boxed(layer, area)?)?;
    let heads = host.elements(Q::root())?;
    let point = host
        .element_ref(Q::children(&heads[1]).role(ElementRole::Point))?
        .row_id(904);
    let one = host.element_ref(Q::children(&heads[2]))?.row_id(904);
    let foreign = Plot::beeswarm(
        CategoryValues::new("category", ["a", "b"])?,
        NumericValues::new("value", [2., 3.]),
    );
    let categorical = foreign.read_element(&foreign.element_ref(LayerSlot::Primary)?)?;
    let invalid = plot().component(Placement::boxed(
        categorical,
        RectRef::plot_area(PanelPath::root()),
    )?)?;
    assert!(invalid.render_for_picking().is_err());
    let host = host.edit_elements([point.clone(), one.clone()], ElementEdit::point_size(9.)?)?;
    assert!(host
        .clone()
        .remove_elements([heads[2].clone(), point.declaration()])
        .is_err());
    let remounted = plot()
        .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 100.)?)?
        .component(host.get_components().get(0).unwrap())?;
    let installed = remounted.elements(Q::root())?;
    let child = remounted.element_ref(Q::children(&installed[1]).role(ElementRole::Point))?;
    assert_eq!(
        remounted
            .element_properties(&child.row_id(904))?
            .point_size()?,
        Some(9.)
    );
    let frame = host.render_for_picking()?;
    for (row, xy) in [(&point, (5., 5.)), (&one, (3., 2.5))] {
        let center = frame.project(xy)?.unwrap();
        let hits = frame.hit_test(center)?;
        assert_eq!(hits[0].element().unwrap().reference(), Some(row));
        assert_eq!(hits[0].source_rows().unwrap().as_slice(), &[904]);
        assert!(hits[0].layer_slot().is_none());
        let piece = frame.output().drawn_element(row)?;
        assert_eq!(piece.panel(), &PanelPath::root());
        assert_eq!(piece.layer_slot(), None);
        assert!(!piece.is_empty());
    }
    assert_eq!(
        frame
            .output()
            .drawn_element(&heads[1].row_id(904))?
            .ink_bounds(),
        frame.output().drawn_element(&point)?.ink_bounds()
    );
    Ok(())
}

#[test]
fn scientific_float_insets_preserve_text_and_freeze_without_rebuilding_rows() -> Result<()> {
    use lichtung_plot::elements::{CustomElementCallback, CustomElementScope};
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let custom = Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |ctx| {
            seen.lock().unwrap().push(ctx.source_rows[0]);
            Ok(vec![Element::point_at(
                ctx.x[0].unwrap(),
                ctx.y[0].unwrap(),
            )?])
        }),
    );
    let layer = Layer::new([custom, Element::text("").name("caption")?])
        .x(NumericValues::new("x", [1., 2., 3.]))?
        .y(NumericValues::new("y", [2., 3., 4.]))?
        .text(CategoryValues::new("text", ["a", "middle", "c"])?)?
        .source_rows(SourceRows::new([2, 904, 3])?)?
        .name("obs")?;
    let inset = plot()
        .component(Placement::at(&layer, (18., 20.))?.size(300., 210.))?
        .component(Placement::at(Element::text("other"), (12., 260.))?)?;
    let parent = plot().inset(&inset, LayoutRect::fraction(0.05, 0.05, 0.90, 0.90)?)?;
    let child = Canvas::grid(1, 1)?.panel(0, 0, parent)?;
    let page = Canvas::grid(1, 2)?
        .size(1600, 760)
        .panel(0, 0, &child)?
        .panel(0, 1, child)?;
    let path = |col| PanelPath::from((0, col)).panel(0, 0).inset(0);
    let root = |col| page.element_ref(Q::root().panel(path(col)).name("obs"));
    let left = root(0)?;
    let right = root(1)?;
    assert_ne!(left, right);
    assert_eq!(
        page.data_roles_in(&path(0))?.len(),
        plot().data_roles()?.len()
    );
    assert!(page.element_info(&inset.element_ref("obs")?).is_err());
    let caption = |head| page.element_ref(Q::children(head).name("caption"));
    let a = caption(&left)?;
    let b = caption(&right)?;
    let local = page.element_ref(Q::root().panel(path(1)).role(ElementRole::Text))?;
    let page = page
        .edit_elements([a.row_id(904), local.clone()], ElementEdit::font_size(24.)?)?
        .move_elements([a.clone()], LayerOrder::Below)?;
    assert_eq!(page.element_info(&a)?.order(), 0);
    assert_eq!(page.element_info(&b)?.order(), 1);
    let size = |text| page.element_properties(&text)?.font_size();
    assert_eq!(size(a.row_id(904))?, Some(24.));
    assert_ne!(size(b.row_id(904))?, Some(24.));
    assert_eq!(size(local.clone())?, Some(24.));
    assert!(page
        .clone()
        .move_elements([left.clone()], LayerOrder::after(&local))
        .is_err());
    let changed = page
        .clone()
        .replace_element(&a, Element::text("").name("donor")?)?;
    assert!(changed.element_info(&a).is_err());
    let fresh = changed.element_ref(Q::children(&left).name("caption"))?;
    assert_eq!(changed.element_info(&fresh)?.order(), 0);
    let short = changed.remove_elements([fresh, local])?;
    assert_eq!(short.elements(Q::children(&left))?.len(), 1);
    assert_eq!(short.element_info(&b)?.order(), 1);
    assert!(calls.lock().unwrap().is_empty());
    let frame = page.render_for_picking()?;
    let out = frame.output();
    for (col, head) in [left, right].iter().enumerate() {
        let text = page
            .element_ref(Q::children(head).name("caption"))?
            .row_id(904);
        assert_eq!(
            page.element_info(&text)?.attachment(),
            ElementAttachment::Component
        );
        let piece = out.drawn_element(&text)?;
        assert_eq!(piece.panel(), &path(col));
        let ink = out.text_metrics(&text)?.page_ink_bounds().unwrap();
        assert_eq!(
            out.text_metrics(head.row_id(904))?.page_ink_bounds(),
            Some(ink)
        );
        assert!((piece.ink_bounds().unwrap().left() - ink.left()).abs() < 0.1);
        assert!(!out.text_outline(&text)?.is_empty());
        assert!(frame
            .elements()
            .iter()
            .any(|p| p.reference() == Some(&text)));
        assert!(frame.project_in(&path(col), (5., 5.))?.is_some());
        let frozen = Canvas::free()
            .size(500, 330)
            .panel_placement(Placement::boxed(&piece, (20., 20., 220., 120.))?)?;
        assert!(frozen.render_for_picking()?.elements().is_empty());
    }
    out.pixels()?;
    assert_eq!(*calls.lock().unwrap(), [2, 904, 3, 2, 904, 3]);
    Ok(())
}

#[test]
fn scientific_float_live_layer_row_and_opaque_cover_obey_paint_order() -> Result<()> {
    use lichtung_plot::{coordinates::Transform2D, layout::PanelOrder, Color};
    let area = RectRef::plot_area(PanelPath::root());
    let layer = Layer::new([Element::point().point_radius(8.)?])
        .name("sample")?
        .x(NumericValues::new("x", [5.]))?
        .y(NumericValues::new("y", [5.]))?
        .source_rows(SourceRows::new([904])?)?;
    let cover = Layer::new([Element::rect(4., 4., 2., 2.)?
        .no_stroke()
        .fill_paint(Color::rgb(15, 230, 105))
        .transform(Transform2D::data())])
    .name("cover")?;
    let chart = plot()
        .component(Placement::boxed(layer, area.clone())?.projection_from(PanelPath::root()))?
        .component(Placement::boxed(cover, area)?)?;
    let page = Canvas::free()
        .size(980, 640)
        .panel_at(chart, ("plot", LayoutRect::pixels(20., 20., 780., 540.)?))?;
    let root = |name| page.element_ref(Q::root().name(name).panel("plot".into()));
    let head = root("sample")?;
    let row = head.row_id(904);
    let patch = page.element_ref(Q::children(&root("cover")?))?;
    let page = page
        .panel_placement(("copy", Placement::at(&row, (840., 45.))?))?
        .move_free_panels(["copy"], PanelOrder::Below)?;
    assert!(page.clone().remove_elements([head.clone()]).is_err());
    let above = page.move_elements([head.clone()], LayerOrder::Above)?;
    let before = above.render_for_picking()?;
    let center = before.project((5., 5.))?.unwrap();
    let hits = before.hit_test(center)?;
    let mark = above.element_ref(Q::children(&head))?;
    assert_eq!(hits[0].element().unwrap().declaration(), Some(&mark));
    let page = above
        .edit_elements([row.clone()], ElementEdit::point_size(12.)?)?
        .move_elements([head], LayerOrder::Below)?;
    let frame = page.render_for_picking()?;
    let center = frame.project((5., 5.))?.unwrap();
    let hits = frame.hit_test(center)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].element().unwrap().declaration(), Some(&patch));
    let out = frame.output();
    let piece = out.drawn_element(&row)?;
    let copy = out.layout_report()?.rect(&RectRef::panel("copy"))?;
    assert!(piece.width() > before.output().drawn_element(&row)?.width());
    assert!((copy.width() - piece.width()).abs() < 0.01);
    assert_eq!(
        super::assets::sample(&out.pixels()?, center.0, center.1),
        [15, 230, 105, 255]
    );
    Ok(())
}

#[test]
fn scientific_float_root_order_and_retirement_use_the_complete_component_list() -> Result<()> {
    use lichtung_plot::Text;
    let chart = grouped_plot()?
        .component(Placement::at(Text::new("fixed"), (45., 65.))?)?
        .component(Placement::at(
            Element::text("local").name("label")?,
            (25., 40.),
        )?)?;
    let rail = chart.elements(Q::root())?[1].clone();
    let samples = chart.element_ref("samples")?;
    let label = chart.element_ref("label")?;
    let child = chart.element_ref(Q::children(&samples))?;
    for anchor in [&rail, &child, &chart.element_ref(LayerSlot::Primary)?] {
        assert!(chart
            .clone()
            .move_elements([samples.clone()], LayerOrder::after(anchor))
            .is_err());
    }
    assert!(chart
        .clone()
        .remove_elements([label.clone(), samples.clone(), child.clone()])
        .is_err());
    let moved = chart.move_elements([label.clone()], LayerOrder::before(&samples))?;
    assert_eq!(moved.element_info(&label)?.order(), 1);
    assert_eq!(moved.element_info(&samples)?.order(), 3);
    let replacement = Layer::new([Element::point()])
        .x(NumericValues::new("x", [100., 200., 300.]))?
        .y(NumericValues::new("y", [100., 200., 300.]))?
        .name("ignored")?;
    let replaced = moved.replace_element(&samples, replacement)?;
    assert!(replaced.element_info(&child).is_err());
    let fresh = replaced.element_ref("samples")?;
    assert_eq!(replaced.element_info(&fresh)?.order(), 3);
    assert!(!replaced
        .render()?
        .drawn_element(&fresh.row_slot(1))?
        .is_empty());
    let short = replaced
        .move_elements([fresh.clone()], LayerOrder::Below)?
        .remove_elements([rail, fresh])?;
    assert_eq!(short.get_components().len(), 2);
    assert_eq!(short.element_info(&label)?.order(), 1);
    assert!(short.element_ref(LayerSlot::Added(0)).is_err());
    Ok(())
}

#[test]
fn composing_an_installed_placement_preserves_member_paint_and_visibility() -> Result<()> {
    use lichtung_plot::Color;
    let layer = Layer::new([Element::point().point_radius(9.)?])
        .name("observations")?
        .x(NumericValues::new("x", [3., 7.]))?
        .y(NumericValues::new("y", [7., 3.]))?
        .source_rows(SourceRows::new([904, 17])?)?;
    let pin = Placement::boxed(layer, RectRef::plot_area(PanelPath::root()))?
        .projection_from(PanelPath::root());
    let page = plot().component(pin)?;
    let point = page.element_ref(Q::children(&page.element_ref("observations")?))?;
    let page = page
        .edit_elements(
            [point.row_id(904)],
            ElementEdit::point_color_fixed(Color::rgb(10, 194, 217)),
        )?
        .edit_elements([point.row_id(17)], ElementEdit::visible(false))?;
    let pin = page
        .get_components()
        .get(0)
        .unwrap()
        .get_placement()
        .unwrap()
        .clone();
    let base = plot().render_for_picking()?;
    let before = base.output().pixels()?;
    let after = base.output().compose([pin])?.pixels()?;
    let sample = |pixels, point| -> Result<_> {
        let (x, y) = base.project(point)?.unwrap();
        Ok(super::assets::sample(pixels, x, y))
    };
    assert_eq!(sample(&after, (3., 7.))?, [10, 194, 217, 255]);
    assert_eq!(sample(&after, (7., 3.))?, sample(&before, (7., 3.))?);
    Ok(())
}

#[test]
fn scientific_float_projection_and_nested_frame_dependencies_follow_the_placement() -> Result<()> {
    use lichtung_plot::coordinates::Transform2D;
    let layer = Layer::new([Element::point()])
        .name("pin")?
        .x(NumericValues::new("x", [2., 5., 8.]))?
        .y(NumericValues::new("y", [2., 5., 8.]))?;
    let secondary = |i| Transform2D::data().x_axis(AxisRef::secondary(AxisSide::Top, i));
    let chart = plot().component(Placement::at(&layer, (10., 10.))?)?;
    let root = chart.element_ref("pin")?;
    let mark = chart.element_ref(Q::children(&root))?;
    assert!(chart
        .edit_elements([mark], ElementEdit::transform(secondary(0)))
        .is_err());

    let path = PanelPath::from("nested").panel_named("frame");
    let nested = Canvas::free()
        .size(400, 300)
        .panel_placement(("frame", Placement::boxed(&layer, (30., 30., 200., 180.))?))?;
    let chart = plot().component(
        Placement::boxed(&layer, RectRef::panel(path.clone()))?
            .projection_from(PanelPath::from("provider")),
    )?;
    let provider =
        plot().secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 10.)?)?;
    let page = Canvas::free()
        .size(900, 640)
        .panel_at(
            nested,
            ("nested", LayoutRect::pixels(10., 10., 400., 300.)?),
        )?
        .panel_at(
            provider,
            ("provider", LayoutRect::pixels(450., 10., 400., 300.)?),
        )?
        .panel_at(chart, ("chart", LayoutRect::pixels(10., 10., 400., 300.)?))?;
    let frame = page.element_ref(Q::root().panel(path))?;
    let head = page.element_ref(Q::root().panel("chart".into()).name("pin"))?;
    let point = page.element_ref(Q::children(&head))?;
    assert!(page
        .clone()
        .replace_element(&point, Element::point().transform(secondary(1)))
        .is_err());
    let edited = page.edit_elements([point], ElementEdit::transform(secondary(0)))?;
    assert!(edited.clone().remove_elements([frame.clone()]).is_err());
    assert!(edited.clone().remove_free_panels(["provider"]).is_err());
    edited
        .remove_elements([frame, head])?
        .remove_free_panels(["provider"])?;
    Ok(())
}
