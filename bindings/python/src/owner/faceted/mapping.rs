//! Bind a draw to one input snapshot. The native function retains a weak
//! callable only; the editing owner keeps its table and factories separately
//! from the callbacks actually used by the generated scientific declarations.

use std::collections::HashSet;

use super::{
    callbacks, input, values, Arc, CallbackRoots, CallbackSlot, Faceted, FacetedPanelRoots,
    HashMap, NativePlot, PanelPath, Plot, PlotRoots, PyFacetedOwner, PyRuntimeError, PyTheme,
    PyValueError,
};
use crate::callbacks::CallbackHolder;
use lichtung_plot::{
    self as core,
    data::{FacetProjection, IntoPanelDraw, PanelData, PanelDraw, PanelDrawKind, PanelInputs},
    elements::ViewTarget,
    layout::{FacetMapMode, FacetMarginMode, FacetSpec, FacetVars},
    CategoryValues,
};
use pyo3::{exceptions::PyMemoryError, prelude::*, types::PyTuple, PyTraverseError, PyVisit};

type Holder = Py<CallbackHolder>;

#[derive(Default)]
pub(super) struct Roots {
    inputs: input::InputRoots,
    default: Option<Holder>,
    default_plot: Option<FacetedPanelRoots>,
    pub(super) panels: HashMap<PanelPath, Member>,
}

#[derive(Default)]
pub(super) struct Member {
    primary: Option<Holder>,
    overlays: Vec<(Vec<usize>, Holder)>,
}

fn clone_panel_roots(py: Python<'_>, source: &FacetedPanelRoots) -> PyResult<FacetedPanelRoots> {
    let mut roots = PlotRoots::default();
    source.roots.clone_into(py, &mut roots)?;
    Ok(FacetedPanelRoots {
        roots,
        inputs: source.inputs.clone_ref(py),
    })
}

fn clone_optional_roots(
    py: Python<'_>,
    source: Option<&FacetedPanelRoots>,
) -> PyResult<Option<FacetedPanelRoots>> {
    source
        .map(|source| clone_panel_roots(py, source))
        .transpose()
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
            default_plot: clone_optional_roots(py, self.default_plot.as_ref())?,
            panels,
        })
    }

    pub(super) fn traverse(&self, visit: &PyVisit<'_>) -> Result<(), PyTraverseError> {
        self.inputs.traverse(visit)?;
        visit.call(&self.default)?;
        if let Some(plot) = &self.default_plot {
            plot.roots.traverse(visit)?;
            plot.inputs.traverse(visit)?;
        }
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

enum Change {
    Create,
    Rebind,
    Primary {
        paths: Vec<PanelPath>,
        plot: Option<FacetedPanelRoots>,
        reset: bool,
    },
    Overlay {
        paths: Vec<PanelPath>,
        plot: Option<FacetedPanelRoots>,
    },
}

fn all_panel_paths(native: &Faceted) -> PyResult<Vec<PanelPath>> {
    super::selected_panel_paths(native, &ViewTarget::each())
}

fn last_overlay_slots(
    native: &Faceted,
    path: &PanelPath,
    kind: PanelDrawKind,
) -> PyResult<Vec<usize>> {
    let Some((draw, slots)) = native
        .mapped_live_overlay_draws(path)
        .map_err(crate::native_error)?
        .next_back()
    else {
        return Err(crate::data_error("missing mapped overlay"));
    };
    if draw.kind() != kind {
        return Err(crate::data_error("mapped overlay draw changed"));
    }
    Ok(slots)
}

fn set_layer_roots(
    py: Python<'_>,
    panel: &mut FacetedPanelRoots,
    slots: &[usize],
    pins: &CallbackRoots,
) -> PyResult<()> {
    for &id in slots {
        let slot = CallbackSlot::LayerExtra(id);
        panel.roots.prepare_slot(&slot, pins)?;
        panel.roots.replace(slot, callbacks::clone_roots(py, pins)?);
    }
    Ok(())
}

fn copy_layer_roots(
    py: Python<'_>,
    source: &FacetedPanelRoots,
    target: &mut FacetedPanelRoots,
    slots: &[usize],
) -> PyResult<()> {
    for &id in slots {
        let slot = CallbackSlot::LayerExtra(id);
        let roots = source.roots.for_slot(&slot);
        if roots.is_empty() {
            continue;
        }
        let roots = callbacks::clone_roots(py, roots)?;
        target.roots.prepare_slot(&slot, &roots)?;
        target.roots.replace(slot, roots);
    }
    Ok(())
}

fn mount_primary_plots(
    py: Python<'_>,
    mapping: &mut Roots,
    panels: &mut HashMap<PanelPath, FacetedPanelRoots>,
    paths: Vec<PanelPath>,
    template: &FacetedPanelRoots,
) -> PyResult<()> {
    panels.try_reserve(paths.len()).map_err(|e| memory(&e))?;
    for path in paths {
        let fresh = clone_panel_roots(py, template)?;
        if let Some(member) = mapping.panels.get_mut(&path) {
            member.primary = None;
            member.overlays.clear();
        }
        panels.insert(path, fresh);
    }
    Ok(())
}

// Install callback snapshots only after all draws have succeeded. Native
// declarations decide which events and independent plot roots are live.
fn install(
    py: Python<'_>,
    owner: &mut PyFacetedOwner,
    native: &Faceted,
    events: Vec<DrawnPanel>,
    change: Change,
) -> PyResult<()> {
    let mapping = owner.mapping.as_mut().expect("mapped owner");
    let rebind = matches!(change, Change::Rebind);
    let mut grouped: HashMap<PanelPath, Vec<DrawnPanel>> = HashMap::new();
    grouped.try_reserve(events.len()).map_err(|e| memory(&e))?;
    for event in events {
        let entries = grouped.entry(event.path.clone()).or_default();
        entries.try_reserve(1).map_err(|e| memory(&e))?;
        entries.push(event);
    }
    let primary_paths: HashSet<PanelPath> = grouped
        .iter()
        .filter(|(_, entries)| entries.iter().any(|event| !event.overlay))
        .map(|(path, _)| path.clone())
        .collect();
    owner
        .panels
        .try_reserve(grouped.len())
        .map_err(|e| memory(&e))?;
    mapping
        .panels
        .try_reserve(grouped.len())
        .map_err(|e| memory(&e))?;
    let ctx = InstallContext { py, native, rebind };
    for (path, events) in grouped {
        process_events(&ctx, mapping, &mut owner.panels, &path, events)?;
    }
    match change {
        Change::Create => {
            let template = mapping.default_plot.take();
            if let Some(template) = template.as_ref() {
                let paths = all_panel_paths(native)?;
                mount_primary_plots(py, mapping, &mut owner.panels, paths, template)?;
            }
            mapping.default_plot = template;
        }
        Change::Primary { paths, plot, reset } => {
            if let Some(template) = plot.as_ref() {
                mount_primary_plots(py, mapping, &mut owner.panels, paths, template)?;
            } else if reset {
                for path in paths {
                    if primary_paths.contains(&path) {
                        continue;
                    }
                    if let Some(member) = mapping.panels.get_mut(&path) {
                        member.primary = None;
                        member.overlays.clear();
                    }
                    owner.panels.insert(path, FacetedPanelRoots::default());
                }
            }
        }
        Change::Overlay { paths, plot } => {
            if let Some(template) = plot.as_ref() {
                let pins = template.roots.pins(py)?;
                if !pins.is_empty() {
                    for path in paths {
                        let slots = last_overlay_slots(native, &path, PanelDrawKind::Plot)?;
                        if slots.is_empty() {
                            continue;
                        }
                        let panel = owner.panels.entry(path).or_default();
                        set_layer_roots(py, panel, &slots, &pins)?;
                    }
                }
            }
        }
        Change::Rebind => {}
    }
    Ok(())
}

struct InstallContext<'a> {
    py: Python<'a>,
    native: &'a Faceted,
    rebind: bool,
}

fn process_events(
    ctx: &InstallContext<'_>,
    mapping: &mut Roots,
    panels: &mut HashMap<PanelPath, FacetedPanelRoots>,
    path: &PanelPath,
    events: Vec<DrawnPanel>,
) -> PyResult<()> {
    let InstallContext { py, native, rebind } = *ctx;
    let mut primary_event = None;
    let mut overlay_events = Vec::new();
    for event in events {
        if event.overlay {
            overlay_events.push(event);
        } else if primary_event.replace(event).is_some() {
            return Err(crate::data_error("duplicate mapped primary event"));
        }
    }
    // Independent layers reserve their original slots. Only a new primary
    // snapshot needs their pins copied; projected overlays get fresh events.
    let mut independent = Vec::new();
    let mut function_groups = Vec::new();
    if rebind {
        for (draw, slots) in native
            .mapped_live_overlay_draws(path)
            .map_err(crate::native_error)?
        {
            match draw.kind() {
                PanelDrawKind::Plot if primary_event.is_some() => independent.extend(slots),
                PanelDrawKind::Function if !slots.is_empty() => function_groups.push(slots),
                _ => {}
            }
        }
    }
    let had_primary = primary_event.is_some();
    if let Some(event) = primary_event {
        let mut new_panel = event.snapshot;
        if !independent.is_empty() {
            if let Some(old_panel) = panels.get(path) {
                copy_layer_roots(py, old_panel, &mut new_panel, &independent)?;
            }
        }
        panels.insert(path.clone(), new_panel);
        let member = mapping.panels.entry(path.clone()).or_default();
        member.primary = event.factory;
        member.overlays.clear();
    }
    if overlay_events.is_empty() {
        return Ok(());
    }
    let groups = if rebind {
        if !had_primary {
            let old_slots: Vec<usize> = mapping
                .panels
                .get(path)
                .map(|member| {
                    member
                        .overlays
                        .iter()
                        .flat_map(|(slots, _)| slots.iter().copied())
                        .collect()
                })
                .unwrap_or_default();
            if !old_slots.is_empty() {
                if let Some(panel) = panels.get_mut(path) {
                    panel.roots.root.remove_layers(&old_slots);
                }
            }
            if let Some(member) = mapping.panels.get_mut(path) {
                member.overlays.clear();
            }
        }
        if function_groups.len() != overlay_events.len() {
            return Err(crate::data_error("missing mapped overlay"));
        }
        function_groups
    } else {
        if overlay_events.len() != 1 {
            return Err(crate::data_error("missing mapped overlay"));
        }
        vec![last_overlay_slots(native, path, PanelDrawKind::Function)?]
    };
    let member = mapping.panels.entry(path.clone()).or_default();
    member
        .overlays
        .try_reserve(overlay_events.len())
        .map_err(|e| memory(&e))?;
    for (event, slots) in overlay_events.into_iter().zip(groups) {
        if slots.is_empty() {
            continue;
        }
        let pins = event.snapshot.roots.pins(py)?;
        let panel = panels.entry(path.clone()).or_default();
        set_layer_roots(py, panel, &slots, &pins)?;
        member
            .overlays
            .push((slots, event.factory.expect("Python overlay")));
    }
    Ok(())
}

// Defer option binding until the receiving owner's snapshot is fixed.
// The resolver runs once per edit, never once per group or during rendering.
#[derive(Clone, Copy)]
enum DrawMode {
    Function,
    Constructor,
    Plot,
    Recipe,
}

pub(in crate::owner) struct Declaration<'py> {
    callable: Bound<'py, PyAny>,
    fields: Bound<'py, PyAny>,
    recipe: Option<PanelDraw>,
    mode: DrawMode,
    composite: input::panel::Composite,
}

pub(in crate::owner) struct BoundDraw {
    draw: PanelDraw,
    pin: Option<Holder>,
    plot: Option<FacetedPanelRoots>,
}

impl BoundDraw {
    pub(in crate::owner) fn into_region(
        self,
    ) -> (
        PanelDraw,
        Option<Holder>,
        crate::owner::PlotRoots,
        input::InputRoots,
    ) {
        let snapshot = self.plot.unwrap_or_default();
        (self.draw, self.pin, snapshot.roots, snapshot.inputs)
    }
}

#[pymethods]
impl input::panel::Composite {
    fn field(&self, name: &str) -> Option<usize> {
        self.position(name)
    }

    fn recipe(
        &self,
        panel: &values::data::PyPanelData,
        name: &str,
    ) -> PyResult<crate::recipe::PyPanelRecipe> {
        let draw = self
            .region(&panel.native, name)
            .map_err(crate::native_error)?;
        Ok(crate::recipe::PyPanelRecipe { draw })
    }

    fn __call__(
        &self,
        panel: &values::data::PyPanelData,
        corner: bool,
        py: Python<'_>,
    ) -> PyResult<Py<PyAny>> {
        let plot = self
            .matrix(&panel.native, corner)
            .map_err(crate::native_error)?;
        super::restore_panel(py, plot, PlotRoots::default(), input::InputRoots::default())
    }
}

impl<'py> Declaration<'py> {
    pub(in crate::owner) fn resolve(request: &Bound<'py, PyAny>) -> PyResult<Self> {
        let (callable, fields, mode) =
            request
                .call0()?
                .extract::<(Bound<'py, PyAny>, Bound<'py, PyAny>, String)>()?;
        let recipe = callable
            .cast::<crate::recipe::PyPanelRecipe>()
            .ok()
            .map(|recipe| recipe.get().draw.clone());
        let composite = input::panel::Composite::new(&mode);
        let mode = match mode.as_str() {
            "function" if recipe.is_some() => DrawMode::Recipe,
            "function" => DrawMode::Function,
            "constructor" | "composite" => DrawMode::Constructor,
            "plot" => DrawMode::Plot,
            _ => return Err(PyValueError::new_err("invalid panel draw request")),
        };
        Ok(Self {
            callable,
            fields,
            recipe,
            mode,
            composite,
        })
    }

    pub(in crate::owner) fn regional(
        mut self,
        roots: &input::InputRoots,
        parent: &PanelInputs,
    ) -> PyResult<(input::InputRoots, BoundDraw)> {
        if self.composite.active() {
            return Err(PyValueError::new_err(
                "a regional draw requires a single scientific area",
            ));
        }
        let (roots, inputs) = input::panel::fields(
            roots,
            &self.fields,
            self.recipe.as_mut(),
            &mut self.composite,
            Some(parent),
        )?;
        Ok((roots, self.bind(inputs, Some(parent), false)?))
    }

    fn bind(
        mut self,
        inputs: PanelInputs,
        parent: Option<&PanelInputs>,
        overlay: bool,
    ) -> PyResult<BoundDraw> {
        if matches!(self.mode, DrawMode::Plot) {
            let py = self.callable.py();
            let owner = self
                .callable
                .getattr("_owner")?
                .cast_into::<super::PyPlotOwner>()?;
            let (native, roots, inputs) = {
                let owner = owner.try_borrow()?;
                owner.faceted_snapshot(py)?
            };
            let erased = all_families!(erase_panel_plot, native.as_ref());
            return Ok(BoundDraw {
                draw: erased.into_panel_draw(),
                pin: None,
                plot: Some(FacetedPanelRoots { roots, inputs }),
            });
        }
        let mut independent = Vec::new();
        let mut opaque_region = None;
        let columns = self.composite.columns.take();
        let x_columns = self.composite.x_columns.take();
        let callable = if self.composite.active() {
            if overlay {
                return Err(PyValueError::new_err(
                    "a composite is not a single overlay layer",
                ));
            }
            let py = self.callable.py();
            let (bind, plots, factory) =
                self.callable
                    .extract::<(Bound<'_, PyAny>, Bound<'_, PyTuple>, Option<String>)>()?;
            opaque_region = factory;
            if opaque_region.is_none() {
                for item in plots.iter() {
                    let (name, plot) = item.extract::<(String, Bound<'_, PyAny>)>()?;
                    let owner = plot.getattr("_owner")?.cast_into::<super::PyPlotOwner>()?;
                    let (native, pins) = owner.try_borrow()?.snapshot(py)?;
                    if !pins.is_empty() {
                        // A live prototype needs its Python roots on every
                        // occurrence, including newly unmasked cells.
                        opaque_region = Some(name);
                        break;
                    }
                    let plot = all_families!(erase_panel_plot, native.as_ref());
                    independent.push((name, plot.into_panel_draw()));
                }
            }
            if opaque_region.is_some() {
                self.mode = DrawMode::Function;
            }
            bind.call1((Py::new(py, self.composite)?, opaque_region.is_some()))?
        } else {
            self.callable
        };
        let (draw, pin) = match self.mode {
            DrawMode::Recipe => (self.recipe.expect("resolved recipe"), None),
            DrawMode::Constructor => {
                let mut draw = constructor_draw(&callable, &inputs, parent, columns, x_columns)?;
                for (name, plot) in independent {
                    draw = draw.region_plot(&name, plot).map_err(crate::native_error)?;
                }
                (draw, None)
            }
            DrawMode::Function => {
                let (mut draw, pin) = callbacks::panel_function(&callable, overlay)?;
                if let Some(name) = opaque_region {
                    draw = draw
                        .with_function_region(&name)
                        .map_err(crate::native_error)?;
                }
                (draw, Some(pin))
            }
            DrawMode::Plot => unreachable!("independent plot handled above"),
        };
        Ok(BoundDraw {
            draw: inputs.attach_to(draw).map_err(crate::native_error)?,
            pin,
            plot: None,
        })
    }
}

// Bind the actual native signature against the full captured fields once.
// Its recipe runs with each panel's real projection and owns no Python code.
fn constructor_draw(
    f: &Bound<'_, PyAny>,
    inputs: &PanelInputs,
    parent: Option<&PanelInputs>,
    columns: Option<input::panel::PreparedColumns>,
    x_columns: Option<input::panel::PreparedColumns>,
) -> PyResult<PanelDraw> {
    let py = f.py();
    let data = values::data::PyPanelData {
        native: inputs
            .constructor_data(parent, columns.is_some() || x_columns.is_some())
            .map_err(crate::native_error)?,
    };
    let value = if let Some(x) = x_columns {
        let y = columns.map(|v| Py::new(py, v)).transpose()?;
        f.call1((Py::new(py, data)?, y, Py::new(py, x)?))?
    } else if let Some(columns) = columns {
        f.call1((Py::new(py, data)?, Py::new(py, columns)?))?
    } else {
        f.call1((Py::new(py, data)?,))?
    };
    let owner = value.getattr("_owner")?.cast_into::<super::PyPlotOwner>()?;
    let (native, _pins) = owner.try_borrow()?.snapshot(py)?;
    // A derived panel inherits the root's actual theme. Only a Plot
    // returned by a user factory has its own construction context.
    let plot = all_families!(erase_panel_plot, native.as_ref()).default_theme(None);
    PanelDraw::constructor(&plot, inputs).map_err(crate::native_error)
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
    } = input::panel::capture(
        data,
        rows,
        columns,
        &decl.fields,
        decl.recipe.as_mut(),
        &mut decl.composite,
    )?;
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
        &mut decl.composite,
        Some(projection.inputs()),
    )?;
    let draw = decl.bind(inputs, Some(projection.inputs()), false)?;
    generate(py, roots, theme, draw, move |draw| projection.draw(draw))
}

fn generate(
    py: Python<'_>,
    roots: input::InputRoots,
    theme: Option<core::Theme>,
    bound: BoundDraw,
    build: impl FnOnce(PanelDraw) -> core::Result<Faceted> + Send,
) -> PyResult<PyFacetedOwner> {
    let BoundDraw { draw, pin, plot } = bound;
    let (native, events) = callbacks::draw_batch(
        py,
        pin.iter().map(|pin| pin.clone_ref(py)).collect(),
        move || build(draw),
    )?;
    let mut owner = PyFacetedOwner {
        native: None,
        panels: HashMap::new(),
        axis_overrides: HashMap::new(),
        mapping: Some(Roots {
            inputs: roots,
            default: pin,
            default_plot: plot,
            panels: HashMap::new(),
        }),
    };
    install(py, &mut owner, &native, events, Change::Create)?;
    owner.native = Some(Arc::new(native.default_theme(theme)));
    Ok(owner)
}

fn edit(
    slf: &Bound<'_, PyFacetedOwner>,
    prepare: impl FnOnce(Faceted, &mut Roots) -> PyResult<(Faceted, Vec<DrawnPanel>, Change)>,
) -> PyResult<()> {
    let mut staged = PyFacetedOwner::copy_impl(slf)?;
    let expected = staged.current_native()?;
    let mapping = staged.mapping.as_mut().ok_or_else(|| {
        crate::data_error(
            "this operation requires a data facet; facet_series panels have independent rows",
        )
    })?;
    let (native, events, change) = prepare(expected.as_ref().clone(), mapping)?;
    install(slf.py(), &mut staged, &native, events, change)?;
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
    edit(slf, |native, mapping| {
        let (roots, ids) =
            input::panel::source_rows(&mapping.inputs, value, native.mapped_inputs())?;
        mapping.inputs = roots;
        let (native, events) =
            callbacks::draw_batch(slf.py(), vec![], move || native.source_rows(ids))?;
        Ok((native, events, Change::Rebind))
    })
}

fn prepare_draw(
    mapping: &mut Roots,
    parent: Option<&PanelInputs>,
    request: &Bound<'_, PyAny>,
    overlay: bool,
) -> PyResult<BoundDraw> {
    let mut decl = Declaration::resolve(request)?;
    let (roots, inputs) = input::panel::fields(
        &mapping.inputs,
        &decl.fields,
        decl.recipe.as_mut(),
        &mut decl.composite,
        parent,
    )?;
    mapping.inputs = roots;
    decl.bind(inputs, parent, overlay)
}

pub(super) fn margins(
    slf: &Bound<'_, PyFacetedOwner>,
    over: &Bound<'_, PyAny>,
    mode: &str,
    request: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    let py = slf.py();
    edit(slf, move |native, mapping| {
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
        let old_paths: HashSet<PanelPath> = all_panel_paths(&native)?.into_iter().collect();
        if let Some(request) = request {
            let BoundDraw { draw, pin, plot } =
                prepare_draw(mapping, native.mapped_inputs(), request, false)?;
            let (native, events) =
                callbacks::draw_batch(py, pin.into_iter().collect(), move || {
                    native.facet_margins_draw(keys, mode, draw)
                })?;
            let paths = all_panel_paths(&native)?
                .into_iter()
                .filter(|path| !old_paths.contains(path))
                .collect();
            Ok((
                native,
                events,
                Change::Primary {
                    paths,
                    plot,
                    reset: false,
                },
            ))
        } else {
            let pins = mapping
                .default
                .iter()
                .map(|pin| pin.clone_ref(py))
                .collect();
            let (native, events) =
                callbacks::draw_batch(py, pins, move || native.facet_margins_with(keys, mode))?;
            let paths = all_panel_paths(&native)?
                .into_iter()
                .filter(|path| !old_paths.contains(path))
                .collect();
            let plot = if native
                .mapped_default_draw()
                .is_some_and(|draw| draw.kind() == PanelDrawKind::Plot)
            {
                clone_optional_roots(py, mapping.default_plot.as_ref())?
            } else {
                None
            };
            Ok((
                native,
                events,
                Change::Primary {
                    paths,
                    plot,
                    reset: false,
                },
            ))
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
    let py = slf.py();
    edit(slf, move |native, mapping| {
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
        let paths = super::selected_panel_paths(&native, &target)?;
        let BoundDraw { draw, pin, plot } = prepare_draw(
            mapping,
            native.mapped_inputs(),
            request,
            mode == FacetMapMode::Overlay,
        )?;
        let change = match mode {
            FacetMapMode::Replace => Change::Primary {
                paths,
                plot,
                reset: true,
            },
            FacetMapMode::Overlay => Change::Overlay { paths, plot },
        };
        let (native, events) = callbacks::draw_batch(py, pin.into_iter().collect(), move || {
            native.map_facets(draw, target, mode)
        })?;
        Ok((native, events, change))
    })
}
