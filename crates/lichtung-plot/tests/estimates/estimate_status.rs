use super::*;
use lichtung_plot::data::EstimateStatus;

#[derive(Clone)]
struct StatusData {
    term: CategoryValues,
    estimate: NumericValues,
    lower: NumericValues,
    upper: NumericValues,
    status: Vec<EstimateStatus>,
}

fn status_data(
    term: CategoryValues,
    estimate: NumericValues,
    lower: NumericValues,
    upper: NumericValues,
    status: Vec<EstimateStatus>,
) -> StatusData {
    StatusData {
        term,
        estimate,
        lower,
        upper,
        status,
    }
}

fn mixed_data() -> StatusData {
    status_data(
        CategoryValues::new("term", ["first", "unavailable", "third"]).unwrap(),
        NumericValues::nullable("estimate", [Some(10.0), None, Some(20.0)]),
        NumericValues::nullable("lower", [Some(9.0), None, Some(18.0)]),
        NumericValues::nullable("upper", [Some(12.0), None, Some(23.0)]),
        vec![
            EstimateStatus::Estimated,
            EstimateStatus::NotEstimable,
            EstimateStatus::Estimated,
        ],
    )
}

fn with_status<K: lichtung_plot::kind::Marker + lichtung_plot::kind::EstimateStatus>(
    plot: Plot<K>,
    data: &StatusData,
    status: bool,
) -> Plot<K> {
    if status {
        plot.estimate_status(data.status.clone())
    } else {
        plot
    }
}

fn point_interval(data: &StatusData, status: bool) -> Plot<lichtung_plot::kind::PointInterval> {
    with_status(
        Plot::point_interval(
            data.term.clone(),
            data.estimate.clone(),
            Bounds::new(data.lower.clone(), data.upper.clone()),
        ),
        data,
        status,
    )
    .size(480, 300)
}

fn coefficient(data: &StatusData, status: bool) -> Plot<lichtung_plot::kind::Coefficient> {
    with_status(
        Plot::coefficient(
            data.term.clone(),
            CoefficientInput::estimates_with_intervals(
                data.estimate.clone(),
                Bounds::new(data.lower.clone(), data.upper.clone()),
            ),
        ),
        data,
        status,
    )
    .size(480, 300)
}

fn forest(data: &StatusData, status: bool) -> Plot<lichtung_plot::kind::Forest> {
    with_status(
        Plot::forest(
            data.term.clone(),
            data.estimate.clone(),
            Bounds::new(data.lower.clone(), data.upper.clone()),
            1.0,
        ),
        data,
        status,
    )
    .size(480, 300)
}

fn assert_unavailable_selection(frame: &StatusData) {
    use lichtung_plot::elements::ElementRole;
    // The unavailable slot remains in the stride, even when it is the only
    // selected slot. It contributes neither a center nor an interval.
    let unavailable = point_interval(frame, true)
        .interval_selection(
            lichtung_plot::elements::IntervalSelection::every(2)
                .unwrap()
                .start(1),
        )
        .render_for_picking()
        .unwrap();
    let count = |role| {
        unavailable
            .elements()
            .iter()
            .filter(|e| e.role() == role)
            .count()
    };
    assert_eq!(count(ElementRole::Point), 2);
    assert_eq!(count(ElementRole::ErrorBar), 0);
    assert_eq!(count(ElementRole::ErrorCap), 0);
}

#[test]
fn estimate_status_keeps_unavailable_rows_visible_without_numeric_marks() {
    use lichtung_plot::{
        elements::{ElementEdit, ElementQuery, ElementRole},
        output::Format,
        scales::ColorChannel,
        style::LinePattern,
        Color, Theme,
    };
    let frame = mixed_data();
    assert_unavailable_selection(&frame);
    for (kind, plot) in [
        ("point_interval", point_interval(&frame, true).erase()),
        ("coefficient", coefficient(&frame, true).erase()),
        ("forest", forest(&frame, true).erase()),
    ] {
        let root = plot.element_ref(ElementQuery::root()).unwrap();
        let status = plot
            .element_ref(ElementQuery::children(&root).role(ElementRole::StatusLabel))
            .unwrap();
        let out = plot.render().unwrap();
        let metrics = out.text_metrics(status.row_slot(1)).unwrap();
        assert_eq!(metrics, out.text_metrics(root).unwrap());
        assert!(out.text_metrics(status.row_slot(0)).is_err());
        let encoded = out.encode(Format::svg().preserve_text(true)).unwrap();
        let output = std::str::from_utf8(&encoded).unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0].1.to_bits(),
            text_y(output, "Not estimable").to_bits()
        );
        assert_eq!(output.matches(">Not estimable</text>").count(), 1);
        assert_eq!(output.matches("<circle ").count(), 2);
        assert!(text_y(output, "First") < text_y(output, "Unavailable"));
        assert!(text_y(output, "Unavailable") < text_y(output, "Third"));
        let references = polylines_with_stroke(output, "#808080");
        if kind == "point_interval" {
            assert!(references.is_empty());
        } else {
            assert_eq!(
                references,
                [(Some("1".into()), Some("4 3".into()))],
                "{kind}"
            );
        }
    }

    for (preset, width) in [
        ("publication", 1.0_f64),
        ("nature", 0.8),
        ("science", 1.0),
        ("chi", 1.0),
    ] {
        let theme = match preset {
            "publication" => Theme::publication(),
            "nature" => Theme::nature(),
            "science" => Theme::science(),
            "chi" => Theme::chi(),
            _ => unreachable!(),
        };
        let encoded = forest(&frame, true)
            .theme(theme)
            .render()
            .unwrap()
            .encode(Format::svg().preserve_text(true))
            .unwrap();
        let output = std::str::from_utf8(&encoded).unwrap();
        let references = polylines_with_stroke(output, "#808080");
        assert_eq!(references.len(), 1);
        let rendered_width = references[0].0.as_deref().unwrap().parse::<f64>().unwrap();
        assert!(
            (rendered_width - width).abs() < 1e-3,
            "{rendered_width} vs {width}"
        );
        assert_eq!(references[0].1.as_deref(), Some("4 3"));
    }

    let base = forest(&frame, true);
    let root = base.element_ref(ElementQuery::root()).unwrap();
    let reference = base
        .element_ref(ElementQuery::children(&root).role(ElementRole::ReferenceLine))
        .unwrap();
    let edited = base
        .edit_elements(
            [reference],
            [
                ElementEdit::line_color(Some(ColorChannel::fixed(Color::rgb(180, 30, 20)))),
                ElementEdit::line_width(2.5).unwrap(),
                ElementEdit::line_pattern(Some(LinePattern::Solid)),
            ],
        )
        .unwrap();
    let encoded = edited
        .render()
        .unwrap()
        .encode(Format::svg().preserve_text(true))
        .unwrap();
    let output = std::str::from_utf8(&encoded).unwrap();
    let references = polylines_with_stroke(output, "#B41E14");
    assert_eq!(references.len(), 1);
    let rendered_width = references[0].0.as_deref().unwrap().parse::<f64>().unwrap();
    assert!((rendered_width - 2.5).abs() < 1e-3, "{rendered_width}");
    assert_eq!(references[0].1, None);
}

fn polylines_with_stroke(svg: &str, stroke: &str) -> Vec<(Option<String>, Option<String>)> {
    let document = roxmltree::Document::parse(svg).unwrap();
    document
        .descendants()
        .filter(|node| node.has_tag_name("polyline") && node.attribute("stroke") == Some(stroke))
        .map(|node| {
            (
                node.attribute("stroke-width").map(str::to_owned),
                node.attribute("stroke-dasharray").map(str::to_owned),
            )
        })
        .collect()
}

#[test]
fn estimate_status_enforces_complete_null_tuples() {
    let invalid = [
        (
            [Some(10.0), None],
            [Some(9.0), None],
            [Some(12.0), None],
            [EstimateStatus::NotEstimable, EstimateStatus::NotEstimable],
        ),
        (
            [Some(10.0), None],
            [Some(9.0), Some(8.0)],
            [Some(12.0), None],
            [EstimateStatus::Estimated, EstimateStatus::Estimated],
        ),
    ];
    for (estimate, lower, upper, status) in invalid {
        let data = status_data(
            CategoryValues::new("term", ["first", "second"]).unwrap(),
            NumericValues::nullable("estimate", estimate),
            NumericValues::nullable("lower", lower),
            NumericValues::nullable("upper", upper),
            Vec::new(),
        );
        assert!(point_interval(&data, false)
            .estimate_status(status)
            .preflight()
            .unwrap_err()
            .to_string()
            .contains("estimate tuple"));
    }
}

fn text_y(svg: &str, text: &str) -> f64 {
    let needle = format!(">{text}</text>");
    let end = svg.find(&needle).unwrap();
    let start = svg[..end].rfind("<text ").unwrap();
    attribute(&svg[start..end], "y")
}

fn attribute(tag: &str, name: &str) -> f64 {
    tag.split_once(&format!("{name}=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .parse()
        .unwrap()
}
