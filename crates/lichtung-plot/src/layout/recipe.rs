//! Portable semantic coordinates and paint-boundary addresses.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    coordinates::{AxisRef, DataCoordinate, DataPosition},
    data::RawKey,
    elements::LayerSlot,
    recipe::codec::{
        array, array_items, choice, field, invalid, table, Codec, Encode, TryEncode, Writer,
    },
    text::TextPosition,
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    paint::{BoundaryRef, PaintBatchRef, PaintRole},
    place::{
        Anchor, AxisPosition, BoxTarget, PlacePoint, PointTarget, ProjectedPosition,
        RectAxisPosition, RectTarget,
    },
    report::{LayoutRole, Rect, RectRef, RefKind},
    FacetCell, FacetKey, FacetMargin, Insets, MarginalRegion, PanelPath, PanelStep,
};

impl Encode for AxisRef {
    fn encode(&self) -> Value {
        match self {
            Self::X => Value::from("x"),
            Self::Y => Value::from("y"),
            Self::Secondary { side, index } => {
                let mut tbl = InlineTable::new();
                tbl.insert("side", Value::from(side.as_str()));
                tbl.insert("index", index.encode());
                Value::from(tbl)
            }
            Self::Floating(name) => {
                let mut tbl = InlineTable::new();
                tbl.insert("floating", Value::from(name.as_str()));
                Value::from(tbl)
            }
        }
    }
}

impl Codec for AxisRef {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::choices(&["x", "y"]),
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["side"],
                "properties": {
                    "side": { "type": "string", "enum": ["bottom", "left", "top", "right"] },
                    "index": ctx.reference::<usize>()
                }
            }),
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["floating"],
                "properties": {
                    "floating": { "type": "string", "minLength": 1 }
                }
            }),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "x" => Ok(Self::X),
                "y" => Ok(Self::Y),
                _ => Err(invalid("expected axis 'x' or 'y'")),
            };
        }
        let tbl = item
            .as_table_like()
            .ok_or_else(|| invalid("expected axis 'x', 'y', { side, index }, or { floating }"))?;
        if tbl.contains_key("floating") {
            let fields = table(item, &["floating"])?;
            let name: String = field(fields, "floating", None)?;
            if name.is_empty() {
                return Err(invalid("floating axis name must be nonempty"));
            }
            return Ok(Self::Floating(name));
        }
        if tbl.contains_key("side") {
            let fields = table(item, &["side", "index"])?;
            let side_str: String = field(fields, "side", None)?;
            let side = match side_str.as_str() {
                "bottom" => crate::coordinates::AxisSide::Bottom,
                "left" => crate::coordinates::AxisSide::Left,
                "top" => crate::coordinates::AxisSide::Top,
                "right" => crate::coordinates::AxisSide::Right,
                other => {
                    return Err(invalid(format!(
                        "unknown secondary axis side {other:?}; expected bottom, left, top, or right"
                    )));
                }
            };
            let index: usize = field(fields, "index", Some(0))?;
            return Ok(Self::Secondary { side, index });
        }
        Err(invalid(
            "expected axis 'x', 'y', { side, index }, or { floating }",
        ))
    }
}
choice!(MarginalRegion {Joint=>"joint",Top=>"top",Right=>"right"});
choice!(LayoutRole {
    AxisPanel=>"axis_panel",AxisSpine=>"axis_spine",
    Viewport=>"viewport",Grid=>"grid",Panel=>"panel",PlotArea=>"plot_area",TextPanel=>"text_panel",
    ImagePanel=>"image_panel",FrozenPanel=>"frozen_panel",ObjectFrame=>"object_frame",ReservedSlot=>"reserved_slot",VacantSlot=>"vacant_slot",
    Title=>"title",Subtitle=>"subtitle",Caption=>"caption",Legend=>"legend",SharedLegend=>"shared_legend",
    ColumnHeader=>"column_header",RowHeader=>"row_header",RowTitle=>"row_title",FacetStrip=>"facet_strip",
    XLabel=>"x_label",YLabel=>"y_label",PanelTag=>"panel_tag",
    ComponentRail=>"component_rail"
});
choice!(PaintRole {
    RootSurface=>"root_surface",PanelSurface=>"panel_surface",Grid=>"grid",Body=>"body",Primary=>"primary",
    Overlay=>"overlay",Annotation=>"annotation",Significance=>"significance",Axes=>"axes",Legend=>"legend",
    Prose=>"prose",TextPanel=>"text_panel",ImagePanel=>"image_panel",FrozenPanel=>"frozen_panel",
    Headers=>"headers",RowTitles=>"row_titles",FacetStrip=>"facet_strip",SharedAxes=>"shared_axes",
    SharedLegend=>"shared_legend",RootProse=>"root_prose"
});

fn record_value(key: &str, value: Value) -> Value {
    let mut fields = InlineTable::new();
    fields.insert(key, value);
    fields.into()
}

fn exact_pair<T: Codec>(item: &Item) -> Result<[T; 2]> {
    Vec::<T>::decode(item, None)?
        .try_into()
        .map_err(|_| invalid("expected exactly two coordinates"))
}

fn portable_key(item: &Item) -> Result<RawKey> {
    let key = RawKey::decode(item, None)?;
    crate::recipe::capture::check_portable_key(&key)?;
    Ok(key)
}

impl Encode for LayerSlot {
    fn encode(&self) -> Value {
        match self {
            Self::Primary => "primary".into(),
            Self::Added(index) => index.encode(),
        }
    }
}

impl Codec for LayerSlot {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([grammar::literal("primary"), ctx.reference::<usize>()])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("primary") {
            Ok(Self::Primary)
        } else {
            usize::decode(item, None).map(Self::Added)
        }
    }
}

// An empty raw-key placeholder can request a data binding, but cannot address a panel.
fn facet_raw_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        ctx.reference::<RawKey>(),
        serde_json::json!({"minProperties": 1}),
    )
}

// A nested dimension is tagged and deliberately cannot contain another nested side.
const FACET_RAW: &[grammar::Field] = &[grammar::custom("key", true, facet_raw_schema)];
const FACET_TOTAL: &[grammar::Field] = &[grammar::custom(
    "total",
    true,
    |_| serde_json::json!({"const": true}),
)];
const FACET_NESTED: &[grammar::Field] = &[grammar::custom("nested", true, |ctx| {
    let mut items = grammar::array(grammar::any_of([
        grammar::record(ctx, FACET_RAW),
        grammar::record(ctx, FACET_TOTAL),
    ]));
    items["minItems"] = 2.into();
    items
})];
const FACET_SINGLE: &[grammar::Field] = &[grammar::mandatory::<FacetKey>("level")];
const FACET_GRID: &[grammar::Field] = &[
    grammar::mandatory::<FacetKey>("row"),
    grammar::mandatory::<FacetKey>("column"),
];

pub(crate) fn raw_facet_order_schema(ctx: &mut Schema) -> serde_json::Value {
    let raw = grammar::any_of([facet_raw_schema(ctx), grammar::record(ctx, FACET_RAW)]);
    grammar::with(grammar::array(raw), serde_json::json!({"minItems":1}))
}

pub(crate) fn facet_order_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::array(ctx.reference::<FacetKey>()),
        serde_json::json!({"minItems":1}),
    )
}

impl Encode for FacetKey {
    fn encode(&self) -> Value {
        encode_side(self)
    }
}

impl Codec for FacetKey {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            facet_raw_schema(ctx),
            grammar::record(ctx, FACET_RAW),
            grammar::record(ctx, FACET_TOTAL),
            grammar::record(ctx, FACET_NESTED),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        facet_side(item)
    }
}

fn facet_dimension(item: &Item) -> Result<FacetKey> {
    if let Some(key) = item.get("key") {
        grammar::record_fields(item, FACET_RAW)?;
        return portable_key(key).map(FacetKey::raw);
    }
    let fields = grammar::record_fields(item, FACET_TOTAL)?;
    if !field::<bool>(fields, "total", None)? {
        return Err(invalid("facet total must be true"));
    }
    Ok(FacetMargin::total())
}

fn facet_side(item: &Item) -> Result<FacetKey> {
    if let Some(nested) = item.get("nested") {
        grammar::record_fields(item, FACET_NESTED)?;
        return FacetKey::try_nested(array_items(nested)?.map(facet_dimension));
    }
    if item.get("key").is_some() || item.get("total").is_some() {
        return facet_dimension(item);
    }
    portable_key(item).map(FacetKey::raw)
}

fn encode_dimension(level: &FacetKey) -> Value {
    match level.get_raw() {
        Some(key) => record_value("key", key.encode()),
        None => record_value("total", true.encode()),
    }
}

fn encode_side(level: &FacetKey) -> Value {
    if let Some(levels) = level.get_nested() {
        return record_value(
            "nested",
            Value::Array(levels.iter().map(encode_dimension).collect()),
        );
    }
    if let Some(raw) = level.get_raw() {
        let value = raw.encode();
        return if value.is_array() || value.is_inline_table() {
            record_value("key", value)
        } else {
            value
        };
    }
    encode_dimension(level)
}

impl FacetCell {
    pub(crate) fn check_portable(&self) -> Result<()> {
        self.raw_keys()
            .try_for_each(crate::recipe::capture::check_portable_key)
    }

    pub(crate) fn portable_value(&self) -> Result<Value> {
        self.check_portable()?;
        Ok(self.encode())
    }
}

impl Encode for FacetCell {
    fn encode(&self) -> Value {
        if let Some((row, column)) = self.grid_levels() {
            let mut fields = InlineTable::new();
            fields.insert("row", encode_side(row));
            fields.insert("column", encode_side(column));
            return fields.into();
        }
        let level = encode_side(self.single_level().expect("single facet"));
        if level.is_inline_table() {
            record_value("level", level)
        } else {
            level
        }
    }
}

impl Codec for FacetCell {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            facet_raw_schema(ctx),
            grammar::record(ctx, FACET_SINGLE),
            grammar::record(ctx, FACET_GRID),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(level) = item.get("level") {
            grammar::record_fields(item, FACET_SINGLE)?;
            return facet_side(level).map(Self::single);
        }
        if item.get("row").is_some() || item.get("column").is_some() {
            let fields = grammar::record_fields(item, FACET_GRID)?;
            let side = |name| {
                facet_side(
                    fields
                        .get(name)
                        .ok_or_else(|| invalid(format!("missing facet {name}")))?,
                )
            };
            return Ok(Self::grid(side("row")?, side("column")?));
        }
        // Legacy paths and significance may carry a bare tuple. It is one raw key.
        portable_key(item).map(Self::single)
    }
}

const PATH_MATRIX_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("x"),
    grammar::mandatory::<RawKey>("y"),
];

const PATH_SEGMENTS: &[grammar::Field] = &[
    grammar::custom("panel", false, |ctx| {
        grammar::any_of([
            ctx.reference::<String>(),
            grammar::pair(ctx.reference::<usize>()),
        ])
    }),
    grammar::optional::<usize>("free_panel"),
    grammar::optional::<FacetCell>("facet"),
    grammar::custom("matrix", false, |ctx| {
        grammar::record(ctx, PATH_MATRIX_FIELDS)
    }),
    grammar::optional::<MarginalRegion>("marginal"),
    grammar::optional::<usize>("inset"),
];

impl Encode for super::LayoutRect {
    fn encode(&self) -> Value {
        record_value(
            if self.is_fraction() { "fraction" } else { "px" },
            array(&[self.left(), self.top(), self.width(), self.height()]),
        )
    }
}

impl Codec for super::LayoutRect {
    fn schema(_: &mut Schema) -> serde_json::Value {
        let shape = |unit, fraction| {
            let mut offset = serde_json::json!({"type":"number","minimum":0});
            let mut extent = serde_json::json!({"type":"number","exclusiveMinimum":0});
            if fraction {
                offset["exclusiveMaximum"] = 1.into();
                extent["maximum"] = 1.into();
            }
            grammar::object(
                [(
                    unit,
                    serde_json::json!({"type":"array","minItems":4,"maxItems":4,
                    "prefixItems":[offset,offset,extent,extent]}),
                )],
                &[unit],
            )
        };
        grammar::one_of([shape("fraction", true), shape("px", false)])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["fraction", "px"])?;
        let (unit, build) = match (fields.get("fraction"), fields.get("px")) {
            (Some(_), None) => ("fraction", Self::fraction as fn(_, _, _, _) -> _),
            (None, Some(_)) => ("px", Self::pixels as fn(_, _, _, _) -> _),
            _ => return Err(invalid("rect requires exactly one of fraction or px")),
        };
        let values = field::<Vec<f64>>(fields, unit, None)?;
        let &[left, top, width, height] = values.as_slice() else {
            return Err(invalid("rect requires [left, top, width, height]"));
        };
        build(left, top, width, height)
    }
}

impl Encode for PanelPath {
    fn encode(&self) -> Value {
        if let [PanelStep::Named(name)] = self.steps() {
            return name.encode();
        }
        if let [PanelStep::Cell(row, column)] = self.steps() {
            return array(&[*row, *column]);
        }
        let values: toml_edit::Array = self
            .steps()
            .iter()
            .map(|step| match step {
                PanelStep::Named(name) => record_value("panel", name.encode()),
                PanelStep::Cell(row, column) => record_value("panel", array(&[*row, *column])),
                PanelStep::Free(id) => record_value("free_panel", id.encode()),
                PanelStep::Facet(cell) => record_value("facet", cell.encode()),
                PanelStep::Matrix(x, y) => {
                    let mut fields = InlineTable::new();
                    fields.insert("x", x.encode());
                    fields.insert("y", y.encode());
                    record_value("matrix", fields.into())
                }
                PanelStep::Marginal(region) => record_value("marginal", region.encode()),
                PanelStep::FloatingComponent(index) => {
                    record_value("floating_component", index.encode())
                }
                PanelStep::ComponentRail(index) => record_value("component_rail", index.encode()),
                PanelStep::Inset(index) => record_value("inset", index.encode()),
            })
            .collect();
        values.into()
    }
}

impl Codec for PanelPath {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let segments = grammar::with(
            grammar::record(ctx, PATH_SEGMENTS),
            grammar::exclusive(&[
                "panel",
                "free_panel",
                "facet",
                "matrix",
                "marginal",
                "inset",
            ]),
        );
        grammar::any_of([
            ctx.reference::<String>(),
            grammar::pair(grammar::with(
                ctx.reference::<usize>(),
                grammar::primitive("integer"),
            )),
            grammar::array(segments),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return Ok(Self::root().panel_named(name));
        }
        if item
            .as_array()
            .is_some_and(|items| items.len() == 2 && items.iter().all(Value::is_integer))
        {
            let [row, column] = exact_pair(item)?;
            return Ok(Self::root().panel(row, column));
        }
        let mut path = Self::root();
        for item in array_items(item)? {
            let fields = grammar::record_fields(item, PATH_SEGMENTS)?;
            if fields.len() != 1 {
                return Err(invalid(
                    "panel path segment requires exactly one typed selector",
                ));
            }
            let (kind, value) = fields.iter().next().expect("one path segment");
            path = match kind {
                "panel" => {
                    if let Some(name) = value.as_str() {
                        path.panel_named(name)
                    } else {
                        let [row, column] = exact_pair(value)?;
                        path.panel(row, column)
                    }
                }
                "free_panel" => path.free_panel(usize::decode(value, None)?),
                "facet" => path.facet(FacetCell::decode(value, None)?),
                "matrix" => {
                    let fields = grammar::record_fields(value, PATH_MATRIX_FIELDS)?;
                    path.matrix(
                        portable_key(
                            fields
                                .get("x")
                                .ok_or_else(|| invalid("missing Matrix x variable"))?,
                        )?,
                        portable_key(
                            fields
                                .get("y")
                                .ok_or_else(|| invalid("missing Matrix y variable"))?,
                        )?,
                    )
                }
                "marginal" => path.marginal(MarginalRegion::decode(value, None)?),
                "inset" => path.inset(usize::decode(value, None)?),
                _ => unreachable!("validated selector"),
            };
        }
        Ok(path)
    }
}

const RECT_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<f64>("left"),
    grammar::mandatory::<f64>("top"),
    grammar::mandatory::<f64>("width"),
    grammar::mandatory::<f64>("height"),
];

impl Encode for Rect {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (name, value) in [
            ("left", self.left()),
            ("top", self.top()),
            ("width", self.width()),
            ("height", self.height()),
        ] {
            fields.insert(name, value.encode());
        }
        fields.into()
    }
}

impl Codec for Rect {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, RECT_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, RECT_FIELDS)?;
        Self::new(
            field(fields, "left", None)?,
            field(fields, "top", None)?,
            field(fields, "width", None)?,
            field(fields, "height", None)?,
        )
    }
}

const RECT_SLOT: &[grammar::Field] = &[
    grammar::custom("role", true, |_| grammar::literal("slot")),
    grammar::mandatory::<usize>("row"),
    grammar::mandatory::<usize>("column"),
    grammar::optional::<PanelPath>("owner"),
];

pub(crate) fn slot_reference_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("SlotReference", |ctx| grammar::record(ctx, RECT_SLOT))
}

const RECT_VIEWPORT: &[grammar::Field] = &[grammar::custom("role", true, |_| {
    grammar::literal("viewport")
})];

const RECT_PANEL: &[grammar::Field] = &[
    grammar::custom("role", true, |_| grammar::choices(&["panel", "plot_area"])),
    grammar::optional::<PanelPath>("owner"),
];

const RECT_DECORATION: &[grammar::Field] = &[
    grammar::custom(
        "role",
        true,
        |ctx| serde_json::json!({"allOf":[ctx.reference::<LayoutRole>(),{"not":{"enum":["viewport","panel","plot_area"]}}]}),
    ),
    grammar::optional::<PanelPath>("owner"),
    grammar::optional::<usize>("index"),
];

impl Encode for RectRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        let role = match &self.0 {
            RefKind::Viewport => LayoutRole::Viewport,
            RefKind::Slot { owner, row, column } => {
                fields.insert("row", row.encode());
                fields.insert("column", column.encode());
                if !owner.is_root() {
                    fields.insert("owner", owner.encode());
                }
                fields.insert("role", "slot".into());
                return fields.into();
            }
            RefKind::Panel(path) | RefKind::PlotArea(path) => {
                fields.insert("owner", path.encode());
                if matches!(self.0, RefKind::Panel(_)) {
                    LayoutRole::Panel
                } else {
                    LayoutRole::PlotArea
                }
            }
            RefKind::Decoration(path, role, index) => {
                fields.insert("owner", path.encode());
                fields.insert("index", index.encode());
                *role
            }
        };
        fields.insert("role", role.encode());
        fields.into()
    }
}

impl Codec for RectRef {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            slot_reference_schema(ctx),
            grammar::record(ctx, RECT_VIEWPORT),
            grammar::record(ctx, RECT_PANEL),
            grammar::record(ctx, RECT_DECORATION),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["role", "row", "column", "owner", "index"])?;
        if field::<String>(fields, "role", None)? == "slot" {
            grammar::record_fields(item, RECT_SLOT)?;
            let row = field(fields, "row", None)?;
            let column = field(fields, "column", None)?;
            let owner = field(fields, "owner", Some(PanelPath::root()))?;
            return Self::slot(row, column).slot_owner(owner);
        }
        let role = field::<LayoutRole>(fields, "role", None)?;
        let owner = field(fields, "owner", Some(PanelPath::root()))?;
        Ok(match role {
            LayoutRole::Viewport => {
                grammar::record_fields(item, RECT_VIEWPORT)?;
                Self::viewport()
            }
            LayoutRole::Panel | LayoutRole::PlotArea => {
                grammar::record_fields(item, RECT_PANEL)?;
                if role == LayoutRole::Panel {
                    Self::panel(owner)
                } else {
                    Self::plot_area(owner)
                }
            }
            role => {
                grammar::record_fields(item, RECT_DECORATION)?;
                Self::decoration(&owner, role, field(fields, "index", Some(0))?)
            }
        })
    }
}

const ANCHOR_LOCAL: &[grammar::Field] = &[grammar::custom("local", true, |ctx| {
    grammar::pair(ctx.reference::<f64>())
})];

impl Encode for Anchor {
    fn encode(&self) -> Value {
        Value::from(match self {
            Self::TopLeft => "top_left",
            Self::Top => "top",
            Self::TopRight => "top_right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom_left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom_right",
            Self::Local(x, y) => return record_value("local", array(&[*x, *y])),
        })
    }
}

impl Codec for Anchor {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::choices(&[
                "top_left",
                "top",
                "top_right",
                "left",
                "center",
                "right",
                "bottom_left",
                "bottom",
                "bottom_right",
            ]),
            grammar::record(ctx, ANCHOR_LOCAL),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(value) = item.as_str() {
            return value.parse();
        }
        let fields = grammar::record_fields(item, ANCHOR_LOCAL)?;
        let [x, y]: [f64; 2] = field::<Vec<f64>>(fields, "local", None)?
            .try_into()
            .map_err(|_| invalid("local anchor requires two coordinates"))?;
        Self::local(x, y)
    }
}

const RECT_AXIS_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<RectRef>("rect"),
    grammar::mandatory::<AxisRef>("axis"),
    grammar::mandatory::<f64>("fraction"),
];

impl Encode for RectAxisPosition {
    fn encode(&self) -> Value {
        match &self.source {
            AxisPosition::Fixed(value) => value.encode(),
            AxisPosition::Rect {
                reference,
                axis,
                fraction,
            } => {
                let mut fields = InlineTable::new();
                fields.insert("rect", reference.encode());
                fields.insert("axis", axis.encode());
                fields.insert("fraction", fraction.encode());
                fields.into()
            }
        }
    }
}

impl Codec for RectAxisPosition {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::record(ctx, RECT_AXIS_FIELDS),
            ctx.reference::<f64>(),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.is_float() || item.is_integer() {
            return RectAxisPosition::try_from(f64::decode(item, None)?);
        }
        let fields = grammar::record_fields(item, RECT_AXIS_FIELDS)?;
        let rect: RectRef = field(fields, "rect", None)?;
        let fraction = field(fields, "fraction", None)?;
        match field(fields, "axis", None)? {
            AxisRef::X => rect.x(fraction),
            AxisRef::Y => rect.y(fraction),
            other => Err(invalid(format!(
                "rect axis position supports only 'x' or 'y'; got {other:?}"
            ))),
        }
    }
}

const POINT_XY: &[grammar::Field] = &[
    grammar::custom("xy", true, |ctx| grammar::pair(ctx.reference::<f64>())),
    grammar::custom("offset", false, |ctx| grammar::pair(ctx.reference::<f64>())),
];

const POINT_ON: &[grammar::Field] = &[
    grammar::mandatory::<RectRef>("on"),
    grammar::optional::<Anchor>("anchor"),
    grammar::custom("offset", false, |ctx| grammar::pair(ctx.reference::<f64>())),
];

const POINT_AXES: &[grammar::Field] = &[
    grammar::mandatory::<RectAxisPosition>("x"),
    grammar::mandatory::<RectAxisPosition>("y"),
    grammar::custom("offset", false, |ctx| grammar::pair(ctx.reference::<f64>())),
];

struct PinCoordinate(DataCoordinate, Option<crate::units::Unit>);

impl Codec for PinCoordinate {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            ctx.reference::<DataCoordinate>(),
            grammar::object(
                [
                    ("value", ctx.reference::<f64>()),
                    ("unit", crate::recipe::units::unit_schema(ctx)),
                ],
                &["value", "unit"],
            ),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(unit) = item.get("unit") {
            let fields = table(item, &["unit", "value"])?;
            Ok(Self(
                DataCoordinate::numeric(field(fields, "value", None)?)?,
                Some(crate::recipe::units::decode_unit(unit)?),
            ))
        } else {
            Ok(Self(DataCoordinate::decode(item, None)?, None))
        }
    }
}

fn encode_pin(position: &DataPosition, units: &[Option<crate::units::Unit>; 2]) -> Result<Value> {
    let mut result = toml_edit::Array::new();
    for (coordinate, unit) in [position.get_x(), position.get_y()].into_iter().zip(units) {
        if let Some(unit) = unit {
            let value = coordinate
                .get_numeric_value()
                .ok_or_else(|| invalid("a physical placement coordinate must be numeric"))?;
            let mut fields = InlineTable::new();
            fields.insert("value", value.encode());
            fields.insert("unit", crate::recipe::units::encode_unit(unit)?);
            result.push(fields);
        } else {
            result.push(coordinate.encode());
        }
    }
    Ok(result.into())
}
const POINT_PROJECT: &[grammar::Field] = &[
    grammar::custom("project", true, |ctx| {
        grammar::one_of([
            grammar::pair(PinCoordinate::schema(ctx)),
            crate::recipe::text::coordinates_schema(ctx),
        ])
    }),
    grammar::optional::<PanelPath>("panel"),
    grammar::optional::<AxisRef>("x_axis"),
    grammar::optional::<AxisRef>("y_axis"),
    grammar::custom("offset", false, |ctx| grammar::pair(ctx.reference::<f64>())),
];

impl TryEncode for PlacePoint {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        match &self.target {
            PointTarget::Absolute((x, y)) if self.offset == (0., 0.) => {
                return Ok(array(&[*x, *y]))
            }
            PointTarget::Absolute((x, y)) => {
                fields.insert("xy", array(&[*x, *y]));
            }
            PointTarget::On(reference, anchor) => {
                fields.insert("on", reference.encode());
                fields.insert("anchor", anchor.encode());
            }
            PointTarget::Axes(x, y) => {
                fields.insert("x", x.encode());
                fields.insert("y", y.encode());
            }
            PointTarget::Project {
                point,
                panel,
                x_axis,
                y_axis,
            } => {
                let encoded = match &point.position {
                    ProjectedPosition::Data(pos) => encode_pin(pos, &point.units)?,
                    ProjectedPosition::Text(pos) => pos.encode(),
                };
                fields.insert("project", encoded);
                if let Some(p) = panel {
                    fields.insert("panel", p.encode());
                }
                if let Some(axis) = x_axis {
                    if axis != &AxisRef::X {
                        fields.insert("x_axis", axis.encode());
                    }
                }
                if let Some(axis) = y_axis {
                    if axis != &AxisRef::Y {
                        fields.insert("y_axis", axis.encode());
                    }
                }
            }
        }
        if self.offset != (0., 0.) {
            fields.insert("offset", array(&[self.offset.0, self.offset.1]));
        }
        Ok(fields.into())
    }
}

impl Codec for PlacePoint {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::pair(ctx.reference::<f64>()),
            grammar::record(ctx, POINT_XY),
            grammar::record(ctx, POINT_ON),
            grammar::record(ctx, POINT_AXES),
            grammar::record(ctx, POINT_PROJECT),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.is_array() {
            let [x, y] = exact_pair(item)?;
            return Self::xy(x, y);
        }
        let fields = table(
            item,
            &[
                "xy", "on", "anchor", "x", "y", "project", "panel", "x_axis", "y_axis", "offset",
            ],
        )?;
        let point = if let Some(xy) = fields.get("xy") {
            grammar::record_fields(item, POINT_XY)?;
            let [x, y] = exact_pair(xy)?;
            Self::xy(x, y)?
        } else if let Some(reference) = fields.get("on") {
            grammar::record_fields(item, POINT_ON)?;
            Self::on(
                RectRef::decode(reference, None)?,
                field(fields, "anchor", Some(Anchor::TopLeft))?,
            )
        } else if let Some(proj) = fields.get("project") {
            grammar::record_fields(item, POINT_PROJECT)?;
            let mut p = if proj.is_array() {
                let [x, y] = exact_pair::<PinCoordinate>(proj)?;
                let mut pin = Self::project(DataPosition::new(x.0, y.0))?;
                if let PointTarget::Project { point, .. } = &mut pin.target {
                    point.units = [x.1, y.1];
                }
                pin
            } else {
                Self::project(TextPosition::decode(proj, None)?)?
            };
            if let Some(panel) = field::<Option<PanelPath>>(fields, "panel", Some(None))? {
                p = p.panel(panel)?;
            }
            if let Some(axis) = field::<Option<AxisRef>>(fields, "x_axis", Some(None))? {
                p = p.x_axis(axis)?;
            }
            if let Some(axis) = field::<Option<AxisRef>>(fields, "y_axis", Some(None))? {
                p = p.y_axis(axis)?;
            }
            p
        } else {
            grammar::record_fields(item, POINT_AXES)?;
            let x: RectAxisPosition = field(fields, "x", None)?;
            let y: RectAxisPosition = field(fields, "y", None)?;
            Self::axes(x, y)?
        };
        if let Some(offset) = fields.get("offset") {
            let [x, y] = exact_pair(offset)?;
            point.offset(x, y)
        } else {
            Ok(point)
        }
    }
}

const BOX_CORNERS: &[grammar::Field] = &[
    grammar::mandatory::<PlacePoint>("top_left"),
    grammar::mandatory::<PlacePoint>("bottom_right"),
];

fn box_shape(ctx: &mut Schema) -> serde_json::Value {
    grammar::one_of([
        ctx.reference::<Rect>(),
        ctx.reference::<RectRef>(),
        grammar::record(ctx, BOX_CORNERS),
        serde_json::json!({"type":"array","items":ctx.reference::<f64>(),"minItems":4,"maxItems":4}),
    ])
}
const INSET_BOX: &[grammar::Field] = &[
    grammar::custom("box", true, box_shape),
    grammar::custom("inset", false, crate::recipe::theme::absolute_insets_schema),
];

impl TryEncode for BoxTarget {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        let value = match &self.target {
            RectTarget::Absolute(rect) => rect.encode(),
            RectTarget::Reference(reference) => reference.encode(),
            RectTarget::Corners(points) => {
                let mut fields = InlineTable::new();
                fields.insert("top_left", points.0.try_encode(None)?);
                fields.insert("bottom_right", points.1.try_encode(None)?);
                fields.into()
            }
        };
        if self.inset == Insets::zero() {
            return Ok(value);
        }
        let mut fields = InlineTable::new();
        fields.insert("box", value);
        fields.insert("inset", self.inset.encode());
        Ok(fields.into())
    }
}

impl Codec for BoxTarget {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([box_shape(ctx), grammar::record(ctx, INSET_BOX)])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let (target, inset) = if item.get("box").is_some() {
            let fields = grammar::record_fields(item, INSET_BOX)?;
            (
                fields.get("box").expect("actual target"),
                field::<Insets>(fields, "inset", Some(Insets::zero()))?,
            )
        } else {
            (item, Insets::zero())
        };
        for length in [
            inset.get_left(),
            inset.get_top(),
            inset.get_right(),
            inset.get_bottom(),
        ] {
            if length.unit() != super::LengthUnit::Px && length.value().as_f64() != 0. {
                return Err(invalid("placement box insets require CSS pixels"));
            }
        }
        let target = if target.is_array() {
            let [left, top, width, height]: [f64; 4] = Vec::<f64>::decode(target, None)?
                .try_into()
                .map_err(|_| invalid("placement box requires left, top, width and height"))?;
            Self::from(Rect::new(left, top, width, height)?)
        } else if target.get("role").is_some() {
            Self::from(RectRef::decode(target, None)?)
        } else if target.get("top_left").is_some() || target.get("bottom_right").is_some() {
            let fields = grammar::record_fields(target, BOX_CORNERS)?;
            Self::corners(
                field(fields, "top_left", None)?,
                field(fields, "bottom_right", None)?,
            )
        } else {
            Self::from(Rect::decode(target, None)?)
        };
        Ok(target.inset(inset))
    }
}

const BATCH_REF_FIELDS: &[grammar::Field] = &[
    grammar::optional::<PanelPath>("owner"),
    grammar::mandatory::<PaintRole>("role"),
    grammar::optional::<Option<LayerSlot>>("layer"),
];

impl Encode for PaintBatchRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("owner", self.owner().encode());
        fields.insert("role", self.role().encode());
        if let Some(layer) = self.layer() {
            fields.insert("layer", layer.encode());
        }
        fields.into()
    }
}

impl Codec for PaintBatchRef {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, BATCH_REF_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, BATCH_REF_FIELDS)?;
        Ok(Self::new(
            &field(fields, "owner", Some(PanelPath::root()))?,
            field(fields, "role", None)?,
            field(fields, "layer", Some(None))?,
        ))
    }
}

const BOUNDARY_FIELDS: &[grammar::Field] = &[
    grammar::optional::<PanelPath>("owner"),
    grammar::optional::<Option<PaintBatchRef>>("behind"),
    grammar::optional::<Option<PaintBatchRef>>("ahead"),
];

impl Encode for BoundaryRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("owner", self.owner().encode());
        if let Some(value) = self.behind() {
            fields.insert("behind", value.encode());
        }
        if let Some(value) = self.ahead() {
            fields.insert("ahead", value.encode());
        }
        fields.into()
    }
}

impl Codec for BoundaryRef {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, BOUNDARY_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, BOUNDARY_FIELDS)?;
        Ok(Self {
            owner: field(fields, "owner", Some(PanelPath::root()))?,
            behind: field(fields, "behind", Some(None))?,
            ahead: field(fields, "ahead", Some(None))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facet_path_preserves_tuple_and_total_as_distinct_dimensions() -> Result<()> {
        let key = FacetKey::raw(("N", "all"));
        let nested = FacetKey::nested([key.clone(), FacetMargin::total()])?;
        assert!(FacetKey::nested([key.clone()]).is_err());
        assert!(FacetKey::nested([nested.clone(), key.clone()]).is_err());
        let path = PanelPath::root().facet((nested, true));
        assert_eq!(PanelPath::decode(&Item::Value(path.encode()), None)?, path);
        let legacy = Item::Value(RawKey::from(("N", "all")).encode());
        let cell = FacetCell::decode(&legacy, None)?;
        assert_eq!(cell.single_level(), Some(&key));
        assert_ne!(cell, FacetCell::grid("N", "all"));
        Ok(())
    }
}
