//! Header literals are authored labels. Body values never use this codec.
use super::{
    field, grammar, invalid, portable_key, table, Codec, Encode, InlineTable, Item, RawKey, Result,
    Schema, Value,
};
use crate::{
    data::ExactInteger,
    plots::{CellValue, TimeOfDay},
};

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TableHeaderValue", |ctx| {
        grammar::any_of([
            ctx.reference::<String>(),
            ctx.reference::<bool>(),
            ctx.reference::<ExactInteger>(),
            ctx.reference::<f64>(),
            grammar::object([("missing", grammar::literal(true))], &["missing"]),
            grammar::object([("category", ctx.reference::<RawKey>())], &["category"]),
            grammar::object([("time_ns", ctx.reference::<usize>())], &["time_ns"]),
            grammar::object([("temporal", ctx.reference::<RawKey>())], &["temporal"]),
            grammar::object(
                [("float", grammar::choices(&["nan", "inf", "-inf"]))],
                &["float"],
            ),
            grammar::object(
                [
                    ("coefficient", ctx.reference::<ExactInteger>()),
                    ("scale", ctx.reference::<i32>()),
                ],
                &["coefficient", "scale"],
            ),
        ])
    })
}

pub(super) fn encode(value: &CellValue) -> Result<Value> {
    let mut fields = InlineTable::new();
    match value {
        CellValue::Missing => fields.insert("missing", true.into()),
        CellValue::Text(text) => return Ok(text.encode()),
        CellValue::Boolean(v) => return Ok(v.encode()),
        CellValue::Integer(v) => return Ok(v.encode()),
        CellValue::Float(v) if v.is_finite() => return Ok(v.encode()),
        CellValue::Float(v) => fields.insert(
            "float",
            if v.is_nan() {
                "nan"
            } else if v.is_sign_negative() {
                "-inf"
            } else {
                "inf"
            }
            .into(),
        ),
        CellValue::Category(key) => fields.insert("category", portable_key(key)?),
        CellValue::Date(v) => fields.insert("temporal", portable_key(&RawKey::Date(*v))?),
        CellValue::LocalTimestamp(v) => {
            fields.insert("temporal", portable_key(&RawKey::LocalTimestamp(*v))?)
        }
        CellValue::Instant(v) => {
            fields.insert("temporal", portable_key(&RawKey::Instant(v.clone()))?)
        }
        CellValue::Duration(v) => fields.insert("temporal", portable_key(&RawKey::Duration(*v))?),
        CellValue::Time(v) => {
            fields.insert("time_ns", ExactInteger::from(v.nanoseconds()).encode())
        }
        CellValue::Decimal { coefficient, scale } => {
            fields.insert("scale", scale.encode());
            fields.insert("coefficient", coefficient.encode())
        }
    };
    Ok(fields.into())
}

pub(super) fn read(item: &Item) -> Result<CellValue> {
    if let Some(v) = item.as_str() {
        return Ok(v.into());
    }
    if let Some(v) = item.as_bool() {
        return Ok(v.into());
    }
    if item.is_integer() || item.get("integer").is_some() {
        return ExactInteger::decode(item, None).map(CellValue::from);
    }
    if item.is_float() {
        return f64::decode(item, None).map(CellValue::from);
    }
    if item.get("coefficient").is_some() {
        let fields = table(item, &["coefficient", "scale"])?;
        return Ok(CellValue::decimal(
            field::<ExactInteger>(fields, "coefficient", None)?,
            field(fields, "scale", None)?,
        ));
    }
    let fields = table(
        item,
        &["missing", "float", "category", "temporal", "time_ns"],
    )?;
    if fields.len() != 1 {
        return Err(invalid("expected one header value"));
    }
    let (kind, item) = fields.iter().next().expect("one value");
    Ok(match kind {
        "missing" if item.as_bool() == Some(true) => CellValue::Missing,
        "float" => CellValue::Float(match item.as_str() {
            Some("nan") => f64::NAN,
            Some("inf") => f64::INFINITY,
            Some("-inf") => f64::NEG_INFINITY,
            _ => return Err(invalid("invalid header float")),
        }),
        "category" => CellValue::Category(RawKey::decode(item, None)?),
        "temporal" => match RawKey::decode(item, None)? {
            RawKey::Date(v) => v.into(),
            RawKey::Instant(v) => v.into(),
            RawKey::LocalTimestamp(v) => v.into(),
            RawKey::Duration(v) => v.into(),
            _ => return Err(invalid("expected temporal header value")),
        },
        "time_ns" => TimeOfDay::from_nanos(
            item.as_integer()
                .and_then(|v| u64::try_from(v).ok())
                .ok_or_else(|| invalid("expected time in nanoseconds"))?,
        )?
        .into(),
        _ => return Err(invalid("invalid header value")),
    })
}
