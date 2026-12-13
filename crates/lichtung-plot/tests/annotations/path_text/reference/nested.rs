//! Visual ancestors own paint; the referenced declaration owns placement.
use super::{carrier, child, layer, route};
use lichtung_plot::{
    coordinates::{DataClip, Transform2D},
    elements::{
        DrawnSelector, ElementEdit, ElementQuery, ElementRef, ElementRole, Layer, LayerOrder,
        LayerSlot, Overlay, Path2D,
    },
    layout::{FacetSpec, PanelPath},
    text::PathAlign,
    Canvas, CategoryValues, Element, NumericValues, Plot, Result,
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
fn visual_ancestors_preserve_placement_and_control_ink_and_extraction() -> Result<()> {
    let plot = Plot::drawing()
        .size(400, 240)
        .add_named(route()?.transform(Transform2D::figure_px()), "road")?;
    let road = plot.element_ref("road")?;
    let plot = plot.add_named(nested(&road, false), "names")?;
    let names = plot.element_ref("names")?;
    let outer = plot.element_ref(ElementQuery::children(&names))?;
    let inner = plot.element_ref(ElementQuery::children(&outer))?;
    let label = plot.element_ref(ElementQuery::children(&inner))?;
    let plot = plot.edit_elements(
        [names.clone()],
        [ElementEdit::text("river"), ElementEdit::font_size(24.)?],
    )?;
    let full = plot.render()?;
    let m = full.text_metrics(&label)?;
    assert_eq!(m, full.text_metrics(&names)?);
    assert!(m.width() > 35. && (m.font_size() - 24.).abs() < 1e-6);
    assert_eq!(m.path().unwrap().page_samples()[1], (110., 90.));
    let hidden = plot
        .clone()
        .edit_elements([inner.clone()], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics(&names)?.is_hidden());
    assert!(hidden.drawn_element(&label).is_err());
    let clipped = plot
        .clone()
        .edit_elements(
            [inner.clone()],
            [ElementEdit::clip(
                DataClip::path(Path2D::rect(0., 0., 20., 20.)?)?
                    .transform(Transform2D::figure_px())?,
            )],
        )?
        .render()?;
    let zero = plot
        .clone()
        .edit_elements([outer.clone()], [ElementEdit::opacity(0.)?])?
        .render_for_picking()?;
    for output in [&clipped, zero.output()] {
        let current = output.text_metrics(&label)?;
        assert_eq!(current.path(), m.path());
        assert!(current.visible_bounds().is_none());
        assert!(output.drawn_element(&label)?.is_empty());
    }
    let coupled = Element::group([
        nested(&road, false),
        Element::rect(60., 45., 100., 70.)?.transform(Transform2D::figure_px()),
    ])
    .opacity(0.5)?;
    let joint = plot.replace_element(&outer, coupled)?;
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
    let leaf = plot.element_ref(ElementQuery::children(&road))?;
    let group = nested(&road, false);
    let marker = Element::markers(
        NumericValues::new("x", [1.]),
        NumericValues::new("y", [2.]),
        group.clone(),
    )?;
    for invalid in [
        group.clone().at((1., 2.), Transform2D::figure_px())?,
        Element::group([group.clone().transform(Transform2D::local())]),
        marker,
    ] {
        let error = plot.clone().add(invalid).err().unwrap().to_string();
        assert!(error.contains("pathtext"), "{error}");
    }
    let plot = plot.add_named(Layer::new([group, Element::rect(0., 0., 1., 1.)?]), "names")?;
    let names = plot.element_ref("names")?;
    let branch = plot.element_ref(role(&names, ElementRole::Group))?;
    let inner = plot.element_ref(ElementQuery::children(&branch))?;
    let label = plot.element_ref(ElementQuery::children(&inner))?;
    let snapshot = plot.read_element(&branch)?;
    assert!(Plot::drawing().add(snapshot.clone()).is_err());
    assert!(plot
        .clone()
        .replace_element(&leaf, snapshot.clone())
        .is_err());
    assert!(plot
        .clone()
        .replace_element(&road, Layer::new([route()?]))
        .is_err());
    for ancestor in [&names, &branch, &inner] {
        let err = plot
            .clone()
            .edit_elements(
                [ancestor.clone()],
                [ElementEdit::placement_offset((4., 5.))?],
            )
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("pathtext") && err.contains("carrier"), "{err}");
    }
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
fn repeated_nested_leaf_keeps_its_keys_across_early_measurement_overlay_and_canvas() -> Result<()> {
    let source = lines()?.overlay_with(lines()?, Overlay::default().name("lines"))?;
    let lines_ref = source.element_ref("lines")?;
    let group = Element::group([
        nested(&lines_ref, true),
        Element::rect(2., 2., 8., 8.)?.transform(Transform2D::panel_px()),
    ]);
    let source = source.add_with(
        group,
        Overlay::default().name("names").order(LayerOrder::Below),
    )?;
    let names = source.element_ref("names")?;
    let outer = source.element_ref(ElementQuery::children(&names))?;
    let sibling = source.element_ref(role(&outer, ElementRole::Rectangle))?;
    let branch = source.element_ref(role(&outer, ElementRole::Group))?;
    let parent = source.element_ref(ElementQuery::children(&branch))?;
    let label = source.element_ref(ElementQuery::children(&parent))?;
    for r in [&sibling, &outer, &parent] {
        assert!(source.element_info(r)?.group_keys().is_empty());
        assert!(source.element_info(&r.group("u")).is_err());
    }
    for r in [&names, &label] {
        assert_eq!(
            source.element_info(r)?.group_keys(),
            source.element_info(&lines_ref)?.group_keys()
        );
        assert!(source.element_info(&r.group("bad")).is_err());
    }
    let source = source
        .edit_elements([names.group("v")], [ElementEdit::visible(false)])?
        .edit_elements([label.group("u")], [ElementEdit::font_size(26.)?])?;
    let mixed = source
        .clone()
        .replace_element(&sibling, Element::text("ordinary").visible(false))?;
    let ambiguous = mixed.element_ref("names")?;
    assert!(mixed.element_info(&ambiguous.group("u")).is_err());
    assert!(mixed
        .clone()
        .edit_elements([ambiguous.clone()], [ElementEdit::text("ambiguous")])
        .is_err());
    let out = mixed.render()?;
    assert!(out.text_metrics(&ambiguous).is_err());
    assert!(out.drawn_element(&names.group("u")).is_err());
    assert!(out
        .select_drawn(
            &DrawnSelector::new()
                .name("names")
                .role(ElementRole::Layer)
                .group("u")
        )
        .is_err());
    assert!(!out.text_metrics(label.group("v"))?.is_hidden());
    assert!((out.text_metrics(label.group("u"))?.font_size() - 26.).abs() < 1e-6);
    let source = source.move_elements([sibling], LayerOrder::Below)?;
    let hidden = source
        .clone()
        .edit_elements([parent], [ElementEdit::visible(false)])?
        .render()?;
    assert!(hidden.text_metrics(label.group("u"))?.is_hidden());
    let host = lines()?.overlay(source)?;
    let canvas = Canvas::grid(1, 2)?
        .size(1000, 350)
        .panel(0, 0, &host)?
        .panel(0, 1, &host)?;
    let get = |col| -> Result<_> {
        let names = layer(&canvas, col, "names")?;
        let root = child(&canvas, col, "names")?;
        let next = canvas.element_ref(role(&root, ElementRole::Group))?;
        let parent = canvas.element_ref(ElementQuery::children(&next))?;
        let label = canvas.element_ref(ElementQuery::children(&parent))?;
        assert_eq!(
            carrier(&canvas, &label)?,
            canvas.element_ref(role(&layer(&canvas, col, "lines")?, ElementRole::Line))?
        );
        Ok((names, label))
    };
    let (left, leaf) = get(0)?;
    let (_, other) = get(1)?;
    assert!(canvas
        .clone()
        .replace_element(&leaf, canvas.read_element(&other)?)
        .is_err());
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let selected = leaf.group("u");
    let m = out.text_metrics(&selected)?;
    assert_eq!(m, out.text_metrics(left.group("u"))?);
    assert!((m.font_size() - 26.).abs() < 1e-6);
    assert!(out.text_metrics(leaf.group("v"))?.is_hidden());
    assert!(!out.drawn_element(&left.group("u"))?.is_empty());
    assert!(out.drawn_element(&left.group("v")).is_err());
    let ink = m.visible_bounds().unwrap();
    let center = (ink.left() + ink.width() / 2., ink.top() + ink.height() / 2.);
    assert!(frame
        .hit_test(center)?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&selected)));
    Ok(())
}

#[test]
fn primary_domain_and_delegated_edits_retire_with_the_actual_text_leaf() -> Result<()> {
    let plot = lines()?;
    let root = plot.element_ref(LayerSlot::Primary)?;
    let plot = plot.add_named(nested(&root, true), "names")?;
    let names = plot.element_ref("names")?;
    let group = plot.element_ref(ElementQuery::children(&names))?;
    let branch = plot.element_ref(ElementQuery::children(&group))?;
    let leaf = plot.element_ref(ElementQuery::children(&branch))?;
    let panels = plot.clone().facet(FacetSpec::column(CategoryValues::new(
        "cell",
        ["a", "a", "b", "b"],
    )?));
    let local = panels.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().facet("a"))
            .name("names"),
    )?;
    let panels = panels.edit_elements([local.clone()], [ElementEdit::font_size(23.)?])?;
    assert!((panels.element_properties(&local)?.font_size()?.unwrap() - 23.).abs() < 1e-6);
    let out = panels.render()?;
    assert!((out.text_metrics(leaf.group("u"))?.font_size() - 23.).abs() < 1e-6);
    assert!((out.text_metrics(leaf.group("v"))?.font_size() - 23.).abs() > 1.);
    let old = names.group("u");
    let plot = plot
        .edit_elements([old.clone()], [ElementEdit::visible(false)])?
        .edit_elements([leaf.group("v")], [ElementEdit::font_size(29.)?])?;
    let changed = plot
        .clone()
        .group(CategoryValues::new("other", ["u", "u", "v", "v"])?);
    assert!(changed.element_info(&old).is_err());
    let fresh = changed.element_ref("names")?;
    let out = changed.render()?;
    assert!(!out.text_metrics(fresh.group("u"))?.is_hidden());
    assert!((out.text_metrics(fresh.group("v"))?.font_size() - 29.).abs() > 1.);
    let replaced = plot.clone().replace_element(&branch, nested(&root, true))?;
    let out = replaced.render()?;
    assert!(out.text_metrics(&old).is_err() && out.drawn_element(&old).is_err());
    assert!(!out
        .text_metrics(replaced.element_ref("names")?.group("u"))?
        .is_hidden());
    Ok(())
}
