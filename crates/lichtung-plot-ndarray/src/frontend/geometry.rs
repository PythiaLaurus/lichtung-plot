//! Independent column domains; scientific validation and grouping stay native.

use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{length, BindingResult};
use crate::{
    binding::{ArraySource, AxisInput, CategoryInput, NumericInput},
    kind,
    plots::{
        HistogramComposite, HistogramGeometry, HistogramInput, HistogramKde, RaincloudGeometry,
        RaincloudInput,
    },
    stats::HistogramStat,
    AdapterError, Plot,
};

/// An independent numeric evaluation axis or a native grid declaration.
pub trait EvaluationGridInput: crate::input::sealed::Sealed {
    #[doc(hidden)]
    fn evaluation_grid(self) -> BindingResult<crate::data::EvaluationGrid>;
}

impl<T: NumericInput> EvaluationGridInput for T {
    fn evaluation_grid(self) -> BindingResult<crate::data::EvaluationGrid> {
        let x = Capture::new(None).bind(self, 1, |v, s| v.bind_numeric(s, "grid"))?;
        Ok(x.into())
    }
}
impl crate::input::sealed::Sealed for crate::data::EvaluationGrid {}
impl EvaluationGridInput for crate::data::EvaluationGrid {
    fn evaluation_grid(self) -> BindingResult<crate::data::EvaluationGrid> {
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Density> {
    /// Supply a numeric evaluation axis independent of the sample table.
    pub fn grid(mut self, points: impl EvaluationGridInput) -> BindingResult<Self> {
        self.plot = self.plot.grid(points.evaluation_grid()?)?;
        Ok(self)
    }
    /// Snapshot points from a separate evaluation table.
    pub fn grid_from_data(
        mut self,
        source: impl ArraySource,
        points: impl NumericInput,
    ) -> BindingResult<Self> {
        source.validate()?;
        let x = Capture::new(Some(&source)).bind(points, 1, |v, s| v.bind_numeric(s, "grid"))?;
        self.plot = self.plot.grid(x)?;
        Ok(self)
    }
    /// Read the supplied coordinates, if any.
    #[must_use]
    pub fn get_grid(&self) -> Option<&crate::data::EvaluationGrid> {
        self.plot.get_grid()
    }
    /// Restore automatic node placement.
    #[must_use]
    pub fn clear_grid(mut self) -> Self {
        self.plot = self.plot.clear_grid();
        self
    }
}

// Each domain has its own selector context and length. Only the main context is
// moved into the frontend; auxiliary borrows end after these snapshots.
macro_rules! columnar_geometry {
    ($family:ident, $direct:ident, $from:ident, $bind:ident,
        ($first:ident: $input:ident => $method:ident $(, $arg:ident: $arg_input:ident => $arg_method:ident)*),
        ($(($aux:ident => $head:ident: $head_input:ident => $head_method:ident $(, $tail:ident: $tail_input:ident => $tail_method:ident)*)),+),
        ($($dimension:ident),+), $points:expr, $plot:expr) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Snapshot complete geometry from direct columns in main/auxiliary
            /// domain order, followed by scientific dimension names.
            #[expect(clippy::too_many_arguments, reason = "complete columnar geometry keeps every scientific role explicit")]
            pub fn $direct(
                $first: impl $input, $($arg: impl $arg_input,)*
                $($head: impl $head_input, $($tail: impl $tail_input,)*)+
                $($dimension: impl Into<String>),+
            ) -> std::result::Result<Self, AdapterError> {
                $(let $aux = None;)+
                Self::$bind(None, $($aux,)+ $first, $($arg,)* $($head, $($tail,)*)+ $($dimension),+)
            }

            /// Snapshot independently selected/direct component columns. The main
            /// source is retained; each optional auxiliary source is used only
            /// for its own domain, with no cross-domain selector fallback.
            #[expect(clippy::too_many_arguments, reason = "independent sources precede explicit complete geometry roles")]
            pub fn $from(
                source: impl ArraySource + 'source, $($aux: Option<&dyn ArraySource>,)+
                $first: impl $input, $($arg: impl $arg_input,)*
                $($head: impl $head_input, $($tail: impl $tail_input,)*)+
                $($dimension: impl Into<String>),+
            ) -> std::result::Result<Self, AdapterError> {
                Self::$bind(context(source)?, $($aux,)+ $first, $($arg,)* $($head, $($tail,)*)+ $($dimension),+)
            }

            #[expect(clippy::too_many_arguments, reason = "private extraction mirrors the public complete geometry roles")]
            fn $bind(
                source: Context<'source>, $($aux: Option<&dyn ArraySource>,)+
                $first: impl $input, $($arg: impl $arg_input,)*
                $($head: impl $head_input, $($tail: impl $tail_input,)*)+
                $($dimension: impl Into<String>),+
            ) -> BindingResult<Self> {
                $(if let Some(aux) = $aux { aux.validate()?; })+
                let capture = Capture::new(source.as_deref());
                let $first = capture.bind($first, 1, |input, source| input.$method(source, stringify!($first)))?;
                let len = $first.len();
                $(let $arg = capture.bind($arg, 1, |input, source| input.$arg_method(source, stringify!($arg)))?;
                length(stringify!($arg), $arg.name(), len, $arg.len())?;)*
                $(let auxiliary = Capture::new($aux);
                let $head = auxiliary.bind($head, 1, |input, source| input.$head_method(source, stringify!($head)))?;
                let len = $head.len();
                $(let $tail = auxiliary.bind($tail, 1, |input, source| input.$tail_method(source, stringify!($tail)))?;
                length(stringify!($tail), $tail.name(), len, $tail.len())?;)*)+
                let points = $points;
                let reference = capture.reference();
                let mut adapter = Self::bound($plot, source, None, reference);
                adapter.bindings.geometry_points = points;
                Ok(adapter)
            }
        }
    };
}

impl<'source> PlotAdapter<'source, kind::Histogram> {
    /// Snapshot supplied bin edges and heights, with their declared statistic.
    pub fn geometry(
        lower: impl NumericInput,
        upper: impl NumericInput,
        height: impl NumericInput,
        stat: HistogramStat,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_geometry(None, lower, upper, height, stat)
    }

    /// Snapshot the selected bin columns and retain only their main lookup context.
    pub fn geometry_from_data(
        source: impl ArraySource + 'source,
        lower: impl NumericInput,
        upper: impl NumericInput,
        height: impl NumericInput,
        stat: HistogramStat,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_geometry(context(source)?, lower, upper, height, stat)
    }

    fn bind_geometry(
        source: Context<'source>,
        lower: impl NumericInput,
        upper: impl NumericInput,
        height: impl NumericInput,
        stat: HistogramStat,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let lower = capture.bind(lower, 1, |input, source| {
            input.bind_numeric(source, "bin_lower")
        })?;
        let upper = capture.bind(upper, 1, |input, source| {
            input.bind_numeric(source, "bin_upper")
        })?;
        let height = capture.bind(height, 1, |input, source| {
            input.bind_numeric(source, stat.name())
        })?;
        length("bin_upper", upper.name(), lower.len(), upper.len())?;
        length("bin_height", height.name(), lower.len(), height.len())?;
        let geometry = HistogramGeometry::bins(lower, upper, height, stat);
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::histogram(HistogramInput::geometry(geometry)),
            source,
            None,
            reference,
        ))
    }
}

columnar_geometry!(Raincloud, geometry, geometry_from_data, raincloud_geometry,
(category: AxisInput => bind_axis, q1: NumericInput => bind_numeric,
    median: NumericInput => bind_numeric, q3: NumericInput => bind_numeric),
((density_source => density_category: AxisInput => bind_axis,
    density_y: NumericInput => bind_numeric, normalized_width: NumericInput => bind_numeric),
 (points_source => point_category: AxisInput => bind_axis,
    point_y: NumericInput => bind_numeric, normalized_strip: NumericInput => bind_numeric)),
(category_dimension, value_dimension), Some(point_y.len()),
Plot::raincloud(RaincloudInput::geometry(RaincloudGeometry::new(category_dimension, value_dimension, category, q1, median, q3, density_category, density_y, normalized_width, point_category, point_y, normalized_strip))));

columnar_geometry!(Raincloud, geometry_with_hue, geometry_with_hue_from_data, hued_raincloud_geometry,
(category: AxisInput => bind_axis, hue: CategoryInput => bind_category,
    q1: NumericInput => bind_numeric, median: NumericInput => bind_numeric, q3: NumericInput => bind_numeric),
((density_source => density_category: AxisInput => bind_axis, density_hue: CategoryInput => bind_category,
    density_y: NumericInput => bind_numeric, normalized_width: NumericInput => bind_numeric),
 (points_source => point_category: AxisInput => bind_axis, point_hue: CategoryInput => bind_category,
    point_y: NumericInput => bind_numeric, normalized_strip: NumericInput => bind_numeric)),
(category_dimension, value_dimension, hue_dimension), Some(point_y.len()),
Plot::raincloud(RaincloudInput::geometry(RaincloudGeometry::new(category_dimension, value_dimension, category, q1, median, q3, density_category, density_y, normalized_width, point_category, point_y, normalized_strip).with_hue(hue_dimension, hue, density_hue, point_hue))));

impl PlotAdapter<'_, kind::Raincloud> {
    /// Consume an already owned native raincloud geometry directly.
    pub fn from_geometry(geometry: RaincloudGeometry) -> Self {
        let len = geometry.point_y().len();
        Self::bound(
            Plot::raincloud(RaincloudInput::geometry(geometry)),
            None,
            Some(len),
            None,
        )
    }

    /// Borrow the actual supplied raincloud geometry.
    pub fn get_geometry(&self) -> Option<&RaincloudGeometry> {
        self.plot.get_geometry()
    }
}

impl PlotAdapter<'_, kind::Histogram> {
    /// Consume an already owned native histogram geometry directly.
    pub fn from_geometry(geometry: HistogramGeometry) -> Self {
        Self::bound(
            Plot::histogram(HistogramInput::geometry(geometry)),
            None,
            None,
            None,
        )
    }

    /// Borrow the actual supplied geometry, if any.
    pub fn get_geometry(&self) -> Option<&HistogramGeometry> {
        self.plot.get_geometry()
    }

    /// Select the integration widths in the same table as the supplied rates.
    pub fn decade_widths(mut self, widths: impl NumericInput) -> BindingResult<Self> {
        let widths = self
            .capture()
            .bind(widths, 1, |v, s| v.bind_numeric(s, "decade_widths"))?;
        if let Some(bins) = self.get_geometry().map(HistogramGeometry::get_bins) {
            length(
                "decade_widths",
                widths.name(),
                bins.bin_lower().len(),
                widths.len(),
            )?;
        }
        self.plot = self.plot.decade_widths(widths)?;
        Ok(self)
    }

    /// Add or replace the given KDE using direct columns in its own domain.
    pub fn kde(
        self,
        x: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        self.bind_supplied_kde(None, x, density)
    }

    /// Snapshot KDE columns from their own auxiliary source.
    pub fn kde_from_data(
        self,
        source: impl ArraySource,
        x: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        self.bind_supplied_kde(Some(&source), x, density)
    }

    fn bind_supplied_kde(
        mut self,
        source: Option<&dyn ArraySource>,
        x: impl NumericInput,
        density: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let x = capture.bind(x, 1, |input, source| input.bind_numeric(source, "KDE x"))?;
        let density = capture.bind(density, 1, |input, source| {
            input.bind_numeric(source, "KDE density")
        })?;
        length("KDE density", density.name(), x.len(), density.len())?;
        self.plot = self.plot.kde(x, density)?;
        Ok(self)
    }

    /// Add or replace independently supplied rug segments from direct columns.
    pub fn rug(
        self,
        x: impl NumericInput,
        baseline: impl NumericInput,
        top: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        self.bind_rug(None, x, baseline, top)
    }

    /// Snapshot rug columns from their own auxiliary source.
    pub fn rug_from_data(
        self,
        source: impl ArraySource,
        x: impl NumericInput,
        baseline: impl NumericInput,
        top: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        self.bind_rug(Some(&source), x, baseline, top)
    }

    fn bind_rug(
        mut self,
        source: Option<&dyn ArraySource>,
        x: impl NumericInput,
        baseline: impl NumericInput,
        top: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let x = capture.bind(x, 1, |input, source| input.bind_numeric(source, "value"))?;
        let baseline = capture.bind(baseline, 1, |input, source| {
            input.bind_numeric(source, "rug_baseline")
        })?;
        let top = capture.bind(top, 1, |input, source| {
            input.bind_numeric(source, "rug_top")
        })?;
        length("rug_baseline", baseline.name(), x.len(), baseline.len())?;
        length("rug_top", top.name(), x.len(), top.len())?;
        self.plot = self.plot.rug(x, baseline, top)?;
        Ok(self)
    }

    /// Set the original scientific x dimension of supplied geometry.
    pub fn value_dimension(
        mut self,
        name: impl Into<String>,
    ) -> std::result::Result<Self, AdapterError> {
        self.plot = self.plot.value_dimension(name)?;
        Ok(self)
    }

    /// Set the original scientific height dimension of supplied geometry.
    pub fn height_dimension(
        mut self,
        name: impl Into<String>,
    ) -> std::result::Result<Self, AdapterError> {
        self.plot = self.plot.height_dimension(name)?;
        Ok(self)
    }

    /// Snapshot direct KDE columns for the sample-owned KDE+rug composite.
    /// Samples, bins, stat and the main lookup context are unchanged.
    pub fn composite_precomputed_kde(
        self,
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        self.bind_kde(None, x, y)
    }

    /// Snapshot KDE from an independent source, retaining no borrow of it and
    /// never using the main source as a selector fallback.
    pub fn composite_precomputed_kde_from_data(
        self,
        source: impl ArraySource,
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        self.bind_kde(Some(&source), x, y)
    }

    fn bind_kde(
        mut self,
        source: Option<&dyn ArraySource>,
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source);
        let x = capture.bind(x, 1, |input, source| input.bind_numeric(source, "KDE x"))?;
        let y = capture.bind(y, 1, |input, source| input.bind_numeric(source, "KDE y"))?;
        length("KDE y", y.name(), x.len(), y.len())?;
        self.plot = self
            .plot
            .composite(HistogramComposite::KdeAndRug(HistogramKde::Precomputed {
                x,
                y,
            }));
        Ok(self)
    }
}

fn violin_group_keys(
    category: crate::data::AxisValues,
    series: Option<crate::CategoryValues>,
) -> BindingResult<crate::data::GroupKeys> {
    let cat_dim = crate::data::GroupDimensionRef::Named(crate::data::RawKey::from(category.name()));
    let mut dims = vec![cat_dim];
    let mut cols = vec![category];
    if let Some(s) = series {
        dims.push(crate::data::GroupDimension::Series.into());
        cols.push(crate::data::AxisValues::Category(s));
    }
    Ok(crate::data::GroupKeys::new(dims, cols)?)
}

impl<'source> PlotAdapter<'source, kind::Boxplot> {
    /// Construct a boxplot from caller-supplied or reused [`crate::plots::BoxSummary`].
    #[must_use]
    pub fn summary(summary: crate::plots::BoxSummary) -> Self {
        Self::bound(Plot::boxplot_summary(summary), None, None, None)
    }

    /// Construct a boxplot from supplied summary columns in a matrix/table source.
    pub fn summary_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        q1: impl NumericInput,
        median: impl NumericInput,
        q3: impl NumericInput,
        low: impl NumericInput,
        high: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_summary(
            context(source)?,
            category,
            None::<crate::CategoryValues>,
            q1,
            median,
            q3,
            low,
            high,
        )
    }

    /// Construct a grouped boxplot from supplied summary columns including a series column.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors grouped BoxSummary required columns"
    )]
    pub fn summary_with_series_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        series: impl CategoryInput,
        q1: impl NumericInput,
        median: impl NumericInput,
        q3: impl NumericInput,
        low: impl NumericInput,
        high: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_summary(
            context(source)?,
            category,
            Some(series),
            q1,
            median,
            q3,
            low,
            high,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "binds required BoxSummary columns in one capture pass"
    )]
    fn bind_summary(
        source: Context<'source>,
        category: impl AxisInput,
        series: Option<impl CategoryInput>,
        q1: impl NumericInput,
        median: impl NumericInput,
        q3: impl NumericInput,
        low: impl NumericInput,
        high: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = series
            .map(|s| capture.bind(s, 1, |input, src| input.bind_category(src, "series")))
            .transpose()?;
        let q1 = capture.bind(q1, 1, |input, s| input.bind_numeric(s, "q1"))?;
        let median = capture.bind(median, 1, |input, s| input.bind_numeric(s, "median"))?;
        let q3 = capture.bind(q3, 1, |input, s| input.bind_numeric(s, "q3"))?;
        let low = capture.bind(low, 1, |input, s| input.bind_numeric(s, "low"))?;
        let high = capture.bind(high, 1, |input, s| input.bind_numeric(s, "high"))?;
        let source_ref = capture.reference();
        let keys = violin_group_keys(cat, ser)?;
        let summary = crate::plots::BoxSummary::from_groups(keys, q1, median, q3, low, high)?;
        Ok(Self::bound(
            Plot::boxplot_summary(summary),
            source,
            None,
            source_ref,
        ))
    }

    /// Attach or replace theoretical fences aligned to the supplied summary group domain.
    pub fn fences(
        mut self,
        lower: impl NumericInput,
        upper: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(self.source.as_deref());
        let lo = capture.bind(lower, 1, |input, s| input.bind_numeric(s, "lower_fence"))?;
        let hi = capture.bind(upper, 1, |input, s| input.bind_numeric(s, "upper_fence"))?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data("boxplot: fences requires a supplied-summary boxplot".into())
            })?
            .fences(lo, hi)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }

    /// Attach or replace group means aligned to the supplied summary group domain.
    pub fn means(mut self, mean: impl NumericInput) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(self.source.as_deref());
        let m = capture.bind(mean, 1, |input, s| input.bind_numeric(s, "mean"))?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data("boxplot: means requires a supplied-summary boxplot".into())
            })?
            .means(m)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }

    /// Attach or replace median notch bounds aligned to the supplied summary group domain.
    pub fn notches(
        mut self,
        lower: impl NumericInput,
        upper: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(self.source.as_deref());
        let lo = capture.bind(lower, 1, |input, s| input.bind_numeric(s, "notch_lower"))?;
        let hi = capture.bind(upper, 1, |input, s| input.bind_numeric(s, "notch_upper"))?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data("boxplot: notches requires a supplied-summary boxplot".into())
            })?
            .notches(lo, hi)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }

    /// Attach or replace independent outlier observations from an auxiliary source.
    pub fn outliers_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data(
                    "boxplot: outliers_from_data requires a supplied-summary boxplot".into(),
                )
            })?
            .outliers(keys, val)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }

    /// Attach or replace independent outlier observations (with series) from an auxiliary source.
    pub fn outliers_with_series_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        series: impl CategoryInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = capture.bind(series, 1, |input, s| input.bind_category(s, "series"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, Some(ser))?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data(
                    "boxplot: outliers_with_series_from_data requires a supplied-summary boxplot"
                        .into(),
                )
            })?
            .outliers(keys, val)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Boxenplot> {
    /// Construct a boxenplot from caller-supplied or reused [`crate::plots::LetterValues`].
    #[must_use]
    pub fn summary(summary: crate::plots::LetterValues) -> Self {
        Self::bound(Plot::boxenplot_summary(summary), None, None, None)
    }

    /// Construct a boxenplot from independent center and layer domains.
    pub fn summary_layers(
        center_keys: crate::data::GroupKeys,
        median: impl NumericInput,
        layer_keys: crate::data::GroupKeys,
        levels: Vec<crate::plots::LetterLevel>,
        lower: impl NumericInput,
        upper: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(None);
        let med = capture.bind(median, 1, |input, s| input.bind_numeric(s, "median"))?;
        let lo = capture.bind(lower, 1, |input, s| input.bind_numeric(s, "lower"))?;
        let hi = capture.bind(upper, 1, |input, s| input.bind_numeric(s, "upper"))?;
        let summary =
            crate::plots::LetterValues::from_layers(center_keys, med, layer_keys, levels, lo, hi)?;
        Ok(Self::bound(
            Plot::boxenplot_summary(summary),
            None,
            None,
            capture.reference(),
        ))
    }

    /// Attach or replace independent outlier observations from an auxiliary source.
    pub fn outliers_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data(
                    "boxenplot: outliers_from_data requires a supplied-summary boxenplot".into(),
                )
            })?
            .outliers(keys, val)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }

    /// Attach or replace independent outlier observations (with series) from an auxiliary source.
    pub fn outliers_with_series_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        series: impl CategoryInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = capture.bind(series, 1, |input, s| input.bind_category(s, "series"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, Some(ser))?;
        let updated = self
            .plot
            .get_summary()
            .ok_or_else(|| {
                crate::Error::Data(
                    "boxenplot: outliers_with_series_from_data requires a supplied-summary boxenplot"
                        .into(),
                )
            })?
            .outliers(keys, val)?;
        self.plot = self.plot.with_summary(updated)?;
        Ok(self)
    }
}

impl<'source> PlotAdapter<'source, kind::Violin> {
    /// Construct a violin plot from caller-supplied or reused [`crate::plots::DensityProfiles`].
    #[must_use]
    pub fn curves(profiles: crate::plots::DensityProfiles) -> Self {
        Self::bound(Plot::violin_curves(profiles), None, None, None)
    }

    /// Construct a violin plot from supplied curve columns in a matrix/table source.
    pub fn curves_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_curves(
            context(source)?,
            category,
            None::<crate::CategoryValues>,
            coordinate,
            density,
        )
    }

    /// Construct a grouped violin plot from supplied curve columns including a series column.
    pub fn curves_with_series_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        series: impl CategoryInput,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_curves(
            context(source)?,
            category,
            Some(series),
            coordinate,
            density,
        )
    }

    fn bind_curves(
        source: Context<'source>,
        category: impl AxisInput,
        series: Option<impl CategoryInput>,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = series
            .map(|s| capture.bind(s, 1, |input, src| input.bind_category(src, "series")))
            .transpose()?;
        let coord = capture.bind(coordinate, 1, |input, s| {
            input.bind_numeric(s, "coordinate")
        })?;
        let dens = capture.bind(density, 1, |input, s| input.bind_numeric(s, "density"))?;
        let source_ref = capture.reference();
        let keys = violin_group_keys(cat, ser)?;
        let profiles = crate::plots::DensityProfiles::new(keys, coord, dens)?;
        Ok(Self::bound(
            Plot::violin_curves(profiles),
            source,
            None,
            source_ref,
        ))
    }

    /// Attach or replace independent real observations from an auxiliary source.
    pub fn observations_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: observations_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .observations(keys, val)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }

    /// Attach or replace independent real observations (with series) from an auxiliary source.
    pub fn observations_with_series_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        series: impl CategoryInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = capture.bind(series, 1, |input, s| input.bind_category(s, "series"))?;
        let val = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, Some(ser))?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: observations_with_series_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .observations(keys, val)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }

    /// Attach or replace independent group counts from an auxiliary source.
    pub fn counts_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        counts: crate::data::IntegerValues,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: counts_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .counts(keys, counts)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }

    /// Attach or replace independent group means from an auxiliary source.
    pub fn means_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        mean: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let val = capture.bind(mean, 1, |input, s| input.bind_numeric(s, "mean"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: means_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .means(keys, val)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }

    /// Attach or replace independent group extrema from an auxiliary source.
    pub fn extrema_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        low: impl NumericInput,
        high: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let lo = capture.bind(low, 1, |input, s| input.bind_numeric(s, "low"))?;
        let hi = capture.bind(high, 1, |input, s| input.bind_numeric(s, "high"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: extrema_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .extrema(keys, lo, hi)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }

    /// Attach or replace independent group quantiles from an auxiliary source.
    pub fn quantiles_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        probability: impl NumericInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let p = capture.bind(probability, 1, |input, s| {
            input.bind_numeric(s, "probability")
        })?;
        let v = capture.bind(value, 1, |input, s| input.bind_numeric(s, "value"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "violin: quantiles_from_data requires a supplied-curves violin plot".into(),
                )
            })?
            .quantiles(keys, p, v)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }
}

impl<'source> PlotAdapter<'source, kind::Ridgeline> {
    /// Construct a ridgeline plot from caller-supplied or reused [`crate::plots::DensityProfiles`].
    #[must_use]
    pub fn curves(profiles: crate::plots::DensityProfiles) -> Self {
        Self::bound(Plot::ridgeline_curves(profiles), None, None, None)
    }

    /// Construct a ridgeline plot from supplied curve columns in a matrix/table source.
    pub fn curves_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_curves(
            context(source)?,
            category,
            None::<crate::CategoryValues>,
            coordinate,
            density,
        )
    }

    /// Construct a grouped ridgeline plot from supplied curve columns including a series column.
    pub fn curves_with_series_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        series: impl CategoryInput,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind_curves(
            context(source)?,
            category,
            Some(series),
            coordinate,
            density,
        )
    }

    fn bind_curves(
        source: Context<'source>,
        category: impl AxisInput,
        series: Option<impl CategoryInput>,
        coordinate: impl NumericInput,
        density: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let ser = series
            .map(|s| capture.bind(s, 1, |input, src| input.bind_category(src, "series")))
            .transpose()?;
        let coord = capture.bind(coordinate, 1, |input, s| {
            input.bind_numeric(s, "coordinate")
        })?;
        let dens = capture.bind(density, 1, |input, s| input.bind_numeric(s, "density"))?;
        let source_ref = capture.reference();
        let keys = violin_group_keys(cat, ser)?;
        let profiles = crate::plots::DensityProfiles::new(keys, coord, dens)?;
        Ok(Self::bound(
            Plot::ridgeline_curves(profiles),
            source,
            None,
            source_ref,
        ))
    }

    /// Attach or replace independent real group counts from an auxiliary source.
    pub fn counts_from_data(
        mut self,
        source: impl ArraySource,
        category: impl AxisInput,
        counts: crate::data::IntegerValues,
    ) -> std::result::Result<Self, AdapterError> {
        source.validate()?;
        let capture = Capture::new(Some(&source));
        let cat = capture.bind(category, 1, |input, s| input.bind_axis(s, "category"))?;
        let keys = violin_group_keys(cat, None)?;
        let updated = self
            .plot
            .get_profiles()
            .ok_or_else(|| {
                crate::Error::Data(
                    "ridgeline: counts_from_data requires a supplied-curves ridgeline plot".into(),
                )
            })?
            .counts(keys, counts)?;
        self.plot = self.plot.with_profiles(updated)?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests;
