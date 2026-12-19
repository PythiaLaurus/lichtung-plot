//! Dispatch every public publication destination through the same native
//! receiver snapshot and operation, with host effects accounted for by core.

mod delivery;
mod duration;
mod frame_options;
mod frames;
pub(crate) use frame_options::declared_frame_format;
use frame_options::frame_format;
pub(crate) use frames::PyFrames;
pub(crate) fn declared_archive(
    options: Option<&Bound<'_, PyDict>>,
) -> PyResult<lichtung_plot::output::ArchiveOptions> {
    delivery::zip(options)
}
mod device;
mod pages;
use device::Device;
pub(crate) use pages::{page_selector, PyPages};

use std::{
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

use lichtung_plot::{
    operation::OperationOptions,
    output::{
        BmpOptions, Format, JpegOptions, PixelBuffer, PixelFormat, PixelOptions, PpmOptions,
        RowOrder, SgiOptions, TiffOptions, WebpOptions,
    },
    Output,
};
use pyo3::{
    conversion::FromPyObjectOwned,
    exceptions::{PyBlockingIOError, PyTypeError},
    prelude::*,
    types::{PyBytes, PyDict},
};

use super::{
    canvas::PyCanvasOwner, composition::PyComposite, NativePlot, PyFacetedOwner, PyPlotOwner,
};
use crate::{
    callbacks,
    operation::{self, PyCancelToken},
    output::{
        parse_compression,
        pixels::{owned_bytes, HostTarget, PyPixelBuffer},
        png_sizing, region, PyOutput,
    },
};

struct Kwargs<'a, 'py>(Option<&'a Bound<'py, PyDict>>);

impl<'py> Kwargs<'_, 'py> {
    fn validate(&self, names: &[&str]) -> PyResult<()> {
        if let Some(kwargs) = self.0 {
            for (key, _) in kwargs.iter() {
                let key = key.extract::<String>()?;
                if !names.contains(&key.as_str()) && key != "cancel" {
                    return Err(PyTypeError::new_err(format!(
                        "unexpected publication option {key:?}"
                    )));
                }
            }
        }
        Ok(())
    }

    fn get(&self, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
        Ok(self
            .0
            .map(|kwargs| kwargs.get_item(name))
            .transpose()?
            .flatten()
            .filter(|value| !value.is_none()))
    }

    fn value<T: FromPyObjectOwned<'py>>(&self, name: &str) -> PyResult<Option<T>> {
        self.get(name)?
            .map(|value| value.extract().map_err(Into::into))
            .transpose()
    }

    fn number<T: FromPyObjectOwned<'py>>(&self, name: &str) -> PyResult<Option<T>> {
        self.get(name)?
            .map(|value| crate::input::numeric_argument(&value))
            .transpose()
    }

    fn operation(&self) -> PyResult<OperationOptions> {
        let value = self.get("cancel")?;
        Ok(operation::options(
            value
                .as_ref()
                .map(pyo3::types::PyAnyMethods::extract::<PyRef<'_, PyCancelToken>>)
                .transpose()?,
        ))
    }

    fn validate_options(&self) -> PyResult<()> {
        self.validate(&[
            "preserve_text",
            "emit_element_ids",
            "compression_level",
            "text",
            "metadata",
            "tagged",
            "graphics",
            "raster_dpi",
            "dpi",
            "width",
            "height",
            "scale",
            "compression",
            "palette",
            "dither",
            "threshold",
            "comment",
            "alpha",
            "icc",
            "primary",
            "speed",
            "pasp",
            "chroma",
            "full_range",
            "exif",
            "xmp",
            "ratio",
            "quality",
            "lossless",
            "layers",
            "units_per_inch",
            "mode",
            "bit_depth",
            "encoding",
            "maxval",
            "transfer",
            "region",
            "pad",
            "transparent",
            "matte",
        ])
    }

    fn device(&self, factory: &Bound<'_, PyAny>) -> PyResult<Device> {
        self.validate_options()?;
        if let Some(kwargs) = self.0 {
            for (key, value) in kwargs.iter() {
                let key = key.extract::<String>()?;
                if key != "cancel"
                    && !value.is_none()
                    && !(key == "transparent" && value.is(false.into_pyobject(value.py())?))
                {
                    return Err(PyTypeError::new_err(format!(
                        "{key} is not an option of a custom device"
                    )));
                }
            }
        }
        Device::new(factory)
    }

    fn binary_metadata(&self, key: &str) -> PyResult<Option<std::sync::Arc<[u8]>>> {
        self.get(key)?
            .map(|value| {
                Ok(std::sync::Arc::from(
                    value.cast::<pyo3::types::PyBytes>()?.as_bytes(),
                ))
            })
            .transpose()
    }

    fn modern_image(&self, name: &str) -> PyResult<Format> {
        use lichtung_plot::output::{AvifCollectionOptions, AvifOptions, Jp2Options};
        let alpha = self.value::<bool>("alpha")?.unwrap_or(true);
        let lossless = self.value::<bool>("lossless")?;
        let icc = self.binary_metadata("icc")?;
        if name == "jp2" {
            if self.get("quality")?.is_some() {
                return Err(crate::data_error("JP2 uses ratio for lossy compression"));
            }
            let ratio = self.number::<f32>("ratio")?;
            if lossless == Some(ratio.is_some()) {
                return Err(crate::data_error(
                    "lossy JP2 requires a ratio; lossless JP2 excludes it",
                ));
            }
            let mut options = match ratio {
                Some(ratio) => Jp2Options::lossy_ratio(ratio).map_err(crate::native_error)?,
                None => Jp2Options::lossless(),
            }
            .alpha(alpha);
            if let Some(bytes) = icc {
                options = options.icc(bytes);
            }
            return Ok(options.into());
        }
        let mut options = AvifOptions::default()
            .alpha(alpha)
            .lossless(lossless.unwrap_or(false));
        if let Some(bytes) = icc {
            options = options.icc(bytes);
        }
        if let Some(bytes) = self.binary_metadata("exif")? {
            options = options.exif(bytes);
        }
        if let Some(xml) = self.value::<String>("xmp")? {
            options = options.xmp(xml);
        }
        if let Some(q) = self.number("quality")? {
            options = options.quality(q);
        }
        if let Some(v) = self.number("speed")? {
            options = options.speed(v);
        }
        if let Some(mode) = self.value::<String>("chroma")? {
            options = options.chroma(mode.parse().map_err(crate::native_error)?);
        }
        if let Some(full) = self.value("full_range")? {
            options = options.full_range(full);
        }
        if let Some(pair) = self.get("pasp")? {
            let (h, v) = pair.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
            options = options.pasp(
                crate::input::numeric_argument(&h)?,
                crate::input::numeric_argument(&v)?,
            );
        }
        Ok(if let Some(index) = self.number("primary")? {
            AvifCollectionOptions::from(options).primary(index).into()
        } else {
            options.into()
        })
    }

    fn gif_format(&self) -> PyResult<Format> {
        use lichtung_plot::output::{GifOptions, GifPalette};
        let mut options = GifOptions::default();
        if let Some(palette) = self.get("palette")? {
            let selected = if let Ok(name) = palette.cast::<pyo3::types::PyString>() {
                name.to_str()?.parse().map_err(crate::native_error)?
            } else {
                let colors = palette
                    .try_iter()?
                    .map(|value| region::matte(&value?))
                    .collect::<PyResult<Vec<_>>>()?;
                GifPalette::Supplied(colors)
            };
            options = options.palette(selected);
        }
        if let Some(mode) = self.value::<String>("dither")? {
            options = options.dither(mode.parse().map_err(crate::native_error)?);
        }
        if let Some(k) = self.number("threshold")? {
            options = options.threshold(k);
        }
        if let Some(comment) = self.value::<String>("comment")? {
            options = options.comment(comment);
        }
        Ok(options.into())
    }

    fn validate_device_fields(&self, name: &str) -> PyResult<()> {
        for (option, device) in [
            ("palette", "gif"),
            ("dither", "gif"),
            ("threshold", "gif"),
            ("comment", "gif"),
            ("speed", "avif"),
            ("primary", "avif"),
            ("pasp", "avif"),
            ("chroma", "avif"),
            ("full_range", "avif"),
            ("exif", "avif"),
            ("xmp", "avif"),
            ("ratio", "jp2"),
            ("layers", "psd"),
            ("units_per_inch", "wmf"),
            ("mode", "pictex"),
            ("bit_depth", "bmp"),
            ("encoding", "ppm"),
            ("maxval", "ppm"),
            ("transfer", "ppm"),
        ] {
            if device != name && self.get(option)?.is_some() {
                return Err(crate::data_error(format!("{option} requires {device}")));
            }
        }
        Ok(())
    }

    fn pictex_format(&self) -> PyResult<Format> {
        let mut options = lichtung_plot::output::PictexOptions::default();
        if let Some(mode) = self.value::<String>("mode")? {
            options = options.mode(mode.parse().map_err(crate::native_error)?);
        }
        if let Some(text) = self.value::<String>("text")? {
            options = options.text(text.parse().map_err(crate::native_error)?);
        }
        Ok(options.into())
    }

    fn device_format(&self, name: &str) -> PyResult<Format> {
        self.validate_device_fields(name)?;
        if matches!(name, "avif" | "jp2") {
            return self.modern_image(name);
        }
        if self.get("icc")?.is_some() || self.get("alpha")?.is_some() {
            return Err(crate::data_error("icc and alpha require AVIF or JP2"));
        }
        if name != "webp" && self.get("lossless")?.is_some() {
            return Err(crate::data_error("lossless requires WebP, AVIF or JP2"));
        }
        let quality = self.number("quality")?;
        if quality.is_some() && !matches!(name, "jpeg" | "webp") {
            return Err(crate::data_error("quality requires JPEG, WebP or AVIF"));
        }
        match name {
            "gif" => self.gif_format(),
            "jpeg" => {
                let mut options = JpegOptions::default();
                if let Some(q) = quality {
                    options = options.quality(q).map_err(crate::native_error)?;
                }
                Ok(options.into())
            }
            "webp" => {
                let mut options =
                    WebpOptions::default().lossless(self.value("lossless")?.unwrap_or(false));
                if let Some(q) = quality {
                    options = options.quality(q).map_err(crate::native_error)?;
                }
                Ok(options.into())
            }
            "tiff" => {
                let mut options = TiffOptions::default();
                if let Some(mode) = self.value::<String>("compression")? {
                    options = options.compression(mode.parse().map_err(crate::native_error)?);
                }
                Ok(options.into())
            }
            "bmp" => match self.number::<u32>("bit_depth")? {
                None => Ok(Format::bmp()),
                Some(24) => Ok(BmpOptions::rgb24().into()),
                Some(32) => Ok(BmpOptions::rgba32().into()),
                Some(_) => Err(crate::data_error("BMP bit_depth must be 24 or 32")),
            },
            "ppm" => {
                let mut options = match self.value::<String>("encoding")?.as_deref() {
                    Some("p3") => PpmOptions::p3(),
                    Some("p6") | None => PpmOptions::p6(),
                    _ => return Err(crate::data_error("PPM encoding must be 'p3' or 'p6'")),
                };
                if let Some(maxval) = self.number("maxval")? {
                    options = options.maxval(maxval).map_err(crate::native_error)?;
                }
                if let Some(transfer) = self.value::<String>("transfer")? {
                    options = options.transfer(transfer.parse().map_err(crate::native_error)?);
                }
                Ok(options.into())
            }
            "psd" => {
                use lichtung_plot::output::PsdOptions;
                let mut options = match self.value::<String>("layers")?.as_deref() {
                    None | Some("merged") => PsdOptions::merged(),
                    Some("native") => PsdOptions::native_layers(),
                    _ => return Err(crate::data_error("PSD layers must be merged or native")),
                };
                if let Some(mode) = self.value::<String>("compression")? {
                    options = options.compression(mode.parse().map_err(crate::native_error)?);
                }
                Ok(options.into())
            }
            "sgi" => {
                let mut options = SgiOptions::default();
                if let Some(compression) = self.value::<String>("compression")? {
                    options =
                        options.compression(compression.parse().map_err(crate::native_error)?);
                }
                Ok(options.into())
            }
            "svg" => Ok(Format::svg()),
            "html" => Ok(Format::html()),
            "svgz" => Ok(Format::svgz()),
            "rgba" => Ok(Format::rgba()),
            "png" => Ok(Format::png()),
            "ps" => Ok(Format::ps()),
            "eps" => Ok(Format::eps()),
            "pictex" => self.pictex_format(),
            "pgf" => Ok(Format::pgf()),
            "pgf_bundle" => Ok(Format::pgf_bundle()),
            "pdf" => Ok(Format::pdf()),
            "emf" => Ok(Format::emf()),
            "wmf" => Ok(lichtung_plot::output::WmfOptions::default()
                .units_per_inch(self.number("units_per_inch")?.unwrap_or(1440))
                .into()),
            "pict" => Ok(Format::pict()),
            _ => Err(crate::data_error(format!(
                "unsupported publication format {name:?}"
            ))),
        }
    }

    fn format(&self, name: &str) -> PyResult<Format> {
        self.validate_options()?;
        let mut format = self.device_format(name)?;
        format = vector_options(
            format,
            self.value::<String>("graphics")?.as_deref(),
            self.number("raster_dpi")?,
        )?;
        if let Some(mode) = self.value::<String>("text")?.filter(|_| name != "pictex") {
            format = match name {
                "emf" | "wmf" => {
                    mode.parse::<lichtung_plot::output::MetafileText>()
                        .map_err(crate::native_error)?;
                    format
                }
                "pgf" | "pgf_bundle" => format.pgf_text(mode.parse().map_err(crate::native_error)?),
                "ps" | "eps" => format.print_text(mode.parse().map_err(crate::native_error)?),
                _ => format.text(mode.parse().map_err(crate::native_error)?),
            };
        }
        if let Some(value) = self.value::<bool>("tagged")? {
            format = format.tagged(value);
        }
        if let Some(meta) = self.get("metadata")? {
            let value = meta.extract::<PyRef<'_, crate::output::document::PyDocumentMetadata>>()?;
            format = format.metadata(value.native.clone());
        }
        if let Some(emit) = self.value("emit_element_ids")? {
            format = format.emit_element_ids(emit);
        }
        if let Some(level) = self.number("compression_level")? {
            format = format.compression_level(level);
        }
        if let Some(value) = self.value::<bool>("preserve_text")? {
            format = format.preserve_text(value);
        }
        if let Some(sizing) = png_sizing(
            self.number("dpi")?,
            self.number("width")?,
            self.number("height")?,
            self.number("scale")?,
        )? {
            format = format.sizing(sizing);
        }
        if let Some(compression) = self
            .value::<String>("compression")?
            .filter(|_| !matches!(name, "sgi" | "tiff" | "psd"))
        {
            format = format.compression(parse_compression(&compression)?);
        }
        region::format_frame(
            format,
            self.get("region")?.as_ref(),
            self.get("pad")?.as_ref(),
            self.value("transparent")?.unwrap_or(false),
            self.get("matte")?.as_ref(),
        )
    }

    fn pixels(&self, into_target: bool) -> PyResult<PixelOptions> {
        self.validate(&[
            "dpi",
            "width",
            "height",
            "scale",
            "stride",
            "pixel_format",
            "row_order",
            "matte",
            "region",
            "pad",
            "transparent",
        ])?;
        if !into_target && self.get("stride")?.is_some() {
            return Err(PyTypeError::new_err(
                "stride requires a writable pixel target",
            ));
        }
        let mut options = PixelOptions::default();
        let width = if into_target {
            None
        } else {
            self.number("width")?
        };
        let height = if into_target {
            None
        } else {
            self.number("height")?
        };
        if let Some(sizing) = png_sizing(self.number("dpi")?, width, height, self.number("scale")?)?
        {
            options = options.sizing(sizing);
        }
        if let Some(format) = self.value::<String>("pixel_format")? {
            options = options.pixel_format(format.parse().map_err(crate::native_error)?);
        }
        if let Some(order) = self.value::<String>("row_order")? {
            options = options.row_order(order.parse().map_err(crate::native_error)?);
        }
        if let Some(color) = self.get("matte")? {
            options = options.matte(region::matte(&color)?);
        }
        Ok(options
            .region(region::region(
                self.get("region")?.as_ref(),
                self.get("pad")?.as_ref(),
            )?)
            .transparent(self.value("transparent")?.unwrap_or(false)))
    }

    fn target(&self, destination: &Bound<'_, PyAny>) -> PyResult<HostTarget> {
        let format = self
            .value::<String>("pixel_format")?
            .map(|value| value.parse::<PixelFormat>().map_err(crate::native_error))
            .transpose()?
            .unwrap_or_default();
        let order = self
            .value::<String>("row_order")?
            .map(|value| value.parse::<RowOrder>().map_err(crate::native_error))
            .transpose()?
            .unwrap_or_default();
        HostTarget::new(
            destination,
            self.number("width")?,
            self.number("height")?,
            self.number("stride")?,
            format,
            order,
        )
    }
}

fn vector_options(
    mut format: Format,
    graphics: Option<&str>,
    raster_dpi: Option<f64>,
) -> PyResult<Format> {
    if let Some(mode) = graphics {
        format = format.graphics(mode.parse().map_err(crate::native_error)?);
    }
    if let Some(dpi) = raster_dpi {
        format = format.raster_dpi(dpi);
    }
    Ok(format)
}

pub(crate) fn declared_format(name: &str, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Format> {
    let kwargs = Kwargs(kwargs);
    if kwargs.get("cancel")?.is_some() {
        return Err(PyTypeError::new_err("cancel is not a declaration option"));
    }
    kwargs.format(name)
}

struct PyWriter(Py<PyAny>);

impl PyWriter {
    fn new(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        let method = value.getattr("write")?;
        if !method.is_callable() {
            return Err(PyTypeError::new_err(
                "binary writer must provide a callable write method",
            ));
        }
        Ok(Self(method.unbind()))
    }
}

impl Write for PyWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Python::attach(|py| {
            let offered = owned_bytes(py, bytes).map_err(io::Error::other)?;
            let uncertain = |error: PyErr| {
                lichtung_plot::output::unconfirmed_stream_write(io::Error::other(error))
            };
            let result = self.0.bind(py).call1((offered,)).map_err(uncertain)?;
            if result.is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    PyBlockingIOError::new_err("binary writer returned None"),
                ));
            }
            crate::input::numeric_argument(&result).map_err(uncertain)
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Request {
    SaveDevice(PathBuf, Device),
    EncodeDevice(Device),
    StreamDevice(PyWriter, Device),
    Draw(Device),
    Save(PathBuf, Format),
    Encode(Format),
    Stream(PyWriter, Format),
    Pixels(PixelOptions),
    Into(HostTarget, PixelOptions),
}

impl Request {
    fn wants_output(&self) -> bool {
        matches!(
            self,
            Self::Save(..)
                | Self::Stream(..)
                | Self::SaveDevice(..)
                | Self::StreamDevice(..)
                | Self::Draw(..)
        )
    }
}

enum Response {
    Output(Output),
    Bytes(Arc<[u8]>),
    Pixels(PixelBuffer),
    Written,
}

macro_rules! apply_request {
    ($target:expr,$request:expr,$operation:expr) => {{
        match $request {
            Request::SaveDevice(path, mut device) => $target
                .save_with_operation(path, &mut device, $operation)
                .map(Response::Output),
            Request::EncodeDevice(mut device) => $target
                .encode_with_operation(&mut device, $operation)
                .map(Response::Bytes),
            Request::StreamDevice(mut writer, mut device) => $target
                .write_to_with_operation(&mut writer, &mut device, $operation)
                .map(Response::Output),
            Request::Draw(mut device) => $target
                .draw_to_with_operation(&mut device, $operation)
                .map(Response::Output),
            Request::Save(path, format) => $target
                .save_with_operation(path, format, $operation)
                .map(Response::Output),
            Request::Encode(format) => $target
                .encode_with_operation(format, $operation)
                .map(Response::Bytes),
            Request::Stream(mut writer, format) => $target
                .write_to_with_operation(&mut writer, format, $operation)
                .map(Response::Output),
            Request::Pixels(options) => $target
                .pixels_with_options_with_operation(options, $operation)
                .map(Response::Pixels),
            Request::Into(target, options) => target
                .with_target(|target| {
                    $target.pixels_into_with_options_with_operation(target, options, $operation)
                })
                .map(|()| Response::Written),
        }
    }};
}

#[allow(
    clippy::too_many_lines,
    reason = "one explicit publication transaction for each native receiver"
)]
fn dispatch(
    receiver: &Bound<'_, PyAny>,
    request: Request,
    options: OperationOptions,
) -> PyResult<(Response, callbacks::CallbackRoots)> {
    let py = receiver.py();
    if let Ok(owner) = receiver.cast::<PyPlotOwner>() {
        let wants_output = request.wants_output();
        let (native, pins, keep) = {
            let guard = owner.try_borrow()?;
            let (native, pins) = guard.snapshot(py)?;
            let keep = if wants_output {
                guard.projection_pins(py)?
            } else {
                Vec::new()
            };
            (native, pins, keep)
        };
        let mut context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        if let Ok(primary) = all_families!(call_configs, native.as_ref(), config => config.native.element_ref(lichtung_plot::elements::LayerSlot::Primary))
        {
            context = context.with_element(primary);
        }
        let resp = callbacks::with_operation(
            py,
            pins,
            Some((owner.as_ptr() as usize, context)),
            options,
            move |operation| all_families!(call_configs,native.as_ref(),config=>apply_request!(config.native,request,operation)),
        )?;
        let keep = match &resp {
            Response::Output(out) => callbacks::retain_frozen_projection_roots(py, keep, out)?,
            _ => Vec::new(),
        };
        return Ok((resp, keep));
    }
    if let Ok(owner) = receiver.cast::<PyFacetedOwner>() {
        let wants_output = request.wants_output();
        let (native, pins, keep) = {
            let guard = owner.try_borrow()?;
            let (native, pins) = guard.snapshot(py)?;
            let keep = if wants_output {
                guard.projection_pins(py)?
            } else {
                Vec::new()
            };
            (native, pins, keep)
        };
        let context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        let resp = callbacks::with_operation(
            py,
            pins,
            Some((owner.as_ptr() as usize, context)),
            options,
            move |operation| apply_request!(native.as_ref(), request, operation),
        )?;
        let keep = match &resp {
            Response::Output(out) => callbacks::retain_frozen_projection_roots(py, keep, out)?,
            _ => Vec::new(),
        };
        return Ok((resp, keep));
    }
    if let Ok(owner) = receiver.cast::<PyCanvasOwner>() {
        let wants_output = request.wants_output();
        let (native, pins, keep) = {
            let guard = owner.try_borrow()?;
            let (native, pins) = guard.snapshot(py)?;
            let keep = if wants_output {
                guard.projection_pins(py)?
            } else {
                Vec::new()
            };
            (native, pins, keep)
        };
        let context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        let resp = callbacks::with_operation(
            py,
            pins,
            Some((owner.as_ptr() as usize, context)),
            options,
            move |operation| apply_request!(native.as_ref(), request, operation),
        )?;
        let keep = match &resp {
            Response::Output(out) => callbacks::retain_frozen_projection_roots(py, keep, out)?,
            _ => Vec::new(),
        };
        return Ok((resp, keep));
    }
    if let Ok(output) = receiver.cast::<PyOutput>() {
        let (output, pins) = {
            let guard = output.try_borrow()?;
            (
                guard.native.clone(),
                callbacks::clone_roots(py, &guard.roots)?,
            )
        };
        let keep = callbacks::clone_roots(py, &pins)?;
        let resp = callbacks::with_operation(py, pins, None, options, move |operation| {
            apply_request!(output, request, operation)
        })?;
        return Ok((resp, keep));
    }
    if let Ok(composite) = receiver.cast::<PyComposite>() {
        let (composite, pins) = {
            let guard = composite.try_borrow()?;
            (
                guard.native.clone(),
                callbacks::clone_roots(py, &guard.roots)?,
            )
        };
        let keep = callbacks::clone_roots(py, &pins)?;
        let resp = callbacks::with_operation(py, pins, None, options, move |operation| {
            apply_request!(composite, request, operation)
        })?;
        return Ok((resp, keep));
    }
    Err(PyTypeError::new_err(
        "publication requires a native figure or frozen output",
    ))
}

fn output((response, roots): (Response, callbacks::CallbackRoots)) -> PyOutput {
    let Response::Output(output) = response else {
        unreachable!("publication output")
    };
    PyOutput::with_roots(output, roots)
}

pub(crate) fn save_format(
    receiver: &Bound<'_, PyAny>,
    path: &Bound<'_, PyAny>,
    format: Format,
    options: OperationOptions,
) -> PyResult<PyOutput> {
    if let Ok(owner) = receiver.cast::<PyFacetedOwner>() {
        let py = receiver.py();
        let (native, pins, keep) = {
            let guard = owner.try_borrow()?;
            let (native, pins) = guard.snapshot(py)?;
            let keep = guard.projection_pins(py)?;
            (native, pins, keep)
        };
        let path = path.extract::<PathBuf>()?;
        let context = lichtung_plot::errors::ErrorContext::new()
            .with_panel(lichtung_plot::layout::PanelPath::root());
        let response = callbacks::with_operation(
            py,
            pins,
            Some((owner.as_ptr() as usize, context)),
            options,
            move |operation| {
                apply_request!(native.as_ref(), Request::Save(path, format), operation)
            },
        )?;
        let keep = match &response {
            Response::Output(out) => callbacks::retain_frozen_projection_roots(py, keep, out)?,
            _ => Vec::new(),
        };
        return match response {
            Response::Output(output) => Ok(PyOutput::with_roots(output, keep)),
            _ => unreachable!("save publication output"),
        };
    }
    let path = path.extract::<PathBuf>()?;
    dispatch(receiver, Request::Save(path, format), options).map(output)
}

#[pyfunction(name="_save_with",signature=(receiver,path,format,**kwargs))]
pub(crate) fn save_with(
    receiver: &Bound<'_, PyAny>,
    path: &Bound<'_, PyAny>,
    format: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyOutput> {
    let kwargs = Kwargs(kwargs);
    if let Ok(name) = format.cast::<pyo3::types::PyString>() {
        return save_format(
            receiver,
            path,
            kwargs.format(name.to_str()?)?,
            kwargs.operation()?,
        );
    }
    let device = kwargs.device(format)?;
    dispatch(
        receiver,
        Request::SaveDevice(path.extract()?, device),
        kwargs.operation()?,
    )
    .map(output)
}

#[pyfunction(name="_encode",signature=(receiver,format,**kwargs))]
pub(crate) fn encode<'py>(
    receiver: &Bound<'py, PyAny>,
    format: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<Bound<'py, PyBytes>> {
    let kwargs = Kwargs(kwargs);
    let (Response::Bytes(bytes), _) = dispatch(
        receiver,
        if let Ok(name) = format.cast::<pyo3::types::PyString>() {
            Request::Encode(kwargs.format(name.to_str()?)?)
        } else {
            Request::EncodeDevice(kwargs.device(format)?)
        },
        kwargs.operation()?,
    )?
    else {
        unreachable!("encoded bytes")
    };
    owned_bytes(receiver.py(), &bytes)
}

#[pyfunction(name="_write_to",signature=(receiver,writer,format,**kwargs))]
pub(crate) fn write_to(
    receiver: &Bound<'_, PyAny>,
    writer: &Bound<'_, PyAny>,
    format: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyOutput> {
    let kwargs = Kwargs(kwargs);
    let request = if let Ok(name) = format.cast::<pyo3::types::PyString>() {
        let format = kwargs.format(name.to_str()?)?;
        Request::Stream(PyWriter::new(writer)?, format)
    } else {
        let device = kwargs.device(format)?;
        Request::StreamDevice(PyWriter::new(writer)?, device)
    };
    dispatch(receiver, request, kwargs.operation()?).map(output)
}

#[pyfunction(name="_draw_to",signature=(receiver,device,*,cancel=None))]
pub(crate) fn draw_to(
    receiver: &Bound<'_, PyAny>,
    device: &Bound<'_, PyAny>,
    cancel: Option<PyRef<'_, PyCancelToken>>,
) -> PyResult<PyOutput> {
    dispatch(
        receiver,
        Request::Draw(Device::new(device)?),
        operation::options(cancel),
    )
    .map(output)
}

pub(crate) fn simulate_cvd(
    py: Python<'_>,
    output: &PyOutput,
    spec: lichtung_plot::scales::CvdSpec,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyPixelBuffer> {
    let kwargs = Kwargs(kwargs);
    let pixels = kwargs.pixels(false)?;
    let options = kwargs.operation()?;
    let pins = callbacks::clone_roots(py, &output.roots)?;
    let output = output.native.clone();
    callbacks::with_operation(py, pins, None, options, move |operation| {
        output.simulate_cvd_with_options_with_operation(spec, pixels, operation)
    })
    .map(PyPixelBuffer::new)
}

#[pyfunction(name="_pixels",signature=(receiver,**kwargs))]
pub(crate) fn pixels(
    receiver: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyPixelBuffer> {
    let kwargs = Kwargs(kwargs);
    let (Response::Pixels(pixels), _) = dispatch(
        receiver,
        Request::Pixels(kwargs.pixels(false)?),
        kwargs.operation()?,
    )?
    else {
        unreachable!("owned pixels")
    };
    Ok(PyPixelBuffer::new(pixels))
}

#[pyfunction(name="_pixels_into",signature=(receiver,dst,**kwargs))]
pub(crate) fn pixels_into(
    receiver: &Bound<'_, PyAny>,
    dst: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<()> {
    let kwargs = Kwargs(kwargs);
    let options = kwargs.pixels(true)?;
    let target = kwargs.target(dst)?;
    dispatch(
        receiver,
        Request::Into(target, options),
        kwargs.operation()?,
    )?;
    Ok(())
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    device::register(module)?;
    module.add_class::<pages::PyPdfBookmark>()?;
    module.add_class::<pages::PyPageSnapshot>()?;
    module.add_class::<pages::PyPages>()?;
    module.add_class::<frames::PyFrames>()?;
    module.add_class::<frames::PyConfiguredFrame>()?;
    module.add_class::<frames::PyTimedOutput>()?;
    module.add_function(wrap_pyfunction!(draw_to, module)?)?;
    module.add_function(wrap_pyfunction!(save_with, module)?)?;
    module.add_function(wrap_pyfunction!(encode, module)?)?;
    module.add_function(wrap_pyfunction!(write_to, module)?)?;
    module.add_function(wrap_pyfunction!(pixels, module)?)?;
    module.add_function(wrap_pyfunction!(pixels_into, module)?)
}
