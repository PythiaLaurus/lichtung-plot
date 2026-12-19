//! Parse independent image delivery while the caller holds the GIL.
//! The owner supplies its own callback pins and operation scope.
use std::path::PathBuf;

use lichtung_plot::output::{ArchiveOptions, Format};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBytes, PyDict, PyString},
};

use super::Kwargs;

pub(super) fn archive(
    image: &str,
    options: Option<&Bound<'_, PyDict>>,
) -> PyResult<ArchiveOptions> {
    Ok(ArchiveOptions::images(Kwargs(options).format(image)?))
}

/// Split off only the ZIP selector; never change the caller's image options.
pub(super) fn zip(options: Option<&Bound<'_, PyDict>>) -> PyResult<ArchiveOptions> {
    let Some(options) = options else {
        return archive("png", None);
    };
    let Some(image) = options.get_item("image")? else {
        return archive("png", Some(options));
    };
    let image = image.extract::<String>()?;
    let remaining = options.copy()?;
    remaining.del_item("image")?;
    archive(&image, Some(&remaining))
}

/// Materialize at most one excess item before releasing the GIL. Leave
/// suffix completion, parent resolution and alias checks to the installer.
pub(super) fn sequence(
    paths: &Bound<'_, PyAny>,
    count: usize,
    format: &str,
    options: Option<&Bound<'_, PyDict>>,
) -> PyResult<(Vec<PathBuf>, Format)> {
    let format = Kwargs(options).format(format)?;
    if paths.is_instance_of::<PyString>() || paths.is_instance_of::<PyBytes>() {
        return Err(PyTypeError::new_err(
            "expected an iterable of paths, not one path",
        ));
    }
    let mut targets = Vec::with_capacity(count);
    for item in paths.try_iter()?.take(count.saturating_add(1)) {
        let item = item?;
        if targets.len() == count {
            return Err(crate::data_error(format!(
                "expected {count} output paths, got more"
            )));
        }
        targets.push(item.extract::<PathBuf>()?);
    }
    if targets.len() != count {
        return Err(crate::data_error(format!(
            "expected {count} output paths, got {}",
            targets.len()
        )));
    }
    Ok((targets, format))
}
