//! Station measurements with independent temperature and sediment channels.
use lichtung_plot_polars::{
    binding::with_unit,
    scales::{ScaleChannel, SizeScale},
    Scatter,
};
use polars_core::prelude::df;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args_os()
        .nth(1)
        .map_or_else(std::env::current_dir, |p| Ok(p.into()))?;
    std::fs::create_dir_all(&dir)?;
    let samples = df!(
        "River distance (km)"=>[0.,1.5,3.,5.,8.],
        "Dissolved oxygen (mg/L)"=>[9.5,8.9,8.1,7.7,8.3],
        "Water temperature"=>[59.,62.6,68.,71.6,66.2],
        "Sediment sample"=>[150.,300.,410.,600.,350.]
    )?;
    let chart = Scatter::from_data(&samples, "River distance (km)", "Dissolved oxygen (mg/L)")?
        .point_color_numeric(with_unit("Water temperature", "°F")?)?
        .point_size(
            with_unit("Sediment sample", "g")?,
            SizeScale::area(3., 12.)?,
        )?
        .scale_target_unit(ScaleChannel::PointColor, "°C")?
        .scale_target_unit(ScaleChannel::Size, "kg")?
        .size(1080, 560);
    chart.svg(dir.join("river-stations.svg"))?;
    Ok(())
}
