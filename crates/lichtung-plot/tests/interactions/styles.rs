use super::*;
use lichtung_plot::{
    guides::LegendPolicy,
    output::Format,
    plots::InteractionStyle,
    style::{LinePattern, PointShape},
};

#[test]
fn interaction_duplicate_identity_includes_condition_group_and_hue() {
    let condition = CategoryValues::new("condition", ["Before", "Before", "Before"]).unwrap();
    let group = CategoryValues::new("group", ["g1", "g1", "g1"]).unwrap();
    let hue = CategoryValues::new("hue", ["h1", "h2", "h1"]).unwrap();
    let estimate = NumericValues::new("estimate", [1.0, 2.0, 3.0]);
    let lower = NumericValues::new("lower", [0.8, 1.8, 2.8]);
    let upper = NumericValues::new("upper", [1.2, 2.2, 3.2]);
    let error = Plot::interaction(condition, estimate, group, Bounds::new(lower, upper))
        .hue(hue)
        .preflight()
        .unwrap_err()
        .to_string();

    assert!(error.contains("duplicate (condition, group, hue)") && error.contains("source row 2"));

    let shapes = [
        PointShape::Circle,
        PointShape::Square,
        PointShape::Diamond,
        PointShape::TriangleUp,
        PointShape::TriangleDown,
    ];
    let patterns = [
        LinePattern::Solid,
        LinePattern::ShortDash,
        LinePattern::MediumDash,
        LinePattern::Dashed,
        LinePattern::dashes([8.0, 3.0], 0.0).unwrap(),
    ];
    let mut conditions = Vec::new();
    let mut groups = Vec::new();
    let mut estimates = Vec::new();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for group in 0..5 {
        for condition in 0..2 {
            conditions.push(if condition == 0 { "Before" } else { "After" });
            groups.push(format!("G{}", group + 1));
            let value = f64::from(group) + f64::from(condition) * 0.5;
            estimates.push(value);
            lower.push(value - 0.1);
            upper.push(value + 0.1);
        }
    }
    let styles = shapes
        .iter()
        .zip(patterns)
        .enumerate()
        .map(|(index, (shape, pattern))| {
            InteractionStyle::new(format!("G{}", index + 1))
                .unwrap()
                .point_shape(shape.clone())
                .unwrap()
                .line_pattern(pattern)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let plot = Plot::interaction(
        CategoryValues::new("condition", conditions).unwrap(),
        NumericValues::new("estimate", estimates),
        CategoryValues::new("group", groups).unwrap(),
        Bounds::new(
            NumericValues::new("lower", lower),
            NumericValues::new("upper", upper),
        ),
    )
    .styles(styles)
    .legend(LegendPolicy::Hidden);
    let output = plot.render().unwrap();
    let svg = String::from_utf8(
        output
            .encode(Format::svg().preserve_text(true))
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let document = roxmltree::Document::parse(&svg).unwrap();
    assert_eq!(
        document
            .descendants()
            .filter(|node| node.has_tag_name("circle"))
            .count(),
        2
    );
    let mut polygons = document
        .descendants()
        .filter(|node| node.has_tag_name("polygon"))
        .map(|node| node.attribute("points").unwrap().split_whitespace().count())
        .collect::<Vec<_>>();
    polygons.sort_unstable();
    assert_eq!(polygons, [3, 3, 3, 3, 4, 4, 4, 4]);
}
