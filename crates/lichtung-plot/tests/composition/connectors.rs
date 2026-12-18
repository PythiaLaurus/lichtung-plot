use super::{Canvas, NumericValues, Plot};
use lichtung_plot::{
    composition::{CompositionPlan, ObjectFit, Placement},
    coordinates::AxisScale,
    elements::ElementRole,
    layout::{PanelPath, PlacePoint, RectRef},
    style::{ArrowStyle, Stroke},
    Color, Element, Result,
};

fn page(max: f64) -> Result<Canvas> {
    let panel = || {
        Plot::scatter(
            NumericValues::new("x", [1., 10.]),
            NumericValues::new("y", [0., 1.]),
        )
        .y_limits(0., 1.)
    };
    Ok(Canvas::grid(1, 2)?
        .panel(0, 0, panel().x_limits(0., 20.))?
        .name_panel(0, 0, "A")?
        .panel(0, 1, panel().x_scale(AxisScale::Log10).x_limits(1., max))?
        .name_panel(0, 1, "B")?
        .size(860, 360))
}

fn anchor(panel: &str) -> Result<PlacePoint> {
    PlacePoint::project((10., 0.5))?.panel(PanelPath::root().panel_named(panel))
}

fn link() -> Result<Element> {
    Ok(Element::connector(anchor("A")?, anchor("B")?)?
        .shrink_px(12., 18.)?
        .stroke(Stroke::new(Color::rgb(195, 23, 65), 3.)?)
        .arrow(ArrowStyle::filled()))
}

#[test]
fn frozen_connector_uses_both_panel_windows_and_owns_the_gap() -> Result<()> {
    let placement = Placement::connector(link()?)?;
    assert_eq!(
        placement
            .get_connector()
            .unwrap()
            .get_connector()
            .unwrap()
            .end,
        anchor("B")?
    );
    let frame =
        |max| CompositionPlan::new(page(max)?.render()?, [placement.clone()])?.render_for_picking();
    let old = frame(100.)?;
    let changed = frame(10.)?;
    for (scene, fraction) in [(&changed, 1.), (&old, 0.5)] {
        let report = scene.output().layout_report()?;
        let area = |name| report.rect(&RectRef::plot_area(PanelPath::root().panel_named(name)));
        let a = area("A")?;
        let b = area("B")?;
        let start = (a.left() + a.width() / 2., a.top() + a.height() / 2.);
        let end = (b.left() + fraction * b.width(), b.top() + b.height() / 2.);
        let len = (end.0 - start.0).hypot(end.1 - start.1);
        let at = |distance: f64| {
            (
                start.0 + distance * (end.0 - start.0) / len,
                start.1 + distance * (end.1 - start.1) / len,
            )
        };
        let hit = |d| -> Result<bool> {
            Ok(scene
                .hit_test(at(d))?
                .iter()
                .any(|h| h.placement_index() == Some(0)))
        };
        assert!(!hit(10.)? && hit(14.)?);
        assert!(hit(len - 20.)? && !hit(len - 16.)?);
        let hits = scene.hit_test(at(len * 0.5))?;
        assert_eq!(hits[0].element().unwrap().role(), ElementRole::Connector);
        assert!(hits[0].source_rows().is_none());
    }
    Ok(())
}

#[test]
fn connector_rejects_conflicting_targets_and_reports_the_failed_endpoint() -> Result<()> {
    let base = page(100.)?.render()?;
    assert!(Placement::connector(link()?)?
        .fit(ObjectFit::Fill)
        .validate()
        .is_err());
    assert!(Placement::at(link()?, (0., 0.))?.validate().is_err());
    let missing = link()?.with_endpoints(anchor("A")?, anchor("missing")?)?;
    let err = base
        .compose([Placement::connector(missing)?])
        .err()
        .unwrap()
        .to_string();
    assert!(
        err.contains("connector end") && err.contains("missing"),
        "{err}"
    );
    let short = link()?.with_endpoints(PlacePoint::xy(0., 0.)?, PlacePoint::xy(30., 0.)?)?;
    let err = base
        .compose([Placement::connector(short)?])
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("insufficient"), "{err}");
    Ok(())
}

#[test]
fn canvas_connector_belongs_to_each_mount_and_survives_as_frozen_ink() -> Result<()> {
    use lichtung_plot::elements::{ElementAttachment, ElementEdit, ElementQuery, ElementSnapshot};
    let query = |path| {
        ElementQuery::root()
            .panel(path)
            .role(ElementRole::Connector)
            .name("peak")
    };
    let child = page(100.)?.add_connector(link()?.name("peak")?)?;
    let original = child.element_ref(query(PanelPath::root()))?;
    assert_eq!(
        child.element_info(&original)?.attachment(),
        ElementAttachment::Component
    );
    assert!(original.layer_slot().is_none());
    let page = Canvas::grid(2, 1)?
        .panel(0, 0, &child)?
        .panel(1, 0, &child)?
        .size(940, 800);
    let top = PanelPath::from((0, 0));
    let bottom = PanelPath::from((1, 0));
    let a = page.element_ref(query(top.clone()))?;
    let b = page.element_ref(query(bottom.clone()))?;
    assert_ne!(a, b);
    assert!(page.read_element(&original).is_err());
    let page = page.edit_elements([a.clone()], ElementEdit::line_width(7.)?)?;
    let ElementSnapshot::Element(link) = page.read_element(&a)? else {
        panic!("expected connector")
    };
    assert!(page
        .clone()
        .replace_element(
            &a,
            link.clone()
                .with_endpoints(anchor("A")?, anchor("missing")?)?
        )
        .is_err());
    let page = page.replace_element(&a, link.with_endpoints(anchor("B")?, anchor("A")?)?)?;
    let fresh = page.element_ref(query(top.clone()))?;
    assert!(page.read_element(&a).is_err());
    assert_eq!(page.element_properties(&fresh)?.line_width()?, Some(7.));
    let frame = page.render_for_picking()?;
    for (path, owner) in [(top, &fresh), (bottom, &b)] {
        let point = |col| frame.project_in(&path.clone().panel(0, col), (10., 0.5));
        let (x0, y0) = point(0)?.unwrap();
        let (x1, y1) = point(1)?.unwrap();
        let hits = frame.hit_test((x0.midpoint(x1), y0.midpoint(y1)))?;
        assert_eq!(hits[0].element().unwrap().reference(), Some(owner));
        assert!(hits[0].source_rows().is_none());
    }
    let piece = frame.output().drawn_element(&fresh)?;
    let changed = page.remove_elements([fresh.clone()])?;
    assert!(changed.read_element(&fresh).is_err());
    assert!(changed.read_element(&b).is_ok());
    assert!(piece.width() > 200.);
    let flat = lichtung_plot::composition::ImageAsset::from_png_bytes(&super::assets::rgba_png(
        900,
        300,
        &vec![255; 900 * 300 * 4],
    ))?;
    assert!(flat
        .compose([Placement::connector(self::link()?)?])
        .is_err());
    let pasted = flat.compose([Placement::at(&piece, (5., 5.))?])?;
    assert_ne!(
        super::assets::sample(
            &pasted.pixels()?,
            5. + piece.width() / 2.,
            5. + piece.height() / 2.
        ),
        [255; 4]
    );
    Ok(())
}

#[test]
fn live_copy_waits_for_the_root_connector_and_protects_its_birth() -> Result<()> {
    use lichtung_plot::{elements::ElementQuery, layout::Anchor};
    let page = Canvas::free()
        .size(480, 240)
        .panel_placement((
            "label",
            Placement::at(
                Element::rect(0., 0., 40., 20.)?.fill_paint(Color::rgb(25, 35, 45)),
                (45., 55.),
            )?,
        ))?
        .add_connector(Element::connector(
            PlacePoint::on(RectRef::panel("label"), Anchor::Right),
            PlacePoint::xy(305., 65.)?,
        )?)?;
    let root = page.element_ref(
        ElementQuery::root()
            .role(ElementRole::Connector)
            .panel(PanelPath::root()),
    )?;
    let page = page.panel_placement(("copy", Placement::at(&root, (30., 150.))?))?;
    let out = page.render()?;
    let copy = out.layout_report()?.rect(&RectRef::panel("copy"))?;
    assert!((copy.width() - out.drawn_element(&root)?.width()).abs() < 1e-6);
    assert!(page.remove_elements([root]).is_err());
    Ok(())
}
