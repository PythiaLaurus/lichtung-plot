//! One transactional Matrix edit, including every constructor keyword.
mod roots;
pub(in crate::owner) use roots::MatrixRoots;

use std::sync::Arc;

use lichtung_plot::{
    data::PanelDrawKind,
    kind::{MappedMatrix, MatrixFamily},
    plots::{MatrixMark, MatrixRegion},
    Plot,
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyString, PyTuple},
};

use super::{
    native_snapshot,
    regions::{self, Channel},
    NativePlot, PyPlotOwner,
};
use crate::{
    callbacks,
    input::{self, Config},
    owner::{faceted::mapping::Declaration, DrawnPanel},
    values::data::capture_key,
};

type Batch = (Plot<MappedMatrix>, Vec<DrawnPanel>);

fn edit(
    slf: &Bound<'_, PyPlotOwner>,
    prepare: impl FnOnce(&NativePlot, &mut PyPlotOwner) -> PyResult<Batch>,
) -> PyResult<()> {
    let mut staged = PyPlotOwner::copy(slf)?;
    let baseline = native_snapshot(staged.native.as_ref())?;
    let (plot, events) = prepare(&baseline, &mut staged)?;
    staged
        .roots
        .install_matrix(slf.py(), &baseline, &plot, events)?;
    let config = input::defaults(Config::restored(plot)?, &staged.inputs, vec![]);
    staged.native = Some(Arc::new(NativePlot::MappedMatrix(config)));
    regions::commit_draw(slf, &baseline, staged)
}

fn region(target: &Bound<'_, PyAny>) -> PyResult<MatrixRegion> {
    if let Ok(keys) = target.cast::<PyTuple>() {
        let (x, y) = keys.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
        return Ok(MatrixRegion::Pair([capture_key(&x)?, capture_key(&y)?]));
    }
    match target.extract::<&str>()? {
        "diagonal" => Ok(MatrixRegion::Diagonal),
        "lower" => Ok(MatrixRegion::Lower),
        "upper" => Ok(MatrixRegion::Upper),
        "off_diagonal" => Ok(MatrixRegion::OffDiagonal),
        _ => Err(PyTypeError::new_err("unknown Matrix region")),
    }
}

fn mark<K: MatrixFamily>(
    staged: &mut PyPlotOwner,
    plot: &Plot<K>,
    target: &MatrixRegion,
    request: &Bound<'_, PyAny>,
) -> PyResult<MatrixMark> {
    if let Ok(name) = request.cast::<PyString>() {
        return match name.to_str()? {
            "blank" => Ok(MatrixMark::Blank),
            "pair" if matches!(target, MatrixRegion::Diagonal) => Ok(MatrixMark::Pair),
            _ => Err(PyTypeError::new_err(
                "expected a drawing, 'blank', or diagonal='pair'",
            )),
        };
    }
    let parent = plot.matrix_inputs(target).map_err(crate::native_error)?;
    let declaration = Declaration::resolve(request)?;
    let (inputs, bound) = declaration.regional(&staged.inputs, &parent)?;
    let (draw, holder, roots, child_inputs) = bound.into_region();
    staged.inputs = inputs;
    if draw.kind() == PanelDrawKind::Plot {
        staged
            .roots
            .matrix_draws
            .prototype(&draw, roots, child_inputs);
    } else if let Some(holder) = holder {
        staged.roots.matrix_draws.factory(&draw, holder);
    }
    Ok(MatrixMark::Draw(draw))
}

fn attach<K: MatrixFamily + Send>(
    staged: &mut PyPlotOwner,
    plot: Plot<K>,
    requests: &Bound<'_, PyTuple>,
) -> PyResult<Batch> {
    let mut marks = Vec::new();
    for item in requests.iter() {
        let (target, request) = item.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>)>()?;
        let target = region(&target)?;
        let mark = mark(staged, &plot, &target, &request)?;
        marks.push((target, mark));
    }
    callbacks::draw_batch(requests.py(), vec![], move || plot.matrix_marks(marks))
}

pub(super) fn mount(slf: &Bound<'_, PyPlotOwner>, requests: &Bound<'_, PyTuple>) -> PyResult<()> {
    edit(slf, |native, staged| match native {
        NativePlot::Matrix(c) => attach(staged, c.native.clone(), requests),
        NativePlot::MappedMatrix(c) => attach(staged, c.native.clone(), requests),
        _ => Err(PyTypeError::new_err("expected Matrix")),
    })
}

fn mapped(native: &NativePlot) -> PyResult<Plot<MappedMatrix>> {
    match native {
        NativePlot::MappedMatrix(c) => Ok(c.native.clone()),
        _ => Err(PyTypeError::new_err(
            "expected a Matrix with regional declarations",
        )),
    }
}

pub(super) fn clear(
    slf: &Bound<'_, PyPlotOwner>,
    x: &Bound<'_, PyAny>,
    y: &Bound<'_, PyAny>,
) -> PyResult<()> {
    edit(slf, |native, _| {
        let plot = mapped(native)?;
        let (x, y) = (capture_key(x)?, capture_key(y)?);
        callbacks::draw_batch(slf.py(), vec![], move || plot.clear_pair_mark(x, y))
    })
}

pub(super) fn corner(slf: &Bound<'_, PyPlotOwner>, enabled: bool) -> PyResult<()> {
    edit(slf, |native, _| {
        let plot = mapped(native)?;
        callbacks::draw_batch(slf.py(), vec![], move || plot.corner(enabled))
    })
}

pub(super) fn rebind(
    slf: &Bound<'_, PyPlotOwner>,
    value: &Bound<'_, PyAny>,
    role: Channel,
) -> PyResult<()> {
    edit(slf, |native, staged| {
        let plot = mapped(native)?;
        let channel = role.capture(staged, value)?;
        callbacks::draw_batch(slf.py(), vec![], move || match channel {
            regions::Binding::SourceRows(ids) => plot.source_rows(ids),
            regions::Binding::Hue(values) => plot.hue(values),
            regions::Binding::Group(values) => plot.group(values),
        })
    })
}
