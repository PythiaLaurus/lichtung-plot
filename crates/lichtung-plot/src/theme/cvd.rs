//! Observation of finite, already resolved sRGB samples.
mod machado;

use super::{
    color::{encoded_channel, Oklab},
    contrast::{contrast, linear_channel, luminance, source_over},
    Color, OpaqueColor, PaletteCapacity, QualitativePalette,
};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    Protan(f64),
    Deutan(f64),
    Tritan(f64),
    Grayscale,
}

/// Validated Machado (2009) observer or neutral luminance preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CvdSpec(Model);

impl CvdSpec {
    fn checked(severity: f64, model: fn(f64) -> Model) -> Result<Self> {
        if !(0.0..=1.0).contains(&severity) {
            return Err(Error::Data(
                "CVD severity must be finite and in [0, 1]".into(),
            ));
        }
        Ok(Self(model(severity)))
    }

    /// Protan simulation, from identity (0) to full severity (1).
    pub fn protan(severity: f64) -> Result<Self> {
        Self::checked(severity, Model::Protan)
    }

    /// Deutan simulation, from identity (0) to full severity (1).
    pub fn deutan(severity: f64) -> Result<Self> {
        Self::checked(severity, Model::Deutan)
    }

    /// Tritan simulation, from identity (0) to full severity (1).
    pub fn tritan(severity: f64) -> Result<Self> {
        Self::checked(severity, Model::Tritan)
    }

    /// Neutral RGB at the original linear relative luminance.
    pub const fn grayscale() -> Self {
        Self(Model::Grayscale)
    }

    /// Stable lowercase model name.
    pub const fn mode(self) -> &'static str {
        match self.0 {
            Model::Protan(_) => "protan",
            Model::Deutan(_) => "deutan",
            Model::Tritan(_) => "tritan",
            Model::Grayscale => "grayscale",
        }
    }

    /// Model severity, absent for grayscale.
    pub const fn severity(self) -> Option<f64> {
        match self.0 {
            Model::Protan(s) | Model::Deutan(s) | Model::Tritan(s) => Some(s),
            Model::Grayscale => None,
        }
    }

    pub(crate) fn observer(self) -> Observer {
        match self.0 {
            Model::Protan(s) => Observer::interpolate(&machado::PROTAN, s),
            Model::Deutan(s) => Observer::interpolate(&machado::DEUTAN, s),
            Model::Tritan(s) => Observer::interpolate(&machado::TRITAN, s),
            Model::Grayscale => Observer(None),
        }
    }
}

type Matrix = [[f64; 3]; 3];

#[derive(Clone, Debug)]
pub(crate) struct Observer(Option<Matrix>);

impl Observer {
    fn interpolate(table: &[Matrix; 11], severity: f64) -> Self {
        let position = severity * 10.0;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "validated position in [0,10]"
        )]
        let i = position as usize;
        let f = position.fract();
        let mut matrix = table[i];
        if f > 0.0 {
            for (row, next) in matrix.iter_mut().zip(table[i + 1]) {
                for (a, b) in row.iter_mut().zip(next) {
                    *a = (1.0 - f) * *a + f * b;
                }
            }
        }
        Self(Some(matrix))
    }

    pub(crate) fn rgb(&self, rgb: [u8; 3]) -> Result<[u8; 3]> {
        let linear = rgb.map(linear_channel);
        let Some(matrix) = self.0 else {
            return Ok([encoded_channel(luminance(linear))?; 3]);
        };
        let channel = |row: [f64; 3]| {
            let value = row[0] * linear[0] + row[1] * linear[1] + row[2] * linear[2];
            encoded_channel(value.clamp(0.0, 1.0))
        };
        Ok([
            channel(matrix[0])?,
            channel(matrix[1])?,
            channel(matrix[2])?,
        ])
    }

    fn color(&self, color: OpaqueColor) -> Result<OpaqueColor> {
        let [r, g, b] = self.rgb([color.red(), color.green(), color.blue()])?;
        Ok(OpaqueColor::rgb(r, g, b))
    }
}

impl QualitativePalette {
    fn observed<T>(
        &self,
        spec: Option<CvdSpec>,
        convert: impl Fn(OpaqueColor) -> Result<T>,
    ) -> Result<Vec<T>> {
        if self.capacity() != PaletteCapacity::Fixed {
            return Err(Error::Data(
                "extendable palette requires sample(n) before observation".into(),
            ));
        }
        let observer = spec.map(CvdSpec::observer);
        let mut values = Vec::new();
        values
            .try_reserve_exact(self.colors().len())
            .map_err(|_| Error::Data("cannot reserve palette observations".into()))?;
        for &color in self.colors() {
            let sample = match &observer {
                Some(view) => view.color(color)?,
                None => color,
            };
            values.push(convert(sample)?);
        }
        Ok(values)
    }

    /// Observe a fixed palette, preserving order and repeats. Sample extendable palettes first.
    pub fn simulate_cvd(&self, spec: CvdSpec) -> Result<Self> {
        Self::fixed(self.observed(Some(spec), Ok)?)
    }

    /// Smallest Euclidean OKLab distance and first pair of original zero-based indices.
    /// Compares every pair of fixed samples after optional sRGB8 simulation.
    pub fn min_perceptual_distance(
        &self,
        cvd: Option<CvdSpec>,
    ) -> Result<Option<(f64, usize, usize)>> {
        let labs = self.observed(cvd, |color| Oklab::from_rgb(color.as_rgb()))?;
        let mut best = None;
        for (i, first) in labs.iter().enumerate() {
            crate::operation::checkpoint()?;
            for (j, second) in labs.iter().enumerate().skip(i + 1) {
                let dl = first.l - second.l;
                let da = first.a - second.a;
                let db = first.b - second.b;
                let distance = (dl * dl + da * da + db * db).sqrt();
                if best.is_none_or(|(d, _, _)| distance < d) {
                    best = Some((distance, i, j));
                }
            }
        }
        Ok(best)
    }
}

/// Visible foreground-to-background contrast in linear sRGB. Requires opaque background.
pub fn contrast_ratio(foreground: impl Into<Color>, background: impl Into<Color>) -> Result<f64> {
    let bg = background.into();
    if bg.get_alpha() < 1.0 {
        return Err(Error::Data(
            "translucent background requires an opaque backdrop".into(),
        ));
    }
    Ok(visible_ratio(foreground.into(), bg, [0.0; 3]))
}

/// Contrast after compositing background over an explicit opaque backdrop, then foreground.
pub fn contrast_ratio_with_backdrop(
    foreground: impl Into<Color>,
    background: impl Into<Color>,
    backdrop: OpaqueColor,
) -> Result<f64> {
    let base = [backdrop.red(), backdrop.green(), backdrop.blue()].map(linear_channel);
    Ok(visible_ratio(foreground.into(), background.into(), base))
}

fn visible_ratio(fg: Color, bg: Color, mut base: [f64; 3]) -> f64 {
    source_over(&mut base, bg);
    let background = luminance(base);
    source_over(&mut base, fg);
    contrast(luminance(base), background)
}
