//! Each real row owns a stroke, even when selected via different aliases.
use super::{distance, stroke};
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    data::SourceRows,
    elements::{ElementEdit, ElementQuery, Layer, LayerOrder, Overlay},
    text::PathAlign,
    Element, Plot, Result,
};

#[test]
fn slot_and_id_share_gaps_but_other_records_keep_their_own_station_frame() -> Result<()> {
    // Row id 0 belongs to slot 1. Both rows need part zero with the same
    // offset, but one has a clipped prefix and a different row transform.
    let bars = Element::segments([20., -20.], [40., 60.], [220., 300.], [40., 60.])?;
    let layer = Layer::new([bars.name("bar")?])
        .source_rows(SourceRows::new([9, 0])?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(260, 180).add_named(layer, "bars")?;
    let root = plot.element_ref("bars")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let plot = plot.edit_elements(
        [root.row_id(0)],
        [
            ElementEdit::line_width(8.)?,
            ElementEdit::transform(Transform2D::figure_px().after(Affine2D::translate(0., 30.)?)),
        ],
    )?;
    let label = |r| {
        Element::pathtext(r, "  ")
            .visible_only(true)
            .align(PathAlign::Center)
            .normal_offset(5.)
    };
    let plot = plot
        .add_with(
            label(root.row_slot(1))?.at(80.)?.gap(10.)?,
            Overlay::default().order(LayerOrder::Below).name("first"),
        )?
        .add_named(label(leaf.row_id(0))?.at(160.)?.gap(10.)?, "second")?
        .add_named(label(leaf.row_slot(0))?.at(100.)?.gap(10.)?, "top")?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    for (name, point) in [
        ("first", (80., 85.)),
        ("second", (160., 85.)),
        ("top", (120., 35.)),
    ] {
        let metrics = out.text_metrics(plot.element_ref(name)?)?;
        assert_eq!(metrics.path().unwrap().page_samples()[1], point);
        assert!(frame.hit_test((point.0, point.1 + 5.))?.is_empty());
    }
    for (point, owner) in [((120., 93.), leaf.row_id(0)), ((160., 40.), leaf.row_id(9))] {
        assert!(
            frame
                .hit_test(point)?
                .iter()
                .filter_map(|h| h.element())
                .any(|e| e.reference() == Some(&owner)),
            "{point:?}"
        );
    }
    let selected = out.drawn_element(&root.row_slot(1))?;
    assert!((selected.height() - 8.).abs() < 1e-6);
    let replay = Plot::drawing().size(260, 180).add(selected)?.render()?;
    let path = stroke(&replay)?;
    assert!(distance(&path, (80., 90.)) > 10. && distance(&path, (160., 90.)) > 10.);
    assert!(distance(&path, (120., 90.)) < 1e-6 && distance(&path, (80., 40.)) > 40.);
    Ok(())
}
