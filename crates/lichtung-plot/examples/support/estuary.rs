//! Synthetic water samples used by both estuary figures.

#[path = "synthetic.rs"]
mod synthetic;

use lichtung_plot::{scales::CategoricalColorMap, style::OpaqueColor, Result};

// Each bottle has a zone, practical salinity, nitrate (µmol/L) and
// chlorophyll a (µg/L). Keep the measurements paired within each bottle.
pub fn bottles() -> impl Iterator<Item = (&'static str, f64, f64, f64)> {
    [
        ("River", 6.0, 2.0, 41.0, 5.0, 4.5, 0),
        ("Estuary", 17.0, 3.8, 22.0, 4.2, 10.5, 100),
        ("Shelf", 30.0, 1.7, 6.0, 1.8, 2.4, 200),
    ]
    .into_iter()
    .flat_map(|(zone, salt, spread, nitrate, noise, pigment, start)| {
        (0..96).map(move |index| {
            let mixing = synthetic::normal(start + index);
            let biology = synthetic::normal(start + index + 430);
            let salinity = salt + spread * mixing;
            let nutrient = nitrate + noise * (biology - 0.85 * mixing);
            let chlorophyll = pigment * (0.38 * synthetic::normal(start + index + 900)).exp();
            (zone, salinity, nutrient, chlorophyll)
        })
    })
}

pub fn colors() -> Result<CategoricalColorMap> {
    CategoricalColorMap::new([
        ("River".into(), OpaqueColor::hex("#C36330")?),
        ("Estuary".into(), OpaqueColor::hex("#016D65")?),
        ("Shelf".into(), OpaqueColor::hex("#453678")?),
    ])
}
