use super::{Plot, PlotDescription};
use crate::alpha::{
    AlphaEncoding, AlphaInputs, AlphaTarget, AlphaUnitKind, PreparedAlpha, ResolvedAlpha,
};
use crate::{data::RawKey, CategoryValues};

pub(crate) struct ScopedAlpha {
    prepared: PreparedAlpha,
    facets: Vec<(RawKey, RawKey)>,
}

fn raw_unit(values: &CategoryValues, level: &str) -> crate::Result<(RawKey, RawKey)> {
    let key = values.key_for_level(level).ok_or_else(|| {
        crate::Error::Render("actual alpha unit has no original category key".into())
    })?;
    Ok((values.original_field(), key))
}

impl ScopedAlpha {
    pub(crate) fn bin(&self, bounds: (f64, f64)) -> crate::Result<Option<ResolvedAlpha>> {
        self.prepared.bin(bounds, &self.facets)
    }

    pub(crate) fn keyed(&self, unit: &[(RawKey, RawKey)]) -> crate::Result<Option<ResolvedAlpha>> {
        if self.prepared.selector_fields().is_empty() {
            return self.prepared.keyed(&[]);
        }
        let count = unit
            .len()
            .checked_add(self.facets.len())
            .ok_or_else(|| crate::Error::Data("alpha actual unit key count overflow".into()))?;
        let mut keys = Vec::new();
        crate::data::source::reserve_source(&mut keys, count)?;
        keys.extend_from_slice(unit);
        keys.extend_from_slice(&self.facets);
        self.prepared.keyed(&keys)
    }

    pub(crate) fn collective(
        &self,
        chart: &PlotDescription,
        identity: &crate::data::CollectivePair,
    ) -> crate::Result<Option<ResolvedAlpha>> {
        if self.prepared.selector_fields().is_empty() {
            return self.prepared.keyed(&[]);
        }
        let group = chart
            .legend_group_values()
            .zip(identity.group.as_deref())
            .map(|(values, level)| raw_unit(values, level))
            .transpose()?;
        let hue = chart
            .legend_hue_values()
            .zip(identity.hue.as_deref())
            .map(|(values, level)| raw_unit(values, level))
            .transpose()?;
        match (group, hue) {
            (Some(group), Some(hue)) => self.keyed(&[group, hue]),
            (Some(group), None) => self.keyed(&[group]),
            (None, Some(hue)) => self.keyed(&[hue]),
            (None, None) => self.keyed(&[]),
        }
    }

    pub(crate) fn aggregate(
        &self,
        category: (&CategoryValues, &str),
        series: Option<(&CategoryValues, &str)>,
    ) -> crate::Result<Option<ResolvedAlpha>> {
        if self.prepared.selector_fields().is_empty() {
            return self.prepared.keyed(&[]);
        }
        let category = raw_unit(category.0, category.1)?;
        if let Some(series) = series {
            self.keyed(&[category, raw_unit(series.0, series.1)?])
        } else {
            self.keyed(&[category])
        }
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Replace point-fill alpha using original observations or explicit Single.
    ///
    /// Accepts [`AlphaEncoding`], a fixed `f64` opacity coefficient in `[0.0, 1.0]`,
    /// or [`crate::scales::AlphaValues`] (bound via [`AlphaEncoding::observations`]).
    ///
    /// Outlines and supplemental layers remain independently owned. Repeated
    /// calls replace the complete target; [`AlphaEncoding::theme`] resets it.
    /// Resolve normal RGB/role/exact paint first, then replace alpha, never multiply.
    /// Declared mappings add a common-guide section; fixed or undeclared coefficients do not.
    ///
    /// ```
    /// use lichtung_plot::{NumericValues, Plot, scales::{AlphaEncoding, AlphaValues}};
    /// let plot = Plot::scatter(NumericValues::new("x", [0.0, 1.0]),
    ///     NumericValues::new("y", [1.0, 0.0]))
    ///     .point_alpha(AlphaEncoding::observations(AlphaValues::linear(
    ///         NumericValues::new("confidence", [0.2, 0.8]), (0.0, 1.0), (0.0, 1.0),
    ///     )?))?;
    /// # let _ = plot;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    ///
    /// ```compile_fail
    /// use lichtung_plot::{Plot, scales::AlphaEncoding};
    /// fn erased(plot: Plot) { let _ = plot.point_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Density>) { let _ = plot.point_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Heatmap>, alpha: AlphaEncoding) { let _ = plot.point_alpha(alpha); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Bar>, alpha: AlphaEncoding) { let _ = plot.point_alpha(alpha); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Waterfall>, alpha: AlphaEncoding) { let _ = plot.point_alpha(alpha); }
    /// ```
    pub fn point_alpha(
        self,
        alpha: impl TryInto<AlphaEncoding, Error: Into<crate::Error>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::PointAlpha,
    {
        Ok(self.with_alpha(AlphaTarget::Point, alpha.try_into().map_err(Into::into)?))
    }

    /// Replace admitted scientific-stroke alpha using explicit actual-unit values.
    ///
    /// Accepts [`AlphaEncoding`], a fixed `f64` opacity coefficient in `[0.0, 1.0]`,
    /// or [`crate::scales::AlphaValues`] (bound via [`AlphaEncoding::observations`]).
    ///
    /// Qq/Regression/optional Histogram curves use Single; estimates and Dumbbell
    /// use original records; paths/Density/Interaction use actual series; categorical
    /// summaries use category/positioned-series aggregates. Unlisted references,
    /// points, fills, outlines and supplemental layers retain their own paints.
    /// Absent optional components still validate binding kind/schema before fonts.
    ///
    /// ```compile_fail
    /// use lichtung_plot::{Plot, scales::AlphaEncoding};
    /// fn erased(plot: Plot) { let _ = plot.line_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Scatter>) { let _ = plot.line_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::StackedBar>, alpha: AlphaEncoding) { let _ = plot.line_alpha(alpha); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Marginal>, alpha: AlphaEncoding) { let _ = plot.line_alpha(alpha); }
    /// ```
    pub fn line_alpha(
        self,
        alpha: impl TryInto<AlphaEncoding, Error: Into<crate::Error>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::LineAlpha,
    {
        Ok(self.with_alpha(AlphaTarget::Line, alpha.try_into().map_err(Into::into)?))
    }

    /// Replace admitted scientific area/body/cell fill alpha, independently of outlines.
    ///
    /// Accepts [`AlphaEncoding`], a fixed `f64` opacity coefficient in `[0.0, 1.0]`,
    /// or [`crate::scales::AlphaValues`] (bound via [`AlphaEncoding::observations`]).
    ///
    /// Histogram uses exact bins; Heatmap/Waterfall use original records; Line and
    /// Density/native densities use actual series; categorical bodies use actual
    /// aggregates; Regression bands use Single. Zero preserves scientific members.
    /// Normal RGB/role/exact paint resolves before alpha replacement. Repeated calls
    /// replace only this complete target; [`AlphaEncoding::theme`] resets it.
    ///
    /// ```compile_fail
    /// use lichtung_plot::{Plot, scales::AlphaEncoding};
    /// fn erased(plot: Plot) { let _ = plot.fill_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Trajectory>) { let _ = plot.fill_alpha(AlphaEncoding::theme()); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Scatter>, alpha: AlphaEncoding) { let _ = plot.fill_alpha(alpha); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Interaction>, alpha: AlphaEncoding) { let _ = plot.fill_alpha(alpha); }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::AlphaEncoding};
    /// fn unsupported(plot: Plot<kind::Beeswarm>, alpha: AlphaEncoding) { let _ = plot.fill_alpha(alpha); }
    /// ```
    pub fn fill_alpha(
        self,
        alpha: impl TryInto<AlphaEncoding, Error: Into<crate::Error>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::FillAlpha,
    {
        Ok(self.with_alpha(AlphaTarget::Fill, alpha.try_into().map_err(Into::into)?))
    }

    pub(crate) fn with_alpha(mut self, target: AlphaTarget, encoding: AlphaEncoding) -> Self {
        self.description.replace_alpha(target, encoding);
        self
    }
}

impl PlotDescription {
    pub(crate) fn replace_alpha(&mut self, target: AlphaTarget, encoding: AlphaEncoding) {
        self.payload_mut().alpha.set(target, encoding);
        let role = match target {
            AlphaTarget::Point => crate::data::DataRole::PointAlpha,
            AlphaTarget::Line => crate::data::DataRole::LineAlpha,
            AlphaTarget::Fill => crate::data::DataRole::FillAlpha,
        };
        self.renew_role(role);
        self.renew_domain(crate::data::DomainSlot::Alpha(role));
    }
}

/// Authoritative declaration-level owner of `SharedPayload::alpha[target]` for a scientific family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlphaRoleOwnership {
    /// One unique primary child role directly owns `payload.alpha[target]`.
    SingleRole(crate::elements::ElementRole),
    /// Multiple primary child roles jointly share `payload.alpha[target]`; the layer root
    /// owns the whole-channel binding while individual child roles admit only local fixed overrides.
    JointRoot,
    /// This plot family has no native `payload.alpha[target]` channel owner.
    None,
}

impl PlotDescription {
    /// Classify which declaration owns `payload.alpha[target]` on this exact scientific family.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive per-family alpha target ownership"
    )]
    pub(crate) const fn alpha_role_ownership(&self, target: AlphaTarget) -> AlphaRoleOwnership {
        use crate::elements::ElementRole as R;
        use crate::spec::{PlotKind as K, RawOverlay};
        match target {
            AlphaTarget::Point => match self.kind {
                K::Scatter
                | K::Strip
                | K::Dotplot
                | K::Errorbar
                | K::Qq
                | K::PointInterval
                | K::Line
                | K::Step
                | K::SummaryLine
                | K::Trajectory
                | K::LinePath
                | K::Interaction
                | K::Coefficient
                | K::Forest
                | K::Regression
                | K::Marginal
                | K::Matrix
                | K::Beeswarm => AlphaRoleOwnership::SingleRole(R::Point),
                K::Boxplot => match self.raw_overlay {
                    RawOverlay::Hidden => AlphaRoleOwnership::SingleRole(R::Outlier),
                    RawOverlay::Points | RawOverlay::Jittered => {
                        AlphaRoleOwnership::SingleRole(R::RawPoint)
                    }
                },
                K::Boxenplot => AlphaRoleOwnership::SingleRole(R::Outlier),
                K::Violin => AlphaRoleOwnership::SingleRole(R::RawPoint),
                K::Raincloud => AlphaRoleOwnership::SingleRole(R::StripPoint),
                K::Stem => AlphaRoleOwnership::SingleRole(R::StemHead),
                K::Dumbbell => AlphaRoleOwnership::JointRoot,
                K::Histogram
                | K::Density
                | K::Ecdf
                | K::Rugplot
                | K::Eventplot
                | K::Timeline
                | K::Ohlc
                | K::Stairs
                | K::Heatmap
                | K::CalendarHeatmap
                | K::ConfusionMatrix
                | K::Bar
                | K::HorizontalBar
                | K::StackedBar
                | K::StackedHorizontalBar
                | K::Waterfall
                | K::Euler
                | K::Upset
                | K::StageFunnel
                | K::Indicator
                | K::Drawing
                | K::Stackplot
                | K::Horizon
                | K::Area
                | K::Ribbon
                | K::FillBetween
                | K::Ridgeline
                | K::DataEllipse
                | K::CovarianceEllipse
                | K::Waffle
                | K::PartialDependence
                | K::Table => AlphaRoleOwnership::None,
            },
            AlphaTarget::Line => match self.kind {
                K::Histogram | K::Density => AlphaRoleOwnership::SingleRole(R::DensityCurve),
                K::Qq => AlphaRoleOwnership::SingleRole(R::ReferenceLine),
                K::Ecdf
                | K::Line
                | K::PartialDependence
                | K::SummaryLine
                | K::Step
                | K::Stairs
                | K::Trajectory
                | K::LinePath => AlphaRoleOwnership::SingleRole(R::Line),
                K::Coefficient | K::Forest => AlphaRoleOwnership::SingleRole(R::ErrorBar),
                K::Dumbbell => AlphaRoleOwnership::SingleRole(R::Connector),
                K::Stem => AlphaRoleOwnership::SingleRole(R::Stem),
                K::Rugplot => AlphaRoleOwnership::SingleRole(R::Rug),
                K::Eventplot => AlphaRoleOwnership::SingleRole(R::Event),
                K::Timeline => AlphaRoleOwnership::SingleRole(R::TimelineSpan),
                K::Regression => AlphaRoleOwnership::SingleRole(R::FitLine),
                K::Raincloud => AlphaRoleOwnership::SingleRole(R::Median),
                K::PointInterval
                | K::Errorbar
                | K::Ohlc
                | K::Interaction
                | K::Bar
                | K::HorizontalBar
                | K::Boxplot
                | K::Boxenplot
                | K::Violin => AlphaRoleOwnership::JointRoot,
                K::Scatter
                | K::Strip
                | K::Dotplot
                | K::Heatmap
                | K::CalendarHeatmap
                | K::ConfusionMatrix
                | K::StackedBar
                | K::StackedHorizontalBar
                | K::Marginal
                | K::Matrix
                | K::Beeswarm
                | K::Waterfall
                | K::Euler
                | K::Upset
                | K::StageFunnel
                | K::Indicator
                | K::Drawing
                | K::Stackplot
                | K::Horizon
                | K::Area
                | K::Ribbon
                | K::FillBetween
                | K::Ridgeline
                | K::DataEllipse
                | K::CovarianceEllipse
                | K::Waffle
                | K::Table => AlphaRoleOwnership::None,
            },
            AlphaTarget::Fill => self.fill_role_ownership(),
        }
    }

    const fn fill_role_ownership(&self) -> AlphaRoleOwnership {
        use crate::elements::ElementRole as R;
        use crate::spec::PlotKind as K;
        match self.kind {
            K::Histogram => AlphaRoleOwnership::SingleRole(R::Bin),
            K::Density | K::Marginal | K::Matrix | K::Ridgeline => {
                AlphaRoleOwnership::SingleRole(R::DensityFill)
            }
            K::Line | K::SummaryLine | K::Regression | K::Ribbon => {
                AlphaRoleOwnership::SingleRole(R::Band)
            }
            K::Stairs | K::Horizon | K::Area | K::FillBetween => {
                AlphaRoleOwnership::SingleRole(R::Area)
            }
            K::Heatmap | K::ConfusionMatrix | K::CalendarHeatmap => {
                AlphaRoleOwnership::SingleRole(R::Cell)
            }
            K::Bar | K::HorizontalBar | K::StackedBar | K::StackedHorizontalBar | K::Waterfall => {
                AlphaRoleOwnership::SingleRole(R::Bar)
            }
            K::Timeline => AlphaRoleOwnership::SingleRole(R::TimelineSpan),
            K::Ohlc => AlphaRoleOwnership::SingleRole(R::CandleBody),
            K::StageFunnel => AlphaRoleOwnership::SingleRole(R::FunnelStage),
            K::Boxplot | K::Boxenplot => AlphaRoleOwnership::SingleRole(R::BoxBody),
            K::Violin | K::Raincloud => AlphaRoleOwnership::SingleRole(R::ViolinBody),
            K::Scatter
            | K::Strip
            | K::Qq
            | K::Ecdf
            | K::Rugplot
            | K::Eventplot
            | K::Dotplot
            | K::PointInterval
            | K::Errorbar
            | K::Step
            | K::Stem
            | K::Trajectory
            | K::LinePath
            | K::Interaction
            | K::Coefficient
            | K::Forest
            | K::Dumbbell
            | K::Beeswarm
            | K::Euler
            | K::Upset
            | K::Indicator
            | K::Drawing
            | K::Stackplot
            | K::DataEllipse
            | K::CovarianceEllipse
            | K::Waffle
            | K::PartialDependence
            | K::Table => AlphaRoleOwnership::None,
        }
    }

    /// Return the exact `(AlphaUnitKind, required_selector_fields)` contract for `target`
    /// matching the family's native preparation path.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches alpha binding contracts across all closed plot families"
    )]
    pub(crate) fn alpha_binding_contract(
        &self,
        target: AlphaTarget,
    ) -> Option<(AlphaUnitKind, Vec<RawKey>)> {
        use crate::spec::{LinePathStyle, PlotKind as K};
        let collective = |include_hue: bool| -> Vec<RawKey> {
            let mut fields = Vec::with_capacity(2);
            fields.extend(
                self.legend_group_values()
                    .map(CategoryValues::original_field),
            );
            if include_hue {
                fields.extend(self.legend_hue_values().map(CategoryValues::original_field));
            }
            fields
        };
        let aggregate = || -> Vec<RawKey> {
            if let Some(geom) = self.raincloud_geometry_input() {
                let mut fields = Vec::with_capacity(2);
                fields.push(RawKey::from(&geom.data.category_dimension));
                fields.extend(geom.data.hue_dimension.as_deref().map(RawKey::from));
                return fields;
            }
            let mut fields = Vec::with_capacity(2);
            if let Some(crate::data::DataColumn::Category(cat)) =
                self.x_col().and_then(|c| self.data_column(c))
            {
                fields.push(cat.original_field());
            }
            fields.extend(
                self.legend_group_values()
                    .map(CategoryValues::original_field),
            );
            fields
        };
        match target {
            AlphaTarget::Point => match self.alpha_role_ownership(target) {
                AlphaRoleOwnership::None => None,
                _ => Some((AlphaUnitKind::Observation, Vec::new())),
            },
            AlphaTarget::Line => match self.kind {
                K::PartialDependence | K::Histogram | K::Qq | K::Regression | K::Stairs => {
                    Some((AlphaUnitKind::Single, Vec::new()))
                }
                K::PointInterval
                | K::Errorbar
                | K::Coefficient
                | K::Forest
                | K::Dumbbell
                | K::Stem
                | K::Rugplot
                | K::Eventplot
                | K::Timeline
                | K::Ohlc => Some((AlphaUnitKind::Observation, Vec::new())),
                K::Density | K::Ecdf | K::Line | K::SummaryLine | K::Step | K::Interaction => {
                    Some((AlphaUnitKind::Series, collective(true)))
                }
                K::Trajectory => Some((AlphaUnitKind::Series, collective(false))),
                K::LinePath => Some((
                    AlphaUnitKind::Series,
                    collective(self.line_path_style == LinePathStyle::Hue),
                )),
                K::Bar
                | K::HorizontalBar
                | K::Boxplot
                | K::Boxenplot
                | K::Violin
                | K::Ridgeline
                | K::Raincloud => Some((AlphaUnitKind::Aggregate, aggregate())),
                K::Scatter
                | K::Strip
                | K::Dotplot
                | K::Heatmap
                | K::CalendarHeatmap
                | K::ConfusionMatrix
                | K::StackedBar
                | K::StackedHorizontalBar
                | K::Marginal
                | K::Matrix
                | K::Beeswarm
                | K::Waterfall
                | K::Euler
                | K::Upset
                | K::StageFunnel
                | K::Indicator
                | K::Drawing
                | K::Stackplot
                | K::Horizon
                | K::Area
                | K::Ribbon
                | K::FillBetween
                | K::Waffle
                | K::DataEllipse
                | K::CovarianceEllipse
                | K::Table => None,
            },
            AlphaTarget::Fill => match self.kind {
                K::Histogram => Some((AlphaUnitKind::Bin, Vec::new())),
                K::Regression | K::Stairs => Some((AlphaUnitKind::Single, Vec::new())),
                K::Heatmap
                | K::ConfusionMatrix
                | K::CalendarHeatmap
                | K::Waterfall
                | K::StageFunnel
                | K::Timeline
                | K::Ohlc => Some((AlphaUnitKind::Observation, Vec::new())),
                K::Density
                | K::Horizon
                | K::Area
                | K::Ribbon
                | K::FillBetween
                | K::Line
                | K::SummaryLine
                | K::Marginal
                | K::Matrix => Some((AlphaUnitKind::Series, collective(true))),
                K::Bar
                | K::HorizontalBar
                | K::StackedBar
                | K::StackedHorizontalBar
                | K::Boxplot
                | K::Boxenplot
                | K::Violin
                | K::Ridgeline
                | K::Raincloud => Some((AlphaUnitKind::Aggregate, aggregate())),
                K::Scatter
                | K::Strip
                | K::Dotplot
                | K::Errorbar
                | K::Qq
                | K::Ecdf
                | K::Rugplot
                | K::Eventplot
                | K::PointInterval
                | K::Step
                | K::Trajectory
                | K::LinePath
                | K::Stem
                | K::Interaction
                | K::Coefficient
                | K::Forest
                | K::Dumbbell
                | K::Beeswarm
                | K::Euler
                | K::Upset
                | K::Indicator
                | K::Drawing
                | K::Stackplot
                | K::Waffle
                | K::PartialDependence
                | K::DataEllipse
                | K::CovarianceEllipse
                | K::Table => None,
            },
        }
    }

    /// Atomically validate `encoding` against this family's native alpha contract, source length,
    /// selector schema, and present bound keys/supplied bins before committing an edit.
    #[expect(
        clippy::too_many_lines,
        reason = "validates Observations, Single, Keyed (with bound raw key tuples), and Bins (with supplied edges) across supported families"
    )]
    pub(crate) fn validate_alpha_encoding_atomic(
        &self,
        target: AlphaTarget,
        encoding: &AlphaEncoding,
    ) -> crate::Result<()> {
        use crate::input::PlotInput;
        use crate::spec::{LinePathStyle, PlotKind as K};
        let Some((unit, required_fields)) = self.alpha_binding_contract(target) else {
            return Err(crate::Error::Data(
                format!(
                    "{} does not own a native {} alpha channel",
                    self.kind.name(),
                    match target {
                        AlphaTarget::Point => "point",
                        AlphaTarget::Line => "line",
                        AlphaTarget::Fill => "fill",
                    }
                )
                .into(),
            ));
        };
        if encoding.is_theme() || encoding.get_fixed().is_some() {
            return Ok(());
        }
        let mut facets = Vec::new();
        if let Some(facet) = &self.payload.facet {
            crate::data::source::reserve_source(&mut facets, 3)?;
            facets.extend(facet.values().map(CategoryValues::original_field));
        }
        let original_len = if let Some(geometry) = self.raincloud_geometry_input() {
            geometry.data.point_y.len()
        } else if let Some(summary) = self.boxplot_summary_input() {
            summary.get_outliers().map_or(0, |o| o.values().len())
        } else if let Some(summary) = self.boxenplot_summary_input() {
            summary.get_outliers().map_or(0, |o| o.values().len())
        } else {
            self.row_count()
        };
        let prepared = encoding.prepare(unit, original_len, &required_fields, &facets)?;

        // Check actual tuple completeness for Keyed encodings when the component is active.
        if encoding.get_keyed().is_some() {
            let component_present = match (self.kind, target) {
                (K::Line, AlphaTarget::Fill) => self.payload.line_band.is_some(),
                (K::LinePath, AlphaTarget::Fill) => self.payload.normal_band.is_some(),
                (K::Bar, AlphaTarget::Line) => matches!(
                    self.payload.input.as_ref(),
                    PlotInput::Bar { input, .. }
                        if input.bounds().is_some()
                            || input.error_bar().is_some_and(|eb| {
                                !matches!(eb.kind(), crate::spec::ErrorBarKind::Hidden)
                            })
                ),
                (K::HorizontalBar, AlphaTarget::Line) => matches!(
                    self.payload.input.as_ref(),
                    PlotInput::HorizontalBar { input, .. }
                        if input.bounds().is_some()
                            || input.error_bar().is_some_and(|eb| {
                                !matches!(eb.kind(), crate::spec::ErrorBarKind::Hidden)
                            })
                ),
                _ => true,
            };
            if component_present {
                if let Some(geom) = self.raincloud_geometry_input() {
                    let mut tuple = Vec::with_capacity(2);
                    for row in 0..geom.data.category.len() {
                        tuple.clear();
                        let Some(ck) = geom.category().position_key(row) else {
                            continue;
                        };
                        tuple.push((RawKey::from(&geom.data.category_dimension), ck));
                        if let (Some(hd), Some(hv)) =
                            (geom.data.hue_dimension.as_deref(), geom.data.hue.as_ref())
                        {
                            let Some(hk) = hv.key_at(row) else {
                                continue;
                            };
                            tuple.push((RawKey::from(hd), hk));
                        }
                        let _ = prepared.keyed(&tuple)?;
                    }
                } else {
                    let sel_fields = prepared.selector_fields();
                    let active_facets: Vec<&CategoryValues> = self
                        .payload
                        .facet
                        .as_ref()
                        .map(|f| {
                            f.values()
                                .filter(|cv| sel_fields.contains(&cv.original_field()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut cols: Vec<&CategoryValues> = Vec::with_capacity(2);
                    match unit {
                        AlphaUnitKind::Aggregate => {
                            if let Some(crate::data::DataColumn::Category(cat)) =
                                self.x_col().and_then(|c| self.data_column(c))
                            {
                                cols.push(cat);
                            }
                            if let Some(series) = self.legend_group_values() {
                                cols.push(series);
                            }
                        }
                        AlphaUnitKind::Series => {
                            let include_hue = match (self.kind, target) {
                                (K::Trajectory, AlphaTarget::Line) => false,
                                (K::LinePath, AlphaTarget::Line) => {
                                    self.line_path_style == LinePathStyle::Hue
                                }
                                _ => true,
                            };
                            if let Some(g) = self.legend_group_values() {
                                cols.push(g);
                            }
                            if include_hue {
                                if let Some(h) = self.legend_hue_values() {
                                    cols.push(h);
                                }
                            }
                        }
                        _ => {}
                    }
                    let row_count = self.row_count();
                    let mut tuple = Vec::with_capacity(cols.len() + active_facets.len());
                    for row in 0..row_count {
                        if !self.alpha_row_values_valid(row, target) {
                            continue;
                        }
                        tuple.clear();
                        let mut complete = true;
                        for col in &cols {
                            if let Some(k) = col.key_at(row) {
                                tuple.push((col.original_field(), k));
                            } else {
                                complete = false;
                                break;
                            }
                        }
                        if !complete {
                            continue;
                        }
                        for fc in &active_facets {
                            if let Some(k) = fc.key_at(row) {
                                tuple.push((fc.original_field(), k));
                            } else {
                                complete = false;
                                break;
                            }
                        }
                        if !complete {
                            continue;
                        }
                        let _ = prepared.keyed(&tuple)?;
                    }
                }
            }
        }

        // Check exact supplied Histogram bin edges immediately when geometry is supplied.
        if encoding.get_bins().is_some() && prepared.selector_fields().is_empty() {
            if let PlotInput::Histogram { input } = self.payload.input.as_ref() {
                if let Some(geom) = input.get_geometry() {
                    let bins = geom.get_bins();
                    let len = bins.bin_lower().len().min(bins.bin_upper().len());
                    for i in 0..len {
                        if let (Some(lo), Some(hi)) = (
                            bins.bin_lower().get(i).flatten(),
                            bins.bin_upper().get(i).flatten(),
                        ) {
                            if lo.is_finite() && hi.is_finite() && lo < hi {
                                let _ = prepared.bin((lo, hi), &[])?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive per-family validity check for alpha observation rows"
    )]
    fn alpha_row_values_valid(&self, row: usize, target: AlphaTarget) -> bool {
        use crate::data::AxisValues;
        use crate::input::PlotInput;
        let axis_ok = |ax: &AxisValues| -> bool {
            match ax {
                AxisValues::Numeric(nv) => nv.get(row).flatten().is_some_and(f64::is_finite),
                AxisValues::Category(cv) => cv.key_at(row).is_some(),
                AxisValues::Keys(rk) => rk.get(row).is_some(),
                AxisValues::Date(dv) => dv.get(row).flatten().is_some(),
                AxisValues::Instant(iv) => iv.get(row).flatten().is_some(),
                AxisValues::Duration(du) => du.get(row).flatten().is_some(),
            }
        };
        let num_ok = |nv: &crate::NumericValues| -> bool {
            nv.get(row).flatten().is_some_and(f64::is_finite)
        };
        match self.payload.input.as_ref() {
            PlotInput::Line { x, y } => {
                if target == AlphaTarget::Fill {
                    axis_ok(x)
                        && axis_ok(y)
                        && self.payload.line_band.as_ref().is_some_and(|b| match b {
                            crate::input::SuppliedIntervals::Single(b) => {
                                num_ok(b.lower()) && num_ok(b.upper())
                            }
                            crate::input::SuppliedIntervals::Levels(bands) => (0..bands
                                .level_count())
                                .any(|li| bands.bounds_at(li, row).flatten().is_some()),
                        })
                } else {
                    axis_ok(x) && axis_ok(y)
                }
            }
            PlotInput::LineFunction(_) | PlotInput::LinePathFunction(_) => false,
            PlotInput::Step { x, y } => axis_ok(x) && num_ok(y),
            PlotInput::Trajectory { x, y, .. }
            | PlotInput::LinePath { x, y, .. }
            | PlotInput::Errorbar { x, y, .. } => axis_ok(x) && axis_ok(y),
            PlotInput::Stem {
                position, value, ..
            } => axis_ok(position) && num_ok(value),
            PlotInput::Strip {
                category, value, ..
            } => axis_ok(category.values()) && num_ok(value),
            PlotInput::PartialDependence(input) => axis_ok(&input.grid),
            PlotInput::SummaryLine { x, value, .. }
            | PlotInput::Horizon { x, value }
            | PlotInput::Area { x, value } => axis_ok(x) && num_ok(value),
            PlotInput::Density { values, .. } | PlotInput::Ecdf { values, .. } => num_ok(values),
            PlotInput::Rugplot { values, .. } => axis_ok(values),
            PlotInput::Eventplot { times, .. } => axis_ok(times),
            PlotInput::Dotplot(input) => dotplot_row_present(input, row),
            PlotInput::Timeline {
                start,
                span,
                lane_extent,
                ..
            } => {
                axis_ok(start)
                    && axis_ok(span.values())
                    && lane_extent
                        .as_ref()
                        .is_none_or(|extent| axis_ok(&extent.lower) && axis_ok(&extent.height))
            }
            PlotInput::Ohlc {
                time,
                open,
                high,
                low,
                close,
                ..
            } => axis_ok(time) && num_ok(open) && num_ok(high) && num_ok(low) && num_ok(close),
            PlotInput::StageFunnel {
                stage,
                value,
                series,
            } => {
                stage.key_at(row).is_some()
                    && num_ok(value)
                    && series.as_ref().is_none_or(|s| s.key_at(row).is_some())
            }
            PlotInput::DensityCurve { x, density } => num_ok(x) && num_ok(density),
            PlotInput::Stairs { edges, values, .. } => axis_ok(edges) && num_ok(values),
            PlotInput::Ribbon {
                x, lower, upper, ..
            } => axis_ok(x) && num_ok(lower) && num_ok(upper),
            PlotInput::FillBetween {
                x, first, second, ..
            } => axis_ok(x) && num_ok(first) && num_ok(second),
            PlotInput::Interaction {
                condition,
                estimate,
                bounds,
                ..
            } => {
                condition.key_at(row).is_some()
                    && num_ok(estimate)
                    && num_ok(bounds.lower())
                    && num_ok(bounds.upper())
            }
            PlotInput::Marginal { x, y } => num_ok(x) && num_ok(y),
            PlotInput::Matrix { variables } => {
                variables.variables().iter().all(|v| num_ok(&v.values))
            }
            PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => {
                let value_ok = input.numeric_values().map_or_else(
                    || {
                        input
                            .heights_values()
                            .is_some_and(|values| axis_ok(&values.select_positions(&[row]).unwrap_or_else(|_| values.clone())))
                            || input.spans_values().is_some_and(|(start, end)| {
                                matches!(start.select_positions(&[row]), Ok(values) if axis_ok(&values))
                                    && matches!(end.select_positions(&[row]), Ok(values) if axis_ok(&values))
                            })
                    },
                    &num_ok,
                );
                if target == AlphaTarget::Line {
                    value_ok
                        && input
                            .bounds()
                            .is_none_or(|b| num_ok(b.lower()) && num_ok(b.upper()))
                } else {
                    value_ok
                }
            }
            PlotInput::StackedBar { value, .. }
            | PlotInput::StackedHorizontalBar { value, .. }
            | PlotInput::Boxplot { value, .. }
            | PlotInput::Boxenplot { value, .. }
            | PlotInput::Violin { value, .. }
            | PlotInput::Ridgeline { value, .. } => num_ok(value),
            PlotInput::Raincloud { input } => {
                input.samples_input().is_none_or(|(_, value)| num_ok(value))
            }
            _ => true,
        }
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Inspect the authored point-fill encoding. An absent target has Theme
    /// as its default declaration and no bound values.
    #[must_use]
    pub fn get_point_alpha(&self) -> &AlphaEncoding {
        self.description.alpha_inputs().get(AlphaTarget::Point)
    }

    /// Inspect the authored scientific-stroke encoding.
    #[must_use]
    pub fn get_line_alpha(&self) -> &AlphaEncoding {
        self.description.alpha_inputs().get(AlphaTarget::Line)
    }

    /// Inspect the authored area/body/cell fill encoding.
    #[must_use]
    pub fn get_fill_alpha(&self) -> &AlphaEncoding {
        self.description.alpha_inputs().get(AlphaTarget::Fill)
    }
}

impl PlotDescription {
    pub(crate) fn alpha_inputs(&self) -> &AlphaInputs {
        &self.payload.alpha
    }

    pub(crate) fn prepare_alpha(
        &self,
        target: AlphaTarget,
        unit: AlphaUnitKind,
        required_fields: &[RawKey],
    ) -> Result<PreparedAlpha, crate::Error> {
        let mut facets = Vec::new();
        if let Some(facet) = &self.payload.facet {
            crate::data::source::reserve_source(&mut facets, 3)?;
            facets.extend(facet.values().map(CategoryValues::original_field));
        }
        let original_len = if let Some(geometry) = self.raincloud_geometry_input() {
            geometry.data.point_y.len()
        } else if let Some(summary) = self.boxplot_summary_input() {
            summary.get_outliers().map_or(0, |o| o.values().len())
        } else if let Some(summary) = self.boxenplot_summary_input() {
            summary.get_outliers().map_or(0, |o| o.values().len())
        } else {
            self.row_count()
        };
        self.payload
            .alpha
            .get(target)
            .prepare(unit, original_len, required_fields, &facets)
            .map(|p| p.with_target(target))
    }

    pub(crate) fn prepare_scoped_alpha(
        &self,
        target: AlphaTarget,
        unit: AlphaUnitKind,
        required_fields: &[RawKey],
        facet: Option<crate::orchestrator::registration::FacetSelector<'_, '_>>,
    ) -> crate::Result<ScopedAlpha> {
        let prepared = self.prepare_alpha(target, unit, required_fields)?;
        let mut facets = Vec::new();
        if let Some(facet) = facet {
            for (_, values, raw) in facet.fields() {
                if !prepared
                    .selector_fields()
                    .contains(&values.original_field())
                {
                    continue;
                }
                crate::data::source::reserve_source(&mut facets, 1)?;
                facets.push(raw_unit(values, raw)?);
            }
        }
        Ok(ScopedAlpha { prepared, facets })
    }
}

fn dotplot_row_present(input: &crate::input::dotplot::DotplotInput, row: usize) -> bool {
    let num_ok = |values: &crate::NumericValues| values.get(row).flatten().is_some();
    match input {
        crate::input::dotplot::DotplotInput::Samples { values, .. } => num_ok(values),
        crate::input::dotplot::DotplotInput::BinCenters { centers, counts } => {
            num_ok(centers) && counts.get(row).flatten().is_some()
        }
        crate::input::dotplot::DotplotInput::BinEdges { edges, counts } => {
            edges.get(row).flatten().is_some()
                && edges.get(row + 1).flatten().is_some()
                && counts.get(row).flatten().is_some()
        }
        crate::input::dotplot::DotplotInput::Quantiles {
            probabilities,
            values,
        } => num_ok(probabilities) && num_ok(values),
    }
}

impl PlotDescription {
    pub(crate) fn prepare_collective_alpha(
        &self,
        target: AlphaTarget,
        unit: AlphaUnitKind,
        include_hue: bool,
        facet: Option<crate::orchestrator::registration::FacetSelector<'_, '_>>,
    ) -> crate::Result<ScopedAlpha> {
        let mut fields = Vec::new();
        crate::data::source::reserve_source(&mut fields, 2)?;
        fields.extend(
            self.legend_group_values()
                .map(CategoryValues::original_field),
        );
        if include_hue {
            fields.extend(self.legend_hue_values().map(CategoryValues::original_field));
        }
        self.prepare_scoped_alpha(target, unit, &fields, facet)
    }
}
