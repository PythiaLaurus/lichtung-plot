//! Select the GC edges of a native Element snapshot, never its donor's siblings.

use std::borrow::Borrow;
use std::collections::HashMap;

use lichtung_plot::{
    elements::{Element, ElementKind, ElementProperties, ElementSnapshot, Layer, PixelData},
    scales::{ColorChannel, ComponentColorScale, Normalization},
};
use pyo3::exceptions::{PyMemoryError, PyRuntimeError};
use pyo3::prelude::*;

use super::{component, gc::ElementCallback, CallbackHolder, CallbackRoots};

/// Local panels and rails resolve layouts directly through their weak cells.
/// For general Element groups, index the non-layout producers once per batch
/// of children. Repeated use of one source must not multiply all its pins.
#[derive(Default)]
pub(crate) struct ElementCallbacks<'a> {
    sources: HashMap<ElementCallback, &'a Py<CallbackHolder>>,
}

fn memory(error: &std::collections::TryReserveError) -> PyErr {
    PyMemoryError::new_err(error.to_string())
}

impl<'a> ElementCallbacks<'a> {
    pub(crate) fn index(
        py: Python<'_>,
        roots: impl IntoIterator<Item = &'a Py<CallbackHolder>>,
    ) -> PyResult<Self> {
        let mut index = Self::default();
        for root in roots {
            if let Some(key) = root.try_borrow(py)?.element_callback() {
                index.sources.try_reserve(1).map_err(|e| memory(&e))?;
                index.sources.insert(key.clone(), root);
            }
        }
        Ok(index)
    }

    fn pin(&self, py: Python<'_>, key: &ElementCallback, pins: &mut CallbackRoots) -> PyResult<()> {
        let holder = self
            .sources
            .get(key)
            .ok_or_else(|| PyRuntimeError::new_err("Element callback has no matching owner"))?;
        holder.try_borrow(py)?.ensure_live(py)?;
        pins.try_reserve(1).map_err(|e| memory(&e))?;
        pins.push(holder.clone_ref(py));
        Ok(())
    }

    fn normalization(
        &self,
        py: Python<'_>,
        norm: &Normalization,
        pins: &mut CallbackRoots,
    ) -> PyResult<()> {
        if let Normalization::Function(function) = norm {
            self.pin(py, &ElementCallback::Forward(function.clone()), pins)?;
            self.pin(py, &ElementCallback::Inverse(function.clone()), pins)?;
        }
        Ok(())
    }

    fn components(
        &self,
        py: Python<'_>,
        scale: &ComponentColorScale,
        pins: &mut CallbackRoots,
    ) -> PyResult<()> {
        for index in 0..scale.arity() {
            if let Some(norm) = scale.get_component_normalization(index) {
                self.normalization(py, norm, pins)?;
            }
        }
        Ok(())
    }

    /// Resolve the owning declaration only for callback-bearing properties.
    pub(crate) fn properties<I>(
        py: Python<'_>,
        props: &ElementProperties,
        sources: impl FnOnce() -> PyResult<I>,
    ) -> PyResult<CallbackRoots>
    where
        I: IntoIterator<Item = &'a Py<CallbackHolder>>,
    {
        let mut pins = Vec::new();
        if let Ok(Some(ColorChannel::Components { scale, .. })) = props.point_color() {
            Self::index(py, sources()?)?.components(py, &scale, &mut pins)?;
        }
        Ok(pins)
    }

    /// A scientific Layer already owns only its selected mark formats.
    /// They have no Element node to visit and, unlike projection transforms,
    /// must expire when the panel is frozen.
    pub(crate) fn panel_dependencies(
        py: Python<'_>,
        sources: impl IntoIterator<Item = &'a Py<CallbackHolder>>,
        layer: &Layer,
        marks: &mut CallbackRoots,
    ) -> PyResult<CallbackRoots> {
        let mut projection = Vec::new();
        if layer.local_templates().is_some() {
            return Ok(projection);
        }
        for source in sources {
            let holder = source.try_borrow(py)?;
            let pins = if holder.is_numeric_format() {
                &mut *marks
            } else if holder
                .projection_identity()
                .is_some_and(|id| layer.panel_projection_ids().any(|wanted| *wanted == id))
            {
                &mut projection
            } else {
                continue;
            };
            pins.try_reserve(1).map_err(|e| memory(&e))?;
            pins.push(source.clone_ref(py));
        }
        Ok(projection)
    }

    fn bindings(
        &self,
        py: Python<'_>,
        (channel, scale): (
            Option<&ColorChannel>,
            Option<&lichtung_plot::scales::ContinuousColorScale>,
        ),
        pins: &mut CallbackRoots,
    ) -> PyResult<()> {
        if let Some(ColorChannel::Components { scale, .. }) = channel {
            self.components(py, scale, pins)?;
        }
        if let Some(scale) = scale {
            self.normalization(py, scale.get_normalization(), pins)?;
        }
        Ok(())
    }

    pub(crate) fn mapping_callable(
        &self,
        py: Python<'_>,
        handle: &lichtung_plot::elements::MappingFunction,
    ) -> PyResult<Py<PyAny>> {
        self.sources
            .get(&ElementCallback::Mapping(handle.clone()))
            .ok_or_else(|| PyRuntimeError::new_err("missing mapping function owner"))?
            .try_borrow(py)?
            .callable(py)
    }

    pub(crate) fn mapping(
        &self,
        py: Python<'_>,
        expr: &lichtung_plot::elements::MappingExpression,
    ) -> PyResult<CallbackRoots> {
        let mut pins = Vec::new();
        let mut result = Ok(());
        expr.visit(&mut |node| {
            if let Some((_, _, f)) = node.get_function() {
                if result.is_ok() {
                    result = self.pin(py, &ElementCallback::Mapping(f.clone()), &mut pins);
                }
            }
        });
        result?;
        Ok(pins)
    }

    pub(crate) fn stat(
        &self,
        py: Python<'_>,
        stat: &lichtung_plot::stats::Stat,
    ) -> PyResult<CallbackRoots> {
        use lichtung_plot::stats::{DisplayInterval, Summary};
        let mut pins = Vec::new();
        if let Some(center) = stat.get_statistic() {
            if let Summary::Function(f) = center {
                self.pin(py, &ElementCallback::Summary(f.clone()), &mut pins)?;
            }
            if let Some(DisplayInterval::Function(f)) = stat.get_interval() {
                self.pin(py, &ElementCallback::Interval(f.clone()), &mut pins)?;
            }
        } else if let Some(bin) = stat.as_bin() {
            use lichtung_plot::stats::HistogramBins;
            match bin.get_bins() {
                HistogramBins::WidthFunction(f) => {
                    self.pin(py, &ElementCallback::BinWidth(f.clone()), &mut pins)?;
                }
                HistogramBins::EdgesFunction(f) => {
                    self.pin(py, &ElementCallback::BinEdges(f.clone()), &mut pins)?;
                }
                _ => {}
            }
        } else if let Some(density) = stat.as_density() {
            use lichtung_plot::stats::{Bandwidth, Kernel};
            if let Bandwidth::Function(f) | Bandwidth::FactorFunction(f) = density.get_bandwidth() {
                self.pin(py, &ElementCallback::Bandwidth(f.clone()), &mut pins)?;
            }
            if let Kernel::Function(f) = density.get_kernel() {
                for index in 0..=usize::from(f.has_cdf()) {
                    self.pin(
                        py,
                        &ElementCallback::Kernel(super::gc::KernelId(f.clone()), index),
                        &mut pins,
                    )?;
                }
            }
        } else if stat.is_function() {
            self.pin(py, &ElementCallback::Stat(stat.clone()), &mut pins)?;
        }
        Ok(pins)
    }

    pub(crate) fn layer(&self, py: Python<'_>, layer: &Layer) -> PyResult<CallbackRoots> {
        let mut pins = match layer.get_stat() {
            Some(stat) => self.stat(py, stat)?,
            None => Vec::new(),
        };
        self.bindings(py, layer.binding_colors(), &mut pins)?;
        for el in layer.local_templates().unwrap_or_default() {
            Self::subtree(py, el, &mut pins, || Ok(self))?;
            pins.extend(component::layout_root(py, el)?);
        }
        Ok(pins)
    }

    /// Select actual data producers. Projection is owned separately by
    /// the mounted panel, never by a detached Element subtree.
    pub(crate) fn direct(
        &self,
        py: Python<'_>,
        snapshot: &ElementSnapshot,
    ) -> PyResult<CallbackRoots> {
        match snapshot {
            ElementSnapshot::Layer(layer) => self.layer(py, layer),
            ElementSnapshot::Element(el) => {
                let (mut pins, layout) = self.select(py, el)?;
                pins.extend(layout);
                Ok(pins)
            }
            _ => Err(PyRuntimeError::new_err("unknown direct panel declaration")),
        }
    }

    /// Keep the selected node's layout separate: replacing it must preserve
    /// descendants, including another occurrence of the same layout.
    pub(crate) fn select(
        &self,
        py: Python<'_>,
        element: &Element,
    ) -> PyResult<(CallbackRoots, Option<Py<CallbackHolder>>)> {
        Self::select_with(py, element, || Ok(self))
    }

    /// Both local layouts and closed scientific Elements are slotless.
    /// Resolve the owning declaration lazily on the first data producer,
    /// never from a child's sibling ordinal or the panel's first layer.
    pub(crate) fn select_with<T: Borrow<Self>>(
        py: Python<'_>,
        element: &Element,
        index: impl FnOnce() -> PyResult<T>,
    ) -> PyResult<(CallbackRoots, Option<Py<CallbackHolder>>)> {
        let layout = component::layout_root(py, element)?;
        let mut pins = Vec::new();
        Self::subtree(py, element, &mut pins, index)?;
        Ok((pins, layout))
    }

    fn subtree<T: Borrow<Self>>(
        py: Python<'_>,
        element: &Element,
        pins: &mut CallbackRoots,
        index: impl FnOnce() -> PyResult<T>,
    ) -> PyResult<()> {
        let mut pending = Vec::new();
        let index = std::cell::LazyCell::new(index);
        let sources = || -> PyResult<&Self> {
            index
                .as_ref()
                .map(Borrow::borrow)
                .map_err(|e| e.clone_ref(py))
        };
        let mut node = element;
        loop {
            for mapping in node.get_mappings() {
                if mapping.expression().has_function() {
                    pins.extend(sources()?.mapping(py, mapping.expression())?);
                }
            }
            if let Some(stat) = node.binding_stat() {
                pins.extend(sources()?.stat(py, stat)?);
            }
            let bindings = node.binding_colors();
            if !matches!(bindings, (None, None)) {
                sources()?.bindings(py, bindings, pins)?;
            }
            match node.kind() {
                ElementKind::Custom { callback, .. } => {
                    sources()?.pin(py, &ElementCallback::Build(callback.clone()), pins)?;
                }
                ElementKind::PixelImage {
                    pixels:
                        PixelData::Scalar {
                            color_scale: Some(scale),
                            ..
                        },
                } => {
                    sources()?.normalization(py, scale.get_normalization(), pins)?;
                }
                ElementKind::PixelImage {
                    pixels: PixelData::Components { scale, .. },
                } => {
                    sources()?.components(py, scale, pins)?;
                }
                _ => {}
            }
            if let Some(children) = node.get_elements() {
                pending
                    .try_reserve(children.len())
                    .map_err(|e| memory(&e))?;
                pending.extend(children.iter().rev());
            } else if let Some(symbol) = node.get_symbol() {
                pending.try_reserve(1).map_err(|e| memory(&e))?;
                pending.push(symbol);
            }
            let Some(next) = pending.pop() else {
                break;
            };
            node = next;
            if let Some(holder) = component::layout_root(py, node)? {
                pins.try_reserve(1).map_err(|e| memory(&e))?;
                pins.push(holder);
            }
        }
        Ok(())
    }
}
