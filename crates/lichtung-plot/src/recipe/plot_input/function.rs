//! Portable recipe codec and JSON Schema for univariate function lines and
//! 2D parametric curves (`§19`). Arbitrary closures are rejected explicitly
//! naming the offending `function` field.

use serde_json::{json, Value as Json};
use toml_edit::{InlineTable, Item, Value};

use crate::input::{LineFunctionInput, LinePathFunctionInput, PlotInput};
use crate::recipe::{
    codec::{field, invalid, table_checked, Codec},
    schema::{self as grammar, Example, Field, Schema},
    units::{decode_unit, encode_unit, unit_schema},
};
use crate::spec::PlotKind;
use crate::stats::curve::{
    CurveSamplingRepr, FunctionRepr, ParametricFunctionRepr, DEFAULT_ADAPTIVE_INITIAL_SEGMENTS,
    DEFAULT_ADAPTIVE_MAX_DEPTH, DEFAULT_ADAPTIVE_MAX_EVALS, DEFAULT_CURVE_SAMPLES,
};
use crate::stats::{CurveDomain, CurveSampling, Function, ParametricFunction, TrigParameters};
use crate::Result;

use super::{group_record, BindingRequirement, BuildInput, Capture, Group, Numeric};

fn encode_f64_slice(values: &[f64]) -> Value {
    let mut array = toml_edit::Array::new();
    for &v in values {
        array.push(v);
    }
    array.into()
}

fn decode_f64_vec(item: &Item, label: &str) -> Result<Vec<f64>> {
    let mut out = Vec::new();
    for entry in crate::recipe::codec::array_items(item)? {
        let v = f64::decode(entry, None)?;
        if !v.is_finite() {
            return Err(invalid(format!("{label} must contain finite numbers")));
        }
        crate::data::source::reserve_source(&mut out, 1)?;
        out.push(v);
    }
    Ok(out)
}

fn decode_f64_pair(item: &Item, label: &str) -> Result<[f64; 2]> {
    let vec = decode_f64_vec(item, label)?;
    let [a, b] = vec.as_slice() else {
        return Err(invalid(format!("{label} must be a 2-element numeric pair")));
    };
    Ok([*a, *b])
}

fn decode_scalar_or_pair(item: &Item, label: &str) -> Result<[f64; 2]> {
    if item.as_array().is_some() {
        decode_f64_pair(item, label)
    } else {
        let v = f64::decode(item, None)?;
        Ok([v, v])
    }
}

fn encode_scalar_or_pair(pair: [f64; 2]) -> Value {
    if pair[0].to_bits() == pair[1].to_bits() {
        Value::from(pair[0])
    } else {
        encode_f64_slice(&pair)
    }
}

fn scalar_or_pair_schema(_: &mut Schema) -> Json {
    grammar::any_of([
        json!({"type": "number", "minimum": 0.0}),
        grammar::pair(json!({"type": "number", "minimum": 0.0})),
    ])
}

pub(super) fn function_schema(ctx: &mut Schema) -> Json {
    ctx.named("PortableFunction", |ctx| {
        let polynomial = grammar::object(
            [
                ("kind", grammar::literal("polynomial")),
                (
                    "coefficients",
                    grammar::with(
                        grammar::array(ctx.reference::<f64>()),
                        json!({"minItems": 1}),
                    ),
                ),
            ],
            &["kind", "coefficients"],
        );
        let bspline = grammar::object(
            [
                ("kind", grammar::literal("bspline")),
                (
                    "knots",
                    grammar::with(
                        grammar::array(ctx.reference::<f64>()),
                        json!({"minItems": 2}),
                    ),
                ),
                (
                    "coefficients",
                    grammar::with(
                        grammar::array(ctx.reference::<f64>()),
                        json!({"minItems": 1}),
                    ),
                ),
                ("degree", json!({"type": "integer", "minimum": 0})),
            ],
            &["kind", "knots", "coefficients", "degree"],
        );
        let mut trig = |name: &'static str| {
            grammar::object(
                [
                    ("kind", grammar::literal(name)),
                    ("amplitude", ctx.reference::<f64>()),
                    ("frequency", ctx.reference::<f64>()),
                    ("phase", ctx.reference::<f64>()),
                    ("offset", ctx.reference::<f64>()),
                ],
                &["kind"],
            )
        };
        grammar::one_of([polynomial, bspline, trig("sin"), trig("cos")])
    })
}

pub(super) fn sampling_schema(ctx: &mut Schema) -> Json {
    ctx.named("CurveSampling", |ctx| {
        let fixed = grammar::object(
            [
                ("mode", grammar::literal("fixed")),
                ("samples", json!({"type": "integer", "minimum": 2, "maximum": crate::stats::curve::MAX_CURVE_SAMPLES})),
                ("max_evals", json!({"type": "integer", "minimum": 0})),
            ],
            &["mode"],
        );
        let adaptive = grammar::object(
            [
                ("mode", grammar::literal("adaptive")),
                ("atol", scalar_or_pair_schema(ctx)),
                ("rtol", json!({"type": "number", "minimum": 0.0})),
                ("initial_segments", json!({"type": "integer", "minimum": 1, "maximum": crate::stats::curve::MAX_CURVE_SAMPLES})),
                ("max_depth", json!({"type": "integer", "minimum": 0})),
                ("max_evals", json!({"type": "integer", "minimum": 0})),
                ("second_derivative_bound", scalar_or_pair_schema(ctx)),
            ],
            &["mode"],
        );
        grammar::one_of([fixed, adaptive])
    })
}

pub(super) fn line_domain_schema(ctx: &mut Schema) -> Json {
    grammar::any_of([
        grammar::pair(ctx.reference::<f64>()),
        grammar::literal("host_axis"),
    ])
}

pub(super) fn parameter_interval_schema(ctx: &mut Schema) -> Json {
    grammar::pair(ctx.reference::<f64>())
}

pub(super) const LINE_FUNCTION_FIELDS: &[Field] = &[
    grammar::custom("function", true, function_schema).example(Example::Literal(
        r#"{ kind = "polynomial", coefficients = [0.0, 0.0, 1.0] }"#,
    )),
    grammar::custom("domain", false, line_domain_schema),
    grammar::custom("domain_unit", false, unit_schema),
    grammar::custom(
        "nodes",
        false,
        crate::recipe::resolve::DataReference::vector_schema,
    ),
    grammar::custom("sampling", false, sampling_schema)
        .example(Example::Literal(r#"{ mode = "fixed", samples = 101 }"#)),
];

pub(super) const LINE_PATH_FUNCTION_FIELDS: &[Field] = &[
    grammar::custom("x", true, function_schema).example(Example::Literal(r#"{ kind = "cos" }"#)),
    grammar::custom("y", true, function_schema).example(Example::Literal(r#"{ kind = "sin" }"#)),
    grammar::custom("parameter", false, parameter_interval_schema),
    grammar::custom("parameter_unit", false, unit_schema),
    grammar::custom(
        "nodes",
        false,
        crate::recipe::resolve::DataReference::vector_schema,
    ),
    grammar::optional::<bool>("periodic"),
    grammar::custom("sampling", false, sampling_schema)
        .example(Example::Literal(r#"{ mode = "fixed", samples = 101 }"#)),
];

fn encode_function(function: &Function, field_path: &str) -> Result<Value> {
    let mut table = InlineTable::new();
    match function.repr() {
        FunctionRepr::Polynomial { coefficients } => {
            table.insert("kind", Value::from("polynomial"));
            table.insert("coefficients", encode_f64_slice(coefficients));
        }
        FunctionRepr::BSpline {
            knots,
            coefficients,
            degree,
        } => {
            table.insert("kind", Value::from("bspline"));
            table.insert("knots", encode_f64_slice(knots));
            table.insert("coefficients", encode_f64_slice(coefficients));
            let deg = i64::try_from(*degree)
                .map_err(|_| invalid("B-spline degree exceeds TOML integer range"))?;
            table.insert("degree", Value::from(deg));
        }
        FunctionRepr::Sin(p) => {
            table.insert("kind", Value::from("sin"));
            encode_trig_fields(&mut table, *p);
        }
        FunctionRepr::Cos(p) => {
            table.insert("kind", Value::from("cos"));
            encode_trig_fields(&mut table, *p);
        }
        FunctionRepr::Custom(_) => {
            return Err(invalid(format!(
                "{field_path}: arbitrary function closures cannot be exported to a portable recipe; use a native Function (such as Function::polynomial) or supply sampled coordinates"
            )));
        }
    }
    Ok(table.into())
}

fn encode_trig_fields(table: &mut InlineTable, p: TrigParameters) {
    if p.amplitude.to_bits() != 1.0_f64.to_bits() {
        table.insert("amplitude", Value::from(p.amplitude));
    }
    if p.frequency.to_bits() != 1.0_f64.to_bits() {
        table.insert("frequency", Value::from(p.frequency));
    }
    if p.phase != 0.0 {
        table.insert("phase", Value::from(p.phase));
    }
    if p.offset != 0.0 {
        table.insert("offset", Value::from(p.offset));
    }
}

fn decode_function(item: &Item) -> Result<Function> {
    let kind_item = item
        .as_table_like()
        .and_then(|t| t.get("kind"))
        .ok_or_else(|| invalid("function declaration requires kind"))?;
    let kind = String::decode(kind_item, None)?;
    match kind.as_str() {
        "polynomial" => {
            let table = table_checked(item, |k| matches!(k, "kind" | "coefficients"))?;
            let coeffs_item = table
                .get("coefficients")
                .ok_or_else(|| invalid("polynomial function requires coefficients"))?;
            let coeffs = decode_f64_vec(coeffs_item, "polynomial coefficients")?;
            Function::polynomial(coeffs)
        }
        "bspline" => {
            let table = table_checked(item, |k| {
                matches!(k, "kind" | "knots" | "coefficients" | "degree")
            })?;
            let knots = decode_f64_vec(
                table
                    .get("knots")
                    .ok_or_else(|| invalid("bspline function requires knots"))?,
                "bspline knots",
            )?;
            let coeffs = decode_f64_vec(
                table
                    .get("coefficients")
                    .ok_or_else(|| invalid("bspline function requires coefficients"))?,
                "bspline coefficients",
            )?;
            let degree = usize::decode(
                table
                    .get("degree")
                    .ok_or_else(|| invalid("bspline function requires degree"))?,
                None,
            )?;
            Function::bspline(knots, coeffs, degree)
        }
        "sin" | "cos" => {
            let table = table_checked(item, |k| {
                matches!(k, "kind" | "amplitude" | "frequency" | "phase" | "offset")
            })?;
            let amplitude: f64 = field(table, "amplitude", Some(1.0))?;
            let frequency: f64 = field(table, "frequency", Some(1.0))?;
            let phase: f64 = field(table, "phase", Some(0.0))?;
            let offset: f64 = field(table, "offset", Some(0.0))?;
            if kind == "sin" {
                Function::sine(amplitude, frequency, phase, offset)
            } else {
                Function::cosine(amplitude, frequency, phase, offset)
            }
        }
        other => Err(invalid(format!("unknown portable function kind {other:?}"))),
    }
}

fn encode_sampling(sampling: &CurveSampling) -> Result<Value> {
    let mut table = InlineTable::new();
    match &sampling.0 {
        CurveSamplingRepr::Fixed { samples, max_evals } => {
            table.insert("mode", Value::from("fixed"));
            let samples = i64::try_from(*samples)
                .map_err(|_| invalid("sampling samples exceeds TOML integer range"))?;
            table.insert("samples", Value::from(samples));
            if let Some(limit) = max_evals {
                let limit = i64::try_from(*limit)
                    .map_err(|_| invalid("sampling max_evals exceeds TOML integer range"))?;
                table.insert("max_evals", Value::from(limit));
            }
        }
        CurveSamplingRepr::Adaptive {
            atol,
            rtol,
            initial_segments,
            max_depth,
            max_evals,
            second_derivative_bound,
        } => {
            table.insert("mode", Value::from("adaptive"));
            table.insert("atol", encode_scalar_or_pair(*atol));
            table.insert("rtol", Value::from(*rtol));
            table.insert(
                "initial_segments",
                Value::from(
                    i64::try_from(*initial_segments)
                        .map_err(|_| invalid("initial_segments exceeds TOML integer range"))?,
                ),
            );
            table.insert(
                "max_depth",
                Value::from(
                    i64::try_from(*max_depth)
                        .map_err(|_| invalid("max_depth exceeds TOML integer range"))?,
                ),
            );
            table.insert(
                "max_evals",
                Value::from(
                    i64::try_from(*max_evals)
                        .map_err(|_| invalid("max_evals exceeds TOML integer range"))?,
                ),
            );
            if let Some(bound) = second_derivative_bound {
                table.insert("second_derivative_bound", encode_scalar_or_pair(*bound));
            }
        }
    }
    Ok(table.into())
}

fn decode_sampling(item: &Item) -> Result<CurveSampling> {
    let mode_item = item
        .as_table_like()
        .and_then(|t| t.get("mode"))
        .ok_or_else(|| invalid("curve sampling requires mode"))?;
    let mode = String::decode(mode_item, None)?;
    match mode.as_str() {
        "fixed" => {
            let table = table_checked(item, |k| matches!(k, "mode" | "samples" | "max_evals"))?;
            let samples: usize = field(table, "samples", Some(DEFAULT_CURVE_SAMPLES))?;
            let mut sampling = CurveSampling::fixed(samples)?;
            if let Some(limit) = table.get("max_evals") {
                sampling = sampling.max_evals(usize::decode(limit, None)?);
            }
            Ok(sampling)
        }
        "adaptive" => {
            let table = table_checked(item, |k| {
                matches!(
                    k,
                    "mode"
                        | "atol"
                        | "rtol"
                        | "initial_segments"
                        | "max_depth"
                        | "max_evals"
                        | "second_derivative_bound"
                )
            })?;
            let atol = match table.get("atol") {
                Some(entry) => decode_scalar_or_pair(entry, "sampling atol")?,
                None => [1e-4, 1e-4],
            };
            let rtol: f64 = field(table, "rtol", Some(1e-4))?;
            let initial_segments: usize = field(
                table,
                "initial_segments",
                Some(DEFAULT_ADAPTIVE_INITIAL_SEGMENTS),
            )?;
            let max_depth: usize = field(table, "max_depth", Some(DEFAULT_ADAPTIVE_MAX_DEPTH))?;
            let max_evals: usize = field(table, "max_evals", Some(DEFAULT_ADAPTIVE_MAX_EVALS))?;
            let mut sampling = CurveSampling::adaptive(atol[0], rtol)?
                .atol_components(atol[0], atol[1])?
                .initial_segments(initial_segments)?
                .max_depth(max_depth)?
                .max_evals(max_evals);
            if let Some(bound_item) = table.get("second_derivative_bound") {
                let bound = decode_scalar_or_pair(bound_item, "second_derivative_bound")?;
                sampling = sampling.second_derivative_bounds(bound[0], bound[1])?;
            }
            Ok(sampling)
        }
        other => Err(invalid(format!("unknown curve sampling mode {other:?}"))),
    }
}

/// Portable coefficients refer to the captured parameter unit. A replacement
/// column may choose a compatible representation without changing the function.
fn bound_domain(
    reference: &BindingRequirement,
    resolver: &mut crate::recipe::resolve::Resolver<'_>,
) -> Result<CurveDomain> {
    let mut values = reference.numeric(resolver)?;
    if let (Some(original), Some(actual)) = (reference.observed_unit(), values.get_unit()) {
        if !original.same_representation(actual) {
            values = values.converted(original.clone())?;
        }
    }
    Ok(CurveDomain::nodes(values))
}

pub(super) fn domain_schema(shape: Json, kind: PlotKind) -> Json {
    let (interval, unit) = if kind == PlotKind::Line {
        ("domain", "domain_unit")
    } else {
        ("parameter", "parameter_unit")
    };
    grammar::with(
        grammar::with(shape, grammar::exclusive(&[interval, "nodes"])),
        json!({
            "dependentRequired":{(unit): [interval], "binding":["nodes"]},
            "if":{"required":[unit]},
            "then":{"properties":{(interval):{"type":"array"}}}
        }),
    )
}

pub(super) fn read_line(
    item: &Item,
    allowed: &[&str],
    prefix: &str,
    domain_name: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    axes: [&crate::layout::AuthoredAxisSpec; 2],
) -> Result<BuildInput> {
    let mut group = Group::new(item, allowed, prefix, domain_name, fallback, requirements)?
        .input_axes(PlotKind::Line, axes);
    let function_item = group
        .fields
        .get("function")
        .ok_or_else(|| invalid(format!("{prefix}.function is required")))?;
    let function = decode_function(function_item)?;
    let has_domain = group.fields.contains_key("domain");
    let nodes = group.optional("nodes", Numeric)?;
    if nodes.is_none() && (!has_domain || group.fields.contains_key("binding")) {
        return Err(invalid(format!(
            "{prefix}: supply nodes with a binding, or an independent domain"
        )));
    }
    if has_domain && nodes.is_some() {
        return Err(invalid(format!(
            "{prefix}: domain and nodes are mutually exclusive"
        )));
    }
    let domain_unit = group
        .fields
        .get("domain_unit")
        .map(decode_unit)
        .transpose()?;
    let static_domain = if let Some(domain_item) = group.fields.get("domain") {
        if domain_item.as_str() == Some("host_axis") {
            if domain_unit.is_some() {
                return Err(invalid(format!(
                    "{prefix}: domain_unit cannot be combined with domain=\"host_axis\""
                )));
            }
            Some(CurveDomain::HostAxis)
        } else {
            let [start, end] = decode_f64_pair(domain_item, "line function domain")?;
            let mut domain = CurveDomain::interval(start, end)?;
            if let Some(unit) = domain_unit {
                domain = domain.with_unit(unit)?;
            }
            Some(domain)
        }
    } else {
        if domain_unit.is_some() {
            return Err(invalid(format!(
                "{prefix}: domain_unit applies only to interval domain, not bound nodes"
            )));
        }
        None
    };
    let sampling = match group.fields.get("sampling") {
        Some(item) => decode_sampling(item)?,
        None => CurveSampling::default(),
    };
    Ok(Box::new(move |resolver| {
        let domain = match (&static_domain, &nodes) {
            (Some(domain), None) => domain.clone(),
            (None, Some(nodes_ref)) => bound_domain(nodes_ref, resolver)?,
            _ => unreachable!("validated exclusive domain/nodes"),
        };
        Ok(PlotInput::LineFunction(Box::new(LineFunctionInput {
            function: function.clone(),
            domain,
            sampling: sampling.clone(),
        })))
    }))
}

pub(super) fn read_line_path(
    item: &Item,
    allowed: &[&str],
    prefix: &str,
    domain_name: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
    axes: [&crate::layout::AuthoredAxisSpec; 2],
) -> Result<BuildInput> {
    let mut group = Group::new(item, allowed, prefix, domain_name, fallback, requirements)?
        .input_axes(PlotKind::LinePath, axes);
    let x_fn = decode_function(
        group
            .fields
            .get("x")
            .ok_or_else(|| invalid(format!("{prefix}.x is required")))?,
    )?;
    let y_fn = decode_function(
        group
            .fields
            .get("y")
            .ok_or_else(|| invalid(format!("{prefix}.y is required")))?,
    )?;
    let function = ParametricFunction::components(x_fn, y_fn);
    let has_parameter = group.fields.contains_key("parameter");
    let nodes = group.optional("nodes", Numeric)?;
    if has_parameter && nodes.is_some() {
        return Err(invalid(format!(
            "{prefix}: parameter and nodes are mutually exclusive"
        )));
    }
    if nodes.is_none() && (!has_parameter || group.fields.contains_key("binding")) {
        return Err(invalid(format!(
            "{prefix}: supply nodes with a binding, or an independent parameter interval"
        )));
    }
    let periodic: bool = field(group.fields, "periodic", Some(false))?;
    let param_unit = group
        .fields
        .get("parameter_unit")
        .map(decode_unit)
        .transpose()?;
    let static_domain = if let Some(param_item) = group.fields.get("parameter") {
        let [start, end] = decode_f64_pair(param_item, "line_path parameter interval")?;
        let mut domain = CurveDomain::interval(start, end)?.periodic(periodic);
        if let Some(unit) = param_unit {
            domain = domain.with_unit(unit)?;
        }
        Some(domain)
    } else {
        if param_unit.is_some() {
            return Err(invalid(format!(
                "{prefix}: parameter_unit applies only to interval parameter, not bound nodes"
            )));
        }
        None
    };
    let sampling = match group.fields.get("sampling") {
        Some(item) => decode_sampling(item)?,
        None => CurveSampling::default(),
    };
    Ok(Box::new(move |resolver| {
        let domain = match (&static_domain, &nodes) {
            (Some(domain), None) => domain.clone(),
            (None, Some(nodes_ref)) => bound_domain(nodes_ref, resolver)?.periodic(periodic),
            _ => unreachable!("validated exclusive parameter/nodes"),
        };
        Ok(PlotInput::LinePathFunction(Box::new(
            LinePathFunctionInput {
                function: function.clone(),
                domain,
                sampling: sampling.clone(),
            },
        )))
    }))
}

pub(super) fn capture_line(
    input: &LineFunctionInput,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let prefix = format!("{path}.input.function");
    let mut fields = InlineTable::new();
    fields.insert(
        "function",
        encode_function(&input.function, &format!("{prefix}.function"))?,
    );
    match &input.domain {
        CurveDomain::Interval {
            start, end, unit, ..
        } => {
            let (start, end) = (
                if start.is_finite() {
                    *start
                } else {
                    return Err(invalid(format!("{prefix}.domain must be finite")));
                },
                if end.is_finite() {
                    *end
                } else {
                    return Err(invalid(format!("{prefix}.domain must be finite")));
                },
            );
            fields.insert("domain", encode_f64_slice(&[start, end]));
            if let Some(unit) = unit {
                fields.insert("domain_unit", encode_unit(unit)?);
            }
        }
        CurveDomain::Nodes { values, .. } => {
            fields.insert(
                "nodes",
                context.numeric(values, "nodes", &format!("{prefix}.nodes"))?,
            );
        }
        CurveDomain::HostAxis => {
            fields.insert("domain", Value::from("host_axis"));
        }
    }
    if input.sampling != CurveSampling::default() {
        fields.insert("sampling", encode_sampling(&input.sampling)?);
    }
    Ok(group_record("function", fields))
}

pub(super) fn capture_line_path(
    input: &LinePathFunctionInput,
    context: &mut Capture,
    path: &str,
) -> Result<Value> {
    let prefix = format!("{path}.input.function");
    let mut fields = InlineTable::new();
    match input.function.repr() {
        ParametricFunctionRepr::Components { x, y } => {
            fields.insert("x", encode_function(x, &format!("{prefix}.x"))?);
            fields.insert("y", encode_function(y, &format!("{prefix}.y"))?);
        }
        ParametricFunctionRepr::Custom(_) => {
            return Err(invalid(format!(
                "{prefix}.function: arbitrary parametric function closures cannot be exported to a portable recipe; compose portable Function components or supply sampled coordinates"
            )));
        }
    }
    match &input.domain {
        CurveDomain::Interval {
            start,
            end,
            periodic,
            unit,
        } => {
            if !start.is_finite() || !end.is_finite() {
                return Err(invalid(format!("{prefix}.parameter must be finite")));
            }
            fields.insert("parameter", encode_f64_slice(&[*start, *end]));
            if let Some(unit) = unit {
                fields.insert("parameter_unit", encode_unit(unit)?);
            }
            if *periodic {
                fields.insert("periodic", Value::from(true));
            }
        }
        CurveDomain::Nodes { values, periodic } => {
            fields.insert(
                "nodes",
                context.numeric(values, "nodes", &format!("{prefix}.nodes"))?,
            );
            if *periodic {
                fields.insert("periodic", Value::from(true));
            }
        }
        CurveDomain::HostAxis => {
            return Err(invalid(format!(
                "{prefix}.parameter: parametric curves do not support HostAxis"
            )));
        }
    }
    if input.sampling != CurveSampling::default() {
        fields.insert("sampling", encode_sampling(&input.sampling)?);
    }
    Ok(group_record("function", fields))
}
