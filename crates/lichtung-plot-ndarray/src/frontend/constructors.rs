use std::collections::{HashMap, HashSet};

use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{
        ArraySource, AxisInput, CategoryInput, ColorSourceInput, ColumnsInput, DiscreteKeyInput,
        MeasureInput, NumericInput,
    },
    data::{AxisValues, Bounds, DataSourceInfo, RawKey},
    kind,
    plots::{BarInput, CoefficientInput, DumbbellEndpoints, HistogramInput},
    stats::ErrorBar,
    AdapterError, CategoryValues, NumericValues, Plot,
};

trait Slots {
    fn slots(&self) -> usize;
}
impl Slots for NumericValues {
    fn slots(&self) -> usize {
        self.len()
    }
}
impl Slots for CategoryValues {
    fn slots(&self) -> usize {
        self.len()
    }
}
impl Slots for AxisValues {
    fn slots(&self) -> usize {
        self.len()
    }
}

macro_rules! records {
    ($kind:ident,$new:ident,$from:ident,$bind:ident,
        ($first:ident:$first_trait:ident=>$first_method:ident $(,$arg:ident:$input:ident=>$method:ident)*),
        ($($policy:ident:$ty:ty),*),$plot:expr) => {
        impl<'source> PlotAdapter<'source,kind::$kind> {
            #[doc=concat!("Bind direct inputs for native ",stringify!($kind)," ",stringify!($new)," mode.")]
            pub fn $new($first:impl $first_trait,$($arg:impl $input,)*$($policy:$ty),*)->std::result::Result<Self,AdapterError> { Self::$bind(None,$first,$($arg,)*$($policy),*) }
            #[doc=concat!("Bind logical source columns/direct inputs for native ",stringify!($kind)," ",stringify!($new)," mode.")]
            pub fn $from(source:impl ArraySource+'source,$first:impl $first_trait,$($arg:impl $input,)*$($policy:$ty),*)->std::result::Result<Self,AdapterError> { Self::$bind(context(source)?,$first,$($arg,)*$($policy),*) }
            fn $bind(source:Context<'source>,$first:impl $first_trait,$($arg:impl $input,)*$($policy:$ty),*)->BindingResult<Self> {
                let capture = Capture::new(source.as_deref());
                let $first = capture.bind($first, 1, |input, source| input.$first_method(source, stringify!($first)))?;
                let len = $first.slots();
                $(let $arg = capture.bind($arg, 1, |input, source| input.$method(source, stringify!($arg)))?;
                  length(stringify!($arg), $arg.name(), len, $arg.slots())?;)*
                let reference = capture.reference();
                Ok(Self::bound($plot, source, Some(len), reference))
            }
        }
    };
}
records!(DataEllipse,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(spec:crate::stats::EllipseSpec),Plot::data_ellipse(x,y,spec));
impl PlotAdapter<'_, kind::DataEllipse> {
    /// Bind reliability weights to the paired observations.
    pub fn weights(mut self, values: impl NumericInput) -> BindingResult<Self> {
        let weights = self
            .capture()
            .bind(values, 1, |v, s| v.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(weights);
        Ok(self)
    }
}
records!(CovarianceEllipse,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(n_std:f64),Plot::covariance_ellipse(x,y,n_std));
impl PlotAdapter<'_, kind::CovarianceEllipse> {
    /// Use a supplied covariance matrix without a sample table.
    pub fn from_covariance(
        center: [f64; 2],
        covariance: [[f64; 2]; 2],
        n_std: f64,
    ) -> BindingResult<Self> {
        Ok(Self::bound(
            Plot::covariance_ellipse_from_covariance(center, covariance, n_std),
            None,
            None,
            None,
        ))
    }
    /// Bind reliability weights to the original pairs.
    pub fn weights(mut self, values: impl NumericInput) -> BindingResult<Self> {
        let weights = self
            .capture()
            .bind(values, 1, |v, s| v.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(weights);
        Ok(self)
    }
}
records!(Regression,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(),Plot::regression(x,y));
records!(Marginal,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(),Plot::marginal(x,y));
records!(Histogram,new,from_data,samples_input,(samples:NumericInput=>bind_numeric),(),Plot::histogram(HistogramInput::samples(samples)));
records!(Density,new,from_data,samples_input,(value:NumericInput=>bind_numeric),(),Plot::density(value));
records!(Density,curve,curve_from_data,curve_input,(x:NumericInput=>bind_numeric,density:NumericInput=>bind_numeric),(),Plot::density_curve(x,density));
records!(Ecdf,new,from_data,samples_input,(samples:NumericInput=>bind_numeric),(),Plot::ecdf(samples));
records!(Rugplot,new,from_data,rugplot_input,(value:AxisInput=>bind_axis),(),Plot::rugplot(value));
records!(Eventplot,new,from_data,eventplot_input,(time:AxisInput=>bind_axis),(),Plot::eventplot(time));
records!(Dotplot,new,from_data,dotplot_input,(value:NumericInput=>bind_numeric),(),Plot::dotplot(value));
records!(Timeline,new,from_data,timeline_endpoints_input,(start:AxisInput=>bind_axis,end:AxisInput=>bind_axis),(),Plot::timeline(start,end));
records!(Timeline,durations,durations_from_data,timeline_durations_input,(start:AxisInput=>bind_axis,duration:AxisInput=>bind_axis),(),Plot::timeline_durations(start,duration));
records!(Ohlc,new,from_data,ohlc_input,(time:AxisInput=>bind_axis,open:NumericInput=>bind_numeric,high:NumericInput=>bind_numeric,low:NumericInput=>bind_numeric,close:NumericInput=>bind_numeric),(),Plot::ohlc(time,open,high,low,close));
records!(CalendarHeatmap,new,from_data,calendar_heatmap_input,(dates:AxisInput=>bind_axis,values:NumericInput=>bind_numeric),(),Plot::calendar_heatmap(dates,values));
records!(StageFunnel,new,from_data,stage_funnel_input,(stage:DiscreteKeyInput=>bind_discrete_key,value:NumericInput=>bind_numeric),(),Plot::stage_funnel(stage,value));
records!(Stackplot,new,from_data,bind_stack,(x:AxisInput=>bind_axis,value:NumericInput=>bind_numeric,series:CategoryInput=>bind_category),(),Plot::stackplot(x,value,series));
records!(Horizon,new,from_data,horizon_input,(x:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::horizon(x,value));
records!(Area,new,from_data,area_input,(x:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::area(x,value));
records!(Ribbon,new,from_data,ribbon_input,(x:AxisInput=>bind_axis,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::ribbon(x,lower,upper));
records!(FillBetween,new,from_data,fill_between_input,(x:AxisInput=>bind_axis,first:NumericInput=>bind_numeric,second:NumericInput=>bind_numeric),(),Plot::fill_between(x,first,second));
records!(Qq,new,from_data,samples_input,(value:NumericInput=>bind_numeric),(),Plot::qq(value));
records!(PointInterval,new,from_data,estimates_input,(category:AxisInput=>bind_axis,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::point_interval(category,estimate,Bounds::new(lower,upper)));
records!(Step,new,from_data,bind_xy_coords,(x:AxisInput=>bind_axis,y:NumericInput=>bind_numeric),(),Plot::step(x,y));
records!(SummaryLine,new,from_data,summary_line_input,(x:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::summary_line(x,value));
records!(Trajectory,new,from_data,bind_xy_coords,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis,group:DiscreteKeyInput=>bind_discrete_key),(),Plot::trajectory(x,y,group));
records!(Trajectory,new_numeric_x,from_data_numeric_x,numeric_coordinates,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric,group:DiscreteKeyInput=>bind_discrete_key),(),Plot::trajectory(x,y,group));
records!(Trajectory,new_categorical_x,from_data_categorical_x,category_coordinates,(x:CategoryInput=>bind_category,y:NumericInput=>bind_numeric,group:DiscreteKeyInput=>bind_discrete_key),(),Plot::trajectory(x,y,group));
records!(LinePath,new,from_data,bind_xy_coords,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis),(),Plot::line_path(x,y));

impl<'source> PlotAdapter<'source, kind::Indicator> {
    /// Construct a single-metric `Indicator` from a direct scalar value.
    pub fn value(
        value: impl Into<lichtung_plot::plots::IndicatorScalar>,
    ) -> std::result::Result<Self, AdapterError> {
        let scalar = value.into();
        scalar.validate().map_err(AdapterError::from)?;
        Ok(Self::bound(Plot::indicator(scalar), None, None, None))
    }

    /// Construct a single-metric `Indicator` from a precomputed supplied delta.
    pub fn delta_value(
        delta: impl Into<lichtung_plot::plots::IndicatorScalar>,
        kind: lichtung_plot::plots::Delta,
    ) -> std::result::Result<Self, AdapterError> {
        let scalar = delta.into();
        scalar.validate().map_err(AdapterError::from)?;
        Ok(Self::bound(
            Plot::indicator_delta(scalar, kind),
            None,
            None,
            None,
        ))
    }

    /// Bind a numeric observation vector with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`].
    pub fn from_values(
        values: impl NumericInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        Self::indicator_numeric_input(None, values, reduction)
    }

    /// Bind an exact integer observation vector with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`].
    pub fn from_integers(
        values: impl super::weights::WeightInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        Self::indicator_integer_input(None, values, reduction)
    }

    /// Bind a logical numeric column from `source` with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`].
    pub fn from_data(
        source: impl ArraySource + 'source,
        value: impl NumericInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        Self::indicator_numeric_input(context(source)?, value, reduction)
    }

    /// Bind an exact integer logical column from `source` with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`].
    pub fn from_integer_data(
        source: impl ArraySource + 'source,
        value: impl super::weights::WeightInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        Self::indicator_integer_input(context(source)?, value, reduction)
    }

    fn indicator_numeric_input(
        source: Context<'source>,
        value: impl NumericInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let values = capture.bind(value, 1, |input, src| input.bind_numeric(src, "value"))?;
        let len = values.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::indicator_values(values, reduction),
            source,
            Some(len),
            reference,
        ))
    }

    fn indicator_integer_input(
        source: Context<'source>,
        value: impl super::weights::WeightInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let values = capture.bind(value, 1, |input, source| {
            input.bind_integer(source, "value")
        })?;
        let len = values.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::indicator_integers(values, reduction),
            source,
            Some(len),
            reference,
        ))
    }
}

impl<'source> PlotAdapter<'source, kind::Stairs> {
    /// Bind direct `n + 1` monotonic edges and `n` interval values.
    pub fn new(edges: impl AxisInput, values: impl NumericInput) -> BindingResult<Self> {
        Self::stairs_input(None, edges, values)
    }

    /// Bind direct `n + 1` monotonic edges and `n` interval values from `source`.
    pub fn from_data(
        source: impl ArraySource + 'source,
        edges: impl AxisInput,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        Self::stairs_input(context(source)?, edges, values)
    }

    /// Bind direct `n` interval values with explicitly generated `0..=n` edges.
    pub fn indexed(values: impl NumericInput) -> BindingResult<Self> {
        Self::stairs_indexed_input(None, values)
    }

    /// Bind `n` interval values from `source` with explicitly generated `0..=n` edges.
    pub fn indexed_from_data(
        source: impl ArraySource + 'source,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        Self::stairs_indexed_input(context(source)?, values)
    }

    fn stairs_input(
        source: Context<'source>,
        edges: impl AxisInput,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let edges = capture.bind(edges, 1, |input, src| input.bind_axis(src, "edges"))?;
        let values = capture.bind(values, 1, |input, src| input.bind_numeric(src, "values"))?;
        let len = values.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::stairs(edges, values),
            source,
            Some(len),
            reference,
        ))
    }

    fn stairs_indexed_input(
        source: Context<'source>,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let values = capture.bind(values, 1, |input, src| input.bind_numeric(src, "values"))?;
        let len = values.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::stairs_indexed(values),
            source,
            Some(len),
            reference,
        ))
    }
}
records!(LinePath,grouped,grouped_from_data,grouped_coordinates,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis,group:DiscreteKeyInput=>bind_discrete_key),(),Plot::line_path_grouped(x,y,group));
records!(Stem,new,from_data,stem_input,(position:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::stem(position,value));
records!(Strip,new,from_data,strip_input,(category:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::strip(category,value));
records!(Ridgeline,new,from_data,ridgeline_input,(category:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::ridgeline(category,value));
records!(Interaction,new,from_data,estimates_input,(condition:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,group:DiscreteKeyInput=>bind_discrete_key,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::interaction(condition,estimate,group,Bounds::new(lower,upper)));
records!(Coefficient,new,from_data,estimates_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric),(),Plot::coefficient(term,CoefficientInput::estimates(estimate)));
records!(Coefficient,with_intervals,with_intervals_from_data,interval_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::coefficient(term,CoefficientInput::estimates_with_intervals(estimate,Bounds::new(lower,upper))));
records!(Forest,new,from_data,estimates_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(reference:f64),Plot::forest(term,estimate,Bounds::new(lower,upper),reference));
records!(Dumbbell,new,from_data,paired_input,(category:AxisInput=>bind_axis,left:NumericInput=>bind_numeric,right:NumericInput=>bind_numeric),(endpoints:DumbbellEndpoints),Plot::dumbbell(category,left,right,endpoints));
records!(Heatmap,records,records_from_data,records_input,(x:CategoryInput=>bind_category,y:CategoryInput=>bind_category,fill:NumericInput=>bind_numeric),(),Plot::heatmap(x,y,fill));
records!(StackedBar,new,from_data,estimates_input,(category:AxisInput=>bind_axis,value:NumericInput=>bind_numeric,series:CategoryInput=>bind_category),(),Plot::stacked_bar(category,value,series));
records!(StackedHorizontalBar,new,from_data,estimates_input,(category:AxisInput=>bind_axis,value:NumericInput=>bind_numeric,series:CategoryInput=>bind_category),(),Plot::stacked_horizontal_bar(category,value,series));
records!(Beeswarm,new,from_data,samples_input,(category:AxisInput=>bind_axis,value:NumericInput=>bind_numeric),(),Plot::beeswarm(category,value));
impl<'source> PlotAdapter<'source, kind::Beeswarm> {
    /// Bind direct observations with a fixed or continuously mapped color.
    pub fn colored(
        category: impl AxisInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::colored_input(None, category, value, color)
    }

    /// Bind source columns or direct values with a fixed or mapped color.
    pub fn colored_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::colored_input(context(source)?, category, value, color)
    }

    fn colored_input(
        source: Context<'source>,
        category: impl AxisInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, source| {
            input.bind_axis(source, "category")
        })?;
        let value = capture.bind(value, 1, |input, source| {
            input.bind_numeric(source, "value")
        })?;
        let len = category.len();
        length("value", value.name(), len, value.len())?;
        let reference = capture.reference();
        let color = color.bind_color_source(source.as_deref(), len, reference.as_ref())?;
        Ok(Self::bound(
            Plot::beeswarm_colored(category, value, color),
            source,
            Some(len),
            reference,
        ))
    }
}
records!(Waterfall,new,from_data,deltas_input,(category:CategoryInput=>bind_category,delta:NumericInput=>bind_numeric),(base:f64),Plot::waterfall(category,delta,base));
records!(
    Waffle, mass, mass_from_data, mass_input,
    (category: DiscreteKeyInput => bind_discrete_key, mass: NumericInput => bind_numeric),
    (),
    Plot::waffle(crate::plots::WaffleInput::mass(category, mass))
);
impl<'source> PlotAdapter<'source, kind::Waffle> {
    /// Construct a waffle from supplied category keys and exact integer counts.
    pub fn counts(
        category: impl DiscreteKeyInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        Self::counts_input(None, category, counts)
    }

    /// Construct a waffle from category keys and exact integer counts selected from `source`.
    pub fn counts_from_data(
        source: impl ArraySource + 'source,
        category: impl DiscreteKeyInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        Self::counts_input(context(source)?, category, counts)
    }

    fn counts_input(
        source: Context<'source>,
        category: impl DiscreteKeyInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, src| {
            input.bind_discrete_key(src, "category")
        })?;
        let counts = capture.bind(counts, 1, super::weights::WeightInput::frequency)?;
        length("counts", counts.name(), category.len(), counts.len())?;
        let len = counts.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::waffle(crate::plots::WaffleInput::counts(category, counts)),
            source,
            Some(len),
            reference,
        ))
    }
}
impl<'source> PlotAdapter<'source, kind::Waterfall> {
    /// Bind direct inputs for staged waterfall mode.
    pub fn stages(
        category: impl CategoryInput,
        value: impl NumericInput,
        measure: impl MeasureInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::stages_input(None, category, value, measure)
    }

    /// Bind logical source columns or direct inputs for staged waterfall mode.
    pub fn stages_from_data(
        source: impl ArraySource + 'source,
        category: impl CategoryInput,
        value: impl NumericInput,
        measure: impl MeasureInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::stages_input(context(source)?, category, value, measure)
    }

    fn stages_input(
        source: Context<'source>,
        category: impl CategoryInput,
        value: impl NumericInput,
        measure: impl MeasureInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, source| {
            input.bind_category(source, "category")
        })?;
        let len = category.len();
        let value = capture.bind(value, 1, |input, source| {
            input.bind_numeric(source, "value")
        })?;
        length("value", value.name(), len, value.len())?;
        let (measures, measure_source) =
            measure.bind_measures(source.as_deref(), "measure", &category)?;
        length("measure", "measure", len, measures.len())?;
        let mut plot = Plot::waterfall_stages(category, value, measures);
        if let Some(src) = measure_source {
            plot = plot.with_measure_source(src);
        }
        let reference = capture.reference();
        Ok(Self::bound(plot, source, Some(len), reference))
    }

    /// Bind a per-row real baseline column for staged waterfall mode.
    pub fn base_values(
        mut self,
        values: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let values = self.capture().bind(values, 1, |input, source| {
            input.bind_numeric(source, "baseline")
        })?;
        if let Some(len) = self.bindings.len {
            length("baseline", values.name(), len, values.len())?;
        }
        self.plot = self.plot.base_values(values);
        Ok(self)
    }
}
macro_rules! bar_modes {
    ($family:ident,$native:ident) => {
        records!($family,counts,counts_from_data,counts_input,(category:AxisInput=>bind_axis),(),Plot::$native(category,BarInput::counts()));
        records!($family,counts_weighted,counts_weighted_from_data,counts_weighted_input,(category:AxisInput=>bind_axis,weights:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::counts().weights(weights)));
        records!($family,new,from_data,samples_input,(category:AxisInput=>bind_axis,samples:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::samples(samples)));
        records!($family,with_error_bar,with_error_bar_from_data,configured_samples_input,(category:AxisInput=>bind_axis,samples:NumericInput=>bind_numeric),(policy:impl Into<ErrorBar>),Plot::$native(category,BarInput::samples(samples).error_bar(policy)));
        records!($family,estimates,estimates_from_data,estimates_input,(category:AxisInput=>bind_axis,estimate:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::estimates(estimate)));
        records!($family,estimates_with_error_bars,estimates_with_error_bars_from_data,interval_input,(category:AxisInput=>bind_axis,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::estimates_with_error_bars(estimate,Bounds::new(lower,upper))));
        records!($family,estimates_with_intervals,estimates_with_intervals_from_data,independent_interval_input,(category:AxisInput=>bind_axis,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::estimates_with_intervals(estimate,lower,upper)));
        records!($family,heights,heights_from_data,heights_input,(category:AxisInput=>bind_axis,height:AxisInput=>bind_axis),(),Plot::$native(category,BarInput::heights(height)));
        records!($family,heights_with_error_bars,heights_with_error_bars_from_data,heights_error_input,(category:AxisInput=>bind_axis,height:AxisInput=>bind_axis,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::heights_with_error_bars(height,Bounds::new(lower,upper))));
        records!($family,heights_with_offsets,heights_with_offsets_from_data,heights_offsets_input,(category:AxisInput=>bind_axis,height:AxisInput=>bind_axis,minus:NumericInput=>bind_numeric,plus:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::heights_with_offsets(height,minus,plus)));
        records!($family,spans,spans_from_data,spans_input,(category:AxisInput=>bind_axis,start:AxisInput=>bind_axis,end:AxisInput=>bind_axis),(),Plot::$native(category,BarInput::spans(start,end)));
        records!($family,spans_with_error_bars,spans_with_error_bars_from_data,spans_error_input,(category:AxisInput=>bind_axis,start:AxisInput=>bind_axis,end:AxisInput=>bind_axis,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::spans_with_error_bars(start,end,Bounds::new(lower,upper))));
        records!($family,spans_with_offsets,spans_with_offsets_from_data,spans_offsets_input,(category:AxisInput=>bind_axis,start:AxisInput=>bind_axis,end:AxisInput=>bind_axis,minus:NumericInput=>bind_numeric,plus:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::spans_with_offsets(start,end,minus,plus)));
    };
}
bar_modes!(Bar, bar);
bar_modes!(HorizontalBar, horizontal_bar);
impl PlotAdapter<'_, kind::Bar> {
    fn matrix_input(
        category: impl AxisInput,
        series_keys: impl AxisInput,
        values: ndarray::ArrayView2<'_, f64>,
        heights: bool,
    ) -> BindingResult<Self> {
        let capture = Capture::new(None);
        let category = capture.bind(category, 1, |input, source| {
            input.bind_key_axis(source, "category", false)
        })?;
        let series_keys = capture.bind(series_keys, 1, |input, source| {
            input.bind_key_axis(source, "series_keys", true)
        })?;
        category
            .validate_unique_keys("categories (category)")
            .map_err(|error| binding("categories", error.to_string()))?;
        series_keys
            .validate_unique_keys("series_keys (series)")
            .map_err(|error| binding("series_keys", error.to_string()))?;
        let rows = values.nrows();
        let columns = values.ncols();
        length("category", category.name(), rows, category.len())?;
        length(
            "series_keys",
            series_keys.name(),
            columns,
            series_keys.len(),
        )?;
        let matrix = bar_array(values)?;
        let plot = if heights {
            Plot::bar_heights_matrix(category, series_keys, matrix)
        } else {
            Plot::bar_estimates_matrix(category, series_keys, matrix)
        };
        Ok(Self::bound(
            plot,
            None,
            Some(rows.saturating_mul(columns)),
            capture.reference(),
        ))
    }

    /// Bind lower and upper bounds in the original `[category, series]` order.
    pub fn matrix_bounds(
        mut self,
        lower: ndarray::ArrayView2<'_, f64>,
        upper: ndarray::ArrayView2<'_, f64>,
    ) -> BindingResult<Self> {
        self.plot = self
            .plot
            .matrix_bounds(bar_array(lower)?, bar_array(upper)?)?;
        Ok(self)
    }

    /// Bind minus and plus distances from each end in `[category, series]` order.
    pub fn matrix_offsets(
        mut self,
        minus: ndarray::ArrayView2<'_, f64>,
        plus: ndarray::ArrayView2<'_, f64>,
    ) -> BindingResult<Self> {
        self.plot = self
            .plot
            .matrix_offsets(bar_array(minus)?, bar_array(plus)?)?;
        Ok(self)
    }

    /// Bind direct matrix heights with ordered category and series axes.
    pub fn heights_matrix(
        category: impl AxisInput,
        series_keys: impl AxisInput,
        heights: ndarray::ArrayView2<'_, f64>,
    ) -> std::result::Result<Self, AdapterError> {
        Self::matrix_input(category, series_keys, heights, true)
    }

    /// Bind direct matrix estimates with ordered category and series axes.
    pub fn estimates_matrix(
        category: impl AxisInput,
        series_keys: impl AxisInput,
        estimates: ndarray::ArrayView2<'_, f64>,
    ) -> std::result::Result<Self, AdapterError> {
        Self::matrix_input(category, series_keys, estimates, false)
    }
}

fn bar_array(values: ndarray::ArrayView2<'_, f64>) -> BindingResult<crate::data::NdArray<f64, 2>> {
    Ok(crate::data::NdArray::new(
        [values.nrows(), values.ncols()],
        values.iter().copied().collect(),
    )?)
}

impl PlotAdapter<'_, kind::Line> {
    /// Bind bounds with exactly the line's single-variable or selected-column shape.
    pub fn band(
        mut self,
        lower: impl crate::binding::NumericSeriesInput,
        upper: impl crate::binding::NumericSeriesInput,
    ) -> std::result::Result<Self, AdapterError> {
        let native_lower = lower.native_slots();
        let native_upper = upper.native_slots();
        let capture = self.capture();
        let (lower, lower_shape) = capture.series(lower, "lower")?;
        let (upper, upper_shape) = capture.series(upper, "upper")?;
        for (shape, native) in [(&lower_shape, native_lower), (&upper_shape, native_upper)] {
            match (&self.bindings.expansion, shape) {
                (_, None) if native => {}
                (None, None) => {}
                (Some(expansion), Some((rows, columns, _)))
                    if *rows == expansion.rows && columns.len() == expansion.keys.len() => {}
                _ => {
                    return Err(crate::error::binding(
                        "band",
                        "bounds must match the line's single-variable or selected-column shape",
                    ))
                }
            }
        }
        self.aligned("lower", lower.name(), lower.len())?;
        self.aligned("upper", upper.name(), upper.len())?;
        self.plot = self.plot.band(Bounds::new(lower, upper));
        Ok(self)
    }

    /// Attach supplied multi-level [`crate::data::IntervalBands`] directly.
    pub fn band_levels(
        mut self,
        bands: crate::data::IntervalBands,
    ) -> std::result::Result<Self, AdapterError> {
        self.aligned("intervals", "intervals", bands.len())?;
        self.plot = self.plot.band_levels(bands)?;
        Ok(self)
    }

    /// Bind wide per-level lower and upper columns into [`crate::data::IntervalBands`].
    pub fn band_levels_columns<L: NumericInput, U: NumericInput>(
        self,
        levels: impl NumericInput,
        lowers: impl IntoIterator<Item = L>,
        uppers: impl IntoIterator<Item = U>,
    ) -> std::result::Result<Self, AdapterError> {
        let bands = interval_columns(&self.capture(), levels, lowers, uppers)?;
        self.band_levels(bands)
    }

    /// Bind one pair of columns per probability from an independent observation table.
    /// The columns must follow the line's original row order.
    pub fn band_levels_from_data<L: NumericInput, U: NumericInput>(
        self,
        source: impl ArraySource,
        levels: impl NumericInput,
        lowers: impl IntoIterator<Item = L>,
        uppers: impl IntoIterator<Item = U>,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(Some(&source));
        let bands = interval_columns(&capture, levels, lowers, uppers)?;
        self.band_levels(bands)
    }

    /// Bind `[k]` levels and `[k, n]` 2D ndarray views into [`crate::data::IntervalBands`].
    pub fn band_levels_arrays(
        mut self,
        levels: impl NumericInput,
        lower: ndarray::ArrayView2<'_, f64>,
        upper: ndarray::ArrayView2<'_, f64>,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = self.capture();
        let levels = capture.bind(levels, 1, |i, s| i.bind_numeric(s, "levels"))?;
        let (lk, ln) = lower.dim();
        let (uk, un) = upper.dim();
        let lo_arr = crate::data::NdArray::new([lk, ln], lower.iter().copied().collect())?;
        let hi_arr = crate::data::NdArray::new([uk, un], upper.iter().copied().collect())?;
        let bands = crate::data::IntervalBands::new(levels, lo_arr, hi_arr)?;
        self.aligned("intervals", "intervals", bands.len())?;
        self.plot = self.plot.band_levels(bands)?;
        Ok(self)
    }

    /// Bind a separate table by predictor, group, hue and facet keys in that order,
    /// omitting absent roles. Records may be shuffled; missing levels remain absent.
    pub fn band_levels_long(
        mut self,
        table: impl ArraySource,
        key_cols: &[usize],
        level_col: usize,
        lower_col: usize,
        upper_col: usize,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::new(Some(&table));
        let keys = key_cols
            .iter()
            .map(|&key| capture.bind(key, 1, |i, s| i.bind_axis(s, "key")))
            .collect::<BindingResult<Vec<_>>>()?;
        self.plot = self.plot.band_levels_long(
            keys,
            capture.bind(level_col, 1, |i, s| i.bind_numeric(s, "level"))?,
            capture.bind(lower_col, 1, |i, s| i.bind_numeric(s, "lower"))?,
            capture.bind(upper_col, 1, |i, s| i.bind_numeric(s, "upper"))?,
        )?;
        Ok(self)
    }

    /// Construct a univariate function line without an array data source.
    #[must_use]
    pub fn function<M>(
        domain: impl Into<crate::stats::CurveDomain>,
        function: impl crate::stats::IntoFunction<M>,
    ) -> Self {
        Self::bound(Plot::line_function(domain, function), None, None, None)
    }

    /// Construct a univariate function line evaluated at explicit ndarray/native nodes.
    pub fn function_nodes<M>(
        nodes: impl NumericInput,
        function: impl crate::stats::IntoFunction<M>,
    ) -> BindingResult<Self> {
        let capture = Capture::new(None);
        let nodes = capture.bind(nodes, 1, |i, s| i.bind_numeric(s, "nodes"))?;
        Ok(Self::bound(
            Plot::line_function(crate::stats::CurveDomain::nodes(nodes), function),
            None,
            None,
            None,
        ))
    }

    /// Construct a univariate function line evaluated at a column selected from `source`.
    pub fn function_nodes_from_data<M>(
        source: impl ArraySource,
        nodes: impl NumericInput,
        function: impl crate::stats::IntoFunction<M>,
    ) -> BindingResult<Self> {
        let data = context(source)?;
        let capture = Capture::new(data.as_deref());
        let nodes = capture.bind(nodes, 1, |i, s| i.bind_numeric(s, "nodes"))?;
        Ok(Self::bound(
            Plot::line_function(crate::stats::CurveDomain::nodes(nodes), function),
            None,
            None,
            None,
        ))
    }
}

fn interval_columns<L: NumericInput, U: NumericInput>(
    capture: &Capture<'_>,
    levels: impl NumericInput,
    lowers: impl IntoIterator<Item = L>,
    uppers: impl IntoIterator<Item = U>,
) -> BindingResult<crate::data::IntervalBands> {
    let levels = capture.bind(levels, 1, |i, s| i.bind_numeric(s, "levels"))?;
    let lower = lowers
        .into_iter()
        .map(|v| capture.bind(v, 1, |i, s| i.bind_numeric(s, "lower")))
        .collect::<BindingResult<Vec<_>>>()?;
    let upper = uppers
        .into_iter()
        .map(|v| capture.bind(v, 1, |i, s| i.bind_numeric(s, "upper")))
        .collect::<BindingResult<Vec<_>>>()?;
    Ok(crate::data::IntervalBands::from_level_columns(
        levels, &lower, &upper,
    )?)
}

impl<'source> PlotAdapter<'source, kind::PointInterval> {
    /// Construct a point-interval plot with supplied multi-level [`crate::data::IntervalBands`].
    pub fn levels(
        category: impl AxisInput,
        estimate: impl NumericInput,
        intervals: crate::data::IntervalBands,
    ) -> std::result::Result<Self, AdapterError> {
        Self::levels_input(None, category, estimate, intervals)
    }

    /// Construct a point-interval plot from `source` with supplied multi-level [`crate::data::IntervalBands`].
    pub fn levels_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        estimate: impl NumericInput,
        intervals: crate::data::IntervalBands,
    ) -> std::result::Result<Self, AdapterError> {
        Self::levels_input(context(source)?, category, estimate, intervals)
    }

    fn levels_input(
        source: Context<'source>,
        category: impl AxisInput,
        estimate: impl NumericInput,
        intervals: crate::data::IntervalBands,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |i, s| i.bind_axis(s, "category"))?;
        let len = category.slots();
        let estimate = capture.bind(estimate, 1, |i, s| i.bind_numeric(s, "estimate"))?;
        length("estimate", estimate.name(), len, estimate.slots())?;
        length("intervals", "intervals", len, intervals.len())?;
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::point_interval_levels(category, estimate, intervals),
            source,
            Some(len),
            reference,
        ))
    }

    /// Construct a point-interval plot from wide per-level lower/upper inputs.
    pub fn levels_columns<L: NumericInput, U: NumericInput>(
        category: impl AxisInput,
        estimate: impl NumericInput,
        levels: impl NumericInput,
        lowers: impl IntoIterator<Item = L>,
        uppers: impl IntoIterator<Item = U>,
    ) -> std::result::Result<Self, AdapterError> {
        Self::levels_columns_input(None, category, estimate, levels, lowers, uppers)
    }

    /// Construct a point-interval plot from `source` and wide per-level lower/upper columns.
    pub fn levels_columns_from_data<L: NumericInput, U: NumericInput>(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        estimate: impl NumericInput,
        levels: impl NumericInput,
        lowers: impl IntoIterator<Item = L>,
        uppers: impl IntoIterator<Item = U>,
    ) -> std::result::Result<Self, AdapterError> {
        Self::levels_columns_input(context(source)?, category, estimate, levels, lowers, uppers)
    }

    fn levels_columns_input<L: NumericInput, U: NumericInput>(
        source: Context<'source>,
        category: impl AxisInput,
        estimate: impl NumericInput,
        levels: impl NumericInput,
        lowers: impl IntoIterator<Item = L>,
        uppers: impl IntoIterator<Item = U>,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |i, s| i.bind_axis(s, "category"))?;
        let len = category.slots();
        let estimate = capture.bind(estimate, 1, |i, s| i.bind_numeric(s, "estimate"))?;
        length("estimate", estimate.name(), len, estimate.slots())?;
        let bands = interval_columns(&capture, levels, lowers, uppers)?;
        length("intervals", "intervals", len, bands.len())?;
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::point_interval_levels(category, estimate, bands),
            source,
            Some(len),
            reference,
        ))
    }

    /// Join a separate interval table on the raw category key and probability.
    #[expect(
        clippy::too_many_arguments,
        reason = "two independent tables with explicit center and bound roles"
    )]
    pub fn levels_long_from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        estimate: impl NumericInput,
        intervals_table: impl ArraySource,
        category_col: usize,
        level_col: usize,
        lower_col: usize,
        upper_col: usize,
    ) -> std::result::Result<Self, AdapterError> {
        let source = context(source)?;
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |i, s| i.bind_axis(s, "category"))?;
        let len = category.slots();
        let estimate = capture.bind(estimate, 1, |i, s| i.bind_numeric(s, "estimate"))?;
        length("estimate", estimate.name(), len, estimate.slots())?;
        let records = Capture::new(Some(&intervals_table));
        let bands = crate::data::IntervalBands::join_long_table(
            std::slice::from_ref(&category),
            vec![records.bind(category_col, 1, |i, s| i.bind_axis(s, "category"))?],
            records.bind(level_col, 1, |i, s| i.bind_numeric(s, "level"))?,
            records.bind(lower_col, 1, |i, s| i.bind_numeric(s, "lower"))?,
            records.bind(upper_col, 1, |i, s| i.bind_numeric(s, "upper"))?,
        )?;
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::point_interval_levels(category, estimate, bands),
            source,
            Some(len),
            reference,
        ))
    }
}

struct PairColumnRecord {
    origin: DataSourceInfo,
    source_column: usize,
    values: NumericValues,
}

enum MatrixAxisColumns {
    Source(Vec<usize>),
    Bound(Vec<(usize, Vec<Option<f64>>)>),
}

enum MatrixColumnValues {
    Source(std::vec::IntoIter<usize>),
    Bound(std::vec::IntoIter<(usize, Vec<Option<f64>>)>),
}

impl MatrixAxisColumns {
    fn len(&self) -> usize {
        match self {
            Self::Source(indices) => indices.len(),
            Self::Bound(columns) => columns.len(),
        }
    }

    fn into_values(self) -> MatrixColumnValues {
        match self {
            Self::Source(indices) => MatrixColumnValues::Source(indices.into_iter()),
            Self::Bound(columns) => MatrixColumnValues::Bound(columns.into_iter()),
        }
    }
}

impl Iterator for MatrixColumnValues {
    type Item = (usize, Option<Vec<Option<f64>>>);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Source(indices) => indices.next().map(|index| (index, None)),
            Self::Bound(columns) => columns.next().map(|(index, values)| (index, Some(values))),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Source(indices) => indices.size_hint(),
            Self::Bound(columns) => columns.size_hint(),
        }
    }
}

struct MatrixAxis {
    units: crate::unit_input::ColumnUnits,
    rows: usize,
    origin: DataSourceInfo,
    labels: Vec<String>,
    local: bool,
    columns: MatrixAxisColumns,
}

struct MatrixPairBuilder {
    local_counter: usize,
    keys: Vec<String>,
    aliases: Vec<(String, RawKey, String)>,
    records: HashMap<RawKey, PairColumnRecord>,
}

impl MatrixPairBuilder {
    fn new() -> Self {
        Self {
            local_counter: 0,
            keys: Vec::new(),
            aliases: Vec::new(),
            records: HashMap::new(),
        }
    }

    fn axis_values(
        &mut self,
        axis: MatrixAxis,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<(Vec<NumericValues>, DataSourceInfo)> {
        let MatrixAxis {
            units,
            rows,
            origin,
            labels,
            local,
            columns,
        } = axis;
        let width = columns.len();
        let layout = MatrixColumnLayout {
            origin: &origin,
            rows,
            width,
        };
        let mut values = Vec::with_capacity(width);
        let mut seen = matches!(columns, MatrixAxisColumns::Bound(_)).then(HashSet::new);
        for (column, ((source_column, bound), label)) in
            columns.into_values().zip(&labels).enumerate()
        {
            let (raw_key, field_label) = pair_field_key(&origin, column, label);
            if let Some(seen) = &mut seen {
                if !seen.insert(raw_key.clone()) {
                    return Err(binding(
                        "matrix variables",
                        format!("duplicate variable {raw_key:?}"),
                    ));
                }
            }
            if let Some(existing) = self.records.get(&raw_key) {
                if existing.source_column == source_column
                    && existing.origin.reference() == origin.reference()
                    && existing.origin.source_shape() == origin.source_shape()
                {
                    if !crate::unit_input::same_unit(
                        existing.values.get_unit(),
                        units.get(column).and_then(Option::as_ref),
                    ) {
                        return Err(binding(
                            "matrix variables",
                            format!("inconsistent source units for {raw_key:?}"),
                        ));
                    }
                    values.push(existing.values.clone());
                    continue;
                }
            }
            let data = if let Some(values) = bound {
                values
            } else {
                let source =
                    source.ok_or_else(|| binding("selected columns", "missing array source"))?;
                source.numeric_column(source_column, "selected columns")?
            };
            let token = if local {
                let token = format!("__lichtung_matrix_{}", self.local_counter);
                self.local_counter += 1;
                token
            } else {
                crate::source::identity(source, source_column, "matrix variables")?
            };
            let built =
                layout.values(column, token.clone(), data, (raw_key.clone(), field_label))?;
            let built =
                crate::unit_input::declare(built, units.get(column).and_then(Option::as_ref))?;
            values.push(built.clone());
            if !self.records.contains_key(&raw_key) {
                self.records.insert(
                    raw_key.clone(),
                    PairColumnRecord {
                        origin: origin.clone(),
                        source_column,
                        values: built,
                    },
                );
                self.keys.push(token.clone());
                if local {
                    self.aliases.push((token, raw_key, label.clone()));
                }
            }
        }
        Ok((values, origin))
    }
}

fn pair_field_key(origin: &DataSourceInfo, position: usize, fallback: &str) -> (RawKey, String) {
    origin.field(position).unwrap_or_else(|| {
        let index = origin
            .selected_indices()
            .map_or(position, |indices| indices[position]);
        (RawKey::Integer(index.into()), fallback.to_owned())
    })
}

fn normalize_direct_origin(origin: &mut DataSourceInfo, width: usize) {
    if origin.selector().is_none()
        && origin.selected_keys().is_none()
        && origin.selected_indices().is_none()
        && origin.selected_shape().len() == 2
    {
        let keys = (0..width)
            .map(|index| RawKey::Integer(index.into()))
            .collect::<Vec<_>>();
        *origin = DataSourceInfo::direct_fields(origin.selected_shape().to_vec(), Some(keys));
    }
}

fn matrix_labels(origin: &DataSourceInfo, indices: impl Iterator<Item = usize>) -> Vec<String> {
    origin.selected_names().map_or_else(
        || indices.map(crate::source::name).collect(),
        <[String]>::to_vec,
    )
}

struct MatrixColumnLayout<'a> {
    origin: &'a DataSourceInfo,
    rows: usize,
    width: usize,
}

impl MatrixColumnLayout<'_> {
    fn values(
        &self,
        column: usize,
        token: String,
        values: Vec<Option<f64>>,
        (raw_key, field_label): (RawKey, String),
    ) -> BindingResult<NumericValues> {
        Ok(NumericValues::nullable(token, values)
            .with_source_slots(
                self.origin.clone(),
                (0..self.rows)
                    .map(|row| row * self.width + column)
                    .collect(),
            )?
            .with_field_key(raw_key, field_label))
    }
}

fn matrix_axis(capture: &Capture<'_>, variables: impl ColumnsInput) -> BindingResult<MatrixAxis> {
    let local = variables.local_identities();
    let (resolved, mut origin, units) = capture.matrix_columns(variables)?;
    let (rows, indices, bound) = resolved;
    let (columns, labels) = if let Some(bound) = bound {
        normalize_direct_origin(&mut origin, bound.len());
        let labels = matrix_labels(&origin, bound.iter().map(|(index, _)| *index));
        (MatrixAxisColumns::Bound(bound), labels)
    } else {
        normalize_direct_origin(&mut origin, indices.len());
        let labels = matrix_labels(&origin, indices.iter().copied());
        (MatrixAxisColumns::Source(indices), labels)
    };
    Ok(MatrixAxis {
        units,
        rows,
        origin,
        labels,
        local,
        columns,
    })
}

impl<'source> PlotAdapter<'source, kind::Dotplot> {
    /// Construct a dotplot from supplied bin centers and exact integer counts.
    pub fn bins(
        centers: impl NumericInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        Self::bins_input(None, centers, counts)
    }

    /// Construct a dotplot from bin centers and exact integer counts selected from `source`.
    pub fn bins_from_data(
        source: impl ArraySource + 'source,
        centers: impl NumericInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        Self::bins_input(context(source)?, centers, counts)
    }

    fn bins_input(
        source: Context<'source>,
        centers: impl NumericInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let centers = capture.bind(centers, 1, |input, src| input.bind_numeric(src, "centers"))?;
        let counts = capture.bind(counts, 1, super::weights::WeightInput::frequency)?;
        length("counts", counts.name(), centers.len(), counts.len())?;
        let len = counts.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::dotplot_bins(centers, counts),
            source,
            Some(len),
            reference,
        ))
    }

    /// Construct a dotplot from supplied monotonic edges (`b + 1`) and exact integer counts (`b`).
    pub fn bin_edges(
        edges: impl NumericInput,
        counts: impl super::weights::WeightInput,
    ) -> BindingResult<Self> {
        let edges = edges.bind_numeric(None, "edges")?;
        let counts = counts.frequency(None)?;
        let len = counts.len();
        Ok(Self::bound(
            Plot::dotplot_bin_edges(edges, counts),
            None,
            Some(len),
            None,
        ))
    }

    /// Construct an equal-probability quantile dotplot from supplied probabilities and values.
    pub fn quantile_dots(
        probabilities: impl NumericInput,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        Self::quantiles_input(None, probabilities, values)
    }

    /// Construct an equal-probability quantile dotplot from columns of `source`.
    pub fn quantiles_from_data(
        source: impl ArraySource + 'source,
        probabilities: impl NumericInput,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        Self::quantiles_input(context(source)?, probabilities, values)
    }

    fn quantiles_input(
        source: Context<'source>,
        probabilities: impl NumericInput,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let probabilities = capture.bind(probabilities, 1, |input, src| {
            input.bind_numeric(src, "quantile_probabilities")
        })?;
        let values = capture.bind(values, 1, |input, src| {
            input.bind_numeric(src, "quantile_values")
        })?;
        length(
            "quantile_values",
            values.name(),
            probabilities.len(),
            values.len(),
        )?;
        let len = values.len();
        let reference = capture.reference();
        Ok(Self::bound(
            Plot::dotplot_quantiles(probabilities, values)?,
            source,
            Some(len),
            reference,
        ))
    }
}

impl<'source> PlotAdapter<'source, kind::Matrix> {
    /// Use direct matrix columns as variables and rows as observations.
    pub fn new(variables: impl ColumnsInput) -> std::result::Result<Self, AdapterError> {
        Self::matrix_input(None, variables)
    }
    /// Select ordered logical columns, or `..` for every column.
    pub fn from_data(
        source: impl ArraySource + 'source,
        columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::matrix_input(context(source)?, columns)
    }
    /// Explicit numeric discovery on a homogeneous source uses all columns.
    pub fn numeric_from_data(
        source: impl ArraySource + 'source,
    ) -> std::result::Result<Self, AdapterError> {
        Self::from_data(source, crate::input::NumericColumns)
    }
    /// Bind ordered logical X and Y selections as a rectangular scatter matrix.
    /// Each axis must be nonempty and unique; a key shared across axes reuses the
    /// same captured native values.
    pub fn pairs_from_data(
        source: impl ArraySource + 'source,
        x_columns: impl ColumnsInput,
        y_columns: impl ColumnsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::matrix_pairs_input(context(source)?, x_columns, y_columns)
    }
    fn finish_matrix(
        mut adapter: Self,
        keys: Vec<String>,
        aliases: Vec<(String, RawKey, String)>,
    ) -> Self {
        adapter.bindings.matrix_keys = Some(keys);
        if !aliases.is_empty() {
            let mut policy = adapter.bindings.labels.clone();
            for (raw, key, display) in aliases {
                policy = policy.capture_alias(raw, Some(key), display);
            }
            adapter = adapter.labels(policy);
        }
        adapter
    }
    fn matrix_pairs_input(
        source: Context<'source>,
        x_columns: impl ColumnsInput,
        y_columns: impl ColumnsInput,
    ) -> BindingResult<Self> {
        let (x_axis, y_axis, reference) = {
            let capture = Capture::new(source.as_deref());
            let x_axis = matrix_axis(&capture, x_columns)?;
            let y_axis = matrix_axis(&capture, y_columns)?;
            (x_axis, y_axis, capture.reference())
        };
        length("matrix", "rows", x_axis.rows, y_axis.rows)?;
        let rows = x_axis.rows;
        let mut builder = MatrixPairBuilder::new();
        let (x_values, x_origin) = builder.axis_values(x_axis, source.as_deref())?;
        let (y_values, y_origin) = builder.axis_values(y_axis, source.as_deref())?;
        let plot = Plot::captured_matrix_pairs(x_values, y_values, [x_origin, y_origin])?;
        let adapter = Self::bound(plot, source, Some(rows), reference);
        Ok(Self::finish_matrix(adapter, builder.keys, builder.aliases))
    }
    fn matrix_input(source: Context<'source>, variables: impl ColumnsInput) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let axis = matrix_axis(&capture, variables)?;
        let reference = capture.reference();
        let MatrixAxis {
            units,
            rows,
            origin,
            labels,
            local,
            columns,
        } = axis;
        let width = columns.len();
        let layout = MatrixColumnLayout {
            origin: &origin,
            rows,
            width,
        };
        let mut values = Vec::with_capacity(width);
        let mut keys = Vec::with_capacity(width);
        let mut aliases = Vec::new();
        for (column, ((source_column, bound), label)) in
            columns.into_values().zip(&labels).enumerate()
        {
            let (raw_key, field_label) = pair_field_key(&origin, column, label);
            let token = if local {
                format!("__lichtung_matrix_{source_column}")
            } else {
                crate::source::identity(source.as_deref(), source_column, "matrix variables")?
            };
            let data = if let Some(values) = bound {
                values
            } else {
                let source = source
                    .as_deref()
                    .ok_or_else(|| binding("selected columns", "missing array source"))?;
                source.numeric_column(source_column, "selected columns")?
            };
            let built =
                layout.values(column, token.clone(), data, (raw_key.clone(), field_label))?;
            let built =
                crate::unit_input::declare(built, units.get(column).and_then(Option::as_ref))?;
            values.push(built);
            keys.push(token.clone());
            if local {
                aliases.push((token, raw_key, label.clone()));
            }
        }
        let adapter = Self::bound(Plot::matrix(values), source, Some(rows), reference);
        Ok(Self::finish_matrix(adapter, keys, aliases))
    }
}

fn set_vectors<K: Into<RawKey>, V: NumericInput>(
    sets: impl IntoIterator<Item = (K, V)>,
    role: &'static str,
) -> BindingResult<Vec<(RawKey, NumericValues)>> {
    sets.into_iter()
        .map(|(key, values)| Ok((key.into(), values.bind_numeric(None, role)?)))
        .collect()
}

fn set_fields<K: Into<RawKey>, V: NumericInput, S: ArraySource>(
    sets: impl IntoIterator<Item = (K, S, V)>,
    role: &'static str,
) -> BindingResult<Vec<(RawKey, NumericValues)>> {
    let mut parts = Vec::new();
    for (key, data, values) in sets {
        let data = context(data)?;
        let capture = Capture::new(data.as_deref());
        let values = capture.bind(values, 1, |input, source| input.bind_numeric(source, role))?;
        parts.push((key.into(), values));
    }
    Ok(parts)
}

macro_rules! independent_samples {
    ($kind:ident, $build:expr) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Bind independent one-dimensional samples by their original keys.
            pub fn sample_sets<K: Into<RawKey>, V: NumericInput>(
                sets: impl IntoIterator<Item = (K, V)>,
            ) -> BindingResult<Self> {
                Self::sample_parts(set_vectors(sets, "values")?)
            }

            /// Resolve each sample vector against its own source.
            pub fn sample_sets_from_data<K: Into<RawKey>, V: NumericInput, S: ArraySource>(
                sets: impl IntoIterator<Item = (K, S, V)>,
            ) -> BindingResult<Self> {
                Self::sample_parts(set_fields(sets, "values")?)
            }

            fn sample_parts(parts: Vec<(RawKey, NumericValues)>) -> BindingResult<Self> {
                let n = parts.iter().map(|(_, v)| v.len()).sum();
                let plot = ($build)(parts)?;
                Ok(Self::bound(plot, None, Some(n), None))
            }
        }
    };
}
independent_samples!(Boxplot, Plot::boxplot_sample_sets);
independent_samples!(Violin, Plot::violin_sample_sets);
independent_samples!(Histogram, |parts| HistogramInput::sample_sets(parts)
    .map(Plot::histogram));

impl PlotAdapter<'_, kind::Histogram> {
    /// Bind mass vectors by sample-set key.
    pub fn sample_weights<K: Into<RawKey>, V: NumericInput>(
        mut self,
        sets: impl IntoIterator<Item = (K, V)>,
    ) -> BindingResult<Self> {
        self.plot = self.plot.sample_weights(set_vectors(sets, "weights")?)?;
        Ok(self)
    }
    /// Resolve each group's mass vector against its own source.
    pub fn sample_weights_from_data<K: Into<RawKey>, V: NumericInput, S: ArraySource>(
        mut self,
        sets: impl IntoIterator<Item = (K, S, V)>,
    ) -> BindingResult<Self> {
        self.plot = self.plot.sample_weights(set_fields(sets, "weights")?)?;
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::LinePath, kind::LinePath> {
    /// Bind independent coordinate pairs in declared series order.
    pub fn series<K: Into<RawKey>, X: AxisInput, Y: AxisInput>(
        series: impl IntoIterator<Item = (K, X, Y)>,
    ) -> BindingResult<Self> {
        let parts = series
            .into_iter()
            .map(|(key, x, y)| Ok((key.into(), x.bind_axis(None, "x")?, y.bind_axis(None, "y")?)))
            .collect::<BindingResult<Vec<_>>>()?;
        Self::path_parts(parts)
    }
    /// Resolve each x/y pair against its own source and retain the original fields.
    pub fn series_from_data<K: Into<RawKey>, X: AxisInput, Y: AxisInput, S: ArraySource>(
        series: impl IntoIterator<Item = (K, S, X, Y)>,
    ) -> BindingResult<Self> {
        let mut parts = Vec::new();
        for (key, data, x, y) in series {
            let data = context(data)?;
            let capture = Capture::new(data.as_deref());
            let x = capture.bind(x, 1, |input, source| input.bind_axis(source, "x"))?;
            let y = capture.bind(y, 1, |input, source| input.bind_axis(source, "y"))?;
            parts.push((key.into(), x, y));
        }
        Self::path_parts(parts)
    }
    fn path_parts(parts: Vec<(RawKey, AxisValues, AxisValues)>) -> BindingResult<Self> {
        let n = parts.iter().map(|(_, x, _)| x.len()).sum();
        Ok(Self::bound(
            Plot::line_path_series(parts)?,
            None,
            Some(n),
            None,
        ))
    }

    /// Construct a 2D parametric curve without an array data source.
    #[must_use]
    pub fn function<M>(
        parameter: impl Into<crate::stats::CurveDomain>,
        function: impl crate::stats::IntoParametricFunction<M>,
    ) -> Self {
        Self::bound(
            Plot::line_path_function(parameter, function),
            None,
            None,
            None,
        )
    }

    /// Construct a 2D parametric curve evaluated at explicit ndarray/native parameter nodes.
    pub fn function_nodes<M>(
        nodes: impl NumericInput,
        function: impl crate::stats::IntoParametricFunction<M>,
    ) -> BindingResult<Self> {
        let capture = Capture::new(None);
        let nodes = capture.bind(nodes, 1, |i, s| i.bind_numeric(s, "nodes"))?;
        Ok(Self::bound(
            Plot::line_path_function(crate::stats::CurveDomain::nodes(nodes), function),
            None,
            None,
            None,
        ))
    }

    /// Construct a 2D parametric curve evaluated at a parameter column selected from `source`.
    pub fn function_nodes_from_data<M>(
        source: impl ArraySource,
        nodes: impl NumericInput,
        function: impl crate::stats::IntoParametricFunction<M>,
    ) -> BindingResult<Self> {
        let data = context(source)?;
        let capture = Capture::new(data.as_deref());
        let nodes = capture.bind(nodes, 1, |i, s| i.bind_numeric(s, "nodes"))?;
        Ok(Self::bound(
            Plot::line_path_function(crate::stats::CurveDomain::nodes(nodes), function),
            None,
            None,
            None,
        ))
    }
}

impl PlotAdapter<'_, kind::Eventplot> {
    /// Bind independent ragged event lanes in declared order, preserving empty lanes and original keys.
    pub fn sets<K: Into<RawKey>, T: AxisInput>(
        sets: impl IntoIterator<Item = (K, T)>,
    ) -> BindingResult<Self> {
        let parts = sets
            .into_iter()
            .map(|(key, times)| Ok((key.into(), times.bind_axis(None, "time")?)))
            .collect::<BindingResult<Vec<_>>>()?;
        Self::event_parts(parts)
    }

    /// Resolve each event lane against its own source, preserving empty lanes and original keys.
    pub fn sets_from_data<K: Into<RawKey>, T: AxisInput, S: ArraySource>(
        sets: impl IntoIterator<Item = (K, S, T)>,
    ) -> BindingResult<Self> {
        let mut parts = Vec::new();
        for (key, data, times) in sets {
            let data = context(data)?;
            let capture = Capture::new(data.as_deref());
            let times = capture.bind(times, 1, |input, source| input.bind_axis(source, "time"))?;
            parts.push((key.into(), times));
        }
        Self::event_parts(parts)
    }

    fn event_parts(parts: Vec<(RawKey, AxisValues)>) -> BindingResult<Self> {
        let n = parts.iter().map(|(_, t)| t.len()).sum();
        Ok(Self::bound(
            Plot::eventplot_sets(parts)?,
            None,
            Some(n),
            None,
        ))
    }
}

impl PlotAdapter<'_, kind::Stackplot, kind::Stackplot> {
    /// Bind independent quantitative vectors in declared series order.
    pub fn series<K: Into<RawKey>, X: AxisInput, V: NumericInput>(
        series: impl IntoIterator<Item = (K, X, V)>,
    ) -> BindingResult<Self> {
        let parts = series
            .into_iter()
            .map(|(key, x, v)| {
                Ok((
                    key.into(),
                    x.bind_axis(None, "x")?,
                    v.bind_numeric(None, "value")?,
                ))
            })
            .collect::<BindingResult<Vec<_>>>()?;
        Self::stack_parts(parts)
    }
    /// Resolve each x/value pair against its own source and retain the original fields.
    pub fn series_from_data<K: Into<RawKey>, X: AxisInput, V: NumericInput, S: ArraySource>(
        series: impl IntoIterator<Item = (K, S, X, V)>,
    ) -> BindingResult<Self> {
        let mut parts = Vec::new();
        for (key, data, x, v) in series {
            let data = context(data)?;
            let capture = Capture::new(data.as_deref());
            let x = capture.bind(x, 1, |input, source| input.bind_axis(source, "x"))?;
            let v = capture.bind(v, 1, |input, source| input.bind_numeric(source, "value"))?;
            parts.push((key.into(), x, v));
        }
        Self::stack_parts(parts)
    }
    fn stack_parts(parts: Vec<(RawKey, AxisValues, NumericValues)>) -> BindingResult<Self> {
        let n = parts.iter().map(|(_, x, _)| x.len()).sum();
        Ok(Self::bound(
            Plot::stackplot_series(parts)?,
            None,
            Some(n),
            None,
        ))
    }
    /// Bind one thickness row per series and one column per shared abscissa.
    pub fn matrix<K: Into<RawKey>>(
        x: impl AxisInput,
        keys: impl IntoIterator<Item = K>,
        thickness: impl ArraySource,
    ) -> BindingResult<Self> {
        thickness.validate()?;
        let (rows, n) = thickness.shape();
        let columns = (0..n)
            .map(|i| thickness.numeric_column(i, "thickness"))
            .collect::<BindingResult<Vec<_>>>()?;
        let values = NumericValues::nullable(
            "thickness",
            (0..rows).flat_map(|i| columns.iter().map(move |col| col[i])),
        )
        .with_source(DataSourceInfo::direct(vec![rows, n]))?;
        let values = if let Some(units) = thickness.unit_map() {
            values.with_column_units((0..n).map(|i| units.get(&i).cloned()).collect())?
        } else {
            values
        };
        let size = values.len();
        let plot = Plot::captured_stackplot_matrix(x.bind_axis(None, "x")?, keys, values, false)?;
        Ok(Self::bound(plot, None, Some(size), None))
    }
}

impl<'source> PlotAdapter<'source, kind::Errorbar> {
    /// Construct a two-dimensional errorbar plot with reusable horizontal, vertical, or dual-axis
    /// error arms.
    pub fn new(
        x: impl AxisInput,
        y: impl AxisInput,
        arms: impl crate::binding::ErrorArmsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(None, x, y, arms)
    }

    /// Construct a two-dimensional errorbar plot bound to `source`.
    pub fn from_data(
        source: impl ArraySource + 'source,
        x: impl AxisInput,
        y: impl AxisInput,
        arms: impl crate::binding::ErrorArmsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(context(source)?, x, y, arms)
    }

    /// Construct a horizontal-arm errorbar plot.
    pub fn horizontal(
        x: impl AxisInput,
        y: impl AxisInput,
        x_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(
            None,
            x,
            y,
            crate::binding::ErrorArmsSpec::horizontal(x_error),
        )
    }

    /// Construct a horizontal-arm errorbar plot bound to `source`.
    pub fn horizontal_from_data(
        source: impl ArraySource + 'source,
        x: impl AxisInput,
        y: impl AxisInput,
        x_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(
            context(source)?,
            x,
            y,
            crate::binding::ErrorArmsSpec::horizontal(x_error),
        )
    }

    /// Construct a vertical-arm errorbar plot.
    pub fn vertical(
        x: impl AxisInput,
        y: impl AxisInput,
        y_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(None, x, y, crate::binding::ErrorArmsSpec::vertical(y_error))
    }

    /// Construct a vertical-arm errorbar plot bound to `source`.
    pub fn vertical_from_data(
        source: impl ArraySource + 'source,
        x: impl AxisInput,
        y: impl AxisInput,
        y_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(
            context(source)?,
            x,
            y,
            crate::binding::ErrorArmsSpec::vertical(y_error),
        )
    }

    /// Construct a dual-axis errorbar plot.
    pub fn both(
        x: impl AxisInput,
        y: impl AxisInput,
        x_error: impl crate::binding::RangeErrorsInput,
        y_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(
            None,
            x,
            y,
            crate::binding::ErrorArmsSpec::both(x_error, y_error),
        )
    }

    /// Construct a dual-axis errorbar plot bound to `source`.
    pub fn both_from_data(
        source: impl ArraySource + 'source,
        x: impl AxisInput,
        y: impl AxisInput,
        x_error: impl crate::binding::RangeErrorsInput,
        y_error: impl crate::binding::RangeErrorsInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::errorbar_input(
            context(source)?,
            x,
            y,
            crate::binding::ErrorArmsSpec::both(x_error, y_error),
        )
    }

    fn errorbar_input(
        source: Context<'source>,
        x: impl AxisInput,
        y: impl AxisInput,
        arms: impl crate::binding::ErrorArmsInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let x = capture.bind(x, 1, |i, s| i.bind_axis(s, "x"))?;
        let len = x.slots();
        let y = capture.bind(y, 1, |i, s| i.bind_axis(s, "y"))?;
        length("y", y.name(), len, y.slots())?;
        let reference = capture.reference();
        let arms = arms.bind_error_arms(source.as_deref(), reference.as_ref(), len)?;
        Ok(Self::bound(
            Plot::errorbar(x, y, arms),
            source,
            Some(len),
            reference,
        ))
    }
}

macro_rules! set_constructors {
    ($family:ident,$constructor:ident) => {
        impl<'source> PlotAdapter<'source, kind::$family> {
            /// Construct a set diagram from an already-validated [`crate::data::SetMembership`].
            pub fn new(membership: crate::data::SetMembership) -> BindingResult<Self> {
                let len = membership
                    .observation_count()
                    .or_else(|| membership.entry_count());
                Ok(Self::bound(Plot::$constructor(membership), None, len, None))
            }

            /// Construct an indicator-mode set diagram from ordered set keys and a 2D `[n, k]` boolean ndarray view.
            pub fn indicators<K>(
                set_keys: impl IntoIterator<Item = K>,
                flags: ndarray::ArrayView2<'_, bool>,
            ) -> BindingResult<Self>
            where
                K: Into<RawKey>,
            {
                let keys: Vec<RawKey> = set_keys.into_iter().map(Into::into).collect();
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let shape = [flags.nrows(), flags.ncols()];
                let flat: Vec<bool> = flags.iter().copied().collect();
                let array = crate::data::NdArray::new(shape, flat)?;
                let membership = crate::data::SetMembership::indicators(set_keys, array)?;
                Self::new(membership)
            }

            /// Construct an indicator-mode set diagram from ordered set keys and a nullable 2D `[n, k]` boolean ndarray view.
            pub fn indicators_nullable<K>(
                set_keys: impl IntoIterator<Item = K>,
                flags: ndarray::ArrayView2<'_, Option<bool>>,
            ) -> BindingResult<Self>
            where
                K: Into<RawKey>,
            {
                let keys: Vec<RawKey> = set_keys.into_iter().map(Into::into).collect();
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let shape = [flags.nrows(), flags.ncols()];
                let flat: Vec<Option<bool>> = flags.iter().copied().collect();
                let array = crate::data::NdArray::nullable(shape, flat)?;
                let membership = crate::data::SetMembership::indicators(set_keys, array)?;
                Self::new(membership)
            }

            /// Construct an indicator-mode set diagram by selecting boolean columns from an ndarray source.
            pub fn indicators_from_data<K, B>(
                source: impl ArraySource + 'source,
                set_keys: impl IntoIterator<Item = K>,
                columns: impl IntoIterator<Item = B>,
            ) -> BindingResult<Self>
            where
                K: Into<RawKey>,
                B: crate::binding::BooleanInput,
            {
                let source = context(source)?;
                let capture = Capture::new(source.as_deref());
                let keys: Vec<RawKey> = set_keys.into_iter().map(Into::into).collect();
                let mut bound_cols = Vec::new();
                for col in columns {
                    let values = capture.bind(col, 1, |input, s| input.bind_boolean(s, "sets"))?;
                    bound_cols.push(values);
                }
                let len = bound_cols.first().map(crate::BooleanValues::len);
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let membership =
                    crate::data::SetMembership::from_indicator_columns(set_keys, bound_cols)?;
                let reference = capture.reference();
                Ok(Self::bound(
                    Plot::$constructor(membership),
                    source,
                    len,
                    reference,
                ))
            }

            /// Construct a set diagram from supplied exact integer intersection counts.
            pub fn counts<K, I, S, V>(
                set_keys: impl IntoIterator<Item = K>,
                entries: I,
                count_mode: crate::data::CountMode,
            ) -> BindingResult<Self>
            where
                K: Into<RawKey>,
                I: IntoIterator<Item = (S, V)>,
                S: IntoIterator<Item = RawKey>,
                V: Into<crate::data::ExactInteger>,
            {
                let keys: Vec<RawKey> = set_keys.into_iter().map(Into::into).collect();
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let membership = crate::data::SetMembership::counts(set_keys, entries, count_mode)?;
                Self::new(membership)
            }

            /// Construct a set diagram from supplied nonnegative intersection masses.
            pub fn mass<K, I, S>(
                set_keys: impl IntoIterator<Item = K>,
                entries: I,
                count_mode: crate::data::CountMode,
            ) -> BindingResult<Self>
            where
                K: Into<RawKey>,
                I: IntoIterator<Item = (S, f64)>,
                S: IntoIterator<Item = RawKey>,
            {
                let keys: Vec<RawKey> = set_keys.into_iter().map(Into::into).collect();
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let membership = crate::data::SetMembership::mass(set_keys, entries, count_mode)?;
                Self::new(membership)
            }
        }
    };
}
set_constructors!(Upset, upset);
set_constructors!(Euler, euler);
impl<'source> PlotAdapter<'source, kind::PartialDependence> {
    /// Supply ordered ICE columns or a direct matrix.
    pub fn individual(
        grid: impl AxisInput,
        ice: impl ColumnsInput,
        ids: impl AxisInput,
    ) -> BindingResult<Self> {
        Self::ice_input(None, ids, ice, grid)
    }
    /// Bind row identities and explicit ICE columns, in grid order.
    pub fn individual_from_data(
        source: impl ArraySource + 'source,
        ids: impl AxisInput,
        columns: impl ColumnsInput,
        grid: impl AxisInput,
    ) -> BindingResult<Self> {
        Self::ice_input(context(source)?, ids, columns, grid)
    }
    fn ice_input(
        source: Context<'source>,
        ids: impl AxisInput,
        columns: impl ColumnsInput,
        grid: impl AxisInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let ids = capture.bind(ids, 1, |i, s| i.bind_key_axis(s, "individual_ids", true))?;
        let grid = capture.bind(grid, 1, |i, s| i.bind_axis(s, "grid"))?;
        let axis = matrix_axis(&capture, columns)?;
        let (columns, _) = MatrixPairBuilder::new().axis_values(axis, source.as_deref())?;
        let reference = capture.reference();
        let n = grid.len();
        let input = crate::plots::DependenceInput::individual_columns(grid, columns, ids)?;
        Ok(Self::bound(
            Plot::partial_dependence(input),
            source,
            Some(n),
            reference,
        ))
    }
    /// Bind a supplied mean and grid without individual records.
    pub fn average_from_data(
        source: impl ArraySource + 'source,
        grid: impl AxisInput,
        mean: impl NumericInput,
    ) -> BindingResult<Self> {
        Self::mean_input(context(source)?, grid, mean)
    }
    /// Direct population-only response.
    pub fn average(grid: impl AxisInput, mean: impl NumericInput) -> BindingResult<Self> {
        Self::mean_input(None, grid, mean)
    }
    fn mean_input(
        source: Context<'source>,
        grid: impl AxisInput,
        mean: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let grid = capture.bind(grid, 1, |i, s| i.bind_axis(s, "grid"))?;
        let values = capture.bind(mean, 1, |i, s| i.bind_numeric(s, "average"))?;
        let reference = capture.reference();
        let n = grid.len();
        let input = crate::plots::DependenceInput::average(grid, values)?;
        Ok(Self::bound(
            Plot::partial_dependence(input),
            source,
            Some(n),
            reference,
        ))
    }
    /// Attach a separate supplied response to an individual plot.
    pub fn with_average(mut self, values: impl NumericInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(values, 1, |i, s| i.bind_numeric(s, "average"))?;
        self.plot = self.plot.average(values)?;
        Ok(self)
    }
    /// Attach a population response from a separate table.
    pub fn with_average_from_data(
        mut self,
        source: impl ArraySource,
        values: impl NumericInput,
    ) -> BindingResult<Self> {
        let source = context(source)?;
        let values =
            Capture::new(source.as_deref()).bind(values, 1, |i, s| i.bind_numeric(s, "average"))?;
        self.plot = self.plot.average(values)?;
        Ok(self)
    }
    /// Attach observed feature values from a separate table.
    pub fn rug_values_from_data(
        mut self,
        source: impl ArraySource,
        values: impl AxisInput,
    ) -> BindingResult<Self> {
        let source = context(source)?;
        let values =
            Capture::new(source.as_deref()).bind(values, 1, |i, s| i.bind_axis(s, "rug_values"))?;
        self.plot = self.plot.rug_values(values);
        Ok(self)
    }
    /// Attach independent feature samples.
    pub fn rug_values(mut self, values: impl AxisInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(values, 1, |i, s| i.bind_axis(s, "rug_values"))?;
        self.plot = self.plot.rug_values(values);
        Ok(self)
    }
    /// Bind raw nonnegative individual masses.
    pub fn weights(mut self, values: impl NumericInput) -> BindingResult<Self> {
        let values = self
            .capture()
            .bind(values, 1, |i, s| i.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(values)?;
        Ok(self)
    }
    /// Set the native `centered` option.
    pub fn centered(mut self, value: bool) -> BindingResult<Self> {
        self.plot = self.plot.centered(value)?;
        Ok(self)
    }
    /// Set the native `average_from_individual` option.
    pub fn average_from_individual(mut self, value: bool) -> BindingResult<Self> {
        self.plot = self.plot.average_from_individual(value)?;
        Ok(self)
    }
    /// Set the native `display_mode` option.
    #[must_use]
    pub fn display_mode(mut self, value: crate::plots::DependenceDisplay) -> Self {
        self.plot = self.plot.display_mode(value);
        self
    }
    /// Set the native `omit_null` option.
    #[must_use]
    pub fn omit_null(mut self, value: bool) -> Self {
        self.plot = self.plot.omit_null(value);
        self
    }
    /// Set the native `reference` option.
    pub fn reference(mut self, value: usize) -> BindingResult<Self> {
        self.plot = self.plot.reference(value)?;
        Ok(self)
    }
    /// Set the native `rug_quantiles` option.
    pub fn rug_quantiles(mut self, value: impl IntoIterator<Item = f64>) -> BindingResult<Self> {
        self.plot = self.plot.rug_quantiles(value)?;
        Ok(self)
    }
    /// Set the native `average_name` option.
    #[must_use]
    pub fn average_name(mut self, value: impl Into<String>) -> Self {
        self.plot = self.plot.average_name(value);
        self
    }
    /// Set the native `individual_name` option.
    #[must_use]
    pub fn individual_name(mut self, value: impl Into<String>) -> Self {
        self.plot = self.plot.individual_name(value);
        self
    }
}
