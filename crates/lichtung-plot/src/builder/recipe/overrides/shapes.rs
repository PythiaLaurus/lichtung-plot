//! One path per traversal and one exterior plus ordered holes per face.
//! Column geometry binds through the owning authored layer's axis fields.
use super::{
    array_items, decode_path2d, encode_path2d, grammar, invalid, pair_f64_decode, pair_f64_encode,
    parse_str_item, table, Array, Element, FillRule, Geometry2D, InlineTable, Item, Result, Schema,
    TableLike, Value,
};
use crate::elements::{MultiPolygon, Polygon};

fn ring(ring: &[(f64, f64)]) -> Value {
    Value::Array(ring.iter().copied().map(pair_f64_encode).collect())
}

fn face(p: &Polygon) -> Value {
    let mut fields = InlineTable::new();
    fields.insert("exterior", ring(p.exterior()));
    fields.insert(
        "holes",
        Value::Array(p.hole_rings().iter().map(|r| ring(r)).collect()),
    );
    fields.insert("fill_rule", p.get_fill_rule().as_str().into());
    fields.into()
}

fn faces(mp: &MultiPolygon) -> Value {
    let mut data = InlineTable::new();
    data.insert(
        "faces",
        Value::Array(mp.polygons().iter().map(face).collect::<Array>()),
    );
    data.insert("fill_rule", mp.get_fill_rule().as_str().into());
    data.into()
}

pub(super) fn encode(g: &Geometry2D, fields: &mut InlineTable) -> Result<()> {
    g.validate()?;
    let (kind, data) = match g {
        Geometry2D::Paths(paths) => (
            "paths",
            Value::Array(paths.iter().map(encode_path2d).collect()),
        ),
        Geometry2D::Polygon(p) => ("face", face(p)),
        Geometry2D::MultiPolygon(mp) => ("multi_polygon", faces(mp)),
        Geometry2D::Polygons(mp) => ("polygons", faces(mp)),
        Geometry2D::Path(p) => {
            fields.insert("kind", "polygon".into());
            fields.insert("path", encode_path2d(p));
            return Ok(());
        }
        Geometry2D::KeyedPolygons(_) | Geometry2D::KeyedEllipses(_) => {
            return Err(invalid(
                "keyed geometry requires a set boundary declaration",
            ))
        }
        Geometry2D::Points(_) | Geometry2D::Segments(_) | Geometry2D::Rects(_) => {
            return Err(invalid("column geometry requires a bound layer"))
        }
    };
    fields.insert("kind", kind.into());
    fields.insert("shapes", data);
    Ok(())
}

fn required<'a>(fields: &'a dyn TableLike, key: &str) -> Result<&'a Item> {
    fields
        .get(key)
        .ok_or_else(|| invalid(format!("geometry requires {key}")))
}
fn rule(fields: &dyn TableLike) -> Result<FillRule> {
    parse_str_item(
        required(fields, "fill_rule")?,
        "geometry fill_rule",
        FillRule::parse_str,
    )
}
fn read_ring(item: &Item) -> Result<Vec<(f64, f64)>> {
    array_items(item)?
        .map(|p| {
            crate::operation::check()?;
            pair_f64_decode(p, "polygon vertex")
        })
        .collect()
}
fn read_face(item: &Item) -> Result<Polygon> {
    let t = table(item, &["exterior", "holes", "fill_rule"])?;
    let mut p = Polygon::new(read_ring(required(t, "exterior")?)?)?.fill_rule(rule(t)?);
    for hole in array_items(required(t, "holes")?)? {
        p = p.hole(read_ring(hole)?)?;
    }
    Ok(p)
}
pub(super) fn decode(kind: &str, fields: &dyn TableLike) -> Result<Element> {
    let item = required(fields, "shapes")?;
    let g = match kind {
        "paths" => Geometry2D::paths(
            array_items(item)?
                .map(decode_path2d)
                .collect::<Result<_>>()?,
        ),
        "face" => Geometry2D::Polygon(read_face(item)?),
        "multi_polygon" | "polygons" => {
            let t = table(item, &["faces", "fill_rule"])?;
            let faces = array_items(required(t, "faces")?)?
                .map(read_face)
                .collect::<Result<Vec<_>>>()?;
            let mp = MultiPolygon::new(faces).fill_rule(rule(t)?);
            if kind == "polygons" {
                Geometry2D::polygons(mp)
            } else {
                Geometry2D::MultiPolygon(mp)
            }
        }
        _ => return Err(invalid("unknown geometry kind")),
    };
    g.validate()?;
    Ok(Element::from(g))
}
pub(super) fn face_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Polygon2D", |ctx| {
        let mut ring = grammar::array(grammar::pair(ctx.reference::<f64>()));
        ring["minItems"] = 3.into();
        grammar::object(
            [
                ("exterior", ring.clone()),
                ("holes", grammar::array(ring)),
                ("fill_rule", grammar::choices(&["nonzero", "evenodd"])),
            ],
            &["exterior", "holes", "fill_rule"],
        )
    })
}
pub(super) fn faces_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::object(
        [
            ("faces", grammar::array(face_schema(ctx))),
            ("fill_rule", grammar::choices(&["nonzero", "evenodd"])),
        ],
        &["faces", "fill_rule"],
    )
}
