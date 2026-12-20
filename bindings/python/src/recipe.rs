//! Python handles for the core's versioned native declaration documents.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lichtung_plot::{
    data::{BindingSelector, BindingSlice, ExactInteger, PanelDraw, PanelRole, RawKey},
    recipe::{
        BindingInfo, BindingRequirement, BindingSource, Bindings, LayoutTarget, OutputDeclaration,
        Recipe, RecipeFigure, RecipeWarning, RunAction, RunOptions, RunResult,
    },
};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyDict, PyList, PySlice, PyString, PyTuple},
};

use crate::{
    callbacks,
    input::recipe::{Failures, PythonBinding},
    operation::{self, PyCancelToken},
    values::{
        data::{capture_key, exact_integer, source::PyBindingSelector},
        units::{PyEquivalency, PyUnit, PyUnitTarget},
        PyTheme,
    },
};

#[pyclass(
    name = "BindingSource",
    module = "lichtung_plot.recipe",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
struct PyBindingSource {
    native: BindingSource,
}
#[pymethods]
impl PyBindingSource {
    #[getter]
    fn path(&self) -> Option<PathBuf> {
        self.native.path().map(std::path::Path::to_owned)
    }
    #[getter]
    fn binding(&self) -> Option<&str> {
        self.native.reference().map(|(name, _)| name)
    }
    #[getter]
    fn selector(&self) -> Option<PyBindingSelector> {
        self.native
            .reference()
            .map(|(_, selector)| PyBindingSelector {
                native: selector.clone(),
            })
    }
}

#[pyclass(
    name = "BindingRequirement",
    module = "lichtung_plot.recipe",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
struct PyBindingRequirement {
    native: BindingRequirement,
}
#[pymethods]
impl PyBindingRequirement {
    #[getter]
    fn source_unit(&self) -> Option<PyUnit> {
        self.native.source_unit().map(Into::into)
    }

    #[getter]
    fn target_unit(&self) -> Option<PyUnitTarget> {
        self.native.target_unit().map(Into::into)
    }

    #[getter]
    fn equivalency(&self) -> Option<PyEquivalency> {
        self.native.equivalency().map(PyEquivalency)
    }

    #[getter]
    fn observed_unit(&self) -> Option<PyUnit> {
        self.native.observed_unit().map(Into::into)
    }

    #[getter]
    fn observed_column_units(&self) -> Vec<(PyBindingSelector, PyUnit)> {
        self.native
            .observed_column_units()
            .iter()
            .map(|(selector, unit)| {
                (
                    PyBindingSelector {
                        native: selector.clone(),
                    },
                    unit.into(),
                )
            })
            .collect()
    }

    #[getter]
    fn temporal_type(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        crate::values::data::access::axis_type(py, self.native.temporal_type())
    }

    #[getter]
    fn cf_reference(&self) -> Option<crate::values::data::PyCfTimeReference> {
        self.native
            .cf_reference()
            .cloned()
            .map(crate::values::data::PyCfTimeReference)
    }
    #[getter]
    fn role(&self) -> &str {
        self.native.role()
    }
    #[getter]
    fn selector(&self) -> PyBindingSelector {
        PyBindingSelector {
            native: self.native.selector().clone(),
        }
    }
    #[getter]
    fn binding_path(&self) -> Vec<&str> {
        self.native.binding_path().collect()
    }
    #[getter]
    fn selectors(&self) -> Vec<PyBindingSelector> {
        self.native
            .selectors()
            .cloned()
            .map(|native| PyBindingSelector { native })
            .collect()
    }
    #[getter]
    fn value_type(&self) -> PyResult<&'static str> {
        use lichtung_plot::recipe::BindingValueType::{
            Asset, Boolean, Category, CellValue, ColumnIndex, EstimateStatus, FacetCells,
            FormulaBox, Frozen, Key, Native, Numeric, NumericVariables, Path2D, RaincloudGeometry,
            RecordId, Rgba8, SignificanceMarks, SignificanceTargets, TableColumn, TableColumns,
            TableRows, TextValues,
        };
        Ok(match self.native.value_type() {
            Numeric => "numeric",
            Category => "category",
            TextValues => "text_values",
            TableRows => "table_rows",
            TableColumns => "table_columns",
            TableColumn => "table_column",
            CellValue => "cell_value",
            Key => "key",
            ColumnIndex => "column_index",
            SignificanceTargets => "significance_targets",
            SignificanceMarks => "significance_marks",
            FacetCells => "facet_cells",
            Boolean => "boolean",
            RecordId => "record_id",
            EstimateStatus => "estimate_status",
            NumericVariables => "numeric_variables",
            Rgba8 => "rgba8",
            Asset => "asset",
            FormulaBox => "formula_box",
            RaincloudGeometry => "raincloud_geometry",
            Path2D => "path2d",
            Frozen => "frozen",
            Native => "native",
            other => {
                return Err(PyTypeError::new_err(format!(
                    "unsupported recipe binding requirement: {other:?}"
                )))
            }
        })
    }
    #[getter]
    fn shape(&self) -> Vec<String> {
        self.native.shape().to_vec()
    }
}

#[pyclass(
    name = "BindingInfo",
    module = "lichtung_plot.recipe",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
struct PyBindingInfo {
    native: BindingInfo,
}
#[pymethods]
impl PyBindingInfo {
    #[getter]
    fn name(&self) -> &str {
        self.native.name()
    }
    #[getter]
    fn source(&self) -> Option<PyBindingSource> {
        self.native
            .source()
            .cloned()
            .map(|native| PyBindingSource { native })
    }
    #[getter]
    fn requirements(&self) -> Vec<PyBindingRequirement> {
        self.native
            .requirements()
            .iter()
            .cloned()
            .map(|native| PyBindingRequirement { native })
            .collect()
    }
}

#[pyclass(
    name = "RecipeIssue",
    module = "lichtung_plot.recipe",
    frozen,
    skip_from_py_object
)]
#[derive(Clone)]
struct PyRecipeIssue {
    native: RecipeWarning,
}
#[pymethods]
impl PyRecipeIssue {
    #[getter]
    fn field(&self) -> &str {
        self.native.field()
    }
    #[getter]
    fn binding(&self) -> &str {
        self.native.binding()
    }
    #[getter]
    fn reason(&self) -> &str {
        self.native.reason()
    }
}

/// Identify the native occurrence measured by a layout request.
#[pyclass(
    name = "LayoutTarget",
    module = "lichtung_plot.recipe",
    frozen,
    skip_from_py_object
)]
struct PyLayoutTarget(LayoutTarget);
#[pymethods]
impl PyLayoutTarget {
    /// Select a frame by exact name or zero-based position.
    #[staticmethod]
    fn frame(selector: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self(LayoutTarget::frame(
            crate::owner::publication::page_selector(selector)?,
        )))
    }

    /// Select a zero-based page position or the literal name of a page.
    #[staticmethod]
    fn page(selector: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self(LayoutTarget::page(
            crate::owner::publication::page_selector(selector)?,
        )))
    }
}

fn publication_declaration(
    py: Python<'_>,
    action: RunAction,
    path: PathBuf,
    device: Option<&str>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<OutputDeclaration> {
    use crate::owner::publication;
    use lichtung_plot::output::{Format, FrameFormat};
    if action == RunAction::Animation {
        let name = match device {
            Some(name) => name,
            None => FrameFormat::from_path(&path)
                .map_err(crate::native_error)?
                .suffix()
                .trim_start_matches('.'),
        };
        return Ok(OutputDeclaration::animation(
            path,
            publication::declared_frame_format(py, name, kwargs)?,
        ));
    }
    if action == RunAction::Pages
        && device.map_or_else(
            || {
                path.file_name().is_some_and(|name| {
                    name.as_encoded_bytes()
                        .to_ascii_lowercase()
                        .ends_with(b".zip")
                })
            },
            |name| name == "zip",
        )
    {
        if kwargs.is_some_and(|fields| fields.contains("cancel").unwrap_or(false)) {
            return Err(PyTypeError::new_err("cancel is not a declaration option"));
        }
        return Ok(OutputDeclaration::archive(
            path,
            publication::declared_archive(kwargs)?,
        ));
    }
    let name = match device {
        Some(name) => name,
        None => Format::from_path(&path)
            .map_err(crate::native_error)?
            .name(),
    };
    let format = publication::declared_format(name, kwargs)?;
    Ok(if action == RunAction::Pages {
        OutputDeclaration::pages(path, format)
    } else {
        OutputDeclaration::image(path, format)
    })
}

#[pyclass(name = "Recipe", module = "lichtung_plot.recipe", skip_from_py_object)]
#[derive(Clone)]
pub(crate) struct PyRecipe {
    pub(crate) native: Recipe,
}

/// Immutable draw snapshot: no Python callable, reader or live Recipe handle.
#[pyclass(name = "_PanelRecipe", frozen, skip_from_py_object)]
pub(crate) struct PyPanelRecipe {
    pub(crate) draw: PanelDraw,
}

#[pymethods]
impl PyPanelRecipe {
    #[new]
    fn new(recipe: &PyRecipe, bindings: Vec<(String, String)>) -> PyResult<Self> {
        let mut draw = PanelDraw::recipe(&recipe.native);
        for (name, role) in bindings {
            let role = match role.as_str() {
                "x" => PanelRole::X,
                "y" => PanelRole::Y,
                "value" => PanelRole::Value,
                "data" => PanelRole::Data,
                _ => return Err(PyTypeError::new_err("expected PanelRole")),
            };
            draw = draw.bind(name, role).map_err(crate::native_error)?;
        }
        draw.acquisition_requirements()
            .map_err(crate::native_error)?;
        Ok(Self { draw })
    }
}

impl PyRecipe {
    pub(crate) fn extracted(py: Python<'_>, native: Recipe) -> PyResult<Self> {
        if !native.warnings().is_empty() {
            let message = native
                .warnings()
                .iter()
                .map(|warning| format!("{} — {}", warning.field(), warning.reason()))
                .collect::<Vec<_>>()
                .join("\n");
            py.import("warnings")?.call_method1(
                "warn",
                (
                    format!("Exported recipe contains unresolved fields:\n{message}"),
                    py.import("lichtung_plot.recipe")?
                        .getattr("RecipeWarning")?,
                ),
            )?;
        }
        Ok(Self { native })
    }
}

pub(crate) fn canvas_scope(scope: &str) -> PyResult<lichtung_plot::recipe::CanvasRecipeScope> {
    use lichtung_plot::recipe::CanvasRecipeScope;
    match scope {
        "full" => Ok(CanvasRecipeScope::Full),
        "style" => Ok(CanvasRecipeScope::Style),
        "layout" => Ok(CanvasRecipeScope::Layout),
        _ => Err(crate::data_error(format!(
            "unknown Canvas recipe scope {scope:?}"
        ))),
    }
}

pub(crate) fn plot_scope(scope: &str) -> PyResult<lichtung_plot::recipe::PlotRecipeScope> {
    use lichtung_plot::recipe::PlotRecipeScope;
    match scope {
        "full" => Ok(PlotRecipeScope::Full),
        "style" => Ok(PlotRecipeScope::Style),
        _ => Err(crate::data_error(format!(
            "unknown Plot recipe scope {scope:?}"
        ))),
    }
}

pub(crate) enum StyleArgument {
    Recipe(Box<Recipe>),
    Path(PathBuf),
}

impl StyleArgument {
    pub(crate) fn parse(value: &Bound<'_, PyAny>) -> PyResult<Self> {
        if let Ok(recipe) = value.extract::<PyRef<'_, PyRecipe>>() {
            return Ok(Self::Recipe(Box::new(recipe.native.clone())));
        }
        value.extract::<PathBuf>().map(Self::Path)
    }

    pub(crate) fn source(&self) -> lichtung_plot::recipe::StyleSource<'_> {
        match self {
            Self::Recipe(recipe) => recipe.as_ref().into(),
            Self::Path(path) => path.into(),
        }
    }
}

#[pymethods]
impl PyRecipe {
    /// The machine-readable schema of the current native declaration grammar.
    #[staticmethod]
    fn schema() -> String {
        Recipe::schema()
    }

    /// Generate commented TOML for one native task and its actual input mode.
    #[staticmethod]
    #[pyo3(signature=(task,*,input_mode=None))]
    fn template(task: &str, input_mode: Option<&str>) -> PyResult<String> {
        let result = match input_mode {
            Some(mode) => Recipe::template_for(task, mode),
            None => Recipe::template(task),
        };
        result.map_err(crate::native_error)
    }

    #[staticmethod]
    fn template_tasks() -> Vec<String> {
        Recipe::template_tasks()
    }

    #[staticmethod]
    fn template_modes(task: &str) -> PyResult<Vec<&'static str>> {
        Recipe::template_modes(task).map_err(crate::native_error)
    }
    /// Read a real local TOML declaration file.
    #[staticmethod]
    #[pyo3(signature=(path,*,cancel=None))]
    fn read(path: &Bound<'_, PyAny>, cancel: Option<PyRef<'_, PyCancelToken>>) -> PyResult<Self> {
        let native_path = path.extract::<PathBuf>()?;
        callbacks::with_operation(
            path.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| Recipe::read_with_operation(native_path, operation),
        )
        .map(|native| Self { native })
    }

    fn theme(&self) -> PyResult<PyTheme> {
        self.native
            .theme()
            .map(|native| PyTheme { native })
            .map_err(crate::native_error)
    }

    #[pyo3(signature=(*,bindings=None,action=None,layout_target=None,output=None,cancel=None))]
    fn run(
        slf: &Bound<'_, Self>,
        bindings: Option<&Bound<'_, PyAny>>,
        action: Option<&str>,
        layout_target: Option<PyRef<'_, PyLayoutTarget>>,
        output: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Py<PyAny>> {
        let action = action
            .map(str::parse::<RunAction>)
            .transpose()
            .map_err(crate::native_error)?;
        let target = layout_target.map(|v| v.0.clone());
        let output = output
            .map(pyo3::types::PyAnyMethods::extract::<PathBuf>)
            .transpose()?;
        let (result, retained) = evaluate(
            slf,
            bindings,
            RetainMode::BaseOutput,
            operation::options(cancel),
            move |recipe, bindings, operation| {
                let mut options = RunOptions::default().bindings(bindings);
                if let Some(action) = action {
                    options = options.action(action);
                }
                if let Some(target) = target {
                    options = options.layout_target(target);
                }
                if let Some(output) = output {
                    options = options.output(output);
                }
                recipe.run_with_operation(options, operation)
            },
        )?;
        match result {
            RunResult::Written => Ok(slf.py().None()),
            RunResult::Image(native) => {
                let roots = callbacks::retain_frozen_projection_roots(
                    slf.py(),
                    retained.base_proj,
                    &native,
                )?;
                Ok(
                    Py::new(slf.py(), crate::output::PyOutput::with_roots(native, roots))?
                        .into_any(),
                )
            }
            RunResult::Layout(native) => Ok(Py::new(
                slf.py(),
                crate::values::layout_report::PyLayoutReport { native },
            )?
            .into_any()),
            _ => Err(crate::data_error("unsupported recipe execution result")),
        }
    }

    #[pyo3(signature=(*,action,output=None,device=None,layout_target=None,**kwargs))]
    fn set_output<'py>(
        slf: &Bound<'py, Self>,
        action: &str,
        output: Option<&Bound<'_, PyAny>>,
        device: Option<&str>,
        layout_target: Option<PyRef<'_, PyLayoutTarget>>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Bound<'py, Self>> {
        let action = action.parse::<RunAction>().map_err(crate::native_error)?;
        let path = output
            .map(pyo3::types::PyAnyMethods::extract::<PathBuf>)
            .transpose()?;
        let declaration = match action {
            RunAction::Animation | RunAction::Pages | RunAction::Image => {
                if layout_target.is_some() {
                    return Err(PyTypeError::new_err(
                        "layout_target requires the layout action",
                    ));
                }
                let path = path.ok_or_else(|| {
                    crate::data_error("publication requires an output destination")
                })?;
                publication_declaration(slf.py(), action, path, device, kwargs)?
            }
            RunAction::Layout => {
                if device.is_some() || kwargs.is_some_and(|kwargs| !kwargs.is_empty()) {
                    return Err(PyTypeError::new_err(
                        "layout does not accept image device options",
                    ));
                }
                if let Some(target) = layout_target {
                    OutputDeclaration::layout_at(path, target.0.clone())
                } else {
                    OutputDeclaration::layout(path)
                }
            }
            _ => return Err(crate::data_error("unsupported recipe execution action")),
        };
        slf.try_borrow_mut()?
            .native
            .set_output(declaration)
            .map_err(crate::native_error)?;
        Ok(slf.clone())
    }

    #[pyo3(signature=(*,owner=None,cancel=None))]
    fn style(
        slf: &Bound<'_, Self>,
        owner: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Self> {
        let owner = owner
            .map(crate::values::data::access::panel_selector)
            .transpose()?;
        let recipe = slf.try_borrow()?.native.clone();
        let native = callbacks::with_operation(
            slf.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |options| {
                if let Some(owner) = owner {
                    recipe.style_in_with_operation(owner, options)
                } else {
                    recipe.style_with_operation(options)
                }
            },
        )?;
        Ok(Self { native })
    }

    #[pyo3(signature=(bindings=None,*,cancel=None))]
    fn build(
        slf: &Bound<'_, Self>,
        bindings: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Py<PyAny>> {
        enum Rebuilt {
            Figure(Box<RecipeFigure>),
            Pages(lichtung_plot::output::Pages),
            Frames(lichtung_plot::animation::Frames),
            Composition(lichtung_plot::composition::CompositionPlan),
        }
        let mode = if slf.try_borrow()?.native.is_pages_document()
            || slf.try_borrow()?.native.is_frames_document()
        {
            RetainMode::Collection
        } else if slf.try_borrow()?.native.is_composition_document() {
            RetainMode::Plan
        } else {
            RetainMode::Figure
        };
        let (built, mut retained) = evaluate(
            slf,
            bindings,
            mode,
            operation::options(cancel),
            |recipe, bindings, operation| {
                if recipe.is_pages_document() || recipe.is_frames_document() {
                    match recipe.build_document_with_operation(bindings, operation)? {
                        lichtung_plot::recipe::RecipeDocument::Frames(frames) => {
                            Ok(Rebuilt::Frames(frames))
                        }
                        lichtung_plot::recipe::RecipeDocument::Pages(pages) => {
                            Ok(Rebuilt::Pages(pages))
                        }
                        _ => Err(lichtung_plot::Error::Data(
                            "expected a collection document".into(),
                        )),
                    }
                } else if recipe.is_composition_document() {
                    recipe
                        .composition_with_operation(bindings, operation)
                        .map(Rebuilt::Composition)
                } else {
                    recipe
                        .build_with_operation(bindings, operation)
                        .map(Box::new)
                        .map(Rebuilt::Figure)
                }
            },
        )?;
        let py = slf.py();
        let figure = match built {
            Rebuilt::Figure(figure) => *figure,
            Rebuilt::Frames(frames) => {
                ensure_slots(&mut retained.item_roots, frames.len())?;
                let frames = crate::owner::publication::PyFrames::from_recipe(
                    py,
                    frames,
                    retained.item_roots,
                )?;
                return Ok(Py::new(py, frames)?.into_any());
            }
            Rebuilt::Pages(pages) => {
                ensure_slots(&mut retained.item_roots, pages.snapshots().len())?;
                let book =
                    crate::owner::publication::PyPages::from_recipe(pages, retained.item_roots);
                return Ok(Py::new(py, book)?.into_any());
            }
            Rebuilt::Composition(plan) => {
                return Ok(Py::new(py, retained.into_plan(py, plan)?)?.into_any());
            }
        };
        restore_figure(py, figure, retained)
    }

    #[pyo3(signature=(bindings=None,*,cancel=None))]
    fn composition(
        slf: &Bound<'_, Self>,
        bindings: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<crate::owner::composition::PyCompositionPlan> {
        let (native, retained) = evaluate(
            slf,
            bindings,
            RetainMode::Plan,
            operation::options(cancel),
            |recipe, bindings, options| recipe.composition_with_operation(bindings, options),
        )?;
        retained.into_plan(slf.py(), native)
    }

    #[pyo3(signature=(bindings=None,*,cancel=None))]
    fn placements(
        slf: &Bound<'_, Self>,
        bindings: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<Vec<crate::owner::composition::PyPlacement>> {
        let (native, mut retained) = evaluate(
            slf,
            bindings,
            RetainMode::Placements,
            operation::options(cancel),
            |recipe, bindings, options| recipe.placements_with_operation(bindings, options),
        )?;
        let py = slf.py();
        let mut placement_roots = std::mem::take(&mut retained.placement_roots);
        if !retained.supplier_roots.is_empty() {
            for (index, placement) in native.iter().enumerate() {
                let mut supplier_roots = Vec::new();
                select_own_supplier_roots(py, &retained, placement, &mut supplier_roots)?;
                let mut projection_roots = Vec::new();
                select_content_supplier_roots(py, &retained, placement, &mut projection_roots)?;
                if supplier_roots.is_empty() && projection_roots.is_empty() {
                    continue;
                }
                ensure_slots(&mut placement_roots, index + 1)?;
                append_owned_roots(&mut placement_roots[index].projection, projection_roots)?;
                append_owned_roots(&mut placement_roots[index].supplier, supplier_roots)?;
            }
            retained.supplier_roots.clear();
        }
        Ok(native
            .into_iter()
            .enumerate()
            .map(|(index, placement)| {
                let pins = placement_roots
                    .get_mut(index)
                    .map(std::mem::take)
                    .unwrap_or_default();
                crate::owner::composition::PyPlacement::from_recipe(
                    placement,
                    pins.roots,
                    pins.projection,
                    pins.supplier,
                )
            })
            .collect())
    }

    #[pyo3(signature=(bindings=None,*,cancel=None))]
    fn check(
        slf: &Bound<'_, Self>,
        bindings: Option<&Bound<'_, PyAny>>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        evaluate(
            slf,
            bindings,
            RetainMode::None,
            operation::options(cancel),
            |recipe, bindings, operation| recipe.check_with_operation(bindings, operation),
        )
        .map(|((), _)| ())
    }

    #[pyo3(signature=(path,*,cancel=None))]
    fn write(
        slf: &Bound<'_, Self>,
        path: &Bound<'_, PyAny>,
        cancel: Option<PyRef<'_, PyCancelToken>>,
    ) -> PyResult<()> {
        let path = path.extract::<PathBuf>()?;
        let native = slf.borrow().native.clone();
        callbacks::with_operation(
            slf.py(),
            Vec::new(),
            None,
            operation::options(cancel),
            move |operation| native.write_with_operation(path, operation),
        )
    }

    fn bindings(&self) -> Vec<PyBindingInfo> {
        self.native
            .bindings()
            .iter()
            .cloned()
            .map(|native| PyBindingInfo { native })
            .collect()
    }

    fn warnings(&self) -> Vec<PyRecipeIssue> {
        self.native
            .warnings()
            .iter()
            .cloned()
            .map(|native| PyRecipeIssue { native })
            .collect()
    }

    fn rename_binding<'py>(
        slf: &Bound<'py, Self>,
        old: &str,
        new: &str,
    ) -> PyResult<Bound<'py, Self>> {
        slf.borrow_mut()
            .native
            .rename_binding(old, new)
            .map_err(crate::native_error)?;
        Ok(slf.clone())
    }

    #[pyo3(signature=(role,selector=None,*,key=None,keys=None,index=None,indices=None,all=false,numeric_only=false))]
    #[expect(
        clippy::too_many_arguments,
        reason = "the mutually exclusive original selector forms are explicit"
    )]
    fn set_selector<'py>(
        slf: &Bound<'py, Self>,
        role: &str,
        selector: Option<&Bound<'_, PyAny>>,
        key: Option<&Bound<'_, PyAny>>,
        keys: Option<&Bound<'_, PyAny>>,
        index: Option<isize>,
        indices: Option<&Bound<'_, PyAny>>,
        all: bool,
        numeric_only: bool,
    ) -> PyResult<Bound<'py, Self>> {
        let selection = selection(selector, key, keys, index, indices, all, numeric_only)?;
        slf.borrow_mut()
            .native
            .set_selector(role, selection)
            .map_err(crate::native_error)?;
        Ok(slf.clone())
    }

    #[pyo3(signature=(name,path=None,*,binding=None,key=None,keys=None,index=None,indices=None,format=None,delimiter=None,encoding=None,has_header=None,schema=None,null_values=None,key_map=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "the actual local source declaration and reader options"
    )]
    fn set_binding_source<'py>(
        slf: &Bound<'py, Self>,
        name: &str,
        path: Option<&Bound<'_, PyAny>>,
        binding: Option<String>,
        key: Option<&Bound<'_, PyAny>>,
        keys: Option<&Bound<'_, PyAny>>,
        index: Option<isize>,
        indices: Option<&Bound<'_, PyAny>>,
        format: Option<String>,
        delimiter: Option<String>,
        encoding: Option<String>,
        has_header: Option<bool>,
        schema: Option<&Bound<'_, PyDict>>,
        null_values: Option<&Bound<'_, PyAny>>,
        key_map: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Bound<'py, Self>> {
        let selection = selection(None, key, keys, index, indices, false, false)?;
        let source = source(
            path,
            binding,
            selection,
            format,
            delimiter,
            encoding,
            has_header,
            schema,
            null_values,
            key_map,
        )?;
        slf.borrow_mut()
            .native
            .set_binding_source(name, source)
            .map_err(crate::native_error)?;
        Ok(slf.clone())
    }

    #[pyo3(signature=(name,path=None,*,binding=None,key=None,keys=None,index=None,indices=None,format=None,delimiter=None,encoding=None,has_header=None,schema=None,null_values=None,key_map=None))]
    #[expect(
        clippy::too_many_arguments,
        reason = "the same complete declaration as set_binding_source"
    )]
    fn add_binding<'py>(
        slf: &Bound<'py, Self>,
        name: &str,
        path: Option<&Bound<'_, PyAny>>,
        binding: Option<String>,
        key: Option<&Bound<'_, PyAny>>,
        keys: Option<&Bound<'_, PyAny>>,
        index: Option<isize>,
        indices: Option<&Bound<'_, PyAny>>,
        format: Option<String>,
        delimiter: Option<String>,
        encoding: Option<String>,
        has_header: Option<bool>,
        schema: Option<&Bound<'_, PyDict>>,
        null_values: Option<&Bound<'_, PyAny>>,
        key_map: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Bound<'py, Self>> {
        let selection = selection(None, key, keys, index, indices, false, false)?;
        let source = source(
            path,
            binding,
            selection,
            format,
            delimiter,
            encoding,
            has_header,
            schema,
            null_values,
            key_map,
        )?;
        slf.borrow_mut()
            .native
            .add_binding(name, source)
            .map_err(crate::native_error)?;
        Ok(slf.clone())
    }
}

#[derive(Clone, Copy)]
enum RetainMode {
    None,
    BaseOutput,
    Collection,
    Figure,
    Plan,
    Placements,
}

#[derive(Default)]
struct PlacementRootRetention {
    roots: callbacks::CallbackRoots,
    projection: callbacks::CallbackRoots,
    supplier: callbacks::CallbackRoots,
}

pub(crate) fn restore_figure(
    py: Python<'_>,
    figure: RecipeFigure,
    mut retained: RetainedRoots,
) -> PyResult<Py<PyAny>> {
    match figure {
        RecipeFigure::Theme(theme) => Ok(Py::new(py, PyTheme { native: *theme })?.into_any()),
        RecipeFigure::Canvas(canvas) => crate::owner::PyCanvasOwner::from_recipe(
            py,
            canvas,
            std::mem::take(&mut retained.plan_roots),
            std::mem::take(&mut retained.base_proj),
            &retained,
        ),
        RecipeFigure::Faceted(faceted) => {
            crate::owner::PyFacetedOwner::from_recipe(py, faceted, &retained)
        }
        figure => crate::owner::PyPlotOwner::from_recipe(py, figure, &retained),
    }
}

#[derive(Default)]
pub(crate) struct RetainedRoots {
    fixed_roots: callbacks::CallbackRoots,
    fixed_cache: callbacks::ProjectionRootCache,
    plan_roots: callbacks::CallbackRoots,
    base_proj: callbacks::CallbackRoots,
    supplier_roots: callbacks::CallbackRoots,
    supplier_cache: callbacks::ProjectionRootCache,
    placement_roots: Vec<PlacementRootRetention>,
    item_roots: Vec<callbacks::CallbackRoots>,
}

impl RetainedRoots {
    pub(crate) fn for_occurrence(
        py: Python<'_>,
        roots: callbacks::CallbackRoots,
    ) -> PyResult<Self> {
        Ok(Self {
            fixed_roots: callbacks::clone_roots(py, &roots)?,
            supplier_roots: roots,
            ..Self::default()
        })
    }

    pub(crate) fn has_component_roots(&self) -> bool {
        !self.supplier_roots.is_empty() || !self.fixed_roots.is_empty()
    }

    pub(crate) fn fixed(
        &self,
        py: Python<'_>,
        output: &lichtung_plot::Output,
    ) -> PyResult<callbacks::CallbackRoots> {
        self.fixed_cache
            .retain(py, &self.fixed_roots, output.projection_transform_ids())
    }

    pub(crate) fn placement(
        &self,
        py: Python<'_>,
        placement: &lichtung_plot::composition::Placement,
    ) -> PyResult<crate::owner::PlacementRoots> {
        let mut supplier = Vec::new();
        let mut projection = Vec::new();
        if !self.supplier_roots.is_empty() {
            select_own_supplier_roots(py, self, placement, &mut supplier)?;
            select_content_supplier_roots(py, self, placement, &mut projection)?;
        }
        Ok(crate::owner::PlacementRoots::new(
            Vec::new(),
            projection,
            supplier,
        ))
    }

    fn into_plan(
        mut self,
        py: Python<'_>,
        plan: lichtung_plot::composition::CompositionPlan,
    ) -> PyResult<crate::owner::composition::PyCompositionPlan> {
        if !self.supplier_roots.is_empty() {
            let mut selected = Vec::new();
            for placement in plan.placement_declarations().map_err(crate::native_error)? {
                select_own_supplier_roots(py, &self, placement, &mut selected)?;
                select_content_supplier_roots(py, &self, placement, &mut selected)?;
            }
            append_owned_roots(&mut self.plan_roots, selected)?;
        }
        Ok(crate::owner::composition::PyCompositionPlan::from_recipe(
            plan,
            self.plan_roots,
            self.base_proj,
        ))
    }

    fn select_supplier_roots<'a>(
        &self,
        py: Python<'_>,
        wanted: impl IntoIterator<Item = &'a lichtung_plot::coordinates::ProjectionTransformId>,
    ) -> PyResult<callbacks::CallbackRoots> {
        self.supplier_cache.retain(py, &self.supplier_roots, wanted)
    }
}

fn is_base_projection_role(req: &BindingRequirement) -> bool {
    let role = req.role();
    role == "base.frozen"
        || role == "base.native"
        || (req.value_type() == lichtung_plot::recipe::BindingValueType::Native
            && (role.starts_with("base.canvas.panels[") || role.starts_with("canvas.panels[")))
}

fn is_external_supplier_role(req: &BindingRequirement) -> bool {
    req.value_type() == lichtung_plot::recipe::BindingValueType::Frozen
        && (req.role() == "projection_from.frozen"
            || req.role().ends_with(".projection_from.frozen"))
}

fn placement_role_index(role: &str) -> Option<usize> {
    role.strip_prefix("placements[")?
        .split(']')
        .next()?
        .parse::<usize>()
        .ok()
}

fn extend_cloned_roots(
    py: Python<'_>,
    target: &mut callbacks::CallbackRoots,
    source: &callbacks::CallbackRoots,
) -> PyResult<()> {
    append_owned_roots(target, callbacks::clone_roots(py, source)?)
}

fn append_owned_roots(
    target: &mut callbacks::CallbackRoots,
    mut incoming: callbacks::CallbackRoots,
) -> PyResult<()> {
    target
        .try_reserve(incoming.len())
        .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
    target.append(&mut incoming);
    Ok(())
}

fn ensure_slots<T: Default>(slots: &mut Vec<T>, needed: usize) -> PyResult<()> {
    if slots.len() < needed {
        slots
            .try_reserve(needed - slots.len())
            .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
        slots.resize_with(needed, Default::default);
    }
    Ok(())
}

fn select_own_supplier_roots(
    py: Python<'_>,
    retained: &RetainedRoots,
    placement: &lichtung_plot::composition::Placement,
    target: &mut callbacks::CallbackRoots,
) -> PyResult<()> {
    let wanted = placement
        .external_projection_transform_ids()
        .map_err(crate::native_error)?;
    if wanted.is_empty() {
        return Ok(());
    }
    let selected = retained.select_supplier_roots(py, wanted.iter())?;
    append_owned_roots(target, selected)
}

fn select_content_supplier_roots(
    py: Python<'_>,
    retained: &RetainedRoots,
    placement: &lichtung_plot::composition::Placement,
    target: &mut callbacks::CallbackRoots,
) -> PyResult<()> {
    let content = placement
        .content_placements()
        .map_err(crate::native_error)?;
    for inner in content {
        select_own_supplier_roots(py, retained, inner, target)?;
    }
    Ok(())
}

/// Resolve selected named content members without invoking source protocols.
///
/// The native binding treats Python sequences as column/table inputs, not as
/// indexed content snapshots, so only dictionary-key selections correspond to
/// real frozen/native content selections here.
fn resolve_binding_member<'py>(
    value: &Bound<'py, PyAny>,
    req: &BindingRequirement,
) -> Option<Bound<'py, PyAny>> {
    let mut current = value.clone();
    for selector in req.selectors() {
        match selector {
            BindingSelector::Whole => {}
            BindingSelector::Key(target) => {
                let dict = current.cast::<PyDict>().ok()?;
                let mut found = None;
                for (k, v) in dict.iter() {
                    if capture_key(&k).is_ok_and(|key| key == *target) {
                        found = Some(v);
                        break;
                    }
                }
                current = found?;
            }
            _ => return None,
        }
    }
    Some(current)
}

// Expanded definitions retain occurrence paths. Store each supplier once
// per occurrence so replacing one occurrence can release its last callback.
fn retain_item_pins(
    py: Python<'_>,
    groups: &mut Vec<callbacks::CallbackRoots>,
    non_proj: &callbacks::CallbackRoots,
    proj: &callbacks::CallbackRoots,
    reqs: &[BindingRequirement],
) -> PyResult<()> {
    let indices = reqs
        .iter()
        .filter_map(|req| {
            req.role()
                .strip_prefix("pages.items[")
                .or_else(|| req.role().strip_prefix("frames.items["))?
                .split_once(']')?
                .0
                .parse::<usize>()
                .ok()
        })
        .collect::<std::collections::BTreeSet<_>>();
    for index in indices {
        let needed = index
            .checked_add(1)
            .ok_or_else(|| crate::data_error("page index exceeds storage"))?;
        ensure_slots(groups, needed)?;
        extend_cloned_roots(py, &mut groups[index], non_proj)?;
        extend_cloned_roots(py, &mut groups[index], proj)?;
    }
    Ok(())
}

fn retain_for_requirement(
    py: Python<'_>,
    mode: RetainMode,
    retained: &mut RetainedRoots,
    non_proj: &callbacks::CallbackRoots,
    proj: &callbacks::CallbackRoots,
    reqs: &[BindingRequirement],
) -> PyResult<()> {
    if reqs.is_empty() {
        return Ok(());
    }
    match mode {
        RetainMode::None => {}
        RetainMode::Collection => {
            retain_item_pins(py, &mut retained.item_roots, non_proj, proj, reqs)?;
        }
        RetainMode::BaseOutput => {
            if reqs.iter().any(is_base_projection_role) {
                extend_cloned_roots(py, &mut retained.base_proj, proj)?;
            }
        }
        RetainMode::Figure | RetainMode::Plan => {
            let fixed = |req: &BindingRequirement| {
                matches!(mode, RetainMode::Figure)
                    && req.value_type() == lichtung_plot::recipe::BindingValueType::Frozen
                    && req
                        .role()
                        .strip_suffix("].frozen")
                        .and_then(|owner| owner.rsplit_once(".components["))
                        .is_some_and(|(_, index)| index.parse::<usize>().is_ok())
            };
            if reqs.iter().any(fixed) {
                extend_cloned_roots(py, &mut retained.fixed_roots, proj)?;
            }
            extend_cloned_roots(py, &mut retained.plan_roots, non_proj)?;
            let has_base = reqs.iter().any(is_base_projection_role);
            let has_supplier = reqs.iter().any(is_external_supplier_role);
            let has_other = reqs.iter().any(|req| {
                !is_base_projection_role(req) && !is_external_supplier_role(req) && !fixed(req)
            });
            if has_base {
                extend_cloned_roots(py, &mut retained.base_proj, proj)?;
            }
            if has_other {
                extend_cloned_roots(py, &mut retained.plan_roots, proj)?;
            }
            if has_supplier {
                extend_cloned_roots(py, &mut retained.supplier_roots, proj)?;
            }
        }
        RetainMode::Placements => {
            let mut indices = Vec::new();
            indices
                .try_reserve(reqs.len())
                .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
            indices.extend(
                reqs.iter()
                    .filter_map(|req| placement_role_index(req.role())),
            );
            indices.sort_unstable();
            indices.dedup();
            if let Some(&last) = indices.last() {
                let needed = last.checked_add(1).ok_or_else(|| {
                    pyo3::exceptions::PyMemoryError::new_err(
                        "callback root slot index overflows storage",
                    )
                })?;
                ensure_slots(&mut retained.placement_roots, needed)?;
                for index in indices {
                    extend_cloned_roots(py, &mut retained.placement_roots[index].roots, non_proj)?;
                }
            }
            let mut projection_indices = Vec::new();
            projection_indices
                .try_reserve(reqs.len())
                .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
            if reqs.iter().any(is_external_supplier_role) {
                extend_cloned_roots(py, &mut retained.supplier_roots, proj)?;
            }
            for req in reqs {
                if is_external_supplier_role(req) || is_base_projection_role(req) {
                    continue;
                }
                if let Some(index) = placement_role_index(req.role()) {
                    projection_indices.push(index);
                }
            }
            projection_indices.sort_unstable();
            projection_indices.dedup();
            if let Some(&last) = projection_indices.last() {
                let needed = last.checked_add(1).ok_or_else(|| {
                    pyo3::exceptions::PyMemoryError::new_err(
                        "callback root slot index overflows storage",
                    )
                })?;
                ensure_slots(&mut retained.placement_roots, needed)?;
                for index in projection_indices {
                    extend_cloned_roots(py, &mut retained.placement_roots[index].projection, proj)?;
                }
            }
        }
    }
    Ok(())
}

fn collect_recipe_pins(
    py: Python<'_>,
    native: &Recipe,
    sources: &[(String, Py<PyAny>)],
    mode: RetainMode,
) -> PyResult<(callbacks::CallbackRoots, RetainedRoots)> {
    use lichtung_plot::recipe::BindingValueType;
    let mut by_name = std::collections::HashMap::new();
    by_name
        .try_reserve(native.bindings().len())
        .map_err(|error| pyo3::exceptions::PyMemoryError::new_err(error.to_string()))?;
    for info in native.bindings() {
        by_name.insert(info.name(), info);
    }
    let mut pins = Vec::new();
    let mut retained = RetainedRoots::default();
    for (name, value) in sources {
        let bound = value.bind(py);
        let (non_proj, proj) = crate::owner::composition::recipe_binding_split_pins(bound)?;
        let info = by_name.get(name.as_str()).copied();
        if !non_proj.is_empty() || !proj.is_empty() {
            if let Some(info) = info {
                retain_for_requirement(
                    py,
                    mode,
                    &mut retained,
                    &non_proj,
                    &proj,
                    info.requirements(),
                )?;
            }
            pins.extend(non_proj);
            pins.extend(proj);
        } else if let Some(info) = info {
            if bound.is_instance_of::<PyDict>() {
                for req in info.requirements() {
                    if !matches!(
                        req.value_type(),
                        BindingValueType::Frozen | BindingValueType::Native
                    ) {
                        continue;
                    }
                    let Some(member) = resolve_binding_member(bound, req) else {
                        continue;
                    };
                    let (m_non_proj, m_proj) =
                        crate::owner::composition::recipe_binding_split_pins(&member)?;
                    if !m_non_proj.is_empty() || !m_proj.is_empty() {
                        retain_for_requirement(
                            py,
                            mode,
                            &mut retained,
                            &m_non_proj,
                            &m_proj,
                            std::slice::from_ref(req),
                        )?;
                        pins.extend(m_non_proj);
                        pins.extend(m_proj);
                    }
                }
            }
        }
    }
    Ok((pins, retained))
}

fn evaluate<T: Send>(
    slf: &Bound<'_, PyRecipe>,
    bindings: Option<&Bound<'_, PyAny>>,
    mode: RetainMode,
    options: lichtung_plot::operation::OperationOptions,
    call: impl FnOnce(
            &Recipe,
            &Bindings<'_>,
            &lichtung_plot::operation::OperationOptions,
        ) -> lichtung_plot::Result<T>
        + Send,
) -> PyResult<(T, RetainedRoots)> {
    let native = slf.borrow().native.clone();
    let mut sources = Vec::new();
    let mut cells = Vec::new();
    let mut instants = Vec::new();
    if let Some(bindings) = bindings {
        for item in bindings.call_method0("items")?.try_iter()? {
            let item = item?.cast_into::<PyTuple>()?;
            if item.len() != 2 {
                return Err(PyTypeError::new_err(
                    "bindings must contain name/value pairs",
                ));
            }
            let name = item.get_item(0)?.extract::<String>()?;
            let value = item.get_item(1)?;
            // Pass native time columns directly to the core so a CF reference
            // survives replay alongside its already decoded instants.
            let instant = value
                .cast::<crate::values::data::PyTimeValues>()
                .ok()
                .map(|v| &v.get().native)
                .or_else(|| {
                    value
                        .cast::<crate::values::data::access::PyAxisValues>()
                        .ok()?
                        .get()
                        .native
                        .get_instant()
                });
            if let Some(times) = instant {
                instants.push((name, times.clone()));
                continue;
            }
            // A Cell can also supply native composition content. Only a
            // scalar edit adopts its value without importing presentation.
            if let Ok(cell) = value.cast::<crate::values::table::PyCell>() {
                if native.bindings().iter().any(|info| {
                    info.name() == name
                        && info.requirements().iter().any(|req| {
                            req.value_type() == lichtung_plot::recipe::BindingValueType::CellValue
                        })
                }) {
                    cells.push((name, cell.get().native.value().clone()));
                    continue;
                }
            }
            sources.push((name, value.unbind()));
        }
    }
    let (pins, retained) = collect_recipe_pins(slf.py(), &native, &sources, mode)?;
    let failures: Failures = Arc::new(Mutex::new(None));
    let errors = Arc::clone(&failures);
    let result = callbacks::with_operation(slf.py(), pins, None, options, move |operation| {
        let mut bindings = Bindings::new();
        for (name, value) in instants {
            bindings = bindings.bind(name, value)?;
        }
        for (name, value) in cells {
            bindings = bindings.bind(name, value)?;
        }
        for (name, value) in sources {
            bindings = bindings.bind(name, PythonBinding::new(value, failures.clone()))?;
        }
        call(&native, &bindings, operation)
    });
    let error = errors
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(error) = error {
        return Err(error);
    }
    Ok((result?, retained))
}

fn keys_from(value: &Bound<'_, PyAny>) -> PyResult<Vec<RawKey>> {
    if value.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err(
            "keys requires an ordered collection of complete keys",
        ));
    }
    value.try_iter()?.map(|item| capture_key(&item?)).collect()
}

fn positions(value: &Bound<'_, PyAny>) -> PyResult<BindingSelector> {
    if value.is_instance_of::<PySlice>() {
        let start = value.getattr("start")?.extract()?;
        let stop = value.getattr("stop")?.extract()?;
        let stride = value.getattr("step")?;
        let stride = if stride.is_none() {
            ExactInteger::from(1)
        } else {
            exact_integer(&stride)?
        };
        BindingSlice::new(start, stop, stride)
            .map(BindingSelector::Slice)
            .map_err(crate::native_error)
    } else if let Ok(value) = value.cast::<PyDict>() {
        for key in value.keys().iter() {
            if !matches!(key.extract::<String>()?.as_str(), "start" | "stop" | "step") {
                return Err(PyTypeError::new_err("unknown slice field"));
            }
        }
        let start = value
            .get_item("start")?
            .map(|value| value.extract())
            .transpose()?;
        let stop = value
            .get_item("stop")?
            .map(|value| value.extract())
            .transpose()?;
        let stride = value
            .get_item("step")?
            .map(|value| exact_integer(&value))
            .transpose()?
            .unwrap_or_else(|| 1.into());
        BindingSlice::new(start, stop, stride)
            .map(BindingSelector::Slice)
            .map_err(crate::native_error)
    } else {
        value.extract::<Vec<isize>>().map(BindingSelector::Indices)
    }
}

fn direct_selector(value: &Bound<'_, PyAny>) -> PyResult<BindingSelector> {
    if let Ok(selector) = value.extract::<PyRef<'_, PyBindingSelector>>() {
        return Ok(selector.native.clone());
    }
    if value.is_instance_of::<PyString>() {
        return Ok(BindingSelector::Key(capture_key(value)?));
    }
    if value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>() {
        return keys_from(value).map(BindingSelector::Keys);
    }
    if value.is_instance_of::<PySlice>() {
        return positions(value);
    }
    if let Ok(dict) = value.cast::<PyDict>() {
        if dict.len() != 1 {
            return Err(PyTypeError::new_err(
                "selector requires exactly one selection rule",
            ));
        }
        let (key, value) = dict.iter().next().expect("one selector field");
        return match key.extract::<String>()?.as_str() {
            "key" => capture_key(&value).map(BindingSelector::Key),
            "keys" => keys_from(&value).map(BindingSelector::Keys),
            "index" => value.extract::<isize>().map(BindingSelector::Index),
            "indices" => positions(&value),
            "all" if value.extract::<bool>()? => Ok(BindingSelector::All),
            "numeric_only" if value.extract::<bool>()? => Ok(BindingSelector::NumericOnly),
            _ => Err(PyTypeError::new_err("unknown selection rule")),
        };
    }
    Err(PyTypeError::new_err(
        "supply a string, ordered key collection, or explicit key/index selector",
    ))
}

fn selection(
    selector: Option<&Bound<'_, PyAny>>,
    key: Option<&Bound<'_, PyAny>>,
    keys: Option<&Bound<'_, PyAny>>,
    index: Option<isize>,
    indices: Option<&Bound<'_, PyAny>>,
    all: bool,
    numeric_only: bool,
) -> PyResult<BindingSelector> {
    let supplied = [
        selector.is_some(),
        key.is_some(),
        keys.is_some(),
        index.is_some(),
        indices.is_some(),
        all,
        numeric_only,
    ];
    if supplied.iter().filter(|&&value| value).count() > 1 {
        return Err(PyTypeError::new_err(
            "selection rules are mutually exclusive",
        ));
    }
    if let Some(value) = selector {
        return direct_selector(value);
    }
    if let Some(value) = key {
        return capture_key(value).map(BindingSelector::Key);
    }
    if let Some(value) = keys {
        return keys_from(value).map(BindingSelector::Keys);
    }
    if let Some(value) = index {
        return Ok(BindingSelector::Index(value));
    }
    if let Some(value) = indices {
        return positions(value);
    }
    if all {
        return Ok(BindingSelector::All);
    }
    if numeric_only {
        return Ok(BindingSelector::NumericOnly);
    }
    Ok(BindingSelector::Whole)
}

#[expect(
    clippy::too_many_arguments,
    reason = "complete local source options are shared by both declaration edits"
)]
fn source(
    path: Option<&Bound<'_, PyAny>>,
    binding: Option<String>,
    selection: BindingSelector,
    format: Option<String>,
    delimiter: Option<String>,
    encoding: Option<String>,
    has_header: Option<bool>,
    schema: Option<&Bound<'_, PyDict>>,
    null_values: Option<&Bound<'_, PyAny>>,
    key_map: Option<&Bound<'_, PyDict>>,
) -> PyResult<Option<BindingSource>> {
    let reading_options = format.is_some()
        || delimiter.is_some()
        || encoding.is_some()
        || has_header.is_some()
        || schema.is_some()
        || null_values.is_some()
        || key_map.is_some();
    if let Some(binding) = binding {
        if path.is_some() || reading_options {
            return Err(PyTypeError::new_err(
                "binding reference cannot include file options",
            ));
        }
        return Ok(Some(BindingSource::binding(binding).selector(selection)));
    }
    if selection != BindingSelector::Whole {
        return Err(PyTypeError::new_err(
            "source selection requires an actual binding reference",
        ));
    }
    let Some(path) = path else {
        if reading_options {
            return Err(PyTypeError::new_err("reading options require a local path"));
        }
        return Ok(None);
    };
    let mut source = BindingSource::file(path.extract::<PathBuf>()?);
    if let Some(value) = format {
        source = source.format(value);
    }
    if let Some(value) = delimiter {
        source = source.delimiter(value);
    }
    if let Some(value) = encoding {
        source = source.encoding(value);
    }
    if let Some(value) = has_header {
        source = source.has_header(value);
    }
    if let Some(values) = schema {
        let entries = values
            .iter()
            .map(|(key, value)| Ok((key.extract::<String>()?, value.extract::<String>()?)))
            .collect::<PyResult<Vec<_>>>()?;
        source = source.schema(entries);
    }
    if let Some(values) = null_values {
        if let Ok(values) = values.cast::<PyDict>() {
            let entries = values
                .iter()
                .map(|(key, value)| Ok((key.extract::<String>()?, value.extract::<Vec<String>>()?)))
                .collect::<PyResult<Vec<_>>>()?;
            source = source.field_null_values(entries);
        } else {
            source = source.null_values(values.extract::<Vec<String>>()?);
        }
    }
    if let Some(values) = key_map {
        let entries = values
            .iter()
            .map(|(key, value)| Ok((capture_key(&key)?, direct_selector(&value)?)))
            .collect::<PyResult<Vec<_>>>()?;
        source = source.key_map(entries);
    }
    Ok(Some(source))
}

pub(crate) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLayoutTarget>()?;
    module.add_class::<PyRecipe>()?;
    module.add_class::<PyPanelRecipe>()?;
    module.add_class::<PyBindingInfo>()?;
    module.add_class::<PyBindingRequirement>()?;
    module.add_class::<PyBindingSource>()?;
    module.add_class::<PyRecipeIssue>()
}
