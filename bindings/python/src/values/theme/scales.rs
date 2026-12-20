//! Native ordered palettes and gradients, without Python-side repair or maps.

use lichtung_plot as core;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

use super::{is_omitted, omitted, PyOpaqueColor};
use crate::native_error;

fn colors(value: &Bound<'_, PyAny>) -> PyResult<Vec<core::style::OpaqueColor>> {
    let values: Vec<PyRef<'_, PyOpaqueColor>> = value.extract()?;
    Ok(values.iter().map(|value| value.native).collect())
}

fn color_tuple<'py>(
    py: Python<'py>,
    values: &[core::style::OpaqueColor],
) -> PyResult<Bound<'py, PyTuple>> {
    let values = values
        .iter()
        .map(|&native| Py::new(py, PyOpaqueColor { native }))
        .collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(py, values)
}

#[pyclass(
    name = "AccentPalette",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyAccentPalette {
    pub(crate) native: core::scales::AccentPalette,
}

#[pymethods]
impl PyAccentPalette {
    #[new]
    fn new(seeds: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            native: core::scales::AccentPalette::new(colors(seeds)?).map_err(native_error)?,
        })
    }

    #[getter]
    fn seeds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        color_tuple(py, self.native.seeds())
    }

    #[pyo3(signature = (*, seeds = omitted()),
        text_signature = "($self, *, seeds=...)")]
    fn copy_with(&self, py: Python<'_>, seeds: Py<PyAny>) -> PyResult<Self> {
        let seeds = &seeds.into_bound(py);
        if is_omitted(seeds) {
            Ok(self.clone())
        } else {
            Self::new(seeds)
        }
    }
}

#[pyclass(
    name = "QualitativePalette",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyQualitativePalette {
    pub(crate) native: core::scales::QualitativePalette,
}

impl PyQualitativePalette {
    fn from_parts(colors: Vec<core::style::OpaqueColor>, capacity: &str) -> PyResult<Self> {
        let native = match capacity {
            "fixed" => core::scales::QualitativePalette::fixed(colors),
            "extendable" => core::scales::QualitativePalette::extendable(colors),
            _ => {
                return Err(PyValueError::new_err(
                    "capacity must be 'fixed' or 'extendable'",
                ))
            }
        };
        Ok(Self {
            native: native.map_err(native_error)?,
        })
    }
}

#[pymethods]
impl PyQualitativePalette {
    #[staticmethod]
    fn fixed(colors: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::from_parts(self::colors(colors)?, "fixed")
    }

    #[staticmethod]
    fn extendable(colors: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::from_parts(self::colors(colors)?, "extendable")
    }

    #[staticmethod]
    #[pyo3(signature = (n, *, hue = 0.0, saturation = 0.7, lightness = 0.55))]
    fn hls(n: usize, hue: f64, saturation: f64, lightness: f64) -> PyResult<Self> {
        let opts = core::scales::PaletteHueOptions {
            start_hue: hue,
            saturation,
            lightness,
        };
        Ok(Self {
            native: core::scales::QualitativePalette::hls(n, opts).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (n, *, hue = 0.0, saturation = 0.7, lightness = 0.55))]
    fn husl(n: usize, hue: f64, saturation: f64, lightness: f64) -> PyResult<Self> {
        let opts = core::scales::PaletteHueOptions {
            start_hue: hue,
            saturation,
            lightness,
        };
        Ok(Self {
            native: core::scales::QualitativePalette::husl(n, opts).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn named(name: &str) -> PyResult<Self> {
        Ok(Self {
            native: core::scales::QualitativePalette::named(name).map_err(native_error)?,
        })
    }

    #[pyo3(signature=(mode, *, severity=omitted()), text_signature="($self, mode, *, severity=...)")]
    fn simulate_cvd(&self, mode: &Bound<'_, PyAny>, severity: Py<PyAny>) -> PyResult<Self> {
        let spec = crate::values::cvd::parse(mode, severity)?;
        Ok(Self {
            native: self.native.simulate_cvd(spec).map_err(native_error)?,
        })
    }

    #[pyo3(signature=(*, cvd=None))]
    fn min_perceptual_distance(
        &self,
        py: Python<'_>,
        cvd: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Option<(f64, usize, usize)>> {
        let spec = cvd
            .map(|value| crate::values::cvd::parse(value, omitted()))
            .transpose()?;
        let palette = self.native.clone();
        py.detach(move || palette.min_perceptual_distance(spec))
            .map_err(native_error)
    }

    fn sample(&self, n: usize) -> PyResult<Self> {
        Ok(Self {
            native: self.native.sample(n).map_err(native_error)?,
        })
    }

    #[getter]
    fn colors<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        color_tuple(py, self.native.colors())
    }

    #[getter]
    fn capacity(&self) -> &'static str {
        match self.native.capacity() {
            core::scales::PaletteCapacity::Fixed => "fixed",
            core::scales::PaletteCapacity::Extendable => "extendable",
        }
    }

    #[pyo3(signature = (*, colors = omitted(), capacity = omitted()),
        text_signature = "($self, *, colors=..., capacity=...)")]
    fn copy_with(&self, py: Python<'_>, colors: Py<PyAny>, capacity: Py<PyAny>) -> PyResult<Self> {
        let colors = &colors.into_bound(py);
        let capacity = &capacity.into_bound(py);
        let colors = if is_omitted(colors) {
            self.native.colors().to_vec()
        } else {
            self::colors(colors)?
        };
        let capacity = if is_omitted(capacity) {
            self.capacity()
        } else {
            capacity.extract::<&str>()?
        };
        Self::from_parts(colors, capacity)
    }
}

#[pyclass(
    name = "ColorStop",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyColorStop {
    pub(crate) native: core::scales::ColorStop,
}

#[pymethods]
impl PyColorStop {
    #[new]
    fn new(offset: f64, color: PyRef<'_, PyOpaqueColor>) -> PyResult<Self> {
        let paint = color.native;
        drop(color);
        Ok(Self {
            native: core::scales::ColorStop::new(offset, paint).map_err(native_error)?,
        })
    }

    #[getter]
    fn offset(&self) -> f64 {
        self.native.offset()
    }

    #[getter]
    fn color(&self) -> PyOpaqueColor {
        PyOpaqueColor {
            native: self.native.color(),
        }
    }

    #[pyo3(signature = (*, offset = omitted(), color = omitted()),
        text_signature = "($self, *, offset=..., color=...)")]
    fn copy_with(&self, py: Python<'_>, offset: Py<PyAny>, color: Py<PyAny>) -> PyResult<Self> {
        let offset = &offset.into_bound(py);
        let color = &color.into_bound(py);
        let offset = if is_omitted(offset) {
            self.native.offset()
        } else {
            offset.extract()?
        };
        let color = if is_omitted(color) {
            self.native.color()
        } else {
            color.extract::<PyRef<'_, PyOpaqueColor>>()?.native
        };
        Ok(Self {
            native: core::scales::ColorStop::new(offset, color).map_err(native_error)?,
        })
    }
}

fn stops(value: &Bound<'_, PyAny>) -> PyResult<Vec<core::scales::ColorStop>> {
    let values: Vec<PyRef<'_, PyColorStop>> = value.extract()?;
    Ok(values.iter().map(|value| value.native).collect())
}

fn stop_tuple<'py>(
    py: Python<'py>,
    values: &[core::scales::ColorStop],
) -> PyResult<Bound<'py, PyTuple>> {
    let values = values
        .iter()
        .map(|&native| Py::new(py, PyColorStop { native }))
        .collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(py, values)
}

#[pyclass(
    name = "SequentialGradient",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PySequentialGradient {
    pub(crate) native: core::scales::SequentialGradient,
}

#[pymethods]
impl PySequentialGradient {
    #[new]
    #[pyo3(signature = (stops, *, space = "oklab", hue_direction = "shorter", gamut = "reduce_chroma", cyclic = false))]
    fn new(
        stops: &Bound<'_, PyAny>,
        space: &str,
        hue_direction: &str,
        gamut: &str,
        cyclic: bool,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let hd = core::scales::HueDirection::parse(hue_direction).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: core::scales::SequentialGradient::with_options(
                self::stops(stops)?,
                sp,
                hd,
                gp,
                cyclic,
            )
            .map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn light(color: &PyOpaqueColor) -> PyResult<Self> {
        Ok(Self {
            native: core::scales::SequentialGradient::light(color.native).map_err(native_error)?,
        })
    }

    #[staticmethod]
    fn dark(color: &PyOpaqueColor) -> PyResult<Self> {
        Ok(Self {
            native: core::scales::SequentialGradient::dark(color.native).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (colors, *, space = "oklab"))]
    fn blend(colors: &Bound<'_, PyAny>, space: &str) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        Ok(Self {
            native: core::scales::SequentialGradient::blend(self::colors(colors)?, sp)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[expect(
        clippy::too_many_arguments,
        reason = "exact Dave Green / Seaborn cubehelix parameters per DF16 22"
    )]
    #[pyo3(signature = (*, start = 0.0, rot = 0.4, gamma = 1.0, hue = 0.8, light = 0.85, dark = 0.15, reverse = false, stops = 16))]
    fn cubehelix(
        start: f64,
        rot: f64,
        gamma: f64,
        hue: f64,
        light: f64,
        dark: f64,
        reverse: bool,
        stops: usize,
    ) -> PyResult<Self> {
        let opts = core::scales::CubehelixOptions {
            start,
            rot,
            gamma,
            hue,
            light,
            dark,
            reverse,
            stops,
        };
        Ok(Self {
            native: core::scales::SequentialGradient::cubehelix(opts).map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts Python sequence of segment tuples into owned Vec"
    )]
    fn concat(segments: Vec<(f64, f64, PyRef<'_, PySequentialGradient>)>) -> PyResult<Self> {
        let native_segs: Vec<_> = segments
            .iter()
            .map(|(lo, hi, g)| (*lo, *hi, g.native.clone()))
            .collect();
        Ok(Self {
            native: core::scales::SequentialGradient::concat(&native_segs).map_err(native_error)?,
        })
    }

    #[getter]
    fn stops<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        stop_tuple(py, self.native.stops())
    }

    #[getter]
    fn space(&self) -> &'static str {
        self.native.space().as_str()
    }

    #[getter]
    fn hue_direction(&self) -> &'static str {
        self.native.hue_direction().as_str()
    }

    #[getter]
    fn gamut(&self) -> &'static str {
        self.native.gamut().as_str()
    }

    #[getter]
    fn cyclic(&self) -> bool {
        self.native.is_cyclic()
    }

    fn at(&self, t: f64) -> PyResult<PyOpaqueColor> {
        Ok(PyOpaqueColor {
            native: self.native.at(t).map_err(native_error)?,
        })
    }

    fn sample(&self, n: usize) -> PyResult<PyQualitativePalette> {
        Ok(PyQualitativePalette {
            native: self.native.sample(n).map_err(native_error)?,
        })
    }

    fn reversed(&self) -> Self {
        Self {
            native: self.native.reversed(),
        }
    }

    fn truncated(&self, lo: f64, hi: f64) -> PyResult<Self> {
        Ok(Self {
            native: self.native.truncated(lo, hi).map_err(native_error)?,
        })
    }

    #[pyo3(signature = (*, stops = omitted(), space = omitted(), hue_direction = omitted(), gamut = omitted(), cyclic = omitted()),
        text_signature = "($self, *, stops=..., space=..., hue_direction=..., gamut=..., cyclic=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        stops: Py<PyAny>,
        space: Py<PyAny>,
        hue_direction: Py<PyAny>,
        gamut: Py<PyAny>,
        cyclic: Py<PyAny>,
    ) -> PyResult<Self> {
        let stops_b = &stops.into_bound(py);
        let space_b = &space.into_bound(py);
        let hd_b = &hue_direction.into_bound(py);
        let gamut_b = &gamut.into_bound(py);
        let cyclic_b = &cyclic.into_bound(py);
        let next_stops = if is_omitted(stops_b) {
            self.native.stops().to_vec()
        } else {
            self::stops(stops_b)?
        };
        let next_space = if is_omitted(space_b) {
            self.native.space()
        } else {
            core::scales::ColorSpace::parse(space_b.extract::<&str>()?).map_err(native_error)?
        };
        let next_hd = if is_omitted(hd_b) {
            self.native.hue_direction()
        } else {
            core::scales::HueDirection::parse(hd_b.extract::<&str>()?).map_err(native_error)?
        };
        let next_gamut = if is_omitted(gamut_b) {
            self.native.gamut()
        } else {
            core::scales::GamutPolicy::parse(gamut_b.extract::<&str>()?).map_err(native_error)?
        };
        let next_cyclic = if is_omitted(cyclic_b) {
            self.native.is_cyclic()
        } else {
            cyclic_b.extract::<bool>()?
        };
        Ok(Self {
            native: core::scales::SequentialGradient::with_options(
                next_stops,
                next_space,
                next_hd,
                next_gamut,
                next_cyclic,
            )
            .map_err(native_error)?,
        })
    }
}

#[pyclass(
    name = "DivergingGradient",
    module = "lichtung_plot.scales",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyDivergingGradient {
    pub(crate) native: core::scales::DivergingGradient,
}

#[pymethods]
impl PyDivergingGradient {
    #[new]
    #[pyo3(signature = (stops, *, space = "oklab", hue_direction = "shorter", gamut = "reduce_chroma"))]
    fn new(
        stops: &Bound<'_, PyAny>,
        space: &str,
        hue_direction: &str,
        gamut: &str,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let hd = core::scales::HueDirection::parse(hue_direction).map_err(native_error)?;
        let gp = core::scales::GamutPolicy::parse(gamut).map_err(native_error)?;
        Ok(Self {
            native: core::scales::DivergingGradient::with_options(self::stops(stops)?, sp, hd, gp)
                .map_err(native_error)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (neg, pos, *, saturation = 0.75, lightness = 0.50, center_light = true, space = "oklab"))]
    fn from_hues(
        neg: f64,
        pos: f64,
        saturation: f64,
        lightness: f64,
        center_light: bool,
        space: &str,
    ) -> PyResult<Self> {
        let sp = core::scales::ColorSpace::parse(space).map_err(native_error)?;
        let opts = core::scales::DivergingHueOptions {
            saturation,
            lightness,
            center_light,
            space: sp,
        };
        Ok(Self {
            native: core::scales::DivergingGradient::from_hues(neg, pos, opts)
                .map_err(native_error)?,
        })
    }

    #[getter]
    fn stops<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        stop_tuple(py, self.native.stops())
    }

    #[getter]
    fn neutral(&self) -> PyOpaqueColor {
        PyOpaqueColor {
            native: self.native.neutral(),
        }
    }

    #[getter]
    fn space(&self) -> &'static str {
        self.native.space().as_str()
    }

    #[getter]
    fn hue_direction(&self) -> &'static str {
        self.native.hue_direction().as_str()
    }

    #[getter]
    fn gamut(&self) -> &'static str {
        self.native.gamut().as_str()
    }

    fn at(&self, t: f64) -> PyResult<PyOpaqueColor> {
        Ok(PyOpaqueColor {
            native: self.native.at(t).map_err(native_error)?,
        })
    }

    fn sample(&self, n: usize) -> PyResult<PyQualitativePalette> {
        Ok(PyQualitativePalette {
            native: self.native.sample(n).map_err(native_error)?,
        })
    }

    fn reversed(&self) -> Self {
        Self {
            native: self.native.reversed(),
        }
    }

    fn to_sequential(&self) -> PySequentialGradient {
        PySequentialGradient {
            native: self.native.to_sequential(),
        }
    }

    /// Truncate to `[lo, hi]`. A slice symmetric about `0.5` returns a
    /// `DivergingGradient`; other slices return a `SequentialGradient`.
    fn truncated(&self, py: Python<'_>, lo: f64, hi: f64) -> PyResult<Py<PyAny>> {
        if core::scales::DivergingGradient::is_symmetric_slice(lo, hi) {
            let native = self
                .native
                .truncated_symmetric(lo, hi)
                .map_err(native_error)?;
            Ok(Py::new(py, Self { native })?.into_any())
        } else {
            let native = self.native.truncated(lo, hi).map_err(native_error)?;
            Ok(Py::new(py, PySequentialGradient { native })?.into_any())
        }
    }

    #[pyo3(signature = (*, stops = omitted(), space = omitted(), hue_direction = omitted(), gamut = omitted()),
        text_signature = "($self, *, stops=..., space=..., hue_direction=..., gamut=...)")]
    fn copy_with(
        &self,
        py: Python<'_>,
        stops: Py<PyAny>,
        space: Py<PyAny>,
        hue_direction: Py<PyAny>,
        gamut: Py<PyAny>,
    ) -> PyResult<Self> {
        let stops_b = &stops.into_bound(py);
        let space_b = &space.into_bound(py);
        let hd_b = &hue_direction.into_bound(py);
        let gamut_b = &gamut.into_bound(py);
        let next_stops = if is_omitted(stops_b) {
            self.native.stops().to_vec()
        } else {
            self::stops(stops_b)?
        };
        let next_space = if is_omitted(space_b) {
            self.native.space()
        } else {
            core::scales::ColorSpace::parse(space_b.extract::<&str>()?).map_err(native_error)?
        };
        let next_hd = if is_omitted(hd_b) {
            self.native.hue_direction()
        } else {
            core::scales::HueDirection::parse(hd_b.extract::<&str>()?).map_err(native_error)?
        };
        let next_gamut = if is_omitted(gamut_b) {
            self.native.gamut()
        } else {
            core::scales::GamutPolicy::parse(gamut_b.extract::<&str>()?).map_err(native_error)?
        };
        Ok(Self {
            native: core::scales::DivergingGradient::with_options(
                next_stops, next_space, next_hd, next_gamut,
            )
            .map_err(native_error)?,
        })
    }
}

#[pyclass(
    name = "ColorScales",
    module = "lichtung_plot.theme",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub(crate) struct PyColorScales {
    pub(crate) native: core::theme::ColorScales,
}

#[pymethods]
impl PyColorScales {
    #[new]
    #[pyo3(signature = (*, qualitative, sequential, diverging))]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 extracts owned PyRef wrappers and the constructor clones their native values"
    )]
    fn new(
        qualitative: PyRef<'_, PyQualitativePalette>,
        sequential: PyRef<'_, PySequentialGradient>,
        diverging: PyRef<'_, PyDivergingGradient>,
    ) -> PyResult<Self> {
        Ok(Self {
            native: core::theme::ColorScales::new(
                qualitative.native.clone(),
                sequential.native.clone(),
                diverging.native.clone(),
            )
            .map_err(native_error)?,
        })
    }

    #[getter]
    fn qualitative(&self) -> PyQualitativePalette {
        PyQualitativePalette {
            native: self.native.get_qualitative().clone(),
        }
    }

    #[getter]
    fn sequential(&self) -> PySequentialGradient {
        PySequentialGradient {
            native: self.native.get_sequential().clone(),
        }
    }

    #[getter]
    fn diverging(&self) -> PyDivergingGradient {
        PyDivergingGradient {
            native: self.native.get_diverging().clone(),
        }
    }

    #[pyo3(signature = (*, qualitative = omitted(), sequential = omitted(), diverging = omitted()))]
    fn copy_with(
        &self,
        py: Python<'_>,
        qualitative: Py<PyAny>,
        sequential: Py<PyAny>,
        diverging: Py<PyAny>,
    ) -> PyResult<Self> {
        let qualitative = &qualitative.into_bound(py);
        let sequential = &sequential.into_bound(py);
        let diverging = &diverging.into_bound(py);
        let mut native = self.native.clone();
        if !is_omitted(qualitative) {
            native = native
                .qualitative(
                    qualitative
                        .extract::<PyRef<'_, PyQualitativePalette>>()?
                        .native
                        .clone(),
                )
                .map_err(native_error)?;
        }
        if !is_omitted(sequential) {
            native = native
                .sequential(
                    sequential
                        .extract::<PyRef<'_, PySequentialGradient>>()?
                        .native
                        .clone(),
                )
                .map_err(native_error)?;
        }
        if !is_omitted(diverging) {
            native = native
                .diverging(
                    diverging
                        .extract::<PyRef<'_, PyDivergingGradient>>()?
                        .native
                        .clone(),
                )
                .map_err(native_error)?;
        }
        Ok(Self { native })
    }
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyAccentPalette>()?;
    m.add_class::<PyQualitativePalette>()?;
    m.add_class::<PyColorStop>()?;
    m.add_class::<PySequentialGradient>()?;
    m.add_class::<PyDivergingGradient>()?;
    m.add_class::<PyColorScales>()
}
