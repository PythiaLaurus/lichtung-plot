//! A supplemental data set keeps its own slot domain when a host is faceted.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
};

use crate::{
    builder::PlotDescription,
    data::KeyValues,
    elements::{overlay, ViewTarget},
    layout::{FacetBinding, FacetCell, PanelPath, PanelStep},
    Error, Result,
};

#[derive(Clone, Debug, Default)]
pub(crate) enum PointRoute {
    #[default]
    Local,
    Target(ViewTarget),
    Split(Arc<PointSplit>),
}

#[derive(Debug)]
pub(crate) struct PointSplit {
    binding: FacetBinding,
    // Only the immutable independent column index is shared. Host membership
    // is checked afresh, including when a declaration is read and remounted.
    index: OnceLock<HashMap<FacetCell, Vec<usize>>>,
}

impl PointSplit {
    fn index(&self, count: usize) -> Result<&HashMap<FacetCell, Vec<usize>>> {
        let check = |keys: &KeyValues| {
            if keys.len() != count {
                return Err(Error::Data(
                    format!(
                        "point split has {} keys for {count} observations",
                        keys.len()
                    )
                    .into(),
                ));
            }
            Ok(())
        };
        match &self.binding {
            FacetBinding::Wrap(keys) => check(keys)?,
            FacetBinding::Grid { row, column } => {
                check(row)?;
                check(column)?;
            }
        }
        if let Some(slots) = self.index.get() {
            return Ok(slots);
        }
        let mut index = HashMap::<FacetCell, Vec<usize>>::new();
        for slot in 0..count {
            if slot.is_multiple_of(1024) {
                crate::operation::checkpoint()?;
            }
            crate::operation::check()?;
            let key = |values: &KeyValues| {
                values.key_at(slot).ok_or_else(|| {
                    Error::Data(format!("point split contains null at source row {slot}").into())
                })
            };
            let cell = match &self.binding {
                FacetBinding::Wrap(values) => FacetCell::single(key(values)?),
                FacetBinding::Grid { row, column } => FacetCell::grid(key(row)?, key(column)?),
            };
            index
                .try_reserve(1)
                .map_err(|error| Error::Render(format!("point split index: {error}").into()))?;
            let slots = index.entry(cell).or_default();
            if slots.len() == slots.capacity() {
                let grow = slots.len().max(1);
                crate::data::source::reserve_source(slots, grow)?;
            }
            slots.push(slot);
        }
        Ok(self.index.get_or_init(|| index))
    }
}

impl PointRoute {
    pub(crate) fn split(binding: FacetBinding) -> Self {
        Self::Split(Arc::new(PointSplit {
            binding,
            index: OnceLock::new(),
        }))
    }

    pub(crate) fn validate(&self, host: &PlotDescription, count: usize) -> Result<()> {
        match self {
            Self::Local if host.has_facets() => Err(Error::Data(
                "independent point layers require a facet, split, or explicit target".into(),
            )),
            Self::Local => Ok(()),
            Self::Target(target) => {
                overlay::validate_view_target_against_host_plot(host, target, "point layer")?;
                if let ViewTarget::Members(paths) = target {
                    for path in paths {
                        if !matches!(
                            (host.has_facets(), path.steps()),
                            (true, [PanelStep::Facet(_)]) | (false, [])
                        ) {
                            return Err(Error::Data(
                                format!("point layer: expected a plot panel, got {path:?}").into(),
                            ));
                        }
                    }
                }
                Ok(())
            }
            Self::Split(split) => {
                let spec = host
                    .facet_spec()
                    .ok_or_else(|| Error::Data("point split requires a faceted host".into()))?;
                let index = split.index(count)?;
                // Check all requested cells in one traversal of the host. A
                // sparse cross must match both keys on the same observation.
                let mut missing = HashSet::new();
                missing.try_reserve(index.len()).map_err(|error| {
                    Error::Render(format!("point split validation: {error}").into())
                })?;
                for cell in index.keys() {
                    crate::operation::check()?;
                    missing.insert(cell);
                }
                let rows = spec.values().next().expect("facet field").len();
                for row in 0..rows {
                    crate::operation::check()?;
                    if let Some(cell) = spec.original_cell_at(row) {
                        missing.remove(&cell);
                        if missing.is_empty() {
                            return Ok(());
                        }
                    }
                }
                if let Some(cell) = missing.into_iter().min_by_key(|cell| index[*cell][0]) {
                    let slot = index[cell][0];
                    overlay::validate_facet_cell_exists(
                        spec,
                        cell,
                        &format!("point split at source row {slot}"),
                    )?;
                }
                Ok(())
            }
        }
    }

    pub(crate) fn slots(
        &self,
        panel: Option<&PanelPath>,
        count: usize,
    ) -> Result<impl ExactSizeIterator<Item = usize> + '_> {
        let cell = panel.and_then(|p| match p.steps() {
            [PanelStep::Facet(cell)] => Some(cell),
            _ => None,
        });
        let selected: Option<&[usize]> = match self {
            Self::Local => None,
            Self::Target(target) => {
                if target.matches_panel(cell, panel.unwrap_or(&PanelPath::root())) {
                    None
                } else {
                    Some(&[])
                }
            }
            Self::Split(split) => {
                let index = split.index(count)?;
                Some(
                    cell.and_then(|key| index.get(key))
                        .map_or(&[], Vec::as_slice),
                )
            }
        };
        Ok((0..selected.map_or(count, <[usize]>::len))
            .map(move |i| selected.map_or(i, |slots| slots[i])))
    }
}

pub(crate) trait SupplementalLayer {
    fn identity_mut(&mut self) -> &mut crate::data::InstanceId;
    fn check_route(&self, host: &PlotDescription) -> Result<()>;
}

macro_rules! point_routes {
    ($layer:ty, $values:ident) => {
        impl SupplementalLayer for $layer {
            fn identity_mut(&mut self) -> &mut crate::data::InstanceId {
                &mut self.identity
            }
            fn check_route(&self, host: &PlotDescription) -> Result<()> {
                self.route.validate(host, self.$values().len())
            }
        }

        impl $layer {
            /// Place the whole independent layer on one original facet cell.
            #[must_use]
            pub fn facet(self, cell: impl Into<FacetCell>) -> Self {
                self.target(ViewTarget::facet(cell))
            }

            /// Set the destination, using `ViewTarget::each()` to broadcast.
            #[must_use]
            pub fn target(mut self, target: impl Into<ViewTarget>) -> Self {
                self.route = PointRoute::Target(target.into());
                self
            }

            /// Route each independent observation by its own original key or crossed key pair.
            #[must_use]
            pub fn split(mut self, fields: impl Into<FacetBinding>) -> Self {
                self.route = PointRoute::split(fields.into());
                self
            }

            /// Validate this layer's routing and split length against a host
            /// before attaching it. Does not prepare the chart or run callbacks.
            pub fn validate_route<K: crate::kind::Marker>(
                &self,
                host: &crate::Plot<K>,
            ) -> Result<()> {
                self.check_route(host.description())
            }

            /// Explicit whole-layer destination, if any.
            #[must_use]
            pub fn get_target(&self) -> Option<&ViewTarget> {
                if let PointRoute::Target(target) = &self.route {
                    Some(target)
                } else {
                    None
                }
            }

            /// Actual independent split fields, in the layer's source order.
            #[must_use]
            pub fn get_split(&self) -> Option<&FacetBinding> {
                if let PointRoute::Split(split) = &self.route {
                    Some(&split.binding)
                } else {
                    None
                }
            }
        }
    };
}
point_routes!(super::PointLayer, x_values);
point_routes!(super::BarPointLayer, values);
