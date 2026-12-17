//! Dispatch every public publication destination through the same native
//! receiver snapshot and operation, with host effects accounted for by core.

use std::{
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

use lichtung_plot::{
    operation::OperationOptions,
    output::{Format, PixelBuffer, PixelFormat, PixelOptions, RowOrder},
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

    fn format(&self, name: &str) -> PyResult<Format> {
        self.validate(&[
            "preserve_text",
            "dpi",
            "width",
            "height",
            "scale",
            "compression",
            "region",
            "pad",
            "transparent",
            "matte",
        ])?;
        let mut format = match name {
            "svg" => Format::svg(),
            "png" => Format::png(),
            _ => {
                return Err(crate::data_error(format!(
                    "unsupported publication format {name:?}"
                )))
            }
        };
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
        if let Some(compression) = self.value::<String>("compression")? {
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
    Save(PathBuf, Format),
    Encode(Format),
    Stream(PyWriter, Format),
    Pixels(PixelOptions),
    Into(HostTarget, PixelOptions),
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
        let wants_output = matches!(request, Request::Save(..) | Request::Stream(..));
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
        let wants_output = matches!(request, Request::Save(..) | Request::Stream(..));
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
        let wants_output = matches!(request, Request::Save(..) | Request::Stream(..));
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
    format: &str,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyOutput> {
    let kwargs = Kwargs(kwargs);
    save_format(receiver, path, kwargs.format(format)?, kwargs.operation()?)
}

#[pyfunction(name="_encode",signature=(receiver,format,**kwargs))]
pub(crate) fn encode<'py>(
    receiver: &Bound<'py, PyAny>,
    format: &str,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<Bound<'py, PyBytes>> {
    let kwargs = Kwargs(kwargs);
    let (Response::Bytes(bytes), _) = dispatch(
        receiver,
        Request::Encode(kwargs.format(format)?),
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
    format: &str,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<PyOutput> {
    let kwargs = Kwargs(kwargs);
    let format = kwargs.format(format)?;
    let writer = PyWriter::new(writer)?;
    dispatch(
        receiver,
        Request::Stream(writer, format),
        kwargs.operation()?,
    )
    .map(output)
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
    module.add_function(wrap_pyfunction!(save_with, module)?)?;
    module.add_function(wrap_pyfunction!(encode, module)?)?;
    module.add_function(wrap_pyfunction!(write_to, module)?)?;
    module.add_function(wrap_pyfunction!(pixels, module)?)?;
    module.add_function(wrap_pyfunction!(pixels_into, module)?)
}
