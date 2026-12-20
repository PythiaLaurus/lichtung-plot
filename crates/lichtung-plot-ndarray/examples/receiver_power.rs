//! Receiver survey: channel power in milliwatts, threshold colors in dBm.
use lichtung_plot_ndarray::{
    binding::with_unit,
    scales::{ContinuousColorScale, ScaleChannel},
    Scatter,
};
use ndarray::{array, s};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .map_or_else(std::env::current_dir, |p| Ok(p.into()))?;
    std::fs::create_dir_all(&dir)?;
    // East, north, quality flag and power. Keep a strided view of the power column.
    let samples = array![
        [0., 0., 1., 0.001],
        [10., 0., 1., 0.01],
        [20., 0., 1., 0.02],
        [0., 10., 1., 0.1],
        [10., 10., 1., 0.25],
        [20., 10., 1., 1.]
    ];
    let chart = Scatter::new(samples.column(0), samples.column(1))?
        .point_color_numeric(with_unit(samples.slice(s![.., 3]), "mW")?)?
        .scale_target_unit(ScaleChannel::PointColor, "dBm")?
        .continuous_color_scale(ContinuousColorScale::binned(
            [-30., -20., -10., 0.],
            false,
            None,
        )?)
        .x_label("East (m)")
        .y_label("North (m)")
        .color_label("Received power (dBm)");
    chart.svg(dir.join("receiver-power.svg"))?;
    Ok(())
}
