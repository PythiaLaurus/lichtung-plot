//! A live guide depends on a declaration, never on painted or cached ink.

mod arc;
mod curve;
mod gap;
mod group;
mod nested;
mod polyline;
mod segment;

use lichtung_plot::{
    coordinates::Transform2D,
    elements::{ElementKind, ElementQuery, ElementRef, Path2D, PathTextCarrier},
    Canvas, Element, Plot, Result,
};

fn route() -> Result<Element> {
    Ok(Element::path(Path2D::from_points(
        [(20., 90.), (200., 90.)],
        false,
    )?))
}

fn labelled_plot() -> Result<lichtung_plot::Drawing> {
    let p = Plot::drawing()
        .add_named(route()?.transform(Transform2D::panel_px()), "river")?
        .add_named(
            route()?
                .transform(Transform2D::panel_px())
                .offset(0., 50.)?,
            "branch",
        )?;
    let river = p.element_ref("river")?;
    p.add_named(Element::pathtext(&river, "I"), "label")
}

fn layer(c: &Canvas, col: usize, name: &str) -> Result<ElementRef> {
    c.element_ref(ElementQuery::root().panel((0, col).into()).name(name))
}

fn child(c: &Canvas, col: usize, name: &str) -> Result<ElementRef> {
    c.element_ref(ElementQuery::children(&layer(c, col, name)?))
}

fn carrier(c: &Canvas, leaf: &ElementRef) -> Result<ElementRef> {
    let snapshot = c.read_element(leaf)?;
    let ElementKind::PathText { guide, .. } = snapshot.get_element().unwrap().kind() else {
        panic!("expected pathtext");
    };
    let PathTextCarrier::Element(r) = &guide.carrier else {
        panic!("lost carrier identity");
    };
    Ok(r.clone())
}

#[test]
fn canvas_rebind_and_retirement_require_the_live_placement() -> Result<()> {
    let plot = labelled_plot()?;
    let canvas = Canvas::grid(1, 2)?.panel(0, 0, &plot)?.panel(0, 1, &plot)?;
    let left = child(&canvas, 0, "label")?;
    let right = child(&canvas, 1, "label")?;
    let river = layer(&canvas, 0, "river")?;
    let branch = layer(&canvas, 0, "branch")?;
    // A different occurrence of the same declaration is still foreign.
    assert!(canvas
        .clone()
        .replace_element(&left, canvas.read_element(&right)?)
        .is_err());
    let rebound = canvas
        .clone()
        .replace_element(&left, Element::pathtext(&branch, "south"))?
        .remove_elements([river.clone()])?;
    let new = child(&rebound, 0, "label")?;
    assert!(rebound.read_element(&left).is_err());
    assert_eq!(carrier(&rebound, &new)?, child(&canvas, 0, "branch")?);
    assert_eq!(carrier(&rebound, &right)?, child(&canvas, 1, "river")?);
    let installed = canvas.clone().set_panel(0, 0, plot)?;
    let fresh = child(&installed, 0, "label")?;
    assert_ne!(fresh, left);
    assert!(installed
        .clone()
        .replace_element(&fresh, canvas.read_element(&left)?)
        .is_err());
    assert_eq!(carrier(&installed, &fresh)?, child(&installed, 0, "river")?);
    Ok(())
}
