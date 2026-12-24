//! Compare a legend of observed pairs with separate sections for group and hue.

// ANCHOR: example
#[path = "support/output.rs"]
mod output;

use lichtung_plot::{
    data::Bounds,
    formatting::Labels,
    guides::{CanvasLegendPolicy, LegendComposition},
    plots::InteractionStyle,
    scales::{CategoricalColorMap, CategoricalColorScale},
    style::{LinePattern, OpaqueColor, PointShape},
    Canvas, CategoryValues, NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let directory = output::directory()?;
    let mut conditions = Vec::new();
    let mut groups = Vec::new();
    let mut hues = Vec::new();
    let mut estimates = Vec::new();
    for group in 0..5 {
        for hue in 0..4 {
            for condition in 0..2 {
                conditions.push(if condition == 0 { "Before" } else { "After" });
                groups.push(format!("G{}", group + 1));
                hues.push(format!("H{}", hue + 1));
                estimates.push(f64::from(group * 4 + hue) + f64::from(condition) * 0.5);
            }
        }
    }
    let lower = estimates
        .iter()
        .map(|value| value - 0.2)
        .collect::<Vec<_>>();
    let upper = estimates
        .iter()
        .map(|value| value + 0.2)
        .collect::<Vec<_>>();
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
        LinePattern::dashes([8.0, 3.0], 0.0)?,
    ];
    let styles = (0..5)
        .map(|group| {
            InteractionStyle::new(format!("G{}", group + 1))?
                .point_shape(shapes[group].clone())?
                .line_pattern(patterns[group].clone())
        })
        .collect::<lichtung_plot::Result<Vec<_>>>()?;
    // Increasing lightness preserves the order of H1–H4 in grayscale.
    let colors = CategoricalColorMap::new([
        ("H1".into(), OpaqueColor::hex("#14263F")?),
        ("H2".into(), OpaqueColor::hex("#85305D")?),
        ("H3".into(), OpaqueColor::hex("#007E79")?),
        ("H4".into(), OpaqueColor::hex("#CC7810")?),
    ])?;
    let plot = Plot::interaction(
        CategoryValues::new("condition", conditions)?,
        NumericValues::new("estimate", estimates),
        CategoryValues::new("group", groups)?,
        Bounds::new(
            NumericValues::new("lower", lower),
            NumericValues::new("upper", upper),
        ),
    )
    .hue(CategoryValues::new("hue", hues)?)
    .categorical_color_scale(CategoricalColorScale::from_map(colors))
    .styles(styles)
    .labels(Labels::raw());
    let combined = plot.clone().legend_composition(LegendComposition::Combined);
    let separate = plot.legend_composition(LegendComposition::Separate);
    let output = Canvas::grid(1, 2)?
        .size(960, 720)
        .panel(0, 0, combined.clone().title("20 observed pair keys"))?
        .panel(0, 1, separate.clone().title("5 group + 4 hue keys"))?
        .svg_preserve_text(directory.join("legend_sections.svg"))?;
    let shared = Canvas::grid(1, 2)?
        .size(960, 720)
        .legend_composition(LegendComposition::Separate)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, combined)?
        .panel(0, 1, separate)?
        .svg_preserve_text(directory.join("shared_legend_sections.svg"))?;
    println!(
        "legend_sections.svg: {}×{}; shared_legend_sections.svg: {}×{} CSS pixels",
        output.width(),
        output.height(),
        shared.width(),
        shared.height(),
    );
    Ok(())
}
// ANCHOR_END: example
