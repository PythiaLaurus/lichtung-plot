//! Native polylines connect in source space. Ink and each referencing label
//! use the same commands, including moves at missing coordinate pairs.
use super::{
    resolve_xy_pairs, AuthoredLayer, AuthoredLayerScaleContext, Element, ElementKind, FrameContext,
    Path2D, PlotDescription,
};
use crate::data::{GroupKey, InstanceId};
use crate::elements::ops::polyline;
use crate::elements::LayerSlot;
use crate::{Error, Result};
use std::{cell::OnceCell, collections::HashMap};

pub(super) struct Route {
    path: Path2D,
    first: Option<usize>,
    has_segment: bool,
}

impl Route {
    pub(super) fn guide(&self) -> Result<&Path2D> {
        if self.has_segment {
            Ok(&self.path)
        } else {
            Err(Error::Render(
                "native polyline has no retained segments".into(),
            ))
        }
    }

    pub(super) fn layer_xy(
        layer: &AuthoredLayer,
        mask: Option<&[bool]>,
        frame: &FrameContext<'_>,
    ) -> Result<Path2D> {
        let route = Self::single(resolve_xy_pairs(None, None, Some(layer), frame), mask)?;
        route.guide()?;
        Ok(route.path)
    }

    fn single(coords: Vec<Option<(f64, f64)>>, mask: Option<&[bool]>) -> Result<Self> {
        Self::from_rows(
            coords
                .into_iter()
                .enumerate()
                .filter(|(i, _)| mask.is_none_or(|keep| keep.get(*i) == Some(&true))),
        )
    }

    fn from_rows(rows: impl Iterator<Item = (usize, Option<(f64, f64)>)>) -> Result<Self> {
        let mut path = Path2D::new();
        let mut first = None;
        let mut previous = None;
        let mut has_segment = false;
        for (index, pair) in rows {
            crate::operation::check()?;
            let Some((x, y)) = pair else {
                previous = None;
                continue;
            };
            first.get_or_insert(index);
            path = if let Some(prev) = previous.replace((x, y)) {
                has_segment |= prev != (x, y);
                path.line_to(x, y)?
            } else {
                path.move_to(x, y)?
            };
        }
        Ok(Self {
            path,
            first,
            has_segment,
        })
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

/// Retained slots belong to the panel registration, before font admission.
/// Only actual native declarations referenced by a label need a saved partition.
#[derive(Default)]
pub(crate) struct Partitions(HashMap<InstanceId, Partition>);

struct Partition {
    rows: Vec<(Vec<usize>, Option<GroupKey>)>,
    by_key: HashMap<GroupKey, usize>,
    keyed: bool,
}

pub(super) fn partitions(
    n: usize,
    layer: &AuthoredLayer,
    mask: Option<&[bool]>,
) -> Result<Vec<(Vec<usize>, Option<GroupKey>)>> {
    let statistical = layer.statistical_groups();
    super::grouped_indices(n, mask, |i| match statistical {
        Some(groups) => groups.key_at(i),
        None => polyline::column(layer)
            .and_then(|c| c.key_at(i))
            .map(GroupKey::single),
    })
}

impl Partitions {
    pub(crate) fn prepare(
        source: &PlotDescription,
        cell: Option<&crate::layout::FacetCell>,
    ) -> Result<Self> {
        let mut partitions = Self::default();
        for owner in source
            .added_layers_spec()
            .iter()
            .filter_map(|entry| entry.as_authored())
        {
            for label in super::authored_declarations(&owner.elements) {
                let Some(reference) = super::label_ops::dependency(label) else {
                    continue;
                };
                if partitions.0.contains_key(reference.instance()) {
                    continue;
                }
                let Some(native) = super::label_ops::native_line(source, label) else {
                    continue;
                };
                let layer = native.layer;
                let mask = layer.row_mask(cell);
                let n = polyline::rows(layer, native.leaf);
                let mut by_key = HashMap::new();
                let mut rows = Vec::new();
                for (slots, key) in self::partitions(n, layer, mask.as_deref())? {
                    crate::operation::check()?;
                    if let Some(k) = &key {
                        by_key.insert(k.clone(), rows.len());
                    }
                    rows.push((slots, key));
                }
                partitions.0.insert(
                    native.leaf.id.clone(),
                    Partition {
                        rows,
                        by_key,
                        keyed: polyline::column(layer).is_some(),
                    },
                );
            }
        }
        Ok(partitions)
    }

    // Only a single retained route can alias a keyed selection. Anonymous
    // buckets count towards ambiguity, even if they produce no stroke.
    pub(super) fn single_key(&self, id: &InstanceId) -> Option<&GroupKey> {
        let [(_, key)] = self.0.get(id)?.rows.as_slice() else {
            return None;
        };
        key.as_ref()
    }

    pub(super) fn keys(&self, id: &InstanceId) -> Option<impl Iterator<Item = &GroupKey>> {
        Some(self.0.get(id)?.rows.iter().filter_map(|(_, k)| k.as_ref()))
    }
}

/// Coordinates depend on the current measurement's effective frame. Build
/// each leaf's source commands once, whether the label or the ink comes first.
pub(super) struct Sources<'a> {
    pub(super) partitions: &'a Partitions,
    paths: HashMap<InstanceId, OnceCell<Vec<Route>>>,
}

pub(super) struct Routes<'a> {
    partition: &'a Partition,
    routes: &'a [Route],
}

impl<'a> Routes<'a> {
    pub(super) fn keyed(&self) -> impl Iterator<Item = (&'a GroupKey, &'a Route)> {
        self.partition
            .rows
            .iter()
            .zip(self.routes)
            .filter_map(|((_, k), r)| Some((k.as_ref()?, r)))
    }

    pub(super) fn select(
        &self,
        key: Option<&GroupKey>,
        slot: LayerSlot,
        panel: &crate::layout::PanelPath,
    ) -> Result<(Option<&'a GroupKey>, &'a Path2D)> {
        let index = if let Some(key) = key {
            *self.partition.by_key.get(key).ok_or_else(|| {
                Error::Render(
                    format!(
                        "{slot:?} native polyline group {key:?} has no route in panel {panel:?}"
                    )
                    .into(),
                )
            })?
        } else {
            if self.routes.len() > 1 {
                return Err(Error::Render(format!("ambiguous {slot:?} native polyline: {} routes in panel {panel:?}; select an original group or repeat_groups", self.routes.len()).into()));
            }
            if self.routes.is_empty() || (self.partition.keyed && self.partition.by_key.is_empty())
            {
                return Err(Error::Render(
                    format!("{slot:?} native polyline has no addressable route in panel {panel:?}")
                        .into(),
                ));
            }
            0
        };
        let group = self.partition.rows[index].1.as_ref();
        let path = self.routes[index]
            .guide()
            .map_err(|e| e.with_prefix(&format!("{slot:?} group {group:?} in panel {panel:?}")))?;
        Ok((group, path))
    }
}

impl<'a> Sources<'a> {
    pub(super) fn new(partitions: &'a Partitions) -> Self {
        Self {
            partitions,
            paths: partitions
                .0
                .keys()
                .map(|id| (id.clone(), OnceCell::new()))
                .collect(),
        }
    }

    pub(super) fn routes(
        &self,
        el: &Element,
        layer: &AuthoredLayer,
        frame: &FrameContext<'_>,
    ) -> Result<Routes<'_>> {
        let partition =
            self.partitions.0.get(&el.id).ok_or_else(|| {
                Error::Render("missing native polyline carrier in this panel".into())
            })?;
        let slot = &self.paths[&el.id];
        if slot.get().is_none() {
            let coords = coordinates(el, Some(layer), frame);
            let routes = partition
                .rows
                .iter()
                .map(|(rows, _)| Route::from_rows(rows.iter().map(|&i| (i, coords[i]))))
                .collect::<Result<Vec<_>>>()?;
            slot.set(routes)
                .map_err(|_| Error::Render("duplicate native polyline preparation".into()))?;
        }
        Ok(Routes {
            partition,
            routes: slot.get().expect("prepared routes"),
        })
    }
}

pub(super) fn visit(
    el: &Element,
    layer: Option<&AuthoredLayer>,
    scales: Option<&AuthoredLayerScaleContext<'_>>,
    mask: Option<&[bool]>,
    frame: &FrameContext<'_>,
    mut draw: impl FnMut(&Path2D, usize, Option<GroupKey>) -> Result<()>,
) -> Result<()> {
    if let (Some(ctx), Some(layer)) = (scales, layer) {
        if ctx.lines.native.paths.contains_key(&el.id) {
            let routes = ctx.lines.native.routes(el, layer, frame)?;
            for ((_, key), route) in routes.partition.rows.iter().zip(routes.routes) {
                crate::operation::check()?;
                if let Some(first) = route.first {
                    draw(&route.path, first, key.clone())?;
                }
            }
            return Ok(());
        }
    }
    let coords = coordinates(el, layer, frame);
    if layer.is_none_or(|l| polyline::column(l).is_none()) {
        let route = Route::single(coords, mask)?;
        if let Some(first) = route.first {
            draw(&route.path, first, None)?;
        }
    } else {
        let layer = layer.expect("keyed line");
        for (indices, key) in partitions(coords.len(), layer, mask)? {
            let route = Route::from_rows(indices.into_iter().map(|i| (i, coords[i])))?;
            if let Some(first) = route.first {
                draw(&route.path, first, key)?;
            }
        }
    }
    Ok(())
}
