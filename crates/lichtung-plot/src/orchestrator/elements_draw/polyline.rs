//! Native polylines connect in source space. Ink and each referencing label
//! use the same commands, including moves at missing coordinate pairs.
use super::{
    resolve_xy_pairs, AuthoredLayer, AuthoredLayerScaleContext, Element, ElementKind, FrameContext,
    Path2D, PlotDescription,
};
use crate::data::InstanceId;
use crate::elements::{ElementRole, LayerSlot};
use crate::{Error, Result};
use std::{cell::OnceCell, collections::HashMap};

struct Route {
    path: Path2D,
    first: Option<usize>,
}

impl Route {
    fn single(
        el: &Element,
        layer: Option<&AuthoredLayer>,
        frame: &FrameContext<'_>,
    ) -> Result<Self> {
        Self::from_rows(coordinates(el, layer, frame).into_iter().enumerate())
    }

    fn from_rows(rows: impl Iterator<Item = (usize, Option<(f64, f64)>)>) -> Result<Self> {
        let mut path = Path2D::new();
        let mut first = None;
        let mut started = false;
        for (index, pair) in rows {
            crate::operation::check()?;
            let Some((x, y)) = pair else {
                started = false;
                continue;
            };
            first.get_or_insert(index);
            path = if started {
                path.line_to(x, y)?
            } else {
                started = true;
                path.move_to(x, y)?
            };
        }
        Ok(Self { path, first })
    }
}

fn coordinates(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    frame: &FrameContext<'_>,
) -> Vec<Option<(f64, f64)>> {
    let ElementKind::Line { x, y } = &el.kind else {
        unreachable!("native polyline leaf")
    };
    resolve_xy_pairs(x.as_deref(), y.as_deref(), layer, frame)
}

/// One slot per referenced declaration in this panel and measurement pass.
/// Either the ink or a forward reference may be the first consumer. The
/// stored leaf identity is independent of order, visibility and siblings.
pub(super) struct Sources(HashMap<InstanceId, OnceCell<Route>>);

impl Sources {
    pub(super) fn new(source: &PlotDescription) -> Self {
        let mut slots = HashMap::new();
        for layer in source
            .added_layers_spec()
            .iter()
            .filter_map(|entry| entry.as_authored())
        {
            for reference in super::authored_declarations(&layer.elements)
                .filter_map(super::label_ops::dependency)
            {
                if reference.role() == ElementRole::Line
                    && matches!(reference.layer_slot(), LayerSlot::Added(_))
                {
                    slots.entry(reference.instance().clone()).or_default();
                }
            }
        }
        Self(slots)
    }

    fn get(
        &self,
        el: &Element,
        layer: &AuthoredLayer,
        frame: &FrameContext<'_>,
    ) -> Result<Option<&Route>> {
        let Some(slot) = self.0.get(&el.id) else {
            return Ok(None);
        };
        if let Some(route) = slot.get() {
            return Ok(Some(route));
        }
        // Attachment excludes split and keyed routes. Keep all input slots in
        // declaration order, including missing rows that terminate a run.
        let route = Route::single(el, Some(layer), frame)?;
        slot.set(route)
            .map_err(|_| Error::Render("duplicate native polyline preparation".into()))?;
        Ok(slot.get())
    }

    pub(super) fn path(
        &self,
        el: &Element,
        layer: &AuthoredLayer,
        frame: &FrameContext<'_>,
    ) -> Result<&Path2D> {
        self.get(el, layer, frame)?
            .map(|route| &route.path)
            .ok_or_else(|| Error::Render("missing native polyline carrier in this panel".into()))
    }
}

pub(super) fn visit(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    mask: Option<&[bool]>,
    frame: &FrameContext<'_>,
    mut draw: impl FnMut(&Path2D, usize, Option<crate::data::GroupKey>) -> Result<()>,
) -> Result<()> {
    if mask.is_none() && layer.is_none_or(|l| l.group.is_none() && l.hue.is_none()) {
        let cached = match (scales, layer) {
            (Some(ctx), Some(layer)) => ctx.lines.native.get(el, layer, frame)?,
            _ => None,
        };
        let owned;
        let route = if let Some(route) = cached {
            route
        } else {
            owned = Route::single(el, layer, frame)?;
            &owned
        };
        if let Some(first) = route.first {
            draw(&route.path, first, None)?;
        }
    } else {
        let coords = coordinates(el, layer, frame);
        let layer = layer.expect("keyed or split line");
        for (indices, key) in super::group_indices_with_keys(coords.len(), layer, mask)? {
            let route = Route::from_rows(indices.into_iter().map(|i| (i, coords[i])))?;
            if let Some(first) = route.first {
                draw(&route.path, first, key.map(crate::data::GroupKey::single))?;
            }
        }
    }
    Ok(())
}
