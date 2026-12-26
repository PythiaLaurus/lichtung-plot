#![allow(
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::cast_precision_loss,
    clippy::type_complexity,
    clippy::single_match_else,
    clippy::needless_borrows_for_generic_args,
    reason = "portable TOML serialization, schema, and validated rebinding for 0.4.0 object model, layers, channels, and scale groups"
)]
//! Portable TOML codecs and validated rebind routines for `0.4.0` plot declarations:
//! - `element_overrides` (Full and Style, using logical portable addresses & original keys;
//!   never `InstanceId` birth tokens or private command logs)
//! - `scale_groups` (`ScaleRef` + `ScaleShare`, shared with `canvas::recipe`)
//! - `point_size`, `point_color` (including `22a` `ComponentColorScale`), `line_width`
//! - `point_shape_override`, `point_outline_stroke`, `primary_path_effects`, `scale_color_formats`
//! - `added_layers`, `layer_draw_order`, `primary_present`, `primary_visible`, `drawing_editable`
//! - `coordinate_grids`, `floating_axes`, `local_axis_overrides` (`axis_in`)
//! - Reusable `Paint`, `Stroke`, `Path2D`, `PathEffect`, `Transform2D`, `DataClip` codecs.

use std::sync::Arc;

use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::alpha::AlphaEncoding;
use crate::builder::description::{LineWidthDeclaration, PointSizeDeclaration};
use crate::builder::mount::{MountEdit, MountProperties};
use crate::builder::{AddedLayerEntry, PlotDescription};
use crate::coordinates::space::Affine2D;
use crate::coordinates::{
    AxisOptions, AxisRef, AxisScale, CoordinateFrame, CoordinateGrid, Coordinates, DataClip,
    DataPosition, FloatingAxis, Transform2D,
};
use crate::data::{AxisValues, GroupKey, InstanceId, RawKey};
use crate::elements::model::{
    ElementEdit, ElementEditField, ElementEditValue, ElementRole, ElementSelection, ElementSide,
    LocalEditRecord, MemberKey, MemberKeyValue, OverrideKey,
};
use crate::elements::overlay::{DomainUse, ViewTarget};
use crate::elements::path::{AngleUnit, ArcEnd, CurveShape, Geometry2D, Path2D, PathCommand};
use crate::elements::scene::CoordinateBinding;
use crate::elements::scene::{
    AuthoredLayer, Element, ElementKind, ImageOrigin, ImageSampling, InterpolationStage, PixelData,
};
use crate::elements::{
    ops, BracketShape, BracketSide, ElementQuery, ElementRef, LayerKey, LayerSlot,
    SignificanceMarkStyle,
};
use crate::layout::{Anchor, FacetCell, PanelPath};
use crate::numeric::format::NumericFormat;
use crate::plots::ConnectionTemplate;
use crate::recipe::capture::{portable_key, Capture};
use crate::recipe::codec::{
    array_items, choice, field, invalid, table, table_checked, Codec, Encode, TryEncode, Writer,
};
use crate::recipe::declaration::{BindingRequirement, BindingValueType, Group, Inputs};
use crate::recipe::resolve::Resolver;
use crate::recipe::schema::{self as grammar, Schema};
use crate::recipe::style::{prose, ProseStyle};
use crate::scales::{
    ColorChannel, ColorCombination, ColorDomain, ColorLut, ColorSpace, ComponentColorScale,
    ContinuousColorScale, GamutPolicy, HueDirection, Normalization, OutsidePolicy, ScaleChannel,
    ScaleGroup, ScaleRef, ScaleShare, SizeMode, SizeScale, TableSampling, TableShape, WidthScale,
};
use crate::spec::TextWeight;
use crate::style::{
    ArrowEnds, ArrowHead, ArrowStyle, BlendMode, ColorStop, FillRule, HatchPaint, Isolation,
    LineCap, LineJoin, LinePattern, LinearPaint, Paint, PaintSpace, PathEffect, PointShape,
    RadialPaint, SpreadMode, Stroke, StrokeSpace, StyleOverride,
};
use crate::text::{FontStack, TextLayout};
use crate::theme::TextTheme;
use crate::{Color, Error, Result, Text};

use super::{path_text, paths};

pub(super) mod channels;
pub(crate) mod connector;
pub(crate) mod declaration;
pub(crate) mod local;
mod shapes;
mod source_filters;
mod statistical;
pub(in crate::builder) mod structure;

choice!(BracketShape { Curly => "curly", Square => "square" });
choice!(BracketSide { Left => "left", Right => "right" });

fn num(item: &Item, label: &str) -> Result<f64> {
    item.as_float()
        .or_else(|| item.as_integer().map(|i| i as f64))
        .filter(|v| v.is_finite())
        .ok_or_else(|| invalid(format!("{label} must be a finite number")))
}

fn items_vec(item: &Item) -> Result<Vec<&Item>> {
    Ok(array_items(item)?.collect())
}

fn pair_f64_encode(p: (f64, f64)) -> Value {
    let mut arr = Array::new();
    arr.push(p.0.encode());
    arr.push(p.1.encode());
    Value::from(arr)
}

fn pair_f64_decode(item: &Item, label: &str) -> Result<(f64, f64)> {
    let items = items_vec(item)?;
    if items.len() != 2 {
        return Err(invalid(format!(
            "{label} must be a 2-element numeric array"
        )));
    }
    Ok((num(items[0], label)?, num(items[1], label)?))
}

fn vec_f64_encode(v: &[f64]) -> Value {
    let mut arr = Array::new();
    for &x in v {
        arr.push(x.encode());
    }
    Value::from(arr)
}

fn vec_f64_decode(item: &Item, label: &str) -> Result<Vec<f64>> {
    array_items(item)?.map(|it| num(it, label)).collect()
}

fn str_field<'a>(t: &'a dyn TableLike, key: &str) -> Result<&'a str> {
    t.get(key)
        .and_then(Item::as_str)
        .ok_or_else(|| invalid(format!("missing string field {key:?}")))
}

fn parse_str_item<T>(item: &Item, label: &str, f: impl FnOnce(&str) -> Result<T>) -> Result<T> {
    let s = item
        .as_str()
        .ok_or_else(|| invalid(format!("{label} must be a string")))?;
    f(s)
}

/// Leaf compositing lives on the native element, including after local edits.
/// Full and Style share these fields; neither needs geometry to read them.
#[derive(Default, PartialEq)]
pub(super) struct Compositing {
    visible: Option<bool>,
    opacity: Option<f64>,
    blend: Option<BlendMode>,
    isolation: Option<Isolation>,
}

impl From<&Element> for Compositing {
    fn from(el: &Element) -> Self {
        Self {
            visible: el.visible,
            opacity: el.opacity,
            blend: el.blend,
            isolation: el.isolation,
        }
    }
}

impl Compositing {
    pub(super) fn insert(self, t: &mut InlineTable) {
        if let Some(vis) = self.visible {
            t.insert("visible", Value::from(vis));
        }
        if let Some(op) = self.opacity {
            t.insert("opacity", op.encode());
        }
        if let Some(bl) = self.blend {
            t.insert("blend", Value::from(bl.api_name()));
        }
        if let Some(iso) = self.isolation {
            t.insert("isolation", Value::from(iso.as_str()));
        }
    }

    pub(super) fn read(t: &dyn TableLike) -> Result<Self> {
        let opacity = t.get("opacity").map(|v| num(v, "opacity")).transpose()?;
        if opacity.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
            return Err(invalid("opacity must be in [0, 1]"));
        }
        Ok(Self {
            visible: t
                .get("visible")
                .map(|v| bool::decode(v, None))
                .transpose()?,
            opacity,
            blend: t
                .get("blend")
                .map(|v| parse_str_item(v, "blend", BlendMode::parse_str))
                .transpose()?,
            isolation: t
                .get("isolation")
                .map(|v| parse_str_item(v, "isolation", Isolation::parse_str))
                .transpose()?,
        })
    }

    pub(super) fn apply(self, el: &mut Element) {
        el.visible = self.visible.or(el.visible);
        el.opacity = self.opacity.or(el.opacity);
        el.blend = self.blend.or(el.blend);
        el.isolation = self.isolation.or(el.isolation);
    }
}

// ── Path2D / Geometry2D ──────────────────────────────────────────────────────

// Required numeric operands. Arcs also take one typed end and an optional unit.
const PATH_COMMANDS: &[(&str, &[&str])] = &[
    ("M", &["x", "y"]),
    ("L", &["x", "y"]),
    ("Q", &["cx", "cy", "x", "y"]),
    ("C", &["c1x", "c1y", "c2x", "c2y", "x", "y"]),
    ("A", &["cx", "cy", "r", "start"]),
    ("Z", &[]),
];

pub(crate) fn path2d_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Path2D", |ctx| {
        let commands = grammar::one_of(PATH_COMMANDS.iter().map(|&(op, operands)| {
            let mut fields = vec![grammar::mandatory::<String>("op")];
            fields.extend(operands.iter().map(|name| grammar::mandatory::<f64>(name)));
            if op == "A" {
                fields.extend([
                    grammar::optional::<f64>("stop"),
                    grammar::optional::<f64>("sweep"),
                    grammar::custom("unit", false, |_| grammar::choices(&["degree", "radian"])),
                ]);
            }
            let mut command = grammar::record(ctx, &fields);
            grammar::declare_property(&mut command, "op", grammar::literal(op));
            if op == "A" {
                command = grammar::with(command, grammar::exclusive(&["stop", "sweep"]));
            }
            command
        }));
        grammar::object(
            [
                ("commands", grammar::array(commands)),
                ("fill_rule", grammar::choices(&["nonzero", "evenodd"])),
                (
                    "reference_area",
                    serde_json::json!({"type":"number","exclusiveMinimum":0}),
                ),
            ],
            &["commands"],
        )
    })
}

pub(crate) fn encode_path2d(path: &Path2D) -> Value {
    let mut t = InlineTable::new();
    let mut cmds = Array::new();
    for cmd in path.commands() {
        let mut c = InlineTable::new();
        match *cmd {
            PathCommand::MoveTo(x, y) => {
                c.insert("op", Value::from("M"));
                c.insert("x", x.encode());
                c.insert("y", y.encode());
            }
            PathCommand::LineTo(x, y) => {
                c.insert("op", Value::from("L"));
                c.insert("x", x.encode());
                c.insert("y", y.encode());
            }
            PathCommand::QuadTo(cx, cy, x, y) => {
                c.insert("op", Value::from("Q"));
                c.insert("cx", cx.encode());
                c.insert("cy", cy.encode());
                c.insert("x", x.encode());
                c.insert("y", y.encode());
            }
            PathCommand::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                c.insert("op", Value::from("C"));
                c.insert("c1x", c1x.encode());
                c.insert("c1y", c1y.encode());
                c.insert("c2x", c2x.encode());
                c.insert("c2y", c2y.encode());
                c.insert("x", x.encode());
                c.insert("y", y.encode());
            }
            PathCommand::Arc(seg) => {
                c.insert("op", Value::from("A"));
                c.insert("cx", seg.center().0.encode());
                c.insert("cy", seg.center().1.encode());
                c.insert("r", seg.radius().encode());
                c.insert("start", seg.start().encode());
                // Deriving a stop can round away a small sweep at a large start.
                let (key, value) = match seg.end() {
                    ArcEnd::Stop(stop) => ("stop", stop),
                    ArcEnd::Sweep(sweep) => ("sweep", sweep),
                };
                c.insert(key, value.encode());
                c.insert("unit", Value::from(seg.unit().as_str()));
            }
            PathCommand::Close => {
                c.insert("op", Value::from("Z"));
            }
        }
        cmds.push(Value::from(c));
    }
    t.insert("commands", Value::from(cmds));
    if path.get_fill_rule() != FillRule::NonZero {
        t.insert("fill_rule", Value::from(path.get_fill_rule().as_str()));
    }
    if let Some(area) = path.get_reference_area() {
        t.insert("reference_area", area.encode());
    }
    Value::from(t)
}

pub(crate) fn decode_path2d(item: &Item) -> Result<Path2D> {
    let t = table(item, &["commands", "fill_rule", "reference_area"])?;
    let mut path = Path2D::new();
    let cmds = t
        .get("commands")
        .ok_or_else(|| invalid("path requires 'commands'"))?;
    for c_item in array_items(cmds)? {
        crate::operation::check()?;
        let op = c_item
            .get("op")
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("path command requires a string op"))?;
        let (_, operands) = PATH_COMMANDS
            .iter()
            .find(|(name, _)| *name == op)
            .ok_or_else(|| invalid(format!("unknown path command op {op:?}")))?;
        let ct = table_checked(c_item, |key| {
            key == "op"
                || operands.contains(&key)
                || (op == "A" && matches!(key, "stop" | "sweep" | "unit"))
        })?;
        match op {
            "M" => {
                path = path.move_to(
                    num(ct.get("x").ok_or_else(|| invalid("missing x"))?, "x")?,
                    num(ct.get("y").ok_or_else(|| invalid("missing y"))?, "y")?,
                )?;
            }
            "L" => {
                path = path.line_to(
                    num(ct.get("x").ok_or_else(|| invalid("missing x"))?, "x")?,
                    num(ct.get("y").ok_or_else(|| invalid("missing y"))?, "y")?,
                )?;
            }
            "Q" => {
                path = path.quad_to(
                    num(ct.get("cx").ok_or_else(|| invalid("missing cx"))?, "cx")?,
                    num(ct.get("cy").ok_or_else(|| invalid("missing cy"))?, "cy")?,
                    num(ct.get("x").ok_or_else(|| invalid("missing x"))?, "x")?,
                    num(ct.get("y").ok_or_else(|| invalid("missing y"))?, "y")?,
                )?;
            }
            "C" => {
                path = path.cubic_to(
                    num(ct.get("c1x").ok_or_else(|| invalid("missing c1x"))?, "c1x")?,
                    num(ct.get("c1y").ok_or_else(|| invalid("missing c1y"))?, "c1y")?,
                    num(ct.get("c2x").ok_or_else(|| invalid("missing c2x"))?, "c2x")?,
                    num(ct.get("c2y").ok_or_else(|| invalid("missing c2y"))?, "c2y")?,
                    num(ct.get("x").ok_or_else(|| invalid("missing x"))?, "x")?,
                    num(ct.get("y").ok_or_else(|| invalid("missing y"))?, "y")?,
                )?;
            }
            "A" => {
                let cx = num(ct.get("cx").ok_or_else(|| invalid("missing cx"))?, "cx")?;
                let cy = num(ct.get("cy").ok_or_else(|| invalid("missing cy"))?, "cy")?;
                let r = num(ct.get("r").ok_or_else(|| invalid("missing r"))?, "r")?;
                let start = num(
                    ct.get("start").ok_or_else(|| invalid("missing start"))?,
                    "start",
                )?;
                let end = match (ct.get("stop"), ct.get("sweep")) {
                    (Some(v), None) => ArcEnd::Stop(num(v, "stop")?),
                    (None, Some(v)) => ArcEnd::Sweep(num(v, "sweep")?),
                    _ => {
                        return Err(invalid(
                            "path command A requires exactly one of stop or sweep",
                        ))
                    }
                };
                let unit = ct
                    .get("unit")
                    .map(|v| parse_str_item(v, "unit", AngleUnit::parse_str))
                    .transpose()?
                    .unwrap_or(AngleUnit::Degree);
                path = path.append_arc((cx, cy), r, start, end, unit)?;
            }
            "Z" => {
                path = path.close();
            }
            _ => unreachable!("validated path command"),
        }
    }
    if let Some(fr) = t.get("fill_rule") {
        path = path.fill_rule(parse_str_item(fr, "fill_rule", FillRule::parse_str)?);
    }
    if let Some(area) = t.get("reference_area") {
        path = path.reference_area(num(area, "reference_area")?)?;
    }
    Ok(path)
}

// ── Transform2D / Affine2D / DataClip ────────────────────────────────────────

fn encode_affine(a: Affine2D) -> Value {
    vec_f64_encode(&a.coeffs())
}

fn decode_affine(item: &Item) -> Result<Affine2D> {
    let v = vec_f64_decode(item, "affine")?;
    if v.len() != 6 {
        return Err(invalid("affine matrix must have 6 finite numbers"));
    }
    Affine2D::matrix(v[0], v[1], v[2], v[3], v[4], v[5])
}

pub(crate) fn encode_transform(tf: &Transform2D) -> Value {
    let mut t = InlineTable::new();
    if let Some(space) = tf.base_space() {
        t.insert("space", Value::from(space.as_str()));
    } else if let Some((tx, ty)) = tf.blended_parts() {
        t.insert("blend_x", encode_transform(tx));
        t.insert("blend_y", encode_transform(ty));
    }
    for (key, unit) in ["before_x_unit", "before_y_unit"]
        .into_iter()
        .zip(&tf.before_units)
    {
        if let Some(unit) = unit {
            t.insert(key, crate::recipe::units::coordinate_unit(unit));
        }
    }
    if !tf.before_affines().is_empty() {
        let mut arr = Array::new();
        for &a in tf.before_affines() {
            arr.push(encode_affine(a));
        }
        t.insert("before", Value::from(arr));
    }
    if !tf.after_affines().is_empty() {
        let mut arr = Array::new();
        for &a in tf.after_affines() {
            arr.push(encode_affine(a));
        }
        t.insert("after", Value::from(arr));
    }
    if let Some(xa) = tf.get_x_axis() {
        t.insert("x_axis", xa.encode());
    }
    if let Some(ya) = tf.get_y_axis() {
        t.insert("y_axis", ya.encode());
    }
    Value::from(t)
}

pub(crate) fn decode_transform(item: &Item) -> Result<Transform2D> {
    if let Some(s) = item.as_str() {
        return Transform2D::from_name(s);
    }
    let t = table(
        item,
        &[
            "space",
            "blend_x",
            "blend_y",
            "before",
            "after",
            "x_axis",
            "y_axis",
            "before_x_unit",
            "before_y_unit",
        ],
    )?;
    let mut tf = if let Some(s) = t.get("space") {
        parse_str_item(s, "space", Transform2D::from_name)?
    } else if let (Some(bx), Some(by)) = (t.get("blend_x"), t.get("blend_y")) {
        Transform2D::blend(decode_transform(bx)?, decode_transform(by)?)?
    } else {
        return Err(invalid(
            "transform requires 'space' or ('blend_x', 'blend_y')",
        ));
    };
    if let Some(bef) = t.get("before") {
        for a in array_items(bef)? {
            tf = tf.before(decode_affine(a)?);
        }
    }
    for (i, key) in ["before_x_unit", "before_y_unit"].into_iter().enumerate() {
        if let Some(item) = t.get(key) {
            if !tf.has_before() || ![tf.uses_data_x(), tf.uses_data_y()][i] {
                return Err(invalid("before units require a data transform"));
            }
            tf.before_units[i] = Some(crate::recipe::units::decode_unit(item)?);
        }
    }
    if let Some(aft) = t.get("after") {
        for a in array_items(aft)? {
            tf = tf.after(decode_affine(a)?);
        }
    }
    if let Some(xa) = t.get("x_axis") {
        tf = tf.x_axis(AxisRef::decode(xa, None)?);
    }
    if let Some(ya) = t.get("y_axis") {
        tf = tf.y_axis(AxisRef::decode(ya, None)?);
    }
    Ok(tf)
}

pub(super) fn clip_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("DataClip", |ctx| {
        grammar::any_of([
            grammar::choices(&["panel", "visible"]),
            grammar::object(
                [
                    ("kind", grammar::literal("path")),
                    ("path", paths::schema(ctx)),
                    ("transform", serde_json::json!({})),
                ],
                &["kind", "path"],
            ),
        ])
    })
}

pub(crate) fn encode_clip(clip: &DataClip) -> Value {
    match clip {
        DataClip::Panel => Value::from("panel"),
        DataClip::Visible => Value::from("visible"),
        DataClip::Path { shape, transform } => {
            let mut t = InlineTable::new();
            t.insert("kind", Value::from("path"));
            t.insert("path", encode_path2d(shape));
            if let Some(tf) = transform {
                t.insert("transform", encode_transform(tf));
            }
            Value::from(t)
        }
    }
}

pub(super) fn read_clip(
    item: &Item,
    owner: &str,
    requirements: &mut Inputs,
) -> Result<paths::Input<DataClip>> {
    if let Some(s) = item.as_str() {
        return match s {
            "panel" => Ok(paths::Input::Fixed(DataClip::Panel)),
            "visible" => Ok(paths::Input::Fixed(DataClip::Visible)),
            other => Err(invalid(format!(
                "unknown clip mode {other:?}; expected 'panel' or 'visible'"
            ))),
        };
    }
    let t = table(item, &["kind", "path", "transform"])?;
    if str_field(t, "kind")? != "path" {
        return Err(invalid("clip table kind must be 'path'"));
    }
    let transform = t.get("transform").map(decode_transform).transpose()?;
    paths::Input::read(
        t.get("path")
            .ok_or_else(|| invalid("clip requires 'path'"))?,
        format!("{owner}.clip.path"),
        requirements,
        move |path| {
            let clip = DataClip::path(path)?;
            match transform {
                Some(tf) => clip.transform(tf),
                None => Ok(clip),
            }
        },
    )
}

// ── Paint / Stroke / PathEffect / ArrowStyle ─────────────────────────────────

fn encode_stops(stops: &[ColorStop]) -> Value {
    let mut arr = Array::new();
    for s in stops {
        let mut st = InlineTable::new();
        st.insert("offset", s.offset().encode());
        st.insert("color", s.color().encode());
        arr.push(Value::from(st));
    }
    Value::from(arr)
}

fn decode_stops(item: &Item) -> Result<Vec<ColorStop>> {
    array_items(item)?
        .map(|s| {
            let t = table(s, &["offset", "color"])?;
            let off = num(
                t.get("offset")
                    .ok_or_else(|| invalid("stop missing offset"))?,
                "offset",
            )?;
            let col = Color::decode(
                t.get("color")
                    .ok_or_else(|| invalid("stop missing color"))?,
                None,
            )?;
            ColorStop::new(off, col)
        })
        .collect()
}

fn encode_paint(paint: &Paint, writer: Writer<'_>) -> Result<Value> {
    match paint {
        Paint::Solid(c) => Ok(c.encode()),
        Paint::Linear(LinearPaint {
            start,
            end,
            stops,
            spread,
            space,
            transform,
        }) => {
            let mut t = InlineTable::new();
            t.insert("kind", Value::from("linear"));
            t.insert("start", pair_f64_encode(*start));
            t.insert("end", pair_f64_encode(*end));
            t.insert("stops", encode_stops(stops));
            if *spread != SpreadMode::Pad {
                t.insert("spread", Value::from(spread.as_str()));
            }
            if let PaintSpace::Coordinates(tf) = space {
                t.insert("space", encode_transform(tf));
            }
            if let Some(a) = transform {
                t.insert("transform", encode_affine(*a));
            }
            Ok(Value::from(t))
        }
        Paint::Radial(RadialPaint {
            center,
            radius,
            focal,
            stops,
            spread,
            space,
            transform,
        }) => {
            let mut t = InlineTable::new();
            t.insert("kind", Value::from("radial"));
            t.insert("center", pair_f64_encode(*center));
            t.insert("radius", radius.encode());
            if let Some(f) = focal {
                t.insert("focal", pair_f64_encode(*f));
            }
            t.insert("stops", encode_stops(stops));
            if *spread != SpreadMode::Pad {
                t.insert("spread", Value::from(spread.as_str()));
            }
            if let PaintSpace::Coordinates(tf) = space {
                t.insert("space", encode_transform(tf));
            }
            if let Some(a) = transform {
                t.insert("transform", encode_affine(*a));
            }
            Ok(Value::from(t))
        }
        Paint::Hatch(HatchPaint {
            angle,
            spacing,
            width,
            color,
            background,
            origin,
        }) => {
            let mut t = InlineTable::new();
            t.insert("kind", Value::from("hatch"));
            t.insert("angle", angle.encode());
            t.insert("spacing", spacing.encode());
            t.insert("width", width.encode());
            t.insert("color", color.encode());
            if let Some(bg) = background {
                t.insert("background", bg.encode());
            }
            if origin.0 != 0.0 || origin.1 != 0.0 {
                t.insert("origin", pair_f64_encode(*origin));
            }
            Ok(Value::from(t))
        }
        Paint::Tile(tile) => {
            let mut t = InlineTable::new();
            t.insert("kind", Value::from("tile"));
            t.insert("size", pair_f64_encode(tile.size));
            if tile.origin != (0.0, 0.0) {
                t.insert("origin", pair_f64_encode(tile.origin));
            }
            if let Some(af) = tile.transform {
                t.insert("transform", encode_affine(af));
            }
            match &tile.source {
                crate::style::TileSource::Element(el) => {
                    t.insert(
                        "element",
                        capture_element(el, None, None, writer, "tile.element", false)?,
                    );
                }
                crate::style::TileSource::Image(asset) => {
                    let Some(path) = asset.source_path() else {
                        return Err(invalid(
                            "Paint::Tile image without a local filesystem path cannot be encoded inline in a portable recipe",
                        ));
                    };
                    let path_str = path.to_str().ok_or_else(|| {
                        invalid("Paint::Tile asset path must be valid UTF-8 for portable recipes")
                    })?;
                    t.insert("asset", Value::from(path_str));
                }
            }
            Ok(Value::from(t))
        }
    }
}

pub(crate) fn decode_paint(item: &Item) -> Result<Paint> {
    if item.as_str().is_some() {
        return Ok(Paint::Solid(Color::decode(item, None)?));
    }
    let Some(tbl) = item.as_table_like() else {
        return Err(invalid("paint must be a color or paint table"));
    };
    if !tbl.contains_key("kind") {
        return Ok(Paint::Solid(Color::decode(item, None)?));
    }
    match str_field(tbl, "kind")? {
        "solid" => {
            let t = table(item, &["kind", "color"])?;
            Ok(Paint::Solid(field(t, "color", None)?))
        }
        "linear" => {
            let t = table(
                item,
                &[
                    "kind",
                    "start",
                    "end",
                    "stops",
                    "spread",
                    "space",
                    "transform",
                ],
            )?;
            let start = pair_f64_decode(
                t.get("start")
                    .ok_or_else(|| invalid("linear missing start"))?,
                "start",
            )?;
            let end = pair_f64_decode(
                t.get("end").ok_or_else(|| invalid("linear missing end"))?,
                "end",
            )?;
            let stops = decode_stops(
                t.get("stops")
                    .ok_or_else(|| invalid("linear missing stops"))?,
            )?;
            let mut p = Paint::linear(start, end, stops)?;
            if let Paint::Linear(ref mut lp) = p {
                if let Some(sp) = t.get("spread") {
                    lp.spread = parse_str_item(sp, "spread", SpreadMode::parse_str)?;
                }
                if let Some(sc) = t.get("space") {
                    lp.space = PaintSpace::Coordinates(Box::new(decode_transform(sc)?));
                }
                if let Some(af) = t.get("transform") {
                    lp.transform = Some(decode_affine(af)?);
                }
            }
            Ok(p)
        }
        "radial" => {
            let t = table(
                item,
                &[
                    "kind",
                    "center",
                    "radius",
                    "focal",
                    "stops",
                    "spread",
                    "space",
                    "transform",
                ],
            )?;
            let center = pair_f64_decode(
                t.get("center")
                    .ok_or_else(|| invalid("radial missing center"))?,
                "center",
            )?;
            let radius = num(
                t.get("radius")
                    .ok_or_else(|| invalid("radial missing radius"))?,
                "radius",
            )?;
            let stops = decode_stops(
                t.get("stops")
                    .ok_or_else(|| invalid("radial missing stops"))?,
            )?;
            let mut p = Paint::radial(center, radius, stops)?;
            if let Paint::Radial(ref mut rp) = p {
                if let Some(f) = t.get("focal") {
                    rp.focal = Some(pair_f64_decode(f, "focal")?);
                }
                if let Some(sp) = t.get("spread") {
                    rp.spread = parse_str_item(sp, "spread", SpreadMode::parse_str)?;
                }
                if let Some(sc) = t.get("space") {
                    rp.space = PaintSpace::Coordinates(Box::new(decode_transform(sc)?));
                }
                if let Some(af) = t.get("transform") {
                    rp.transform = Some(decode_affine(af)?);
                }
            }
            Ok(p)
        }
        "hatch" => {
            let t = table(
                item,
                &[
                    "kind",
                    "angle",
                    "spacing",
                    "width",
                    "color",
                    "background",
                    "origin",
                ],
            )?;
            let angle = num(
                t.get("angle")
                    .ok_or_else(|| invalid("hatch missing angle"))?,
                "angle",
            )?;
            let spacing = num(
                t.get("spacing")
                    .ok_or_else(|| invalid("hatch missing spacing"))?,
                "spacing",
            )?;
            let width = num(
                t.get("width")
                    .ok_or_else(|| invalid("hatch missing width"))?,
                "width",
            )?;
            let color: Color = field(t, "color", None)?;
            let mut p = Paint::hatch(angle, spacing, width, color)?;
            if let Paint::Hatch(ref mut hp) = p {
                if let Some(bg) = t.get("background") {
                    hp.background = Some(Color::decode(bg, None)?);
                }
                if let Some(orig) = t.get("origin") {
                    hp.origin = pair_f64_decode(orig, "origin")?;
                }
            }
            Ok(p)
        }
        "tile" => {
            let t = table(
                item,
                &["kind", "size", "origin", "transform", "element", "asset"],
            )?;
            let size = pair_f64_decode(
                t.get("size").ok_or_else(|| invalid("tile missing size"))?,
                "size",
            )?;
            let has_el = t.get("element").is_some();
            let has_asset = t.get("asset").is_some();
            if has_el == has_asset {
                return Err(invalid(
                    "tile paint requires exactly one of `element` or `asset`",
                ));
            }
            let mut p = if let Some(el_item) = t.get("element") {
                Paint::tile_element(decode_static_element(el_item)?, size)?
            } else {
                let asset = crate::recipe::boxes::tile(t.get("asset").expect("tile asset"))?;
                Paint::tile_image(asset, size)?
            };
            if let Paint::Tile(ref mut tp) = p {
                if let Some(orig) = t.get("origin") {
                    tp.origin = pair_f64_decode(orig, "origin")?;
                }
                if let Some(af) = t.get("transform") {
                    tp.transform = Some(decode_affine(af)?);
                }
            }
            Ok(p)
        }
        other => Err(invalid(format!("unknown paint kind {other:?}"))),
    }
}

fn encode_stroke(s: &Stroke, mut writer: Writer<'_>) -> Result<Value> {
    let mut t = InlineTable::new();
    t.insert(
        "paint",
        s.get_paint().encode_field(writer.as_deref_mut(), "paint")?,
    );
    t.insert("width", s.get_width().encode());
    if *s.get_pattern() != LinePattern::Solid {
        t.insert("pattern", s.get_pattern().encode_field(writer, "pattern")?);
    }
    if s.get_cap() != LineCap::Butt {
        t.insert("cap", Value::from(s.get_cap().as_str()));
    }
    if s.get_join() != LineJoin::Miter {
        t.insert("join", Value::from(s.get_join().as_str()));
    }
    if (s.get_miter_limit() - 4.0).abs() > f64::EPSILON {
        t.insert("miter_limit", s.get_miter_limit().encode());
    }
    if s.get_space() != StrokeSpace::Screen {
        let sp = match s.get_space() {
            StrokeSpace::Screen => "screen",
            StrokeSpace::Local => "local",
        };
        t.insert("space", Value::from(sp));
    }
    Ok(Value::from(t))
}

pub(crate) fn decode_stroke(item: &Item) -> Result<Stroke> {
    let t = table(
        item,
        &[
            "paint",
            "width",
            "pattern",
            "cap",
            "join",
            "miter_limit",
            "space",
        ],
    )?;
    let paint = decode_paint(
        t.get("paint")
            .ok_or_else(|| invalid("stroke missing paint"))?,
    )?;
    let width = num(
        t.get("width")
            .ok_or_else(|| invalid("stroke missing width"))?,
        "width",
    )?;
    let mut s = Stroke::new(paint, width)?;
    if let Some(pat) = t.get("pattern") {
        s = s.pattern(LinePattern::decode(pat, None)?);
    }
    if let Some(cap) = t.get("cap") {
        s = s.cap(parse_str_item(cap, "cap", LineCap::parse_str)?);
    }
    if let Some(join) = t.get("join") {
        s = s.join(parse_str_item(join, "join", LineJoin::parse_str)?);
    }
    if let Some(ml) = t.get("miter_limit") {
        s = s.miter_limit(num(ml, "miter_limit")?)?;
    }
    if let Some(sp) = t.get("space") {
        let parsed = match sp.as_str() {
            Some("screen") => StrokeSpace::Screen,
            Some("local") => StrokeSpace::Local,
            _ => return Err(invalid("stroke space must be 'screen' or 'local'")),
        };
        s = s.space(parsed);
    }
    Ok(s)
}

fn paint_transform_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Transform2D", |ctx| {
        let number = ctx.reference::<f64>();
        let affine = serde_json::json!({
            "type": "array",
            "items": number,
            "minItems": 6,
            "maxItems": 6
        });
        let transforms = paint_transform_schema(ctx);
        let axis = ctx.reference::<AxisRef>();
        grammar::object(
            [
                ("space", serde_json::json!({ "type": "string" })),
                ("blend_x", transforms.clone()),
                ("blend_y", transforms),
                ("before", grammar::array(affine.clone())),
                ("after", grammar::array(affine)),
                ("x_axis", axis.clone()),
                ("y_axis", axis),
            ],
            &[],
        )
    })
}

fn paint_schema(ctx: &mut Schema) -> serde_json::Value {
    let color = ctx.reference::<Color>();
    let number = ctx.reference::<f64>();
    let pair = grammar::pair(number.clone());
    let stop = grammar::object(
        [
            (
                "offset",
                serde_json::json!({ "type": "number", "minimum": 0.0, "maximum": 1.0 }),
            ),
            ("color", color.clone()),
        ],
        &["offset", "color"],
    );
    let stops = grammar::array(stop);
    let positive = serde_json::json!({ "type": "number", "exclusiveMinimum": 0.0 });
    let transform = paint_transform_schema(ctx);
    let affine = serde_json::json!({
        "type": "array",
        "items": number,
        "minItems": 6,
        "maxItems": 6
    });
    let origin = pair.clone();
    let spread = grammar::choices(&["pad", "repeat", "reflect"]);
    let element = element_schema(ctx);
    grammar::any_of([
        color.clone(),
        grammar::object(
            [
                ("kind", grammar::literal("solid")),
                ("color", color.clone()),
            ],
            &["kind", "color"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("linear")),
                ("start", pair.clone()),
                ("end", pair.clone()),
                ("stops", stops.clone()),
                ("spread", spread.clone()),
                ("space", transform.clone()),
                ("transform", affine.clone()),
            ],
            &["kind", "start", "end", "stops"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("radial")),
                ("center", pair.clone()),
                ("radius", positive.clone()),
                ("focal", pair.clone()),
                ("stops", stops.clone()),
                ("spread", spread.clone()),
                ("space", transform.clone()),
                ("transform", affine.clone()),
            ],
            &["kind", "center", "radius", "stops"],
        ),
        grammar::object(
            [
                ("kind", grammar::literal("hatch")),
                ("angle", number),
                ("spacing", positive.clone()),
                ("width", positive),
                ("color", color),
                ("background", ctx.reference::<Color>()),
                ("origin", origin.clone()),
            ],
            &["kind", "angle", "spacing", "width", "color"],
        ),
        grammar::with(
            grammar::object(
                [
                    ("kind", grammar::literal("tile")),
                    ("size", pair),
                    ("origin", origin),
                    ("transform", affine),
                    ("element", element),
                    ("asset", serde_json::json!({ "type": "string" })),
                ],
                &["kind", "size"],
            ),
            serde_json::json!({
                "oneOf": [
                    { "required": ["element"] },
                    { "required": ["asset"] }
                ]
            }),
        ),
    ])
}

fn stroke_schema(ctx: &mut Schema) -> serde_json::Value {
    let paint = ctx.reference::<Paint>();
    let pattern = ctx.reference::<LinePattern>();
    grammar::object(
        [
            ("paint", paint),
            (
                "width",
                serde_json::json!({ "type": "number", "minimum": 0.0 }),
            ),
            ("pattern", pattern),
            ("cap", grammar::choices(&["butt", "round", "square"])),
            ("join", grammar::choices(&["miter", "round", "bevel"])),
            (
                "miter_limit",
                serde_json::json!({ "type": "number", "minimum": 1.0 }),
            ),
            ("space", grammar::choices(&["screen", "local"])),
        ],
        &["paint", "width"],
    )
}

impl TryEncode for Paint {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        encode_paint(self, writer)
    }
}

impl Codec for Paint {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        paint_schema(ctx)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        decode_paint(item)
    }
}

impl TryEncode for Stroke {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        encode_stroke(self, writer)
    }
}

impl Codec for Stroke {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        stroke_schema(ctx)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        decode_stroke(item)
    }
}

pub(crate) fn encode_path_effects(effects: &[PathEffect], mut writer: Writer<'_>) -> Result<Value> {
    let mut arr = Array::new();
    for eff in effects {
        let mut t = InlineTable::new();
        match eff {
            PathEffect::Normal => {
                t.insert("kind", Value::from("normal"));
            }
            PathEffect::Shadow { color, offset } => {
                t.insert("kind", Value::from("shadow"));
                t.insert("color", color.encode());
                t.insert("offset", pair_f64_encode(*offset));
            }
            PathEffect::Stroke { stroke, offset } => {
                t.insert("kind", Value::from("stroke"));
                t.insert("stroke", stroke.try_encode(writer.as_deref_mut())?);
                if offset.0 != 0.0 || offset.1 != 0.0 {
                    t.insert("offset", pair_f64_encode(*offset));
                }
            }
            PathEffect::Paint {
                fill,
                stroke,
                offset,
            } => {
                t.insert("kind", Value::from("paint"));
                if let Some(f) = fill {
                    t.insert("fill", f.try_encode(writer.as_deref_mut())?);
                }
                if let Some(s) = stroke {
                    t.insert("stroke", s.try_encode(writer.as_deref_mut())?);
                }
                if offset.0 != 0.0 || offset.1 != 0.0 {
                    t.insert("offset", pair_f64_encode(*offset));
                }
            }
        }
        arr.push(Value::from(t));
    }
    Ok(Value::from(arr))
}

pub(crate) fn decode_path_effects(item: &Item) -> Result<Vec<PathEffect>> {
    let mut out = Vec::new();
    for it in array_items(item)? {
        let t = table_checked(it, |k| {
            matches!(k, "kind" | "color" | "offset" | "stroke" | "fill")
        })?;
        match str_field(t, "kind")? {
            "normal" => out.push(PathEffect::Normal),
            "shadow" => {
                let color: Color = field(t, "color", None)?;
                let offset = pair_f64_decode(
                    t.get("offset")
                        .ok_or_else(|| invalid("shadow effect missing offset"))?,
                    "offset",
                )?;
                out.push(PathEffect::shadow(color, offset)?);
            }
            "stroke" => {
                let stroke = decode_stroke(
                    t.get("stroke")
                        .ok_or_else(|| invalid("stroke effect missing stroke"))?,
                )?;
                let offset = t
                    .get("offset")
                    .map(|o| pair_f64_decode(o, "offset"))
                    .transpose()?
                    .unwrap_or((0.0, 0.0));
                out.push(PathEffect::Stroke { stroke, offset });
            }
            "paint" => {
                let fill = t.get("fill").map(decode_paint).transpose()?;
                let stroke = t.get("stroke").map(decode_stroke).transpose()?;
                let offset = t
                    .get("offset")
                    .map(|o| pair_f64_decode(o, "offset"))
                    .transpose()?
                    .unwrap_or((0.0, 0.0));
                out.push(PathEffect::Paint {
                    fill,
                    stroke,
                    offset,
                });
            }
            other => return Err(invalid(format!("unknown path effect kind {other:?}"))),
        }
    }
    Ok(out)
}

fn insert_curve(t: &mut InlineTable, shape: CurveShape) {
    t.insert("curvature", shape.get_curvature().encode());
    t.insert("angle", shape.get_angle().encode());
    t.insert("control_points", shape.get_control_point_count().encode());
    if shape.get_square() {
        t.insert("square", Value::from(true));
    }
    if shape.get_inflect() {
        t.insert("inflect", Value::from(true));
    }
    if shape.get_space() != crate::layers::LineSpace::Projected {
        t.insert("space", Value::from("data"));
    }
}

fn read_curve(t: &dyn TableLike) -> Result<CurveShape> {
    let curv = t
        .get("curvature")
        .map(|v| num(v, "curvature"))
        .transpose()?
        .unwrap_or(0.5);
    let angle = t
        .get("angle")
        .map(|v| num(v, "angle"))
        .transpose()?
        .unwrap_or(90.0);
    let ncp: usize = field(t, "control_points", Some(5))?;
    let mut shape = CurveShape::new(curv, angle, ncp)?;
    if field::<bool>(t, "square", Some(false))? {
        shape = shape.square(true);
    }
    if field::<bool>(t, "inflect", Some(false))? {
        shape = shape.inflect(true);
    }
    if let Some(sp_item) = t.get("space") {
        let sp_str = sp_item
            .as_str()
            .ok_or_else(|| invalid("curve space must be a string"))?;
        let sp = match sp_str {
            "projected" => crate::layers::LineSpace::Projected,
            "data" => crate::layers::LineSpace::Data,
            other => {
                return Err(invalid(format!(
                    "unknown curve space {other:?}; expected \"projected\" or \"data\""
                )))
            }
        };
        shape = shape.space(sp);
    }

    Ok(shape)
}

impl Encode for ArrowStyle {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        t.insert("ends", Value::from(self.get_ends().as_str()));
        t.insert("head", Value::from(self.get_head().as_str()));
        t.insert("length", self.get_length_px().encode());
        t.insert("width", self.get_width_px().encode());
        Value::from(t)
    }
}

impl Codec for ArrowStyle {
    fn schema(_: &mut Schema) -> serde_json::Value {
        let size = serde_json::json!({ "type": "number", "exclusiveMinimum": 0.0 });
        grammar::object(
            [
                ("ends", grammar::choices(&["end", "start", "both"])),
                ("head", grammar::choices(&["none", "open", "filled"])),
                ("length", size.clone()),
                ("width", size),
            ],
            &["ends", "head", "length", "width"],
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = table(item, &["ends", "head", "length", "width"])?;
        let ends = ArrowEnds::parse_str(str_field(t, "ends")?)?;
        let head = ArrowHead::parse_str(str_field(t, "head")?)?;
        let length = num(
            t.get("length")
                .ok_or_else(|| invalid("arrow missing length"))?,
            "length",
        )?;
        let width = num(
            t.get("width")
                .ok_or_else(|| invalid("arrow missing width"))?,
            "width",
        )?;
        ArrowStyle::new(head, ends, length, width)
    }
}

// ── ScaleRef & ScaleGroup (shared between Plot and Canvas recipes) ───────────

impl Encode for ScaleRef {
    fn encode(&self) -> Value {
        let mut t = InlineTable::new();
        if !self.panel().is_root() {
            t.insert("panel", self.panel().encode());
        }
        if self.slot() != LayerSlot::Primary {
            t.insert("layer", self.slot().encode());
        }
        t.insert("channel", Value::from(self.channel().as_str()));
        if let Some(idx) = self.component_index() {
            t.insert("component", idx.encode());
        }
        Value::from(t)
    }
}

impl Codec for ScaleRef {
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = table(item, &["panel", "layer", "channel", "component"])?;
        let panel: PanelPath = field(t, "panel", Some(PanelPath::root()))?;
        let slot: LayerSlot = field(t, "layer", Some(LayerSlot::Primary))?;
        let ch = ScaleChannel::parse(str_field(t, "channel")?)?;
        let mut sref = ScaleRef::at(panel, slot, ch);
        if let Some(c) = t.get("component") {
            sref = sref.component(usize::decode(c, None)?);
        }
        Ok(sref)
    }

    fn schema(ctx: &mut Schema) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["channel"],
            "properties": {
                "panel": ctx.reference::<PanelPath>(),
                "layer": ctx.reference::<LayerSlot>(),
                "channel": grammar::choices(&[
                    "color", "point_color", "line_color", "fill_color", "edge_color", "text_color",
                    "size", "point_size", "width", "line_width",
                    "point_alpha", "line_alpha", "fill_alpha"
                ]),
                "component": ctx.reference::<usize>()
            }
        })
    }
}

pub(crate) fn encode_scale_groups(groups: &[ScaleGroup]) -> Value {
    let mut arr = Array::new();
    for g in groups {
        let mut t = InlineTable::new();
        t.insert("mode", Value::from(g.share.as_str()));
        let mut members = Array::new();
        for m in &g.members {
            members.push(m.encode());
        }
        t.insert("members", Value::from(members));
        arr.push(Value::from(t));
    }
    Value::from(arr)
}

pub(crate) fn decode_scale_groups(item: &Item) -> Result<Vec<ScaleGroup>> {
    let mut out = Vec::new();
    for it in array_items(item)? {
        let t = table(it, &["mode", "members"])?;
        let share = t
            .get("mode")
            .map(|m| parse_str_item(m, "mode", ScaleShare::parse))
            .transpose()?
            .unwrap_or(ScaleShare::Full);
        let members_it = t
            .get("members")
            .ok_or_else(|| invalid("scale_group missing 'members'"))?;
        let members = array_items(members_it)?
            .map(|member| ScaleRef::decode(member, None))
            .collect::<Result<Vec<_>>>()?;
        out.push(ScaleGroup { share, members });
    }
    Ok(out)
}

pub(crate) fn scale_groups_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["members"],
        "properties": {
            "mode": grammar::choices(&["full", "domain"]),
            "members": grammar::array(ctx.reference::<ScaleRef>())
        }
    }))
}

// ── SizeScale / WidthScale / ComponentColorScale / ColorChannel ──────────────

pub(super) fn encode_size_scale(s: &SizeScale) -> Result<Value> {
    let mut t = InlineTable::new();
    t.insert(
        "mode",
        Value::from(match s.mode() {
            SizeMode::Area => "area",
            SizeMode::Radius => "radius",
        }),
    );
    t.insert("range", pair_f64_encode(s.radius_range()));
    if let Some(dom) = s.get_domain() {
        t.insert("domain", pair_f64_encode(dom));
    }
    if let Some(unit) = s.get_domain_unit() {
        t.insert("domain_unit", crate::recipe::units::encode_unit(unit)?);
        if let Some(eq) = s.domain_relation {
            t.insert("domain_equivalency", eq.encode());
        }
    }
    Ok(Value::from(t))
}

pub(super) fn decode_size_scale(item: &Item) -> Result<SizeScale> {
    let t = table(
        item,
        &[
            "mode",
            "range",
            "domain",
            "domain_unit",
            "domain_equivalency",
        ],
    )?;
    let (r0, r1) = t
        .get("range")
        .map(|it| pair_f64_decode(it, "range"))
        .transpose()?
        .unwrap_or((2.0, 9.0));
    let mut s = match t.get("mode").and_then(Item::as_str).unwrap_or("area") {
        "area" => SizeScale::area(r0, r1)?,
        "radius" => SizeScale::radius(r0, r1)?,
        other => return Err(invalid(format!("unknown size scale mode {other:?}"))),
    };
    if let Some(d) = t.get("domain") {
        let (d0, d1) = pair_f64_decode(d, "domain")?;
        s = s.domain(d0, d1)?;
    }
    if let Some(item) = t.get("domain_unit") {
        s = s.domain_unit(crate::recipe::units::decode_unit(item)?)?;
    }
    if let Some(item) = t.get("domain_equivalency") {
        if s.get_domain_unit().is_none() {
            return Err(invalid("domain_equivalency requires a physical domain"));
        }
        s.domain_relation = Some(crate::units::Equivalency::decode(item, None)?);
    }
    Ok(s)
}

pub(super) fn encode_width_scale(s: &WidthScale) -> Result<Value> {
    let mut t = InlineTable::new();
    t.insert("range", pair_f64_encode(s.width_range()));
    if let Some(dom) = s.get_domain() {
        t.insert("domain", pair_f64_encode(dom));
    }
    if let Some(unit) = s.get_domain_unit() {
        t.insert("domain_unit", crate::recipe::units::encode_unit(unit)?);
        if let Some(eq) = s.domain_relation {
            t.insert("domain_equivalency", eq.encode());
        }
    }
    Ok(Value::from(t))
}

pub(super) fn decode_width_scale(item: &Item) -> Result<WidthScale> {
    let t = table(
        item,
        &["range", "domain", "domain_unit", "domain_equivalency"],
    )?;
    let (w0, w1) = t
        .get("range")
        .map(|it| pair_f64_decode(it, "range"))
        .transpose()?
        .unwrap_or((1.0, 5.0));
    let mut s = WidthScale::linear(w0, w1)?;
    if let Some(d) = t.get("domain") {
        let (d0, d1) = pair_f64_decode(d, "domain")?;
        s = s.domain(d0, d1)?;
    }
    if let Some(item) = t.get("domain_unit") {
        s = s.domain_unit(crate::recipe::units::decode_unit(item)?)?;
    }
    if let Some(item) = t.get("domain_equivalency") {
        if s.get_domain_unit().is_none() {
            return Err(invalid("domain_equivalency requires a physical domain"));
        }
        s.domain_relation = Some(crate::units::Equivalency::decode(item, None)?);
    }
    Ok(s)
}

fn encode_component_scale(scale: &ComponentColorScale) -> Result<Value> {
    let mut t = InlineTable::new();
    if let Some(lut) = scale.get_lut() {
        t.insert("kind", Value::from("table"));
        t.insert("rows", lut.rows().encode());
        t.insert("cols", lut.cols().encode());
        let mut entries = Array::new();
        for c in lut.entries() {
            entries.push(c.encode());
        }
        t.insert("entries", Value::from(entries));
        if let Some(samp) = scale.get_sampling() {
            t.insert("sampling", Value::from(samp.as_str()));
        }
        if let Some(sp) = scale.get_space() {
            t.insert("space", Value::from(sp.as_str()));
        }
        if let Some(hd) = scale.get_hue_direction() {
            t.insert("hue_direction", Value::from(hd.as_str()));
        }
        if let Some(gp) = scale.get_gamut() {
            t.insert("gamut", Value::from(gp.as_str()));
        }
        if let Some(sh) = scale.get_shape() {
            t.insert("shape", Value::from(sh.as_str()));
        }
        if let Some(out) = scale.get_outside() {
            let v = match out {
                OutsidePolicy::Clamp => Value::from("clamp"),
                OutsidePolicy::Color(c) => c.encode(),
            };
            t.insert("outside", v);
        }
        if let Some(m) = scale.get_missing() {
            t.insert("missing", m.encode());
        }
        let mut doms = InlineTable::new();
        for i in 0..2 {
            if let Some(d) = scale.get_component_domain(i) {
                let value = if let Some(unit) = d.get_unit() {
                    let mut fields = InlineTable::new();
                    fields.insert("domain", d.encode());
                    fields.insert("unit", crate::recipe::units::encode_unit(unit)?);
                    Value::from(fields)
                } else {
                    d.encode()
                };
                doms.insert(&i.to_string(), value);
            }
        }
        if !doms.is_empty() {
            t.insert("domains", Value::from(doms));
        }
        let mut norms = Array::new();
        for i in 0..2 {
            let n = scale
                .get_component_normalization(i)
                .cloned()
                .unwrap_or(Normalization::Linear);
            if !n.is_portable() {
                return Err(invalid(
                    "ComponentColorScale with non-portable custom normalization function cannot be exported in a portable recipe",
                ));
            }
            norms.push(n.encode());
        }
        t.insert("normalizations", Value::from(norms));
    } else if let Some(scales) = scale.get_scales() {
        t.insert("kind", Value::from("combine"));
        let mut arr = Array::new();
        for sc in scales {
            if !sc.is_portable() {
                return Err(invalid(
                    "ComponentColorScale combine member with non-portable normalization cannot be exported in a portable recipe",
                ));
            }
            arr.push(sc.try_encode(None)?);
        }
        t.insert("scales", Value::from(arr));
        if let Some(mode) = scale.get_combination() {
            t.insert("mode", Value::from(mode.as_str()));
        }
        if let Some(m) = scale.get_missing() {
            t.insert("missing", m.encode());
        }
    }
    let labels = scale.get_labels();
    if labels.iter().any(Option::is_some) {
        let mut arr = Array::new();
        for l in labels {
            match l {
                Some(s) => arr.push(Value::from(s.as_str())),
                None => arr.push(Value::from(false)),
            }
        }
        t.insert("labels", Value::from(arr));
    }
    Ok(Value::from(t))
}

fn decode_component_scale(item: &Item) -> Result<ComponentColorScale> {
    let Some(raw_tbl) = item.as_table_like() else {
        return Err(invalid("component color scale must be a table"));
    };
    let kind = str_field(raw_tbl, "kind")?;
    let t = match kind {
        "table" => table(
            item,
            &[
                "kind",
                "rows",
                "cols",
                "entries",
                "sampling",
                "space",
                "hue_direction",
                "gamut",
                "shape",
                "outside",
                "missing",
                "domains",
                "normalizations",
                "labels",
            ],
        )?,
        "combine" => table(item, &["kind", "scales", "mode", "missing", "labels"])?,
        other => return Err(invalid(format!("unknown component scale kind {other:?}"))),
    };
    let mut scale = match kind {
        "table" => {
            let rows: usize = field(t, "rows", None)?;
            let cols: usize = field(t, "cols", None)?;
            let entries_it = t
                .get("entries")
                .ok_or_else(|| invalid("table scale missing entries"))?;
            let entries = array_items(entries_it)?
                .map(|c| Color::decode(c, None))
                .collect::<Result<Vec<_>>>()?;
            let lut = ColorLut::new(rows, cols, entries)?;
            let mut sc = ComponentColorScale::table(lut)?;
            if let Some(samp) = t.get("sampling").and_then(Item::as_str) {
                sc = sc.sampling(match samp {
                    "cells" => TableSampling::Cells,
                    "bilinear" => TableSampling::Bilinear,
                    other => return Err(invalid(format!("unknown table sampling {other:?}"))),
                })?;
            }
            if let Some(sp_item) = t.get("space") {
                sc = sc.space(ColorSpace::decode(sp_item, None)?)?;
            }
            if let Some(hd) = t.get("hue_direction").and_then(Item::as_str) {
                sc = sc.hue_direction(match hd {
                    "shorter" => HueDirection::Shorter,
                    "longer" => HueDirection::Longer,
                    "increasing" => HueDirection::Increasing,
                    "decreasing" => HueDirection::Decreasing,
                    other => return Err(invalid(format!("unknown hue_direction {other:?}"))),
                })?;
            }
            if let Some(gp) = t.get("gamut").and_then(Item::as_str) {
                sc = sc.gamut(match gp {
                    "reduce_chroma" => GamutPolicy::ReduceChroma,
                    "clip_rgb" => GamutPolicy::ClipRgb,
                    "error" => GamutPolicy::Error,
                    other => return Err(invalid(format!("unknown gamut policy {other:?}"))),
                })?;
            }
            if let Some(sh) = t.get("shape").and_then(Item::as_str) {
                sc = sc.shape(match sh {
                    "square" => TableShape::Square,
                    "circle" => TableShape::Circle,
                    other => return Err(invalid(format!("unknown table shape {other:?}"))),
                })?;
            }
            if let Some(out) = t.get("outside") {
                let pol = match out.as_str() {
                    Some("clamp") => OutsidePolicy::Clamp,
                    _ => OutsidePolicy::Color(Color::decode(out, None)?),
                };
                sc = sc.outside(pol)?;
            }
            if let Some(doms) = t.get("domains").and_then(Item::as_table_like) {
                let domain = |it: &Item| {
                    if it.is_array() {
                        return ColorDomain::decode(it, None);
                    }
                    let fields = table(it, &["domain", "unit"])?;
                    let d: ColorDomain = field(fields, "domain", None)?;
                    let u = crate::recipe::units::decode_unit(
                        fields
                            .get("unit")
                            .ok_or_else(|| invalid("missing component domain unit"))?,
                    )?;
                    ColorDomain::exact(
                        crate::units::Quantity::new(d.minimum(), u.clone())?,
                        crate::units::Quantity::new(d.maximum(), u)?,
                    )
                };
                let d0 = doms.get("0").map(domain).transpose()?;
                let d1 = doms.get("1").map(domain).transpose()?;
                sc = sc.table_domains([d0, d1])?;
            }
            if let Some(norms) = t.get("normalizations") {
                let items = items_vec(norms)?;
                if items.len() != 2 {
                    return Err(invalid("table scale normalizations requires 2 elements"));
                }
                let n0 = Normalization::decode(items[0], None)?;
                let n1 = Normalization::decode(items[1], None)?;
                sc = sc.table_normalizations([n0, n1])?;
            }
            sc
        }
        "combine" => {
            let scales_it = t
                .get("scales")
                .ok_or_else(|| invalid("combine scale missing scales"))?;
            let scales = array_items(scales_it)?
                .map(|it| ContinuousColorScale::decode(it, None))
                .collect::<Result<Vec<_>>>()?;
            let mode = match t.get("mode").and_then(Item::as_str).unwrap_or("srgb_add") {
                "srgb_add" => ColorCombination::SrgbAdd,
                "srgb_sub" => ColorCombination::SrgbSub,
                other => return Err(invalid(format!("unknown combination mode {other:?}"))),
            };
            ComponentColorScale::combine(scales, mode)?
        }
        other => return Err(invalid(format!("unknown component scale kind {other:?}"))),
    };
    if let Some(m) = t.get("missing") {
        scale = scale.missing(Some(Color::decode(m, None)?));
    }
    if let Some(labs) = t.get("labels") {
        let vec = array_items(labs)?
            .map(|it| {
                if it.as_bool() == Some(false) {
                    return Ok(None);
                }
                let s = it
                    .as_str()
                    .ok_or_else(|| invalid("component scale label must be a string or false"))?;
                Ok(Some(s.to_owned()))
            })
            .collect::<Result<Vec<_>>>()?;
        scale = scale.labels(vec)?;
    }
    Ok(scale)
}

fn capture_color_input(
    capture: &mut Capture,
    values: &crate::NumericValues,
    role: &str,
    path: &str,
    explicit: bool,
) -> Result<Value> {
    let mut reference = capture.numeric(values, role, path)?;
    if explicit {
        // The channel itself carries the declaration, not the supplied column.
        reference
            .as_inline_table_mut()
            .expect("numeric input")
            .remove("observed_unit");
    }
    Ok(reference)
}

fn capture_color_channel(ch: &ColorChannel, capture: &mut Capture, path: &str) -> Result<Value> {
    let mut t = InlineTable::new();
    match ch {
        ColorChannel::Fixed(c) => {
            t.insert("kind", Value::from("fixed"));
            t.insert("color", c.encode());
        }
        ColorChannel::Literal(cols) => {
            t.insert("kind", Value::from("literal"));
            let mut arr = Array::new();
            for c in cols {
                arr.push(c.encode());
            }
            t.insert("colors", Value::from(arr));
        }
        ColorChannel::Numeric { values, unit } => {
            t.insert("kind", Value::from("numeric"));
            t.insert(
                "values",
                capture_color_input(
                    capture,
                    values,
                    "point_color",
                    &format!("{path}.values"),
                    unit.is_some(),
                )?,
            );
            if let Some(u) = unit {
                t.insert("unit", crate::recipe::units::encode_unit(u)?);
            }
        }
        ColorChannel::Categorical(cats) => {
            t.insert("kind", Value::from("categorical"));
            t.insert(
                "values",
                capture.category(cats, "point_color", &format!("{path}.values"))?,
            );
        }
        ColorChannel::Components {
            values,
            scale,
            units,
        } => {
            t.insert("kind", Value::from("components"));
            let mut vals_tbl = InlineTable::new();
            for (i, col) in values.iter().enumerate() {
                let key = format!("c{i}");
                vals_tbl.insert(
                    &key,
                    capture_color_input(
                        capture,
                        col,
                        &format!("point_color_{i}"),
                        &format!("{path}.values.{key}"),
                        units[i].is_some(),
                    )?,
                );
            }
            t.insert("values", Value::from(vals_tbl));
            t.insert("scale", encode_component_scale(scale)?);
            if units.iter().any(Option::is_some) {
                let mut uarr = Array::new();
                for u in units {
                    match u {
                        Some(s) => uarr.push(crate::recipe::units::encode_unit(s)?),
                        None => uarr.push(Value::from(false)),
                    }
                }
                t.insert("units", Value::from(uarr));
            }
        }
    }
    Ok(Value::from(t))
}

type BuildColorChannel = Box<dyn FnOnce(&mut Resolver<'_>) -> Result<ColorChannel>>;

fn read_color_channel(
    item: &Item,
    path: &str,
    plot_path: &str,
    domain: &str,
    rectangular: bool,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<BuildColorChannel> {
    let t = table_checked(item, |k| {
        matches!(
            k,
            "kind" | "color" | "colors" | "values" | "unit" | "scale" | "units" | "binding"
        )
    })?;
    match str_field(t, "kind")? {
        "fixed" => {
            let c: Color = field(t, "color", None)?;
            Ok(Box::new(move |_| Ok(ColorChannel::Fixed(c))))
        }
        "literal" => {
            let cols = array_items(
                t.get("colors")
                    .ok_or_else(|| invalid("literal color channel missing colors"))?,
            )?
            .map(|c| Color::decode(c, None))
            .collect::<Result<Vec<_>>>()?;
            Ok(Box::new(move |_| Ok(ColorChannel::Literal(cols))))
        }
        "numeric" => {
            let group = Group::new(
                item,
                &["kind", "values", "unit", "binding"],
                path,
                domain,
                fallback,
                requirements,
            )?;
            let mut group = if rectangular {
                group.rectangular(plot_path)
            } else {
                group
            };
            let unit = t
                .get("unit")
                .map(crate::recipe::units::decode_unit)
                .transpose()?;
            let req = group.scale_input("values", unit.as_ref())?;
            Ok(Box::new(move |r| {
                let nv = req.numeric(r)?;
                let mut ch = ColorChannel::numeric(nv);
                if let Some(u) = unit {
                    ch = ch.unit(u)?;
                }
                Ok(ch)
            }))
        }
        "categorical" => {
            let group = Group::new(
                item,
                &["kind", "values", "binding"],
                path,
                domain,
                fallback,
                requirements,
            )?;
            let mut group = if rectangular {
                group.rectangular(plot_path)
            } else {
                group
            };
            let req = group.required("values", BindingValueType::Category)?;
            Ok(Box::new(move |r| {
                Ok(ColorChannel::categorical(req.category(r)?))
            }))
        }
        "components" => {
            let ch_binding = match t.get("binding") {
                Some(b) => Some(
                    b.as_str()
                        .ok_or_else(|| invalid("binding name must be a string"))?,
                ),
                None => fallback,
            };
            let scale = decode_component_scale(
                t.get("scale")
                    .ok_or_else(|| invalid("components color channel missing scale"))?,
            )?;
            let units: Option<Vec<Option<crate::units::Unit>>> = t
                .get("units")
                .map(|u| {
                    array_items(u)?
                        .map(|s| {
                            if s.as_bool() == Some(false) {
                                return Ok(None);
                            }
                            crate::recipe::units::decode_unit(s).map(Some)
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?;
            let vals_it = t
                .get("values")
                .ok_or_else(|| invalid("components color channel missing values"))?;
            let arity = scale.arity();
            let keys: Vec<String> = (0..arity).map(|i| format!("c{i}")).collect();
            let mut allowed: Vec<&str> = keys.iter().map(String::as_str).collect();
            allowed.push("binding");
            let group = Group::new(
                vals_it,
                &allowed,
                &format!("{path}.values"),
                domain,
                ch_binding,
                requirements,
            )?;
            let mut group = if rectangular {
                group.rectangular(plot_path)
            } else {
                group
            };
            let mut reqs = Vec::with_capacity(arity);
            for (i, key) in keys.iter().enumerate() {
                let unit = units
                    .as_deref()
                    .and_then(|u| u.get(i))
                    .and_then(Option::as_ref);
                reqs.push(group.scale_input(key, unit)?);
            }
            Ok(Box::new(move |r| {
                let cols = reqs
                    .into_iter()
                    .map(|q| q.numeric(r))
                    .collect::<Result<Vec<_>>>()?;
                let mut ch = ColorChannel::components(cols, scale)?;
                if let Some(u) = units {
                    ch = ch.component_units(u)?;
                }
                Ok(ch)
            }))
        }
        other => Err(invalid(format!("unknown color channel kind {other:?}"))),
    }
}

// ── Shared Axis / Element / AuthoredLayer portable codecs ────────────────────

struct PendingAxis {
    role: BindingRequirement,
    axis_type: String,
    duration_unit: crate::data::DurationUnit,
}

impl PendingAxis {
    fn read_optional(
        group: &mut Group<'_, '_>,
        name: &str,
        type_field: &str,
        unit_field: &str,
    ) -> Result<Option<Self>> {
        let has_value = group.fields.get(name).is_some();
        let has_type = group.fields.get(type_field).is_some();
        let has_unit = group.fields.get(unit_field).is_some();
        if !has_value {
            if group.fields.get(&format!("{name}_cf_time")).is_some() {
                return Err(invalid(format!("{name}_cf_time requires {name}")));
            }
            if has_type {
                return Err(invalid(format!("{type_field} requires {name}")));
            }
            if has_unit {
                return Err(invalid(format!("{unit_field} requires {name}")));
            }
            return Ok(None);
        }
        let axis_type: String = field(group.fields, type_field, Some("numeric".to_owned()))?;
        let value_type = crate::recipe::plot_input::axis_binding_type(&axis_type, true)?;
        let duration_unit =
            crate::recipe::plot_input::read_duration_unit(group.fields, unit_field, &axis_type)?;
        let role = group.required(name, value_type)?;
        Ok(Some(Self {
            role,
            axis_type,
            duration_unit,
        }))
    }

    fn read_required(
        group: &mut Group<'_, '_>,
        name: &str,
        type_field: &str,
        unit_field: &str,
    ) -> Result<Self> {
        Self::read_optional(group, name, type_field, unit_field)?
            .ok_or_else(|| invalid(format!("missing required axis field {name:?}")))
    }

    fn resolve(self, resolver: &mut Resolver<'_>) -> Result<AxisValues> {
        crate::recipe::plot_input::resolve_axis(
            &self.role,
            &self.axis_type,
            self.duration_unit,
            resolver,
        )
    }
}

struct PendingCrossbarElement {
    template: Element,
    x: Option<PendingAxis>,
    lower: Option<BindingRequirement>,
    middle: Option<BindingRequirement>,
    upper: Option<BindingRequirement>,
    notch_lower: Option<BindingRequirement>,
    notch_upper: Option<BindingRequirement>,
    body_width: Option<crate::recipe::bar_controls::WidthPlan>,
}

struct PendingMarkersElement {
    template: Element,
    x: PendingAxis,
    y: PendingAxis,
    source_rows: Option<BindingRequirement>,
    symbol: Box<PendingElement>,
}

enum PendingPixelSource {
    Scalar {
        values: Box<BindingRequirement>,
        color_scale: Box<Option<ContinuousColorScale>>,
        stage: InterpolationStage,
        missing_color: Color,
    },
    Rgba8 {
        pixels: BindingRequirement,
    },
    Components {
        components: Vec<BindingRequirement>,
        scale: ComponentColorScale,
    },
}

struct PendingPixelImage {
    template: Element,
    extent: Option<(f64, f64, f64, f64)>,
    origin: ImageOrigin,
    sampling: ImageSampling,
    source: PendingPixelSource,
}

enum PendingAssetSource {
    Path(std::path::PathBuf),
    Bound(Box<BindingRequirement>),
}

enum PendingElement {
    Paths(Box<PendingElement>, paths::ElementPaths),
    Edited(Box<PendingElement>, Vec<local::Edits>),
    Static(Box<Element>),
    Group {
        template: Box<Element>,
        children: Vec<PendingElement>,
    },
    ImageAsset {
        template: Box<Element>,
        source: PendingAssetSource,
        width: Option<f64>,
        height: Option<f64>,
        rendering: crate::composition::ImageRendering,
    },
    Markers(Box<PendingMarkersElement>),
    Crossbar(Box<PendingCrossbarElement>),
    PixelImage(Box<PendingPixelImage>),
    Frozen {
        template: Box<Element>,
        requirement: Box<BindingRequirement>,
    },
}

impl PendingElement {
    fn build(self, resolver: &mut Resolver<'_>) -> Result<Element> {
        match self {
            Self::Static(el) => Ok(*el),
            Self::Edited(base, edits) => {
                let mut element = base.build(resolver)?;
                for edit in edits {
                    edit.install(&mut element, resolver)?;
                }
                Ok(element)
            }
            Self::Paths(base, paths) => {
                let mut element = base.build(resolver)?;
                paths.apply(resolver, &mut element)?;
                Ok(element)
            }
            Self::Group {
                mut template,
                children,
            } => {
                let kids = children
                    .into_iter()
                    .map(|child| child.build(resolver))
                    .collect::<Result<Vec<_>>>()?;
                template.kind = ElementKind::Group { children: kids };
                Ok(*template)
            }
            Self::ImageAsset {
                mut template,
                source,
                width,
                height,
                rendering,
            } => {
                let asset = match source {
                    PendingAssetSource::Path(path) => resolver.asset_path(&path)?,
                    PendingAssetSource::Bound(requirement) => {
                        match requirement.content(resolver)?.0 {
                            crate::composition::DeclaredContent::Fixed(
                                crate::composition::FixedSource::Image(asset),
                            ) => asset,
                            _ => {
                                unreachable!("Resolver::content validated BindingValueType::Asset")
                            }
                        }
                    }
                };
                template.kind = ElementKind::ImageAsset {
                    asset,
                    width,
                    height,
                    rendering,
                };
                Ok(*template)
            }
            Self::Markers(boxed) => {
                let PendingMarkersElement {
                    mut template,
                    x,
                    y,
                    source_rows,
                    symbol,
                } = *boxed;
                let x_vals = x.resolve(resolver)?;
                let y_vals = y.resolve(resolver)?;
                let sr_vals = source_rows
                    .map(|req| req.source_rows(resolver))
                    .transpose()?;
                if let Some(sr) = &sr_vals {
                    if sr.len() != x_vals.len() {
                        return Err(invalid(format!(
                            "markers source_rows length {} does not match x length {}",
                            sr.len(),
                            x_vals.len()
                        )));
                    }
                }
                let sym = symbol.build(resolver)?;
                let mut built = Element::markers(x_vals, y_vals, sym)?;
                if let ElementKind::Markers {
                    ref mut source_rows,
                    ..
                } = built.kind
                {
                    *source_rows = sr_vals;
                }
                template.kind = built.kind;
                Ok(template)
            }
            Self::Crossbar(boxed) => {
                let PendingCrossbarElement {
                    mut template,
                    x,
                    lower,
                    middle,
                    upper,
                    notch_lower,
                    notch_upper,
                    body_width,
                } = *boxed;
                if let ElementKind::Crossbar { spec } = &mut template.kind {
                    spec.x = x.map(|axis| axis.resolve(resolver)).transpose()?;
                    spec.lower = lower.map(|req| req.numeric(resolver)).transpose()?;
                    spec.middle = middle.map(|req| req.numeric(resolver)).transpose()?;
                    spec.upper = upper.map(|req| req.numeric(resolver)).transpose()?;
                    spec.notch_lower = notch_lower.map(|req| req.numeric(resolver)).transpose()?;
                    spec.notch_upper = notch_upper.map(|req| req.numeric(resolver)).transpose()?;
                    if let Some(plan) = body_width {
                        spec.body_width = Some(plan.resolve(resolver)?);
                    }
                    spec.validate_inline_lengths()?;
                }
                Ok(template)
            }
            Self::PixelImage(boxed) => {
                let PendingPixelImage {
                    mut template,
                    extent,
                    origin,
                    sampling,
                    source,
                } = *boxed;
                let mut pixels = match source {
                    PendingPixelSource::Scalar {
                        values,
                        color_scale,
                        stage,
                        missing_color,
                    } => {
                        let (rows, cols, flat, info) = resolver
                            .with_nested_layer(|r| r.pixel_rectangle(&values.reference))
                            .map_err(|error| values.context(error))?;
                        let mut pd = PixelData::scalar(cols, rows, flat)
                            .map_err(|error| values.context(error))?
                            .with_source(info)
                            .interpolation_stage(stage)?
                            .missing_color(missing_color)?;
                        if let Some(scale) = *color_scale {
                            pd = pd.color_scale(scale)?;
                        }
                        pd
                    }
                    PendingPixelSource::Rgba8 { pixels } => {
                        let (width, height, bytes, info) = resolver
                            .rgba8(&pixels.reference)
                            .map_err(|error| pixels.context(error))?;
                        PixelData::rgba8(width, height, bytes)
                            .map_err(|error| pixels.context(error))?
                            .with_source(info)
                    }
                    PendingPixelSource::Components { components, scale } => {
                        let mut grids = Vec::with_capacity(components.len());
                        let mut sources = Vec::with_capacity(components.len());
                        for req in &components {
                            let (rows, cols, flat, info) = resolver
                                .with_nested_layer(|r| r.pixel_rectangle(&req.reference))
                                .map_err(|error| req.context(error))?;
                            grids.push((rows, cols, flat));
                            sources.push(Some(info));
                        }
                        PixelData::components(grids, scale)?.with_component_sources(sources)
                    }
                };
                if let Some((x0, x1, y0, y1)) = extent {
                    pixels = pixels.extent(x0, x1, y0, y1)?;
                }
                pixels = pixels.origin(origin).sampling(sampling);
                template.kind = ElementKind::PixelImage { pixels };
                Ok(template)
            }
            Self::Frozen {
                mut template,
                requirement,
            } => {
                let content = requirement.content(resolver)?;
                let mut fragment = match content.0 {
                    crate::composition::DeclaredContent::Drawn(piece) => piece,
                    crate::composition::DeclaredContent::Fixed(
                        crate::composition::FixedSource::Frozen { .. }
                        | crate::composition::FixedSource::Empty,
                    ) => {
                        return Err(requirement.context(invalid(
                            "frozen element binding requires a DrawnElement fragment, not a full Output or Composite",
                        )));
                    }
                    _ => unreachable!("Resolver::content validated BindingValueType::Frozen"),
                };
                fragment.set_source_info(content.1);
                template.kind = ElementKind::Frozen { fragment };
                Ok(*template)
            }
        }
    }
}

// A tile may enter another element through any paint (including a text
// frame or a dash gap). Check cancellation and leave room for the large
// element match on each descent, both during capture and native readback.
fn nested_element<T>(visit: impl FnOnce() -> Result<T>) -> Result<T> {
    crate::operation::check()?;
    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, visit)
}

fn capture_element(
    el: &Element,
    plot: Option<&PlotDescription>,
    capture: Option<&mut Capture>,
    writer: Writer<'_>,
    path: &str,
    local: bool,
) -> Result<Value> {
    nested_element(|| capture_element_body(el, plot, capture, writer, path, local))
}

fn capture_element_body(
    el: &Element,
    plot: Option<&PlotDescription>,
    mut capture: Option<&mut Capture>,
    mut writer: Writer<'_>,
    path: &str,
    local: bool,
) -> Result<Value> {
    if !local && el.has_component_layout() {
        return Err(invalid(format!(
            "{path}: non-portable responsive Element group layout cannot be exported in a portable recipe"
        )));
    }
    let mut t = InlineTable::new();
    if let Some(refs) = &el.references {
        super::anchor_units::write(
            &mut t,
            &refs.geometry,
            (&refs.at, refs.at_relations),
            (&refs.clip, refs.clip_relations),
        )?;
    }
    match &el.kind {
        ElementKind::Connector { .. } => {
            return Err(invalid(format!(
                "{path}: a layout connector belongs in the owning plot.connectors or canvas.connectors, not a scientific layer"
            )))
        }
        ElementKind::Guide { guide } => {
            // Never turn an unexportable facet selector into a broadcast.
            if let Some(target) = guide.get_target() {
                target.check_portable().map_err(|e| e.with_prefix(path))?;
            }
            t.insert("kind", Value::from("guide"));
            t.insert("guide", guide.encode_field(writer.as_deref_mut(), "guide")?);
        }
        ElementKind::Point { x, y } => {
            t.insert("kind", Value::from("point"));
            if let Some(xs) = x {
                t.insert("x", vec_f64_encode(xs));
            }
            if let Some(ys) = y {
                t.insert("y", vec_f64_encode(ys));
            }
        }
        ElementKind::Line { x, y, connection } => {
            t.insert("kind", Value::from("line"));
            if let Some(xs) = x {
                t.insert("x", vec_f64_encode(xs));
            }
            if let Some(ys) = y {
                t.insert("y", vec_f64_encode(ys));
            }
            if let Some(connection) = connection {
                t.insert("connection", connection.try_encode(None)?);
            }
        }
        ElementKind::Bracket { spec } => {
            t.insert("kind", Value::from("bracket"));
            if let Some(pair) = &spec.endpoints {
                let mut endpoints = Array::new();
                for position in pair {
                    endpoints.push(position.encode());
                }
                t.insert("endpoints", Value::from(endpoints));
            }
            if spec.shape != BracketShape::default() {
                t.insert("shape", spec.shape.encode());
            }
            if spec.side != BracketSide::default() {
                t.insert("side", spec.side.encode());
            }
            if let Some(depth) = spec.bracket_depth_px {
                ElementEdit::bracket_depth_px(depth)?;
                t.insert("bracket_depth_px", depth.encode());
            }
            if let Some(offset) = spec.bracket_offset_px {
                ElementEdit::bracket_offset_px(offset)?;
                t.insert("bracket_offset_px", offset.encode());
            }
            if spec.text != Text::UNSET {
                let owner = format!("{path}.text");
                if spec.text.is_provided() {
                    spec.text.validate_recipe_text(&owner)?;
                }
                t.insert(
                    "text",
                    spec.text.encode_field(writer.as_deref_mut(), &owner)?,
                );
            }
        }
        ElementKind::Segment { x0, y0, x1, y1 } => {
            t.insert("kind", Value::from("segment"));
            if let Some(v) = x0 {
                t.insert("x0", vec_f64_encode(v));
            }
            if let Some(v) = y0 {
                t.insert("y0", vec_f64_encode(v));
            }
            if let Some(v) = x1 {
                t.insert("x1", vec_f64_encode(v));
            }
            if let Some(v) = y1 {
                t.insert("y1", vec_f64_encode(v));
            }
        }
        ElementKind::Path { path } => {
            t.insert("kind", Value::from("path"));
            t.insert("path", encode_path2d(path));
        }
        ElementKind::Arc {
            cx,
            cy,
            radius,
            start,
            end,
            is_sweep,
            unit,
        } => {
            t.insert("kind", Value::from("arc"));
            if let Some(v) = cx {
                t.insert("cx", vec_f64_encode(v));
            }
            if let Some(v) = cy {
                t.insert("cy", vec_f64_encode(v));
            }
            if let Some(v) = radius {
                t.insert("radius", vec_f64_encode(v));
            }
            if let Some(v) = start {
                t.insert("start", vec_f64_encode(v));
            }
            if let Some(v) = end {
                t.insert("end", vec_f64_encode(v));
            }
            t.insert("is_sweep", Value::from(*is_sweep));
            t.insert("unit", Value::from(unit.as_str()));
        }
        ElementKind::Curve {
            x0,
            y0,
            x1,
            y1,
            shape,
        } => {
            t.insert("kind", Value::from("curve"));
            if let Some(v) = x0 {
                t.insert("x0", vec_f64_encode(v));
            }
            if let Some(v) = y0 {
                t.insert("y0", vec_f64_encode(v));
            }
            if let Some(v) = x1 {
                t.insert("x1", vec_f64_encode(v));
            }
            if let Some(v) = y1 {
                t.insert("y1", vec_f64_encode(v));
            }
            insert_curve(&mut t, *shape);
        }
        ElementKind::Rect {
            x,
            y,
            width,
            height,
        } => {
            t.insert("kind", Value::from("rect"));
            t.insert("x", x.encode());
            t.insert("y", y.encode());
            t.insert("width", width.encode());
            t.insert("height", height.encode());
        }
        ElementKind::Rects => {
            t.insert("kind", Value::from("rects"));
        }
        ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
            shapes::encode(geometry, &mut t)?;
        }
        ElementKind::Ribbon { x, lower, upper } => {
            t.insert("kind", Value::from("ribbon"));
            if let Some(v) = x {
                t.insert("x", vec_f64_encode(v));
            }
            if let Some(v) = lower {
                t.insert("lower", vec_f64_encode(v));
            }
            if let Some(v) = upper {
                t.insert("upper", vec_f64_encode(v));
            }
        }
        ElementKind::Crossbar { spec } => {
            t.insert("kind", Value::from("crossbar"));
            if spec.has_inline_data() {
                let Some(cap) = capture.as_deref_mut() else {
                    return Err(invalid(
                        "inline crossbar element cannot be encoded inside a decorative tile paint",
                    ));
                };
                if let Some(x) = &spec.x {
                    crate::recipe::plot_input::capture_axis_at(
                        x,
                        "x",
                        "x_type",
                        "x_cf_time",
                        &mut t,
                        cap,
                    )?;
                }
                if let Some(v) = &spec.lower {
                    t.insert("lower", cap.numeric(v, "lower", &format!("{path}.lower"))?);
                }
                if let Some(v) = &spec.middle {
                    t.insert(
                        "middle",
                        cap.numeric(v, "middle", &format!("{path}.middle"))?,
                    );
                }
                if let Some(v) = &spec.upper {
                    t.insert("upper", cap.numeric(v, "upper", &format!("{path}.upper"))?);
                }
                if let Some(v) = &spec.notch_lower {
                    t.insert(
                        "notch_lower",
                        cap.numeric(v, "notch_lower", &format!("{path}.notch_lower"))?,
                    );
                }
                if let Some(v) = &spec.notch_upper {
                    t.insert(
                        "notch_upper",
                        cap.numeric(v, "notch_upper", &format!("{path}.notch_upper"))?,
                    );
                }
            }
            if spec.orientation != crate::coordinates::Orientation::Vertical {
                t.insert("orientation", Value::from(spec.orientation.name()));
            }
            if let Some(width) = &spec.body_width {
                if let Some(cap) = capture {
                    t.insert(
                        "body_width",
                        crate::recipe::bar_controls::capture_width(
                            width,
                            &format!("{path}.body_width"),
                            "body_width",
                            cap,
                        )?,
                    );
                } else {
                    return Err(invalid(
                        "crossbar body_width cannot be encoded inside a decorative tile paint",
                    ));
                }
            }
            if (spec.notch_width_ratio - crate::elements::DEFAULT_NOTCH_WIDTH_RATIO).abs() > 1e-12 {
                t.insert("notch_width_ratio", spec.notch_width_ratio.encode());
            }
            if !spec.notches_enabled {
                t.insert("notches_enabled", Value::from(false));
            }
            match &spec.middle_stroke {
                StyleOverride::Set(st) => {
                    t.insert("middle_stroke", encode_stroke(st, None)?);
                }
                StyleOverride::Disabled => {
                    t.insert("middle_stroke", Value::from("none"));
                }
                StyleOverride::Inherited => {}
            }
            if let Some(vis) = spec.middle_visible {
                t.insert("middle_visible", Value::from(vis));
            }
            if let Some(pos) = &spec.position {
                t.insert("position", pos.try_encode(writer.as_deref_mut())?);
            }
        }
        ElementKind::Text { text, .. } | ElementKind::PathText { text, .. } => {
            if let ElementKind::PathText { guide, .. } = &el.kind {
                t.insert("kind", path_text::KIND.into());
                t.insert(
                    "guide",
                    path_text::encode(guide, plot)
                        .map_err(|e| e.with_prefix(&format!("{path}.guide")))?,
                );
            } else {
                t.insert(
                    "kind",
                    if el.role() == ElementRole::PanelTag {
                        "panel_tag"
                    } else {
                        "text"
                    }
                    .into(),
                );
                if let Some(position) = el.get_at() {
                    t.insert("text_position", position.encode());
                }
            }
            text.validate_recipe_text(path)?;
            t.insert("text", text.encode_field(writer.as_deref_mut(), path)?);
        }
        ElementKind::Group { children } => {
            t.insert("kind", Value::from("group"));
            let mut arr = Array::new();
            for (i, ch) in children.iter().enumerate() {
                arr.push(capture_element(
                    ch,
                    plot,
                    capture.as_deref_mut(),
                    writer.as_deref_mut(),
                    &format!("{path}.children[{i}]"),
                local,
                )?);
            }
            t.insert("children", Value::from(arr));
        }
        ElementKind::Markers {
            x,
            y,
            source_rows,
            symbol,
        } => {
            let Some(cap) = capture else {
                return Err(invalid(
                    "data-bound markers element cannot be encoded inside a decorative tile paint",
                ));
            };
            t.insert("kind", Value::from("markers"));
            crate::recipe::plot_input::capture_axis_at(
                x,
                "x",
                "x_type",
                &format!("{path}.x"),
                &mut t,
                cap,
            )?;
            crate::recipe::plot_input::capture_axis_at(
                y,
                "y",
                "y_type",
                &format!("{path}.y"),
                &mut t,
                cap,
            )?;
            if let Some(sr) = source_rows {
                t.insert(
                    "source_rows",
                    cap.rows(sr, "source_rows", &format!("{path}.source_rows"))?,
                );
            }
            t.insert(
                "symbol",
                capture_element(
                    symbol,
                    None,
                    Some(cap),
                    writer.as_deref_mut(),
                    &format!("{path}.symbol"),
                false,
                )?,
            );
        }
        ElementKind::Custom { .. } => {
            return Err(invalid(format!("{path}: non-portable Element.custom callback cannot be exported in a portable recipe")));
        }
        ElementKind::ImageAsset {
            asset,
            width,
            height,
            rendering,
        } => {
            t.insert("kind", Value::from("image_asset"));
            if let Some(asset_path) = asset.source_path() {
                let path_str = asset_path.to_str().ok_or_else(|| {
                    invalid("ImageAsset path must be valid UTF-8 for portable recipes")
                })?;
                t.insert("asset", Value::from(path_str));
            } else if let Some(cap) = capture {
                t.insert("asset", cap.independent("asset"));
            } else {
                return Err(invalid(
                    "non-portable in-memory ImageAsset without a local path cannot be encoded inside a decorative tile paint",
                ));
            }
            if let Some(w) = width {
                t.insert("width", w.encode());
            }
            if let Some(h) = height {
                t.insert("height", h.encode());
            }
            if *rendering == crate::composition::ImageRendering::CrispEdges {
                t.insert("rendering", Value::from("crisp-edges"));
            }
        }
        ElementKind::PixelImage { pixels } => {
            let Some(cap) = capture else {
                return Err(invalid(
                    "data-bound pixel_image element cannot be encoded inside a decorative tile paint",
                ));
            };
            t.insert("kind", Value::from("pixel_image"));
            let encode_extent = |t: &mut InlineTable, extent: Option<(f64, f64, f64, f64)>| {
                if let Some((x0, x1, y0, y1)) = extent {
                    let mut arr = Array::new();
                    arr.push(x0);
                    arr.push(x1);
                    arr.push(y0);
                    arr.push(y1);
                    t.insert("extent", Value::from(arr));
                }
            };
            match pixels {
                PixelData::Scalar {
                    width,
                    height,
                    values,
                    color_scale,
                    extent,
                    origin,
                    sampling,
                    stage,
                    missing_color,
                    source,
                } => {
                    t.insert("mode", Value::from("scalar"));
                    t.insert(
                        "values",
                        cap.pixel_rectangle(
                            *width,
                            *height,
                            values,
                            source.as_ref(),
                            "values",
                            &format!("{path}.values"),
                        )?,
                    );
                    encode_extent(&mut t, *extent);
                    if *origin != ImageOrigin::Upper {
                        t.insert("origin", Value::from(origin.as_str()));
                    }
                    if *sampling != ImageSampling::Nearest {
                        t.insert("sampling", Value::from(sampling.as_str()));
                    }
                    if *stage != InterpolationStage::Rgba {
                        t.insert("stage", Value::from(stage.as_str()));
                    }
                    if let Some(scale) = color_scale {
                        if !scale.is_portable() {
                            return Err(invalid(format!(
                                "{path}.color_scale: non-portable custom normalization callback cannot be exported in a portable recipe"
                            )));
                        }
                        t.insert("color_scale", scale.try_encode(None)?);
                    }
                    if *missing_color != Color::TRANSPARENT {
                        t.insert("missing_color", missing_color.encode());
                    }
                }
                PixelData::Rgba8 {
                    extent,
                    origin,
                    sampling,
                    source,
                    ..
                } => {
                    t.insert("mode", Value::from("rgba8"));
                    let reference = if let Some(origin_info) = source.as_ref() {
                        cap.content_reference(origin_info, "pixels", &format!("{path}.pixels"))?
                    } else {
                        cap.independent("pixels")
                    };
                    t.insert("pixels", reference);
                    encode_extent(&mut t, *extent);
                    if *origin != ImageOrigin::Upper {
                        t.insert("origin", Value::from(origin.as_str()));
                    }
                    if *sampling != ImageSampling::Nearest {
                        t.insert("sampling", Value::from(sampling.as_str()));
                    }
                }
                PixelData::Components {
                    width,
                    height,
                    components,
                    scale,
                    extent,
                    origin,
                    sampling,
                    sources,
                } => {
                    t.insert("mode", Value::from("components"));
                    let mut comp_tbl = InlineTable::new();
                    for (idx, grid) in components.iter().enumerate() {
                        let key = format!("c{idx}");
                        let src = sources.get(idx).and_then(Option::as_ref);
                        comp_tbl.insert(
                            key.as_str(),
                            cap.pixel_rectangle(
                                *width,
                                *height,
                                grid,
                                src,
                                &key,
                                &format!("{path}.components.{key}"),
                            )?,
                        );
                    }
                    t.insert("components", Value::InlineTable(comp_tbl));
                    t.insert(
                        "scale",
                        encode_component_scale(scale)
                            .map_err(|error| error.with_prefix(&format!("{path}.scale")))?,
                    );
                    encode_extent(&mut t, *extent);
                    if *origin != ImageOrigin::Upper {
                        t.insert("origin", Value::from(origin.as_str()));
                    }
                    if *sampling != ImageSampling::Nearest {
                        t.insert("sampling", Value::from(sampling.as_str()));
                    }
                }
            }
        }
        ElementKind::Frozen { fragment } => {
            let Some(cap) = capture else {
                return Err(invalid(
                    "frozen element cannot be encoded inside a decorative tile paint",
                ));
            };
            t.insert("kind", Value::from("frozen"));
            let reference = if let Some(origin_info) = fragment.source_info() {
                cap.content_reference(origin_info, "frozen", &format!("{path}.frozen"))?
            } else {
                cap.independent("frozen")
            };
            t.insert("frozen", reference);
        }
    }
    if let Some(name) = &el.name {
        t.insert("name", Value::from(name.as_str()));
    }
    if local {
        local::capture_fields(el, &mut t, writer.as_deref_mut(), path)?;
    }
    capture_appearance(el, &mut t, writer).map_err(|e| e.with_prefix(path))?;
    if let Some(tf) = &el.transform {
        t.insert("transform", encode_transform(tf));
    }
    if let Some(cl) = &el.clip {
        t.insert("clip", encode_clip(cl));
    }
    if let Some((pt, ref tf)) = el.at {
        let mut at_t = InlineTable::new();
        at_t.insert("point", pair_f64_encode(pt));
        at_t.insert("transform", encode_transform(tf));
        t.insert("at", Value::from(at_t));
    }
    if let Some(anc) = el.anchor {
        t.insert("anchor", anc.encode());
    }
    if let Some(off) = el.offset {
        t.insert("offset", pair_f64_encode(off));
    }
    if let Some(rot) = el.rotation {
        t.insert("rotation", rot.encode());
    }
    if let Some(vp) = el.viewport {
        t.insert("viewport", vp.encode());
    }
    let default_range_effect = matches!(
        el.kind,
        ElementKind::ImageAsset { .. } | ElementKind::PathText { .. }
    )
    .then_some(crate::elements::GuideRangeEffect::Exclude);
    if el.range_effect != default_range_effect {
        if let Some(eff) = el.range_effect {
            let label = match eff {
                crate::elements::GuideRangeEffect::Include => "include",
                crate::elements::GuideRangeEffect::Exclude => "exclude",
            };
            t.insert("range_effect", Value::from(label));
        }
    }
    if el.get_guide().is_some() {
        if let Some((field, _)) = t
            .iter()
            .find(|(key, _)| !GUIDE_ELEMENT_FIELDS.contains(key))
        {
            return Err(invalid(format!("{path}: unsupported guide field {field}")));
        }
    }
    Ok(Value::from(t))
}

fn capture_appearance(el: &Element, t: &mut InlineTable, mut writer: Writer<'_>) -> Result<()> {
    Compositing::from(el).insert(t);
    match &el.fill {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("fill", Value::from(false));
        }
        StyleOverride::Set(p) => {
            t.insert("fill", p.try_encode(writer.as_deref_mut())?);
        }
    }
    match &el.stroke {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("stroke", Value::from(false));
        }
        StyleOverride::Set(s) => {
            t.insert("stroke", s.try_encode(writer.as_deref_mut())?);
        }
    }
    if let Some(fr) = el.fill_rule {
        t.insert("fill_rule", Value::from(fr.as_str()));
    }
    if let Some(ps) = &el.point_shape {
        t.insert("point_shape", ps.encode());
    }
    if let Some(pr) = el.point_radius {
        t.insert("point_radius", pr.encode());
    }
    match &el.point_outline {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("point_outline", Value::from(false));
        }
        StyleOverride::Set(s) => {
            t.insert("point_outline", s.try_encode(writer.as_deref_mut())?);
        }
    }
    if !el.path_effects.is_empty() {
        t.insert(
            "path_effects",
            encode_path_effects(&el.path_effects, writer)?,
        );
    }
    if let Some(ar) = el.arrow {
        t.insert("arrow", ar.encode());
    }
    Ok(())
}

fn admits_element_color(kind: &str, field: &str, local: bool) -> bool {
    matches!(kind, "point" | "line" | "ribbon" | "crossbar")
        || (!local && kind == "segment" && field == "line_color")
}

const GUIDE_ELEMENT_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "guide",
    "name",
    "visible",
    "fill",
    "stroke",
    "fill_rule",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "path_effects",
    "offset",
    "range_effect",
];

const CROSSBAR_ELEMENT_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "binding",
    "name",
    "visible",
    "x",
    "x_type",
    "x_cf_time",
    "x_duration_unit",
    "lower",
    "middle",
    "upper",
    "notch_lower",
    "notch_upper",
    "orientation",
    "body_width",
    "notch_width_ratio",
    "notches_enabled",
    "middle_stroke",
    "middle_visible",
    "position",
    "mappings",
    "fill",
    "fill_color",
    "line_color",
    "point_color",
    "stroke",
    "fill_rule",
    "path_effects",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "viewport",
    "range_effect",
];

const MARKERS_ELEMENT_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "binding",
    "name",
    "visible",
    "x",
    "x_type",
    "x_cf_time",
    "x_duration_unit",
    "y",
    "y_type",
    "y_cf_time",
    "y_duration_unit",
    "source_rows",
    "symbol",
    "fill",
    "stroke",
    "fill_rule",
    "point_shape",
    "point_radius",
    "point_outline",
    "path_effects",
    "arrow",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "rotation",
    "viewport",
    "range_effect",
];

const PIXEL_SCALAR_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "mode",
    "binding",
    "values",
    "extent",
    "origin",
    "sampling",
    "stage",
    "color_scale",
    "missing_color",
    "name",
    "visible",
    "fill",
    "stroke",
    "fill_rule",
    "point_shape",
    "point_radius",
    "point_outline",
    "path_effects",
    "arrow",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "rotation",
    "viewport",
    "range_effect",
];

const PIXEL_RGBA8_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "mode",
    "pixels",
    "extent",
    "origin",
    "sampling",
    "name",
    "visible",
    "fill",
    "stroke",
    "fill_rule",
    "point_shape",
    "point_radius",
    "point_outline",
    "path_effects",
    "arrow",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "rotation",
    "viewport",
    "range_effect",
];

const PIXEL_COMPONENTS_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "mode",
    "binding",
    "components",
    "scale",
    "extent",
    "origin",
    "sampling",
    "name",
    "visible",
    "fill",
    "stroke",
    "fill_rule",
    "point_shape",
    "point_radius",
    "point_outline",
    "path_effects",
    "arrow",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "rotation",
    "viewport",
    "range_effect",
];

const FROZEN_ELEMENT_FIELDS: &[&str] = &[
    "kind",
    "coordinate_units",
    "frozen",
    "name",
    "visible",
    "opacity",
    "blend",
    "isolation",
    "transform",
    "clip",
    "at",
    "anchor",
    "offset",
    "rotation",
    "viewport",
    "range_effect",
];

fn decode_pixel_extent(item: &Item) -> Result<(f64, f64, f64, f64)> {
    let items: Vec<&Item> = array_items(item)?.collect();
    if items.len() != 4 {
        return Err(invalid(format!(
            "pixel_image extent must be [x_min, x_max, y_min, y_max]; got {} entries",
            items.len()
        )));
    }
    let x0 = num(items[0], "extent[0]")?;
    let x1 = num(items[1], "extent[1]")?;
    let y0 = num(items[2], "extent[2]")?;
    let y1 = num(items[3], "extent[3]")?;
    if ![x0, x1, y0, y1].iter().all(|v| v.is_finite()) || x1 <= x0 || y1 <= y0 {
        return Err(invalid(
            "pixel_image extent requires finite bounds with x_max > x_min and y_max > y_min",
        ));
    }
    Ok((x0, x1, y0, y1))
}

fn optional_str_field<'a>(t: &'a dyn TableLike, key: &str) -> Result<Option<&'a str>> {
    match t.get(key) {
        None => Ok(None),
        Some(item) => item
            .as_str()
            .map(Some)
            .ok_or_else(|| invalid(format!("expected string for {key:?}"))),
    }
}

fn image_rendering(fields: &dyn TableLike) -> Result<crate::composition::ImageRendering> {
    use crate::composition::ImageRendering;
    match optional_str_field(fields, "rendering")? {
        None | Some("auto" | "smooth") => Ok(ImageRendering::Auto),
        Some("crisp-edges" | "pixelated") => Ok(ImageRendering::CrispEdges),
        Some(other) => Err(invalid(format!("unknown image rendering {other:?}"))),
    }
}

fn decode_static_element(item: &Item) -> Result<Element> {
    let mut unused = Inputs::default();
    unwrap_static_element(read_element(
        item,
        "tile.element",
        None,
        &mut unused,
        &mut ElementOwner::Tile,
    )?)
}

fn unwrap_static_element(pending: PendingElement) -> Result<Element> {
    match pending {
        PendingElement::Static(el) => Ok(*el),
        PendingElement::Edited(..) => unreachable!("local edits require a standalone owner"),
        PendingElement::Paths(..) => Err(invalid("a decorative tile requires static paths")),
        PendingElement::Group {
            mut template,
            children,
        } => {
            let mut kids = Vec::with_capacity(children.len());
            for child in children {
                kids.push(unwrap_static_element(child)?);
            }
            template.kind = ElementKind::Group { children: kids };
            Ok(*template)
        }
        PendingElement::ImageAsset { .. } => {
            Err(invalid("a decorative tile requires static images"))
        }
        PendingElement::Markers(_) => Err(invalid(
            "data-bound markers element cannot appear inside a decorative tile paint",
        )),
        PendingElement::Crossbar(_) => Err(invalid(
            "data-bound crossbar element cannot appear inside a decorative tile paint",
        )),
        PendingElement::PixelImage(_) => Err(invalid(
            "data-bound pixel_image element cannot appear inside a decorative tile paint",
        )),
        PendingElement::Frozen { .. } => Err(invalid(
            "frozen element cannot appear inside a decorative tile paint",
        )),
    }
}

// Groups inherit their owner. Marker prototypes can have their own inputs
// but cannot use the enclosing layer's columns as a path.
enum ElementOwner<'a> {
    Layer {
        producer: Option<&'static str>,
        has_xy: bool,
        grouped: bool,
        links: &'a mut path_text::Links,
    },
    Marker,
    Local,
    Tile,
}

fn read_element(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
    owner: &mut ElementOwner<'_>,
) -> Result<PendingElement> {
    let mut paths = paths::ElementPaths::default();
    let element = nested_element(|| {
        read_element_template(item, path, fallback, requirements, owner, &mut paths)
    })?;
    let element = if paths.is_empty() {
        element
    } else {
        PendingElement::Paths(Box::new(element), paths)
    };
    if matches!(owner, ElementOwner::Local) {
        let edits = local::read_edits(item, path, requirements)?;
        if !edits.is_empty() {
            return Ok(PendingElement::Edited(Box::new(element), edits));
        }
    }
    Ok(element)
}

fn read_element_template(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
    owner: &mut ElementOwner<'_>,
    pending: &mut paths::ElementPaths,
) -> Result<PendingElement> {
    let allow_data_bindings = !matches!(owner, ElementOwner::Tile);
    let raw = item
        .as_table_like()
        .ok_or_else(|| invalid("element must be a TOML table"))?;
    let kind_str = str_field(raw, "kind")?;
    let local = matches!(owner, ElementOwner::Local);
    if local {
        local::role(kind_str)?;
    }
    let t = if kind_str == path_text::KIND {
        if !allow_data_bindings {
            return Err(invalid(
                "pathtext cannot appear inside a decorative tile paint",
            ));
        }
        table_checked(item, |k| path_text::admits(k) || (local && k == "edits"))
            .map_err(|e| e.with_prefix(path))?
    } else if kind_str == "guide" {
        if !allow_data_bindings {
            return Err(invalid(
                "scientific guide cannot appear inside a decorative tile paint",
            ));
        }
        table(item, GUIDE_ELEMENT_FIELDS)?
    } else if kind_str == "markers" {
        if !allow_data_bindings {
            return Err(invalid(
                "data-bound markers element cannot appear inside a decorative tile paint",
            ));
        }
        table(item, MARKERS_ELEMENT_FIELDS)?
    } else if kind_str == "pixel_image" {
        if !allow_data_bindings {
            return Err(invalid(
                "data-bound pixel_image element cannot appear inside a decorative tile paint",
            ));
        }
        match str_field(raw, "mode")? {
            "scalar" => table(item, PIXEL_SCALAR_FIELDS)?,
            "rgba8" => table(item, PIXEL_RGBA8_FIELDS)?,
            "components" => table(item, PIXEL_COMPONENTS_FIELDS)?,
            other => {
                return Err(invalid(format!(
                    "unknown pixel_image mode {other:?}; expected \"scalar\", \"rgba8\", or \"components\""
                )));
            }
        }
    } else if kind_str == "frozen" {
        if !allow_data_bindings {
            return Err(invalid(
                "frozen element cannot appear inside a decorative tile paint",
            ));
        }
        table(item, FROZEN_ELEMENT_FIELDS)?
    } else if kind_str == "bracket" {
        table_checked(item, |k| {
            matches!(
                k,
                "kind"
                    | "name"
                    | "visible"
                    | "fill"
                    | "stroke"
                    | "fill_rule"
                    | "point_shape"
                    | "point_radius"
                    | "point_outline"
                    | "path_effects"
                    | "arrow"
                    | "opacity"
                    | "blend"
                    | "isolation"
                    | "transform"
                    | "clip"
                    | "coordinate_units"
                    | "at"
                    | "anchor"
                    | "offset"
                    | "rotation"
                    | "viewport"
                    | "range_effect"
                    | "endpoints"
                    | "shape"
                    | "side"
                    | "bracket_depth_px"
                    | "bracket_offset_px"
                    | "text"
            )
        })?
    } else {
        table_checked(item, |k| {
            if k == "coordinate_units" {
                return allow_data_bindings;
            }
            if local {
                return local::admits(kind_str, k);
            }
            if k == "shapes" {
                return matches!(kind_str, "paths" | "face" | "polygons" | "multi_polygon");
            }
            if k == "mappings" {
                return matches!(
                    owner,
                    ElementOwner::Layer {
                        producer: Some(_),
                        ..
                    }
                ) && matches!(
                    kind_str,
                    "point" | "line" | "ribbon" | "segment" | "crossbar"
                );
            }
            if matches!(k, "line_color" | "fill_color" | "point_color") {
                return admits_element_color(kind_str, k, local);
            }
            if k == "connection" {
                return kind_str == "line";
            }
            if k == "text_position" {
                return matches!(kind_str, "text" | "panel_tag") && allow_data_bindings;
            }
            matches!(
                k,
                "kind"
                    | "name"
                    | "visible"
                    | "x"
                    | "y"
                    | "x0"
                    | "y0"
                    | "x1"
                    | "y1"
                    | "endpoints"
                    | "shape"
                    | "side"
                    | "bracket_depth_px"
                    | "bracket_offset_px"
                    | "path"
                    | "cx"
                    | "cy"
                    | "radius"
                    | "start"
                    | "end"
                    | "is_sweep"
                    | "unit"
                    | "curvature"
                    | "angle"
                    | "control_points"
                    | "square"
                    | "inflect"
                    | "space"
                    | "asset"
                    | "rendering"
                    | "rotation"
                    | "width"
                    | "height"
                    | "lower"
                    | "middle"
                    | "upper"
                    | "notch_lower"
                    | "notch_upper"
                    | "x_type"
                    | "x_cf_time"
                    | "x_duration_unit"
                    | "binding"
                    | "orientation"
                    | "body_width"
                    | "notch_width_ratio"
                    | "notches_enabled"
                    | "middle_stroke"
                    | "middle_visible"
                    | "position"
                    | "text"
                    | "children"
                    | "fill"
                    | "stroke"
                    | "fill_rule"
                    | "point_shape"
                    | "point_radius"
                    | "point_outline"
                    | "path_effects"
                    | "arrow"
                    | "opacity"
                    | "blend"
                    | "isolation"
                    | "transform"
                    | "clip"
                    | "coordinate_units"
                    | "at"
                    | "anchor"
                    | "offset"
                    | "viewport"
                    | "range_effect"
            )
        })?
    };
    if kind_str != "bracket" {
        if let Some(field) = [
            "endpoints",
            "shape",
            "side",
            "bracket_depth_px",
            "bracket_offset_px",
        ]
        .into_iter()
        .find(|key| t.get(key).is_some())
        {
            return Err(invalid(format!(
                "{path}: bracket field {field:?} requires element kind \"bracket\""
            )));
        }
    }
    let mut pending_group_kids: Option<Vec<PendingElement>> = None;
    let mut pending_crossbar: Option<(
        Option<PendingAxis>,
        Option<BindingRequirement>,
        Option<BindingRequirement>,
        Option<BindingRequirement>,
        Option<BindingRequirement>,
        Option<BindingRequirement>,
        Option<crate::recipe::bar_controls::WidthPlan>,
    )> = None;
    let mut pending_image_asset: Option<(
        PendingAssetSource,
        Option<f64>,
        Option<f64>,
        crate::composition::ImageRendering,
    )> = None;
    let mut pending_markers: Option<(
        PendingAxis,
        PendingAxis,
        Option<BindingRequirement>,
        Box<PendingElement>,
    )> = None;
    let mut pending_pixel: Option<(
        Option<(f64, f64, f64, f64)>,
        ImageOrigin,
        ImageSampling,
        PendingPixelSource,
    )> = None;
    let mut pending_frozen: Option<BindingRequirement> = None;
    let mut el = match kind_str {
        "guide" => Element::guide(field(t, "guide", None)?),
        "point" => {
            let mut e = Element::point();
            e.kind = ElementKind::Point {
                x: t.get("x")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "x"))
                    .transpose()?,
                y: t.get("y")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "y"))
                    .transpose()?,
            };
            e
        }
        "line" => {
            let mut e = Element::line();
            e.kind = ElementKind::Line {
                connection: t
                    .get("connection")
                    .map(|item| ConnectionTemplate::decode(item, None))
                    .transpose()
                    .map_err(|e| e.with_prefix(&format!("{path}.connection")))?,
                x: t.get("x")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "x"))
                    .transpose()?,
                y: t.get("y")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "y"))
                    .transpose()?,
            };
            e
        }
        "segment" => {
            let mut e = Element::segment_template();
            e.kind = ElementKind::Segment {
                x0: t.get("x0").map(|v| vec_f64_decode(v, "x0")).transpose()?,
                y0: t.get("y0").map(|v| vec_f64_decode(v, "y0")).transpose()?,
                x1: t.get("x1").map(|v| vec_f64_decode(v, "x1")).transpose()?,
                y1: t.get("y1").map(|v| vec_f64_decode(v, "y1")).transpose()?,
            };
            e
        }
        "bracket" => {
            let endpoints = t
                .get("endpoints")
                .map(|item| {
                    let mut positions = array_items(item)?;
                    let first = positions
                        .next()
                        .ok_or_else(|| invalid("bracket endpoints require two positions"))?;
                    let second = positions
                        .next()
                        .ok_or_else(|| invalid("bracket endpoints require two positions"))?;
                    if positions.next().is_some() {
                        return Err(invalid("bracket endpoints require exactly two positions"));
                    }
                    Ok([
                        DataPosition::decode(first, None)?,
                        DataPosition::decode(second, None)?,
                    ])
                })
                .transpose()?;
            let shape = t
                .get("shape")
                .map(|item| BracketShape::decode(item, None))
                .transpose()
                .map_err(|e| e.with_prefix(&format!("{path}.shape")))?
                .unwrap_or_default();
            let side = t
                .get("side")
                .map(|item| BracketSide::decode(item, None))
                .transpose()
                .map_err(|e| e.with_prefix(&format!("{path}.side")))?
                .unwrap_or_default();
            let mut spec = crate::elements::BracketSpec {
                endpoints,
                shape,
                side,
                ..crate::elements::BracketSpec::default()
            };
            if let Some(item) = t.get("bracket_depth_px") {
                let depth = num(item, "bracket_depth_px")?;
                ElementEdit::bracket_depth_px(depth)?;
                spec.bracket_depth_px = Some(depth);
            }
            if let Some(item) = t.get("bracket_offset_px") {
                let offset = num(item, "bracket_offset_px")?;
                ElementEdit::bracket_offset_px(offset)?;
                spec.bracket_offset_px = Some(offset);
            }
            if let Some(item) = t.get("text") {
                let owner = format!("{path}.text");
                let text = Text::decode(item, None).map_err(|error| error.with_prefix(&owner))?;
                if text.is_provided() {
                    text.validate_recipe_text(&owner)?;
                }
                spec.text = text;
            }
            let mut e = Element::bracket_template();
            e.kind = ElementKind::Bracket {
                spec: Box::new(spec),
            };
            e
        }
        "rects" => {
            let mut element = Element::point();
            element.kind = ElementKind::Rects;
            element
        }
        "paths" | "face" | "multi_polygon" | "polygons" => shapes::decode(kind_str, t)?,
        "path" if t.contains_key("points") || t.contains_key("closed") => local::point_path(t)?,
        "path" | "polygon" => {
            let polygon = kind_str == "polygon";
            paths::Input::read(
                t.get("path")
                    .ok_or_else(|| invalid("path element missing path"))?,
                format!("{path}.path"),
                requirements,
                move |p| {
                    if !polygon {
                        return Ok(Element::path(p));
                    }
                    let mut element = Element::path(p.clone());
                    element.kind = ElementKind::Polygon {
                        geometry: Geometry2D::from(p),
                    };
                    Ok(element)
                },
            )?
            .stage(&mut pending.geometry)
            .unwrap_or_else(Element::point)
        }
        "arc" => {
            let unit = t
                .get("unit")
                .and_then(Item::as_str)
                .map(AngleUnit::parse_str)
                .transpose()?
                .unwrap_or(AngleUnit::Degree);
            let is_sweep: bool = field(t, "is_sweep", Some(false))?;
            let mut e = Element::point();
            e.kind = ElementKind::Arc {
                cx: t.get("cx").map(|v| vec_f64_decode(v, "cx")).transpose()?,
                cy: t.get("cy").map(|v| vec_f64_decode(v, "cy")).transpose()?,
                radius: t
                    .get("radius")
                    .map(|v| vec_f64_decode(v, "radius"))
                    .transpose()?,
                start: t
                    .get("start")
                    .map(|v| vec_f64_decode(v, "start"))
                    .transpose()?,
                end: t.get("end").map(|v| vec_f64_decode(v, "end")).transpose()?,
                is_sweep,
                unit,
            };
            e
        }
        "curve" => {
            let shape = read_curve(t)?;
            let mut e = Element::segment_template();
            e.kind = ElementKind::Curve {
                x0: t.get("x0").map(|v| vec_f64_decode(v, "x0")).transpose()?,
                y0: t.get("y0").map(|v| vec_f64_decode(v, "y0")).transpose()?,
                x1: t.get("x1").map(|v| vec_f64_decode(v, "x1")).transpose()?,
                y1: t.get("y1").map(|v| vec_f64_decode(v, "y1")).transpose()?,
                shape,
            };
            e
        }
        "image_asset" => {
            let asset_item = t
                .get("asset")
                .ok_or_else(|| invalid("image_asset missing asset"))?;
            let width = t.get("width").map(|v| num(v, "width")).transpose()?;
            let height = t.get("height").map(|v| num(v, "height")).transpose()?;
            let rendering = image_rendering(t)?;
            let mut placeholder = Element::point();
            placeholder.range_effect = Some(crate::elements::GuideRangeEffect::Exclude);
            if allow_data_bindings {
                let source = if let Some(raw) = asset_item.as_str() {
                    PendingAssetSource::Path(std::path::PathBuf::from(raw))
                } else {
                    let req = BindingRequirement::content_role(
                        asset_item,
                        format!("{path}.asset"),
                        BindingValueType::Asset,
                        fallback,
                    )?;
                    requirements.bindings.push(req.clone());
                    PendingAssetSource::Bound(Box::new(req))
                };
                pending_image_asset = Some((source, width, height, rendering));
            } else {
                placeholder.kind = ElementKind::ImageAsset {
                    asset: crate::recipe::boxes::tile(asset_item)?,
                    width,
                    height,
                    rendering,
                };
            }
            placeholder
        }
        "rect" if t.contains_key("box") => local::rectangle(t)?,
        "rect" => Element::rect(
            num(t.get("x").ok_or_else(|| invalid("rect missing x"))?, "x")?,
            num(t.get("y").ok_or_else(|| invalid("rect missing y"))?, "y")?,
            num(
                t.get("width")
                    .ok_or_else(|| invalid("rect missing width"))?,
                "width",
            )?,
            num(
                t.get("height")
                    .ok_or_else(|| invalid("rect missing height"))?,
                "height",
            )?,
        )?,
        "ribbon" => {
            let mut e = Element::ribbon_template();
            e.kind = ElementKind::Ribbon {
                x: t.get("x")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "x"))
                    .transpose()?,
                lower: t
                    .get("lower")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "lower"))
                    .transpose()?,
                upper: t
                    .get("upper")
                    .filter(|v| !statistical::expression_like(v))
                    .map(|v| vec_f64_decode(v, "upper"))
                    .transpose()?,
            };
            e
        }
        "crossbar" => {
            let mut e = Element::crossbar_template();
            let orientation = match t.get("orientation") {
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| invalid("crossbar orientation must be a string"))?;
                    crate::coordinates::Orientation::from_name(s).ok_or_else(|| {
                        invalid(format!(
                            "unknown crossbar orientation {s:?}; expected \"vertical\" or \"horizontal\""
                        ))
                    })?
                }
                None => crate::coordinates::Orientation::Vertical,
            };
            let notch_width_ratio = match t.get("notch_width_ratio") {
                Some(v) => f64::decode(v, None)?,
                None => crate::elements::DEFAULT_NOTCH_WIDTH_RATIO,
            };
            let notches_enabled = match t.get("notches_enabled") {
                Some(v) => bool::decode(v, None)?,
                None => true,
            };
            let middle_stroke = match t.get("middle_stroke") {
                Some(v) if v.as_str() == Some("none") => StyleOverride::Disabled,
                Some(v) => StyleOverride::Set(decode_stroke(v)?),
                None => StyleOverride::Inherited,
            };
            let middle_visible = t
                .get("middle_visible")
                .map(|v| bool::decode(v, None))
                .transpose()?;
            let position = t
                .get("position")
                .map(|v| crate::plots::Positions::decode(v, None))
                .transpose()?;
            e = e
                .orientation(orientation)?
                .notch_width_ratio(notch_width_ratio)?
                .notches_enabled(notches_enabled)?;
            if let ElementKind::Crossbar { spec } = &mut e.kind {
                spec.middle_stroke = middle_stroke;
                spec.middle_visible = middle_visible;
                spec.position = position;
            }
            let has_inline_x = t.get("x").is_some_and(|v| !statistical::expression_like(v));
            let has_body_width = t.get("body_width").is_some();
            if has_inline_x || has_body_width {
                let domain = format!("{path}.rows");
                let mut group = Group::new(
                    item,
                    CROSSBAR_ELEMENT_FIELDS,
                    path,
                    &domain,
                    fallback,
                    &mut requirements.bindings,
                )?;
                let x = if has_inline_x {
                    PendingAxis::read_optional(&mut group, "x", "x_type", "x_duration_unit")?
                } else {
                    None
                };
                let lower = if has_inline_x {
                    group.optional("lower", BindingValueType::Numeric)?
                } else {
                    None
                };
                let middle = if has_inline_x {
                    group.optional("middle", BindingValueType::Numeric)?
                } else {
                    None
                };
                let upper = if has_inline_x {
                    group.optional("upper", BindingValueType::Numeric)?
                } else {
                    None
                };
                let notch_lower = if has_inline_x {
                    group.optional("notch_lower", BindingValueType::Numeric)?
                } else {
                    None
                };
                let notch_upper = if has_inline_x {
                    group.optional("notch_upper", BindingValueType::Numeric)?
                } else {
                    None
                };
                let body_width = t
                    .get("body_width")
                    .map(|item| {
                        crate::recipe::bar_controls::read_width(
                            item,
                            &format!("{path}.body_width"),
                            &domain,
                            fallback,
                            &mut requirements.bindings,
                        )
                    })
                    .transpose()?;
                pending_crossbar = Some((
                    x,
                    lower,
                    middle,
                    upper,
                    notch_lower,
                    notch_upper,
                    body_width,
                ));
            }
            e
        }
        "text" | "panel_tag" | path_text::KIND => {
            let text = field::<Text>(t, "text", None)?.require_recipe_content(path)?;
            if kind_str == "panel_tag" {
                text.validate_content("panel tag")?;
                let corner = field(t, "text_position", None)?;
                Element::panel_annotation(crate::text::TextPosition::corner(corner), text, true)
            } else if kind_str == "text" {
                if let Some(position) = t.get("text_position") {
                    text.validate_content("panel text")?;
                    Element::panel_annotation(
                        crate::text::TextPosition::decode(position, None)?,
                        text,
                        false,
                    )
                } else {
                    Element::text(text)
                }
            } else {
                let links = match owner {
                    ElementOwner::Layer { links, .. } => Some(&mut **links),
                    _ => None,
                };
                let label = path_text::read(t, text, path, links, requirements)
                    .map_err(|e| e.with_prefix(&format!("{path}.guide")))?
                    .stage(&mut pending.geometry)
                    .unwrap_or_else(Element::point);
                if label.kind.layer_xy_guide() {
                    if local {
                        return Err(invalid("local path_text requires a standalone path"));
                    }
                    let ElementOwner::Layer {
                        has_xy, grouped, ..
                    } = owner
                    else {
                        return Err(invalid(format!(
                            "{path}: LayerXY pathtext cannot be stamped as a marker prototype"
                        )));
                    };
                    crate::elements::ops::path_text::validate_layer_xy(*has_xy, *grouped)
                        .map_err(|e| e.with_prefix(path))?;
                }
                label
            }
        }
        "group" => {
            let kids = array_items(
                t.get("children")
                    .ok_or_else(|| invalid("group element missing children"))?,
            )?
            .enumerate()
            .map(|(i, child)| {
                read_element(
                    child,
                    &format!("{path}.children[{i}]"),
                    fallback,
                    requirements,
                    owner,
                )
            })
            .collect::<Result<Vec<_>>>()?;
            pending_group_kids = Some(kids);
            let group = Element::group(Vec::new());
            if local {
                local::configure_group(group, t)?
            } else {
                group
            }
        }
        "markers" => {
            let domain = format!("{path}.rows");
            let mut group = Group::new(
                item,
                MARKERS_ELEMENT_FIELDS,
                path,
                &domain,
                fallback,
                &mut requirements.bindings,
            )?;
            let marker_fallback = group.binding().map(str::to_owned);
            let x = PendingAxis::read_required(&mut group, "x", "x_type", "x_duration_unit")?;
            let y = PendingAxis::read_required(&mut group, "y", "y_type", "y_duration_unit")?;
            let sr = group.optional("source_rows", BindingValueType::RecordId)?;
            let sym_item = t
                .get("symbol")
                .ok_or_else(|| invalid("markers missing symbol"))?;
            let sym = read_element(
                sym_item,
                &format!("{path}.symbol"),
                marker_fallback.as_deref().or(fallback),
                requirements,
                &mut ElementOwner::Marker,
            )?;
            pending_markers = Some((x, y, sr, Box::new(sym)));
            Element::point()
        }
        "pixel_image" => {
            let mode = str_field(t, "mode")?;
            let extent = t.get("extent").map(decode_pixel_extent).transpose()?;
            let origin = match optional_str_field(t, "origin")? {
                Some(s) => ImageOrigin::parse_str(s)?,
                None => ImageOrigin::Upper,
            };
            let sampling = match optional_str_field(t, "sampling")? {
                Some(s) => ImageSampling::parse_str(s)?,
                None => ImageSampling::Nearest,
            };
            let source = match mode {
                "scalar" => {
                    let stage = match optional_str_field(t, "stage")? {
                        Some(s) => InterpolationStage::parse_str(s)?,
                        None => InterpolationStage::Rgba,
                    };
                    let color_scale = t
                        .get("color_scale")
                        .map(|v| ContinuousColorScale::decode(v, None))
                        .transpose()?;
                    let missing_color = t
                        .get("missing_color")
                        .map(|v| Color::decode(v, None))
                        .transpose()?
                        .unwrap_or(Color::TRANSPARENT);
                    let domain = format!("{path}.cells");
                    let mut group = Group::new(
                        item,
                        PIXEL_SCALAR_FIELDS,
                        path,
                        &domain,
                        fallback,
                        &mut requirements.bindings,
                    )?
                    .rectangular(path);
                    let values = group.required("values", BindingValueType::NumericVariables)?;
                    PendingPixelSource::Scalar {
                        values: Box::new(values),
                        color_scale: Box::new(color_scale),
                        stage,
                        missing_color,
                    }
                }
                "rgba8" => {
                    let px_item = t
                        .get("pixels")
                        .ok_or_else(|| invalid("pixel_image rgba8 missing pixels binding"))?;
                    let req = BindingRequirement::rgba8_role(
                        px_item,
                        format!("{path}.pixels"),
                        path,
                        fallback,
                    )?;
                    requirements.bindings.push(req.clone());
                    PendingPixelSource::Rgba8 { pixels: req }
                }
                "components" => {
                    let scale_item = t
                        .get("scale")
                        .ok_or_else(|| invalid("pixel_image components missing scale"))?;
                    let scale = decode_component_scale(scale_item)?;
                    let arity = scale.arity();
                    let comps_item = t
                        .get("components")
                        .ok_or_else(|| invalid("pixel_image components missing components"))?;
                    let elem_binding = optional_str_field(t, "binding")?.or(fallback);
                    let keys: Vec<String> = (0..arity).map(|i| format!("c{i}")).collect();
                    let mut allowed: Vec<&str> = keys.iter().map(String::as_str).collect();
                    allowed.push("binding");
                    let domain = format!("{path}.cells");
                    let mut group = Group::new(
                        comps_item,
                        &allowed,
                        &format!("{path}.components"),
                        &domain,
                        elem_binding,
                        &mut requirements.bindings,
                    )?
                    .rectangular(path);
                    let mut reqs = Vec::with_capacity(arity);
                    for key in &keys {
                        reqs.push(group.required(key, BindingValueType::NumericVariables)?);
                    }
                    PendingPixelSource::Components {
                        components: reqs,
                        scale,
                    }
                }
                _ => unreachable!("validated pixel_image mode"),
            };
            pending_pixel = Some((extent, origin, sampling, source));
            Element::point()
        }
        "frozen" => {
            let frozen_item = t
                .get("frozen")
                .ok_or_else(|| invalid("frozen element missing frozen binding"))?;
            let req = BindingRequirement::content_role(
                frozen_item,
                format!("{path}.frozen"),
                BindingValueType::Frozen,
                fallback,
            )?;
            requirements.bindings.push(req.clone());
            pending_frozen = Some(req);
            Element::point()
        }
        other => return Err(invalid(format!("unknown element kind {other:?}"))),
    };
    if let Some(n) = t.get("name") {
        el = el.name(String::decode(n, None)?)?;
    }
    let producer = match owner {
        ElementOwner::Layer { producer, .. } => *producer,
        _ => None,
    };
    if let (Some(mappings), ElementOwner::Layer { .. }) = (t.get("mappings"), &*owner) {
        el = statistical::apply(el, mappings, producer).map_err(|err| err.with_prefix(path))?;
    }
    for (key, role) in [
        ("x", "x"),
        ("y", "y"),
        ("lower", "lower"),
        ("middle", "middle"),
        ("upper", "upper"),
        ("notch_lower", "notch_lower"),
        ("notch_upper", "notch_upper"),
    ] {
        let Some(item) = t.get(key).filter(|v| statistical::expression_like(v)) else {
            continue;
        };
        let expression = statistical::decode_expression(item, producer)
            .map_err(|err| err.with_prefix(&format!("{path}.{role}")))?;
        el = match role {
            "x" => el.x(expression),
            "y" => el.y(expression),
            "lower" => el.lower(expression),
            "middle" => el.middle(expression),
            "upper" => el.upper(expression),
            "notch_lower" => el.notch_lower(expression),
            "notch_upper" => el.notch_upper(expression),
            _ => unreachable!(),
        };
    }
    Compositing::read(t)?.apply(&mut el);
    for key in ["line_color", "fill_color", "point_color"] {
        let Some(item) = t.get(key) else { continue };
        if statistical::expression_like(item) {
            let expression = statistical::decode_expression(item, producer)
                .map_err(|err| err.with_prefix(&format!("{path}.{key}")))?;
            el = match key {
                "line_color" => el.line_color(expression),
                "fill_color" => el.fill_color(expression),
                "point_color" => el.point_color(expression),
                _ => unreachable!(),
            };
        } else {
            let color = Color::decode(item, None)?;
            el = match key {
                "line_color" => el.line_color(color),
                "fill_color" => el.fill_color(color),
                "point_color" => el.point_color(color),
                _ => unreachable!(),
            };
        }
    }
    if let Some(f) = t.get("fill") {
        if statistical::expression_like(f) {
            let expression = statistical::decode_expression(f, producer)
                .map_err(|err| err.with_prefix(&format!("{path}.fill")))?;
            el = el.fill(expression);
        } else {
            el = el.fill(if f.as_bool() == Some(false) {
                StyleOverride::Disabled
            } else {
                StyleOverride::Set(decode_paint(f)?)
            });
        }
    }
    if let Some(s) = t.get("stroke") {
        el.stroke = if s.as_bool() == Some(false) {
            StyleOverride::Disabled
        } else {
            StyleOverride::Set(decode_stroke(s)?)
        };
    }
    if let Some(fr) = t.get("fill_rule") {
        el.fill_rule = Some(parse_str_item(fr, "fill_rule", FillRule::parse_str)?);
    }
    if let Some(ps) = t.get("point_shape") {
        el.point_shape = paths::shape(ps, &format!("{path}.point_shape"), requirements)?
            .stage(&mut pending.fields.shape);
    }
    if let Some(pr) = t.get("point_radius") {
        let radius = num(pr, "point_radius")?;
        if local && radius < 0.0 {
            return Err(invalid("point_radius must be nonnegative"));
        }
        el.point_radius = Some(radius);
    }
    if let Some(po) = t.get("point_outline") {
        el.point_outline = if po.as_bool() == Some(false) {
            StyleOverride::Disabled
        } else {
            StyleOverride::Set(decode_stroke(po)?)
        };
    }
    if let Some(pe) = t.get("path_effects") {
        el.path_effects = decode_path_effects(pe)?;
    }
    if let Some(ar) = t.get("arrow") {
        el.arrow = Some(ArrowStyle::decode(ar, None)?);
    }
    if let Some(tf) = t.get("transform") {
        el.transform = Some(decode_transform(tf)?);
    }
    if let Some(cl) = t.get("clip") {
        el.clip = read_clip(cl, path, requirements)?.stage(&mut pending.fields.clip);
    }
    if let Some(at) = t.get("at") {
        let at_t = table(at, &["point", "transform"])?;
        let pt = pair_f64_decode(
            at_t.get("point")
                .ok_or_else(|| invalid("at missing point"))?,
            "point",
        )?;
        let tf = at_t
            .get("transform")
            .map(decode_transform)
            .transpose()?
            .unwrap_or_else(Transform2D::data);
        el.at = Some((pt, tf));
    }
    if let Some(anc) = t.get("anchor") {
        el.anchor = Some(Anchor::decode(anc, None)?);
    }
    if let Some(off) = t.get("offset") {
        el.offset = Some(pair_f64_decode(off, "offset")?);
    }
    if let Some(rot) = t.get("rotation") {
        el.rotation = Some(num(rot, "rotation")?);
    }
    if let Some(vp) = t.get("viewport") {
        el.viewport = Some(if local && vp.is_array() {
            let [x, y, width, height] = local::quad(vp, "viewport")?;
            crate::layout::Rect::new(x, y, width, height)?
        } else {
            crate::layout::Rect::decode(vp, None)?
        });
    }
    if let Some(re) = t.get("range_effect") {
        el.range_effect = Some(match re.as_str() {
            Some("include") => crate::elements::GuideRangeEffect::Include,
            Some("exclude") => crate::elements::GuideRangeEffect::Exclude,
            _ => {
                return Err(invalid(
                    "element range_effect must be \"include\" or \"exclude\"",
                ));
            }
        });
    }
    if let Some(item) = t.get("coordinate_units") {
        let refs = super::anchor_units::read(item)?;
        if refs.at != [None, None] && el.at.is_none() {
            return Err(invalid("coordinate_units: missing element anchor"));
        }
        if refs.clip != [None, None] && t.get("clip").is_none() {
            return Err(invalid("coordinate_units: missing clip"));
        }
        let (first, second) = crate::elements::measurements::inline(&el.kind);
        if (!first && pending_pixel.is_none() && refs.geometry.start != [None, None])
            || (!second && refs.geometry.end != [None, None])
        {
            return Err(invalid("coordinate_units: missing inline geometry"));
        }
        el.references = Some(Box::new(refs));
    }
    if let Some((source, width, height, rendering)) = pending_image_asset {
        return Ok(PendingElement::ImageAsset {
            template: Box::new(el),
            source,
            width,
            height,
            rendering,
        });
    }
    if let Some((x, y, source_rows, symbol)) = pending_markers {
        return Ok(PendingElement::Markers(Box::new(PendingMarkersElement {
            template: el,
            x,
            y,
            source_rows,
            symbol,
        })));
    }
    if let Some((x, lower, middle, upper, notch_lower, notch_upper, body_width)) = pending_crossbar
    {
        return Ok(PendingElement::Crossbar(Box::new(PendingCrossbarElement {
            template: el,
            x,
            lower,
            middle,
            upper,
            notch_lower,
            notch_upper,
            body_width,
        })));
    }
    if let Some((extent, origin, sampling, source)) = pending_pixel {
        return Ok(PendingElement::PixelImage(Box::new(PendingPixelImage {
            template: el,
            extent,
            origin,
            sampling,
            source,
        })));
    }
    if let Some(requirement) = pending_frozen {
        return Ok(PendingElement::Frozen {
            template: Box::new(el),
            requirement: Box::new(requirement),
        });
    }
    if let Some(children) = pending_group_kids {
        return Ok(PendingElement::Group {
            template: Box::new(el),
            children,
        });
    }
    Ok(PendingElement::Static(Box::new(el)))
}

pub(super) fn read_floating_axes(fields: &dyn TableLike) -> Result<Vec<FloatingAxis>> {
    Ok(fields
        .get("floating_axes")
        .map(|it| {
            array_items(it)?
                .map(|row| {
                    let ft = table(
                        row,
                        &[
                            "fixed",
                            "at",
                            "name",
                            "grid",
                            "extent",
                            "tick_side",
                            "label_side",
                            "options",
                        ],
                    )?;
                    let fixed: AxisRef = field(ft, "fixed", None)?;
                    let at = num(
                        ft.get("at")
                            .ok_or_else(|| invalid("floating_axis missing at"))?,
                        "at",
                    )?;
                    let mut fa = FloatingAxis::at(fixed, at)?;
                    if let Some(n) = ft.get("name") {
                        fa.name = Some(String::decode(n, None)?);
                    }
                    if let Some(g) = ft.get("grid") {
                        fa.grid = Some(String::decode(g, None)?);
                    }
                    if let Some(ext) = ft.get("extent") {
                        let (lo, hi) = pair_f64_decode(ext, "extent")?;
                        fa = fa.extent(lo, hi)?;
                    }
                    if let Some(ts) = ft.get("tick_side") {
                        fa.tick_side = match String::decode(ts, None)?.as_str() {
                            "positive" => 1,
                            "negative" => -1,
                            other => return Err(invalid(format!("unknown tick_side {other:?}"))),
                        };
                    }
                    if let Some(ls) = ft.get("label_side") {
                        fa.label_side = match String::decode(ls, None)?.as_str() {
                            "positive" => 1,
                            "negative" => -1,
                            other => return Err(invalid(format!("unknown label_side {other:?}"))),
                        };
                    }
                    if let Some(o) = ft.get("options") {
                        fa.options = decode_axis_options_portable(o)?;
                        if fa.options.edits_units() {
                            return Err(invalid(
                                "a floating axis has no independent measurement unit",
                            ));
                        }
                    }
                    Ok(fa)
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default())
}

pub(crate) type LocalAxisOverride = (ViewTarget, AxisRef, AxisOptions);

pub(super) fn encode_local_axis_overrides(
    axes: &[LocalAxisOverride],
    mut writer: Writer<'_>,
) -> Result<Value> {
    let mut arr = Array::new();
    for (vt, ax, opts) in axes {
        let mut lt = InlineTable::new();
        lt.insert("target", encode_view_target(vt)?);
        lt.insert("axis", ax.encode());
        lt.insert(
            "options",
            encode_axis_options_portable(opts, writer.as_deref_mut())?,
        );
        arr.push(Value::from(lt));
    }
    Ok(Value::from(arr))
}

pub(super) fn read_local_axis_overrides(fields: &dyn TableLike) -> Result<Vec<LocalAxisOverride>> {
    Ok(fields
        .get("local_axis_overrides")
        .map(|it| {
            array_items(it)?
                .map(|row| {
                    let lt = table(row, &["target", "axis", "options"])?;
                    let target = decode_view_target(
                        lt.get("target")
                            .ok_or_else(|| invalid("local_axis_override missing target"))?,
                    )?;
                    let axis: AxisRef = field(lt, "axis", None)?;
                    let opts = lt
                        .get("options")
                        .map(decode_axis_options_portable)
                        .transpose()?
                        .unwrap_or_default();
                    Ok((target, axis, opts))
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default())
}

impl ViewTarget {
    pub(super) fn check_portable(&self) -> Result<()> {
        match self {
            Self::Each => {}
            Self::Facet(cell) => cell.check_portable()?,
            Self::Members(paths) => {
                for step in paths.iter().flat_map(PanelPath::steps) {
                    if let crate::layout::PanelStep::Facet(cell) = step {
                        cell.check_portable()?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn encode_view_target(vt: &ViewTarget) -> Result<Value> {
    let mut t = InlineTable::new();
    match vt {
        ViewTarget::Each => {
            t.insert("kind", Value::from("each"));
        }
        ViewTarget::Facet(cell) => {
            t.insert("kind", Value::from("facet"));
            t.insert("cell", cell.portable_value()?);
        }
        ViewTarget::Members(panels) => {
            vt.check_portable()?;
            t.insert("kind", Value::from("members"));
            t.insert("panels", panels.encode());
        }
    }
    Ok(Value::from(t))
}

pub(super) fn decode_view_target(item: &Item) -> Result<ViewTarget> {
    let raw = item
        .as_table_like()
        .ok_or_else(|| invalid("view target must be a table"))?;
    match str_field(raw, "kind")? {
        "each" => {
            let _ = table(item, &["kind"])?;
            Ok(ViewTarget::Each)
        }
        "facet" => {
            let t = table(item, &["kind", "cell"])?;
            Ok(ViewTarget::Facet(field(t, "cell", None)?))
        }
        "members" => {
            let t = table(item, &["kind", "panels"])?;
            ViewTarget::members(field::<Vec<PanelPath>>(t, "panels", None)?)
        }
        other => Err(invalid(format!("unknown view target kind {other:?}"))),
    }
}

pub(super) fn view_target_schema(ctx: &mut crate::recipe::schema::Schema) -> serde_json::Value {
    serde_json::json!({
        "oneOf": [
            {
                "type": "object",
                "properties": { "kind": { "const": "each" } },
                "required": ["kind"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "facet" },
                    "cell": ctx.reference::<FacetCell>()
                },
                "required": ["kind", "cell"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {
                    "kind": { "const": "members" },
                    "panels": { "type": "array", "minItems": 1, "items": ctx.reference::<PanelPath>() }
                },
                "required": ["kind", "panels"],
                "additionalProperties": false
            }
        ]
    })
}

pub(crate) fn axis_options_portable_schema(
    ctx: &mut crate::recipe::schema::Schema,
) -> serde_json::Value {
    let pair = crate::recipe::schema::pair(ctx.reference::<f64>());
    let axis_val = super::axis_bound_schema(ctx);
    serde_json::json!({
        "type": "object",
        "properties": {
            "label": Text::recipe_content_schema(ctx),
            "window": {
                "oneOf": [
                    { "const": "auto" },
                    crate::recipe::schema::pair(axis_val.clone())
                ]
            },
            "scale": AxisScale::schema(),
            "reversed": { "type": "boolean" },
            "breaks": { "type": "array", "items": pair },
            "exact_ticks": {
                "oneOf": [
                    { "const": false },
                    {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "position": axis_val,
                                "label": Text::recipe_content_schema(ctx)
                            },
                            "required": ["position", "label"],
                            "additionalProperties": false
                        }
                    }
                ]
            },
            "generation": crate::coordinates::TickGeneration::schema(ctx),
            "time_generation": {
                "oneOf": [
                    { "const": false },
                    crate::coordinates::TimeTicks::schema(ctx)
                ]
            },
            "format": {
                "oneOf": [
                    { "const": false },
                    NumericFormat::schema(ctx)
                ]
            },
            "minor_ticks": crate::coordinates::MinorTicks::schema(),
            "minor_format": {
                "oneOf": [
                    { "const": false },
                    NumericFormat::schema(ctx)
                ]
            },
            "visible": { "type": "boolean" },
            "unit": {"anyOf":[{"const":false}, crate::recipe::units::unit_schema(ctx)]},
            "target_unit": {"anyOf":[{"const":false}, crate::recipe::units::target_schema(ctx)]},
            "result_unit": {"anyOf":[{"const":false}, crate::recipe::units::unit_schema(ctx)]},
            "equivalency": ctx.reference::<crate::units::Equivalency>(),
            "references": super::measurements::schema(ctx)
        },
        "additionalProperties": false
    })
}

pub(super) fn coordinate_grids_schema(
    ctx: &mut crate::recipe::schema::Schema,
) -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "coordinates": Coordinates::schema(ctx),
                "name": { "type": "string" },
                "frame": { "type": "string", "enum": ["panel", "domain"] },
                "u_count": { "type": "integer", "minimum": 0 },
                "v_count": { "type": "integer", "minimum": 0 },
                "color": ctx.reference::<Color>(),
                "width": { "type": "number", "exclusiveMinimum": 0.0 },
                "visible": { "type": "boolean" }
            },
            "required": ["coordinates"],
            "additionalProperties": false
        }
    })
}

pub(super) fn floating_axes_schema(ctx: &mut crate::recipe::schema::Schema) -> serde_json::Value {
    let pair = crate::recipe::schema::pair(ctx.reference::<f64>());
    serde_json::json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "fixed": ctx.reference::<AxisRef>(),
                "at": ctx.reference::<f64>(),
                "name": { "type": "string" },
                "grid": { "type": "string" },
                "extent": pair,
                "tick_side": { "type": "string", "enum": ["positive", "negative"] },
                "label_side": { "type": "string", "enum": ["positive", "negative"] },
                "options": axis_options_portable_schema(ctx)
            },
            "required": ["fixed", "at"],
            "additionalProperties": false
        }
    })
}

pub(super) fn local_axis_overrides_schema(
    ctx: &mut crate::recipe::schema::Schema,
) -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "target": view_target_schema(ctx),
                "axis": ctx.reference::<AxisRef>(),
                "options": axis_options_portable_schema(ctx)
            },
            "required": ["target", "axis"],
            "additionalProperties": false
        }
    })
}

pub(super) fn size_scale_schema(ctx: &mut Schema) -> serde_json::Value {
    let pair = grammar::pair(ctx.reference::<f64>());
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "mode": grammar::choices(&["area", "radius"]),
            "range": pair,
            "domain": pair,
            "domain_unit": crate::recipe::units::unit_schema(ctx),
            "domain_equivalency": ctx.reference::<crate::units::Equivalency>()
        }
    })
}

pub(super) fn width_scale_schema(ctx: &mut Schema) -> serde_json::Value {
    let pair = grammar::pair(ctx.reference::<f64>());
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "range": pair,
            "domain": pair,
            "domain_unit": crate::recipe::units::unit_schema(ctx),
            "domain_equivalency": ctx.reference::<crate::units::Equivalency>()
        }
    })
}

fn color_channel_schema(ctx: &mut Schema, scoped: bool) -> serde_json::Value {
    let name = if scoped {
        "ColorChannel"
    } else {
        "LayerColorChannel"
    };
    ctx.named(name, |ctx| {
        let data_ref = if scoped {
            crate::recipe::resolve::DataReference::schema(ctx)
        } else {
            crate::recipe::resolve::DataReference::vector_schema(ctx)
        };
        let color = ctx.reference::<Color>();
        let unit_item = serde_json::json!({
            "oneOf": [
                crate::recipe::units::unit_schema(ctx),
                { "const": false }
            ]
        });
        serde_json::json!({
            "oneOf": [
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "color"],
                    "properties": {
                        "kind": { "const": "fixed" },
                        "color": color
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "colors"],
                    "properties": {
                        "kind": { "const": "literal" },
                        "colors": { "type": "array", "items": ctx.reference::<Color>() }
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "values"],
                    "properties": {
                        "kind": { "const": "numeric" },
                        "values": data_ref,
                        "unit": crate::recipe::units::unit_schema(ctx),
                        "binding": { "type": "string" }
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "values"],
                    "properties": {
                        "kind": { "const": "categorical" },
                        "values": if scoped {
                            crate::recipe::resolve::DataReference::schema(ctx)
                        } else {
                            crate::recipe::resolve::DataReference::vector_schema(ctx)
                        },
                        "binding": { "type": "string" }
                    }
                },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "values", "scale"],
                    "properties": {
                        "kind": { "const": "components" },
                        "values": {
                            "type": "object",
                            "additionalProperties": false,
                            "properties": {
                                "binding": { "type": "string" }
                            },
                            "patternProperties": {
                                "^c[0-9]+$": if scoped {
                                    crate::recipe::resolve::DataReference::schema(ctx)
                                } else {
                                    crate::recipe::resolve::DataReference::vector_schema(ctx)
                                }
                            }
                        },
                        "scale": { "type": "object" },
                        "units": { "type": "array", "items": unit_item },
                        "binding": { "type": "string" }
                    }
                }
            ]
        })
    })
}

pub(super) fn capture_path_color(
    input: &crate::scales::PathColor,
    capture: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let name = match input {
        crate::scales::PathColor::Vertices(_) => "vertices",
        crate::scales::PathColor::Segments(_) => "segments",
    };
    let mut path_channel = InlineTable::new();
    path_channel.insert(
        name,
        capture_color_channel(
            input.channel(),
            capture,
            &format!("{path}.line_color.{name}"),
        )?,
    );
    fields.insert("line_color", path_channel.into());

    Ok(())
}

pub(super) fn read_path_style(item: &Item) -> Result<crate::scales::PathColor> {
    let t = table(item, &["vertices", "segments"])?;
    let (vertices, input) = match (t.get("vertices"), t.get("segments")) {
        (Some(input), None) => (true, input),
        (None, Some(input)) => (false, input),
        _ => return Err(invalid("line_color requires one alignment")),
    };
    let t = table(input, &["kind", "color", "colors"])?;
    let channel = match str_field(t, "kind")? {
        "fixed" => ColorChannel::Fixed(field(t, "color", None)?),
        "literal" => ColorChannel::Literal(
            array_items(
                t.get("colors")
                    .ok_or_else(|| invalid("missing literal colors"))?,
            )?
            .map(|c| Color::decode(c, None))
            .collect::<Result<Vec<_>>>()?,
        ),
        _ => return Err(invalid("a stroke style cannot supply a data binding")),
    };
    Ok(if vertices {
        ColorChannel::vertices(channel)
    } else {
        ColorChannel::segments(channel)
    })
}

pub(super) fn path_color_schema(ctx: &mut Schema) -> serde_json::Value {
    let channel = plot_color_channel_schema(ctx);
    serde_json::json!({"oneOf":[
       {"type":"object","additionalProperties":false,"properties":{"vertices":channel},"required":["vertices"]},
       {"type":"object","additionalProperties":false,"properties":{"segments":channel},"required":["segments"]}
    ]})
}

pub(super) fn plot_color_channel_schema(ctx: &mut Schema) -> serde_json::Value {
    color_channel_schema(ctx, true)
}

pub(super) fn plot_point_size_schema(ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "oneOf": [
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["fixed"],
                "properties": {
                    "fixed": { "type": "number", "minimum": 0.0 }
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["values"],
                "properties": {
                    "values": crate::recipe::resolve::DataReference::schema(ctx),
                    "scale": size_scale_schema(ctx),
                    "binding": { "type": "string" }
                }
            }
        ]
    })
}

pub(super) fn plot_line_width_schema(ctx: &mut Schema) -> serde_json::Value {
    serde_json::json!({
        "oneOf": [
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["fixed"],
                "properties": {
                    "fixed": { "type": "number", "minimum": 0.0 }
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["values"],
                "properties": {
                    "values": crate::recipe::resolve::DataReference::schema(ctx),
                    "scale": width_scale_schema(ctx),
                    "binding": { "type": "string" }
                }
            }
        ]
    })
}

fn axis_type_schema() -> serde_json::Value {
    grammar::choices(&["numeric", "category", "date", "instant", "duration"])
}

fn duration_unit_schema() -> serde_json::Value {
    grammar::choices(crate::recipe::plot_input::DURATION_UNITS)
}

fn element_schema(ctx: &mut Schema) -> serde_json::Value {
    element_schema_for(ctx, false)
}

fn element_schema_for(ctx: &mut Schema, local: bool) -> serde_json::Value {
    let name = if local { "LocalElement" } else { "Element" };
    ctx.named(name, |ctx| {
        let num_val = ctx.reference::<f64>();
        let num_arr = grammar::array(num_val.clone());
        let pair = grammar::pair(num_val.clone());
        let vec_ref = crate::recipe::resolve::DataReference::vector_schema(ctx);
        let coll_ref = crate::recipe::resolve::DataReference::collection_schema(ctx);
        let content_ref = crate::recipe::resolve::DataReference::content_schema(ctx);
        let extent_schema = serde_json::json!({
            "type": "array",
            "minItems": 4,
            "maxItems": 4,
            "items": num_val.clone()
        });
        let origin_schema = grammar::choices(&["upper", "lower"]);
        let sampling_schema = grammar::choices(&["nearest", "bilinear"]);
        let stage_schema = grammar::choices(&["rgba", "values"]);
        let child_ref = element_schema_for(ctx, local);
        let mappings =
            (!local).then(|| ctx.named("StatisticalMappings", statistical::mapping_schema));
        let expression = statistical::expression_schema(ctx);
        let style_props: Vec<(&str, serde_json::Value)> = vec![
            ("coordinate_units", super::anchor_units::schema(ctx)),
            ("name", serde_json::json!({ "type": "string" })),
            ("visible", serde_json::json!({ "type": "boolean" })),
            (
                "fill",
                grammar::any_of([
                    expression.clone(),
                    grammar::literal(false),
                    ctx.reference::<Paint>(),
                ]),
            ),
            (
                "line_color",
                grammar::any_of([expression.clone(), ctx.reference::<Color>()]),
            ),
            (
                "fill_color",
                grammar::any_of([expression.clone(), ctx.reference::<Color>()]),
            ),
            (
                "point_color",
                grammar::any_of([expression.clone(), ctx.reference::<Color>()]),
            ),
            ("stroke", serde_json::json!({})),
            ("fill_rule", serde_json::json!({ "type": "string" })),
            ("point_shape", paths::shape_schema(ctx)),
            ("point_radius", num_val.clone()),
            ("point_outline", serde_json::json!({})),
            ("path_effects", serde_json::json!({ "type": "array" })),
            ("arrow", ctx.reference::<ArrowStyle>()),
            ("opacity", num_val.clone()),
            ("blend", serde_json::json!({ "type": "string" })),
            ("isolation", serde_json::json!({ "type": "string" })),
            ("transform", serde_json::json!({})),
            ("clip", clip_schema(ctx)),
            (
                "at",
                serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["point"],
                    "properties": {
                        "point": pair.clone(),
                        "transform": {}
                    }
                }),
            ),
            ("anchor", ctx.reference::<Anchor>()),
            ("offset", pair),
            ("rotation", num_val.clone()),
            ("viewport", ctx.reference::<crate::layout::Rect>()),
            ("range_effect", grammar::choices(&["include", "exclude"])),
        ];
        let variant = |kind: &str,
                       extra: Vec<(&str, serde_json::Value)>,
                       req: &[&str]|
         -> serde_json::Value {
            let mut props = serde_json::Map::new();
            props.insert("kind".to_owned(), serde_json::json!({ "const": kind }));
            if matches!(kind, "point" | "line" | "ribbon" | "segment" | "crossbar") {
                if let Some(schema) = &mappings {
                    props.insert("mappings".to_owned(), schema.clone());
                }
            }
            for (k, v) in &style_props {
                if (kind == path_text::KIND && !path_text::admits(k))
                    || (kind == "guide" && !GUIDE_ELEMENT_FIELDS.contains(k))
                    || (matches!(*k, "line_color" | "fill_color" | "point_color")
                        && !admits_element_color(kind, k, local))
                {
                    continue;
                }
                props.insert((*k).to_owned(), v.clone());
            }
            for (k, v) in extra {
                props.insert(k.to_owned(), v);
            }
            let mut required: Vec<serde_json::Value> = vec![serde_json::json!("kind")];
            for r in req {
                required.push(serde_json::json!(r));
            }
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": required,
                "properties": props
            })
        };
        let variants = [
            variant(
                "guide",
                vec![("guide", ctx.reference::<crate::elements::GuideSpec>())],
                &["guide"],
            ),
            variant(
                "point",
                vec![
                    ("x", grammar::any_of([num_arr.clone(), expression.clone()])),
                    ("y", grammar::any_of([num_arr.clone(), expression.clone()])),
                ],
                &[],
            ),
            variant(
                "line",
                vec![
                    ("connection", ctx.reference::<ConnectionTemplate>()),
                    ("x", grammar::any_of([num_arr.clone(), expression.clone()])),
                    ("y", grammar::any_of([num_arr.clone(), expression.clone()])),
                ],
                &[],
            ),
            variant(
                "segment",
                vec![
                    ("x0", num_arr.clone()),
                    ("y0", num_arr.clone()),
                    ("x1", num_arr.clone()),
                    ("y1", num_arr.clone()),
                ],
                &[],
            ),
            variant(
                "bracket",
                vec![
                    ("endpoints", grammar::pair(ctx.reference::<DataPosition>())),
                    ("shape", ctx.reference::<BracketShape>()),
                    ("side", ctx.reference::<BracketSide>()),
                    (
                        "bracket_depth_px",
                        serde_json::json!({"type":"number","exclusiveMinimum":0}),
                    ),
                    ("bracket_offset_px", serde_json::json!({"type":"number"})),
                    ("text", ctx.reference::<Text>()),
                ],
                &[],
            ),
            variant("rects", vec![], &[]),
            variant(
                "paths",
                vec![("shapes", grammar::array(path2d_schema(ctx)))],
                &["shapes"],
            ),
            variant(
                "face",
                vec![("shapes", shapes::face_schema(ctx))],
                &["shapes"],
            ),
            variant(
                "multi_polygon",
                vec![("shapes", shapes::faces_schema(ctx))],
                &["shapes"],
            ),
            variant(
                "polygons",
                vec![("shapes", shapes::faces_schema(ctx))],
                &["shapes"],
            ),
            variant("path", vec![("path", paths::schema(ctx))], &["path"]),
            variant(
                "arc",
                vec![
                    ("cx", num_arr.clone()),
                    ("cy", num_arr.clone()),
                    ("radius", num_arr.clone()),
                    ("start", num_arr.clone()),
                    ("end", num_arr.clone()),
                    ("is_sweep", serde_json::json!({ "type": "boolean" })),
                    ("unit", grammar::choices(&["degree", "radian"])),
                ],
                &[],
            ),
            variant(
                "curve",
                vec![
                    ("x0", num_arr.clone()),
                    ("y0", num_arr.clone()),
                    ("x1", num_arr.clone()),
                    ("y1", num_arr.clone()),
                    ("curvature", num_val.clone()),
                    ("angle", num_val.clone()),
                    (
                        "control_points",
                        serde_json::json!({ "type": "integer", "minimum": 0 }),
                    ),
                    ("square", serde_json::json!({ "type": "boolean" })),
                    ("inflect", serde_json::json!({ "type": "boolean" })),
                    ("space", grammar::choices(&["projected", "data"])),
                ],
                &[],
            ),
            variant(
                "image_asset",
                vec![
                    (
                        "asset",
                        grammar::any_of([
                            serde_json::json!({ "type": "string" }),
                            content_ref.clone(),
                        ]),
                    ),
                    ("width", num_val.clone()),
                    ("height", num_val.clone()),
                    (
                        "rendering",
                        grammar::choices(&["auto", "smooth", "crisp-edges", "pixelated"]),
                    ),
                ],
                &["asset"],
            ),
            variant(
                "rect",
                vec![
                    ("x", num_val.clone()),
                    ("y", num_val.clone()),
                    ("width", num_val.clone()),
                    ("height", num_val),
                ],
                &["x", "y", "width", "height"],
            ),
            variant("polygon", vec![("path", paths::schema(ctx))], &["path"]),
            variant(
                "ribbon",
                vec![
                    ("x", grammar::any_of([num_arr.clone(), expression.clone()])),
                    (
                        "lower",
                        grammar::any_of([num_arr.clone(), expression.clone()]),
                    ),
                    ("upper", grammar::any_of([num_arr, expression.clone()])),
                ],
                &[],
            ),
            variant(
                "crossbar",
                vec![
                    ("binding", serde_json::json!({ "type": "string" })),
                    ("x", grammar::any_of([vec_ref.clone(), expression.clone()])),
                    ("x_type", axis_type_schema()),
                    ("x_cf_time", ctx.reference::<crate::data::CfTimeReference>()),
                    ("x_duration_unit", duration_unit_schema()),
                    (
                        "lower",
                        grammar::any_of([vec_ref.clone(), expression.clone()]),
                    ),
                    (
                        "middle",
                        grammar::any_of([vec_ref.clone(), expression.clone()]),
                    ),
                    (
                        "upper",
                        grammar::any_of([vec_ref.clone(), expression.clone()]),
                    ),
                    (
                        "notch_lower",
                        grammar::any_of([vec_ref.clone(), expression.clone()]),
                    ),
                    (
                        "notch_upper",
                        grammar::any_of([vec_ref.clone(), expression]),
                    ),
                    ("orientation", grammar::choices(&["vertical", "horizontal"])),
                    ("body_width", crate::recipe::bar_controls::width_schema(ctx)),
                    (
                        "notch_width_ratio",
                        serde_json::json!({"type": "number", "exclusiveMinimum": 0, "maximum": 1}),
                    ),
                    ("notches_enabled", serde_json::json!({ "type": "boolean" })),
                    (
                        "middle_stroke",
                        grammar::any_of([
                            serde_json::json!({ "const": "none" }),
                            stroke_schema(ctx),
                        ]),
                    ),
                    ("middle_visible", serde_json::json!({ "type": "boolean" })),
                    ("position", ctx.reference::<crate::plots::Positions>()),
                ],
                &[],
            ),
            variant(
                "panel_tag",
                vec![
                    ("text", Text::recipe_content_schema(ctx)),
                    (
                        "text_position",
                        ctx.reference::<crate::coordinates::DataAreaCorner>(),
                    ),
                ],
                &["text", "text_position"],
            ),
            variant(
                "text",
                vec![
                    ("text", Text::recipe_content_schema(ctx)),
                    (
                        "text_position",
                        ctx.reference::<crate::text::TextPosition>(),
                    ),
                ],
                &["text"],
            ),
            grammar::with(
                variant(
                    path_text::KIND,
                    vec![
                        ("text", Text::recipe_content_schema(ctx)),
                        ("guide", path_text::schema(ctx)),
                        ("range_effect", grammar::literal("exclude")),
                    ],
                    &["text", "guide"],
                ),
                serde_json::json!({
                    "if":{"properties":{"guide":grammar::required(&["element"])}},
                    "then":grammar::forbidden(path_text::FRAME_FIELDS)
                }),
            ),
            variant(
                "group",
                vec![("children", grammar::array(child_ref.clone()))],
                &["children"],
            ),
            variant(
                "markers",
                vec![
                    ("binding", serde_json::json!({ "type": "string" })),
                    ("x", vec_ref.clone()),
                    ("x_type", axis_type_schema()),
                    ("x_cf_time", ctx.reference::<crate::data::CfTimeReference>()),
                    ("x_duration_unit", duration_unit_schema()),
                    ("y", vec_ref.clone()),
                    ("y_type", axis_type_schema()),
                    ("y_cf_time", ctx.reference::<crate::data::CfTimeReference>()),
                    ("y_duration_unit", duration_unit_schema()),
                    ("source_rows", vec_ref),
                    ("symbol", child_ref),
                ],
                &["x", "y", "symbol"],
            ),
            variant(
                "pixel_image",
                vec![
                    ("mode", serde_json::json!({ "const": "scalar" })),
                    ("binding", serde_json::json!({ "type": "string" })),
                    ("values", coll_ref.clone()),
                    ("extent", extent_schema.clone()),
                    ("origin", origin_schema.clone()),
                    ("sampling", sampling_schema.clone()),
                    ("stage", stage_schema),
                    ("color_scale", ctx.reference::<ContinuousColorScale>()),
                    ("missing_color", ctx.reference::<Color>()),
                ],
                &["mode", "values"],
            ),
            variant(
                "pixel_image",
                vec![
                    ("mode", serde_json::json!({ "const": "rgba8" })),
                    ("pixels", content_ref.clone()),
                    ("extent", extent_schema.clone()),
                    ("origin", origin_schema.clone()),
                    ("sampling", sampling_schema.clone()),
                ],
                &["mode", "pixels"],
            ),
            variant(
                "pixel_image",
                vec![
                    ("mode", serde_json::json!({ "const": "components" })),
                    ("binding", serde_json::json!({ "type": "string" })),
                    (
                        "components",
                        serde_json::json!({
                            "type": "object",
                            "additionalProperties": false,
                            "properties": {
                                "binding": { "type": "string" }
                            },
                            "patternProperties": {
                                "^c[0-9]+$": coll_ref
                            }
                        }),
                    ),
                    ("scale", serde_json::json!({ "type": "object" })),
                    ("extent", extent_schema),
                    ("origin", origin_schema),
                    ("sampling", sampling_schema),
                ],
                &["mode", "components", "scale"],
            ),
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["kind", "frozen"],
                "properties": {
                    "kind": { "const": "frozen" },
                    "frozen": content_ref,
                    "coordinate_units":super::anchor_units::schema(ctx),
                    "name": { "type": "string" },
                    "visible": { "type": "boolean" },
                    "opacity": ctx.reference::<f64>(),
                    "blend": { "type": "string" },
                    "isolation": { "type": "string" },
                    "transform": {},
                    "clip": clip_schema(ctx),
                    "at": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["point"],
                        "properties": {
                            "point": grammar::pair(ctx.reference::<f64>()),
                            "transform": {}
                        }
                    },
                    "anchor": ctx.reference::<Anchor>(),
                    "offset": grammar::pair(ctx.reference::<f64>()),
                    "rotation": ctx.reference::<f64>(),
                    "viewport": ctx.reference::<crate::layout::Rect>(),
                    "range_effect": grammar::choices(&["include", "exclude"])
                }
            }),
        ];
        if local {
            local::variants(ctx, variants)
        } else {
            grammar::one_of(variants)
        }
    })
}

pub(super) fn added_layers_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::one_of(layer_variants(ctx)))
}

fn layer_variants(ctx: &mut Schema) -> [serde_json::Value; 2] {
    let domain_use = grammar::choices(&["include", "ignore", "x_only", "y_only"]);
    let scoped_ref = crate::recipe::resolve::DataReference::schema(ctx);
    let vec_ref = crate::recipe::resolve::DataReference::vector_schema(ctx);
    let sci = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "slot", "plot"],
        "properties": {
            "kind": { "const": "scientific" },
            "slot": { "type": "integer", "minimum": 0 },
            "binding": { "type": "string" },
            "name": { "type": "string" },
            "plot": super::schema(ctx),
            "visible": { "type": "boolean" },
            "facet_target": view_target_schema(ctx),
            "split": scoped_ref.clone(),
            "split_col": scoped_ref,
            "source_view": ctx.reference::<FacetCell>(),
            "source_filters": source_filters::schema(ctx),
            "source_region": ctx.reference::<PanelPath>(),
            "x_axis": ctx.reference::<AxisRef>(),
            "y_axis": ctx.reference::<AxisRef>(),
            "clip": clip_schema(ctx),
            "domain_use": domain_use.clone(),
            "layer_key": ctx.reference::<LayerKey>(),
            "color_offset": { "type": "integer", "minimum": 0 },
            "from_read_element": { "type": "boolean" }
        }
    });
    let authored = grammar::object(
        [
            ("kind", grammar::literal("authored")),
            (
                "slot",
                serde_json::json!({ "type": "integer", "minimum": 0 }),
            ),
            ("binding", grammar::primitive("string")),
            ("name", grammar::primitive("string")),
            ("elements", grammar::array(element_schema(ctx))),
            ("geometry_columns", grammar::primitive("boolean")),
            ("stat", statistical::declaration_schema(ctx)),
            ("weights", vec_ref.clone()),
            ("weight_kind", grammar::choices(&["case", "frequency"])),
            ("sampling_units", vec_ref.clone()),
            ("compare_key", vec_ref.clone()),
            ("compare_key_type", axis_type_schema()),
            (
                "compare_key_cf_time",
                ctx.reference::<crate::data::CfTimeReference>(),
            ),
            ("compare_key_duration_unit", duration_unit_schema()),
            ("x", vec_ref.clone()),
            ("x_type", axis_type_schema()),
            ("x_cf_time", ctx.reference::<crate::data::CfTimeReference>()),
            ("x_duration_unit", duration_unit_schema()),
            ("y", vec_ref.clone()),
            ("y_type", axis_type_schema()),
            ("y_cf_time", ctx.reference::<crate::data::CfTimeReference>()),
            ("y_duration_unit", duration_unit_schema()),
            ("hue", vec_ref.clone()),
            ("group", vec_ref.clone()),
            ("source_rows", vec_ref.clone()),
            ("x0", vec_ref.clone()),
            ("x0_type", axis_type_schema()),
            (
                "x0_cf_time",
                ctx.reference::<crate::data::CfTimeReference>(),
            ),
            ("x0_duration_unit", duration_unit_schema()),
            ("y0", vec_ref.clone()),
            ("y0_type", axis_type_schema()),
            (
                "y0_cf_time",
                ctx.reference::<crate::data::CfTimeReference>(),
            ),
            ("y0_duration_unit", duration_unit_schema()),
            ("x1", vec_ref.clone()),
            ("x1_type", axis_type_schema()),
            (
                "x1_cf_time",
                ctx.reference::<crate::data::CfTimeReference>(),
            ),
            ("x1_duration_unit", duration_unit_schema()),
            ("y1", vec_ref.clone()),
            ("y1_type", axis_type_schema()),
            (
                "y1_cf_time",
                ctx.reference::<crate::data::CfTimeReference>(),
            ),
            ("y1_duration_unit", duration_unit_schema()),
            ("lower", vec_ref.clone()),
            ("middle", vec_ref.clone()),
            ("upper", vec_ref.clone()),
            ("notch_lower", vec_ref.clone()),
            ("notch_upper", vec_ref.clone()),
            ("body_width", crate::recipe::bar_controls::width_schema(ctx)),
            ("position", ctx.reference::<crate::plots::Positions>()),
            ("text", vec_ref.clone()),
            ("arc_radius", vec_ref.clone()),
            ("arc_start", vec_ref.clone()),
            ("arc_end", vec_ref.clone()),
            ("arc_is_sweep", grammar::primitive("boolean")),
            ("arc_unit", grammar::choices(&["degree", "radian"])),
            ("point_color", color_channel_schema(ctx, false)),
            (
                "continuous_color_scale",
                ctx.reference::<ContinuousColorScale>(),
            ),
            (
                "categorical_color_scale",
                ctx.reference::<crate::theme::CategoricalColorScale>(),
            ),
            (
                "point_size",
                grammar::object(
                    [
                        ("values", vec_ref.clone()),
                        ("scale", size_scale_schema(ctx)),
                        ("binding", grammar::primitive("string")),
                    ],
                    &["values"],
                ),
            ),
            (
                "line_width",
                grammar::object(
                    [
                        ("values", vec_ref.clone()),
                        ("scale", width_scale_schema(ctx)),
                        ("binding", grammar::primitive("string")),
                    ],
                    &["values"],
                ),
            ),
            ("clip", clip_schema(ctx)),
            ("coordinate_units", super::anchor_units::schema(ctx)),
            ("x_axis", ctx.reference::<AxisRef>()),
            ("y_axis", ctx.reference::<AxisRef>()),
            ("transform", serde_json::json!({})),
            ("visible", grammar::primitive("boolean")),
            ("facet_target", view_target_schema(ctx)),
            ("split", vec_ref.clone()),
            ("split_col", vec_ref),
            ("source_filters", source_filters::schema(ctx)),
            ("domain_use", domain_use),
            ("layer_key", ctx.reference::<LayerKey>()),
            ("from_read_element", grammar::primitive("boolean")),
        ],
        &["slot", "elements"],
    );
    let authored = grammar::with(
        authored,
        serde_json::json!({"dependentRequired":{"weight_kind":["weights"]}}),
    );
    [sci, authored]
}

impl TryEncode for LayerKey {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        let kind = match self {
            Self::Auto => "auto",
            Self::Hidden => "hidden",
            Self::Label(_) => "label",
        };
        fields.insert("kind", kind.into());
        if let Self::Label(text) = self {
            fields.insert("text", text.encode_field(writer, "text")?);
        }
        Ok(fields.into())
    }
}

impl Codec for LayerKey {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::object([("kind", grammar::choices(&["auto", "hidden"]))], &["kind"]),
            grammar::object(
                [
                    ("kind", grammar::literal("label")),
                    ("text", Text::recipe_content_schema(ctx)),
                ],
                &["kind", "text"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["kind", "text"])?;
        match str_field(fields, "kind")? {
            "auto" | "hidden" if fields.contains_key("text") => {
                Err(invalid("only a label key accepts text"))
            }
            "auto" => Ok(Self::Auto),
            "hidden" => Ok(Self::Hidden),
            "label" => Ok(Self::Label(
                field::<Text>(fields, "text", None)?.require_recipe_content("layer key")?,
            )),
            other => Err(invalid(format!("unknown layer key kind {other:?}"))),
        }
    }
}

const SCIENTIFIC_LAYER_FIELDS: &[&str] = &[
    "kind",
    "slot",
    "binding",
    "name",
    "plot",
    "visible",
    "facet_target",
    "split",
    "split_col",
    "source_filters",
    "source_view",
    "source_region",
    "x_axis",
    "y_axis",
    "clip",
    "domain_use",
    "layer_key",
    "color_offset",
    "from_read_element",
];

const AUTHORED_LAYER_FIELDS: &[&str] = &[
    "geometry_columns",
    "coordinate_units",
    "kind",
    "slot",
    "binding",
    "name",
    "elements",
    "stat",
    "weights",
    "weight_kind",
    "sampling_units",
    "compare_key",
    "compare_key_type",
    "compare_key_cf_time",
    "compare_key_duration_unit",
    "x",
    "x_type",
    "x_cf_time",
    "x_duration_unit",
    "y",
    "y_type",
    "y_cf_time",
    "y_duration_unit",
    "hue",
    "group",
    "source_rows",
    "x0",
    "x0_type",
    "x0_cf_time",
    "x0_duration_unit",
    "y0",
    "y0_type",
    "y0_cf_time",
    "y0_duration_unit",
    "x1",
    "x1_type",
    "x1_cf_time",
    "x1_duration_unit",
    "y1",
    "y1_type",
    "y1_cf_time",
    "y1_duration_unit",
    "lower",
    "middle",
    "upper",
    "notch_lower",
    "notch_upper",
    "body_width",
    "position",
    "text",
    "arc_radius",
    "arc_start",
    "arc_end",
    "arc_is_sweep",
    "arc_unit",
    "point_color",
    "continuous_color_scale",
    "categorical_color_scale",
    "point_size",
    "line_width",
    "clip",
    "x_axis",
    "y_axis",
    "transform",
    "visible",
    "facet_target",
    "split",
    "split_col",
    "source_filters",
    "domain_use",
    "layer_key",
    "from_read_element",
];

struct PendingScientificLayer {
    slot: usize,
    plot: Box<super::Blueprint>,
    name: Option<String>,
    visible: bool,
    facet_target: Option<ViewTarget>,
    split: Option<BindingRequirement>,
    split_col: Option<BindingRequirement>,
    source_filters: Vec<source_filters::Pending>,
    source_view: Option<crate::layout::FacetCell>,
    source_region: Option<PanelPath>,
    x_axis: Option<AxisRef>,
    y_axis: Option<AxisRef>,
    clip: Option<paths::Input<DataClip>>,
    domain_use: DomainUse,
    layer_key: Option<LayerKey>,
    color_offset: usize,
    from_read_element: bool,
}

struct PendingAuthoredLayer {
    coordinate_binding: CoordinateBinding,
    slot: usize,
    name: Option<String>,
    elements: Vec<PendingElement>,
    stat: Option<crate::stats::Stat>,
    grid: Option<BindingRequirement>,
    weights: Option<BindingRequirement>,
    weight_kind: crate::stats::WeightKind,
    sampling_units: Option<BindingRequirement>,
    compare_key: Option<PendingAxis>,
    x: Option<PendingAxis>,
    y: Option<PendingAxis>,
    hue: Option<BindingRequirement>,
    group: Option<BindingRequirement>,
    source_rows: Option<BindingRequirement>,
    x0: Option<PendingAxis>,
    y0: Option<PendingAxis>,
    x1: Option<PendingAxis>,
    y1: Option<PendingAxis>,
    lower: Option<BindingRequirement>,
    middle: Option<BindingRequirement>,
    upper: Option<BindingRequirement>,
    notch_lower: Option<BindingRequirement>,
    notch_upper: Option<BindingRequirement>,
    body_width: Option<crate::recipe::bar_controls::WidthPlan>,
    position: Option<crate::plots::Positions>,
    text: Option<BindingRequirement>,
    arc_radius: Option<BindingRequirement>,
    arc_start: Option<BindingRequirement>,
    arc_end: Option<BindingRequirement>,
    arc_is_sweep: bool,
    arc_unit: AngleUnit,
    point_color: Option<BuildColorChannel>,
    continuous_color_scale: Option<ContinuousColorScale>,
    categorical_color_scale: Option<crate::theme::CategoricalColorScale>,
    point_size: Option<(BindingRequirement, SizeScale)>,
    line_width: Option<(BindingRequirement, WidthScale)>,
    clip: paths::Input<DataClip>,
    coordinate_refs: crate::elements::measurements::LayerReferences,
    x_axis: Option<AxisRef>,
    y_axis: Option<AxisRef>,
    transform: Option<Transform2D>,
    visible: bool,
    facet_target: Option<ViewTarget>,
    split: Option<BindingRequirement>,
    split_col: Option<BindingRequirement>,
    source_filters: Vec<source_filters::Pending>,
    domain_use: DomainUse,
    layer_key: LayerKey,
    from_read_element: bool,
}

enum PendingAddedLayer {
    Authored(Box<PendingAuthoredLayer>),
    Scientific(Box<PendingScientificLayer>),
}

impl PendingAddedLayer {
    fn build(self, resolver: &mut Resolver<'_>) -> Result<AddedLayerEntry> {
        match self {
            Self::Authored(boxed) => {
                let PendingAuthoredLayer {
                    coordinate_binding,
                    source_filters,
                    slot,
                    name,
                    elements,
                    stat,
                    grid,
                    weights,
                    weight_kind,
                    sampling_units,
                    compare_key,
                    x,
                    y,
                    hue,
                    group,
                    source_rows,
                    x0,
                    y0,
                    x1,
                    y1,
                    lower,
                    middle,
                    upper,
                    notch_lower,
                    notch_upper,
                    body_width,
                    position,
                    text,
                    arc_radius,
                    arc_start,
                    arc_end,
                    arc_is_sweep,
                    arc_unit,
                    point_color,
                    continuous_color_scale,
                    categorical_color_scale,
                    point_size,
                    line_width,
                    coordinate_refs,
                    clip,
                    x_axis,
                    y_axis,
                    transform,
                    visible,
                    facet_target,
                    split,
                    split_col,
                    domain_use,
                    layer_key,
                    from_read_element,
                } = *boxed;
                let layer = resolver.with_nested_layer(|res| {
                    let els = elements
                        .into_iter()
                        .map(|pending| pending.build(res))
                        .collect::<Result<Vec<_>>>()?;
                    let mut layer = AuthoredLayer::new(els);
                    layer.coordinate_binding = coordinate_binding;
                    layer.name = name;
                    layer.x = x.map(|axis| axis.resolve(res)).transpose()?;
                    layer.y = y.map(|axis| axis.resolve(res)).transpose()?;
                    layer.hue = hue.map(|req| req.discrete_keys(res)).transpose()?;
                    layer.group = group.map(|req| req.discrete_keys(res)).transpose()?;
                    layer.source_rows = source_rows.map(|req| req.source_rows(res)).transpose()?;
                    layer.weights = match weights {
                        None => None,
                        Some(req) if weight_kind == crate::stats::WeightKind::Frequency => {
                            Some(crate::stats::FitWeights::Frequency(
                                res.integer(&req.reference)
                                    .map_err(|error| req.context(error))?,
                            ))
                        }
                        Some(req) => Some(crate::stats::FitWeights::Numeric(req.numeric(res)?)),
                    };
                    layer.sampling_units = sampling_units
                        .map(|req| req.key_category(res))
                        .transpose()?;
                    layer.compare_key = compare_key.map(|axis| axis.resolve(res)).transpose()?;
                    layer.x0 = x0.map(|axis| axis.resolve(res)).transpose()?;
                    layer.y0 = y0.map(|axis| axis.resolve(res)).transpose()?;
                    layer.x1 = x1.map(|axis| axis.resolve(res)).transpose()?;
                    layer.y1 = y1.map(|axis| axis.resolve(res)).transpose()?;
                    layer.lower = lower.map(|req| req.numeric(res)).transpose()?;
                    layer.middle = middle.map(|req| req.numeric(res)).transpose()?;
                    layer.upper = upper.map(|req| req.numeric(res)).transpose()?;
                    layer.notch_lower = notch_lower.map(|req| req.numeric(res)).transpose()?;
                    layer.notch_upper = notch_upper.map(|req| req.numeric(res)).transpose()?;
                    layer.body_width = body_width.map(|plan| plan.resolve(res)).transpose()?;
                    layer.position = position;
                    layer.text = text.map(|req| req.category(res)).transpose()?;
                    layer.arc_radius = arc_radius.map(|req| req.numeric(res)).transpose()?;
                    layer.arc_start = arc_start.map(|req| req.numeric(res)).transpose()?;
                    layer.arc_end = arc_end.map(|req| req.numeric(res)).transpose()?;
                    layer.arc_is_sweep = arc_is_sweep;
                    layer.arc_unit = arc_unit;
                    layer.point_color = point_color.map(|build| build(res)).transpose()?;
                    layer.continuous_color_scale = continuous_color_scale;
                    layer.categorical_color_scale = categorical_color_scale;
                    layer.point_size = point_size
                        .map(|(req, sc)| Ok::<_, Error>((req.numeric(res)?, sc)))
                        .transpose()?;
                    layer.line_width = line_width
                        .map(|(req, sc)| Ok::<_, Error>((req.numeric(res)?, sc)))
                        .transpose()?;
                    layer.clip = clip.build(res)?;
                    if coordinate_refs.clip != [None, None]
                        && !matches!(layer.clip, DataClip::Path { .. })
                    {
                        return Err(invalid("clip units require a layer clip path"));
                    }
                    layer.coordinate_refs = coordinate_refs;
                    layer.x_axis = x_axis;
                    layer.y_axis = y_axis;
                    layer.transform = transform;
                    layer.visible = visible;
                    layer.facet_target = facet_target;
                    layer.split = split.map(|req| req.category(res)).transpose()?;
                    layer.split_col = split_col.map(|req| req.category(res)).transpose()?;
                    layer.domain_use = domain_use;
                    layer.layer_key = layer_key;
                    layer.from_read_element = from_read_element;
                    layer.overlay_row_mask =
                        source_filters::resolve(source_filters, layer.row_count(), res)?;
                    let stat = if let Some(grid) = grid {
                        let density = stat
                            .and_then(|s| s.as_density())
                            .ok_or_else(|| invalid("grid requires a density statistic"))?;
                        let points = res.with_nested_layer(|res| grid.numeric(res))?;
                        Some(density.grid(points)?.into())
                    } else {
                        stat
                    };
                    layer.stat = stat.map(|stat| stat.bound_to(&layer));
                    layer.validate_alignment()?;
                    layer.validate_mappings(true)?;
                    Ok(layer)
                })?;
                Ok(AddedLayerEntry::authored(slot, layer))
            }
            Self::Scientific(boxed) => {
                let PendingScientificLayer {
                    source_filters,
                    slot,
                    plot,
                    name,
                    visible,
                    facet_target,
                    split,
                    split_col,
                    source_view,
                    source_region,
                    x_axis,
                    y_axis,
                    clip,
                    domain_use,
                    layer_key,
                    color_offset,
                    from_read_element,
                } = *boxed;
                let (source, split, split_col) = resolver.with_nested_plot(|res| {
                    let mut source = plot.build_description(res)?;
                    if !source_filters.is_empty() {
                        let rows = source.input_ref().len();
                        source.payload_mut().overlay_row_mask =
                            source_filters::resolve(source_filters, Some(rows), res)?;
                    }
                    let split = split.map(|req| req.category(res)).transpose()?;
                    let split_col = split_col.map(|req| req.category(res)).transpose()?;
                    let extra_labels = res.take_captured_labels();
                    source.payload_mut().labels = std::mem::take(&mut source.payload_mut().labels)
                        .with_captured_aliases_from(&extra_labels);
                    Ok((source, split, split_col))
                })?;
                let mut sci = crate::builder::ScientificLayer {
                    source,
                    name,
                    visible,
                    facet_target,
                    split,
                    split_col,
                    source_view,
                    source_region,
                    x_axis,
                    y_axis,
                    clip: clip.map(|value| value.build(resolver)).transpose()?,
                    domain_use,
                    key_from_overlay: false,
                    color_offset,
                    from_read_element,
                };
                if let Some(key) = layer_key {
                    sci.set_attachment_key(key);
                }
                if !sci.visible && sci.source.primary_visible_override().is_none() {
                    sci.source.set_primary_visible(Some(false));
                }
                Ok(AddedLayerEntry::scientific(slot, sci))
            }
        }
    }
}

fn encode_added_layer(
    mut writer: Writer<'_>,
    plot: &PlotDescription,
    entry: &AddedLayerEntry,
    idx: usize,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    if let Some(sci) = entry.as_scientific() {
        let mut t = InlineTable::new();
        t.insert("kind", Value::from("scientific"));
        t.insert("slot", entry.slot.encode());
        if let Some(n) = &sci.name {
            t.insert("name", Value::from(n.as_str()));
        }
        let (plot_val, split_val, split_col_val) = capture.with_nested_plot(|cap| {
            cap.owner(&format!("layer_{idx}"), |cap| {
                let plot_path = format!("{path}.plot");
                let plot_val =
                    sci.source
                        .capture_recipe_body(cap, &plot_path, sci.key_from_overlay)?;
                source_filters::capture(
                    sci.source.payload.overlay_row_mask.as_ref(),
                    &mut t,
                    cap,
                    path,
                )?;
                let split_val = sci
                    .split
                    .as_ref()
                    .map(|sp| cap.category(sp, "split", &format!("{path}.split")))
                    .transpose()?;
                let split_col_val = sci
                    .split_col
                    .as_ref()
                    .map(|spc| cap.category(spc, "split_col", &format!("{path}.split_col")))
                    .transpose()?;
                Ok((plot_val, split_val, split_col_val))
            })
        })?;
        t.insert("plot", plot_val);
        if !sci.visible {
            t.insert("visible", Value::from(false));
        }
        if let Some(ft) = &sci.facet_target {
            t.insert("facet_target", encode_view_target(ft)?);
        }
        if let Some(sp) = split_val {
            t.insert("split", sp);
        }
        if let Some(spc) = split_col_val {
            t.insert("split_col", spc);
        }
        if let Some(sv) = &sci.source_view {
            t.insert("source_view", sv.portable_value()?);
        }
        if let Some(sr) = &sci.source_region {
            t.insert("source_region", sr.encode());
        }
        if let Some(xa) = &sci.x_axis {
            t.insert("x_axis", xa.encode());
        }
        if let Some(ya) = &sci.y_axis {
            t.insert("y_axis", ya.encode());
        }
        if let Some(cl) = &sci.clip {
            t.insert("clip", encode_clip(cl));
        }
        if sci.domain_use != DomainUse::Include {
            t.insert("domain_use", Value::from(sci.domain_use.as_str()));
        }
        if sci.key_from_overlay {
            t.insert(
                "layer_key",
                sci.attachment_key().encode_field(writer, "layer_key")?,
            );
        }
        if sci.color_offset > 0 {
            t.insert("color_offset", sci.color_offset.encode());
        }
        if sci.from_read_element {
            t.insert("from_read_element", Value::from(true));
        }
        return Ok(Value::from(t));
    }
    let l = entry.as_authored().expect("authored added layer");
    let mut t = InlineTable::new();
    if l.coordinate_binding == CoordinateBinding::Geometry {
        t.insert("geometry_columns", Value::from(true));
    }
    if let Some(stat) = &l.stat {
        t.insert("stat", statistical::encode(stat, path, capture)?);
    }
    t.insert("slot", entry.slot.encode());
    if let Some(n) = &l.name {
        t.insert("name", Value::from(n.as_str()));
    }
    capture.with_nested_plot(|cap| {
        cap.owner(&format!("layer_{idx}"), |cap| {
            let mut els = Array::new();
            for (el_idx, e) in l.elements.iter().enumerate() {
                let mut encoded = capture_element(
                    e,
                    Some(plot),
                    Some(cap),
                    writer.as_deref_mut(),
                    &format!("{path}.elements[{el_idx}]"),
                    false,
                )?;
                statistical::capture(e, l.stat.as_ref(), &mut encoded)?;
                els.push(encoded);
            }
            t.insert("elements", Value::from(els));
            if let Some(v) = &l.weights {
                match v {
                    crate::stats::FitWeights::Numeric(v) => {
                        t.insert(
                            "weights",
                            cap.numeric(v, "weights", &format!("{path}.weights"))?,
                        );
                        t.insert("weight_kind", Value::from("case"));
                    }
                    crate::stats::FitWeights::Frequency(v) => {
                        t.insert(
                            "weights",
                            cap.integer(v, "weights", &format!("{path}.weights"))?,
                        );
                        t.insert("weight_kind", Value::from("frequency"));
                    }
                }
            }
            if let Some(units) = &l.sampling_units {
                t.insert(
                    "sampling_units",
                    cap.keys(
                        &units.key_values(),
                        "sampling_units",
                        &format!("{path}.sampling_units"),
                    )?,
                );
            }
            if let Some(v) = &l.compare_key {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "compare_key",
                    "compare_key_type",
                    &format!("{path}.compare_key"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.x {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "x",
                    "x_type",
                    &format!("{path}.x"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.y {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "y",
                    "y_type",
                    &format!("{path}.y"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.hue {
                t.insert("hue", cap.category(v, "hue", &format!("{path}.hue"))?);
            }
            if let Some(v) = &l.group {
                t.insert("group", cap.category(v, "group", &format!("{path}.group"))?);
            }
            if let Some(sr) = &l.source_rows {
                t.insert(
                    "source_rows",
                    cap.rows(sr, "source_rows", &format!("{path}.source_rows"))?,
                );
            }
            if let Some(v) = &l.x0 {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "x0",
                    "x0_type",
                    &format!("{path}.x0"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.y0 {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "y0",
                    "y0_type",
                    &format!("{path}.y0"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.x1 {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "x1",
                    "x1_type",
                    &format!("{path}.x1"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.y1 {
                crate::recipe::plot_input::capture_axis_at(
                    v,
                    "y1",
                    "y1_type",
                    &format!("{path}.y1"),
                    &mut t,
                    cap,
                )?;
            }
            if let Some(v) = &l.lower {
                t.insert("lower", cap.numeric(v, "lower", &format!("{path}.lower"))?);
            }
            if let Some(v) = &l.middle {
                t.insert(
                    "middle",
                    cap.numeric(v, "middle", &format!("{path}.middle"))?,
                );
            }
            if let Some(v) = &l.upper {
                t.insert("upper", cap.numeric(v, "upper", &format!("{path}.upper"))?);
            }
            if let Some(v) = &l.notch_lower {
                t.insert(
                    "notch_lower",
                    cap.numeric(v, "notch_lower", &format!("{path}.notch_lower"))?,
                );
            }
            if let Some(v) = &l.notch_upper {
                t.insert(
                    "notch_upper",
                    cap.numeric(v, "notch_upper", &format!("{path}.notch_upper"))?,
                );
            }
            if let Some(w) = &l.body_width {
                t.insert(
                    "body_width",
                    crate::recipe::bar_controls::capture_width(
                        w,
                        &format!("{path}.body_width"),
                        "body_width",
                        cap,
                    )?,
                );
            }
            if let Some(pos) = &l.position {
                t.insert("position", pos.try_encode(writer.as_deref_mut())?);
            }
            if let Some(v) = &l.text {
                t.insert("text", cap.category(v, "text", &format!("{path}.text"))?);
            }
            if let Some(v) = &l.arc_radius {
                t.insert(
                    "arc_radius",
                    cap.numeric(v, "arc_radius", &format!("{path}.arc_radius"))?,
                );
            }
            if let Some(v) = &l.arc_start {
                t.insert(
                    "arc_start",
                    cap.numeric(v, "arc_start", &format!("{path}.arc_start"))?,
                );
            }
            if let Some(v) = &l.arc_end {
                t.insert(
                    "arc_end",
                    cap.numeric(v, "arc_end", &format!("{path}.arc_end"))?,
                );
                t.insert("arc_is_sweep", Value::from(l.arc_is_sweep));
                t.insert("arc_unit", Value::from(l.arc_unit.as_str()));
            }
            if let Some(ch) = &l.point_color {
                t.insert(
                    "point_color",
                    capture_color_channel(ch, cap, &format!("{path}.point_color"))?,
                );
            }
            if let Some(cs) = &l.continuous_color_scale {
                if !cs.is_portable() {
                    return Err(invalid(
                        "added layer continuous_color_scale with non-portable normalization cannot be exported in a portable recipe",
                    ));
                }
                t.insert("continuous_color_scale", cs.try_encode(None)?);
            }
            if let Some(cat) = &l.categorical_color_scale {
                t.insert("categorical_color_scale", cat.encode());
            }
            if let Some((vals, sc)) = &l.point_size {
                let mut pt = InlineTable::new();
                pt.insert(
                    "values",
                    cap.numeric(vals, "point_size", &format!("{path}.point_size.values"))?,
                );
                pt.insert("scale", encode_size_scale(sc)?);
                t.insert("point_size", Value::from(pt));
            }
            if let Some((vals, sc)) = &l.line_width {
                let mut wt = InlineTable::new();
                wt.insert(
                    "values",
                    cap.numeric(vals, "line_width", &format!("{path}.line_width.values"))?,
                );
                wt.insert("scale", encode_width_scale(sc)?);
                t.insert("line_width", Value::from(wt));
            }
            source_filters::capture(l.overlay_row_mask.as_ref(), &mut t, cap, path)?;
            if let Some(sp) = &l.split {
                t.insert("split", cap.category(sp, "split", &format!("{path}.split"))?);
            }
            if let Some(spc) = &l.split_col {
                t.insert(
                    "split_col",
                    cap.category(spc, "split_col", &format!("{path}.split_col"))?,
                );
            }
            Ok(())
        })
    })?;
    super::anchor_units::write(
        &mut t,
        &crate::elements::measurements::Coordinates {
            relations: l.coordinate_refs.relations,
            ..Default::default()
        },
        (&[None, None], [None; 2]),
        (&l.coordinate_refs.clip, l.coordinate_refs.clip_relations),
    )?;
    if l.clip != DataClip::Panel {
        t.insert("clip", encode_clip(&l.clip));
    }
    if let Some(xa) = &l.x_axis {
        t.insert("x_axis", xa.encode());
    }
    if let Some(ya) = &l.y_axis {
        t.insert("y_axis", ya.encode());
    }
    if let Some(tf) = &l.transform {
        t.insert("transform", encode_transform(tf));
    }
    if !l.visible {
        t.insert("visible", Value::from(false));
    }
    if let Some(ft) = &l.facet_target {
        t.insert("facet_target", encode_view_target(ft)?);
    }
    if l.domain_use != DomainUse::Include {
        t.insert("domain_use", Value::from(l.domain_use.as_str()));
    }
    if l.layer_key != LayerKey::Auto {
        t.insert("layer_key", l.layer_key.encode_field(writer, "layer_key")?);
    }
    if l.from_read_element {
        t.insert("from_read_element", Value::from(true));
    }
    Ok(Value::from(t))
}

#[derive(Clone, Copy)]
enum LayerSite {
    Attached,
    Standalone,
}

fn decode_added_layer(
    links: &mut path_text::Links,
    item: &Item,
    site: LayerSite,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
) -> Result<PendingAddedLayer> {
    let raw = item
        .as_table_like()
        .ok_or_else(|| invalid("added_layer must be a TOML table"))?;
    let kind_opt = match raw.get("kind") {
        None => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| invalid("added_layer kind must be a string"))?,
        ),
    };
    // Read the original table. Deferred graphics are registered against
    // the actual TOML leaves walked at the end of this blueprint.
    let scientific = kind_opt == Some("scientific");
    let standalone;
    let (allowed, slot) = match site {
        LayerSite::Attached => (
            if scientific {
                SCIENTIFIC_LAYER_FIELDS
            } else {
                AUTHORED_LAYER_FIELDS
            },
            field::<usize>(raw, "slot", None)?,
        ),
        LayerSite::Standalone if scientific => (declaration::PRIMARY_FIELDS, 0),
        LayerSite::Standalone => {
            standalone = AUTHORED_LAYER_FIELDS
                .iter()
                .copied()
                .map(|key| {
                    if key == "slot" {
                        "element_overrides"
                    } else {
                        key
                    }
                })
                .collect::<Vec<_>>();
            (standalone.as_slice(), 0)
        }
    };
    match kind_opt {
        Some("scientific") => {
            let t = table(item, allowed)?;
            let layer_binding = t
                .get("binding")
                .map(|b| {
                    b.as_str()
                        .ok_or_else(|| invalid("binding name must be a string"))
                })
                .transpose()?;
            let name: Option<String> =
                t.get("name").map(|v| String::decode(v, None)).transpose()?;
            let plot_item = t
                .get("plot")
                .ok_or_else(|| invalid("scientific added_layer missing 'plot'"))?;
            let plot_path = format!("{path}.plot");
            let plot = super::Blueprint::read(
                plot_item,
                &plot_path,
                layer_binding.or(fallback),
                requirements,
            )?;
            let sci_rect = plot.is_rectangular();
            let sci_domain = format!("{plot_path}.{}", if sci_rect { "cells" } else { "rows" });
            let split_fallback = layer_binding.or_else(|| plot.binding()).or(fallback);
            let group = Group::new(
                item,
                allowed,
                path,
                &sci_domain,
                split_fallback,
                &mut requirements.bindings,
            )?;
            let mut group = if sci_rect {
                group.rectangular(&plot_path)
            } else {
                group
            };
            let split = group.optional("split", BindingValueType::Category)?;
            let split_col = group.optional("split_col", BindingValueType::Category)?;
            if split_col.is_some() && split.is_none() {
                return Err(invalid("scientific added_layer split_col requires split"));
            }
            let visible = field(t, "visible", Some(true))?;
            let facet_target = t.get("facet_target").map(decode_view_target).transpose()?;
            if facet_target.is_some() && (split.is_some() || split_col.is_some()) {
                return Err(invalid(
                    "scientific added_layer cannot combine facet_target with split",
                ));
            }
            let source_view = t
                .get("source_view")
                .map(|item| FacetCell::decode(item, None))
                .transpose()?;
            let source_region = t
                .get("source_region")
                .map(|v| PanelPath::decode(v, None))
                .transpose()?;
            let x_axis = t
                .get("x_axis")
                .map(|v| AxisRef::decode(v, None))
                .transpose()?;
            let y_axis = t
                .get("y_axis")
                .map(|v| AxisRef::decode(v, None))
                .transpose()?;
            let clip = t
                .get("clip")
                .map(|item| read_clip(item, path, requirements))
                .transpose()?;
            let domain_use = match t.get("domain_use") {
                Some(v) => parse_str_item(v, "domain_use", DomainUse::parse_str)?,
                None => DomainUse::Include,
            };
            let layer_key = t
                .get("layer_key")
                .map(|item| LayerKey::decode(item, None))
                .transpose()?;
            let color_offset = field(t, "color_offset", Some(0_usize))?;
            let from_read_element = field(t, "from_read_element", Some(false))?;
            return Ok(PendingAddedLayer::Scientific(Box::new(
                PendingScientificLayer {
                    slot,
                    source_filters: source_filters::read(
                        item,
                        path,
                        &sci_domain,
                        split_fallback,
                        requirements,
                    )?,
                    plot: Box::new(plot),
                    name,
                    visible,
                    facet_target,
                    split,
                    split_col,
                    source_view,
                    source_region,
                    x_axis,
                    y_axis,
                    clip,
                    domain_use,
                    layer_key,
                    color_offset,
                    from_read_element,
                },
            )));
        }
        None | Some("authored") => {}
        Some(other) => {
            return Err(invalid(format!("unknown added_layer kind {other:?}")));
        }
    }
    let domain = format!("{path}.rows");
    let mut layer_group = Group::new(
        item,
        allowed,
        path,
        &domain,
        fallback,
        &mut requirements.bindings,
    )?;
    let layer_fallback = layer_group.binding().map(str::to_owned);
    let t = layer_group.fields;
    let name: Option<String> = t.get("name").map(|v| String::decode(v, None)).transpose()?;
    let stat = t.get("stat").map(statistical::decode).transpose()?;
    let weight_kind = match optional_str_field(t, "weight_kind")?.unwrap_or("case") {
        "case" => crate::stats::WeightKind::Case,
        "frequency" => crate::stats::WeightKind::Frequency,
        _ => return Err(invalid("added_layer weight_kind must be case or frequency")),
    };
    let weights = layer_group.optional(
        "weights",
        if weight_kind == crate::stats::WeightKind::Frequency {
            BindingValueType::Frequency
        } else {
            BindingValueType::Numeric
        },
    )?;
    if weights.is_none() && t.contains_key("weight_kind") {
        return Err(invalid("added_layer weight_kind requires weights"));
    }
    let sampling_units = layer_group.optional("sampling_units", BindingValueType::Key)?;
    let compare_key = PendingAxis::read_optional(
        &mut layer_group,
        "compare_key",
        "compare_key_type",
        "compare_key_duration_unit",
    )?;
    let x = PendingAxis::read_optional(&mut layer_group, "x", "x_type", "x_duration_unit")?;
    let y = PendingAxis::read_optional(&mut layer_group, "y", "y_type", "y_duration_unit")?;
    let hue = layer_group.optional("hue", BindingValueType::Category)?;
    let group = layer_group.optional("group", BindingValueType::Category)?;
    let source_rows = layer_group.optional("source_rows", BindingValueType::RecordId)?;
    let x0 = PendingAxis::read_optional(&mut layer_group, "x0", "x0_type", "x0_duration_unit")?;
    let y0 = PendingAxis::read_optional(&mut layer_group, "y0", "y0_type", "y0_duration_unit")?;
    let x1 = PendingAxis::read_optional(&mut layer_group, "x1", "x1_type", "x1_duration_unit")?;
    let y1 = PendingAxis::read_optional(&mut layer_group, "y1", "y1_type", "y1_duration_unit")?;
    let lower = layer_group.optional("lower", BindingValueType::Numeric)?;
    let middle = layer_group.optional("middle", BindingValueType::Numeric)?;
    let upper = layer_group.optional("upper", BindingValueType::Numeric)?;
    let notch_lower = layer_group.optional("notch_lower", BindingValueType::Numeric)?;
    let notch_upper = layer_group.optional("notch_upper", BindingValueType::Numeric)?;
    let text = layer_group.optional("text", BindingValueType::Category)?;
    let arc_radius = layer_group.optional("arc_radius", BindingValueType::Numeric)?;
    let arc_start = layer_group.optional("arc_start", BindingValueType::Numeric)?;
    let arc_end = layer_group.optional("arc_end", BindingValueType::Numeric)?;
    let split = layer_group.optional("split", BindingValueType::Category)?;
    let split_col = layer_group.optional("split_col", BindingValueType::Category)?;
    drop(layer_group);
    let body_width = t
        .get("body_width")
        .map(|item| {
            crate::recipe::bar_controls::read_width(
                item,
                &format!("{path}.body_width"),
                &domain,
                fallback,
                &mut requirements.bindings,
            )
        })
        .transpose()?;
    let position = t
        .get("position")
        .map(|v| crate::plots::Positions::decode(v, None))
        .transpose()?;
    let grid = t
        .get("stat")
        .and_then(|s| s.get("grid"))
        .map(|item| {
            crate::recipe::plot_input::read_grid(
                item,
                &format!("{path}.stat.grid"),
                &mut requirements.bindings,
            )
        })
        .transpose()?;
    let endpoint_count = [x0.is_some(), y0.is_some(), x1.is_some(), y1.is_some()]
        .into_iter()
        .filter(|present| *present)
        .count();
    if endpoint_count > 0 && endpoint_count < 4 {
        return Err(invalid(
            "added_layer endpoints require all four columns (x0, y0, x1, y1)",
        ));
    }
    let arc_count = [arc_radius.is_some(), arc_start.is_some(), arc_end.is_some()]
        .into_iter()
        .filter(|present| *present)
        .count();
    if arc_count > 0 && (arc_count < 3 || x.is_none() || y.is_none()) {
        return Err(invalid(
            "added_layer arc bindings require x, y, arc_radius, arc_start, and arc_end",
        ));
    }
    if (t.get("arc_is_sweep").is_some() || t.get("arc_unit").is_some()) && arc_end.is_none() {
        return Err(invalid(
            "added_layer arc_is_sweep and arc_unit require arc_end",
        ));
    }
    if split_col.is_some() && split.is_none() {
        return Err(invalid("added_layer split_col requires split"));
    }
    let arc_is_sweep = match t.get("arc_is_sweep") {
        Some(v) => bool::decode(v, None)?,
        None => false,
    };
    let arc_unit = match t.get("arc_unit") {
        Some(v) => parse_str_item(v, "arc_unit", AngleUnit::parse_str)?,
        None => AngleUnit::Degree,
    };
    let elements = array_items(
        t.get("elements")
            .ok_or_else(|| invalid("added_layer missing elements"))?,
    )?
    .enumerate()
    .map(|(el_idx, el_item)| {
        read_element(
            el_item,
            &format!("{path}.elements[{el_idx}]"),
            layer_fallback.as_deref(),
            requirements,
            &mut ElementOwner::Layer {
                links,
                producer: stat.as_ref().and_then(crate::stats::Stat::builtin_name),
                has_xy: x.is_some() && y.is_some(),
                grouped: group.is_some() || hue.is_some(),
            },
        )
    })
    .collect::<Result<Vec<_>>>()?;
    let point_color = t
        .get("point_color")
        .map(|v| {
            read_color_channel(
                v,
                &format!("{path}.point_color"),
                path,
                &domain,
                false,
                layer_fallback.as_deref(),
                &mut requirements.bindings,
            )
        })
        .transpose()?;
    let continuous_color_scale = t
        .get("continuous_color_scale")
        .map(|v| ContinuousColorScale::decode(v, None))
        .transpose()?;
    let categorical_color_scale = t
        .get("categorical_color_scale")
        .map(|v| crate::theme::CategoricalColorScale::decode(v, None))
        .transpose()?;
    let point_size = t
        .get("point_size")
        .map(|v| {
            let mut g = Group::new(
                v,
                &["values", "scale", "binding"],
                &format!("{path}.point_size"),
                &domain,
                layer_fallback.as_deref(),
                &mut requirements.bindings,
            )?;
            let req = g.required("values", BindingValueType::Numeric)?;
            let sc = g
                .fields
                .get("scale")
                .map(decode_size_scale)
                .transpose()?
                .unwrap_or_default();
            Ok::<_, Error>((req, sc))
        })
        .transpose()?;
    let line_width = t
        .get("line_width")
        .map(|v| {
            let mut g = Group::new(
                v,
                &["values", "scale", "binding"],
                &format!("{path}.line_width"),
                &domain,
                layer_fallback.as_deref(),
                &mut requirements.bindings,
            )?;
            let req = g.required("values", BindingValueType::Numeric)?;
            let sc = g
                .fields
                .get("scale")
                .map(decode_width_scale)
                .transpose()?
                .unwrap_or_default();
            Ok::<_, Error>((req, sc))
        })
        .transpose()?;
    let clip = t
        .get("clip")
        .map(|item| read_clip(item, path, requirements))
        .transpose()?
        .unwrap_or(paths::Input::Fixed(DataClip::Panel));
    let x_axis = t
        .get("x_axis")
        .map(|v| AxisRef::decode(v, None))
        .transpose()?;
    let y_axis = t
        .get("y_axis")
        .map(|v| AxisRef::decode(v, None))
        .transpose()?;
    let transform = t.get("transform").map(decode_transform).transpose()?;
    let visible = field(t, "visible", Some(true))?;
    let facet_target = t.get("facet_target").map(decode_view_target).transpose()?;
    if facet_target.is_some() && (split.is_some() || split_col.is_some()) {
        return Err(invalid(
            "added_layer cannot combine facet_target with split",
        ));
    }
    let domain_use = match t.get("domain_use") {
        Some(v) => parse_str_item(v, "domain_use", DomainUse::parse_str)?,
        None => DomainUse::Include,
    };
    let layer_key = field(t, "layer_key", Some(LayerKey::Auto))?;
    let from_read_element = field(t, "from_read_element", Some(false))?;
    Ok(PendingAddedLayer::Authored(Box::new(
        PendingAuthoredLayer {
            coordinate_binding: if field(t, "geometry_columns", Some(false))? {
                CoordinateBinding::Geometry
            } else {
                CoordinateBinding::Separate
            },
            coordinate_refs: super::anchor_units::layer_clip(t.get("coordinate_units"))?,
            source_filters: source_filters::read(
                item,
                path,
                &domain,
                layer_fallback.as_deref(),
                requirements,
            )?,
            slot,
            name,
            elements,
            stat,
            grid,
            weights,
            weight_kind,
            sampling_units,
            compare_key,
            x,
            y,
            hue,
            group,
            source_rows,
            x0,
            y0,
            x1,
            y1,
            lower,
            middle,
            upper,
            notch_lower,
            notch_upper,
            body_width,
            position,
            text,
            arc_radius,
            arc_start,
            arc_end,
            arc_is_sweep,
            arc_unit,
            point_color,
            continuous_color_scale,
            categorical_color_scale,
            point_size,
            line_width,
            clip,
            x_axis,
            y_axis,
            transform,
            visible,
            facet_target,
            split,
            split_col,
            domain_use,
            layer_key,
            from_read_element,
        },
    )))
}

// Only supplemental points lack explicit slots in Full. They are declared in
// acquisition order, so recover their live slots by number, not paint position.
fn restore_point_slots(
    desc: &mut PlotDescription,
    added: &[AddedLayerEntry],
    order: Option<&[LayerSlot]>,
) -> Result<()> {
    let p = desc.payload_mut();
    let count = p.point_layers.len() + p.bar_point_layers.len();
    if count == 0 {
        return Ok(());
    }
    let mut slots = if let Some(order) = order {
        let mut live: std::collections::BTreeSet<_> = order
            .iter()
            .filter_map(|slot| match slot {
                LayerSlot::Primary => None,
                LayerSlot::Added(id) => Some(*id),
            })
            .collect();
        for entry in added {
            live.remove(&entry.slot);
        }
        if live.len() != count {
            return Err(invalid(
                "layer_draw_order must contain each active layer once",
            ));
        }
        live.into_iter().collect::<Vec<_>>()
    } else {
        (0..count).collect()
    };
    p.next_added_slot = slots[count - 1]
        .checked_add(1)
        .ok_or_else(|| invalid("point layer slot overflow"))?;
    p.layer_draw_order
        .extend(slots.iter().copied().map(LayerSlot::Added));
    p.bar_point_layer_slots = slots.split_off(p.point_layers.len());
    p.point_layer_slots = slots;
    Ok(())
}

fn validate_rebuilt_added_layers(desc: &PlotDescription) -> Result<()> {
    let mut seen_slots: std::collections::HashSet<_> = desc
        .payload
        .point_layer_slots
        .iter()
        .chain(&desc.payload.bar_point_layer_slots)
        .copied()
        .collect();
    let mut seen_names = std::collections::HashSet::new();
    for (idx, entry) in desc.added_layers_spec().iter().enumerate() {
        let ctx = format!("added_layers[{idx}]");
        if !seen_slots.insert(entry.slot) {
            return Err(invalid(format!(
                "{ctx}: duplicate added_layer slot {}",
                entry.slot
            )));
        }
        if let Some(name) = entry.name() {
            if !seen_names.insert(name) {
                return Err(invalid(format!(
                    "{ctx}: duplicate sibling layer name {name:?}"
                )));
            }
        }
        match &entry.content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                layer
                    .validate_alignment()
                    .map_err(|err| err.with_prefix(&ctx))?;
                if layer.facet_target.is_some()
                    && (layer.split.is_some() || layer.split_col.is_some())
                {
                    return Err(invalid(format!(
                        "{ctx}: cannot combine facet_target with split"
                    )));
                }
                // Notes may target their enclosing Faceted cell. The final
                // configuration check validates them with the actual mount.
                if !entry.content.is_panel_note() {
                    if let Some(target) = &layer.facet_target {
                        crate::elements::overlay::validate_view_target_against_host_plot(
                            desc, target, &ctx,
                        )?;
                    }
                }
                match (&layer.split, &layer.split_col) {
                    (Some(sr), Some(sc)) => {
                        crate::elements::overlay::validate_split_against_host(
                            desc.facet_spec(),
                            layer.row_count(),
                            None,
                            Some(&(sr.clone(), sc.clone())),
                            &ctx,
                        )?;
                    }
                    (Some(sp), None) => {
                        crate::elements::overlay::validate_split_against_host(
                            desc.facet_spec(),
                            layer.row_count(),
                            Some(sp),
                            None,
                            &ctx,
                        )?;
                    }
                    (None, Some(_)) => {
                        return Err(invalid(format!("{ctx}: split_col requires split")));
                    }
                    (None, None) => {}
                }
            }
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if sci.facet_target.is_some() && (sci.split.is_some() || sci.split_col.is_some()) {
                    return Err(invalid(format!(
                        "{ctx}: cannot combine facet_target with split"
                    )));
                }
                match (&sci.source_view, sci.source.facet_spec()) {
                    (Some(cell), Some(spec)) => {
                        crate::elements::overlay::validate_facet_cell_exists(
                            spec,
                            cell,
                            &format!("{ctx}.source_view"),
                        )?;
                    }
                    (Some(_), None) => {
                        return Err(invalid(format!(
                            "{ctx}: source_view requires a faceted source layer"
                        )));
                    }
                    (None, Some(_)) => {
                        return Err(invalid(format!(
                            "{ctx}: faceted scientific added_layer requires explicit source_view specifying one original facet cell"
                        )));
                    }
                    (None, None) => {}
                }
                if let Some(target) = &sci.facet_target {
                    crate::elements::overlay::validate_view_target_against_host_plot(
                        desc, target, &ctx,
                    )?;
                }
                match (&sci.split, &sci.split_col) {
                    (Some(sr), Some(sc)) => {
                        crate::elements::overlay::validate_split_against_host(
                            desc.facet_spec(),
                            Some(sci.source.row_count()),
                            None,
                            Some(&(sr.clone(), sc.clone())),
                            &ctx,
                        )?;
                    }
                    (Some(sp), None) => {
                        crate::elements::overlay::validate_split_against_host(
                            desc.facet_spec(),
                            Some(sci.source.row_count()),
                            Some(sp),
                            None,
                            &ctx,
                        )?;
                    }
                    (None, Some(_)) => {
                        return Err(invalid(format!("{ctx}: split_col requires split")));
                    }
                    (None, None) => {}
                }
                let opts = crate::elements::Overlay {
                    target: sci.facet_target.clone(),
                    x_axis: sci.x_axis.clone(),
                    y_axis: sci.y_axis.clone(),
                    source_view: sci.source_view.clone(),
                    source_region: sci.source_region.clone(),
                    ..crate::elements::Overlay::default()
                };
                crate::elements::overlay::validate_scientific_overlay_compatibility(
                    desc,
                    &sci.source,
                    &opts,
                )
                .map_err(|err| err.with_prefix(&ctx))?;
            }
        }
    }
    Ok(())
}

// ── Portable `element_overrides` (NEVER persists InstanceId birth tokens) ────

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
enum LayerAddress {
    Primary,
    AddedSlot(usize),
    AddedName(String),
}

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub(crate) struct PortableSelector {
    layer: LayerAddress,
    role: Option<ElementRole>,
    side: Option<ElementSide>,
    axis: Option<AxisRef>,
    element_path: Vec<usize>,
    panel: Option<PanelPath>,
    selection: Option<ElementSelection>,
}

pub(crate) struct PortableOverrideEntry {
    channels: Vec<(usize, super::extras::Supply<ElementEdit>)>,
    paths: paths::Fields,
    style_only: bool,
    text_appearance: Option<ProseStyle>,
    selector: PortableSelector,
    record: LocalEditRecord,
    set_fields: Vec<ElementEditField>,
}

fn find_element_path(
    elements: &[Element],
    target: &InstanceId,
    out: &mut Vec<usize>,
) -> Option<ElementRole> {
    for (i, el) in elements.iter().enumerate() {
        out.push(i);
        if &el.id == target {
            return Some(el.role());
        }
        if let ElementKind::Group { children } = &el.kind {
            if let Some(role) = find_element_path(children, target, out) {
                return Some(role);
            }
        }
        out.pop();
    }
    None
}

// These authored leaves share editable fields with ordinary geometry or text
// but cannot exchange their local Style overrides with it.
fn guarded_style_role(role: ElementRole) -> Option<ElementRole> {
    matches!(
        role,
        ElementRole::Bracket
            | ElementRole::PathText
            | ElementRole::PanelTag
            | ElementRole::ReferenceLine
            | ElementRole::ScaleBar
            | ElementRole::ReferenceBand
    )
    .then_some(role)
}

fn instance_to_portable_target(
    desc: &PlotDescription,
    instance: &InstanceId,
    style_only: bool,
) -> Option<(
    LayerAddress,
    Option<ElementRole>,
    Option<ElementSide>,
    Option<AxisRef>,
    Vec<usize>,
)> {
    if instance == &desc.identity {
        return Some((LayerAddress::Primary, None, None, None, Vec::new()));
    }
    for (role, side, ordinal, cid) in desc.payload.primary_child_ids.iter_all_entries() {
        if cid == instance {
            let axis = crate::elements::model::primary_child_axis(desc.kind(), role, ordinal);
            return Some((LayerAddress::Primary, Some(role), side, axis, Vec::new()));
        }
    }
    for (i, pl) in desc.payload.point_layers.iter().enumerate() {
        if &pl.identity == instance {
            let slot = desc.payload.point_layer_slots.get(i).copied().unwrap_or(i);
            return Some((LayerAddress::AddedSlot(slot), None, None, None, Vec::new()));
        }
    }
    for (i, bpl) in desc.payload.bar_point_layers.iter().enumerate() {
        if &bpl.identity == instance {
            let slot = desc
                .payload
                .bar_point_layer_slots
                .get(i)
                .copied()
                .unwrap_or(desc.payload.point_layers.len() + i);
            return Some((LayerAddress::AddedSlot(slot), None, None, None, Vec::new()));
        }
    }
    for entry in &desc.payload.added_layers {
        let address = || match entry.name() {
            Some(name) if style_only => LayerAddress::AddedName(name.to_owned()),
            _ => LayerAddress::AddedSlot(entry.slot),
        };
        match &entry.content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                if &layer.id == instance {
                    return Some((address(), None, None, None, Vec::new()));
                }
                let mut path = Vec::new();
                if let Some(role) = find_element_path(&layer.elements, instance, &mut path) {
                    let guard = if style_only {
                        guarded_style_role(role)
                    } else {
                        None
                    };
                    return Some((address(), guard, None, None, path));
                }
            }
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if &sci.source.identity == instance {
                    return Some((address(), None, None, None, Vec::new()));
                }
                for (role, side, ordinal) in
                    crate::elements::ops::active_primary_children(&sci.source)
                {
                    if sci
                        .source
                        .payload
                        .primary_child_ids
                        .get(role, side, ordinal)
                        == Some(instance)
                    {
                        let axis = crate::elements::model::primary_child_axis(
                            sci.source.kind(),
                            role,
                            ordinal,
                        );
                        return Some((address(), Some(role), side, axis, Vec::new()));
                    }
                }
            }
        }
    }
    None
}

fn encode_group_key(gk: &GroupKey) -> Result<Value> {
    let mut arr = Array::new();
    for k in gk.keys() {
        arr.push(portable_key(k)?);
    }
    Ok(Value::from(arr))
}

pub(crate) fn decode_group_key(item: &Item) -> Result<GroupKey> {
    let keys = array_items(item)?
        .map(|it| RawKey::decode(it, None))
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() {
        return Err(invalid("group selector key must be non-empty"));
    }
    if keys.len() == 1 {
        Ok(GroupKey::single(keys.into_iter().next().unwrap()))
    } else {
        Ok(GroupKey::tuple(keys))
    }
}

fn encode_member_key(mk: &MemberKey) -> Result<Value> {
    let mut t = InlineTable::new();
    match mk.value() {
        MemberKeyValue::Cell(r, c) => {
            t.insert("kind", Value::from("cell"));
            t.insert("row", portable_key(r)?);
            t.insert("column", portable_key(c)?);
        }
        MemberKeyValue::Aggregate(g) => {
            t.insert("kind", Value::from("aggregate"));
            t.insert("keys", encode_group_key(g)?);
        }
        MemberKeyValue::Bin(lo, hi) => {
            t.insert("kind", Value::from("bin"));
            t.insert("lower", portable_key(lo)?);
            t.insert("upper", portable_key(hi)?);
        }
        MemberKeyValue::Interval(lo, hi) => {
            t.insert("kind", Value::from("interval"));
            t.insert("lower", portable_key(lo)?);
            t.insert("upper", portable_key(hi)?);
        }
        MemberKeyValue::Index(indices) => {
            t.insert("kind", Value::from("index"));
            let mut arr = Array::new();
            for &i in indices {
                arr.push(i.encode());
            }
            t.insert("indices", Value::from(arr));
        }
        MemberKeyValue::Segment(a, b) => {
            t.insert("kind", Value::from("segment"));
            t.insert("start", portable_key(a)?);
            t.insert("end", portable_key(b)?);
        }
        MemberKeyValue::Path(p) => {
            t.insert("kind", Value::from("path"));
            t.insert("key", portable_key(p)?);
        }
        MemberKeyValue::Stage(s) => {
            t.insert("kind", Value::from("stage"));
            t.insert("key", portable_key(s)?);
        }
        MemberKeyValue::Level(lv) => {
            t.insert("kind", Value::from("level"));
            t.insert("key", portable_key(lv)?);
        }
        MemberKeyValue::Repeat(base, ordinal) => {
            t.insert("kind", Value::from("repeat"));
            match base {
                crate::elements::RepeatBase::RowId(id) => {
                    t.insert("row_id", id.encode());
                }
                crate::elements::RepeatBase::Member(member) => {
                    t.insert("base", encode_member_key(member)?);
                }
            }
            t.insert("ordinal", ordinal.encode());
        }
    }
    if let Some(group) = mk.group_key() {
        t.insert("group", encode_group_key(group)?);
    }
    Ok(Value::from(t))
}

const MEMBER_KEYS: &[(&str, &[&str])] = &[
    ("cell", &["row", "column"]),
    ("aggregate", &["keys"]),
    ("bin", &["lower", "upper"]),
    ("interval", &["lower", "upper"]),
    ("index", &["indices"]),
    ("segment", &["start", "end"]),
    ("path", &["key"]),
    ("stage", &["key"]),
    ("level", &["key"]),
];

pub(crate) fn member_key_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("MemberKey", |ctx| {
        let mut variants: Vec<serde_json::Value> = MEMBER_KEYS
            .iter()
            .map(|&(kind, keys)| {
                let mut fields = vec![("kind", grammar::literal(kind))];
                for &key in keys {
                    let field = match key {
                        "indices" => serde_json::json!({"type":"array","minItems":1,"items":ctx.reference::<usize>()}),
                        "keys" => serde_json::json!({"type":"array","minItems":1,"items":ctx.reference::<RawKey>()}),
                        _ => ctx.reference::<RawKey>(),
                    };
                    fields.push((key, field));
                }
                let required = fields.iter().map(|(key, _)| *key).collect::<Vec<_>>();
                fields.push(("group",serde_json::json!({"type":"array","minItems":1,"items":ctx.reference::<RawKey>()})));
                grammar::object(fields, &required)
            })
            .collect();
        let group_field =
            serde_json::json!({"type":"array","minItems":1,"items":ctx.reference::<RawKey>()});
        variants.push(grammar::object(
            [
                ("kind", grammar::literal("repeat")),
                ("row_id", ctx.reference::<usize>()),
                ("ordinal", ctx.reference::<usize>()),
                ("group", group_field.clone()),
            ],
            &["kind", "row_id", "ordinal"],
        ));
        variants.push(grammar::object(
            [
                ("kind", grammar::literal("repeat")),
                ("base", serde_json::json!({"$ref": "#/$defs/MemberKey"})),
                ("ordinal", ctx.reference::<usize>()),
                ("group", group_field),
            ],
            &["kind", "base", "ordinal"],
        ));
        grammar::one_of(variants)
    })
}

pub(crate) fn decode_member_key(item: &Item) -> Result<MemberKey> {
    let kind = item
        .get("kind")
        .and_then(Item::as_str)
        .ok_or_else(|| invalid("member key requires kind"))?;
    if kind == "repeat" {
        let t = table_checked(item, |key| {
            matches!(key, "kind" | "group" | "row_id" | "base" | "ordinal")
        })?;
        let ordinal = field::<usize>(t, "ordinal", None)?;
        let base = match (t.get("row_id"), t.get("base")) {
            (Some(_), None) => {
                crate::elements::RepeatBase::RowId(field::<usize>(t, "row_id", None)?)
            }
            (None, Some(inner)) => {
                crate::elements::RepeatBase::Member(Box::new(decode_member_key(inner)?))
            }
            (Some(_), Some(_)) => {
                return Err(invalid(
                    "repeat member key cannot specify both row_id and base",
                ));
            }
            (None, None) => {
                return Err(invalid("repeat member key requires row_id or base"));
            }
        };
        let member = MemberKey::repeat(base, ordinal)?;
        return match t.get("group") {
            None => Ok(member),
            Some(group) => Ok(member.group(decode_group_key(group)?)),
        };
    }
    let (_, keys) = MEMBER_KEYS
        .iter()
        .find(|(name, _)| *name == kind)
        .ok_or_else(|| invalid(format!("unknown member key kind {kind:?}")))?;
    let t = table_checked(item, |key| {
        matches!(key, "kind" | "group") || keys.contains(&key)
    })?;
    let raw = |key| field::<RawKey>(t, key, None);
    let member = match kind {
        "cell" => MemberKey::cell(raw("row")?, raw("column")?),
        "aggregate" => MemberKey::aggregate(decode_group_key(
            t.get("keys")
                .ok_or_else(|| invalid("aggregate missing keys"))?,
        )?),
        "bin" => MemberKey::bin(raw("lower")?, raw("upper")?),
        "interval" => MemberKey::interval(raw("lower")?, raw("upper")?),
        "index" => MemberKey::index(field::<Vec<usize>>(t, "indices", None)?),
        "segment" => MemberKey::segment(raw("start")?, raw("end")?),
        "path" => MemberKey::path(raw("key")?),
        "stage" => MemberKey::stage(raw("key")?),
        "level" => MemberKey::level(raw("key")?),
        _ => unreachable!("validated member kind"),
    }?;
    match t.get("group") {
        None => Ok(member),
        Some(group) => Ok(member.group(decode_group_key(group)?)),
    }
}

fn encode_local_record(
    rec: &LocalEditRecord,
    style_only: bool,
    mut writer: Writer<'_>,
) -> Result<InlineTable> {
    let mut t = InlineTable::new();
    let enc_cc = |key: &str, ch: &Option<ColorChannel>, tbl: &mut InlineTable| -> Result<()> {
        if let Some(c) = ch {
            if let Some(fixed) = c.fixed_color() {
                tbl.insert(key, fixed.encode());
            } else if !style_only {
                return Err(invalid(format!(
                    "element_overrides.{key}: non-fixed color channel must live on its owning plot or added_layers declaration"
                )));
            }
        }
        Ok(())
    };
    enc_cc("point_color", &rec.point_color, &mut t)?;
    if let Some(v) = rec.point_size {
        t.insert("point_size", v.encode());
    }
    if let Some(ps) = &rec.point_shape {
        t.insert("point_shape", ps.encode());
    }
    if let Some(a) = rec.point_alpha.as_ref().and_then(AlphaEncoding::get_fixed) {
        t.insert("point_alpha", a.encode());
    }
    match &rec.point_outline {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("point_outline", Value::from(false));
        }
        StyleOverride::Set(s) => {
            t.insert("point_outline", s.try_encode(writer.as_deref_mut())?);
        }
    }
    match &rec.stroke {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("stroke", Value::from(false));
        }
        StyleOverride::Set(s) => {
            t.insert("stroke", s.try_encode(writer.as_deref_mut())?);
        }
    }
    enc_cc("line_color", &rec.line_color, &mut t)?;
    if let Some(v) = rec.line_width {
        t.insert("line_width", v.encode());
    }
    if let Some(lp) = &rec.line_pattern {
        t.insert(
            "line_pattern",
            lp.encode_field(writer.as_deref_mut(), "line_pattern")?,
        );
    }
    if let Some(a) = rec.line_alpha.as_ref().and_then(AlphaEncoding::get_fixed) {
        t.insert("line_alpha", a.encode());
    }
    match &rec.fill {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("fill", Value::from(false));
        }
        StyleOverride::Set(p) => {
            t.insert("fill", p.try_encode(writer.as_deref_mut())?);
        }
    }
    enc_cc("fill_color", &rec.fill_color, &mut t)?;
    if let Some(fp) = &rec.fill_pattern {
        t.insert("fill_pattern", fp.try_encode(writer.as_deref_mut())?);
    }
    if let Some(a) = rec.fill_alpha.as_ref().and_then(AlphaEncoding::get_fixed) {
        t.insert("fill_alpha", a.encode());
    }
    match &rec.outline {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            t.insert("outline", Value::from(false));
        }
        StyleOverride::Set(s) => {
            t.insert("outline", s.try_encode(writer.as_deref_mut())?);
        }
    }
    enc_cc("edge_color", &rec.edge_color, &mut t)?;
    if let Some(v) = rec.edge_width {
        t.insert("edge_width", v.encode());
    }
    if let Some(a) = rec.edge_alpha.as_ref().and_then(AlphaEncoding::get_fixed) {
        t.insert("edge_alpha", a.encode());
    }
    enc_cc("text_color", &rec.text_color, &mut t)?;
    if let Some(a) = rec.text_alpha.as_ref().and_then(AlphaEncoding::get_fixed) {
        t.insert("text_alpha", a.encode());
    }
    if let Some(v) = rec.font_size {
        t.insert("font_size", v.encode());
    }
    if let Some(v) = rec.rotation {
        t.insert("rotation", v.encode());
    }
    if let Some(v) = rec.hatch_spacing {
        t.insert("hatch_spacing", v.encode());
    }
    if let Some(v) = rec.visible {
        t.insert("visible", Value::from(v));
    }
    if let Some(c) = rec.line_cap {
        t.insert("line_cap", Value::from(c.as_str()));
    }
    if let Some(j) = rec.line_join {
        t.insert("line_join", Value::from(j.as_str()));
    }
    if let Some(v) = rec.miter_limit {
        t.insert("miter_limit", v.encode());
    }
    if let Some(fr) = rec.fill_rule {
        t.insert("fill_rule", Value::from(fr.as_str()));
    }
    if let Some(pe) = &rec.path_effects {
        t.insert(
            "path_effects",
            encode_path_effects(pe, writer.as_deref_mut())?,
        );
    }
    if let Some(v) = rec.opacity {
        t.insert("opacity", v.encode());
    }
    if let Some(b) = rec.blend {
        t.insert("blend", Value::from(b.api_name()));
    }
    if let Some(i) = rec.isolation {
        t.insert("isolation", Value::from(i.as_str()));
    }
    if let Some(ts) = &rec.text_style {
        t.insert("text_style", ts.encode());
    }
    if let Some(fam) = &rec.family {
        t.insert("family", fam.encode());
    }
    if let Some(w) = rec.weight {
        t.insert("weight", w.encode());
    }
    if let Some(lh) = rec.line_height {
        t.insert("line_height", lh.encode());
    }
    if let Some(tl) = &rec.text_layout {
        t.insert(
            "text_layout",
            if style_only {
                prose::visual_layout(tl)
                    .encode_field(writer.as_deref_mut(), "element_overrides.text_layout")?
            } else {
                tl.encode_field(writer.as_deref_mut(), "element_overrides.text_layout")?
            },
        );
    }
    if let Some(c) = rec.point_layer_color {
        t.insert("point_layer_color", c.encode());
    }
    if let Some(r) = rec.point_layer_radius {
        t.insert("point_layer_radius", r.encode());
    }
    if let Some(a) = rec.point_layer_alpha {
        t.insert("point_layer_alpha", a.encode());
    }
    if let Some(sms) = &rec.significance_mark_style {
        t.insert("significance_mark_style", sms.encode());
    }
    if let Some(v) = rec.bar_width {
        t.insert("bar_width", v.encode());
    }
    if let Some(v) = rec.body_width {
        t.insert("body_width", v.encode());
    }
    if let Some(ar) = rec.arrow {
        t.insert("arrow", ar.encode());
    }
    if let Some(v) = rec.bracket_depth_px {
        t.insert("bracket_depth_px", v.encode());
    }
    if let Some(v) = rec.bracket_offset_px {
        t.insert("bracket_offset_px", v.encode());
    }
    if style_only {
        if let Some(text) = &rec.text {
            ProseStyle::insert(&mut t, "text", text)?;
        }
    } else {
        if let Some(txt) = &rec.text {
            t.insert("text", txt.encode_field(writer, "element_overrides.text")?);
        }
        if let Some(tf) = &rec.transform {
            t.insert("transform", encode_transform(tf));
        }
        if let Some(pa) = rec.placement_anchor {
            t.insert("placement_anchor", pa.encode());
        }
        if let Some(po) = rec.placement_offset {
            t.insert("placement_offset", pair_f64_encode(po));
        }
        if let Some(cl) = &rec.clip {
            t.insert("clip", encode_clip(cl));
        }
    }
    if let Some(ta) = rec.text_anchor {
        t.insert("text_anchor", ta.encode());
    }
    if let Some(to) = rec.text_offset {
        t.insert("text_offset", pair_f64_encode(to));
    }
    Ok(t)
}

fn decode_color_or_channel(item: &Item, style_only: bool) -> Result<ColorChannel> {
    if item.as_table_like().is_some_and(|t| t.contains_key("kind")) {
        if style_only {
            return Err(invalid(
                "style recipe element_overrides only admit fixed colors, not data-mapped channels",
            ));
        }
        return Err(invalid(
            "element_overrides only admit fixed colors; data-mapped channels must live on the owning plot or added_layers declaration",
        ));
    }
    Ok(ColorChannel::Fixed(Color::decode(item, None)?))
}

fn decode_local_record<'a>(
    properties: impl Iterator<Item = (&'a str, &'a Item)>,
    style_only: bool,
    owner: &str,
    requirements: &mut Inputs,
    pending: &mut paths::Fields,
) -> Result<(LocalEditRecord, Vec<ElementEditField>, Option<ProseStyle>)> {
    use ElementEditField as F;
    let mut text_appearance = None;
    let mut rec = LocalEditRecord::default();
    let mut fields = Vec::new();
    for (k, v) in properties {
        match k {
            "point_color" => {
                rec.point_color = Some(decode_color_or_channel(v, style_only)?);
                fields.push(F::PointColor);
            }
            "point_size" => {
                let sz = num(v, "point_size")?;
                if sz < 0.0 {
                    return Err(invalid("point_size must be >= 0"));
                }
                rec.point_size = Some(sz);
                fields.push(F::PointSize);
            }
            "point_shape" => {
                rec.point_shape = if style_only {
                    Some(PointShape::decode(v, None)?)
                } else {
                    paths::shape(v, &format!("{owner}.point_shape"), requirements)?
                        .stage(&mut pending.shape)
                };
                fields.push(F::PointShape);
            }
            "point_alpha" => {
                rec.point_alpha = Some(AlphaEncoding::fixed(num(v, "point_alpha")?)?);
                fields.push(F::PointAlpha);
            }
            "point_outline" => {
                rec.point_outline = if v.as_bool() == Some(false) {
                    StyleOverride::Disabled
                } else {
                    StyleOverride::Set(decode_stroke(v)?)
                };
                fields.push(F::PointOutline);
            }
            "stroke" => {
                rec.stroke = if v.as_bool() == Some(false) {
                    StyleOverride::Disabled
                } else {
                    StyleOverride::Set(decode_stroke(v)?)
                };
                fields.push(F::Stroke);
            }
            "line_color" => {
                rec.line_color = Some(decode_color_or_channel(v, style_only)?);
                fields.push(F::LineColor);
            }
            "line_width" => {
                let w = num(v, "line_width")?;
                if w <= 0.0 {
                    return Err(invalid("line_width must be > 0"));
                }
                rec.line_width = Some(w);
                fields.push(F::LineWidth);
            }
            "line_pattern" => {
                rec.line_pattern = Some(LinePattern::decode(v, None)?);
                fields.push(F::LinePattern);
            }
            "line_alpha" => {
                rec.line_alpha = Some(AlphaEncoding::fixed(num(v, "line_alpha")?)?);
                fields.push(F::LineAlpha);
            }
            "fill" => {
                rec.fill = if v.as_bool() == Some(false) {
                    StyleOverride::Disabled
                } else {
                    StyleOverride::Set(decode_paint(v)?)
                };
                fields.push(F::Fill);
            }
            "fill_color" => {
                rec.fill_color = Some(decode_color_or_channel(v, style_only)?);
                fields.push(F::FillColor);
            }
            "fill_pattern" => {
                let p = decode_paint(v)?;
                if !matches!(p, Paint::Hatch(_)) {
                    return Err(invalid("fill_pattern requires a Paint::hatch value"));
                }
                rec.fill_pattern = Some(p);
                fields.push(F::FillPattern);
            }
            "fill_alpha" => {
                rec.fill_alpha = Some(AlphaEncoding::fixed(num(v, "fill_alpha")?)?);
                fields.push(F::FillAlpha);
            }
            "outline" => {
                rec.outline = if v.as_bool() == Some(false) {
                    StyleOverride::Disabled
                } else {
                    StyleOverride::Set(decode_stroke(v)?)
                };
                fields.push(F::Outline);
            }
            "edge_color" => {
                rec.edge_color = Some(decode_color_or_channel(v, style_only)?);
                fields.push(F::EdgeColor);
            }
            "edge_width" => {
                let w = num(v, "edge_width")?;
                if w <= 0.0 {
                    return Err(invalid("edge_width must be > 0"));
                }
                rec.edge_width = Some(w);
                fields.push(F::EdgeWidth);
            }
            "edge_alpha" => {
                rec.edge_alpha = Some(AlphaEncoding::fixed(num(v, "edge_alpha")?)?);
                fields.push(F::EdgeAlpha);
            }
            "text_color" => {
                rec.text_color = Some(decode_color_or_channel(v, style_only)?);
                fields.push(F::TextColor);
            }
            "text_alpha" => {
                rec.text_alpha = Some(AlphaEncoding::fixed(num(v, "text_alpha")?)?);
                fields.push(F::TextAlpha);
            }
            "font_size" => {
                let fs = num(v, "font_size")?;
                if fs <= 0.0 {
                    return Err(invalid("font_size must be > 0"));
                }
                rec.font_size = Some(fs);
                fields.push(F::FontSize);
            }
            "rotation" => {
                let mut deg = num(v, "rotation")?.rem_euclid(360.0);
                if deg >= 180.0 {
                    deg -= 360.0;
                }
                rec.rotation = Some(deg);
                fields.push(F::Rotation);
            }
            "hatch_spacing" => {
                let hs = num(v, "hatch_spacing")?;
                if hs <= 0.0 {
                    return Err(invalid("hatch_spacing must be > 0"));
                }
                rec.hatch_spacing = Some(hs);
                fields.push(F::HatchSpacing);
            }
            "visible" => {
                rec.visible = Some(bool::decode(v, None)?);
                fields.push(F::Visible);
            }
            "line_cap" => {
                rec.line_cap = Some(parse_str_item(v, "line_cap", LineCap::parse_str)?);
                fields.push(F::LineCap);
            }
            "line_join" => {
                rec.line_join = Some(parse_str_item(v, "line_join", LineJoin::parse_str)?);
                fields.push(F::LineJoin);
            }
            "miter_limit" => {
                let ml = num(v, "miter_limit")?;
                if ml < 1.0 {
                    return Err(invalid("miter_limit must be >= 1.0"));
                }
                rec.miter_limit = Some(ml);
                fields.push(F::MiterLimit);
            }
            "fill_rule" => {
                rec.fill_rule = Some(parse_str_item(v, "fill_rule", FillRule::parse_str)?);
                fields.push(F::FillRule);
            }
            "path_effects" => {
                rec.path_effects = Some(decode_path_effects(v)?);
                fields.push(F::PathEffects);
            }
            "opacity" => {
                let op = num(v, "opacity")?;
                if !(0.0..=1.0).contains(&op) {
                    return Err(invalid("opacity must be in [0, 1]"));
                }
                rec.opacity = Some(op);
                fields.push(F::Opacity);
            }
            "blend" => {
                rec.blend = Some(parse_str_item(v, "blend", BlendMode::parse_str)?);
                fields.push(F::Blend);
            }
            "isolation" => {
                rec.isolation = Some(parse_str_item(v, "isolation", Isolation::parse_str)?);
                fields.push(F::Isolation);
            }
            "text_style" => {
                rec.text_style = Some(TextTheme::decode(v, None)?);
                fields.push(F::TextStyle);
            }
            "family" => {
                rec.family = Some(FontStack::decode(v, None)?);
                fields.push(F::Family);
            }
            "weight" => {
                rec.weight = Some(TextWeight::decode(v, None)?);
                fields.push(F::Weight);
            }
            "line_height" => {
                let lh = num(v, "line_height")?;
                if lh <= 0.0 {
                    return Err(invalid("line_height must be > 0"));
                }
                rec.line_height = Some(lh);
                fields.push(F::LineHeight);
            }
            "text_layout" => {
                let layout = TextLayout::decode(v, None)?;
                if style_only {
                    prose::check_layout(Some(&layout), "text_layout")?;
                }
                rec.text_layout = Some(layout);
                fields.push(F::TextLayout);
            }
            "point_layer_color" => {
                rec.point_layer_color = Some(Color::decode(v, None)?);
                fields.push(F::PointLayerColor);
            }
            "point_layer_radius" => {
                let radius =
                    u32::decode(v, None).map_err(|e| e.with_prefix("point_layer_radius"))?;
                rec.apply(&ElementEdit::point_layer_radius(radius)?);
                fields.push(F::PointLayerRadius);
            }
            "point_layer_alpha" => {
                let a = num(v, "point_layer_alpha")?;
                if !(0.0..=1.0).contains(&a) {
                    return Err(invalid("point_layer_alpha must be in [0, 1]"));
                }
                rec.point_layer_alpha = Some(a);
                fields.push(F::PointLayerAlpha);
            }
            "significance_mark_style" => {
                rec.significance_mark_style = Some(SignificanceMarkStyle::decode(v, None)?);
                fields.push(F::SignificanceMarkStyle);
            }
            "bar_width" => {
                rec.apply(&ElementEdit::bar_width(num(v, "bar_width")?)?);
                fields.push(F::BarWidth);
            }
            "body_width" => {
                rec.apply(&ElementEdit::body_width(num(v, "body_width")?)?);
                fields.push(F::BodyWidth);
            }
            "arrow" => {
                rec.arrow = Some(ArrowStyle::decode(v, None)?);
                fields.push(F::Arrow);
            }
            "bracket_depth_px" => {
                rec.apply(&ElementEdit::bracket_depth_px(num(v, "bracket_depth_px")?)?);
                fields.push(F::BracketDepthPx);
            }
            "bracket_offset_px" => {
                rec.bracket_offset_px = Some(num(v, "bracket_offset_px")?);
                fields.push(F::BracketOffsetPx);
            }
            "text" if style_only => {
                text_appearance =
                    Some(ProseStyle::decode(v, None).map_err(|e| e.with_prefix("text"))?);
                fields.push(F::Text);
            }
            "text" => {
                rec.text =
                    Some(Text::decode(v, None)?.require_recipe_content("element text edit")?);
                fields.push(F::Text);
            }
            "text_anchor" => {
                rec.text_anchor = Some(Anchor::decode(v, None)?);
                fields.push(F::TextAnchor);
            }
            "text_offset" => {
                rec.text_offset = Some(pair_f64_decode(v, "text_offset")?);
                fields.push(F::TextOffset);
            }
            "transform" if !style_only => {
                rec.transform = Some(decode_transform(v)?);
                fields.push(F::Transform);
            }
            "placement_anchor" if !style_only => {
                rec.placement_anchor = Some(Anchor::decode(v, None)?);
                fields.push(F::PlacementAnchor);
            }
            "placement_offset" if !style_only => {
                rec.placement_offset = Some(pair_f64_decode(v, "placement_offset")?);
                fields.push(F::PlacementOffset);
            }
            "clip" if !style_only => {
                rec.clip = read_clip(v, owner, requirements)?.stage(&mut pending.clip);
                fields.push(F::Clip);
            }
            other => {
                return Err(invalid(format!(
                    "unknown or disallowed element_overrides property {other:?}"
                )));
            }
        }
    }
    if fields.is_empty() {
        return Err(invalid(
            "element_overrides entry must set at least one property",
        ));
    }
    // Restoring a declaration is not a sequence of public edit calls.
    // Complete blocks precede the explicit, independently clearable fields.
    fields.sort_by_key(|field| restoration_order(*field));
    Ok((rec, fields, text_appearance))
}

fn restoration_order(field: ElementEditField) -> u8 {
    match field {
        ElementEditField::Text => 0,
        ElementEditField::TextStyle
        | ElementEditField::TextLayout
        | ElementEditField::Stroke
        | ElementEditField::PointOutline
        | ElementEditField::Outline
        | ElementEditField::Fill
        | ElementEditField::Transform => 1,
        ElementEditField::HatchSpacing => 3,
        _ => 2,
    }
}

/// Resolve an unchanged draw's declaration directly on the regenerated plot.
/// Use the same role/side or authored path and typed fields as Full binding.
pub(crate) fn rebind_declaration(
    previous: &PlotDescription,
    key: &OverrideKey,
    plot: &crate::Plot,
    slot: LayerSlot,
    record: &MountProperties,
) -> Result<Option<(ElementRef, Vec<ElementEdit>)>> {
    let selector = PortableSelector::from_key(previous, key, false)
        .ok_or_else(|| invalid("missing original mounted declaration"))?;
    let target = mounted_descendant(plot.element_ref(slot)?, &selector, |q| plot.elements(q))?;
    if let Some(selection) = &key.selection {
        if !ops::membership::retained(
            previous,
            plot.description(),
            slot,
            &selector.element_path,
            selection,
        ) {
            return Ok(None);
        }
        // Validate on the fresh declaration (including its current revision,
        // filters and active keys). A retired member is not a failed edit.
        match plot.element_info(&target) {
            Err(Error::Data(d))
                if matches!(d.kind(), crate::errors::DiagnosticKind::UnknownKey { .. }) =>
            {
                return Ok(None)
            }
            result => {
                result?;
            }
        }
    }
    let mut edits: Vec<_> = ElementEditField::ALL
        .into_iter()
        .filter_map(|field| {
            record_field_to_edit(&record.values, field).or_else(|| {
                record
                    .producer
                    .contains(&field)
                    .then(|| ElementEdit::clear(field))
            })
        })
        .collect();
    edits.sort_by_key(|edit| restoration_order(edit.field));
    Ok(Some((target, edits)))
}

/// Both extraction routes serialize the same sparse records. In particular, a
/// scientific source keeps its own primary and supplemental slot namespace.
#[derive(Default)]
struct OverrideRows(Vec<(String, Value)>);

impl OverrideRows {
    fn push(
        &mut self,
        selector: &PortableSelector,
        rec: &LocalEditRecord,
        style_only: bool,
        writer: Writer<'_>,
    ) -> Result<()> {
        if rec.is_empty()
            || (style_only && (selector.selection.is_some() || selector.panel.is_some()))
        {
            return Ok(());
        }
        let sel = selector.encode()?;
        let key = sel.to_string();
        let props = encode_local_record(rec, style_only, writer)
            .map_err(|e| e.with_prefix(&format!("element_overrides[{key}].properties")))?;
        if !props.is_empty() {
            let mut row = InlineTable::new();
            row.insert("selector", sel.into());
            row.insert("properties", props.into());
            self.0.push((key, row.into()));
        }
        Ok(())
    }

    fn finish(mut self) -> Option<Value> {
        if self.0.is_empty() {
            return None;
        }
        self.0.sort_by(|a, b| a.0.cmp(&b.0));
        Some(Value::Array(
            self.0.into_iter().map(|(_, row)| row).collect(),
        ))
    }
}

pub(crate) fn capture_element_overrides(
    desc: &PlotDescription,
    writer: Writer<'_>,
    style_only: bool,
) -> Result<Option<Value>> {
    let mut rows = OverrideRows::default();
    let mut writer = writer;
    for (key, rec) in &desc.payload.element_overrides {
        if style_only && (key.selection.is_some() || key.occurrence.is_some()) {
            continue;
        }
        if let Some(selector) = PortableSelector::from_key(desc, key, style_only) {
            rows.push(&selector, rec, style_only, writer.as_deref_mut())?;
        }
    }
    Ok(rows.finish())
}

#[derive(Clone, Copy)]
pub(super) enum MountScope {
    Draw,
    Inset,
    InsetStyle,
}

pub(super) fn capture_mount_edits(
    child: &PlotDescription,
    edits: &crate::builder::mount::MountEdits,
    scope: MountScope,
) -> Result<Option<Value>> {
    if let Some((_, reason)) = edits.unsupported.first() {
        return Err(invalid(format!(
            "element_overrides: {reason} is not portable on a mounted drawing"
        )));
    }
    let style = matches!(scope, MountScope::InsetStyle);
    let mut rows = OverrideRows::default();
    for (key, state) in &edits.properties {
        if style && (key.selection.is_some() || key.occurrence.is_some()) {
            continue;
        }
        let by_role = !matches!(scope, MountScope::Draw);
        let selector = PortableSelector::from_key(child, key, by_role).ok_or_else(|| {
            invalid("element_overrides: no portable layer or role for mounted edit")
        })?;
        if style {
            rows.push(&selector, &state.values, true, None)?;
            continue;
        }
        let sel = selector.encode()?;
        let mut row = InlineTable::new();
        let mut fixed = state.values.clone();
        let mut producer = state.producer.clone();
        for channel in channels::mapped(&state.values) {
            fixed.apply(&ElementEdit::clear(channel.field));
            producer.retain(|f| *f != channel.field);
        }
        let props = encode_local_record(&fixed, false, None)?;
        if props.is_empty() && producer.is_empty() {
            continue;
        }
        if producer.iter().any(|f| !props.contains_key(f.as_str())) {
            let fields: Array = ElementEditField::ALL
                .into_iter()
                .filter(|f| producer.contains(f) || props.contains_key(f.as_str()))
                .map(ElementEditField::as_str)
                .collect();
            row.insert("fields", fields.into());
        }
        let sort = sel.to_string();
        row.insert("selector", sel.into());
        row.insert("properties", props.into());
        rows.0.push((sort, row.into()));
    }
    Ok(rows.finish())
}

pub(super) fn read_mounted_overrides(
    item: &Item,
    path: &str,
    inputs: &mut Inputs,
) -> Result<Vec<PortableOverrideEntry>> {
    crate::data::source::collect_source(array_items(item)?.enumerate().map(|(i, row)| {
        let owner = format!("{path}.element_overrides[{i}]");
        decode_override(row, false, &format!("{owner}.properties"), inputs, true)
            .map_err(|e| e.with_prefix(&owner))
    }))
}

pub(crate) fn decode_element_overrides(
    item: &Item,
    style_only: bool,
) -> Result<Vec<PortableOverrideEntry>> {
    // Style projection discards clip geometry but must not drop a dependent marker.
    let entries = read_overrides(item, style_only, "plot", &mut Inputs::default())?;
    for entry in &entries {
        if let Some(shape) = &entry.paths.shape {
            return Err(shape.style_error());
        }
    }
    Ok(entries)
}

pub(crate) fn read_overrides(
    item: &Item,
    style_only: bool,
    path: &str,
    requirements: &mut Inputs,
) -> Result<Vec<PortableOverrideEntry>> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, it) in array_items(item)?.enumerate() {
        let owner = format!("{path}.element_overrides[{i}].properties");
        let entry = decode_override(it, style_only, &owner, requirements, false)
            .map_err(|e| e.with_prefix(&format!("element_overrides[{i}]")))?;
        if style_only && !seen.insert(entry.selector.clone()) {
            return Err(invalid(format!(
                "element_overrides[{i}]: duplicate selector {:?}",
                entry.selector
            )));
        }
        out.push(entry);
    }
    Ok(out)
}

fn decode_selector(sel_item: &Item, require_nonempty_path: bool) -> Result<PortableSelector> {
    let st = table(
        sel_item,
        &[
            "layer",
            "role",
            "side",
            "axis",
            "element_path",
            "panel",
            "row_id",
            "row_slot",
            "group",
            "member",
        ],
    )?;
    let layer = match st.get("layer") {
        None => LayerAddress::Primary,
        Some(li) if li.as_str() == Some("primary") => LayerAddress::Primary,
        Some(li) if li.as_integer().is_some() => LayerAddress::AddedSlot(usize::decode(li, None)?),
        Some(li) if li.as_table_like().is_some() => {
            let nt = table(li, &["name"])?;
            LayerAddress::AddedName(field(nt, "name", None)?)
        }
        Some(_) => {
            return Err(invalid(
                "selector 'layer' must be 'primary', an integer slot, or { name = '...' }",
            ));
        }
    };
    let role = st
        .get("role")
        .map(|r| {
            let s = r
                .as_str()
                .ok_or_else(|| invalid("selector 'role' must be a string"))?;
            ElementRole::from_name(s).ok_or_else(|| invalid(format!("unknown element role {s:?}")))
        })
        .transpose()?;
    let side = st
        .get("side")
        .map(|s| {
            let nm = s
                .as_str()
                .ok_or_else(|| invalid("selector 'side' must be a string"))?;
            ElementSide::from_name(nm)
                .ok_or_else(|| invalid(format!("unknown element side {nm:?}")))
        })
        .transpose()?;
    let axis = st
        .get("axis")
        .map(|a| {
            let parsed = AxisRef::decode(a, None)?;
            if matches!(parsed, AxisRef::X | AxisRef::Y) {
                Ok(parsed)
            } else {
                Err(invalid("selector 'axis' must be \"x\" or \"y\""))
            }
        })
        .transpose()?;
    let element_path = st
        .get("element_path")
        .map(|p| {
            array_items(p)?
                .map(|v| usize::decode(v, None))
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    if require_nonempty_path && st.contains_key("element_path") && element_path.is_empty() {
        return Err(invalid("selector.element_path cannot be empty"));
    }
    let panel = st
        .get("panel")
        .map(|p| PanelPath::decode(p, None))
        .transpose()?;

    let mut sel_count = 0_u8;
    let mut selection = None;
    if let Some(rid) = st.get("row_id") {
        sel_count += 1;
        selection = Some(ElementSelection::RowId(usize::decode(rid, None)?));
    }
    if let Some(rs) = st.get("row_slot") {
        sel_count += 1;
        selection = Some(ElementSelection::RowSlot(usize::decode(rs, None)?));
    }
    if let Some(gk) = st.get("group") {
        sel_count += 1;
        selection = Some(ElementSelection::Group(decode_group_key(gk)?));
    }
    if let Some(mk) = st.get("member") {
        sel_count += 1;
        selection = Some(ElementSelection::Member(decode_member_key(mk)?));
    }
    if sel_count > 1 {
        return Err(invalid(
            "selector may specify at most one of row_id, row_slot, group, or member",
        ));
    }
    Ok(PortableSelector {
        layer,
        role,
        side,
        axis,
        element_path,
        panel,
        selection,
    })
}

fn decode_override(
    it: &Item,
    style_only: bool,
    owner: &str,
    requirements: &mut Inputs,
    mounted: bool,
) -> Result<PortableOverrideEntry> {
    let entry = table(
        it,
        if mounted {
            &["selector", "properties", "fields"]
        } else {
            &["selector", "properties"]
        },
    )?;
    let sel_item = entry
        .get("selector")
        .ok_or_else(|| invalid("element_overrides entry missing 'selector'"))?;
    let props_item = entry
        .get("properties")
        .ok_or_else(|| invalid("element_overrides entry missing 'properties'"))?;
    let selector = decode_selector(sel_item, style_only)?;
    let PortableSelector {
        layer,
        role,
        side,
        axis: _,
        element_path,
        panel,
        selection,
    } = &selector;
    if style_only && (selection.is_some() || panel.is_some()) {
        return Err(invalid(
                "style recipe element_overrides may not target row_id, row_slot, group, member, or panel occurrences",
            ));
    }
    let mut paths = paths::Fields::default();
    let props = props_item
        .as_table_like()
        .ok_or_else(|| invalid("element_overrides.properties must be a TOML table"))?;
    let (record, mut set_fields, text_appearance) =
        if props.is_empty() && entry.contains_key("fields") {
            (LocalEditRecord::default(), Vec::new(), None)
        } else {
            decode_local_record(props.iter(), style_only, owner, requirements, &mut paths)
                .map_err(|e| e.with_prefix("properties"))?
        };
    if mounted && record.fill_color.is_some() && record.fill_pattern.is_some() {
        return Err(invalid(
            "properties: fill_color and fill_pattern are mutually exclusive",
        ));
    }
    if let Some(scope) = entry.get("fields") {
        let mut fields = Vec::new();
        for name in Vec::<String>::decode(scope, None)? {
            let field = ElementEditField::ALL
                .into_iter()
                .find(|f| f.as_str() == name)
                .ok_or_else(|| invalid(format!("fields: unknown property {name:?}")))?;
            if fields.contains(&field) {
                return Err(invalid(format!("fields: duplicate property {name:?}")));
            }
            fields.push(field);
        }
        if fields.is_empty() || set_fields.iter().any(|f| !fields.contains(f)) {
            return Err(invalid("fields must be nonempty and cover all properties"));
        }
        fields.sort_by_key(|f| (restoration_order(*f), f.rank()));
        set_fields = fields;
    }
    if style_only && *role == Some(ElementRole::PathText) {
        if element_path.is_empty() || side.is_some() || matches!(layer, LayerAddress::Primary) {
            return Err(invalid(
                "path_text requires an authored layer and element_path",
            ));
        }
        path_text::check_layout(record.text_layout.as_ref())
            .map_err(|e| e.with_prefix("properties.text_layout"))?;
    }
    if text_appearance.is_some()
        && (!matches!(
            (layer, *role),
            (LayerAddress::Primary, Some(ElementRole::DataLabel))
                | (LayerAddress::AddedSlot(_), None)
        ) || side.is_some()
            || !element_path.is_empty())
    {
        return Err(invalid(
            "properties.text requires a whole data_label or PointLayer selector",
        ));
    }
    Ok(PortableOverrideEntry {
        channels: Vec::new(),
        paths,
        style_only,
        text_appearance,
        selector,
        record,
        set_fields,
    })
}

fn resolve_element_at_path<'a>(elements: &'a [Element], path: &[usize]) -> Option<&'a Element> {
    let (&first, rest) = path.split_first()?;
    let el = elements.get(first)?;
    if rest.is_empty() {
        return Some(el);
    }
    if let ElementKind::Group { children } = &el.kind {
        resolve_element_at_path(children, rest)
    } else {
        None
    }
}

pub(crate) fn record_field_to_edit(
    rec: &LocalEditRecord,
    field: ElementEditField,
) -> Option<ElementEdit> {
    use ElementEditField as F;
    use ElementEditValue as V;
    let value = match field {
        F::PointColor => V::ColorChannel(rec.point_color.clone()?),
        F::PointSize => {
            if let Some((vals, sc)) = &rec.point_size_mapped {
                V::SizeMapped(vals.clone(), sc.clone())
            } else {
                V::Float(rec.point_size?)
            }
        }
        F::PointShape => V::PointShape(rec.point_shape.clone()?),
        F::PointAlpha => V::Alpha(rec.point_alpha.clone()?),
        F::PointOutline => {
            if matches!(rec.point_outline, StyleOverride::Inherited) {
                return None;
            }
            V::StrokeOverride(rec.point_outline.clone())
        }
        F::Stroke => {
            if matches!(rec.stroke, StyleOverride::Inherited) {
                return None;
            }
            V::StrokeOverride(rec.stroke.clone())
        }
        F::LineColor => V::ColorChannel(rec.line_color.clone()?),
        F::LineWidth => {
            if let Some((vals, sc)) = &rec.line_width_mapped {
                V::WidthMapped(vals.clone(), sc.clone())
            } else {
                V::Float(rec.line_width?)
            }
        }
        F::LinePattern => V::LinePattern(rec.line_pattern.clone()?),
        F::LineAlpha => V::Alpha(rec.line_alpha.clone()?),
        F::Fill => {
            if matches!(rec.fill, StyleOverride::Inherited) {
                return None;
            }
            V::PaintOverride(rec.fill.clone())
        }
        F::FillColor => V::ColorChannel(rec.fill_color.clone()?),
        F::FillPattern => V::Paint(rec.fill_pattern.clone()?),
        F::FillAlpha => V::Alpha(rec.fill_alpha.clone()?),
        F::Outline => {
            if matches!(rec.outline, StyleOverride::Inherited) {
                return None;
            }
            V::StrokeOverride(rec.outline.clone())
        }
        F::EdgeColor => V::ColorChannel(rec.edge_color.clone()?),
        F::EdgeWidth => V::Float(rec.edge_width?),
        F::EdgeAlpha => V::Alpha(rec.edge_alpha.clone()?),
        F::TextColor => V::ColorChannel(rec.text_color.clone()?),
        F::TextAlpha => V::Alpha(rec.text_alpha.clone()?),
        F::FontSize => V::Float(rec.font_size?),
        F::Rotation => V::Float(rec.rotation?),
        F::HatchSpacing => V::Float(rec.hatch_spacing?),
        F::Visible => V::Bool(rec.visible?),
        F::LineCap => V::LineCap(rec.line_cap?),
        F::LineJoin => V::LineJoin(rec.line_join?),
        F::MiterLimit => V::Float(rec.miter_limit?),
        F::FillRule => V::FillRule(rec.fill_rule?),
        F::PathEffects => V::PathEffects(rec.path_effects.clone()?),
        F::Opacity => V::Float(rec.opacity?),
        F::Blend => V::Blend(rec.blend?),
        F::Isolation => V::Isolation(rec.isolation?),
        F::TextStyle => V::TextStyle(rec.text_style.clone()?),
        F::Family => V::Family(rec.family.clone()?),
        F::Weight => V::Weight(rec.weight?),
        F::LineHeight => V::Float(rec.line_height?),
        F::TextLayout => V::TextLayout(rec.text_layout.clone()?),
        F::PointLayerColor => V::Color(rec.point_layer_color?),
        F::PointLayerRadius => V::U32(rec.point_layer_radius?),
        F::PointLayerAlpha => V::Float(rec.point_layer_alpha?),
        F::SignificanceMarkStyle => V::SignificanceMarkStyle(rec.significance_mark_style?),
        F::BarWidth => V::Float(rec.bar_width?),
        F::BodyWidth => V::Float(rec.body_width?),
        F::Arrow => V::Arrow(rec.arrow?),
        F::BracketDepthPx => V::Float(rec.bracket_depth_px?),
        F::BracketOffsetPx => V::Float(rec.bracket_offset_px?),
        F::Text => V::Text(rec.text.clone()?),
        F::TextAnchor => V::Anchor(rec.text_anchor?),
        F::TextOffset => V::Offset(rec.text_offset?),
        F::Transform => V::Transform(rec.transform.clone()?),
        F::PlacementAnchor => V::Anchor(rec.placement_anchor?),
        F::PlacementOffset => V::Offset(rec.placement_offset?),
        F::Clip => V::Clip(rec.clip.clone()?),
    };
    Some(ElementEdit { field, value })
}

enum OverrideTargetKind {
    PrimaryRoot,
    PrimaryChild {
        role: ElementRole,
        side: Option<ElementSide>,
    },
    ScientificRoot {
        vec_idx: usize,
    },
    ScientificChild {
        vec_idx: usize,
        role: ElementRole,
        side: Option<ElementSide>,
    },
    AuthoredRoot {
        vec_idx: usize,
    },
    AuthoredElement {
        vec_idx: usize,
        path: Vec<usize>,
    },
    PointLayer {
        vec_idx: usize,
    },
    BarPointLayer {
        vec_idx: usize,
    },
}

impl OverrideTargetKind {
    // The same whole-layout fallback order as display. Never inspect an
    // individual bound value to construct a declaration-wide instruction.
    fn layout<'a>(&self, plot: &'a PlotDescription) -> Option<&'a TextLayout> {
        let payload = &plot.payload;
        match self {
            Self::PrimaryChild {
                role: ElementRole::DataLabel,
                ..
            } => payload.point_labels.as_ref()?.options.get_layout(),
            Self::PrimaryChild {
                role: ElementRole::Significance,
                ..
            } => payload.text_layouts.significance.as_ref(),
            Self::PrimaryChild {
                role: ElementRole::MissingRow,
                ..
            } => payload.text_layouts.null_row.as_ref(),
            Self::PointLayer { vec_idx } => {
                let layer = &payload.point_layers[*vec_idx];
                layer
                    .get_point_labels()
                    .and_then(crate::elements::PointLabels::get_layout)
                    .or(layer.label_layout.as_ref())
            }
            Self::AuthoredElement { vec_idx, path } => {
                let layer = payload.added_layers[*vec_idx].as_authored()?;
                resolve_element_at_path(&layer.elements, path)?
                    .kind
                    .declared_text()?
                    .get_layout()
            }
            _ => None,
        }
    }
}

impl PortableSelector {
    pub(super) fn encode(&self) -> Result<InlineTable> {
        let mut sel = InlineTable::new();
        let layer = match &self.layer {
            LayerAddress::Primary => Value::from("primary"),
            LayerAddress::AddedSlot(slot) => slot.encode(),
            LayerAddress::AddedName(name) => {
                let mut named = InlineTable::new();
                named.insert("name", name.encode());
                named.into()
            }
        };
        sel.insert("layer", layer);
        if let Some(role) = self.role {
            sel.insert("role", role.as_str().into());
        }
        if let Some(side) = self.side {
            sel.insert("side", side.as_str().into());
        }
        if let Some(axis) = &self.axis {
            sel.insert("axis", axis.encode());
        }
        if !self.element_path.is_empty() {
            sel.insert("element_path", self.element_path.encode());
        }
        if let Some(panel) = &self.panel {
            sel.insert("panel", panel.encode());
        }
        if let Some(selection) = &self.selection {
            let (key, value) = match selection {
                ElementSelection::RowId(id) => ("row_id", id.encode()),
                ElementSelection::RowSlot(slot) => ("row_slot", slot.encode()),
                ElementSelection::Group(gk) => ("group", encode_group_key(gk)?),
                ElementSelection::Member(mk) => ("member", encode_member_key(mk)?),
            };
            sel.insert(key, value);
        }
        Ok(sel)
    }

    pub(super) fn carrier(plot: &PlotDescription, reference: &ElementRef) -> Result<Self> {
        // A complete Plot may already be installed in a Canvas. Check the
        // actual placement and leaf, but only export its plot-local address.
        let (target, _) = ops::resolve_ref(
            plot,
            reference.root_id(),
            reference.ancestors(),
            reference.placement_id(),
            reference.declaring_panel(),
            reference,
        )?;
        if reference.is_occurrence_restricted() {
            return Err(invalid(
                "a carrier must be a declaration, not a panel occurrence",
            ));
        }
        let element_path = match target {
            ops::ResolvedTarget::AuthoredElement { path, .. } => path,
            ops::ResolvedTarget::ScientificChild { .. }
            | ops::ResolvedTarget::PrimaryChild { .. } => Vec::new(),
            _ => return Err(invalid("pathtext carrier must be a terminal leaf")),
        };
        Ok(Self {
            layer: match reference.scientific_slot()? {
                LayerSlot::Primary => LayerAddress::Primary,
                LayerSlot::Added(s) => LayerAddress::AddedSlot(s),
            },
            role: Some(reference.role()),
            side: None,
            axis: None,
            element_path,
            panel: None,
            selection: reference.selection().cloned(),
        })
    }

    pub(super) fn read_carrier(item: &Item, repeat: bool) -> Result<Self> {
        let selector = decode_selector(item, true)?;
        if item.get("layer").is_none()
            || matches!(selector.layer, LayerAddress::AddedName(_))
            || selector.side.is_some()
            || selector.axis.is_some()
            || selector.panel.is_some()
        {
            return Err(invalid(
                "carrier requires a plot-local layer slot, without a name, panel or side",
            ));
        }
        if !matches!(
            selector.role,
            Some(ElementRole::Line | ElementRole::Path | ElementRole::Segment)
        ) {
            return Err(invalid("carrier role must be line, path or segment"));
        }
        let line = selector.role == Some(ElementRole::Line);
        if (selector.element_path.is_empty() && !line)
            || (!selector.element_path.is_empty() && selector.layer == LayerAddress::Primary)
        {
            return Err(invalid("native carriers require an added layer and element_path; scientific carriers require role=line alone"));
        }
        if repeat && (!line || selector.selection.is_some()) {
            return Err(invalid("repeat_groups requires an unselected line"));
        }
        match (&selector.selection, line) {
            (None, _)
            | (Some(ElementSelection::Group(_)), true)
            | (Some(ElementSelection::RowSlot(_) | ElementSelection::RowId(_)), false) => {
                Ok(selector)
            }
            _ => Err(invalid(
                "carrier selection must be a line group or a record row_id or row_slot",
            )),
        }
    }

    // Query the installed declarations to acquire the new owner, parent,
    // and observation/group domain. A native path is never a child ordinal
    // on a scientific layer, even when both leaves have the Line role.
    fn query(&self, plot: &PlotDescription, slot: LayerSlot) -> Result<ElementRef> {
        let root = PanelPath::root();
        let panel = self.panel.as_ref().unwrap_or(&root);
        let query = |q: ElementQuery| {
            ops::query_elements(
                plot,
                &plot.identity,
                &crate::elements::AncestorChain::EMPTY,
                &plot.identity,
                &root,
                panel,
                &q,
            )
        };
        let [mut leaf]: [_; 1] = query(slot.into())?
            .try_into()
            .map_err(|_| invalid(format!("missing or ambiguous layer {slot:?}")))?;
        let authored = matches!(
            ops::resolve_ref(
                plot,
                &plot.identity,
                &crate::elements::AncestorChain::EMPTY,
                &plot.identity,
                &root,
                &leaf,
            )?
            .0,
            ops::ResolvedTarget::AuthoredRoot { .. }
        );
        if authored {
            for &i in &self.element_path {
                leaf = query(ElementQuery::children(&leaf))?
                    .into_iter()
                    .nth(i)
                    .ok_or_else(|| {
                        invalid(format!(
                            "missing element_path {:?} in {slot:?}",
                            self.element_path
                        ))
                    })?;
            }
            if let Some(role) = self.role.filter(|r| *r != leaf.role()) {
                return Err(invalid(format!(
                    "expected {} at {slot:?} element_path {:?}, found {}",
                    role.as_str(),
                    self.element_path,
                    leaf.role().as_str()
                )));
            }
        } else {
            if !self.element_path.is_empty() || self.role != Some(ElementRole::Line) {
                return Err(invalid(format!("expected a native layer at {slot:?}")));
            }
            let [line]: [_; 1] = query(ElementQuery::children(&leaf).role(ElementRole::Line))?
                .try_into()
                .map_err(|_| invalid(format!("missing or ambiguous Line on {slot:?}")))?;
            leaf = line;
        }
        Ok(self.select_member(leaf))
    }

    fn select_member(&self, leaf: ElementRef) -> ElementRef {
        match &self.selection {
            None => leaf,
            Some(ElementSelection::Group(key)) => leaf.group(key.clone()),
            Some(ElementSelection::RowSlot(index)) => leaf.row_slot(*index),
            Some(ElementSelection::RowId(id)) => leaf.row_id(*id),
            Some(ElementSelection::Member(key)) => leaf.member(key.clone()),
        }
    }

    pub(super) fn resolve_carrier(&self, plot: &PlotDescription) -> Result<ElementRef> {
        let slot = match self.layer {
            LayerAddress::Primary => LayerSlot::Primary,
            LayerAddress::AddedSlot(s) => LayerSlot::Added(s),
            LayerAddress::AddedName(_) => unreachable!("validated carrier slot"),
        };
        self.query(plot, slot)
    }

    fn check_style_target(&self, plot: &PlotDescription) -> Result<()> {
        match &self.layer {
            LayerAddress::Primary => {
                if !self.element_path.is_empty() {
                    return Err(invalid("element_path requires an authored attachment"));
                }
                if let Some(role) = self.role {
                    let count = crate::elements::ops::active_primary_children(plot)
                        .into_iter()
                        .filter(|&(r, s, _)| r == role && s == self.side)
                        .count();
                    if count > 1 {
                        return Err(invalid(format!("ambiguous role {}", role.as_str())));
                    }
                }
            }
            layer => {
                let mut matches = plot.added_layers_spec().iter().filter(|entry| match layer {
                    LayerAddress::AddedSlot(slot) => entry.slot == *slot,
                    LayerAddress::AddedName(name) => entry.name() == Some(name.as_str()),
                    LayerAddress::Primary => unreachable!(),
                });
                if let Some(entry) = matches.next() {
                    if matches.next().is_some() {
                        return Err(invalid("ambiguous layer address"));
                    }
                    if matches!(layer, LayerAddress::AddedSlot(_)) && entry.name().is_some() {
                        return Err(invalid("a named attachment requires its name"));
                    }
                    if entry.as_scientific().is_some() {
                        return Err(invalid(
                            "scientific overrides belong inside the matching added_layers row",
                        ));
                    }
                    let leaf = entry
                        .as_authored()
                        .and_then(|a| resolve_element_at_path(&a.elements, &self.element_path));
                    let target = leaf.and_then(|el| guarded_style_role(el.role()));
                    if target != self.role {
                        return Err(invalid(format!(
                            "incompatible {} role at element_path {:?}",
                            self.role.or(target).expect("different roles").as_str(),
                            self.element_path
                        )));
                    }
                } else if !self.element_path.is_empty() {
                    return Err(invalid(
                        "element_path requires an existing authored attachment",
                    ));
                }
                if (self.role.is_some() && self.element_path.is_empty()) || self.side.is_some() {
                    return Err(invalid("role and side require a scientific primary"));
                }
            }
        }
        Ok(())
    }
}

/// Validate and atomically install portable `element_overrides` onto a rebuilt or style-targeted
/// [`PlotDescription`].
pub(crate) fn apply_element_overrides(
    desc: &mut PlotDescription,
    entries: Vec<PortableOverrideEntry>,
) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }

    let mut staged_desc = desc.clone();
    for (index, entry) in entries.into_iter().enumerate() {
        entry
            .apply(&mut staged_desc)
            .map_err(|e| e.with_prefix(&format!("element_overrides[{index}]")))?;
    }

    staged_desc
        .payload_mut()
        .element_overrides
        .retain(|_, r| !r.is_empty());
    for entry in &mut staged_desc.payload_mut().added_layers {
        if let Some(sci) = entry.as_scientific_mut() {
            sci.source
                .payload_mut()
                .element_overrides
                .retain(|_, r| !r.is_empty());
        }
    }
    *desc = staged_desc;
    Ok(())
}

impl PortableOverrideEntry {
    // Whole observation-label edits store three independent slots. Replaying a
    // public Text setter would also write style/layout and clear finer requests.
    fn install_label_blocks(
        &mut self,
        plot: &mut PlotDescription,
        instance: &InstanceId,
        kind: &OverrideTargetKind,
    ) -> Result<()> {
        if self.record.text.is_none()
            && self.text_appearance.is_none()
            && self.record.text_style.is_none()
            && self.record.text_layout.is_none()
        {
            return Ok(());
        }
        let key = OverrideKey {
            instance: instance.clone(),
            occurrence: None,
            selection: None,
        };
        let fallback = kind.layout(plot).cloned();
        let target = plot.payload_mut().element_overrides.entry(key).or_default();
        if let Some(style) = &self.text_appearance {
            let text = target.text.as_mut().ok_or_else(|| {
                invalid("properties.text: missing whole-declaration text override")
            })?;
            style.apply_with_fallback(text, "properties.text", fallback.as_ref())?;
        } else if let Some(text) = self.record.text.take() {
            target.text = Some(text);
        }
        if let Some(style) = self.record.text_style.take() {
            target.text_style = Some(style);
        }
        if self.record.text_layout.is_some() {
            target.text_layout = self.record.text_layout.take();
        }
        Ok(())
    }

    fn apply(self, staged_desc: &mut PlotDescription) -> Result<()> {
        type TargetKind = OverrideTargetKind;
        let mut entry = self;
        let sel = &entry.selector;
        if entry.style_only {
            sel.check_style_target(staged_desc)?;
        }
        if let Some(panel) = &sel.panel {
            staged_desc.check_panel(panel.steps())?;
        }
        let is_selected = sel.selection.is_some();
        let is_scoped = is_selected || sel.panel.is_some();

        let (
            target_kind,
            instance,
            mut allowed_fields,
            row_count,
            source_rows,
            group_keys,
            member_kind_target,
        ) = match &sel.layer {
            LayerAddress::Primary => {
                if !staged_desc.payload.primary_present {
                    return Err(Error::Data(
                        "element_overrides selector targets removed primary layer".into(),
                    ));
                }
                let rc = staged_desc.payload.input.len();
                let sr = staged_desc.source_row_map().cloned();
                let (_, gkeys) = crate::elements::ops::primary_group_keys(staged_desc);
                if let Some(role) = sel.role {
                    let rel = sel.panel.as_ref().map_or(&[][..], PanelPath::steps);
                    let active = crate::elements::ops::active_primary_children_in(staged_desc, rel);
                    let Some(&(_, _, ordinal)) = active.iter().find(|&&(r, s, ord)| {
                        r == role
                            && s == sel.side
                            && crate::elements::model::primary_child_axis(
                                staged_desc.kind(),
                                r,
                                ord,
                            ) == sel.axis
                    }) else {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector role '{}' (side {:?}, axis {:?}) is not active on this {} plot",
                                role.as_str(),
                                sel.side,
                                sel.axis,
                                staged_desc.kind().name()
                            )
                            .into(),
                        ));
                    };
                    let cid = staged_desc
                        .payload
                        .primary_child_ids
                        .get(role, sel.side, ordinal)
                        .ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "element_overrides selector role '{}' (side {:?}, axis {:?}) has no primary slot",
                                    role.as_str(),
                                    sel.side,
                                    sel.axis
                                )
                                .into(),
                            )
                        })?
                        .clone();
                    let allowed = crate::elements::ops::editable_fields_for_primary_role(
                        staged_desc,
                        role,
                        is_selected,
                    );
                    (
                        TargetKind::PrimaryChild {
                            role,
                            side: sel.side,
                        },
                        cid,
                        allowed,
                        rc,
                        sr,
                        gkeys,
                        Some(role),
                    )
                } else {
                    if sel.side.is_some() {
                        return Err(Error::Data(
                            "element_overrides selector 'side' requires a child 'role'".into(),
                        ));
                    }
                    if sel.axis.is_some() {
                        return Err(Error::Data(
                            "element_overrides selector 'axis' requires a child 'role'".into(),
                        ));
                    }
                    let mut allowed = crate::elements::ops::editable_fields_for_primary_role(
                        staged_desc,
                        ElementRole::Layer,
                        is_selected,
                    );
                    for (t, f) in [
                        (
                            crate::alpha::AlphaTarget::Point,
                            ElementEditField::PointAlpha,
                        ),
                        (crate::alpha::AlphaTarget::Line, ElementEditField::LineAlpha),
                        (crate::alpha::AlphaTarget::Fill, ElementEditField::FillAlpha),
                    ] {
                        if staged_desc.alpha_role_ownership(t)
                            == crate::builder::alpha::AlphaRoleOwnership::JointRoot
                        {
                            allowed.push(f);
                        }
                    }
                    (
                        TargetKind::PrimaryRoot,
                        staged_desc.identity.clone(),
                        allowed,
                        rc,
                        sr,
                        gkeys,
                        None,
                    )
                }
            }
            LayerAddress::AddedSlot(slot) => {
                if let Some(vec_idx) = staged_desc
                    .payload
                    .added_layers
                    .iter()
                    .position(|e| e.slot == *slot)
                {
                    match &staged_desc.payload.added_layers[vec_idx].content {
                        crate::builder::AddedLayerContent::Authored(layer) => {
                            let rc = layer.row_count().unwrap_or(0);
                            let sr = layer.source_rows.clone();
                            let (_, gkeys) = layer.authored_group_keys();
                            if sel.element_path.is_empty() {
                                let allowed = crate::elements::ops::editable_fields_for_role(
                                    ElementRole::Layer,
                                );
                                (
                                    TargetKind::AuthoredRoot { vec_idx },
                                    layer.id.clone(),
                                    allowed,
                                    rc,
                                    sr,
                                    gkeys,
                                    None,
                                )
                            } else {
                                let el =
                                    resolve_element_at_path(&layer.elements, &sel.element_path)
                                        .ok_or_else(|| {
                                            Error::Data(
                                                format!(
                                                    "element_overrides selector element_path {:?} does not exist in layer slot {slot}",
                                                    sel.element_path
                                                )
                                                .into(),
                                            )
                                        })?;
                                let allowed = crate::elements::ops::authored_fields(el);
                                (
                                    TargetKind::AuthoredElement {
                                        vec_idx,
                                        path: sel.element_path.clone(),
                                    },
                                    el.id.clone(),
                                    allowed,
                                    rc,
                                    sr,
                                    gkeys,
                                    None,
                                )
                            }
                        }
                        crate::builder::AddedLayerContent::Scientific(sci) => {
                            let (id, mut allowed, rc, sr, gkeys, mkt) =
                                resolve_scientific_override_target(
                                    &sci.source,
                                    sel,
                                    is_selected,
                                    &format!("layer slot {slot}"),
                                )?;
                            let tk = if let Some(role) = sel.role {
                                TargetKind::ScientificChild {
                                    vec_idx,
                                    role,
                                    side: sel.side,
                                }
                            } else {
                                for (t, f) in [
                                    (
                                        crate::alpha::AlphaTarget::Point,
                                        ElementEditField::PointAlpha,
                                    ),
                                    (crate::alpha::AlphaTarget::Line, ElementEditField::LineAlpha),
                                    (crate::alpha::AlphaTarget::Fill, ElementEditField::FillAlpha),
                                ] {
                                    if sci.source.alpha_role_ownership(t)
                                        == crate::builder::alpha::AlphaRoleOwnership::JointRoot
                                    {
                                        allowed.push(f);
                                    }
                                }
                                TargetKind::ScientificRoot { vec_idx }
                            };
                            (tk, id, allowed, rc, sr.cloned(), gkeys, mkt)
                        }
                    }
                } else if let Some(pos) = staged_desc
                    .payload
                    .point_layer_slots
                    .iter()
                    .position(|&s| s == *slot)
                {
                    let pl = &staged_desc.payload.point_layers[pos];
                    let allowed = crate::elements::ops::point_layer_fields(pl, is_scoped);
                    (
                        TargetKind::PointLayer { vec_idx: pos },
                        pl.identity.clone(),
                        allowed,
                        pl.x.len(),
                        None,
                        Vec::new(),
                        None,
                    )
                } else if let Some(pos) = staged_desc
                    .payload
                    .bar_point_layer_slots
                    .iter()
                    .position(|&s| s == *slot)
                {
                    let bpl = &staged_desc.payload.bar_point_layers[pos];
                    let (_, gkeys) =
                        crate::elements::ops::collect_group_keys(None, None, bpl.series_values());
                    let allowed = crate::elements::ops::bar_point_layer_fields(is_scoped);
                    (
                        TargetKind::BarPointLayer { vec_idx: pos },
                        bpl.identity.clone(),
                        allowed,
                        bpl.values().len(),
                        None,
                        gkeys,
                        None,
                    )
                } else {
                    return Err(Error::Data(
                        format!("element_overrides selector layer slot {slot} does not exist")
                            .into(),
                    ));
                }
            }
            LayerAddress::AddedName(name) => {
                let vec_idx = staged_desc
                    .payload
                    .added_layers
                    .iter()
                    .position(|e| e.name() == Some(name.as_str()))
                    .ok_or_else(|| {
                        Error::Data(
                            format!(
                                "element_overrides selector named layer {name:?} does not exist"
                            )
                            .into(),
                        )
                    })?;
                match &staged_desc.payload.added_layers[vec_idx].content {
                    crate::builder::AddedLayerContent::Authored(layer) => {
                        let rc = layer.row_count().unwrap_or(0);
                        let sr = layer.source_rows.clone();
                        let (_, gkeys) = layer.authored_group_keys();
                        if sel.element_path.is_empty() {
                            let allowed =
                                crate::elements::ops::editable_fields_for_role(ElementRole::Layer);
                            (
                                TargetKind::AuthoredRoot { vec_idx },
                                layer.id.clone(),
                                allowed,
                                rc,
                                sr,
                                gkeys,
                                None,
                            )
                        } else {
                            let el = resolve_element_at_path(&layer.elements, &sel.element_path)
                                .ok_or_else(|| {
                                    Error::Data(
                                        format!(
                                            "element_overrides selector element_path {:?} does not exist in layer {name:?}",
                                            sel.element_path
                                        )
                                        .into(),
                                    )
                                })?;
                            let allowed = crate::elements::ops::authored_fields(el);
                            (
                                TargetKind::AuthoredElement {
                                    vec_idx,
                                    path: sel.element_path.clone(),
                                },
                                el.id.clone(),
                                allowed,
                                rc,
                                sr,
                                gkeys,
                                None,
                            )
                        }
                    }
                    crate::builder::AddedLayerContent::Scientific(sci) => {
                        let (id, mut allowed, rc, sr, gkeys, mkt) =
                            resolve_scientific_override_target(
                                &sci.source,
                                sel,
                                is_selected,
                                &format!("layer {name:?}"),
                            )?;
                        let tk = if let Some(role) = sel.role {
                            TargetKind::ScientificChild {
                                vec_idx,
                                role,
                                side: sel.side,
                            }
                        } else {
                            for (t, f) in [
                                (
                                    crate::alpha::AlphaTarget::Point,
                                    ElementEditField::PointAlpha,
                                ),
                                (crate::alpha::AlphaTarget::Line, ElementEditField::LineAlpha),
                                (crate::alpha::AlphaTarget::Fill, ElementEditField::FillAlpha),
                            ] {
                                if sci.source.alpha_role_ownership(t)
                                    == crate::builder::alpha::AlphaRoleOwnership::JointRoot
                                {
                                    allowed.push(f);
                                }
                            }
                            TargetKind::ScientificRoot { vec_idx }
                        };
                        (tk, id, allowed, rc, sr.cloned(), gkeys, mkt)
                    }
                }
            }
        };

        // Scoped authored records can delegate to a different domain:
        // repeated labels follow the carrier, and record batches can be inline.
        let authored = match &target_kind {
            TargetKind::AuthoredRoot { vec_idx } | TargetKind::AuthoredElement { vec_idx, .. } => {
                Some(&staged_desc.added_layers_spec()[*vec_idx])
            }
            _ => None,
        };
        if let Some(owner) = authored
            .filter(|e| is_scoped || e.as_authored().is_some_and(ops::path_text::has_reference))
        {
            if (!entry.style_only && sel.role.is_some()) || sel.side.is_some() {
                return Err(invalid(
                    "authored overrides use element_path, not a scientific role or side",
                ));
            }
            let reference = sel.query(staged_desc, LayerSlot::Added(owner.slot))?;
            let props = ops::element_properties(
                staged_desc,
                &staged_desc.identity,
                &crate::elements::AncestorChain::EMPTY,
                &staged_desc.identity,
                &PanelPath::root(),
                &reference,
            )?;
            for &field in &entry.set_fields {
                props.check(field)?;
            }
            // A Style must name the actual text leaf. A layer selector must
            // not gain text fields via a single child's delegated edits.
            if !entry.style_only {
                allowed_fields = props.supported;
            }
        } else if let Some(selection) = &sel.selection {
            // Scientific overlays own their original observation slots, just
            // like their primary member keys.
            let scientific = match &target_kind {
                TargetKind::PrimaryRoot | TargetKind::PrimaryChild { .. } => Some(&*staged_desc),
                TargetKind::ScientificRoot { vec_idx }
                | TargetKind::ScientificChild { vec_idx, .. } => Some(
                    &staged_desc.payload.added_layers[*vec_idx]
                        .as_scientific()
                        .expect("scientific layer")
                        .source,
                ),
                _ => None,
            };
            match selection {
                ElementSelection::RowId(id) => {
                    let Some(sr) = source_rows.as_ref() else {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector row_id {id} requires bound source_rows on the target layer"
                            )
                            .into(),
                        ));
                    };
                    if !sr.as_slice().contains(id) {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector row_id {id} does not exist in rebound source_rows"
                            )
                            .into(),
                        ));
                    }
                }
                ElementSelection::RowSlot(slot) => {
                    let present = scientific.map_or(*slot < row_count, |owner| {
                        owner.observation_index(*slot).is_some()
                    });
                    if !present {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector row_slot {slot} out of bounds for {row_count} rows"
                            )
                            .into(),
                        ));
                    }
                }
                ElementSelection::Group(gk) => {
                    if group_keys.is_empty() {
                        return Err(Error::Data(
                            "element_overrides selector group requires a grouped layer".into(),
                        ));
                    }
                    if !group_keys.contains(gk) {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector group key {gk:?} does not exist in rebound group domain"
                            )
                            .into(),
                        ));
                    }
                }
                ElementSelection::Member(mk) => {
                    let member_desc = scientific.unwrap_or(staged_desc);
                    let allowed_kinds = member_kind_target.map_or_else(
                        || vec![crate::elements::MemberKind::Index],
                        |r| crate::elements::ops::member_kinds_for_primary(member_desc, r),
                    );
                    if !allowed_kinds.contains(&mk.kind()) {
                        return Err(Error::Data(
                            format!(
                                "element_overrides selector member kind {:?} is not supported on this target",
                                mk.kind()
                            )
                            .into(),
                        ));
                    }
                    if let Some(r) = member_kind_target {
                        crate::elements::ops::validate_primary_member_key(
                            member_desc,
                            r,
                            row_count,
                            &group_keys,
                            mk,
                            sel.panel.as_ref().map_or(&[], PanelPath::steps),
                        )?;
                    }
                }
            }
        }

        for f in &entry.set_fields {
            if !allowed_fields.contains(f) {
                return Err(Error::Data(
                    format!(
                        "element_overrides property '{}' is not editable on this target",
                        f.as_str()
                    )
                    .into(),
                ));
            }
        }

        if entry.style_only && entry.record.text_layout.is_some() {
            let fallback = target_kind.layout(staged_desc);
            let key = OverrideKey {
                instance: instance.clone(),
                occurrence: None,
                selection: None,
            };
            let current = staged_desc.payload.element_overrides.get(&key);
            let text = current
                .and_then(|r| r.text.as_ref())
                .and_then(Text::get_layout);
            prose::preserve_direction(
                &mut entry.record.text_layout,
                current.and_then(|r| r.text_layout.as_ref()),
                text.or(fallback),
            );
            if sel.role == Some(ElementRole::PathText) {
                path_text::check_layout(entry.record.text_layout.as_ref())?;
            }
        }
        if !is_scoped
            && allowed_fields.contains(&ElementEditField::Text)
            && matches!(
                target_kind,
                TargetKind::PointLayer { .. } | TargetKind::PrimaryChild { .. }
            )
        {
            entry.install_label_blocks(staged_desc, &instance, &target_kind)?;
        }
        let edits: Vec<ElementEdit> = entry
            .set_fields
            .iter()
            .filter_map(|&f| record_field_to_edit(&entry.record, f))
            .collect();

        if is_scoped {
            for ed in &edits {
                if crate::elements::ops::edit_is_mapped(ed) {
                    return Err(Error::Data(
                        format!(
                            "element_overrides mapped channel '{}' is not allowed on a member-selected or panel-occurrence selector",
                            ed.field.as_str()
                        )
                        .into(),
                    ));
                }
            }
            let okey = OverrideKey {
                instance,
                occurrence: entry.selector.panel.clone(),
                selection: entry.selector.selection.clone(),
            };
            match target_kind {
                TargetKind::ScientificRoot { vec_idx }
                | TargetKind::ScientificChild { vec_idx, .. } => {
                    staged_desc.payload_mut().added_layers[vec_idx]
                        .as_scientific_mut()
                        .expect("scientific layer")
                        .source
                        .payload_mut()
                        .element_overrides
                        .entry(okey)
                        .or_default()
                        .merge_from(&entry.record);
                }
                _ => {
                    staged_desc
                        .payload_mut()
                        .element_overrides
                        .entry(okey)
                        .or_default()
                        .merge_from(&entry.record);
                }
            }
            return Ok(());
        }

        // Whole-declaration override entry: route through the single authoritative declaration
        // editors so native-owned fields never dual-write into `element_overrides`.
        match target_kind {
            TargetKind::PrimaryRoot => {
                let placement = staged_desc.identity.clone();
                for ed in &edits {
                    crate::elements::ops::validate_primary_root_edit(staged_desc, ed)?;
                    crate::elements::ops::apply_primary_root_edit(staged_desc, &placement, ed)?;
                }
            }
            TargetKind::PrimaryChild { role, side } => {
                for ed in &edits {
                    crate::elements::ops::validate_primary_child_edit(staged_desc, role, ed)?;
                    crate::elements::ops::apply_primary_child_edit(
                        staged_desc,
                        role,
                        side,
                        &instance,
                        ed,
                    )?;
                }
            }
            TargetKind::ScientificRoot { vec_idx } => {
                for ed in &edits {
                    let sci = staged_desc.payload_mut().added_layers[vec_idx]
                        .as_scientific_mut()
                        .expect("scientific layer");
                    crate::elements::ops::validate_primary_root_edit(&sci.source, ed)?;
                    let sid = sci.source.identity.clone();
                    match (ed.field, &ed.value) {
                        (ElementEditField::Visible, ElementEditValue::Bool(b)) => {
                            sci.set_visible(Some(*b));
                        }
                        (ElementEditField::Clip, ElementEditValue::Clip(c)) => {
                            sci.clip = Some(c.clone());
                        }
                        _ => {
                            crate::elements::ops::apply_primary_root_edit(
                                &mut sci.source,
                                &sid,
                                ed,
                            )?;
                        }
                    }
                }
            }
            TargetKind::ScientificChild {
                vec_idx,
                role,
                side,
            } => {
                let sci = staged_desc.payload_mut().added_layers[vec_idx]
                    .as_scientific_mut()
                    .expect("scientific layer");
                for ed in &edits {
                    crate::elements::ops::validate_primary_child_edit(&sci.source, role, ed)?;
                    crate::elements::ops::apply_primary_child_edit(
                        &mut sci.source,
                        role,
                        side,
                        &instance,
                        ed,
                    )?;
                }
            }
            TargetKind::AuthoredRoot { vec_idx } => {
                for ed in &edits {
                    crate::elements::ops::apply_authored_root_edit(staged_desc, vec_idx, ed)?;
                }
            }
            TargetKind::AuthoredElement { vec_idx, path } => {
                for ed in &edits {
                    crate::elements::ops::apply_authored_element_edit(
                        staged_desc,
                        vec_idx,
                        &path,
                        ed,
                    )?;
                }
            }
            TargetKind::PointLayer { vec_idx } => {
                for ed in &edits {
                    crate::elements::ops::apply_point_layer_edit(staged_desc, vec_idx, ed);
                }
            }
            TargetKind::BarPointLayer { vec_idx } => {
                for ed in &edits {
                    crate::elements::ops::apply_bar_point_layer_edit(staged_desc, vec_idx, ed);
                }
            }
        }
        Ok(())
    }
}

type OverrideTargetInfo<'a> = (
    InstanceId,
    Vec<ElementEditField>,
    usize,
    Option<&'a crate::data::SourceRows>,
    Vec<GroupKey>,
    Option<ElementRole>,
);

fn resolve_scientific_override_target<'a>(
    src: &'a PlotDescription,
    sel: &PortableSelector,
    is_selected: bool,
    label: &str,
) -> Result<OverrideTargetInfo<'a>> {
    let rc = src.row_count();
    let sr = src.source_row_map();
    let (_, gkeys) = crate::elements::ops::primary_group_keys(src);
    if let Some(role) = sel.role {
        let id = crate::elements::ops::active_primary_children(src)
            .into_iter()
            .find_map(|(r, s, ord)| {
                (r == role
                    && s == sel.side
                    && crate::elements::model::primary_child_axis(src.kind(), r, ord) == sel.axis)
                    .then(|| src.payload.primary_child_ids.get(r, s, ord).cloned())
                    .flatten()
            })
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "element_overrides selector role '{}' does not exist in scientific {label}",
                        role.as_str()
                    )
                    .into(),
                )
            })?;
        let allowed =
            crate::elements::ops::editable_fields_for_primary_role(src, role, is_selected);
        Ok((id, allowed, rc, sr, gkeys, Some(role)))
    } else {
        if sel.side.is_some() {
            return Err(Error::Data(
                "element_overrides selector 'side' requires a child 'role'".into(),
            ));
        }
        if sel.axis.is_some() {
            return Err(Error::Data(
                "element_overrides selector 'axis' requires a child 'role'".into(),
            ));
        }
        let allowed = crate::elements::ops::editable_fields_for_primary_role(
            src,
            ElementRole::Layer,
            is_selected,
        );
        Ok((src.identity.clone(), allowed, rc, sr, gkeys, None))
    }
}

pub(crate) fn element_overrides_schema(ctx: &mut Schema, style_only: bool) -> serde_json::Value {
    if style_only {
        return ctx.named("ElementOverrideStyles", |ctx| {
            override_rows_schema(ctx, true)
        });
    }
    override_rows_schema(ctx, false)
}

fn override_rows_schema(ctx: &mut Schema, style_only: bool) -> serde_json::Value {
    let text = if style_only {
        ctx.reference::<ProseStyle>()
    } else {
        Text::recipe_content_schema(ctx)
    };
    let mut row = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["selector", "properties"],
        "properties": {
            "selector": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "layer": {
                        "oneOf": [
                            { "const": "primary" },
                            { "type": "integer", "minimum": 0 },
                            {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["name"],
                                "properties": { "name": { "type": "string", "minLength": 1 } }
                            }
                        ]
                    },
                    "role": { "type": "string", "minLength": 1 },
                    "side": grammar::choices(&["lower", "upper", "left", "right"]),
                    "axis": grammar::choices(&["x", "y"]),
                    "element_path": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "panel": {},
                    "row_id": ctx.reference::<usize>(),
                    "row_slot": { "type": "integer", "minimum": 0 },
                    "group": { "type": "array", "minItems": 1 },
                    "member": { "type": "object" }
                }
            },
            "properties": {
                "type": "object",
                "minProperties": 1,
                "properties": {
                    "text": text,
                    "text_style": ctx.reference::<TextTheme>(),
                    "bracket_depth_px": {
                        "type": "number",
                        "exclusiveMinimum": 0
                    },
                    "bracket_offset_px": {
                        "type": "number"
                    },
                    "clip": clip_schema(ctx),
                    "point_shape": if style_only { ctx.reference::<PointShape>() } else { paths::shape_schema(ctx) },
                    "text_layout": ctx.reference::<TextLayout>()
                }
            }
        }
    });
    if style_only {
        row = grammar::with(
            row,
            serde_json::json!({
                "if":{"properties":{"selector":{"required":["role"],"properties":{"role":{"const":path_text::KIND}}}}},
                "then":{"properties":{
                    "selector":{"required":["layer","element_path"],"properties":{"layer":{"not":{"const":"primary"}},"side":false}},
                    "properties":{"properties":{"text_layout":path_text::style_layout(ctx)}}
                }}
            }),
        );
        row = grammar::with(
            row,
            serde_json::json!({
                "if":{"properties":{"properties":grammar::required(&["text"])}},
                "then":{"properties":{"selector":{
                    "allOf":[grammar::forbidden(&["side","element_path"]), {
                        "oneOf":[
                            {"required":["role"],"properties":{"role":{"const":"data_label"},"layer":{"const":"primary"}}},
                            {"required":["layer"],"properties":{"layer":{"type":"integer"},"role":false}}
                        ]
                    }]
                }}}
            }),
        );
        let selector = &mut row["properties"]["selector"]["properties"];
        for field in ["panel", "row_id", "row_slot", "group", "member"] {
            selector.as_object_mut().unwrap().remove(field);
        }
        selector["element_path"]["minItems"] = 1.into();
        let properties = &mut row["properties"]["properties"]["properties"];
        properties["text_layout"] = prose::layout_schema(ctx);
        for field in ["transform", "placement_anchor", "placement_offset", "clip"] {
            properties[field] = false.into();
        }
    }
    grammar::array(row)
}

/// Inset selectors already carry their child-local names and roles.
pub(crate) fn project_mounted_properties(source: &dyn TableLike) -> Result<Option<Value>> {
    let Some(item) = source.get("element_overrides") else {
        return Ok(None);
    };
    let mut rows = OverrideRows::default();
    for entry in read_mounted_overrides(item, "plot", &mut Inputs::default())? {
        if let Some(shape) = &entry.paths.shape {
            return Err(shape.style_error());
        }
        rows.push(&entry.selector, &entry.record, true, None)?;
    }
    Ok(rows.finish())
}

/// Project a full-recipe `element_overrides` array into style-only declaration overrides.
pub(crate) fn project_style_overrides_from_source(source: &dyn TableLike) -> Result<Option<Value>> {
    let Some(item) = source.get("element_overrides") else {
        return Ok(None);
    };
    let mut layers = std::collections::HashMap::new();
    if let Some(added) = source.get("added_layers") {
        for layer in array_items(added)? {
            let slot = field(layer.as_table_like().expect("added layer"), "slot", None)?;
            let name = layer.get("name").and_then(Item::as_str);
            let addresses = std::iter::once(LayerAddress::AddedSlot(slot))
                .chain(name.map(|n| LayerAddress::AddedName(n.to_owned())));
            for address in addresses {
                if layers.insert(address.clone(), layer).is_some() {
                    return Err(invalid(format!(
                        "element_overrides: ambiguous layer {address:?}"
                    )));
                }
            }
        }
    }
    let mut rows = OverrideRows::default();
    for (i, mut entry) in decode_element_overrides(item, false)?
        .into_iter()
        .enumerate()
    {
        let selector = &mut entry.selector;
        if selector.selection.is_some() || selector.panel.is_some() {
            continue;
        }
        let layer = layers.get(&selector.layer).copied();
        if let Some(name) = layer.and_then(|l| l.get("name")).and_then(Item::as_str) {
            selector.layer = LayerAddress::AddedName(name.to_owned());
        }
        // An override can be the only visual request on a path label or guide.
        // Inspect its declaration, without resolving any geometry.
        if let Some((&first, rest)) = selector.element_path.split_first() {
            let leaf = layer
                .and_then(|l| l.get("elements")?.get(first))
                .and_then(|el| {
                    rest.iter()
                        .try_fold(el, |parent, &i| parent.get("children")?.get(i))
                })
                .ok_or_else(|| {
                    invalid(format!(
                        "element_overrides[{i}]: missing element_path {:?}",
                        selector.element_path
                    ))
                })?;
            match leaf.get("kind").and_then(Item::as_str) {
                Some("bracket") => selector.role = Some(ElementRole::Bracket),
                Some(path_text::KIND) => selector.role = Some(ElementRole::PathText),
                Some("panel_tag") => selector.role = Some(ElementRole::PanelTag),
                Some("guide") => {
                    let guide = leaf
                        .get("guide")
                        .ok_or_else(|| invalid("missing guide declaration"))?;
                    selector.role = Some(if guide.get("scale_bar").is_some() {
                        ElementRole::ScaleBar
                    } else if guide.get("x_band").is_some() || guide.get("y_band").is_some() {
                        ElementRole::ReferenceBand
                    } else {
                        ElementRole::ReferenceLine
                    });
                }
                _ => {}
            }
        }
        rows.push(selector, &entry.record, true, None)?;
    }
    Ok(rows.finish())
}

// ── AxisOptions portable helper (FloatingAxis + `axis_in`) ───────────────────

pub(crate) fn encode_axis_options_portable(
    opts: &AxisOptions,
    mut writer: Writer<'_>,
) -> Result<Value> {
    let mut t = InlineTable::new();
    if let Some(l) = &opts.label {
        t.insert("label", l.try_encode(writer.as_deref_mut())?);
    }
    if opts.patch.window_auto {
        t.insert("window", Value::from("auto"));
    } else if let Some(w) = opts.window {
        t.insert("window", pair_f64_encode(w));
    } else if let Some(tw) = &opts.temporal_window {
        let mut arr = Array::new();
        let (a, b) = match tw {
            crate::coordinates::time::TemporalWindow::Date(lo, hi) => (
                crate::coordinates::AxisValue::Date(*lo),
                crate::coordinates::AxisValue::Date(*hi),
            ),
            crate::coordinates::time::TemporalWindow::Instant(lo, hi) => (
                crate::coordinates::AxisValue::Instant(lo.clone()),
                crate::coordinates::AxisValue::Instant(hi.clone()),
            ),
            crate::coordinates::time::TemporalWindow::Duration(lo, hi) => (
                crate::coordinates::AxisValue::Duration(*lo),
                crate::coordinates::AxisValue::Duration(*hi),
            ),
        };
        arr.push(super::encode_axis_value(&a)?);
        arr.push(super::encode_axis_value(&b)?);
        t.insert("window", Value::from(arr));
    }
    if opts.patch.scale || opts.scale != AxisScale::Linear {
        t.insert("scale", opts.scale.recipe_value()?);
    }
    if opts.patch.reversed || opts.reversed {
        t.insert("reversed", Value::from(opts.reversed));
    }
    if opts.patch.breaks || !opts.breaks.is_empty() {
        let mut arr = Array::new();
        for b in &opts.breaks {
            arr.push(pair_f64_encode((b.lower(), b.upper())));
        }
        t.insert("breaks", Value::from(arr));
    }
    if opts.patch.exact_ticks_clear {
        t.insert("exact_ticks", Value::from(false));
    } else if let Some(ticks) = &opts.exact_ticks {
        t.insert("exact_ticks", AxisOptions::encode_exact_ticks(ticks));
    } else if opts.has_display_ticks() {
        let mut arr = Array::new();
        let mut push = |position: &crate::coordinates::AxisValue, label: &Text| -> Result<()> {
            let mut row = InlineTable::new();
            row.insert("position", super::encode_axis_value(position)?);
            row.insert("label", label.try_encode(writer.as_deref_mut())?);
            arr.push(Value::from(row));
            Ok(())
        };
        for tick in opts.inherited_ticks.iter().flatten() {
            push(&tick.position.into(), &tick.label)?;
        }
        for tick in opts.temporal_exact_ticks.iter().flatten() {
            push(&tick.position, &tick.label)?;
        }
        t.insert("exact_ticks", Value::from(arr));
    }
    if opts.patch.generation || !opts.generation.is_automatic() {
        t.insert("generation", opts.generation.recipe_value()?);
    }
    if opts.patch.time_generation_clear {
        t.insert("time_generation", Value::from(false));
    } else if let Some(tg) = &opts.time_generation {
        t.insert("time_generation", tg.recipe_value()?);
    }
    if opts.patch.format_clear {
        t.insert("format", Value::from(false));
    } else if let Some(fmt) = &opts.format {
        t.insert("format", fmt.recipe_value(writer.as_deref_mut())?);
    }
    if opts.patch.minor_ticks || opts.minor_ticks.is_enabled() || opts.minor_ticks.labels_visible()
    {
        t.insert("minor_ticks", opts.minor_ticks.recipe_value());
    }
    if opts.patch.minor_format_clear {
        t.insert("minor_format", Value::from(false));
    } else if let Some(mfmt) = &opts.minor_ticks.format {
        t.insert("minor_format", mfmt.recipe_value(writer)?);
    }
    if opts.patch.visible || !opts.visible {
        t.insert("visible", Value::from(opts.visible));
    }
    if let Some(units) = &opts.units {
        super::measurements::write_references(units, &mut t)?;
        if let Some(unit) = &units.source {
            t.insert("unit", crate::recipe::units::encode_unit(unit)?);
        }
        if let Some(target) = &units.target {
            t.insert("target_unit", crate::recipe::units::encode_target(target)?);
        }
    }
    if opts.patch.unit_clear {
        t.insert("unit", Value::from(false));
    }
    if opts.patch.target_unit_clear {
        t.insert("target_unit", Value::from(false));
    }
    if opts.patch.result_unit_clear {
        t.insert("result_unit", Value::from(false));
    } else if let Some(u) = &opts.result_unit {
        t.insert("result_unit", crate::recipe::units::encode_unit(u)?);
    }
    Ok(Value::from(t))
}

#[expect(
    clippy::too_many_lines,
    reason = "decodes full AxisOptions patch including temporal values, ticks, minor ticks, and explicit clear markers"
)]
pub(crate) fn decode_axis_options_portable(item: &Item) -> Result<AxisOptions> {
    let t = table(
        item,
        &[
            "label",
            "window",
            "scale",
            "reversed",
            "breaks",
            "exact_ticks",
            "generation",
            "time_generation",
            "format",
            "minor_ticks",
            "minor_format",
            "visible",
            "unit",
            "target_unit",
            "equivalency",
            "references",
            "result_unit",
        ],
    )?;
    let mut opts = AxisOptions::default();
    if let Some(l) = t.get("label") {
        opts = opts.label(Text::decode(l, None)?.require_recipe_content("axis title")?);
    }
    if let Some(w) = t.get("window") {
        if w.as_str() == Some("auto") {
            opts = opts.window_auto();
        } else if let Some(arr) = w.as_array() {
            if arr.len() != 2 {
                return Err(invalid("window requires a 2-element array or \"auto\""));
            }
            let a = super::decode_axis_value(&Item::Value(arr.get(0).expect("0").clone()))?;
            let b = super::decode_axis_value(&Item::Value(arr.get(1).expect("1").clone()))?;
            match (a, b) {
                (
                    crate::coordinates::AxisValue::Numeric(lo),
                    crate::coordinates::AxisValue::Numeric(hi),
                ) => {
                    if t.get("references")
                        .is_some_and(|r| r.get("lower").is_some() || r.get("upper").is_some())
                    {
                        opts.window = Some((lo, hi));
                    } else {
                        opts = opts.limits(lo, hi)?;
                    }
                }
                (
                    crate::coordinates::AxisValue::Date(lo),
                    crate::coordinates::AxisValue::Date(hi),
                ) => {
                    opts = opts
                        .temporal_limits(crate::coordinates::time::TemporalWindow::Date(lo, hi))?;
                }
                (
                    crate::coordinates::AxisValue::Instant(lo),
                    crate::coordinates::AxisValue::Instant(hi),
                ) => {
                    opts = opts.temporal_limits(
                        crate::coordinates::time::TemporalWindow::Instant(lo, hi),
                    )?;
                }
                (
                    crate::coordinates::AxisValue::Duration(lo),
                    crate::coordinates::AxisValue::Duration(hi),
                ) => {
                    opts = opts.temporal_limits(
                        crate::coordinates::time::TemporalWindow::Duration(lo, hi),
                    )?;
                }
                (lo, hi) => {
                    return Err(invalid(format!(
                        "axis window endpoints must have matching types; got {} and {}",
                        lo.type_name(),
                        hi.type_name()
                    )));
                }
            }
        } else {
            return Err(invalid("window must be [min, max] or \"auto\""));
        }
    }
    if let Some(sc) = t.get("scale") {
        opts = opts.scale(AxisScale::from_recipe_item(sc)?);
    }
    if let Some(r) = t.get("reversed") {
        opts = opts.reversed(bool::decode(r, None)?);
    }
    if let Some(br) = t.get("breaks") {
        let mut vec = Vec::new();
        for b in array_items(br)? {
            let (lo, hi) = pair_f64_decode(b, "break")?;
            vec.push(crate::coordinates::AxisInterval::open(lo, hi)?);
        }
        opts = opts.breaks(vec)?;
    }
    if let Some(et) = t.get("exact_ticks") {
        if et.as_bool() == Some(false) {
            opts = opts.clear_ticks();
        } else {
            let mut decoded = Vec::new();
            for entry in array_items(et)? {
                let row = table(entry, &["position", "label"])?;
                let pos = super::decode_axis_value(
                    row.get("position")
                        .ok_or_else(|| invalid("exact tick missing position"))?,
                )?;
                let label = field::<Text>(row, "label", None)?
                    .require_recipe_content("exact tick label")?;
                decoded.push((pos, label));
            }
            let ticks = crate::coordinates::MajorTicks::exact(decoded);
            ticks.validate_declaration()?;
            opts = ticks.apply_to_options(opts);
        }
    }
    if let Some(gen) = t.get("generation") {
        opts = opts.generation(crate::coordinates::TickGeneration::from_recipe_value(gen)?);
    }
    if let Some(tg) = t.get("time_generation") {
        if tg.as_bool() == Some(false) {
            opts.time_generation = None;
            opts.patch.time_generation_clear = true;
        } else {
            opts = opts.time_generation(crate::coordinates::TimeTicks::from_recipe_value(tg)?);
        }
    }
    if let Some(fmt) = t.get("format") {
        if fmt.as_bool() == Some(false) {
            opts = opts.format(None);
        } else {
            opts = opts.format(Some(NumericFormat::from_recipe_value(fmt)?));
        }
    }
    if let Some(mt) = t.get("minor_ticks") {
        opts = opts.minor_ticks(crate::coordinates::MinorTicks::from_recipe_item(mt)?);
    }
    if let Some(mf) = t.get("minor_format") {
        if mf.as_bool() == Some(false) {
            opts = opts.minor_format(None);
        } else {
            opts = opts.minor_format(Some(NumericFormat::from_recipe_value(mf)?));
        }
    }
    if let Some(v) = t.get("visible") {
        opts = opts.visible(bool::decode(v, None)?);
    }
    if let Some(references) = t.get("references") {
        let mut spec = crate::layout::AuthoredAxisSpec::default();
        opts.apply_to_authored(&mut spec, &mut None, &mut true);
        super::measurements::read_references(references, &spec, opts.units_mut())?;
    }
    let relation = t
        .get("equivalency")
        .map(|v| crate::units::Equivalency::decode(v, None))
        .transpose()?;
    if let Some(u) = t.get("target_unit").filter(|u| u.as_bool() != Some(false)) {
        opts = opts.set_target(crate::recipe::units::decode_target(u)?, relation)?;
    } else if relation.is_some() {
        return Err(invalid("equivalency requires a fixed target_unit"));
    } else if t.contains_key("target_unit") {
        opts = opts.clear_target_unit();
    }
    if let Some(u) = t.get("unit") {
        opts = if u.as_bool() == Some(false) {
            opts.clear_unit()
        } else {
            opts.unit(crate::recipe::units::decode_unit(u)?)?
        };
    }
    opts.validate_units()?;
    if let Some(u) = t.get("result_unit") {
        if u.as_bool() == Some(false) {
            opts = opts.clear_result_unit();
        } else {
            opts = opts.result_unit(crate::recipe::units::decode_unit(u)?)?;
        }
    }
    Ok(opts)
}

// ── Top-level Plot `0.4.0` extensions capture & read ─────────────────────────

pub(crate) fn capture_plot_v04(
    mut writer: Writer<'_>,
    desc: &PlotDescription,
    capture: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let p = &desc.payload;
    if !p.primary_present {
        fields.insert("primary_present", Value::from(false));
    }
    if let Some(vis) = p.primary_visible {
        fields.insert("primary_visible", Value::from(vis));
    }
    if p.drawing_editable {
        fields.insert("drawing_editable", Value::from(true));
    }
    if let Some(input) = &p.path_color {
        capture_path_color(input, capture, path, fields)?;
    }
    if let Some(ch) = &p.point_color {
        fields.insert(
            "point_color",
            capture_color_channel(ch, capture, &format!("{path}.point_color"))?,
        );
    }
    if let Some(decl) = &p.point_size {
        let mut pt = InlineTable::new();
        match decl {
            PointSizeDeclaration::Fixed(r) => {
                pt.insert("fixed", r.encode());
            }
            PointSizeDeclaration::Mapped(vals, sc) => {
                pt.insert(
                    "values",
                    capture.numeric(vals, "point_size", &format!("{path}.point_size.values"))?,
                );
                pt.insert("scale", encode_size_scale(sc)?);
            }
        }
        fields.insert("point_size", Value::from(pt));
    }
    if !p.point_size_legend {
        fields.insert("point_size_legend", Value::from(false));
    }
    if let Some(legend) = &p.point_size_legend_values {
        fields.insert("point_size_legend_values", legend.values.encode());
        if let Some(unit) = &legend.unit {
            fields.insert(
                "point_size_legend_unit",
                crate::recipe::units::encode_unit(unit)?,
            );
            if let Some(eq) = legend.relation {
                fields.insert("point_size_legend_equivalency", eq.encode());
            }
        }
    }
    if p.point_size_label != Text::UNSET {
        fields.insert(
            "point_size_label",
            p.point_size_label.try_encode(writer.as_deref_mut())?,
        );
    }
    if let Some(fmt) = &p.point_size_label_format {
        fields.insert(
            "point_size_label_format",
            fmt.recipe_value(writer.as_deref_mut())
                .map_err(|e| e.with_prefix("point_size_label_format"))?,
        );
    }
    if let Some(decl) = &p.line_width {
        let mut wt = InlineTable::new();
        match decl {
            LineWidthDeclaration::Fixed(w) => {
                wt.insert("fixed", w.encode());
            }
            LineWidthDeclaration::Mapped(vals, sc) => {
                wt.insert(
                    "values",
                    capture.numeric(vals, "line_width", &format!("{path}.line_width.values"))?,
                );
                wt.insert("scale", encode_width_scale(sc)?);
            }
        }
        fields.insert("line_width", Value::from(wt));
    }
    if !p.line_width_legend {
        fields.insert("line_width_legend", Value::from(false));
    }
    if p.line_width_label != Text::UNSET {
        fields.insert(
            "line_width_label",
            p.line_width_label.try_encode(writer.as_deref_mut())?,
        );
    }
    if let Some(fmt) = &p.line_width_label_format {
        fields.insert(
            "line_width_label_format",
            fmt.recipe_value(writer.as_deref_mut())
                .map_err(|e| e.with_prefix("line_width_label_format"))?,
        );
    }
    if !p.added_layers.is_empty() {
        let mut arr = Array::new();
        for (idx, entry) in p.added_layers.iter().enumerate() {
            let layer_path = format!("{path}.added_layers[{idx}]");
            arr.push(
                encode_added_layer(
                    writer.as_deref_mut(),
                    desc,
                    entry,
                    idx,
                    capture,
                    &layer_path,
                )
                .map_err(|e| e.with_prefix(&format!("added_layers[{idx}]")))?,
            );
        }
        fields.insert("added_layers", Value::from(arr));
    }
    let default_order_only_primary =
        p.layer_draw_order.is_empty() || p.layer_draw_order == [LayerSlot::Primary];
    if !default_order_only_primary {
        fields.insert("layer_draw_order", p.layer_draw_order.encode());
    }
    if let Some(sh) = &p.point_shape_override {
        fields.insert("point_shape_override", sh.encode());
    }
    match &p.point_outline_stroke {
        StyleOverride::Inherited => {}
        StyleOverride::Disabled => {
            fields.insert("point_outline_stroke", Value::from(false));
        }
        StyleOverride::Set(s) => {
            fields.insert("point_outline_stroke", s.try_encode(writer.as_deref_mut())?);
        }
    }
    if !p.primary_path_effects.is_empty() {
        fields.insert(
            "primary_path_effects",
            encode_path_effects(&p.primary_path_effects, writer.as_deref_mut())?,
        );
    }
    if !p.scale_color_formats.is_empty() {
        let mut pairs: Vec<(String, Value)> = Vec::new();
        for (sref, fmt) in &p.scale_color_formats {
            let rv = sref.encode();
            let key = rv.to_string();
            let mut it = InlineTable::new();
            it.insert("scale", rv);
            it.insert("format", fmt.recipe_value(writer.as_deref_mut())?);
            pairs.push((key, Value::from(it)));
        }
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let mut arr = Array::new();
        for (_, v) in pairs {
            arr.push(v);
        }
        fields.insert("scale_color_formats", Value::from(arr));
    }
    if !p.coordinate_grids.is_empty() {
        let mut arr = Array::new();
        for g in &p.coordinate_grids {
            let mut gt = InlineTable::new();
            gt.insert("coordinates", g.coordinates.recipe_value()?);
            if let Some(n) = &g.name {
                gt.insert("name", Value::from(n.as_str()));
            }
            gt.insert(
                "frame",
                Value::from(match g.frame {
                    CoordinateFrame::Panel => "panel",
                    CoordinateFrame::Domain => "domain",
                }),
            );
            gt.insert("u_count", g.u_count.encode());
            gt.insert("v_count", g.v_count.encode());
            if let Some(c) = g.color {
                gt.insert("color", c.encode());
            }
            if let Some(w) = g.width {
                gt.insert("width", f64::from(w).encode());
            }
            if !g.visible {
                gt.insert("visible", Value::from(false));
            }
            arr.push(Value::from(gt));
        }
        fields.insert("coordinate_grids", Value::from(arr));
    }
    if !p.floating_axes.is_empty() {
        let mut arr = Array::new();
        for fa in &p.floating_axes {
            let mut ft = InlineTable::new();
            ft.insert("fixed", fa.fixed.encode());
            ft.insert("at", fa.at.encode());
            if let Some(n) = &fa.name {
                ft.insert("name", Value::from(n.as_str()));
            }
            if let Some(g) = &fa.grid {
                ft.insert("grid", Value::from(g.as_str()));
            }
            if let Some(ext) = fa.extent {
                ft.insert("extent", pair_f64_encode(ext));
            }
            if fa.tick_side < 0 {
                ft.insert("tick_side", Value::from("negative"));
            }
            if fa.label_side < 0 {
                ft.insert("label_side", Value::from("negative"));
            }
            ft.insert(
                "options",
                encode_axis_options_portable(&fa.options, writer.as_deref_mut())?,
            );
            arr.push(Value::from(ft));
        }
        fields.insert("floating_axes", Value::from(arr));
    }
    if !p.local_axis_overrides.is_empty() {
        fields.insert(
            "local_axis_overrides",
            encode_local_axis_overrides(&p.local_axis_overrides, writer.as_deref_mut())?,
        );
    }
    if !p.scale_targets.is_empty() {
        let entries: Array = p
            .scale_targets
            .iter()
            .map(|(address, target)| {
                let mut entry = InlineTable::new();
                entry.insert("scale", address.encode());
                entry.insert(
                    "target",
                    crate::recipe::units::encode_target(&target.policy)?,
                );
                if let Some(eq) = target.relation {
                    entry.insert("equivalency", eq.encode());
                }
                Ok(Value::from(entry))
            })
            .collect::<Result<_>>()?;
        fields.insert("scale_targets", entries.into());
    }
    if !p.scale_groups.is_empty() {
        fields.insert("scale_groups", encode_scale_groups(&p.scale_groups));
    }
    if let Some(ov) = capture_element_overrides(desc, writer, false)? {
        fields.insert("element_overrides", ov);
    }
    Ok(())
}

pub(crate) type ApplyV04 = Box<dyn FnOnce(&mut PlotDescription, &mut Resolver<'_>) -> Result<()>>;

enum PendingPointSize<R> {
    Fixed(f64),
    Mapped(R, crate::scales::SizeScale),
}

enum PendingLineWidth<R> {
    Fixed(f64),
    Mapped(R, crate::scales::WidthScale),
}

// Only a policy on the complete column describes the binding. A local
// facet, or a target chosen later by Full sharing, cannot label all its rows.
fn scale_binding_role(owner: &str, scale: &ScaleRef) -> Option<String> {
    if !scale.panel().is_root() {
        return None;
    }
    let channel = match scale.channel() {
        ScaleChannel::PointColor => "point_color",
        ScaleChannel::FillColor => return Some(format!("{owner}.input.grid.fill")),
        ScaleChannel::PointSize => "point_size",
        ScaleChannel::LineWidth => "line_width",
        ScaleChannel::PointAlpha | ScaleChannel::LineAlpha | ScaleChannel::FillAlpha => {
            scale.channel().as_str()
        }
        _ => return None,
    };
    Some(match scale.component_index() {
        Some(i) => format!("{owner}.{channel}.values.c{i}"),
        None => format!("{owner}.{channel}.values"),
    })
}

pub(crate) fn read_plot_v04(
    fields: &dyn TableLike,
    path: &str,
    domain: &str,
    rectangular: bool,
    fallback: Option<&str>,
    root_fallback: Option<&str>,
    requirements: &mut Inputs,
) -> Result<ApplyV04> {
    let primary_visible: Option<bool> = fields
        .get("primary_visible")
        .map(|it| bool::decode(it, None))
        .transpose()?;
    let path_color = fields
        .get("line_color")
        .map(|item| {
            let t = table(item, &["vertices", "segments"])?;
            let (key, value, scope) = match (t.get("vertices"), t.get("segments")) {
                (Some(value), None) => ("vertices", value, domain.to_owned()),
                (None, Some(value)) => ("segments", value, format!("{path}.line_color.segments")),
                _ => {
                    return Err(invalid(
                        "line_color requires exactly one of vertices or segments",
                    ))
                }
            };
            let channel = read_color_channel(
                value,
                &format!("{path}.line_color.{key}"),
                path,
                &scope,
                rectangular && key == "vertices",
                fallback,
                &mut requirements.bindings,
            )?;
            Ok((key, channel))
        })
        .transpose()?;
    let point_color = fields
        .get("point_color")
        .map(|it| {
            read_color_channel(
                it,
                &format!("{path}.point_color"),
                path,
                domain,
                rectangular,
                fallback,
                &mut requirements.bindings,
            )
        })
        .transpose()?;
    let point_size = fields
        .get("point_size")
        .map(|it| {
            if it.as_table_like().is_some_and(|t| t.contains_key("fixed")) {
                let ft = table(it, &["fixed"])?;
                let r = num(
                    ft.get("fixed")
                        .ok_or_else(|| invalid("point_size missing fixed"))?,
                    "point_size.fixed",
                )?;
                if !r.is_finite() || r < 0.0 {
                    return Err(invalid("point_size.fixed must be finite and non-negative"));
                }
                return Ok::<_, Error>(PendingPointSize::Fixed(r));
            }
            let g = Group::new(
                it,
                &["values", "scale", "binding"],
                &format!("{path}.point_size"),
                domain,
                fallback,
                &mut requirements.bindings,
            )?;
            let mut g = if rectangular { g.rectangular(path) } else { g };
            let req = g.required("values", BindingValueType::Numeric)?;
            let sc = g
                .fields
                .get("scale")
                .map(decode_size_scale)
                .transpose()?
                .unwrap_or_default();
            Ok::<_, Error>(PendingPointSize::Mapped(req, sc))
        })
        .transpose()?;
    let point_size_legend = field(fields, "point_size_legend", Some(true))?;
    let point_size_legend_values = match fields.get("point_size_legend_values") {
        Some(item) => {
            if !matches!(point_size, Some(PendingPointSize::Mapped(_, _))) {
                return Err(invalid(
                    "point_size_legend_values requires a mapped point_size scale",
                ));
            }
            let values = Vec::<f64>::decode(item, None)
                .map_err(|e| e.with_prefix("point_size_legend_values"))?;
            if values.is_empty() {
                return Err(invalid("point_size_legend_values must not be empty"));
            }
            if values.iter().any(|v| !v.is_finite()) {
                return Err(invalid("point_size_legend_values must be finite"));
            }
            let values = values
                .into_iter()
                .map(|v| if v == 0.0 { 0.0 } else { v })
                .collect();
            let unit = fields
                .get("point_size_legend_unit")
                .map(crate::recipe::units::decode_unit)
                .transpose()
                .map_err(|e| e.with_prefix("point_size_legend_unit"))?;
            let relation = match fields.get("point_size_legend_equivalency") {
                Some(eq_item) => {
                    if unit.is_none() {
                        return Err(invalid(
                            "point_size_legend_equivalency requires point_size_legend_unit",
                        ));
                    }
                    Some(
                        crate::units::Equivalency::decode(eq_item, None)
                            .map_err(|e| e.with_prefix("point_size_legend_equivalency"))?,
                    )
                }
                None => None,
            };
            Some(crate::builder::description::PointSizeLegendValues {
                values,
                unit,
                relation,
            })
        }
        None => {
            if fields.contains_key("point_size_legend_unit") {
                return Err(invalid(
                    "point_size_legend_unit requires point_size_legend_values",
                ));
            }
            if fields.contains_key("point_size_legend_equivalency") {
                return Err(invalid(
                    "point_size_legend_equivalency requires point_size_legend_values",
                ));
            }
            None
        }
    };
    let point_size_label = field(fields, "point_size_label", Some(Text::UNSET))?;
    let point_size_label_format = fields
        .get("point_size_label_format")
        .map(|it| NumericFormat::from_recipe_value(it).map(Arc::new))
        .transpose()?;
    let line_width = fields
        .get("line_width")
        .map(|it| {
            if it.as_table_like().is_some_and(|t| t.contains_key("fixed")) {
                let ft = table(it, &["fixed"])?;
                let w = num(
                    ft.get("fixed")
                        .ok_or_else(|| invalid("line_width missing fixed"))?,
                    "line_width.fixed",
                )?;
                if !w.is_finite() || w < 0.0 {
                    return Err(invalid("line_width.fixed must be finite and non-negative"));
                }
                return Ok::<_, Error>(PendingLineWidth::Fixed(w));
            }
            let g = Group::new(
                it,
                &["values", "scale", "binding"],
                &format!("{path}.line_width"),
                domain,
                fallback,
                &mut requirements.bindings,
            )?;
            let mut g = if rectangular { g.rectangular(path) } else { g };
            let req = g.required("values", BindingValueType::Numeric)?;
            let sc = g
                .fields
                .get("scale")
                .map(decode_width_scale)
                .transpose()?
                .unwrap_or_default();
            Ok::<_, Error>(PendingLineWidth::Mapped(req, sc))
        })
        .transpose()?;
    let line_width_legend = field(fields, "line_width_legend", Some(true))?;
    let line_width_label = field(fields, "line_width_label", Some(Text::UNSET))?;
    let line_width_label_format = fields
        .get("line_width_label_format")
        .map(|it| NumericFormat::from_recipe_value(it).map(Arc::new))
        .transpose()?;
    let mut layer_paths = std::collections::HashMap::new();
    let mut links = path_text::Links::default();
    let added_layers = fields
        .get("added_layers")
        .map(|it| {
            array_items(it)?
                .enumerate()
                .map(|(idx, item)| {
                    let layer_path = format!("{path}.added_layers[{idx}]");
                    if let Some(slot) = item.get("slot") {
                        layer_paths.insert(usize::decode(slot, None)?, layer_path.clone());
                    }
                    decode_added_layer(
                        &mut links,
                        item,
                        LayerSite::Attached,
                        &layer_path,
                        root_fallback,
                        requirements,
                    )
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let layer_draw_order: Option<Vec<LayerSlot>> = fields
        .get("layer_draw_order")
        .map(|it| Vec::<LayerSlot>::decode(it, None))
        .transpose()?;
    let point_shape_override = fields
        .get("point_shape_override")
        .map(|it| paths::shape(it, &format!("{path}.point_shape_override"), requirements))
        .transpose()?;
    let point_outline_stroke = match fields.get("point_outline_stroke") {
        None => StyleOverride::Inherited,
        Some(v) if v.as_bool() == Some(false) => StyleOverride::Disabled,
        Some(v) => StyleOverride::Set(decode_stroke(v)?),
    };
    let primary_path_effects = fields
        .get("primary_path_effects")
        .map(decode_path_effects)
        .transpose()?
        .unwrap_or_default();
    let scale_color_formats = fields
        .get("scale_color_formats")
        .map(|it| {
            array_items(it)?
                .map(|row| {
                    let rt = table(row, &["scale", "format"])?;
                    let sref: ScaleRef = field(rt, "scale", None)?;
                    let fmt = Arc::new(NumericFormat::from_recipe_value(
                        rt.get("format")
                            .ok_or_else(|| invalid("scale_color_formats missing format"))?,
                    )?);
                    Ok((sref, fmt))
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let coordinate_grids = fields
        .get("coordinate_grids")
        .map(|it| {
            array_items(it)?
                .map(|row| {
                    let gt = table(
                        row,
                        &[
                            "coordinates",
                            "name",
                            "frame",
                            "u_count",
                            "v_count",
                            "color",
                            "width",
                            "visible",
                        ],
                    )?;
                    let coordinates = Coordinates::from_recipe_item(
                        gt.get("coordinates")
                            .ok_or_else(|| invalid("coordinate_grid missing coordinates"))?,
                    )?;
                    let mut grid = CoordinateGrid::new(coordinates);
                    if let Some(n) = gt.get("name") {
                        grid.name = Some(String::decode(n, None)?);
                    }
                    if let Some(f_item) = gt.get("frame") {
                        let f = String::decode(f_item, None)?;
                        grid.frame = match f.as_str() {
                            "panel" => CoordinateFrame::Panel,
                            "domain" => CoordinateFrame::Domain,
                            other => return Err(invalid(format!("unknown grid frame {other:?}"))),
                        };
                    }
                    if let Some(u) = gt.get("u_count") {
                        grid.u_count = usize::decode(u, None)?;
                    }
                    if let Some(v) = gt.get("v_count") {
                        grid.v_count = usize::decode(v, None)?;
                    }
                    if let Some(c) = gt.get("color") {
                        grid.color = Some(Color::decode(c, None)?);
                    }
                    if let Some(w) = gt.get("width") {
                        #[expect(clippy::cast_possible_truncation, reason = "CSS px grid width")]
                        let wf = num(w, "width")? as f32;
                        grid = grid.width(wf)?;
                    }
                    if let Some(vis) = gt.get("visible") {
                        grid.visible = bool::decode(vis, None)?;
                    }
                    Ok(grid)
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let floating_axes = read_floating_axes(fields)?;
    let local_axis_overrides = read_local_axis_overrides(fields)?;
    let mut targets = Vec::new();
    if let Some(item) = fields.get("scale_targets") {
        for entry in array_items(item)? {
            let fields = table(entry, &["scale", "target", "equivalency"])?;
            targets.push((
                field::<ScaleRef>(fields, "scale", None)?,
                fields
                    .get("equivalency")
                    .map(|v| crate::units::Equivalency::decode(v, None))
                    .transpose()?,
                crate::recipe::units::decode_target(
                    fields
                        .get("target")
                        .ok_or_else(|| invalid("scale target is missing"))?,
                )?,
            ));
        }
    }
    for (scale, relation, target) in &targets {
        let owner = match scale.slot() {
            LayerSlot::Primary => path,
            LayerSlot::Added(slot) => match layer_paths.get(&slot) {
                Some(layer) => layer.as_str(),
                None => continue,
            },
        };
        if let Some(role) = scale_binding_role(owner, scale) {
            let samples = (scale.channel() == ScaleChannel::PointColor
                && scale.component_index().is_none())
            .then(|| format!("{owner}.input.samples.color"));
            if let Some(req) = requirements
                .bindings
                .iter_mut()
                .find(|r| r.role() == role || Some(r.role()) == samples.as_deref())
            {
                req.set_scale_target(target, *relation);
            }
        }
    }
    let scale_groups = fields
        .get("scale_groups")
        .map(decode_scale_groups)
        .transpose()?
        .unwrap_or_default();
    let overrides = fields
        .get("element_overrides")
        .map(|it| read_overrides(it, false, path, requirements))
        .transpose()?
        .unwrap_or_default();

    Ok(Box::new(move |desc, resolver| {
        let pc = point_color.map(|b| b(resolver)).transpose()?;
        let path_color = path_color
            .map(|(key, build)| {
                build(resolver).map(|c| {
                    if key == "vertices" {
                        ColorChannel::vertices(c)
                    } else {
                        ColorChannel::segments(c)
                    }
                })
            })
            .transpose()?;
        let ps = point_size
            .map(|pending| match pending {
                PendingPointSize::Fixed(r) => Ok::<_, Error>(PointSizeDeclaration::Fixed(r)),
                PendingPointSize::Mapped(req, sc) => {
                    Ok(PointSizeDeclaration::Mapped(req.numeric(resolver)?, sc))
                }
            })
            .transpose()?;
        let lw = line_width
            .map(|pending| match pending {
                PendingLineWidth::Fixed(w) => Ok::<_, Error>(LineWidthDeclaration::Fixed(w)),
                PendingLineWidth::Mapped(req, sc) => {
                    Ok(LineWidthDeclaration::Mapped(req.numeric(resolver)?, sc))
                }
            })
            .transpose()?;
        let built_added_layers: Vec<AddedLayerEntry> = added_layers
            .into_iter()
            .map(|pending| pending.build(resolver))
            .collect::<Result<Vec<_>>>()?;
        restore_point_slots(desc, &built_added_layers, layer_draw_order.as_deref())?;
        {
            let p = desc.payload_mut();
            p.primary_visible = primary_visible;
            let mut max_slot = p.next_added_slot;
            for ae in built_added_layers {
                max_slot = max_slot.max(
                    ae.slot
                        .checked_add(1)
                        .ok_or_else(|| invalid("added layer slot overflow"))?,
                );
                if !p.layer_draw_order.contains(&LayerSlot::Added(ae.slot)) {
                    p.layer_draw_order.push(LayerSlot::Added(ae.slot));
                }
                p.added_layers.push(ae);
            }
            p.next_added_slot = max_slot;
            p.point_color = pc;
            p.path_color = path_color;
            p.point_size = ps;
            p.point_size_legend = point_size_legend;
            p.point_size_legend_values = point_size_legend_values;
            p.point_size_label = point_size_label;
            p.point_size_label_format = point_size_label_format;
            p.line_width = lw;
            p.line_width_legend = line_width_legend;
            p.line_width_label = line_width_label;
            p.line_width_label_format = line_width_label_format;
            p.point_shape_override = point_shape_override
                .map(|shape| shape.build(resolver))
                .transpose()?;
            match &point_outline_stroke {
                StyleOverride::Disabled => {
                    p.point_outline_visible = false;
                    p.point_outline_stroke = StyleOverride::Disabled;
                }
                StyleOverride::Set(_) => {
                    p.point_outline_visible = true;
                    p.point_outline_stroke = point_outline_stroke;
                }
                StyleOverride::Inherited => {
                    p.point_outline_stroke = if p.point_outline_visible {
                        StyleOverride::Inherited
                    } else {
                        StyleOverride::Disabled
                    };
                }
            }
            p.primary_path_effects = primary_path_effects;
            for (sr, fmt) in scale_color_formats {
                p.scale_color_formats.insert(sr, fmt);
            }
            {
                let mut seen_grids = std::collections::HashSet::new();
                for g in &coordinate_grids {
                    if let Some(name) = &g.name {
                        if !seen_grids.insert(name.as_str()) {
                            return Err(invalid(format!(
                                "duplicate coordinate grid name {name:?}"
                            )));
                        }
                    }
                }
                let mut seen_float = std::collections::HashSet::new();
                for fa in &floating_axes {
                    if let Some(name) = &fa.name {
                        if !seen_float.insert(name.as_str()) {
                            return Err(invalid(format!("duplicate floating axis name {name:?}")));
                        }
                    }
                    if let Some(grid_name) = &fa.grid {
                        if !coordinate_grids
                            .iter()
                            .any(|g| g.name.as_deref() == Some(grid_name.as_str()))
                        {
                            return Err(invalid(format!(
                                "floating axis references unknown coordinate grid {grid_name:?}"
                            )));
                        }
                    }
                }
            }
            p.coordinate_grids = coordinate_grids;
            p.floating_axes = floating_axes;
            p.scale_groups = scale_groups;
        }
        for (target, axis, mut opts) in local_axis_overrides {
            crate::builder::validate_axis_in_entry(desc, &target, &axis, &opts)?;
            desc.capture_local_units(&target, &axis, &mut opts)?;
            desc.payload_mut()
                .local_axis_overrides
                .push((target, axis, opts));
        }
        for side in 0..2 {
            desc.capture_secondary_references(side)?;
        }
        desc.capture_secondary_coordinates();
        validate_rebuilt_added_layers(desc)?;
        if let Some(order) = layer_draw_order {
            super::mounted::install_order(desc, order)?;
        }
        path_text::install(desc, links)?;
        let mut seen = std::collections::HashSet::new();
        for (address, relation, target) in targets {
            if !seen.insert(desc.normalize_color_scale_ref(&address)) {
                return Err(invalid(format!("duplicate target for {address:?}")));
            }
            desc.edit_scale_relation(&address, Some(target), relation)?;
        }
        desc.capture_color_reference();
        desc.capture_size_reference();
        desc.capture_width_reference();
        crate::scales::resolve::refresh_plot_scale_groups(desc)?;
        resolve_element_overrides(desc, overrides, resolver)
    }))
}

pub(crate) fn resolve_element_overrides(
    desc: &mut PlotDescription,
    mut overrides: Vec<PortableOverrideEntry>,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    resolve_paths(&mut overrides, resolver)?;
    apply_element_overrides(desc, overrides)
}

// Route mounted edits through the native occurrence, including delegation
// from a layer to its unique child and the projection's original row IDs.
pub(super) fn resolve_mount_edits(
    host: &mut PlotDescription,
    path: &PanelPath,
    entries: Vec<PortableOverrideEntry>,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    apply_mount_edits(host, path, entries, resolver, |_, _| Ok(()))
}

impl PortableSelector {
    fn from_key(desc: &PlotDescription, key: &OverrideKey, style_only: bool) -> Option<Self> {
        let (layer, role, side, axis, element_path) =
            instance_to_portable_target(desc, &key.instance, style_only)?;
        Some(Self {
            layer,
            role,
            side,
            axis,
            element_path,
            panel: key.occurrence.clone(),
            selection: key.selection.clone(),
        })
    }
}

fn mounted_descendant(
    mut target: ElementRef,
    selector: &PortableSelector,
    elements: impl Fn(ElementQuery) -> Result<Vec<ElementRef>>,
) -> Result<ElementRef> {
    if let Some(role) = selector.role {
        let mut query = ElementQuery::children(&target).role(role);
        if let Some(side) = selector.side {
            query = query.side(side);
        }
        if let Some(axis) = selector.axis.clone() {
            query = query.axis(axis);
        }
        target = crate::builder::data_access::unique_element(elements(query)?)?;
    } else if selector.side.is_some() {
        return Err(invalid("mounted edit side requires a role"));
    } else if selector.axis.is_some() {
        return Err(invalid("mounted edit axis requires a role"));
    }
    for &index in &selector.element_path {
        target = elements(ElementQuery::children(&target))?
            .into_iter()
            .nth(index)
            .ok_or_else(|| invalid("unknown mounted element path"))?;
    }
    Ok(selector.select_member(target))
}

pub(crate) fn apply_mount_edits(
    host: &mut PlotDescription,
    path: &PanelPath,
    mut entries: Vec<PortableOverrideEntry>,
    resolver: &mut Resolver<'_>,
    mut record: impl FnMut(&PlotDescription, MountEdit<'_>) -> Result<()>,
) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    resolve_paths(&mut entries, resolver)?;
    let mut plot = crate::Plot::<crate::kind::Any>::from_recipe_description(host.clone());
    let mut seen = std::collections::HashSet::new();
    // Whole-declaration channels can change the row domain. Resolve each
    // member against the finished declarations, retaining its input index.
    let (declarations, members): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .enumerate()
        .partition(|(_, entry)| entry.selector.selection.is_none());
    for (index, mut entry) in declarations.into_iter().chain(members) {
        let label = entry.channels.first().map_or_else(
            || format!("element_overrides[{index}]"),
            |(row, _)| format!("channels[{row}]"),
        );
        let guard = if path
            .steps()
            .iter()
            .any(|step| matches!(step, crate::layout::PanelStep::Inset(_)))
            && !entry.selector.element_path.is_empty()
        {
            entry.selector.role.take()
        } else {
            None
        };
        let target = mounted_target(path, &entry.selector, |q| plot.elements(q))
            .map_err(|e| e.with_prefix(&label))?;
        if guard.is_some_and(|role| role != target.role()) {
            return Err(invalid(format!(
                "{label}: incompatible authored inset element role"
            )));
        }
        let mut channel_rows = Vec::new();
        for (row, build) in std::mem::take(&mut entry.channels) {
            let edit = build(resolver).map_err(|e| e.with_prefix(&format!("channels[{row}]")))?;
            channel_rows.push((edit.field, row));
            entry.record.apply(&edit);
        }
        let edits = crate::data::source::collect_source(entry.mounted_edits())?;
        let change = MountEdit::Properties(std::slice::from_ref(&target), &edits);
        let child = plot
            .description
            .inset_child_mut(path, change)
            .map_err(|e| e.with_prefix(&label))?;
        for edit in &edits {
            let id = ops::declaration_edit_instance(child, &target, edit.field);
            if !seen.insert((id, target.selection().cloned(), edit.field)) {
                let source = channel_rows
                    .iter()
                    .find(|(field, _)| *field == edit.field)
                    .map_or_else(
                        || format!("element_overrides[{index}]"),
                        |(_, row)| format!("channels[{row}]"),
                    );
                return Err(invalid(format!(
                    "{source}: duplicate property {}",
                    edit.field.as_str()
                )));
            }
        }
        record(child, change)
            .and_then(|()| ops::restore_properties(child, &target, &edits))
            .map_err(|e| e.with_prefix(&label))?;
    }
    *host = plot.into_description();
    Ok(())
}

fn mounted_target(
    path: &PanelPath,
    sel: &PortableSelector,
    elements: impl Fn(ElementQuery) -> Result<Vec<ElementRef>>,
) -> Result<ElementRef> {
    if sel.panel.is_some() || (sel.role.is_some() && !sel.element_path.is_empty()) {
        return Err(invalid(
            "a mounted edit requires a child-local layer, role or element path",
        ));
    }
    let query = ElementQuery::root().panel(path.clone());
    let root = crate::builder::data_access::unique_element(elements(match &sel.layer {
        LayerAddress::Primary => query.slot(LayerSlot::Primary),
        LayerAddress::AddedSlot(slot) => query.slot(LayerSlot::Added(*slot)),
        LayerAddress::AddedName(name) => query.name(name),
    })?)?;
    mounted_descendant(root, sel, elements)
}

// Preserve the authored role alongside the path. A Full inset edit may be
// projected without any data, including for a producer selected at bind time.
pub(super) fn apply_inset_edits(
    host: &mut PlotDescription,
    path: &PanelPath,
    entries: Vec<PortableOverrideEntry>,
    resolver: Option<&mut Resolver<'_>>,
) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    if let Some(resolver) = resolver {
        return resolve_mount_edits(host, path, entries, resolver);
    }
    let mut plot = crate::Plot::<crate::kind::Any>::from_recipe_description(host.clone());
    for mut entry in entries {
        let sel = &mut entry.selector;
        let guard = if sel.element_path.is_empty() {
            None
        } else {
            sel.role.take()
        };
        let target = mounted_target(path, sel, |q| plot.elements(q))?;
        if guard.is_some_and(|r| r != target.role())
            || (entry.style_only
                && !sel.element_path.is_empty()
                && guarded_style_role(target.role()) != guard)
        {
            return Err(invalid("incompatible authored inset element role"));
        }
        if let Some(style) = &entry.text_appearance {
            let properties = plot.element_properties(&target)?;
            let mut text = properties
                .text()?
                .ok_or_else(|| invalid("missing inset text override"))?;
            style.apply_with_fallback(
                &mut text,
                "properties.text",
                properties.text_layout()?.as_ref(),
            )?;
            entry.record.text = Some(text);
        }
        let edits = crate::data::source::collect_source(entry.mounted_edits())?;
        let change = MountEdit::Properties(std::slice::from_ref(&target), &edits);
        let child = plot.description.inset_child_mut(path, change)?;
        ops::restore_properties(child, &target, &edits)?;
    }
    *host = plot.into_description();
    Ok(())
}

impl PortableOverrideEntry {
    fn mounted_edits(&self) -> impl Iterator<Item = Result<ElementEdit>> + '_ {
        self.set_fields.iter().map(|&field| {
            Ok(record_field_to_edit(&self.record, field)
                .unwrap_or_else(|| ElementEdit::clear(field)))
        })
    }
}

fn resolve_paths(entries: &mut [PortableOverrideEntry], resolver: &mut Resolver<'_>) -> Result<()> {
    for entry in entries {
        std::mem::take(&mut entry.paths).apply(
            resolver,
            &mut entry.record.point_shape,
            &mut entry.record.clip,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::decode_local_record;

    fn decode(properties: &str) -> crate::Result<crate::elements::model::LocalEditRecord> {
        let doc: toml_edit::DocumentMut = format!("properties = {{ {properties} }}")
            .parse()
            .expect("valid TOML properties table");
        decode_local_record(
            doc["properties"].as_table_like().unwrap().iter(),
            false,
            "properties",
            &mut super::Inputs::default(),
            &mut super::paths::Fields::default(),
        )
        .map(|(rec, _, _)| rec)
    }

    #[test]
    fn decode_local_record_matches_element_edit_admission() {
        let rec = decode("bar_width = 1.125, body_width = 1.25").expect("positive widths > 1");
        assert_eq!(rec.bar_width, Some(1.125));
        assert_eq!(rec.body_width, Some(1.25));

        for field in ["bracket_depth_px", "point_layer_radius"] {
            let err = decode(&format!("{field} = 0"))
                .expect_err("zero must be rejected")
                .to_string();
            assert!(err.contains(field), "{err}");
        }
    }
}
