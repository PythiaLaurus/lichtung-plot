//! Pixel storage uses the Python memoryview protocol on the supported abi3
//! floor. No borrowed raw address escapes a synchronous publication.

use std::io;

use lichtung_plot::{
    output::{PixelBuffer, PixelFormat, PixelTarget, RowOrder},
    Error, Result,
};
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    sync::PyOnceLock,
    types::{PyBytes, PyMemoryView, PySlice},
};

pub(crate) fn owned_bytes<'py>(py: Python<'py>, bytes: &[u8]) -> PyResult<Bound<'py, PyBytes>> {
    PyBytes::new_with(py, bytes.len(), |target| {
        target.copy_from_slice(bytes);
        Ok(())
    })
}

#[pyclass(
    frozen,
    name = "PixelBuffer",
    module = "lichtung_plot.output",
    skip_from_py_object
)]
pub(crate) struct PyPixelBuffer {
    pub(crate) native: PixelBuffer,
    bytes: PyOnceLock<Py<PyBytes>>,
}

impl PyPixelBuffer {
    pub(crate) fn new(native: PixelBuffer) -> Self {
        Self {
            native,
            bytes: PyOnceLock::new(),
        }
    }
}

#[pymethods]
impl PyPixelBuffer {
    #[getter]
    fn width(&self) -> u32 {
        self.native.width()
    }
    #[getter]
    fn height(&self) -> u32 {
        self.native.height()
    }
    #[getter]
    fn stride(&self) -> usize {
        self.native.stride()
    }
    #[getter]
    fn pixel_format(&self) -> &'static str {
        self.native.pixel_format().name()
    }
    #[getter]
    fn row_order(&self) -> &'static str {
        self.native.row_order().name()
    }
    #[getter]
    fn color_space(&self) -> &'static str {
        self.native.color_space()
    }
    #[getter]
    fn dpi(&self) -> Option<f64> {
        self.native.dpi()
    }

    #[getter]
    fn view<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        // CPython 3.10's stable ABI cannot export our native allocation as a
        // custom multidimensional Py_buffer. One owned bytes copy can support
        // all subsequent read-only shaped views and outlive this wrapper.
        let bytes = self.bytes.get_or_try_init(py, || {
            owned_bytes(py, self.native.as_bytes()).map(Bound::unbind)
        })?;
        let view = PyMemoryView::from(bytes.bind(py).as_any())?;
        view.call_method1(
            "cast",
            (
                "B",
                (
                    self.native.height(),
                    self.native.width(),
                    self.native.pixel_format().channels(),
                ),
            ),
        )
    }
}

enum Storage {
    Flat { stride: usize, reverse: bool },
    Shaped { channels: usize, rank: usize },
}

/// A writable memoryview and its admitted, nonoverlapping logical rows.
pub(crate) struct HostTarget {
    view: Py<PyAny>,
    storage: Storage,
    width: u32,
    height: u32,
    format: PixelFormat,
    order: RowOrder,
}

impl HostTarget {
    #[expect(
        clippy::too_many_lines,
        reason = "one buffer admission validates flat storage and shaped row protocols before any write"
    )]
    pub(crate) fn new(
        destination: &Bound<'_, PyAny>,
        width: Option<u32>,
        height: Option<u32>,
        stride: Option<isize>,
        format: PixelFormat,
        order: RowOrder,
    ) -> PyResult<Self> {
        let view = PyMemoryView::from(destination)?;
        if view.getattr("readonly")?.extract::<bool>()? {
            return Err(PyTypeError::new_err("pixel target is read-only"));
        }
        if view.getattr("format")?.extract::<String>()? != "B"
            || view.getattr("itemsize")?.extract::<usize>()? != 1
        {
            return Err(PyTypeError::new_err(
                "pixel target requires unsigned byte samples",
            ));
        }
        let suboffsets = view.getattr("suboffsets")?.extract::<Vec<isize>>()?;
        if suboffsets.iter().any(|offset| *offset >= 0) {
            return Err(PyValueError::new_err(
                "indirect pixel target buffers are not supported",
            ));
        }
        let shape = view.getattr("shape")?.extract::<Vec<usize>>()?;
        let strides = view.getattr("strides")?.extract::<Vec<isize>>()?;
        let contiguous = view.getattr("c_contiguous")?.extract::<bool>()?;
        let channels = format.channels();
        let invalid = || {
            PyValueError::new_err(
                "pixel target shape or stride does not contain nonoverlapping active rows",
            )
        };
        let (width, height, storage, view) = if let [length] = shape.as_slice() {
            let (Some(width), Some(height)) = (width, height) else {
                return Err(PyTypeError::new_err(
                    "a one-dimensional pixel target requires width and height",
                ));
            };
            if !contiguous || strides != [1] || width == 0 || height == 0 {
                return Err(invalid());
            }
            let row = (width as usize).checked_mul(channels).ok_or_else(invalid)?;
            let stride = stride.unwrap_or(isize::try_from(row).map_err(|_| invalid())?);
            let pitch = stride.unsigned_abs();
            let end = pitch
                .checked_mul(height as usize - 1)
                .and_then(|offset| offset.checked_add(row));
            if pitch < row || end.is_none_or(|end| end > *length) {
                return Err(invalid());
            }
            (
                width,
                height,
                Storage::Flat {
                    stride: pitch,
                    reverse: stride < 0,
                },
                view.into_any(),
            )
        } else {
            if stride.is_some() {
                return Err(PyTypeError::new_err(
                    "a shaped pixel target supplies its own stride",
                ));
            }
            let (rows, columns, rank) = match shape.as_slice() {
                [rows, columns, depth] if *depth == channels => (*rows, *columns, 3),
                [rows, row] if row.is_multiple_of(channels) => (*rows, *row / channels, 2),
                _ => return Err(invalid()),
            };
            let row = columns.checked_mul(channels).ok_or_else(invalid)?;
            if rows == 0
                || columns == 0
                || !match strides.as_slice() {
                    [pitch, pixel, channel] => {
                        *channel == 1
                            && usize::try_from(*pixel).ok() == Some(channels)
                            && pitch.unsigned_abs() >= row
                    }
                    [pitch, byte] => *byte == 1 && pitch.unsigned_abs() >= row,
                    _ => false,
                }
            {
                return Err(invalid());
            }
            let columns = u32::try_from(columns).map_err(|_| invalid())?;
            let rows = u32::try_from(rows).map_err(|_| invalid())?;
            if width.is_some_and(|width| width != columns)
                || height.is_some_and(|height| height != rows)
            {
                return Err(invalid());
            }
            if contiguous {
                let flat = view.call_method1("cast", ("B",))?;
                (
                    columns,
                    rows,
                    Storage::Flat {
                        stride: row,
                        reverse: false,
                    },
                    flat,
                )
            } else {
                (
                    columns,
                    rows,
                    Storage::Shaped { channels, rank },
                    view.into_any(),
                )
            }
        };
        Ok(Self {
            view: view.unbind(),
            storage,
            width,
            height,
            format,
            order,
        })
    }

    fn write(&self, row: u32, samples: &[u8], attempted: &mut bool) -> Result<()> {
        Python::attach(|py| -> PyResult<()> {
            let view = self.view.bind(py);
            match self.storage {
                Storage::Flat { stride, reverse } => {
                    let row = if reverse { self.height - 1 - row } else { row };
                    let start = usize::try_from(row).expect("row index") * stride;
                    let stop = start + samples.len();
                    let range = PySlice::new(
                        py,
                        isize::try_from(start).expect("admitted buffer index"),
                        isize::try_from(stop).expect("admitted buffer index"),
                        1,
                    );
                    let bytes = owned_bytes(py, samples)?;
                    *attempted = true;
                    view.set_item(range, bytes)?;
                }
                Storage::Shaped { channels, rank } => {
                    // Memoryview multidimensional subviews cannot in general
                    // be cast to a contiguous row on the abi3 floor. Write
                    // the actual logical sample positions without touching
                    // row padding or a neighboring subview.
                    for (index, &sample) in samples.iter().enumerate() {
                        *attempted = true;
                        if rank == 2 {
                            view.set_item((row, index), sample)?;
                        } else {
                            view.set_item((row, index / channels, index % channels), sample)?;
                        }
                    }
                }
            }
            Ok(())
        })
        .map_err(|error| Error::Io(io::Error::other(error)))
    }

    pub(crate) fn with_target<T>(&self, f: impl FnOnce(PixelTarget<'_>) -> Result<T>) -> Result<T> {
        let mut writer =
            |row, bytes: &[u8], attempted: &mut bool| self.write(row, bytes, attempted);
        f(PixelTarget::host_rows(
            self.width,
            self.height,
            self.format,
            self.order,
            &mut writer,
        )?)
    }
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPixelBuffer>()
}
