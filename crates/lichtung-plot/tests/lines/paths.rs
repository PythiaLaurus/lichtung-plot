use super::*;

struct TrajectoryData {
    condition: AxisValues,
    value: NumericValues,
    subject: CategoryValues,
    status: Option<CategoryValues>,
}

fn trajectory_data(
    condition: AxisValues,
    value: NumericValues,
    subject: CategoryValues,
) -> TrajectoryData {
    TrajectoryData {
        condition,
        value,
        subject,
        status: None,
    }
}

fn numeric_trajectory_data() -> TrajectoryData {
    let mut data = trajectory_data(
        NumericValues::new("condition", [2.0, 2.0, 1.0, 1.0]).into(),
        NumericValues::new("value", [20.0, 40.0, 10.0, 30.0]),
        CategoryValues::new("subject", ["s1", "s2", "s1", "s2"]).unwrap(),
    );
    data.status =
        Some(CategoryValues::new("status", ["case", "control", "control", "case"]).unwrap());
    data
}

fn trajectory(data: &TrajectoryData) -> Plot<lichtung_plot::kind::Trajectory> {
    Plot::trajectory(
        data.condition.clone(),
        data.value.clone(),
        data.subject.clone(),
    )
}

fn trajectory_with_hue(data: &TrajectoryData) -> Plot<lichtung_plot::kind::Trajectory> {
    trajectory(data).hue(data.status.clone().unwrap())
}

fn svg<K: lichtung_plot::kind::Marker>(plot: Plot<K>, name: &str) -> String {
    render_svg(plot, name).unwrap()
}

fn connector_tags(svg: &str) -> Vec<&str> {
    svg.lines()
        .filter(|line| {
            line.starts_with("<polyline ") && line.contains("stroke-width=\"1.400390625\"")
        })
        .collect()
}

fn points(tag: &str) -> Vec<(f64, f64)> {
    tag.split_once("points=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .split_whitespace()
        .map(|point| {
            let (x, y) = point.split_once(',').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect()
}

#[test]
fn numeric_trajectory_sorts_within_groups_and_never_connects_groups() {
    let output = svg(
        trajectory_with_hue(&numeric_trajectory_data()),
        "numeric-trajectory",
    );
    let connectors = connector_tags(&output);
    assert_eq!(connectors.len(), 2);
    assert!(connectors.iter().all(|line| {
        let points = points(line);
        points.len() == 2 && points[0].0 < points[1].0
    }));
}

#[test]
fn numeric_path_preserves_source_order_and_repeated_x_values() {
    use lichtung_plot::guides::LegendPolicy;
    let plot = Plot::line_path(
        NumericValues::new("rate", [0.0, 0.0, 1.0, 0.5]),
        NumericValues::new("sensitivity", [0.0, 0.4, 1.0, 0.8]),
    );
    let output = svg(plot.clone(), "numeric-path");
    assert_eq!(connector_tags(&output).len(), 1);
    let connector = points(connector_tags(&output)[0]);
    assert_eq!(connector.len(), 4);
    assert_eq!(connector[0].0.to_bits(), connector[1].0.to_bits());
    assert!(connector[2].0 > connector[3].0);
    assert_eq!(output.matches("<circle ").count(), 4);
    assert_eq!(
        svg(plot.clone().legend(LegendPolicy::Hidden), "hidden"),
        output
    );
    let hidden = svg(plot.show_markers(false), "markers-hidden");
    assert_eq!(connector_tags(&hidden).len(), 1);
    assert_eq!(hidden.matches("<circle ").count(), 0);
}

#[test]
fn path_grouping_is_optional_and_real_groups_never_connect() {
    let x = NumericValues::new("x", [0., 5., 1., 4., 0., 3.]);
    let y = NumericValues::new("y", [0., 5., 1., 4., 2., 3.]);
    let group = CategoryValues::new("path", ["A", "B", "A", "B", "A", "B"]).unwrap();
    let output = svg(
        Plot::line_path_grouped(x.clone(), y.clone(), group.clone()),
        "grouped",
    );
    let connectors = connector_tags(&output);
    assert_eq!(connectors.len(), 2);
    let first = points(connectors[0]);
    let second = points(connectors[1]);
    assert_eq!(first.len(), 3);
    assert_eq!(second.len(), 3);
    assert!(first[0].0 < first[1].0 && first[1].0 > first[2].0);
    assert!(second[0].0 > second[1].0 && second[1].0 > second[2].0);
    // Neutral path hue colors vertices, without introducing a grouping key.
    let neutral = svg(
        Plot::line_path(x.clone(), y.clone()).hue(group),
        "neutral-hue",
    );
    assert_eq!(connector_tags(&neutral).len(), 1);
    assert_eq!(points(connector_tags(&neutral)[0]).len(), 6);
    assert!(Plot::line(x, y)
        .preflight()
        .unwrap_err()
        .to_string()
        .contains("duplicate x"));
    assert!(
        Plot::line_path(NumericValues::new("x", [0.]), NumericValues::new("y", [1.]))
            .preflight()
            .is_err()
    );
}
