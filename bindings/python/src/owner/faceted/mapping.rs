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
    data::{
        FacetProjection, IntoPanelDraw, PanelData, PanelDraw, PanelDrawKind, PanelInputs, PanelRole,
    },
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

fn active_slots(native: &Faceted, path: &PanelPath) -> PyResult<HashSet<usize>> {
    Ok(native
        .get_panel(path)
        .map_err(crate::native_error)?
        .active_added_layer_slots()
        .into_iter()
        .collect())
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

fn active_overlay_groups(native: &Faceted, path: &PanelPath) -> PyResult<Vec<Vec<usize>>> {
    let active = active_slots(native, path)?;
    let mut groups = Vec::new();
    for (draw, slots) in native
        .mapped_active_overlay_draws(path)
        .map_err(crate::native_error)?
    {
        if draw.kind() != PanelDrawKind::Function {
            continue;
        }
        let slots: Vec<usize> = slots
            .iter()
            .copied()
            .filter(|slot| active.contains(slot))
            .collect();
        if !slots.is_empty() {
            groups.push(slots);
        }
    }
    Ok(groups)
}

fn active_overlay_slots(
    native: &Faceted,
    path: &PanelPath,
    kind: PanelDrawKind,
) -> PyResult<Vec<usize>> {
    let active = active_slots(native, path)?;
    let mut slots = Vec::new();
    for (draw, group) in native
        .mapped_active_overlay_draws(path)
        .map_err(crate::native_error)?
    {
        if draw.kind() != kind {
            continue;
        }
        slots.extend(group.iter().copied().filter(|slot| active.contains(slot)));
    }
    slots.sort_unstable();
    slots.dedup();
    Ok(slots)
}

// Install callback snapshots only after all draws have succeeded. Native
// declarations decide which events and independent plot roots are live.
#[expect(
    clippy::too_many_lines,
    reason = "one transaction installs primary, overlay and independent plot roots"
)]
fn install(
    py: Python<'_>,
    owner: &mut PyFacetedOwner,
    native: &Faceted,
    events: Vec<DrawnPanel>,
    change: Change,
) -> PyResult<()> {
    let old_native = owner.native.clone();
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
    let ctx = InstallContext {
        py,
        native,
        old_native: old_native.as_deref(),
        rebind,
    };
    for (path, events) in grouped {
        process_events(&ctx, mapping, &mut owner.panels, &path, events)?;
    }
    match change {
        Change::Create => {
            if let Some(template) = mapping.default_plot.as_ref() {
                let paths = all_panel_paths(native)?;
                owner
                    .panels
                    .try_reserve(paths.len())
                    .map_err(|e| memory(&e))?;
                for path in paths {
                    let fresh = clone_panel_roots(py, template)?;
                    if let Some(member) = mapping.panels.get_mut(&path) {
                        member.primary = None;
                        member.overlays.clear();
                    }
                    owner.panels.insert(path, fresh);
                }
            }
        }
        Change::Primary { paths, plot, reset } => {
            if let Some(template) = plot.as_ref() {
                owner
                    .panels
                    .try_reserve(paths.len())
                    .map_err(|e| memory(&e))?;
                for path in paths {
                    let fresh = clone_panel_roots(py, template)?;
                    if let Some(member) = mapping.panels.get_mut(&path) {
                        member.primary = None;
                        member.overlays.clear();
                    }
                    owner.panels.insert(path, fresh);
                }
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
                for path in paths {
                    let before = match old_native.as_deref() {
                        Some(old) if old.mapped_primary_draw(&path).is_ok() => {
                            active_slots(old, &path)?
                        }
                        _ => HashSet::new(),
                    };
                    let after = active_slots(native, &path)?;
                    let mut added: Vec<usize> = after.difference(&before).copied().collect();
                    added.sort_unstable();
                    if added.is_empty() {
                        continue;
                    }
                    let panel = owner.panels.entry(path).or_default();
                    set_layer_roots(py, panel, &added, &pins)?;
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
    old_native: Option<&'a Faceted>,
    rebind: bool,
}

fn process_events(
    ctx: &InstallContext<'_>,
    mapping: &mut Roots,
    panels: &mut HashMap<PanelPath, FacetedPanelRoots>,
    path: &PanelPath,
    events: Vec<DrawnPanel>,
) -> PyResult<()> {
    let InstallContext {
        py,
        native,
        old_native,
        rebind,
    } = *ctx;
    let mut primary_event = None;
    let mut overlay_events = Vec::new();
    for event in events {
        if event.overlay {
            overlay_events.push(event);
        } else if primary_event.replace(event).is_some() {
            return Err(crate::data_error("duplicate mapped primary event"));
        }
    }
    let new_kind = native
        .mapped_primary_draw(path)
        .map_err(crate::native_error)?
        .map(PanelDraw::kind);
    if let Some(event) = primary_event {
        let mut new_panel = event.snapshot;
        if rebind {
            let old_panel = panels.remove(path).unwrap_or_default();
            let independent = active_overlay_slots(native, path, PanelDrawKind::Plot)?;
            copy_layer_roots(py, &old_panel, &mut new_panel, &independent)?;
        }
        panels.insert(path.clone(), new_panel);
        let member = mapping.panels.entry(path.clone()).or_default();
        member.primary = event.factory;
        member.overlays.clear();
    } else if rebind && !overlay_events.is_empty() && new_kind != Some(PanelDrawKind::Function) {
        if let Some(old) = old_native {
            let old_slots: Vec<usize> = old
                .mapped_active_overlay_draws(path)
                .map_err(crate::native_error)?
                .filter(|(draw, _)| draw.kind() == PanelDrawKind::Function)
                .flat_map(|(_, slots)| slots.iter().copied())
                .collect();
            if !old_slots.is_empty() {
                if let Some(panel) = panels.get_mut(path) {
                    panel.roots.root.remove_layers(&old_slots);
                }
            }
        }
        if let Some(member) = mapping.panels.get_mut(path) {
            member.primary = None;
            member.overlays.clear();
        }
    }
    if overlay_events.is_empty() {
        return Ok(());
    }
    let mut groups = active_overlay_groups(native, path)?;
    if rebind {
        if groups.len() != overlay_events.len() {
            return Err(crate::data_error("missing mapped overlay"));
        }
    } else {
        let before = match old_native {
            Some(old) if old.mapped_primary_draw(path).is_ok() => {
                active_overlay_groups(old, path)?.len()
            }
            _ => 0,
        };
        if groups.len() == before {
            return Ok(());
        }
        if groups.len() != before + overlay_events.len() {
            return Err(crate::data_error("missing mapped overlay"));
        }
        groups = groups.drain(before..).collect();
    }
    let member = mapping.panels.entry(path.clone()).or_default();
    member
        .overlays
        .try_reserve(overlay_events.len())
        .map_err(|e| memory(&e))?;
    for (event, slots) in overlay_events.into_iter().zip(groups) {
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
        let mode = match mode.as_str() {
            "function" if recipe.is_some() => DrawMode::Recipe,
            "function" => DrawMode::Function,
            "constructor" => DrawMode::Constructor,
            "plot" => DrawMode::Plot,
            _ => return Err(PyValueError::new_err("invalid panel draw request")),
        };
        Ok(Self {
            callable,
            fields,
            recipe,
            mode,
        })
    }

    pub(in crate::owner) fn regional(
        mut self,
        roots: &input::InputRoots,
        parent: &PanelInputs,
    ) -> PyResult<(input::InputRoots, BoundDraw)> {
        let (roots, inputs) =
            input::panel::fields(roots, &self.fields, self.recipe.as_mut(), Some(parent))?;
        Ok((roots, self.bind(inputs, Some(parent), false)?))
    }

    fn bind(
        self,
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
        let (draw, pin) = match self.mode {
            DrawMode::Recipe => (self.recipe.expect("resolved recipe"), None),
            DrawMode::Constructor => (constructor_draw(&self.callable, &inputs, parent)?, None),
            DrawMode::Function => {
                let (draw, pin) = callbacks::panel_function(&self.callable, overlay)?;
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
