//! Bind a draw to one input snapshot. The native function retains a weak
//! callable only; the editing owner keeps its table and factories separately
//! from the callbacks actually used by the generated scientific declarations.

use super::{
    callbacks, input, values, Arc, CallbackRoots, CallbackSlot, Faceted, FacetedPanelRoots,
    HashMap, NativePlot, PanelPath, Plot, PyFacetedOwner, PyRuntimeError, PyTheme, PyValueError,
};
use crate::callbacks::CallbackHolder;
use lichtung_plot::{
    self as core,
    data::{FacetProjection, PanelData, PanelDraw, PanelInputs, PanelRole},
    layout::{FacetMapMode, FacetMarginMode, FacetSpec, FacetVars},
    CategoryValues,
};
use pyo3::{exceptions::PyMemoryError, prelude::*, types::PyTuple, PyTraverseError, PyVisit};

type Holder = Py<CallbackHolder>;

#[derive(Default)]
pub(super) struct Roots {
    inputs: input::InputRoots,
    default: Option<Holder>,
    pub(super) panels: HashMap<PanelPath, Member>,
}

#[derive(Default)]
pub(super) struct Member {
    primary: Option<Holder>,
    overlays: Vec<(Vec<usize>, Holder)>,
}

impl Roots {
    pub(super) fn copy(&self, py: Python<'_>) -> PyResult<Self> {
        let mut panels = HashMap::new();
        panels
            .try_reserve(self.panels.len())
            .map_err(|e| memory(&e))?;
        for (path, member) in &self.panels {
            panels.insert(
                path.clone(),
                Member {
                    primary: member.primary.as_ref().map(|h| h.clone_ref(py)),
                    overlays: member
                        .overlays
                        .iter()
                        .map(|(s, h)| (s.clone(), h.clone_ref(py)))
                        .collect(),
                },
            );
        }
        Ok(Self {
            inputs: self.inputs.clone_ref(py),
            default: self.default.as_ref().map(|h| h.clone_ref(py)),
            panels,
        })
    }

    pub(super) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.inputs.traverse(visit)?;
        visit.call(&self.default)?;
        for member in self.panels.values() {
            visit.call(&member.primary)?;
            for (_, holder) in &member.overlays {
                visit.call(holder)?;
            }
        }
        Ok(())
    }

    pub(super) fn retire(
        &mut self,
        path: &PanelPath,
        active: &[usize],
        retired: &mut Vec<CallbackRoots>,
    ) {
        if let Some(member) = self.panels.get_mut(path) {
            for (_, h) in member
                .overlays
                .extract_if(.., |(slots, _)| !slots.iter().any(|s| active.contains(s)))
            {
                retired.push(vec![h]);
            }
        }
    }
}

fn memory(error: &std::collections::TryReserveError) -> PyErr {
    PyMemoryError::new_err(error.to_string())
}

pub(crate) struct DrawnPanel {
    path: PanelPath,
    snapshot: FacetedPanelRoots,
    overlay: bool,
    factory: Option<Holder>,
}

impl DrawnPanel {
    pub(in crate::owner) fn into_region(
        self,
    ) -> (
        PanelPath,
        crate::owner::PlotRoots,
        input::InputRoots,
        Option<Holder>,
    ) {
        (
            self.path,
            self.snapshot.roots,
            self.snapshot.inputs,
            self.factory,
        )
    }

    pub(crate) fn call(
        py: Python<'_>,
        f: &Bound<'_, PyAny>,
        panel: &PanelData,
        overlay: bool,
        factory: Holder,
    ) -> PyResult<(Plot, Self)> {
        let data = values::data::PyPanelData {
            native: panel.clone(),
        };
        let value = f.call1((Py::new(py, data)?,))?;
        let class = py.import("lichtung_plot._owners")?.getattr("Plot")?;
        if !value.is_instance(&class)? {
            return Err(pyo3::exceptions::PyTypeError::new_err(format!(
                "draw at {:?} must return a Plot",
                panel.path()
            )));
        }
        let owner = value.getattr("_owner")?.cast_into::<super::PyPlotOwner>()?;
        let (native, roots, inputs) = owner.try_borrow()?.faceted_snapshot(py)?;
        Ok((
            all_families!(erase_panel_plot, native.as_ref()),
            Self {
                path: panel.path().clone(),
                snapshot: FacetedPanelRoots { roots, inputs },
                overlay,
                factory: Some(factory),
            },
        ))
    }
}

// Install the snapshots only after all draws have succeeded. A manual
// primary survives a row rebind, but its data-driven overlay slots change.
fn install(
    py: Python<'_>,
    owner: &mut PyFacetedOwner,
    native: &Faceted,
    events: Vec<DrawnPanel>,
    rebind: bool,
) -> PyResult<()> {
    let mapping = owner.mapping.as_mut().expect("mapped owner");
    let mut grouped: HashMap<PanelPath, Vec<DrawnPanel>> = HashMap::new();
    grouped.try_reserve(events.len()).map_err(|e| memory(&e))?;
    for event in events {
        let entries = grouped.entry(event.path.clone()).or_default();
        entries.try_reserve(1).map_err(|e| memory(&e))?;
        entries.push(event);
    }
    if rebind {
        // Native primaries produce no callback event. They can still own
        // Python edits, or have a mix of native and Python overlays.
        for path in owner.panels.keys() {
            grouped.entry(path.clone()).or_default();
        }
    }
    owner
        .panels
        .try_reserve(grouped.len())
        .map_err(|e| memory(&e))?;
    mapping
        .panels
        .try_reserve(grouped.len())
        .map_err(|e| memory(&e))?;
    for (path, events) in grouped {
        let member = mapping.panels.entry(path.clone()).or_default();
        let panel = owner.panels.entry(path.clone()).or_default();
        let mut events = events.into_iter().peekable();
        // Use the native declaration as the authority for which groups
        // produce Python events. A restored recipe owns no Python holders.
        if rebind {
            if native
                .mapped_primary_draw(&path)
                .map_err(crate::native_error)?
                .is_none()
            {
                let old = owner.native.as_deref().expect("rebind has an old root");
                for (_, slots) in old
                    .mapped_overlay_draws(&path)
                    .map_err(crate::native_error)?
                {
                    panel.roots.root.remove_layers(slots);
                }
            } else {
                *panel = FacetedPanelRoots::default();
            }
            member.overlays.clear();
        }
        if events.peek().is_some_and(|e| !e.overlay) {
            let primary = events.next().expect("primary event");
            *panel = primary.snapshot;
            member.primary = primary.factory;
            member.overlays.clear();
        }
        if events.len() == 0 {
            continue;
        }
        let active = if rebind {
            let slots = native
                .get_panel(&path)
                .map_err(crate::native_error)?
                .active_added_layer_slots();
            Some(slots.into_iter().collect::<std::collections::HashSet<_>>())
        } else {
            None
        };
        let groups = native
            .mapped_overlay_draws(&path)
            .map_err(crate::native_error)?
            .rev()
            .filter(|(draw, _)| draw.get_recipe().is_none())
            .take(events.len())
            .collect::<Vec<_>>();
        if groups.len() != events.len() {
            return Err(crate::data_error("missing mapped overlay"));
        }
        member
            .overlays
            .try_reserve(events.len())
            .map_err(|e| memory(&e))?;
        for (event, (_, slots)) in events.zip(groups.into_iter().rev()) {
            let slots = slots
                .iter()
                .copied()
                .filter(|s| active.as_ref().is_none_or(|a| a.contains(s)))
                .collect::<Vec<_>>();
            if slots.is_empty() {
                continue;
            }
            let pins = event.snapshot.roots.pins(py)?;
            for &id in &slots {
                let slot = CallbackSlot::LayerExtra(id);
                panel.roots.prepare_slot(&slot, &pins)?;
                panel
                    .roots
                    .replace(slot, callbacks::clone_roots(py, &pins)?);
            }
            member
                .overlays
                .push((slots, event.factory.expect("Python overlay")));
        }
    }
    Ok(())
}

// Defer option binding until the receiving owner's snapshot is fixed.
// The resolver runs once per edit, never once per group or during rendering.
pub(in crate::owner) struct Declaration<'py> {
    callable: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    recipe: Option<PanelDraw>,
    constructor: bool,
}

impl<'py> Declaration<'py> {
    pub(in crate::owner) fn resolve(request: &Bound<'py, PyAny>) -> PyResult<Self> {
        let (callable, fields, constructor) =
            request
                .call0()?
                .extract::<(Bound<'py, PyAny>, Bound<'py, PyAny>, bool)>()?;
        let recipe = callable
            .cast::<crate::recipe::PyPanelRecipe>()
            .ok()
            .map(|recipe| recipe.get().draw.clone());
        Ok(Self {
            callable,
            fields,
            recipe,
            constructor,
        })
    }

    pub(in crate::owner) fn regional(
        mut self,
        roots: &input::InputRoots,
        parent: &PanelInputs,
    ) -> PyResult<(input::InputRoots, PanelDraw, Option<Holder>)> {
        let (roots, inputs) =
            input::panel::fields(roots, &self.fields, self.recipe.as_mut(), Some(parent))?;
        let (draw, pin) = self.bind(inputs, Some(parent), false)?;
        Ok((roots, draw, pin))
    }

    fn bind(
        self,
        inputs: PanelInputs,
        parent: Option<&PanelInputs>,
        overlay: bool,
    ) -> PyResult<(PanelDraw, Option<Holder>)> {
        let (draw, pin) = if let Some(recipe) = self.recipe {
            (recipe, None)
        } else if self.constructor {
            (constructor_draw(&self.callable, &inputs, parent)?, None)
        } else {
            let (draw, pin) = callbacks::panel_function(&self.callable, overlay)?;
            (draw, Some(pin))
        };
        Ok((inputs.attach_to(draw).map_err(crate::native_error)?, pin))
    }
}

// Bind the actual native signature against the full captured fields once.
// Its recipe runs with each panel's real projection and owns no Python code.
fn constructor_draw(
    f: &Bound<'_, PyAny>,
    inputs: &PanelInputs,
    parent: Option<&PanelInputs>,
) -> PyResult<PanelDraw> {
    let py = f.py();
    let data = values::data::PyPanelData {
        native: inputs
            .constructor_data(parent)
            .map_err(crate::native_error)?,
    };
    let value = f.call1((Py::new(py, data)?,))?;
    let owner = value.getattr("_owner")?.cast_into::<super::PyPlotOwner>()?;
    let (native, _pins) = owner.try_borrow()?.snapshot(py)?;
    // A derived panel inherits the root's actual theme. Only a Plot
    // returned by a user factory has its own construction context.
    let plot = all_families!(erase_panel_plot, native.as_ref()).default_theme(None);
    let recipe = plot.get_recipe().map_err(crate::native_error)?;
    let mut draw = PanelDraw::recipe(&recipe);
    for binding in recipe.bindings() {
        draw = draw
            .bind(binding.name(), PanelRole::Data)
            .map_err(crate::native_error)?;
    }
    Ok(draw)
}

fn build(
    rows: Vec<CategoryValues>,
    columns: Vec<CategoryValues>,
    inputs: PanelInputs,
    draw: PanelDraw,
) -> core::Result<Faceted> {
    // Single and nested sides are different authoring types; each takes
    // the same native partition and projection path.
    macro_rules! axis {
        ($values:expr, $name:ident => $body:expr) => {
            if $values.len() == 1 {
                let $name = $values.into_iter().next().expect("one field");
                $body
            } else {
                let $name = FacetVars::nested($values)?;
                $body
            }
        };
    }
    match (rows.is_empty(), columns.is_empty()) {
        (true, true) => Err(core::Error::Data("facet_map requires row or column".into())),
        (false, true) => axis!(rows, r => Plot::facet_map(FacetSpec::row(r), inputs, draw)),
        (true, false) => axis!(columns, c => Plot::facet_map(FacetSpec::column(c), inputs, draw)),
        (false, false) => {
            axis!(rows, r => axis!(columns, c => Plot::facet_map(FacetSpec::grid(r,c)?, inputs, draw)))
        }
    }
}

pub(super) fn create(
    data: &Bound<'_, PyAny>,
    rows: &Bound<'_, PyTuple>,
    columns: &Bound<'_, PyTuple>,
    request: &Bound<'_, PyAny>,
) -> PyResult<PyFacetedOwner> {
    let py = data.py();
    let theme = PyTheme::capture_default(py)?;
    let mut decl = Declaration::resolve(request)?;
    let input::panel::Captured {
        roots,
        len,
        rows,
        columns,
        inputs,
    } = input::panel::capture(data, rows, columns, &decl.fields, decl.recipe.as_mut())?;
    let draw = decl.bind(inputs, None, false)?;
    generate(py, roots, theme, draw, move |draw| {
        build(rows, columns, PanelInputs::observations(len), draw)
    })
}

pub(in crate::owner) fn from_rows(
    projection: FacetProjection,
    roots: &input::InputRoots,
    request: &Bound<'_, PyAny>,
) -> PyResult<PyFacetedOwner> {
    let py = request.py();
    let theme = PyTheme::capture_default(py)?;
    let mut decl = Declaration::resolve(request)?;
    let (roots, inputs) = input::panel::fields(
        roots,
        &decl.fields,
        decl.recipe.as_mut(),
        Some(projection.inputs()),
    )?;
    let draw = decl.bind(inputs, Some(projection.inputs()), false)?;
    generate(py, roots, theme, draw, move |draw| projection.draw(draw))
}

fn generate(
    py: Python<'_>,
    roots: input::InputRoots,
    theme: Option<core::Theme>,
    (draw, default): (PanelDraw, Option<Holder>),
    build: impl FnOnce(PanelDraw) -> core::Result<Faceted> + Send,
) -> PyResult<PyFacetedOwner> {
    let (native, events) = callbacks::draw_batch(
        py,
        default.iter().map(|pin| pin.clone_ref(py)).collect(),
        move || build(draw),
    )?;
    let mut owner = PyFacetedOwner {
        native: None,
        panels: HashMap::new(),
        axis_overrides: HashMap::new(),
        mapping: Some(Roots {
            inputs: roots,
            default,
            panels: HashMap::new(),
        }),
    };
    install(py, &mut owner, &native, events, false)?;
    owner.native = Some(Arc::new(native.default_theme(theme)));
    Ok(owner)
}

fn edit(
    slf: &Bound<'_, PyFacetedOwner>,
    rebind: bool,
    prepare: impl FnOnce(Faceted, &mut Roots) -> PyResult<(Faceted, Vec<DrawnPanel>)>,
) -> PyResult<()> {
    let mut staged = PyFacetedOwner::copy_impl(slf)?;
    let expected = staged.current_native()?;
    let mapping = staged.mapping.as_mut().ok_or_else(|| {
        crate::data_error(
            "this operation requires a data facet; facet_series panels have independent rows",
        )
    })?;
    let (native, events) = prepare(expected.as_ref().clone(), mapping)?;
    install(slf.py(), &mut staged, &native, events, rebind)?;
    staged.native = Some(Arc::new(native));
    {
        let mut owner = slf.try_borrow_mut()?;
        if !Arc::ptr_eq(&expected, &owner.current_native()?) {
            return Err(PyRuntimeError::new_err(
                "faceted changed during panel construction; the stale edit was not committed",
            ));
        }
        std::mem::swap(&mut *owner, &mut staged);
    }
    drop(staged);
    Ok(())
}

pub(super) fn source_rows(
    slf: &Bound<'_, PyFacetedOwner>,
    value: &Bound<'_, PyAny>,
) -> PyResult<()> {
    edit(slf, true, |native, mapping| {
        let (roots, ids) =
            input::panel::source_rows(&mapping.inputs, value, native.mapped_inputs())?;
        mapping.inputs = roots;
        callbacks::draw_batch(slf.py(), vec![], move || native.source_rows(ids))
    })
}

fn prepare_draw(
    mapping: &mut Roots,
    parent: Option<&PanelInputs>,
    request: &Bound<'_, PyAny>,
    overlay: bool,
) -> PyResult<(PanelDraw, Option<Holder>)> {
    let mut decl = Declaration::resolve(request)?;
    let (roots, inputs) =
        input::panel::fields(&mapping.inputs, &decl.fields, decl.recipe.as_mut(), parent)?;
    mapping.inputs = roots;
    decl.bind(inputs, parent, overlay)
}

pub(super) fn margins(
    slf: &Bound<'_, PyFacetedOwner>,
    over: &Bound<'_, PyAny>,
    mode: &str,
    request: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    edit(slf, false, |native, mapping| {
        let mode = match mode {
            "nested" => FacetMarginMode::Nested,
            "independent" => FacetMarginMode::Independent,
            _ => {
                return Err(PyValueError::new_err(
                    "margin mode must be 'nested' or 'independent'",
                ))
            }
        };
        let keys = over
            .try_iter()?
            .map(|key| values::data::capture_key(&key?))
            .collect::<PyResult<Vec<_>>>()?;
        if let Some(request) = request {
            let (draw, pin) = prepare_draw(mapping, native.mapped_inputs(), request, false)?;
            callbacks::draw_batch(slf.py(), pin.into_iter().collect(), move || {
                native.facet_margins_draw(keys, mode, draw)
            })
        } else {
            callbacks::draw_batch(
                slf.py(),
                mapping
                    .default
                    .iter()
                    .map(|pin| pin.clone_ref(slf.py()))
                    .collect(),
                move || native.facet_margins_with(keys, mode),
            )
        }
    })
}

pub(super) fn map(
    slf: &Bound<'_, PyFacetedOwner>,
    request: &Bound<'_, PyAny>,
    facet: Option<&Bound<'_, PyAny>>,
    target: Option<&Bound<'_, PyAny>>,
    mode: &str,
) -> PyResult<()> {
    edit(slf, false, |native, mapping| {
        let mode = match mode {
            "replace" => FacetMapMode::Replace,
            "overlay" => FacetMapMode::Overlay,
            _ => {
                return Err(PyValueError::new_err(
                    "draw mode must be 'replace' or 'overlay'",
                ))
            }
        };
        let target =
            values::object_model::extract_view_target_with_selection(facet, target, |selection| {
                native.select_panels(selection).map_err(crate::native_error)
            })?
            .ok_or_else(|| crate::data_error("map_facets requires facet= or target="))?;
        let (draw, pin) = prepare_draw(
            mapping,
            native.mapped_inputs(),
            request,
            mode == FacetMapMode::Overlay,
        )?;
        let paths = if pin.is_none() && mode == FacetMapMode::Replace {
            super::selected_panel_paths(&native, &target)?
        } else {
            Vec::new()
        };
        let (native, mut events) =
            callbacks::draw_batch(slf.py(), pin.into_iter().collect(), move || {
                native.map_facets(draw, target, mode)
            })?;
        events.extend(paths.into_iter().map(|path| DrawnPanel {
            path,
            snapshot: FacetedPanelRoots::default(),
            overlay: false,
            factory: None,
        }));
        Ok((native, events))
    })
}
