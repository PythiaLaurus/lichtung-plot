//! Plot the same spectral samples per unit wavelength and per unit frequency.
#[path = "support/output.rs"]
mod output;

use lichtung_plot::{
    units::{Equivalency, Unit},
    Canvas, NumericValues, Plot, Result,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let wavelengths = [400., 450., 500., 550., 600., 650., 700.];
    let watts_per_nm = [0.2, 0.3, 0.7, 0.9, 0.6, 0.4, 0.1];
    let frequency =
        Unit::parse("nm")?.converter_to_with(&Unit::parse("THz")?, Equivalency::spectral())?;

    // In vacuum frequency decreases as wavelength increases. Reverse the
    // pairs together, multiplying the density by |dλ/dν| at each sample.
    let mut frequencies = Vec::new();
    let mut watts_per_thz = Vec::new();
    for (x, y) in wavelengths.into_iter().zip(watts_per_nm).rev() {
        frequencies.push(frequency.convert(x)?);
        watts_per_thz.push(frequency.convert_density(x, y)?);
    }
    let wavelength_plot = Plot::line(
        NumericValues::new("Wavelength", wavelengths).unit("nm")?,
        NumericValues::new("Power density", watts_per_nm).unit("W/nm")?,
    );
    let frequency_plot = Plot::line(
        NumericValues::new("Frequency", frequencies).unit("THz")?,
        NumericValues::new("Power density", watts_per_thz).unit("W/THz")?,
    );
    Canvas::grid(1, 2)?
        .size(1050, 490)
        .title("Spectral power density in vacuum")
        .caption("Synthetic samples. Lines connect adjacent measurements.")
        .panel(0, 0, wavelength_plot)?
        .panel(0, 1, frequency_plot)?
        .svg(directory.join("spectral-power.svg"))?;

    // For a band average, preserve the integrated power over the whole bin.
    let band = (475., 525.);
    let (low, high) = frequency.convert_interval(band)?;
    let mean = frequency.convert_bin_density(band, 0.7)?;
    assert!((mean * (high - low) - 35.).abs() < 1e-12);
    println!("475–525 nm: {low:.3}–{high:.3} THz, {mean:.6} W/THz, 35 W total");
    Ok(())
}
