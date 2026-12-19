//! Owned Python views of the native publication stream. No operation borrows
//! the temporary Rust iterator or retains a Python plot or formatter.

use super::{pixels::owned_bytes, PyPhysicalSize};
use crate::{
    native_error,
    values::{
        elements::{PyAffine2D, PyColorStop},
        layout_report::PyRect,
        PyColor,
    },
};
use lichtung_plot::{
    composition::ImageRendering,
    elements::ArcEnd,
    output::{self as native, PathVerb, PublicationItem as Item, PublicationPaint as Paint},
    style::ColorStop,
};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyTuple},
    IntoPyObjectExt,
};

type Point = (f64, f64);
type Sample = (f64, f64, f64, f64);

/// A full native page in top-down CSS pixels. Clip to its viewport before drawing.
#[pyclass(name = "PublicationPage", module = "lichtung_plot.output", frozen)]
pub(crate) struct PyPublicationPage(native::PublicationPage);

impl PyPublicationPage {
    pub(crate) fn from_native(page: &native::PublicationPage) -> Self {
        Self(page.clone())
    }
}

#[pymethods]
impl PyPublicationPage {
    #[getter]
    fn size_css_px(&self) -> Point {
        self.0.size_css_px()
    }

    #[getter]
    fn physical_size(&self) -> Option<PyPhysicalSize> {
        self.0
            .physical_size()
            .map(|native| PyPhysicalSize { native })
    }

    #[getter]
    fn description(&self) -> &str {
        self.0.description()
    }

    fn accessibility(&self) -> super::accessibility::AccessibilityReport {
        super::accessibility::AccessibilityReport(self.0.accessibility().clone())
    }

    fn item_node(
        &self,
        #[pyo3(from_py_with = crate::input::numeric_argument)] index: usize,
    ) -> Option<usize> {
        self.0.item_node(index)
    }

    /// Balanced operations in final paint order.
    #[getter]
    fn items(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        items(py, self.0.items())
    }

    #[getter]
    fn fonts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0.fonts().iter().cloned().map(PublicationFont))
    }

    #[getter]
    fn images<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.0.images().iter().cloned().map(PublicationImage))
    }
}

#[pyclass(module = "lichtung_plot.output", frozen)]
struct PublicationFont(native::PublicationFont);

#[pymethods]
impl PublicationFont {
    #[getter]
    fn file_digest<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        owned_bytes(py, &self.0.file_digest())
    }

    #[getter]
    fn face_index(&self) -> u32 {
        self.0.face_index()
    }

    /// Complete file if all faces allow embedding. Respect the font licence separately.
    #[getter]
    fn embedding_bytes<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyBytes>>> {
        self.0
            .embedding_bytes()
            .map(|data| owned_bytes(py, data))
            .transpose()
    }

    #[getter]
    fn allows_subsetting(&self) -> bool {
        self.0.allows_subsetting()
    }
}

#[pyclass(module = "lichtung_plot.output", frozen)]
struct PublicationImage(native::PublicationImage);

#[pymethods]
impl PublicationImage {
    #[getter]
    fn mime_type(&self) -> &str {
        self.0.mime_type()
    }

    #[getter]
    fn requires_viewer_fonts(&self) -> bool {
        self.0.requires_viewer_fonts()
    }

    #[getter]
    fn has_pixel_field(&self) -> bool {
        self.0.has_pixel_field()
    }

    /// Sealed encoded resource, including its original colour metadata.
    fn as_bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        owned_bytes(py, self.0.as_bytes())
    }

    /// Width, height and row-major straight-alpha sRGB for a raster resource.
    fn decode_srgba8<'py>(&self, py: Python<'py>) -> PyResult<(usize, usize, Bound<'py, PyBytes>)> {
        let (w, h, data) = py.detach(|| self.0.decode_srgba8()).map_err(native_error)?;
        Ok((w, h, owned_bytes(py, &data)?))
    }

    /// Sample a field in local CSS px using (dx/dX, dx/dY, dy/dX, dy/dY).
    /// Returns premultiplied sRGB, or None for an ordinary image.
    fn sample_local(&self, point: Point, footprint: Sample) -> PyResult<Option<Sample>> {
        self.0
            .sample_local(point, footprint.into())
            .map(|v| v.map(Into::into))
            .map_err(native_error)
    }
}

#[pyclass(module = "lichtung_plot.output", frozen)]
struct PublicationPath(native::PublicationPath);

#[pymethods]
impl PublicationPath {
    /// Unflattened contours. A circular arc is ("A", cx, cy, radius, start,
    /// "stop" or "sweep", angle, "degree" or "radian"), without wrapping.
    fn verbs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let verbs = self
            .0
            .verbs()
            .map(|v| match v {
                PathVerb::MoveTo(x, y) => ("M", x, y).into_py_any(py),
                PathVerb::LineTo(x, y) => ("L", x, y).into_py_any(py),
                PathVerb::QuadTo(cx, cy, x, y) => ("Q", cx, cy, x, y).into_py_any(py),
                PathVerb::CubicTo(cx1, cy1, cx2, cy2, x, y) => {
                    ("C", cx1, cy1, cx2, cy2, x, y).into_py_any(py)
                }
                PathVerb::Arc(arc) => {
                    let (x, y) = arc.center();
                    let (mode, end) = match arc.end() {
                        ArcEnd::Stop(a) => ("stop", a),
                        ArcEnd::Sweep(a) => ("sweep", a),
                    };
                    (
                        "A",
                        x,
                        y,
                        arc.radius(),
                        arc.start(),
                        mode,
                        end,
                        arc.unit().as_str(),
                    )
                        .into_py_any(py)
                }
                PathVerb::Close => ("Z",).into_py_any(py),
                _ => Err(unsupported("path verb")),
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, verbs)
    }
}

fn unsupported(what: &str) -> PyErr {
    native_error(lichtung_plot::Error::Render(
        format!("unsupported publication {what}").into(),
    ))
}

macro_rules! record {
    ($name:ident { $($field:ident: $ty:ty),* $(,)? }) => {
        #[pyclass(module = "lichtung_plot.output", frozen)]
        struct $name {
            $(#[pyo3(get)] $field: $ty,)*
        }
    };
}

macro_rules! variant {
    ($name:ident, $kind:literal, $($field:ident: $ty:ty),* $(,)?) => {
        record!($name { $($field: $ty,)* });
        #[pymethods]
        impl $name {
            #[getter]
            fn kind(&self) -> &'static str { $kind }
        }
    };
}

record!(PublicationGlyph {
    glyph_id: u16, cluster: u32, transform: PyAffine2D, position: Point, outline: Py<PublicationPath>,
});
record!(PublicationStroke {
    width: f64, cap: &'static str, join: &'static str, miter_limit: f64,
    dashes: Py<PyTuple>, dash_offset: f64,
});

type Rgb = (u8, u8, u8);
variant!(PublicationSolid, "solid", color: PyColor, opaque_srgb8: Option<Rgb>);
variant!(PublicationLinear, "linear", start: Point, end: Point, user_space: bool,
    spread: &'static str, stops: Py<PyTuple>, transform: Option<PyAffine2D>, opaque_srgb8: Option<Rgb>);
variant!(PublicationRadial, "radial", center: Point, radius: f64, focus: Option<Point>,
    user_space: bool, spread: &'static str, stops: Py<PyTuple>, transform: Option<PyAffine2D>,
    opaque_srgb8: Option<Rgb>);
variant!(PublicationHatch, "hatch", angle: f64, spacing: f64, width: f64, color: PyColor,
    background: Option<PyColor>, origin: Point, transform: Option<PyAffine2D>, opaque_srgb8: Option<Rgb>);
variant!(PublicationTile, "tile", size: Point, origin: Point, transform: Option<PyAffine2D>,
    items: Py<PyTuple>, opaque_srgb8: Option<Rgb>);

variant!(PublicationPushTransform, "push_transform", transform: PyAffine2D);
variant!(PublicationPushClip, "push_clip", path: Py<PublicationPath>, rule: &'static str);
variant!(PublicationPushGroup, "push_group", opacity: f64, blend: &'static str, isolation: &'static str);
variant!(PublicationPop, "pop",);
variant!(PublicationFill, "fill", path: Py<PublicationPath>, paint: Py<PyAny>, rule: &'static str,
    crisp_edges: bool, layer: Option<String>);
variant!(PublicationStrokeItem, "stroke", path: Py<PublicationPath>, paint: Py<PyAny>,
    style: Py<PublicationStroke>, layer: Option<String>);
variant!(PublicationImageItem, "image", image: Py<PublicationImage>, rect: PyRect,
    sampling: &'static str, layer: Option<String>);
variant!(PublicationGlyphRun, "glyph_run", font: Py<PublicationFont>, glyphs: Py<PyTuple>,
    source: String, span: (usize, usize), font_size: f64, paint: PyColor, bidi_level: u8,
    construction_part: bool, layer: Option<String>);

fn stops(py: Python<'_>, values: &[ColorStop]) -> PyResult<Py<PyTuple>> {
    Ok(PyTuple::new(
        py,
        values.iter().copied().map(|native| PyColorStop { native }),
    )?
    .unbind())
}

fn paint(py: Python<'_>, value: &Paint) -> PyResult<Py<PyAny>> {
    let opaque_srgb8 = value.opaque_srgb8().map(Into::into);
    let affine = |native| PyAffine2D { native };
    match value {
        Paint::Solid(color) => PublicationSolid {
            color: PyColor { native: *color },
            opaque_srgb8,
        }
        .into_py_any(py),
        Paint::Linear {
            start,
            end,
            user_space,
            spread,
            stops: values,
            transform,
        } => PublicationLinear {
            start: *start,
            end: *end,
            user_space: *user_space,
            spread: spread.as_str(),
            stops: stops(py, values)?,
            transform: transform.map(affine),
            opaque_srgb8,
        }
        .into_py_any(py),
        Paint::Radial {
            center,
            radius,
            focus,
            user_space,
            spread,
            stops: values,
            transform,
        } => PublicationRadial {
            center: *center,
            radius: *radius,
            focus: *focus,
            user_space: *user_space,
            spread: spread.as_str(),
            stops: stops(py, values)?,
            transform: transform.map(affine),
            opaque_srgb8,
        }
        .into_py_any(py),
        Paint::Hatch {
            angle,
            spacing,
            width,
            color,
            background,
            origin,
            transform,
        } => PublicationHatch {
            angle: *angle,
            spacing: *spacing,
            width: *width,
            color: PyColor { native: *color },
            background: background.map(|native| PyColor { native }),
            origin: *origin,
            transform: transform.map(affine),
            opaque_srgb8,
        }
        .into_py_any(py),
        Paint::Tile(tile) => PublicationTile {
            size: tile.size,
            origin: tile.origin,
            transform: tile.transform.map(affine),
            items: items(py, tile.items())?,
            opaque_srgb8,
        }
        .into_py_any(py),
        _ => Err(unsupported("paint")),
    }
}

fn items<'a>(py: Python<'_>, stream: impl Iterator<Item = Item<'a>>) -> PyResult<Py<PyTuple>> {
    let records = stream
        .map(|mark| item(py, mark))
        .collect::<PyResult<Vec<_>>>()?;
    Ok(PyTuple::new(py, records)?.unbind())
}

fn glyphs(py: Python<'_>, values: &[native::PublicationGlyph]) -> PyResult<Py<PyTuple>> {
    let glyphs = values
        .iter()
        .map(|g| {
            Ok(PublicationGlyph {
                glyph_id: g.glyph_id,
                cluster: g.cluster,
                position: g.position(),
                transform: PyAffine2D {
                    native: g.transform,
                },
                outline: Py::new(py, PublicationPath(g.outline.clone()))?,
            })
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(PyTuple::new(py, glyphs)?.unbind())
}

/// Convert one borrowed device operation into a self-contained Python value.
pub(crate) fn item(py: Python<'_>, mark: Item<'_>) -> PyResult<Py<PyAny>> {
    let path_view = |path: &native::PublicationPath| Py::new(py, PublicationPath(path.clone()));
    match mark {
        Item::PushTransform(native) => PublicationPushTransform {
            transform: PyAffine2D { native },
        }
        .into_py_any(py),
        Item::PushClip { path, rule } => PublicationPushClip {
            path: path_view(path)?,
            rule: rule.as_str(),
        }
        .into_py_any(py),
        Item::PushGroup {
            opacity,
            blend,
            isolation,
        } => PublicationPushGroup {
            opacity,
            blend: blend.api_name(),
            isolation: isolation.as_str(),
        }
        .into_py_any(py),
        Item::Pop => PublicationPop {}.into_py_any(py),
        Item::Fill {
            path,
            paint: ink,
            rule,
            crisp_edges,
            layer,
        } => PublicationFill {
            path: path_view(path)?,
            paint: paint(py, ink)?,
            rule: rule.as_str(),
            crisp_edges,
            layer: layer.map(str::to_owned),
        }
        .into_py_any(py),
        Item::Stroke {
            path,
            paint: ink,
            style,
            layer,
        } => PublicationStrokeItem {
            path: path_view(path)?,
            paint: paint(py, ink)?,
            layer: layer.map(str::to_owned),
            style: Py::new(
                py,
                PublicationStroke {
                    width: style.width,
                    cap: style.cap.as_str(),
                    join: style.join.as_str(),
                    miter_limit: style.miter_limit,
                    dashes: PyTuple::new(py, &style.dashes)?.unbind(),
                    dash_offset: style.dash_offset,
                },
            )?,
        }
        .into_py_any(py),
        Item::Image {
            image,
            rect,
            sampling,
            layer,
        } => PublicationImageItem {
            image: Py::new(py, PublicationImage(image.clone()))?,
            rect: PyRect { native: rect },
            sampling: match sampling {
                ImageRendering::Auto => "auto",
                ImageRendering::CrispEdges => "crisp-edges",
                _ => return Err(unsupported("image sampling")),
            },
            layer: layer.map(str::to_owned),
        }
        .into_py_any(py),
        Item::GlyphRun {
            font,
            glyphs: values,
            source,
            span,
            font_size,
            paint,
            bidi_level,
            construction_part,
            layer,
        } => PublicationGlyphRun {
            font: Py::new(py, PublicationFont(font.clone()))?,
            glyphs: glyphs(py, values)?,
            source: source.to_owned(),
            span: (span.start, span.end),
            font_size,
            paint: PyColor { native: paint },
            bidi_level,
            construction_part,
            layer: layer.map(str::to_owned),
        }
        .into_py_any(py),
        _ => Err(unsupported("item")),
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPublicationPage>()?;
    module.add_class::<PublicationFont>()?;
    module.add_class::<PublicationImage>()?;
    module.add_class::<PublicationPath>()?;
    module.add_class::<PublicationGlyph>()?;
    module.add_class::<PublicationStroke>()?;
    module.add_class::<PublicationSolid>()?;
    module.add_class::<PublicationLinear>()?;
    module.add_class::<PublicationRadial>()?;
    module.add_class::<PublicationHatch>()?;
    module.add_class::<PublicationTile>()?;
    module.add_class::<PublicationPushTransform>()?;
    module.add_class::<PublicationPushClip>()?;
    module.add_class::<PublicationPushGroup>()?;
    module.add_class::<PublicationPop>()?;
    module.add_class::<PublicationFill>()?;
    module.add_class::<PublicationStrokeItem>()?;
    module.add_class::<PublicationImageItem>()?;
    module.add_class::<PublicationGlyphRun>()
}
