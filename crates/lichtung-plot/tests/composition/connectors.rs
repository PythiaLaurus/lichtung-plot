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
