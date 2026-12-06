//! Field and mode tables for the actual input constructors and their schema.

use serde_json::{json, Value};

use crate::{
    data::GeneratedColumns,
    recipe::{
        codec::invalid,
        schema::{self as grammar, Field, Schema},
    },
    spec::{ErrorBar, HistogramStat, PlotKind},
    Color, Result,
};

use grammar::{custom, mandatory, optional, role as scoped_role};

const fn role(name: &'static str, needed: bool) -> Field {
    custom(
        name,
        needed,
        crate::recipe::resolve::DataReference::vector_schema,
    )
}

const fn collection(name: &'static str) -> Field {
    custom(
        name,
        true,
        crate::recipe::resolve::DataReference::collection_schema,
    )
}

#[derive(Clone, Copy)]
pub(super) struct Mode {
    pub(super) name: &'static str,
    pub(super) fields: &'static [Field],
    grouped: bool,
}

const fn group(name: &'static str, fields: &'static [Field]) -> Mode {
    Mode {
        name,
        fields,
        grouped: true,
    }
}

const fn geometry(fields: &'static [Field]) -> Mode {
    Mode {
        name: "geometry",
        fields,
        grouped: false,
    }
}

const XY: &[Field] = &[role("x", true), role("y", true)];
const SAMPLES: &[Field] = &[role("values", true)];
const DISTRIBUTION: &[Field] = &[role("category", true), role("value", true)];
const CELLS: &[Field] = &[role("x", true), role("y", true), role("fill", true)];
const STACKED: &[Field] = &[
    role("category", true),
    role("value", true),
    role("series", true),
];
const LINE: &[Field] = &[
    role("x", true),
    role("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category"])
    }),
];
const TRAJECTORY: &[Field] = &[
    role("x", true),
    role("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category"])
    }),
    role("group", true),
];
const LINE_PATH: &[Field] = &[role("x", true), role("y", true), role("group", false)];
const POINT_INTERVAL: &[Field] = &[
    role("category", true),
    role("estimate", true),
    role("lower", true),
    role("upper", true),
];
const COEFFICIENT: &[Field] = &[
    role("term", true),
    role("estimate", true),
    role("lower", false),
    role("upper", false),
];
const FOREST: &[Field] = &[
    role("term", true),
    role("estimate", true),
    role("lower", true),
    role("upper", true),
    optional::<f64>("reference"),
];
const INTERACTION: &[Field] = &[
    role("condition", true),
    role("estimate", true),
    role("lower", true),
    role("upper", true),
    role("group", true),
];
const DUMBBELL: &[Field] = &[
    role("category", true),
    role("left", true),
    role("right", true),
    mandatory::<String>("left_label"),
    mandatory::<Color>("left_color"),
    mandatory::<String>("right_label"),
    mandatory::<Color>("right_color"),
];
const BAR_SAMPLES: &[Field] = &[
    role("category", true),
    role("value", true),
    optional::<ErrorBar>("error_bar"),
    role("units", false),
];
const BAR_ESTIMATES: &[Field] = &[
    role("category", true),
    role("value", true),
    role("lower", false),
    role("upper", false),
];
const RAINCLOUD_SAMPLES: &[Field] = &[role("category", true), role("values", true)];
const MATRIX: &[Field] = &[collection("variables")];
const BEESWARM: &[Field] = &[
    role("category", true),
    role("value", true),
    role("color", false),
    optional::<Option<Color>>("fixed_color"),
];
const WATERFALL: &[Field] = &[
    role("labels", true),
    role("deltas", true),
    optional::<f64>("base"),
];
const GRID: &[Field] = &[collection("fill")];
const WIDE_XY: &[Field] = &[
    scoped_role("x", true),
    collection("y"),
    optional::<GeneratedColumns>("column_identity"),
];
const INDEXED: &[Field] = &[
    collection("y"),
    optional::<GeneratedColumns>("column_identity"),
];
const WIDE_DISTRIBUTION: &[Field] = &[
    scoped_role("category", true),
    collection("value"),
    optional::<GeneratedColumns>("column_identity"),
];
const COLUMNS: &[Field] = &[
    collection("value"),
    optional::<GeneratedColumns>("column_identity"),
];
const WIDE_RAINCLOUD: &[Field] = &[
    scoped_role("category", true),
    collection("values"),
    optional::<GeneratedColumns>("column_identity"),
];
const RAINCLOUD_COLUMNS: &[Field] = &[
    collection("values"),
    optional::<GeneratedColumns>("column_identity"),
];

pub(super) const HISTOGRAM_BINS: &[Field] = &[
    role("lower", true),
    role("upper", true),
    role("height", true),
    optional::<HistogramStat>("stat"),
];
pub(super) const HISTOGRAM_KDE: &[Field] = &[role("x", true), role("density", true)];
pub(super) const HISTOGRAM_RUG: &[Field] =
    &[role("x", true), role("baseline", true), role("top", true)];
pub(super) const HISTOGRAM_GEOMETRY: &[Field] = &[
    custom("bins", true, |ctx| grammar::group(ctx, HISTOGRAM_BINS)),
    custom("kde", false, |ctx| grammar::group(ctx, HISTOGRAM_KDE)),
    custom("rug", false, |ctx| grammar::group(ctx, HISTOGRAM_RUG)),
    optional::<Option<String>>("value_dimension"),
    optional::<Option<String>>("height_dimension"),
];

pub(super) const RAINCLOUD_SUMMARY: &[Field] = &[
    role("category", true),
    role("hue", false),
    role("q1", true),
    role("median", true),
    role("q3", true),
];
pub(super) const RAINCLOUD_DENSITY: &[Field] = &[
    role("category", true),
    role("hue", false),
    role("y", true),
    role("normalized_width", true),
];
pub(super) const RAINCLOUD_POINTS: &[Field] = &[
    role("category", true),
    role("hue", false),
    role("y", true),
    role("normalized_strip", true),
];
pub(super) const RAINCLOUD_GEOMETRY: &[Field] = &[
    custom("summary", true, |ctx| {
        grammar::group(ctx, RAINCLOUD_SUMMARY)
    }),
    custom("density", true, |ctx| {
        grammar::group(ctx, RAINCLOUD_DENSITY)
    }),
    custom("points", true, |ctx| grammar::group(ctx, RAINCLOUD_POINTS)),
    mandatory::<String>("category_dimension"),
    mandatory::<String>("value_dimension"),
    optional::<Option<String>>("hue_dimension"),
];

pub(super) fn modes(kind: PlotKind) -> Vec<Mode> {
    use PlotKind as K;
    let intervals = |fields| vec![group("intervals", fields), group("estimates", fields)];
    match kind {
        K::Scatter => vec![
            group("xy", XY),
            group("wide", WIDE_XY),
            group("indexed", INDEXED),
        ],
        K::Regression | K::Marginal => vec![group("xy", XY)],
        K::Density | K::Qq => vec![group("samples", SAMPLES)],
        K::Histogram => vec![group("samples", SAMPLES), geometry(HISTOGRAM_GEOMETRY)],
        K::Boxplot | K::Violin => vec![
            group("samples", DISTRIBUTION),
            group("wide", WIDE_DISTRIBUTION),
            group("columns", COLUMNS),
        ],
        K::Heatmap => vec![group("cells", CELLS), group("grid", GRID)],
        K::StackedBar | K::StackedHorizontalBar => vec![group("estimates", STACKED)],
        K::Line => vec![
            group("xy", LINE),
            group("wide", WIDE_XY),
            group("indexed", INDEXED),
        ],
        K::Trajectory => vec![group("xy", TRAJECTORY)],
        K::LinePath => vec![group("xy", LINE_PATH)],
        K::PointInterval => intervals(POINT_INTERVAL),
        K::Coefficient => intervals(COEFFICIENT),
        K::Forest => intervals(FOREST),
        K::Interaction => intervals(INTERACTION),
        K::Dumbbell => vec![group("endpoints", DUMBBELL)],
        K::Bar | K::HorizontalBar => vec![
            group("samples", BAR_SAMPLES),
            group("estimates", BAR_ESTIMATES),
        ],
        K::Raincloud => vec![
            group("samples", RAINCLOUD_SAMPLES),
            geometry(RAINCLOUD_GEOMETRY),
            group("wide", WIDE_RAINCLOUD),
            group("columns", RAINCLOUD_COLUMNS),
        ],
        K::Matrix => vec![group("columns", MATRIX)],
        K::Beeswarm => vec![group("samples", BEESWARM)],
        K::Waterfall => vec![group("deltas", WATERFALL)],
    }
}

pub(super) fn select(kind: PlotKind, name: &str) -> Result<Mode> {
    modes(kind)
        .into_iter()
        .find(|mode| mode.name == name)
        .ok_or_else(|| invalid(format!("{} has no input mode {name:?}", kind.name())))
}

pub(crate) fn schema(ctx: &mut Schema, kind: PlotKind) -> Value {
    grammar::one_of(modes(kind).into_iter().map(|mode|{
        let mut shape=if mode.grouped {
            grammar::group(ctx,mode.fields)
        } else {
            grammar::record(ctx,mode.fields)
        };
        if shape["properties"].get("lower").is_some() && shape["properties"].get("upper").is_some(){
            shape=grammar::dependent_pair(shape,"lower","upper");
        }
        if kind==PlotKind::Beeswarm {
            shape=grammar::with(shape,json!({"not":{"required":["color","fixed_color"],"properties":{"fixed_color":{"not":{"const":false}}}}}));
        }
        grammar::object([(mode.name,shape)],&[mode.name])
    }))
}
