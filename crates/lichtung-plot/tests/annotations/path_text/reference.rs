//! A live guide depends on a declaration, never on painted or cached ink.

mod arc;
mod curve;
mod gap;
mod group;
mod nested;
mod polyline;
mod segment;

use lichtung_plot::{
    coordinates::{AxisRef, AxisScale, AxisSide, SecondaryAxis, Transform2D},
    elements::{
        ElementEdit, ElementKind, ElementQuery, ElementRef, ElementRole, Layer, LayerOrder,
        LayerSlot, Overlay, Path2D, PathTextCarrier,
    },
    layout::{PanelPath, RectRef},
    output::Format,
    recipe::PlotRecipeScope,
    text::PathAlign,
    Canvas, Element, Plot, Result, Text, TextRun, TextRunStyle,
};

fn route() -> Result<Element> {
    Ok(Element::path(Path2D::from_points(
        [(20., 90.), (200., 90.)],
        false,
    )?))
}

#[test]
fn before_its_carrier_the_label_uses_live_axes_edits_and_its_own_ink() -> Result<()> {
    let layer = Layer::new([route()?]).x_axis(AxisRef::secondary(AxisSide::Top, 0))?;
    let plot = Plot::drawing()
        .size(400, 240)
        .x_limits(0., 1000.)
        .y_limits(0., 180.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(20., 2000.)?
                .scale(AxisScale::log(10.)?)?
                .reversed(true)?
                .visible(false),
        )?
        .add_named(layer, "river")?;
    let river = plot.element_ref("river")?;
    let path = plot.element_ref(ElementQuery::children(&river).role(ElementRole::Path))?;
    let plot = plot.add_with(
        Element::pathtext(&path, "river")
            .align(PathAlign::Center)
            .normal_offset(10.)?,
        Overlay::default()
            .name("name")
            .order(LayerOrder::before(&river)),
    )?;
    let name = plot.element_ref("name")?;
    let leaf = plot.element_ref(ElementQuery::children(&name).role(ElementRole::PathText))?;
    let first = plot.render()?;
    let area = first
        .layout_report()?
        .rect(&RectRef::plot_area(PanelPath::root()))?;
    let old = first.text_metrics(&leaf)?;
    let p = old.path().unwrap();
    assert!((p.length() - area.width() / 2.).abs() < 1e-7);
    assert!((p.page_samples()[1].0 - (area.left() + area.width() * 0.75)).abs() < 1e-7);
    assert!(p.tangent().0 < 0.);
    let label = Text::runs(vec![
        TextRun::from("    ").style(TextRunStyle::default().font_size(32.)?.underline(true))
    ]);
    let edited = plot
        .move_elements([river.clone()], LayerOrder::Below)?
        .edit_elements(
            [path.clone()],
            [ElementEdit::transform(Transform2D::figure_px())],
        )?
        .edit_elements([leaf.clone()], [ElementEdit::text(label.clone())])?;
    let snapshot = edited.read_element(&leaf)?;
    let el = snapshot.get_element().unwrap();
    assert!(el.get_path().is_none());
    assert!(matches!(el.kind(), ElementKind::PathText { text, guide }
        if text == &label && guide.carrier == PathTextCarrier::Element(path.clone())));
    let frame = edited.render_for_picking()?;
    let out = frame.output();
    let metrics = out.text_metrics(&leaf)?;
    assert_eq!(metrics, out.text_metrics(&name)?);
    assert_eq!(metrics.path().unwrap().page_samples()[1], (110., 80.));
    assert!(frame
        .hit_test((110., 84.))?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&leaf)));
    assert_eq!(old, first.text_metrics(&leaf)?);
    let frozen = out.drawn_element(&leaf)?;
    let replay = Plot::drawing().size(400, 240).add(frozen)?.render()?;
    assert!(!replay.encode(Format::svg().preserve_text(true))?.is_empty());
    for scope in [PlotRecipeScope::Full, PlotRecipeScope::Style] {
        let err = edited.get_recipe_with_scope(scope).unwrap_err().to_string();
        assert!(err.contains("pathtext"), "{err}");
    }
    Ok(())
}

#[test]
fn layer_shortcut_protects_the_actual_leaf_until_the_last_dependency_is_gone() -> Result<()> {
    let plot = Plot::drawing().add_named(Layer::new([Element::text("key"), route()?]), "river")?;
    let river = plot.element_ref("river")?;
    let path = plot.element_ref(ElementQuery::children(&river).role(ElementRole::Path))?;
    let fork = plot.clone().replace_element(&path, route()?)?;
    let plot = plot.pathtext(&river, "north")?;
    let name = plot.element_ref(LayerSlot::Added(1))?;
    let leaf = plot.element_ref(ElementQuery::children(&name).role(ElementRole::PathText))?;
    let snapshot = plot.read_element(&leaf)?;
    let el = snapshot.get_element().unwrap();
    assert!(matches!(el.kind(), ElementKind::PathText { guide, .. }
        if guide.carrier == PathTextCarrier::Element(path.clone())));
    assert!(fork.add(snapshot.clone()).is_err());
    assert!(plot.clone().replace_element(&path, route()?).is_err());
    assert!(plot
        .clone()
        .replace_element(&river, Layer::new([route()?]))
        .is_err());
    for r in [&path, &river] {
        let err = plot
            .clone()
            .remove_elements([r.clone()])
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("river") && err.contains("north"), "{err}");
    }
    let both = plot
        .clone()
        .remove_elements([river.clone(), name.clone()])?;
    assert!(both.elements(ElementQuery::root())?.is_empty());
    let rebound = both.add_named(route()?, "river")?;
    assert!(rebound.clone().add(snapshot.clone()).is_err());
    assert!(rebound.pathtext(&path, "stale").is_err());
    let more = plot.clone().add(snapshot.clone())?;
    assert!(more.remove_elements([name, river.clone()]).is_err());
    let explicit = el.clone().with_path(Path2D::circle(100., 100., 70.)?)?;
    let changed = plot
        .replace_element(&leaf, explicit)?
        .remove_elements([river])?;
    assert!(changed.read_element(&leaf).is_err());
    Ok(())
}

#[test]
fn attachment_checks_owner_kind_ambiguity_and_duplicate_positioning() -> Result<()> {
    let p = Plot::drawing().add_named(Layer::new([route()?, route()?]), "routes")?;
    let root = p.element_ref("routes")?;
    let paths = p.elements(ElementQuery::children(&root).role(ElementRole::Path))?;
    let r = &paths[1];
    assert!(p.clone().pathtext(&root, "ambiguous").is_err());
    assert!(p.clone().pathtext(r.row_slot(0), "row").is_err());
    assert!(Plot::drawing()
        .add_named(route()?, "routes")?
        .pathtext(r, "foreign")
        .is_err());
    assert!(p
        .clone()
        .add(Element::pathtext(r, "two").transform(Transform2D::data()))
        .is_err());
    assert!(p
        .clone()
        .add(Element::group([Element::pathtext(r, "group").into()]).offset(1., 2.)?)
        .is_err());
    let p = p.add_named(Element::pathtext(r.clone(), "one"), "label")?;
    let label = p.element_ref("label")?;
    let leaf = p.element_ref(ElementQuery::children(&label))?;
    assert!(p.clone().pathtext(&leaf, "cycle").is_err());
    assert!(p
        .clone()
        .replace_element(r, Element::pathtext(&leaf, "cycle"))
        .is_err());
    assert!(p
        .clone()
        .edit_elements([leaf], [ElementEdit::placement_offset((3., 5.))?])
        .is_err());
    assert!(p
        .clone()
        .edit_elements(
            [label.clone()],
            [ElementEdit::transform(Transform2D::data())]
        )
        .is_err());
    assert!(Plot::drawing().add(p.read_element(&label)?).is_err());
    assert!(Canvas::grid(1, 1)?
        .panel(0, 0, p.read_element(&label)?)
        .is_err());
    let p = p.add_named(Element::group([route()?]), "group")?;
    let group = p.element_ref(ElementQuery::children(&p.element_ref("group")?))?;
    let nested = p.element_ref(ElementQuery::children(&group))?;
    assert!(p
        .clone()
        .replace_element(
            &nested,
            Element::pathtext(r, "nested").transform(Transform2D::data())
        )
        .is_err());
    assert!(p.clone().pathtext(group, "not a leaf").is_err());
    p.pathtext(nested, "nested")?;
    Ok(())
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
    let ink = TextRun::from("    ").style(TextRunStyle::default().font_size(32.)?.underline(true));
    p.add_named(
        Element::pathtext(&river, Text::runs(vec![ink])).align(PathAlign::Center),
        "label",
    )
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
fn canvas_installs_each_live_guide_on_its_own_anchor_and_freezes_each_branch() -> Result<()> {
    let plot = labelled_plot()?;
    let original = plot.element_ref(ElementQuery::children(&plot.element_ref("river")?))?;
    let canvas = Canvas::grid(1, 3)?
        .size(960, 260)
        .panel(0, 0, &plot)?
        .panel_span(0, 1, 1, 2, &plot)?
        .name_panel(0, 1, "east")?;
    let left = child(&canvas, 0, "label")?;
    let right = child(&canvas, 1, "label")?;
    let river = child(&canvas, 0, "river")?;
    let east = canvas.element_ref(
        ElementQuery::root()
            .panel(PanelPath::root().panel_named("east"))
            .name("river"),
    )?;
    assert_eq!(carrier(&canvas, &left)?, river);
    assert_eq!(
        carrier(&canvas, &right)?,
        canvas.element_ref(ElementQuery::children(&east))?
    );
    assert_ne!(river, carrier(&canvas, &right)?);
    assert!(canvas.read_element(&original).is_err() && plot.read_element(&river).is_err());
    assert!(child(&canvas, 2, "river").is_err());
    let frozen = canvas.render()?;
    let svg = frozen.encode(Format::svg())?;
    let changed = canvas
        .clone()
        .move_elements([layer(&canvas, 0, "label")?], LayerOrder::Below)?
        .edit_elements(
            [river.clone()],
            [ElementEdit::transform(Transform2D::panel_px().after(
                lichtung_plot::coordinates::Affine2D::translate(0., 24.)?,
            ))],
        )?;
    assert_eq!(carrier(&changed, &left)?, river);
    let frame = changed.render_for_picking()?;
    let out = frame.output();
    for (col, leaf, delta) in [(0, &left, 24.), (1, &right, 0.)] {
        let area = out.layout_report()?.rect(&RectRef::plot_area((0, col)))?;
        let old = frozen.text_metrics(leaf)?.path().unwrap().page_samples()[1];
        let metrics = out.text_metrics(leaf)?;
        let (x, y) = metrics.path().unwrap().page_samples()[1];
        assert_eq!(metrics, out.text_metrics(layer(&changed, col, "label")?)?);
        assert!((x - area.left() - 110.).hypot(y - area.top() - 90. - delta) < 1e-7);
        assert!((y - old.1 - delta).abs() < 1e-7);
        assert!(frame
            .hit_test((x, y + 4.))?
            .iter()
            .any(|hit| hit.element().and_then(|e| e.reference()) == Some(leaf)));
    }
    assert_eq!(svg, frozen.encode(Format::svg())?);
    assert_ne!(svg, out.encode(Format::svg())?);
    assert!(out.drawn_element(&left)?.width() > 0.);
    assert_eq!(
        canvas.render()?.text_metrics(&left)?,
        frozen.text_metrics(&left)?
    );
    Ok(())
}

#[test]
fn canvas_rebind_and_retirement_require_the_live_placement() -> Result<()> {
    let plot = labelled_plot()?;
    let canvas = Canvas::grid(1, 2)?.panel(0, 0, &plot)?.panel(0, 1, &plot)?;
    let left = child(&canvas, 0, "label")?;
    let right = child(&canvas, 1, "label")?;
    let river = layer(&canvas, 0, "river")?;
    let branch = layer(&canvas, 0, "branch")?;
    let other = Canvas::grid(1, 1)?.panel(0, 0, &plot)?;
    for foreign in [
        plot.element_ref("river")?,
        layer(&canvas, 1, "river")?,
        layer(&other, 0, "river")?,
    ] {
        assert!(canvas
            .clone()
            .replace_element(&left, Element::pathtext(foreign, "bad"))
            .is_err());
    }
    assert!(canvas
        .clone()
        .replace_element(&left, canvas.read_element(&right)?)
        .is_err());
    assert!(canvas
        .clone()
        .replace_element(
            &layer(&canvas, 0, "label")?,
            plot.read_element(&plot.element_ref("label")?)?
        )
        .is_err());
    assert!(canvas
        .clone()
        .replace_element(&carrier(&canvas, &left)?, route()?)
        .is_err());
    assert!(canvas
        .clone()
        .remove_elements([river.clone(), layer(&canvas, 1, "label")?])
        .is_err());
    let rebound = canvas
        .clone()
        .replace_element(&left, Element::pathtext(&branch, "south"))?
        .remove_elements([river.clone()])?;
    let new = child(&rebound, 0, "label")?;
    assert!(rebound.read_element(&left).is_err());
    assert_eq!(carrier(&rebound, &new)?, child(&canvas, 0, "branch")?);
    assert_eq!(carrier(&rebound, &right)?, child(&canvas, 1, "river")?);
    assert!(rebound
        .clone()
        .replace_element(&new, canvas.read_element(&left)?)
        .is_err());
    assert!(rebound
        .clone()
        .replace_element(&branch, Layer::new([route()?]))
        .is_err());
    let both = rebound
        .clone()
        .remove_elements([branch.clone(), layer(&rebound, 0, "label")?])?;
    assert!(both.read_element(&new).is_err() && both.read_element(&right).is_ok());
    let detached = rebound
        .replace_element(&new, Element::text("free"))?
        .remove_elements([branch])?;
    assert!(detached.read_element(&new).is_err());
    let installed = canvas.clone().set_panel(0, 0, plot)?;
    let fresh = child(&installed, 0, "label")?;
    assert_ne!(fresh, left);
    assert!(installed
        .clone()
        .replace_element(&fresh, canvas.read_element(&left)?)
        .is_err());
    assert_eq!(carrier(&installed, &fresh)?, child(&installed, 0, "river")?);
    let name = layer(&installed, 0, "label")?;
    let replaced = installed
        .clone()
        .replace_element(&name, installed.read_element(&name)?)?;
    assert!(replaced.read_element(&fresh).is_err());
    assert_eq!(
        carrier(&replaced, &child(&replaced, 0, "label")?)?,
        child(&installed, 0, "river")?
    );
    Ok(())
}
