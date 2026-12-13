//! Each real row owns a stroke, even when selected via different aliases.
use super::{curves::filled, dash, distance, stroke};
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    data::SourceRows,
    elements::{AngleUnit, ElementEdit, ElementQuery, Layer, LayerOrder, Overlay},
    scales::AlphaEncoding,
    style::{ArrowEnds, ArrowHead, ArrowStyle, LinePattern, Paint},
    text::PathAlign,
    Color, Element, NumericValues, Plot, Result,
};

#[test]
fn slot_and_id_share_gaps_but_other_records_keep_their_own_station_frame() -> Result<()> {
    // Row id 0 belongs to slot 1. Both rows need part zero with the same
    // offset, but one has a clipped prefix and a different row transform.
    let bars = Element::segments([20., -20.], [40., 60.], [220., 300.], [40., 60.])?;
    let layer = Layer::new([bars.name("bar")?])
        .source_rows(SourceRows::new([9, 0])?)?
        .transform(Transform2D::figure_px())?;
    let other = Element::segment(20., 140., 220., 140.)?
        .name("bar")?
        .transform(Transform2D::figure_px());
    let plot = Plot::drawing()
        .size(260, 180)
        .add_named(layer, "bars")?
        .add_named(other, "other")?;
    let root = plot.element_ref("bars")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let other = plot.element_ref(ElementQuery::children(&plot.element_ref("other")?))?;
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
    for (point, owner) in [
        ((120., 93.), leaf.row_id(0)),
        ((160., 40.), leaf.row_id(9)),
        ((120., 140.), other.row_slot(0)),
    ] {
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
    let alias = Plot::drawing()
        .size(260, 180)
        .add(out.drawn_element(&leaf.row_id(0))?)?
        .render()?;
    let path = stroke(&replay)?;
    assert_eq!(path, stroke(&alias)?);
    assert!(distance(&path, (80., 90.)) > 10. && distance(&path, (160., 90.)) > 10.);
    assert!(distance(&path, (120., 90.)) < 1e-6 && distance(&path, (80., 40.)) > 40.);
    Ok(())
}

#[test]
fn a_bound_arc_keeps_fill_tips_and_edited_dash_phase_on_its_record() -> Result<()> {
    let layer = Layer::new([Element::arc()])
        .arc_sweep(
            NumericValues::new("cx", [80., 240.]),
            NumericValues::new("cy", [90., 90.]),
            NumericValues::new("r", [50., 50.]),
            NumericValues::new("start", [0., 0.]),
            NumericValues::new("sweep", [180., 180.]),
            AngleUnit::Degree,
        )?
        .source_rows(SourceRows::new([71, 11])?)?
        .transform(Transform2D::figure_px())?;
    let plot = Plot::drawing().size(320, 180).add_named(layer, "arcs")?;
    let root = plot.element_ref("arcs")?;
    let leaf = plot.element_ref(ElementQuery::children(&root))?;
    let plot = plot.edit_elements(
        [leaf.row_id(11)],
        [
            ElementEdit::fill(Paint::Solid(Color::rgb(60, 160, 120))),
            ElementEdit::line_alpha(Some(AlphaEncoding::fixed(0.5)?)),
            ElementEdit::line_width(6.)?,
            ElementEdit::line_pattern(Some(LinePattern::dashes([15., 5.], 3.)?)),
            ElementEdit::arrow(ArrowStyle::new(
                ArrowHead::Filled,
                ArrowEnds::Both,
                12.,
                8.,
            )?),
        ],
    )?;
    let before = plot.render()?;
    let plot = plot.add(
        Element::pathtext(root.row_slot(1), " ")
            .align(PathAlign::End)
            .at(63.)?
            .gap(4.)?,
    )?;
    let frame = plot.render_for_picking()?;
    let out = frame.output();
    let extract = |out: &lichtung_plot::Output| {
        Plot::drawing()
            .size(320, 180)
            .add(out.drawn_element(&leaf.row_id(11))?)?
            .render()
    };
    let original = extract(&before)?;
    let replay = extract(out)?;
    assert_eq!(filled(&original)?.len(), 3);
    assert_eq!(filled(&original)?, filled(&replay)?);
    let (operand, seq, phase) = dash::pattern(&replay)?;
    assert_eq!(operand, dash::pattern(&original)?.0);
    // A single retained arc keeps its own alpha; extraction must not
    // leave an opaque stroke or apply the member alpha twice.
    let svg = replay.encode(lichtung_plot::output::Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let pen = doc
        .descendants()
        .find(|n| n.has_attribute("stroke-dasharray"))
        .unwrap();
    let alpha = pen
        .attribute("stroke-opacity")
        .into_iter()
        .chain(pen.ancestors().filter_map(|n| n.attribute("opacity")))
        .map(|s| s.parse::<f64>().unwrap())
        .product::<f64>();
    assert!((alpha - 0.5).abs() < 1e-6);
    let mut cursor = -phase;
    let mut on = Vec::new();
    for pair in seq.chunks_exact(2) {
        if pair[0] > 0. {
            on.push((cursor, cursor + pair[0]));
        }
        cursor += pair[0] + pair[1];
    }
    assert!(
        on.contains(&(67., 72.)) && on.contains(&(77., 92.)),
        "{on:?}"
    );
    assert!(frame
        .hit_test((240., 115.))?
        .iter()
        .filter_map(|h| h.element())
        .any(|e| e.reference() == Some(&leaf.row_id(11))));
    let sibling = |out: &lichtung_plot::Output| {
        Plot::drawing()
            .size(320, 180)
            .add(out.drawn_element(&root.row_slot(0))?)?
            .render()
    };
    assert_eq!(stroke(&sibling(&before)?)?, stroke(&sibling(out)?)?);
    Ok(())
}
