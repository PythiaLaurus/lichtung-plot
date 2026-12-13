//! Each supplied endpoint pair is an independent record.
use lichtung_plot::{
    coordinates::Transform2D,
    data::SourceRows,
    elements::{ElementEdit, ElementKind, ElementQuery, Layer, Overlay, PathTextCarrier},
    CategoryValues, Element, NumericValues, Plot, Result,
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
    let edited = plot
        .edit_elements([root.row_slot(0)], [ElementEdit::visible(false)])?
        .edit_elements([leaf.row_id(0)], [ElementEdit::line_width(8.)?])?;
    let frame = edited.render_for_picking()?;
    let out = frame.output();
    assert!(out.drawn_element(&leaf.row_id(42)).is_err());
    assert!((out.drawn_element(&root.row_slot(1))?.height() - 8.).abs() < 1e-6);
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
