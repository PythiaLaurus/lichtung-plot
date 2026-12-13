//! Visual ancestors own paint; the referenced declaration owns placement.
use super::route;
use lichtung_plot::{
    coordinates::Transform2D,
    elements::{ElementEdit, ElementQuery, ElementRef, ElementRole, Layer, LayerSlot},
    text::PathAlign,
    CategoryValues, Element, NumericValues, Plot, Result,
};

fn nested(road: &ElementRef, repeat: bool) -> Element {
    let label = Element::pathtext(road, "I")
        .align(PathAlign::Center)
        .repeat_groups(repeat);
    Element::group([Element::group([label.into()])])
}

fn role(parent: &ElementRef, role: ElementRole) -> ElementQuery {
    ElementQuery::children(parent).role(role)
}

#[test]
fn overlapping_sibling_blocks_extraction_only_in_a_visible_isolated_group() -> Result<()> {
    let plot = Plot::drawing()
        .size(400, 240)
        .add_named(route()?.transform(Transform2D::figure_px()), "road")?;
    let road = plot.element_ref("road")?;
    let coupled = Element::group([
        nested(&road, false),
        Element::rect(60., 45., 100., 70.)?.transform(Transform2D::figure_px()),
    ])
    .opacity(0.5)?;
    let joint = plot.add_named(coupled, "names")?;
    let names = joint.element_ref("names")?;
    let group = joint.element_ref(ElementQuery::children(&names))?;
    let branch = joint.element_ref(role(&group, ElementRole::Group))?;
    let sub = joint.element_ref(ElementQuery::children(&branch))?;
    let leaf = joint.element_ref(ElementQuery::children(&sub))?;
    let out = joint.render()?;
    assert_eq!(
        out.text_metrics(&leaf)?.path().unwrap().page_samples()[1],
        (110., 90.)
    );
    assert!(out.drawn_element(&leaf).is_err());
    assert!(!out.drawn_element(&group)?.is_empty());
    let transparent = joint
        .edit_elements([group], [ElementEdit::opacity(0.)?])?
        .render()?;
    assert!(transparent.text_metrics(&leaf)?.visible_bounds().is_none());
    assert!(transparent.drawn_element(&leaf)?.is_empty());
    Ok(())
}

#[test]
fn nested_snapshots_and_surviving_edges_require_the_live_owner() -> Result<()> {
    let plot = Plot::drawing().add_named(route()?, "road")?;
    let road = plot.element_ref("road")?;
    let group = nested(&road, false);
    let marker = Element::markers(
        NumericValues::new("x", [1.]),
        NumericValues::new("y", [2.]),
        group.clone(),
    )?;
    assert!(plot.clone().add(marker).is_err());
    let plot = plot.add_named(Layer::new([group, Element::rect(0., 0., 1., 1.)?]), "names")?;
    let names = plot.element_ref("names")?;
    let branch = plot.element_ref(role(&names, ElementRole::Group))?;
    let inner = plot.element_ref(ElementQuery::children(&branch))?;
    let label = plot.element_ref(ElementQuery::children(&inner))?;
    let snapshot = plot.read_element(&branch)?;
    assert!(Plot::drawing().add(snapshot.clone()).is_err());
    assert!(plot
        .clone()
        .edit_elements([inner], [ElementEdit::placement_offset((4., 5.))?])
        .is_err());
    let more = plot.clone().add(snapshot)?;
    assert!(more
        .remove_elements([branch.clone(), road.clone()])
        .is_err());
    plot.clone()
        .remove_elements([branch.clone(), road.clone()])?;
    let detached = plot.replace_element(&label, Element::text("now independent"))?;
    detached.remove_elements([road])?;
    Ok(())
}

fn lines() -> Result<Plot<lichtung_plot::kind::Line>> {
    Ok(Plot::line(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("y", [1., 1., 2., 2.]),
    )
    .group(CategoryValues::new("route", ["u", "u", "v", "v"])?)
    .x_limits(0., 1.)
    .y_limits(0., 3.))
}

#[test]
fn delegated_edits_retire_when_the_label_ancestor_is_replaced() -> Result<()> {
    let plot = lines()?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.add_named(nested(&root, true), "names")?;
    let names = plot.element_ref("names")?;
    let group = plot.element_ref(ElementQuery::children(&names))?;
    let branch = plot.element_ref(ElementQuery::children(&group))?;
    let old = names.group("u");
    let plot = plot.edit_elements([old.clone()], [ElementEdit::visible(false)])?;
    let replaced = plot.replace_element(&branch, nested(&root, true))?;
    let out = replaced.render()?;
    assert!(out.text_metrics(&old).is_err() && out.drawn_element(&old).is_err());
    assert!(!out
        .text_metrics(replaced.element_ref("names")?.group("u"))?
        .is_hidden());
    Ok(())
}
