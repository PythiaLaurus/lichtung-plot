//! Targeted plot overlays, original-key facet routing, broadcast, split, and axis targeting (`B04` / `B08`).

use crate::builder::PlotDescription;
use crate::coordinates::{AxisRef, AxisSide, DataClip, SecondaryAxis, SecondaryAxisKind};
use crate::data::{AxisValues, RawKey};
use crate::elements::model::LayerOrder;
use crate::elements::scene::{AuthoredLayer, Element};
use crate::input::PlotInput;
use crate::layout::{FacetCell, PanelPath};
use crate::spec::FacetSpec;
use crate::{CategoryValues, Color, Error, NumericValues, Result, Text};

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

/// Whole-layer legend key directive for an overlaid or added layer (`B04`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum LayerKey {
    /// Retain automatic key generation from actual mappings (default).
    #[default]
    Auto,
    /// Suppress any legend key produced for this layer.
    Hidden,
    /// Label the entire layer with one explicit key entry.
    Label(Text),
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
    #[must_use]
    pub fn panel(path: PanelPath) -> Self {
        Self::Members(vec![path])
    }

    /// Target a non-empty list of explicit panel paths.
    pub fn members(paths: impl IntoIterator<Item = PanelPath>) -> Result<Self> {
        let list: Vec<PanelPath> = paths.into_iter().collect();
        if list.is_empty() {
            return Err(Error::Data(
                "ViewTarget::members requires at least one PanelPath".into(),
            ));
        }
        Ok(Self::Members(list))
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
    pub(crate) x_axis: Option<AxisRef>,
    pub(crate) y_axis: Option<AxisRef>,
    pub(crate) x_axis_bare_side: bool,
    pub(crate) y_axis_bare_side: bool,
    pub(crate) order: Option<LayerOrder>,
    pub(crate) domain: DomainUse,
    pub(crate) key: LayerKey,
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

    /// Control the whole-layer legend key entry.
    pub fn key(mut self, key: LayerKey) -> Self {
        self.key = key;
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

/// Verify that `cell` exists as an actual original facet level/pair in `spec`.
pub(crate) fn validate_facet_cell_exists(
    spec: &FacetSpec,
    cell: &FacetCell,
    context: &str,
) -> Result<()> {
    let contains_key = |col: &CategoryValues, needle: &RawKey| -> bool {
        let kv = col.key_values();
        (0..kv.len()).any(|i| kv.key_at(i).is_some_and(|k| k == *needle))
    };
    match (spec.row_values(), spec.column_values(), spec.wrap_values()) {
        (Some(row_col), Some(col_col), None) => {
            let Some((rk, ck)) = cell.get_grid() else {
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
            Ok(())
        }
        (Some(single), None, None) | (None, Some(single), None) | (None, None, Some(single)) => {
            let Some(k) = cell.get_single() else {
                return Err(Error::Data(
                    format!(
                        "{context}: 1D facet plot requires a single original facet key, got crossed cell {cell:?}"
                    )
                    .into(),
                ));
            };
            if !contains_key(single, k) {
                return Err(unknown_facet_key_error(context, k, single.name()));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn unknown_facet_key_error(context: &str, key: &RawKey, column: &str) -> Error {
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
                    SecondaryAxisKind::Converted(_) => Err(Error::Data(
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

/// Convert a source [`PlotDescription`] into a standalone [`AuthoredLayer`] for `Plot::overlay` (`B04`).
///
/// Preserves the source's primary scientific bindings (`x`, `y`, `hue`, `group`, `source_rows`,
/// aesthetic channels, point shape) and optionally slices by `source_view` when `other` is faceted.
#[expect(
    clippy::too_many_lines,
    reason = "handles primary scientific plot families uniformly for Plot::overlay"
)]
pub(crate) fn plot_to_authored_layer(
    other: &PlotDescription,
    source_view: Option<&FacetCell>,
    overlay_ordinal: usize,
) -> Result<AuthoredLayer> {
    let row_mask = if let Some(spec) = other.facet_spec() {
        let Some(cell) = source_view else {
            return Err(Error::Data(
                "overlaying a faceted source plot requires explicit source_view specifying one original facet cell".into(),
            ));
        };
        validate_facet_cell_exists(spec, cell, "overlay source_view")?;
        Some(facet_mask_for_spec(spec, cell))
    } else {
        if source_view.is_some() {
            return Err(Error::Data(
                "overlay source_view requires a faceted source plot".into(),
            ));
        }
        None
    };

    // Choose a distinct default color from the publication Okabe-Ito-inspired cycle so
    // overlaid series remain visually distinguishable from the primary series when unstyled.
    let cycle = [
        Color::rgb(213, 94, 0),
        Color::rgb(0, 158, 115),
        Color::rgb(204, 121, 167),
        Color::rgb(0, 114, 178),
        Color::rgb(230, 159, 0),
    ];
    let default_color = cycle[overlay_ordinal % cycle.len()];

    let mut layer = match other.input_ref() {
        PlotInput::Scatter { x, y } => {
            let mut pt = if other.point_color_spec().is_none() && other.hue_col().is_none() {
                Element::point().fill(crate::style::Paint::solid(default_color))
            } else {
                Element::point()
            };
            if let Some(shape) = other.point_shape_override_spec() {
                pt = pt.point_shape(shape.clone());
            }
            let mut l = AuthoredLayer::new(vec![pt]);
            l.x = Some(filter_axis_values(x, row_mask.as_deref())?);
            l.y = Some(filter_axis_values(y, row_mask.as_deref())?);
            l
        }
        PlotInput::Line { x, y } => {
            let mut elements =
                vec![Element::line().stroke(crate::style::Stroke::new(default_color, 2.0)?)];
            if other.markers_visible() {
                elements.push(
                    Element::point()
                        .fill(crate::style::Paint::solid(default_color))
                        .point_radius(2.8)?,
                );
            }
            let mut l = AuthoredLayer::new(elements);
            l.x = Some(filter_axis_values(x, row_mask.as_deref())?);
            l.y = Some(filter_axis_values(y, row_mask.as_deref())?);
            if let Some(series) = other.overlay_series_values() {
                l.group = Some(filter_category_values(series, row_mask.as_deref())?);
            }
            l
        }
        PlotInput::Trajectory { x, y, group } => {
            let line = Element::line().stroke(crate::style::Stroke::new(default_color, 2.0)?);
            let mut l = AuthoredLayer::new(vec![line]);
            l.x = Some(filter_axis_values(x, row_mask.as_deref())?);
            l.y = Some(filter_axis_values(y, row_mask.as_deref())?);
            l.group = Some(filter_category_values(group, row_mask.as_deref())?);
            l
        }
        PlotInput::LinePath { x, y, group } => {
            let line = Element::line().stroke(crate::style::Stroke::new(default_color, 2.0)?);
            let mut l = AuthoredLayer::new(vec![line]);
            l.x = Some(filter_axis_values(x, row_mask.as_deref())?);
            l.y = Some(filter_axis_values(y, row_mask.as_deref())?);
            if let Some(g) = group {
                l.group = Some(filter_category_values(g, row_mask.as_deref())?);
            }
            l
        }
        PlotInput::PointInterval {
            estimate,
            category,
            bounds,
        } => {
            let mut l = AuthoredLayer::new(Vec::new());
            l.x = Some(AxisValues::Category(filter_category_values(
                category,
                row_mask.as_deref(),
            )?));
            l.y = Some(AxisValues::Numeric(filter_numeric_values(
                estimate,
                row_mask.as_deref(),
            )));
            l.lower = Some(filter_numeric_values(bounds.lower(), row_mask.as_deref()));
            l.upper = Some(filter_numeric_values(bounds.upper(), row_mask.as_deref()));
            let band_color = Color::rgba(
                default_color.red(),
                default_color.green(),
                default_color.blue(),
                0.25,
            )?;
            l.elements = vec![
                Element::ribbon_template().fill(crate::style::Paint::solid(band_color)),
                Element::point().fill(crate::style::Paint::solid(default_color)),
            ];
            l
        }
        PlotInput::Bar { category, input } => {
            let values = input.values();
            let cats = filter_category_values(category, row_mask.as_deref())?;
            let vals = filter_numeric_values(values, row_mask.as_deref());
            let mut rects = Vec::new();
            let half_w = 0.35;
            let bar_color = Color::rgba(
                default_color.red(),
                default_color.green(),
                default_color.blue(),
                0.75,
            )?;
            for (idx, val_opt) in vals.iter().enumerate() {
                let Some(v) = val_opt else { continue };
                if !v.is_finite() {
                    continue;
                }
                #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
                let cx = idx as f64;
                let (y0, h) = if v >= 0.0 { (0.0, v) } else { (v, -v) };
                if h > 0.0 {
                    rects.push(
                        Element::rect(cx - half_w, y0, half_w * 2.0, h)?
                            .fill(crate::style::Paint::solid(bar_color)),
                    );
                }
            }
            let mut l = AuthoredLayer::new(rects);
            l.x = Some(AxisValues::Category(cats));
            l.y = Some(AxisValues::Numeric(vals));
            l
        }
        PlotInput::Drawing => {
            let mut elems = Vec::new();
            for entry in other.added_layers_spec() {
                elems.extend(entry.layer.elements.iter().cloned());
            }
            AuthoredLayer::new(elems)
        }
        _ => {
            return Err(Error::Data(
                format!(
                    "Plot::overlay does not yet support overlaying {:?} primary declarations directly; compose frozen Output or pass a Layer",
                    other.kind()
                )
                .into(),
            ));
        }
    };

    if layer.hue.is_none() {
        if let Some(hue) = other.overlay_hue_values() {
            layer.hue = Some(filter_category_values(hue, row_mask.as_deref())?);
        }
    }
    if layer.group.is_none() {
        if let Some(group) = other.overlay_group_values() {
            layer.group = Some(filter_category_values(group, row_mask.as_deref())?);
        }
    }
    if let Some(sr) = other.overlay_source_rows_values() {
        let filtered_ids: Vec<usize> = sr
            .as_slice()
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                row_mask
                    .as_deref()
                    .is_none_or(|m| m.get(*i).copied().unwrap_or(false))
            })
            .map(|(_, &id)| id)
            .collect();
        if !filtered_ids.is_empty() {
            layer.source_rows = Some(crate::data::SourceRows::new(filtered_ids)?);
        }
    }
    if let Some(pc) = other.point_color_spec() {
        layer.point_color = Some(match pc {
            crate::scales::ColorChannel::Fixed(c) => crate::scales::ColorChannel::Fixed(*c),
            crate::scales::ColorChannel::Literal(cols) => {
                let filtered: Vec<crate::Color> = cols
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        row_mask
                            .as_deref()
                            .is_none_or(|m| m.get(*i).copied().unwrap_or(false))
                    })
                    .map(|(_, &c)| c)
                    .collect();
                crate::scales::ColorChannel::Literal(filtered)
            }
            crate::scales::ColorChannel::Numeric { values, unit } => {
                crate::scales::ColorChannel::Numeric {
                    values: filter_numeric_values(values, row_mask.as_deref()),
                    unit: unit.clone(),
                }
            }
            crate::scales::ColorChannel::Categorical(cats) => {
                crate::scales::ColorChannel::Categorical(filter_category_values(
                    cats,
                    row_mask.as_deref(),
                )?)
            }
            crate::scales::ColorChannel::Components {
                values,
                scale,
                units,
            } => crate::scales::ColorChannel::Components {
                values: values
                    .iter()
                    .map(|col| filter_numeric_values(col, row_mask.as_deref()))
                    .collect(),
                scale: scale.clone(),
                units: units.clone(),
            },
        });
    }
    if let Some(cs) = other.continuous_color_scale_spec() {
        layer.continuous_color_scale = Some(cs.clone());
    }
    if let Some(cat_cs) = other.categorical_color_scale_spec() {
        layer.categorical_color_scale = Some(cat_cs.clone());
    }
    if let Some((ps_vals, ps_scale)) = other.point_size_spec() {
        layer.point_size = Some((
            filter_numeric_values(ps_vals, row_mask.as_deref()),
            ps_scale.clone(),
        ));
    }
    if let Some((lw_vals, lw_scale)) = other.line_width_spec() {
        layer.line_width = Some((
            filter_numeric_values(lw_vals, row_mask.as_deref()),
            lw_scale.clone(),
        ));
    }
    if !matches!(other.input_ref(), PlotInput::Drawing) {
        for entry in other.added_layers_spec() {
            layer.elements.extend(entry.layer.elements.iter().cloned());
        }
    }
    Ok(layer.with_fresh_identity())
}

fn facet_mask_for_spec(spec: &FacetSpec, cell: &FacetCell) -> Vec<bool> {
    match (spec.row_values(), spec.column_values(), spec.wrap_values()) {
        (Some(row_col), Some(col_col), None) => {
            let Some((rk, ck)) = cell.get_grid() else {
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
            let Some(k) = cell.get_single() else {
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

fn filter_numeric_values(values: &NumericValues, mask: Option<&[bool]>) -> NumericValues {
    let Some(mask) = mask else {
        return values.clone();
    };
    let kept: Vec<Option<f64>> = values
        .iter()
        .enumerate()
        .filter(|(i, _)| mask.get(*i).copied().unwrap_or(false))
        .map(|(_, v)| v)
        .collect();
    NumericValues::nullable(values.name().to_owned(), kept)
}

fn filter_category_values(
    values: &CategoryValues,
    mask: Option<&[bool]>,
) -> Result<CategoryValues> {
    let Some(mask) = mask else {
        return Ok(values.clone());
    };
    let kept: Vec<Option<String>> = values
        .iter()
        .enumerate()
        .filter(|(i, _)| mask.get(*i).copied().unwrap_or(false))
        .map(|(_, v)| v.map(str::to_owned))
        .collect();
    CategoryValues::nullable(values.name().to_owned(), kept)
}

fn filter_axis_values(values: &AxisValues, mask: Option<&[bool]>) -> Result<AxisValues> {
    let Some(mask) = mask else {
        return Ok(values.clone());
    };
    let keep = |i: usize| mask.get(i).copied().unwrap_or(false);
    match values {
        AxisValues::Numeric(n) => Ok(AxisValues::Numeric(filter_numeric_values(n, Some(mask)))),
        AxisValues::Category(c) => Ok(AxisValues::Category(filter_category_values(c, Some(mask))?)),
        AxisValues::Date(d) => {
            let kept = (0..d.len())
                .filter(|&i| keep(i))
                .map(|i| d.get(i).flatten());
            Ok(AxisValues::Date(crate::data::DateValues::nullable(
                d.name().to_owned(),
                kept,
            )?))
        }
        AxisValues::Instant(t) => {
            let kept = (0..t.len())
                .filter(|&i| keep(i))
                .map(|i| t.get(i).flatten().cloned());
            Ok(AxisValues::Instant(crate::data::TimeValues::nullable(
                t.name().to_owned(),
                kept,
            )?))
        }
        AxisValues::Duration(dur) => {
            let kept = (0..dur.len())
                .filter(|&i| keep(i))
                .map(|i| dur.get(i).flatten());
            Ok(AxisValues::Duration(crate::data::DurationValues::nullable(
                dur.name().to_owned(),
                dur.unit(),
                kept,
            )?))
        }
        AxisValues::Keys(rk) => {
            let kept = (0..rk.len())
                .filter(|&i| keep(i))
                .map(|i| rk.get(i).flatten().cloned());
            Ok(AxisValues::Keys(crate::data::RawKeyValues::nullable(
                rk.name().to_owned(),
                kept,
            )?))
        }
    }
}

/// Compute combined automatic numeric bounds `(min, max)` contributed by all
/// visible added layers targeting a specific independent secondary axis `(side, index)`,
/// scoped to `facet_cell` / `panel_path` when computing per-panel bounds on a faceted plot.
pub(crate) fn independent_secondary_auto_bounds(
    source: &PlotDescription,
    side: AxisSide,
    index: usize,
    horizontal: bool,
    facet_cell: Option<&FacetCell>,
    panel_path: Option<&PanelPath>,
) -> Option<(f64, f64)> {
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
        let layer = &entry.layer;
        if !layer.visible {
            continue;
        }
        if filter_by_facet {
            if let Some(ft) = &layer.facet_target {
                if !ft.matches_panel(facet_cell, effective_path) {
                    continue;
                }
            }
        }
        let assigned = if horizontal {
            layer.x_axis.as_ref()
        } else {
            layer.y_axis.as_ref()
        };
        if assigned != Some(&target) {
            continue;
        }
        let use_axis = if horizontal {
            layer.domain_use.includes_x()
        } else {
            layer.domain_use.includes_y()
        };
        if !use_axis {
            continue;
        }
        let row_mask = if filter_by_facet {
            facet_cell.and_then(|cell| layer_split_mask(layer, cell))
        } else {
            None
        };
        layer.axis_numeric_bounds_masked(horizontal, row_mask.as_deref(), &mut acc);
    }
    let scale = source
        .secondary_axes_spec()
        .iter()
        .filter(|s| s.side() == side)
        .nth(index)
        .map_or(crate::coordinates::AxisScale::Linear, |s| {
            s.get_options().scale.clone()
        });
    acc.map(|(lo, hi)| {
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
    })
}

fn layer_split_mask(layer: &AuthoredLayer, cell: &FacetCell) -> Option<Vec<bool>> {
    match (&layer.split, &layer.split_col) {
        (Some(row_col), Some(col_col)) => {
            let (rk, ck) = cell.get_grid()?;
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
            let k = cell.get_single()?;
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
