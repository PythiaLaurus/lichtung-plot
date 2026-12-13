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

#[test]
fn continued_segment_stays_with_its_original_record_across_a_break() -> Result<()> {
    use lichtung_plot::coordinates::AxisInterval;
    let layer = Layer::new([Element::segments([0.; 2], [1., 3.], [10.; 2], [1., 3.])?])
        .source_rows(SourceRows::new([9, 0])?)?;
    let base = Plot::drawing()
        .size(400, 200)
        .x_limits(0., 10.)
        .y_limits(0., 4.)
        .x_breaks([AxisInterval::open(1., 3.)?])?
        .add_named(layer, "roads")?;
    let roads = base.element_ref("roads")?;
    let label = |row| {
        Element::pathtext(row, "A WWWWWWWW")
            .continue_parts(true)
            .align(PathAlign::Center)
    };
    let plot = base
        .clone()
        .add_named(label(roads.row_id(0)).gap(4.)?, "flow")?;
    let out = plot.render()?;
    let metrics = out.text_metrics(plot.element_ref("flow")?)?;
    let extract = |row| {
        stroke(
            &Plot::drawing()
                .size(400, 200)
                .add(out.drawn_element(&row)?)?
                .render()?,
        )
    };
    let cut = extract(roads.row_slot(1))?;
    let untouched = extract(roads.row_slot(0))?;
    assert_eq!(metrics.line_count(), 2);
    for (i, line) in metrics.lines().iter().enumerate() {
        let path = line.path().unwrap();
        assert_eq!((path.part(), path.source_contour()), (i, 0));
        let (x, y) = path.page_samples()[1];
        assert!((y - 50.).abs() < 1e-6);
        assert!(distance(&cut, (x, y)) > 4. && distance(&untouched, (x, 150.)) < 1e-6);
    }
    // Starting on the last part cannot consume the next record.
    let error = base
        .add(label(roads.row_id(9)).part(1).at(16.)?)?
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing pathtext part"), "{error}");
    Ok(())
}
