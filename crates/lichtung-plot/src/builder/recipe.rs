//! Portable configuration for the actual native plot declaration owner.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    coordinates::Orientation,
    elements::LayerKey,
    layout::{AuthoredAxisSpec, RawWindow, RootRequest, RootSize, SizeUnit},
    plots::ConnectionTemplate,
    recipe::{
        capture::Capture,
        codec::{
            array, array_items, choice, field, invalid, optional_at, Codec, Encode, TryEncode,
            Writer,
        },
        collection::CategoryRequest,
        declaration::{BindingRequirement, BindingValueType, Group, Inputs},
        figure::plot_kind,
        plot_input::{self, BuildInput},
        resolve::Resolver,
        RecipeFigure,
    },
    spec::{
        AxisScale, BarSpacing, CalendarAggregate, CategoryOrder, EcdfStat, EcdfTail, HeatmapLayout,
        HistogramBins, HistogramStat, LegendComposition, LegendPolicy, LegendPosition,
        LinePathStyle, OhlcStyle, PlotKind, QqLine, RawOverlay, RegressionBand, RugBaseline,
        StageFunnelDenominator, StageFunnelEncoding, StemHead, TimelineOverlap, ValueSort,
        WeekStart,
    },
    stats::{Bandwidth, DensityBoundary, DensityDomain, Kernel, SupportNorm},
    Error, NumericFormat, Result, Text, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use self::overrides::connector;
use super::{AxisOrder, Plot, PlotDescription};

mod admission;
mod dotplot;
mod population;
mod position;
use crate::stats::{DistributionNormalization, DistributionScope};
mod anchor_units;
mod cells;
mod components;
mod euler;
mod extras;
mod upset;
pub(crate) use extras::{capture_status, read_panel_status, status_schema, StatusSupply};
mod boxenplot;
mod boxplot;
mod insets;
mod intervals;
mod marginal;
mod matrix;
mod matrix_numbers;
mod matrix_units;
mod measurements;
pub(crate) mod mounted;
mod opacity;
pub(crate) mod overrides;
mod panel_themes;
mod path_text;
mod paths;
mod point_labels;
mod significance;
pub(crate) mod style;
mod violin;

choice!(crate::units::Equivalency {
    Spectral=>"spectral", PeriodFrequency=>"period_frequency",
    FrequencyAngularFrequency=>"frequency_angular_frequency", MassEnergy=>"mass_energy"
});
choice!(crate::plots::WaffleRounding{LargestRemainder=>"largest_remainder",Nearest=>"nearest",Floor=>"floor",Ceil=>"ceil"});
choice!(crate::plots::WaffleOrder{RowMajor=>"row_major",ColumnMajor=>"column_major"});
choice!(crate::plots::WaffleStart{TopLeft=>"top_left",TopRight=>"top_right",BottomLeft=>"bottom_left",BottomRight=>"bottom_right"});
choice!(AxisOrder {Direct=>"direct",Transposed=>"transposed"});
impl Encode for BarSpacing {
    fn encode(&self) -> Value {
        match self {
            Self::Comfort => Value::from("comfort"),
            Self::Compact => Value::from("compact"),
            Self::Gap { unit, value } => {
                let mut fields = InlineTable::new();
                fields.insert("unit", Value::from(unit.name()));
                if let Some(value) = value.get_scalar() {
                    fields.insert(
                        "value",
                        crate::builder::recipe::encode_axis_value(value)
                            .unwrap_or_else(|_| Value::from("0")),
                    );
                    fields.insert("kind", Value::from("scalar"));
                }
                fields.into()
            }
        }
    }
}
impl Codec for BarSpacing {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        crate::recipe::bar_controls::spacing_schema(ctx)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        crate::recipe::bar_controls::decode_static_spacing(item)
    }
}
choice!(DensityBoundary {Truncate=>"truncate",Reflect=>"reflect"});
choice!(SupportNorm {WholeDensity=>"whole_density",WithinSupport=>"within_support"});
impl TryEncode for Kernel {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        if matches!(self, Self::Function(_)) {
            return Err(invalid("a kernel function cannot be exported to a recipe"));
        }
        Ok(Value::from(self.name()))
    }
}
impl Codec for Kernel {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::choices(&["gaussian", "epanechnikov", "triangular", "uniform"])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("gaussian") => Ok(Self::Gaussian),
            Some("epanechnikov") => Ok(Self::Epanechnikov),
            Some("triangular") => Ok(Self::Triangular),
            Some("uniform") => Ok(Self::Uniform),
            _ => Err(invalid(
                "expected one of: gaussian, epanechnikov, triangular, uniform",
            )),
        }
    }
}
choice!(RegressionBand {PointwiseMean95=>"pointwise_mean95",Hidden=>"hidden"});
choice!(QqLine {Quartiles=>"quartiles",Identity=>"identity",Hidden=>"hidden"});
choice!(crate::plots::StackAlignment {Exact=>"exact",Interpolate=>"interpolate",UnionSupport=>"union_support"});
choice!(crate::plots::StackBaseline {Zero=>"zero",Sym=>"sym",Wiggle=>"wiggle",WeightedWiggle=>"weighted_wiggle"});
choice!(crate::plots::StackNorm {None=>"none",Total=>"total",Sign=>"sign"});
choice!(LinePathStyle {Neutral=>"neutral",Hue=>"hue"});
choice!(StemHead {Circle=>"circle",None=>"none"});
choice!(TimelineOverlap {Overlay=>"overlay",Pack=>"pack"});
choice!(crate::plots::IntersectionMode {Exclusive=>"exclusive",Inclusive=>"inclusive"});
choice!(crate::plots::IntersectionSort {Input=>"input",Cardinality=>"cardinality",Degree=>"degree"});
choice!(crate::plots::EulerMode {Euler=>"euler",Venn=>"venn"});
choice!(crate::plots::EulerShape {Circle=>"circle",Ellipse=>"ellipse"});
choice!(crate::plots::SetMissingPolicy {Reject=>"reject",OmitNull=>"omit_null"});
impl Encode for crate::plots::SetThreshold {
    fn encode(&self) -> Value {
        match self {
            Self::Integer(v) => v.encode(),
            Self::Float(v) => v.encode(),
        }
    }
}
impl Codec for crate::plots::SetThreshold {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            ctx.reference::<crate::data::ExactInteger>(),
            serde_json::json!({"type": "number", "minimum": 0.0}),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let thresh = if let Some(v) = item.as_float() {
            Self::Float(v)
        } else {
            Self::Integer(crate::data::ExactInteger::decode(item, None)?)
        };
        thresh.validate()?;
        Ok(thresh)
    }
}
choice!(crate::plots::HorizonNegative{Mirror=>"mirror",Below=>"below"});
choice!(OhlcStyle {Candle=>"candle",Ticks=>"ticks"});
choice!(WeekStart {Monday=>"monday",Sunday=>"sunday"});
choice!(CalendarAggregate {Sum=>"sum",Mean=>"mean",Min=>"min",Max=>"max",Count=>"count"});

fn parse_calendar_timezone(raw: &str) -> Result<crate::data::TimeZone> {
    if raw.eq_ignore_ascii_case("UTC") || raw == "Z" {
        return Ok(crate::data::TimeZone::utc());
    }
    if let Some(rest) = raw.strip_prefix('+').or_else(|| raw.strip_prefix('-')) {
        let sign = if raw.starts_with('-') { -1_i32 } else { 1_i32 };
        if let Some((hh, mm)) = rest.split_once(':') {
            if let (Ok(h), Ok(m)) = (hh.parse::<i32>(), mm.parse::<i32>()) {
                if (0..=23).contains(&h) && (0..=59).contains(&m) {
                    return crate::data::TimeZone::fixed_offset(sign * (h * 3600 + m * 60));
                }
            }
        }
    }
    crate::data::TimeZone::iana(raw)
}
choice!(StageFunnelEncoding {Width=>"width",Area=>"area"});
choice!(StageFunnelDenominator {Initial=>"initial",Previous=>"previous",Total=>"total"});
choice!(crate::coordinates::AxisSide {Bottom=>"bottom",Top=>"top",Left=>"left",Right=>"right"});
impl Encode for RugBaseline {
    fn encode(&self) -> Value {
        match *self {
            Self::Edge => Value::from("edge"),
            Self::Coordinate(value) => Value::from(value),
        }
    }
}
impl Codec for RugBaseline {
    fn schema(context: &mut Schema) -> serde_json::Value {
        grammar::one_of([grammar::choices(&["edge"]), <f64 as Codec>::schema(context)])
    }
    fn decode(item: &Item, _base: Option<Self>) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return match name {
                "edge" => Ok(Self::Edge),
                _ => Err(invalid(format!("unknown rug baseline {name:?}"))),
            };
        }
        let number = <f64 as Codec>::decode(item, None)?;
        let baseline = Self::Coordinate(number);
        baseline.validate()?;
        Ok(baseline)
    }
}
impl Encode for ConnectionTemplate {
    fn encode(&self) -> Value {
        if let Some(name) = self.name() {
            return Value::from(name);
        }
        let mut rows = toml_edit::Array::new();
        for row in self.columns().expect("explicit template columns") {
            let mut pair = toml_edit::Array::new();
            pair.push(row[0]);
            pair.push(row[1]);
            rows.push(Value::from(pair));
        }
        Value::from(rows)
    }
}
impl Codec for ConnectionTemplate {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::choices(&["linear", "hv", "vh", "mid", "smoothstep"]),
            serde_json::json!({
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "array",
                    "minItems": 2,
                    "maxItems": 2,
                    "items": {"type": "number"}
                }
            }),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return name.parse();
        }
        let array = item.as_array().ok_or_else(|| {
            invalid(
                "connection must be a named template or an explicit array of [u, v] coefficient rows",
            )
        })?;
        let mut columns = Vec::new();
        columns
            .try_reserve(array.len())
            .map_err(|error| invalid(format!("connection template allocation failed: {error}")))?;
        for (row, entry) in array.iter().enumerate() {
            let cells = entry.as_array().ok_or_else(|| {
                invalid(format!(
                    "connection template row {row}, x-axis and y-axis: expected a two-column [u, v] coefficient row"
                ))
            })?;
            if cells.len() != 2 {
                let axis = match cells.len() {
                    0 => "x-axis and y-axis columns are missing",
                    1 => "y-axis column is missing",
                    _ => "extra column beyond the x-axis and y-axis columns",
                };
                return Err(invalid(format!(
                    "connection template row {row}: {axis}; expected exactly two finite coefficients"
                )));
            }
            let mut pair = [0.0_f64; 2];
            for (index, (axis, value)) in ["x", "y"].into_iter().zip(pair.iter_mut()).enumerate() {
                let cell = cells.get(index).expect("checked two columns");
                let parsed = f64::decode(&Item::Value(cell.clone()), None).map_err(|error| {
                    invalid(format!(
                        "connection template row {row}, {axis}-axis: {error}"
                    ))
                })?;
                if !parsed.is_finite() {
                    return Err(invalid(format!(
                        "connection template row {row}, {axis}-axis: expected a finite coefficient"
                    )));
                }
                *value = parsed;
            }
            columns.push(pair);
        }
        ConnectionTemplate::new(columns)
    }
}
choice!(RawOverlay {Hidden=>"hidden",Points=>"points",Jittered=>"jittered"});
choice!(LegendComposition {Combined=>"combined",Separate=>"separate"});
choice!(ValueSort {Ascending=>"ascending",Descending=>"descending"});
choice!(SizeUnit {Inch=>"in",Centimeter=>"cm",Millimeter=>"mm",Point=>"pt"});
choice!(LegendPosition {
    Auto=>"auto",InsideTopLeft=>"inside_top_left",InsideTop=>"inside_top",InsideTopRight=>"inside_top_right",
    InsideRightTop=>"inside_right_top",InsideRight=>"inside_right",InsideRightBottom=>"inside_right_bottom",
    InsideBottomLeft=>"inside_bottom_left",InsideBottom=>"inside_bottom",InsideBottomRight=>"inside_bottom_right",
    InsideLeftTop=>"inside_left_top",InsideLeft=>"inside_left",InsideLeftBottom=>"inside_left_bottom",
    OutsideRightTop=>"outside_right_top",OutsideRight=>"outside_right",OutsideRightBottom=>"outside_right_bottom",
    OutsideTopLeft=>"outside_top_left",OutsideTop=>"outside_top",OutsideTopRight=>"outside_top_right",
    OutsideBottomLeft=>"outside_bottom_left",OutsideBottom=>"outside_bottom",OutsideBottomRight=>"outside_bottom_right",
    OutsideLeftTop=>"outside_left_top",OutsideLeft=>"outside_left",OutsideLeftBottom=>"outside_left_bottom"
});

impl Encode for LegendPolicy {
    fn encode(&self) -> Value {
        match self {
            Self::Automatic => Value::from("automatic"),
            Self::Hidden => Value::from("hidden"),
            Self::Visible(position) => position.encode(),
        }
    }
}

impl Codec for LegendPolicy {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::choices(&["automatic", "hidden"]),
            ctx.reference::<LegendPosition>(),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("automatic") => Ok(Self::Automatic),
            Some("hidden") => Ok(Self::Hidden),
            _ => LegendPosition::decode(item, None).map(Self::Visible),
        }
    }
}

impl Encode for CategoryOrder {
    fn encode(&self) -> Value {
        match self {
            Self::Observed => Value::from("observed"),
            Self::Explicit(values) => values.encode(),
            Self::Value(sort) => sort.encode(),
        }
    }
}

impl Codec for CategoryOrder {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::literal("observed"),
            ctx.reference::<Vec<String>>(),
            ctx.reference::<ValueSort>(),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("observed") {
            Ok(Self::Observed)
        } else if item.is_array() {
            Vec::<String>::decode(item, None).map(Self::Explicit)
        } else {
            ValueSort::decode(item, None).map(Self::Value)
        }
    }
}

choice!(crate::stats::BinMeasure {Data=>"data", Transformed=>"transformed"});
choice!(crate::plots::KdeOverlay {MatchArea=>"match_area", ExpectedBinMass=>"expected_bin_mass"});
choice!(crate::plots::HistogramElement {Bars=>"bars", Step=>"step", FrequencyPolygon=>"frequency_polygon"});
choice!(crate::plots::ErrorbarCenter {Point=>"point", Line=>"line", LinePoints=>"line_points", None=>"none"});
choice!(crate::plots::ErrorbarArmOrder {BelowCenter=>"below_center", AboveCenter=>"above_center"});
choice!(crate::plots::GapPolicy {FamilyDefault=>"family_default", Break=>"break", Connect=>"connect"});
choice!(crate::plots::FillInterpolate {Linear=>"linear", StepPre=>"step_pre", StepPost=>"step_post", StepMid=>"step_mid"});
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FillConditionChoice {
    Above,
    Below,
}
choice!(FillConditionChoice {Above=>"above", Below=>"below"});
choice!(crate::plots::StepWhere {Pre=>"pre", Post=>"post", Mid=>"mid"});

impl Encode for crate::stats::BinSpace {
    fn encode(&self) -> Value {
        match self {
            Self::Data => Value::from("data"),
            Self::Log10 { reference } => {
                let mut fields = InlineTable::new();
                fields.insert("log10_reference", reference.encode());
                fields.into()
            }
        }
    }
}
impl Codec for crate::stats::BinSpace {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::literal("data"),
            grammar::object(
                [("log10_reference", ctx.reference::<f64>())],
                &["log10_reference"],
            ),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("data") {
            return Ok(Self::Data);
        }
        let fields = grammar::record_fields(item, &[grammar::optional::<f64>("log10_reference")])?;
        Ok(Self::Log10 {
            reference: field(fields, "log10_reference", None)?,
        })
    }
}

const BINS_FIELDS: &[grammar::Field] = &[
    grammar::optional::<usize>("count"),
    grammar::optional::<f64>("width"),
    grammar::optional::<f64>("center"),
    grammar::optional::<f64>("boundary"),
    grammar::custom("edges", false, |ctx| {
        let mut shape = grammar::array(ctx.reference::<f64>());
        shape["minItems"] = 2.into();
        shape["maxItems"] = (HistogramBins::MAX_BINS + 1).into();
        shape
    }),
];

impl TryEncode for HistogramBins {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        match self {
            Self::Auto => return Ok(Value::from("auto")),
            Self::Count(value) => {
                fields.insert("count", crate::data::ExactInteger::from(*value).encode())
            }
            Self::Width(value) => fields.insert("width", value.encode()),
            Self::WidthFunction(_) => {
                return Err(invalid(
                    "a histogram bin width function cannot be exported to a recipe",
                ))
            }
            Self::Integers => return Ok(Value::from("integers")),
            Self::Anchored { width, anchor } => {
                fields.insert("width", width.encode());
                let key = match anchor {
                    crate::stats::HistogramAnchor::Center(_) => "center",
                    crate::stats::HistogramAnchor::Boundary(_) => "boundary",
                };
                fields.insert(key, anchor.value().encode())
            }
            Self::Edges(edges) => fields.insert(
                "edges",
                Value::Array(edges.as_slice().iter().map(Encode::encode).collect()),
            ),
            Self::EdgesFunction(_) => {
                return Err(invalid(
                    "a histogram bin edges function cannot be exported to a recipe",
                ))
            }
        };
        Ok(fields.into())
    }
}

impl Codec for HistogramBins {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::literal("auto"),
            grammar::literal("integers"),
            grammar::with(
                grammar::with(
                    grammar::record(ctx, BINS_FIELDS),
                    grammar::exclusive(&["count", "width", "edges"]),
                ),
                grammar::one_of([
                    grammar::forbidden(&["center", "boundary"]),
                    grammar::with(
                        grammar::required(&["width"]),
                        grammar::exclusive(&["center", "boundary"]),
                    ),
                ]),
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("auto") {
            return Ok(Self::Auto);
        }
        if item.as_str() == Some("integers") {
            return Ok(Self::Integers);
        }
        let fields = grammar::record_fields(item, BINS_FIELDS)?;
        if fields.len() == 2 && fields.contains_key("width") {
            let width = Self::width(field(fields, "width", None)?);
            if let Some(v) = fields.get("center") {
                return Ok(width.center(f64::decode(v, None)?));
            }
            if let Some(v) = fields.get("boundary") {
                return Ok(width.boundary(f64::decode(v, None)?));
            }
        }
        if fields.len() != 1 {
            return Err(invalid("bins require exactly one of count, width or edges"));
        }
        if let Some(count) = fields.get("count") {
            Ok(Self::Count(
                crate::data::ExactInteger::decode(count, None)?
                    .to_usize()
                    .ok_or_else(|| invalid("invalid bin count"))?,
            ))
        } else if let Some(edges) = fields.get("edges") {
            Self::edges(Vec::<f64>::decode(edges, None)?).map_err(|e| invalid(e.to_string()))
        } else {
            field(fields, "width", None).map(Self::Width)
        }
    }
}

impl TryEncode for Bandwidth {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        Ok(match self {
            Self::Scott => Value::from("scott"),
            Self::Silverman => Value::from("silverman"),
            Self::Absolute(h) => Value::from(*h),
            Self::Function(_) | Self::FactorFunction(_) => {
                return Err(invalid(
                    "a bandwidth function cannot be exported to a recipe",
                ))
            }
        })
    }
}

impl Codec for Bandwidth {
    fn schema(_: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::choices(&["scott", "silverman"]),
            grammar::primitive("number"),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("scott") => Ok(Self::Scott),
            Some("silverman") => Ok(Self::Silverman),
            Some(other) => Err(invalid(format!(
                "expected one of: scott, silverman, or an absolute bandwidth number, got {other:?}"
            ))),
            None => f64::decode(item, None).map(Self::Absolute),
        }
    }
}

const HEATMAP_LAYOUT_FIELDS: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&["lower_triangle", "upper_triangle"])
    }),
    grammar::optional::<bool>("diagonal"),
];

impl Encode for HeatmapLayout {
    fn encode(&self) -> Value {
        let (kind, diagonal) = match *self {
            Self::Cartesian => return Value::from("cartesian"),
            Self::LowerTriangle { diagonal } => ("lower_triangle", diagonal),
            Self::UpperTriangle { diagonal } => ("upper_triangle", diagonal),
        };
        let mut fields = InlineTable::new();
        fields.insert("kind", Value::from(kind));
        fields.insert("diagonal", diagonal.encode());
        fields.into()
    }
}

impl Codec for HeatmapLayout {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::literal("cartesian"),
            grammar::record(ctx, HEATMAP_LAYOUT_FIELDS),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("cartesian") {
            return Ok(Self::Cartesian);
        }
        let fields = grammar::record_fields(item, HEATMAP_LAYOUT_FIELDS)?;
        let diagonal = field(fields, "diagonal", Some(true))?;
        match field::<String>(fields, "kind", None)?.as_str() {
            "lower_triangle" => Ok(Self::LowerTriangle { diagonal }),
            "upper_triangle" => Ok(Self::UpperTriangle { diagonal }),
            _ => Err(invalid("unknown heatmap layout")),
        }
    }
}

const ROOT_SIZE_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<f64>>("width"),
    grammar::optional::<Option<f64>>("height"),
    grammar::optional::<Option<u32>>("max_width"),
    grammar::optional::<Option<SizeUnit>>("unit"),
];

impl Encode for RootRequest {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match *self {
            Self::Natural => return Value::from("natural"),
            Self::ExactWidth(width) => {
                fields.insert("width", f64::from_bits(width).encode());
            }
            Self::MaxWidth(width) => {
                fields.insert("max_width", width.encode());
            }
            Self::ExactHeight(height) => {
                fields.insert("height", f64::from_bits(height).encode());
            }
            Self::ExactSize(size) => {
                if let Some(physical) = size.physical_size() {
                    fields.insert("width", physical.width().encode());
                    fields.insert("height", physical.height().encode());
                    fields.insert("unit", physical.unit().encode());
                } else {
                    let (width, height) = size.dimensions().unwrap_or((0.0, 0.0));
                    fields.insert("width", width.encode());
                    fields.insert("height", height.encode());
                }
            }
        }
        fields.into()
    }
}

impl Codec for RootRequest {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        {
            let shape = grammar::record(ctx, ROOT_SIZE_FIELDS);
            let fields = ["width", "height", "max_width", "unit"];
            let modes = [
                &["width"][..],
                &["height"],
                &["width", "height"],
                &["width", "height", "unit"],
                &["max_width"],
            ];
            let allowed = grammar::one_of(
                modes
                    .into_iter()
                    .map(|mode| grammar::exact_values(&fields, mode)),
            );
            grammar::one_of([grammar::literal("natural"), grammar::with(shape, allowed)])
        }
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("natural") {
            return Ok(Self::Natural);
        }
        let fields = grammar::record_fields(item, ROOT_SIZE_FIELDS)?;
        let width: Option<f64> = field(fields, "width", Some(None))?;
        let height: Option<f64> = field(fields, "height", Some(None))?;
        let maximum: Option<u32> = field(fields, "max_width", Some(None))?;
        let unit: Option<SizeUnit> = field(fields, "unit", Some(None))?;
        let valid = |value: f64| value > 0.0 && value <= f64::from(u32::MAX);
        if width.is_some_and(|value| !valid(value))
            || height.is_some_and(|value| !valid(value))
            || maximum == Some(0)
        {
            return Err(invalid(
                "root dimensions must be positive and representable",
            ));
        }
        match (width, height, maximum, unit) {
            (Some(width), Some(height), None, Some(unit)) => {
                RootSize::with_unit(width, height, unit).map(Self::ExactSize)
            }
            (Some(width), Some(height), None, None) => Ok(Self::size(width, height)),
            (Some(width), None, None, None) => Ok(Self::width(width)),
            (None, Some(height), None, None) => Ok(Self::height(height)),
            (None, None, Some(width), None) => Ok(Self::MaxWidth(width)),
            _ => Err(invalid("incompatible root size fields")),
        }
    }
}

impl crate::input::waffle::WaffleSpec {
    fn read(fields: &dyn toml_edit::TableLike) -> Result<Self> {
        let unit = fields
            .get("unit_value_unit")
            .map(crate::recipe::units::decode_unit)
            .transpose()?;
        let unit_value = optional_at::<f64>(fields, "plot", "unit_value")?;
        if unit.is_some() && unit_value.is_none() {
            return Err(invalid("unit_value_unit requires unit_value"));
        }
        Ok(Self {
            rows: optional_at(fields, "plot", "rows")?,
            columns: optional_at(fields, "plot", "columns")?,
            unit_value,
            unit,
            rounding: field(
                fields,
                "rounding",
                Some(crate::plots::WaffleRounding::default()),
            )?,
            explicit_rounding: fields.get("rounding").is_some(),
            order: field(fields, "order", Some(crate::plots::WaffleOrder::default()))?,
            start: field(fields, "start", Some(crate::plots::WaffleStart::default()))?,
            gap: field(fields, "gap", Some(Self::default().gap))?,
        })
    }
    fn capture_layout(&self, fields: &mut InlineTable) {
        fields.insert("order", self.order.encode());
        fields.insert("start", self.start.encode());
        fields.insert("gap", self.gap.encode());
    }
    fn capture(&self, fields: &mut InlineTable) -> Result<()> {
        self.capture_layout(fields);
        if let Some(v) = self.rows {
            fields.insert("rows", v.encode());
        }
        if let Some(v) = self.columns {
            fields.insert("columns", v.encode());
        }
        if let Some(v) = self.unit_value {
            fields.insert("unit_value", v.encode());
        }
        if let Some(u) = &self.unit {
            fields.insert("unit_value_unit", crate::recipe::units::encode_unit(u)?);
        }
        if self.explicit_rounding {
            fields.insert("rounding", self.rounding.encode());
        }
        Ok(())
    }
}
impl crate::spec::WaterfallDisplayOptions {
    fn read(fields: &dyn toml_edit::TableLike) -> crate::Result<Self> {
        let read = |name: &str| {
            fields
                .get(name)
                .map(|value| bool::decode(value, None))
                .transpose()
        };
        Ok(Self {
            connectors: read("waterfall_connectors")?,
            terminal_total: read("waterfall_terminal_total")?,
            direction_cues: read("waterfall_direction_cues")?,
        })
    }

    fn capture(self, fields: &mut InlineTable) {
        for (key, flag) in [
            ("waterfall_connectors", self.connectors),
            ("waterfall_terminal_total", self.terminal_total),
            ("waterfall_direction_cues", self.direction_cues),
        ] {
            if let Some(value) = flag {
                fields.insert(key, value.encode());
            }
        }
    }

    fn apply(self, target: &mut Self) {
        target.connectors = self.connectors.or(target.connectors);
        target.terminal_total = self.terminal_total.or(target.terminal_total);
        target.direction_cues = self.direction_cues.or(target.direction_cues);
    }
}

#[derive(Default)]
struct StageFunnelDisplayPatch {
    encoding: Option<StageFunnelEncoding>,
    connectors: Option<bool>,
    show_values: Option<bool>,
    percent_labels: Option<Vec<StageFunnelDenominator>>,
}

impl StageFunnelDisplayPatch {
    fn read(fields: &dyn toml_edit::TableLike) -> crate::Result<Self> {
        let encoding = fields
            .get("encoding")
            .map(|value| StageFunnelEncoding::decode(value, None))
            .transpose()?;
        let connectors = fields
            .get("stage_funnel_connectors")
            .map(|value| bool::decode(value, None))
            .transpose()?;
        let show_values = fields
            .get("stage_funnel_show_values")
            .map(|value| bool::decode(value, None))
            .transpose()?;
        let percent_labels = fields
            .get("stage_funnel_percent_labels")
            .map(|value| Vec::<StageFunnelDenominator>::decode(value, None))
            .transpose()?;
        if let Some(ref labels) = percent_labels {
            let mut seen = Vec::with_capacity(labels.len());
            for &denom in labels {
                if seen.contains(&denom) {
                    return Err(invalid(format!(
                        "duplicate stage_funnel_percent_labels entry {:?}",
                        denom.as_str()
                    )));
                }
                seen.push(denom);
            }
        }
        Ok(Self {
            encoding,
            connectors,
            show_values,
            percent_labels,
        })
    }

    fn apply(self, target: &mut crate::spec::StageFunnelDisplayOptions) {
        if let Some(encoding) = self.encoding {
            target.encoding = encoding;
        }
        if let Some(connectors) = self.connectors {
            target.connectors = connectors;
        }
        if let Some(show_values) = self.show_values {
            target.show_values = show_values;
        }
        if let Some(percent_labels) = self.percent_labels {
            target.percent_labels = percent_labels;
        }
    }
}

impl crate::spec::StageFunnelDisplayOptions {
    fn read(fields: &dyn toml_edit::TableLike) -> crate::Result<Self> {
        let mut out = Self::default();
        StageFunnelDisplayPatch::read(fields)?.apply(&mut out);
        Ok(out)
    }

    fn capture(&self, fields: &mut InlineTable) {
        authored(
            fields,
            "encoding",
            &self.encoding,
            &StageFunnelEncoding::default(),
        );
        authored(fields, "stage_funnel_connectors", &self.connectors, &false);
        authored(
            fields,
            "stage_funnel_show_values",
            &self.show_values,
            &false,
        );
        if !self.percent_labels.is_empty() {
            fields.insert("stage_funnel_percent_labels", self.percent_labels.encode());
        }
    }
}

fn authored<T: Encode + PartialEq>(fields: &mut InlineTable, name: &str, value: &T, default: &T) {
    if value != default {
        fields.insert(name, value.encode());
    }
}

const CONFIG_FIELDS: &[grammar::Field] = &[
    grammar::custom("scope", false, |_| grammar::literal("full")),
    grammar::custom("kind", true, |_| {
        grammar::choices(
            &crate::recipe::figure::FAMILIES
                .iter()
                .map(|(_, name)| *name)
                .collect::<Vec<_>>(),
        )
    }),
    grammar::custom("input", true, |_| grammar::primitive("object")),
    crate::recipe::table::CELLS,
    crate::recipe::table::TABLE,
    connector::LIST,
    grammar::custom("components", false, |ctx| components::schema(ctx, false)),
    insets::LIST,
    insets::EDITS,
    grammar::optional::<AxisOrder>("axis_order"),
    grammar::custom("row_slots", false, |_| {
        serde_json::json!({
            "type":"array","items":{"type":"integer","minimum":0},"uniqueItems":true
        })
    }),
    grammar::optional::<String>("binding"),
    grammar::optional::<Theme>("theme"),
    grammar::optional::<Theme>("default_theme"),
    grammar::custom("marginal", false, marginal::schema),
    grammar::custom("matrix", false, matrix::schema),
    grammar::custom("attribute_panels", false, upset::schema),
    grammar::custom("panel_themes", false, panel_themes::schema),
    grammar::optional::<RootRequest>("size"),
    grammar::custom("alt_text", false, Text::recipe_content_schema),
    grammar::optional::<Text>("title"),
    grammar::optional::<Text>("subtitle"),
    grammar::optional::<Text>("caption"),
    grammar::optional::<Text>("x_label"),
    grammar::optional::<Text>("y_label"),
    grammar::optional::<Text>("color_label"),
    grammar::optional::<Text>("raincloud_hue_label"),
    grammar::role("source_rows", false),
    grammar::custom("hue", false, CategoryRequest::schema),
    grammar::custom("series", false, CategoryRequest::schema),
    grammar::optional::<LayerKey>("series_key"),
    grammar::custom("labels_at", false, point_labels::schema),
    grammar::custom("group", false, CategoryRequest::schema),
    grammar::role("highlight_cells", false),
    grammar::custom("keyed_display_mask", false, cells::schema),
    grammar::custom("keyed_annotation_values", false, cells::schema),
    grammar::role("display_mask", false),
    grammar::role("annotation_values", false),
    grammar::custom("annotation_kind", false, |_| {
        grammar::choices(&["numeric", "text"])
    }),
    grammar::custom(
        "bar_spacing",
        false,
        crate::recipe::bar_controls::spacing_schema,
    ),
    grammar::custom(
        "bar_width",
        false,
        crate::recipe::bar_controls::width_schema,
    ),
    grammar::custom(
        "baseline",
        false,
        crate::recipe::bar_controls::baseline_schema,
    ),
    grammar::custom(
        "bar_align",
        false,
        crate::recipe::bar_controls::align_schema,
    ),
    grammar::custom("bar_labels", false, crate::recipe::bar_labels::schema),
    grammar::optional::<HistogramBins>("histogram_bins"),
    grammar::optional::<Option<HistogramStat>>("histogram_stat"),
    grammar::optional::<crate::stats::BinSpace>("histogram_bin_space"),
    grammar::optional::<crate::stats::BinMeasure>("histogram_bin_measure"),
    grammar::optional::<crate::stats::BinClosure>("histogram_bin_closure"),
    grammar::optional::<crate::stats::Cumulative>("histogram_cumulative"),
    grammar::optional::<Kernel>("density_kernel"),
    grammar::optional::<Bandwidth>("density_bandwidth"),
    grammar::optional::<f64>("density_adjust"),
    grammar::custom("density_support", false, |ctx| {
        grammar::pair(ctx.reference::<f64>())
    }),
    grammar::optional::<DensityBoundary>("density_boundary"),
    grammar::optional::<SupportNorm>("density_support_norm"),
    grammar::optional::<DistributionScope>("density_grid_scope"),
    grammar::optional::<DistributionScope>("histogram_bin_scope"),
    grammar::optional::<DistributionNormalization>("histogram_normalization"),
    grammar::optional::<DistributionNormalization>("density_normalization"),
    grammar::optional::<DistributionNormalization>("ecdf_normalization"),
    grammar::optional::<bool>("ecdf_complementary"),
    grammar::optional::<EcdfTail>("ecdf_tail"),
    grammar::optional::<EcdfStat>("ecdf_stat"),
    grammar::optional::<crate::stats::Summary>("summary_statistic"),
    grammar::optional::<crate::stats::DisplayInterval>("summary_interval"),
    grammar::optional::<bool>("summary_omit_null"),
    grammar::optional::<String>("summary_output_unit"),
    grammar::optional::<bool>("density_cumulative"),
    grammar::optional::<crate::plots::QuartileMethod>("boxplot_quartile_method"),
    grammar::optional::<crate::plots::BoxWhiskers>("boxplot_whiskers"),
    grammar::optional::<bool>("boxplot_auto_range"),
    grammar::optional::<crate::plots::BoxNotch>("boxplot_notch"),
    grammar::optional::<bool>("boxplot_show_means"),
    grammar::optional::<crate::plots::BoxMeanStyle>("boxplot_mean_style"),
    grammar::optional::<crate::plots::BoxFliers>("boxplot_fliers"),
    grammar::optional::<crate::plots::KDepth>("boxenplot_k_depth"),
    grammar::optional::<crate::plots::BoxenWidthMethod>("boxenplot_width_method"),
    grammar::optional::<bool>("boxenplot_show_fliers"),
    grammar::optional::<crate::plots::ViolinSide>("violin_side"),
    grammar::optional::<crate::plots::ViolinInner>("violin_inner"),
    grammar::optional::<crate::plots::ViolinNormalization>("violin_normalization"),
    grammar::optional::<DistributionScope>("violin_profile_scope"),
    grammar::optional::<DistributionScope>("violin_grid_scope"),
    grammar::optional::<f64>("violin_gap"),
    grammar::optional::<crate::coordinates::Orientation>("violin_orientation"),
    grammar::optional::<Vec<String>>("violin_series_order"),
    grammar::optional::<bool>("violin_show_means"),
    grammar::optional::<bool>("violin_show_extrema"),
    grammar::optional::<bool>("violin_show_medians"),
    grammar::optional::<Vec<f64>>("violin_quantiles"),
    grammar::optional::<f64>("ridgeline_overlap"),
    grammar::optional::<crate::plots::ViolinNormalization>("ridgeline_normalization"),
    grammar::optional::<DistributionScope>("ridgeline_profile_scope"),
    grammar::optional::<DistributionScope>("ridgeline_grid_scope"),
    grammar::optional::<Vec<String>>("ridgeline_series_order"),
    grammar::optional::<QqLine>("qq_line"),
    grammar::optional::<RawOverlay>("raw_overlay"),
    grammar::optional::<RegressionBand>("regression_band"),
    grammar::optional::<crate::plots::StackAlignment>("alignment"),
    grammar::optional::<crate::plots::StackNorm>("normalization"),
    grammar::optional::<crate::plots::StackBaseline>("stack_baseline"),
    grammar::optional::<LinePathStyle>("line_path_style"),
    grammar::optional::<StemHead>("stem_head"),
    grammar::optional::<crate::coordinates::Orientation>("orientation"),
    grammar::optional::<crate::coordinates::AxisSide>("rug_side"),
    grammar::optional::<crate::theme::RelativeSpacing>("rug_length"),
    grammar::optional::<RugBaseline>("rug_baseline"),
    grammar::optional::<crate::theme::RelativeSpacing>("event_length"),
    grammar::optional::<crate::plots::DotplotBinning>("binning"),
    grammar::optional::<DistributionScope>("bin_scope"),
    grammar::optional::<usize>("quantiles"),
    grammar::optional::<crate::plots::QuantileDotLayout>("layout"),
    grammar::optional::<crate::plots::StackDirection>("stack_direction"),
    grammar::optional::<f64>("dot_size"),
    grammar::optional::<f64>("stack_ratio"),
    grammar::optional::<TimelineOverlap>("overlap"),
    grammar::optional::<crate::plots::IntersectionMode>("intersection_mode"),
    grammar::optional::<crate::plots::IntersectionSort>("sort_by"),
    grammar::optional::<crate::plots::SetThreshold>("min_intersection"),
    grammar::optional::<usize>("max_intersections"),
    grammar::optional::<bool>("include_outside"),
    grammar::optional::<bool>("include_empty_subsets"),
    grammar::optional::<crate::plots::EulerMode>("mode"),
    grammar::optional::<crate::plots::EulerShape>("shape"),
    grammar::optional::<crate::data::ExactInteger>("seed"),
    grammar::optional::<usize>("max_iterations"),
    grammar::custom(
        "area_tolerance",
        false,
        |_| serde_json::json!({"type":"number","exclusiveMinimum":0}),
    ),
    grammar::optional::<bool>("region_labels"),
    grammar::optional::<bool>("allow_approximate"),
    grammar::custom("boundaries", false, euler::schema),
    grammar::optional::<crate::plots::SetMissingPolicy>("missing"),
    grammar::optional::<OhlcStyle>("style"),
    grammar::optional::<WeekStart>("week_start"),
    grammar::optional::<bool>("month_borders"),
    grammar::optional::<CalendarAggregate>("aggregate"),
    grammar::optional::<String>("timezone"),
    grammar::optional::<String>("locale"),
    grammar::optional::<bool>("show_values"),
    grammar::optional::<ConnectionTemplate>("connection"),
    grammar::optional::<crate::plots::GapPolicy>("gaps"),
    grammar::optional::<crate::plots::StepWhere>("step_where"),
    grammar::optional::<crate::plots::FillInterpolate>("interpolate"),
    grammar::optional::<usize>("bands"),
    grammar::optional::<f64>("band_width"),
    grammar::custom("band_width_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::plots::HorizonNegative>("negative"),
    grammar::optional::<bool>("saturate"),
    grammar::optional::<FillConditionChoice>("condition"),
    grammar::optional::<crate::plots::Positions>("position"),
    grammar::optional::<Orientation>("stairs_orientation"),
    grammar::optional::<bool>("stairs_fill"),
    grammar::optional::<bool>("stairs_close_chord"),
    grammar::optional::<bool>("interaction_connectors"),
    grammar::optional::<bool>("point_outline_visible"),
    grammar::optional::<LegendPolicy>("legend"),
    grammar::optional::<crate::guides::LegendContent>("legend_content"),
    grammar::optional::<LegendComposition>("legend_composition"),
    grammar::optional::<HeatmapLayout>("heatmap_layout"),
    grammar::optional::<bool>("native_scale"),
    grammar::optional::<CategoryOrder>("category_order"),
    grammar::optional::<CategoryOrder>("x_order"),
    grammar::optional::<CategoryOrder>("y_order"),
    grammar::optional::<bool>("color_by_sign"),
    grammar::optional::<bool>("zero_line"),
    grammar::custom("markers_at", false, intervals::marker_schema),
    grammar::optional::<f64>("marker_distance"),
    grammar::optional::<bool>("markers_visible"),
    grammar::optional::<Option<f64>>("coefficient_reference_line"),
    grammar::custom("aspect", false, |_| crate::coordinates::Aspect::schema()),
    grammar::optional::<Vec<crate::coordinates::AxisRef>>("drawing_axes"),
    grammar::custom("secondary_axes", false, |ctx| {
        grammar::array(crate::coordinates::SecondaryAxis::schema(ctx))
    }),
    grammar::custom(
        "coordinates",
        false,
        crate::coordinates::Coordinates::schema,
    ),
    grammar::custom("labels", false, labels_schema),
    grammar::custom("band", false, |ctx| grammar::group(ctx, BAND_FIELDS)),
    grammar::custom("band_levels", false, band_levels_schema),
    grammar::custom("normal_band", false, crate::recipe::normal_band::schema),
    grammar::custom("axes", false, axes_schema),
    grammar::optional::<crate::text::roles::TextRoles>("text_layouts"),
    grammar::optional::<Vec<crate::spec::PlotTextAnnotation>>("panel_text_annotations"),
    grammar::optional::<Vec<crate::spec::HeatmapNullRowAnnotation>>("heatmap_null_row_annotations"),
    grammar::optional::<usize>("rows"),
    grammar::optional::<usize>("columns"),
    grammar::optional::<f64>("unit_value"),
    grammar::custom("unit_value_unit", false, crate::recipe::units::unit_schema),
    grammar::optional::<crate::plots::WaffleRounding>("rounding"),
    grammar::optional::<crate::plots::WaffleOrder>("order"),
    grammar::optional::<crate::plots::WaffleStart>("start"),
    grammar::optional::<f64>("gap"),
    grammar::optional::<Option<crate::spec::WaterfallLabels>>("waterfall_labels"),
    grammar::optional::<bool>("waterfall_connectors"),
    grammar::optional::<bool>("waterfall_terminal_total"),
    grammar::optional::<bool>("waterfall_direction_cues"),
    grammar::optional::<StageFunnelEncoding>("encoding"),
    grammar::optional::<bool>("stage_funnel_connectors"),
    grammar::optional::<bool>("stage_funnel_show_values"),
    grammar::optional::<Vec<StageFunnelDenominator>>("stage_funnel_percent_labels"),
    grammar::custom("stage_value_format", false, NumericFormat::schema),
    grammar::custom("stage_percent_format", false, NumericFormat::schema),
    grammar::custom("color_label_format", false, NumericFormat::schema),
    grammar::optional::<bool>("estimate_labels"),
    grammar::custom("estimate_label_format", false, NumericFormat::schema),
    grammar::custom("bar_label_format", false, NumericFormat::schema),
    grammar::custom("total_format", false, NumericFormat::schema),
    grammar::custom("unit", false, crate::recipe::units::unit_schema),
    grammar::custom("reference_unit", false, crate::recipe::units::unit_schema),
    grammar::custom("target_unit", false, crate::recipe::units::target_schema),
    grammar::custom("number_format", false, NumericFormat::schema),
    grammar::custom("delta_format", false, NumericFormat::schema),
    grammar::optional::<bool>("heatmap_annotations"),
    grammar::custom("proportion_format", false, NumericFormat::schema),
    grammar::custom("cell_value_format", false, NumericFormat::schema),
    grammar::custom("point_alpha_label_format", false, NumericFormat::schema),
    grammar::custom("line_alpha_label_format", false, NumericFormat::schema),
    grammar::custom("fill_alpha_label_format", false, NumericFormat::schema),
    grammar::custom(matrix_numbers::FIELD, false, matrix_numbers::schema),
    grammar::custom(matrix_units::FIELD, false, matrix_units::schema),
    grammar::optional::<Option<crate::scales::CategoricalColorScale>>("categorical_color_scale"),
    grammar::optional::<Option<crate::scales::ContinuousColorScale>>("continuous_color_scale"),
    grammar::optional::<crate::elements::SignificanceLayout>("significance_layout"),
    grammar::optional::<Option<crate::elements::SignificanceMarkStyle>>("significance_mark_style"),
    grammar::custom("interaction_styles", false, extras::interaction_schema),
    grammar::optional::<Vec<crate::elements::GuideSpec>>("guides"),
    grammar::custom("facet", false, extras::facet_schema),
    grammar::optional::<bool>("facet_shrink"),
    grammar::custom("histogram_composite", false, extras::histogram_schema),
    grammar::optional::<Option<crate::spec::KdeOverlay>>("histogram_kde_overlay"),
    grammar::optional::<crate::spec::HistogramElement>("histogram_element"),
    grammar::custom("point_layers", false, extras::point_layers_schema),
    grammar::custom("bar_point_layers", false, extras::bar_points_schema),
    grammar::custom("estimate_status", false, extras::status_schema),
    grammar::custom("interval_selection", false, intervals::schema),
    grammar::custom("x_interval_selection", false, intervals::schema),
    grammar::custom("y_interval_selection", false, intervals::schema),
    grammar::optional::<crate::plots::ErrorbarCenter>("errorbar_center"),
    grammar::custom("errorbar_caps", false, |_| {
        serde_json::json!({
            "anyOf": [
                { "enum": ["theme", "none"] },
                { "type": "number", "exclusiveMinimum": 0.0 }
            ]
        })
    }),
    grammar::optional::<crate::plots::ErrorbarArmOrder>("errorbar_arm_order"),
    grammar::optional::<Option<crate::Color>>("errorbar_arm_color"),
    grammar::optional::<Option<f64>>("errorbar_arm_width"),
    grammar::optional::<Option<crate::style::LinePattern>>("errorbar_arm_pattern"),
    grammar::optional::<Option<f64>>("errorbar_cap_width"),
    grammar::custom("point_alpha", false, opacity::schema),
    grammar::custom("line_alpha", false, opacity::schema),
    grammar::custom("fill_alpha", false, opacity::schema),
    grammar::custom("significance", false, |_| grammar::primitive("array")),
    grammar::custom("element_overrides", false, |ctx| {
        overrides::element_overrides_schema(ctx, false)
    }),
    grammar::custom("scale_groups", false, overrides::scale_groups_schema),
    grammar::custom("scale_targets", false, |ctx| {
        grammar::array(grammar::object(
            [
                ("scale", ctx.reference::<crate::scales::ScaleRef>()),
                ("target", crate::recipe::units::target_schema(ctx)),
                ("equivalency", ctx.reference::<crate::units::Equivalency>()),
            ],
            &["scale", "target"],
        ))
    }),
    grammar::custom("added_layers", false, overrides::added_layers_schema),
    grammar::optional::<Vec<crate::elements::LayerSlot>>("layer_draw_order"),
    grammar::optional::<bool>("primary_present"),
    grammar::optional::<bool>("primary_visible"),
    grammar::optional::<bool>("drawing_editable"),
    grammar::custom("line_color", false, overrides::path_color_schema),
    grammar::custom("point_color", false, overrides::plot_color_channel_schema),
    grammar::custom("point_size", false, overrides::plot_point_size_schema),
    grammar::optional::<bool>("point_size_legend"),
    grammar::optional::<Vec<f64>>("point_size_legend_values"),
    grammar::custom(
        "point_size_legend_unit",
        false,
        crate::recipe::units::unit_schema,
    ),
    grammar::optional::<crate::units::Equivalency>("point_size_legend_equivalency"),
    grammar::optional::<Text>("point_size_label"),
    grammar::custom("point_size_label_format", false, NumericFormat::schema),
    grammar::custom("line_width", false, overrides::plot_line_width_schema),
    grammar::optional::<bool>("line_width_legend"),
    grammar::optional::<Text>("line_width_label"),
    grammar::custom("line_width_label_format", false, NumericFormat::schema),
    grammar::custom("point_shape_override", false, paths::shape_schema),
    grammar::custom("point_outline_stroke", false, |_| serde_json::json!({})),
    grammar::custom("primary_path_effects", false, |_| {
        grammar::primitive("array")
    }),
    grammar::custom("scale_color_formats", false, |_| {
        grammar::primitive("array")
    }),
    grammar::custom(
        "coordinate_grids",
        false,
        overrides::coordinate_grids_schema,
    ),
    grammar::custom("floating_axes", false, overrides::floating_axes_schema),
    grammar::custom(
        "local_axis_overrides",
        false,
        overrides::local_axis_overrides_schema,
    ),
];

type ConfigurePlot = Box<dyn FnOnce(&mut PlotDescription, &mut Resolver<'_>) -> Result<()>>;

pub(crate) struct Blueprint {
    formulas: crate::recipe::boxes::Formulas,
    kind: PlotKind,
    rectangular: bool,
    binding: Option<String>,
    input: BuildInput,
    panel_rows: Option<std::sync::Arc<crate::data::PanelRows>>,
    configure: ConfigurePlot,
    connectors: Vec<connector::Connector>,
    components: Vec<components::Component>,
    strips: Vec<marginal::Strip>,
    upset_attributes: Vec<upset::AttributePanel>,
    insets: insets::Plan,
    matrix: Option<Box<matrix::Plan>>,
}

impl Blueprint {
    pub(crate) const fn is_rectangular(&self) -> bool {
        self.rectangular
    }

    pub(crate) fn binding(&self) -> Option<&str> {
        self.binding.as_deref()
    }
    #[expect(
        clippy::too_many_lines,
        reason = "validate the complete authored plot field set before installing it"
    )]
    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let requirements = &mut inputs.bindings;
        let formulas = crate::recipe::boxes::ReadScope::begin();
        let group = Group::new(
            item,
            &grammar::names(CONFIG_FIELDS),
            path,
            format!("{path}.rows"),
            fallback,
            requirements,
        )?;
        let fields = group.fields;
        if field::<String>(fields, "scope", Some("full".to_owned()))? != "full" {
            return Err(invalid("Plot construction requires full scope"));
        }
        let binding = group.binding().map(str::to_owned);
        let kind = plot_kind(&field::<String>(fields, "kind", None)?)?;
        admission::validate_family(fields, kind, path)?;
        let (drawing_editable, primary_present) = admission::read_drawing(fields, kind, path)?;
        let root = fields
            .get("input")
            .ok_or_else(|| invalid("plot.input is required"))?;
        let mode = plot_input::collection_mode(root, kind);
        let rectangular = mode.is_some();
        let domain = format!("{path}.{}", if rectangular { "cells" } else { "rows" });
        let coordinates = fields
            .get("coordinates")
            .map(crate::coordinates::Coordinates::from_recipe_item)
            .transpose()?
            .unwrap_or_else(crate::coordinates::Coordinates::cartesian);
        let axis_order = admission::read_axis_order(fields, kind, path, &coordinates)?;
        let stack = crate::plots::stackplot::StackOptions {
            alignment: field(
                fields,
                "alignment",
                Some(crate::plots::StackAlignment::default()),
            )?,
            baseline: field(
                fields,
                "stack_baseline",
                Some(crate::plots::StackBaseline::default()),
            )?,
            normalization: field(
                fields,
                "normalization",
                Some(crate::plots::StackNorm::default()),
            )?,
        };
        let share_coordinate = stack.normalization.share_axis(kind);
        let share_axis = share_coordinate.map(|i| axis_order.pair([0, 1])[i]);
        let centered_response = kind == PlotKind::PartialDependence
            && root
                .get("individual")
                .or_else(|| root.get("average"))
                .and_then(|input| input.get("centered"))
                .and_then(Item::as_bool)
                == Some(true);
        let axes = fields
            .get("axes")
            .map(read_axes)
            .transpose()?
            .unwrap_or_default();
        // Percentages and centered differences belong to the derived axis. The recipe binding
        // retains the input declaration and checks the observed quantity.
        let mut input_axes = axis_order.pair(axes.each_ref());
        let mut contribution;
        if let Some(logical) = share_coordinate.or(centered_response.then_some(1)) {
            contribution = input_axes[logical].clone();
            if let Some(units) = &mut contribution.units {
                units.target = None;
                units.equivalency = None;
            }
            input_axes[logical] = &contribution;
        }
        let mut horizon_group = None;
        let input = plot_input::read(
            root,
            kind,
            path,
            binding.as_deref(),
            requirements,
            input_axes,
            &mut horizon_group,
        )?;
        let panel_rows = admission::read_row_slots(fields, kind, path)?;
        let annotation_type =
            match field::<String>(fields, "annotation_kind", Some("numeric".into()))?.as_str() {
                "numeric" => BindingValueType::Numeric,
                "text" => BindingValueType::TextValues,
                _ => return Err(invalid("annotation_kind must be numeric or text")),
            };
        let keyed_mask = cells::Request::read(
            fields.get("keyed_display_mask"),
            path,
            "keyed_display_mask",
            BindingValueType::Boolean,
            requirements,
        )?;
        let keyed_annotation = cells::Request::read(
            fields.get("keyed_annotation_values"),
            path,
            "keyed_annotation_values",
            annotation_type,
            requirements,
        )?;
        let group = Group::new(
            item,
            &grammar::names(CONFIG_FIELDS),
            path,
            &domain,
            fallback,
            requirements,
        )?;
        let mut group = if rectangular {
            group
                .rectangular(path)
                .with_generated_columns(mode != Some(plot_input::CollectionMode::Grid))
        } else {
            group
        };
        let rows = group.optional("source_rows", BindingValueType::RecordId)?;
        let mut hue = CategoryRequest::optional(&mut group, "hue")?;
        let mut series = CategoryRequest::optional(&mut group, "series")?;
        let series_key = field(fields, "series_key", Some(LayerKey::Auto))?;
        let mut groups = CategoryRequest::optional(&mut group, "group")?.or(horizon_group);
        let marker_slots = intervals::Request::read_field(&mut group, "markers_at")?;
        let marker_distance = field::<Option<f64>>(fields, "marker_distance", Some(None))?;
        if marker_distance.is_some() && marker_slots.is_some() {
            return Err(invalid("markers_at and marker_distance are exclusive"));
        }
        let intervals = intervals::Request::read(&mut group)?;
        let x_intervals = intervals::Request::read_field(&mut group, "x_interval_selection")?;
        let y_intervals = intervals::Request::read_field(&mut group, "y_interval_selection")?;
        let highlight = group.optional("highlight_cells", BindingValueType::Boolean)?;
        let display_mask = group.optional("display_mask", BindingValueType::Boolean)?;
        let annotation = group.optional("annotation_values", annotation_type)?;
        if display_mask.is_some() && keyed_mask.is_some()
            || annotation.is_some() && keyed_annotation.is_some()
        {
            return Err(invalid(
                "heatmap cell inputs cannot be both positional and keyed",
            ));
        }
        if annotation.is_none()
            && keyed_annotation.is_none()
            && fields.contains_key("annotation_kind")
        {
            return Err(invalid("annotation_kind requires annotation_values"));
        }
        if matches!(
            mode,
            Some(plot_input::CollectionMode::Wide | plot_input::CollectionMode::Indexed)
        ) {
            let generated = || CategoryRequest::Generated;
            match kind {
                PlotKind::Scatter => {
                    hue.get_or_insert_with(generated);
                }
                PlotKind::Line => {
                    hue.get_or_insert_with(generated);
                    groups.get_or_insert_with(generated);
                }
                PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud => {
                    series.get_or_insert_with(generated);
                }
                _ => {}
            }
        }
        let alt_text = if fields.contains_key("alt_text") {
            field::<Text>(fields, "alt_text", None)?.require_recipe_content("alt_text")?
        } else {
            Text::UNSET
        };
        let mut prose = Vec::new();
        for name in [
            "title",
            "subtitle",
            "caption",
            "x_label",
            "y_label",
            "color_label",
            "raincloud_hue_label",
        ] {
            prose.push(field(fields, name, Some(Text::UNSET))?);
        }
        let [title, subtitle, caption, x_label, y_label, color_label, raincloud_hue_label]: [Text;
            7] = prose.try_into().expect("seven text roles");
        let theme = optional_at(fields, path, "theme")?.map(std::sync::Arc::new);
        let default_theme = optional_at(fields, path, "default_theme")?.map(std::sync::Arc::new);
        if fields.contains_key("panel_themes") && !fields.contains_key("facet") {
            return Err(invalid(format!(
                "{path}.panel_themes requires a facet declaration"
            )));
        }
        let panel_themes = panel_themes::read(fields, path)?;
        let facet_shrink = fields
            .get("facet_shrink")
            .map(|value| bool::decode(value, None))
            .transpose()?;
        let root_size = field(fields, "size", Some(RootRequest::Natural))?;
        let raw_overlay = field(fields, "raw_overlay", Some(RawOverlay::default()))?;
        let regression_band = field(fields, "regression_band", Some(RegressionBand::default()))?;
        let line_path_style = field(fields, "line_path_style", Some(LinePathStyle::default()))?;
        let stem_head = field(fields, "stem_head", Some(StemHead::default()))?;
        let stem_orientation = field(
            fields,
            "orientation",
            Some(if matches!(kind, PlotKind::Eventplot | PlotKind::Dotplot) {
                crate::coordinates::Orientation::Horizontal
            } else {
                crate::coordinates::Orientation::Vertical
            }),
        )?;
        let rug_side = field(
            fields,
            "rug_side",
            Some(crate::coordinates::AxisSide::Bottom),
        )?;
        let rug_length: Option<crate::theme::RelativeSpacing> =
            field(fields, "rug_length", Some(None))?;
        let rug_baseline = field(fields, "rug_baseline", Some(RugBaseline::default()))?;
        let event_length: Option<crate::theme::RelativeSpacing> =
            field(fields, "event_length", Some(None))?;
        let dotplot_explicit_binning = fields.contains_key("binning");
        let dotplot_binning: crate::plots::DotplotBinning = field(
            fields,
            "binning",
            Some(crate::plots::DotplotBinning::default()),
        )?;
        let dotplot_explicit_bin_scope = fields.contains_key("bin_scope");
        let dotplot_bin_scope: DistributionScope =
            field(fields, "bin_scope", Some(DistributionScope::Group))?;
        let dotplot_quantiles: Option<usize> = field(fields, "quantiles", Some(None))?;
        let dotplot_explicit_layout = fields.contains_key("layout");
        let dotplot_layout: crate::plots::QuantileDotLayout = field(
            fields,
            "layout",
            Some(crate::plots::QuantileDotLayout::default()),
        )?;
        let dotplot_stack_direction: crate::plots::StackDirection = field(
            fields,
            "stack_direction",
            Some(crate::plots::StackDirection::default()),
        )?;
        let dotplot_size: f64 = field(fields, "dot_size", Some(1.0))?;
        let dotplot_stack_ratio: f64 = field(fields, "stack_ratio", Some(1.0))?;
        let timeline_overlap = field(fields, "overlap", Some(TimelineOverlap::default()))?;
        let euler_spec = (kind == PlotKind::Euler)
            .then(|| euler::read(fields))
            .transpose()?;
        let upset_intersection_mode = field(
            fields,
            "intersection_mode",
            Some(crate::plots::IntersectionMode::default()),
        )?;
        let upset_sort_by = field(
            fields,
            "sort_by",
            Some(crate::plots::IntersectionSort::default()),
        )?;
        let upset_min_intersection: Option<crate::plots::SetThreshold> =
            field(fields, "min_intersection", Some(None))?;
        let upset_max_intersections: Option<usize> =
            field(fields, "max_intersections", Some(None))?;
        if upset_max_intersections == Some(0) {
            return Err(invalid("max_intersections must be positive (at least 1)"));
        }
        let upset_include_outside: bool = field(fields, "include_outside", Some(false))?;
        let upset_include_empty_subsets: bool =
            field(fields, "include_empty_subsets", Some(false))?;
        let upset_missing = field(
            fields,
            "missing",
            Some(crate::plots::SetMissingPolicy::default()),
        )?;
        let ohlc_style = field(fields, "style", Some(OhlcStyle::default()))?;
        let calendar_week_start = field(fields, "week_start", Some(WeekStart::default()))?;
        let calendar_month_borders: bool = field(fields, "month_borders", Some(true))?;
        let calendar_aggregate: Option<CalendarAggregate> = field(fields, "aggregate", Some(None))?;
        let calendar_timezone: Option<crate::data::TimeZone> =
            match field::<Option<String>>(fields, "timezone", Some(None))? {
                None => None,
                Some(raw) => Some(parse_calendar_timezone(&raw)?),
            };
        let calendar_locale: Option<String> =
            match field::<Option<String>>(fields, "locale", Some(None))? {
                None => None,
                Some(raw) => Some(crate::coordinates::time::concise::validate_bcp47_locale(
                    &raw,
                )?),
            };
        let calendar_show_values: bool = field(fields, "show_values", Some(false))?;
        let position = field(fields, "position", Some(crate::plots::Positions::default()))?;
        let connection: Option<ConnectionTemplate> = field(fields, "connection", Some(None))?;
        let gaps = field(fields, "gaps", Some(crate::plots::GapPolicy::default()))?;
        let step_where = field(
            fields,
            "step_where",
            Some(crate::plots::StepWhere::default()),
        )?;
        let horizon = crate::plots::fills::HorizonSpec {
            bands: field(fields, "bands", Some(4))?,
            width: field(fields, "band_width", Some(None))?,
            unit: fields
                .get("band_width_unit")
                .map(crate::recipe::units::decode_unit)
                .transpose()?,
            negative: field(
                fields,
                "negative",
                Some(crate::plots::HorizonNegative::Mirror),
            )?,
            saturate: field(fields, "saturate", Some(false))?,
        };
        horizon.validate()?;
        let fill_interpolate = field(
            fields,
            "interpolate",
            Some(crate::plots::FillInterpolate::default()),
        )?;
        let fill_condition: Option<FillConditionChoice> = field(fields, "condition", Some(None))?;
        let stairs_orientation = field(fields, "stairs_orientation", Some(Orientation::Vertical))?;
        let stairs_fill = field(fields, "stairs_fill", Some(false))?;
        let stairs_close_chord = field(fields, "stairs_close_chord", Some(false))?;
        let interaction_connectors = fields
            .get("interaction_connectors")
            .map(|value| bool::decode(value, None))
            .transpose()?;
        let legend_composition = field(
            fields,
            "legend_composition",
            Some(LegendComposition::default()),
        )?;
        let bar_controls = crate::recipe::bar_controls::read(
            fields,
            path,
            binding.as_deref().or(fallback),
            requirements,
        )?;
        let bar_labels = crate::recipe::bar_labels::read(
            fields,
            path,
            binding.as_deref().or(fallback),
            requirements,
        )?;
        let histogram_bins = field(fields, "histogram_bins", Some(HistogramBins::default()))?;
        let histogram_space = field(
            fields,
            "histogram_bin_space",
            Some(crate::stats::BinSpace::Data),
        )?;
        let histogram_measure = field(
            fields,
            "histogram_bin_measure",
            Some(crate::stats::BinMeasure::Data),
        )?;
        let histogram_bin_closure = field(
            fields,
            "histogram_bin_closure",
            Some(crate::stats::BinClosure::Left),
        )?;
        let histogram_cumulative = field(
            fields,
            "histogram_cumulative",
            Some(crate::stats::Cumulative::Off),
        )?;
        let histogram_stat = field(fields, "histogram_stat", Some(None::<HistogramStat>))?;
        let histogram_kde_overlay = field(
            fields,
            "histogram_kde_overlay",
            Some(None::<crate::spec::KdeOverlay>),
        )?;
        let histogram_element = field(
            fields,
            "histogram_element",
            Some(crate::spec::HistogramElement::default()),
        )?;
        let density_kernel = field(fields, "density_kernel", Some(Kernel::Gaussian))?;
        let density_bandwidth = field(fields, "density_bandwidth", Some(Bandwidth::default()))?;
        let density_adjust = field(fields, "density_adjust", Some(1.0))?;
        let mut density_sample_options = super::description::SampleDensityOptions::empty();
        if kind == PlotKind::Density {
            for (key, flag) in [
                (
                    "density_kernel",
                    super::description::SampleDensityOptions::KERNEL,
                ),
                (
                    "density_bandwidth",
                    super::description::SampleDensityOptions::BANDWIDTH,
                ),
                (
                    "density_adjust",
                    super::description::SampleDensityOptions::ADJUST,
                ),
                (
                    "density_support",
                    super::description::SampleDensityOptions::SUPPORT,
                ),
                (
                    "density_boundary",
                    super::description::SampleDensityOptions::BOUNDARY,
                ),
                (
                    "density_support_norm",
                    super::description::SampleDensityOptions::SUPPORT_NORM,
                ),
                (
                    "density_cumulative",
                    super::description::SampleDensityOptions::CUMULATIVE,
                ),
                (
                    "density_grid_scope",
                    super::description::SampleDensityOptions::GRID_SCOPE,
                ),
                (
                    "density_normalization",
                    super::description::SampleDensityOptions::NORMALIZATION,
                ),
            ] {
                if fields.contains_key(key) {
                    density_sample_options |= flag;
                }
            }
            if root
                .as_table_like()
                .is_some_and(|t| t.contains_key("curve"))
                && !density_sample_options.is_empty()
            {
                return Err(invalid(format!(
                    "{path}: supplied density curves do not accept sample option(s): {}",
                    density_sample_options.names()
                )));
            }
        }
        let histogram_bin_scope = field(
            fields,
            "histogram_bin_scope",
            Some(DistributionScope::Panel),
        )?;
        let density_grid_scope =
            field(fields, "density_grid_scope", Some(DistributionScope::Group))?;
        let distribution_normalization = field(
            fields,
            match kind {
                PlotKind::Histogram => "histogram_normalization",
                PlotKind::Ecdf => "ecdf_normalization",
                _ => "density_normalization",
            },
            Some(DistributionNormalization::WithinGroup),
        )?;
        let ecdf_complementary = fields
            .get("ecdf_complementary")
            .map(|item| bool::decode(item, None))
            .transpose()?;
        let ecdf_tail = fields
            .get("ecdf_tail")
            .map(|item| EcdfTail::decode(item, None))
            .transpose()?;
        if ecdf_complementary.is_some() && ecdf_tail.is_some() {
            return Err(invalid(
                "ecdf_complementary and ecdf_tail are mutually exclusive tail declarations",
            ));
        }
        let ecdf_stat = field(fields, "ecdf_stat", Some(EcdfStat::Proportion))?;
        let summary_line_spec = crate::stats::grouped::SummarySpec {
            statistic: field(
                fields,
                "summary_statistic",
                Some(crate::stats::Summary::Mean),
            )?,
            interval: field(
                fields,
                "summary_interval",
                Some(crate::stats::DisplayInterval::None),
            )?,
            omit_null: field(fields, "summary_omit_null", Some(false))?,
            output_unit: fields
                .get("summary_output_unit")
                .map(|item| {
                    let text = String::decode(item, None)?;
                    crate::units::Unit::parse(&text)
                })
                .transpose()?,
        };
        let density_domain = DensityDomain {
            support: fields
                .get("density_support")
                .map(|item| {
                    let [lo, hi]: [f64; 2] = Vec::<f64>::decode(item, None)?
                        .try_into()
                        .map_err(|_| invalid("density_support requires two coordinates"))?;
                    Ok::<_, crate::Error>((lo, hi))
                })
                .transpose()?,
            boundary: field(fields, "density_boundary", Some(DensityBoundary::default()))?,
            norm: field(fields, "density_support_norm", Some(SupportNorm::default()))?,
            cumulative: field(fields, "density_cumulative", Some(false))?,
        };
        measurements::validate_axes(
            &axes,
            measurements::AxisUnitContext {
                kind,
                axis_order,
                fills: position.fills(),
                share_axis,
                difference_axis: centered_response.then(|| axis_order.pair([0, 1])[1]),
                density_cumulative: density_domain.cumulative,
            },
        )?;
        let boxplot_spec = crate::spec::BoxplotSpec {
            quartile_method: fields
                .contains_key("boxplot_quartile_method")
                .then(|| field(fields, "boxplot_quartile_method", None))
                .transpose()?,
            whiskers: fields
                .contains_key("boxplot_whiskers")
                .then(|| field(fields, "boxplot_whiskers", None))
                .transpose()?,
            auto_range: fields
                .contains_key("boxplot_auto_range")
                .then(|| field(fields, "boxplot_auto_range", None))
                .transpose()?,
            notch: fields
                .contains_key("boxplot_notch")
                .then(|| field(fields, "boxplot_notch", None))
                .transpose()?,
            show_means: field(fields, "boxplot_show_means", Some(false))?,
            mean_style: field(
                fields,
                "boxplot_mean_style",
                Some(crate::plots::BoxMeanStyle::Point),
            )?,
            fliers: field(fields, "boxplot_fliers", Some(crate::plots::BoxFliers::All))?,
        };
        let boxenplot_spec = crate::spec::BoxenplotSpec {
            k_depth: fields
                .contains_key("boxenplot_k_depth")
                .then(|| field(fields, "boxenplot_k_depth", None))
                .transpose()?,
            width_method: field(
                fields,
                "boxenplot_width_method",
                Some(crate::plots::BoxenWidthMethod::Exponential),
            )?,
            show_fliers: field(fields, "boxenplot_show_fliers", Some(true))?,
        };
        let violin_gap = field(fields, "violin_gap", Some(0.0_f64))?;
        if !violin_gap.is_finite() || !(0.0..1.0).contains(&violin_gap) {
            return Err(invalid("violin_gap must be finite and in [0, 1)"));
        }
        let violin_series_order: Option<Vec<String>> = fields
            .get("violin_series_order")
            .map(|item| Vec::<String>::decode(item, None))
            .transpose()?;
        let violin_quantiles = crate::spec::ViolinSpec::quantile_levels(field(
            fields,
            "violin_quantiles",
            Some(Vec::<f64>::new()),
        )?)
        .map_err(|e| invalid(e.to_string()))?;
        let violin_spec = crate::spec::ViolinSpec {
            side: field(fields, "violin_side", Some(crate::plots::ViolinSide::Both))?,
            inner: field(
                fields,
                "violin_inner",
                Some(crate::plots::ViolinInner::Auto),
            )?,
            normalization: field(
                fields,
                "violin_normalization",
                Some(crate::plots::ViolinNormalization::Width),
            )?,
            profile_scope: field(
                fields,
                "violin_profile_scope",
                Some(DistributionScope::Panel),
            )?,
            grid_scope: fields
                .contains_key("violin_grid_scope")
                .then(|| field(fields, "violin_grid_scope", None))
                .transpose()?,
            gap: violin_gap,
            orientation: field(
                fields,
                "violin_orientation",
                Some(crate::coordinates::Orientation::Vertical),
            )?,
            series_order: violin_series_order,
            show_means: field(fields, "violin_show_means", Some(false))?,
            show_extrema: field(fields, "violin_show_extrema", Some(false))?,
            show_medians: field(fields, "violin_show_medians", Some(false))?,
            quantiles: violin_quantiles,
        };
        let ridgeline_overlap: f64 = field(fields, "ridgeline_overlap", Some(0.5))?;
        if !ridgeline_overlap.is_finite() || !(0.0..1.0).contains(&ridgeline_overlap) {
            return Err(invalid("ridgeline_overlap must be finite and in [0, 1)"));
        }
        let ridgeline_series_order: Option<Vec<String>> =
            field(fields, "ridgeline_series_order", Some(None))?;
        if let Some(order) = &ridgeline_series_order {
            if order.is_empty() {
                return Err(invalid(
                    "ridgeline_series_order requires at least one level",
                ));
            }
            let mut seen = std::collections::HashSet::new();
            for level in order {
                if !seen.insert(level.as_str()) {
                    return Err(invalid(format!(
                        "ridgeline_series_order: duplicate level {level:?}"
                    )));
                }
            }
        }
        let ridgeline_spec = crate::spec::RidgelineSpec {
            overlap: ridgeline_overlap,
            normalization: field(
                fields,
                "ridgeline_normalization",
                Some(crate::plots::ViolinNormalization::Area),
            )?,
            profile_scope: field(
                fields,
                "ridgeline_profile_scope",
                Some(DistributionScope::Panel),
            )?,
            grid_scope: fields
                .contains_key("ridgeline_grid_scope")
                .then(|| field(fields, "ridgeline_grid_scope", None))
                .transpose()?,
            series_order: ridgeline_series_order,
        };
        let errorbar_caps = match fields.get("errorbar_caps") {
            None => crate::plots::ErrorbarCaps::Theme,
            Some(item) => {
                if let Some(s) = item.as_str() {
                    match s {
                        "theme" => crate::plots::ErrorbarCaps::Theme,
                        "none" => crate::plots::ErrorbarCaps::None,
                        _ => return Err(invalid("errorbar_caps must be \"theme\", \"none\", or a positive CSS px length")),
                    }
                } else {
                    crate::plots::ErrorbarCaps::px(f64::decode(item, None)?)?
                }
            }
        };
        let errorbar_arm_width = field::<Option<f64>>(fields, "errorbar_arm_width", Some(None))?
            .map(|w| crate::spec::ErrorbarSpec::validate_stroke_width("arm_width", w))
            .transpose()?;
        let errorbar_cap_width = field::<Option<f64>>(fields, "errorbar_cap_width", Some(None))?
            .map(|w| crate::spec::ErrorbarSpec::validate_stroke_width("cap_width", w))
            .transpose()?;
        let errorbar_spec = crate::spec::ErrorbarSpec {
            center: field(
                fields,
                "errorbar_center",
                Some(crate::plots::ErrorbarCenter::default()),
            )?,
            caps: errorbar_caps,
            arm_order: field(
                fields,
                "errorbar_arm_order",
                Some(crate::plots::ErrorbarArmOrder::default()),
            )?,
            arm_color: field(fields, "errorbar_arm_color", Some(None))?,
            arm_width: errorbar_arm_width,
            arm_pattern: field(fields, "errorbar_arm_pattern", Some(None))?,
            cap_width: errorbar_cap_width,
        };
        let qq_line = field(fields, "qq_line", Some(QqLine::default()))?;
        let point_outline_visible = field(fields, "point_outline_visible", Some(true))?;
        let legend_content = field(
            fields,
            "legend_content",
            Some(crate::guides::LegendContent::default()),
        )?;
        let legend_policy = field(fields, "legend", Some(LegendPolicy::Automatic))?;
        let heatmap_layout = field(fields, "heatmap_layout", Some(HeatmapLayout::default()))?;
        let native_scale = field(fields, "native_scale", Some(false))?;
        let category_order = field(fields, "category_order", Some(CategoryOrder::default()))?;
        let x_order = field(fields, "x_order", Some(CategoryOrder::default()))?;
        let y_order = field(fields, "y_order", Some(CategoryOrder::default()))?;
        let color_by_sign = field(fields, "color_by_sign", Some(false))?;
        let zero_line = field(fields, "zero_line", Some(false))?;
        let markers_visible = field(
            fields,
            "markers_visible",
            Some(kind.markers_visible_by_default()),
        )?;
        let coefficient_reference_line = field(fields, "coefficient_reference_line", Some(None))?;
        let aspect = fields
            .get("aspect")
            .map(crate::coordinates::Aspect::from_recipe_item)
            .transpose()?
            .unwrap_or(crate::coordinates::Aspect::Auto);
        let drawing_axes: Vec<crate::coordinates::AxisRef> = fields
            .get("drawing_axes")
            .map(|it| Codec::decode(it, None))
            .transpose()?
            .unwrap_or_default();
        let secondary_axes = read_secondary_axes(fields.get("secondary_axes"))?;
        let (labels, grid_rows) = if let Some(item) = fields.get("labels") {
            read_labels(
                item,
                path,
                binding.as_deref().or(fallback),
                mode == Some(plot_input::CollectionMode::Grid),
                requirements,
            )?
        } else {
            Default::default()
        };
        let band = if let Some(band) = fields.get("band") {
            let group = Group::new(
                band,
                &grammar::names(BAND_FIELDS),
                format!("{path}.band"),
                &domain,
                fallback,
                requirements,
            )?;
            let mut group = if rectangular {
                group.rectangular(path)
            } else {
                group
            };
            Some((
                group.required("lower", BindingValueType::Numeric)?,
                group.required("upper", BindingValueType::Numeric)?,
            ))
        } else {
            None
        };
        let band_levels = if let Some(bl) = fields.get("band_levels") {
            if band.is_some() {
                return Err(Error::Data(
                    format!("{path}: cannot specify both band and band_levels on the same plot")
                        .into(),
                ));
            }
            Some(crate::recipe::interval_bands::parse(
                bl,
                &format!("{path}.band_levels"),
                &domain,
                fallback,
                requirements,
            )?)
        } else {
            None
        };
        let normal_band = if let Some(nb) = fields.get("normal_band") {
            Some(crate::recipe::normal_band::parse(
                nb,
                &format!("{path}.normal_band"),
                &domain,
                fallback,
                rectangular,
                requirements,
            )?)
        } else {
            None
        };
        let text_layouts = field(
            fields,
            "text_layouts",
            Some(crate::text::roles::TextRoles::default()),
        )?;
        let panel_text_annotations = field(fields, "panel_text_annotations", Some(Vec::new()))?;
        let heatmap_null_row_annotations =
            field(fields, "heatmap_null_row_annotations", Some(Vec::new()))?;
        let waffle = crate::input::waffle::WaffleSpec::read(fields)?;
        let waterfall_labels = field(fields, "waterfall_labels", Some(None))?;
        let waterfall_display = crate::spec::WaterfallDisplayOptions::read(fields)?;
        let stage_funnel_display = crate::spec::StageFunnelDisplayOptions::read(fields)?;
        let stage_value_format =
            read_format(fields, "stage_value_format")?.map(std::sync::Arc::new);
        let stage_percent_format =
            read_format(fields, "stage_percent_format")?.map(std::sync::Arc::new);
        let color_label_format =
            read_format(fields, "color_label_format")?.map(std::sync::Arc::new);
        let estimate_labels = field(fields, "estimate_labels", Some(false))?;
        let estimate_label_format =
            read_format(fields, "estimate_label_format")?.map(std::sync::Arc::new);
        let bar_label_format = read_format(fields, "bar_label_format")?.map(std::sync::Arc::new);
        let total_format = read_format(fields, "total_format")?.map(std::sync::Arc::new);
        let indicator_unit = fields
            .get("unit")
            .map(crate::recipe::units::decode_unit)
            .transpose()?;
        let indicator_reference_unit = fields
            .get("reference_unit")
            .map(crate::recipe::units::decode_unit)
            .transpose()?;
        let indicator_target_unit = fields
            .get("target_unit")
            .map(crate::recipe::units::decode_target)
            .transpose()?;
        let number_format = read_format(fields, "number_format")?.map(std::sync::Arc::new);
        let delta_format = read_format(fields, "delta_format")?.map(std::sync::Arc::new);
        let heatmap_annotations = field(fields, "heatmap_annotations", Some(false))?;
        let proportion_format = read_format(fields, "proportion_format")?.map(std::sync::Arc::new);
        let cell_value_format = read_format(fields, "cell_value_format")?.map(std::sync::Arc::new);
        let alpha_label_formats = [
            read_format(fields, "point_alpha_label_format")?.map(std::sync::Arc::new),
            read_format(fields, "line_alpha_label_format")?.map(std::sync::Arc::new),
            read_format(fields, "fill_alpha_label_format")?.map(std::sync::Arc::new),
        ];
        let matrix_units = matrix_units::read(fields.get(matrix_units::FIELD))?;
        let matrix_tick_formats = matrix_numbers::read(fields.get(matrix_numbers::FIELD))?;
        let table = (kind == PlotKind::Table)
            .then(|| crate::recipe::table::read(fields, path, binding.as_deref(), requirements))
            .transpose()?;
        let labels_at =
            point_labels::read(fields, path, &domain, binding.as_deref(), requirements)?;
        let guides: Vec<crate::elements::GuideSpec> = field(fields, "guides", Some(Vec::new()))?;
        let additional = extras::read(
            kind,
            mode,
            fields,
            path,
            binding.as_deref().or(fallback),
            fallback,
            inputs,
        )?;
        let apply_v04 = overrides::read_plot_v04(
            fields,
            path,
            &domain,
            rectangular,
            binding.as_deref().or(fallback),
            fallback,
            inputs,
        )?;
        let strips = marginal::read(fields.get("marginal"), path, &domain, fallback, inputs)?;
        let upset_attributes = upset::read(
            fields.get("attribute_panels"),
            path,
            &domain,
            fallback,
            inputs,
        )?;
        let matrix =
            matrix::read(fields.get("matrix"), path, &domain, fallback, inputs)?.map(Box::new);
        let insets = insets::Plan::read(fields, path, fallback, inputs)?;
        let connectors = connector::read_list(fields.get("connectors"), path, inputs)?;
        let components = components::read(
            fields.get("components"),
            path,
            fallback,
            inputs,
            connectors.len(),
        )?;
        let axis_path = (axis_order == AxisOrder::Transposed).then(|| format!("{path}.axis_order"));
        let configure = Box::new(
            move |description: &mut PlotDescription, resolver: &mut Resolver<'_>| {
                description.alt_text = alt_text;
                description.title = title;
                description.subtitle = subtitle;
                description.root_size = root_size;
                description.facet_shrink = facet_shrink;
                description.raw_overlay = raw_overlay;
                description.regression_band = regression_band;
                description.stack = stack;
                description.line_path_style = line_path_style;
                description.line_connection = connection.map(Box::new);
                description.gaps = gaps;
                description.step_where = step_where;
                description.payload_mut().stairs_orientation = stairs_orientation;
                description.payload_mut().stairs_fill = stairs_fill;
                description.payload_mut().stairs_close_chord = stairs_close_chord;
                description.interaction_connectors = interaction_connectors;
                description.legend_composition = legend_composition;
                matrix_numbers::install(description, matrix_tick_formats)?;
                for (key, units) in matrix_units {
                    description.edit_matrix_units(key, |u| *u = units)?;
                }
                bar_controls.install(description, resolver)?;
                let payload = description.payload_mut();
                payload.stem_head = stem_head;
                if kind == PlotKind::Errorbar {
                    payload.errorbar = errorbar_spec;
                }
                if kind == PlotKind::Stem {
                    let crate::input::PlotInput::Stem { orientation, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected a stem input"));
                    };
                    *orientation = stem_orientation;
                } else if kind == PlotKind::Strip {
                    let crate::input::PlotInput::Strip { orientation, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected a strip input"));
                    };
                    *orientation = stem_orientation;
                } else if matches!(
                    kind,
                    PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
                ) {
                    payload.fill_orientation = stem_orientation;
                    payload.fill_interpolate = fill_interpolate;
                    if kind == PlotKind::Horizon {
                        payload.horizon = horizon;
                    }
                    if let Some(choice) = fill_condition {
                        let crate::input::PlotInput::FillBetween { condition, .. } =
                            std::sync::Arc::make_mut(&mut payload.input)
                        else {
                            return Err(invalid("expected a fill_between input"));
                        };
                        if matches!(condition, Some(crate::plots::FillCondition::Mask(_))) {
                            return Err(invalid(
                                "fill_between: choose either condition or where, not both",
                            ));
                        }
                        *condition = Some(match choice {
                            FillConditionChoice::Above => crate::plots::FillCondition::Above,
                            FillConditionChoice::Below => crate::plots::FillCondition::Below,
                        });
                    }
                }
                if kind == PlotKind::Rugplot {
                    crate::plots::rugplot::validate_rug_length(rug_length.as_ref())?;
                    rug_baseline.validate()?;
                    payload.rug_length = rug_length;
                    payload.rug_baseline = rug_baseline;
                    let crate::input::PlotInput::Rugplot { side, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected a rugplot input"));
                    };
                    *side = rug_side;
                }
                if kind == PlotKind::Eventplot {
                    crate::plots::eventplot::validate_event_length(event_length.as_ref())?;
                    payload.event_length = event_length;
                    let crate::input::PlotInput::Eventplot { orientation, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected an eventplot input"));
                    };
                    *orientation = stem_orientation;
                }
                if kind == PlotKind::Dotplot {
                    payload.dotplot = crate::input::dotplot::DotplotSpec {
                        binning: dotplot_binning,
                        explicit_binning: dotplot_explicit_binning,
                        bin_scope: dotplot_bin_scope,
                        explicit_bin_scope: dotplot_explicit_bin_scope,
                        quantiles: dotplot_quantiles,
                        layout: dotplot_layout,
                        explicit_layout: dotplot_explicit_layout,
                        stack_direction: dotplot_stack_direction,
                        dot_size: dotplot_size,
                        stack_ratio: dotplot_stack_ratio,
                        orientation: stem_orientation,
                    };
                    let crate::input::PlotInput::Dotplot(ref input) = *payload.input else {
                        return Err(invalid("expected a dotplot input"));
                    };
                    payload
                        .dotplot
                        .validate(input, payload.source_rows.as_ref())?;
                }
                if kind == PlotKind::Timeline {
                    let crate::input::PlotInput::Timeline {
                        start,
                        lanes,
                        lane_extent,
                        overlap,
                        ..
                    } = std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected a timeline input"));
                    };
                    crate::input::timeline::validate_lane_placement(
                        start.len(),
                        lanes.as_ref(),
                        lane_extent.as_ref(),
                        timeline_overlap,
                    )?;
                    *overlap = timeline_overlap;
                }
                if let Some(euler) = &euler_spec {
                    let crate::input::PlotInput::Euler {
                        spec, membership, ..
                    } = std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected Euler input"));
                    };
                    if let Some(g) = &euler.boundaries {
                        crate::plots::euler::validate_keys(membership, g)?;
                    }
                    *spec = euler.clone();
                }
                if kind == PlotKind::Upset {
                    let crate::input::PlotInput::Upset { spec, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected an UpSet input"));
                    };
                    spec.intersection_mode = upset_intersection_mode;
                    spec.sort_by = upset_sort_by;
                    spec.min_intersection = upset_min_intersection;
                    spec.max_intersections = upset_max_intersections;
                    spec.include_outside = upset_include_outside;
                    spec.include_empty_subsets = upset_include_empty_subsets;
                    spec.missing = upset_missing;
                }
                if kind == PlotKind::Ohlc {
                    let crate::input::PlotInput::Ohlc { style, .. } =
                        std::sync::Arc::make_mut(&mut payload.input)
                    else {
                        return Err(invalid("expected an ohlc input"));
                    };
                    *style = ohlc_style;
                }
                if kind == PlotKind::CalendarHeatmap {
                    payload.calendar_week_start = calendar_week_start;
                    payload.calendar_month_borders = calendar_month_borders;
                    payload.calendar_aggregate = calendar_aggregate;
                    payload.calendar_timezone = calendar_timezone;
                    payload.calendar_locale = calendar_locale;
                    payload.calendar_show_values = calendar_show_values;
                }
                payload.position = position;
                payload.caption = caption;
                payload.series_key = series_key;
                payload.x_label = x_label;
                payload.y_label = y_label;
                payload.color_label = color_label;
                payload.raincloud_hue_label = raincloud_hue_label;
                payload.theme = theme;
                payload.default_theme = default_theme;
                payload.source_rows = rows.map(|value| value.source_rows(resolver)).transpose()?;
                payload.hue = hue.map(|value| value.discrete_keys(resolver)).transpose()?;
                payload.series = series.map(|value| value.category(resolver)).transpose()?;
                payload.group = groups
                    .map(|value| value.discrete_keys(resolver))
                    .transpose()?;
                payload.markers_at = marker_slots
                    .map(|rule| rule.build(resolver))
                    .transpose()?
                    .map(crate::elements::MarkerSelection::Slots)
                    .or_else(|| marker_distance.map(crate::elements::MarkerSelection::Distance));
                payload.interval_selection =
                    intervals.map(|rule| rule.build(resolver)).transpose()?;
                payload.axis_interval_selections = [
                    x_intervals.map(|rule| rule.build(resolver)).transpose()?,
                    y_intervals.map(|rule| rule.build(resolver)).transpose()?,
                ];
                payload.highlight_cells =
                    highlight.map(|value| value.boolean(resolver)).transpose()?;
                let mask = if let Some(table) = keyed_mask {
                    crate::data::CellInput::Keyed(table.build(resolver)?)
                } else {
                    crate::data::CellInput::Aligned(
                        display_mask.map(|v| v.boolean(resolver)).transpose()?,
                    )
                };
                payload.display_mask = payload.input.bind_mask(mask)?;
                let cell_labels = if let Some(table) = keyed_annotation {
                    crate::data::CellInput::Keyed(table.build(resolver)?)
                } else {
                    crate::data::CellInput::Aligned(
                        annotation
                            .map(|value| match annotation_type {
                                BindingValueType::TextValues => resolver
                                    .literal_text(&value.reference)
                                    .map(crate::AnnotationValues::Text)
                                    .map_err(|e| value.context(e)),
                                _ => value
                                    .numeric(resolver)
                                    .map(crate::AnnotationValues::Numeric),
                            })
                            .transpose()?,
                    )
                };
                payload.annotation_values = payload.input.bind_annotations(cell_labels)?;
                payload.histogram_bins = histogram_bins;
                payload.histogram_stat = histogram_stat;
                payload.histogram_kde_overlay = histogram_kde_overlay;
                payload.histogram_element = histogram_element;
                payload.histogram_cumulative = histogram_cumulative;
                payload.histogram_bin_closure = histogram_bin_closure;
                payload.histogram_space = histogram_space;
                payload.histogram_measure = histogram_measure;
                payload.density_kernel = density_kernel;
                payload.density_bandwidth = density_bandwidth;
                payload.density_adjust = density_adjust;
                payload.density_grid_scope = density_grid_scope;
                payload.distribution_normalization = distribution_normalization;
                payload.histogram_bin_scope = histogram_bin_scope;
                payload.density_domain = density_domain;
                payload.density_sample_options = density_sample_options;
                payload.ecdf_tail = ecdf_tail;
                payload.ecdf_complementary = ecdf_complementary;
                payload.ecdf_stat = ecdf_stat;
                payload.boxplot = boxplot_spec;
                payload.boxenplot = boxenplot_spec;
                payload.violin = violin_spec;
                payload.ridgeline = ridgeline_spec;
                payload.summary_line_spec = summary_line_spec;
                payload.qq_line = qq_line;
                payload.point_outline_visible = point_outline_visible;
                payload.legend_policy = legend_policy;
                payload.legend_content = legend_content;
                payload.heatmap_layout = heatmap_layout;
                payload.native_scale = native_scale;
                payload.category_orders = super::CategoryOrders {
                    primary: category_order,
                    x: x_order,
                    y: y_order,
                };
                payload.color_by_sign = color_by_sign;
                payload.zero_line = zero_line;
                payload.markers_visible = markers_visible;
                payload.coefficient_reference_line = coefficient_reference_line;
                payload.aspect = aspect;
                payload.labels = labels;
                if let Some(rows) = grid_rows {
                    let (values, displays) = resolver
                        .grid_row_labels(&rows.reference)
                        .map_err(|err| rows.context(err))?;
                    payload.labels =
                        std::mem::take(&mut payload.labels).restore_grid_rows(values, displays)?;
                }
                if mode == Some(plot_input::CollectionMode::Grid) {
                    let crate::input::PlotInput::Heatmap { fill, .. } = payload.input.as_ref()
                    else {
                        unreachable!("validated grid mode")
                    };
                    payload
                        .labels
                        .validate_grid_labels(fill.get_source().selected_shape())?;
                }
                payload.text_layouts = text_layouts;
                payload.heatmap_null_row_annotations = heatmap_null_row_annotations;
                payload.waffle = waffle;
                if let crate::input::PlotInput::Waffle(input) = payload.input.as_ref() {
                    if payload.waffle.unit_value.is_some() && payload.waffle.unit.is_none() {
                        payload.waffle.unit = input
                            .mass_values()
                            .and_then(crate::NumericValues::get_unit)
                            .cloned();
                    }
                    payload.waffle.validate(input)?;
                }
                payload.waterfall_labels = waterfall_labels;
                payload.waterfall_display = waterfall_display;
                payload.color_label_format = color_label_format;
                payload.estimate_labels = estimate_labels;
                payload.estimate_label_format = estimate_label_format;
                payload.bar_labels = bar_labels.map(|plan| plan.resolve(resolver)).transpose()?;
                payload.bar_label_format = bar_label_format;
                payload.total_format = total_format;
                payload.stage_funnel_display = stage_funnel_display;
                payload.stage_value_format = stage_value_format;
                payload.stage_percent_format = stage_percent_format;
                payload.indicator = crate::plots::indicator::IndicatorSpec {
                    unit: indicator_unit,
                    reference_unit: indicator_reference_unit,
                    target_unit: indicator_target_unit,
                    number_format,
                    delta_format,
                };
                payload.heatmap_annotations = heatmap_annotations;
                payload.proportion_format = proportion_format;
                payload.cell_value_format = cell_value_format;
                payload.alpha_label_formats = alpha_label_formats;
                // Axis declarations and authored geometry are already physical.
                payload.axis_order = axis_order;
                payload.axes = axes;
                payload.drawing_axes = drawing_axes;
                payload.drawing_editable = drawing_editable;
                payload.primary_present = primary_present;
                if !primary_present {
                    payload.layer_draw_order.clear();
                }
                payload.secondary_axes = secondary_axes;
                payload.coordinates = coordinates;
                payload.line_band = band
                    .map(|(lower, upper)| {
                        Ok::<_, crate::Error>(crate::input::SuppliedIntervals::Single(
                            crate::spec::Bounds::new(
                                lower.numeric(resolver)?,
                                upper.numeric(resolver)?,
                            ),
                        ))
                    })
                    .transpose()?;
                if let Some(band_levels) = band_levels {
                    let center_keys = description.supplied_interval_center_keys()?;
                    let bands = band_levels.resolve(resolver, &center_keys)?;
                    description.payload_mut().line_band =
                        Some(crate::input::SuppliedIntervals::Levels(bands));
                }
                if let Some(normal_band) = normal_band {
                    let resolved = normal_band.resolve(resolver)?;
                    description.payload_mut().normal_band = Some(resolved);
                }
                for (side, key) in ["x", "y"].into_iter().enumerate() {
                    if description.payload.axes[side].units.is_some() {
                        description.reduction_unit(side)?;
                        description
                            .edit_units(side, |_| {})
                            .map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
                    } else {
                        description.capture_axis_config(side);
                    }
                }
                if let Some(labels) = labels_at {
                    labels.apply(resolver, |values, options| {
                        description.bind_point_labels(values, options)
                    })?;
                }
                if let Some(plan) = table {
                    plan.install(description, Some(resolver))?;
                }
                additional(description, resolver)?;
                if kind == PlotKind::Horizon {
                    let payload = description.payload_mut();
                    payload.facet = payload.group.clone().map(crate::plots::fills::strips);
                    description.capture_area_baseline_pending();
                }
                description.capture_scale_bars()?;
                description.payload_mut().panel_themes =
                    super::panel_themes::PanelThemes::restore(description, panel_themes)
                        .map_err(|e| e.with_prefix("panel_themes"))?;
                apply_v04(description, resolver)?;
                if let Some(path) = axis_path {
                    description
                        .validate_transposition()
                        .map_err(|e| e.with_prefix(&path))?;
                }
                // Legacy annotations had no slots. Restore the original layer
                // namespace and selectors before allocating new attachments.
                for guide in guides {
                    description.push_guide(guide);
                }
                for note in panel_text_annotations {
                    description.push_panel_annotation(note);
                }
                Ok(())
            },
        );
        Ok(Self {
            formulas: formulas.finish(item, path, &mut inputs.bindings)?,
            kind,
            rectangular,
            binding,
            input,
            panel_rows,
            configure,
            connectors,
            components,
            strips,
            upset_attributes,
            insets,
            matrix,
        })
    }

    pub(crate) fn build(mut self, resolver: &mut Resolver<'_>) -> Result<RecipeFigure> {
        // Install independent producers before selection. In particular an
        // upper/lower Plot may shadow the general rule on every occupied pair.
        for (name, draw) in resolver.panel_regions() {
            let draw = crate::recipe::panel_codec::DrawBlueprint::resolved(draw.clone());
            match self.kind {
                PlotKind::Matrix => self
                    .matrix
                    .get_or_insert_with(matrix::Plan::empty)
                    .add(name, draw)?,
                PlotKind::Marginal => self.strips.push(marginal::Strip::independent(name, draw)?),
                _ => return Err(invalid("independent regions require a composite host")),
            }
        }
        self.build_description(resolver)
            .map(RecipeFigure::from_description)
    }

    pub(crate) fn build_description(self, resolver: &mut Resolver<'_>) -> Result<PlotDescription> {
        self.build_mounted_description(resolver, None)
    }

    pub(crate) fn build_mounted_description(
        self,
        resolver: &mut Resolver<'_>,
        cell: Option<&crate::layout::FacetCell>,
    ) -> Result<PlotDescription> {
        self.formulas.resolve(resolver)?;
        resolver.begin_plot();
        if let Some(rows) = self.panel_rows {
            resolver.gather_plot(rows)?;
        }
        let mut description = PlotDescription::new((self.input)(resolver)?, self.kind);
        description.refresh_dependence_unit()?;
        (self.configure)(&mut description, resolver)?;
        description.refresh_dependence_unit()?;
        if description.kind() == crate::plots::PlotKind::PartialDependence {
            // A new population can remove a reference or change the unit of an auxiliary role.
            crate::plots::DependenceResult::prepare(&description)?;
        }
        resolver.finish_gather();
        // Configuration writes roles directly, including explicit record IDs.
        // Resolve the complete set once, as on native role replacement.
        if description.payload.panel_rows.is_some() {
            description.payload_mut().panel_rows = None;
            description.refresh_panel_rows();
        }
        let payload = description.payload_mut();
        payload.labels = std::mem::take(&mut payload.labels)
            .with_captured_aliases_from(&resolver.take_captured_labels());
        marginal::install(self.strips, &mut description, resolver)?;
        upset::install(self.upset_attributes, &mut description, resolver)?;
        if let Some(matrix) = self.matrix {
            matrix.install(&mut description, resolver)?;
        }
        self.insets.install(&mut description, resolver)?;
        // Both kinds need the rebound facets. Install in public declaration
        // order while retaining each list's own indices for diagnostics.
        let mut components = self.components.into_iter().peekable();
        for (index, link) in self.connectors.into_iter().enumerate() {
            while let Some(component) =
                components.next_if(|component| component.after_connectors == index)
            {
                description = component.install(description, resolver)?;
            }
            let plot = Plot::<crate::kind::Any>::from_recipe_description(description);
            description = link
                .install(resolver, |link| plot.add_connector(link))?
                .into_description();
        }
        for component in components {
            description = component.install(description, resolver)?;
        }
        description.validate_mounted_configuration(self.kind, cell)?;
        Ok(description)
    }
}

const BAND_FIELDS: &[grammar::Field] =
    &[grammar::role("lower", true), grammar::role("upper", true)];

fn band_levels_schema(ctx: &mut Schema) -> serde_json::Value {
    crate::recipe::interval_bands::schema(ctx)
}

const LABEL_KEY_ALIAS: &[grammar::Field] = &[
    grammar::mandatory::<crate::data::RawKey>("key"),
    grammar::mandatory::<String>("source_label"),
    grammar::mandatory::<String>("label"),
];

const LABEL_POSITION_ALIAS: &[grammar::Field] = &[
    grammar::custom("axis", true, |_| grammar::choices(&["x", "y"])),
    grammar::mandatory::<usize>("position"),
    grammar::mandatory::<String>("label"),
];

const LABEL_FIELDS: &[grammar::Field] = &[
    grammar::custom("mode", false, |_| grammar::choices(&["humanized", "raw"])),
    grammar::custom("aliases", false, |ctx| {
        grammar::dictionary(ctx.reference::<String>())
    }),
    grammar::custom("key_aliases", false, |ctx| {
        grammar::array(grammar::record(ctx, LABEL_KEY_ALIAS))
    }),
    grammar::custom("positions", false, |ctx| {
        grammar::array(grammar::record(ctx, LABEL_POSITION_ALIAS))
    }),
    grammar::role("row_labels", false),
    grammar::optional::<Vec<String>>("x_labels"),
    grammar::optional::<Vec<String>>("y_labels"),
];

pub(crate) fn axis_bound_schema(ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "oneOf": [
            ctx.reference::<f64>(),
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["date"],
                "properties": { "date": { "type": "string", "minLength": 1 } }
            },
            crate::recipe::keys::instant_schema(ctx),
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["duration_ns"],
                "properties": { "duration_ns": { "type": "string", "pattern": "^-?[0-9]+$" } }
            }
        ]
    })
}

pub(crate) fn decode_axis_value(item: &Item) -> Result<crate::coordinates::AxisValue> {
    if item.as_table_like().is_some() {
        let key = crate::data::RawKey::decode(item, None)?;
        return match key {
            crate::data::RawKey::Date(date) => Ok(crate::coordinates::AxisValue::Date(date)),
            crate::data::RawKey::Instant(ts) => Ok(crate::coordinates::AxisValue::Instant(ts)),
            crate::data::RawKey::Duration(dur) => Ok(crate::coordinates::AxisValue::Duration(dur)),
            other => Err(invalid(format!(
                "axis position must be numeric, date, timestamp, or duration_ns; got {other:?}"
            ))),
        };
    }
    Ok(crate::coordinates::AxisValue::Numeric(f64::decode(
        item, None,
    )?))
}

pub(crate) fn encode_axis_value(value: &crate::coordinates::AxisValue) -> Result<Value> {
    match value {
        crate::coordinates::AxisValue::Numeric(v) => Ok(v.encode()),
        crate::coordinates::AxisValue::Date(d) => {
            crate::recipe::capture::portable_key(&crate::data::RawKey::Date(*d))
        }
        crate::coordinates::AxisValue::Instant(ts) => {
            crate::recipe::capture::portable_key(&crate::data::RawKey::Instant(ts.clone()))
        }
        crate::coordinates::AxisValue::Duration(d) => {
            crate::recipe::capture::portable_key(&crate::data::RawKey::Duration(*d))
        }
    }
}

const EXACT_TICK_FIELDS: &[grammar::Field] = &[
    grammar::custom("position", true, axis_bound_schema),
    grammar::custom("label", true, Text::recipe_content_schema),
];

const AXIS_FIELDS: &[grammar::Field] = &[
    grammar::custom("source_unit", false, crate::recipe::units::unit_schema),
    grammar::custom("analysis_unit", false, crate::recipe::units::unit_schema),
    grammar::custom("target_unit", false, crate::recipe::units::target_schema),
    grammar::optional::<crate::units::Equivalency>("equivalency"),
    grammar::custom("references", false, measurements::schema),
    grammar::custom("window", false, |ctx| grammar::pair(axis_bound_schema(ctx))),
    grammar::custom("ticks", false, |ctx| {
        grammar::array(grammar::record(ctx, EXACT_TICK_FIELDS))
    }),
    grammar::custom(
        "generation",
        false,
        crate::coordinates::TickGeneration::schema,
    ),
    grammar::custom(
        "time_generation",
        false,
        crate::coordinates::TimeTicks::schema,
    ),
    grammar::custom("format", false, NumericFormat::schema),
    grammar::custom("scale", false, |_| AxisScale::schema()),
    grammar::optional::<bool>("reversed"),
    grammar::custom("breaks", false, |ctx| {
        grammar::array(grammar::pair(ctx.reference::<f64>()))
    }),
    grammar::custom("minor_ticks", false, |_| {
        crate::coordinates::MinorTicks::schema()
    }),
    grammar::custom("minor_format", false, NumericFormat::schema),
    grammar::optional::<crate::coordinates::CategoryLabelSelection>("category_labels"),
];

const AXES_FIELDS: &[grammar::Field] = &[
    grammar::custom("x", false, |ctx| grammar::record(ctx, AXIS_FIELDS)),
    grammar::custom("y", false, |ctx| grammar::record(ctx, AXIS_FIELDS)),
];

pub(crate) fn labels_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Labels", |ctx| {
        grammar::with(
            grammar::group(ctx, LABEL_FIELDS),
            grammar::at_most_one(&["row_labels", "y_labels"]),
        )
    })
}

fn read_secondary_axes(item: Option<&Item>) -> Result<Vec<crate::coordinates::SecondaryAxis>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    crate::recipe::codec::array_items(item)?
        .map(crate::coordinates::SecondaryAxis::from_recipe_item)
        .collect()
}

fn axes_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, AXES_FIELDS)
}

fn admitted_axes_schema(ctx: &mut Schema, kind: PlotKind) -> serde_json::Value {
    grammar::object(
        ["x", "y"].into_iter().enumerate().map(|(index, name)| {
            let fields = AXIS_FIELDS
                .iter()
                .copied()
                .filter(|field| admission::axis_permits(kind, index, field.name))
                .collect::<Vec<_>>();
            (name, grammar::record(ctx, &fields))
        }),
        &[],
    )
}

fn text_layouts_schema(kind: PlotKind, shape: serde_json::Value) -> serde_json::Value {
    let forbidden = admission::forbidden_text_fields(kind);
    if forbidden.is_empty() {
        return shape;
    }
    grammar::with(
        shape,
        serde_json::json!({"not":{"anyOf":forbidden.iter().map(|field|grammar::required(&[field])).collect::<Vec<_>>()}}),
    )
}

const GRID_LABEL_FIELDS: &[&str] = &["positions", "row_labels", "x_labels", "y_labels"];

pub(crate) fn non_grid_labels_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("NonGridLabels", |ctx| {
        let fields = LABEL_FIELDS
            .iter()
            .copied()
            .filter(|field| !GRID_LABEL_FIELDS.contains(&field.name))
            .collect::<Vec<_>>();
        grammar::group(ctx, &fields)
    })
}

pub(super) fn native_properties(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, CONFIG_FIELDS)
}

fn family_schema(ctx: &mut Schema, kind: PlotKind, name: &str) -> serde_json::Value {
    let forbidden = CONFIG_FIELDS
        .iter()
        .filter(|field| !admission::permits(kind, field.name))
        .map(|field| field.name)
        .collect::<Vec<_>>();
    let mut properties = serde_json::json!({
        "kind":grammar::literal(name),
        "input":plot_input::schema(ctx,kind),
        "axes":admitted_axes_schema(ctx,kind),
        "text_layouts":text_layouts_schema(kind,ctx.reference::<crate::text::roles::TextRoles>()),
    });
    if admission::permits(kind, "significance") {
        properties["significance"] = significance::schema(ctx, kind);
    }
    let mut shape = grammar::with(
        serde_json::json!({"properties":properties}),
        grammar::forbidden(&forbidden),
    );
    if kind.uses_heatmap() {
        shape = grammar::with(
            shape,
            serde_json::json!({
                "dependentSchemas":{"annotation_kind":grammar::exclusive(&["annotation_values","keyed_annotation_values"])},
                "allOf":[grammar::at_most_one(&["annotation_values","keyed_annotation_values"]),grammar::at_most_one(&["display_mask","keyed_display_mask"])],
                "if":{"properties":{"input":{"not":{"required":["grid"]}}}},
                "then":{"properties":{"labels":non_grid_labels_schema(ctx)}}
            }),
        );
    } else {
        shape["properties"]["labels"] = non_grid_labels_schema(ctx);
    }
    shape
}

pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Plot", |ctx| {
        let base = grammar::with(
            native_properties(ctx),
            serde_json::json!({"dependentRequired":{"panel_themes":["facet"]}}),
        );
        let base = grammar::with(base, admission::drawing_schema());
        let families = grammar::one_of(
            crate::recipe::figure::FAMILIES
                .iter()
                .map(|(kind, name)| family_schema(ctx, *kind, name)),
        );
        grammar::with(
            grammar::with(base, admission::projection_schema()),
            families,
        )
    })
}

pub(crate) fn read_labels(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    grid: bool,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<(crate::formatting::Labels, Option<BindingRequirement>)> {
    let group = Group::new(
        item,
        &grammar::names(LABEL_FIELDS),
        format!("{path}.labels"),
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let fields = group.fields;
    if !grid && GRID_LABEL_FIELDS.iter().any(|key| fields.contains_key(key)) {
        return Err(invalid("grid labels require a rectangular Heatmap input"));
    }
    let mode: String = field(fields, "mode", Some("humanized".to_owned()))?;
    let mut labels = match mode.as_str() {
        "raw" => crate::formatting::Labels::raw(),
        "humanized" => crate::formatting::Labels::humanized(),
        _ => return Err(invalid("unknown label mode")),
    };
    if let Some(aliases) = fields.get("aliases") {
        let aliases = aliases
            .as_table_like()
            .ok_or_else(|| invalid("label aliases must be a table"))?;
        for (key, value) in aliases.iter() {
            labels = labels.alias(key, String::decode(value, None)?);
        }
    }
    if let Some(values) = fields.get("key_aliases") {
        let mut seen = std::collections::HashSet::new();
        for item in crate::recipe::codec::array_items(values)? {
            let fields = grammar::record_fields(item, LABEL_KEY_ALIAS)?;
            let key: crate::data::RawKey = field(fields, "key", None)?;
            crate::recipe::capture::portable_key(&key)?;
            let name: String = field(fields, "source_label", None)?;
            let label = field(fields, "label", None)?;
            if !seen.insert((key.clone(), name.clone())) {
                return Err(invalid("duplicate original key label alias"));
            }
            labels = labels.key_alias(key, name, label);
        }
    }
    if fields.contains_key("y_labels") && fields.contains_key("row_labels") {
        return Err(invalid(
            "literal and bound grid row labels are mutually exclusive",
        ));
    }
    for (axis, key) in [(1, "x_labels"), (0, "y_labels")] {
        if let Some(values) = fields.get(key) {
            labels = labels.grid_axis_labels(axis, Vec::<String>::decode(values, None)?);
        }
    }
    if let Some(values) = fields.get("positions") {
        let mut seen = std::collections::HashSet::new();
        for item in crate::recipe::codec::array_items(values)? {
            let fields = grammar::record_fields(item, LABEL_POSITION_ALIAS)?;
            let axis = match field::<String>(fields, "axis", None)?.as_str() {
                "x" => 1,
                "y" => 0,
                _ => return Err(invalid("grid label axis must be x or y")),
            };
            let index = field(fields, "position", None)?;
            if !seen.insert((axis, index)) {
                return Err(invalid("duplicate grid label position"));
            }
            labels = labels.position_alias(axis, index, field(fields, "label", None)?);
        }
    }
    let mut group = group;
    let rows = group.optional("row_labels", BindingValueType::Category)?;
    Ok((labels, rows))
}

pub(crate) fn encode_labels(
    labels: &crate::formatting::Labels,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    fields.insert(
        "mode",
        Value::from(if labels.is_humanized() {
            "humanized"
        } else {
            "raw"
        }),
    );
    let mut aliases = InlineTable::new();
    let mut keys: std::collections::HashMap<(crate::data::RawKey, String), String> = labels
        .authored_key_aliases()
        .map(|(key, name, label)| ((key.clone(), name.to_owned()), label.to_owned()))
        .collect();
    let mut positions = labels
        .authored_positions()
        .map(|(key, label)| (key, label.to_owned()))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (token, label) in labels.authored_aliases().into_iter().flatten() {
        if let Some(position) = labels.captured_position(token) {
            positions.insert(position, label.to_owned());
        } else if let Some((key, name)) = labels.captured_identity(token) {
            keys.insert((key.clone(), name.to_owned()), label.to_owned());
        } else {
            aliases.insert(token, label.into());
        }
    }
    if !aliases.is_empty() {
        fields.insert("aliases", aliases.into());
    }
    if !keys.is_empty() {
        let mut ordered = keys
            .into_iter()
            .map(|((key, name), label)| {
                let mut fields = InlineTable::new();
                fields.insert("key", crate::recipe::capture::portable_key(&key)?);
                fields.insert("source_label", name.encode());
                fields.insert("label", label.encode());
                Ok((crate::data::key_bytes(&key)?, name, Value::from(fields)))
            })
            .collect::<Result<Vec<_>>>()?;
        ordered.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        let items: toml_edit::Array = ordered.into_iter().map(|(_, _, value)| value).collect();
        fields.insert("key_aliases", items.into());
    }
    for (axis, key) in [(1, "x_labels"), (0, "y_labels")] {
        if let Some(values) = labels.grid_axis_values(axis) {
            fields.insert(key, values.to_vec().encode());
        }
    }
    if !positions.is_empty() {
        let items: toml_edit::Array = positions
            .into_iter()
            .map(|((axis, index), label)| {
                let mut entry = InlineTable::new();
                entry.insert("axis", Value::from(if axis == 1 { "x" } else { "y" }));
                entry.insert("position", index.encode());
                entry.insert("label", label.encode());
                Value::from(entry)
            })
            .collect();
        fields.insert("positions", items.into());
    }
    if let Some(values) = labels.grid_row_values() {
        fields.insert(
            "row_labels",
            context.category(values, "row_labels", &format!("{path}.labels.row_labels"))?,
        );
    }
    Ok(fields.into())
}

fn read_format(fields: &dyn toml_edit::TableLike, name: &str) -> Result<Option<NumericFormat>> {
    fields
        .get(name)
        .map(NumericFormat::from_recipe_value)
        .transpose()
        .map_err(|error| error.with_prefix(name))
}

#[expect(
    clippy::too_many_lines,
    reason = "parses numeric and exact temporal axis fields together"
)]
fn read_axes(item: &Item) -> Result<[AuthoredAxisSpec; 2]> {
    let fields = grammar::record_fields(item, AXES_FIELDS)?;
    let mut axes = [AuthoredAxisSpec::default(), AuthoredAxisSpec::default()];
    for (axis, key) in axes.iter_mut().zip(["x", "y"]) {
        let Some(item) = fields.get(key) else {
            continue;
        };
        let fields = grammar::record_fields(item, AXIS_FIELDS)?;
        if let Some(window) = fields.get("window") {
            let arr = window
                .as_array()
                .ok_or_else(|| invalid("axis window must be a two-element array"))?;
            if arr.len() != 2 {
                return Err(invalid("axis window requires two endpoints"));
            }
            let a = decode_axis_value(&Item::Value(arr.get(0).expect("len 2").clone()))?;
            let b = decode_axis_value(&Item::Value(arr.get(1).expect("len 2").clone()))?;
            match (a, b) {
                (
                    crate::coordinates::AxisValue::Numeric(lo),
                    crate::coordinates::AxisValue::Numeric(hi),
                ) => {
                    axis.window = Some(RawWindow::from_pair((lo, hi)));
                }
                (
                    crate::coordinates::AxisValue::Date(lo),
                    crate::coordinates::AxisValue::Date(hi),
                ) => {
                    axis.temporal_window =
                        Some(crate::coordinates::time::TemporalWindow::Date(lo, hi));
                }
                (
                    crate::coordinates::AxisValue::Instant(lo),
                    crate::coordinates::AxisValue::Instant(hi),
                ) => {
                    axis.temporal_window =
                        Some(crate::coordinates::time::TemporalWindow::Instant(lo, hi));
                }
                (
                    crate::coordinates::AxisValue::Duration(lo),
                    crate::coordinates::AxisValue::Duration(hi),
                ) => {
                    axis.temporal_window =
                        Some(crate::coordinates::time::TemporalWindow::Duration(lo, hi));
                }
                (lo, hi) => {
                    return Err(invalid(format!(
                        "axes.{key}.window endpoints must have matching types; got {} and {}",
                        lo.type_name(),
                        hi.type_name()
                    )));
                }
            }
        }
        if let Some(ticks) = fields.get("ticks") {
            let mut decoded = Vec::new();
            for (index, tick) in array_items(ticks)?.enumerate() {
                let fields = grammar::record_fields(tick, EXACT_TICK_FIELDS)?;
                let position = fields
                    .get("position")
                    .ok_or_else(|| invalid("exact tick missing position"))
                    .and_then(decode_axis_value)
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.ticks[{index}]")))?;
                let label = field::<Text>(fields, "label", None)
                    .and_then(|text| text.require_recipe_content("tick label"))
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.ticks[{index}]")))?;
                if let Some((first, _)) = decoded.first() {
                    if std::mem::discriminant(first) != std::mem::discriminant(&position) {
                        return Err(invalid(format!(
                            "axes.{key}.ticks: cannot mix numeric and different temporal exact tick kinds"
                        )));
                    }
                }
                decoded.push((position, label));
            }
            super::configuration::set_axis_ticks(axis, decoded);
        }
        if let Some(generation) = fields.get("generation") {
            axis.generation = crate::coordinates::TickGeneration::from_recipe_value(generation)
                .map_err(|error| error.with_prefix(&format!("axes.{key}.generation")))?;
        }
        if let Some(time_gen) = fields.get("time_generation") {
            axis.time_generation = Some(
                crate::coordinates::TimeTicks::from_recipe_value(time_gen)
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.time_generation")))?,
            );
        }
        axis.format = read_format(fields, "format")?.map(std::sync::Arc::new);
        if let Some(scale_item) = fields.get("scale") {
            axis.scale = AxisScale::from_recipe_item(scale_item)
                .map_err(|error| error.with_prefix(&format!("axes.{key}.scale")))?;
        }
        axis.reversed = field(fields, "reversed", Some(false))?;
        if let Some(breaks_item) = fields.get("breaks") {
            let arr = breaks_item
                .as_array()
                .ok_or_else(|| invalid("axis breaks must be an array of [lower, upper] pairs"))?;
            let mut decoded = Vec::with_capacity(arr.len());
            for entry in arr {
                let pair = entry
                    .as_array()
                    .ok_or_else(|| invalid("each axis break must be a [lower, upper] pair"))?;
                if pair.len() != 2 {
                    return Err(invalid("each axis break requires two finite endpoints"));
                }
                let lo = f64::decode(&Item::Value(pair.get(0).expect("len 2").clone()), None)?;
                let hi = f64::decode(&Item::Value(pair.get(1).expect("len 2").clone()), None)?;
                decoded.push(crate::coordinates::AxisInterval::open(lo, hi)?);
            }
            axis.breaks = crate::coordinates::scale::normalize_breaks(&decoded, key)?;
        }
        if let Some(minor_item) = fields.get("minor_ticks") {
            axis.minor_ticks = crate::coordinates::MinorTicks::from_recipe_item(minor_item)
                .map_err(|error| error.with_prefix(&format!("axes.{key}.minor_ticks")))?;
        }
        if let Some(minor_fmt) = read_format(fields, "minor_format")? {
            axis.minor_ticks.format = Some(std::sync::Arc::new(minor_fmt));
        }
        axis.category_labels = field(
            fields,
            "category_labels",
            Some(crate::coordinates::CategoryLabelSelection::all()),
        )?;
        measurements::read(fields, axis).map_err(|e| e.with_prefix(&format!("axes.{key}")))?;
        axis.validate(key)?;
    }
    Ok(axes)
}

#[expect(
    clippy::too_many_lines,
    reason = "serializes numeric and temporal axis windows, ticks, scale, reversal, breaks, and minor ticks"
)]
fn encode_axes(plot: &PlotDescription, mut writer: Writer<'_>) -> Result<Value> {
    let mut fields = InlineTable::new();
    for (side, (axis, key)) in plot.payload.axes.iter().zip(["x", "y"]).enumerate() {
        let mut value = InlineTable::new();
        measurements::write(axis, &mut value)?;
        if let Some(unit) = plot.reduction_unit(side)? {
            value.insert("analysis_unit", crate::recipe::units::encode_unit(&unit)?);
        }
        if let Some(window) = axis.window {
            value.insert("window", vec![window.lower, window.upper].encode());
        } else if let Some(window) = &axis.temporal_window {
            let (lo, hi) = match window {
                crate::coordinates::time::TemporalWindow::Date(a, b) => {
                    (crate::data::RawKey::Date(*a), crate::data::RawKey::Date(*b))
                }
                crate::coordinates::time::TemporalWindow::Instant(a, b) => (
                    crate::data::RawKey::Instant(a.clone()),
                    crate::data::RawKey::Instant(b.clone()),
                ),
                crate::coordinates::time::TemporalWindow::Duration(a, b) => (
                    crate::data::RawKey::Duration(*a),
                    crate::data::RawKey::Duration(*b),
                ),
            };
            let mut arr = toml_edit::Array::new();
            arr.push(crate::recipe::capture::portable_key(&lo)?);
            arr.push(crate::recipe::capture::portable_key(&hi)?);
            value.insert("window", Value::from(arr));
        }
        if axis.has_exact() {
            let mut values = toml_edit::Array::new();
            let mut push_tick = |position: Value, text: &Text| -> Result<()> {
                let mut fields = InlineTable::new();
                fields.insert("position", position);
                fields.insert("label", text.encode_field(writer.as_deref_mut(), "label")?);
                values.push(Value::from(fields));
                Ok(())
            };
            for tick in axis.exact_ticks.iter().flatten() {
                push_tick(tick.position.encode(), &tick.label)?;
            }
            for tick in axis.temporal_exact_ticks.iter().flatten() {
                push_tick(encode_axis_value(&tick.position)?, &tick.label)?;
            }
            value.insert("ticks", Value::from(values));
        }
        if !axis.generation.is_automatic() {
            value.insert(
                "generation",
                axis.generation
                    .recipe_value()
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.generation")))?,
            );
        }
        if let Some(time_gen) = &axis.time_generation {
            if !time_gen.is_automatic() {
                value.insert(
                    "time_generation",
                    time_gen.recipe_value().map_err(|error| {
                        error.with_prefix(&format!("axes.{key}.time_generation"))
                    })?,
                );
            }
        }
        if let Some(format) = &axis.format {
            value.insert(
                "format",
                format
                    .recipe_value(writer.as_deref_mut())
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.format")))?,
            );
        }
        if !axis.scale.is_linear() {
            value.insert(
                "scale",
                axis.scale
                    .recipe_value()
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.scale")))?,
            );
        }
        if axis.reversed {
            value.insert("reversed", true.into());
        }
        if !axis.breaks.is_empty() {
            let mut arr = toml_edit::Array::new();
            for brk in &axis.breaks {
                arr.push(vec![brk.lower(), brk.upper()].encode());
            }
            value.insert("breaks", Value::from(arr));
        }
        if axis.minor_ticks.is_enabled() || axis.minor_ticks.labels_visible() {
            value.insert("minor_ticks", axis.minor_ticks.recipe_value());
        }
        if let Some(minor_fmt) = &axis.minor_ticks.format {
            value.insert(
                "minor_format",
                minor_fmt
                    .recipe_value(writer.as_deref_mut())
                    .map_err(|error| error.with_prefix(&format!("axes.{key}.minor_format")))?,
            );
        }
        if !axis.category_labels.is_all() {
            value.insert("category_labels", axis.category_labels.encode());
        }
        if !value.is_empty() {
            fields.insert(key, value.into());
        }
    }
    Ok(fields.into())
}

pub(crate) fn nested<T>(visit: impl FnOnce() -> Result<T>) -> Result<T> {
    crate::operation::check()?;
    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, visit)
}

impl PlotDescription {
    pub(crate) fn capture_recipe(&self, context: &mut Capture, path: &str) -> Result<Value> {
        self.capture_recipe_body(context, path, false)
    }

    fn capture_recipe_body(
        &self,
        context: &mut Capture,
        path: &str,
        key_from_overlay: bool,
    ) -> Result<Value> {
        if self.payload.axis_order == AxisOrder::Transposed {
            self.validate_transposition()
                .map_err(|e| e.with_prefix(&format!("{path}.axis_order")))?;
        }
        crate::recipe::boxes::capture(context, |context, writer| {
            let result = self.capture_fields(writer, context, path, key_from_overlay);
            context.finish_gather();
            result
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "explicit portable fields of one native plot owner"
    )]
    fn capture_fields(
        &self,
        mut writer: Writer<'_>,
        context: &mut Capture,
        path: &str,
        key_from_overlay: bool,
    ) -> Result<Value> {
        self.validate_recipe_text()?;
        let payload = &self.payload;
        context.begin_plot(payload.panel_rows.as_ref());
        let mut fields = InlineTable::new();
        fields.insert("kind", Value::from(self.kind.name()));
        self.legend_content_spec()
            .capture_content(&mut fields, writer.as_deref_mut(), path)?;
        connector::capture_list(
            &mut fields,
            context,
            path,
            self.floating_components_spec()
                .iter()
                .map(|item| &item.placement)
                .filter(|p| p.get_connector().is_some()),
        )?;
        authored(
            &mut fields,
            "axis_order",
            &payload.axis_order,
            &AxisOrder::Direct,
        );
        fields.insert(
            "input",
            plot_input::capture(
                &payload.input,
                context,
                path,
                payload.group.as_ref(),
                [
                    self.errorbar_axis_source_unit(0),
                    self.errorbar_axis_source_unit(1),
                ],
            )?,
        );
        if let Some(rows) = &payload.panel_rows {
            fields.insert("row_slots", array(&rows.slots));
        }
        authored(&mut fields, "size", &self.root_size, &RootRequest::Natural);
        if !key_from_overlay && payload.series_key != LayerKey::Auto {
            fields.insert(
                "series_key",
                payload
                    .series_key
                    .encode_field(writer.as_deref_mut(), "series_key")?,
            );
        }
        for (name, text) in [
            ("alt_text", &self.alt_text),
            ("title", &self.title),
            ("subtitle", &self.subtitle),
            ("caption", &payload.caption),
            ("x_label", &payload.x_label),
            ("y_label", &payload.y_label),
            ("color_label", &payload.color_label),
            ("raincloud_hue_label", &payload.raincloud_hue_label),
        ] {
            if *text != Text::UNSET {
                fields.insert(
                    name,
                    text.encode_field(writer.as_deref_mut(), &format!("plot.{name}"))?,
                );
            }
        }
        panel_themes::capture(&mut fields, &payload.panel_themes, writer.as_deref_mut())?;
        if let Some(theme) = &payload.theme {
            fields.insert(
                "theme",
                theme.encode_field(writer.as_deref_mut(), "plot.theme")?,
            );
        }
        if let Some(theme) = &payload.default_theme {
            fields.insert(
                "default_theme",
                theme.encode_field(writer.as_deref_mut(), "plot.default_theme")?,
            );
        }
        if let Some(rows) = self.bound_row_ids() {
            fields.insert(
                "source_rows",
                context.rows(rows, "source_rows", &format!("{path}.source_rows"))?,
            );
        }
        if payload.text_layouts != crate::text::roles::TextRoles::default() {
            fields.insert(
                "text_layouts",
                payload
                    .text_layouts
                    .encode_field(writer.as_deref_mut(), "text_layouts")?,
            );
        }
        if let crate::input::PlotInput::Table(data) = payload.input.as_ref() {
            crate::recipe::table::capture(
                data,
                self.configured_source_rows()?,
                writer.map(|text| (context, text)),
                path,
                &mut fields,
            )?;
            return Ok(fields.into());
        }
        for (role, value) in [
            ("hue", &payload.hue),
            ("series", &payload.series),
            ("group", &payload.group),
        ] {
            if self.kind() == PlotKind::Horizon && role == "group" {
                continue;
            }
            if let Some(value) = value {
                fields.insert(
                    role,
                    context.category(value, role, &format!("{path}.{role}"))?,
                );
            }
        }
        if let Some(value) = &payload.highlight_cells {
            fields.insert(
                "highlight_cells",
                context.boolean(value, "highlight_cells", &format!("{path}.highlight_cells"))?,
            );
        }
        intervals::capture_markers(payload.markers_at.as_ref(), &mut fields, context, path)?;
        if let Some(selection) = &payload.interval_selection {
            fields.insert(
                "interval_selection",
                intervals::capture(selection, context, path, self.interval_source_unit())?,
            );
        }
        // A shared coordinate rule on two differently measured axes has no
        // single reference unit. Persist each measured range on its own axis.
        let independent_ranges = payload.interval_selection.as_ref().filter(|selection| {
            self.errorbar_arms()
                .is_some_and(|arms| arms.get_x().is_some() && arms.get_y().is_some())
                && matches!(
                    selection.get_rule(),
                    crate::elements::IntervalRule::Center(..)
                        | crate::elements::IntervalRule::Intersects(..)
                )
                && selection.get_reference_unit().is_none()
                && self.interval_source_unit().is_none()
        });
        for (side, name) in ["x_interval_selection", "y_interval_selection"]
            .into_iter()
            .enumerate()
        {
            let explicit = payload.axis_interval_selections[side].as_ref();
            if let Some(selection) = explicit.or(independent_ranges) {
                fields.insert(
                    name,
                    intervals::capture_field(
                        selection,
                        context,
                        path,
                        name,
                        self.errorbar_axis_source_unit(side),
                    )?,
                );
            }
        }
        if let Some(value) = &payload.display_mask {
            if let Some(table) = &value.source {
                fields.insert(
                    "keyed_display_mask",
                    cells::capture(table, context, path, "keyed_display_mask")?,
                );
            } else {
                fields.insert(
                    "display_mask",
                    context.boolean(
                        &value.aligned,
                        "display_mask",
                        &format!("{path}.display_mask"),
                    )?,
                );
            }
        }
        if let Some(value) = &payload.annotation_values {
            if matches!(value.aligned, crate::AnnotationValues::Text(_)) {
                fields.insert("annotation_kind", "text".into());
            }
            if let Some(table) = &value.source {
                fields.insert(
                    "keyed_annotation_values",
                    cells::capture(table, context, path, "keyed_annotation_values")?,
                );
            } else {
                let field = format!("{path}.annotation_values");
                let encoded = match &value.aligned {
                    crate::AnnotationValues::Numeric(values) => {
                        context.numeric(values, "annotation_values", &field)?
                    }
                    crate::AnnotationValues::Text(values) => {
                        context.text_values(values, "annotation_values", &field)?
                    }
                };
                fields.insert("annotation_values", encoded);
            }
        }
        if let Some(line_band) = &payload.line_band {
            match line_band {
                crate::input::SuppliedIntervals::Single(bounds) => {
                    let mut band = InlineTable::new();
                    band.insert(
                        "lower",
                        context.numeric(bounds.lower(), "lower", &format!("{path}.band.lower"))?,
                    );
                    band.insert(
                        "upper",
                        context.numeric(bounds.upper(), "upper", &format!("{path}.band.upper"))?,
                    );
                    fields.insert("band", band.into());
                }
                crate::input::SuppliedIntervals::Levels(bands) => {
                    self.validate_supplied_interval_bands()?;
                    let center_roles: Vec<&'static str> = self
                        .supplied_interval_center_keys()?
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    fields.insert(
                        "band_levels",
                        crate::recipe::interval_bands::capture(
                            bands,
                            &center_roles,
                            &format!("{path}.band_levels"),
                            context,
                        )?,
                    );
                }
            }
        }
        if let Some(normal_band) = &payload.normal_band {
            fields.insert(
                "normal_band",
                crate::recipe::normal_band::capture(
                    normal_band,
                    &format!("{path}.normal_band"),
                    context,
                )?,
            );
        }
        authored(
            &mut fields,
            "raw_overlay",
            &self.raw_overlay,
            &RawOverlay::default(),
        );
        authored(
            &mut fields,
            "regression_band",
            &self.regression_band,
            &RegressionBand::default(),
        );
        authored(
            &mut fields,
            "line_path_style",
            &self.line_path_style,
            &LinePathStyle::default(),
        );
        if self.kind() == PlotKind::Errorbar {
            let eb = &self.payload.errorbar;
            authored(
                &mut fields,
                "errorbar_center",
                &eb.center,
                &crate::plots::ErrorbarCenter::default(),
            );
            match eb.caps {
                crate::plots::ErrorbarCaps::Theme => {}
                crate::plots::ErrorbarCaps::None => {
                    fields.insert("errorbar_caps", Value::from("none"));
                }
                crate::plots::ErrorbarCaps::Px(px) => {
                    fields.insert("errorbar_caps", px.encode());
                }
            }
            authored(
                &mut fields,
                "errorbar_arm_order",
                &eb.arm_order,
                &crate::plots::ErrorbarArmOrder::default(),
            );
            if let Some(color) = eb.arm_color {
                fields.insert("errorbar_arm_color", color.encode());
            }
            if let Some(width) = eb.arm_width {
                fields.insert("errorbar_arm_width", width.encode());
            }
            if let Some(pattern) = &eb.arm_pattern {
                fields.insert(
                    "errorbar_arm_pattern",
                    pattern.encode_field(writer.as_deref_mut(), "errorbar_arm_pattern")?,
                );
            }
            if let Some(width) = eb.cap_width {
                fields.insert("errorbar_cap_width", width.encode());
            }
        }
        if self.kind() == PlotKind::Stem {
            authored(
                &mut fields,
                "stem_head",
                &self.payload.stem_head,
                &StemHead::default(),
            );
            authored(
                &mut fields,
                "orientation",
                &self.stem_orientation_spec(),
                &crate::coordinates::Orientation::Vertical,
            );
        } else if self.kind() == PlotKind::Strip {
            authored(
                &mut fields,
                "orientation",
                &self.strip_orientation_spec(),
                &crate::coordinates::Orientation::Vertical,
            );
        } else if matches!(
            self.kind(),
            PlotKind::Horizon | PlotKind::Area | PlotKind::Ribbon | PlotKind::FillBetween
        ) {
            authored(
                &mut fields,
                "orientation",
                &self.fill_orientation_spec(),
                &crate::coordinates::Orientation::Vertical,
            );
            authored(
                &mut fields,
                "interpolate",
                &self.fill_interpolate_spec(),
                &crate::plots::FillInterpolate::default(),
            );
            if self.kind() == PlotKind::Horizon {
                let spec = &payload.horizon;
                authored(&mut fields, "bands", &spec.bands, &4);
                authored(
                    &mut fields,
                    "negative",
                    &spec.negative,
                    &crate::plots::HorizonNegative::Mirror,
                );
                authored(&mut fields, "saturate", &spec.saturate, &false);
                if let Some(w) = spec.width {
                    fields.insert("band_width", w.encode());
                    if let Some(unit) = &spec.unit {
                        fields.insert("band_width_unit", crate::recipe::units::encode_unit(unit)?);
                    }
                }
            }
            if let crate::input::PlotInput::FillBetween {
                condition: Some(cond),
                ..
            } = self.input_ref()
            {
                match cond {
                    crate::plots::FillCondition::Above => {
                        fields.insert("condition", FillConditionChoice::Above.encode());
                    }
                    crate::plots::FillCondition::Below => {
                        fields.insert("condition", FillConditionChoice::Below.encode());
                    }
                    crate::plots::FillCondition::Mask(_) => {}
                }
            }
        }
        if self.kind() == PlotKind::Rugplot {
            authored(
                &mut fields,
                "rug_side",
                &self.rug_side_spec(),
                &crate::coordinates::AxisSide::Bottom,
            );
            if let Some(length) = &self.payload.rug_length {
                fields.insert("rug_length", length.encode());
            }
            authored(
                &mut fields,
                "rug_baseline",
                &self.payload.rug_baseline,
                &RugBaseline::default(),
            );
        }
        if self.kind() == PlotKind::Eventplot {
            authored(
                &mut fields,
                "orientation",
                &self.event_orientation_spec(),
                &crate::coordinates::Orientation::Horizontal,
            );
            if let Some(length) = &self.payload.event_length {
                fields.insert("event_length", length.encode());
            }
        }
        if self.kind() == PlotKind::Dotplot {
            let dp = &self.payload.dotplot;
            authored(
                &mut fields,
                "orientation",
                &dp.orientation,
                &crate::coordinates::Orientation::Horizontal,
            );
            if dp.explicit_binning || dp.binning != crate::plots::DotplotBinning::default() {
                fields.insert("binning", dp.binning.try_encode(writer.as_deref_mut())?);
            }
            if dp.explicit_bin_scope || dp.bin_scope != DistributionScope::Group {
                fields.insert("bin_scope", dp.bin_scope.encode());
            }
            if let Some(k) = dp.quantiles {
                fields.insert("quantiles", k.encode());
            }
            if dp.explicit_layout || dp.layout != crate::plots::QuantileDotLayout::Stack {
                fields.insert("layout", dp.layout.encode());
            }
            authored(
                &mut fields,
                "stack_direction",
                &dp.stack_direction,
                &crate::plots::StackDirection::Up,
            );
            if dp.dot_size.to_bits() != 1.0_f64.to_bits() {
                fields.insert("dot_size", dp.dot_size.encode());
            }
            if dp.stack_ratio.to_bits() != 1.0_f64.to_bits() {
                fields.insert("stack_ratio", dp.stack_ratio.encode());
            }
        }
        if self.kind() == PlotKind::Timeline {
            authored(
                &mut fields,
                "overlap",
                &self.timeline_overlap_spec(),
                &TimelineOverlap::default(),
            );
        }
        if let crate::input::PlotInput::Euler { spec, .. } = self.input_ref() {
            euler::capture(&mut fields, spec)?;
        }
        if self.kind() == PlotKind::Upset {
            if let crate::input::PlotInput::Upset { spec, .. } = self.input_ref() {
                authored(
                    &mut fields,
                    "intersection_mode",
                    &spec.intersection_mode,
                    &crate::plots::IntersectionMode::default(),
                );
                authored(
                    &mut fields,
                    "sort_by",
                    &spec.sort_by,
                    &crate::plots::IntersectionSort::default(),
                );
                if let Some(min_i) = &spec.min_intersection {
                    fields.insert("min_intersection", min_i.encode());
                }
                if let Some(max_i) = spec.max_intersections {
                    fields.insert("max_intersections", max_i.encode());
                }
                authored(
                    &mut fields,
                    "include_outside",
                    &spec.include_outside,
                    &false,
                );
                authored(
                    &mut fields,
                    "include_empty_subsets",
                    &spec.include_empty_subsets,
                    &false,
                );
                authored(
                    &mut fields,
                    "missing",
                    &spec.missing,
                    &crate::plots::SetMissingPolicy::default(),
                );
            }
        }
        if self.kind() == PlotKind::Ohlc {
            authored(
                &mut fields,
                "style",
                &self.ohlc_style_spec(),
                &OhlcStyle::default(),
            );
        }
        if self.kind() == PlotKind::CalendarHeatmap {
            authored(
                &mut fields,
                "week_start",
                &self.calendar_week_start_spec(),
                &WeekStart::default(),
            );
            authored(
                &mut fields,
                "month_borders",
                &self.calendar_month_borders_spec(),
                &true,
            );
            if let Some(agg) = self.calendar_aggregate_spec() {
                fields.insert("aggregate", agg.encode());
            }
            if let Some(tz) = self.calendar_timezone_spec() {
                fields.insert("timezone", Value::from(tz.to_string()));
            }
            if let Some(loc) = self.calendar_locale_spec() {
                fields.insert("locale", Value::from(loc));
            }
            authored(
                &mut fields,
                "show_values",
                &self.calendar_show_values_spec(),
                &false,
            );
        }
        if !self.payload.position.steps().is_empty() {
            fields.insert(
                "position",
                self.payload.position.encode_field(None, "position")?,
            );
        }
        if let Some(connection) = &self.line_connection {
            fields.insert("connection", connection.encode());
        }
        authored(
            &mut fields,
            "gaps",
            &self.gaps,
            &crate::plots::GapPolicy::default(),
        );
        authored(
            &mut fields,
            "step_where",
            &self.step_where,
            &crate::plots::StepWhere::default(),
        );
        authored(
            &mut fields,
            "legend_composition",
            &self.legend_composition,
            &LegendComposition::default(),
        );
        if let Some(value) = self.facet_shrink {
            fields.insert("facet_shrink", value.encode());
        }
        if let Some(value) = self.interaction_connectors {
            fields.insert("interaction_connectors", value.encode());
        }
        crate::recipe::bar_controls::capture(self, &mut fields, context, path)?;
        if let Some(labels) = &payload.bar_labels {
            fields.insert(
                "bar_labels",
                crate::recipe::bar_labels::capture(labels, context, path, writer.as_deref_mut())?,
            );
        }
        if payload.histogram_bins != HistogramBins::default() {
            fields.insert(
                "histogram_bins",
                payload
                    .histogram_bins
                    .encode_field(None, "histogram_bins")?,
            );
        }
        authored(
            &mut fields,
            "histogram_cumulative",
            &payload.histogram_cumulative,
            &crate::stats::Cumulative::Off,
        );
        authored(
            &mut fields,
            "histogram_bin_scope",
            &payload.histogram_bin_scope,
            &DistributionScope::Panel,
        );
        authored(
            &mut fields,
            "histogram_bin_closure",
            &payload.histogram_bin_closure,
            &crate::stats::BinClosure::Left,
        );
        authored(
            &mut fields,
            "histogram_bin_space",
            &payload.histogram_space,
            &crate::stats::BinSpace::Data,
        );
        authored(
            &mut fields,
            "histogram_bin_measure",
            &payload.histogram_measure,
            &crate::stats::BinMeasure::Data,
        );
        if let Some(value) = payload.histogram_stat {
            fields.insert("histogram_stat", value.encode());
        }
        if let Some(value) = payload.histogram_kde_overlay {
            fields.insert("histogram_kde_overlay", value.encode());
        }
        authored(
            &mut fields,
            "histogram_element",
            &payload.histogram_element,
            &crate::spec::HistogramElement::default(),
        );
        if self.is_supplied_density() {
            self.validate_supplied_density_options()?;
        }
        if payload.density_kernel != Kernel::Gaussian {
            fields.insert(
                "density_kernel",
                payload
                    .density_kernel
                    .encode_field(None, "density_kernel")?,
            );
        }
        if payload.density_bandwidth != Bandwidth::default() {
            fields.insert(
                "density_bandwidth",
                payload
                    .density_bandwidth
                    .encode_field(None, "density_bandwidth")?,
            );
        }
        authored(&mut fields, "density_adjust", &payload.density_adjust, &1.0);
        authored(
            &mut fields,
            "density_grid_scope",
            &payload.density_grid_scope,
            &DistributionScope::Group,
        );
        authored(
            &mut fields,
            match self.kind() {
                PlotKind::Histogram => "histogram_normalization",
                PlotKind::Ecdf => "ecdf_normalization",
                _ => "density_normalization",
            },
            &payload.distribution_normalization,
            &DistributionNormalization::WithinGroup,
        );
        if self.kind() == PlotKind::Ecdf {
            self.ecdf_tail_spec()?;
            if let Some(enabled) = payload.ecdf_complementary {
                fields.insert("ecdf_complementary", enabled.encode());
            } else if let Some(tail) = payload.ecdf_tail {
                fields.insert("ecdf_tail", tail.encode());
            }
            authored(
                &mut fields,
                "ecdf_stat",
                &payload.ecdf_stat,
                &EcdfStat::Proportion,
            );
        }
        if self.kind() == PlotKind::SummaryLine {
            let spec = &payload.summary_line_spec;
            if spec.statistic != crate::stats::Summary::Mean {
                fields.insert("summary_statistic", spec.statistic.try_encode(None)?);
            }
            if !matches!(spec.interval, crate::stats::DisplayInterval::None) {
                fields.insert("summary_interval", spec.interval.try_encode(None)?);
            }
            if spec.omit_null {
                fields.insert("summary_omit_null", true.encode());
            }
            if let Some(unit) = &spec.output_unit {
                fields.insert("summary_output_unit", unit.expression().to_owned().encode());
            }
        }
        let domain = payload.density_domain;
        if let Some((lo, hi)) = domain.support {
            fields.insert("density_support", array(&[lo, hi]));
        }
        authored(
            &mut fields,
            "density_boundary",
            &domain.boundary,
            &DensityBoundary::default(),
        );
        authored(
            &mut fields,
            "density_support_norm",
            &domain.norm,
            &SupportNorm::default(),
        );
        authored(
            &mut fields,
            "density_cumulative",
            &domain.cumulative,
            &false,
        );
        authored(
            &mut fields,
            "alignment",
            &self.stack.alignment,
            &crate::plots::StackAlignment::default(),
        );
        authored(
            &mut fields,
            "normalization",
            &self.stack.normalization,
            &crate::plots::StackNorm::default(),
        );
        authored(
            &mut fields,
            "stack_baseline",
            &self.stack.baseline,
            &crate::plots::StackBaseline::default(),
        );
        let boxplot = &payload.boxplot;
        if let Some(method) = &boxplot.quartile_method {
            authored(
                &mut fields,
                "boxplot_quartile_method",
                method,
                &crate::plots::QuartileMethod::Linear,
            );
        }
        if let Some(whiskers) = &boxplot.whiskers {
            authored(
                &mut fields,
                "boxplot_whiskers",
                whiskers,
                &crate::plots::BoxWhiskers::default(),
            );
        }
        if let Some(auto_range) = &boxplot.auto_range {
            authored(&mut fields, "boxplot_auto_range", auto_range, &false);
        }
        if let Some(notch) = &boxplot.notch {
            fields.insert("boxplot_notch", notch.encode());
        }
        authored(
            &mut fields,
            "boxplot_show_means",
            &boxplot.show_means,
            &false,
        );
        authored(
            &mut fields,
            "boxplot_mean_style",
            &boxplot.mean_style,
            &crate::plots::BoxMeanStyle::Point,
        );
        authored(
            &mut fields,
            "boxplot_fliers",
            &boxplot.fliers,
            &crate::plots::BoxFliers::All,
        );
        let boxenplot = &payload.boxenplot;
        if let Some(k_depth) = &boxenplot.k_depth {
            authored(
                &mut fields,
                "boxenplot_k_depth",
                k_depth,
                &crate::plots::KDepth::Tukey,
            );
        }
        authored(
            &mut fields,
            "boxenplot_width_method",
            &boxenplot.width_method,
            &crate::plots::BoxenWidthMethod::Exponential,
        );
        authored(
            &mut fields,
            "boxenplot_show_fliers",
            &boxenplot.show_fliers,
            &true,
        );
        let violin = &payload.violin;
        authored(
            &mut fields,
            "violin_side",
            &violin.side,
            &crate::plots::ViolinSide::Both,
        );
        authored(
            &mut fields,
            "violin_inner",
            &violin.inner,
            &crate::plots::ViolinInner::Auto,
        );
        authored(
            &mut fields,
            "violin_normalization",
            &violin.normalization,
            &crate::plots::ViolinNormalization::Width,
        );
        authored(
            &mut fields,
            "violin_profile_scope",
            &violin.profile_scope,
            &DistributionScope::Panel,
        );
        authored(
            &mut fields,
            "violin_grid_scope",
            violin.effective_grid_scope(),
            &DistributionScope::Panel,
        );
        authored(&mut fields, "violin_gap", &violin.gap, &0.0);
        authored(
            &mut fields,
            "violin_orientation",
            &violin.orientation,
            &crate::coordinates::Orientation::Vertical,
        );
        if let Some(order) = &violin.series_order {
            fields.insert("violin_series_order", order.encode());
        }
        authored(&mut fields, "violin_show_means", &violin.show_means, &false);
        authored(
            &mut fields,
            "violin_show_extrema",
            &violin.show_extrema,
            &false,
        );
        authored(
            &mut fields,
            "violin_show_medians",
            &violin.show_medians,
            &false,
        );
        if !violin.quantiles.is_empty() {
            fields.insert("violin_quantiles", violin.quantiles.encode());
        }
        let ridgeline = &payload.ridgeline;
        authored(&mut fields, "ridgeline_overlap", &ridgeline.overlap, &0.5);
        authored(
            &mut fields,
            "ridgeline_normalization",
            &ridgeline.normalization,
            &crate::plots::ViolinNormalization::Area,
        );
        authored(
            &mut fields,
            "ridgeline_profile_scope",
            &ridgeline.profile_scope,
            &DistributionScope::Panel,
        );
        if let Some(gs) = &ridgeline.grid_scope {
            authored(
                &mut fields,
                "ridgeline_grid_scope",
                gs,
                &DistributionScope::Panel,
            );
        }
        if let Some(order) = &ridgeline.series_order {
            fields.insert("ridgeline_series_order", order.encode());
        }
        authored(&mut fields, "qq_line", &payload.qq_line, &QqLine::default());
        authored(
            &mut fields,
            "stairs_orientation",
            &payload.stairs_orientation,
            &Orientation::Vertical,
        );
        authored(&mut fields, "stairs_fill", &payload.stairs_fill, &false);
        authored(
            &mut fields,
            "stairs_close_chord",
            &payload.stairs_close_chord,
            &false,
        );
        authored(
            &mut fields,
            "point_outline_visible",
            &payload.point_outline_visible,
            &true,
        );
        authored(
            &mut fields,
            "legend",
            &payload.legend_policy,
            &LegendPolicy::Automatic,
        );
        authored(
            &mut fields,
            "heatmap_layout",
            &payload.heatmap_layout,
            &HeatmapLayout::default(),
        );
        authored(&mut fields, "native_scale", &payload.native_scale, &false);
        authored(
            &mut fields,
            "category_order",
            &payload.category_orders.primary,
            &CategoryOrder::default(),
        );
        authored(
            &mut fields,
            "x_order",
            &payload.category_orders.x,
            &CategoryOrder::default(),
        );
        authored(
            &mut fields,
            "y_order",
            &payload.category_orders.y,
            &CategoryOrder::default(),
        );
        authored(&mut fields, "color_by_sign", &payload.color_by_sign, &false);
        authored(&mut fields, "zero_line", &payload.zero_line, &false);
        authored(
            &mut fields,
            "markers_visible",
            &payload.markers_visible,
            &self.kind.markers_visible_by_default(),
        );
        if let Some(value) = payload.coefficient_reference_line {
            fields.insert("coefficient_reference_line", value.encode());
        }
        if payload.aspect != crate::coordinates::Aspect::Auto {
            fields.insert("aspect", payload.aspect.recipe_value());
        }
        if !payload.drawing_axes.is_empty() {
            fields.insert("drawing_axes", payload.drawing_axes.encode());
        }
        for entry in &payload.added_layers {
            if let Some(layer) = entry.as_authored() {
                // Verify references before reducing them to portable role names.
                if layer
                    .elements
                    .iter()
                    .any(crate::elements::Element::has_paint_mapping)
                {
                    layer.validate_mappings(true)?;
                }
                if layer.has_custom_callback() {
                    let has_pixel_norm = layer
                        .elements
                        .iter()
                        .any(crate::elements::Element::has_non_portable_pixel_scale);
                    let label = layer.name.as_deref().unwrap_or("unnamed");
                    if layer
                        .stat
                        .as_ref()
                        .is_some_and(crate::stats::Stat::is_function)
                    {
                        return Err(Error::Data(format!("added_layers[{}] ({label}).stat: process-local statistical functions cannot be exported in a portable recipe",entry.slot).into()));
                    }
                    for (i, element) in layer.elements.iter().enumerate() {
                        if let Some(mapping) = element
                            .mappings
                            .iter()
                            .find(|mapping| mapping.expression().has_function())
                        {
                            return Err(Error::Data(format!("added_layers[{}] ({label}).elements[{i}].mappings.{}: a process-local mapping function cannot be exported",entry.slot,mapping.target().as_str()).into()));
                        }
                    }
                    if has_pixel_norm {
                        return Err(Error::Data(
                            format!(
                                "added_layers[{}] ({label}): non-portable custom normalization callback on pixel_image scale cannot be exported in a portable recipe",
                                entry.slot
                            )
                            .into(),
                        ));
                    }
                    return Err(Error::Data(
                        format!(
                            "added_layers[{}] ({label}).custom: non-portable Element.custom callback cannot be exported in a portable recipe",
                            entry.slot
                        )
                        .into(),
                    ));
                }
            }
        }
        if !payload.secondary_axes.is_empty() {
            let mut arr = toml_edit::Array::new();
            for (idx, sec) in payload.secondary_axes.iter().enumerate() {
                arr.push(
                    sec.recipe_value(writer.as_deref_mut())
                        .map_err(|err| err.with_prefix(&format!("secondary_axes[{idx}]")))?,
                );
            }
            fields.insert("secondary_axes", Value::from(arr));
        }
        if !payload.coordinates.is_cartesian() {
            fields.insert(
                "coordinates",
                payload
                    .coordinates
                    .recipe_value()
                    .map_err(|err| err.with_prefix("coordinates"))?,
            );
        }
        if payload.labels != crate::formatting::Labels::default() {
            fields.insert("labels", encode_labels(&payload.labels, context, path)?);
        }
        if !payload.heatmap_null_row_annotations.is_empty() {
            fields.insert(
                "heatmap_null_row_annotations",
                crate::recipe::codec::try_array(
                    &payload.heatmap_null_row_annotations,
                    writer.as_deref_mut(),
                )?,
            );
        }
        if let Some(value) = &payload.waterfall_labels {
            fields.insert(
                "waterfall_labels",
                value.encode_field(writer.as_deref_mut(), "waterfall_labels")?,
            );
        }
        if self.kind == PlotKind::Waffle {
            payload.waffle.capture(&mut fields)?;
        }
        payload.waterfall_display.capture(&mut fields);
        payload.stage_funnel_display.capture(&mut fields);
        if let Some(unit) = &payload.indicator.unit {
            fields.insert("unit", crate::recipe::units::encode_unit(unit)?);
        }
        if let Some(unit) = &payload.indicator.reference_unit {
            fields.insert("reference_unit", crate::recipe::units::encode_unit(unit)?);
        }
        if let Some(target) = &payload.indicator.target_unit {
            fields.insert("target_unit", crate::recipe::units::encode_target(target)?);
        }
        for (name, value) in [
            ("color_label_format", payload.color_label_format.as_deref()),
            (
                "estimate_label_format",
                payload.estimate_label_format.as_deref(),
            ),
            ("bar_label_format", payload.bar_label_format.as_deref()),
            ("proportion_format", payload.proportion_format.as_deref()),
            ("cell_value_format", payload.cell_value_format.as_deref()),
            ("total_format", payload.total_format.as_deref()),
            ("stage_value_format", payload.stage_value_format.as_deref()),
            (
                "stage_percent_format",
                payload.stage_percent_format.as_deref(),
            ),
            ("number_format", payload.indicator.number_format.as_deref()),
            ("delta_format", payload.indicator.delta_format.as_deref()),
            (
                "point_alpha_label_format",
                payload.alpha_label_formats[0].as_deref(),
            ),
            (
                "line_alpha_label_format",
                payload.alpha_label_formats[1].as_deref(),
            ),
            (
                "fill_alpha_label_format",
                payload.alpha_label_formats[2].as_deref(),
            ),
        ] {
            if let Some(value) = value {
                fields.insert(
                    name,
                    value
                        .recipe_value(writer.as_deref_mut())
                        .map_err(|error| error.with_prefix(name))?,
                );
            }
        }
        matrix_units::capture(self, &mut fields)?;
        matrix_numbers::capture(self, &mut fields, false, writer.as_deref_mut())?;
        authored(
            &mut fields,
            "heatmap_annotations",
            &payload.heatmap_annotations,
            &false,
        );
        authored(
            &mut fields,
            "estimate_labels",
            &payload.estimate_labels,
            &false,
        );
        if let Some(labels) = &payload.point_labels {
            fields.insert(
                "labels_at",
                point_labels::capture(labels, context, writer.as_deref_mut(), path, "labels_at")?,
            );
        }
        extras::capture(self, writer.as_deref_mut(), context, path, &mut fields)?;
        overrides::capture_plot_v04(writer.as_deref_mut(), self, context, path, &mut fields)?;
        marginal::capture(self, context, path, &mut fields)?;
        upset::capture(self, context, path, &mut fields)?;
        matrix::capture(self, context, path, &mut fields)?;
        components::capture(self, &mut fields, path, Some(context))?;
        insets::capture(self, &mut fields, Some(context), path)?;
        let axes = encode_axes(self, writer)?;
        if axes
            .as_inline_table()
            .is_some_and(|fields| !fields.is_empty())
        {
            fields.insert("axes", axes);
        }
        Ok(fields.into())
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    pub(crate) fn from_recipe_description(description: PlotDescription) -> Self {
        Self {
            description,
            marker: std::marker::PhantomData,
        }
    }
}
