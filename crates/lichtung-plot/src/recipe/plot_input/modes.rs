//! Field and mode tables for the actual input constructors and their schema.

use serde_json::{json, Value};

use crate::{
    data::GeneratedColumns,
    recipe::{
        codec::invalid,
        schema::{self as grammar, Example, Field, Schema},
    },
    spec::{ErrorBar, HistogramStat, PlotKind},
    stats::Summary,
    Color, Result,
};

use grammar::{custom, mandatory, optional, role as scoped_role};

const fn numeric(name: &'static str, needed: bool) -> Field {
    custom(
        name,
        needed,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("numeric values"))
}

const fn category(name: &'static str, needed: bool) -> Field {
    custom(
        name,
        needed,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("categorical values"))
}

const fn boolean(name: &'static str, needed: bool) -> Field {
    custom(
        name,
        needed,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("boolean mask"))
}

const fn collection(name: &'static str) -> Field {
    collection_field(name, true)
}

const fn collection_field(name: &'static str, required: bool) -> Field {
    custom(
        name,
        required,
        crate::recipe::resolve::DataReference::collection_schema,
    )
    .example(Example::Variables)
}

#[derive(Clone, Copy)]
pub(in crate::recipe) struct Mode {
    pub(in crate::recipe) name: &'static str,
    pub(in crate::recipe) fields: &'static [Field],
    pub(in crate::recipe) grouped: bool,
}

const fn group(name: &'static str, fields: &'static [Field]) -> Mode {
    Mode {
        name,
        fields,
        grouped: true,
    }
}

const fn empty(name: &'static str) -> Mode {
    Mode {
        name,
        fields: &[],
        grouped: false,
    }
}

const fn geometry(fields: &'static [Field]) -> Mode {
    Mode {
        name: "geometry",
        fields,
        grouped: false,
    }
}

pub(crate) const DURATION_UNITS: &[&str] = &["ns", "us", "ms", "s", "min", "h", "d", "w"];
const XY: &[Field] = &[numeric("x", true), numeric("y", true)];
const SCATTER_XY: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    custom("y_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    optional::<crate::data::CfTimeReference>("y_cf_time"),
    custom("y_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const DEP_INDIVIDUAL: &[Field] = &[
    collection("individual"),
    category("individual_ids", true),
    numeric("weights", false),
    numeric("average", false),
    custom(
        "grid",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::IndependentColumn(
        "strictly increasing feature grid",
    )),
    custom("grid_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("grid_cf_time"),
    custom("grid_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    custom("rug_values_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("rug_values_cf_time"),
    custom("rug_values_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    custom("individual_ids_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration", "category"])
    }),
    optional::<crate::data::CfTimeReference>("individual_ids_cf_time"),
    custom("individual_ids_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("rug_values", false),
    optional::<Vec<f64>>("rug_quantiles"),
    optional::<crate::plots::DependenceDisplay>("display_mode"),
    optional::<bool>("average_from_individual"),
    optional::<bool>("centered"),
    optional::<usize>("reference"),
    optional::<String>("average_name"),
    optional::<String>("individual_name"),
    custom("missing", false, |_| {
        grammar::choices(&["error", "omit_null"])
    }),
];
const DEP_AVERAGE: &[Field] = &[
    numeric("grid", true),
    numeric("average", true),
    custom("grid_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("grid_cf_time"),
    custom("grid_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    custom("rug_values_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("rug_values_cf_time"),
    custom("rug_values_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("rug_values", false),
    optional::<Vec<f64>>("rug_quantiles"),
    optional::<crate::plots::DependenceDisplay>("display_mode"),
    optional::<bool>("average_from_individual"),
    optional::<bool>("centered"),
    optional::<usize>("reference"),
    optional::<String>("average_name"),
    optional::<String>("individual_name"),
    custom("missing", false, |_| {
        grammar::choices(&["error", "omit_null"])
    }),
];
const STEM_RECORDS: &[Field] = &[
    scoped_role("position", true).example(Example::Column("one position per observation")),
    numeric("value", true),
    custom("position_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("position_cf_time"),
    custom("position_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const RUGPLOT_VALUES: &[Field] = &[
    scoped_role("value", true).example(Example::Column("one observation per rug tick")),
    custom("value_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("value_cf_time"),
    custom("value_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const STRIP_RECORDS: &[Field] = &[
    scoped_role("category", true).example(Example::Column("one category per observation")),
    numeric("value", true),
    custom("category_type", false, |_| {
        grammar::choices(&["category", "numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("category_cf_time"),
    custom("category_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const EVENTPLOT_EVENTS: &[Field] = &[
    scoped_role("time", true).example(Example::Column("event time")),
    custom("time_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("time_cf_time"),
    custom("time_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    category("lane", false),
    scoped_role("line_offsets", false).example(Example::Column("per-lane center coordinates")),
    custom("line_offsets_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("line_offsets_cf_time"),
    custom("line_offsets_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("line_lengths", false).example(Example::Column("per-lane full tick lengths")),
    custom("line_lengths_type", false, |_| {
        grammar::choices(&["numeric", "duration"])
    }),
    custom("line_lengths_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const UPSET_COUNT_ENTRY: &[Field] = &[
    custom("keys", true, |ctx| {
        grammar::array(ctx.reference::<crate::data::RawKey>())
    }),
    grammar::mandatory::<crate::data::ExactInteger>("count"),
];
const UPSET_MASS_ENTRY: &[Field] = &[
    custom("keys", true, |ctx| {
        grammar::array(ctx.reference::<crate::data::RawKey>())
    }),
    grammar::mandatory::<f64>("mass"),
];
const UPSET_NULL_FLAG: &[Field] = &[custom("null", true, |_| serde_json::json!({"const": true}))];
// As with weights, each Euler indicator may use the group's default
// table binding or a fully qualified column reference.
const EULER_INDICATORS: &[Field] = &[
    custom("sets", true, |ctx| {
        grammar::array(crate::recipe::resolve::DataReference::vector_schema(ctx))
    })
    .example(Example::Literal("[\"A\", \"B\"]")),
    numeric("weights", false),
];
const UPSET_INDICATORS: &[Field] = &[
    custom("sets", true, |ctx| {
        let column = crate::recipe::resolve::DataReference::vector_schema(ctx);
        grammar::with(grammar::array(column), json!({"minItems": 1}))
    })
    .example(Example::Literal("[\"A\", \"B\"]")),
    numeric("weights", false),
];
const UPSET_INDICATOR_MATRIX: &[Field] = &[
    custom("set_keys", true, |ctx| {
        grammar::array(ctx.reference::<crate::data::RawKey>())
    })
    .example(Example::Literal("[\"A\", \"B\"]")),
    custom("flags", true, |ctx| {
        let cell = grammar::any_of([
            grammar::primitive("boolean"),
            grammar::record(ctx, UPSET_NULL_FLAG),
        ]);
        grammar::array(grammar::array(cell))
    })
    .example(Example::Literal(
        "[[true, false], [false, true], [true, true]]",
    )),
    numeric("weights", false),
];
const UPSET_COUNTS: &[Field] = &[
    custom("set_keys", true, |ctx| {
        grammar::array(ctx.reference::<crate::data::RawKey>())
    })
    .example(Example::Literal("[\"A\", \"B\"]")),
    custom("count_mode", false, |_| {
        grammar::choices(&["exclusive", "inclusive"])
    })
    .example(Example::Literal("\"exclusive\"")),
    custom("intersections", true, |ctx| {
        grammar::array(grammar::record(ctx, UPSET_COUNT_ENTRY))
    })
    .example(Example::Literal("[{ keys = [\"A\"], count = 3 }, { keys = [\"B\"], count = 4 }, { keys = [\"A\", \"B\"], count = 2 }]")),
];
const UPSET_MASS: &[Field] = &[
    custom("set_keys", true, |ctx| {
        grammar::array(ctx.reference::<crate::data::RawKey>())
    })
    .example(Example::Literal("[\"A\", \"B\"]")),
    custom("count_mode", false, |_| {
        grammar::choices(&["exclusive", "inclusive"])
    })
    .example(Example::Literal("\"exclusive\"")),
    optional::<String>("unit").example(Example::Literal("\"mg\"")),
    custom("intersections", true, |ctx| {
        grammar::array(grammar::record(ctx, UPSET_MASS_ENTRY))
    })
    .example(Example::Literal("[{ keys = [\"A\"], mass = 3.0 }, { keys = [\"B\"], mass = 4.0 }, { keys = [\"A\", \"B\"], mass = 2.0 }]")),
];
const TIMELINE_ENDPOINTS: &[Field] = &[
    scoped_role("start", true).example(Example::Column("interval start coordinate")),
    custom("start_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("start_cf_time"),
    custom("start_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("end", true).example(Example::Column("interval end coordinate")),
    custom("end_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("end_cf_time"),
    custom("end_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    category("lane", false),
    scoped_role("lane_lower", false).example(Example::Column("per-span vertical lower bound")),
    custom("lane_lower_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("lane_lower_cf_time"),
    custom("lane_lower_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("lane_height", false).example(Example::Column("per-span positive full height")),
    custom("lane_height_type", false, |_| {
        grammar::choices(&["numeric", "duration"])
    }),
    custom("lane_height_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const TIMELINE_DURATIONS: &[Field] = &[
    scoped_role("start", true).example(Example::Column("interval start coordinate")),
    custom("start_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("start_cf_time"),
    custom("start_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("duration", true).example(Example::Column("nonnegative interval duration")),
    custom("duration_type", false, |_| {
        grammar::choices(&["numeric", "duration"])
    }),
    custom("duration_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    category("lane", false),
    scoped_role("lane_lower", false).example(Example::Column("per-span vertical lower bound")),
    custom("lane_lower_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("lane_lower_cf_time"),
    custom("lane_lower_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("lane_height", false).example(Example::Column("per-span positive full height")),
    custom("lane_height_type", false, |_| {
        grammar::choices(&["numeric", "duration"])
    }),
    custom("lane_height_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const OHLC_RECORDS: &[Field] = &[
    scoped_role("time", true).example(Example::Column("observation time coordinate")),
    custom("time_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("time_cf_time"),
    custom("time_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("open", true),
    numeric("high", true),
    numeric("low", true),
    numeric("close", true),
];
const CALENDAR_OBSERVATIONS: &[Field] = &[
    scoped_role("dates", true).example(Example::Column("civil date or instant observation column")),
    custom("dates_type", false, |_| {
        grammar::choices(&["date", "instant"])
    }),
    optional::<crate::data::CfTimeReference>("dates_cf_time"),
    numeric("values", true),
];
pub(super) const EVENTPLOT_LANE: &[Field] = &[
    SET_KEY,
    scoped_role("time", true).example(Example::Column("event times in this lane")),
    custom("time_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("time_cf_time"),
    custom("time_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const EVENTPLOT_SETS: &[Field] = &[
    custom("lanes", true, |ctx| {
        json!({
            "type": "array",
            "minItems": 1,
            "items": grammar::group(ctx, EVENTPLOT_LANE),
        })
    })
    .example(Example::Literal(
        r#"[{ level = "A", time = { key = {} } }]"#,
    )),
    scoped_role("line_offsets", false).example(Example::Column("per-lane center coordinates")),
    custom("line_offsets_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("line_offsets_cf_time"),
    custom("line_offsets_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    scoped_role("line_lengths", false).example(Example::Column("per-lane full tick lengths")),
    custom("line_lengths_type", false, |_| {
        grammar::choices(&["numeric", "duration"])
    }),
    custom("line_lengths_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const DOTPLOT_SAMPLES: &[Field] = &[
    numeric("value", true),
    numeric("weights", false),
    custom("weight_kind", false, |_| {
        grammar::choices(&["case", "frequency"])
    })
    .example(Example::Literal(r#""frequency""#)),
];
const DOTPLOT_BINS: &[Field] = &[
    numeric("centers", true),
    custom(
        "counts",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("nonnegative exact integer dot counts")),
];
const DOTPLOT_BIN_EDGES: &[Field] = &[
    numeric("edges", true).example(Example::IndependentColumn("one more edge than bins")),
    custom(
        "counts",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("nonnegative exact integer dot counts")),
];
const DOTPLOT_QUANTILES: &[Field] = &[
    numeric("quantile_probabilities", true),
    numeric("quantile_values", true),
];
const SAMPLES: &[Field] = &[numeric("values", true)];
const SET_KEY: Field =
    mandatory::<crate::data::RawKey>("level").example(Example::Literal(r#""A""#));
const SAMPLE_SET: &[Field] = &[SET_KEY, numeric("values", true)];
const WEIGHTED_SET: &[Field] = &[SET_KEY, numeric("values", true), numeric("weights", false)];
const HISTOGRAM_SAMPLES: &[Field] = &[numeric("values", true), numeric("weights", false)];
pub(super) const EVALUATION_GRID: &[Field] = &[numeric("points", true)];
const DENSITY: &[Field] = &[
    numeric("values", true),
    numeric("weights", false),
    custom("grid", false, |ctx| grammar::group(ctx, EVALUATION_GRID))
        .example(Example::Group(EVALUATION_GRID)),
];
pub(crate) const POSITION_TYPE: Field = custom("category_type", false, |_| {
    grammar::choices(&["category", "numeric", "date", "instant", "duration"])
});
pub(crate) const POSITION_CF: Field = optional::<crate::data::CfTimeReference>("category_cf_time");
pub(crate) const POSITION_DURATION: Field = custom("category_duration_unit", false, |_| {
    grammar::choices(DURATION_UNITS)
});
const DISTRIBUTION: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
];
const CELLS: &[Field] = &[
    category("x", true),
    category("y", true),
    numeric("fill", true),
];
const STACKED: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
    category("series", true),
];
const INDEXED_VECTOR: &[Field] = &[numeric("y", true)];
const LINE: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    })
    .example(Example::Literal(r#""category""#)),
    custom("y_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    optional::<crate::data::CfTimeReference>("y_cf_time"),
    custom("y_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const TRAJECTORY: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    })
    .example(Example::Literal(r#""category""#)),
    custom("y_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    optional::<crate::data::CfTimeReference>("y_cf_time"),
    custom("y_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    category("group", true),
];
const STACK_LONG: &[Field] = &[
    SCATTER_XY[0],
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    SCATTER_XY[4],
    SCATTER_XY[5],
    numeric("value", true),
    category("series", true),
];
const STACK_SERIES: &[Field] = &[
    STACK_LONG[0],
    STACK_LONG[1],
    STACK_LONG[2],
    STACK_LONG[3],
    STACK_LONG[4],
    SET_KEY,
];
const STACK_MATRIX: &[Field] = &[
    STACK_LONG[0],
    STACK_LONG[1],
    STACK_LONG[2],
    STACK_LONG[3],
    mandatory::<Vec<crate::data::RawKey>>("series_keys").example(Example::Literal(r#"["A","B"]"#)),
    collection("thickness"),
];
const STEP: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const STAIRS_EDGES: &[Field] = &[
    numeric("edges", true).example(Example::IndependentColumn("one more edge than bins")),
    numeric("values", true),
    custom("edges_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("edges_cf_time"),
    custom("edges_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const STAIRS_INDEXED: &[Field] = &[numeric("values", true)];
const HORIZON_OBSERVATIONS: &[Field] = &[
    scoped_role("x", true).example(Example::Column("ordered predictor coordinate")),
    numeric("value", true),
    custom(
        "group",
        false,
        crate::recipe::collection::CategoryRequest::schema,
    )
    .example(Example::Column("original strip group")),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const AREA_RECORDS: &[Field] = &[
    scoped_role("x", true).example(Example::Column("ordered predictor coordinate")),
    numeric("value", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const RIBBON_RECORDS: &[Field] = &[
    scoped_role("x", true).example(Example::Column("ordered predictor coordinate")),
    numeric("lower", true),
    numeric("upper", true),
    boolean("where", false),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const FILL_BETWEEN_RECORDS: &[Field] = &[
    scoped_role("x", true).example(Example::Column("ordered predictor coordinate")),
    numeric("first", true),
    numeric("second", true),
    boolean("where", false),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const LINE_PATH: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    custom("y_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    optional::<crate::data::CfTimeReference>("y_cf_time"),
    custom("y_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    category("group", false),
];
const PATH_SERIES: &[Field] = &[
    LINE_PATH[0],
    LINE_PATH[1],
    LINE_PATH[2],
    LINE_PATH[3],
    LINE_PATH[4],
    LINE_PATH[5],
    LINE_PATH[6],
    LINE_PATH[7],
    SET_KEY,
];
const POINT_INTERVAL: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("estimate", true),
    numeric("lower", true),
    numeric("upper", true),
];
const INTERVAL_RECORDS: &[Field] = &[
    mandatory::<String>("kind").example(Example::Literal(r#""long""#)),
    mandatory::<String>("keys").example(Example::Literal(
        r#"[{ role = "category", value = "category", value_type = "category" }]"#,
    )),
    numeric("level", true),
    numeric("lower", true),
    numeric("upper", true),
];
const POINT_INTERVAL_LEVELS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("estimate", true),
    custom("intervals", true, crate::recipe::interval_bands::schema)
        .example(Example::Group(INTERVAL_RECORDS)),
];
const COEFFICIENT_ESTIMATES: &[Field] = &[category("term", true), numeric("estimate", true)];
const COEFFICIENT_INTERVALS: &[Field] = &[
    category("term", true),
    numeric("estimate", true),
    numeric("lower", true),
    numeric("upper", true),
];
const FOREST: &[Field] = &[
    category("term", true),
    numeric("estimate", true),
    numeric("lower", true),
    numeric("upper", true),
    optional::<f64>("reference").example(Example::Literal("0.0")),
];
const INTERACTION: &[Field] = &[
    category("condition", true),
    numeric("estimate", true),
    numeric("lower", true),
    numeric("upper", true),
    category("group", true),
];
const DUMBBELL: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("left", true),
    numeric("right", true),
    mandatory::<String>("left_label").example(Example::Literal(r#""Before""#)),
    mandatory::<Color>("left_color").example(Example::Literal(r##""#426B9E""##)),
    mandatory::<String>("right_label").example(Example::Literal(r#""After""#)),
    mandatory::<Color>("right_color").example(Example::Literal(r##""#A14D35""##)),
];
const SUMMARY_LINE: &[Field] = &[
    numeric("x", true),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "category", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("value", true),
    numeric("weights", false),
    custom("weight_kind", false, |_| {
        grammar::choices(&["case", "frequency"])
    })
    .example(Example::Literal(r#""case""#)),
    category("sampling_units", false),
];
const BAR_COUNTS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("weights", false),
];
const BAR_SAMPLES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
    numeric("weights", false),
    custom("weight_kind", false, |_| {
        grammar::choices(&["case", "frequency"])
    })
    .example(Example::Literal(r#""case""#)),
    optional::<Summary>("statistic").example(Example::Literal(r#""median""#)),
    optional::<ErrorBar>("error_bar").example(Example::Literal(
        r#"{kind="confidence_interval",algorithm="bootstrap",resamples=1000,seed=0}"#,
    )),
    category("units", false),
];
const BAR_HEIGHTS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("height", true),
    custom("height_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("height_cf_time"),
    custom("height_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("lower", false),
    numeric("upper", false),
    numeric("error_minus", false),
    numeric("error_plus", false),
];
const BAR_SPANS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("start", true),
    custom("start_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("start_cf_time"),
    custom("start_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("end", true),
    custom("end_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("end_cf_time"),
    custom("end_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    numeric("lower", false),
    numeric("upper", false),
    numeric("error_minus", false),
    numeric("error_plus", false),
];
const BAR_MATRIX_HEIGHTS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("series_keys", true),
    custom("series_keys_type", false, |_| {
        grammar::choices(&["category", "numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("series_keys_cf_time"),
    custom("series_keys_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    collection("heights"),
    collection_field("lower", false),
    collection_field("upper", false),
    collection_field("error_minus", false),
    collection_field("error_plus", false),
];
const BAR_MATRIX_ESTIMATES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("series_keys", true),
    custom("series_keys_type", false, |_| {
        grammar::choices(&["category", "numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("series_keys_cf_time"),
    custom("series_keys_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
    collection("estimates"),
    collection_field("lower", false),
    collection_field("upper", false),
    collection_field("error_minus", false),
    collection_field("error_plus", false),
];
const BAR_INTERVALS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
    numeric("lower", true),
    numeric("upper", true),
];
const BAR_ESTIMATES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
    numeric("lower", false),
    numeric("upper", false),
];
const RAINCLOUD_SAMPLES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("values", true),
];
const CORNER: Field = optional::<bool>("corner").example(Example::Literal("true"));
const MATRIX: &[Field] = &[collection("variables"), CORNER];
const MATRIX_PAIRS: &[Field] = &[collection("x_vars"), collection("y_vars"), CORNER];
const BEESWARM: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    numeric("value", true),
    numeric("color", false),
    optional::<Option<Color>>("fixed_color").example(Example::Literal(r##""#426B9E""##)),
];
const WAFFLE_COUNTS: &[Field] = &[
    category("category", true),
    custom(
        "count",
        true,
        crate::recipe::resolve::DataReference::vector_schema,
    )
    .example(Example::Column("exact nonnegative counts")),
];
const WAFFLE_MASS: &[Field] = &[category("category", true), numeric("mass", true)];
const WATERFALL: &[Field] = &[
    category("labels", true),
    numeric("deltas", true),
    optional::<f64>("base").example(Example::Literal("0.0")),
];
const WATERFALL_STAGES: &[Field] = &[
    category("category", true),
    numeric("value", true),
    category("measure", true),
    optional::<f64>("base").example(Example::Literal("0.0")),
    numeric("baseline", false),
];
pub(in crate::recipe) const GRID: &[Field] = &[custom(
    "fill",
    true,
    crate::recipe::resolve::DataReference::collection_schema,
)
.example(Example::Grid)];
const PATH_COLUMNS: &[Field] = &[
    scoped_role("x", true).example(Example::Variables),
    scoped_role("y", true).example(Example::Variables),
    optional::<GeneratedColumns>("column_identity"),
];
const SCATTER_CELLS: &[Field] = &[
    collection("x"),
    collection("y"),
    optional::<GeneratedColumns>("column_identity"),
];
const WIDE_XY: &[Field] = &[
    scoped_role("x", true).example(Example::Column("one numeric value per source row")),
    collection("y"),
    optional::<GeneratedColumns>("column_identity"),
    custom("x_type", false, |_| {
        grammar::choices(&["numeric", "date", "instant", "duration"])
    }),
    optional::<crate::data::CfTimeReference>("x_cf_time"),
    custom("x_duration_unit", false, |_| {
        grammar::choices(DURATION_UNITS)
    }),
];
const INDEXED: &[Field] = &[
    collection("y"),
    optional::<GeneratedColumns>("column_identity"),
];
const WIDE_DISTRIBUTION: &[Field] = &[
    scoped_role("category", true).example(Example::Column("one position per source row")),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    collection("value"),
    optional::<GeneratedColumns>("column_identity"),
];
const COLUMNS: &[Field] = &[
    collection("value"),
    optional::<GeneratedColumns>("column_identity"),
];
const WIDE_RAINCLOUD: &[Field] = &[
    scoped_role("category", true).example(Example::Column("one position per source row")),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    collection("values"),
    optional::<GeneratedColumns>("column_identity"),
];
const RAINCLOUD_COLUMNS: &[Field] = &[
    collection("values"),
    optional::<GeneratedColumns>("column_identity"),
];

pub(super) const HISTOGRAM_BINS: &[Field] = &[
    numeric("lower", true),
    numeric("upper", true),
    numeric("height", true),
    numeric("decade_widths", false),
    optional::<HistogramStat>("stat").example(Example::Literal(r#""count""#)),
];
pub(super) const HISTOGRAM_KDE: &[Field] = &[numeric("x", true), numeric("density", true)];
pub(super) const HISTOGRAM_RUG: &[Field] = &[
    numeric("x", true),
    numeric("baseline", true),
    numeric("top", true),
];
pub(super) const HISTOGRAM_GEOMETRY: &[Field] = &[
    custom("bins", true, |ctx| grammar::group(ctx, HISTOGRAM_BINS))
        .example(Example::Group(HISTOGRAM_BINS)),
    custom("kde", false, |ctx| grammar::group(ctx, HISTOGRAM_KDE))
        .example(Example::Group(HISTOGRAM_KDE)),
    custom("rug", false, |ctx| grammar::group(ctx, HISTOGRAM_RUG))
        .example(Example::Group(HISTOGRAM_RUG)),
    optional::<Option<String>>("value_dimension").example(Example::Literal(r#""value""#)),
    optional::<Option<String>>("height_dimension").example(Example::Literal(r#""height""#)),
];

pub(super) const GROUP_COLUMN: &[Field] = &[
    mandatory::<crate::data::GroupDimensionRef>("dimension"),
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
];

const CATEGORY_DIMENSION: Field = optional::<crate::data::GroupDimensionRef>("category_dimension");
const GROUP_COLUMNS: Field = custom("group_columns", false, |ctx| {
    ctx.named("ProfileGroupColumns", |ctx| {
        let column = super::position::schema(grammar::group(ctx, GROUP_COLUMN));
        grammar::with(grammar::array(column), json!({"minItems":1}))
    })
});

fn profile_group(ctx: &mut Schema, fields: &[Field]) -> Value {
    grammar::with(
        super::position::schema(grammar::group(ctx, fields)),
        json!({
            "if":grammar::required(&["group_columns"]),
            "then":grammar::forbidden(&["series","facet_row","facet_column"])
        }),
    )
}

pub(super) const VIOLIN_CURVE_NODES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("coordinate", true),
    numeric("density", true),
];
pub(super) const BOXPLOT_SUMMARY_GROUPS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("q1", true),
    numeric("median", true),
    numeric("q3", true),
    numeric("low", true),
    numeric("high", true),
    numeric("mean", false),
    numeric("notch_lower", false),
    numeric("notch_upper", false),
    numeric("lower_fence", false),
    numeric("upper_fence", false),
];
pub(super) const GROUPED_OBSERVATIONS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("value", true),
    scoped_role("source_rows", false),
];
pub(super) const BOXPLOT_SUMMARY: &[Field] = &[
    custom("summary", true, |ctx| {
        profile_group(ctx, BOXPLOT_SUMMARY_GROUPS)
    })
    .example(Example::Group(BOXPLOT_SUMMARY_GROUPS)),
    custom("outliers", false, |ctx| {
        profile_group(ctx, GROUPED_OBSERVATIONS)
    })
    .example(Example::Group(GROUPED_OBSERVATIONS)),
];

pub(super) const BOXENPLOT_SUMMARY_CENTERS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("median", true),
];
pub(super) const BOXENPLOT_SUMMARY_LAYERS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    category("level_key", false),
    numeric("lower_probability", true),
    numeric("upper_probability", true),
    numeric("lower", true),
    numeric("upper", true),
];
pub(super) const BOXENPLOT_SUMMARY: &[Field] = &[
    custom("centers", true, |ctx| {
        profile_group(ctx, BOXENPLOT_SUMMARY_CENTERS)
    })
    .example(Example::Group(BOXENPLOT_SUMMARY_CENTERS)),
    custom("layers", true, |ctx| {
        profile_group(ctx, BOXENPLOT_SUMMARY_LAYERS)
    })
    .example(Example::Group(BOXENPLOT_SUMMARY_LAYERS)),
    custom("outliers", false, |ctx| {
        profile_group(ctx, GROUPED_OBSERVATIONS)
    })
    .example(Example::Group(GROUPED_OBSERVATIONS)),
];
pub(super) const BOXENPLOT_FLAT_LAYERS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("level_key", false),
    numeric("lower_probability", true),
    numeric("upper_probability", true),
    numeric("lower", true),
    numeric("upper", true),
    numeric("median", true),
];
pub(super) const BOXENPLOT_FLAT: &[Field] = &[
    custom("layers", true, |ctx| {
        super::position::schema(grammar::group(ctx, BOXENPLOT_FLAT_LAYERS))
    })
    .example(Example::Group(BOXENPLOT_FLAT_LAYERS)),
    custom("outliers", false, |ctx| {
        profile_group(ctx, GROUPED_OBSERVATIONS)
    })
    .example(Example::Group(GROUPED_OBSERVATIONS)),
];

pub(super) const VIOLIN_CURVE_COUNTS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("count", true),
];
pub(super) const VIOLIN_CURVE_MEANS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("mean", true),
];
pub(super) const VIOLIN_CURVE_EXTREMA: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("low", true),
    numeric("high", true),
];
pub(super) const VIOLIN_CURVE_QUANTILES: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    CATEGORY_DIMENSION,
    GROUP_COLUMNS,
    category("series", false),
    category("facet_row", false),
    category("facet_column", false),
    numeric("probability", true),
    numeric("value", true),
];
pub(super) const VIOLIN_CURVES: &[Field] = &[
    custom("curves", true, |ctx| profile_group(ctx, VIOLIN_CURVE_NODES))
        .example(Example::Group(VIOLIN_CURVE_NODES)),
    custom("summaries", false, |ctx| {
        profile_group(ctx, BOXPLOT_SUMMARY_GROUPS)
    })
    .example(Example::Group(BOXPLOT_SUMMARY_GROUPS)),
    custom("observations", false, |ctx| {
        profile_group(ctx, GROUPED_OBSERVATIONS)
    })
    .example(Example::Group(GROUPED_OBSERVATIONS)),
    custom("outliers", false, |ctx| {
        profile_group(ctx, GROUPED_OBSERVATIONS)
    })
    .example(Example::Group(GROUPED_OBSERVATIONS)),
    custom("counts", false, |ctx| {
        profile_group(ctx, VIOLIN_CURVE_COUNTS)
    })
    .example(Example::Group(VIOLIN_CURVE_COUNTS)),
    custom("means", false, |ctx| profile_group(ctx, VIOLIN_CURVE_MEANS))
        .example(Example::Group(VIOLIN_CURVE_MEANS)),
    custom("extrema", false, |ctx| {
        profile_group(ctx, VIOLIN_CURVE_EXTREMA)
    })
    .example(Example::Group(VIOLIN_CURVE_EXTREMA)),
    custom("quantiles", false, |ctx| {
        profile_group(ctx, VIOLIN_CURVE_QUANTILES)
    })
    .example(Example::Group(VIOLIN_CURVE_QUANTILES)),
];

pub(super) const RAINCLOUD_SUMMARY: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("hue", false),
    numeric("q1", true),
    numeric("median", true),
    numeric("q3", true),
];
pub(super) const RAINCLOUD_DENSITY: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("hue", false),
    numeric("y", true),
    numeric("normalized_width", true),
];
pub(super) const RAINCLOUD_POINTS: &[Field] = &[
    category("category", true),
    POSITION_TYPE,
    POSITION_CF,
    POSITION_DURATION,
    category("hue", false),
    numeric("y", true),
    numeric("normalized_strip", true),
];
pub(super) const RAINCLOUD_RESULT: &[Field] = &[
    custom("result", true, crate::recipe::keys::object_reference_schema),
    POSITION_TYPE,
];
pub(super) const RAINCLOUD_GEOMETRY: &[Field] = &[
    custom("summary", true, |ctx| {
        super::position::schema(grammar::group(ctx, RAINCLOUD_SUMMARY))
    })
    .example(Example::Group(RAINCLOUD_SUMMARY)),
    custom("density", true, |ctx| {
        super::position::schema(grammar::group(ctx, RAINCLOUD_DENSITY))
    })
    .example(Example::Group(RAINCLOUD_DENSITY)),
    custom("points", true, |ctx| {
        super::position::schema(grammar::group(ctx, RAINCLOUD_POINTS))
    })
    .example(Example::Group(RAINCLOUD_POINTS)),
    mandatory::<String>("category_dimension").example(Example::Literal(r#""category""#)),
    mandatory::<String>("value_dimension").example(Example::Literal(r#""value""#)),
    optional::<Option<String>>("hue_dimension").example(Example::Literal(r#""group""#)),
];

pub(super) const DENSITY_CURVE: &[Field] = &[numeric("x", true), numeric("density", true)];

pub(super) const STAGE_FUNNEL_STAGES: &[Field] = &[
    category("stage", true),
    numeric("value", true),
    category("series", false),
];
const INDICATOR_VALUE: &[Field] = &[
    mandatory::<crate::plots::IndicatorScalar>("value").example(Example::Literal("120.0")),
    optional::<crate::plots::IndicatorScalar>("reference").example(Example::Literal("100.0")),
    optional::<crate::plots::Delta>("delta").example(Example::Literal("\"relative\"")),
];

const INDICATOR_RECORDS: &[Field] = &[
    numeric("value", true),
    custom("value_type", false, |_| {
        grammar::choices(&["numeric", "integer"])
    }),
    mandatory::<crate::plots::IndicatorReduction>("reduction")
        .example(Example::Literal("\"last_valid\"")),
    numeric("reference", false),
    custom("reference_type", false, |_| {
        grammar::choices(&["numeric", "integer"])
    }),
    optional::<crate::plots::IndicatorReduction>("reference_reduction")
        .example(Example::Literal("\"mean\"")),
    optional::<crate::plots::IndicatorScalar>("reference_scalar")
        .example(Example::Literal("100.0")),
    optional::<crate::plots::Delta>("delta").example(Example::Literal("\"relative\"")),
];

const INDICATOR_REFERENCE_RECORDS: &[Field] = &[
    mandatory::<crate::plots::IndicatorScalar>("value").example(Example::Literal("120.0")),
    numeric("reference", true),
    custom("reference_type", false, |_| {
        grammar::choices(&["numeric", "integer"])
    }),
    mandatory::<crate::plots::IndicatorReduction>("reference_reduction")
        .example(Example::Literal("\"mean\"")),
    mandatory::<crate::plots::Delta>("delta").example(Example::Literal("\"relative\"")),
];

const INDICATOR_DELTA: &[Field] = &[
    mandatory::<crate::plots::IndicatorScalar>("delta_value").example(Example::Literal("-3.0")),
    mandatory::<crate::plots::Delta>("delta_kind").example(Example::Literal("\"absolute\"")),
];

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive PlotKind recipe input mode table"
)]
pub(in crate::recipe) fn modes(kind: PlotKind) -> Vec<Mode> {
    use PlotKind as K;
    match kind {
        K::Scatter => vec![
            group("xy", SCATTER_XY),
            group("cells", SCATTER_CELLS),
            group("wide", WIDE_XY),
            group("indexed", INDEXED),
        ],
        K::DataEllipse => vec![
            group("t", ELLIPSE_T),
            group("norm", ELLIPSE_NORM),
            group("euclid", ELLIPSE_EUCLID),
        ],
        K::CovarianceEllipse => vec![
            group("samples", ELLIPSE_SAMPLES),
            Mode {
                name: "supplied",
                fields: ELLIPSE_SUPPLIED,
                grouped: false,
            },
        ],
        K::Regression | K::Marginal => vec![group("xy", XY)],
        K::Density => vec![group("samples", DENSITY), group("curve", DENSITY_CURVE)],
        K::Ecdf => vec![group("samples", HISTOGRAM_SAMPLES)],
        K::Qq => vec![group("samples", SAMPLES)],
        K::Histogram => vec![
            group("samples", HISTOGRAM_SAMPLES),
            group("sample_sets", WEIGHTED_SET),
            geometry(HISTOGRAM_GEOMETRY),
        ],
        K::Boxplot => vec![
            group("samples", DISTRIBUTION),
            group("sample_sets", SAMPLE_SET),
            Mode {
                name: "summary",
                fields: BOXPLOT_SUMMARY,
                grouped: false,
            },
            group("wide", WIDE_DISTRIBUTION),
            group("columns", COLUMNS),
        ],
        K::Boxenplot => vec![
            group("samples", DISTRIBUTION),
            Mode {
                name: "summary",
                fields: BOXENPLOT_SUMMARY,
                grouped: false,
            },
            Mode {
                name: "flat",
                fields: BOXENPLOT_FLAT,
                grouped: false,
            },
            group("wide", WIDE_DISTRIBUTION),
            group("columns", COLUMNS),
        ],
        K::Violin => vec![
            group("samples", DISTRIBUTION),
            group("sample_sets", SAMPLE_SET),
            Mode {
                name: "curves",
                fields: VIOLIN_CURVES,
                grouped: false,
            },
            group("wide", WIDE_DISTRIBUTION),
            group("columns", COLUMNS),
        ],
        K::Ridgeline => vec![
            group("samples", DISTRIBUTION),
            Mode {
                name: "curves",
                fields: VIOLIN_CURVES,
                grouped: false,
            },
        ],
        K::ConfusionMatrix => vec![
            group("predictions", PREDICTIONS),
            group("counts", COUNTS),
            group("mass", MASS),
            group("proportions", PROPORTIONS),
        ],
        K::Heatmap => vec![group("cells", CELLS), group("grid", GRID)],
        K::StackedBar | K::StackedHorizontalBar => vec![group("estimates", STACKED)],
        K::Line => vec![
            group("xy", LINE),
            group("wide", WIDE_XY),
            group("indexed", INDEXED),
            group("indexed_vector", INDEXED_VECTOR),
            group("function", super::function::LINE_FUNCTION_FIELDS),
        ],
        K::Step => vec![group("xy", STEP)],
        K::Stairs => vec![
            group("edges", STAIRS_EDGES),
            group("indexed", STAIRS_INDEXED),
        ],
        K::PartialDependence => vec![
            group("individual", DEP_INDIVIDUAL),
            group("average", DEP_AVERAGE),
        ],
        K::SummaryLine => vec![group("samples", SUMMARY_LINE)],
        K::Trajectory => vec![group("xy", TRAJECTORY)],
        K::Stackplot => vec![
            group("long", STACK_LONG),
            group("series", STACK_SERIES),
            group("matrix", STACK_MATRIX),
        ],
        K::Horizon => vec![group("observations", HORIZON_OBSERVATIONS)],
        K::Area => vec![group("records", AREA_RECORDS)],
        K::Ribbon => vec![group("records", RIBBON_RECORDS)],
        K::FillBetween => vec![group("records", FILL_BETWEEN_RECORDS)],
        K::LinePath => vec![
            group("xy", LINE_PATH),
            group("series", PATH_SERIES),
            group("columns", PATH_COLUMNS),
            group("function", super::function::LINE_PATH_FUNCTION_FIELDS),
        ],
        K::Stem => vec![group("records", STEM_RECORDS)],
        K::Errorbar => vec![group("records", super::errorbar::ERRORBAR_RECORDS)],
        K::Rugplot => vec![group("values", RUGPLOT_VALUES)],
        K::Eventplot => vec![
            group("events", EVENTPLOT_EVENTS),
            group("sets", EVENTPLOT_SETS),
        ],
        K::Dotplot => vec![
            group("samples", DOTPLOT_SAMPLES),
            group("bins", DOTPLOT_BINS),
            group("bin_edges", DOTPLOT_BIN_EDGES),
            group("quantiles", DOTPLOT_QUANTILES),
        ],
        K::Timeline => vec![
            group("endpoints", TIMELINE_ENDPOINTS),
            group("durations", TIMELINE_DURATIONS),
        ],
        K::Euler | K::Upset => vec![
            group(
                "indicators",
                if kind == K::Euler {
                    EULER_INDICATORS
                } else {
                    UPSET_INDICATORS
                },
            ),
            Mode {
                name: "indicator_matrix",
                fields: UPSET_INDICATOR_MATRIX,
                grouped: false,
            },
            Mode {
                name: "counts",
                fields: UPSET_COUNTS,
                grouped: false,
            },
            Mode {
                name: "mass",
                fields: UPSET_MASS,
                grouped: false,
            },
        ],
        K::Ohlc => vec![group("records", OHLC_RECORDS)],
        K::CalendarHeatmap => vec![group("observations", CALENDAR_OBSERVATIONS)],
        K::Strip => vec![group("records", STRIP_RECORDS)],
        K::PointInterval => vec![
            group("intervals", POINT_INTERVAL),
            group("interval_levels", POINT_INTERVAL_LEVELS),
        ],
        K::Coefficient => vec![
            group("estimates", COEFFICIENT_ESTIMATES),
            group("intervals", COEFFICIENT_INTERVALS),
        ],
        K::Forest => vec![group("intervals", FOREST)],
        K::Interaction => vec![group("intervals", INTERACTION)],
        K::Dumbbell => vec![group("endpoints", DUMBBELL)],
        K::Bar | K::HorizontalBar => vec![
            group("counts", BAR_COUNTS),
            group("samples", BAR_SAMPLES),
            group("estimates", BAR_ESTIMATES),
            group("estimates_with_intervals", BAR_INTERVALS),
            group("heights", BAR_HEIGHTS),
            group("spans", BAR_SPANS),
            group("heights_matrix", BAR_MATRIX_HEIGHTS),
            group("estimates_matrix", BAR_MATRIX_ESTIMATES),
        ],
        K::Raincloud => vec![
            group("samples", RAINCLOUD_SAMPLES),
            geometry(RAINCLOUD_GEOMETRY),
            group("wide", WIDE_RAINCLOUD),
            group("columns", RAINCLOUD_COLUMNS),
        ],
        K::Matrix => vec![group("columns", MATRIX), group("pairs", MATRIX_PAIRS)],
        K::Beeswarm => vec![group("samples", BEESWARM)],
        K::Waffle => vec![group("counts", WAFFLE_COUNTS), group("mass", WAFFLE_MASS)],
        K::Waterfall => vec![
            group("deltas", WATERFALL),
            group("stages", WATERFALL_STAGES),
        ],
        K::StageFunnel => vec![group("stages", STAGE_FUNNEL_STAGES)],
        K::Indicator => vec![
            Mode {
                name: "value",
                fields: INDICATOR_VALUE,
                grouped: false,
            },
            group("records", INDICATOR_RECORDS),
            group("reference_records", INDICATOR_REFERENCE_RECORDS),
            Mode {
                name: "delta",
                fields: INDICATOR_DELTA,
                grouped: false,
            },
        ],
        K::Drawing => vec![empty("blank")],
        K::Table => vec![group("columns", &[]), group("rows", &[]), empty("empty")],
    }
}

pub(in crate::recipe) fn select(kind: PlotKind, name: &str) -> Result<Mode> {
    modes(kind)
        .into_iter()
        .find(|mode| mode.name == name)
        .ok_or_else(|| invalid(format!("{} has no input mode {name:?}", kind.name())))
}

pub(crate) fn schema(ctx: &mut Schema, kind: PlotKind) -> Value {
    grammar::one_of(modes(kind).into_iter().map(|mode|{
        let mut shape=if kind==PlotKind::Table {crate::recipe::table::input_schema(ctx,mode.name)} else if mode.grouped {
            grammar::group(ctx,mode.fields)
        } else if kind == PlotKind::Raincloud && mode.name == "geometry" {
            grammar::one_of([grammar::record(ctx, mode.fields), grammar::record(ctx, RAINCLOUD_RESULT)])
        } else {
            grammar::record(ctx,mode.fields)
        };
        if kind==PlotKind::DataEllipse{
            shape=grammar::with(shape,json!({"properties":{"level":{"exclusiveMinimum":0,"exclusiveMaximum":1},"nu":{"exclusiveMinimum":0},"tolerance":{"exclusiveMinimum":0},"max_iterations":{"minimum":1},"radius":{"exclusiveMinimum":0},"center":{"minItems":2,"maxItems":2}}}));
        }
        if kind==PlotKind::CovarianceEllipse {
            shape=grammar::with(shape,json!({"properties":{"n_std":{"exclusiveMinimum":0}}}));
            if mode.name=="supplied"{
                shape=grammar::with(shape,json!({"properties":{"center":{"minItems":2,"maxItems":2},"covariance":{"minItems":2,"maxItems":2,"items":{"minItems":2,"maxItems":2}}}}));
            }
        }
        if mode.name == "function" {
            shape = super::function::domain_schema(shape, kind);
        }
        if shape["properties"].get("lower").is_some() && shape["properties"].get("upper").is_some(){
            shape=grammar::dependent_pair(shape,"lower","upper");
        }
        if shape["properties"].get("error_minus").is_some() && shape["properties"].get("error_plus").is_some(){
            shape=grammar::dependent_pair(shape,"error_minus","error_plus");
        }
        if matches!(mode.name, "heights_matrix" | "estimates_matrix") {
            shape = grammar::with(shape, json!({"not":{"required":["lower","error_minus"]}}));
        }
        for (name, kind) in [("x_cf_time","x_type"), ("y_cf_time","y_type")] {
            if shape["properties"].get(name).is_some() {
                shape = grammar::with(shape,json!({
                    "if":{"required":[name]},
                    "then":{"required":[kind],"properties":{(kind):{"const":"instant"}}}
                }));
            }
        }
        if shape["properties"].get("category_type").is_some(){
            shape=super::position::schema(shape);
        }
        if shape["properties"].get("weight_kind").is_some(){
            shape=grammar::with(shape,json!({"dependentRequired":{"weight_kind":["weights"]}}));
        }
        if kind==PlotKind::Beeswarm {
            shape=grammar::with(shape,json!({"not":{"required":["color","fixed_color"],"properties":{"fixed_color":{"not":{"const":false}}}}}));
        }
        if mode.name == "sample_sets" || matches!(kind,PlotKind::Stackplot | PlotKind::LinePath) && mode.name == "series" {
            shape = grammar::with(grammar::array(shape), json!({"minItems":1}));
        }
        grammar::object([(mode.name,shape)],&[mode.name])
    }))
}

const ELLIPSE_SAMPLES: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    numeric("weights", false),
    mandatory::<f64>("n_std").example(Example::Literal("2.0")),
];
const ELLIPSE_SUPPLIED: &[Field] = &[
    mandatory::<Vec<f64>>("center").example(Example::Literal("[0.0,0.0]")),
    mandatory::<Vec<Vec<f64>>>("covariance").example(Example::Literal("[[4.0,0.0],[0.0,1.0]]")),
    mandatory::<f64>("n_std").example(Example::Literal("2.0")),
];
const ELLIPSE_T: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    numeric("weights", false),
    mandatory::<f64>("level").example(Example::Literal("0.95")),
    optional::<f64>("nu"),
    optional::<f64>("tolerance"),
    optional::<usize>("max_iterations"),
];
const ELLIPSE_NORM: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    numeric("weights", false),
    mandatory::<f64>("level").example(Example::Literal("0.95")),
];
const ELLIPSE_EUCLID: &[Field] = &[
    numeric("x", true),
    numeric("y", true),
    numeric("weights", false),
    mandatory::<f64>("radius").example(Example::Literal("1.0")),
    optional::<String>("radius_unit"),
    optional::<Vec<f64>>("center"),
];
const NORMALIZE: Field = custom("normalize", false, |_| {
    grammar::choices(&["true", "pred", "all", "none"])
})
.example(Example::Literal(r#""true""#));
const ANNOTATION: Field =
    optional::<crate::ConfusionAnnotation>("annotation").example(Example::Literal(r#""none""#));
const DIAGONAL: Field = optional::<bool>("highlight_diagonal").example(Example::Literal("true"));
const PREDICTIONS: &[Field] = &[
    category("true_labels", true),
    category("predicted_labels", true),
    numeric("weights", false),
    category("labels", false),
    NORMALIZE,
    ANNOTATION,
    DIAGONAL,
];
const COUNTS: &[Field] = &[
    category("labels", true),
    collection("counts"),
    NORMALIZE,
    ANNOTATION,
    DIAGONAL,
];
const MASS: &[Field] = &[
    category("labels", true),
    collection("mass"),
    custom("mass_unit", false, crate::recipe::units::unit_schema)
        .example(Example::Literal(r#""kg""#)),
    NORMALIZE,
    ANNOTATION,
    DIAGONAL,
];
const PROPORTIONS: &[Field] = &[
    category("labels", true),
    collection("proportions"),
    custom("normalized_by", true, |_| {
        grammar::choices(&["true", "pred", "all"])
    })
    .example(Example::Literal(r#""true""#)),
    ANNOTATION,
    DIAGONAL,
];
