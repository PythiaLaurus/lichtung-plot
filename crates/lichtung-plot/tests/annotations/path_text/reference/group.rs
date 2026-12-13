//! An external label follows one live path through its actual group ancestry.
use super::{carrier, child};
use lichtung_plot::{
    coordinates::{Affine2D, AxisInterval, AxisSide, DataClip, SecondaryAxis, Transform2D},
    elements::{
        ElementEdit, ElementKind, ElementQuery, ElementRef, ElementRole, Layer, LayerOrder,
        Overlay, Path2D, PathTextCarrier,
    },
    layout::{FacetSpec, PanelPath, Rect, RectRef},
    text::PathAlign,
    Canvas, CategoryValues, Element, NumericValues, Plot, Result,
};

fn path() -> Result<Element> {
    Ok(Element::path(Path2D::from_points(
        [(0., 0.), (100., 0.)],
        false,
    )?))
}

fn children(parent: &ElementRef, role: ElementRole) -> ElementQuery {
    ElementQuery::children(parent).role(role)
}

#[test]
fn nested_origins_follow_the_live_leaf_despite_clipping_reorder_and_edits() -> Result<()> {
    let inner = Element::group([Element::text("key"), path()?.offset(3., 4.)?])
        .at((12., 18.), Transform2D::local())?
        .offset(5., 6.)?;
    let outer = Element::group([Element::text("other"), inner])
        .at((40., 50.), Transform2D::figure_px())?
        .offset(7., 8.)?
        .clip(
            DataClip::path(Path2D::rect(60., 78., 40., 20.)?)?
                .transform(Transform2D::figure_px())?,
        );
    let plot = Plot::drawing()
        .size(400, 240)
        .add_named(outer.clone(), "river")?;
    let river = plot.element_ref("river")?;
    let root = plot.element_ref(ElementQuery::children(&river))?;
    let branch = plot.element_ref(children(&root, ElementRole::Group))?;
    let leaf = plot.element_ref(children(&branch, ElementRole::Path))?;
    let plot = plot.add_with(
        Element::pathtext(&river, "I").align(PathAlign::Center),
        Overlay::default().name("name").order(LayerOrder::Below),
    )?;
    let name = plot.element_ref("name")?;
    let label = plot.element_ref(ElementQuery::children(&name))?;
    let snapshot = plot.read_element(&label)?;
    assert!(
        matches!(snapshot.get_element().unwrap().kind(), ElementKind::PathText { guide, .. }
        if guide.carrier == PathTextCarrier::Element(leaf.clone()))
    );
    let frame = plot.render_for_picking()?;
    let metrics = frame.output().text_metrics(&name)?;
    let route = metrics.path().unwrap();
    assert_eq!(route.page_samples()[1], (117., 86.));
    assert!((route.length() - 100.).abs() < 1e-7);
    let on_leaf = |point| -> Result<bool> {
        Ok(frame
            .hit_test(point)?
            .iter()
            .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)))
    };
    assert!(on_leaf((85., 86.))? && !on_leaf((145., 86.))?);
    let moved = plot
        .clone()
        .move_elements([branch.clone()], LayerOrder::Below)?
        .move_elements([leaf.clone()], LayerOrder::Below)?;
    assert_eq!(moved.render()?.text_metrics(&name)?, metrics);
    let edited = moved
        .edit_elements(
            [branch.clone()],
            [ElementEdit::placement_offset((10., 16.))?],
        )?
        .edit_elements([root.clone()], [ElementEdit::visible(false)])?;
    assert_eq!(
        edited
            .render()?
            .text_metrics(&name)?
            .path()
            .unwrap()
            .page_samples()[1],
        (122., 96.)
    );
    let explicit = edited.edit_elements(
        [leaf.clone()],
        [ElementEdit::transform(
            Transform2D::figure_px().after(Affine2D::translate(30., 40.)?),
        )],
    )?;
    assert_eq!(
        explicit
            .render()?
            .text_metrics(&name)?
            .path()
            .unwrap()
            .page_samples()[1],
        (80., 40.)
    );
    for target in [&leaf, &branch, &root, &river] {
        assert!(plot.clone().remove_elements([target.clone()]).is_err());
        assert!(plot
            .clone()
            .replace_element(target, plot.read_element(target)?)
            .is_err());
    }
    let retired = plot.clone().remove_elements([name, branch.clone()])?;
    assert!(retired.clone().add(snapshot.clone()).is_err());
    let detached = snapshot
        .get_element()
        .unwrap()
        .clone()
        .with_path(Path2D::circle(100., 100., 70.)?)?;
    let next = plot
        .replace_element(&label, detached)?
        .replace_element(&root, outer)?;
    assert!(next.clone().add(snapshot).is_err());
    assert!(next.read_element(&leaf).is_err());
    next.remove_elements([river])?;
    Ok(())
}

#[test]
fn shorthand_never_chooses_a_sibling_or_a_marker_prototype() -> Result<()> {
    let group = Element::group([path()?, path()?]);
    let plot = Plot::drawing()
        .add_named(group.clone(), "pair")?
        .add_named(
            Element::markers(
                NumericValues::new("x", [0., 1.]),
                NumericValues::new("y", [0., 1.]),
                group,
            )?,
            "marks",
        )?;
    let pair = plot.element_ref("pair")?;
    let root = plot.element_ref(ElementQuery::children(&pair))?;
    let paths = plot.elements(children(&root, ElementRole::Path))?;
    assert!(plot.clone().pathtext(pair, "ambiguous").is_err());
    assert!(plot
        .clone()
        .pathtext(plot.element_ref("marks")?, "prototype")
        .is_err());
    let plot = plot
        .pathtext(&paths[1], "selected")?
        .remove_elements([paths[0].clone()])?;
    assert!(plot.remove_elements([paths[1].clone()]).is_err());
    Ok(())
}

#[test]
fn group_axis_and_parts_survive_overlay_and_canvas() -> Result<()> {
    let tf = Transform2D::data().x_axis(AxisSide::Top.into());
    let group = Element::group([Element::group([path()?]).transform(tf).offset(0., 12.)?])
        .transform(Transform2D::figure_px());
    let source = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(-1., 1.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 100.)?
                .breaks([AxisInterval::open(40., 60.)?])?
                .reversed(true)?,
        )?
        .add_named(group, "river")?;
    let river = source.element_ref("river")?;
    let source = source.add_with(
        Element::pathtext(river, "N")
            .part(1)
            .align(PathAlign::Center),
        Overlay::default().order(LayerOrder::Below).name("label"),
    )?;
    let plot = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(-1., 1.)
        .overlay(source)?;
    let canvas = Canvas::grid(1, 2)?
        .size(920, 320)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?;
    let get = |col| -> Result<_> {
        let outer = child(&canvas, col, "river")?;
        let group = canvas.element_ref(ElementQuery::children(&outer))?;
        let path = canvas.element_ref(ElementQuery::children(&group))?;
        let label = child(&canvas, col, "label")?;
        assert_eq!(carrier(&canvas, &label)?, path);
        Ok((group, path, label))
    };
    let (left, _, name) = get(0)?;
    let (_, road, other) = get(1)?;
    assert!(canvas.clone().remove_elements([left.clone()]).is_err());
    let frame = canvas
        .clone()
        .edit_elements(
            [left],
            [ElementEdit::transform(
                Transform2D::data()
                    .x_axis(AxisSide::Top.into())
                    .after(Affine2D::translate(0., 15.)?),
            )],
        )?
        .render_for_picking()?;
    let output = frame.output();
    let first = output.text_metrics(&name)?;
    let second = output.text_metrics(&other)?;
    let (a, b) = (first.path().unwrap(), second.path().unwrap());
    let area = output.layout_report()?.rect(&RectRef::plot_area((0, 1)))?;
    assert!((b.length() - area.width() * 0.48).abs() < 0.003 && b.tangent().0 < -0.99);
    assert!((a.page_samples()[1].1 - b.page_samples()[1].1 - (15. - 12.)).abs() < 0.003);
    assert!(frame
        .hit_test(b.page_samples()[1])?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&road)));
    assert!(!output.drawn_element(&road)?.is_empty());
    Ok(())
}

#[test]
fn fitted_group_viewport_supplies_the_same_local_origin_and_scale_as_ink() -> Result<()> {
    let group = Element::group([path()?]).viewport(Rect::new(-10., -25., 120., 50.)?);
    let drawing = Plot::drawing().size(480, 300).add_named(
        Layer::new([group]).transform(Transform2D::local())?,
        "river",
    )?;
    let river = drawing.element_ref("river")?;
    let drawing = drawing.add_named(
        Element::pathtext(&river, "I").align(PathAlign::Center),
        "name",
    )?;
    let group = drawing.element_ref(ElementQuery::children(&river))?;
    let leaf = drawing.element_ref(ElementQuery::children(&group))?;
    let frame = drawing.render_for_picking()?;
    let out = frame.output();
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let m = out.text_metrics(drawing.element_ref("name")?)?;
    let guide = m.path().unwrap();
    let scale = (area.width() / 120.).min(area.height() / 50.);
    let (x, y) = guide.page_samples()[1];
    assert!((guide.length() - 100. * scale).abs() < 0.003);
    assert!(
        (x - area.left() - area.width() / 2.).abs() < 0.003
            && (y - area.top() - area.height() / 2.).abs() < 0.003
    );
    assert!(frame
        .hit_test((x + 20., y))?
        .iter()
        .any(|h| h.element().and_then(|e| e.reference()) == Some(&leaf)));
    Ok(())
}

#[test]
fn source_view_keeps_the_group_anchor_axis_and_its_local_edit() -> Result<()> {
    let source = Plot::line(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [0., 0., 1., 1.]),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "site",
        ["a", "a", "b", "b"],
    )?))
    .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(10., 20.)?)?
    .add_named(
        Element::group([path()?]).at(
            (12.5, 0.5),
            Transform2D::data().x_axis(AxisSide::Top.into()),
        )?,
        "river",
    )?;
    let river = source.element_ref("river")?;
    let local = source.element_ref(
        ElementQuery::root()
            .name("river")
            .panel(PanelPath::root().facet("b")),
    )?;
    let group = source.element_ref(ElementQuery::children(&local))?;
    let source = source
        .edit_elements([group], [ElementEdit::placement_offset((7., 15.))?])?
        .add_named(
            Element::pathtext(river, "I").align(PathAlign::Center),
            "label",
        )?;
    let plot = Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 0.]),
    )
    .x_limits(0., 1.)
    .y_limits(0., 1.)
    .overlay_with(source, Overlay::default().source_view("b"))?;
    let out = plot.render()?;
    let area = out
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let m = out.text_metrics(plot.element_ref("label")?)?;
    let (x, y) = m.path().unwrap().page_samples()[1];
    assert!((x - area.left() - area.width() * 0.25 - 57.).abs() < 0.003);
    assert!((y - area.top() - area.height() * 0.5 - 15.).abs() < 0.003);
    Ok(())
}
