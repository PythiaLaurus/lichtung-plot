//! Borrowed readback views for Plot GridLines, rails and text/guide components.

use lichtung_plot as core;
use lichtung_plot::composition::{Composite, ImageAsset, Placement};
use lichtung_plot::coordinates::{Axis, AxisSide, GridLines, Ticks};
use lichtung_plot::elements::DrawnElement;
use lichtung_plot::guides::{Legend, LegendEntry, LegendGroup, LegendSymbol};
use lichtung_plot::layout::{ComponentOptions, PlotComponent, PlotComponentRef, TextPanel};
use lichtung_plot::{Element, Output, Text};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::{PyTraverseError, PyVisit};

use super::composition::PyImageAsset;
use super::elements::PyElement;
use super::numeric::{AxisRoots, PyAxis, PyGridLines, PyTicks};
use super::object_model::PyDrawnElement;
use super::text_owners::PyTextPanel;
use super::{PyLegend, PyLegendEntry, PyLegendGroup, PyLegendSymbol, PyText};
use crate::callbacks::{self, CallbackRoots};
use crate::output::PyOutput;
use crate::owner::composition::{PyComposite, PyPlacement};
use crate::owner::{ComponentRoots, PlacementRoots};

/// Exact fixed media declaration stored by one Plot component snapshot.
///
/// Cloning keeps the native source handle only; payloads remain shared.
#[derive(Clone)]
pub(crate) enum FixedMedia {
    Image(ImageAsset),
    Output(Output),
    Composite(Composite),
    Drawn(DrawnElement),
}

/// Isolated snapshot of one declared Plot component and its callback roots.
///
/// This is both the readback storage and the single attachment input, so bare
/// declarations and readback views share one declaration and options path.
pub(crate) enum ComponentSnapshot {
    GridLines {
        native: GridLines,
        roots: AxisRoots,
    },
    Axis {
        native: Axis,
        roots: AxisRoots,
        options: Option<ComponentOptions>,
    },
    Ticks {
        native: Ticks,
        roots: AxisRoots,
        options: Option<ComponentOptions>,
    },
    Element {
        native: Box<Element>,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    Placement {
        native: Box<Placement>,
        roots: PlacementRoots,
    },
    Fixed {
        source: FixedMedia,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    Text {
        native: Text,
        options: Option<ComponentOptions>,
    },
    TextPanel {
        native: TextPanel,
        options: Option<ComponentOptions>,
    },
    Legend {
        native: Legend,
        roots: Vec<CallbackRoots>,
        options: Option<ComponentOptions>,
    },
    LegendGroup {
        native: LegendGroup,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    LegendEntry {
        native: LegendEntry,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
    LegendSymbol {
        native: LegendSymbol,
        roots: CallbackRoots,
        options: Option<ComponentOptions>,
    },
}

/// Readback view of one attached Plot component in declaration order.
///
/// The view owns an isolated native snapshot and its Python callback roots.
/// Passing it to `Plot.component` reattaches the same declaration and options,
/// including GridLines breaks and a rail's side and gap.
#[pyclass(name = "PlotComponent", module = "lichtung_plot.layout", weakref)]
pub(crate) struct PyPlotComponent {
    kind: Option<ComponentSnapshot>,
}

/// Validated native attachment and retained roots returned by a snapshot.
pub(crate) struct ComponentAttachment {
    pub(crate) component: PlotComponent,
    pub(crate) roots: ComponentRoots,
    pub(crate) options: Option<ComponentOptions>,
}

#[derive(Clone, Copy)]
struct RailOptions {
    side: Option<AxisSide>,
    gap: Option<f64>,
}

impl RailOptions {
    fn parse(side: Option<&str>, gap: Option<f64>) -> PyResult<Self> {
        Ok(Self {
            side: side
                .map(|value| AxisSide::parse(value).map_err(crate::native_error))
                .transpose()?,
            gap,
        })
    }

    fn is_explicit(self) -> bool {
        self.side.is_some() || self.gap.is_some()
    }

    fn resolve(self, stored: Option<ComponentOptions>) -> PyResult<Option<ComponentOptions>> {
        if !self.is_explicit() {
            return Ok(stored);
        }
        let Some(side) = self
            .side
            .or_else(|| stored.map(|options| options.get_side()))
        else {
            return Ok(None);
        };
        let gap = self
            .gap
            .or_else(|| stored.map(|options| options.get_gap()))
            .unwrap_or(0.0);
        ComponentOptions::side(side)
            .gap(gap)
            .map(Some)
            .map_err(crate::native_error)
    }
}

fn rail_attachment<T>(
    native: T,
    roots: ComponentRoots,
    stored: Option<ComponentOptions>,
    rail: RailOptions,
) -> PyResult<ComponentAttachment>
where
    PlotComponent: TryFrom<T, Error = core::Error>,
{
    let options = rail.resolve(stored)?;
    let component = PlotComponent::try_from(native).map_err(crate::native_error)?;
    Ok(ComponentAttachment {
        component,
        roots,
        options,
    })
}

fn fixed_attachment(
    source: FixedMedia,
    roots: CallbackRoots,
    stored: Option<ComponentOptions>,
    rail: RailOptions,
) -> PyResult<ComponentAttachment> {
    let options = rail.resolve(stored)?;
    let component = match source {
        FixedMedia::Image(native) => PlotComponent::try_from(native),
        FixedMedia::Output(native) => PlotComponent::try_from(native),
        FixedMedia::Composite(native) => PlotComponent::try_from(native),
        FixedMedia::Drawn(native) => PlotComponent::try_from(native),
    }
    .map_err(crate::native_error)?;
    Ok(ComponentAttachment {
        component,
        roots: ComponentRoots::Fixed(roots),
        options,
    })
}

fn component_mismatch() -> PyErr {
    PyRuntimeError::new_err("plot component kinds do not match retained callback roots")
}

fn view_options(view: PlotComponentRef<'_>) -> PyResult<ComponentOptions> {
    let side = view
        .get_side()
        .ok_or_else(|| PyRuntimeError::new_err("plot component is missing its rail side"))?;
    ComponentOptions::side(side)
        .gap(view.get_gap())
        .map_err(crate::native_error)
}

fn cleared() -> PyErr {
    PyRuntimeError::new_err("this Plot component has been cleared by garbage collection")
}

impl ComponentSnapshot {
    #[expect(
        clippy::too_many_lines,
        reason = "maps every retained component root kind to its matching native declaration snapshot"
    )]
    pub(crate) fn from_view(
        py: Python<'_>,
        view: PlotComponentRef<'_>,
        roots: &ComponentRoots,
    ) -> PyResult<Self> {
        match roots {
            ComponentRoots::GridLines(roots) => {
                let Some(native) = view.get_grid_lines() else {
                    return Err(component_mismatch());
                };
                Ok(Self::GridLines {
                    native: native.clone(),
                    roots: roots.snapshot(py)?,
                })
            }
            ComponentRoots::Axis(roots) => {
                let Some(native) = view.get_axis() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Axis {
                    native: native.clone(),
                    roots: roots.snapshot(py)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::Ticks(roots) => {
                let Some(native) = view.get_ticks() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Ticks {
                    native: native.clone(),
                    roots: roots.snapshot(py)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::Element(roots) => {
                let Some(native) = view.get_element() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Element {
                    native: Box::new(native.clone()),
                    roots: callbacks::clone_live_roots(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::Placement(roots) => {
                let Some(native) = view.get_placement() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Placement {
                    native: Box::new(native.clone()),
                    roots: roots.clone_refs(py)?,
                })
            }
            ComponentRoots::Fixed(roots) => {
                let source = if let Some(asset) = view.get_image_asset() {
                    FixedMedia::Image(asset.clone())
                } else if let Some(output) = view.get_output() {
                    FixedMedia::Output(output.clone())
                } else if let Some(composite) = view.get_composite() {
                    FixedMedia::Composite(composite.clone())
                } else if let Some(piece) = view.get_drawn_element() {
                    FixedMedia::Drawn(piece.clone())
                } else {
                    return Err(component_mismatch());
                };
                Ok(Self::Fixed {
                    source,
                    roots: callbacks::clone_live_roots(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::Text => {
                let Some(native) = view.get_text() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Text {
                    native: native.clone(),
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::TextPanel => {
                let Some(native) = view.get_text_panel() else {
                    return Err(component_mismatch());
                };
                Ok(Self::TextPanel {
                    native: native.clone(),
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::Legend(roots) => {
                let Some(native) = view.get_legend() else {
                    return Err(component_mismatch());
                };
                Ok(Self::Legend {
                    native: native.clone(),
                    roots: callbacks::snapshot_root_groups(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::LegendGroup(roots) => {
                let Some(native) = view.get_legend_group() else {
                    return Err(component_mismatch());
                };
                Ok(Self::LegendGroup {
                    native: native.clone(),
                    roots: callbacks::clone_live_roots(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::LegendEntry(roots) => {
                let Some(native) = view.get_legend_entry() else {
                    return Err(component_mismatch());
                };
                Ok(Self::LegendEntry {
                    native: native.clone(),
                    roots: callbacks::clone_live_roots(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
            ComponentRoots::LegendSymbol(roots) => {
                let Some(native) = view.get_legend_symbol() else {
                    return Err(component_mismatch());
                };
                Ok(Self::LegendSymbol {
                    native: native.clone(),
                    roots: callbacks::clone_live_roots(py, roots)?,
                    options: Some(view_options(view)?),
                })
            }
        }
    }

    pub(crate) fn into_attachment(
        self,
        side: Option<&str>,
        gap: Option<f64>,
    ) -> PyResult<ComponentAttachment> {
        let rail = RailOptions::parse(side, gap)?;
        match self {
            Self::GridLines { native, roots } => {
                let component = PlotComponent::try_from(native).map_err(crate::native_error)?;
                let options = rail
                    .is_explicit()
                    .then(|| ComponentOptions::side(rail.side.unwrap_or(AxisSide::Right)));
                Ok(ComponentAttachment {
                    component,
                    roots: ComponentRoots::GridLines(roots),
                    options,
                })
            }
            Self::Axis {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::Axis(roots), options, rail),
            Self::Ticks {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::Ticks(roots), options, rail),
            Self::Element {
                native,
                roots,
                options,
            } => rail_attachment(*native, ComponentRoots::Element(roots), options, rail),
            Self::Placement { native, roots } => {
                let component = PlotComponent::try_from(*native).map_err(crate::native_error)?;
                let options = rail
                    .is_explicit()
                    .then(|| {
                        ComponentOptions::side(rail.side.unwrap_or(AxisSide::Right))
                            .gap(rail.gap.unwrap_or(0.0))
                            .map_err(crate::native_error)
                    })
                    .transpose()?;
                Ok(ComponentAttachment {
                    component,
                    roots: ComponentRoots::Placement(roots),
                    options,
                })
            }
            Self::Fixed {
                source,
                roots,
                options,
            } => fixed_attachment(source, roots, options, rail),
            Self::Text { native, options } => {
                rail_attachment(native, ComponentRoots::Text, options, rail)
            }
            Self::TextPanel { native, options } => {
                rail_attachment(native, ComponentRoots::TextPanel, options, rail)
            }
            Self::Legend {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::Legend(roots), options, rail),
            Self::LegendGroup {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::LegendGroup(roots), options, rail),
            Self::LegendEntry {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::LegendEntry(roots), options, rail),
            Self::LegendSymbol {
                native,
                roots,
                options,
            } => rail_attachment(native, ComponentRoots::LegendSymbol(roots), options, rail),
        }
    }
}

impl PyPlotComponent {
    pub(crate) fn from_snapshot(kind: ComponentSnapshot) -> Self {
        Self { kind: Some(kind) }
    }

    fn kind(&self) -> PyResult<&ComponentSnapshot> {
        self.kind.as_ref().ok_or_else(cleared)
    }

    pub(crate) fn snapshot(&self, py: Python<'_>) -> PyResult<ComponentSnapshot> {
        match self.kind()? {
            ComponentSnapshot::GridLines { native, roots } => Ok(ComponentSnapshot::GridLines {
                native: native.clone(),
                roots: roots.snapshot(py)?,
            }),
            ComponentSnapshot::Axis {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::Axis {
                native: native.clone(),
                roots: roots.snapshot(py)?,
                options: *options,
            }),
            ComponentSnapshot::Ticks {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::Ticks {
                native: native.clone(),
                roots: roots.snapshot(py)?,
                options: *options,
            }),
            ComponentSnapshot::Element {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::Element {
                native: native.clone(),
                roots: callbacks::clone_live_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::Placement { native, roots } => Ok(ComponentSnapshot::Placement {
                native: native.clone(),
                roots: roots.clone_refs(py)?,
            }),
            ComponentSnapshot::Fixed {
                source,
                roots,
                options,
            } => Ok(ComponentSnapshot::Fixed {
                source: source.clone(),
                roots: callbacks::clone_live_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::Text { native, options } => Ok(ComponentSnapshot::Text {
                native: native.clone(),
                options: *options,
            }),
            ComponentSnapshot::TextPanel { native, options } => Ok(ComponentSnapshot::TextPanel {
                native: native.clone(),
                options: *options,
            }),
            ComponentSnapshot::Legend {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::Legend {
                native: native.clone(),
                roots: callbacks::snapshot_root_groups(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::LegendGroup {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendGroup {
                native: native.clone(),
                roots: callbacks::clone_live_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::LegendEntry {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendEntry {
                native: native.clone(),
                roots: callbacks::clone_live_roots(py, roots)?,
                options: *options,
            }),
            ComponentSnapshot::LegendSymbol {
                native,
                roots,
                options,
            } => Ok(ComponentSnapshot::LegendSymbol {
                native: native.clone(),
                roots: callbacks::clone_live_roots(py, roots)?,
                options: *options,
            }),
        }
    }
}

#[pymethods]
impl PyPlotComponent {
    /// Selected physical rail side, or None for GridLines or a floating placement.
    #[getter]
    fn side(&self) -> PyResult<Option<&'static str>> {
        match self.kind()? {
            ComponentSnapshot::GridLines { .. } | ComponentSnapshot::Placement { .. } => Ok(None),
            ComponentSnapshot::Axis { options, .. }
            | ComponentSnapshot::Ticks { options, .. }
            | ComponentSnapshot::Element { options, .. }
            | ComponentSnapshot::Fixed { options, .. }
            | ComponentSnapshot::Text { options, .. }
            | ComponentSnapshot::TextPanel { options, .. }
            | ComponentSnapshot::Legend { options, .. }
            | ComponentSnapshot::LegendGroup { options, .. }
            | ComponentSnapshot::LegendEntry { options, .. }
            | ComponentSnapshot::LegendSymbol { options, .. } => {
                Ok(options.map(|options| options.get_side().as_str()))
            }
        }
    }

    /// Exact CSS-pixel rail clearance; zero for GridLines or a floating placement.
    #[getter]
    fn gap(&self) -> PyResult<f64> {
        match self.kind()? {
            ComponentSnapshot::GridLines { .. } | ComponentSnapshot::Placement { .. } => Ok(0.0),
            ComponentSnapshot::Axis { options, .. }
            | ComponentSnapshot::Ticks { options, .. }
            | ComponentSnapshot::Element { options, .. }
            | ComponentSnapshot::Fixed { options, .. }
            | ComponentSnapshot::Text { options, .. }
            | ComponentSnapshot::TextPanel { options, .. }
            | ComponentSnapshot::Legend { options, .. }
            | ComponentSnapshot::LegendGroup { options, .. }
            | ComponentSnapshot::LegendEntry { options, .. }
            | ComponentSnapshot::LegendSymbol { options, .. } => {
                Ok(options.map_or(0.0, |options| options.get_gap()))
            }
        }
    }

    /// Borrowed element declaration snapshot, or None for other components.
    fn get_element(&self, py: Python<'_>) -> PyResult<Option<PyElement>> {
        match self.kind()? {
            ComponentSnapshot::Element { native, roots, .. } => Ok(Some(PyElement::from_parts(
                native.as_ref().clone(),
                callbacks::clone_live_roots(py, roots)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed fixed image declaration snapshot, or None for other components.
    fn get_image_asset(&self) -> PyResult<Option<PyImageAsset>> {
        match self.kind()? {
            ComponentSnapshot::Fixed {
                source: FixedMedia::Image(native),
                ..
            } => Ok(Some(PyImageAsset {
                native: native.clone(),
            })),
            _ => Ok(None),
        }
    }

    /// Borrowed fixed output declaration snapshot, or None for other components.
    fn get_output(&self, py: Python<'_>) -> PyResult<Option<PyOutput>> {
        match self.kind()? {
            ComponentSnapshot::Fixed {
                source: FixedMedia::Output(native),
                roots,
                ..
            } => {
                let roots = callbacks::clone_live_roots(py, roots)?;
                Ok(Some(PyOutput::with_roots(native.clone(), roots)))
            }
            _ => Ok(None),
        }
    }

    /// Borrowed fixed composite declaration snapshot, or None for other components.
    fn get_composite(&self, py: Python<'_>) -> PyResult<Option<PyComposite>> {
        match self.kind()? {
            ComponentSnapshot::Fixed {
                source: FixedMedia::Composite(native),
                roots,
                ..
            } => {
                let roots = callbacks::clone_live_roots(py, roots)?;
                Ok(Some(PyComposite::with_roots(native.clone(), roots)))
            }
            _ => Ok(None),
        }
    }

    /// Borrowed drawn-fragment declaration snapshot, or None for other components.
    fn get_drawn_element(&self) -> PyResult<Option<PyDrawnElement>> {
        match self.kind()? {
            ComponentSnapshot::Fixed {
                source: FixedMedia::Drawn(native),
                ..
            } => Ok(Some(PyDrawnElement {
                native: native.clone(),
            })),
            _ => Ok(None),
        }
    }

    /// Borrowed independent axis declaration snapshot, or None for other components.
    fn get_axis(&self, py: Python<'_>) -> PyResult<Option<PyAxis>> {
        match self.kind()? {
            ComponentSnapshot::Axis { native, roots, .. } => Ok(Some(PyAxis::from_parts(
                native.clone(),
                roots.snapshot(py)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed tick-band declaration snapshot, or None for other components.
    fn get_ticks(&self, py: Python<'_>) -> PyResult<Option<PyTicks>> {
        match self.kind()? {
            ComponentSnapshot::Ticks { native, roots, .. } => Ok(Some(PyTicks::from_parts(
                native.clone(),
                roots.snapshot(py)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed gridline declaration snapshot, or None for other components.
    fn get_grid_lines(&self, py: Python<'_>) -> PyResult<Option<PyGridLines>> {
        match self.kind()? {
            ComponentSnapshot::GridLines { native, roots } => Ok(Some(PyGridLines::from_parts(
                native.clone(),
                roots.snapshot(py)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed floating placement declaration snapshot, or None for other components.
    fn get_placement(&self, py: Python<'_>) -> PyResult<Option<PyPlacement>> {
        match self.kind()? {
            ComponentSnapshot::Placement { native, roots } => {
                let roots = roots.clone_refs(py)?;
                Ok(Some(PyPlacement::from_parts(
                    native.as_ref().clone(),
                    roots.roots,
                    roots.projection_roots,
                    roots.supplier_projection_roots,
                )))
            }
            _ => Ok(None),
        }
    }

    /// Borrowed bare text declaration snapshot, or None for other components.
    fn get_text(&self) -> PyResult<Option<PyText>> {
        match self.kind()? {
            ComponentSnapshot::Text { native, .. } => Ok(Some(PyText::from(native))),
            _ => Ok(None),
        }
    }

    /// Borrowed two-row text-panel declaration snapshot, or None for other components.
    fn get_text_panel(&self) -> PyResult<Option<PyTextPanel>> {
        match self.kind()? {
            ComponentSnapshot::TextPanel { native, .. } => Ok(Some(PyTextPanel {
                native: native.clone(),
            })),
            _ => Ok(None),
        }
    }

    /// Borrowed independent legend declaration snapshot, or None for other components.
    fn get_legend(&self, py: Python<'_>) -> PyResult<Option<PyLegend>> {
        match self.kind()? {
            ComponentSnapshot::Legend { native, roots, .. } => Ok(Some(PyLegend::from_parts(
                native.clone(),
                callbacks::snapshot_root_groups(py, roots)?,
            ))),
            _ => Ok(None),
        }
    }

    /// Borrowed legend-group declaration snapshot, or None for other components.
    fn get_legend_group(&self, py: Python<'_>) -> PyResult<Option<PyLegendGroup>> {
        match self.kind()? {
            ComponentSnapshot::LegendGroup { native, roots, .. } => Ok(Some(
                PyLegendGroup::from_parts(native.clone(), callbacks::clone_live_roots(py, roots)?),
            )),
            _ => Ok(None),
        }
    }

    /// Borrowed legend-entry declaration snapshot, or None for other components.
    fn get_legend_entry(&self, py: Python<'_>) -> PyResult<Option<PyLegendEntry>> {
        match self.kind()? {
            ComponentSnapshot::LegendEntry { native, roots, .. } => Ok(Some(
                PyLegendEntry::from_parts(native.clone(), callbacks::clone_live_roots(py, roots)?),
            )),
            _ => Ok(None),
        }
    }

    /// Borrowed legend-symbol declaration snapshot, or None for other components.
    fn get_legend_symbol(&self, py: Python<'_>) -> PyResult<Option<PyLegendSymbol>> {
        match self.kind()? {
            ComponentSnapshot::LegendSymbol { native, roots, .. } => Ok(Some(
                PyLegendSymbol::from_parts(native.clone(), callbacks::clone_live_roots(py, roots)?),
            )),
            _ => Ok(None),
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "PyO3 GC traversal requires an owned PyVisit argument"
    )]
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        match self.kind.as_ref() {
            Some(
                ComponentSnapshot::GridLines { roots, .. }
                | ComponentSnapshot::Axis { roots, .. }
                | ComponentSnapshot::Ticks { roots, .. },
            ) => {
                for group in roots.groups() {
                    for root in group {
                        visit.call(root)?;
                    }
                }
            }
            Some(
                ComponentSnapshot::Element { roots, .. }
                | ComponentSnapshot::Fixed { roots, .. }
                | ComponentSnapshot::LegendGroup { roots, .. }
                | ComponentSnapshot::LegendEntry { roots, .. }
                | ComponentSnapshot::LegendSymbol { roots, .. },
            ) => {
                for root in roots {
                    visit.call(root)?;
                }
            }
            Some(ComponentSnapshot::Placement { roots, .. }) => {
                for group in roots.groups() {
                    for root in group {
                        visit.call(root)?;
                    }
                }
            }
            Some(ComponentSnapshot::Legend { roots, .. }) => {
                for group in roots {
                    for root in group {
                        visit.call(root)?;
                    }
                }
            }
            Some(ComponentSnapshot::Text { .. } | ComponentSnapshot::TextPanel { .. }) | None => {}
        }
        Ok(())
    }

    fn __clear__(slf: &Bound<'_, Self>) -> PyResult<()> {
        let dropped = slf.try_borrow_mut()?.kind.take();
        drop(dropped);
        Ok(())
    }
}
