//! Original declaration inventory, independent of renderer column aliases.

use super::{Plot, PlotDescription};
use crate::{
    alpha::AlphaTarget,
    builder::mount::MountEdit,
    data::{
        self, AxisValues, ComponentPathPart, DataComponentInfo, DataDomainInfo, DataDomainRef,
        DataPayload, DataRole, DataRoleInfo, DataSelector, DataValue, DomainSlot, InstanceId,
        KeyValues, PanelColumn, PanelInputs, BAR_UNITS,
    },
    elements::{
        ElementQuery, ElementRef, ElementRole, ElementSnapshot, LayerSlot, OccurrenceIdentity,
    },
    errors::{Diagnostic, DiagnosticKind, DiagnosticReference, ErrorContext, OperationPhase},
    input::PlotInput,
    layout::{PanelPath, PanelStep},
    plots::{HistogramComposite, HistogramGeometry, RaincloudGeometry},
    BooleanValues, CategoryValues, Error, NumericValues, Result,
};

use DataRole as Role;

/// Hash by the actual owner, preserving first-request order for diagnostics.
pub(crate) struct EditBatches<K, V> {
    positions: std::collections::HashMap<K, usize>,
    pub(crate) entries: Vec<(K, V, Vec<ElementRef>)>,
}

impl<K: std::hash::Hash + Eq + Clone, V> EditBatches<K, V> {
    pub(crate) fn new() -> Self {
        Self {
            positions: std::collections::HashMap::new(),
            entries: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, key: K, owner: V, reference: ElementRef) -> Result<()> {
        if let Some(&index) = self.positions.get(&key) {
            let refs = &mut self.entries[index].2;
            crate::layout::fit::reserve_growth(refs, 1, "inset edit batch")?;
            refs.push(reference);
        } else {
            self.positions
                .try_reserve(1)
                .map_err(|e| Error::Render(format!("inset edit index: {e}").into()))?;
            self.positions.insert(key.clone(), self.entries.len());
            crate::layout::fit::reserve_growth(&mut self.entries, 1, "inset edit groups")?;
            self.entries.push((key, owner, vec![reference]));
        }
        Ok(())
    }

    pub(crate) fn references(&self) -> impl Iterator<Item = &ElementRef> {
        self.entries.iter().flat_map(|(_, _, refs)| refs)
    }
}

/// Only the mounted prefix is replayed for edits. The canonical path can
/// additionally select a native region owned by the final declaration.
pub(crate) struct ResolvedInsetPath<'a> {
    pub(crate) plot: &'a PlotDescription,
    pub(crate) occurrence: OccurrenceIdentity,
    pub(crate) canonical_panel: PanelPath,
    pub(crate) inset_slots: PanelPath,
}

impl<D> super::mount::MountedPanel<D> {
    fn record_at(
        &mut self,
        remaining: &[PanelStep],
        keyed: Option<&[PanelStep]>,
        edit: MountEdit<'_>,
    ) -> Result<()> {
        if remaining.is_empty() {
            self.record(edit)?;
        } else if let Some(path) = keyed {
            self.child
                .record_inset_change(remaining, &mut self.inset_edits, path, edit)?;
        }
        Ok(())
    }
}

impl PlotDescription {
    pub(crate) fn renew_role(&mut self, role: DataRole) {
        self.payload_mut()
            .binding_revisions
            .insert(role, InstanceId::new());
        self.refresh_panel_rows();
    }

    /// Extract the primary plot's actual center key columns in canonical role order
    /// for supplied multi-level [`data::IntervalBands`] long-table validation and recipes.
    pub(crate) fn supplied_interval_center_keys(&self) -> Result<Vec<(&'static str, AxisValues)>> {
        let root = PanelPath::root();
        let owner = ElementRef::layer(
            &self.identity,
            &crate::elements::AncestorChain::EMPTY,
            &self.identity,
            &self.identity,
            LayerSlot::Primary,
            &root,
            &root,
        );
        let values = self.primary_layer_data(&owner.declaration());
        let candidates: &[(Role, &'static str)] = match self.kind() {
            crate::plots::PlotKind::PointInterval => &[(Role::Category, "category")],
            _ => &[
                (Role::X, "x"),
                (Role::Group, "group"),
                (Role::Hue, "hue"),
                (Role::FacetRow, "facet_row"),
                (Role::FacetColumn, "facet_column"),
                (Role::FacetWrap, "facet_wrap"),
            ],
        };
        let mut keys = Vec::new();
        for &(role, name) in candidates {
            if let Some(val) = values.iter().find(|v| v.info().role() == Some(role)) {
                keys.push((name, val.axis()?));
            }
        }
        Ok(keys)
    }

    /// Validate any attached long-table [`data::IntervalBands`] against the plot's
    /// actual center key columns.
    pub(crate) fn validate_supplied_interval_bands(&self) -> Result<()> {
        let Some(bands) = self.interval_bands() else {
            return Ok(());
        };
        if !bands.has_long_center_keys() {
            return Ok(());
        }
        let keys = self.supplied_interval_center_keys()?;
        let axes: Vec<AxisValues> = keys.into_iter().map(|(_, ax)| ax).collect();
        bands.validate_center_keys(&axes)
    }

    /// Only the actual observation channels participate. Independent overlays,
    /// supplied geometry and keyed (rather than observation) alpha do not.
    fn common_panel_rows(&self) -> Option<&std::sync::Arc<data::PanelRows>> {
        use crate::{data::DataColumn, scales::ColorChannel};
        if self.has_raw_key_axis() {
            return None;
        }
        let mut columns = self.aligned_columns().ok()?;
        match self.point_color_spec() {
            Some(ColorChannel::Numeric { values, .. }) => columns.push(DataColumn::Numeric(values)),
            Some(ColorChannel::Categorical(v)) => columns.push(DataColumn::Category(v)),
            Some(ColorChannel::Components { values, .. }) => {
                columns.extend(values.iter().map(DataColumn::Numeric));
            }
            Some(ColorChannel::Literal(_) | ColorChannel::Fixed(_)) | None => {}
        }
        if let Some((v, _)) = self.point_size_spec() {
            columns.push(DataColumn::Numeric(v));
        }
        if let Some((v, _)) = self.line_width_spec() {
            columns.push(DataColumn::Numeric(v));
        }
        let labels = self
            .payload
            .point_labels
            .iter()
            .map(|labels| match &labels.original {
                data::LabelValues::Strings(values) => values.vector_source().panel(),
                data::LabelValues::Text(values) => values.source.panel(),
            });
        let channels = columns.into_iter().map(|column| match column {
            DataColumn::Numeric(v) => v.vector_source().panel(),
            DataColumn::Category(v) => v.vector_source().panel(),
            DataColumn::Boolean(v) => v.vector_source().panel(),
            DataColumn::Date(v) => v.vector_source().panel(),
            DataColumn::Instant(v) => v.vector_source().panel(),
            DataColumn::Duration(v) => v.vector_source().panel(),
        });
        let statuses = self
            .payload
            .estimate_status
            .iter()
            .map(|v| v.vector_source().panel());
        let alpha = [AlphaTarget::Point, AlphaTarget::Line, AlphaTarget::Fill]
            .into_iter()
            .filter_map(|target| self.payload.alpha.get(target).get_observations())
            .map(|v| {
                if let Some(n) = v.get_numeric_source() {
                    return n.vector_source().panel();
                }
                match v.get_category_source()? {
                    KeyValues::Strings(keys) => keys.vector_source().panel(),
                    KeyValues::Raw(keys) => keys.vector_source().panel(),
                }
            });
        let weights = self
            .bar_input()
            .and_then(crate::plots::BarInput::weights)
            .into_iter()
            .map(|weights| match weights {
                crate::stats::FitWeights::Numeric(v) => v.vector_source().panel(),
                crate::stats::FitWeights::Frequency(v) => v.vector_source().panel(),
            });
        data::PanelRows::common(
            channels
                .chain(labels)
                .chain(statuses)
                .chain(alpha)
                .chain(weights),
        )
    }

    pub(super) fn refresh_panel_rows(&mut self) {
        // Closed constructor inputs never change on a role setter. A domain
        // can therefore be lost or restored, but never silently substituted.
        let next = self.common_panel_rows();
        if next.is_some() == self.payload.panel_rows.is_some() {
            return;
        }
        let changed = !self.payload.binding_revisions.is_empty();
        let next = next.map(|panel| match &self.payload.source_rows {
            Some(rows) => panel.with_ids(rows),
            None => panel.clone(),
        });
        if changed {
            let explicit = self.payload.source_rows.clone();
            self.prune_source_row_overrides(explicit.as_ref());
            self.renew_domain(DomainSlot::Observations);
        }
        self.payload_mut().panel_rows = next;
    }

    pub(super) fn renew_domain(&mut self, slot: DomainSlot) {
        self.payload_mut()
            .domain_revisions
            .insert(slot, InstanceId::new());
    }

    /// Resolve mounted child selectors from a base plot occurrence.
    pub(crate) fn resolve_inset_path<'a>(
        &'a self,
        base: &OccurrenceIdentity,
        steps: &[PanelStep],
    ) -> Result<ResolvedInsetPath<'a>> {
        // A native region stays on its composite. Only a hosted inset
        // needs a birth identity for this region in its ancestor chain.
        let mut plot = self;
        let mut remaining = steps;
        let mut placement = base.placement.clone();
        let mut ancestors = Vec::new();
        let mut parent = None;
        while let Some((step, rest)) = remaining.split_first() {
            crate::operation::check()?;
            let mount = match step {
                PanelStep::Facet(_) if matches!(rest.first(), Some(PanelStep::Inset(_))) => {
                    plot.check_panel(&remaining[..1])?;
                    parent = Some(step);
                    plot.facet_birth()
                }
                PanelStep::Matrix(..) | PanelStep::Marginal(_) | PanelStep::UpsetAttribute(_) => {
                    let path = PanelPath::from_steps(&remaining[..1]);
                    if let Some((child, birth)) = plot.region_mount(&path)? {
                        plot = child;
                        birth
                    } else if let Some(PanelStep::Inset(slot)) = rest.first() {
                        parent = Some(step);
                        plot.native_inset_birth(&path, *slot)?
                    } else {
                        break;
                    }
                }
                PanelStep::Inset(slot) => {
                    if plot.has_facets() && parent.is_none() {
                        return Err(Error::Data(
                            "inset path requires an occupied parent facet".into(),
                        ));
                    }
                    let inset = plot.inset_at(*slot).ok_or_else(|| {
                        Error::Data(
                            format!(
                                "no actual inset panel at declaration slot {slot} under {:?}",
                                base.declaring_panel.prefixed(&PanelPath::from_steps(
                                    &steps[..steps.len() - remaining.len()]
                                ))
                            )
                            .into(),
                        )
                    })?;
                    plot = match parent.take() {
                        Some(PanelStep::Facet(cell)) => inset.child_at(Some(cell)),
                        Some(region) => Some(inset.edits.get(region).unwrap_or(&inset.child)),
                        None => inset.child_at(None),
                    }
                    .ok_or_else(|| {
                        Error::Data(
                            format!("inset slot {slot} is not attached at {steps:?}").into(),
                        )
                    })?;
                    &inset.identity
                }
                _ => break,
            };
            if remaining.len() == steps.len() {
                let ids = base.ancestors.as_slice();
                let capacity = ids.len().checked_add(steps.len()).ok_or_else(|| {
                    Error::Render("inset ancestor chain length overflowed".into())
                })?;
                crate::data::source::reserve_source(&mut ancestors, capacity)?;
                ancestors.extend_from_slice(ids);
            }
            if !base.declaring_panel.is_root() || remaining.len() < steps.len() {
                ancestors.push(placement);
            }
            placement = mount.clone();
            remaining = rest;
        }
        plot.check_panel(remaining)?;
        let inset_slots = PanelPath::from_steps(&steps[..steps.len() - remaining.len()]);
        let occurrence = if inset_slots.is_root() {
            base.clone()
        } else {
            OccurrenceIdentity {
                root: base.root.clone(),
                ancestors: crate::elements::AncestorChain::from_slice(&ancestors),
                placement,
                declaring_panel: base.declaring_panel.prefixed(&inset_slots),
            }
        };
        let canonical_panel = if remaining.is_empty() {
            occurrence.declaring_panel.clone()
        } else {
            occurrence
                .declaring_panel
                .prefixed(&PanelPath::from_steps(remaining))
        };
        Ok(ResolvedInsetPath {
            plot,
            occurrence,
            canonical_panel,
            inset_slots,
        })
    }

    pub(crate) fn validate_connector_targets(&self, link: &crate::Element) -> Result<()> {
        let base = OccurrenceIdentity::root_plot(self);
        link.validate_connector()?.check_paths(|path, projected| {
            let target = self.resolve_inset_path(&base, path.steps())?;
            if projected
                && target.plot.has_facets()
                && target.canonical_panel == target.occurrence.declaring_panel
            {
                return Err(Error::Data(
                    format!("expected an occupied facet at {path:?}").into(),
                ));
            }
            Ok(())
        })
    }

    fn validate_edited_floats<'a>(
        &self,
        refs: impl IntoIterator<Item = &'a ElementRef>,
    ) -> Result<()> {
        let owner = OccurrenceIdentity::root_plot(self);
        crate::composition::PlotFloatingOccurrence::validate_edited(refs, |path| {
            // A standalone Plot can be assembled before it has a containing Canvas.
            if !path.is_root()
                && !matches!(
                    path.steps(),
                    [
                        PanelStep::Inset(_)
                            | PanelStep::Facet(_)
                            | PanelStep::Matrix(..)
                            | PanelStep::Marginal(_)
                            | PanelStep::UpsetAttribute(_),
                        ..
                    ]
                )
            {
                return Ok(None);
            }
            self.resolve_inset_path(&owner, path.steps())
                .map(|resolved| Some(resolved.plot))
        })
    }

    // Record once at the first keyed occurrence. A single-panel inset
    // already owns its edited child directly; it needs no replay record.
    fn record_inset_change(
        &self,
        remaining: &[PanelStep],
        changes: &mut super::mount::InsetEdits,
        path: &[PanelStep],
        edit: MountEdit<'_>,
    ) -> Result<()> {
        if matches!(edit, MountEdit::FacetControl) {
            return Ok(());
        }
        let leaf = self.resolve_inset_path(&OccurrenceIdentity::root_plot(self), remaining)?;
        changes
            .try_reserve(1)
            .map_err(|e| Error::Render(format!("inset edits: {e}").into()))?;
        changes
            .entry(PanelPath::from_steps(path))
            .or_default()
            .record(leaf.plot, &[], edit)
    }

    pub(crate) fn inset_child_mut<'a>(
        &'a mut self,
        inset_slots: &PanelPath,
        edit: MountEdit<'_>,
    ) -> Result<&'a mut PlotDescription> {
        let mut current = self;
        let mut parent = None;
        let mut keyed = inset_slots
            .steps()
            .iter()
            .position(|s| !matches!(s, PanelStep::Inset(_)))
            .map(|first| &inset_slots.steps()[first..]);
        let mut steps = inset_slots.steps().iter();
        while let Some(step) = steps.next() {
            crate::operation::check()?;
            current = match step {
                PanelStep::Matrix(..) | PanelStep::Marginal(_) | PanelStep::UpsetAttribute(_)
                    if current
                        .region_drawing(&PanelPath::from_steps(std::slice::from_ref(step)))?
                        .is_none() =>
                {
                    parent = Some(step);
                    continue;
                }
                PanelStep::Matrix(x, y) => {
                    let (x, y) = current
                        .matrix_variables()
                        .expect("resolved Matrix")
                        .cell(x, y)?;
                    let panel = current
                        .payload_mut()
                        .matrix_regions
                        .as_mut()
                        .and_then(|r| r.cells.get_mut(&(y, x)))
                        .ok_or_else(|| Error::Data("no mounted Matrix child".into()))?;
                    panel.record_at(steps.as_slice(), keyed.take(), edit)?;
                    &mut panel.child
                }
                PanelStep::Marginal(region) => {
                    let strip = crate::plots::marginal::MarginalStrip::from_region(*region);
                    let panel = current.payload_mut().strips[strip.slot()]
                        .as_mut()
                        .ok_or_else(|| Error::Data("no mounted Marginal child".into()))?;
                    panel.record_at(steps.as_slice(), keyed.take(), edit)?;
                    &mut panel.child
                }
                PanelStep::UpsetAttribute(index) => {
                    let panel = current
                        .payload_mut()
                        .upset_attributes
                        .get_mut(*index)
                        .ok_or_else(|| {
                            Error::Data(format!("no mounted UpSet attribute panel {index}").into())
                        })?;
                    panel.record_at(steps.as_slice(), keyed.take(), edit)?;
                    &mut panel.child
                }
                PanelStep::Facet(_) => {
                    parent = Some(step);
                    continue;
                }
                PanelStep::Inset(slot) => {
                    let list = &mut current.payload_mut().insets;
                    let index = list.binary_search_by_key(slot, |i| i.slot).map_err(|_| {
                        Error::Data(format!("no inset child at declaration slot {slot}").into())
                    })?;
                    let inset = &mut list[index];
                    if let Some(key) = parent.take() {
                        inset
                            .edits
                            .try_reserve(1)
                            .map_err(|e| Error::Render(format!("inset edit: {e}").into()))?;
                        let child = inset
                            .edits
                            .entry(key.clone())
                            .or_insert_with(|| inset.child.clone());
                        if let Some(path) = keyed.take() {
                            child.record_inset_change(
                                steps.as_slice(),
                                &mut inset.changes,
                                path,
                                edit,
                            )?;
                        }
                        child
                    } else {
                        &mut inset.child
                    }
                }
                _ => return Err(Error::Data("invalid mounted plot path".into())),
            };
        }
        Ok(current)
    }

    pub(crate) fn check_panel(&self, steps: &[PanelStep]) -> Result<()> {
        let valid = match steps {
            [] => {
                if let Some(grid) = self.matrix_variables().filter(|grid| grid.is_pairs()) {
                    grid.validate()?;
                }
                true
            }
            [PanelStep::Facet(cell)] => {
                cell.require_raw_levels("panel path")?;
                self.facet_spec()
                    .is_some_and(|facet| facet.contains_cell(cell))
            }
            [PanelStep::Matrix(x, y)] => {
                if let Some(variables) = self.matrix_variables() {
                    variables.cell(x, y)?;
                    true
                } else {
                    false
                }
            }
            [PanelStep::Marginal(_)] => {
                matches!(self.payload.input.as_ref(), PlotInput::Marginal { .. })
            }
            [PanelStep::UpsetAttribute(index)] => *index < self.payload.upset_attributes.len(),
            _ => false,
        };
        if !valid {
            return Err(Error::Data(
                format!("no actual panel at {:?}", PanelPath::from_steps(steps)).into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn primary_layer_data(&self, owner: &ElementRef) -> Vec<DataValue> {
        let mut roles = RoleInventory::new(self, owner);
        roles.primary();
        roles.values
    }

    pub(crate) fn primary_declaration(&self) -> Result<ElementRef> {
        let base = OccurrenceIdentity::root_plot(self);
        crate::elements::ops::root_layer_refs(
            self,
            &base.root,
            &base.ancestors,
            &base.placement,
            &base.declaring_panel,
            &base.declaring_panel,
        )
        .into_iter()
        .find_map(|(owner, _)| (owner.layer_slot() == Some(LayerSlot::Primary)).then_some(owner))
        .ok_or_else(|| Error::Data("missing primary plot layer".into()))
    }

    /// Preserve the primary declaration's real observation columns, roles,
    /// slots and identities as an immutable panel input domain.
    pub(crate) fn primary_panel_inputs(&self) -> Result<PanelInputs> {
        let owner = self.primary_declaration()?;
        let mut roles = RoleInventory::new(self, &owner);
        roles.for_panel = true;
        roles.primary();
        let mut inputs = roles.panel_inputs()?;
        inputs.primary_role = if self.payload.input.grid_primary()?.is_some() {
            Some(Role::Fill)
        } else {
            self.payload.input.wide_primary().map(|(role, _)| role)
        };
        if let Some(rows) = self.configured_source_rows()? {
            inputs = inputs.source_rows(rows.clone())?;
        }
        Ok(inputs)
    }
}

pub(crate) fn point_layer_data(
    layer: &crate::elements::PointLayer,
    owner: &ElementRef,
) -> Vec<DataValue> {
    let mut roles = RoleInventory::added(owner, layer.x_values().len());
    roles.numeric(Role::X, layer.x_values());
    roles.numeric(Role::Y, layer.y_values());
    roles.point_split(layer.get_split());
    if let Some(labels) = layer.bound_labels() {
        roles.labels(&labels.original);
    } else if let Some(labels) = layer.literal_labels() {
        roles.category(Role::Labels, labels);
    }
    roles.values
}

pub(crate) fn bar_point_layer_data(
    layer: &crate::elements::BarPointLayer,
    owner: &ElementRef,
) -> Vec<DataValue> {
    let mut roles = RoleInventory::added(owner, layer.category_values().len());
    roles.axis(Role::Category, layer.category_values());
    roles.numeric(Role::Value, layer.values());
    roles.point_split(layer.get_split());
    if let Some(series) = layer.series_values() {
        roles.category(Role::Series, series);
    }
    roles.values
}

fn geometry_component((name, column): (&str, &AxisValues)) -> DataComponentInfo {
    let path = vec![name.into()];
    match column {
        AxisValues::Numeric(v) => DataComponentInfo::numeric(path, v),
        AxisValues::Category(v) => DataComponentInfo::category(path, v),
        AxisValues::Keys(v) => DataComponentInfo::raw_keys(path, v, None),
        AxisValues::Date(v) => DataComponentInfo::date(path, v),
        AxisValues::Instant(v) => DataComponentInfo::instant(path, v),
        AxisValues::Duration(v) => DataComponentInfo::duration(path, v),
    }
}

// Inline numeric fields have no selector. Keep their own declared units,
// including distinct units at the two ends of the same segment.
fn inline_coordinates(el: &crate::Element) -> Option<crate::elements::Geometry2D> {
    use crate::elements::{ElementKind, Geometry2D};
    let [[start_x, end_x], [start_y, end_y]] = el.get_geometry_units();
    let column = |name: &str, values: &[f64], unit: Option<&crate::units::Unit>| {
        let values = NumericValues::new(name, values.iter().copied());
        AxisValues::Numeric(match unit {
            Some(unit) => values.with_default_unit(unit),
            None => values,
        })
    };
    match &el.kind {
        ElementKind::Point {
            x: Some(a),
            y: Some(b),
        } => Some(Geometry2D::Points(Box::new([
            column("x", a, start_x),
            column("y", b, start_y),
        ]))),
        ElementKind::Segment {
            x0: Some(a),
            y0: Some(b),
            x1: Some(c),
            y1: Some(d),
        } => Some(Geometry2D::Segments(Box::new([
            column("x0", a, start_x),
            column("y0", b, start_y),
            column("x1", c, end_x),
            column("y1", d, end_y),
        ]))),
        _ => None,
    }
}

pub(crate) fn inline_geometry(
    el: &crate::Element,
    owner: Option<&ElementRef>,
    rows: Option<&crate::data::SourceRows>,
) -> Option<DataValue> {
    use crate::elements::{ElementKind, Geometry2D};
    let (payload, n, components) = match &el.kind {
        ElementKind::Path { path } => (DataPayload::Path2D(path.clone()), 1, vec![]),
        ElementKind::Polygon {
            geometry: Geometry2D::MultiPolygon(mp),
        } => (
            DataPayload::MultiPolygon(mp.clone()),
            mp.polygons().len(),
            vec![],
        ),
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => (
            DataPayload::Geometry2D(geometry.clone()),
            geometry.len(),
            geometry.columns().map(geometry_component).collect(),
        ),
        _ => {
            let g = inline_coordinates(el)?;
            let components = g.columns().map(geometry_component).collect();
            let n = g.len();
            (DataPayload::Geometry2D(g), n, components)
        }
    };
    let domain = if let Some(owner) = owner {
        DataDomainInfo::bound(
            DataDomainRef::bound(owner, DomainSlot::Observations, &el.id),
            n,
            rows,
            components,
        )
    } else {
        DataDomainInfo::standalone(el.id.clone(), vec![n], components)
    };
    Some(DataValue::bound(
        Some(Role::Geometry),
        owner,
        &el.id,
        None,
        payload,
        Some(vec![n]),
        None,
        vec![domain],
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "authored layer role inventory covers inline markers, crossbars, and auxiliary bindings"
)]
pub(crate) fn authored_layer_data(
    layer: &crate::elements::AuthoredLayer,
    owner: &ElementRef,
    host: Option<&PlotDescription>,
) -> Vec<DataValue> {
    let mut roles = RoleInventory::added(owner, layer.row_count().unwrap_or(0));
    let marker_fallback = layer.single_markers();
    // A statistical layer's original inputs may have different dimensions
    // from its display coordinates. Only explicit input units apply to them.
    let sources = host
        .filter(|_| layer.stat.is_none())
        .map_or([None; 2], |host| layer.binding_sources(host));
    roles.authored_sources = sources;
    if let (Some(host), Some((x, y, _))) = (host, marker_fallback) {
        let markers = layer.marker_sources(host, [x, y]);
        for (i, column) in [&layer.x, &layer.y].into_iter().enumerate() {
            if column.is_none() {
                roles.authored_sources[i] = markers[i];
            }
        }
    }
    roles.explicit_rows = layer
        .source_rows
        .clone()
        .or_else(|| marker_fallback.and_then(|(_, _, sr)| sr.cloned()));
    roles.authored_revisions = Some(&layer.binding_revisions);
    let inline_crossbar = {
        let mut crossbars = crate::elements::ops::authored_declarations(&layer.elements)
            .filter_map(|el| el.get_crossbar());
        let first = crossbars.next();
        if crossbars.next().is_none() {
            first
        } else {
            None
        }
    };
    if let Some(mut geometry) = layer.bound_geometry() {
        geometry.inherit_units(sources);
        let fields = geometry.columns().map(geometry_component).collect();
        let domain = roles.domain(DomainSlot::Observations, geometry.len(), fields);
        roles.push(
            Role::Geometry,
            DataPayload::Geometry2D(geometry),
            Some(vec![roles.length]),
            None,
            vec![domain],
        );
    } else if let [element] = layer.elements.as_slice() {
        roles.values.extend(inline_geometry(
            element,
            Some(owner),
            layer.source_rows.as_ref(),
        ));
    }
    if layer.coordinate_binding != crate::elements::scene::CoordinateBinding::Geometry {
        if let Some(x) = layer
            .x
            .as_ref()
            .or_else(|| marker_fallback.map(|(x, _, _)| x))
            .or_else(|| inline_crossbar.and_then(|s| s.x.as_ref()))
        {
            roles.axis(Role::X, x);
        }
        if let Some(y) = layer
            .y
            .as_ref()
            .or_else(|| marker_fallback.map(|(_, y, _)| y))
        {
            roles.axis(Role::Y, y);
        }
    }
    roles.authored_sources = sources;
    visit_auxiliary_columns(layer, |role, column| {
        if layer.coordinate_binding != crate::elements::scene::CoordinateBinding::Geometry
            || !matches!(role, Role::X0 | Role::X1 | Role::Y0 | Role::Y1)
        {
            roles.axis(role, &column);
        }
    });
    if let Some(spec) = inline_crossbar {
        if layer.lower.is_none() {
            if let Some(lo) = &spec.lower {
                roles.axis(Role::Lower, &AxisValues::Numeric(lo.clone()));
            }
        }
        if layer.middle.is_none() {
            if let Some(mid) = &spec.middle {
                roles.axis(Role::Middle, &AxisValues::Numeric(mid.clone()));
            }
        }
        if layer.upper.is_none() {
            if let Some(hi) = &spec.upper {
                roles.axis(Role::Upper, &AxisValues::Numeric(hi.clone()));
            }
        }
        if layer.notch_lower.is_none() {
            if let Some(nlo) = &spec.notch_lower {
                roles.axis(Role::NotchLower, &AxisValues::Numeric(nlo.clone()));
            }
        }
        if layer.notch_upper.is_none() {
            if let Some(nhi) = &spec.notch_upper {
                roles.axis(Role::NotchUpper, &AxisValues::Numeric(nhi.clone()));
            }
        }
    }
    if let Some(width) = layer
        .body_width
        .as_ref()
        .or_else(|| inline_crossbar.and_then(|s| s.body_width.as_ref()))
        .cloned()
    {
        let quantity = width.get_value().clone();
        if matches!(quantity, data::QuantityValues::Scalar(_)) {
            roles.push(
                Role::BodyWidth,
                DataPayload::MarkWidth(width),
                None,
                None,
                Vec::new(),
            );
        } else {
            roles.quantity_control(
                Role::BodyWidth,
                DataPayload::MarkWidth(width),
                &quantity,
                vec!["get_value".into()],
            );
        }
    }
    // These observation roles are available to sample callbacks and
    // summaries, but cannot be passed through by point reductions.
    if let Some(crate::stats::FitWeights::Frequency(values)) = &layer.weights {
        roles.simple(
            Role::Weights,
            DataPayload::Integer(values.clone()),
            DataComponentInfo::integer(vec![], values),
            values.len(),
        );
    }
    if let Some(units) = &layer.sampling_units {
        roles.category(Role::SamplingUnits, units);
    }
    if let Some(grid) = layer
        .stat
        .as_ref()
        .and_then(|s| s.density_spec()?.grid.as_ref())
    {
        roles.density_grid(grid);
    }
    roles.values
}

/// The point-reduction schema and the input inventory must traverse the same
/// bindings in the same order. The primary pair has a marker fallback above.
pub(crate) fn visit_auxiliary_columns(
    layer: &crate::elements::AuthoredLayer,
    mut visit: impl FnMut(Role, AxisValues),
) {
    for (role, column) in [
        (Role::X0, &layer.x0),
        (Role::Y0, &layer.y0),
        (Role::X1, &layer.x1),
        (Role::Y1, &layer.y1),
    ] {
        if let Some(values) = column {
            visit(role, values.clone());
        }
    }
    if let Some(h) = &layer.hue {
        visit(Role::Hue, AxisValues::Category(h.clone()));
    }
    if let Some(g) = &layer.group {
        visit(Role::Group, AxisValues::Category(g.clone()));
    }
    if let Some(l) = &layer.lower {
        visit(Role::Lower, AxisValues::Numeric(l.clone()));
    }
    if let Some(m) = &layer.middle {
        visit(Role::Middle, AxisValues::Numeric(m.clone()));
    }
    if let Some(u) = &layer.upper {
        visit(Role::Upper, AxisValues::Numeric(u.clone()));
    }
    if let Some(nl) = &layer.notch_lower {
        visit(Role::NotchLower, AxisValues::Numeric(nl.clone()));
    }
    if let Some(nu) = &layer.notch_upper {
        visit(Role::NotchUpper, AxisValues::Numeric(nu.clone()));
    }
    if let Some(t) = &layer.text {
        visit(Role::Text, AxisValues::Category(t.clone()));
    }
    if let Some(r) = &layer.arc_radius {
        visit(Role::Radius, AxisValues::Numeric(r.clone()));
    }
    if let Some(s) = &layer.arc_start {
        visit(Role::Start, AxisValues::Numeric(s.clone()));
    }
    if let Some(e) = &layer.arc_end {
        visit(
            if layer.arc_is_sweep {
                Role::Sweep
            } else {
                Role::Stop
            },
            AxisValues::Numeric(e.clone()),
        );
    }
    if let Some(crate::stats::FitWeights::Numeric(weights)) = &layer.weights {
        visit(Role::Weights, AxisValues::Numeric(weights.clone()));
    }
    if let Some(key) = &layer.compare_key {
        visit(Role::CompareKey, key.clone());
    }
    if let Some(sp) = &layer.split {
        visit(Role::Split, AxisValues::Category(sp.clone()));
    }
    if let Some(spc) = &layer.split_col {
        visit(Role::FacetColumn, AxisValues::Category(spc.clone()));
    }

    if let Some(pc) = &layer.point_color {
        match pc {
            crate::scales::ColorChannel::Numeric { values, .. } => {
                visit(Role::PointColor, AxisValues::Numeric(values.clone()));
            }
            crate::scales::ColorChannel::Categorical(cats) => {
                visit(Role::PointColor, AxisValues::Category(cats.clone()));
            }
            crate::scales::ColorChannel::Components { .. }
            | crate::scales::ColorChannel::Literal(_)
            | crate::scales::ColorChannel::Fixed(_) => {}
        }
    }
    if let Some((ps, _)) = &layer.point_size {
        visit(Role::PointSize, AxisValues::Numeric(ps.clone()));
    }
    if let Some((lw, _)) = &layer.line_width {
        visit(Role::LineWidth, AxisValues::Numeric(lw.clone()));
    }
}

struct RoleInventory<'a> {
    authored_sources: [Option<&'a crate::units::Unit>; 2],
    description: Option<&'a PlotDescription>,
    authored_revisions: Option<&'a std::collections::HashMap<DataRole, InstanceId>>,
    owner: &'a ElementRef,
    length: usize,
    explicit_rows: Option<crate::data::SourceRows>,
    independent: Option<&'a data::RawKey>,
    values: Vec<DataValue>,
    // A panel consumes the complete authored category, including display
    // labels. Ordinary role inspection exposes the original key vector.
    for_panel: bool,
}

impl<'a> RoleInventory<'a> {
    fn new(description: &'a PlotDescription, owner: &'a ElementRef) -> Self {
        Self {
            description: Some(description),
            authored_sources: [None; 2],
            authored_revisions: None,
            owner,
            length: description.row_count(),
            explicit_rows: None,
            independent: None,
            values: Vec::new(),
            for_panel: false,
        }
    }

    fn added(owner: &'a ElementRef, length: usize) -> Self {
        Self {
            description: None,
            authored_sources: [None; 2],
            authored_revisions: None,
            owner,
            length,
            explicit_rows: None,
            independent: None,
            values: Vec::new(),
            for_panel: false,
        }
    }

    fn revision(&self, role: DataRole) -> &InstanceId {
        if let Some(description) = self.description {
            if let Some(revision) = description.payload.binding_revisions.get(&role) {
                return revision;
            }
        }
        if let Some(revs) = self.authored_revisions {
            if let Some(revision) = revs.get(&role) {
                return revision;
            }
        }
        self.owner.instance()
    }

    fn density_grid(&mut self, grid: &crate::data::EvaluationGrid) {
        let x = grid.density_points().expect("validated density grid");
        let domain = self.domain(
            DomainSlot::EvaluationGrid,
            x.len(),
            vec![DataComponentInfo::numeric(vec!["points".into()], x)],
        );
        self.push(
            Role::EvaluationGrid,
            DataPayload::EvaluationGrid(grid.clone()),
            None,
            None,
            vec![domain],
        );
    }

    fn domain(
        &self,
        slot: DomainSlot,
        length: usize,
        components: Vec<DataComponentInfo>,
    ) -> DataDomainInfo {
        let mut revision = self.owner.instance();
        let mut rows = None;
        if let Some(description) = self.description {
            if let Some(actual) = description.payload.domain_revisions.get(&slot) {
                revision = actual;
            }
            if matches!(
                slot,
                DomainSlot::Observations | DomainSlot::SetEntries | DomainSlot::DependenceGrid
            ) {
                rows = description.source_row_map();
            } else if slot == DomainSlot::Cells(Role::TrueLabels) {
                rows = description.bound_row_ids();
            }
        } else if slot == DomainSlot::Observations {
            rows = self.explicit_rows.as_ref();
        } else if slot == DomainSlot::EvaluationGrid {
            revision = self.revision(Role::EvaluationGrid);
        }
        let mut reference = DataDomainRef::bound(self.owner, slot, revision);
        if let Some(key) = self.independent {
            reference = reference.in_group(key);
            rows = self.explicit_rows.as_ref();
        }
        DataDomainInfo::bound(reference, length, rows, components)
    }

    fn push(
        &mut self,
        role: Role,
        payload: DataPayload,
        shape: Option<Vec<usize>>,
        name: Option<&str>,
        domains: Vec<DataDomainInfo>,
    ) {
        self.values.push(DataValue::bound(
            Some(role),
            Some(self.owner),
            self.revision(role),
            self.description.map(PlotDescription::kind),
            payload,
            shape,
            name,
            domains,
        ));
    }

    fn simple(
        &mut self,
        role: Role,
        payload: DataPayload,
        component: DataComponentInfo,
        length: usize,
    ) {
        let mut payload = payload;
        // Readback after an explicit rebind must not revive the previous IDs
        // when the native column is passed to another constructor.
        if let Some(panel) = self
            .description
            .filter(|_| self.independent.is_none())
            .and_then(|plot| {
                plot.payload.source_rows.as_ref()?;
                plot.payload.panel_rows.as_ref()
            })
        {
            match &mut payload {
                DataPayload::Numeric(v) => v.bind_panel(panel),
                DataPayload::Category(v) => v.bind_panel(panel),
                DataPayload::Boolean(v) => v.bind_panel(panel),
                _ => {}
            }
        }
        let name = component.name().map(str::to_owned);
        let slot = if matches!(role, Role::Category | Role::Series)
            && self
                .description
                .and_then(PlotDescription::bar_input)
                .and_then(crate::plots::BarInput::matrix)
                .is_some()
        {
            DomainSlot::Variable(role, 0)
        } else if matches!(
            role,
            Role::TrueLabels | Role::PredictedLabels | Role::Weights
        ) && self
            .description
            .is_some_and(|p| p.kind() == crate::plots::PlotKind::ConfusionMatrix)
        {
            DomainSlot::Cells(Role::TrueLabels)
        } else {
            DomainSlot::Observations
        };
        let domain = self.domain(
            slot,
            if matches!(slot, DomainSlot::Variable(..)) {
                length
            } else {
                self.length
            },
            vec![component],
        );
        self.push(
            role,
            payload,
            Some(vec![length]),
            name.as_deref(),
            vec![domain],
        );
    }

    fn numeric(&mut self, role: Role, values: &NumericValues) {
        if let Some(variables) = values.variable_units().filter(|_| !self.for_panel) {
            let domain = self.domain(
                DomainSlot::Observations,
                self.length,
                vec![DataComponentInfo::numeric(vec![], values)],
            );
            let mut domains = vec![domain];
            domains.extend(
                variables
                    .variables()
                    .iter()
                    .enumerate()
                    .map(|(index, variable)| {
                        self.domain(
                            DomainSlot::Variable(role, index),
                            variable.values.len(),
                            vec![DataComponentInfo::numeric(
                                vec![
                                    "variables".into(),
                                    ComponentPathPart::Key(variable.key.clone()),
                                    "values".into(),
                                ],
                                &variable.values,
                            )],
                        )
                    }),
            );
            self.push(
                role,
                DataPayload::Variables(variables.clone()),
                None,
                Some(values.name()),
                domains,
            );
            return;
        }
        let original = if values.get_unit().is_some() && !values.unspecified_temperature() {
            values.clone()
        } else if let Some(unit) = self
            .description
            .and_then(|plot| plot.original_measurement_unit(values))
            .or_else(|| {
                match role {
                    Role::X | Role::X0 | Role::X1 | Role::Samples => self.authored_sources[0],
                    Role::Y | Role::Y0 | Role::Y1 | Role::Lower | Role::Upper | Role::Value => {
                        self.authored_sources[1]
                    }
                    _ => None,
                }
                .cloned()
            })
        {
            values.with_default_unit(&unit)
        } else {
            values.clone()
        };
        let component = DataComponentInfo::numeric(vec![], &original);
        self.simple(
            role,
            DataPayload::Numeric(original),
            component,
            values.len(),
        );
    }

    fn labels(&mut self, labels: &data::LabelValues) {
        match labels {
            data::LabelValues::Strings(v) => self.category(Role::Labels, v),
            data::LabelValues::Text(v) => self.simple(
                Role::Labels,
                DataPayload::TextValues(v.clone()),
                DataComponentInfo::text_values(v),
                v.len(),
            ),
        }
    }

    fn point_split(&mut self, split: Option<&crate::layout::FacetBinding>) {
        let mut add = |role, values: &KeyValues| match values {
            KeyValues::Strings(v) => self.category(role, v),
            KeyValues::Raw(v) => {
                let field = v.get_source().selected_keys().and_then(|keys| match keys {
                    [key] => Some(key),
                    _ => None,
                });
                self.simple(
                    role,
                    DataPayload::RawKeys(v.clone()),
                    DataComponentInfo::raw_keys(vec![], v, field),
                    v.len(),
                );
            }
        };
        match split {
            None => {}
            Some(crate::layout::FacetBinding::Wrap(v)) => add(Role::Split, v),
            Some(crate::layout::FacetBinding::Grid { row, column }) => {
                add(Role::Split, row);
                add(Role::FacetColumn, column);
            }
        }
    }

    fn category(&mut self, role: Role, values: &CategoryValues) {
        let payload = if self.for_panel {
            DataPayload::Category(values.clone())
        } else {
            match values.key_values() {
                KeyValues::Strings(values) => DataPayload::Category(values),
                KeyValues::Raw(values) => DataPayload::RawKeys(values),
            }
        };
        self.simple(
            role,
            payload,
            DataComponentInfo::category(vec![], values),
            values.len(),
        );
    }

    fn boolean(&mut self, role: Role, values: &BooleanValues) {
        self.simple(
            role,
            DataPayload::Boolean(values.clone()),
            DataComponentInfo::boolean(vec![], values),
            values.len(),
        );
    }

    fn axis(&mut self, role: Role, values: &AxisValues) {
        match values {
            AxisValues::Numeric(values) => self.numeric(role, values),
            AxisValues::Category(values) => self.category(role, values),
            AxisValues::Keys(values) => self.simple(
                role,
                DataPayload::RawKeys(values.clone()),
                DataComponentInfo::raw_keys(vec![], values, None),
                values.len(),
            ),
            AxisValues::Date(values) => self.simple(
                role,
                DataPayload::Date(values.clone()),
                DataComponentInfo::date(vec![], values),
                values.len(),
            ),
            AxisValues::Instant(values) => self.simple(
                role,
                DataPayload::Instant(values.clone()),
                DataComponentInfo::instant(vec![], values),
                values.len(),
            ),
            AxisValues::Duration(values) => self.simple(
                role,
                DataPayload::Duration(values.clone()),
                DataComponentInfo::duration(vec![], values),
                values.len(),
            ),
        }
    }

    fn independent_group(
        &self,
        key: &'a data::RawKey,
        offset: usize,
        len: usize,
    ) -> RoleInventory<'a> {
        let plot = self.description.expect("independent input");
        let [x_side, y_side] = plot.payload.axis_order.pair([0, 1]);
        let mut group = RoleInventory::new(plot, self.owner);
        group.independent = Some(key);
        group.length = len;
        group.authored_sources = [plot.input_unit(x_side), plot.input_unit(y_side)];
        group.explicit_rows = plot
            .source_row_map()
            .and_then(|rows| rows.window(offset, len));
        group
    }

    fn sample_inputs(
        &mut self,
        role: Role,
        values: &NumericValues,
        weights: Option<&NumericValues>,
    ) {
        let parts = self
            .description
            .and_then(|plot| plot.input_ref().sample_sets())
            .filter(|_| !self.for_panel);
        if let Some(parts) = parts {
            let mut offset = 0;
            for set in parts {
                let mut group = self.independent_group(&set.key, offset, set.values.len());
                group.numeric(role, &set.values);
                if let Some(w) = &set.weights {
                    group.numeric(Role::Weights, w);
                }
                self.values.extend(group.values);
                offset += set.values.len();
            }
        } else {
            self.numeric(role, values);
            if let Some(w) = weights {
                self.numeric(Role::Weights, w);
            }
        }
    }

    fn independent_paths(&mut self, parts: &'a [crate::input::series::PathSeries]) {
        let mut offset = 0;
        for (key, x, y) in parts {
            let mut group = self.independent_group(key, offset, x.len());
            group.axis(Role::X, x);
            group.axis(Role::Y, y);
            self.values.extend(group.values);
            offset += x.len();
        }
    }

    fn stack_inputs(&mut self, input: &crate::plots::stackplot::StackInput) {
        use crate::plots::stackplot::Origin;
        // Independent operands and matrix rows have their own domains. Keep
        // each measured unit, applying declarations only to bare inputs.
        let plot = self.description.expect("stackplot input");
        let [x_side, y_side] = plot.payload.axis_order.pair([0, 1]);
        let coordinate = |x: &AxisValues| match (x, plot.input_unit(x_side)) {
            (AxisValues::Numeric(n), Some(u)) => AxisValues::Numeric(n.with_default_unit(u)),
            _ => x.clone(),
        };
        let value = |v: &NumericValues| match plot.input_unit(y_side) {
            Some(u) => v.with_default_unit(u),
            None => v.clone(),
        };
        if self.for_panel || matches!(input.origin, Origin::Long) {
            self.axis(Role::X, &coordinate(&input.x));
            self.numeric(Role::Value, &value(&input.value));
            self.category(Role::Series, &input.series);
            return;
        }
        match &input.origin {
            Origin::Long => unreachable!(),
            Origin::Matrix(x, keys, t, _) => {
                let x_component =
                    DataComponentInfo::captured("x", &DataPayload::Axis(coordinate(x)))
                        .expect("quantitative stack axis");
                let x_domain =
                    self.domain(DomainSlot::Variable(Role::X, 0), x.len(), vec![x_component]);
                self.push(
                    Role::X,
                    DataPayload::Axis(coordinate(x)),
                    Some(vec![x.len()]),
                    Some(x.name()),
                    vec![x_domain],
                );
                let key_domain = self
                    .domain(
                        DomainSlot::Variable(Role::Series, 0),
                        keys.len(),
                        vec![DataComponentInfo::raw_keys(vec![], keys, None)],
                    )
                    .with_keys(keys);
                self.push(
                    Role::Series,
                    DataPayload::RawKeys(keys.clone()),
                    Some(vec![keys.len()]),
                    Some(keys.name()),
                    vec![key_domain],
                );
                let cells = self
                    .domain(
                        DomainSlot::Cells(Role::Value),
                        t.len(),
                        vec![DataComponentInfo::numeric(vec![], &value(&input.value))],
                    )
                    .rectangular(t.shape());
                self.push(
                    Role::Value,
                    DataPayload::Array(data::ArrayValues::F64D2(t.clone())),
                    Some(t.shape().to_vec()),
                    Some(input.value.name()),
                    vec![cells],
                );
            }
            Origin::Series(parts) => {
                let mut axes = Vec::new();
                let mut values = Vec::new();
                for (i, (key, x, v)) in parts.iter().enumerate() {
                    let path = vec![ComponentPathPart::Key(key.clone())];
                    let xc = DataComponentInfo::captured_at(
                        path.clone(),
                        &DataPayload::Axis(coordinate(x)),
                    )
                    .expect("quantitative stack axis");
                    let vc = DataComponentInfo::numeric(path, &value(v));
                    axes.push(self.domain(DomainSlot::Variable(Role::X, i), x.len(), vec![xc]));
                    values.push(self.domain(
                        DomainSlot::Variable(Role::Value, i),
                        v.len(),
                        vec![vc],
                    ));
                }
                self.push(
                    Role::X,
                    DataPayload::Axis(coordinate(&input.x)),
                    None,
                    Some(input.x.name()),
                    axes,
                );
                self.push(
                    Role::Value,
                    DataPayload::Numeric(value(&input.value)),
                    None,
                    Some(input.value.name()),
                    values,
                );
                self.category(Role::Series, &input.series);
            }
        }
    }

    fn indicator_scalar(
        &mut self,
        role: Role,
        slot: DomainSlot,
        scalar: &crate::input::indicator::IndicatorScalar,
        fallback_unit: Option<&crate::units::Unit>,
    ) {
        let unit = scalar.get_unit().or(fallback_unit);
        let (payload, component) = match scalar.value() {
            crate::input::indicator::IndicatorNumberValue::Float(v) => (
                DataPayload::NumericScalar(*v),
                DataComponentInfo::numeric_scalar(vec![], unit),
            ),
            crate::input::indicator::IndicatorNumberValue::Integer(int) => (
                DataPayload::IntegerScalar(int.clone()),
                DataComponentInfo::integer_scalar(vec![], unit),
            ),
        };
        let rev_default = self.revision(role);
        let revision = self
            .description
            .and_then(|d| d.payload.domain_revisions.get(&slot))
            .unwrap_or(rev_default);
        let reference = DataDomainRef::bound(self.owner, slot, revision);
        let domain = DataDomainInfo::scalar(reference, component);
        self.push(role, payload, Some(vec![]), None, vec![domain]);
    }

    fn indicator_source(
        &mut self,
        role: Role,
        scalar_slot: DomainSlot,
        column_slot: DomainSlot,
        source: &crate::input::indicator::IndicatorSource,
        fallback_unit: Option<&crate::units::Unit>,
    ) {
        match source {
            crate::input::indicator::IndicatorSource::Scalar(scalar) => {
                self.indicator_scalar(role, scalar_slot, scalar, fallback_unit);
            }
            crate::input::indicator::IndicatorSource::NumericColumn { values, .. } => {
                let original = if values.get_unit().is_some() && !values.unspecified_temperature() {
                    values.clone()
                } else if let Some(unit) = fallback_unit {
                    values.with_default_unit(unit)
                } else {
                    values.clone()
                };
                let component = DataComponentInfo::numeric(vec![], &original);
                if column_slot == DomainSlot::Observations {
                    self.simple(
                        role,
                        DataPayload::Numeric(original),
                        component,
                        values.len(),
                    );
                } else {
                    let name = component.name().map(str::to_owned);
                    let rev_default = self.revision(role);
                    let revision = self
                        .description
                        .and_then(|d| d.payload.domain_revisions.get(&column_slot))
                        .unwrap_or(rev_default);
                    let reference = DataDomainRef::bound(self.owner, column_slot, revision);
                    let rows = self
                        .description
                        .and_then(PlotDescription::source_row_map)
                        .filter(|r| r.len() == values.len());
                    let domain =
                        DataDomainInfo::bound(reference, values.len(), rows, vec![component]);
                    self.push(
                        role,
                        DataPayload::Numeric(original),
                        Some(vec![values.len()]),
                        name.as_deref(),
                        vec![domain],
                    );
                }
            }
            crate::input::indicator::IndicatorSource::IntegerColumn { values, .. } => {
                let component =
                    DataComponentInfo::integer(vec![], values).with_unit(fallback_unit.cloned());
                if column_slot == DomainSlot::Observations {
                    self.simple(
                        role,
                        DataPayload::Integer(values.clone()),
                        component,
                        values.len(),
                    );
                } else {
                    let name = component.name().map(str::to_owned);
                    let rev_default = self.revision(role);
                    let revision = self
                        .description
                        .and_then(|d| d.payload.domain_revisions.get(&column_slot))
                        .unwrap_or(rev_default);
                    let reference = DataDomainRef::bound(self.owner, column_slot, revision);
                    let rows = self
                        .description
                        .and_then(PlotDescription::source_row_map)
                        .filter(|r| r.len() == values.len());
                    let domain =
                        DataDomainInfo::bound(reference, values.len(), rows, vec![component]);
                    self.push(
                        role,
                        DataPayload::Integer(values.clone()),
                        Some(vec![values.len()]),
                        name.as_deref(),
                        vec![domain],
                    );
                }
            }
        }
    }

    fn indicator_inputs(
        &mut self,
        plot: &PlotDescription,
        input: &crate::input::indicator::IndicatorInput,
    ) {
        let spec = plot.indicator_spec();
        match input {
            crate::input::indicator::IndicatorInput::Value {
                value, reference, ..
            } => {
                let val_col_slot = if value.is_column() {
                    DomainSlot::Observations
                } else {
                    DomainSlot::IndicatorValue
                };
                self.indicator_source(
                    Role::Value,
                    DomainSlot::IndicatorValue,
                    val_col_slot,
                    value,
                    spec.unit.as_ref(),
                );
                if let Some(ref_src) = reference {
                    let ref_fallback = spec.reference_unit.as_ref().or_else(|| {
                        (value.unit().is_none())
                            .then_some(spec.unit.as_ref())
                            .flatten()
                    });
                    self.indicator_source(
                        Role::Reference,
                        DomainSlot::IndicatorReference,
                        DomainSlot::IndicatorReference,
                        ref_src,
                        ref_fallback,
                    );
                }
            }
            crate::input::indicator::IndicatorInput::DeltaValue { delta, .. } => {
                self.indicator_scalar(
                    Role::DeltaValue,
                    DomainSlot::IndicatorDelta,
                    delta,
                    spec.unit.as_ref(),
                );
            }
        }
    }

    fn bounds(&mut self, bounds: &data::Bounds) {
        self.numeric(Role::Lower, bounds.lower());
        self.numeric(Role::Upper, bounds.upper());
    }

    fn supplied_intervals(&mut self, intervals: &crate::input::SuppliedIntervals) {
        match intervals {
            crate::input::SuppliedIntervals::Single(bounds) => self.bounds(bounds),
            crate::input::SuppliedIntervals::Levels(bands) => self.interval_bands(bands),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "registers independent levels and bounds domains across Matrix, Wide, and Long IntervalBands provenances"
    )]
    fn interval_bands(&mut self, bands: &data::IntervalBands) {
        use crate::data::interval_bands::IntervalBandsProvenance;

        let k = bands.level_count();
        let n = bands.len();
        let shape = vec![k, n];
        let effective_unit = bands.get_unit().cloned().or_else(|| {
            let plot = self.description?;
            let logical_value_side = match plot.kind() {
                crate::plots::PlotKind::PointInterval => 0,
                _ => 1,
            };
            let display_side = plot.payload.axis_order.pair([0, 1])[logical_value_side];
            plot.source_unit(display_side).cloned()
        });
        let levels_domain = self
            .domain(
                DomainSlot::IntervalLevels,
                k,
                vec![DataComponentInfo::numeric(
                    vec!["levels".into()],
                    bands.levels(),
                )],
            )
            .with_keys(&bands.level_keys);

        let bounds_domain = match bands.provenance() {
            IntervalBandsProvenance::Matrix(sources) => self
                .domain(
                    DomainSlot::IntervalCells,
                    k * n,
                    vec![
                        DataComponentInfo::ndarray_2d(
                            vec!["lower".into()],
                            Some("lower"),
                            bands.lower(),
                            &sources[0],
                            effective_unit.as_ref(),
                        ),
                        DataComponentInfo::ndarray_2d(
                            vec!["upper".into()],
                            Some("upper"),
                            bands.upper(),
                            &sources[1],
                            effective_unit.as_ref(),
                        ),
                    ],
                )
                .rectangular([k, n]),
            IntervalBandsProvenance::Wide(cols) => {
                let plot_panel = self
                    .description
                    .and_then(|plot| plot.payload.panel_rows.as_ref());
                let primary_table_source: Option<&data::DataSourceRef> =
                    self.description.and_then(|plot| {
                        let aligned = plot.aligned_columns().ok()?;
                        let mut refs = aligned.into_iter().map(|col| match col {
                            crate::data::DataColumn::Numeric(v) => {
                                v.vector_source().info().reference()
                            }
                            crate::data::DataColumn::Category(v) => {
                                v.vector_source().info().reference()
                            }
                            crate::data::DataColumn::Boolean(v) => {
                                v.vector_source().info().reference()
                            }
                            crate::data::DataColumn::Date(v) => {
                                v.vector_source().info().reference()
                            }
                            crate::data::DataColumn::Instant(v) => {
                                v.vector_source().info().reference()
                            }
                            crate::data::DataColumn::Duration(v) => {
                                v.vector_source().info().reference()
                            }
                        });
                        let first = refs.next()?;
                        let shares_table = refs.any(|r| r.same_source(first));
                        shares_table.then_some(first)
                    });
                let same_observation_domain = n == self.length
                    && match (plot_panel, primary_table_source) {
                        (Some(panel), _) => cols.iter().all(|c| {
                            c.lower_source
                                .panel()
                                .is_some_and(|p| std::sync::Arc::ptr_eq(p, panel))
                                && c.upper_source
                                    .panel()
                                    .is_some_and(|p| std::sync::Arc::ptr_eq(p, panel))
                        }),
                        (None, Some(table_src)) => cols.iter().all(|c| {
                            c.lower_source.info().reference().same_source(table_src)
                                && c.upper_source.info().reference().same_source(table_src)
                        }),
                        (None, None) => cols.iter().all(|c| {
                            c.lower_source.panel().is_none()
                                && c.upper_source.panel().is_none()
                                && c.lower_source.info().selected_keys().is_none()
                                && c.upper_source.info().selected_keys().is_none()
                        }),
                    };
                let slot = if same_observation_domain {
                    DomainSlot::Observations
                } else {
                    DomainSlot::IntervalWide
                };
                let mut components = Vec::with_capacity(cols.len() * 2);
                for (level, c) in bands.level_keys.iter().zip(cols) {
                    let key =
                        ComponentPathPart::Key(level.expect("validated interval level").clone());
                    components.push(DataComponentInfo::wide_bound(
                        vec!["lower".into(), key.clone()],
                        &c.lower_name,
                        c.lower_field.as_ref(),
                        &c.lower_source,
                        n,
                        c.lower_has_nulls,
                        effective_unit.as_ref(),
                    ));
                    components.push(DataComponentInfo::wide_bound(
                        vec!["upper".into(), key],
                        &c.upper_name,
                        c.upper_field.as_ref(),
                        &c.upper_source,
                        n,
                        c.upper_has_nulls,
                        effective_unit.as_ref(),
                    ));
                }
                self.domain(slot, n, components)
            }
            IntervalBandsProvenance::Long(long) => {
                let m = long.level_column.len();
                let mut components = Vec::with_capacity(long.key_columns.len() + 3);
                for kc in &long.key_columns {
                    components.push(DataComponentInfo::position(
                        vec![
                            "keys".into(),
                            ComponentPathPart::Field(kc.name().to_owned()),
                        ],
                        kc,
                    ));
                }
                components.push(DataComponentInfo::numeric(
                    vec!["level".into()],
                    &long.level_column,
                ));
                let lo_col = match &effective_unit {
                    Some(u) if long.lower_column.get_unit().is_none() => {
                        long.lower_column.with_default_unit(u)
                    }
                    _ => long.lower_column.clone(),
                };
                let hi_col = match &effective_unit {
                    Some(u) if long.upper_column.get_unit().is_none() => {
                        long.upper_column.with_default_unit(u)
                    }
                    _ => long.upper_column.clone(),
                };
                components.push(DataComponentInfo::numeric(vec!["lower".into()], &lo_col));
                components.push(DataComponentInfo::numeric(vec!["upper".into()], &hi_col));
                self.domain(DomainSlot::IntervalRecords, m, components)
                    .with_keys(&long.record_keys)
            }
        };

        let payload = DataPayload::IntervalBands(bands.clone());
        self.push(
            Role::Intervals,
            payload,
            Some(shape),
            None,
            vec![levels_domain, bounds_domain],
        );
    }

    fn set_membership(&mut self, membership: &data::SetMembership) {
        let k = membership.set_count();
        let set_keys_domain = self
            .domain(
                DomainSlot::SetKeys,
                k,
                vec![DataComponentInfo::raw_keys(
                    vec!["set_keys".into()],
                    membership.set_keys(),
                    None,
                )],
            )
            .with_keys(membership.set_keys());

        let second_domain = match membership.kind() {
            data::SetMembershipKind::Indicators => {
                if let Some(columns) = membership.indicator_columns() {
                    let n = membership.observation_count().unwrap_or(0);
                    let mut components = Vec::with_capacity(columns.len());
                    for (set_key, col) in membership.set_keys().iter().zip(columns) {
                        let key =
                            ComponentPathPart::Key(set_key.expect("validated set key").clone());
                        components.push(DataComponentInfo::boolean(
                            vec!["indicators".into(), key],
                            col,
                        ));
                    }
                    self.domain(DomainSlot::Observations, n, components)
                } else {
                    let flags = membership.get_indicators().expect("indicators");
                    let [n, _cols] = flags.shape();
                    let component =
                        DataComponentInfo::observation_matrix(vec!["indicators".into()], flags);
                    self.domain(DomainSlot::Observations, n, vec![component])
                }
            }
            data::SetMembershipKind::Counts | data::SetMembershipKind::Mass => {
                let keys = membership
                    .intersection_keys()
                    .expect("supplied combinations");
                let amount = if let Some(counts) = membership.get_counts() {
                    DataComponentInfo::integer(vec!["counts".into()], counts)
                } else {
                    DataComponentInfo::numeric(
                        vec!["mass".into()],
                        membership.get_mass().expect("supplied mass"),
                    )
                };
                let components = vec![
                    DataComponentInfo::raw_keys(vec!["intersection_keys".into()], keys, None),
                    amount,
                ];
                self.domain(DomainSlot::SetEntries, keys.len(), components)
                    .with_keys(keys)
            }
        };

        let payload = DataPayload::SetMembership(membership.clone());
        self.push(
            Role::SetMembership,
            payload,
            None,
            None,
            vec![set_keys_domain, second_domain],
        );
    }

    fn array(&mut self, role: Role, values: crate::data::ArrayValues) {
        let shape = values.shape();
        let length = values.len();
        let payload = crate::data::DataPayload::Array(values);
        let mut component = crate::data::DataComponentInfo::captured("values", &payload)
            .expect("native array component");
        if let Some(input) = self
            .description
            .and_then(|plot| plot.input_ref().confusion())
        {
            component = component.with_unit(input.result.mass_unit().cloned());
        }
        let domain = self.domain(DomainSlot::Observations, length, vec![component]);
        self.push(role, payload, Some(shape), None, vec![domain]);
    }

    fn error_arms(&mut self, arms: data::ErrorArms) {
        let mut components = Vec::new();
        arms.push_components(&mut components);
        let shape = arms.first_vector_len().map(|len| vec![len]);
        let domain = self.domain(DomainSlot::Observations, self.length, components);
        self.push(
            Role::ErrorArms,
            DataPayload::ErrorArms(arms),
            shape,
            None,
            vec![domain],
        );
    }

    fn bar_offsets(&mut self, plot: &PlotDescription, minus: &NumericValues, plus: &NumericValues) {
        let side = plot.payload.axis_order.pair([0, 1])
            [usize::from(plot.kind() == crate::plots::PlotKind::Bar)];
        let delta = plot
            .input_unit(side)
            .and_then(|unit| unit.difference().ok());
        let source = |values: &NumericValues| {
            let mut values = delta
                .as_ref()
                .map_or_else(|| values.clone(), |unit| values.with_default_unit(unit));
            if plot.payload.source_rows.is_some() {
                if let Some(panel) = &plot.payload.panel_rows {
                    values.bind_panel(panel);
                }
            }
            values
        };
        let offsets = data::RangeErrors::offsets(source(minus), source(plus));
        self.error_arms(if side == 1 {
            data::ErrorArms::vertical(offsets)
        } else {
            data::ErrorArms::horizontal(offsets)
        });
    }

    fn bar_matrix(
        &mut self,
        plot: &PlotDescription,
        input: &crate::plots::BarInput,
        matrix: &crate::spec::BarMatrix,
    ) {
        let role = if matrix.heights {
            Role::Height
        } else {
            Role::Estimate
        };
        let side = plot.payload.axis_order.pair([0, 1])
            [usize::from(plot.kind() == crate::plots::PlotKind::Bar)];
        let unit = plot.input_unit(side);
        let delta = |values: &NumericValues| {
            values
                .get_unit()
                .or(unit)
                .and_then(|unit| unit.difference().ok())
        };
        let component =
            |path, values: &data::NdArray<f64, 2>, original_unit: Option<&crate::units::Unit>| {
                DataComponentInfo::ndarray_2d(
                    path,
                    None,
                    values,
                    &data::VectorSource::new(values.get_source().clone()),
                    original_unit,
                )
            };
        let mut array =
            |field, values: &data::NdArray<f64, 2>, original_unit: Option<&crate::units::Unit>| {
                let payload = DataPayload::Array(data::ArrayValues::F64D2(values.clone()));
                let component = component(vec!["values".into()], values, original_unit);
                let domain = self
                    .domain(DomainSlot::Cells(role), values.len(), vec![component])
                    .rectangular(values.shape());
                self.push(
                    field,
                    payload,
                    Some(values.shape().to_vec()),
                    None,
                    vec![domain],
                );
            };
        let values = input.numeric_values().expect("bar matrix");
        if matrix.heights {
            array(role, &matrix.values, delta(values).as_ref());
        } else {
            array(role, &matrix.values, values.get_unit().or(unit));
        }
        let Some([first, second]) = matrix.errors.as_deref() else {
            return;
        };
        if let Some(bounds) = input.bounds() {
            array(Role::Lower, first, bounds.lower().get_unit().or(unit));
            array(Role::Upper, second, bounds.upper().get_unit().or(unit));
        } else if let Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) = input.error_spec()
        {
            let (minus_unit, plus_unit) = (delta(minus), delta(plus));
            let mut offsets = data::RangeErrors::offsets(first.clone(), second.clone());
            if let Some(unit) = minus_unit.as_ref().filter(|_| minus_unit == plus_unit) {
                offsets = offsets
                    .unit(unit.clone())
                    .expect("resolved difference unit");
            }
            let (axis, arms) = if side == 1 {
                ("y", data::ErrorArms::vertical(offsets))
            } else {
                ("x", data::ErrorArms::horizontal(offsets))
            };
            let components = vec![
                component(
                    vec![axis.into(), "minus".into()],
                    first,
                    minus_unit.as_ref(),
                ),
                component(vec![axis.into(), "plus".into()], second, plus_unit.as_ref()),
            ];
            let domain = self
                .domain(DomainSlot::Cells(role), first.len(), components)
                .rectangular(first.shape());
            self.push(
                Role::ErrorArms,
                DataPayload::ErrorArms(arms),
                Some(first.shape().to_vec()),
                None,
                vec![domain],
            );
        }
    }

    fn normal_band_roles(&mut self, plot: &PlotDescription) {
        let Some(normal_band) = &plot.payload.normal_band else {
            return;
        };
        self.numeric(Role::NormalError, &normal_band.error);
        if let Some(normals) = &normal_band.normals {
            let array = crate::data::ArrayValues::F64D2(normals.clone());
            let shape = array.shape();
            let payload = crate::data::DataPayload::Array(array);
            let source = crate::data::VectorSource::new(normals.get_source().clone());
            let component =
                DataComponentInfo::ndarray_2d(vec!["values".into()], None, normals, &source, None);
            let domain = self
                .domain(
                    DomainSlot::Cells(Role::Normals),
                    normals.len(),
                    vec![component],
                )
                .rectangular(normals.shape());
            self.push(Role::Normals, payload, Some(shape), None, vec![domain]);
        }
    }

    fn quantity_control(
        &mut self,
        role: Role,
        payload: DataPayload,
        quantity: &data::QuantityValues,
        path: Vec<ComponentPathPart>,
    ) {
        match quantity {
            data::QuantityValues::Scalar(_) => {}
            data::QuantityValues::Vector(values) => {
                let component = DataComponentInfo::position(path, values);
                let shape = Some(vec![values.len()]);
                let name = values.name().to_owned();
                let domain = self.domain(DomainSlot::Observations, self.length, vec![component]);
                self.push(role, payload, shape, Some(&name), vec![domain]);
            }
            data::QuantityValues::Matrix(data::ArrayValues::F64D2(values))
                if role == Role::Baseline
                    && self
                        .description
                        .and_then(PlotDescription::bar_input)
                        .and_then(crate::plots::BarInput::matrix)
                        .is_some() =>
            {
                let source = data::VectorSource::new(values.get_source().clone());
                let component = DataComponentInfo::ndarray_2d(path, None, values, &source, None);
                let domain = self
                    .domain(DomainSlot::Cells(role), values.len(), vec![component])
                    .rectangular(values.shape());
                self.push(
                    role,
                    payload,
                    Some(values.shape().to_vec()),
                    None,
                    vec![domain],
                );
            }
            data::QuantityValues::Matrix(array) => {
                let shape = array.shape();
                let component =
                    DataComponentInfo::captured_at(path, &DataPayload::Array(array.clone()))
                        .expect("bar control matrix component");
                let domain = self.domain(DomainSlot::Observations, self.length, vec![component]);
                self.push(role, payload, Some(shape), None, vec![domain]);
            }
            data::QuantityValues::Keyed(cells) => {
                let length = cells.keys().len();
                let domain = self
                    .domain(DomainSlot::Cells(role), length, cells.components().to_vec())
                    .with_keys(cells.members());
                let name = cells.values().name().to_owned();
                self.push(role, payload, None, Some(&name), vec![domain]);
            }
        }
    }

    fn bar_extent_controls(&mut self, plot: &PlotDescription) {
        if !matches!(
            plot.kind(),
            crate::plots::PlotKind::Bar
                | crate::plots::PlotKind::HorizontalBar
                | crate::plots::PlotKind::StackedBar
                | crate::plots::PlotKind::StackedHorizontalBar
                | crate::plots::PlotKind::Stairs
                | crate::plots::PlotKind::Stem
                | crate::plots::PlotKind::Horizon
                | crate::plots::PlotKind::Area
                | crate::plots::PlotKind::Ohlc
        ) {
            return;
        }
        if let Some(width) = plot.bar_width_spec().cloned() {
            if !matches!(width.get_value(), data::QuantityValues::Scalar(_)) {
                let quantity = width.get_value().clone();
                self.quantity_control(
                    Role::BarWidth,
                    DataPayload::MarkWidth(width),
                    &quantity,
                    vec!["get_value".into()],
                );
            }
        }
        if let Some(baseline) = plot.bar_baseline_spec().cloned() {
            if let Some(quantity) = baseline.get_values().cloned() {
                if !matches!(quantity, data::QuantityValues::Scalar(_)) {
                    self.quantity_control(
                        Role::Baseline,
                        DataPayload::Baseline(baseline),
                        &quantity,
                        vec!["get_values".into()],
                    );
                }
            }
        }
        if let Some((_, quantity)) = plot.bar_spacing_ref().get_gap() {
            let quantity = quantity.clone();
            if !matches!(quantity, data::QuantityValues::Scalar(_)) {
                let spacing = plot.bar_spacing_ref().clone();
                self.quantity_control(
                    Role::Gap,
                    DataPayload::BarSpacing(spacing),
                    &quantity,
                    vec!["get_gap".into(), ComponentPathPart::Index(1)],
                );
            }
        }
        self.bar_label_controls(plot);
    }

    fn bar_label_controls(&mut self, plot: &PlotDescription) {
        if let Some(labels) = plot.bar_labels_spec() {
            if let Some(text) = labels.get_text() {
                match text {
                    crate::plots::BarLabelText::Values(values) => {
                        let component = DataComponentInfo::text_values(values);
                        let domain = self.domain(
                            DomainSlot::Cells(Role::Text),
                            values.len(),
                            vec![component],
                        );
                        self.push(
                            Role::Text,
                            DataPayload::TextValues(values.clone()),
                            Some(vec![values.len()]),
                            Some(values.name()),
                            vec![domain],
                        );
                    }
                    crate::plots::BarLabelText::Keyed(cells) => {
                        let domain = self
                            .domain(
                                DomainSlot::Cells(Role::Text),
                                cells.keys().len(),
                                cells.components().to_vec(),
                            )
                            .with_keys(cells.members());
                        self.push(
                            Role::Text,
                            cells.values().payload(),
                            None,
                            Some(cells.values().name()),
                            vec![domain],
                        );
                    }
                }
            }
            if let Some(padding) = labels.get_padding_values() {
                match padding {
                    crate::plots::BarLabelPaddingValues::Values(values) => {
                        let component = DataComponentInfo::numeric(vec![], values);
                        let domain = self.domain(
                            DomainSlot::Cells(Role::Padding),
                            values.len(),
                            vec![component],
                        );
                        self.push(
                            Role::Padding,
                            DataPayload::Numeric(values.clone()),
                            Some(vec![values.len()]),
                            Some(values.name()),
                            vec![domain],
                        );
                    }
                    crate::plots::BarLabelPaddingValues::Keyed(cells) => {
                        let domain = self
                            .domain(
                                DomainSlot::Cells(Role::Padding),
                                cells.keys().len(),
                                cells.components().to_vec(),
                            )
                            .with_keys(cells.members());
                        self.push(
                            Role::Padding,
                            cells.values().payload(),
                            None,
                            Some(cells.values().name()),
                            vec![domain],
                        );
                    }
                }
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive scientific schema over all current input families"
    )]
    fn primary_input(&mut self) {
        let plot = self.description.expect("actual primary declaration");
        match plot.payload.input.as_ref() {
            PlotInput::Scatter { x, y, .. } | PlotInput::Line { x, y } => {
                self.axis(Role::X, x);
                self.axis(Role::Y, y);
            }
            PlotInput::Errorbar { x, y, arms } => {
                self.axis(Role::X, x);
                self.axis(Role::Y, y);
                self.error_arms(arms.as_ref().clone());
            }
            PlotInput::Step { x, y } => {
                self.axis(Role::X, x);
                self.numeric(Role::Y, y);
            }
            PlotInput::Horizon { x, value } | PlotInput::Area { x, value } => {
                self.axis(Role::X, x);
                self.numeric(Role::Value, value);
            }
            PlotInput::Ribbon {
                x,
                lower,
                upper,
                mask,
            } => {
                self.axis(Role::X, x);
                self.numeric(Role::Lower, lower);
                self.numeric(Role::Upper, upper);
                if let Some(mask) = mask {
                    self.boolean(Role::Where, mask);
                }
            }
            PlotInput::FillBetween {
                x,
                first,
                second,
                condition,
            } => {
                self.axis(Role::X, x);
                self.numeric(Role::First, first);
                self.numeric(Role::Second, second);
                if let Some(crate::plots::FillCondition::Mask(mask)) = condition {
                    self.boolean(Role::Where, mask);
                }
            }
            PlotInput::SummaryLine {
                x,
                value,
                weights,
                sampling_units,
            } => {
                self.axis(Role::X, x);
                self.numeric(Role::Value, value);
                if let Some(weights) = weights {
                    match weights {
                        crate::stats::FitWeights::Numeric(v) => self.numeric(Role::Weights, v),
                        crate::stats::FitWeights::Frequency(v) => self.simple(
                            Role::Weights,
                            DataPayload::Integer(v.clone()),
                            DataComponentInfo::integer(vec![], v),
                            v.len(),
                        ),
                    }
                }
                if let Some(units) = sampling_units {
                    self.category(Role::SamplingUnits, units);
                }
            }
            PlotInput::EllipseSamples {
                x,
                y,
                weights,
                mode,
            } => {
                if let Some(center) = mode.center() {
                    let payload = DataPayload::Numeric(NumericValues::new("center", center));
                    let component =
                        DataComponentInfo::captured("values", &payload).expect("ellipse center");
                    let domain = self.domain(DomainSlot::Cells(Role::Center), 2, vec![component]);
                    self.push(Role::Center, payload, Some(vec![2]), None, vec![domain]);
                }

                self.numeric(Role::X, x);
                self.numeric(Role::Y, y);
                if let Some(w) = weights {
                    self.numeric(Role::Weights, w);
                }
            }
            PlotInput::SuppliedEllipse {
                center, covariance, ..
            } => {
                let c = NumericValues::new("center", *center);
                let m = data::ArrayValues::F64D2(
                    data::NdArray::new([2, 2], covariance.as_flattened().to_vec())
                        .expect("fixed matrix"),
                );
                for (role, payload, shape) in [
                    (Role::Center, DataPayload::Numeric(c), vec![2]),
                    (Role::Covariance, DataPayload::Array(m), vec![2, 2]),
                ] {
                    let component =
                        DataComponentInfo::captured("values", &payload).expect("ellipse component");
                    let domain = self.domain(
                        DomainSlot::Cells(role),
                        shape.iter().product(),
                        vec![component],
                    );
                    self.push(role, payload, Some(shape), None, vec![domain]);
                }
            }
            PlotInput::Regression { x, y } | PlotInput::Marginal { x, y } => {
                self.numeric(Role::X, x);
                self.numeric(Role::Y, y);
            }
            PlotInput::Trajectory { x, y, group } => {
                self.axis(Role::X, x);
                self.axis(Role::Y, y);
                self.category(Role::Group, group);
            }
            PlotInput::PartialDependence(input) => self.dependence(input),
            PlotInput::Stackplot(input) => self.stack_inputs(input),
            PlotInput::LinePath {
                x,
                y,
                group,
                layout,
            } => {
                if let (crate::input::series::PathLayout::Series(parts), false) =
                    (layout, self.for_panel)
                {
                    self.independent_paths(parts);
                } else {
                    self.axis(Role::X, x);
                    self.axis(Role::Y, y);
                }
                if let Some(group) = group {
                    self.category(Role::Group, group);
                }
            }
            PlotInput::Stem {
                position, value, ..
            } => {
                self.axis(Role::Position, position);
                self.numeric(Role::Value, value);
            }
            PlotInput::Strip {
                category, value, ..
            } => {
                self.axis(Role::Category, category.values());
                self.numeric(Role::Value, value);
            }
            PlotInput::Histogram { input } => {
                if let Some(values) = input.samples_input() {
                    self.sample_inputs(Role::Samples, values, input.weights());
                    if let Some(g) = plot.input_ref().required_group() {
                        self.category(Role::Group, g);
                    }
                    if let HistogramComposite::KdeAndRug(kde) =
                        plot.payload.histogram_composite.as_ref()
                    {
                        if let Some((x, y)) = kde.get_precomputed() {
                            let domain = self.domain(
                                DomainSlot::HistogramKde,
                                x.len(),
                                vec![
                                    DataComponentInfo::numeric(vec!["x".into()], x),
                                    DataComponentInfo::numeric(vec!["y".into()], y),
                                ],
                            );
                            self.push(
                                Role::Kde,
                                DataPayload::HistogramKde(kde.clone()),
                                None,
                                None,
                                vec![domain],
                            );
                        }
                    }
                } else if let Some(geometry) = input.get_geometry() {
                    self.histogram(geometry);
                }
            }
            PlotInput::Stairs { edges, values, .. } => {
                self.axis(Role::Edges, edges);
                self.numeric(Role::Value, values);
            }
            PlotInput::Density {
                values,
                weights,
                grid,
            } => {
                self.numeric(Role::Value, values);
                if let Some(grid) = grid {
                    self.density_grid(grid);
                }
                if let Some(weights) = weights {
                    self.numeric(Role::Weights, weights);
                }
            }
            PlotInput::DensityCurve { x, density } => {
                self.numeric(Role::X, x);
                self.numeric(Role::Density, density);
            }
            PlotInput::Ecdf { values, weights } => {
                self.numeric(Role::Samples, values);
                if let Some(weights) = weights {
                    self.numeric(Role::Weights, weights);
                }
            }
            PlotInput::Rugplot { values, .. } => self.axis(Role::Value, values),
            PlotInput::Eventplot {
                times,
                layout,
                line_offsets,
                line_lengths,
                ..
            } => {
                match layout {
                    crate::input::events::EventLayout::Rows { lanes } => {
                        self.axis(Role::Time, times);
                        if let Some(lanes) = lanes {
                            self.category(Role::Lane, lanes);
                        }
                    }
                    crate::input::events::EventLayout::Sets { sets, .. } => {
                        if self.for_panel {
                            self.axis(Role::Time, times);
                        } else {
                            let mut offset = 0;
                            for set in sets.iter() {
                                let mut group =
                                    self.independent_group(&set.key, offset, set.times.len());
                                group.axis(Role::Time, &set.times);
                                self.values.extend(group.values);
                                offset += set.times.len();
                            }
                        }
                    }
                }
                for (role, values) in [
                    (Role::LineOffsets, line_offsets.as_ref()),
                    (Role::LineLengths, line_lengths.as_ref()),
                ] {
                    let Some(values) = values else { continue };
                    let domain = self.domain(
                        DomainSlot::Variable(role, 0),
                        values.len(),
                        vec![DataComponentInfo::position(vec![], values)],
                    );
                    self.push(
                        role,
                        DataPayload::Axis(values.clone()),
                        Some(vec![values.len()]),
                        Some(values.name()),
                        vec![domain],
                    );
                }
            }
            PlotInput::Dotplot(input) => match input {
                crate::input::dotplot::DotplotInput::Samples { values, weights } => {
                    self.numeric(Role::Value, values);
                    if let Some(w) = weights {
                        match w {
                            crate::stats::FitWeights::Numeric(n) => self.numeric(Role::Weights, n),
                            crate::stats::FitWeights::Frequency(ints) => self.simple(
                                Role::Weights,
                                DataPayload::Integer(ints.clone()),
                                DataComponentInfo::integer(vec![], ints),
                                ints.len(),
                            ),
                        }
                    }
                }
                crate::input::dotplot::DotplotInput::BinCenters { centers, counts } => {
                    self.numeric(Role::Center, centers);
                    self.simple(
                        Role::Count,
                        DataPayload::Integer(counts.clone()),
                        DataComponentInfo::integer(vec![], counts),
                        counts.len(),
                    );
                }
                crate::input::dotplot::DotplotInput::BinEdges { edges, counts } => {
                    let edge_domain = self.domain(
                        DomainSlot::Variable(Role::Edges, 0),
                        edges.len(),
                        vec![DataComponentInfo::numeric(vec![], edges)],
                    );
                    self.push(
                        Role::Edges,
                        DataPayload::Numeric(edges.clone()),
                        Some(vec![edges.len()]),
                        Some(edges.name()),
                        vec![edge_domain],
                    );
                    self.simple(
                        Role::Count,
                        DataPayload::Integer(counts.clone()),
                        DataComponentInfo::integer(vec![], counts),
                        counts.len(),
                    );
                }
                crate::input::dotplot::DotplotInput::Quantiles {
                    probabilities,
                    values,
                } => {
                    self.numeric(Role::QuantileProbabilities, probabilities);
                    self.numeric(Role::QuantileValues, values);
                }
            },
            PlotInput::Timeline {
                start,
                span,
                lanes,
                lane_extent,
                ..
            } => {
                self.axis(Role::Start, start);
                match span {
                    crate::input::timeline::TimelineSpanInput::End(end) => {
                        self.axis(Role::End, end);
                    }
                    crate::input::timeline::TimelineSpanInput::Duration(duration) => {
                        self.axis(Role::Duration, duration);
                    }
                }
                if let Some(lanes) = lanes {
                    self.category(Role::Lane, lanes);
                }
                if let Some(extent) = lane_extent {
                    self.axis(Role::LaneLower, &extent.lower);
                    self.axis(Role::LaneHeight, &extent.height);
                }
            }
            PlotInput::Euler {
                membership,
                weights,
                spec,
            } => {
                self.set_membership(membership);
                if let Some(w) = weights {
                    self.numeric(Role::Weights, w);
                }
                if let Some(g) = &spec.boundaries {
                    let keys = crate::plots::euler::keys(g).expect("validated boundaries");
                    let mut components =
                        vec![DataComponentInfo::raw_keys(vec!["keys".into()], keys, None)];
                    if let Some(e) = g.get_keyed_ellipses() {
                        for (name, a) in [("centers", e.centers()), ("semi_axes", e.semi_axes())] {
                            components.push(
                                DataComponentInfo::captured(
                                    name,
                                    &DataPayload::Array(data::ArrayValues::F64D2(a.clone())),
                                )
                                .expect("array")
                                .with_unit(g.get_unit().cloned()),
                            );
                        }
                        components.push(numeric_field("rotation_deg", e.rotation_deg()));
                    } else {
                        components.push(
                            DataComponentInfo::captured(
                                "polygons",
                                &DataPayload::Geometry2D(g.clone()),
                            )
                            .expect("keyed polygons"),
                        );
                    }
                    let domain = self
                        .domain(DomainSlot::BoundaryKeys, keys.len(), components)
                        .with_keys(keys);
                    self.push(
                        Role::Geometry,
                        DataPayload::Geometry2D(g.clone()),
                        Some(vec![keys.len()]),
                        None,
                        vec![domain],
                    );
                }
            }
            PlotInput::Upset {
                membership,
                weights,
                ..
            } => {
                self.set_membership(membership);
                if let Some(weights) = weights {
                    self.numeric(Role::Weights, weights);
                }
            }
            PlotInput::Ohlc {
                time,
                open,
                high,
                low,
                close,
                ..
            } => {
                self.axis(Role::Time, time);
                self.numeric(Role::Open, open);
                self.numeric(Role::High, high);
                self.numeric(Role::Low, low);
                self.numeric(Role::Close, close);
            }
            PlotInput::Qq { values } => self.numeric(Role::Value, values),
            PlotInput::PointInterval {
                estimate,
                category,
                bounds,
            } => {
                self.axis(Role::Category, category.values());
                self.numeric(Role::Estimate, estimate);
                self.supplied_intervals(bounds);
            }
            PlotInput::Interaction {
                condition,
                estimate,
                group,
                bounds,
            } => {
                self.category(Role::Condition, condition);
                self.numeric(Role::Estimate, estimate);
                self.category(Role::Group, group);
                self.bounds(bounds);
            }
            PlotInput::Coefficient { input, term } => {
                self.category(Role::Term, term);
                self.numeric(Role::Estimate, input.values());
                if let Some(bounds) = input.bounds() {
                    self.bounds(bounds);
                }
            }
            PlotInput::Forest {
                estimate,
                term,
                bounds,
                ..
            } => {
                self.category(Role::Term, term);
                self.numeric(Role::Estimate, estimate);
                self.bounds(bounds);
            }
            PlotInput::Dumbbell {
                category,
                left,
                right,
                ..
            } => {
                self.axis(Role::Category, category.values());
                self.numeric(Role::Left, left);
                self.numeric(Role::Right, right);
            }
            PlotInput::Heatmap {
                confusion: Some(input),
                ..
            } => {
                let saved = self.length;
                if let Some(pairs) = &input.pairs {
                    self.length = pairs.actual.len();
                    self.category(Role::TrueLabels, &pairs.actual);
                    self.category(Role::PredictedLabels, &pairs.predicted);
                    if let Some(w) = &pairs.weights {
                        self.numeric(Role::Weights, w);
                    }
                    self.length = saved;
                } else {
                    let r = &input.result;
                    if let Some(v) = r.counts() {
                        self.array(Role::Count, crate::data::ArrayValues::IntegerD2(v.clone()));
                    } else if let Some(v) = r.mass() {
                        self.array(Role::Mass, crate::data::ArrayValues::F64D2(v.clone()));
                    } else if let Some(v) = r.proportions() {
                        self.array(
                            Role::Probability,
                            crate::data::ArrayValues::F64D2(v.clone()),
                        );
                    }
                }
                if let Some(labels) = &input.domain {
                    let payload = match labels.key_values() {
                        KeyValues::Strings(v) => DataPayload::Category(v),
                        KeyValues::Raw(v) => DataPayload::RawKeys(v),
                    };
                    let domain = self.domain(
                        DomainSlot::Cells(Role::Labels),
                        labels.len(),
                        vec![DataComponentInfo::category(vec![], labels)],
                    );
                    self.push(
                        Role::Labels,
                        payload,
                        Some(vec![labels.len()]),
                        Some(labels.name()),
                        vec![domain],
                    );
                }
            }
            PlotInput::Heatmap {
                x,
                y,
                fill,
                confusion: None,
            } => {
                self.category(Role::X, x);
                self.category(Role::Y, y);
                self.numeric(Role::Fill, fill);
            }
            PlotInput::CalendarHeatmap { dates, values } => {
                self.axis(Role::Time, dates);
                self.numeric(Role::Value, values);
            }
            PlotInput::Bar { category, input } | PlotInput::HorizontalBar { category, input } => {
                let input = plot.payload.original_bar_input().unwrap_or(input);
                if let Some(matrix) = input.matrix() {
                    self.axis(Role::Category, &matrix.categories);
                    self.axis(Role::Series, &matrix.series);
                    self.bar_matrix(plot, input, matrix);
                } else {
                    self.axis(Role::Category, category.values());
                    match &input.source {
                        crate::spec::BarSource::Heights { values, .. } => {
                            self.axis(Role::Height, values);
                        }
                        crate::spec::BarSource::Spans { start, end, .. } => {
                            self.axis(Role::Start, start);
                            self.axis(Role::End, end);
                        }
                        crate::spec::BarSource::Counts { .. } => {}
                        _ => self.numeric(
                            if input.is_samples() {
                                Role::Samples
                            } else {
                                Role::Estimate
                            },
                            input.numeric_values().expect("ordinary numeric bar input"),
                        ),
                    }
                    if let Some(bounds) = input.bounds() {
                        self.bounds(bounds);
                    } else if let Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) =
                        input.error_spec()
                    {
                        self.bar_offsets(plot, minus, plus);
                    }
                }
                if let Some(weights) = input.declared_weights() {
                    match weights {
                        crate::stats::FitWeights::Numeric(v) => self.numeric(Role::Weights, v),
                        crate::stats::FitWeights::Frequency(v) => self.simple(
                            Role::Weights,
                            DataPayload::Integer(v.clone()),
                            DataComponentInfo::integer(vec![], v),
                            v.len(),
                        ),
                    }
                }
                if let Some(data::DataColumn::Category(units)) = plot.data_column(BAR_UNITS) {
                    self.category(Role::SamplingUnits, units);
                }
            }
            PlotInput::StackedBar {
                category,
                value,
                series,
            }
            | PlotInput::StackedHorizontalBar {
                category,
                value,
                series,
            } => {
                self.axis(Role::Category, category.values());
                self.numeric(Role::Value, value);
                self.category(Role::Series, series);
            }
            PlotInput::Boxplot {
                category, value, ..
            }
            | PlotInput::Boxenplot { category, value }
            | PlotInput::Violin {
                category, value, ..
            }
            | PlotInput::Ridgeline { category, value } => {
                self.axis(Role::Category, category.values());
                self.sample_inputs(Role::Value, value, None);
            }
            PlotInput::BoxplotSummary { summary, .. } => {
                self.box_summary(summary);
            }
            PlotInput::BoxenplotSummary { summary, .. } => {
                self.letter_values(summary);
            }
            PlotInput::ViolinCurves { profiles, .. }
            | PlotInput::RidgelineCurves { profiles, .. } => {
                self.density_profiles(profiles);
            }
            PlotInput::Raincloud { input } => {
                if let Some((category, value)) = input.samples_input() {
                    self.axis(Role::Category, category.values());
                    self.numeric(Role::Value, value);
                } else if let Some(geometry) = input.geometry_input() {
                    self.raincloud(geometry);
                }
            }
            PlotInput::Matrix { variables } => {
                let variables =
                    variables.with_source_units(|variable| plot.matrix_source(variable));
                let domain = self.domain(
                    DomainSlot::Observations,
                    self.length,
                    variables
                        .variables()
                        .iter()
                        .map(|variable| {
                            DataComponentInfo::numeric(
                                vec![
                                    "variables".into(),
                                    ComponentPathPart::Key(variable.key.clone()),
                                    "values".into(),
                                ],
                                &variable.values,
                            )
                        })
                        .collect(),
                );
                self.push(
                    Role::Variables,
                    DataPayload::Variables(variables),
                    None,
                    None,
                    vec![domain],
                );
            }
            PlotInput::Beeswarm {
                category,
                value,
                color,
            } => {
                self.axis(Role::Category, category.values());
                self.numeric(Role::Value, value);
                if let Some(crate::scales::ColorSource::Numeric(values)) = color {
                    self.numeric(Role::Color, values);
                }
            }
            PlotInput::Waffle(input) => {
                self.category(Role::Category, input.categories());
                match input {
                    crate::plots::WaffleInput::Counts { counts, .. } => self.simple(
                        Role::Count,
                        DataPayload::Integer(counts.clone()),
                        DataComponentInfo::integer(vec![], counts),
                        counts.len(),
                    ),
                    crate::plots::WaffleInput::Mass { mass, .. } => self.numeric(Role::Mass, mass),
                }
            }
            PlotInput::Waterfall { input } => match input {
                crate::input::WaterfallInput::Deltas { labels, deltas, .. } => {
                    self.category(Role::Category, labels);
                    self.numeric(Role::Delta, deltas);
                }
                crate::input::WaterfallInput::Stages {
                    category,
                    value,
                    measure,
                    measure_source,
                    base,
                } => {
                    self.category(Role::Category, category);
                    self.numeric(Role::Value, value);
                    let mut component = DataComponentInfo::captured_at(
                        vec![],
                        &DataPayload::Measures(std::sync::Arc::clone(measure)),
                    )
                    .expect("measures component");
                    if let Some(source) = measure_source {
                        let cat_info = DataComponentInfo::category(vec![], source);
                        component = component.with_source_from(cat_info);
                    }
                    self.simple(
                        Role::Measure,
                        DataPayload::Measures(std::sync::Arc::clone(measure)),
                        component,
                        measure.len(),
                    );
                    if let crate::input::WaterfallBase::Column(baseline) = base {
                        self.numeric(Role::Baseline, baseline);
                    }
                }
            },
            PlotInput::StageFunnel {
                stage,
                value,
                series,
            } => {
                self.category(Role::Stage, stage);
                self.numeric(Role::Value, value);
                if let Some(series) = series {
                    self.category(Role::Series, series);
                }
            }
            PlotInput::LineFunction(input) => {
                if let Some(nodes) = input.domain.get_nodes() {
                    self.density_grid(&crate::data::EvaluationGrid::points(nodes.clone()));
                }
            }
            PlotInput::LinePathFunction(input) => {
                if let Some(nodes) = input.domain.get_nodes() {
                    self.density_grid(&crate::data::EvaluationGrid::points(nodes.clone()));
                }
            }
            PlotInput::Indicator(input) => self.indicator_inputs(plot, input),
            PlotInput::Drawing | PlotInput::Table(_) => {}
        }
    }

    fn path_color(&mut self, input: &crate::scales::PathColor) {
        use crate::scales::{ColorChannel, PathColor};
        let slot = match input {
            PathColor::Vertices(_) => DomainSlot::Observations,
            PathColor::Segments(_) => DomainSlot::Segments,
        };
        let (payload, component, n) = match input.channel() {
            ColorChannel::Numeric { values, .. } => (
                DataPayload::Numeric(values.clone()),
                Some(DataComponentInfo::numeric(vec![], values)),
                values.len(),
            ),
            ColorChannel::Categorical(v) => {
                let payload = match v.key_values() {
                    KeyValues::Strings(v) => DataPayload::Category(v),
                    KeyValues::Raw(v) => DataPayload::RawKeys(v),
                };
                (
                    payload,
                    Some(DataComponentInfo::category(vec![], v)),
                    v.len(),
                )
            }
            ColorChannel::Literal(v) => (DataPayload::Colors(v.as_slice().into()), None, v.len()),
            ColorChannel::Fixed(c) => (DataPayload::Colors([*c].as_slice().into()), None, 1),
            ColorChannel::Components { .. } => return,
        };
        if !self.for_panel || (slot == DomainSlot::Observations && component.is_some()) {
            let name = component
                .as_ref()
                .and_then(DataComponentInfo::name)
                .map(str::to_owned);
            let domain = self.domain(slot, n, component.into_iter().collect());
            self.push(
                Role::LineColor,
                payload,
                Some(vec![n]),
                name.as_deref(),
                vec![domain],
            );
        }
    }

    fn primary(&mut self) {
        self.primary_input();
        let plot = self.description.expect("actual primary declaration");
        self.bar_extent_controls(plot);
        if let Some(labels) = &plot.payload.point_labels {
            self.labels(&labels.original);
        }
        // These declarations are independent from the closed family inputs and
        // retain their own binding revisions.
        for (role, values) in [
            (Role::Hue, plot.payload.hue.as_ref()),
            (Role::Group, plot.payload.group.as_ref()),
            (Role::Series, plot.payload.series.as_ref()),
        ] {
            if let Some(values) = values {
                self.category(role, values);
            }
        }
        if let Some(facet) = plot.facet_spec() {
            for (role, values) in [
                (Role::FacetRow, facet.row_values()),
                (Role::FacetColumn, facet.column_values()),
                (Role::FacetWrap, facet.wrap_values()),
            ] {
                if let Some(values) = values {
                    self.category(role, values);
                }
            }
        }
        if let Some(values) = &plot.payload.highlight_cells {
            self.boolean(Role::HighlightCells, values);
        }
        if let Some(binding) = &plot.payload.display_mask {
            if let Some(cells) = &binding.source {
                self.cells(Role::DisplayMask, cells);
            } else {
                self.boolean(Role::DisplayMask, &binding.aligned);
            }
        }
        if let Some(binding) = &plot.payload.annotation_values {
            if let Some(cells) = &binding.source {
                self.cells(Role::AnnotationValues, cells);
            } else {
                match &binding.aligned {
                    crate::AnnotationValues::Numeric(values) => {
                        self.numeric(Role::AnnotationValues, values);
                    }
                    crate::AnnotationValues::Text(values) => self.simple(
                        Role::AnnotationValues,
                        DataPayload::TextValues(values.clone()),
                        DataComponentInfo::text_values(values),
                        values.len(),
                    ),
                }
            }
        }
        if let Some(bounds) = &plot.payload.line_band {
            self.supplied_intervals(bounds);
        }
        self.normal_band_roles(plot);
        if let Some(binding) = &plot.payload.estimate_status {
            self.simple(
                Role::EstimateStatus,
                DataPayload::EstimateStatuses(binding.shared_statuses()),
                DataComponentInfo::statuses(binding),
                binding.statuses().len(),
            );
        }
        for (role, target) in [
            (Role::PointAlpha, AlphaTarget::Point),
            (Role::LineAlpha, AlphaTarget::Line),
            (Role::FillAlpha, AlphaTarget::Fill),
        ] {
            self.alpha(role, target);
        }
        if let Some(input) = &plot.payload.path_color {
            self.path_color(input);
        }
        if let Some(pc) = plot.point_color_spec() {
            match pc {
                crate::scales::ColorChannel::Numeric { values, .. } => {
                    self.numeric(Role::PointColor, values);
                }
                crate::scales::ColorChannel::Categorical(cats) => {
                    self.category(Role::PointColor, cats);
                }
                crate::scales::ColorChannel::Components { .. }
                | crate::scales::ColorChannel::Literal(_)
                | crate::scales::ColorChannel::Fixed(_) => {}
            }
        }
        if let Some((ps, _)) = plot.point_size_spec() {
            self.numeric(Role::PointSize, ps);
        }
        if let Some((lw, _)) = plot.line_width_spec() {
            self.numeric(Role::LineWidth, lw);
        }
    }

    fn panel_inputs(&self) -> Result<PanelInputs> {
        let observation = self
            .domain(DomainSlot::Observations, self.length, Vec::new())
            .reference()
            .clone();
        let mut inputs = PanelInputs::observations(self.length);
        for value in &self.values {
            crate::operation::check()?;
            let role = value.info().role().ok_or_else(|| {
                Error::Render("primary panel input has no original data role".into())
            })?;
            if matches!(role, Role::FacetRow | Role::FacetColumn | Role::FacetWrap) {
                continue;
            }
            // Independent geometry, KDE, keyed alpha and other separately
            // owned domains are not observation columns for the panel.
            if value.info().domain() != Some(&observation) {
                continue;
            }
            if value.info().shape() != Some(&[self.length]) {
                return Err(Error::Data(
                    format!(
                        "map_facets requires {role:?} aligned to {} primary observations",
                        self.length
                    )
                    .into(),
                ));
            }
            let unsupported = || {
                Error::Data(
                    format!(
                        "map_facets cannot project original {role:?} values of type {}",
                        value.info().value_type().as_str()
                    )
                    .into(),
                )
            };
            let column = match value.value() {
                DataPayload::Numeric(v) => PanelColumn::Numeric(v.clone()),
                DataPayload::Integer(v) => PanelColumn::Id(v.clone()),
                DataPayload::Date(v) => PanelColumn::Date(v.clone()),
                DataPayload::Instant(v) => PanelColumn::Instant(v.clone()),
                DataPayload::Duration(v) => PanelColumn::Duration(v.clone()),
                DataPayload::Category(v) => PanelColumn::Category(v.clone()),
                DataPayload::TextValues(v) => PanelColumn::TextValues(v.clone()),
                DataPayload::EstimateStatuses(_) => PanelColumn::EstimateStatus(
                    self.description
                        .and_then(|plot| plot.payload.estimate_status.as_ref())
                        .ok_or_else(unsupported)?
                        .clone()
                        .into(),
                ),
                DataPayload::Measures(v) => PanelColumn::Measures(
                    std::sync::Arc::clone(v),
                    crate::data::VectorSource::direct(v.len()),
                ),
                DataPayload::Boolean(v) => PanelColumn::Boolean(v.clone()),
                DataPayload::RawKeys(v) => PanelColumn::Category(v.to_categories()?),
                DataPayload::AlphaEncoding(encoding) => {
                    let source = encoding.values().ok_or_else(unsupported)?;
                    if let Some(v) = source.get_numeric_source() {
                        PanelColumn::Numeric(v.clone())
                    } else {
                        PanelColumn::Category(
                            match source.get_category_source().ok_or_else(unsupported)? {
                                KeyValues::Strings(v) => v.clone(),
                                KeyValues::Raw(v) => v.to_categories()?,
                            },
                        )
                    }
                }
                _ => return Err(unsupported()),
            };
            inputs = inputs.bind(DataSelector::Role(role), column)?;
        }
        Ok(inputs)
    }

    fn histogram(&mut self, geometry: &HistogramGeometry) {
        let bins = geometry.get_bins();
        let mut columns = vec![
            DataComponentInfo::numeric(
                vec!["get_bins".into(), "bin_lower".into()],
                bins.bin_lower(),
            ),
            DataComponentInfo::numeric(
                vec!["get_bins".into(), "bin_upper".into()],
                bins.bin_upper(),
            ),
            DataComponentInfo::numeric(
                vec!["get_bins".into(), "bin_height".into()],
                bins.bin_height(),
            ),
        ];
        if let Some(widths) = bins.decade_widths() {
            columns.push(DataComponentInfo::numeric(
                vec!["get_bins".into(), "decade_widths".into()],
                widths,
            ));
        }
        let mut domains =
            vec![self.domain(DomainSlot::HistogramBins, bins.bin_lower().len(), columns)];
        if let Some((x, y)) = geometry
            .get_kde()
            .and_then(crate::plots::HistogramKde::get_precomputed)
        {
            domains.push(self.domain(
                DomainSlot::HistogramKde,
                x.len(),
                vec![
                    DataComponentInfo::numeric(
                        vec![
                            "get_kde".into(),
                            "get_precomputed".into(),
                            ComponentPathPart::Index(0),
                        ],
                        x,
                    ),
                    DataComponentInfo::numeric(
                        vec![
                            "get_kde".into(),
                            "get_precomputed".into(),
                            ComponentPathPart::Index(1),
                        ],
                        y,
                    ),
                ],
            ));
        }
        if let Some(rug) = geometry.get_rug() {
            domains.push(self.domain(
                DomainSlot::HistogramRug,
                rug.rug_x().len(),
                vec![
                    DataComponentInfo::numeric(vec!["get_rug".into(), "rug_x".into()], rug.rug_x()),
                    DataComponentInfo::numeric(
                        vec!["get_rug".into(), "rug_baseline".into()],
                        rug.rug_baseline(),
                    ),
                    DataComponentInfo::numeric(
                        vec!["get_rug".into(), "rug_top".into()],
                        rug.rug_top(),
                    ),
                ],
            ));
        }
        self.push(
            Role::Geometry,
            DataPayload::HistogramGeometry(geometry.clone()),
            None,
            None,
            domains,
        );
    }

    fn raincloud(&mut self, geometry: &RaincloudGeometry) {
        let mut summary = vec![
            DataComponentInfo::position(vec!["category".into()], geometry.category()),
            numeric_field("q1", &geometry.data.q1),
            numeric_field("median", &geometry.data.median),
            numeric_field("q3", &geometry.data.q3),
        ];
        if let Some(hue) = &geometry.data.hue {
            summary.push(category_field("hue", hue));
        }
        let mut density = vec![
            DataComponentInfo::position(
                vec!["density_category".into()],
                geometry.density_category(),
            ),
            numeric_field("density_y", &geometry.data.density_y),
            numeric_field("normalized_width", &geometry.data.normalized_width),
        ];
        if let Some(hue) = &geometry.data.density_hue {
            density.push(category_field("density_hue", hue));
        }
        let mut points = vec![
            DataComponentInfo::position(vec!["point_category".into()], geometry.point_category()),
            numeric_field("point_y", &geometry.data.point_y),
            numeric_field("normalized_strip", &geometry.data.normalized_strip),
        ];
        if let Some(hue) = &geometry.data.point_hue {
            points.push(category_field("point_hue", hue));
        }
        let domains = vec![
            self.domain(
                DomainSlot::RaincloudSummary,
                geometry.data.category.len(),
                summary,
            ),
            self.domain(
                DomainSlot::RaincloudDensity,
                geometry.data.density_category.len(),
                density,
            ),
            self.domain(
                DomainSlot::RaincloudPoints,
                geometry.data.point_category.len(),
                points,
            )
            .with_source_rows(
                geometry
                    .domains()
                    .get(2)
                    .and_then(DataDomainInfo::source_rows),
            ),
        ];
        self.push(
            Role::Geometry,
            DataPayload::RaincloudGeometry(geometry.clone()),
            None,
            None,
            domains,
        );
    }

    fn box_summary(&mut self, summary: &crate::plots::BoxSummary) {
        let columns = summary_columns(summary, &[]);
        let mut summary_domain = self
            .domain(DomainSlot::BoxSummary, summary.groups().len(), columns)
            .with_source_rows(
                self.description
                    .and_then(crate::builder::PlotDescription::source_row_map),
            );
        if let Ok(keys) = summary.groups().member_keys() {
            summary_domain = summary_domain.with_keys(&keys);
        }
        let mut domains = vec![summary_domain];
        if let Some(outliers) = summary.get_outliers() {
            let mut out_cols = outliers.groups().components_at(&[]).collect::<Vec<_>>();
            out_cols.push(DataComponentInfo::numeric(
                vec!["get_outliers".into(), "values".into()],
                outliers.values(),
            ));
            let out_domain = self
                .domain(
                    DomainSlot::BoxSummaryOutliers,
                    outliers.values().len(),
                    out_cols,
                )
                .with_source_rows(outliers.source_rows());
            domains.push(out_domain);
        }
        self.push(
            Role::Summary,
            DataPayload::BoxSummary(summary.clone()),
            None,
            None,
            domains,
        );
    }

    fn letter_values(&mut self, summary: &crate::plots::LetterValues) {
        let centers = summary.get_centers();
        let layers = summary.get_layers();

        let mut center_cols = centers.groups().components_at(&[]).collect::<Vec<_>>();
        center_cols.push(DataComponentInfo::numeric(
            vec!["get_centers".into(), "median".into()],
            centers.median(),
        ));
        let mut center_domain = self
            .domain(DomainSlot::LetterValueCenters, centers.len(), center_cols)
            .with_source_rows(
                self.description
                    .and_then(crate::builder::PlotDescription::source_row_map),
            );
        if let Ok(keys) = centers.groups().member_keys() {
            center_domain = center_domain.with_keys(&keys);
        }

        let mut layer_cols = layers.groups().components_at(&[]).collect::<Vec<_>>();
        layer_cols.push(DataComponentInfo::numeric(
            vec!["get_layers".into(), "lower".into()],
            layers.lower(),
        ));
        layer_cols.push(DataComponentInfo::numeric(
            vec!["get_layers".into(), "upper".into()],
            layers.upper(),
        ));
        if let Some(flat_median) = summary.flat_median() {
            layer_cols.push(DataComponentInfo::numeric(
                vec!["median".into()],
                flat_median,
            ));
        }
        let mut layer_domain = self.domain(DomainSlot::LetterValueLayers, layers.len(), layer_cols);
        let layer_keys: Vec<crate::data::RawKey> = layers
            .groups()
            .keys()
            .iter()
            .zip(layers.levels().iter())
            .map(|(gk, lv)| {
                let mut parts = gk.keys().to_vec();
                parts.push(lv.key().clone());
                crate::data::RawKey::Tuple(parts)
            })
            .collect();
        if let Ok(key_values) = crate::data::RawKeyValues::new("layer", layer_keys) {
            layer_domain = layer_domain.with_keys(&key_values);
        }

        let mut domains = vec![center_domain, layer_domain];
        if let Some(outliers) = summary.get_outliers() {
            let mut out_cols = outliers.groups().components_at(&[]).collect::<Vec<_>>();
            out_cols.push(DataComponentInfo::numeric(
                vec!["get_outliers".into(), "values".into()],
                outliers.values(),
            ));
            let out_domain = self
                .domain(
                    DomainSlot::LetterValueOutliers,
                    outliers.values().len(),
                    out_cols,
                )
                .with_source_rows(outliers.source_rows());
            domains.push(out_domain);
        }
        self.push(
            Role::Summary,
            DataPayload::LetterValues(summary.clone()),
            None,
            None,
            domains,
        );
    }

    fn density_profiles(&mut self, profiles: &crate::plots::DensityProfiles) {
        use DomainSlot::{
            ProfileCounts, ProfileCurves, ProfileExtrema, ProfileMeans, ProfileObservations,
            ProfileOutliers, ProfileQuantiles, ProfileSummaries,
        };
        let mut columns: Vec<_> = profiles.groups().components_at(&[]).collect();
        columns.push(numeric_field("coordinate", profiles.coordinate()));
        columns.push(numeric_field("density", profiles.density()));
        let curve = self
            .domain(ProfileCurves, profiles.groups().len(), columns)
            .with_source_rows(self.description.and_then(PlotDescription::source_row_map));
        let mut domains = vec![curve];
        if let Some(summary) = profiles.get_summaries() {
            domains.push(self.domain(
                ProfileSummaries,
                summary.groups().len(),
                summary_columns(summary, &["summaries"]),
            ));
        }
        for (slot, prefix, observations) in [
            (
                ProfileOutliers,
                &["summaries", "outliers"][..],
                profiles
                    .get_summaries()
                    .and_then(crate::plots::BoxSummary::get_outliers),
            ),
            (
                ProfileObservations,
                &["observations"][..],
                profiles.get_observations(),
            ),
        ] {
            if let Some(obs) = observations {
                let mut fields: Vec<_> = obs.groups().components_at(prefix).collect();
                let path = prefix
                    .iter()
                    .copied()
                    .chain(["values"])
                    .map(Into::into)
                    .collect();
                fields.push(DataComponentInfo::numeric(path, obs.values()));
                domains.push(
                    self.domain(slot, obs.values().len(), fields)
                        .with_source_rows(obs.source_rows()),
                );
            }
        }
        if let Some(counts) = profiles.get_counts() {
            let mut cols: Vec<_> = counts.groups().components_at(&["counts"]).collect();
            cols.push(DataComponentInfo::integer(
                vec!["counts".into(), "counts".into()],
                counts.counts(),
            ));
            domains.push(self.domain(ProfileCounts, counts.groups().len(), cols));
        }
        let mut append =
            |slot, name: &str, groups: &data::GroupKeys, fields: &[(&str, &NumericValues)]| {
                let mut cols: Vec<_> = groups.components_at(&[name]).collect();
                cols.extend(fields.iter().map(|&(field, values)| {
                    DataComponentInfo::numeric(vec![name.into(), field.into()], values)
                }));
                domains.push(self.domain(slot, groups.len(), cols));
            };
        if let Some(means) = profiles.get_means() {
            append(
                ProfileMeans,
                "means",
                means.groups(),
                &[("means", means.means())],
            );
        }
        if let Some(extrema) = profiles.get_extrema() {
            append(
                ProfileExtrema,
                "extrema",
                extrema.groups(),
                &[("low", extrema.low()), ("high", extrema.high())],
            );
        }
        if let Some(quantiles) = profiles.get_quantiles() {
            append(
                ProfileQuantiles,
                "quantiles",
                quantiles.groups(),
                &[
                    ("probabilities", quantiles.probabilities()),
                    ("values", quantiles.values()),
                ],
            );
        }
        self.push(
            Role::Curves,
            DataPayload::DensityProfiles(profiles.clone()),
            None,
            None,
            domains,
        );
    }

    fn dependence(&mut self, input: &crate::plots::DependenceInput) {
        let component = |axis: &AxisValues, path: Vec<ComponentPathPart>| match axis {
            AxisValues::Numeric(v) => DataComponentInfo::numeric(path, v),
            AxisValues::Category(v) => DataComponentInfo::category(path, v),
            AxisValues::Keys(v) => DataComponentInfo::raw_keys(path, v, None),
            AxisValues::Date(v) => DataComponentInfo::date(path, v),
            AxisValues::Instant(v) => DataComponentInfo::instant(path, v),
            AxisValues::Duration(v) => DataComponentInfo::duration(path, v),
        };
        let grid = self.domain(
            DomainSlot::DependenceGrid,
            input.grid.len(),
            vec![component(&input.grid, vec![])],
        );
        self.push(
            Role::Grid,
            DataPayload::Axis(input.grid.clone()),
            Some(vec![input.grid.len()]),
            Some(input.grid.name()),
            vec![grid.clone()],
        );
        if let Some(m) = &input.ice {
            let mut fields = vec![component(m.row_ids(), vec!["individual_ids".into()])];
            fields.extend(m.columns().iter().enumerate().map(|(i, v)| {
                DataComponentInfo::numeric(vec!["values".into(), ComponentPathPart::Index(i)], v)
            }));
            let rows = self
                .domain(DomainSlot::DependenceRows, m.shape()[0], fields)
                .with_keys(&m.keys);
            self.push(
                Role::Individual,
                DataPayload::LabeledMatrix(m.clone()),
                Some(m.shape().to_vec()),
                None,
                vec![rows, grid],
            );
            if let Some(w) = &input.weights {
                let domain = self
                    .domain(
                        DomainSlot::DependenceRows,
                        w.len(),
                        vec![DataComponentInfo::numeric(vec![], w)],
                    )
                    .with_keys(&m.keys);
                self.push(
                    Role::Weights,
                    DataPayload::Numeric(w.clone()),
                    Some(vec![w.len()]),
                    Some(w.name()),
                    vec![domain],
                );
            }
        }
        if let Some(a) = &input.mean {
            let domain = self.domain(
                DomainSlot::DependenceAverage,
                a.len(),
                vec![DataComponentInfo::numeric(vec![], a)],
            );
            self.push(
                Role::Mean,
                DataPayload::Numeric(a.clone()),
                Some(vec![a.len()]),
                Some(a.name()),
                vec![domain],
            );
        }
        if let Some(r) = &input.rug {
            let domain = self.domain(
                DomainSlot::DependenceRug,
                r.len(),
                vec![component(r, vec![])],
            );
            self.push(
                Role::RugValues,
                DataPayload::Axis(r.clone()),
                Some(vec![r.len()]),
                Some(r.name()),
                vec![domain],
            );
        }
    }
    fn cells(&mut self, role: Role, cells: &crate::CellValues) {
        let len = cells.keys().len();
        let domain = self
            .domain(DomainSlot::Cells(role), len, cells.components().to_vec())
            .with_keys(cells.members());
        self.push(
            role,
            cells.values().payload(),
            Some(vec![len]),
            Some(cells.values().name()),
            vec![domain],
        );
    }

    fn alpha(&mut self, role: Role, target: AlphaTarget) {
        let description = self.description.expect("actual primary declaration");
        let encoding = description.payload.alpha.get(target);
        let Some(values) = encoding.values() else {
            return;
        };
        let mut components = Vec::new();
        if let Some(raw) = values.get_numeric_source() {
            components.push(DataComponentInfo::numeric(
                vec!["values".into(), "numeric_source".into()],
                raw,
            ));
        } else if let Some(raw) = values.get_category_source() {
            let path = vec!["values".into(), "category_source".into()];
            components.push(match raw {
                KeyValues::Strings(values) => DataComponentInfo::category(path, values),
                KeyValues::Raw(values) => DataComponentInfo::raw_keys(path, values, None),
            });
        }
        let name = values.name();
        let mut domain_slot = DomainSlot::Alpha(role);
        let mut length = values.len();
        let mut shape = Some(vec![length]);
        if encoding.get_observations().is_some() {
            if let Some(geometry) = description.raincloud_geometry_input() {
                domain_slot = DomainSlot::RaincloudPoints;
                length = geometry.point_y().len();
            } else if let Some(summary) = description.boxplot_summary_input() {
                domain_slot = DomainSlot::BoxSummaryOutliers;
                length = summary.get_outliers().map_or(0, |o| o.values().len());
            } else if let Some(summary) = description.boxenplot_summary_input() {
                domain_slot = DomainSlot::LetterValueOutliers;
                length = summary.get_outliers().map_or(0, |o| o.values().len());
            } else {
                domain_slot = DomainSlot::Observations;
                length = self.length;
            }
        }
        if let Some((keys, _)) = encoding.get_keyed() {
            key_components(keys, &mut components);
            shape = None;
        }
        if let Some((bounds, facets, _)) = encoding.get_bins() {
            components.push(numeric_field("lower", bounds.lower()));
            components.push(numeric_field("upper", bounds.upper()));
            key_components(facets, &mut components);
            shape = None;
        }
        let mut domain = self.domain(domain_slot, length, components);
        if let Some(keys) = encoding.member_keys() {
            domain = domain.with_keys(keys);
        }
        self.push(
            role,
            DataPayload::AlphaEncoding(encoding.clone()),
            shape,
            Some(name),
            vec![domain],
        );
    }
}

fn summary_columns(summary: &crate::plots::BoxSummary, prefix: &[&str]) -> Vec<DataComponentInfo> {
    let mut columns: Vec<_> = summary.groups().components_at(prefix).collect();
    let mut add = |parts: &[&str], values| {
        let path = prefix
            .iter()
            .chain(parts)
            .copied()
            .map(Into::into)
            .collect();
        columns.push(DataComponentInfo::numeric(path, values));
    };
    for (field, values) in [
        ("q1", summary.q1()),
        ("median", summary.median()),
        ("q3", summary.q3()),
        ("low", summary.low()),
        ("high", summary.high()),
    ] {
        add(&[field], values);
    }
    if let Some(means) = summary.get_means() {
        add(&["means"], means);
    }
    for (field, bounds) in [
        ("notches", summary.get_notches()),
        ("fences", summary.get_fences()),
    ] {
        if let Some(bounds) = bounds {
            add(&[field, "lower"], bounds.lower());
            add(&[field, "upper"], bounds.upper());
        }
    }
    columns
}

fn numeric_field(name: &str, values: &NumericValues) -> DataComponentInfo {
    DataComponentInfo::numeric(vec![name.into()], values)
}
fn category_field(name: &str, values: &CategoryValues) -> DataComponentInfo {
    DataComponentInfo::category(vec![name.into()], values)
}
fn key_components(keys: &data::KeyColumns, components: &mut Vec<DataComponentInfo>) {
    components.extend(keys.columns().iter().map(|column| {
        let path = vec!["keys".into(), ComponentPathPart::Key(column.key.clone())];
        match &column.values {
            KeyValues::Strings(values) => DataComponentInfo::category(path, values),
            KeyValues::Raw(values) => {
                let field = values
                    .get_source()
                    .selected_keys()
                    .and_then(|keys| match keys {
                        [key] => Some(key),
                        _ => None,
                    });
                DataComponentInfo::raw_keys(path, values, field)
            }
        }
    }));
}

pub(crate) fn unique_element(mut references: Vec<ElementRef>) -> Result<ElementRef> {
    if references.len() != 1 {
        let count = references.len();
        let kind = if count == 0 {
            DiagnosticKind::UnknownKey { key: None }
        } else {
            DiagnosticKind::Ambiguous {
                candidates: references
                    .into_iter()
                    .map(DiagnosticReference::Element)
                    .collect(),
            }
        };
        return Err(Error::Data(
            Diagnostic::new(kind, format!("expected one declaration, found {count}"))
                .with_context(ErrorContext::new().with_operation(OperationPhase::Check)),
        ));
    }
    Ok(references.pop().expect("one element"))
}

fn resolve_plot_reference<'a>(
    description: &'a PlotDescription,
    reference: &'a ElementRef,
) -> Result<ResolvedInsetPath<'a>> {
    if reference.root_id() != &description.identity {
        return Err(crate::elements::ops::stale_ref_error(reference));
    }
    let base = OccurrenceIdentity::root_plot(description);
    description
        .resolve_inset_path(&base, reference.panel().steps())
        .map_err(|error| match error {
            Error::Data(_) => crate::elements::ops::stale_ref_error(reference),
            other => other,
        })
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Borrow the placement at a mixed component order on the declaring Plot.
    /// Used by callback owners when reconciling a staged edit.
    #[doc(hidden)]
    pub fn component_placement(
        &self,
        panel: &PanelPath,
        order: usize,
    ) -> Result<Option<&crate::composition::Placement>> {
        let base = OccurrenceIdentity::root_plot(&self.description);
        let resolved = self.description.resolve_inset_path(&base, panel.steps())?;
        if resolved.canonical_panel != resolved.occurrence.declaring_panel {
            return Ok(None);
        }
        Ok(resolved.plot.component_placement(order))
    }

    /// Discover declaration roots or direct children without rendering (`02`).
    /// Scientific layers precede Element rails and floating declarations in component order.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "stable public builder query signature accepts ElementQuery by value"
    )]
    pub fn elements(&self, query: ElementQuery) -> Result<Vec<ElementRef>> {
        if query.panel.is_some() && query.parent.is_some() {
            return Err(Error::Data(
                "ElementQuery cannot specify both panel and parent".into(),
            ));
        }
        let resolved = if let Some(parent) = &query.parent {
            resolve_plot_reference(&self.description, parent)?
        } else {
            let base = OccurrenceIdentity::root_plot(&self.description);
            let steps = query.panel.as_ref().map_or(&[][..], PanelPath::steps);
            self.description.resolve_inset_path(&base, steps)?
        };
        crate::elements::ops::query_elements(
            resolved.plot,
            &resolved.occurrence.root,
            &resolved.occurrence.ancestors,
            &resolved.occurrence.placement,
            &resolved.occurrence.declaring_panel,
            &resolved.canonical_panel,
            &query,
        )
    }

    /// Select one actual declaration (`02`).
    pub fn element_ref(&self, query: impl Into<ElementQuery>) -> Result<ElementRef> {
        unique_element(self.elements(query.into())?)
    }

    /// Read metadata for one live declaration or member-selected reference (`02`).
    pub fn element_info(&self, reference: &ElementRef) -> Result<crate::elements::ElementInfo> {
        let resolved = resolve_plot_reference(&self.description, reference)?;
        crate::elements::ops::element_info(
            resolved.plot,
            &resolved.occurrence.root,
            &resolved.occurrence.ancestors,
            &resolved.occurrence.placement,
            &resolved.occurrence.declaring_panel,
            reference,
        )
    }

    /// Read an immutable snapshot of local property directives at one declaration or member (`02`).
    pub fn element_properties(
        &self,
        reference: &ElementRef,
    ) -> Result<crate::elements::ElementProperties> {
        let resolved = resolve_plot_reference(&self.description, reference)?;
        crate::elements::ops::element_properties(
            resolved.plot,
            &resolved.occurrence.root,
            &resolved.occurrence.ancestors,
            &resolved.occurrence.placement,
            &resolved.occurrence.declaring_panel,
            reference,
        )
    }

    /// Read one actual owning layer or element snapshot at its declaration address (`02`).
    pub fn read_element(&self, reference: &ElementRef) -> Result<ElementSnapshot> {
        let resolved = resolve_plot_reference(&self.description, reference)?;
        crate::elements::ops::read_element(
            resolved.plot,
            &resolved.occurrence.root,
            &resolved.occurrence.ancestors,
            &resolved.occurrence.placement,
            &resolved.occurrence.declaring_panel,
            reference,
        )
    }

    /// Atomically apply one or more typed property edits to one or more references (`02`).
    pub fn edit_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        edits: impl IntoIterator<Item = crate::elements::ElementEdit>,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        let edit_list: Vec<crate::elements::ElementEdit> = edits.into_iter().collect();
        if refs.is_empty() {
            let base = OccurrenceIdentity::root_plot(&self.description);
            let root = PanelPath::root();
            crate::elements::ops::edit_elements(
                &mut self.description,
                &base.root,
                &base.ancestors,
                &base.placement,
                &root,
                &refs,
                &edit_list,
            )?;
            return Ok(self);
        }
        if refs.len() > 1 && edit_list.iter().any(crate::elements::ops::edit_is_mapped) {
            return Err(Error::Data(
                "mapped channel edits must target a single owning declaration".into(),
            ));
        }
        let mut staged = self.description.clone();
        let base = OccurrenceIdentity::root_plot(&staged);
        let mut groups = EditBatches::new();
        for reference in refs {
            if reference.root_id() != &staged.identity {
                return Err(crate::elements::ops::stale_ref_error(&reference));
            }
            let resolved = staged
                .resolve_inset_path(&base, reference.panel().steps())
                .map_err(|_| crate::elements::ops::stale_ref_error(&reference))?;
            groups.push(resolved.inset_slots, resolved.occurrence, reference)?;
        }
        for (inset_slots, occurrence, group) in &groups.entries {
            let leaf =
                staged.inset_child_mut(inset_slots, MountEdit::Properties(group, &edit_list))?;
            crate::elements::ops::edit_elements(
                leaf,
                &occurrence.root,
                &occurrence.ancestors,
                &occurrence.placement,
                &occurrence.declaring_panel,
                group,
                &edit_list,
            )?;
        }
        staged.validate_edited_floats(groups.references())?;
        self.description = staged;
        Ok(self)
    }

    /// Atomically replace one declaration root or child element, invalidating its old reference (`02`).
    pub fn replace_element(
        mut self,
        reference: &ElementRef,
        replacement: impl Into<ElementSnapshot>,
    ) -> Result<Self> {
        let resolved = resolve_plot_reference(&self.description, reference)?;
        let occurrence = resolved.occurrence;
        let inset_slots = resolved.inset_slots;
        let mut staged = self.description.clone();
        let leaf = staged.inset_child_mut(&inset_slots, MountEdit::Replace(reference))?;
        let fresh = crate::elements::ops::replace_element(
            leaf,
            &occurrence.root,
            &occurrence.ancestors,
            &occurrence.placement,
            &occurrence.declaring_panel,
            reference,
            replacement.into(),
        )?;
        staged.validate_edited_floats([&fresh])?;
        self.description = staged;
        Ok(self)
    }

    /// Atomically reorder sibling declarations under the same immediate parent (`02`).
    /// Element rails and floating declarations move in separate lists on one Plot occurrence.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "ergonomic public builder signature accepts LayerOrder by value"
    )]
    pub fn move_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
        order: crate::elements::LayerOrder,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        let mut staged = self.description.clone();
        if refs.is_empty() {
            if let crate::elements::LayerOrder::Before(crate::elements::LayerAnchor::Ref(anchor))
            | crate::elements::LayerOrder::After(crate::elements::LayerAnchor::Ref(anchor)) =
                &order
            {
                let resolved = resolve_plot_reference(&staged, anchor)?;
                let occurrence = resolved.occurrence;
                let inset_slots = resolved.inset_slots;
                let leaf = staged.inset_child_mut(&inset_slots, MountEdit::Move(&refs))?;
                crate::elements::ops::move_elements(
                    leaf,
                    &occurrence.root,
                    &occurrence.ancestors,
                    &occurrence.placement,
                    &occurrence.declaring_panel,
                    &refs,
                    &order,
                )?;
            } else {
                let base = OccurrenceIdentity::root_plot(&staged);
                let root = PanelPath::root();
                crate::elements::ops::move_elements(
                    &mut staged,
                    &base.root,
                    &base.ancestors,
                    &base.placement,
                    &root,
                    &refs,
                    &order,
                )?;
            }
            self.description = staged;
            return Ok(self);
        }
        let mut selected: Option<(PanelPath, OccurrenceIdentity)> = None;
        for reference in &refs {
            let resolved = resolve_plot_reference(&staged, reference)?;
            if let Some((slots, _)) = &selected {
                if slots != &resolved.inset_slots {
                    return Err(Error::Data(
                        "move_elements() requires all targets to be siblings inside the same panel"
                            .into(),
                    ));
                }
            } else {
                selected = Some((resolved.inset_slots, resolved.occurrence));
            }
        }
        let (inset_slots, occurrence) = selected.expect("non-empty references");
        let leaf = staged.inset_child_mut(&inset_slots, MountEdit::Move(&refs))?;
        crate::elements::ops::move_elements(
            leaf,
            &occurrence.root,
            &occurrence.ancestors,
            &occurrence.placement,
            &occurrence.declaring_panel,
            &refs,
            &order,
        )?;
        self.description = staged;
        Ok(self)
    }

    /// Atomically remove scientific layers, Element component roots or child declarations (`02`).
    pub fn remove_elements(
        mut self,
        references: impl IntoIterator<Item = ElementRef>,
    ) -> Result<Self> {
        let refs: Vec<ElementRef> = references.into_iter().collect();
        if refs.is_empty() {
            return Ok(self);
        }
        let mut staged = self.description.clone();
        let base = OccurrenceIdentity::root_plot(&staged);
        let mut groups = EditBatches::new();
        for reference in refs {
            if reference.root_id() != &staged.identity {
                return Err(crate::elements::ops::stale_ref_error(&reference));
            }
            let resolved = staged
                .resolve_inset_path(&base, reference.panel().steps())
                .map_err(|_| crate::elements::ops::stale_ref_error(&reference))?;
            groups.push(resolved.inset_slots, resolved.occurrence, reference)?;
        }
        for (inset_slots, occurrence, group) in &groups.entries {
            let leaf = staged.inset_child_mut(inset_slots, MountEdit::Remove(group))?;
            crate::elements::ops::remove_elements(
                leaf,
                &occurrence.root,
                &occurrence.ancestors,
                &occurrence.placement,
                &occurrence.declaring_panel,
                group,
            )?;
        }
        staged.validate_edited_floats(groups.references())?;
        self.description = staged;
        Ok(self)
    }

    /// Discover all actually bound original inputs across the plot's layers.
    pub fn data_roles(&self) -> Result<Vec<DataRoleInfo>> {
        self.roles_for(self.elements(ElementQuery::root().role(ElementRole::Layer))?)
    }

    /// Discover original inputs of one actual declaration.
    pub fn data_roles_at(&self, target: &ElementRef) -> Result<Vec<DataRoleInfo>> {
        Ok(self.read_element(target)?.data_roles())
    }

    /// Discover original inputs of the actual declarations in a panel.
    pub fn data_roles_in(&self, panel: &PanelPath) -> Result<Vec<DataRoleInfo>> {
        self.roles_for(
            self.elements(
                ElementQuery::root()
                    .role(ElementRole::Layer)
                    .panel(panel.clone()),
            )?,
        )
    }

    fn roles_for(&self, references: Vec<ElementRef>) -> Result<Vec<DataRoleInfo>> {
        let mut roles = Vec::new();
        for reference in references {
            if reference.layer_slot().is_some() {
                roles.extend(self.data_roles_at(&reference)?);
            }
        }
        Ok(roles)
    }

    /// Read one original role of the primary layer, or a specific actual reference.
    pub fn data(&self, selector: impl Into<DataSelector>) -> Result<DataValue> {
        let selector = selector.into();
        let reference = match &selector {
            DataSelector::Reference(reference) => match reference.owner() {
                Some(owner) => owner.clone(),
                None => return crate::data::select_value(&[], selector),
            },
            _ => self.element_ref(LayerSlot::Primary)?,
        };
        self.read_element(&reference)?.values(selector)
    }
}
