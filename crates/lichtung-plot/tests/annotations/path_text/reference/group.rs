//! An external label follows one live path through its actual group ancestry.
use lichtung_plot::{
    coordinates::{Affine2D, AxisSide, DataClip, SecondaryAxis, Transform2D},
    elements::{
        ElementEdit, ElementQuery, ElementRef, ElementRole, Layer, LayerOrder, Overlay, Path2D,
    },
    layout::{FacetSpec, PanelPath, Rect, RectRef},
    text::PathAlign,
    CategoryValues, Element, NumericValues, Plot, Result,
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
fn detached_path_inherits_the_nearest_group_transform() -> Result<()> {
    let inner = Transform2D::figure_px().after(Affine2D::translate(25., 60.)?);
    let branch = Element::group([path()?]).transform(inner.clone());
    let outer = Element::group([branch]).transform(Transform2D::panel_px());
    let plot = Plot::drawing().add_named(outer, "track")?;
    let root = plot.element_ref(ElementQuery::children(&plot.element_ref("track")?))?;
    let group = plot.element_ref(children(&root, ElementRole::Group))?;
    let leaf = plot.element_ref(children(&group, ElementRole::Path))?;
    let snapshot = plot.read_element(&leaf)?;
    assert_eq!(
        snapshot.get_element().unwrap().get_transform(),
        Some(&inner)
    );
    Ok(())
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
    let plot = Plot::drawing().size(400, 240).add_named(outer, "river")?;
    let river = plot.element_ref("river")?;
    let root = plot.element_ref(ElementQuery::children(&river))?;
    let branch = plot.element_ref(children(&root, ElementRole::Group))?;
    let leaf = plot.element_ref(children(&branch, ElementRole::Path))?;
    let plot = plot.add_with(
        Element::pathtext(&river, "I").align(PathAlign::Center),
        Overlay::default().name("name").order(LayerOrder::Below),
    )?;
    let name = plot.element_ref("name")?;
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
        .move_elements([branch.clone()], LayerOrder::Below)?
        .move_elements([leaf.clone()], LayerOrder::Below)?;
    let edited = moved
        .edit_elements([branch], [ElementEdit::placement_offset((10., 16.))?])?
        .edit_elements([root], [ElementEdit::visible(false)])?;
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
        [leaf],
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
