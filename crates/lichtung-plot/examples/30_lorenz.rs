#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::TickGeneration, formatting::Labels, layout::SizeUnit, style::OpaqueColor,
    theme::ReadingContext, NumericValues, Plot, Result, Theme,
};

fn drift([x, y, z]: [f64; 3]) -> [f64; 3] {
    [10. * (y - x), x * (28. - z) - y, x * y - (8. / 3.) * z]
}

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut state = [1., 1., 1.];
    let mut xs = Vec::new();
    let mut zs = Vec::new();
    // Integrate with a midpoint step, omitting the initial transient.
    let dt = 0.01;
    for i in 0..7400 {
        let [x, y, z] = state;
        let [dx, dy, dz] = drift(state);
        let [mx, my, mz] = drift([x + 0.5 * dt * dx, y + 0.5 * dt * dy, z + 0.5 * dt * dz]);
        state = [x + dt * mx, y + dt * my, z + dt * mz];
        if i >= 2000 {
            xs.push(x);
            zs.push(z);
        }
    }
    let base = Theme::nature().for_reading(ReadingContext::Paper)?;
    let path = base
        .marks()
        .get_neutral_paints()
        .clone()
        .path(OpaqueColor::hex("#06648C")?)?;
    let theme = base
        .customize()
        .marks(base.marks().clone().neutral_paints(path)?)
        .build()?;
    let page = Plot::line_path(NumericValues::new("x", xs), NumericValues::new("z", zs))
        .show_markers(false)
        .labels(Labels::raw())
        .theme(theme)
        .size_with_unit(89., 72., SizeUnit::Millimeter)?
        .x_limits(-21., 21.)
        .y_limits(0., 50.)
        .x_tick_generation(TickGeneration::target(5)?)
        .y_tick_generation(TickGeneration::target(6)?)
        .render()?;
    paper::publish(&page, &directory, "lorenz", 1)
}
