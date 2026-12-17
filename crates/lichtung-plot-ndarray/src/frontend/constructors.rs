use std::collections::{HashMap, HashSet};

use super::{context, Context, PlotAdapter};
use crate::capture::Capture;
use crate::error::{binding, length, BindingResult};
use crate::{
    binding::{
        ArraySource, AxisInput, CategoryInput, ColorSourceInput, ColumnsInput, NumericInput,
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
records!(Regression,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(),Plot::regression(x,y));
records!(Marginal,new,from_data,bind_xy_coords,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric),(),Plot::marginal(x,y));
records!(Histogram,new,from_data,samples_input,(samples:NumericInput=>bind_numeric),(),Plot::histogram(HistogramInput::samples(samples)));
records!(Density,new,from_data,samples_input,(value:NumericInput=>bind_numeric),(),Plot::density(value));
records!(Qq,new,from_data,samples_input,(value:NumericInput=>bind_numeric),(),Plot::qq(value));
records!(PointInterval,new,from_data,estimates_input,(category:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::point_interval(category,estimate,Bounds::new(lower,upper)));
records!(Trajectory,new,from_data,bind_xy_coords,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis,group:CategoryInput=>bind_category),(),Plot::trajectory(x,y,group));
records!(Trajectory,new_numeric_x,from_data_numeric_x,numeric_coordinates,(x:NumericInput=>bind_numeric,y:NumericInput=>bind_numeric,group:CategoryInput=>bind_category),(),Plot::trajectory(x,y,group));
records!(Trajectory,new_categorical_x,from_data_categorical_x,category_coordinates,(x:CategoryInput=>bind_category,y:NumericInput=>bind_numeric,group:CategoryInput=>bind_category),(),Plot::trajectory(x,y,group));
records!(LinePath,new,from_data,bind_xy_coords,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis),(),Plot::line_path(x,y));
records!(LinePath,grouped,grouped_from_data,grouped_coordinates,(x:AxisInput=>bind_axis,y:AxisInput=>bind_axis,group:CategoryInput=>bind_category),(),Plot::line_path_grouped(x,y,group));
records!(Interaction,new,from_data,estimates_input,(condition:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,group:CategoryInput=>bind_category,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::interaction(condition,estimate,group,Bounds::new(lower,upper)));
records!(Coefficient,new,from_data,estimates_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric),(),Plot::coefficient(term,CoefficientInput::estimates(estimate)));
records!(Coefficient,with_intervals,with_intervals_from_data,interval_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::coefficient(term,CoefficientInput::estimates_with_intervals(estimate,Bounds::new(lower,upper))));
records!(Forest,new,from_data,estimates_input,(term:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(reference:f64),Plot::forest(term,estimate,Bounds::new(lower,upper),reference));
records!(Dumbbell,new,from_data,paired_input,(category:CategoryInput=>bind_category,left:NumericInput=>bind_numeric,right:NumericInput=>bind_numeric),(endpoints:DumbbellEndpoints),Plot::dumbbell(category,left,right,endpoints));
records!(Heatmap,records,records_from_data,records_input,(x:CategoryInput=>bind_category,y:CategoryInput=>bind_category,fill:NumericInput=>bind_numeric),(),Plot::heatmap(x,y,fill));
records!(StackedBar,new,from_data,estimates_input,(category:CategoryInput=>bind_category,value:NumericInput=>bind_numeric,series:CategoryInput=>bind_category),(),Plot::stacked_bar(category,value,series));
records!(StackedHorizontalBar,new,from_data,estimates_input,(category:CategoryInput=>bind_category,value:NumericInput=>bind_numeric,series:CategoryInput=>bind_category),(),Plot::stacked_horizontal_bar(category,value,series));
records!(Beeswarm,new,from_data,samples_input,(category:CategoryInput=>bind_category,value:NumericInput=>bind_numeric),(),Plot::beeswarm(category,value));
impl<'source> PlotAdapter<'source, kind::Beeswarm> {
    /// Bind direct observations with a fixed or continuously mapped color.
    pub fn colored(
        category: impl CategoryInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::colored_input(None, category, value, color)
    }

    /// Bind source columns or direct values with a fixed or mapped color.
    pub fn colored_from_data(
        source: impl ArraySource + 'source,
        category: impl CategoryInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::colored_input(context(source)?, category, value, color)
    }

    fn colored_input(
        source: Context<'source>,
        category: impl CategoryInput,
        value: impl NumericInput,
        color: impl ColorSourceInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, source| {
            input.bind_category(source, "category")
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
macro_rules! bar_modes {
    ($family:ident,$native:ident) => {
        records!($family,new,from_data,samples_input,(category:CategoryInput=>bind_category,samples:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::samples(samples)));
        records!($family,with_error_bar,with_error_bar_from_data,configured_samples_input,(category:CategoryInput=>bind_category,samples:NumericInput=>bind_numeric),(policy:impl Into<ErrorBar>),Plot::$native(category,BarInput::samples(samples).error_bar(policy)));
        records!($family,estimates,estimates_from_data,estimates_input,(category:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::estimates(estimate)));
        records!($family,estimates_with_error_bars,estimates_with_error_bars_from_data,interval_input,(category:CategoryInput=>bind_category,estimate:NumericInput=>bind_numeric,lower:NumericInput=>bind_numeric,upper:NumericInput=>bind_numeric),(),Plot::$native(category,BarInput::estimates_with_error_bars(estimate,Bounds::new(lower,upper))));
    };
}
bar_modes!(Bar, bar);
bar_modes!(HorizontalBar, horizontal_bar);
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
}
struct PairColumnRecord {
    origin: DataSourceInfo,
    source_column: usize,
    values: NumericValues,
}

struct MatrixAxis {
    rows: usize,
    columns: Vec<(usize, Vec<Option<f64>>)>,
    origin: DataSourceInfo,
    labels: Vec<String>,
    local: bool,
}

struct MatrixBuilder {
    pair: bool,
    local_counter: usize,
    keys: Vec<String>,
    aliases: Vec<(String, RawKey, String)>,
    records: HashMap<RawKey, PairColumnRecord>,
}

impl MatrixBuilder {
    fn new(pair: bool) -> Self {
        Self {
            pair,
            local_counter: 0,
            keys: Vec::new(),
            aliases: Vec::new(),
            records: HashMap::new(),
        }
    }

    fn axis_values(
        &mut self,
        columns: Vec<(usize, Vec<Option<f64>>)>,
        origin: &DataSourceInfo,
        labels: &[String],
        local: bool,
        source: Option<&dyn ArraySource>,
    ) -> BindingResult<Vec<NumericValues>> {
        let width = columns.len();
        let rows = columns.first().map_or(0, |(_, values)| values.len());
        let mut values = Vec::with_capacity(width);
        let mut seen = HashSet::new();
        for (column, ((source_column, column_values), label)) in
            columns.into_iter().zip(labels).enumerate()
        {
            let (raw_key, field_label) = pair_field_key(origin, column, label);
            if self.pair && !seen.insert(raw_key.clone()) {
                return Err(binding(
                    "matrix variables",
                    format!("duplicate variable {raw_key:?}"),
                ));
            }
            if self.pair {
                if let Some(existing) = self.records.get(&raw_key) {
                    if existing.source_column == source_column
                        && existing.origin.reference() == origin.reference()
                        && existing.origin.source_shape() == origin.source_shape()
                    {
                        values.push(existing.values.clone());
                        continue;
                    }
                }
            }
            let token = if local {
                if self.pair {
                    let token = format!("__lichtung_matrix_{}", self.local_counter);
                    self.local_counter += 1;
                    token
                } else {
                    format!("__lichtung_matrix_{source_column}")
                }
            } else {
                crate::source::identity(source, source_column, "matrix variables")?
            };
            let built = NumericValues::nullable(token.clone(), column_values)
                .with_source_slots(
                    origin.clone(),
                    (0..rows).map(|row| row * width + column).collect(),
                )?
                .with_field_key(raw_key.clone(), field_label);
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
            } else if !self.pair {
                self.keys.push(token.clone());
                if local {
                    self.aliases.push((token, raw_key, label.clone()));
                }
            }
        }
        Ok(values)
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

fn matrix_axis(capture: &Capture<'_>, variables: impl ColumnsInput) -> BindingResult<MatrixAxis> {
    let local = variables.local_identities();
    let ((rows, columns), mut origin) = capture.columns(variables)?;
    if origin.selector().is_none()
        && origin.selected_keys().is_none()
        && origin.selected_indices().is_none()
        && origin.selected_shape().len() == 2
    {
        let keys = (0..columns.len())
            .map(|index| RawKey::Integer(index.into()))
            .collect::<Vec<_>>();
        origin = DataSourceInfo::direct_fields(origin.selected_shape().to_vec(), Some(keys));
    }
    let labels = origin.selected_names().map_or_else(
        || {
            columns
                .iter()
                .map(|(index, _)| crate::source::name(*index))
                .collect()
        },
        <[String]>::to_vec,
    );
    Ok(MatrixAxis {
        rows,
        columns,
        origin,
        labels,
        local,
    })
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
            let inner = source.as_deref().expect("matrix pair source");
            let cached = crate::source::CachedNumericSource::new(inner);
            let capture = Capture::new(Some(&cached));
            let x_axis = matrix_axis(&capture, x_columns)?;
            let y_axis = matrix_axis(&capture, y_columns)?;
            (x_axis, y_axis, capture.reference())
        };
        length("matrix", "rows", x_axis.rows, y_axis.rows)?;
        let MatrixAxis {
            rows,
            columns: x_columns,
            origin: x_origin,
            labels: x_labels,
            local: x_local,
        } = x_axis;
        let MatrixAxis {
            rows: _,
            columns: y_columns,
            origin: y_origin,
            labels: y_labels,
            local: y_local,
        } = y_axis;
        let mut builder = MatrixBuilder::new(true);
        let x_values =
            builder.axis_values(x_columns, &x_origin, &x_labels, x_local, source.as_deref())?;
        let y_values =
            builder.axis_values(y_columns, &y_origin, &y_labels, y_local, source.as_deref())?;
        let plot = Plot::captured_matrix_pairs(x_values, y_values, [x_origin, y_origin])?;
        let adapter = Self::bound(plot, source, Some(rows), reference);
        Ok(Self::finish_matrix(adapter, builder.keys, builder.aliases))
    }
    fn matrix_input(source: Context<'source>, variables: impl ColumnsInput) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let axis = matrix_axis(&capture, variables)?;
        let reference = capture.reference();
        let MatrixAxis {
            rows,
            columns,
            origin,
            labels,
            local,
        } = axis;
        let mut builder = MatrixBuilder::new(false);
        let values = builder.axis_values(columns, &origin, &labels, local, source.as_deref())?;
        let adapter = Self::bound(Plot::matrix(values), source, Some(rows), reference);
        Ok(Self::finish_matrix(adapter, builder.keys, builder.aliases))
    }
}
