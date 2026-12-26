//! Authored boundaries are literal keyed scientific data. Generated
//! shapes belong to results and are never substituted during capture.
use super::{
    array_items, field, grammar, invalid, Codec, Encode, InlineTable, Item, Result, Schema, Value,
};
use crate::{
    data::{ExactInteger, NdArray, RawKey, RawKeyValues},
    elements::{Geometry2D, MultiPolygon, Polygon},
    plots::euler::EulerSpec,
    recipe::codec::table,
    style::FillRule,
    NumericValues,
};
use serde_json::json;
use toml_edit::TableLike;

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let keys = ctx.reference::<Vec<RawKey>>();
    let unit = grammar::primitive("string");
    let pair = json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2});
    let pairs = grammar::array(pair);
    let rule = grammar::choices(&["evenodd", "nonzero"]);
    let face = grammar::object(
        [
            ("exterior", pairs.clone()),
            ("holes", grammar::array(pairs.clone())),
            ("fill_rule", rule.clone()),
        ],
        &["exterior"],
    );
    let multi = grammar::object(
        [("faces", grammar::array(face)), ("fill_rule", rule)],
        &["faces"],
    );
    let polygons = grammar::object(
        [
            ("kind", json!({"const":"keyed_polygons"})),
            ("keys", keys.clone()),
            ("unit", unit.clone()),
            ("polygons", grammar::array(multi)),
        ],
        &["kind", "keys", "polygons"],
    );
    let ellipses = grammar::object(
        [
            ("kind", json!({"const":"keyed_ellipses"})),
            ("keys", keys),
            ("unit", unit),
            ("centers", pairs.clone()),
            ("semi_axes", pairs),
            ("rotation_deg", ctx.reference::<Vec<f64>>()),
        ],
        &["kind", "keys", "centers", "semi_axes", "rotation_deg"],
    );
    json!({"oneOf":[ellipses,polygons]})
}
fn pairs(rows: Vec<Vec<f64>>) -> Result<Vec<(f64, f64)>> {
    rows.into_iter()
        .map(|v| match v.as_slice() {
            [x, y] => Ok((*x, *y)),
            _ => Err(invalid("expected x,y pair")),
        })
        .collect()
}
fn matrix(fields: &dyn TableLike, name: &str) -> Result<NdArray<f64, 2>> {
    let rows = pairs(field(fields, name, None)?)?;
    NdArray::new(
        [rows.len(), 2],
        rows.into_iter().flat_map(|(x, y)| [x, y]).collect(),
    )
}
fn rule(t: &dyn TableLike) -> Result<FillRule> {
    FillRule::parse_str(&field::<String>(t, "fill_rule", Some("evenodd".into()))?)
}
fn multi(item: &Item) -> Result<MultiPolygon> {
    let t = table(item, &["faces", "fill_rule"])?;
    let mut faces = Vec::new();
    for item in array_items(t.get("faces").ok_or_else(|| invalid("missing faces"))?)? {
        crate::operation::check()?;
        let f = table(item, &["exterior", "holes", "fill_rule"])?;
        let mut p = Polygon::new(pairs(field(f, "exterior", None)?)?)?.fill_rule(rule(f)?);
        let holes: Vec<Vec<Vec<f64>>> = field(f, "holes", Some(vec![]))?;
        for hole in holes {
            p = p.hole(pairs(hole)?)?;
        }
        faces.push(p);
    }
    Ok(MultiPolygon::new(faces).fill_rule(rule(t)?))
}
fn read_geometry(item: &Item) -> Result<Geometry2D> {
    let kind = item
        .get("kind")
        .and_then(Item::as_str)
        .ok_or_else(|| invalid("missing boundaries.kind"))?;
    let fields = match kind {
        "keyed_ellipses" => table(
            item,
            &[
                "kind",
                "keys",
                "unit",
                "centers",
                "semi_axes",
                "rotation_deg",
            ],
        )?,
        "keyed_polygons" => table(item, &["kind", "keys", "unit", "polygons"])?,
        _ => return Err(invalid("Euler requires keyed_ellipses or keyed_polygons")),
    };
    let keys = RawKeyValues::new("keys", field::<Vec<RawKey>>(fields, "keys", None)?)?;
    let g = if kind == "keyed_ellipses" {
        Geometry2D::keyed_ellipses(
            keys,
            matrix(fields, "centers")?,
            matrix(fields, "semi_axes")?,
            NumericValues::new(
                "rotation_deg",
                field::<Vec<f64>>(fields, "rotation_deg", None)?,
            ),
        )?
    } else {
        let entries = array_items(
            fields
                .get("polygons")
                .ok_or_else(|| invalid("missing polygons"))?,
        )?;
        Geometry2D::keyed_polygons(keys, entries.map(multi).collect::<Result<Vec<_>>>()?)?
    };
    if let Some(u) = fields.get("unit") {
        g.unit(String::decode(u, None)?)
    } else {
        Ok(g)
    }
}
pub(super) fn read(f: &dyn TableLike) -> Result<EulerSpec> {
    let d = EulerSpec::default();
    let seed = field(f, "seed", Some(ExactInteger::from(0_u64)))?
        .to_bigint()
        .try_into()
        .map_err(|_| invalid("seed outside unsigned 64-bit range"))?;
    let s = EulerSpec {
        mode: field(f, "mode", Some(d.mode))?,
        shape: field(f, "shape", Some(d.shape))?,
        seed,
        max_iterations: field(f, "max_iterations", Some(d.max_iterations))?,
        area_tolerance: field(f, "area_tolerance", Some(d.area_tolerance))?,
        region_labels: field(f, "region_labels", Some(d.region_labels))?,
        allow_approximate: field(f, "allow_approximate", Some(false))?,
        missing: field(f, "missing", Some(d.missing))?,
        boundaries: f.get("boundaries").map(read_geometry).transpose()?,
    };
    if s.max_iterations == 0 || s.area_tolerance <= 0. || !s.area_tolerance.is_finite() {
        return Err(invalid(
            "Euler requires positive max_iterations and finite positive area_tolerance",
        ));
    }
    Ok(s)
}
fn encode_rule(r: FillRule) -> Value {
    Value::from(r.as_str())
}
fn ring(v: &[(f64, f64)]) -> Value {
    Value::Array(v.iter().map(|&(x, y)| vec![x, y].encode()).collect())
}
fn encode_polygon(p: &MultiPolygon) -> Value {
    let mut group = InlineTable::new();
    group.insert("fill_rule", encode_rule(p.get_fill_rule()));
    group.insert(
        "faces",
        Value::Array(
            p.polygons()
                .iter()
                .map(|face| {
                    let mut t = InlineTable::new();
                    t.insert("fill_rule", encode_rule(face.get_fill_rule()));
                    t.insert("exterior", ring(face.exterior()));
                    t.insert(
                        "holes",
                        Value::Array(face.hole_rings().iter().map(|r| ring(r)).collect()),
                    );
                    Value::InlineTable(t)
                })
                .collect(),
        ),
    );
    Value::InlineTable(group)
}
pub(super) fn capture(fields: &mut InlineTable, s: &EulerSpec) -> Result<()> {
    fields.insert("mode", s.mode.encode());
    fields.insert("shape", s.shape.encode());
    fields.insert("seed", ExactInteger::from(s.seed).encode());
    fields.insert("max_iterations", s.max_iterations.encode());
    fields.insert("area_tolerance", s.area_tolerance.encode());
    fields.insert("region_labels", s.region_labels.encode());
    fields.insert("allow_approximate", s.allow_approximate.encode());
    fields.insert("missing", s.missing.encode());
    if let Some(g) = &s.boundaries {
        let mut t = InlineTable::new();
        t.insert(
            "keys",
            Value::Array(
                crate::plots::euler::keys(g)?
                    .iter()
                    .flatten()
                    .map(Encode::encode)
                    .collect(),
            ),
        );
        if let Some(u) = g.get_unit() {
            t.insert("unit", Value::from(u.expression()));
        }
        if let Some(e) = g.get_keyed_ellipses() {
            t.insert("kind", Value::from("keyed_ellipses"));
            for (name, a) in [("centers", e.centers()), ("semi_axes", e.semi_axes())] {
                t.insert(
                    name,
                    Value::Array(
                        (0..e.len())
                            .map(|i| {
                                [0, 1]
                                    .into_iter()
                                    .map(|j| {
                                        *a.get([i, j]).flatten().expect("validated coordinate")
                                    })
                                    .collect::<Vec<_>>()
                                    .encode()
                            })
                            .collect(),
                    ),
                );
            }
            t.insert(
                "rotation_deg",
                Value::Array(
                    (0..e.len())
                        .map(|i| e.rotation_deg().get(i).flatten().expect("angle").encode())
                        .collect(),
                ),
            );
        } else if let Some(p) = g.get_keyed_polygons() {
            t.insert("kind", Value::from("keyed_polygons"));
            t.insert(
                "polygons",
                Value::Array(p.polygons().iter().map(encode_polygon).collect()),
            );
        }
        fields.insert("boundaries", Value::InlineTable(t));
    }
    Ok(())
}
