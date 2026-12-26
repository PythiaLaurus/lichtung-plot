//! Compile-time exact-kind dispatch; no erased scientific owner or runtime DSL.

// The body is type-checked independently for each exact Config<K>.
macro_rules! call_configs {
    ([$($kind:ident),+] $native:expr, $config:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind($config) => $body),+
        }
    };
}

macro_rules! map_configs {
    ([$($kind:ident),+] $native:expr, $config:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind($config) => NativePlot::$kind($body)),+
        }
    };
}

macro_rules! map_all {
    ([$($kind:ident),+] $native:expr, $plot:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind(config) =>
                NativePlot::$kind(config.map_native(|$plot| $body))),+
        }
    };
}

macro_rules! try_map_all {
    ([$($kind:ident),+] $native:expr, $plot:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind(mut config) => {
                let $plot = config.native;
                config.native = $body.map_err(crate::native_error)?;
                Ok(NativePlot::$kind(config))
            }),+
        }
    };
}

macro_rules! map_kinds {
    ($native:expr, [$($kind:ident),+], $plot:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind(config) =>
                Ok(NativePlot::$kind(config.map_native(|$plot| $body)))),+,
            _ => Err(pyo3::exceptions::PyTypeError::new_err(
                "this exact plot family does not support that operation",
            )),
        }
    };
}

macro_rules! try_map_kinds {
    ($native:expr, [$($kind:ident),+], $plot:ident => $body:expr) => {
        match $native {
            $(NativePlot::$kind(mut config) => {
                let $plot = config.native;
                config.native = $body.map_err(crate::native_error)?;
                Ok(NativePlot::$kind(config))
            }),+,
            _ => Err(pyo3::exceptions::PyTypeError::new_err(
                "this exact plot family does not support that operation",
            )),
        }
    };
}

// Use the same sealed families for primary axis reads and edits.
macro_rules! numeric_kinds {
    (NumericX, $consumer:ident, $native:expr, $($args:tt)*) => {
        $consumer!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Stairs,
            Trajectory, LinePath, Stem, Coefficient, Forest, Dumbbell, HorizontalBar,
            StackedHorizontalBar, Regression, Marginal, MappedMarginal, Beeswarm, Waterfall, Drawing,
            Bar, StackedBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud], $($args)*)
    };
    (NumericY, $consumer:ident, $native:expr, $($args:tt)*) => {
        $consumer!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, Errorbar, Line, SummaryLine, Step, Stairs, Trajectory,
            LinePath, Stem, Interaction, Bar, StackedBar, Boxplot, Boxenplot, Violin, Raincloud,
            Regression, Marginal, MappedMarginal, Drawing, HorizontalBar, StackedHorizontalBar,
            PointInterval, Dumbbell, Beeswarm, Ridgeline], $($args)*)
    };
}

macro_rules! position_kinds {
    ($consumer:ident, $native:expr, $($args:tt)*) => {
        $consumer!($native, [Bar, HorizontalBar, StackedBar, StackedHorizontalBar,
            Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Beeswarm, Strip, PointInterval, Dumbbell], $($args)*)
    };
}

macro_rules! read_generation {
    ($native:expr, [$($kind:ident),+], $getter:ident) => {
        match $native {
            $(NativePlot::$kind(config) => Some(config.native.$getter())),+,
            _ => None,
        }
    };
}

macro_rules! facet_kinds {
    ($consumer:ident, $native:expr, $($args:tt)*) => {
        $consumer!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar, Line, SummaryLine, Step,
            Trajectory, LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell,
            Heatmap, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot,
            Violin, Ridgeline, Raincloud, Regression, Beeswarm, Waterfall, Drawing], $($args)*)
    };
}

macro_rules! continuous_color {
    ($consumer:ident, $native:expr, $($args:tt)*) => {
        $consumer!($native, [Heatmap, ConfusionMatrix, Beeswarm, Scatter, Strip, Drawing], $($args)*)
    };
}

macro_rules! read_text {
    (All, $native:expr, $getter:ident) => {
        Ok(all_families!(call_configs, $native, config => config.native.$getter().map(Into::into)))
    };
    (ContinuousColor, $native:expr, $getter:ident) => {
        continuous_color!(read_text, $native, $getter)
    };
    ($kind:ident, $native:expr, $getter:ident) => {
        read_text!($native, [$kind], $getter)
    };
    ($native:expr, [$($kind:ident),+], $getter:ident) => {
        match $native {
            $(NativePlot::$kind(config) => Ok(config.native.$getter().map(Into::into))),+,
            _ => Err(pyo3::exceptions::PyTypeError::new_err(
                "this exact plot family does not support that text declaration",
            )),
        }
    };
}

// Compile-time exact-family routing for capabilities Table does not implement.
macro_rules! map_non_table {
    ([$($kind:ident),+] $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [$($kind),+], $plot => $body)
    };
}

// These are the sealed sets in core kind.rs, not inferred visual similarities.
macro_rules! map_capability {
    (All, $native:expr, $plot:ident => $body:expr) => {
        Ok(all_families!(map_all, $native, $plot => $body))
    };
    (NumericX, $native:expr, $plot:ident => $body:expr) => {
        numeric_kinds!(NumericX, map_kinds, $native, $plot => $body)
    };
    (NumericY, $native:expr, $plot:ident => $body:expr) => {
        numeric_kinds!(NumericY, map_kinds, $native, $plot => $body)
    };
    (CategoricalX, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Rugplot, Eventplot, Area, Ribbon, FillBetween, Errorbar, Step, SummaryLine, Trajectory, Stem, Strip, Interaction, Heatmap, ConfusionMatrix, Bar, StackedBar,
            Boxplot, Boxenplot, Violin, Raincloud, Drawing], $plot => $body)
    };
    (CategoricalY, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Rugplot, Eventplot, Area, Ribbon, FillBetween, Timeline, Errorbar, Stem, Strip, PointInterval, Coefficient, Forest, Dumbbell, Heatmap, ConfusionMatrix,
            HorizontalBar, StackedHorizontalBar, Beeswarm, Ridgeline, Waterfall, Drawing], $plot => $body)
    };
    (ContinuousColor, $native:expr, $plot:ident => $body:expr) => {
        continuous_color!(map_kinds, $native, $plot => $body)
    };
    (Facet, $native:expr, $plot:ident => $body:expr) => {
        facet_kinds!(map_kinds, $native, $plot => $body)
    };
    (EstimateDetailText, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [PointInterval, Coefficient, Forest], $plot => $body)
    };
    (SignificanceStyle, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Bar, HorizontalBar, StackedBar, StackedHorizontalBar,
            Boxplot, Boxenplot, Violin, Raincloud, Coefficient], $plot => $body)
    };
    (CategoryOrder, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [PointInterval, Bar, HorizontalBar, StackedBar,
            StackedHorizontalBar], $plot => $body)
    };
    (ZeroLine, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Stem, PointInterval, HorizontalBar, StackedHorizontalBar,
            Beeswarm], $plot => $body)
    };
    (Markers, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Line, SummaryLine, Step, LinePath, Interaction], $plot => $body)
    };
    (MatrixFamily, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Matrix, MappedMatrix], $plot => $body)
    };
    (PointOutline, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Scatter, Strip, Density, Dotplot, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Trajectory,
            LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell, Boxplot, Boxenplot, Violin,
            Raincloud, Regression, Marginal, MappedMarginal, Matrix, MappedMatrix, Beeswarm, Drawing], $plot => $body)
    };
    (CategoricalScale, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Scatter, Strip, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Stackplot, Area, Ribbon, FillBetween, Bar,
            HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Interaction,
            Violin, Ridgeline, Raincloud, Marginal, MappedMarginal, Matrix, MappedMatrix, Waterfall, Drawing], $plot => $body)
    };
    (Connectors, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Interaction, Waterfall], $plot => $body)
    };
    (RawOverlay, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Boxplot, Violin], $plot => $body)
    };
    (BarSpacing, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Bar, HorizontalBar], $plot => $body)
    };
    (PointAlpha, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Scatter, Strip, Dotplot, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Trajectory, LinePath, Stem,
            Interaction, Coefficient, Forest, Dumbbell, Boxplot, Boxenplot, Violin, Raincloud,
            Regression, Marginal, MappedMarginal, Matrix, MappedMatrix, Beeswarm, Drawing], $plot => $body)
    };
    (LineAlpha, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Histogram, Density, Ecdf, Rugplot, Eventplot, Timeline, Ohlc, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Stairs, Trajectory,
            LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell, Bar, HorizontalBar,
            Boxplot, Boxenplot, Violin, Raincloud, Regression, Drawing], $plot => $body)
    };
    (FillAlpha, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [Histogram, Density, Area, Ribbon, FillBetween, Line, SummaryLine, Stairs, Heatmap, ConfusionMatrix, Bar, HorizontalBar,
            StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline, Raincloud, Regression,
            Marginal, MappedMarginal, Matrix, MappedMatrix, Waterfall, Timeline, Ohlc, Drawing], $plot => $body)
    };
    (Legend, $native:expr, $plot:ident => $body:expr) => {
        non_table_families!(map_non_table, $native, $plot => $body)
    };
    (XAxisText, $native:expr, $plot:ident => $body:expr) => {
        non_table_families!(map_non_table, $native, $plot => $body)
    };
    (YAxisText, $native:expr, $plot:ident => $body:expr) => {
        non_table_families!(map_non_table, $native, $plot => $body)
    };
    (CellOptions, $native:expr,$plot:ident => $body:expr)=>{
        map_kinds!($native,[Heatmap,ConfusionMatrix],$plot=>$body)
    };
    // Exact-only native methods, not invented capability traits.
    ($kind:ident, $native:expr, $plot:ident => $body:expr) => {
        map_kinds!($native, [$kind], $plot => $body)
    };
}

// Fallible capability edit over the sealed family sets; the body must return
// a native `Result<Plot<K>>`.
macro_rules! try_map_capability {
    (All, $native:expr, $plot:ident => $body:expr) => {
        all_families!(try_map_all, $native, $plot => $body)
    };
    (Facet, $native:expr, $plot:ident => $body:expr) => {
        facet_kinds!(try_map_kinds, $native, $plot => $body)
    };
    (PairwiseSignificance, $native:expr, $plot:ident => $body:expr) => {
        try_map_kinds!($native, [Bar, HorizontalBar, StackedBar, StackedHorizontalBar,
            Boxplot, Boxenplot, Violin, Raincloud], $plot => $body)
    };
    (Guides, $native:expr, $plot:ident => $body:expr) => {
        try_map_kinds!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Stairs,
            Trajectory, LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell, Bar,
            HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Boxenplot, Violin, Ridgeline,
            Regression, Raincloud, Marginal, MappedMarginal, Beeswarm, Waterfall, Drawing], $plot => $body)
    };
    (TextAnnotation, $native:expr, $plot:ident => $body:expr) => {
        try_map_kinds!($native, [Scatter, Strip, Histogram, Density, Ecdf, Rugplot, Eventplot, Dotplot, Timeline, Ohlc, Stackplot, Area, Ribbon, FillBetween, Qq, PointInterval, Errorbar, Line, SummaryLine, Step, Stairs,
            Trajectory, LinePath, Stem, Interaction, Coefficient, Forest, Dumbbell,
            Heatmap, ConfusionMatrix, Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot,Boxenplot,
            Violin, Ridgeline, Raincloud, Regression, Marginal, MappedMarginal, Beeswarm, Waterfall, Drawing], $plot => $body)
    };
}
