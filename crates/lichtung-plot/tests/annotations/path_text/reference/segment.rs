//! Each supplied endpoint pair is an independent record.
use lichtung_plot::{
    coordinates::Transform2D,
    data::SourceRows,
    elements::{ElementEdit, ElementQuery, Layer},
    Element, Plot, Result,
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
