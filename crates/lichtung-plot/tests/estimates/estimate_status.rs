use super::*;
use lichtung_plot::data::EstimateStatus::{Estimated, NotEstimable};

#[test]
fn a_missing_estimate_occupies_its_row_without_a_numeric_marker() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementQuery, ElementRole},
        output::Format,
    };
    let plot = Plot::forest(
        CategoryValues::new("term", ["first", "missing", "third"])?,
        NumericValues::nullable("estimate", [Some(10.), None, Some(20.)]),
        Bounds::new(
            NumericValues::nullable("lower", [Some(9.), None, Some(18.)]),
            NumericValues::nullable("upper", [Some(12.), None, Some(23.)]),
        ),
        1.,
    )
    .estimate_status([Estimated, NotEstimable, Estimated]);
    let root = plot.element_ref(ElementQuery::root())?;
    let status = plot.element_ref(ElementQuery::children(&root).role(ElementRole::StatusLabel))?;
    let out = plot.render()?;
    let y = out.text_metrics(status.row_slot(1))?.lines()[0]
        .page_baseline()
        .unwrap()[0]
        .1;
    let bytes = out.encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let mut centers = doc
        .descendants()
        .filter(|n| n.has_tag_name("circle"))
        .map(|n| n.attribute("cy").unwrap().parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    centers.sort_by(f64::total_cmp);
    assert_eq!(centers.len(), 2);
    assert!(centers[0] < y && y < centers[1]);
    assert!(doc
        .descendants()
        .any(|n| n.has_tag_name("text") && n.text() == Some("Not estimable")));
    Ok(())
}

#[test]
fn a_partial_interval_cannot_claim_an_estimated_row() -> lichtung_plot::Result<()> {
    let plot = Plot::point_interval(
        CategoryValues::new("term", ["partial"])?,
        NumericValues::new("estimate", [10.]),
        Bounds::new(
            NumericValues::new("lower", [9.]),
            NumericValues::nullable("upper", [None]),
        ),
    )
    .estimate_status([Estimated]);
    assert!(plot
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("estimate tuple"));
    Ok(())
}
