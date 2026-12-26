//! Native inset attachment options.

use super::{description::PlotInset, panel_selection::PanelTarget, PlotDescription};
use crate::{
    coordinates::AxisWindow2D,
    data::InstanceId,
    elements::ViewTarget,
    layout::{FacetCell, PanelPath, PanelStep},
    plots::marginal::MarginalStrip,
    Error, Result,
};

/// Options for attaching one native inset child with [`Plot::inset_with`](crate::Plot::inset_with).
///
/// The default value leaves ordinary insets unchanged: no parent source frame
/// and no connectors are painted. An explicit source window marks that region
/// of the parent plot in parent data coordinates; connectors independently
/// join the frame corners to the inset frame. When connectors are enabled
/// without an explicit window, the parent frame is inferred from the child's
/// same-operation actual window only when both axes clearly correspond.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InsetOptions {
    pub(crate) source_window: Option<AxisWindow2D>,
    pub(crate) connectors: bool,
    pub(crate) target: Option<ViewTarget>,
}

impl InsetOptions {
    /// Attach this inset to one actual facet by its original key.
    #[must_use]
    pub fn facet(self, cell: impl Into<FacetCell>) -> Self {
        self.target(ViewTarget::facet(cell))
    }

    /// Select occupied parent areas. A batch keeps one declaration slot.
    /// Matrix and Marginal require explicit region paths in [`ViewTarget::members`]
    /// or [`ViewTarget::panel`], including for native marks.
    #[must_use]
    pub fn target(mut self, target: ViewTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// The explicit parent selection, if supplied.
    #[must_use]
    pub const fn get_target(&self) -> Option<&ViewTarget> {
        self.target.as_ref()
    }

    /// Mark this explicit parent-data region and associate it with the inset.
    ///
    /// This only controls the parent-side frame and optional connectors. It
    /// never replaces the child's own axes or windows and never expands the
    /// parent's domain.
    #[must_use]
    pub fn source_window(mut self, window: AxisWindow2D) -> Self {
        self.source_window = Some(window);
        self
    }

    /// Draw the corner connectors between the source frame and the inset.
    #[must_use]
    pub const fn connectors(mut self, visible: bool) -> Self {
        self.connectors = visible;
        self
    }

    /// Borrow the explicit parent-data source window, if declared.
    #[must_use]
    pub const fn get_source_window(&self) -> Option<&AxisWindow2D> {
        self.source_window.as_ref()
    }

    /// Whether source-frame corner connectors are requested.
    #[must_use]
    pub const fn get_connectors(&self) -> bool {
        self.connectors
    }
}

impl PlotDescription {
    // Occupied position is only an index. Paths and edits use original keys.
    pub(crate) fn region_position(&self, path: &PanelPath) -> Result<[usize; 2]> {
        match path.steps() {
            [PanelStep::Matrix(x, y)] if self.matrix_variables().is_some() => {
                let grid = self.matrix_variables().expect("Matrix");
                let (x, y) = grid.cell(x, y)?;
                Ok([grid.row_position(y).expect("occupied row"), x])
            }
            [PanelStep::Marginal(region)] if self.kind() == crate::spec::PlotKind::Marginal => {
                Ok([0, MarginalStrip::from_region(*region).slot()])
            }
            [PanelStep::UpsetAttribute(index)]
                if self.kind() == crate::spec::PlotKind::Upset
                    && *index < self.payload.upset_attributes.len() =>
            {
                Ok([0, *index])
            }
            _ => Err(Error::Data(
                format!("inset requires a local Matrix cell or Marginal region, got {path:?}")
                    .into(),
            )),
        }
    }

    // A declaration path can name the template itself (an inset without
    // a parent facet) or a materialized occurrence with local edits.
    pub(crate) fn mounted_plot(&self, steps: &[PanelStep]) -> Option<&Self> {
        let mut plot = self;
        let mut parent = None;
        for step in steps {
            match step {
                PanelStep::Facet(_) => parent = Some(step),
                PanelStep::Matrix(..) | PanelStep::Marginal(_) | PanelStep::UpsetAttribute(_) => {
                    let path = PanelPath::from_steps(std::slice::from_ref(step));
                    if let Some(child) = plot.region_drawing(&path).ok()? {
                        plot = child;
                    } else {
                        parent = Some(step);
                    }
                }
                PanelStep::Inset(slot) => {
                    let inset = plot.inset_at(*slot)?;
                    plot = parent
                        .take()
                        .and_then(|p| inset.edits.get(p))
                        .unwrap_or(&inset.child);
                }
                _ => return None,
            }
        }
        parent.is_none().then_some(plot)
    }

    pub(super) fn region_mount(&self, path: &PanelPath) -> Result<Option<(&Self, &InstanceId)>> {
        Ok(self
            .matrix_child(path)?
            .map(|p| (&p.child, &p.identity))
            .or_else(|| self.mounted_strip(path).map(|p| (&p.child, &p.identity)))
            .or_else(|| {
                self.mounted_upset_attribute(path)
                    .map(|p| (&p.child, &p.identity))
            }))
    }

    pub(crate) fn region_drawing(&self, path: &PanelPath) -> Result<Option<&Self>> {
        Ok(self.region_mount(path)?.map(|(child, _)| child))
    }

    pub(super) fn native_inset_birth(&self, path: &PanelPath, slot: usize) -> Result<&InstanceId> {
        let position = self.region_position(path)?;
        self.inset_at(slot)
            .and_then(|inset| inset.regions.get(&position))
            .map(|(_, birth)| birth)
            .ok_or_else(|| Error::Data(format!("no inset slot {slot} at {path:?}").into()))
    }

    fn next_inset_slot(&self) -> Result<usize> {
        self.insets_spec().last().map_or(Ok(0), |i| {
            i.slot
                .checked_add(1)
                .ok_or_else(|| Error::Data("inset declaration slot overflow".into()))
        })
    }

    pub(crate) fn inset_at(&self, slot: usize) -> Option<&PlotInset> {
        let list = self.insets_spec();
        list.binary_search_by_key(&slot, |i| i.slot)
            .ok()
            .map(|i| &list[i])
    }

    pub(crate) fn push_inset(
        &mut self,
        child: Self,
        rect: crate::layout::LayoutRect,
        options: InsetOptions,
    ) -> Result<()> {
        self.push_inset_at(child, rect, options, None)
    }

    pub(super) fn push_inset_at(
        &mut self,
        mut child: Self,
        rect: crate::layout::LayoutRect,
        options: InsetOptions,
        declared_slot: Option<usize>,
    ) -> Result<()> {
        if self.kind() == crate::spec::PlotKind::Table
            || child.kind() == crate::spec::PlotKind::Table
        {
            return Err(Error::Data(
                "Table requires a layout panel, not a scientific inset".into(),
            ));
        }
        let mut slot = self.next_inset_slot()?;
        let mut regions = std::collections::BTreeMap::new();
        let target = if self.matrix_variables().is_some()
            || self.kind() == crate::spec::PlotKind::Marginal
        {
            let paths = match options.target {
                Some(ViewTarget::Members(paths)) if !paths.is_empty() => paths,
                _ => return Err(Error::Data(
                    "Matrix and Marginal inset parents require explicit region paths in InsetOptions::target".into()
                )),
            };
            for path in paths {
                crate::operation::check()?;
                let position = self.region_position(&path)?;
                if let Some(draw) = self.region_drawing(&path)? {
                    slot = slot.max(draw.next_inset_slot()?);
                }
                regions
                    .entry(position)
                    .or_insert_with(|| (path, InstanceId::new()));
            }
            None
        } else {
            options
                .target
                .map(|t| PanelTarget::new(self, t, "inset"))
                .transpose()?
        };
        if let Some(requested) = declared_slot {
            if requested < slot {
                return Err(Error::Data(format!("inset slot {requested} conflicts with an earlier declaration or regional drawing; next slot is {slot}").into()));
            }
            slot = requested;
        }
        let identity = InstanceId::new();
        let root = child.identity.clone();
        let declaring = PanelPath::root();
        crate::elements::ops::path_text::install(
            &mut child,
            crate::elements::ops::path_text::Scope {
                root: &root,
                ancestors: &crate::elements::AncestorChain::EMPTY,
                placement: &identity,
                declaring_panel: &declaring,
            },
        )?;
        let inset = PlotInset {
            slot,
            regions,
            target,
            edits: std::collections::HashMap::new(),
            rect,
            child,
            changes: super::mount::InsetEdits::new(),
            identity,
            source_window: options.source_window,
            connectors: options.connectors,
        };
        if inset.target.is_none() {
            self.validate_inset(&inset)?;
        }
        for (&[row, column], (path, _)) in &inset.regions {
            crate::operation::check()?;
            if let Some(grid) = self.matrix_variables() {
                let key = (grid.rows()[row], column);
                if let Some(cell) = self
                    .payload_mut()
                    .matrix_regions
                    .as_mut()
                    .and_then(|m| m.cells.get_mut(&key))
                {
                    cell.child.install_inset(path, &inset)?;
                }
            } else if let Some(panel) = &mut self.payload_mut().strips[column] {
                panel.child.install_inset(path, &inset)?;
            }
        }
        self.append_inset(inset)
    }

    fn append_inset(&mut self, inset: PlotInset) -> Result<()> {
        let payload = self.payload_mut();
        crate::layout::fit::reserve_growth(&mut payload.insets, 1, "inset declarations")?;
        payload.insets.push(inset);
        Ok(())
    }

    // Draw-backed regions validate their installed snapshot on the child.
    pub(crate) fn validate_inset(&self, inset: &PlotInset) -> Result<bool> {
        let mut local = inset.regions.is_empty();
        if local {
            self.validate_destination(inset.target.as_ref(), "inset")?;
        }
        for (path, _) in inset.regions.values() {
            crate::operation::check()?;
            self.region_position(path)?;
            local |= self.region_drawing(path)?.is_none();
        }
        if local {
            self.validate_inset_window_options(inset.source_window.as_ref())?;
        }
        Ok(local)
    }

    pub(super) fn validate_region_insets(&self) -> Result<()> {
        for inset in self.insets_spec() {
            for (path, _) in inset.regions.values() {
                self.region_position(path)?;
            }
        }
        Ok(())
    }

    // Restoring native marks must not revive old references or edits.
    pub(super) fn retire_native_insets(&mut self) -> Result<()> {
        if self.insets_spec().is_empty() {
            return Ok(());
        }
        let payload = self.payload_mut();
        for inset in &mut payload.insets {
            for (&[row, col], (path, birth)) in &mut inset.regions {
                crate::operation::check()?;
                let mounted =
                    if let crate::input::PlotInput::Matrix { variables } = payload.input.as_ref() {
                        payload
                            .matrix_regions
                            .as_ref()
                            .is_some_and(|r| r.cells.contains_key(&(variables.rows()[row], col)))
                    } else {
                        payload.strips[col].is_some()
                    };
                if mounted {
                    *birth = InstanceId::new();
                    inset.edits.remove(&path.steps()[0]);
                }
            }
            inset
                .changes
                .retain(|panel, _| inset.edits.contains_key(&panel.steps()[0]));
        }
        Ok(())
    }

    // Project the parent declaration onto the actual draw, after Right's
    // transposition. A replacement supplies its own local insets afresh.
    pub(crate) fn install_region_insets(&self, path: &PanelPath, draw: &mut Self) -> Result<()> {
        if self.insets_spec().is_empty() {
            return Ok(());
        }
        let position = self.region_position(path)?;
        for inset in self.insets_spec() {
            if inset.regions.contains_key(&position) {
                draw.install_inset(path, inset)?;
            }
        }
        Ok(())
    }

    fn install_inset(&mut self, path: &PanelPath, inset: &PlotInset) -> Result<()> {
        if self.next_inset_slot()? > inset.slot {
            return Err(Error::Data(
                format!(
                    "inset slot {} at {path:?} already belongs to the replacement drawing",
                    inset.slot
                )
                .into(),
            ));
        }
        self.validate_inset_window_options(inset.source_window.as_ref())
            .map_err(|e| e.with_prefix(&format!("inset at {path:?}")))?;
        self.append_inset(PlotInset {
            slot: inset.slot,
            target: None,
            regions: std::collections::BTreeMap::new(),
            edits: std::collections::HashMap::new(),
            rect: inset.rect,
            child: inset.child.clone(),
            changes: super::mount::InsetEdits::new(),
            identity: inset.identity.clone(),
            source_window: inset.source_window.clone(),
            connectors: inset.connectors,
        })
    }
}

impl PlotDescription {
    pub(crate) fn has_scientific_children(&self) -> bool {
        !self.insets_spec().is_empty()
            || self.payload.matrix_regions.is_some()
            || self.payload.has_mounted_strips()
            || !self.payload.upset_attributes.is_empty()
    }

    /// Push child occurrences in reverse display/declaration order for stack
    /// traversals that run before the scientific registry is available.
    pub(crate) fn visit_children_rev<'a>(
        &'a self,
        mut visit: impl FnMut(PanelPath, &'a Self) -> Result<()>,
    ) -> Result<()> {
        if let Some(regions) = &self.payload.matrix_regions {
            let vars = self.matrix_variables().expect("Matrix").variables();
            for (&(y, x), cell) in regions.cells.iter().rev() {
                crate::operation::check()?;
                visit(
                    PanelPath::root().matrix(vars[x].key.clone(), vars[y].key.clone()),
                    &cell.child,
                )?;
            }
        }
        for panel in self.payload.strips.iter().rev().flatten() {
            visit(
                PanelPath::root().marginal(panel.binding.strip.region()),
                &panel.child,
            )?;
        }
        for panel in self.payload.upset_attributes.iter().rev() {
            visit(
                PanelPath::root().upset_attribute(panel.binding.index),
                &panel.child,
            )?;
        }
        if self.insets_spec().is_empty() {
            return Ok(());
        }
        let mut children = |cell: Option<&FacetCell>| -> Result<()> {
            for inset in self.insets_spec().iter().rev() {
                crate::operation::check()?;
                if let Some(child) = inset.child_at(cell) {
                    let path = cell
                        .map_or_else(PanelPath::root, |key| PanelPath::root().facet(key.clone()));
                    visit(path.inset(inset.slot), child)?;
                }
                for (path, _) in inset.regions.values().rev() {
                    if self.region_drawing(path)?.is_none() {
                        let step = &path.steps()[0];
                        visit(
                            path.clone().inset(inset.slot),
                            inset.edits.get(step).unwrap_or(&inset.child),
                        )?;
                    }
                }
            }
            Ok(())
        };
        if self.has_facets() {
            for path in self
                .select_panels(&crate::layout::PanelSelection::new())?
                .iter()
                .rev()
            {
                let [crate::layout::PanelStep::Facet(cell)] = path.steps() else {
                    unreachable!("local facet path")
                };
                children(Some(cell))?;
            }
            Ok(())
        } else {
            children(None)
        }
    }
}
