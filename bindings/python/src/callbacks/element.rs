//! Select the GC edges of a native Element snapshot, never its donor's siblings.

use std::collections::HashMap;

use lichtung_plot::{
    elements::{Element, ElementKind, PixelData},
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
    pub(crate) fn index(py: Python<'_>, roots: &'a [Py<CallbackHolder>]) -> PyResult<Self> {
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

    fn data_roots(
        &self,
        py: Python<'_>,
        element: &Element,
        pins: &mut CallbackRoots,
    ) -> PyResult<()> {
        match element.kind() {
            ElementKind::Custom { callback, .. } => {
                self.pin(py, &ElementCallback::Build(callback.clone()), pins)?;
            }
            ElementKind::PixelImage {
                pixels:
                    PixelData::Scalar {
                        color_scale: Some(scale),
                        ..
                    },
            } => {
                self.normalization(py, scale.get_normalization(), pins)?;
            }
            ElementKind::PixelImage {
                pixels: PixelData::Components { scale, .. },
            } => {
                self.components(py, scale, pins)?;
            }
            ElementKind::Point { .. } | ElementKind::Markers { .. } if !self.sources.is_empty() => {
                if let Ok(Some(ColorChannel::Components { scale, .. })) =
                    element.properties().point_color()
                {
                    self.components(py, &scale, pins)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Keep the selected node's layout separate: replacing it must preserve
    /// descendants, including another occurrence of the same layout.
    pub(crate) fn select(
        &self,
        py: Python<'_>,
        element: &Element,
    ) -> PyResult<(CallbackRoots, Option<Py<CallbackHolder>>)> {
        let layout = component::layout_root(py, element)?;
        let mut pins = Vec::new();
        let mut pending = Vec::new();
        let mut node = element;
        loop {
            self.data_roots(py, node, &mut pins)?;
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
        Ok((pins, layout))
    }
}
