//! Targeted plot overlays, original-key facet routing, broadcast, split, and axis targeting (`B04` / `B08`).

mod rows;
pub(crate) use rows::{RetainedRows, SourceFilter};
mod transfer;
pub(crate) use transfer::{validate_filtered_route, OverlayBatch};

use crate::builder::{AddedLayerContent, PlotDescription, ScientificLayer};
use crate::coordinates::time::TemporalKind;
use crate::coordinates::{
    AxisRef, AxisScale, AxisSide, DataClip, SecondaryAxis, SecondaryAxisKind,
};
use crate::data::{AxisValues, RawKey};
use crate::elements::model::LayerOrder;
use crate::elements::LayerSlot;
use crate::input::PlotInput;
use crate::layout::{FacetCell, MarginalRegion, PanelPath, PanelStep};
use crate::spec::{FacetSpec, PlotKind};
use crate::{CategoryValues, Error, Result, Text};

/// How an overlaid or added layer contributes finite numeric coordinates to
/// automatic host-axis domains (`B04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DomainUse {
    /// Contribute finite coordinates on both assigned axes (default).
    #[default]
    Include,
    /// Never expand automatic host-axis domains.
    Ignore,
    /// Expand only the assigned horizontal axis domain.
    XOnly,
    /// Expand only the assigned vertical axis domain.
    YOnly,
}

impl DomainUse {
    /// Canonical lowercase snake_case spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Include => "include",
            Self::Ignore => "ignore",
            Self::XOnly => "x_only",
            Self::YOnly => "y_only",
        }
    }

    /// Parse `"include"`, `"ignore"`, `"x_only"`, or `"y_only"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "include" => Ok(Self::Include),
            "ignore" => Ok(Self::Ignore),
            "x_only" => Ok(Self::XOnly),
            "y_only" => Ok(Self::YOnly),
            _ => Err(Error::Data(
                format!(
                    "unknown domain policy {value:?}; expected \"include\", \"ignore\", \"x_only\", or \"y_only\""
                )
                .into(),
            )),
        }
    }

    /// Whether horizontal data coordinates contribute to automatic domain bounds.
    #[must_use]
    pub const fn includes_x(self) -> bool {
        matches!(self, Self::Include | Self::XOnly)
    }

    /// Whether vertical data coordinates contribute to automatic domain bounds.
    #[must_use]
    pub const fn includes_y(self) -> bool {
        matches!(self, Self::Include | Self::YOnly)
    }
}

/// Whole-layer legend directive for a series or attachment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum LayerKey {
    /// Retain automatic key generation from actual mappings (default).
    #[default]
    Auto,
    /// Hide this series entry. As an explicit attachment policy, suppress the layer’s automatic keys.
    Hidden,
    /// Label the entire layer with one explicit key entry.
    Label(Text),
}

impl From<Text> for LayerKey {
    fn from(text: Text) -> Self {
        Self::Label(text)
    }
}

impl From<&str> for LayerKey {
    fn from(text: &str) -> Self {
        Self::Label(Text::from(text))
    }
}

impl From<String> for LayerKey {
    fn from(text: String) -> Self {
        Self::Label(Text::from(text))
    }
}

impl From<&String> for LayerKey {
    fn from(text: &String) -> Self {
        Self::Label(Text::from(text.as_str()))
    }
}

/// Explicit target panel selection for overlays, added layers, guides, and `axis_in` (`B04`).
///
/// Crucially, [`ViewTarget::Each`] (`target="all"` in Python) explicitly broadcasts
/// to every active facet panel, whereas [`ViewTarget::Facet`] with `RawKey::from("all")`
/// (`facet="all"`) selects strictly a literal original facet level named `"all"`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewTarget {
    /// Broadcast explicitly to every active panel in this facet layer.
    Each,
    /// Target one exact original facet cell (1D single key or 2D crossed grid cell).
    Facet(FacetCell),
    /// Target one or more explicit nested [`PanelPath`] addresses.
    Members(Vec<PanelPath>),
}

impl ViewTarget {
    /// Broadcast explicitly to every active facet panel.
    #[must_use]
    pub const fn each() -> Self {
        Self::Each
    }

    /// Target one exact original facet cell (never treating `"all"` as broadcast).
    #[must_use]
    pub fn facet(cell: impl Into<FacetCell>) -> Self {
        Self::Facet(cell.into())
    }

    /// Target one explicit panel path.
    ///
    /// Accepts [`PanelPath`], `&PanelPath`, `(row, column)` (`(usize, usize)`),
    /// `&str`, or `String` panel name.
    #[must_use]
    pub fn panel(path: impl Into<PanelPath>) -> Self {
        Self::Members(vec![path.into()])
    }

    /// Target a non-empty list of explicit panel paths.
    ///
    /// Accepts any iterator yielding [`PanelPath`] values (e.g. a `Vec<PanelPath>` or array).
    pub fn members(paths: impl IntoIterator<Item = PanelPath>) -> Result<Self> {
        let list = crate::data::source::collect_source(paths.into_iter().map(Ok))?;
        if list.is_empty() {
            return Err(Error::Data(
                "ViewTarget::members requires at least one PanelPath".into(),
            ));
        }
        Ok(Self::Members(list))
    }

    /// Match a validated single-area or facet destination relative to its
    /// declaration, independently of any containing Canvas path.
    pub(crate) fn matches_plot_panel(&self, facet: Option<&FacetCell>) -> bool {
        match self {
            Self::Each => true,
            Self::Facet(cell) => Some(cell) == facet,
            Self::Members(paths) => paths.iter().any(|path| match path.steps() {
                [] => facet.is_none(),
                [PanelStep::Facet(cell)] => Some(cell) == facet,
                _ => false,
            }),
        }
    }

    // A parent-installed annotation carries the exact occupied cell. A
    // standalone child's root path stays local after the child is mounted.
    pub(crate) fn matches_annotation(
        &self,
        source: &PlotDescription,
        facet: Option<&FacetCell>,
    ) -> bool {
        let local = source.has_facets() || matches!(self, Self::Facet(_));
        self.matches_plot_panel(facet.filter(|_| local))
    }

    /// Test whether this target matches the active panel's original facet cell and path.
    #[must_use]
    pub(crate) fn matches_panel(
        &self,
        original_facet: Option<&FacetCell>,
        panel_path: &PanelPath,
    ) -> bool {
        match self {
            Self::Each => true,
            Self::Facet(expected) => original_facet.is_some_and(|active| active == expected),
            Self::Members(paths) => paths.iter().any(|p| p == panel_path),
        }
    }
}

impl From<PanelPath> for ViewTarget {
    fn from(path: PanelPath) -> Self {
        Self::panel(path)
    }
}

/// Targeting, splitting, axis, ordering, domain, key, and clipping options for
/// [`crate::Plot::overlay_with`] and [`crate::Plot::add_with`] (`B04` / `B08`).
#[derive(Debug, Clone, Default)]
#[must_use]
pub struct Overlay {
    pub(crate) target: Option<ViewTarget>,
    pub(crate) split: Option<CategoryValues>,
    pub(crate) split_grid: Option<(CategoryValues, CategoryValues)>,
    pub(crate) source_view: Option<FacetCell>,
    pub(crate) source_region: Option<PanelPath>,
    pub(crate) x_axis: Option<AxisRef>,
    pub(crate) y_axis: Option<AxisRef>,
    pub(crate) x_axis_bare_side: bool,
    pub(crate) y_axis_bare_side: bool,
    pub(crate) order: Option<LayerOrder>,
    pub(crate) domain: DomainUse,
    pub(crate) key: Option<LayerKey>,
    pub(crate) clip: Option<DataClip>,
    pub(crate) name: Option<String>,
}

impl Overlay {
    /// Target one literal original facet cell (`facet="all"` means literal key `"all"`).
    pub fn facet(cell: impl Into<FacetCell>) -> Self {
        Self {
            target: Some(ViewTarget::Facet(cell.into())),
            ..Self::default()
        }
    }

    /// Target via an explicit [`ViewTarget`] (including [`ViewTarget::each`] broadcast).
    pub fn target(target: ViewTarget) -> Self {
        Self {
            target: Some(target),
            ..Self::default()
        }
    }

    /// Split overlaid observations across 1D host facet panels by their own original keys.
    pub fn split(keys: CategoryValues) -> Self {
        Self {
            split: Some(keys),
            ..Self::default()
        }
    }

    /// Split overlaid observations across a 2D crossed host facet grid by `(row, column)` keys.
    pub fn split_grid(row: CategoryValues, column: CategoryValues) -> Self {
        Self {
            split_grid: Some((row, column)),
            ..Self::default()
        }
    }

    /// Select one original facet panel from a faceted overlaid source plot.
    pub fn source_view(mut self, cell: impl Into<FacetCell>) -> Self {
        self.source_view = Some(cell.into());
        self
    }

    /// Select one explicit sub-panel from a faceted or composite overlaid source plot
    /// (facet cell, `Marginal` region, `Matrix` variable pair, or faceted composite path).
    ///
    /// Accepts [`PanelPath`], `&PanelPath`, `(row, column)` (`(usize, usize)`),
    /// `&str`, or `String` panel name.
    pub fn source_panel(mut self, path: impl Into<PanelPath>) -> Self {
        let path = path.into();
        match path.steps() {
            [PanelStep::Facet(cell)] => {
                self.source_view = Some(cell.clone());
                self.source_region = None;
            }
            [PanelStep::Facet(cell), PanelStep::Marginal(part)] => {
                self.source_view = Some(cell.clone());
                self.source_region = Some(PanelPath::root().marginal(*part));
            }
            [PanelStep::Facet(cell), PanelStep::Matrix(x_key, y_key)] => {
                self.source_view = Some(cell.clone());
                self.source_region = Some(PanelPath::root().matrix(x_key.clone(), y_key.clone()));
            }
            _ => {
                self.source_region = Some(path);
            }
        }
        self
    }

    /// Assign the horizontal axis (e.g. `AxisRef::X`, `AxisSide::Top`, or `AxisRef::secondary(...)`).
    ///
    /// Passing a bare [`AxisSide`] succeeds only when zero or one secondary axis exists on that
    /// side; when multiple secondary axes share a side, pass an explicit `AxisRef::secondary(side, index)`.
    pub fn x_axis(mut self, axis: impl OverlayAxisTarget) -> Self {
        let (ax, bare) = axis.into_overlay_axis_target();
        self.x_axis = Some(ax);
        self.x_axis_bare_side = bare;
        self
    }

    /// Assign the vertical axis (e.g. `AxisRef::Y`, `AxisSide::Right`, or `AxisRef::secondary(...)`).
    ///
    /// Passing a bare [`AxisSide`] succeeds only when zero or one secondary axis exists on that
    /// side; when multiple secondary axes share a side, pass an explicit `AxisRef::secondary(side, index)`.
    pub fn y_axis(mut self, axis: impl OverlayAxisTarget) -> Self {
        let (ax, bare) = axis.into_overlay_axis_target();
        self.y_axis = Some(ax);
        self.y_axis_bare_side = bare;
        self
    }

    /// Explicit insertion order relative to existing layers.
    pub fn order(mut self, order: LayerOrder) -> Self {
        self.order = Some(order);
        self
    }

    /// Control how this layer expands automatic axis domains.
    pub const fn domain(mut self, domain: DomainUse) -> Self {
        self.domain = domain;
        self
    }

    /// Override the source key on attachment. Omitting this option inherits the
    /// source series request; explicit `Auto` resets it to automatic mappings.
    ///
    /// Accepts [`LayerKey`] (`Auto`, `Hidden`, `Label(...)`), [`Text`], `&str`,
    /// `String`, or `&String` (converted to `LayerKey::Label(...)`).
    pub fn key(mut self, key: impl Into<LayerKey>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Set the visual data clipping policy (`Panel`, `Visible`, or path clip).
    pub fn clip(mut self, clip: DataClip) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Assign an explicit sibling declaration name for `element_ref(name)`.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Validate that mutually exclusive target/split options and sibling name are sound.
    pub(crate) fn validate(&self) -> Result<()> {
        let mode_count = usize::from(self.target.is_some())
            + usize::from(self.split.is_some())
            + usize::from(self.split_grid.is_some());
        if mode_count > 1 {
            return Err(Error::Data(
                "Overlay accepts at most one of facet/target, split, or split_grid".into(),
            ));
        }
        if let Some(name) = &self.name {
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err(Error::Data(
                    "layer name must be nonempty and contain no control characters".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Axis selection accepted by [`Overlay::x_axis`] and [`Overlay::y_axis`], distinguishing
/// bare [`AxisSide`] selection (ambiguous when multiple secondary axes exist on that side)
/// from explicit [`AxisRef::secondary`].
pub trait OverlayAxisTarget {
    /// Convert into `(AxisRef, is_bare_side)`.
    fn into_overlay_axis_target(self) -> (AxisRef, bool);
}

impl OverlayAxisTarget for AxisRef {
    fn into_overlay_axis_target(self) -> (AxisRef, bool) {
        (self, false)
    }
}

impl OverlayAxisTarget for AxisSide {
    fn into_overlay_axis_target(self) -> (AxisRef, bool) {
        (
            AxisRef::Secondary {
                side: self,
                index: 0,
            },
            true,
        )
    }
}

impl From<AxisSide> for AxisRef {
    fn from(side: AxisSide) -> Self {
        Self::Secondary { side, index: 0 }
    }
}

/// Validate a [`ViewTarget`] against a host plot's [`FacetSpec`], checking exact
/// original facet keys (so literal `facet="all"` fails unless `"all"` is an actual key).
pub(crate) fn validate_view_target_against_host(
    host_facet: Option<&FacetSpec>,
    target: &ViewTarget,
    context: &str,
) -> Result<()> {
    match target {
        ViewTarget::Each => Ok(()),
        ViewTarget::Facet(cell) => {
            let Some(spec) = host_facet else {
                return Err(Error::Data(
                    format!("{context}: facet target {cell:?} requires a faceted host plot").into(),
                ));
            };
            validate_facet_cell_exists(spec, cell, context)
        }
        ViewTarget::Members(paths) => {
            if paths.is_empty() {
                return Err(Error::Data(
                    format!("{context}: target panel list must not be empty").into(),
                ));
            }
            Ok(())
        }
    }
}

/// Guides and panel text have one destination, rather than a per-row split.
pub(crate) fn validate_annotation_target(
    host: &PlotDescription,
    target: Option<&ViewTarget>,
    mounted: Option<&FacetCell>,
    context: &str,
) -> Result<()> {
    if let (Some(cell), Some(ViewTarget::Facet(request))) = (mounted, target) {
        if cell != request {
            return Err(Error::Data(
                format!("{context} target {request:?} does not match mounted facet {cell:?}")
                    .into(),
            ));
        }
        return Ok(());
    }
    let Some(target) = target else {
        if host.has_facets() {
            return Err(Error::Data(
                format!("{context} requires a facet or explicit target on a faceted plot").into(),
            ));
        }
        return Ok(());
    };
    validate_plot_panel_target(host, target, context)
}

/// A plot-local declaration selects its own single plotting area or facet,
/// never a containing Canvas cell or a subregion of another chart.
pub(crate) fn validate_plot_panel_target(
    host: &PlotDescription,
    target: &ViewTarget,
    context: &str,
) -> Result<()> {
    validate_view_target_against_host_plot(host, target, context)?;
    if let ViewTarget::Members(paths) = target {
        for path in paths {
            if !matches!(
                (host.has_facets(), path.steps()),
                (true, [PanelStep::Facet(_)]) | (false, [])
            ) {
                return Err(Error::Data(
                    format!("{context}: expected a plot panel, got {path:?}").into(),
                ));
            }
        }
    }
    Ok(())
}

/// Verify that `cell` exists as an actual original facet level/pair in `spec`.
pub(crate) fn validate_facet_cell_exists(
    spec: &FacetSpec,
    cell: &FacetCell,
    context: &str,
) -> Result<()> {
    cell.require_raw_levels(context)?;
    if spec.contains_cell(cell) {
        return Ok(());
    }
    let contains_key = |col: &CategoryValues, needle: &RawKey| -> bool {
        let kv = col.key_values();
        (0..kv.len()).any(|i| kv.key_at(i).is_some_and(|k| k == *needle))
    };
    match (spec.row_values(), spec.column_values(), spec.wrap_values()) {
        (Some(row_col), Some(col_col), None) => {
            let Some((rk, ck)) = cell.raw_grid() else {
                return Err(Error::Data(
                    format!(
                        "{context}: 2D facet grid requires a crossed (row, column) FacetCell, got {cell:?}"
                    )
                    .into(),
                ));
            };
            if !contains_key(row_col, rk) {
                return Err(unknown_facet_key_error(context, rk, row_col.name()));
            }
            if !contains_key(col_col, ck) {
                return Err(unknown_facet_key_error(context, ck, col_col.name()));
            }
            Err(Error::Data(
                format!("{context}: no actual panel at facet ({rk:?}, {ck:?})").into(),
            ))
        }
        (Some(single), None, None) | (None, Some(single), None) | (None, None, Some(single)) => {
            let Some(k) = cell.raw_single() else {
                return Err(Error::Data(
                    format!(
                        "{context}: 1D facet plot requires a single original facet key, got crossed cell {cell:?}"
                    )
                    .into(),
                ));
            };
            Err(unknown_facet_key_error(context, k, single.name()))
        }
        _ => unreachable!("closed facet layout"),
    }
}

pub(crate) fn unknown_facet_key_error(context: &str, key: &RawKey, column: &str) -> Error {
    use crate::errors::{Diagnostic, DiagnosticKind};
    Error::Data(Diagnostic::new(
        DiagnosticKind::UnknownKey {
            key: Some(key.clone()),
        },
        format!(
            "{context}: unknown original facet key {key:?} in facet column {column:?} (use target=\"all\" / ViewTarget::each() to broadcast across all panels)"
        ),
    ))
}

/// Validate `split` / `split_grid` key vectors against the host's [`FacetSpec`] and the layer's row count.
pub(crate) fn validate_split_against_host(
    host_facet: Option<&FacetSpec>,
    row_count: Option<usize>,
    split: Option<&CategoryValues>,
    split_grid: Option<&(CategoryValues, CategoryValues)>,
    context: &str,
) -> Result<()> {
    if let Some(keys) = split {
        let Some(spec) = host_facet else {
            return Err(Error::Data(
                format!("{context}: split requires a faceted host plot").into(),
            ));
        };
        if let Some(expected) = row_count {
            if keys.len() != expected {
                return Err(Error::Data(
                    format!(
                        "{context}: split column {:?} length {} does not match overlay row count {expected}",
                        keys.name(),
                        keys.len()
                    )
                    .into(),
                ));
            }
        }
        if spec.row_values().is_some() && spec.column_values().is_some() {
            return Err(Error::Data(
                format!("{context}: 2D facet grid requires split_grid(row, column), not 1D split")
                    .into(),
            ));
        }
        let kv = keys.key_values();
        for i in 0..kv.len() {
            if let Some(k) = kv.key_at(i) {
                validate_facet_cell_exists(spec, &FacetCell::single(k), context)?;
            }
        }
    }
    if let Some((rk_col, ck_col)) = split_grid {
        let Some(spec) = host_facet else {
            return Err(Error::Data(
                format!("{context}: split_grid requires a faceted host plot").into(),
            ));
        };
        if rk_col.len() != ck_col.len() {
            return Err(Error::Data(
                format!(
                    "{context}: split_grid row length {} differs from column length {}",
                    rk_col.len(),
                    ck_col.len()
                )
                .into(),
            ));
        }
        if let Some(expected) = row_count {
            if rk_col.len() != expected {
                return Err(Error::Data(
                    format!(
                        "{context}: split_grid length {} does not match overlay row count {expected}",
                        rk_col.len()
                    )
                    .into(),
                ));
            }
        }
        let rkv = rk_col.key_values();
        let ckv = ck_col.key_values();
        for i in 0..rkv.len() {
            if let (Some(r), Some(c)) = (rkv.key_at(i), ckv.key_at(i)) {
                validate_facet_cell_exists(spec, &FacetCell::grid(r, c), context)?;
            }
        }
    }
    Ok(())
}

/// Validate (and collect any missing independent secondary axis to auto-create)
/// atomically before mutating the host plot (`B08`).
pub(crate) fn plan_secondary_axis_for_overlay(
    existing: &[SecondaryAxis],
    axis: Option<&AxisRef>,
    bare_side: bool,
    horizontal: bool,
    inherited_options: Option<&crate::coordinates::AxisOptions>,
    positions_only: bool,
) -> Result<Option<SecondaryAxis>> {
    let Some(ax) = axis else {
        return Ok(None);
    };
    match ax {
        AxisRef::X if horizontal => Ok(None),
        AxisRef::Y if !horizontal => Ok(None),
        AxisRef::X | AxisRef::Y => Err(Error::Data(
            format!(
                "incompatible axis assignment {ax:?} for {} axis",
                if horizontal { "horizontal" } else { "vertical" }
            )
            .into(),
        )),
        AxisRef::Floating { .. } => Err(Error::Data(
            "cannot assign an overlay layer directly to a decorative floating axis".into(),
        )),
        AxisRef::Secondary { side, index } => {
            let valid_side = if horizontal {
                matches!(side, AxisSide::Top | AxisSide::Bottom)
            } else {
                matches!(side, AxisSide::Left | AxisSide::Right)
            };
            if !valid_side {
                return Err(Error::Data(
                    format!(
                        "secondary axis side {side:?} cannot be assigned as the {} axis",
                        if horizontal { "horizontal" } else { "vertical" }
                    )
                    .into(),
                ));
            }
            let matching: Vec<&SecondaryAxis> =
                existing.iter().filter(|s| s.side() == *side).collect();
            if bare_side && matching.len() > 1 {
                return Err(Error::Data(
                    format!(
                        "ambiguous bare axis side {side:?}: {} secondary axes exist on {side:?} (indices 0..{}); specify AxisRef::secondary({side:?}, index) explicitly",
                        matching.len(),
                        matching.len()
                    )
                    .into(),
                ));
            }
            if let Some(found) = matching.get(*index) {
                match found.kind() {
                    SecondaryAxisKind::Independent => Ok(None),
                    _ if positions_only => Ok(None),
                    SecondaryAxisKind::Converted(_) | SecondaryAxisKind::ConvertedUnit(_) => Err(Error::Data(
                        format!(
                            "cannot attach an overlay layer to converted secondary axis {side:?}[{index}]; declare an independent secondary axis or choose a free index"
                        )
                        .into(),
                    )),
                }
            } else if *index == matching.len() {
                let mut created = SecondaryAxis::independent(*side);
                if let Some(opts) = inherited_options {
                    created = created.options(opts.clone())?;
                }
                Ok(Some(created))
            } else {
                Err(Error::Data(
                    format!(
                        "secondary axis index {side:?}[{index}] is out of range (currently {} axis/axes on {side:?})",
                        matching.len()
                    )
                    .into(),
                ))
            }
        }
    }
}

/// Validate a [`ViewTarget`] against a host plot's facets or composite regions
/// (`Marginal` / `Matrix`).
pub(crate) fn validate_view_target_against_host_plot(
    host: &PlotDescription,
    target: &ViewTarget,
    context: &str,
) -> Result<()> {
    validate_view_target_against_host(host.facet_spec(), target, context)?;
    if let ViewTarget::Members(paths) = target {
        for path in paths {
            validate_host_panel_path(host, path, context)?;
        }
    }
    Ok(())
}

fn validate_host_panel_path(host: &PlotDescription, path: &PanelPath, context: &str) -> Result<()> {
    let steps = path.steps();
    if steps.is_empty() {
        return Ok(());
    }
    let rest = if let Some(spec) = host.facet_spec() {
        if let Some(PanelStep::Facet(cell)) = steps.first() {
            validate_facet_cell_exists(spec, cell, context)?;
            &steps[1..]
        } else {
            return Err(Error::Data(
                format!(
                    "{context}: panel path {path:?} on faceted host must begin with a facet cell"
                )
                .into(),
            ));
        }
    } else {
        steps
    };
    if rest.is_empty() {
        return Ok(());
    }
    match host.kind() {
        PlotKind::Marginal => match rest {
            [PanelStep::Marginal(_)] => Ok(()),
            _ => Err(Error::Data(
                format!(
                    "{context}: Marginal host expects a single MarginalRegion step (Joint, Top, or Right), got {path:?}"
                )
                .into(),
            )),
        },
        PlotKind::Upset => match rest {
            [PanelStep::UpsetAttribute(index)]
                if *index < host.payload.upset_attributes.len() =>
            {
                Ok(())
            }
            _ => Err(Error::Data(
                format!(
                    "{context}: UpSet host expects a valid UpsetAttribute step, got {path:?}"
                )
                .into(),
            )),
        },
        PlotKind::Matrix => match rest {
            [PanelStep::Matrix(x_key, y_key)] => {
                let vars = host.matrix_variables().ok_or_else(|| {
                    Error::Data(format!("{context}: Matrix host is missing variables").into())
                })?;
                vars.cell(x_key, y_key).map_err(|e| e.with_prefix(context))?;
                Ok(())
            }
            _ => Err(Error::Data(
                format!(
                    "{context}: Matrix host expects a single Matrix(x, y) step, got {path:?}"
                )
                .into(),
            )),
        },
        _ => Err(Error::Data(
            format!(
                "{context}: panel path {path:?} targets a sub-region that does not exist on {} host",
                host.kind().name()
            )
            .into(),
        )),
    }
}

/// Semantic domain family of one plot axis (`B04` compatibility checking).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AxisDomainKind {
    Numeric,
    Temporal(TemporalKind),
    Categorical {
        reversed: bool,
    },
    /// Untrained host axis (`Drawing` with declared visible axis and no data/limits yet).
    Any,
    /// Host does not declare this axis at all (e.g. axisless `Drawing` or composite without target).
    None,
}

impl AxisDomainKind {
    pub(crate) fn from_axis_values(values: &AxisValues) -> Self {
        match values {
            AxisValues::Numeric(_) => Self::Numeric,
            AxisValues::Category(_) | AxisValues::Keys(_) => Self::Categorical { reversed: false },
            AxisValues::Date(_) => Self::Temporal(TemporalKind::Date),
            AxisValues::Instant(_) => Self::Temporal(TemporalKind::Instant),
            AxisValues::Duration(_) => Self::Temporal(TemporalKind::Duration),
        }
    }

    pub(crate) fn is_categorical(self) -> bool {
        matches!(self, Self::Categorical { .. })
    }

    pub(crate) fn is_reversed_categorical(self) -> bool {
        matches!(self, Self::Categorical { reversed: true })
    }

    pub(crate) fn describe(self) -> &'static str {
        match self {
            Self::Numeric => "numeric",
            Self::Temporal(TemporalKind::Date) => "temporal(date)",
            Self::Temporal(TemporalKind::Instant) => "temporal(instant)",
            Self::Temporal(TemporalKind::Duration) => "temporal(duration)",
            Self::Categorical { .. } => "categorical",
            Self::Any => "untrained",
            Self::None => "absent",
        }
    }

    pub(crate) fn compatible_with_host(self, host: Self) -> bool {
        if matches!(self, Self::None) || matches!(host, Self::None) {
            return false;
        }
        match (self, host) {
            (Self::Any, _)
            | (_, Self::Any)
            | (Self::Numeric, Self::Numeric)
            | (Self::Categorical { .. }, Self::Categorical { .. }) => true,
            (Self::Temporal(a), Self::Temporal(b)) => a == b,
            _ => false,
        }
    }
}

/// Determine `[x_domain, y_domain]` for any [`PlotDescription`] across all `PlotKind`s.
#[expect(
    clippy::too_many_lines,
    reason = "exhaustive plot-input axis domain kind dispatch"
)]
pub(crate) fn plot_axis_domain_kinds(desc: &PlotDescription) -> [AxisDomainKind; 2] {
    if let Some((values, side)) = desc.native_positions() {
        let mut domains = [AxisDomainKind::Numeric, AxisDomainKind::Numeric];
        domains[side] = AxisDomainKind::from_axis_values(values);
        return domains;
    }
    match desc.input_ref() {
        PlotInput::PartialDependence(input) => [
            AxisDomainKind::from_axis_values(&input.grid),
            AxisDomainKind::Numeric,
        ],
        PlotInput::Stackplot(input) => [
            AxisDomainKind::from_axis_values(&input.x),
            AxisDomainKind::Numeric,
        ],
        PlotInput::Horizon { x, .. }
        | PlotInput::Area { x, .. }
        | PlotInput::Ribbon { x, .. }
        | PlotInput::FillBetween { x, .. } => match desc.fill_orientation_spec() {
            crate::coordinates::Orientation::Vertical => {
                [AxisDomainKind::from_axis_values(x), AxisDomainKind::Numeric]
            }
            crate::coordinates::Orientation::Horizontal => {
                [AxisDomainKind::Numeric, AxisDomainKind::from_axis_values(x)]
            }
        },
        PlotInput::Scatter { x, y, .. }
        | PlotInput::Errorbar { x, y, .. }
        | PlotInput::Line { x, y }
        | PlotInput::Trajectory { x, y, .. }
        | PlotInput::LinePath { x, y, .. } => [
            AxisDomainKind::from_axis_values(x),
            AxisDomainKind::from_axis_values(y),
        ],
        PlotInput::Step { x, .. } => [AxisDomainKind::from_axis_values(x), AxisDomainKind::Numeric],
        PlotInput::Stairs { edges, .. } => match desc.stairs_orientation_spec() {
            crate::coordinates::Orientation::Vertical => [
                AxisDomainKind::from_axis_values(edges),
                AxisDomainKind::Numeric,
            ],
            crate::coordinates::Orientation::Horizontal => [
                AxisDomainKind::Numeric,
                AxisDomainKind::from_axis_values(edges),
            ],
        },
        PlotInput::Stem {
            position,
            orientation,
            ..
        } => {
            let pos = AxisDomainKind::from_axis_values(position);
            match orientation {
                crate::coordinates::Orientation::Vertical => [pos, AxisDomainKind::Numeric],
                crate::coordinates::Orientation::Horizontal => [AxisDomainKind::Numeric, pos],
            }
        }
        PlotInput::Rugplot { values, side } => {
            let val = AxisDomainKind::from_axis_values(values);
            match side {
                crate::coordinates::AxisSide::Bottom | crate::coordinates::AxisSide::Top => {
                    [val, AxisDomainKind::Numeric]
                }
                crate::coordinates::AxisSide::Left | crate::coordinates::AxisSide::Right => {
                    [AxisDomainKind::Numeric, val]
                }
            }
        }
        PlotInput::Strip { orientation, .. } => {
            let cat = AxisDomainKind::Categorical { reversed: false };
            if *orientation == crate::coordinates::Orientation::Vertical {
                [cat, AxisDomainKind::Numeric]
            } else {
                [AxisDomainKind::Numeric, cat]
            }
        }
        PlotInput::Eventplot {
            times,
            layout,
            line_offsets,
            orientation,
            ..
        } => {
            let time_domain = AxisDomainKind::from_axis_values(times);
            let lane_domain = if let Some(offsets) = line_offsets {
                AxisDomainKind::from_axis_values(offsets)
            } else if layout.flat_lanes().is_some() || layout.sets().is_some() {
                AxisDomainKind::Categorical { reversed: false }
            } else {
                AxisDomainKind::Numeric
            };
            match orientation {
                crate::coordinates::Orientation::Horizontal => [time_domain, lane_domain],
                crate::coordinates::Orientation::Vertical => [lane_domain, time_domain],
            }
        }
        PlotInput::Timeline {
            start,
            lanes,
            lane_extent,
            ..
        } => {
            let time_domain = AxisDomainKind::from_axis_values(start);
            let lane_domain = if let Some(extent) = lane_extent {
                AxisDomainKind::from_axis_values(&extent.lower)
            } else if lanes.is_some() {
                AxisDomainKind::Categorical { reversed: false }
            } else {
                AxisDomainKind::Numeric
            };
            [time_domain, lane_domain]
        }
        PlotInput::Ohlc { time, .. } => [
            AxisDomainKind::from_axis_values(time),
            AxisDomainKind::Numeric,
        ],
        PlotInput::SummaryLine { x, .. } => {
            [AxisDomainKind::from_axis_values(x), AxisDomainKind::Numeric]
        }
        PlotInput::Histogram { .. }
        | PlotInput::Dotplot(_)
        | PlotInput::Density { .. }
        | PlotInput::DensityCurve { .. }
        | PlotInput::Ecdf { .. }
        | PlotInput::Qq { .. }
        | PlotInput::EllipseSamples { .. }
        | PlotInput::SuppliedEllipse { .. }
        | PlotInput::Regression { .. }
        | PlotInput::Marginal { .. }
        | PlotInput::Matrix { .. }
        | PlotInput::Euler { .. }
        | PlotInput::Upset { .. } => [AxisDomainKind::Numeric, AxisDomainKind::Numeric],
        PlotInput::Bar { .. }
        | PlotInput::StackedBar { .. }
        | PlotInput::Boxplot { .. }
        | PlotInput::BoxplotSummary { .. }
        | PlotInput::Boxenplot { .. }
        | PlotInput::BoxenplotSummary { .. }
        | PlotInput::Raincloud { .. }
        | PlotInput::Interaction { .. } => [
            AxisDomainKind::Categorical { reversed: false },
            AxisDomainKind::Numeric,
        ],
        PlotInput::Violin { .. } | PlotInput::ViolinCurves { .. } => {
            if desc.violin_orientation() == crate::coordinates::Orientation::Horizontal {
                [
                    AxisDomainKind::Numeric,
                    AxisDomainKind::Categorical { reversed: false },
                ]
            } else {
                [
                    AxisDomainKind::Categorical { reversed: false },
                    AxisDomainKind::Numeric,
                ]
            }
        }
        PlotInput::HorizontalBar { .. }
        | PlotInput::StackedHorizontalBar { .. }
        | PlotInput::Ridgeline { .. }
        | PlotInput::RidgelineCurves { .. }
        | PlotInput::Beeswarm { .. }
        | PlotInput::Waterfall { .. } => [
            AxisDomainKind::Numeric,
            AxisDomainKind::Categorical { reversed: false },
        ],
        PlotInput::PointInterval { .. }
        | PlotInput::Coefficient { .. }
        | PlotInput::Forest { .. }
        | PlotInput::Dumbbell { .. }
        | PlotInput::StageFunnel { .. } => [
            AxisDomainKind::Numeric,
            AxisDomainKind::Categorical { reversed: true },
        ],
        PlotInput::Heatmap { .. } | PlotInput::CalendarHeatmap { .. } => [
            AxisDomainKind::Categorical { reversed: false },
            AxisDomainKind::Categorical { reversed: true },
        ],
        PlotInput::Waffle(_) | PlotInput::Table(_) | PlotInput::Indicator(_) => {
            [AxisDomainKind::None; 2]
        }
        PlotInput::LineFunction(_) | PlotInput::LinePathFunction(_) => {
            [AxisDomainKind::Numeric, AxisDomainKind::Numeric]
        }
        PlotInput::Drawing => drawing_axis_domain_kinds(desc),
    }
}

fn drawing_axis_domain_kinds(desc: &PlotDescription) -> [AxisDomainKind; 2] {
    if desc.panel_root.is_some() {
        // Hidden axes are trained by the direct declaration, not by a host Plot.
        return [
            infer_drawing_axis_kind(desc, true),
            infer_drawing_axis_kind(desc, false),
        ];
    }
    let declared = desc.drawing_axes_spec();
    if declared.is_empty() {
        return [AxisDomainKind::None, AxisDomainKind::None];
    }
    let has_x = declared.contains(&AxisRef::X);
    let has_y = declared.contains(&AxisRef::Y);
    let mut x_kind = if has_x {
        infer_drawing_axis_kind(desc, true)
    } else {
        AxisDomainKind::None
    };
    let mut y_kind = if has_y {
        infer_drawing_axis_kind(desc, false)
    } else {
        AxisDomainKind::None
    };
    if has_x && matches!(x_kind, AxisDomainKind::Any) && desc.x_axis_spec().window.is_some() {
        x_kind = AxisDomainKind::Numeric;
    }
    if has_y && matches!(y_kind, AxisDomainKind::Any) && desc.y_axis_spec().window.is_some() {
        y_kind = AxisDomainKind::Numeric;
    }
    [x_kind, y_kind]
}

pub(crate) fn infer_drawing_axis_kind(desc: &PlotDescription, horizontal: bool) -> AxisDomainKind {
    let spec = if horizontal {
        desc.x_axis_spec()
    } else {
        desc.y_axis_spec()
    };
    if let Some(tw) = &spec.temporal_window {
        return AxisDomainKind::Temporal(tw.kind());
    }
    if let Some(ticks) = &spec.temporal_exact_ticks {
        if let Some(k) = ticks.first().and_then(|t| t.position.temporal_kind()) {
            return AxisDomainKind::Temporal(k);
        }
    }
    let target_axis = if horizontal { AxisRef::X } else { AxisRef::Y };
    for entry in desc.added_layers_spec() {
        if !entry.visible() {
            continue;
        }
        match &entry.content {
            AddedLayerContent::Authored(layer) => {
                let mut found = None;
                if layer.stat.is_some() {
                    if let Some(kind) = layer.stat_axis_kind(horizontal, &target_axis) {
                        return kind;
                    }
                    continue;
                }
                let _ = layer.visit_axis_values(horizontal, &target_axis, |col, _| {
                    if found.is_none() {
                        found = Some(AxisDomainKind::from_axis_values(col));
                    }
                    Ok(())
                });
                if let Some(k) = found {
                    return k;
                }
            }
            AddedLayerContent::Scientific(sci) => {
                let assigned = if horizontal {
                    entry.content.x_axis()
                } else {
                    entry.content.y_axis()
                };
                if matches!(assigned, Some(AxisRef::Secondary { .. })) {
                    continue;
                }
                let kinds = plot_axis_domain_kinds(&sci.source);
                let k = kinds[usize::from(!horizontal)];
                if !matches!(k, AxisDomainKind::Any | AxisDomainKind::None) {
                    return k;
                }
            }
        }
    }
    AxisDomainKind::Any
}

fn extract_marginal_source(
    other: &PlotDescription,
    region: &PanelPath,
    x: &crate::NumericValues,
    y: &crate::NumericValues,
) -> Result<PlotDescription> {
    let [PanelStep::Marginal(part)] = region.steps() else {
        return Err(Error::Data(
            format!(
                "extracting a Marginal source view requires a single MarginalRegion step (Joint, Top, or Right), got {region:?}"
            )
            .into(),
        ));
    };
    if let Some(panel) = other.mounted_strip(region) {
        return Ok(panel.child.clone());
    }
    let mut extracted = other.clone();
    let (new_kind, new_input) = match part {
        MarginalRegion::Joint => (
            PlotKind::Scatter,
            PlotInput::Scatter {
                cells: false,
                x: AxisValues::Numeric(x.clone()),
                y: AxisValues::Numeric(y.clone()),
            },
        ),
        MarginalRegion::Top => (
            PlotKind::Density,
            PlotInput::Density {
                grid: None,
                values: x.clone(),
                weights: None,
            },
        ),
        MarginalRegion::Right => (
            PlotKind::Density,
            PlotInput::Density {
                grid: None,
                values: y.clone(),
                weights: None,
            },
        ),
    };
    extracted.kind = new_kind;
    let p = extracted.payload_mut();
    p.strips = [None, None, None];
    p.input = std::sync::Arc::new(new_input);
    p.default_theme = None;
    p.added_layers.clear();
    p.layer_draw_order = vec![LayerSlot::Primary];
    p.primary_present = true;
    p.primary_visible = other.primary_visible_override();
    if !matches!(part, MarginalRegion::Joint) {
        if matches!(part, MarginalRegion::Right) {
            p.axes[0].units = p.axes[1].units.take();
        }
        p.axes[1].units = None;
        if let Some(units) = &mut p.axes[0].units {
            units.window = [None, None];
            units.ticks = None;
        }
        p.axes[0].window = None;
        p.axes[1].window = None;
        p.axes[0].exact_ticks = None;
        p.axes[1].exact_ticks = None;
    }
    Ok(extracted)
}

/// Extract a single-panel native [`PlotDescription`] from a composite `Marginal` or `Matrix`
/// source plot at `region`, preserving `source_rows`, `hue`, `alpha`, explicit `theme`, and
/// `element_overrides`.
pub(crate) fn extract_composite_source_view(
    other: &PlotDescription,
    region: &PanelPath,
) -> Result<PlotDescription> {
    let steps = region.steps();
    match other.input_ref() {
        PlotInput::Marginal { x, y } => extract_marginal_source(other, region, x, y),
        PlotInput::Matrix { variables } => {
            let [PanelStep::Matrix(x_key, y_key)] = steps else {
                return Err(Error::Data(
                    format!(
                        "extracting a Matrix source view requires a single Matrix(x, y) step, got {region:?}"
                    )
                    .into(),
                ));
            };
            let (x, y) = variables.cell(x_key, y_key).map_err(|e| e.with_prefix("overlay source_view"))?;
            if let Some(cell) = other.matrix_child(region)? {
                return Ok(cell.child.clone());
            }
            let x_var = &variables.variables()[x];
            let y_var = &variables.variables()[y];
            let mut extracted = other.clone();
            let (new_kind, new_input) = if x_key == y_key && other.matrix_density(x) {
                (
                    PlotKind::Density,
                    PlotInput::Density {
                        grid: None,
                        values: x_var.values.clone(), weights: None,
                    },
                )
            } else {
                (
                    PlotKind::Scatter,
                    PlotInput::Scatter {
                cells:false,
                        x: AxisValues::Numeric(x_var.values.clone()),
                        y: AxisValues::Numeric(y_var.values.clone()),
                    },
                )
            };
            extracted.kind = new_kind;
            let p = extracted.payload_mut();
            p.matrix_regions = None;
            p.input = std::sync::Arc::new(new_input);
            p.default_theme = None;
            p.added_layers.clear();
            p.layer_draw_order = vec![LayerSlot::Primary];
            p.primary_present = true;
            p.primary_visible = other.primary_visible_override();
            p.axes[0].window = None;
            p.axes[1].window = None;
            p.axes[0].exact_ticks = None;
            p.axes[1].exact_ticks = None;
            extracted.extract_matrix_units([x_key, y_key]);
            Ok(extracted)
        }
        _ => Err(Error::Data(
            format!(
                "source_panel {region:?} requires a composite Marginal or Matrix source plot, got {}",
                other.kind().name()
            )
            .into(),
        )),
    }
}

/// Validate genuine semantic/coordinate compatibility before attaching a native
/// [`ScientificLayer`] onto `host` (`B04` / `B08`).
#[expect(
    clippy::too_many_lines,
    reason = "checks domain, temporal subtype, Forest log10, coordinate, aspect, scale, direction, and secondary-axis compatibility atomically"
)]
pub(crate) fn validate_scientific_overlay_compatibility(
    host: &PlotDescription,
    source: &PlotDescription,
    options: &Overlay,
) -> Result<()> {
    if source.kind() == PlotKind::Drawing {
        return Ok(());
    }
    if matches!(source.kind(), PlotKind::Marginal | PlotKind::Matrix) {
        return Err(Error::Data(
            format!(
                "cannot overlay composite {} plot directly; select one sub-panel via source_panel / source_view",
                source.kind().name()
            )
            .into(),
        ));
    }
    // Composite host requires an explicit panel target naming a single sub-panel (or Members list).
    if matches!(host.kind(), PlotKind::Marginal | PlotKind::Matrix) {
        let Some(target) = &options.target else {
            return Err(Error::Data(
                format!(
                    "overlaying onto composite {} host requires explicit target panel path naming the destination sub-panel",
                    host.kind().name()
                )
                .into(),
            ));
        };
        if matches!(target, ViewTarget::Facet(_)) {
            return Err(Error::Data(
                format!(
                    "overlaying onto composite {} host requires a PanelPath target naming the sub-panel",
                    host.kind().name()
                )
                .into(),
            ));
        }
    }
    // Axisless Drawing host cannot host data-space scientific layers without axes.
    if host.kind() == PlotKind::Drawing
        && host.drawing_axes_spec().is_empty()
        && host.panel_root.is_none()
    {
        return Err(Error::Data(
            format!(
                "cannot attach scientific {} layer to an axisless Drawing host; declare visible axes via .axes([AxisRef::X, AxisRef::Y]) first",
                source.kind().name()
            )
            .into(),
        ));
    }

    let host_kinds = plot_axis_domain_kinds(host);
    let src_kinds = plot_axis_domain_kinds(source);
    let shares_x = !matches!(options.x_axis, Some(AxisRef::Secondary { .. }));
    let shares_y = !matches!(options.y_axis, Some(AxisRef::Secondary { .. }));

    // Check domain compatibility on each shared primary axis.
    if shares_x && !src_kinds[0].compatible_with_host(host_kinds[0]) {
        return Err(Error::Data(
            format!(
                "incompatible x-axis domain: {} source has {} x-axis, but {} host has {} x-axis (assign an independent secondary x_axis or match domain kinds)",
                source.kind().name(),
                src_kinds[0].describe(),
                host.kind().name(),
                host_kinds[0].describe(),
            )
            .into(),
        ));
    }
    if shares_y && !src_kinds[1].compatible_with_host(host_kinds[1]) {
        return Err(Error::Data(
            format!(
                "incompatible y-axis domain: {} source has {} y-axis, but {} host has {} y-axis (assign an independent secondary y_axis or match domain kinds)",
                source.kind().name(),
                src_kinds[1].describe(),
                host.kind().name(),
                host_kinds[1].describe(),
            )
            .into(),
        ));
    }

    // Forest with Log10 pre-logs its x data directly in prepare(); refuse mixing with linear host x.
    let src_forest_log =
        source.kind() == PlotKind::Forest && source.axis_scale_spec() == AxisScale::Log10;
    let host_forest_log =
        host.kind() == PlotKind::Forest && host.axis_scale_spec() == AxisScale::Log10;
    if shares_x && src_forest_log != host_forest_log {
        return Err(Error::Data(
            "incompatible Forest log10 x-axis representation: pre-logged Forest layer cannot share a primary x-axis with a non-logged host (match scales or use an independent secondary x_axis)".into(),
        ));
    }

    // Explicit non-default coordinate system or aspect conflict.
    if source.coordinates_spec() != &crate::coordinates::Coordinates::default()
        && source.coordinates_spec() != host.coordinates_spec()
    {
        return Err(Error::Data(
            format!(
                "incompatible coordinate system: {} source specifies non-default coordinates differing from {} host",
                source.kind().name(),
                host.kind().name(),
            )
            .into(),
        ));
    }
    if source.aspect_spec() != crate::coordinates::Aspect::default()
        && source.aspect_spec() != host.aspect_spec()
    {
        return Err(Error::Data(
            format!(
                "incompatible aspect ratio: {} source specifies an explicit aspect ratio differing from {} host",
                source.kind().name(),
                host.kind().name(),
            )
            .into(),
        ));
    }

    // Explicit non-default axis scale or reversal conflict when sharing host primary axis.
    let src_x = source.x_axis_spec();
    let host_x = host.x_axis_spec();
    if shares_x && !src_kinds[0].is_categorical() {
        if src_x.scale != AxisScale::Linear && src_x.scale != host_x.scale {
            return Err(Error::Data(
                format!(
                    "incompatible x-axis scale: {} source specifies {:?} scale while {} host uses {:?} (assign an independent secondary x_axis or match scales)",
                    source.kind().name(),
                    src_x.scale,
                    host.kind().name(),
                    host_x.scale,
                )
                .into(),
            ));
        }
        if src_x.reversed && !host_x.reversed {
            return Err(Error::Data(
                format!(
                    "incompatible x-axis direction: {} source specifies reversed x-axis while {} host is not reversed",
                    source.kind().name(),
                    host.kind().name(),
                )
                .into(),
            ));
        }
    }
    let src_y = source.y_axis_spec();
    let host_y = host.y_axis_spec();
    if shares_y && !src_kinds[1].is_categorical() {
        if src_y.scale != AxisScale::Linear && src_y.scale != host_y.scale {
            return Err(Error::Data(
                format!(
                    "incompatible y-axis scale: {} source specifies {:?} scale while {} host uses {:?} (assign an independent secondary y_axis or match scales)",
                    source.kind().name(),
                    src_y.scale,
                    host.kind().name(),
                    host_y.scale,
                )
                .into(),
            ));
        }
        if src_y.reversed && !host_y.reversed {
            return Err(Error::Data(
                format!(
                    "incompatible y-axis direction: {} source specifies reversed y-axis while {} host is not reversed",
                    source.kind().name(),
                    host.kind().name(),
                )
                .into(),
            ));
        }
    }

    // Independent secondary axis cannot host categorical scientific axes (SecondaryAxis is quantitative).
    if !shares_x && src_kinds[0].is_categorical() {
        return Err(Error::Data(
            format!(
                "cannot assign categorical x-axis of {} source to a numeric/temporal secondary x-axis",
                source.kind().name()
            )
            .into(),
        ));
    }
    if !shares_y && src_kinds[1].is_categorical() {
        return Err(Error::Data(
            format!(
                "cannot assign categorical y-axis of {} source to a numeric/temporal secondary y-axis",
                source.kind().name()
            )
            .into(),
        ));
    }

    // Complementary/matching Heatmap triangle layouts are both valid; non-square/invalid data
    // is rejected directly during native heatmap::prepare().
    Ok(())
}

/// Build the exact ordered list of `(AddedLayerContent, is_primary_source)` entries to attach
/// for `Plot::overlay_with`, preserving the source plot's native primary scientific layer AND
/// all of its already-attached layers in their TRUE relative `layer_draw_order` (`B04`).
#[expect(
    clippy::too_many_lines,
    reason = "preserves source plot primary and attached layers in exact layer_draw_order across faceted and composite sources"
)]
pub(crate) fn build_overlay_entries(
    host: &PlotDescription,
    other: &PlotDescription,
    options: &Overlay,
    base_ordinal: usize,
) -> Result<OverlayBatch> {
    // 1. Validate source_view for faceted source plots.
    if let Some(spec) = other.facet_spec() {
        let Some(cell) = &options.source_view else {
            return Err(Error::Data(
                "overlaying a faceted source plot requires explicit source_view specifying one original facet cell".into(),
            ));
        };
        validate_facet_cell_exists(spec, cell, "overlay source_view")?;
    } else if options.source_view.is_some() {
        return Err(Error::Data(
            "overlay source_view requires a faceted source plot".into(),
        ));
    }

    // 2. Validate / extract composite source_region (`Marginal` / `Matrix`).
    let primary_source_desc = if matches!(other.kind(), PlotKind::Marginal | PlotKind::Matrix) {
        let Some(region) = &options.source_region else {
            return Err(Error::Data(
                format!(
                    "overlaying a composite {} plot requires explicit source_panel / source_view selecting one sub-panel",
                    other.kind().name()
                )
                .into(),
            ));
        };
        Some(extract_composite_source_view(other, region)?)
    } else {
        if options.source_region.is_some() {
            return Err(Error::Data(
                format!(
                    "overlay source_panel requires a composite Marginal or Matrix source plot, got {}",
                    other.kind().name()
                )
                .into(),
            ));
        }
        (other.kind() != PlotKind::Drawing && other.primary_present_spec()).then(|| other.clone())
    };

    if let Some(ref primary_desc) = primary_source_desc {
        validate_scientific_overlay_compatibility(host, primary_desc, options)?;
    }

    // 3. Emit attached layers and primary layer in `other`'s exact `layer_draw_order`.
    let added = other.added_layers_spec();
    let draw_order = other.layer_draw_order_spec();
    let mut result: Vec<(AddedLayerContent, bool)> = Vec::new();
    let mut emitted_slots: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut emitted_primary = false;

    let make_primary = |desc: PlotDescription| -> (AddedLayerContent, bool) {
        // Use base_ordinal + 1 so the very first overlaid unstyled single-series gets a
        // distinct accent color offset from the host primary (which uses accent 0).
        let mut sci = ScientificLayer::from_overlay(&desc, base_ordinal.saturating_add(1));
        sci.source_view.clone_from(&options.source_view);
        sci.source_region.clone_from(&options.source_region);
        (AddedLayerContent::Scientific(Box::new(sci)), true)
    };

    let push_child = |entry: &crate::builder::AddedLayerEntry,
                      out: &mut Vec<(AddedLayerContent, bool)>| {
        if let (Some(guide), Some(cell)) = (entry.guide(), &options.source_view) {
            if !guide.matches_destination(other, Some(cell)) {
                return;
            }
        }
        if let Some(target) = entry.content.facet_target() {
            if let Some(cell) = &options.source_view {
                if !target.matches_panel(Some(cell), &PanelPath::root().facet(cell.clone())) {
                    return;
                }
            } else if let Some(region) = &options.source_region {
                if !target.matches_panel(None, region) {
                    return;
                }
            }
        }
        let content = entry.content.clone();
        out.push((content, false));
    };

    if draw_order.is_empty() {
        if let Some(desc) = primary_source_desc {
            result.push(make_primary(desc));
        }
        for entry in added {
            push_child(entry, &mut result);
        }
    } else {
        let mut primary_opt = primary_source_desc;
        for &slot in draw_order {
            match slot {
                LayerSlot::Primary => {
                    if let Some(desc) = primary_opt.take() {
                        result.push(make_primary(desc));
                        emitted_primary = true;
                    }
                }
                LayerSlot::Added(slot_id) => {
                    if let Some(entry) = added.iter().find(|e| e.slot == slot_id) {
                        emitted_slots.insert(slot_id);
                        push_child(entry, &mut result);
                    }
                }
            }
        }
        if !emitted_primary {
            if let Some(desc) = primary_opt.take() {
                result.push(make_primary(desc));
            }
        }
        for entry in added {
            if !emitted_slots.contains(&entry.slot) {
                push_child(entry, &mut result);
            }
        }
    }

    if result.is_empty() && other.kind() == PlotKind::Drawing {
        // Overlaying an empty Drawing is a valid no-op layer attachment (preserves slot semantics).
        result.push((
            AddedLayerContent::Authored(Box::new(crate::elements::AuthoredLayer::new(Vec::new()))),
            true,
        ));
    } else if !result.iter().any(|(_, is_primary)| *is_primary) {
        if let Some(first) = result.first_mut() {
            first.1 = true;
        }
    }

    OverlayBatch::from_plot(other, result, options, None)
}

pub(crate) fn facet_mask_for_spec(spec: &FacetSpec, cell: &FacetCell) -> Vec<bool> {
    match (spec.row_values(), spec.column_values(), spec.wrap_values()) {
        (Some(row_col), Some(col_col), None) => {
            let Some((rk, ck)) = cell.raw_grid() else {
                return Vec::new();
            };
            let rkv = row_col.key_values();
            let ckv = col_col.key_values();
            (0..rkv.len().min(ckv.len()))
                .map(|i| {
                    rkv.key_at(i).is_some_and(|r| r == *rk)
                        && ckv.key_at(i).is_some_and(|c| c == *ck)
                })
                .collect()
        }
        (Some(single), None, None) | (None, Some(single), None) | (None, None, Some(single)) => {
            let Some(k) = cell.raw_single() else {
                return Vec::new();
            };
            let kv = single.key_values();
            (0..kv.len())
                .map(|i| kv.key_at(i).is_some_and(|v| v == *k))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Compute combined automatic numeric bounds `(min, max)` contributed by all
/// visible added layers targeting a specific independent secondary axis `(side, index)`,
/// scoped to `facet_cell` / `panel_path` when computing per-panel bounds on a faceted plot.
pub(crate) fn independent_secondary_bounds(
    source: &PlotDescription,
    side: AxisSide,
    index: usize,
    kind: crate::orchestrator::scientific_overlay::OverlayBounds,
    facet_cell: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
    scientific_overlay_sets: &[&[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>]],
) -> crate::Result<Option<(f64, f64)>> {
    let horizontal = side.is_horizontal();
    let target = AxisRef::Secondary { side, index };
    let mut acc: Option<(f64, f64)> = None;
    let default_path = PanelPath::root();
    let effective_path = panel_path.unwrap_or(&default_path);
    // Respect host FacetScales: when the axis is Fixed across facets, pool all facet panels;
    // when Free (or explicit per-panel query with free axis), scope to the current facet cell.
    let filter_by_facet = facet_cell.is_some()
        && source.facet_spec().is_some_and(|spec| {
            use crate::spec::FacetScales;
            match spec.scale_policy() {
                FacetScales::Fixed => false,
                FacetScales::Free => true,
                FacetScales::FreeX => horizontal,
                FacetScales::FreeY => !horizontal,
            }
        });
    for entry in source.added_layers_spec() {
        let content = &entry.content;
        if !content.visible() {
            continue;
        }
        if filter_by_facet {
            if entry
                .guide()
                .is_some_and(|guide| !guide.matches_destination(source, facet_cell))
            {
                continue;
            }
            if let Some(ft) = content.facet_target() {
                if !ft.matches_panel(facet_cell, effective_path) {
                    continue;
                }
            }
        }
        let use_axis = if horizontal {
            content.domain_use().includes_x()
        } else {
            content.domain_use().includes_y()
        };
        if !use_axis {
            continue;
        }
        match content {
            AddedLayerContent::Authored(layer) => {
                if layer.stat.is_some() {
                    for overlays in scientific_overlay_sets {
                        for view in crate::orchestrator::scientific_overlay::stat::views(
                            overlays, entry.slot, layer,
                        ) {
                            view.axis_numeric_bounds_for_axis(
                                horizontal,
                                Some(&target),
                                None,
                                None,
                                &mut acc,
                            )?;
                        }
                    }
                    continue;
                }
                let row_mask = layer.row_mask(if filter_by_facet { facet_cell } else { None });
                layer.axis_numeric_bounds_for_axis(
                    horizontal,
                    Some(&target),
                    row_mask.as_deref(),
                    None,
                    &mut acc,
                )?;
            }
            AddedLayerContent::Scientific(_) => {
                let assigned = if horizontal {
                    content.x_axis()
                } else {
                    content.y_axis()
                };
                if assigned != Some(&target) {
                    continue;
                }
                for overlays in scientific_overlay_sets {
                    if let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                        overlays, entry.slot,
                    ) {
                        crate::orchestrator::scientific_overlay::overlay_axis_bounds(
                            kind, ov, horizontal, &mut acc,
                        );
                    }
                }
            }
        }
    }
    Ok(acc)
}

pub(crate) fn independent_secondary_auto_bounds(
    source: &PlotDescription,
    side: AxisSide,
    index: usize,
    scale: &AxisScale,
    facet_cell: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
    scientific_overlay_sets: &[&[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>]],
) -> crate::Result<Option<(f64, f64)>> {
    let acc = independent_secondary_bounds(
        source,
        side,
        index,
        crate::orchestrator::scientific_overlay::OverlayBounds::Automatic,
        facet_cell,
        panel_path,
        scientific_overlay_sets,
    )?;
    Ok(acc.map(|(lo, hi)| {
        if scale.is_nonlinear() {
            scale
                .auto_range((lo, hi), "secondary axis")
                .unwrap_or_else(|_| {
                    if (hi - lo).abs() <= 0.0 {
                        (lo - 0.5, hi + 0.5)
                    } else {
                        let pad = (hi - lo) * 0.05;
                        (lo - pad, hi + pad)
                    }
                })
        } else if (hi - lo).abs() <= 0.0 {
            (lo - 0.5, hi + 0.5)
        } else {
            let pad = (hi - lo) * 0.05;
            (lo - pad, hi + pad)
        }
    }))
}

pub(crate) fn split_mask_for_cols(
    split: Option<&CategoryValues>,
    split_col: Option<&CategoryValues>,
    cell: &FacetCell,
) -> Option<Vec<bool>> {
    match (split, split_col) {
        (Some(row_col), Some(col_col)) => {
            let (rk, ck) = cell.raw_grid()?;
            let rkv = row_col.key_values();
            let ckv = col_col.key_values();
            Some(
                (0..rkv.len().min(ckv.len()))
                    .map(|i| {
                        rkv.key_at(i).is_some_and(|r| r == *rk)
                            && ckv.key_at(i).is_some_and(|c| c == *ck)
                    })
                    .collect(),
            )
        }
        (Some(single), None) => {
            let k = cell.raw_single()?;
            let kv = single.key_values();
            Some(
                (0..kv.len())
                    .map(|i| kv.key_at(i).is_some_and(|v| v == *k))
                    .collect(),
            )
        }
        _ => None,
    }
}
