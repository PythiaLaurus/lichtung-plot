//! The closed native family input declarations. Scientific values themselves
//! stay in their independently supplied bindings.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    data::{AxisValues, VariableValues},
    input::{captured_bar_matrix, HistogramInput, PlotInput, Positions, RaincloudInput},
    plots::{
        BarInput, CoefficientInput, DumbbellEndpoints, HistogramGeometry, PlotKind,
        RaincloudGeometry,
    },
    scales::ColorSource,
    spec::{Bootstrap, Bounds, Cumulative, ErrorBar, ErrorBarKind, HistogramKde, HistogramStat},
    stats::Summary,
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    capture::{group_record, Capture},
    codec::{choice, field, invalid, table, Codec, Encode, TryEncode, Writer},
    declaration::{BindingRequirement, BindingValueType, Group},
    resolve::Resolver,
};

mod cf_time;
mod collection;
mod confusion;
mod dependence;
pub(crate) mod errorbar;
mod function;
pub(crate) mod position;
mod profile_keys;
use profile_keys::{capture_profile_keys, ProfileKeyRefs};
mod stackplot;
use position::Position;
pub(super) mod modes;
pub(crate) use collection::{mode as collection_mode, CollectionMode};
pub(crate) use modes::{schema, POSITION_CF, POSITION_DURATION, POSITION_TYPE};

pub(crate) type BuildInput = Box<dyn FnOnce(&mut Resolver<'_>) -> Result<PlotInput>>;

use BindingValueType::{Category, Numeric, NumericVariables};

choice!(crate::stats::BinClosure {Left=>"left",Right=>"right"});
choice!(Cumulative {Off=>"off", Forward=>"forward", Reverse=>"reverse"});
choice!(HistogramStat {Count=>"count",Frequency=>"frequency",Probability=>"probability",Percent=>"percent",Density=>"density"});
choice!(crate::spec::EcdfStat {Proportion=>"proportion",Count=>"count",Percent=>"percent"});
choice!(crate::spec::EcdfTail {AtOrBelow=>"at_or_below",Above=>"above",AtOrAbove=>"at_or_above"});
choice!(crate::plots::Delta {Absolute=>"absolute", Relative=>"relative"});

impl TryEncode for crate::plots::IndicatorReduction {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        match self {
            Self::LastValid => Ok(Value::from("last_valid")),
            Self::Summary(summary) => summary.try_encode(writer),
        }
    }
}

impl Codec for crate::plots::IndicatorReduction {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let quantile = grammar::record(
            ctx,
            &[grammar::custom(
                "quantile",
                true,
                |_| serde_json::json!({"type":"number","minimum":0.0,"maximum":1.0}),
            )],
        );
        grammar::one_of([
            grammar::choices(&["last_valid", "mean", "median", "sum"]),
            quantile,
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("last_valid") {
            return Ok(Self::LastValid);
        }
        Summary::decode(item, None).map(Self::Summary)
    }
}

fn decode_exact_int_item(item: &Item) -> Result<crate::data::ExactInteger> {
    if let Some(s) = item.as_str() {
        return super::keys::decode_integer(s);
    }
    crate::data::ExactInteger::decode(item, None)
}

impl TryEncode for crate::plots::IndicatorScalar {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        self.validate()?;
        match (self.value(), self.get_unit()) {
            (crate::plots::IndicatorNumberValue::Float(v), None) => Ok(v.encode()),
            (crate::plots::IndicatorNumberValue::Integer(int), None) => int.try_encode(writer),
            (crate::plots::IndicatorNumberValue::Float(v), Some(unit)) => {
                let mut tbl = InlineTable::new();
                tbl.insert("value", v.encode());
                tbl.insert("unit", super::units::encode_unit(unit)?);
                Ok(tbl.into())
            }
            (crate::plots::IndicatorNumberValue::Integer(int), Some(unit)) => {
                let mut tbl = InlineTable::new();
                if let Some(i) = int.to_i128().and_then(|v| i64::try_from(v).ok()) {
                    tbl.insert("integer", Value::from(i));
                } else {
                    tbl.insert("integer", Value::from(int.to_bigint().to_string()));
                }
                tbl.insert("unit", super::units::encode_unit(unit)?);
                Ok(tbl.into())
            }
        }
    }
}

impl Codec for crate::plots::IndicatorScalar {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let measured_float = grammar::record(
            ctx,
            &[
                grammar::mandatory::<f64>("value"),
                grammar::custom("unit", true, super::units::unit_schema),
            ],
        );
        let measured_int = grammar::record(
            ctx,
            &[
                grammar::custom("integer", true, |_| {
                    grammar::any_of([
                        serde_json::json!({"type":"integer","minimum":i64::MIN,"maximum":i64::MAX}),
                        serde_json::json!({"type":"string","pattern":"^-?[0-9]+$"}),
                    ])
                }),
                grammar::custom("unit", true, super::units::unit_schema),
            ],
        );
        grammar::any_of([
            serde_json::json!({"type":"number"}),
            crate::data::ExactInteger::schema(ctx),
            measured_float,
            measured_int,
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(v) = item.as_integer() {
            return Ok(Self::integer(v));
        }
        if let Some(v) = item.as_float() {
            return Self::new(v);
        }
        let tbl = item
            .as_table_like()
            .ok_or_else(|| invalid("expected numeric scalar or measured scalar table"))?;
        if tbl.contains_key("value") {
            let fields = table(item, &["value", "unit"])?;
            let val: f64 = field(fields, "value", None)?;
            let unit = super::units::decode_unit(required(fields, "unit")?)?;
            return Self::new(val)?.with_unit(unit);
        }
        if tbl.contains_key("integer") {
            let fields = table(item, &["integer", "unit"])?;
            let int = decode_exact_int_item(required(fields, "integer")?)?;
            let scalar = Self::integer(int);
            if let Some(unit_item) = fields.get("unit") {
                return scalar.with_unit(super::units::decode_unit(unit_item)?);
            }
            return Ok(scalar);
        }
        Err(invalid(
            "expected indicator scalar number, integer, {value, unit}, or {integer, unit?}",
        ))
    }
}

fn read_indicator_column_kind(fields: &dyn toml_edit::TableLike, name: &str) -> Result<bool> {
    match fields.get(name) {
        None => Ok(false),
        Some(item) => match item.as_str() {
            Some("numeric") => Ok(false),
            Some("integer") => Ok(true),
            _ => Err(invalid(format!(
                "{name} must be \"numeric\" or \"integer\""
            ))),
        },
    }
}

fn required<'a>(item: &'a dyn toml_edit::TableLike, name: &str) -> Result<&'a Item> {
    item.get(name)
        .ok_or_else(|| invalid(format!("missing input field {name:?}")))
}

pub(crate) fn grid_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::group(ctx, modes::EVALUATION_GRID)
}

pub(crate) fn read_grid(
    item: &Item,
    path: &str,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BindingRequirement> {
    let mut binding = Group::new(
        item,
        &grammar::names(modes::EVALUATION_GRID),
        path,
        format!("{path}.points"),
        None,
        requirements,
    )?;
    binding.required("points", Numeric)
}

pub(crate) fn capture_grid(
    grid: &crate::data::EvaluationGrid,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut record = InlineTable::new();
    record.insert(
        "points",
        context.with_nested_plot(|ctx| {
            ctx.numeric(grid.density_points()?, "grid", &format!("{path}.points"))
        })?,
    );
    Ok(record.into())
}

fn numeric_bounds(
    lower: &BindingRequirement,
    upper: &BindingRequirement,
    resolver: &mut Resolver<'_>,
) -> Result<Bounds> {
    Ok(Bounds::new(
        lower.numeric(resolver)?,
        upper.numeric(resolver)?,
    ))
}

/// Check these local bindings in the rebound end's difference unit. The
/// published axis target only applies after the interval has been formed.
fn bar_offset_target(
    minus: &mut BindingRequirement,
    plus: &mut BindingRequirement,
    end: Option<&crate::units::Unit>,
) -> Result<()> {
    if let Some(unit) = end {
        let target = crate::units::UnitTarget::Fixed(unit.difference()?);
        minus.set_scale_target(&target, None);
        plus.set_scale_target(&target, None);
    }
    Ok(())
}

fn optional_bounds(
    group: &mut Group<'_, '_>,
) -> Result<Option<(BindingRequirement, BindingRequirement)>> {
    let lower = group.optional("lower", Numeric)?;
    let upper = group.optional("upper", Numeric)?;
    match (lower, upper) {
        (None, None) => Ok(None),
        (Some(lower), Some(upper)) => Ok(Some((lower, upper))),
        _ => Err(invalid("lower and upper must be supplied together")),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "closed family and input-mode dispatch with actual native constructors"
)]
pub(crate) fn read(
    input: &Item,
    kind: PlotKind,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    axes: [&crate::layout::AuthoredAxisSpec; 2],
    horizon_group: &mut Option<crate::recipe::collection::CategoryRequest>,
) -> Result<BuildInput> {
    let input = input
        .as_table_like()
        .ok_or_else(|| invalid("plot.input must be a table with one actual input mode"))?;
    if input.len() != 1 {
        return Err(invalid("exactly one plot input mode is required"));
    }
    let (mode, item) = input.iter().next().expect("one mode");
    if kind == PlotKind::StageFunnel && mode != "stages" {
        return Err(invalid(format!(
            "stage_funnel accepts only input.stages (stage, value, optional series), not input.{mode}; effect/standard-error diagnostic funnels are not provided"
        )));
    }
    if kind == PlotKind::StageFunnel {
        if let Some(fields) = item.as_table_like() {
            for forbidden in ["effect", "se", "variance"] {
                if fields.contains_key(forbidden) {
                    return Err(invalid(format!(
                        "stage_funnel input.stages does not accept {forbidden:?}; stage_funnel models ordered stage quantities (stage, value, optional series), not effect/standard-error diagnostic funnels"
                    )));
                }
            }
        }
    }
    let declaration = modes::select(kind, mode)?;
    let allowed = grammar::names(declaration.fields);
    let prefix = format!("{path}.input.{mode}");
    let domain = format!("{path}.rows");
    macro_rules! group {
        () => {
            Group::new(item, &allowed, &prefix, &domain, fallback, requirements)
                .map(|group| group.input_axes(kind, axes))
        };
    }

    macro_rules! simple {
        ($variant:ident,$($name:ident : $type:ident => $read:ident),+ $(,)?)=>{
            {
                let mut group=group!()?;
                $(let $name=group.required(stringify!($name),$type)?;)+
                Ok(Box::new(move |resolver|Ok(PlotInput::$variant {$($name:$name.$read(resolver)?,)+})))
            }
        };
    }
    if matches!(
        (kind, mode),
        (PlotKind::Heatmap, "grid")
            | (PlotKind::Scatter, "cells")
            | (PlotKind::LinePath, "columns")
            | (PlotKind::Line | PlotKind::Scatter, "wide" | "indexed")
            | (
                PlotKind::Boxplot | PlotKind::Boxenplot | PlotKind::Violin | PlotKind::Raincloud,
                "wide" | "columns"
            )
    ) {
        let group = Group::new(
            item,
            &allowed,
            &prefix,
            format!("{path}.cells"),
            fallback,
            requirements,
        )?
        .rectangular(path)
        .input_axes(kind, axes);
        return collection::read(group, kind, mode);
    }
    match (kind, mode) {
        (PlotKind::ConfusionMatrix, "predictions" | "counts" | "mass" | "proportions") => {
            confusion::read(group!()?, mode)
        }
        (PlotKind::Table, _) => super::table::read_input(item, mode, path, fallback, requirements),
        (PlotKind::Scatter, "xy") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let y_type: String = field(group.fields, "y_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let y_dur = read_duration_unit(group.fields, "y_duration_unit", &y_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let y_bt = axis_binding_type(&y_type, true)?;
            let x = group.required("x", x_bt)?;
            let y = group.required("y", y_bt)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Scatter {
                    cells: false,
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    y: resolve_axis(&y, &y_type, y_dur, resolver)?,
                })
            }))
        }
        (PlotKind::CovarianceEllipse, "samples")
        | (PlotKind::DataEllipse, "t" | "norm" | "euclid") => {
            use crate::plots::ellipse::{EllipseMode, EllipseSpec};
            let mut group = group!()?;
            let fields = group.fields;
            let policy = match mode {
                "samples" => EllipseMode::Scatter(field(fields, "n_std", None)?),
                "norm" => EllipseMode::Data(EllipseSpec::norm(field(fields, "level", None)?)?),
                "t" => EllipseMode::Data(
                    EllipseSpec::student_t(field(fields, "level", None)?)?
                        .nu(field(fields, "nu", Some(5.))?)?
                        .tolerance(field(fields, "tolerance", Some(0.01))?)?
                        .max_iterations(field(fields, "max_iterations", Some(25))?)?,
                ),
                _ => {
                    let mut spec = EllipseSpec::euclid(field(fields, "radius", None)?)?;
                    let center: Option<Vec<f64>> = field(fields, "center", Some(None))?;
                    let unit: Option<String> = field(fields, "radius_unit", Some(None))?;
                    if let Some(c) = center {
                        spec =
                            spec.center(c.try_into().map_err(|_| invalid("expected center[2]"))?)?;
                    }
                    if let Some(u) = unit {
                        spec = spec.radius_unit(crate::units::Unit::parse(&u)?)?;
                    }
                    EllipseMode::Data(spec)
                }
            };
            let x = group.required("x", Numeric)?;
            let y = group.required("y", Numeric)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::EllipseSamples {
                    x: x.numeric(resolver)?,
                    y: y.numeric(resolver)?,
                    weights: weights.map(|v| v.numeric(resolver)).transpose()?,
                    mode: policy,
                })
            }))
        }
        (PlotKind::CovarianceEllipse, "supplied") => {
            let fields = crate::recipe::codec::table(item, &allowed)?;
            let n_std = field(fields, "n_std", None)?;
            let c: Vec<f64> = field(fields, "center", None)?;
            let s: Vec<Vec<f64>> = field(fields, "covariance", None)?;
            if c.len() != 2 || s.len() != 2 || s.iter().any(|r| r.len() != 2) {
                return Err(invalid("expected center[2] and covariance[2,2]"));
            }
            Ok(Box::new(move |_| {
                Ok(PlotInput::SuppliedEllipse {
                    center: [c[0], c[1]],
                    covariance: [[s[0][0], s[0][1]], [s[1][0], s[1][1]]],
                    n_std,
                    weights: None,
                })
            }))
        }
        (PlotKind::Regression, "xy") => simple!(Regression,x:Numeric=>numeric,y:Numeric=>numeric),
        (PlotKind::Marginal, "xy") => simple!(Marginal,x:Numeric=>numeric,y:Numeric=>numeric),
        (PlotKind::Density, "samples") => {
            let mut group = group!()?;
            let values = group.required("values", Numeric)?;
            let weights = group.optional("weights", Numeric)?;
            let grid = group
                .fields
                .get("grid")
                .map(|item| read_grid(item, &format!("{prefix}.grid"), requirements))
                .transpose()?;
            Ok(Box::new(move |resolver| {
                let values = values.numeric(resolver)?;
                let weights = weights.map(|w| w.numeric(resolver)).transpose()?;
                if let Some(w) = &weights {
                    crate::stats::FitWeights::Numeric(w.clone()).validate(
                        crate::stats::WeightKind::Case,
                        values.len(),
                        None,
                    )?;
                }
                let grid = grid
                    .map(|req| {
                        resolver.with_nested_layer(|resolver| {
                            let grid = crate::data::EvaluationGrid::points(req.numeric(resolver)?);
                            grid.validate_density()?;
                            Ok(grid)
                        })
                    })
                    .transpose()?;
                Ok(PlotInput::Density {
                    values,
                    weights,
                    grid,
                })
            }))
        }
        (PlotKind::Density, "curve") => {
            simple!(DensityCurve, x: Numeric => numeric, density: Numeric => numeric)
        }
        (PlotKind::Ecdf, "samples") => {
            let mut group = group!()?;
            let values = group.required("values", Numeric)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                let values = values.numeric(resolver)?;
                let weights = weights.map(|w| w.numeric(resolver)).transpose()?;
                if let Some(w) = &weights {
                    if w.len() != values.len() {
                        return Err(invalid(format!(
                            "ecdf: expected {} weights, got {}",
                            values.len(),
                            w.len()
                        )));
                    }
                    if w.get_unit().is_some_and(|unit| {
                        unit.is_log_position() || unit.may_be_temperature_point()
                    }) {
                        return Err(invalid("ecdf: weights must have additive units"));
                    }
                    crate::stats::FitWeights::Numeric(w.clone()).validate_rows(
                        crate::stats::WeightKind::Case,
                        values.len(),
                        None,
                    )?;
                }
                Ok(PlotInput::Ecdf { values, weights })
            }))
        }
        (PlotKind::Qq, "samples") => simple!(Qq,values:Numeric=>numeric),
        (PlotKind::Stairs, "edges") => {
            let mut group = group!()?;
            let edges_type: String = field(group.fields, "edges_type", Some("numeric".to_owned()))?;
            let edges_dur = read_duration_unit(group.fields, "edges_duration_unit", &edges_type)?;
            let edges_bt = axis_binding_type(&edges_type, false)?;
            let edges = group.required("edges", edges_bt)?;
            let values = group.required("values", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Stairs {
                    edges: resolve_axis(&edges, &edges_type, edges_dur, resolver)?,
                    values: values.numeric(resolver)?,
                    indexed: false,
                })
            }))
        }
        (PlotKind::Stairs, "indexed") => {
            let mut group = group!()?;
            let values = group.required("values", Numeric)?;
            Ok(Box::new(move |resolver| {
                let values = values.numeric(resolver)?;
                let n = values.len();
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "indexed stairs edges represent exact interval boundary counts"
                )]
                let generated: Vec<f64> = (0..=n).map(|i| i as f64).collect();
                let origin = crate::data::DataSourceInfo::direct(vec![n + 1])
                    .generated(crate::data::BindingGeneration::RowPosition, vec![n + 1]);
                let col = crate::NumericValues::new("edges", generated).with_source(origin)?;
                let edges = AxisValues::Numeric(col);
                Ok(PlotInput::Stairs {
                    edges,
                    values,
                    indexed: true,
                })
            }))
        }
        (
            PlotKind::Boxplot
            | PlotKind::Boxenplot
            | PlotKind::Violin
            | PlotKind::Ridgeline
            | PlotKind::Raincloud,
            "samples",
        ) => {
            let mut group = group!()?;
            let positions = Position::read(&mut group, false)?;
            let value = group.required(
                if kind == PlotKind::Raincloud {
                    "values"
                } else {
                    "value"
                },
                Numeric,
            )?;
            Ok(Box::new(move |resolver| {
                let category = positions.resolve(resolver)?;
                let value = value.numeric(resolver)?;
                Ok(match kind {
                    PlotKind::Boxplot => PlotInput::Boxplot {
                        sets: None,
                        category: crate::input::Positions::new(category),
                        value,
                    },
                    PlotKind::Boxenplot => PlotInput::Boxenplot {
                        category: crate::input::Positions::new(category),
                        value,
                    },
                    PlotKind::Violin => PlotInput::Violin {
                        sets: None,
                        category: crate::input::Positions::new(category),
                        value,
                    },
                    PlotKind::Ridgeline => PlotInput::Ridgeline {
                        category: crate::input::Positions::new(category),
                        value,
                    },
                    PlotKind::Raincloud => PlotInput::Raincloud {
                        input: RaincloudInput::samples(category, value),
                    },
                    _ => unreachable!("distribution kind"),
                })
            }))
        }
        (PlotKind::Heatmap, "cells") => {
            let mut group = group!()?;
            let x = group.required("x", Category)?;
            let y = group.required("y", Category)?;
            let fill = group.required("fill", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Heatmap {
                    x: x.category(resolver)?,
                    y: y.category(resolver)?,
                    fill: fill.numeric(resolver)?,
                    confusion: None,
                })
            }))
        }
        (PlotKind::StackedBar | PlotKind::StackedHorizontalBar, "estimates") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let value = group.required("value", Numeric)?;
            let series = group.required("series", Category)?;
            Ok(Box::new(move |resolver| {
                let category = category.bind(resolver)?;
                let value = value.numeric(resolver)?;
                let series = series.category(resolver)?;
                Ok(if kind == PlotKind::StackedBar {
                    PlotInput::StackedBar {
                        category,
                        value,
                        series,
                    }
                } else {
                    PlotInput::StackedHorizontalBar {
                        category,
                        value,
                        series,
                    }
                })
            }))
        }
        (PlotKind::Line, "indexed_vector") => {
            let mut group = group!()?;
            let y = group.required("y", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::line_indexed(y.numeric(resolver)?))
            }))
        }
        (PlotKind::Line, "function") => function::read_line(
            item,
            &allowed,
            &prefix,
            &domain,
            fallback,
            requirements,
            axes,
        ),
        (PlotKind::Line | PlotKind::Trajectory, "xy") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let y_type: String = field(group.fields, "y_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let y_dur = read_duration_unit(group.fields, "y_duration_unit", &y_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let y_bt = axis_binding_type(&y_type, false)?;
            let x = group.required("x", x_bt)?;
            let y = group.required("y", y_bt)?;
            let groups = if kind == PlotKind::Trajectory {
                Some(group.required("group", Category)?)
            } else {
                if group.fields.contains_key("group") {
                    return Err(invalid("ordinary Line configures group on the plot"));
                }
                None
            };
            Ok(Box::new(move |resolver| {
                let x = resolve_axis(&x, &x_type, x_dur, resolver)?;
                let y = resolve_axis(&y, &y_type, y_dur, resolver)?;
                Ok(if let Some(group) = groups {
                    PlotInput::Trajectory {
                        x,
                        y,
                        group: group.discrete_keys(resolver)?,
                    }
                } else {
                    PlotInput::Line { x, y }
                })
            }))
        }
        (PlotKind::Stackplot, _) => {
            stackplot::read(item, mode, &allowed, &prefix, fallback, requirements, axes)
        }
        (PlotKind::Horizon, "observations") => {
            let mut group = group!()?;
            *horizon_group =
                crate::recipe::collection::CategoryRequest::optional(&mut group, "group")?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let value = group.required("value", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Horizon {
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    value: value.numeric(resolver)?,
                })
            }))
        }
        (PlotKind::Area, "records") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let value = group.required("value", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Area {
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    value: value.numeric(resolver)?,
                })
            }))
        }
        (PlotKind::Ribbon, "records") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let lower = group.required("lower", Numeric)?;
            let upper = group.required("upper", Numeric)?;
            let mask = group.optional("where", BindingValueType::Boolean)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Ribbon {
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    lower: lower.numeric(resolver)?,
                    upper: upper.numeric(resolver)?,
                    mask: mask.as_ref().map(|r| r.boolean(resolver)).transpose()?,
                })
            }))
        }
        (PlotKind::FillBetween, "records") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let first = group.required("first", Numeric)?;
            let second = group.required("second", Numeric)?;
            let mask = group.optional("where", BindingValueType::Boolean)?;
            Ok(Box::new(move |resolver| {
                let condition = mask
                    .as_ref()
                    .map(|r| r.boolean(resolver))
                    .transpose()?
                    .map(crate::plots::FillCondition::Mask);
                Ok(PlotInput::FillBetween {
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    first: first.numeric(resolver)?,
                    second: second.numeric(resolver)?,
                    condition,
                })
            }))
        }
        (PlotKind::Step, "xy") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let y = group.required("y", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Step {
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    y: y.numeric(resolver)?,
                })
            }))
        }
        (PlotKind::PartialDependence, "individual" | "average") => {
            dependence::read(item, mode, &allowed, &prefix, fallback, requirements, axes)
        }
        (PlotKind::SummaryLine, "samples") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let value = group.required("value", Numeric)?;
            let weight_kind =
                match field::<String>(group.fields, "weight_kind", Some("case".into()))?.as_str() {
                    "case" => crate::stats::WeightKind::Case,
                    "frequency" => crate::stats::WeightKind::Frequency,
                    _ => {
                        return Err(invalid(
                            "summary_line weight_kind must be case or frequency",
                        ))
                    }
                };
            let weights = group.optional(
                "weights",
                if weight_kind == crate::stats::WeightKind::Frequency {
                    BindingValueType::Frequency
                } else {
                    Numeric
                },
            )?;
            if weights.is_none() && group.fields.contains_key("weight_kind") {
                return Err(invalid("summary_line weight_kind requires weights"));
            }
            let sampling_units = group.optional("sampling_units", Category)?;
            Ok(Box::new(move |resolver| {
                let x = resolve_axis(&x, &x_type, x_dur, resolver)?;
                let value = value.numeric(resolver)?;
                let weights = weights
                    .as_ref()
                    .map(|w| {
                        Ok::<_, crate::Error>(
                            if weight_kind == crate::stats::WeightKind::Frequency {
                                crate::stats::FitWeights::Frequency(
                                    resolver
                                        .integer(&w.reference)
                                        .map_err(|error| w.context(error))?,
                                )
                            } else {
                                crate::stats::FitWeights::Numeric(w.numeric(resolver)?)
                            },
                        )
                    })
                    .transpose()?;
                let sampling_units = sampling_units
                    .as_ref()
                    .map(|u| u.category(resolver))
                    .transpose()?;
                Ok(PlotInput::SummaryLine {
                    x,
                    value,
                    weights,
                    sampling_units,
                })
            }))
        }
        (PlotKind::Histogram | PlotKind::Boxplot | PlotKind::Violin, "sample_sets") => {
            let mut rows = Vec::new();
            for (i, entry) in crate::recipe::codec::array_items(item)?.enumerate() {
                let p = format!("{prefix}[{i}]");
                let mut group = Group::new(entry, &allowed, &p, &p, fallback, requirements)?
                    .input_axes(kind, axes);
                let key = field::<crate::data::RawKey>(group.fields, "level", None)?;
                let values = group.required("values", Numeric)?;
                let weight = group.optional("weights", Numeric)?;
                crate::data::source::push_source(&mut rows, (key, values, weight))?;
            }
            if rows.is_empty() {
                return Err(invalid("sample_sets requires at least one group"));
            }
            Ok(Box::new(move |resolver| {
                let mut weights = Vec::new();
                let parts = crate::data::source::collect_source(rows.into_iter().map(
                    |(key, values, w)| {
                        resolver.with_nested_layer(|r| {
                            let values = values.numeric(r)?;
                            if let Some(w) = w {
                                crate::data::source::push_source(
                                    &mut weights,
                                    (key.clone(), w.numeric(r)?),
                                )?;
                            }
                            Ok((key, values))
                        })
                    },
                ))?;
                if kind == PlotKind::Histogram {
                    let mut input = HistogramInput::sample_sets(parts)?;
                    if !weights.is_empty() {
                        input = input.sample_weights(weights)?;
                    }
                    Ok(PlotInput::Histogram { input })
                } else {
                    PlotInput::distribution_sets(parts, kind)
                }
            }))
        }
        (PlotKind::LinePath, "series") => {
            let mut series = Vec::new();
            for (i, entry) in crate::recipe::codec::array_items(item)?.enumerate() {
                let p = format!("{prefix}[{i}]");
                let mut group = Group::new(entry, &allowed, &p, &p, fallback, requirements)?
                    .input_axes(kind, axes);
                let key = field::<crate::data::RawKey>(group.fields, "level", None)?;
                let x = read_axis_role(&mut group, "x", false)?;
                let y = read_axis_role(&mut group, "y", false)?;
                crate::data::source::push_source(&mut series, (key, x, y))?;
            }
            if series.is_empty() {
                return Err(invalid("line_path requires at least one series"));
            }
            Ok(Box::new(move |resolver| {
                let parts = crate::data::source::collect_source(series.into_iter().map(
                    |(key, (x, xt, xu), (y, yt, yu))| {
                        resolver.with_nested_layer(|r| {
                            Ok((
                                key,
                                resolve_axis(&x, &xt, xu, r)?,
                                resolve_axis(&y, &yt, yu, r)?,
                            ))
                        })
                    },
                ))?;
                PlotInput::path_series(parts.into_iter())
            }))
        }
        (PlotKind::LinePath, "xy") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let y_type: String = field(group.fields, "y_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let y_dur = read_duration_unit(group.fields, "y_duration_unit", &y_type)?;
            let x_bt = axis_binding_type(&x_type, false)?;
            let y_bt = axis_binding_type(&y_type, false)?;
            let x = group.required("x", x_bt)?;
            let y = group.required("y", y_bt)?;
            let group = group.optional("group", Category)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::LinePath {
                    layout: crate::input::series::PathLayout::Rows,
                    x: resolve_axis(&x, &x_type, x_dur, resolver)?,
                    y: resolve_axis(&y, &y_type, y_dur, resolver)?,
                    group: group
                        .as_ref()
                        .map(|value| value.discrete_keys(resolver))
                        .transpose()?,
                })
            }))
        }
        (PlotKind::LinePath, "function") => function::read_line_path(
            item,
            &allowed,
            &prefix,
            &domain,
            fallback,
            requirements,
            axes,
        ),
        (PlotKind::Stem, "records") => {
            let mut group = group!()?;
            let pos_type: String =
                field(group.fields, "position_type", Some("numeric".to_owned()))?;
            let pos_dur = read_duration_unit(group.fields, "position_duration_unit", &pos_type)?;
            let pos_bt = axis_binding_type(&pos_type, true)?;
            let position = group.required("position", pos_bt)?;
            let value = group.required("value", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Stem {
                    position: resolve_axis(&position, &pos_type, pos_dur, resolver)?,
                    value: value.numeric(resolver)?,
                    orientation: crate::coordinates::Orientation::Vertical,
                })
            }))
        }
        (PlotKind::Errorbar, "records") => {
            let mut group = group!()?;
            let x_type: String = field(group.fields, "x_type", Some("numeric".to_owned()))?;
            let x_dur = read_duration_unit(group.fields, "x_duration_unit", &x_type)?;
            let x_bt = axis_binding_type(&x_type, true)?;
            let x = group.required("x", x_bt)?;
            let y_type: String = field(group.fields, "y_type", Some("numeric".to_owned()))?;
            let y_dur = read_duration_unit(group.fields, "y_duration_unit", &y_type)?;
            let y_bt = axis_binding_type(&y_type, true)?;
            let y = group.required("y", y_bt)?;
            let x_err = errorbar::read_range_errors(&mut group, "x_error", &x_type)?;
            let y_err = errorbar::read_range_errors(&mut group, "y_error", &y_type)?;
            if x_err.is_none() && y_err.is_none() {
                return Err(invalid(
                    "errorbar input requires at least one of x_error or y_error",
                ));
            }
            Ok(Box::new(move |resolver| {
                let x = resolve_axis(&x, &x_type, x_dur, resolver)?;
                let y = resolve_axis(&y, &y_type, y_dur, resolver)?;
                let mut arms = errorbar::build_error_arms(x_err, y_err, resolver)?;
                arms.bind_scalar_units(
                    x.as_numeric().and_then(crate::NumericValues::get_unit),
                    y.as_numeric().and_then(crate::NumericValues::get_unit),
                );
                Ok(PlotInput::Errorbar {
                    x,
                    y,
                    arms: Box::new(arms),
                })
            }))
        }
        (PlotKind::Rugplot, "values") => {
            let mut group = group!()?;
            let val_type: String = field(group.fields, "value_type", Some("numeric".to_owned()))?;
            let val_dur = read_duration_unit(group.fields, "value_duration_unit", &val_type)?;
            let val_bt = axis_binding_type(&val_type, true)?;
            let value = group.required("value", val_bt)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Rugplot {
                    values: resolve_axis(&value, &val_type, val_dur, resolver)?,
                    side: crate::coordinates::AxisSide::Bottom,
                })
            }))
        }
        (PlotKind::Dotplot, "samples") => {
            let mut group = group!()?;
            let value = group.required("value", Numeric)?;
            let weight_kind =
                match field::<String>(group.fields, "weight_kind", Some("frequency".into()))?
                    .as_str()
                {
                    "case" => crate::stats::WeightKind::Case,
                    "frequency" => crate::stats::WeightKind::Frequency,
                    _ => {
                        return Err(invalid("dotplot weight_kind must be case or frequency"));
                    }
                };
            let weights = group.optional(
                "weights",
                if weight_kind == crate::stats::WeightKind::Frequency {
                    BindingValueType::Frequency
                } else {
                    Numeric
                },
            )?;
            if weights.is_none() && group.fields.contains_key("weight_kind") {
                return Err(invalid("dotplot weight_kind requires weights"));
            }
            Ok(Box::new(move |resolver| {
                let values = value.numeric(resolver)?;
                let weights = weights
                    .as_ref()
                    .map(|w| {
                        Ok::<_, crate::Error>(
                            if weight_kind == crate::stats::WeightKind::Frequency {
                                crate::stats::FitWeights::Frequency(
                                    resolver
                                        .integer(&w.reference)
                                        .map_err(|error| w.context(error))?,
                                )
                            } else {
                                crate::stats::FitWeights::Numeric(w.numeric(resolver)?)
                            },
                        )
                    })
                    .transpose()?;
                Ok(PlotInput::Dotplot(
                    crate::input::dotplot::DotplotInput::Samples { values, weights },
                ))
            }))
        }
        (PlotKind::Dotplot, "bins") => {
            let mut group = group!()?;
            let centers = group.required("centers", Numeric)?;
            let counts = group.required("counts", BindingValueType::Frequency)?;
            Ok(Box::new(move |resolver| {
                let centers = centers.numeric(resolver)?;
                let counts = resolver
                    .integer(&counts.reference)
                    .map_err(|error| counts.context(error))?;
                Ok(PlotInput::Dotplot(
                    crate::input::dotplot::DotplotInput::BinCenters { centers, counts },
                ))
            }))
        }
        (PlotKind::Dotplot, "bin_edges") => {
            let mut group = group!()?;
            let edges = group.required("edges", Numeric)?;
            let counts = group.required("counts", BindingValueType::Frequency)?;
            Ok(Box::new(move |resolver| {
                let edges = edges.numeric(resolver)?;
                let counts = resolver
                    .integer(&counts.reference)
                    .map_err(|error| counts.context(error))?;
                Ok(PlotInput::Dotplot(
                    crate::input::dotplot::DotplotInput::BinEdges { edges, counts },
                ))
            }))
        }
        (PlotKind::Dotplot, "quantiles") => {
            let mut group = group!()?;
            let probs = group.required("quantile_probabilities", Numeric)?;
            let values = group.required("quantile_values", Numeric)?;
            Ok(Box::new(move |resolver| {
                let probabilities = probs.numeric(resolver)?;
                let values = values.numeric(resolver)?;
                crate::input::dotplot::validate_supplied_quantiles_basic(&probabilities, &values)?;
                Ok(PlotInput::Dotplot(
                    crate::input::dotplot::DotplotInput::Quantiles {
                        probabilities,
                        values,
                    },
                ))
            }))
        }
        (PlotKind::Strip, "records") => {
            let mut group = group!()?;
            let cat_type: String =
                field(group.fields, "category_type", Some("category".to_owned()))?;
            let cat_dur = read_duration_unit(group.fields, "category_duration_unit", &cat_type)?;
            let cat_bt = axis_binding_type(&cat_type, true)?;
            let category = group.required("category", cat_bt)?;
            let value = group.required("value", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Strip {
                    category: crate::input::Positions::new(resolve_axis(
                        &category, &cat_type, cat_dur, resolver,
                    )?),
                    value: value.numeric(resolver)?,
                    orientation: crate::coordinates::Orientation::Vertical,
                })
            }))
        }
        (PlotKind::Eventplot, "events" | "sets") => {
            let mut group = Group::new(
                item,
                &allowed,
                &prefix,
                format!("{path}.lanes"),
                fallback,
                requirements,
            )?
            .input_axes(kind, axes);
            let offsets = EventAxis::optional(&mut group, "line_offsets")?;
            let lengths = EventAxis::optional(&mut group, "line_lengths")?;
            let parent_binding = group.binding().map(str::to_owned);
            let build: BuildInput = if mode == "events" {
                let mut rows = group!()?;
                let (time, time_type, time_dur) = read_axis_role(&mut rows, "time", true)?;
                let lane = rows.optional("lane", Category)?;
                Box::new(move |resolver| {
                    let times = resolve_axis(&time, &time_type, time_dur, resolver)?;
                    let lanes = lane.map(|l| l.category(resolver)).transpose()?;
                    Ok(PlotInput::Eventplot {
                        times,
                        layout: crate::input::events::EventLayout::Rows { lanes },
                        line_offsets: None,
                        line_lengths: None,
                        orientation: crate::coordinates::Orientation::Horizontal,
                    })
                })
            } else {
                let lanes = required(group.fields, "lanes")?;
                let allowed = grammar::names(modes::EVENTPLOT_LANE);
                let mut specs = Vec::new();
                for (i, entry) in crate::recipe::codec::array_items(lanes)?.enumerate() {
                    let p = format!("{prefix}.lanes[{i}]");
                    let mut lane = Group::new(
                        entry,
                        &allowed,
                        &p,
                        &p,
                        parent_binding.as_deref(),
                        requirements,
                    )?
                    .input_axes(kind, axes);
                    let key = field::<crate::data::RawKey>(lane.fields, "level", None)?;
                    let time = read_axis_role(&mut lane, "time", true)?;
                    crate::data::source::push_source(&mut specs, (key, time))?;
                }
                if specs.is_empty() {
                    return Err(invalid("eventplot_sets requires at least one lane"));
                }
                Box::new(move |resolver| {
                    let parts = crate::data::source::collect_source(specs.into_iter().map(
                        |(key, (time, kind, duration))| {
                            resolver.with_nested_layer(|r| {
                                Ok((key, resolve_axis(&time, &kind, duration, r)?))
                            })
                        },
                    ))?;
                    PlotInput::eventplot_sets(parts)
                })
            };
            Ok(Box::new(move |resolver| {
                let mut input = build(resolver)?;
                let PlotInput::Eventplot {
                    layout,
                    line_offsets,
                    line_lengths,
                    ..
                } = &mut input
                else {
                    return Err(invalid("expected eventplot input"));
                };
                let count = layout.lane_count()?;
                if let Some(axis) = offsets {
                    let values = axis.resolve(resolver)?;
                    crate::input::events::validate_line_offsets(&values, count)?;
                    *line_offsets = Some(values);
                }
                if let Some(axis) = lengths {
                    let values = axis.resolve(resolver)?;
                    crate::input::events::validate_line_lengths(&values, count)?;
                    *line_lengths = Some(values);
                }
                Ok(input)
            }))
        }
        (PlotKind::Timeline, "endpoints" | "durations") => {
            let mut rows = group!()?;
            let (start, start_type, start_dur) = read_axis_role(&mut rows, "start", false)?;
            let second_name = if mode == "endpoints" {
                "end"
            } else {
                "duration"
            };
            let (second, second_type, second_dur) = read_axis_role(&mut rows, second_name, false)?;
            if mode == "durations" && !matches!(second_type.as_str(), "numeric" | "duration") {
                return Err(invalid(
                    "timeline duration requires numeric or duration values",
                ));
            }
            let lane = rows.optional("lane", Category)?;
            let lane_lower = optional_axis_role(&mut rows, "lane_lower", false)?;
            let lane_height = optional_axis_role(&mut rows, "lane_height", true)?;
            if lane_lower.is_some() != lane_height.is_some() {
                return Err(invalid(
                    "timeline lane_lower and lane_height must be supplied together as a pair",
                ));
            }
            if lane.is_some() && lane_lower.is_some() {
                return Err(invalid(
                    "timeline categorical lane and per-span lane_lower/lane_height are mutually exclusive",
                ));
            }
            let is_endpoints = mode == "endpoints";
            Ok(Box::new(move |resolver| {
                let start = resolve_axis(&start, &start_type, start_dur, resolver)?;
                let second = resolve_axis(&second, &second_type, second_dur, resolver)?;
                let span = if is_endpoints {
                    crate::input::timeline::TimelineSpanInput::End(second)
                } else {
                    crate::input::timeline::TimelineSpanInput::Duration(second)
                };
                crate::input::timeline::validate_span_input(&start, &span)?;
                let lanes = lane.map(|l| l.category(resolver)).transpose()?;
                let lane_extent = match (lane_lower, lane_height) {
                    (Some((lo_req, lo_kind, lo_dur)), Some((ht_req, ht_kind, ht_dur))) => {
                        let lower = resolve_axis(&lo_req, &lo_kind, lo_dur, resolver)?;
                        let height = resolve_axis(&ht_req, &ht_kind, ht_dur, resolver)?;
                        Some(crate::input::timeline::TimelineLaneExtent { lower, height })
                    }
                    _ => None,
                };
                crate::input::timeline::validate_lane_placement(
                    start.len(),
                    lanes.as_ref(),
                    lane_extent.as_ref(),
                    crate::plots::TimelineOverlap::Overlay,
                )?;
                Ok(PlotInput::Timeline {
                    start,
                    span,
                    lanes,
                    lane_extent,
                    overlap: crate::plots::TimelineOverlap::Overlay,
                })
            }))
        }
        (PlotKind::Euler | PlotKind::Upset, "indicators") => {
            let mut group = group!()?;
            let set_refs = group.required_list("sets", BindingValueType::Boolean)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                let mut columns = Vec::with_capacity(set_refs.len());
                let mut keys = Vec::with_capacity(set_refs.len());
                for req in &set_refs {
                    let col = req.boolean(resolver)?;
                    let key = col
                        .field_key()
                        .cloned()
                        .unwrap_or_else(|| crate::data::RawKey::String(col.name().to_owned()));
                    keys.push(key);
                    columns.push(col);
                }
                let set_keys = crate::data::RawKeyValues::new("set_keys", keys)?;
                let membership =
                    crate::data::SetMembership::from_indicator_columns(set_keys, columns)?;
                let weights = weights.as_ref().map(|w| w.numeric(resolver)).transpose()?;
                Ok(set_input(kind, membership, weights))
            }))
        }
        (PlotKind::Euler | PlotKind::Upset, "indicator_matrix") => {
            let mut group = group!()?;
            let family = kind.name();
            let set_keys_raw: Vec<crate::data::RawKey> = field(group.fields, "set_keys", None)?;
            let flags_item = group.fields.get("flags").ok_or_else(|| {
                invalid(format!("{family}.input.indicator_matrix.flags is required"))
            })?;
            let rows = super::codec::array_items(flags_item)?;
            let n = rows.len();
            let k = set_keys_raw.len();
            if kind == PlotKind::Euler && !(1..=10).contains(&k) {
                return Err(invalid("Euler requires 1 to 10 sets"));
            }
            // Only allocate for validated rows, not the product of two unchecked lengths.
            let mut flat = Vec::new();
            for (r_idx, row_item) in rows.enumerate() {
                crate::operation::check()?;
                let cells = super::codec::array_items(row_item)?;
                if cells.len() != k {
                    return Err(invalid(format!(
                        "{family}.input.indicator_matrix.flags[{r_idx}] has {} entries, expected {k}",
                        cells.len()
                    )));
                }
                crate::data::source::reserve_source(&mut flat, k)?;
                for (column, cell) in cells.enumerate() {
                    let value = if let Some(flag) = cell.as_bool() {
                        Some(flag)
                    } else if cell.is_table_like()
                        && table(cell, &["null"])?.get("null").and_then(Item::as_bool) == Some(true)
                    {
                        None
                    } else {
                        return Err(invalid(format!(
                            "{family}.input.indicator_matrix.flags[{r_idx}][{column}] expects boolean or {{ null = true }}"
                        )));
                    };
                    flat.push(value);
                }
            }
            let set_keys = crate::data::RawKeyValues::new("set_keys", set_keys_raw)?;
            let flags = crate::data::NdArray::nullable([n, k], flat)?;
            let membership = crate::data::SetMembership::indicators(set_keys, flags)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                let weights = weights.as_ref().map(|w| w.numeric(resolver)).transpose()?;
                Ok(set_input(kind, membership.clone(), weights))
            }))
        }
        (PlotKind::Euler | PlotKind::Upset, "counts") => {
            let fields = table(item, &["set_keys", "count_mode", "intersections"])?;
            let set_keys_raw: Vec<crate::data::RawKey> = field(fields, "set_keys", None)?;
            let count_mode_str: String = field(fields, "count_mode", Some("exclusive".to_owned()))?;
            let count_mode = crate::data::CountMode::parse(&count_mode_str)?;
            let inter_item = fields
                .get("intersections")
                .ok_or_else(|| invalid("upset.input.counts.intersections is required"))?;
            let mut entries = Vec::new();
            for entry in super::codec::array_items(inter_item)? {
                let entry_fields = table(entry, &["keys", "count"])?;
                let keys: Vec<crate::data::RawKey> = field(entry_fields, "keys", None)?;
                let count: crate::data::ExactInteger = field(entry_fields, "count", None)?;
                entries.push((keys, count));
            }
            let set_keys = crate::data::RawKeyValues::new("set_keys", set_keys_raw)?;
            let membership = crate::data::SetMembership::counts(set_keys, entries, count_mode)?;
            Ok(Box::new(move |_| {
                Ok(set_input(kind, membership.clone(), None))
            }))
        }
        (PlotKind::Euler | PlotKind::Upset, "mass") => {
            let fields = table(item, &["set_keys", "count_mode", "unit", "intersections"])?;
            let set_keys_raw: Vec<crate::data::RawKey> = field(fields, "set_keys", None)?;
            let count_mode_str: String = field(fields, "count_mode", Some("exclusive".to_owned()))?;
            let count_mode = crate::data::CountMode::parse(&count_mode_str)?;
            let unit_expr: Option<String> = field(fields, "unit", Some(None))?;
            let inter_item = fields
                .get("intersections")
                .ok_or_else(|| invalid("upset.input.mass.intersections is required"))?;
            let mut entries = Vec::new();
            for entry in super::codec::array_items(inter_item)? {
                let entry_fields = table(entry, &["keys", "mass"])?;
                let keys: Vec<crate::data::RawKey> = field(entry_fields, "keys", None)?;
                let mass: f64 = field(entry_fields, "mass", None)?;
                entries.push((keys, mass));
            }
            let set_keys = crate::data::RawKeyValues::new("set_keys", set_keys_raw)?;
            let mut membership = crate::data::SetMembership::mass(set_keys, entries, count_mode)?;
            if let Some(u) = unit_expr {
                membership = membership.unit(u)?;
            }
            Ok(Box::new(move |_| {
                Ok(set_input(kind, membership.clone(), None))
            }))
        }
        (PlotKind::Ohlc, "records") => {
            let mut rows = group!()?;
            let (time, time_type, time_dur) = read_axis_role(&mut rows, "time", false)?;
            let open = rows.required("open", Numeric)?;
            let high = rows.required("high", Numeric)?;
            let low = rows.required("low", Numeric)?;
            let close = rows.required("close", Numeric)?;
            Ok(Box::new(move |resolver| {
                let time = resolve_axis(&time, &time_type, time_dur, resolver)?;
                let open = open.numeric(resolver)?;
                let high = high.numeric(resolver)?;
                let low = low.numeric(resolver)?;
                let close = close.numeric(resolver)?;
                crate::input::ohlc::validate_ohlc_input(&time, &open, &high, &low, &close)?;
                Ok(PlotInput::Ohlc {
                    time,
                    open,
                    high,
                    low,
                    close,
                    style: crate::plots::OhlcStyle::Candle,
                })
            }))
        }
        (PlotKind::CalendarHeatmap, "observations") => {
            let mut rows = group!()?;
            let dates_type: String = field(rows.fields, "dates_type", Some("date".to_owned()))?;
            if !matches!(dates_type.as_str(), "date" | "instant") {
                return Err(invalid(format!(
                    "calendar_heatmap dates_type must be \"date\" or \"instant\"; got {dates_type:?}"
                )));
            }
            let dates_req = rows.required("dates", axis_binding_type(&dates_type, false)?)?;
            let values_req = rows.required("values", Numeric)?;
            Ok(Box::new(move |resolver| {
                let dates = resolve_axis(
                    &dates_req,
                    &dates_type,
                    crate::data::DurationUnit::Nanosecond,
                    resolver,
                )?;
                let values = values_req.numeric(resolver)?;
                crate::input::calendar::validate_calendar_heatmap_input(&dates, &values)?;
                Ok(PlotInput::CalendarHeatmap { dates, values })
            }))
        }
        (
            PlotKind::Forest | PlotKind::Coefficient | PlotKind::Interaction,
            "intervals" | "estimates",
        ) => {
            let label = match kind {
                PlotKind::Interaction => "condition",
                _ => "term",
            };
            let mut group = group!()?;
            let category = group.required(label, Category)?;
            let estimate = group.required("estimate", Numeric)?;
            let bounds = optional_bounds(&mut group)?;
            if mode == "intervals" && bounds.is_none() {
                return Err(invalid("interval input requires lower and upper"));
            }
            let reference: f64 = if kind == PlotKind::Forest {
                field(group.fields, "reference", Some(0.0))?
            } else {
                0.0
            };
            let groups = if kind == PlotKind::Interaction {
                Some(group.required("group", Category)?)
            } else {
                None
            };
            Ok(Box::new(move |resolver| {
                let category = category.category(resolver)?;
                let estimate = estimate.numeric(resolver)?;
                let bounds = bounds
                    .map(|(lower, upper)| numeric_bounds(&lower, &upper, resolver))
                    .transpose()?;
                Ok(match kind {
                    PlotKind::Forest => PlotInput::Forest {
                        term: category,
                        estimate,
                        bounds: bounds.expect("required bounds"),
                        reference,
                    },
                    PlotKind::Coefficient => {
                        let input = bounds.map_or_else(
                            || CoefficientInput::estimates(estimate.clone()),
                            |bounds| {
                                CoefficientInput::estimates_with_intervals(estimate.clone(), bounds)
                            },
                        );
                        PlotInput::Coefficient {
                            term: category,
                            input,
                        }
                    }
                    PlotKind::Interaction => PlotInput::Interaction {
                        condition: category,
                        estimate,
                        bounds: bounds.expect("required bounds"),
                        group: groups.expect("required group").discrete_keys(resolver)?,
                    },
                    _ => unreachable!("interval kind"),
                })
            }))
        }
        (PlotKind::PointInterval, "intervals") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let estimate = group.required("estimate", Numeric)?;
            let lower = group.required("lower", Numeric)?;
            let upper = group.required("upper", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::PointInterval {
                    category: category.bind(resolver)?,
                    estimate: estimate.numeric(resolver)?,
                    bounds: crate::input::SuppliedIntervals::Single(numeric_bounds(
                        &lower, &upper, resolver,
                    )?),
                })
            }))
        }
        (PlotKind::PointInterval, "interval_levels") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let estimate = group.required("estimate", Numeric)?;
            let iv_item = group
                .fields
                .get("intervals")
                .ok_or_else(|| invalid(format!("{prefix}.intervals: required table")))?
                .clone();
            let group_binding = group.binding().map(str::to_owned);
            drop(group);
            let intervals = crate::recipe::interval_bands::parse(
                &iv_item,
                &format!("{prefix}.intervals"),
                &domain,
                group_binding.as_deref(),
                requirements,
            )?;
            Ok(Box::new(move |resolver| {
                let cat = category.bind(resolver)?;
                let est = estimate.numeric(resolver)?;
                let bands = intervals.resolve(resolver, &[("category", cat.values().clone())])?;
                Ok(PlotInput::PointInterval {
                    category: cat,
                    estimate: est,
                    bounds: crate::input::SuppliedIntervals::Levels(bands),
                })
            }))
        }
        (PlotKind::Dumbbell, "endpoints") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let left = group.required("left", Numeric)?;
            let right = group.required("right", Numeric)?;
            let endpoints = DumbbellEndpoints::new(
                field::<String>(group.fields, "left_label", None)?,
                field(group.fields, "left_color", None)?,
                field::<String>(group.fields, "right_label", None)?,
                field(group.fields, "right_color", None)?,
            )?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Dumbbell {
                    category: category.bind(resolver)?,
                    left: left.numeric(resolver)?,
                    right: right.numeric(resolver)?,
                    endpoints,
                })
            }))
        }
        (PlotKind::Bar | PlotKind::HorizontalBar, "heights" | "spans") => {
            let heights = mode == "heights";
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let (first, first_kind, first_dur) =
                read_axis_role(&mut group, if heights { "height" } else { "start" }, false)?;
            let (second, second_kind, second_dur) = if heights {
                (None, String::new(), crate::data::DurationUnit::Nanosecond)
            } else {
                let (req, kind, dur) = read_axis_role(&mut group, "end", false)?;
                (Some(req), kind, dur)
            };
            let bounds = optional_bounds(&mut group)?;
            let minus = group.optional("error_minus", Numeric)?;
            let plus = group.optional("error_plus", Numeric)?;
            if minus.is_some() != plus.is_some() {
                return Err(invalid(
                    "error_minus and error_plus must be supplied together",
                ));
            }
            if bounds.is_some() && minus.is_some() {
                return Err(invalid(
                    "bar errors cannot be both absolute lower/upper and relative error_minus/error_plus",
                ));
            }
            Ok(Box::new(move |resolver| {
                let start_axis = resolve_axis(&first, &first_kind, first_dur, resolver)?;
                let error_bounds = bounds
                    .map(|(lower, upper)| numeric_bounds(&lower, &upper, resolver))
                    .transpose()?;
                let end = second
                    .map(|request| resolve_axis(&request, &second_kind, second_dur, resolver))
                    .transpose()?;
                let offsets = match (minus, plus) {
                    (Some(mut minus), Some(mut plus)) => {
                        if let Some(end) = &end {
                            let unit = end
                                .as_numeric()
                                .and_then(crate::NumericValues::get_unit)
                                .or_else(|| start_axis.as_numeric()?.get_unit());
                            bar_offset_target(&mut minus, &mut plus, unit)?;
                        }
                        Some((minus.numeric(resolver)?, plus.numeric(resolver)?))
                    }
                    _ => None,
                };
                let input = if heights {
                    match (error_bounds, offsets) {
                        (Some(bounds), None) => {
                            BarInput::heights_with_error_bars(start_axis, bounds)
                        }
                        (None, Some((minus, plus))) => {
                            BarInput::heights_with_offsets(start_axis, minus, plus)
                        }
                        (None, None) => BarInput::heights(start_axis),
                        _ => unreachable!("checked error branches"),
                    }
                } else {
                    let end = end.expect("span end request");
                    match (error_bounds, offsets) {
                        (Some(bounds), None) => {
                            BarInput::spans_with_error_bars(start_axis, end, bounds)
                        }
                        (None, Some((minus, plus))) => {
                            BarInput::spans_with_offsets(start_axis, end, minus, plus)
                        }
                        (None, None) => BarInput::spans(start_axis, end),
                        _ => unreachable!("checked error branches"),
                    }
                };
                let category = category.bind(resolver)?;
                Ok(if kind == PlotKind::Bar {
                    PlotInput::Bar { category, input }
                } else {
                    PlotInput::HorizontalBar { category, input }
                })
            }))
        }
        (PlotKind::Bar | PlotKind::HorizontalBar, "heights_matrix" | "estimates_matrix") => {
            let heights = mode == "heights_matrix";
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let (series, series_kind, series_dur) =
                read_axis_role(&mut group, "series_keys", true)?;
            let values = group.required(
                if heights { "heights" } else { "estimates" },
                NumericVariables,
            )?;
            let errors = match (
                group.optional("lower", NumericVariables)?,
                group.optional("upper", NumericVariables)?,
                group.optional("error_minus", NumericVariables)?,
                group.optional("error_plus", NumericVariables)?,
            ) {
                (None, None, None, None) => None,
                (Some(lo), Some(hi), None, None) => Some((lo, hi, false)),
                (None, None, Some(minus), Some(plus)) => Some((minus, plus, true)),
                _ => {
                    return Err(invalid(
                        "bar matrix errors require exactly one complete pair: lower/upper or error_minus/error_plus",
                    ))
                }
            };
            Ok(Box::new(move |resolver| {
                let category = category.resolve(resolver)?;
                let series = resolve_axis(&series, &series_kind, series_dur, resolver)?;
                let shape = [category.len(), series.len()];
                let values = resolve_bar_matrix(&values, shape, resolver)?;
                let (expanded_categories, mut input) =
                    captured_bar_matrix(category, series, values, heights)?;
                if let Some((mut first, mut second, offsets)) = errors {
                    if offsets && !heights {
                        let unit = input
                            .numeric_values()
                            .and_then(crate::NumericValues::get_unit);
                        bar_offset_target(&mut first, &mut second, unit)?;
                    }
                    input.set_matrix_errors(
                        [
                            resolve_bar_matrix(&first, shape, resolver)?,
                            resolve_bar_matrix(&second, shape, resolver)?,
                        ],
                        offsets,
                    )?;
                }
                let category = Positions::new(expanded_categories);
                Ok(if kind == PlotKind::Bar {
                    PlotInput::Bar { category, input }
                } else {
                    PlotInput::HorizontalBar { category, input }
                })
            }))
        }
        (PlotKind::Bar | PlotKind::HorizontalBar, "counts") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                let mut counts = BarInput::counts();
                if let Some(weights) = weights {
                    counts = counts.weights(weights.numeric(resolver)?);
                }
                let input: BarInput = counts.into();
                let category = Positions::new(category.resolve(resolver)?);
                Ok(if kind == PlotKind::Bar {
                    PlotInput::Bar { category, input }
                } else {
                    PlotInput::HorizontalBar { category, input }
                })
            }))
        }
        (
            PlotKind::Bar | PlotKind::HorizontalBar,
            "samples" | "estimates" | "estimates_with_intervals",
        ) => {
            let samples = mode == "samples";
            let independent = mode == "estimates_with_intervals";
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let value = group.required("value", Numeric)?;
            let bounds = if independent {
                Some((
                    group.required("lower", Numeric)?,
                    group.required("upper", Numeric)?,
                ))
            } else {
                optional_bounds(&mut group)?
            };
            let error_bar = if samples {
                Some(field(group.fields, "error_bar", Some(ErrorBar::default()))?)
            } else {
                None
            };
            let statistic = if samples {
                let statistic: Summary = field(group.fields, "statistic", Some(Summary::Mean))?;
                statistic.validate()?;
                Some(statistic)
            } else {
                None
            };
            let weight_kind =
                match field::<String>(group.fields, "weight_kind", Some("case".into()))?.as_str() {
                    "frequency" => crate::stats::WeightKind::Frequency,
                    "case" => crate::stats::WeightKind::Case,
                    _ => return Err(invalid("bar weight_kind must be case or frequency")),
                };
            let weights = group.optional(
                "weights",
                if weight_kind == crate::stats::WeightKind::Frequency {
                    BindingValueType::Frequency
                } else {
                    Numeric
                },
            )?;
            if weights.is_none() && group.fields.contains_key("weight_kind") {
                return Err(invalid("bar weight_kind requires weights"));
            }
            let units = group.optional("units", Category)?;
            Ok(Box::new(move |resolver| {
                let values = value.numeric(resolver)?;
                let input = if let Some(mut error_bar) = error_bar {
                    if let Some(units) = units {
                        if let ErrorBarKind::ConfidenceInterval(spec) = &mut error_bar.0 {
                            if let crate::spec::ConfidenceIntervalAlgorithm::Bootstrap(bootstrap) =
                                &mut spec.algorithm
                            {
                                *bootstrap = bootstrap.clone().units(units.category(resolver)?);
                            } else {
                                return Err(invalid("sampling units require bootstrap"));
                            }
                        } else {
                            return Err(invalid("sampling units require bootstrap"));
                        }
                    }
                    let mut samples = BarInput::samples(values).error_bar(error_bar);
                    if let Some(statistic) = statistic {
                        samples = samples.statistic(statistic);
                    }
                    let mut input: BarInput = samples.into();
                    if let Some(w) = weights {
                        let data = if weight_kind == crate::stats::WeightKind::Frequency {
                            crate::stats::FitWeights::Frequency(
                                resolver
                                    .integer(&w.reference)
                                    .map_err(|error| w.context(error))?,
                            )
                        } else {
                            crate::stats::FitWeights::Numeric(w.numeric(resolver)?)
                        };
                        input
                            .set_weights(Some((data, weight_kind)), None)
                            .map_err(|error| w.context(error))?;
                    }
                    input
                } else if let Some((lower, upper)) = bounds {
                    if independent {
                        BarInput::estimates_with_intervals(
                            values,
                            lower.numeric(resolver)?,
                            upper.numeric(resolver)?,
                        )
                    } else {
                        BarInput::estimates_with_error_bars(
                            values,
                            numeric_bounds(&lower, &upper, resolver)?,
                        )
                    }
                } else {
                    BarInput::estimates(values)
                };
                let category = category.bind(resolver)?;
                Ok(if kind == PlotKind::Bar {
                    PlotInput::Bar { category, input }
                } else {
                    PlotInput::HorizontalBar { category, input }
                })
            }))
        }
        (PlotKind::Histogram, "samples") => {
            let mut group = group!()?;
            let values = group.required("values", Numeric)?;
            let weights = group.optional("weights", Numeric)?;
            Ok(Box::new(move |resolver| {
                let mut input = HistogramInput::samples(values.numeric(resolver)?);
                if let Some(w) = weights {
                    input.bind_weights(w.numeric(resolver)?, None)?;
                }
                Ok(PlotInput::Histogram { input })
            }))
        }
        (PlotKind::Histogram, "geometry") => {
            read_histogram_geometry(item, &prefix, fallback, requirements)
        }
        (PlotKind::Boxplot, "summary") => {
            read_boxplot_summary(item, &prefix, fallback, requirements)
        }
        (PlotKind::Boxenplot, "summary") => {
            read_boxenplot_summary(item, &prefix, fallback, requirements)
        }
        (PlotKind::Boxenplot, "flat") => read_boxenplot_flat(item, &prefix, fallback, requirements),
        (PlotKind::Violin, "curves") => {
            read_density_profiles(item, &prefix, fallback, requirements, false)
        }
        (PlotKind::Ridgeline, "curves") => {
            read_density_profiles(item, &prefix, fallback, requirements, true)
        }
        (PlotKind::Raincloud, "geometry") => {
            read_raincloud_geometry(item, &prefix, fallback, requirements)
        }
        (PlotKind::Matrix, "columns" | "pairs") => {
            let mut group = group!()?;
            let corner = field(group.fields, "corner", Some(false))?;
            let (x, y) = if mode == "pairs" {
                (
                    group.required("x_vars", NumericVariables)?,
                    Some(group.required("y_vars", NumericVariables)?),
                )
            } else {
                (group.required("variables", NumericVariables)?, None)
            };
            Ok(Box::new(move |resolver| {
                let mut variables = if let Some(y) = y {
                    let mut shared = x
                        .reference
                        .same_matrix_source(&y.reference)
                        .then(super::collection::VariableCache::new);
                    let (xs, columns) = resolver.variables(&x, shared.as_mut())?;
                    let (ys, rows) = resolver.variables(&y, shared.as_mut())?;
                    VariableValues::new(columns, Some(rows), Some([xs, ys]))
                } else {
                    VariableValues::from_columns(resolver.variables(&x, None)?.1)
                };
                variables
                    .validate()
                    .map_err(|error| error.with_prefix(&prefix))?;
                variables.set_corner(corner);
                Ok(PlotInput::Matrix { variables })
            }))
        }
        (PlotKind::Beeswarm, "samples") => {
            let mut group = group!()?;
            let category = Position::read(&mut group, false)?;
            let value = group.required("value", Numeric)?;
            let color = group.optional("color", Numeric)?;
            let fixed_color: Option<crate::Color> = field(group.fields, "fixed_color", Some(None))?;
            if color.is_some() && fixed_color.is_some() {
                return Err(invalid("color sources are mutually exclusive"));
            }
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Beeswarm {
                    category: category.bind(resolver)?,
                    value: value.numeric(resolver)?,
                    color: if let Some(color) = color {
                        Some(ColorSource::Numeric(color.numeric(resolver)?))
                    } else {
                        fixed_color.map(ColorSource::Fixed)
                    },
                })
            }))
        }
        (PlotKind::Waffle, "counts") => {
            let mut group = group!()?;
            let category = group.required("category", BindingValueType::Key)?;
            let count = group.required("count", BindingValueType::Frequency)?;
            Ok(Box::new(move |resolver| {
                let c = category.discrete_keys(resolver)?;
                let n = resolver
                    .integer(&count.reference)
                    .map_err(|e| count.context(e))?;
                Ok(PlotInput::Waffle(crate::plots::WaffleInput::counts(c, n)))
            }))
        }
        (PlotKind::Waffle, "mass") => {
            let mut group = group!()?;
            let category = group.required("category", BindingValueType::Key)?;
            let mass = group.required("mass", Numeric)?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Waffle(crate::plots::WaffleInput::mass(
                    category.discrete_keys(resolver)?,
                    mass.numeric(resolver)?,
                )))
            }))
        }
        (PlotKind::Waterfall, "deltas") => {
            let mut group = group!()?;
            let labels = group.required("labels", Category)?;
            let deltas = group.required("deltas", Numeric)?;
            let base = field(group.fields, "base", Some(0.0))?;
            Ok(Box::new(move |resolver| {
                Ok(PlotInput::Waterfall {
                    input: crate::input::WaterfallInput::Deltas {
                        labels: labels.category(resolver)?,
                        deltas: deltas.numeric(resolver)?,
                        base,
                    },
                })
            }))
        }
        (PlotKind::Waterfall, "stages") => {
            let mut group = group!()?;
            let category = group.required("category", Category)?;
            let value = group.required("value", Numeric)?;
            let measure = group.required("measure", Category)?;
            let base_scalar = group
                .fields
                .get("base")
                .map(|item| f64::decode(item, None))
                .transpose()?;
            let baseline = group.optional("baseline", Numeric)?;
            if base_scalar.is_some() && baseline.is_some() {
                return Err(invalid(
                    "waterfall stages input accepts either scalar base or baseline column, not both",
                ));
            }
            Ok(Box::new(move |resolver| {
                let category = category.category(resolver)?;
                let value = value.numeric(resolver)?;
                let measure_cats = measure.category(resolver)?;
                let mut parsed = Vec::with_capacity(measure_cats.len());
                for i in 0..measure_cats.len() {
                    let raw = measure_cats.get(i).flatten().ok_or_else(|| {
                        let stage = category.key_at(i);
                        crate::Error::Data(
                            format!(
                                "waterfall_stages: missing measure at stage {stage:?} (row {i})"
                            )
                            .into(),
                        )
                    })?;
                    let m = crate::spec::WaterfallMeasure::parse(raw).ok_or_else(|| {
                        let stage = category.key_at(i);
                        crate::Error::Data(
                            format!(
                                "waterfall_stages: unknown measure {raw:?} at stage {stage:?} (row {i}); expected 'relative', 'absolute', or 'total'"
                            )
                            .into(),
                        )
                    })?;
                    parsed.push(m);
                }
                let base = if let Some(col) = &baseline {
                    crate::input::WaterfallBase::Column(col.numeric(resolver)?)
                } else {
                    crate::input::WaterfallBase::Scalar(base_scalar.unwrap_or(0.0))
                };
                Ok(PlotInput::Waterfall {
                    input: crate::input::WaterfallInput::Stages {
                        category,
                        value,
                        measure: std::sync::Arc::from(parsed),
                        measure_source: Some(measure_cats),
                        base,
                    },
                })
            }))
        }
        (PlotKind::StageFunnel, "stages") => {
            let mut group = group!()?;
            let stage = group.required("stage", Category)?;
            let value = group.required("value", Numeric)?;
            let series = group.optional("series", Category)?;
            Ok(Box::new(move |resolver| {
                let stage = stage.discrete_keys(resolver)?;
                let value = value.numeric(resolver)?;
                let series = series.map(|col| col.discrete_keys(resolver)).transpose()?;
                crate::input::stage_funnel::validate_stage_funnel_input(
                    &stage,
                    &value,
                    series.as_ref(),
                )?;
                Ok(PlotInput::StageFunnel {
                    stage,
                    value,
                    series,
                })
            }))
        }
        (PlotKind::Indicator, "value") => {
            let fields = table(item, &allowed)?;
            let value: crate::plots::IndicatorScalar = field(fields, "value", None)?;
            let reference: Option<crate::plots::IndicatorScalar> =
                field(fields, "reference", Some(None))?;
            let delta: Option<crate::plots::Delta> = field(fields, "delta", Some(None))?;
            if reference.is_some() && delta.is_none() {
                return Err(invalid(
                    "indicator value mode with reference also requires delta (\"absolute\" or \"relative\")",
                ));
            }
            Ok(Box::new(move |_| {
                Ok(PlotInput::Indicator(
                    crate::input::indicator::IndicatorInput::Value {
                        value: crate::input::indicator::IndicatorSource::Scalar(value),
                        reference: reference.map(crate::input::indicator::IndicatorSource::Scalar),
                        delta,
                    },
                ))
            }))
        }
        (PlotKind::Indicator, "records") => {
            let mut rows = group!()?;
            let value_col = rows.required("value", Numeric)?;
            let value_is_int = read_indicator_column_kind(rows.fields, "value_type")?;
            let reduction: crate::plots::IndicatorReduction =
                field(rows.fields, "reduction", None)?;
            let ref_col = rows.optional("reference", Numeric)?;
            let ref_is_int = read_indicator_column_kind(rows.fields, "reference_type")?;
            let ref_reduction: Option<crate::plots::IndicatorReduction> =
                field(rows.fields, "reference_reduction", Some(None))?;
            let ref_scalar: Option<crate::plots::IndicatorScalar> =
                field(rows.fields, "reference_scalar", Some(None))?;
            let delta: Option<crate::plots::Delta> = field(rows.fields, "delta", Some(None))?;
            if ref_col.is_some() && ref_scalar.is_some() {
                return Err(invalid(
                    "indicator records input accepts either reference column or reference_scalar, not both",
                ));
            }
            if ref_col.is_some() && ref_reduction.is_none() {
                return Err(invalid(
                    "indicator reference column requires an explicit reference_reduction",
                ));
            }
            if ref_col.is_none()
                && (ref_reduction.is_some() || rows.fields.contains_key("reference_type"))
            {
                return Err(invalid(
                    "indicator reference_reduction and reference_type require a reference column",
                ));
            }
            if (ref_col.is_some() || ref_scalar.is_some()) && delta.is_none() {
                return Err(invalid(
                    "indicator reference requires an explicit delta (\"absolute\" or \"relative\")",
                ));
            }
            Ok(Box::new(move |resolver| {
                let value = if value_is_int {
                    let ints = resolver
                        .integer(&value_col.reference)
                        .map_err(|error| value_col.context(error))?;
                    crate::input::indicator::IndicatorSource::IntegerColumn {
                        values: ints,
                        reduction,
                    }
                } else {
                    crate::input::indicator::IndicatorSource::NumericColumn {
                        values: value_col.numeric(resolver)?,
                        reduction,
                    }
                };
                let reference = if let Some(col) = ref_col {
                    let r_red = ref_reduction.expect("validated reference_reduction");
                    if ref_is_int {
                        let ints = resolver
                            .integer(&col.reference)
                            .map_err(|error| col.context(error))?;
                        Some(crate::input::indicator::IndicatorSource::IntegerColumn {
                            values: ints,
                            reduction: r_red,
                        })
                    } else {
                        Some(crate::input::indicator::IndicatorSource::NumericColumn {
                            values: col.numeric(resolver)?,
                            reduction: r_red,
                        })
                    }
                } else {
                    ref_scalar.map(crate::input::indicator::IndicatorSource::Scalar)
                };
                Ok(PlotInput::Indicator(
                    crate::input::indicator::IndicatorInput::Value {
                        value,
                        reference,
                        delta,
                    },
                ))
            }))
        }
        (PlotKind::Indicator, "reference_records") => {
            let mut rows = group!()?;
            let value: crate::plots::IndicatorScalar = field(rows.fields, "value", None)?;
            let ref_col = rows.required("reference", Numeric)?;
            let ref_is_int = read_indicator_column_kind(rows.fields, "reference_type")?;
            let ref_reduction: crate::plots::IndicatorReduction =
                field(rows.fields, "reference_reduction", None)?;
            let delta: crate::plots::Delta = field(rows.fields, "delta", None)?;
            Ok(Box::new(move |resolver| {
                let reference = if ref_is_int {
                    let ints = resolver
                        .integer(&ref_col.reference)
                        .map_err(|error| ref_col.context(error))?;
                    crate::input::indicator::IndicatorSource::IntegerColumn {
                        values: ints,
                        reduction: ref_reduction,
                    }
                } else {
                    crate::input::indicator::IndicatorSource::NumericColumn {
                        values: ref_col.numeric(resolver)?,
                        reduction: ref_reduction,
                    }
                };
                Ok(PlotInput::Indicator(
                    crate::input::indicator::IndicatorInput::Value {
                        value: crate::input::indicator::IndicatorSource::Scalar(value),
                        reference: Some(reference),
                        delta: Some(delta),
                    },
                ))
            }))
        }
        (PlotKind::Indicator, "delta") => {
            let fields = table(item, &allowed)?;
            let delta_value: crate::plots::IndicatorScalar = field(fields, "delta_value", None)?;
            let delta_kind: crate::plots::Delta = field(fields, "delta_kind", None)?;
            Ok(Box::new(move |_| {
                Ok(PlotInput::Indicator(
                    crate::input::indicator::IndicatorInput::DeltaValue {
                        delta: delta_value,
                        kind: delta_kind,
                        invalid_delta_edit: false,
                    },
                ))
            }))
        }
        (PlotKind::Drawing, "blank") => Ok(Box::new(|_| Ok(PlotInput::Drawing))),
        _ => Err(invalid(format!(
            "{} has no input mode {mode:?}",
            kind.name()
        ))),
    }
}

const ERROR_HIDDEN: &[grammar::Field] = &[grammar::custom("kind", true, |_| {
    grammar::literal("hidden")
})];

impl TryEncode for Summary {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        Ok(match self {
            Self::Mean => Value::from("mean"),
            Self::Median => Value::from("median"),
            Self::Sum => Value::from("sum"),
            Self::Quantile(q) => {
                let mut fields = InlineTable::new();
                fields.insert("quantile", q.encode());
                fields.into()
            }
            Self::Function(_) => {
                return Err(invalid(
                    "a sample summary function cannot be exported to a recipe",
                ));
            }
        })
    }
}

impl Codec for Summary {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let quantile = grammar::record(
            ctx,
            &[grammar::custom(
                "quantile",
                true,
                |_| serde_json::json!({"type":"number","minimum":0.0,"maximum":1.0}),
            )],
        );
        grammar::one_of([grammar::choices(&["mean", "median", "sum"]), quantile])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return match name {
                "mean" => Ok(Self::Mean),
                "median" => Ok(Self::Median),
                "sum" => Ok(Self::Sum),
                _ => Err(invalid(
                    "expected summary statistic mean, median, sum, or {quantile=...}",
                )),
            };
        }
        let fields = table(item, &["quantile"])?;
        let q: f64 = field(fields, "quantile", None)?;
        let statistic = Self::Quantile(q);
        statistic.validate()?;
        Ok(statistic)
    }
}

const ERROR_SCALE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&["standard_deviation", "standard_error"])
    }),
    grammar::optional::<f64>("scale"),
];

const ERROR_PERCENTILE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("percentile_interval")),
    grammar::optional::<f64>("level"),
];

const ERROR_STUDENT: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("confidence_interval")),
    grammar::optional::<f64>("level"),
    grammar::custom("algorithm", true, |_| grammar::literal("student_t")),
];

const ERROR_BOOTSTRAP: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("confidence_interval")),
    grammar::optional::<f64>("level"),
    grammar::custom("algorithm", false, |_| grammar::literal("bootstrap")),
    grammar::optional::<crate::data::ExactInteger>("resamples"),
    grammar::optional::<crate::data::ExactInteger>("seed"),
];

impl TryEncode for ErrorBar {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        let kind = match self.kind() {
            ErrorBarKind::Hidden => "hidden",
            ErrorBarKind::StandardDeviation(value) => {
                fields.insert("scale", value.get_scale().encode());
                "standard_deviation"
            }
            ErrorBarKind::StandardError(value) => {
                fields.insert("scale", value.get_scale().encode());
                "standard_error"
            }
            ErrorBarKind::PercentileInterval(value) => {
                fields.insert("level", value.get_level().encode());
                "percentile_interval"
            }
            ErrorBarKind::ConfidenceInterval(value) => {
                fields.insert("level", value.get_level().encode());
                if let Some(bootstrap) = value.get_bootstrap() {
                    fields.insert("algorithm", Value::from("bootstrap"));
                    fields.insert(
                        "resamples",
                        crate::data::ExactInteger::from(bootstrap.get_resamples()).encode(),
                    );
                    fields.insert(
                        "seed",
                        crate::data::ExactInteger::from(bootstrap.get_seed()).encode(),
                    );
                } else {
                    fields.insert("algorithm", Value::from("student_t"));
                }
                "confidence_interval"
            }
            ErrorBarKind::Function(_) => {
                return Err(invalid(
                    "a sample interval function cannot be exported to a recipe",
                ));
            }
        };
        fields.insert("kind", Value::from(kind));
        Ok(fields.into())
    }
}

impl Codec for ErrorBar {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::record(ctx, ERROR_HIDDEN),
            grammar::record(ctx, ERROR_SCALE),
            grammar::record(ctx, ERROR_PERCENTILE),
            grammar::record(ctx, ERROR_STUDENT),
            grammar::record(ctx, ERROR_BOOTSTRAP),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &["kind", "scale", "level", "algorithm", "resamples", "seed"],
        )?;
        let kind: String = field(fields, "kind", None)?;
        Ok(match kind.as_str() {
            "hidden" => {
                grammar::record_fields(item, ERROR_HIDDEN)?;
                Self::hidden()
            }
            "standard_deviation" => {
                grammar::record_fields(item, ERROR_SCALE)?;
                Self::standard_deviation()
                    .scale(field(fields, "scale", Some(1.0))?)?
                    .into()
            }
            "standard_error" => {
                grammar::record_fields(item, ERROR_SCALE)?;
                Self::standard_error()
                    .scale(field(fields, "scale", Some(1.0))?)?
                    .into()
            }
            "percentile_interval" => {
                grammar::record_fields(item, ERROR_PERCENTILE)?;
                Self::percentile_interval()
                    .level(field(fields, "level", Some(0.95))?)?
                    .into()
            }
            "confidence_interval" => {
                let spec =
                    Self::confidence_interval().level(field(fields, "level", Some(0.95))?)?;
                let algorithm: String = field(fields, "algorithm", Some("bootstrap".to_owned()))?;
                match algorithm.as_str() {
                    "student_t" => {
                        grammar::record_fields(item, ERROR_STUDENT)?;
                        spec.student_t().into()
                    }
                    "bootstrap" => {
                        grammar::record_fields(item, ERROR_BOOTSTRAP)?;
                        let resamples: crate::data::ExactInteger =
                            field(fields, "resamples", Some(1000_u32.into()))?;
                        let seed: crate::data::ExactInteger =
                            field(fields, "seed", Some(0_u32.into()))?;
                        spec.bootstrap(
                            Bootstrap::new()
                                .resamples(
                                    resamples.to_usize().ok_or_else(|| {
                                        invalid("invalid bootstrap resample count")
                                    })?,
                                )?
                                .seed(
                                    seed.to_u128()
                                        .and_then(|value| u64::try_from(value).ok())
                                        .ok_or_else(|| invalid("invalid bootstrap seed"))?,
                                ),
                        )
                        .into()
                    }
                    _ => return Err(invalid("unknown confidence interval algorithm")),
                }
            }
            _ => return Err(invalid("unknown error bar kind")),
        })
    }
}

fn read_histogram_geometry(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    let fields = grammar::record_fields(item, modes::HISTOGRAM_GEOMETRY)?;
    let mut bins = Group::new(
        required(fields, "bins")?,
        &grammar::names(modes::HISTOGRAM_BINS),
        format!("{path}.bins"),
        format!("{path}.bins.rows"),
        fallback,
        requirements,
    )?;
    let lower = bins.required("lower", Numeric)?;
    let upper = bins.required("upper", Numeric)?;
    let height = bins.required("height", Numeric)?;
    let widths = bins.optional("decade_widths", Numeric)?;
    let stat = field(bins.fields, "stat", Some(HistogramStat::Count))?;
    let kde = if let Some(kde) = fields.get("kde") {
        let mut group = Group::new(
            kde,
            &grammar::names(modes::HISTOGRAM_KDE),
            format!("{path}.kde"),
            format!("{path}.kde.rows"),
            fallback,
            requirements,
        )?;
        Some((
            group.required("x", Numeric)?,
            group.required("density", Numeric)?,
        ))
    } else {
        None
    };
    let rug = if let Some(rug) = fields.get("rug") {
        let mut group = Group::new(
            rug,
            &grammar::names(modes::HISTOGRAM_RUG),
            format!("{path}.rug"),
            format!("{path}.rug.rows"),
            fallback,
            requirements,
        )?;
        Some((
            group.required("x", Numeric)?,
            group.required("baseline", Numeric)?,
            group.required("top", Numeric)?,
        ))
    } else {
        None
    };
    let value_dimension: Option<String> = field(fields, "value_dimension", Some(None))?;
    let height_dimension: Option<String> = field(fields, "height_dimension", Some(None))?;
    Ok(Box::new(move |resolver| {
        let mut geometry = HistogramGeometry::bins(
            lower.numeric(resolver)?,
            upper.numeric(resolver)?,
            height.numeric(resolver)?,
            stat,
        );
        if let Some(widths) = widths {
            geometry = geometry.decade_widths(widths.numeric(resolver)?);
        }
        if let Some((x, density)) = kde {
            geometry = geometry.kde(x.numeric(resolver)?, density.numeric(resolver)?);
        }
        if let Some((x, baseline, top)) = rug {
            geometry = geometry.rug(
                x.numeric(resolver)?,
                baseline.numeric(resolver)?,
                top.numeric(resolver)?,
            );
        }
        if let Some(value) = value_dimension {
            geometry = geometry.value_dimension(value);
        }
        if let Some(value) = height_dimension {
            geometry = geometry.height_dimension(value);
        }
        Ok(PlotInput::Histogram {
            input: HistogramInput::geometry(geometry),
        })
    }))
}

fn read_raincloud_geometry(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    let Some(result) = item.get("result") else {
        return read_raincloud_components(item, path, fallback, requirements);
    };
    grammar::record_fields(item, modes::RAINCLOUD_RESULT)
        .map_err(|error| error.with_prefix(path))?;
    let role = format!("{path}.result");
    let position_type = item
        .get("category_type")
        .map(|v| {
            v.as_str()
                .ok_or_else(|| invalid("expected raincloud category_type"))
                .map(str::to_owned)
        })
        .transpose()?;
    if let Some(kind) = &position_type {
        axis_binding_type(kind, true)?;
    }
    table(result, &["binding", "key", "index"]).map_err(|error| error.with_prefix(&role))?;
    let requirement =
        BindingRequirement::content_role(result, role, BindingValueType::RaincloudGeometry, None)?;
    requirements.push(requirement.clone());
    Ok(Box::new(move |resolver| {
        let geometry = resolver
            .raincloud_geometry(&requirement.reference)
            .map_err(|error| requirement.context(error))?;
        if position_type
            .as_deref()
            .is_some_and(|kind| kind != position::kind(geometry.category()))
        {
            return Err(requirement.context(invalid(
                "raincloud result position type does not match category_type",
            )));
        }
        Ok(PlotInput::Raincloud {
            input: RaincloudInput::geometry(geometry),
        })
    }))
}

fn read_raincloud_components(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    let fields = grammar::record_fields(item, modes::RAINCLOUD_GEOMETRY)?;
    let category_dimension: String = field(fields, "category_dimension", None)?;
    let value_dimension: String = field(fields, "value_dimension", None)?;
    let hue_dimension: Option<String> = field(fields, "hue_dimension", Some(None))?;
    let mut summary = Group::new(
        required(fields, "summary")?,
        &grammar::names(modes::RAINCLOUD_SUMMARY),
        format!("{path}.summary"),
        format!("{path}.summary.rows"),
        fallback,
        requirements,
    )?;
    let category = position::Position::read(&mut summary, false)?;
    let q1 = summary.required("q1", Numeric)?;
    let median = summary.required("median", Numeric)?;
    let q3 = summary.required("q3", Numeric)?;
    let summary_hue = summary.optional("hue", Category)?;
    let mut density = Group::new(
        required(fields, "density")?,
        &grammar::names(modes::RAINCLOUD_DENSITY),
        format!("{path}.density"),
        format!("{path}.density.rows"),
        fallback,
        requirements,
    )?;
    let density_category = position::Position::read(&mut density, false)?;
    let density_y = density.required("y", Numeric)?;
    let normalized_width = density.required("normalized_width", Numeric)?;
    let density_hue = density.optional("hue", Category)?;
    let mut points = Group::new(
        required(fields, "points")?,
        &grammar::names(modes::RAINCLOUD_POINTS),
        format!("{path}.points"),
        format!("{path}.points.rows"),
        fallback,
        requirements,
    )?;
    let point_category = position::Position::read(&mut points, false)?;
    let point_y = points.required("y", Numeric)?;
    let normalized_strip = points.required("normalized_strip", Numeric)?;
    let point_hue = points.optional("hue", Category)?;
    if [
        summary_hue.is_some(),
        density_hue.is_some(),
        point_hue.is_some(),
    ]
    .iter()
    .any(|has_hue| *has_hue != hue_dimension.is_some())
    {
        return Err(invalid(
            "raincloud hue requires its scientific dimension and all three domain roles",
        ));
    }
    Ok(Box::new(move |resolver| {
        let mut geometry = RaincloudGeometry::new(
            category_dimension,
            value_dimension,
            category.resolve(resolver)?,
            q1.numeric(resolver)?,
            median.numeric(resolver)?,
            q3.numeric(resolver)?,
            density_category.resolve(resolver)?,
            density_y.numeric(resolver)?,
            normalized_width.numeric(resolver)?,
            point_category.resolve(resolver)?,
            point_y.numeric(resolver)?,
            normalized_strip.numeric(resolver)?,
        );
        if let Some(name) = hue_dimension {
            geometry = geometry.with_hue(
                name,
                summary_hue.expect("checked hue").category(resolver)?,
                density_hue.expect("checked hue").category(resolver)?,
                point_hue.expect("checked hue").category(resolver)?,
            );
        }
        Ok(PlotInput::Raincloud {
            input: RaincloudInput::geometry(geometry),
        })
    }))
}
#[expect(
    clippy::too_many_lines,
    reason = "exhaustively extract the native input variants without a second input model"
)]
pub(crate) fn capture(
    input: &PlotInput,
    context: &mut Capture,
    path: &str,
    horizon_group: Option<&crate::CategoryValues>,
    errorbar_source_units: [Option<&crate::units::Unit>; 2],
) -> Result<Value> {
    if let Some(sets) = input.sample_sets() {
        let mut entries = toml_edit::Array::new();
        for (i, set) in sets.iter().enumerate() {
            crate::recipe::capture::check_portable_key(&set.key)?;
            let mut row = InlineTable::new();
            let prefix = format!("{path}.input.sample_sets[{i}]");
            row.insert("level", set.key.encode());
            row.insert(
                "values",
                context.numeric(&set.values, "values", &format!("{prefix}.values"))?,
            );
            if let Some(w) = &set.weights {
                row.insert(
                    "weights",
                    context.numeric(w, "weights", &format!("{prefix}.weights"))?,
                );
            }
            entries.push(row);
        }
        let mut outer = InlineTable::new();
        outer.insert("sample_sets", entries.into());
        return Ok(outer.into());
    }
    if let Some(value) = collection::capture(input, context, path)? {
        return Ok(value);
    }
    macro_rules! group {
        ($mode:literal,$($name:ident : $value:expr => $method:ident),+ $(,)?)=>{
            {
                let mut fields=InlineTable::new();
                $(fields.insert(stringify!($name),context.$method($value,stringify!($name),&format!("{path}.input.{}.{name}",$mode,name=stringify!($name)))?);)+
                Ok(group_record($mode,fields))
            }
        };
    }
    let mut fields = InlineTable::new();
    macro_rules! put {
        ($mode:expr, $role:literal,$value:expr,$method:ident) => {
            fields.insert(
                $role,
                context.$method($value, $role, &format!("{path}.input.{}.{}", $mode, $role))?,
            );
        };
    }
    macro_rules! put_position {
        ($mode:expr,$category:expr) => {
            position::capture(
                $category,
                &format!("{path}.input.{}", $mode),
                &mut fields,
                context,
            )?
        };
    }
    macro_rules! put_bounds {
        ($mode:expr,$bounds:expr) => {
            put!($mode, "lower", $bounds.lower(), numeric);
            put!($mode, "upper", $bounds.upper(), numeric);
        };
    }
    macro_rules! put_axis {
        ($mode:expr, $name:literal, $values:expr) => {
            capture_axis_at(
                $values,
                $name,
                concat!($name, "_type"),
                &format!("{path}.input.{}.{}", $mode, $name),
                &mut fields,
                context,
            )?
        };
    }
    match input {
        PlotInput::Scatter { x, y, .. } => {
            capture_axis(x, "x", "x_type", &mut fields, context, path)?;
            capture_axis(y, "y", "y_type", &mut fields, context, path)?;
            Ok(group_record("xy", fields))
        }
        PlotInput::EllipseSamples {
            x,
            y,
            weights,
            mode,
        } => {
            use crate::plots::ellipse::{EllipseMode, Policy};
            let name = match mode {
                EllipseMode::Scatter(k) => {
                    fields.insert("n_std", k.encode());
                    "samples"
                }
                EllipseMode::Data(spec) => {
                    match &spec.0 {
                        Policy::Student {
                            level,
                            nu,
                            tolerance,
                            max_iterations,
                        } => {
                            fields.insert("level", level.encode());
                            fields.insert("nu", nu.encode());
                            fields.insert("tolerance", tolerance.encode());
                            fields.insert("max_iterations", max_iterations.encode());
                        }
                        Policy::Normal(level) => {
                            fields.insert("level", level.encode());
                        }
                        Policy::Distance {
                            radius,
                            unit,
                            center,
                        } => {
                            fields.insert("radius", radius.encode());
                            if let Some(unit) = unit {
                                fields.insert("radius_unit", Value::from(unit.expression()));
                            }
                            if let Some(c) = center {
                                fields.insert("center", c.to_vec().encode());
                            }
                        }
                    }
                    spec.method().name()
                }
            };
            put!(name, "x", x, numeric);
            put!(name, "y", y, numeric);
            if let Some(w) = weights {
                put!(name, "weights", w, numeric);
            }
            Ok(group_record(name, fields))
        }
        PlotInput::SuppliedEllipse {
            center,
            covariance,
            n_std,
            weights,
        } => {
            if weights.is_some() {
                return Err(invalid("supplied covariance cannot take weights"));
            }
            fields.insert("center", center.to_vec().encode());
            fields.insert(
                "covariance",
                covariance.map(|row| row.to_vec()).to_vec().encode(),
            );
            fields.insert("n_std", n_std.encode());
            Ok(group_record("supplied", fields))
        }
        PlotInput::Regression { x, y } | PlotInput::Marginal { x, y } => {
            group!("xy",x:x=>numeric,y:y=>numeric)
        }
        PlotInput::Ecdf { values, weights } => {
            put!("samples", "values", values, numeric);
            if let Some(weights) = weights {
                put!("samples", "weights", weights, numeric);
            }
            Ok(group_record("samples", fields))
        }
        PlotInput::Density {
            values,
            weights,
            grid,
        } => {
            put!("samples", "values", values, numeric);
            if let Some(grid) = grid {
                fields.insert(
                    "grid",
                    capture_grid(grid, context, &format!("{path}.input.samples.grid"))?,
                );
            }
            if let Some(weights) = weights {
                put!("samples", "weights", weights, numeric);
            }
            Ok(group_record("samples", fields))
        }
        PlotInput::DensityCurve { x, density } => {
            group!("curve", x: x => numeric, density: density => numeric)
        }
        PlotInput::Qq { values } => {
            group!("samples",values:values=>numeric)
        }
        PlotInput::Stairs {
            edges,
            values,
            indexed,
        } => {
            if *indexed {
                group!("indexed",values:values=>numeric)
            } else {
                capture_axis(edges, "edges", "edges_type", &mut fields, context, path)?;
                put!("edges", "values", values, numeric);
                Ok(group_record("edges", fields))
            }
        }
        PlotInput::Boxplot {
            category, value, ..
        }
        | PlotInput::Boxenplot { category, value }
        | PlotInput::Violin {
            category, value, ..
        }
        | PlotInput::Ridgeline { category, value } => {
            put_position!("samples", category);
            put!("samples", "value", value, numeric);
            Ok(group_record("samples", fields))
        }
        PlotInput::BoxplotSummary { summary, .. } => {
            capture_boxplot_summary(summary, context, path)
        }
        PlotInput::BoxenplotSummary { summary, .. } => {
            capture_boxenplot_summary(summary, context, path)
        }
        PlotInput::ViolinCurves { profiles, .. } | PlotInput::RidgelineCurves { profiles, .. } => {
            capture_density_profiles(profiles, context, path)
        }
        PlotInput::Heatmap {
            confusion: Some(input),
            ..
        } => confusion::capture(input, context, path),
        PlotInput::Heatmap {
            x,
            y,
            fill,
            confusion: None,
        } => {
            group!("cells",x:x=>category,y:y=>category,fill:fill=>numeric)
        }
        PlotInput::CalendarHeatmap { dates, values } => {
            let mut fields = InlineTable::new();
            let dates_path = format!("{path}.observations.dates");
            capture_axis_at(
                dates,
                "dates",
                "dates_type",
                &dates_path,
                &mut fields,
                context,
            )?;
            let values_path = format!("{path}.observations.values");
            fields.insert("values", context.numeric(values, "values", &values_path)?);
            Ok(group_record("observations", fields))
        }
        PlotInput::StackedBar {
            category,
            value,
            series,
        }
        | PlotInput::StackedHorizontalBar {
            category,
            value,
            series,
        } => {
            put_position!("estimates", category);
            put!("estimates", "value", value, numeric);
            put!("estimates", "series", series, category);
            Ok(group_record("estimates", fields))
        }
        PlotInput::Line {
            x: AxisValues::Numeric(x),
            y: AxisValues::Numeric(y),
        } if x.get_source().generation() == Some(crate::data::BindingGeneration::RowPosition)
            && x.vector_source().is_identity()
            && x.len() == y.len() =>
        {
            group!("indexed_vector", y:y=>numeric)
        }
        PlotInput::Line { x, y } | PlotInput::Trajectory { x, y, .. } => {
            capture_axis(x, "x", "x_type", &mut fields, context, path)?;
            capture_axis(y, "y", "y_type", &mut fields, context, path)?;
            if let PlotInput::Trajectory { group, .. } = input {
                put!("xy", "group", group, category);
            }
            Ok(group_record("xy", fields))
        }
        PlotInput::Stackplot(input) => stackplot::capture(input, context, path),
        PlotInput::Step { x, y } => {
            capture_axis(x, "x", "x_type", &mut fields, context, path)?;
            put!("xy", "y", y, numeric);
            Ok(group_record("xy", fields))
        }
        PlotInput::PartialDependence(input) => dependence::capture(input, context, path),
        PlotInput::SummaryLine {
            x,
            value,
            weights,
            sampling_units,
        } => {
            capture_axis(x, "x", "x_type", &mut fields, context, path)?;
            put!("samples", "value", value, numeric);
            if let Some(weights) = weights {
                match weights {
                    crate::stats::FitWeights::Numeric(v) => {
                        put!("samples", "weights", v, numeric);
                    }
                    crate::stats::FitWeights::Frequency(v) => {
                        put!("samples", "weights", v, integer);
                        fields.insert("weight_kind", Value::from("frequency"));
                    }
                }
            }
            if let Some(units) = sampling_units {
                put!("samples", "sampling_units", units, category);
            }
            Ok(group_record("samples", fields))
        }
        PlotInput::LinePath {
            layout: crate::input::series::PathLayout::Series(parts),
            ..
        } => {
            let mut entries = toml_edit::Array::new();
            for (i, (key, x, y)) in parts.iter().enumerate() {
                crate::recipe::capture::check_portable_key(key)?;
                let prefix = format!("{path}.input.series[{i}]");
                let mut row = InlineTable::new();
                row.insert("level", key.encode());
                capture_axis_at(x, "x", "x_type", &format!("{prefix}.x"), &mut row, context)?;
                capture_axis_at(y, "y", "y_type", &format!("{prefix}.y"), &mut row, context)?;
                entries.push(row);
            }
            fields.insert("series", entries.into());
            Ok(fields.into())
        }
        PlotInput::LinePath { x, y, group, .. } => {
            capture_axis(x, "x", "x_type", &mut fields, context, path)?;
            capture_axis(y, "y", "y_type", &mut fields, context, path)?;
            if let Some(group) = group {
                put!("xy", "group", group, category);
            }
            Ok(group_record("xy", fields))
        }
        PlotInput::Stem {
            position, value, ..
        } => {
            let field_path = format!("{path}.input.records.position");
            capture_axis_at(
                position,
                "position",
                "position_type",
                &field_path,
                &mut fields,
                context,
            )?;
            put!("records", "value", value, numeric);
            Ok(group_record("records", fields))
        }
        PlotInput::Horizon { x, value } => {
            let field_path = format!("{path}.input.observations.x");
            capture_axis_at(x, "x", "x_type", &field_path, &mut fields, context)?;
            put!("observations", "value", value, numeric);
            if let Some(group) = horizon_group {
                fields.insert(
                    "group",
                    context.category(
                        group,
                        "group",
                        &format!("{path}.input.observations.group"),
                    )?,
                );
            }
            Ok(group_record("observations", fields))
        }
        PlotInput::Area { x, value } => {
            let field_path = format!("{path}.input.records.x");
            capture_axis_at(x, "x", "x_type", &field_path, &mut fields, context)?;
            put!("records", "value", value, numeric);
            Ok(group_record("records", fields))
        }
        PlotInput::Ribbon {
            x,
            lower,
            upper,
            mask,
        } => {
            let field_path = format!("{path}.input.records.x");
            capture_axis_at(x, "x", "x_type", &field_path, &mut fields, context)?;
            put!("records", "lower", lower, numeric);
            put!("records", "upper", upper, numeric);
            if let Some(mask) = mask {
                put!("records", "where", mask, boolean);
            }
            Ok(group_record("records", fields))
        }
        PlotInput::FillBetween {
            x,
            first,
            second,
            condition,
        } => {
            let field_path = format!("{path}.input.records.x");
            capture_axis_at(x, "x", "x_type", &field_path, &mut fields, context)?;
            put!("records", "first", first, numeric);
            put!("records", "second", second, numeric);
            if let Some(crate::plots::FillCondition::Mask(mask)) = condition {
                put!("records", "where", mask, boolean);
            }
            Ok(group_record("records", fields))
        }
        PlotInput::Errorbar { x, y, arms } => {
            let base = format!("{path}.input.records");
            capture_axis_at(x, "x", "x_type", &format!("{base}.x"), &mut fields, context)?;
            capture_axis_at(y, "y", "y_type", &format!("{base}.y"), &mut fields, context)?;
            if let Some(x_err) = arms.get_x() {
                fields.insert(
                    "x_error",
                    errorbar::capture_range_errors(
                        x_err,
                        "x_error",
                        &base,
                        errorbar_source_units[0],
                        context,
                    )?,
                );
            }
            if let Some(y_err) = arms.get_y() {
                fields.insert(
                    "y_error",
                    errorbar::capture_range_errors(
                        y_err,
                        "y_error",
                        &base,
                        errorbar_source_units[1],
                        context,
                    )?,
                );
            }
            Ok(group_record("records", fields))
        }
        PlotInput::Strip {
            category, value, ..
        } => {
            let field_path = format!("{path}.input.records.category");
            capture_axis_at(
                category.values(),
                "category",
                "category_type",
                &field_path,
                &mut fields,
                context,
            )?;
            put!("records", "value", value, numeric);
            Ok(group_record("records", fields))
        }
        PlotInput::Rugplot { values, .. } => {
            let field_path = format!("{path}.input.values.value");
            capture_axis_at(
                values,
                "value",
                "value_type",
                &field_path,
                &mut fields,
                context,
            )?;
            Ok(group_record("values", fields))
        }
        PlotInput::Dotplot(input) => match input {
            crate::input::dotplot::DotplotInput::Samples { values, weights } => {
                put!("samples", "value", values, numeric);
                if let Some(w) = weights {
                    match w {
                        crate::stats::FitWeights::Numeric(v) => {
                            put!("samples", "weights", v, numeric);
                            fields.insert("weight_kind", Value::from("case"));
                        }
                        crate::stats::FitWeights::Frequency(v) => {
                            put!("samples", "weights", v, integer);
                            fields.insert("weight_kind", Value::from("frequency"));
                        }
                    }
                }
                Ok(group_record("samples", fields))
            }
            crate::input::dotplot::DotplotInput::BinCenters { centers, counts } => {
                put!("bins", "centers", centers, numeric);
                put!("bins", "counts", counts, integer);
                Ok(group_record("bins", fields))
            }
            crate::input::dotplot::DotplotInput::BinEdges { edges, counts } => {
                put!("bin_edges", "edges", edges, numeric);
                put!("bin_edges", "counts", counts, integer);
                Ok(group_record("bin_edges", fields))
            }
            crate::input::dotplot::DotplotInput::Quantiles {
                probabilities,
                values,
            } => {
                put!(
                    "quantiles",
                    "quantile_probabilities",
                    probabilities,
                    numeric
                );
                put!("quantiles", "quantile_values", values, numeric);
                Ok(group_record("quantiles", fields))
            }
        },
        PlotInput::Eventplot {
            times,
            layout,
            line_offsets,
            line_lengths,
            ..
        } => {
            let mode = match layout {
                crate::input::events::EventLayout::Rows { lanes } => {
                    let time_path = format!("{path}.input.events.time");
                    capture_axis_at(times, "time", "time_type", &time_path, &mut fields, context)?;
                    if let Some(lanes) = lanes {
                        put!("events", "lane", lanes, category);
                    }
                    "events"
                }
                crate::input::events::EventLayout::Sets { sets, .. } => {
                    let mut lanes = toml_edit::Array::new();
                    for (i, set) in sets.iter().enumerate() {
                        crate::recipe::capture::check_portable_key(&set.key)?;
                        let mut row = InlineTable::new();
                        row.insert("level", set.key.encode());
                        let time_path = format!("{path}.input.sets.lanes[{i}].time");
                        capture_axis_at(
                            &set.times,
                            "time",
                            "time_type",
                            &time_path,
                            &mut row,
                            context,
                        )?;
                        lanes.push(row);
                    }
                    fields.insert("lanes", lanes.into());
                    "sets"
                }
            };
            for (name, axis) in [
                ("line_offsets", line_offsets),
                ("line_lengths", line_lengths),
            ] {
                if let Some(values) = axis {
                    let input_path = format!("{path}.input.{mode}.{name}");
                    capture_axis_at(
                        values,
                        name,
                        &format!("{name}_type"),
                        &input_path,
                        &mut fields,
                        context,
                    )?;
                }
            }
            Ok(group_record(mode, fields))
        }
        PlotInput::Euler {
            membership,
            weights,
            ..
        }
        | PlotInput::Upset {
            membership,
            weights,
            ..
        } => match membership.kind() {
            crate::data::SetMembershipKind::Indicators => {
                if let Some(cols) = membership.indicator_columns() {
                    let mut sets_arr = toml_edit::Array::new();
                    for (i, col) in cols.iter().enumerate() {
                        sets_arr.push(context.boolean(
                            col,
                            "sets",
                            &format!("{path}.input.indicators.sets[{i}]"),
                        )?);
                    }
                    fields.insert("sets", sets_arr.into());
                    if let Some(w) = weights {
                        put!("indicators", "weights", w, numeric);
                    }
                    Ok(group_record("indicators", fields))
                } else {
                    let mut keys_arr = toml_edit::Array::new();
                    for k in membership.set_keys().iter().flatten() {
                        keys_arr.push(k.encode());
                    }
                    fields.insert("set_keys", keys_arr.into());
                    let flags = membership.get_indicators().expect("indicators");
                    let [n, k] = flags.shape();
                    let mut rows_arr = toml_edit::Array::new();
                    for r in 0..n {
                        let mut cells_arr = toml_edit::Array::new();
                        for c in 0..k {
                            if let Some(b) = flags.get([r, c]).expect("in-bounds") {
                                cells_arr.push(Value::from(*b));
                            } else {
                                let mut null_tbl = InlineTable::new();
                                null_tbl.insert("null", Value::from(true));
                                cells_arr.push(Value::from(null_tbl));
                            }
                        }
                        rows_arr.push(cells_arr);
                    }
                    fields.insert("flags", rows_arr.into());
                    if let Some(w) = weights {
                        put!("indicator_matrix", "weights", w, numeric);
                    }
                    Ok(group_record("indicator_matrix", fields))
                }
            }
            crate::data::SetMembershipKind::Counts | crate::data::SetMembershipKind::Mass => {
                let keys = membership
                    .set_keys()
                    .iter()
                    .flatten()
                    .map(Encode::encode)
                    .collect::<toml_edit::Array>();
                fields.insert("set_keys", keys.into());
                let mode = membership.count_mode().expect("supplied intersections");
                if mode != crate::data::CountMode::Exclusive {
                    fields.insert("count_mode", Value::from(mode.as_str()));
                }
                if let Some(u) = membership.get_unit() {
                    fields.insert("unit", Value::from(u.expression()));
                }
                let counts = membership.get_counts();
                let mut entries = toml_edit::Array::new();
                for (slot, key) in membership
                    .intersection_keys()
                    .expect("supplied combinations")
                    .iter()
                    .enumerate()
                {
                    crate::operation::check()?;
                    let mut entry = InlineTable::new();
                    entry.insert("keys", key.expect("complete combination").encode());
                    if let Some(values) = counts {
                        entry.insert(
                            "count",
                            values.get(slot).flatten().expect("non-null count").encode(),
                        );
                    } else {
                        let values = membership.get_mass().expect("supplied mass");
                        entry.insert(
                            "mass",
                            values.get(slot).flatten().expect("non-null mass").encode(),
                        );
                    }
                    entries.push(entry);
                }
                fields.insert("intersections", entries.into());
                Ok(group_record(
                    if counts.is_some() { "counts" } else { "mass" },
                    fields,
                ))
            }
        },
        PlotInput::Timeline {
            start,
            span,
            lanes,
            lane_extent,
            ..
        } => {
            let mode = match span {
                crate::input::timeline::TimelineSpanInput::End(_) => "endpoints",
                crate::input::timeline::TimelineSpanInput::Duration(_) => "durations",
            };
            let start_path = format!("{path}.input.{mode}.start");
            capture_axis_at(
                start,
                "start",
                "start_type",
                &start_path,
                &mut fields,
                context,
            )?;
            match span {
                crate::input::timeline::TimelineSpanInput::End(end) => {
                    let end_path = format!("{path}.input.{mode}.end");
                    capture_axis_at(end, "end", "end_type", &end_path, &mut fields, context)?;
                }
                crate::input::timeline::TimelineSpanInput::Duration(duration) => {
                    let dur_path = format!("{path}.input.{mode}.duration");
                    capture_axis_at(
                        duration,
                        "duration",
                        "duration_type",
                        &dur_path,
                        &mut fields,
                        context,
                    )?;
                }
            }
            if let Some(lanes) = lanes {
                put!(mode, "lane", lanes, category);
            }
            if let Some(extent) = lane_extent {
                let lo_path = format!("{path}.input.{mode}.lane_lower");
                capture_axis_at(
                    &extent.lower,
                    "lane_lower",
                    "lane_lower_type",
                    &lo_path,
                    &mut fields,
                    context,
                )?;
                let ht_path = format!("{path}.input.{mode}.lane_height");
                capture_axis_at(
                    &extent.height,
                    "lane_height",
                    "lane_height_type",
                    &ht_path,
                    &mut fields,
                    context,
                )?;
            }
            Ok(group_record(mode, fields))
        }
        PlotInput::Ohlc {
            time,
            open,
            high,
            low,
            close,
            ..
        } => {
            let time_path = format!("{path}.input.records.time");
            capture_axis_at(time, "time", "time_type", &time_path, &mut fields, context)?;
            put!("records", "open", open, numeric);
            put!("records", "high", high, numeric);
            put!("records", "low", low, numeric);
            put!("records", "close", close, numeric);
            Ok(group_record("records", fields))
        }
        PlotInput::PointInterval {
            category,
            estimate,
            bounds,
        } => match bounds {
            crate::input::SuppliedIntervals::Single(bounds) => {
                put_position!("intervals", category);
                put!("intervals", "estimate", estimate, numeric);
                put_bounds!("intervals", bounds);
                Ok(group_record("intervals", fields))
            }
            crate::input::SuppliedIntervals::Levels(bands) => {
                bands.validate_center_keys(std::slice::from_ref(category.values()))?;
                put_position!("interval_levels", category);
                put!("interval_levels", "estimate", estimate, numeric);
                fields.insert(
                    "intervals",
                    crate::recipe::interval_bands::capture(
                        bands,
                        &["category"],
                        &format!("{path}.input.interval_levels.intervals"),
                        context,
                    )?,
                );
                Ok(group_record("interval_levels", fields))
            }
        },
        PlotInput::Forest {
            term,
            estimate,
            bounds,
            reference,
        } => {
            put!("intervals", "term", term, category);
            put!("intervals", "estimate", estimate, numeric);
            put_bounds!("intervals", bounds);
            fields.insert("reference", reference.encode());
            Ok(group_record("intervals", fields))
        }
        PlotInput::Coefficient { term, input } => {
            let mode = if input.bounds().is_some() {
                "intervals"
            } else {
                "estimates"
            };
            put!(mode, "term", term, category);
            put!(mode, "estimate", input.values(), numeric);
            if let Some(bounds) = input.bounds() {
                put_bounds!(mode, bounds);
            }
            Ok(group_record(mode, fields))
        }
        PlotInput::Interaction {
            condition,
            estimate,
            group,
            bounds,
        } => {
            put!("intervals", "condition", condition, category);
            put!("intervals", "estimate", estimate, numeric);
            put!("intervals", "group", group, category);
            put_bounds!("intervals", bounds);
            Ok(group_record("intervals", fields))
        }
        PlotInput::Dumbbell {
            category,
            left,
            right,
            endpoints,
        } => {
            put_position!("endpoints", category);
            put!("endpoints", "left", left, numeric);
            put!("endpoints", "right", right, numeric);
            fields.insert("left_label", Value::from(endpoints.left_label()));
            fields.insert("right_label", Value::from(endpoints.right_label()));
            fields.insert("left_color", endpoints.left_color().encode());
            fields.insert("right_color", endpoints.right_color().encode());
            Ok(group_record("endpoints", fields))
        }
        PlotInput::Bar { category, input } | PlotInput::HorizontalBar { category, input } => {
            if let Some(matrix) = input.matrix() {
                let mode = if matrix.heights {
                    "heights_matrix"
                } else {
                    "estimates_matrix"
                };
                let category_path = format!("{path}.input.{mode}.category");
                capture_axis_at(
                    &matrix.categories,
                    "category",
                    "category_type",
                    &category_path,
                    &mut fields,
                    context,
                )?;
                fields.insert(
                    "category_type",
                    Value::from(match &matrix.categories {
                        AxisValues::Numeric(_) => "numeric",
                        AxisValues::Category(_) | AxisValues::Keys(_) => "category",
                        AxisValues::Date(_) => "date",
                        AxisValues::Instant(_) => "instant",
                        AxisValues::Duration(_) => "duration",
                    }),
                );
                let series_path = format!("{path}.input.{mode}.series_keys");
                capture_axis_at(
                    &matrix.series,
                    "series_keys",
                    "series_keys_type",
                    &series_path,
                    &mut fields,
                    context,
                )?;
                fields.insert(
                    "series_keys_type",
                    Value::from(match &matrix.series {
                        AxisValues::Numeric(_) => "numeric",
                        AxisValues::Category(_) | AxisValues::Keys(_) => "category",
                        AxisValues::Date(_) => "date",
                        AxisValues::Instant(_) => "instant",
                        AxisValues::Duration(_) => "duration",
                    }),
                );
                matrix.check_shape("values", &matrix.values)?;
                let mut capture = |name: &'static str,
                                   values: &crate::NumericValues,
                                   array: &crate::data::NdArray<f64, 2>|
                 -> Result<()> {
                    let values = values.clone().with_source(array.get_source().clone())?;
                    let value_path = format!("{path}.input.{mode}.{name}");
                    let reference = context.with_nested_plot(|ctx| {
                        ctx.primary_rectangle(&values, name, &value_path)
                    })?;
                    fields.insert(name, reference);
                    Ok(())
                };
                capture(
                    if matrix.heights {
                        "heights"
                    } else {
                        "estimates"
                    },
                    input.numeric_values().expect("matrix values"),
                    &matrix.values,
                )?;
                if let Some([first, second]) = matrix.errors.as_deref() {
                    match input.error_spec().expect("matrix error columns") {
                        crate::spec::BarErrorSpec::Bounds(bounds) => {
                            capture("lower", bounds.lower(), first)?;
                            capture("upper", bounds.upper(), second)?;
                        }
                        crate::spec::BarErrorSpec::Offsets { minus, plus } => {
                            capture("error_minus", minus, first)?;
                            capture("error_plus", plus, second)?;
                        }
                    }
                }
                return Ok(group_record(mode, fields));
            }
            let mode = if input.is_samples() {
                "samples"
            } else if input.is_counts() {
                "counts"
            } else if input.has_independent_intervals() {
                "estimates_with_intervals"
            } else if input.is_heights() {
                "heights"
            } else if input.is_spans() {
                "spans"
            } else {
                "estimates"
            };
            put_position!(mode, category);
            match &input.source {
                crate::spec::BarSource::Counts { .. } => {
                    if let Some(weights) = input.count_weights() {
                        put!(mode, "weights", weights, numeric);
                    }
                }
                crate::spec::BarSource::Heights { values, error } => {
                    put_axis!(mode, "height", values);
                    match error {
                        Some(crate::spec::BarErrorSpec::Bounds(bounds)) => {
                            put_bounds!(mode, bounds);
                        }
                        Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) => {
                            put!(mode, "error_minus", minus, numeric);
                            put!(mode, "error_plus", plus, numeric);
                        }
                        None => {}
                    }
                }
                crate::spec::BarSource::Spans { start, end, error } => {
                    put_axis!(mode, "start", start);
                    put_axis!(mode, "end", end);
                    match error {
                        Some(crate::spec::BarErrorSpec::Bounds(bounds)) => {
                            put_bounds!(mode, bounds);
                        }
                        Some(crate::spec::BarErrorSpec::Offsets { minus, plus }) => {
                            put!(mode, "error_minus", minus, numeric);
                            put!(mode, "error_plus", plus, numeric);
                        }
                        None => {}
                    }
                }
                _ => {
                    if let Some(values) = input.numeric_values() {
                        put!(mode, "value", values, numeric);
                    }
                    if let Some(bounds) = input.bounds() {
                        put_bounds!(mode, bounds);
                    }
                }
            }
            if let Some(weights) = input.weights() {
                let kind = match weights {
                    crate::stats::FitWeights::Numeric(values) => {
                        put!(mode, "weights", values, numeric);
                        "case"
                    }
                    crate::stats::FitWeights::Frequency(values) => {
                        put!(mode, "weights", values, integer);
                        "frequency"
                    }
                };
                fields.insert("weight_kind", Value::from(kind));
            }
            if let Some(statistic) = input.statistic() {
                fields.insert(
                    "statistic",
                    statistic
                        .try_encode(Some(context))
                        .map_err(|e| e.with_prefix(&format!("{path}.samples.statistic")))?,
                );
            }
            if let Some(error) = input.error_bar() {
                fields.insert(
                    "error_bar",
                    error
                        .try_encode(Some(context))
                        .map_err(|e| e.with_prefix(&format!("{path}.samples.error_bar")))?,
                );
                if let ErrorBarKind::ConfidenceInterval(interval) = error.kind() {
                    if let Some(units) = interval
                        .get_bootstrap()
                        .and_then(|bootstrap| bootstrap.units.as_ref())
                    {
                        put!(mode, "units", units, category);
                    }
                }
            }
            Ok(group_record(mode, fields))
        }
        PlotInput::Histogram { input } => {
            if let Some(values) = input.samples_input() {
                put!("samples", "values", values, numeric);
                if let Some(weights) = input.weights() {
                    put!("samples", "weights", weights, numeric);
                }
                return Ok(group_record("samples", fields));
            }
            capture_histogram(input.get_geometry().expect("histogram mode"), context, path)
        }
        PlotInput::Raincloud { input } => {
            if let Some((category, values)) = input.samples_input() {
                put_position!("samples", category);
                put!("samples", "values", values, numeric);
                return Ok(group_record("samples", fields));
            }
            capture_raincloud(
                input.geometry_input().expect("raincloud mode"),
                context,
                path,
            )
        }
        PlotInput::Matrix { variables } => context.matrix(variables, path),
        PlotInput::Beeswarm {
            category,
            value,
            color,
        } => {
            put_position!("samples", category);
            put!("samples", "value", value, numeric);
            match color {
                Some(ColorSource::Numeric(values)) => {
                    put!("samples", "color", values, numeric);
                }
                Some(ColorSource::Fixed(color)) => {
                    fields.insert("fixed_color", color.encode());
                }
                None => {}
            }
            Ok(group_record("samples", fields))
        }
        PlotInput::Waffle(input) => match input {
            crate::plots::WaffleInput::Counts { categories, counts } => {
                put!("counts", "category", categories, category);
                put!("counts", "count", counts, integer);
                Ok(group_record("counts", fields))
            }
            crate::plots::WaffleInput::Mass { categories, mass } => {
                put!("mass", "category", categories, category);
                put!("mass", "mass", mass, numeric);
                Ok(group_record("mass", fields))
            }
        },
        PlotInput::Waterfall { input } => match input {
            crate::input::WaterfallInput::Deltas {
                labels,
                deltas,
                base,
            } => {
                put!("deltas", "labels", labels, category);
                put!("deltas", "deltas", deltas, numeric);
                fields.insert("base", base.encode());
                Ok(group_record("deltas", fields))
            }
            crate::input::WaterfallInput::Stages {
                category,
                value,
                measure,
                measure_source,
                base,
            } => {
                put!("stages", "category", category, category);
                put!("stages", "value", value, numeric);
                if let Some(src) = measure_source {
                    put!("stages", "measure", src, category);
                } else {
                    let synthesized =
                        crate::CategoryValues::new("measure", measure.iter().map(|m| m.as_str()))?;
                    put!("stages", "measure", &synthesized, category);
                }
                match base {
                    crate::input::WaterfallBase::Scalar(b) => {
                        fields.insert("base", b.encode());
                    }
                    crate::input::WaterfallBase::Column(col) => {
                        put!("stages", "baseline", col, numeric);
                    }
                }
                Ok(group_record("stages", fields))
            }
        },
        PlotInput::StageFunnel {
            stage,
            value,
            series,
        } => {
            put!("stages", "stage", stage, category);
            put!("stages", "value", value, numeric);
            if let Some(series) = series {
                put!("stages", "series", series, category);
            }
            Ok(group_record("stages", fields))
        }
        PlotInput::Table(data) => super::table::capture_input(data, context, path),
        PlotInput::LineFunction(input) => function::capture_line(input, context, path),
        PlotInput::LinePathFunction(input) => function::capture_line_path(input, context, path),
        PlotInput::Indicator(ind) => match ind {
            crate::input::indicator::IndicatorInput::DeltaValue {
                delta,
                kind,
                invalid_delta_edit,
            } => {
                if *invalid_delta_edit {
                    return Err(invalid(
                        "cannot export a supplied-delta indicator with an invalid reference/delta edit",
                    ));
                }
                fields.insert("delta_value", delta.try_encode(None)?);
                fields.insert("delta_kind", kind.encode());
                Ok(group_record("delta", fields))
            }
            crate::input::indicator::IndicatorInput::Value {
                value,
                reference,
                delta,
            } => match (value, reference) {
                (
                    crate::input::indicator::IndicatorSource::Scalar(v),
                    None | Some(crate::input::indicator::IndicatorSource::Scalar(_)),
                ) => {
                    fields.insert("value", v.try_encode(None)?);
                    if let Some(crate::input::indicator::IndicatorSource::Scalar(r)) = reference {
                        fields.insert("reference", r.try_encode(None)?);
                    }
                    if let Some(d) = delta {
                        fields.insert("delta", d.encode());
                    }
                    Ok(group_record("value", fields))
                }
                (
                    crate::input::indicator::IndicatorSource::Scalar(v),
                    Some(
                        ref_col @ (crate::input::indicator::IndicatorSource::NumericColumn {
                            ..
                        }
                        | crate::input::indicator::IndicatorSource::IntegerColumn {
                            ..
                        }),
                    ),
                ) => {
                    fields.insert("value", v.try_encode(None)?);
                    match ref_col {
                        crate::input::indicator::IndicatorSource::NumericColumn {
                            values,
                            reduction,
                        } => {
                            put!("reference_records", "reference", values, numeric);
                            fields.insert("reference_reduction", reduction.try_encode(None)?);
                        }
                        crate::input::indicator::IndicatorSource::IntegerColumn {
                            values,
                            reduction,
                        } => {
                            put!("reference_records", "reference", values, integer);
                            fields.insert("reference_type", Value::from("integer"));
                            fields.insert("reference_reduction", reduction.try_encode(None)?);
                        }
                        crate::input::indicator::IndicatorSource::Scalar(_) => unreachable!(),
                    }
                    let d = delta.ok_or_else(|| {
                        invalid("indicator reference column requires a delta mode")
                    })?;
                    fields.insert("delta", d.encode());
                    Ok(group_record("reference_records", fields))
                }
                (val_col, reference) => {
                    match val_col {
                        crate::input::indicator::IndicatorSource::NumericColumn {
                            values,
                            reduction,
                        } => {
                            put!("records", "value", values, numeric);
                            fields.insert("reduction", reduction.try_encode(None)?);
                        }
                        crate::input::indicator::IndicatorSource::IntegerColumn {
                            values,
                            reduction,
                        } => {
                            put!("records", "value", values, integer);
                            fields.insert("value_type", Value::from("integer"));
                            fields.insert("reduction", reduction.try_encode(None)?);
                        }
                        crate::input::indicator::IndicatorSource::Scalar(_) => unreachable!(),
                    }
                    if let Some(reference) = reference {
                        match reference {
                            crate::input::indicator::IndicatorSource::Scalar(r) => {
                                fields.insert("reference_scalar", r.try_encode(None)?);
                            }
                            crate::input::indicator::IndicatorSource::NumericColumn {
                                values,
                                reduction,
                            } => {
                                put!("records", "reference", values, numeric);
                                fields.insert("reference_reduction", reduction.try_encode(None)?);
                            }
                            crate::input::indicator::IndicatorSource::IntegerColumn {
                                values,
                                reduction,
                            } => {
                                put!("records", "reference", values, integer);
                                fields.insert("reference_type", Value::from("integer"));
                                fields.insert("reference_reduction", reduction.try_encode(None)?);
                            }
                        }
                    }
                    if let Some(d) = delta {
                        fields.insert("delta", d.encode());
                    }
                    Ok(group_record("records", fields))
                }
            },
        },
        PlotInput::Drawing => Ok(group_record("blank", fields)),
    }
}

fn capture_histogram(
    geometry: &HistogramGeometry,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    geometry.validate_resupply()?;
    let prefix = format!("{path}.input.geometry");
    let mut fields = InlineTable::new();
    let mut bins = InlineTable::new();
    let values = geometry.get_bins();
    for (name, values) in [
        ("lower", values.bin_lower()),
        ("upper", values.bin_upper()),
        ("height", values.bin_height()),
    ] {
        bins.insert(
            name,
            context.numeric(
                values,
                &format!("bins_{name}"),
                &format!("{prefix}.bins.{name}"),
            )?,
        );
    }
    if let Some(widths) = values.decade_widths() {
        bins.insert(
            "decade_widths",
            context.numeric(
                widths,
                "bins_decade_widths",
                &format!("{prefix}.bins.decade_widths"),
            )?,
        );
    }
    bins.insert("stat", values.bin_stat().encode());
    fields.insert("bins", bins.into());
    if let Some(HistogramKde::Precomputed { x, y }) = geometry.get_kde() {
        let mut kde = InlineTable::new();
        kde.insert(
            "x",
            context.numeric(x, "kde_x", &format!("{prefix}.kde.x"))?,
        );
        kde.insert(
            "density",
            context.numeric(y, "kde_density", &format!("{prefix}.kde.density"))?,
        );
        fields.insert("kde", kde.into());
    }
    if let Some(rug) = geometry.get_rug() {
        let mut values = InlineTable::new();
        for (name, values_in_column) in [
            ("x", rug.rug_x()),
            ("baseline", rug.rug_baseline()),
            ("top", rug.rug_top()),
        ] {
            values.insert(
                name,
                context.numeric(
                    values_in_column,
                    &format!("rug_{name}"),
                    &format!("{prefix}.rug.{name}"),
                )?,
            );
        }
        fields.insert("rug", values.into());
    }
    if let Some(value) = geometry.authored_value_dimension() {
        fields.insert("value_dimension", Value::from(value));
    }
    if let Some(value) = geometry.authored_height_dimension() {
        fields.insert("height_dimension", Value::from(value));
    }
    Ok(group_record("geometry", fields))
}

fn capture_raincloud(
    geometry: &RaincloudGeometry,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let prefix = format!("{path}.input.geometry");
    let mut fields = InlineTable::new();
    let result = match &geometry.origin {
        Some(origin) => {
            Some(context.content_reference(origin, "geometry", &format!("{prefix}.result"))?)
        }
        None if !geometry.domains().is_empty() => Some(context.independent("geometry")),
        None => None,
    };
    if let Some(result) = result {
        fields.insert("result", result);
        let kind = position::kind(geometry.category());
        if kind != "category" {
            fields.insert("category_type", kind.into());
        }
        return Ok(group_record("geometry", fields));
    }
    let data = &geometry.data;
    fields.insert(
        "category_dimension",
        Value::from(geometry.category_dimension()),
    );
    fields.insert("value_dimension", Value::from(geometry.value_dimension()));
    if let Some(name) = geometry.hue_dimension() {
        fields.insert("hue_dimension", Value::from(name));
    }
    for (domain, category, hue, numeric) in [
        (
            "summary",
            &data.category,
            data.hue.as_ref(),
            vec![("q1", &data.q1), ("median", &data.median), ("q3", &data.q3)],
        ),
        (
            "density",
            &data.density_category,
            data.density_hue.as_ref(),
            vec![
                ("y", &data.density_y),
                ("normalized_width", &data.normalized_width),
            ],
        ),
        (
            "points",
            &data.point_category,
            data.point_hue.as_ref(),
            vec![
                ("y", &data.point_y),
                ("normalized_strip", &data.normalized_strip),
            ],
        ),
    ] {
        let mut values = InlineTable::new();
        position::capture_as(
            category,
            &format!("{prefix}.{domain}"),
            &format!("{domain}_category"),
            &mut values,
            context,
        )?;
        if let Some(hue) = hue {
            values.insert(
                "hue",
                context.category(
                    hue,
                    &format!("{domain}_hue"),
                    &format!("{prefix}.{domain}.hue"),
                )?,
            );
        }
        for (name, column) in numeric {
            values.insert(
                name,
                context.numeric(
                    column,
                    &format!("{domain}_{name}"),
                    &format!("{prefix}.{domain}.{name}"),
                )?,
            );
        }
        fields.insert(domain, values.into());
    }
    Ok(group_record("geometry", fields))
}

fn resolve_bar_matrix(
    requirement: &BindingRequirement,
    shape: [usize; 2],
    resolver: &mut Resolver<'_>,
) -> Result<crate::NumericValues> {
    let values = resolver.with_nested_layer(|r| requirement.primary_rectangle(r, "bar", None))?;
    let source = values.get_source();
    if source.selected_shape() != shape {
        return Err(requirement.context(invalid(format!(
            "bar matrix expects [categories, series] = {shape:?}, got shape {:?}",
            source.selected_shape()
        ))));
    }
    if let Some(slot) = values.iter().position(|v| v.is_none_or(|v| !v.is_finite())) {
        return Err(requirement.context(invalid(format!(
            "bar matrix requires a finite value at [category, series] = [{}, {}]",
            slot / shape[1],
            slot % shape[1]
        ))));
    }
    Ok(values)
}

pub(crate) const DURATION_UNITS: &[&str] = modes::DURATION_UNITS;

pub(crate) fn axis_binding_type(axis_type: &str, allow_category: bool) -> Result<BindingValueType> {
    match axis_type {
        "numeric" => Ok(BindingValueType::Numeric),
        "category" if allow_category => Ok(BindingValueType::Category),
        "date" | "instant" | "duration" => Ok(BindingValueType::Key),
        other => Err(invalid(format!("unsupported axis type {other:?}"))),
    }
}

pub(crate) fn read_duration_unit(
    fields: &dyn toml_edit::TableLike,
    unit_field: &str,
    axis_type: &str,
) -> Result<crate::data::DurationUnit> {
    let raw: Option<String> = field(fields, unit_field, Some(None))?;
    match raw {
        None => Ok(crate::data::DurationUnit::Nanosecond),
        Some(unit) if axis_type == "duration" => crate::data::DurationUnit::parse_str(&unit),
        Some(_) => Err(invalid(format!(
            "{unit_field} is only valid when axis type is \"duration\""
        ))),
    }
}

// The track table is independent of the observation rows even when k == n.
struct EventAxis {
    binding: BindingRequirement,
    kind: String,
    duration: crate::data::DurationUnit,
}

impl EventAxis {
    fn optional(group: &mut Group<'_, '_>, name: &str) -> Result<Option<Self>> {
        if !group.fields.contains_key(name) {
            for suffix in ["type", "duration_unit", "cf_time"] {
                if group.fields.contains_key(&format!("{name}_{suffix}")) {
                    return Err(invalid(format!("{name}_{suffix} requires {name}")));
                }
            }
            return Ok(None);
        }
        let (binding, kind, duration) = read_axis_role(group, name, false)?;
        if name == "line_lengths" && !matches!(kind.as_str(), "numeric" | "duration") {
            return Err(invalid("line_lengths requires numeric or duration values"));
        }
        Ok(Some(Self {
            binding,
            kind,
            duration,
        }))
    }

    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<AxisValues> {
        resolver.with_nested_layer(|r| resolve_axis(&self.binding, &self.kind, self.duration, r))
    }
}

fn optional_axis_role(
    group: &mut Group<'_, '_>,
    name: &str,
    delta_only: bool,
) -> Result<Option<(BindingRequirement, String, crate::data::DurationUnit)>> {
    if !group.fields.contains_key(name) {
        for suffix in ["type", "duration_unit", "cf_time"] {
            if group.fields.contains_key(&format!("{name}_{suffix}")) {
                return Err(invalid(format!("{name}_{suffix} requires {name}")));
            }
        }
        return Ok(None);
    }
    let (binding, kind, duration) = read_axis_role(group, name, false)?;
    if delta_only && !matches!(kind.as_str(), "numeric" | "duration") {
        return Err(invalid(format!(
            "{name} requires numeric or duration values"
        )));
    }
    Ok(Some((binding, kind, duration)))
}

fn read_axis_role(
    group: &mut Group<'_, '_>,
    name: &str,
    allow_category: bool,
) -> Result<(BindingRequirement, String, crate::data::DurationUnit)> {
    let kind: String = field(
        group.fields,
        &format!("{name}_type"),
        Some("numeric".to_owned()),
    )?;
    let duration = read_duration_unit(group.fields, &format!("{name}_duration_unit"), &kind)?;
    let requirement = group.required(name, axis_binding_type(&kind, allow_category)?)?;
    Ok((requirement, kind, duration))
}

pub(crate) fn resolve_axis(
    role: &BindingRequirement,
    axis_type: &str,
    duration_unit: crate::data::DurationUnit,
    resolver: &mut Resolver<'_>,
) -> Result<AxisValues> {
    let mismatch = |keys: &crate::CategoryValues, slot| {
        // A wide axis repeats each original row once per selected series.
        let row = keys.vector_source().slot(slot);
        role.context(invalid(format!("expected {axis_type} key at row {row}")))
    };
    match axis_type {
        "numeric" => Ok(AxisValues::Numeric(role.numeric(resolver)?)),
        "category" => Ok(AxisValues::Category(role.key_category(resolver)?)),
        "date" => {
            let category = role.key_category(resolver)?;
            let name = category.original_name().to_owned();
            let mut out = Vec::with_capacity(category.len());
            for slot in 0..category.len() {
                match category.key_at(slot) {
                    None => out.push(None),
                    Some(crate::data::RawKey::Date(date)) => out.push(Some(date)),
                    Some(_) => return Err(mismatch(&category, slot)),
                }
            }
            let values = crate::data::DateValues::nullable(name, out)?;
            Ok(AxisValues::Date(values.with_key_source(&category)))
        }
        "instant" => {
            let (category, cf) = resolver
                .keys_with_time_reference(&role.reference)
                .map_err(|e| role.context(e))?;
            if role.cf_reference().is_some() && cf.is_none() {
                return Err(role.context(invalid(
                    "expected a decoded CF instant column with a time reference",
                )));
            }
            let name = category.original_name().to_owned();
            let mut out = Vec::with_capacity(category.len());
            for slot in 0..category.len() {
                match category.key_at(slot) {
                    None => out.push(None),
                    Some(crate::data::RawKey::Instant(ts)) => out.push(Some(ts)),
                    Some(_) => return Err(mismatch(&category, slot)),
                }
            }
            let values = crate::data::TimeValues::nullable(name, out)?.with_cf_reference(cf);
            Ok(AxisValues::Instant(values.with_key_source(&category)))
        }
        "duration" => {
            let category = role.key_category(resolver)?;
            let name = category.original_name().to_owned();
            let mut out = Vec::with_capacity(category.len());
            for slot in 0..category.len() {
                match category.key_at(slot) {
                    None => out.push(None),
                    Some(crate::data::RawKey::Duration(dur)) => out.push(Some(dur)),
                    Some(_) => return Err(mismatch(&category, slot)),
                }
            }
            let values = crate::data::DurationValues::nullable(name, duration_unit, out)?;
            Ok(AxisValues::Duration(values.with_key_source(&category)))
        }
        other => Err(invalid(format!("unsupported axis type {other:?}"))),
    }
}

pub(crate) fn capture_axis_at(
    axis: &AxisValues,
    name: &str,
    type_field: &str,
    field_path: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    match axis {
        AxisValues::Numeric(values) => {
            fields.insert(name, context.numeric(values, name, field_path)?);
        }
        AxisValues::Category(values) => {
            fields.insert(name, context.category(values, name, field_path)?);
            fields.insert(type_field, Value::from("category"));
        }
        AxisValues::Date(values) => {
            fields.insert(name, context.temporal_dates(values, name, field_path)?);
            fields.insert(type_field, Value::from("date"));
        }
        AxisValues::Instant(values) => {
            fields.insert(name, context.temporal_instants(values, name, field_path)?);
            fields.insert(type_field, Value::from("instant"));
            if let Some(reference) = values.cf_reference() {
                fields.insert(format!("{name}_cf_time"), Encode::encode(reference));
            }
        }
        AxisValues::Duration(values) => {
            fields.insert(name, context.temporal_durations(values, name, field_path)?);
            fields.insert(type_field, Value::from("duration"));
            if values.unit() != crate::data::DurationUnit::Nanosecond {
                fields.insert(
                    format!("{name}_duration_unit"),
                    Value::from(values.unit().as_str()),
                );
            }
        }
        AxisValues::Keys(values) => {
            fields.insert(
                name,
                context.keys(
                    &crate::data::KeyValues::Raw(values.clone()),
                    name,
                    field_path,
                )?,
            );
            fields.insert(type_field, Value::from("category"));
        }
    }
    Ok(())
}

fn capture_axis(
    axis: &AxisValues,
    name: &str,
    type_field: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
    path: &str,
) -> Result<()> {
    let field_path = format!("{path}.input.xy.{name}");
    capture_axis_at(axis, name, type_field, &field_path, fields, context)
}

/// Observations and outliers have their own keys, values and optional original row IDs.
struct ObservationRefs {
    keys: ProfileKeyRefs,
    values: BindingRequirement,
    ids: Option<BindingRequirement>,
}

impl ObservationRefs {
    fn read(
        name: &str,
        fields: &dyn toml_edit::TableLike,
        path: &str,
        fallback: Option<&str>,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Option<Self>> {
        let Some(sub) = fields.get(name) else {
            return Ok(None);
        };

        let mut og = Group::new(
            sub,
            &grammar::names(modes::GROUPED_OBSERVATIONS),
            format!("{path}.{name}"),
            format!("{path}.{name}.rows"),
            fallback,
            requirements,
        )?;
        Ok(Some(Self {
            keys: ProfileKeyRefs::read(&mut og)?,
            values: og.required("value", Numeric)?,
            ids: og.optional("source_rows", BindingValueType::RecordId)?,
        }))
    }

    fn resolve(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        crate::data::GroupKeys,
        crate::NumericValues,
        Option<crate::data::SourceRows>,
    )> {
        let keys = self.keys.resolve(resolver)?;
        let values = self.values.numeric(resolver)?;
        let ids = self
            .ids
            .as_ref()
            .map(|r| r.source_rows(resolver))
            .transpose()?;
        Ok((keys, values, ids))
    }
}

fn capture_observations(
    name: &str,
    obs: &crate::data::GroupedObservations,
    prefix: &str,
    outer: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    let path = format!("{prefix}.{name}");
    let mut fields = InlineTable::new();
    capture_profile_keys(obs.groups(), &path, &mut fields, context)?;
    fields.insert(
        "value",
        context.numeric(obs.values(), "value", &format!("{path}.value"))?,
    );
    if let Some(rows) = obs.source_rows() {
        fields.insert(
            "source_rows",
            context.rows(
                rows,
                if name == "outliers" {
                    "outlier_ids"
                } else {
                    "observation_ids"
                },
                &format!("{path}.source_rows"),
            )?,
        );
    }
    outer.insert(name, Value::InlineTable(fields));
    Ok(())
}

fn read_summary_columns(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    outliers_spec: Option<ObservationRefs>,
) -> Result<impl Fn(&mut Resolver<'_>) -> Result<crate::plots::BoxSummary> + 'static> {
    use BindingValueType::Numeric;
    let mut g = Group::new(
        item,
        &grammar::names(modes::BOXPLOT_SUMMARY_GROUPS),
        path.to_owned(),
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let summary_keys = ProfileKeyRefs::read(&mut g)?;
    let q1 = g.required("q1", Numeric)?;
    let median = g.required("median", Numeric)?;
    let q3 = g.required("q3", Numeric)?;
    let low = g.required("low", Numeric)?;
    let high = g.required("high", Numeric)?;
    let mean = g.optional("mean", Numeric)?;
    let notch_lo = g.optional("notch_lower", Numeric)?;
    let notch_hi = g.optional("notch_upper", Numeric)?;
    if notch_lo.is_some() != notch_hi.is_some() {
        return Err(invalid(
            "notch_lower and notch_upper must be supplied together",
        ));
    }
    let fence_lo = g.optional("lower_fence", Numeric)?;
    let fence_hi = g.optional("upper_fence", Numeric)?;
    if fence_lo.is_some() != fence_hi.is_some() {
        return Err(invalid(
            "lower_fence and upper_fence must be supplied together",
        ));
    }

    Ok(move |resolver: &mut Resolver<'_>| {
        let keys = summary_keys.resolve(resolver)?;
        let mut summary = crate::plots::BoxSummary::from_groups(
            keys,
            q1.numeric(resolver)?,
            median.numeric(resolver)?,
            q3.numeric(resolver)?,
            low.numeric(resolver)?,
            high.numeric(resolver)?,
        )?;
        if let Some(m) = &mean {
            summary = summary.means(m.numeric(resolver)?)?;
        }
        if let (Some(nlo), Some(nhi)) = (&notch_lo, &notch_hi) {
            summary = summary.notches(nlo.numeric(resolver)?, nhi.numeric(resolver)?)?;
        }
        if let (Some(flo), Some(fhi)) = (&fence_lo, &fence_hi) {
            summary = summary.fences(flo.numeric(resolver)?, fhi.numeric(resolver)?)?;
        }
        if let Some(outliers) = &outliers_spec {
            let (keys, values, ids) = outliers.resolve(resolver)?;
            summary = summary.outliers_with_source_rows(keys, values, ids)?;
        }
        Ok(summary)
    })
}

fn read_boxplot_summary(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    let fields = grammar::record_fields(item, modes::BOXPLOT_SUMMARY)?;
    let outliers = ObservationRefs::read("outliers", fields, path, fallback, requirements)?;
    let summary = read_summary_columns(
        required(fields, "summary")?,
        &format!("{path}.summary"),
        fallback,
        requirements,
        outliers,
    )?;
    Ok(Box::new(move |resolver| {
        Ok(PlotInput::boxplot_summary(summary(resolver)?))
    }))
}

fn capture_summary_columns(
    summary: &crate::plots::BoxSummary,
    context: &mut Capture,
    prefix: &str,
    name: &str,
    outer: &mut InlineTable,
) -> Result<()> {
    let mut sub = InlineTable::new();
    let p = format!("{prefix}.{name}");
    capture_profile_keys(summary.groups(), &p, &mut sub, context)?;
    for (name, col) in [
        ("q1", summary.q1()),
        ("median", summary.median()),
        ("q3", summary.q3()),
        ("low", summary.low()),
        ("high", summary.high()),
    ] {
        sub.insert(name, context.numeric(col, name, &format!("{p}.{name}"))?);
    }
    if let Some(mean) = summary.get_means() {
        sub.insert("mean", context.numeric(mean, "mean", &format!("{p}.mean"))?);
    }
    if let Some(notches) = summary.get_notches() {
        sub.insert(
            "notch_lower",
            context.numeric(notches.lower(), "notch_lower", &format!("{p}.notch_lower"))?,
        );
        sub.insert(
            "notch_upper",
            context.numeric(notches.upper(), "notch_upper", &format!("{p}.notch_upper"))?,
        );
    }
    if let Some(fences) = summary.get_fences() {
        sub.insert(
            "lower_fence",
            context.numeric(fences.lower(), "lower_fence", &format!("{p}.lower_fence"))?,
        );
        sub.insert(
            "upper_fence",
            context.numeric(fences.upper(), "upper_fence", &format!("{p}.upper_fence"))?,
        );
    }
    outer.insert(name, Value::InlineTable(sub));

    if let Some(obs) = summary.get_outliers() {
        capture_observations("outliers", obs, prefix, outer, context)?;
    }

    Ok(())
}

fn capture_boxplot_summary(
    summary: &crate::plots::BoxSummary,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut outer = InlineTable::new();
    capture_summary_columns(
        summary,
        context,
        &format!("{path}.input.summary"),
        "summary",
        &mut outer,
    )?;
    Ok(group_record("summary", outer))
}

fn parse_boxenplot_levels(
    expected_len: usize,
    lp_col: &crate::NumericValues,
    up_col: &crate::NumericValues,
    lower_col: &crate::NumericValues,
    upper_col: &crate::NumericValues,
    level_key_col: Option<&crate::CategoryValues>,
    context: &str,
) -> Result<Vec<crate::plots::LetterLevel>> {
    lp_col.check_probability_unit(&format!("{context}: lower_probability"))?;
    up_col.check_probability_unit(&format!("{context}: upper_probability"))?;

    if lp_col.len() != expected_len
        || up_col.len() != expected_len
        || lower_col.len() != expected_len
        || upper_col.len() != expected_len
    {
        return Err(crate::Error::Data(
            format!(
                "{context}: layer column lengths must match group count ({expected_len}): \
                 lower_probability={}, upper_probability={}, lower={}, upper={}",
                lp_col.len(),
                up_col.len(),
                lower_col.len(),
                upper_col.len()
            )
            .into(),
        ));
    }
    if let Some(lk) = level_key_col {
        if lk.len() != expected_len {
            return Err(crate::Error::Data(
                format!(
                    "{context}: level_key length ({}) differs from layer row count ({expected_len})",
                    lk.len()
                )
                .into(),
            ));
        }
    }

    let mut levels = Vec::new();
    crate::data::source::reserve_source(&mut levels, expected_len)?;
    for idx in 0..expected_len {
        if idx % 1024 == 0 {
            crate::operation::checkpoint()?;
        }
        let p_lo = lp_col.get(idx).flatten().ok_or_else(|| {
            crate::Error::Data(format!("{context}: missing lower_probability at row {idx}").into())
        })?;
        let p_hi = up_col.get(idx).flatten().ok_or_else(|| {
            crate::Error::Data(format!("{context}: missing upper_probability at row {idx}").into())
        })?;
        let lv = if let Some(raw_key) = level_key_col.and_then(|lk| lk.key_at(idx)) {
            crate::plots::LetterLevel::keyed(raw_key, p_lo, p_hi)?
        } else {
            crate::plots::LetterLevel::probabilities(p_lo, p_hi)?
        };
        levels.push(lv);
    }
    Ok(levels)
}

fn capture_boxenplot_levels(
    layers: &crate::plots::LetterValueLayers,
    prefix: &str,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    let is_default_prob_key = |lv: &crate::plots::LetterLevel| {
        lv.key()
            == &crate::data::RawKey::Tuple(vec![
                crate::data::RawKey::Float(lv.lower_probability()),
                crate::data::RawKey::Float(lv.upper_probability()),
            ])
    };
    let has_custom_keys = layers.levels().iter().any(|lv| !is_default_prob_key(lv));
    if has_custom_keys {
        let key_opts: Vec<Option<String>> = layers
            .levels()
            .iter()
            .map(|lv| {
                (!is_default_prob_key(lv)).then(|| crate::labels::format_raw_key_display(lv.key()))
            })
            .collect();
        let lk_cat = crate::CategoryValues::nullable("level_key", key_opts)?;
        fields.insert(
            "level_key",
            context.category(&lk_cat, "level_key", &format!("{prefix}.level_key"))?,
        );
    }
    let lp_col = crate::NumericValues::new(
        "lower_probability",
        layers
            .levels()
            .iter()
            .map(crate::plots::LetterLevel::lower_probability),
    );
    let up_col = crate::NumericValues::new(
        "upper_probability",
        layers
            .levels()
            .iter()
            .map(crate::plots::LetterLevel::upper_probability),
    );
    fields.insert(
        "lower_probability",
        context.numeric(
            &lp_col,
            "lower_probability",
            &format!("{prefix}.lower_probability"),
        )?,
    );
    fields.insert(
        "upper_probability",
        context.numeric(
            &up_col,
            "upper_probability",
            &format!("{prefix}.upper_probability"),
        )?,
    );
    fields.insert(
        "lower",
        context.numeric(layers.lower(), "lower", &format!("{prefix}.lower"))?,
    );
    fields.insert(
        "upper",
        context.numeric(layers.upper(), "upper", &format!("{prefix}.upper"))?,
    );
    Ok(())
}

fn read_boxenplot_summary(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    use BindingValueType::{Category, Numeric};
    let fields = grammar::record_fields(item, modes::BOXENPLOT_SUMMARY)?;

    let mut cg = Group::new(
        required(fields, "centers")?,
        &grammar::names(modes::BOXENPLOT_SUMMARY_CENTERS),
        format!("{path}.centers"),
        format!("{path}.centers.rows"),
        fallback,
        requirements,
    )?;
    let center_keys = ProfileKeyRefs::read(&mut cg)?;
    let median = cg.required("median", Numeric)?;

    let mut lg = Group::new(
        required(fields, "layers")?,
        &grammar::names(modes::BOXENPLOT_SUMMARY_LAYERS),
        format!("{path}.layers"),
        format!("{path}.layers.rows"),
        fallback,
        requirements,
    )?;
    let layer_keys = ProfileKeyRefs::read(&mut lg)?;
    let level_key = lg.optional("level_key", Category)?;
    let lower_prob = lg.required("lower_probability", Numeric)?;
    let upper_prob = lg.required("upper_probability", Numeric)?;
    let lower = lg.required("lower", Numeric)?;
    let upper = lg.required("upper", Numeric)?;

    let outliers_spec = ObservationRefs::read("outliers", fields, path, fallback, requirements)?;

    Ok(Box::new(move |resolver| {
        let c_keys = center_keys.resolve(resolver)?;
        let med_col = median.numeric(resolver)?;
        let l_keys = layer_keys.resolve(resolver)?;
        let lp_col = lower_prob.numeric(resolver)?;
        let up_col = upper_prob.numeric(resolver)?;
        let lower_col = lower.numeric(resolver)?;
        let upper_col = upper.numeric(resolver)?;
        let level_key_col = level_key
            .as_ref()
            .map(|r| r.category(resolver))
            .transpose()?;

        let levels = parse_boxenplot_levels(
            l_keys.len(),
            &lp_col,
            &up_col,
            &lower_col,
            &upper_col,
            level_key_col.as_ref(),
            "boxenplot summary recipe",
        )?;

        let mut summary = crate::plots::LetterValues::from_layers(
            c_keys, med_col, l_keys, levels, lower_col, upper_col,
        )?;
        if let Some(outliers) = &outliers_spec {
            let (keys, values, ids) = outliers.resolve(resolver)?;
            summary = summary.outliers_with_source_rows(keys, values, ids)?;
        }
        Ok(PlotInput::boxenplot_summary(summary))
    }))
}

fn read_boxenplot_flat(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildInput> {
    use BindingValueType::{Category, Numeric};
    let fields = grammar::record_fields(item, modes::BOXENPLOT_FLAT)?;

    let mut lg = Group::new(
        required(fields, "layers")?,
        &grammar::names(modes::BOXENPLOT_FLAT_LAYERS),
        format!("{path}.layers"),
        format!("{path}.layers.rows"),
        fallback,
        requirements,
    )?;
    let category_ref = position::Position::read(&mut lg, false)?;
    let level_key = lg.optional("level_key", Category)?;
    let lower_prob = lg.required("lower_probability", Numeric)?;
    let upper_prob = lg.required("upper_probability", Numeric)?;
    let lower = lg.required("lower", Numeric)?;
    let upper = lg.required("upper", Numeric)?;
    let median = lg.required("median", Numeric)?;

    let outliers_spec = ObservationRefs::read("outliers", fields, path, fallback, requirements)?;

    Ok(Box::new(move |resolver| {
        let cat_col = category_ref.resolve(resolver)?;
        let lp_col = lower_prob.numeric(resolver)?;
        let up_col = upper_prob.numeric(resolver)?;
        let lower_col = lower.numeric(resolver)?;
        let upper_col = upper.numeric(resolver)?;
        let med_col = median.numeric(resolver)?;
        let level_key_col = level_key
            .as_ref()
            .map(|r| r.category(resolver))
            .transpose()?;

        let expected_len = cat_col.len();
        if med_col.len() != expected_len {
            return Err(crate::Error::Data(
                format!(
                    "boxenplot flat recipe: median length ({}) differs from layer row count ({expected_len})",
                    med_col.len()
                )
                .into(),
            ));
        }
        let levels = parse_boxenplot_levels(
            expected_len,
            &lp_col,
            &up_col,
            &lower_col,
            &upper_col,
            level_key_col.as_ref(),
            "boxenplot flat recipe",
        )?;

        let mut summary =
            crate::plots::LetterValues::new(cat_col, levels, lower_col, upper_col, med_col)?;
        if let Some(outliers) = &outliers_spec {
            let (keys, values, ids) = outliers.resolve(resolver)?;
            summary = summary.outliers_with_source_rows(keys, values, ids)?;
        }
        Ok(PlotInput::boxenplot_summary(summary))
    }))
}

fn capture_boxenplot_summary(
    summary: &crate::plots::LetterValues,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let layers = summary.get_layers();
    if let Some(flat_median) = summary.flat_median() {
        let prefix = format!("{path}.input.flat");
        let mut outer = InlineTable::new();
        let mut lsub = InlineTable::new();
        let lp = format!("{prefix}.layers");
        let pos = crate::input::Positions::new(layers.groups().columns()[0].clone());
        position::capture(&pos, &lp, &mut lsub, context)?;
        capture_boxenplot_levels(layers, &lp, &mut lsub, context)?;
        lsub.insert(
            "median",
            context.numeric(flat_median, "median", &format!("{lp}.median"))?,
        );
        outer.insert("layers", Value::InlineTable(lsub));

        if let Some(obs) = summary.get_outliers() {
            capture_observations("outliers", obs, &prefix, &mut outer, context)?;
        }

        return Ok(group_record("flat", outer));
    }

    let prefix = format!("{path}.input.summary");
    let mut outer = InlineTable::new();

    let centers = summary.get_centers();
    let mut csub = InlineTable::new();
    let cp = format!("{prefix}.centers");
    capture_profile_keys(centers.groups(), &cp, &mut csub, context)?;
    csub.insert(
        "median",
        context.numeric(centers.median(), "median", &format!("{cp}.median"))?,
    );
    outer.insert("centers", Value::InlineTable(csub));

    let mut lsub = InlineTable::new();
    let lp = format!("{prefix}.layers");
    capture_profile_keys(layers.groups(), &lp, &mut lsub, context)?;
    capture_boxenplot_levels(layers, &lp, &mut lsub, context)?;
    outer.insert("layers", Value::InlineTable(lsub));

    if let Some(obs) = summary.get_outliers() {
        capture_observations("outliers", obs, &prefix, &mut outer, context)?;
    }

    Ok(group_record("summary", outer))
}

struct ProfileTables<'a, 'r> {
    fields: &'a dyn toml_edit::TableLike,
    path: &'a str,
    fallback: Option<&'a str>,
    requirements: &'r mut Vec<BindingRequirement>,
}

impl ProfileTables<'_, '_> {
    fn optional<T>(
        &mut self,
        name: &str,
        fields: &[grammar::Field],
        read: impl FnOnce(&mut Group<'_, '_>) -> Result<T>,
    ) -> Result<Option<(ProfileKeyRefs, T)>> {
        let Some(table) = self.fields.get(name) else {
            return Ok(None);
        };
        let path = format!("{}.{name}", self.path);
        let mut group = Group::new(
            table,
            &grammar::names(fields),
            &path,
            format!("{path}.rows"),
            self.fallback,
            self.requirements,
        )?;
        Ok(Some((ProfileKeyRefs::read(&mut group)?, read(&mut group)?)))
    }
}

fn read_density_profiles(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    is_ridgeline: bool,
) -> Result<BuildInput> {
    use BindingValueType::{Numeric, RecordId};
    let fields = grammar::record_fields(item, modes::VIOLIN_CURVES)?;
    let mut curves = Group::new(
        required(fields, "curves")?,
        &grammar::names(modes::VIOLIN_CURVE_NODES),
        format!("{path}.curves"),
        format!("{path}.curves.rows"),
        fallback,
        requirements,
    )?;
    let curve_keys = ProfileKeyRefs::read(&mut curves)?;
    let coordinate = curves.required("coordinate", Numeric)?;
    let density = curves.required("density", Numeric)?;

    let outliers = ObservationRefs::read("outliers", fields, path, fallback, requirements)?;
    if outliers.is_some() && !fields.contains_key("summaries") {
        return Err(invalid("profile outliers require summaries"));
    }
    let summaries_spec = fields
        .get("summaries")
        .map(|sub| {
            read_summary_columns(
                sub,
                &format!("{path}.summaries"),
                fallback,
                requirements,
                outliers,
            )
        })
        .transpose()?;
    let obs_spec = ObservationRefs::read("observations", fields, path, fallback, requirements)?;

    let mut aux = ProfileTables {
        fields,
        path,
        fallback,
        requirements,
    };
    let counts_spec = aux.optional("counts", modes::VIOLIN_CURVE_COUNTS, |g| {
        g.required("count", RecordId)
    })?;
    let means_spec = aux.optional("means", modes::VIOLIN_CURVE_MEANS, |g| {
        g.required("mean", Numeric)
    })?;
    let extrema_spec = aux.optional("extrema", modes::VIOLIN_CURVE_EXTREMA, |g| {
        Ok((g.required("low", Numeric)?, g.required("high", Numeric)?))
    })?;
    let quantiles_spec = aux.optional("quantiles", modes::VIOLIN_CURVE_QUANTILES, |g| {
        Ok((
            g.required("probability", Numeric)?,
            g.required("value", Numeric)?,
        ))
    })?;

    Ok(Box::new(move |resolver| {
        let keys = curve_keys.resolve(resolver)?;
        let coord = coordinate.numeric(resolver)?;
        let dens = density.numeric(resolver)?;
        let mut profiles = crate::plots::DensityProfiles::new(keys, coord, dens)?;

        if let Some(summary) = &summaries_spec {
            profiles = profiles.summaries(summary(resolver)?)?;
        }
        if let Some(obs) = &obs_spec {
            let (keys, values, ids) = obs.resolve(resolver)?;
            profiles = match ids {
                Some(rows) => profiles.observations_with_rows(keys, values, rows)?,
                None => profiles.observations(keys, values)?,
            };
        }
        if let Some((k, cnt)) = &counts_spec {
            let ck = k.resolve(resolver)?;
            let counts = resolver
                .integer(&cnt.reference)
                .map_err(|e| cnt.context(e))?;
            profiles = profiles.counts(ck, counts)?;
        }
        if let Some((k, mean)) = &means_spec {
            let mk = k.resolve(resolver)?;
            profiles = profiles.means(mk, mean.numeric(resolver)?)?;
        }
        if let Some((k, (lo, hi))) = &extrema_spec {
            let ek = k.resolve(resolver)?;
            profiles = profiles.extrema(ek, lo.numeric(resolver)?, hi.numeric(resolver)?)?;
        }
        if let Some((k, (prob, val))) = &quantiles_spec {
            let qk = k.resolve(resolver)?;
            profiles = profiles.quantiles(qk, prob.numeric(resolver)?, val.numeric(resolver)?)?;
        }

        if is_ridgeline {
            Ok(PlotInput::ridgeline_curves(profiles))
        } else {
            Ok(PlotInput::violin_curves(profiles))
        }
    }))
}

fn capture_density_profiles(
    profiles: &crate::plots::DensityProfiles,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let prefix = format!("{path}.input.curves");
    let mut outer = InlineTable::new();
    let mut numeric_table = |name: &str,
                             groups: &crate::data::GroupKeys,
                             domains: &[crate::data::DataDomainInfo],
                             columns: &[(&str, &crate::NumericValues)]|
     -> Result<()> {
        context.with_result_columns(!domains.is_empty(), |context| {
            let mut sub = InlineTable::new();
            let p = format!("{prefix}.{name}");
            capture_profile_keys(groups, &p, &mut sub, context)?;
            for &(field, values) in columns {
                sub.insert(
                    field,
                    context.numeric(values, field, &format!("{p}.{field}"))?,
                );
            }
            outer.insert(name, Value::InlineTable(sub));
            Ok(())
        })
    };
    numeric_table(
        "curves",
        profiles.groups(),
        profiles.domains(),
        &[
            ("coordinate", profiles.coordinate()),
            ("density", profiles.density()),
        ],
    )?;
    if let Some(means) = profiles.get_means() {
        numeric_table(
            "means",
            means.groups(),
            means.domains(),
            &[("mean", means.means())],
        )?;
    }
    if let Some(extrema) = profiles.get_extrema() {
        numeric_table(
            "extrema",
            extrema.groups(),
            extrema.domains(),
            &[("low", extrema.low()), ("high", extrema.high())],
        )?;
    }
    if let Some(quantiles) = profiles.get_quantiles() {
        numeric_table(
            "quantiles",
            quantiles.groups(),
            quantiles.domains(),
            &[
                ("probability", quantiles.probabilities()),
                ("value", quantiles.values()),
            ],
        )?;
    }
    if let Some(summary) = profiles.get_summaries() {
        context.with_result_columns(!summary.domains().is_empty(), |context| {
            capture_summary_columns(summary, context, &prefix, "summaries", &mut outer)
        })?;
    }
    if let Some(obs) = profiles.get_observations() {
        context.with_result_columns(!obs.domains().is_empty(), |context| {
            capture_observations("observations", obs, &prefix, &mut outer, context)
        })?;
    }
    if let Some(counts) = profiles.get_counts() {
        context.with_result_columns(!counts.domains().is_empty(), |context| {
            let mut sub = InlineTable::new();
            let p = format!("{prefix}.counts");
            capture_profile_keys(counts.groups(), &p, &mut sub, context)?;
            sub.insert(
                "count",
                context.integer(counts.counts(), "count", &format!("{p}.count"))?,
            );
            outer.insert("counts", Value::InlineTable(sub));
            Ok(())
        })?;
    }
    Ok(group_record("curves", outer))
}

fn set_input(
    kind: PlotKind,
    membership: crate::data::SetMembership,
    weights: Option<crate::NumericValues>,
) -> PlotInput {
    if kind == PlotKind::Euler {
        PlotInput::Euler {
            membership,
            weights,
            spec: crate::plots::euler::EulerSpec::default(),
        }
    } else {
        PlotInput::Upset {
            membership,
            weights,
            spec: crate::plots::upset::UpsetSpec::default(),
        }
    }
}
