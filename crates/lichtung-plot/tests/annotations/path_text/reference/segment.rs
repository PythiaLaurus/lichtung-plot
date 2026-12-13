//! Each supplied endpoint pair is an independent record.
use lichtung_plot::{
    coordinates::Transform2D,
    data::SourceRows,
    elements::{
        ElementEdit, ElementKind, ElementQuery, Layer, LayerOrder, Overlay, PathTextCarrier,
    },
    text::PathAlign,
    Canvas, CategoryValues, Element, NumericValues, Plot, Result,
};

#[test]
fn segment_rows_keep_actual_ids_and_retire_layer_shorthand_with_the_leaf() -> Result<()> {
    let lines = || Element::segments([20., 180.], [40., 80.], [180., 20.], [40., 80.]);
    let plot = Plot::drawing().size(200, 160).add_named(
        Layer::new([lines()?])
            .source_rows(SourceRows::new([42, 0])?)?
            .transform(Transform2D::figure_px())?,
        "bars",
    )?;
    let root = plot.element_ref("bars")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    for r in [&root, &leaf] {
        plot.element_info(&r.row_slot(1))?;
        assert!(plot.element_info(&r.row_id(1)).is_err());
        assert!(plot.element_info(&r.row_slot(2)).is_err());
    }
    let edited = plot
        .edit_elements([root.row_slot(0)], [ElementEdit::visible(false)])?
        .edit_elements([leaf.row_id(0)], [ElementEdit::line_width(8.)?])?;
    let frame = edited.render_for_picking()?;
    let out = frame.output();
    for r in [&root, &leaf] {
        assert!(out.drawn_element(&r.row_id(42)).is_err());
        assert!((out.drawn_element(&r.row_slot(1))?.height() - 8.).abs() < 1e-6);
    }
    assert!(frame
        .hit_test((100., 80.))?
        .iter()
        .filter_map(|hit| hit.element())
        .any(|hit| hit.reference() == Some(&leaf.row_id(0))
            && hit.source_rows().unwrap().as_slice() == [0]));
    let replaced = edited.replace_element(&leaf, lines()?)?;
    let fresh = replaced.element_ref("bars")?;
    let current = replaced.render()?;
    for old in [root.row_slot(0), root.row_id(42), leaf.row_id(0)] {
        assert!(replaced.element_info(&old).is_err());
        assert!(current.drawn_element(&old).is_err());
    }
    current.drawn_element(&fresh.row_slot(0))?;
    Ok(())
}

#[test]
fn segment_part_is_local_to_the_selected_source_pair() -> Result<()> {
    use super::super::ink::{distance, stroke};
    use lichtung_plot::{
        coordinates::{AxisInterval, AxisScale, AxisSide, SecondaryAxis, UnitTransform},
        style::{ArrowEnds, ArrowHead, ArrowStyle, PathEffect},
        Color,
    };
    let segment = Element::segment(1., 0., 100., 1.)?
        .arrow(ArrowStyle::new(
            ArrowHead::Filled,
            ArrowEnds::Both,
            12.,
            8.,
        )?)
        .path_effects([
            PathEffect::Normal,
            PathEffect::shadow(Color::rgb(30, 60, 90), (0., 18.))?,
        ]);
    let base = Plot::drawing()
        .size(460, 300)
        .x_limits(1., 100.)
        .y_limits(0., 1.)
        .x_scale(AxisScale::Log10)
        .x_breaks([AxisInterval::open(5., 20.)?])?
        .add_named(segment, "pair")?;
    let root = base.element_ref("pair")?;
    let leaf = base.element_ref(ElementQuery::children(&root))?;
    assert!(base.clone().pathtext(leaf.row_id(0), "no id").is_err());
    assert!(base
        .clone()
        .add(Element::pathtext(&root, "bad").repeat_groups(true))
        .is_err());
    let plot = base
        .clone()
        .add_named(
            Element::pathtext(&root, "I").align(PathAlign::Center),
            "first",
        )?
        .add_named(
            Element::pathtext(leaf.row_slot(0), "I")
                .part(1)
                .align(PathAlign::Center),
            "second",
        )?;
    let frame = base.render_for_picking()?;
    let out = plot.render()?;
    let path = stroke(&out)?;
    assert_eq!(path, stroke(frame.output())?);
    for (i, name) in ["first", "second"].into_iter().enumerate() {
        let metrics = out.text_metrics(plot.element_ref(name)?)?;
        let p = metrics.path().unwrap();
        assert_eq!((p.source_contour(), p.part()), (0, i));
        let mid = p.page_samples()[1];
        assert!(distance(&path, mid) <= 0.15);
        assert!(frame
            .hit_test(mid)?
            .iter()
            .filter_map(|h| h.element())
            .any(|h| h.reference() == Some(&leaf.row_slot(0)) && h.source_rows().is_none()));
    }
    let callback = Plot::drawing()
        .x_limits(0., 1.)
        .y_limits(0., 1.)
        .secondary_axis(
            SecondaryAxis::converted(AxisSide::Right, UnitTransform::function(Ok, Ok))?
                .visible(false),
        )?
        .add_named(
            Element::segment(0., 0., 1., 1.)?
                .transform(Transform2D::data().y_axis(AxisSide::Right.into())),
            "pair",
        )?;
    let pair = callback.element_ref("pair")?;
    assert!(!callback.render()?.drawn_element(&pair)?.is_empty());
    assert!(callback
        .pathtext(pair, "I")?
        .render()
        .unwrap_err()
        .to_string()
        .contains("derivative bounds"));
    Ok(())
}

#[test]
fn inline_records_require_disambiguation_and_follow_live_edits_across_installation() -> Result<()> {
    use super::{carrier, child};
    use lichtung_plot::coordinates::Affine2D;
    let unbound = Plot::drawing().add_named(Element::segment_template(), "empty")?;
    let template = unbound.element_ref("empty")?;
    assert!(unbound.pathtext(template, "unbound").is_err());
    let pairs = Element::segments([20., 180.], [35., 80.], [180., 20.], [35., 80.])?;
    let plot = Plot::drawing().size(240, 160).add_named(
        Element::group([pairs]).transform(Transform2D::figure_px()),
        "pairs",
    )?;
    let root = plot.element_ref("pairs")?;
    let branch = plot.element_ref(ElementQuery::children(&root))?;
    let leaf = plot.element_ref(ElementQuery::children(&branch))?;
    for r in [&root, &leaf] {
        assert!(plot.clone().pathtext(r, "bad").is_err());
        assert!(plot.clone().pathtext(r.row_id(0), "bad").is_err());
        assert!(plot.clone().pathtext(r.row_slot(2), "bad").is_err());
    }
    let label = Element::pathtext(root.row_slot(1), "I")
        .align(PathAlign::Center)
        .upright(false);
    let err = plot
        .clone()
        .add(label.clone().part(1))?
        .render()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("part 1") && err.contains("RowSlot(1)") && err.contains("panel"),
        "{err}"
    );
    let fork = plot
        .clone()
        .replace_element(&leaf, Element::segment(20., 30., 180., 30.)?)?;
    assert!(fork.pathtext(root.row_slot(0), "stale").is_err());
    let plot = plot
        .add_with(
            label,
            Overlay::default().order(LayerOrder::Below).name("name"),
        )?
        .edit_elements(
            [leaf.row_slot(1)],
            [ElementEdit::transform(
                Transform2D::figure_px().after(Affine2D::translate(0., 25.)?),
            )],
        )?;
    assert!(plot.clone().remove_elements([branch]).is_err());
    let canvas = Canvas::grid(1, 1)?
        .size(240, 160)
        .panel(0, 0, &Plot::drawing().overlay(plot)?)?;
    let name = child(&canvas, 0, "name")?;
    let pair = canvas.element_ref(ElementQuery::children(&child(&canvas, 0, "pairs")?))?;
    assert_eq!(carrier(&canvas, &name)?, pair.row_slot(1));
    let frame = canvas.render_for_picking()?;
    let out = frame.output();
    let m = out.text_metrics(&name)?;
    let p = m.path().unwrap();
    assert_eq!(p.page_samples()[1], (100., 105.));
    assert!(p.tangent().0 < 0.);
    assert!(frame
        .hit_test((60., 105.))?
        .iter()
        .any(|hit| hit.element().and_then(|e| e.reference()) == Some(&pair.row_slot(1))));
    assert!(!out.drawn_element(&name)?.is_empty());
    Ok(())
}

#[test]
fn split_template_keeps_original_slots_and_ids_through_source_view() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisSide,
        layout::{FacetCell, PanelPath},
    };
    let host = || {
        Plot::line(
            NumericValues::new("x", [0., 0.25, 0.75, 1.]),
            NumericValues::new("y", [0.; 4]),
        )
        .size(800, 600)
        .x_limits(0., 1.)
        .y_limits(0., 4.)
    };
    let plot = split_pairs(host())?;
    let root = plot.element_ref("pairs")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let cell = FacetCell::grid("b", "y");
    let panel = PanelPath::root().facet(cell.clone());
    let local = plot.element_ref(ElementQuery::root().panel(panel.clone()).name("pairs"))?;
    assert!(plot
        .clone()
        .pathtext(local.row_id(0), "foreign occurrence")
        .is_err());
    for (r, c, reason) in [
        (
            leaf.row_slot(1),
            FacetCell::grid("b", "x"),
            "missing endpoints",
        ),
        (root.row_id(2), cell.clone(), "not retained"),
    ] {
        let err = plot
            .clone()
            .add_with(Element::pathtext(r, "I").gap(8.)?, Overlay::facet(c))?
            .render()
            .unwrap_err()
            .to_string();
        assert!(err.contains(reason) && err.contains("panel"), "{err}");
    }
    let bad = plot.clone().pathtext(leaf.row_id(2), "lost")?;
    assert!(host()
        .overlay_with(bad, Overlay::default().source_view(cell.clone()))
        .is_err());
    let plot = plot
        .add_with(
            Element::pathtext(root.row_id(0), "I")
                .upright(false)
                .gap(8.)?,
            Overlay::facet(cell.clone()).name("name"),
        )?
        .edit_elements(
            [local.row_slot(2)],
            [
                ElementEdit::line_width(9.)?,
                ElementEdit::transform(Transform2D::data().x_axis(AxisSide::Top.into())),
            ],
        )?;
    let out = plot.render()?;
    let original = out.text_metrics(plot.element_ref("name")?)?;
    assert!(original.path().unwrap().tangent().0 > 0.);
    assert!(out.drawn_element_in(&panel, &root.row_slot(0)).is_err());
    let frozen = out.drawn_element_in(&panel, &leaf.row_slot(2))?;
    let replay = Plot::drawing().size(800, 600).add(frozen)?.render()?;
    let ink = super::super::ink::stroke(&replay)?;
    assert!(super::super::ink::distance(&ink, original.path().unwrap().page_samples()[1]) > 8.);
    let installed = host().overlay_with(plot, Overlay::default().source_view(cell))?;
    let pairs = installed.element_ref("pairs")?;
    let name = installed.element_ref("name")?;
    let label = installed.element_ref(ElementQuery::children(&name))?;
    let selected = installed
        .element_ref(ElementQuery::children(&pairs))?
        .row_id(0);
    let snap = installed.read_element(&label)?;
    assert!(
        matches!(snap.get_element().unwrap().kind(), ElementKind::PathText {guide,..}
        if guide.carrier==PathTextCarrier::Element(selected.clone()))
    );
    let view = installed.render()?;
    assert!(view.text_metrics(&label)?.path().unwrap().tangent().0 > 0.);
    assert!((view.drawn_element(&selected)?.height() - 9.).abs() < 1e-6);
    assert!(view.drawn_element(&pairs.row_id(2)).is_err());
    assert!(installed.pathtext(pairs.row_slot(0), "gone").is_err());
    Ok(())
}

fn split_pairs(host: Plot<lichtung_plot::kind::Line>) -> Result<Plot<lichtung_plot::kind::Line>> {
    use lichtung_plot::{
        coordinates::{AxisSide, SecondaryAxis},
        layout::FacetSpec,
    };
    let rows = CategoryValues::new("row", ["a", "a", "b", "b"])?;
    let cols = CategoryValues::new("col", ["x", "y", "x", "y"])?;
    let layer = Layer::new([Element::segment_template()])
        .endpoints(
            NumericValues::new("x0", [0., 0., 1.]),
            NumericValues::nullable("y0", [Some(1.), None, Some(3.)]),
            NumericValues::new("x1", [1., 1., 0.]),
            NumericValues::new("y1", [1., 2., 3.]),
        )?
        .source_rows(SourceRows::new([2, 17, 0])?)?;
    host.secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .limits(0., 1.)?
            .reversed(true)?
            .visible(false),
    )?
    .facet(FacetSpec::grid(rows, cols)?)
    .add_with(
        layer,
        Overlay::split_grid(
            CategoryValues::new("row", ["a", "b", "b"])?,
            CategoryValues::new("col", ["y", "x", "y"])?,
        )
        .name("pairs"),
    )
}
