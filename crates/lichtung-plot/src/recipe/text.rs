//! Portable authored display values and their actual local text programs.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    coordinates::{DataAreaCorner, DataCoordinate, DataPosition},
    elements::ViewTarget,
    plots::LabelEndpoints,
    text::{
        position::{Coordinate, DataValue, Position},
        roles::TextRoles,
        TextAnchor, TextBounds, TextCoordinate, TextDirection, TextElision, TextEllipsis,
        TextFailure, TextFit, TextFitGrouping, TextFitPriority, TextFrame, TextLayout, TextOffset,
        TextOffsetFrame, TextOrientation, TextOverflow, TextOverlap, TextPosition, TextRotation,
        TextRotationMode, TextVisibility, TextWrapping,
    },
    Result, Text,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::codec::{
    choice, default_field, encode_field, field, invalid, record, retained, table, Codec, Encode,
    TryEncode, Writer,
};
use super::style::prose;

choice!(TextFitGrouping {Independent=>"independent",Uniform=>"uniform"});
choice!(TextFitPriority {ContentFirst=>"content_first",PreferredSizeFirst=>"preferred_size_first"});
choice!(TextDirection {Auto=>"auto",LeftToRight=>"left_to_right",RightToLeft=>"right_to_left"});
choice!(TextRotationMode {RotateAboutAnchor=>"rotate_about_anchor",AlignAfterRotation=>"align_after_rotation"});
choice!(TextOffsetFrame {Screen=>"screen",TextLocal=>"text_local"});
choice!(TextWrapping {Legal=>"legal",NoSoftWrap=>"no_soft_wrap"});
choice!(TextElision {Start=>"start",Middle=>"middle",End=>"end",Left=>"left",Right=>"right"});
choice!(TextFailure {Error=>"error",Hide=>"hide",Clip=>"clip",Visible=>"visible"});
choice!(TextOverlap {RequireNonOverlap=>"require_non_overlap",Allow=>"allow"});
choice!(LabelEndpoints {None=>"none",First=>"first",Last=>"last",Both=>"both"});
choice!(DataAreaCorner {TopLeft=>"top_left",TopRight=>"top_right",BottomLeft=>"bottom_left",BottomRight=>"bottom_right"});

mod content;
mod formula;
mod run_style;

pub(super) use content::{read_block, script_children, BLOCK_STYLE, SCRIPTS};

macro_rules! layout_codec {
    ($($name:ident => $getter:ident : $type:ty),+ $(,)?) => {
        impl TryEncode for TextLayout {
            fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
                let mut fields = InlineTable::new();
                $(if let Some(value) = self.$getter() {
                    fields.insert(stringify!($name), value.encode_field(writer.as_deref_mut(), stringify!($name))?);
                })+
                Ok(fields.into())
            }
        }

        impl Codec for TextLayout {
            fn schema(ctx:&mut Schema)->serde_json::Value {
                grammar::object([$( (stringify!($name),ctx.reference::<$type>()), )+],&[])
            }

            fn decode(item:&Item, _:Option<Self>)->Result<Self>{
                let fields = table(item, &[$(stringify!($name)),+])?;
                let mut value = Self::default();
                $(if let Some(item)=fields.get(stringify!($name)) {
                    value=value.$name(Codec::decode(item,None)
                        .map_err(|error|error.with_prefix(stringify!($name)))?);
                })+
                Ok(value)
            }
        }
    };
}

layout_codec! {
    alignment=>get_alignment:crate::text::TextAlignment,frame=>get_frame:TextFrame,fit=>get_fit:TextFit,fit_priority=>get_fit_priority:TextFitPriority,
    direction=>get_direction:TextDirection,orientation=>get_orientation:TextOrientation,rotation_mode=>get_rotation_mode:TextRotationMode,
    anchor=>get_anchor:TextAnchor,offset=>get_offset:TextOffset,bounds=>get_bounds:TextBounds,wrapping=>get_wrapping:TextWrapping,
    overflow=>get_overflow:TextOverflow,overlap=>get_overlap:TextOverlap,visibility=>get_visibility:TextVisibility,
}

const FIT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Option<f64>>("min"),
    grammar::optional::<Option<f64>>("max"),
    grammar::optional::<TextFitGrouping>("grouping"),
];

impl Encode for TextFit {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(minimum) = self.get_minimum() {
            fields.insert("min", minimum.encode());
        }
        if let Some(maximum) = self.get_maximum() {
            fields.insert("max", maximum.encode());
        }
        fields.insert("grouping", self.get_grouping().encode());
        fields.into()
    }
}

impl Codec for TextFit {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, FIT_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, FIT_FIELDS)?;
        let value = match (
            field(fields, "min", Some(None))?,
            field(fields, "max", Some(None))?,
        ) {
            (None, None) => Self::fixed(),
            (Some(min), None) => Self::shrink_to(min)?,
            (Some(min), Some(max)) => Self::range(min, max)?,
            (None, Some(_)) => return Err(invalid("text fit maximum requires a minimum")),
        };
        Ok(value.grouping(field(
            fields,
            "grouping",
            Some(TextFitGrouping::Independent),
        )?))
    }
}

impl Encode for TextRotation {
    fn encode(&self) -> Value {
        self.get_degrees().encode()
    }
}

impl Codec for TextRotation {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.reference::<f64>()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::degrees(f64::decode(item, None)?)
    }
}

const ORIENTATION_DATA: &[grammar::Field] = &[
    grammar::mandatory::<DataPosition>("from"),
    grammar::mandatory::<DataPosition>("to"),
];

const ORIENTATION_ANGLES: &[grammar::Field] = &[grammar::mandatory::<Vec<TextRotation>>("angles")];

impl Encode for TextOrientation {
    fn encode(&self) -> Value {
        if let Some(rotation) = self.get_fixed_rotation() {
            return rotation.encode();
        }
        let mut fields = InlineTable::new();
        if let Some((from, to)) = self.get_data_direction() {
            fields.insert("from", from.encode());
            fields.insert("to", to.encode());
        } else if let Some(angles) = self.get_automatic_angles() {
            fields.insert("angles", super::codec::array(angles));
        }
        fields.into()
    }
}

impl Codec for TextOrientation {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            ctx.reference::<TextRotation>(),
            grammar::record(ctx, ORIENTATION_DATA),
            grammar::record(ctx, ORIENTATION_ANGLES),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_float().is_some() || item.as_integer().is_some() {
            return TextRotation::decode(item, None).map(Self::fixed);
        }
        let fields = table(item, &["from", "to", "angles"])?;
        if fields.contains_key("angles") {
            grammar::record_fields(item, ORIENTATION_ANGLES)?;
            field(fields, "angles", None).map(Self::automatic_ticks)
        } else {
            grammar::record_fields(item, ORIENTATION_DATA)?;
            Ok(Self::data_direction(
                field(fields, "from", None)?,
                field(fields, "to", None)?,
            ))
        }
    }
}

const DATA_COORDINATE_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<String>("category"),
    grammar::mandatory::<String>("series"),
];
const DATA_COORDINATE_KEY_FIELDS: &[grammar::Field] =
    &[grammar::mandatory::<crate::data::RawKey>("key")];
const DATA_COORDINATE_KEY_SERIES_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<crate::data::RawKey>("category_key"),
    grammar::mandatory::<crate::data::RawKey>("series_key"),
];
const DATA_COORDINATE_DATE_FIELDS: &[grammar::Field] = &[grammar::mandatory::<String>("date")];
const DATA_COORDINATE_DURATION_FIELDS: &[grammar::Field] =
    &[grammar::mandatory::<String>("duration_ns")];
const DATA_COORDINATE_ZONE_FIELDS: &[grammar::Field] =
    &[grammar::mandatory::<i32>("offset_seconds")];
const DATA_COORDINATE_INSTANT_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<String>("timestamp"),
    grammar::custom("timezone", false, |ctx| {
        grammar::any_of([
            ctx.reference::<String>(),
            grammar::record(ctx, DATA_COORDINATE_ZONE_FIELDS),
        ])
    }),
    grammar::optional::<Option<i32>>("offset_seconds"),
    grammar::optional::<Option<u32>>("fold"),
];

const QUANTITY_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<f64>("value"),
    grammar::custom("unit", true, super::units::unit_schema),
];

impl Encode for DataCoordinate {
    fn encode(&self) -> Value {
        match &self.0 {
            DataValue::Numeric(value) => {
                let Some(unit) = value.unit.as_ref() else {
                    return value.get().encode();
                };
                let mut fields = InlineTable::new();
                fields.insert("value", value.get().encode());
                fields.insert("unit", super::units::coordinate_unit(unit));
                fields.into()
            }
            DataValue::Category(key) => match key.as_ref() {
                crate::data::RawKey::String(category) => category.encode(),
                other => {
                    let mut fields = InlineTable::new();
                    fields.insert("key", other.encode());
                    fields.into()
                }
            },
            DataValue::Series(pair) => match (&pair.0, &pair.1) {
                (crate::data::RawKey::String(category), crate::data::RawKey::String(series)) => {
                    let mut fields = InlineTable::new();
                    fields.insert("category", category.encode());
                    fields.insert("series", series.encode());
                    fields.into()
                }
                (category, series) => {
                    let mut fields = InlineTable::new();
                    fields.insert("category_key", category.encode());
                    fields.insert("series_key", series.encode());
                    fields.into()
                }
            },
            DataValue::Date(date) => crate::data::RawKey::Date(*date).encode(),
            DataValue::Instant(ts) => crate::data::RawKey::Instant(ts.as_ref().clone()).encode(),
            DataValue::Duration(dur) => crate::data::RawKey::Duration(*dur).encode(),
        }
    }
}

impl Codec for DataCoordinate {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            ctx.reference::<String>(),
            ctx.reference::<f64>(),
            grammar::record(ctx, DATA_COORDINATE_FIELDS),
            grammar::record(ctx, QUANTITY_FIELDS),
            grammar::record(ctx, DATA_COORDINATE_KEY_FIELDS),
            grammar::record(ctx, DATA_COORDINATE_KEY_SERIES_FIELDS),
            grammar::record(ctx, DATA_COORDINATE_DATE_FIELDS),
            grammar::record(ctx, DATA_COORDINATE_INSTANT_FIELDS),
            grammar::record(ctx, DATA_COORDINATE_DURATION_FIELDS),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(value) = item.as_str() {
            return Ok(Self::category(value));
        }
        if item.as_integer().is_some() || item.as_float().is_some() {
            return Self::numeric(f64::decode(item, None)?);
        }
        if let Some(tbl) = item.as_table_like() {
            if tbl.contains_key("unit") {
                let fields = grammar::record_fields(item, QUANTITY_FIELDS)?;
                let unit = super::units::decode_unit(fields.get("unit").expect("checked unit"))?;
                return Self::numeric(crate::units::Quantity::new(
                    field(fields, "value", None)?,
                    unit,
                )?);
            }
            if tbl.contains_key("key") {
                let fields = grammar::record_fields(item, DATA_COORDINATE_KEY_FIELDS)?;
                return Ok(Self::key(field::<crate::data::RawKey>(
                    fields, "key", None,
                )?));
            }
            if tbl.contains_key("category_key") || tbl.contains_key("series_key") {
                let fields = grammar::record_fields(item, DATA_COORDINATE_KEY_SERIES_FIELDS)?;
                return Ok(Self::key_series(
                    field::<crate::data::RawKey>(fields, "category_key", None)?,
                    field::<crate::data::RawKey>(fields, "series_key", None)?,
                ));
            }
            if tbl.contains_key("date")
                || tbl.contains_key("timestamp")
                || tbl.contains_key("duration_ns")
            {
                return match crate::data::RawKey::decode(item, None)? {
                    crate::data::RawKey::Date(d) => Ok(Self::date(d)),
                    crate::data::RawKey::Instant(ts) => Ok(Self::instant(ts)),
                    crate::data::RawKey::Duration(dur) => Ok(Self::duration(dur)),
                    other => Err(invalid(format!(
                        "expected temporal data coordinate, got {other:?}"
                    ))),
                };
            }
        }
        let fields = grammar::record_fields(item, DATA_COORDINATE_FIELDS)?;
        Ok(Self::category_series(
            field::<String>(fields, "category", None)?,
            field::<String>(fields, "series", None)?,
        ))
    }
}

const DATA_POSITION_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<DataCoordinate>("x"),
    grammar::mandatory::<DataCoordinate>("y"),
];

impl Encode for DataPosition {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("x", self.get_x().encode());
        fields.insert("y", self.get_y().encode());
        fields.into()
    }
}

impl Codec for DataPosition {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, DATA_POSITION_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, DATA_POSITION_FIELDS)?;
        Ok(Self::new(
            field(fields, "x", None)?,
            field(fields, "y", None)?,
        ))
    }
}

const TEXT_COORD_FIELDS: &[grammar::Field] = &[
    grammar::optional::<DataCoordinate>("data"),
    grammar::optional::<f64>("panel_fraction"),
    grammar::optional::<f64>("figure_fraction"),
];

impl Encode for TextCoordinate {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match &self.0 {
            Coordinate::Data(value) => fields.insert("data", value.encode()),
            Coordinate::Panel(value) => fields.insert("panel_fraction", value.get().encode()),
            Coordinate::Figure(value) => fields.insert("figure_fraction", value.get().encode()),
        };
        fields.into()
    }
}

impl Codec for TextCoordinate {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, TEXT_COORD_FIELDS),
            grammar::exclusive(&["data", "panel_fraction", "figure_fraction"]),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, TEXT_COORD_FIELDS)?;
        if fields.len() != 1 {
            return Err(invalid("text coordinate requires one reference frame"));
        }
        if let Some(value) = fields.get("data") {
            DataCoordinate::decode(value, None).map(Self::data)
        } else if let Some(value) = fields.get("panel_fraction") {
            Self::data_area_fraction(f64::decode(value, None)?)
        } else {
            Self::figure_fraction(field(fields, "figure_fraction", None)?)
        }
    }
}

const TEXT_POS_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<TextCoordinate>("x"),
    grammar::mandatory::<TextCoordinate>("y"),
];

pub(crate) fn coordinates_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, TEXT_POS_FIELDS)
}

impl Encode for TextPosition {
    fn encode(&self) -> Value {
        match &self.0 {
            Position::Corner(value) => value.encode(),
            Position::Coordinates(x, y) => {
                let mut fields = InlineTable::new();
                fields.insert("x", x.encode());
                fields.insert("y", y.encode());
                fields.into()
            }
        }
    }
}

impl Codec for TextPosition {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([ctx.reference::<DataAreaCorner>(), coordinates_schema(ctx)])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str().is_some() {
            return DataAreaCorner::decode(item, None).map(Self::corner);
        }
        let fields = grammar::record_fields(item, TEXT_POS_FIELDS)?;
        Ok(Self::new(
            field(fields, "x", None)?,
            field(fields, "y", None)?,
        ))
    }
}

const TEXT_ANCHOR_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<f64>("horizontal"),
    grammar::custom("vertical", true, |ctx| {
        grammar::any_of([
            ctx.reference::<f64>(),
            grammar::choices(&["first_baseline", "center_baseline"]),
        ])
    }),
];

impl Encode for TextAnchor {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("horizontal", self.get_horizontal().encode());
        let vertical = self.get_vertical_fraction().map_or_else(
            || {
                Value::from(if self.is_first_baseline() {
                    "first_baseline"
                } else {
                    "center_baseline"
                })
            },
            |value| value.encode(),
        );
        fields.insert("vertical", vertical);
        fields.into()
    }
}

impl Codec for TextAnchor {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, TEXT_ANCHOR_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, TEXT_ANCHOR_FIELDS)?;
        let horizontal = field(fields, "horizontal", None)?;
        let vertical = fields
            .get("vertical")
            .ok_or_else(|| invalid("text anchor requires vertical"))?;
        match vertical.as_str() {
            Some("first_baseline") => Self::first_baseline(horizontal),
            Some("center_baseline") => Self::center_baseline(horizontal),
            _ => Self::fractions(horizontal, f64::decode(vertical, None)?),
        }
    }
}

record!(TextOffset {dx=>get_dx[copy],dy=>get_dy[copy],frame=>get_frame[copy]});
record!(TextBounds {max_width=>get_max_width[optional_copy],max_height=>get_max_height[optional_copy],max_lines=>get_max_lines[optional_copy]});

const ELLIPSIS_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<TextElision>("position"),
    grammar::optional::<String>("marker"),
    grammar::optional::<Option<usize>>("max_lines"),
    grammar::optional::<bool>("distinct"),
];

impl Encode for TextEllipsis {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("position", self.get_position().encode());
        fields.insert("marker", Value::from(self.get_marker()));
        fields.insert("max_lines", self.get_max_lines().encode());
        if let Some(distinct) = self.get_distinct() {
            fields.insert("distinct", distinct.encode());
        }
        fields.into()
    }
}

impl Codec for TextEllipsis {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, ELLIPSIS_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, ELLIPSIS_FIELDS)?;
        let mut value = Self::new(field(fields, "position", None)?);
        let marker = field::<String>(fields, "marker", Some(value.get_marker().to_owned()))?;
        let max_lines = field(fields, "max_lines", Some(value.get_max_lines()))?;
        value = value.marker(marker).max_lines(max_lines);
        if let Some(distinct) = fields.get("distinct") {
            value = value.distinct(bool::decode(distinct, None)?);
        }
        Ok(value)
    }
}

const OVERFLOW_FIELDS: &[grammar::Field] = &[
    grammar::optional::<TextFailure>("failure"),
    grammar::optional::<TextEllipsis>("ellipsis"),
];

impl Encode for TextOverflow {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("failure", self.get_failure().encode());
        if let Some(ellipsis) = self.get_ellipsis() {
            fields.insert("ellipsis", ellipsis.encode());
        }
        fields.into()
    }
}

impl Codec for TextOverflow {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, OVERFLOW_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, OVERFLOW_FIELDS)?;
        let failure = field(fields, "failure", Some(TextFailure::Error))?;
        if let Some(ellipsis) = fields.get("ellipsis") {
            return Ok(Self::ellipsis(
                TextEllipsis::decode(ellipsis, None)?,
                failure,
            ));
        }
        Ok(match failure {
            TextFailure::Error => Self::complete(),
            TextFailure::Hide => Self::hide(),
            TextFailure::Clip => Self::clip(),
            TextFailure::Visible => Self::visible(),
        })
    }
}

const VISIBILITY_ALL: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::choices(&["all", "hidden"])),
    grammar::optional::<Option<f64>>("boundary_tolerance"),
];

const VISIBILITY_EVERY: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("every")),
    grammar::mandatory::<usize>("stride"),
    grammar::optional::<usize>("offset"),
    grammar::optional::<LabelEndpoints>("endpoints"),
    grammar::optional::<Option<f64>>("boundary_tolerance"),
];

const VISIBILITY_SELECT: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::choices(&["greedy", "parity"])),
    grammar::optional::<LabelEndpoints>("endpoints"),
    grammar::optional::<f64>("separation"),
    grammar::optional::<Option<f64>>("boundary_tolerance"),
];

impl Encode for TextVisibility {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        let kind = if self.is_hidden() {
            "hidden"
        } else if let Some((stride, offset)) = self.get_every() {
            fields.insert("stride", stride.encode());
            fields.insert("offset", offset.encode());
            "every"
        } else if self.is_greedy() {
            "greedy"
        } else if self.is_parity() {
            "parity"
        } else {
            "all"
        };
        fields.insert("kind", kind.into());
        if self.get_endpoints() != LabelEndpoints::None {
            fields.insert("endpoints", self.get_endpoints().encode());
        }
        if self.is_greedy() || self.is_parity() {
            fields.insert("separation", self.get_separation().encode());
        }
        if let Some(value) = self.get_boundary_tolerance() {
            fields.insert("boundary_tolerance", value.encode());
        }
        fields.into()
    }
}

impl Codec for TextVisibility {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::record(ctx, VISIBILITY_ALL),
            grammar::record(ctx, VISIBILITY_EVERY),
            grammar::record(ctx, VISIBILITY_SELECT),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "kind",
                "stride",
                "offset",
                "endpoints",
                "separation",
                "boundary_tolerance",
            ],
        )?;
        let kind = field::<String>(fields, "kind", None)?;
        let allowed = match kind.as_str() {
            "all" | "hidden" => VISIBILITY_ALL,
            "every" => VISIBILITY_EVERY,
            "greedy" | "parity" => VISIBILITY_SELECT,
            _ => return Err(invalid("unknown text visibility program")),
        };
        grammar::record_fields(item, allowed)?;
        let endpoints = field(fields, "endpoints", Some(LabelEndpoints::None))?;
        let mut value = match kind.as_str() {
            "all" => Self::all(),
            "hidden" => Self::hidden(),
            "every" => Self::every(
                field(fields, "stride", None)?,
                field(fields, "offset", Some(0))?,
                endpoints,
            )?,
            "greedy" => Self::greedy(endpoints),
            "parity" => Self::parity(endpoints),
            _ => unreachable!("validated visibility"),
        };
        if let Some(separation) = fields.get("separation") {
            value = value.separation(f64::decode(separation, None)?)?;
        }
        value.boundary_tolerance(field(fields, "boundary_tolerance", Some(None))?)
    }
}

macro_rules! role_layouts {
    ($($name:ident=>$field:ident $( [$index:expr] )?),+ $(,)?)=>{
        impl TextRoles {
            pub(crate) fn visual_schema(ctx: &mut Schema) -> serde_json::Value {
                ctx.named("VisualTextRoles", |ctx| grammar::object([
                    $((stringify!($name), prose::optional_layout_schema(ctx)),)+
                ], &[]))
            }

            pub(crate) fn capture_visual(&self, fields: &mut InlineTable) -> Result<()> {
                let mut roles = InlineTable::new();
                $(if let Some(layout) = &self.$field $([$index])? {
                    roles.insert(
                        stringify!($name),
                        prose::visual_layout(layout).encode_field(None, stringify!($name))?,
                    );
                })+
                if !roles.is_empty() {
                    fields.insert("text_layouts", roles.into());
                }
                Ok(())
            }

            pub(crate) fn check_visual(&self) -> Result<()> {
                $(prose::check_layout(self.$field $([$index])?.as_ref(), stringify!($name))?;)+
                Ok(())
            }

            pub(crate) fn apply_visual(mut self, target: &mut Self) {
                $(if let Some(layout) = &target.$field $([$index])? {
                    prose::preserve_direction(&mut self.$field $([$index])?, Some(layout), None);
                })+
                *target = self;
            }
        }
        impl TryEncode for TextRoles {
            fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
                let mut fields=InlineTable::new();
                $(if let Some(value)=&self.$field $([$index])?{
                    fields.insert(stringify!($name),value.encode_field(writer.as_deref_mut(), stringify!($name))?);
                })+
                Ok(fields.into())
            }
        }

        impl Codec for TextRoles {
            fn schema(ctx:&mut Schema)->serde_json::Value {
                grammar::object([$( (stringify!($name),ctx.reference::<Option<TextLayout>>()), )+],&[])
            }

            fn decode(item:&Item,_:Option<Self>)->Result<Self>{
                let fields=table(item,&[$(stringify!($name)),+])?;
                let mut roles=Self::default();
                $(roles.$field $([$index])? = field(fields,stringify!($name),Some(None))?;)+
                Ok(roles)
            }
        }
    }
}
role_layouts! {
    x_tick=>ticks[0],y_tick=>ticks[1],facet_row=>facet[0],facet_column=>facet[1],
    matrix_row=>matrix[0],matrix_column=>matrix[1],guide_title=>guide[0],
    guide_entry=>guide[1],guide_number=>guide[2],value=>value,null_row=>null_row,
    estimate=>estimate,total=>total,significance=>significance,
}

const ANNOTATION_FIELDS: &[grammar::Field] = &[
    grammar::optional::<bool>("panel_tag"),
    grammar::mandatory::<TextPosition>("position"),
    grammar::custom("text", true, Text::recipe_content_schema),
    grammar::optional::<crate::layout::FacetCell>("facet"),
    grammar::custom("target", false, ViewTarget::annotation_schema),
];

impl TryEncode for crate::spec::PlotTextAnnotation {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(target) = self.get_target() {
            target.encode_annotation(&mut fields);
        }
        if self.is_panel_tag() {
            fields.insert("panel_tag", true.into());
        }
        fields.insert("position", self.position().encode());
        fields.insert("text", self.content().encode_field(writer, "text")?);
        Ok(fields.into())
    }
}

impl Codec for crate::spec::PlotTextAnnotation {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::with(
                grammar::record(ctx, ANNOTATION_FIELDS),
                serde_json::json!({
                    "if": {"required":["panel_tag"],"properties":{"panel_tag":{"const":true}}},
                    "then": {"properties":{"position":ctx.reference::<DataAreaCorner>()}}
                }),
            ),
            grammar::at_most_one(&["facet", "target"]),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, ANNOTATION_FIELDS)?;
        let note = Self::at(
            field(fields, "position", None)?,
            field::<Text>(fields, "text", None)?,
        )?;
        let note = if field(fields, "panel_tag", Some(false))? {
            note.into_panel_tag()?
        } else {
            note
        };
        Ok(
            match ViewTarget::decode_annotation(fields, "panel annotation")? {
                Some(target) => note.target(target),
                None => note,
            },
        )
    }
}

const NULL_ROW_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<String>("row"),
    grammar::custom("text", true, Text::recipe_content_schema),
];

impl TryEncode for crate::spec::HeatmapNullRowAnnotation {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("row", Value::from(self.row_label()));
        fields.insert("text", self.content().encode_field(writer, "text")?);
        Ok(fields.into())
    }
}

impl Codec for crate::spec::HeatmapNullRowAnnotation {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, NULL_ROW_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, NULL_ROW_FIELDS)?;
        Self::new(
            field::<String>(fields, "row", None)?,
            field::<Text>(fields, "text", None)?,
        )
    }
}

const WATERFALL_FIELDS: &[grammar::Field] = &[
    grammar::custom("base", true, Text::recipe_content_schema),
    grammar::custom("terminal", true, Text::recipe_content_schema),
];

impl TryEncode for crate::spec::WaterfallLabels {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let [base, terminal] = self.contents();
        let mut fields = InlineTable::new();
        fields.insert("base", base.encode_field(writer.as_deref_mut(), "base")?);
        fields.insert("terminal", terminal.encode_field(writer, "terminal")?);
        Ok(fields.into())
    }
}

impl Codec for crate::spec::WaterfallLabels {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, WATERFALL_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, WATERFALL_FIELDS)?;
        Self::new(
            field::<Text>(fields, "base", None)?,
            field::<Text>(fields, "terminal", None)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_text_programs_preserve_every_branch_and_presence() {
        use crate::text::TextAlignment;
        let layout = TextLayout::default()
            .alignment(TextAlignment::End)
            .fit(
                TextFit::range(8., 18.)
                    .unwrap()
                    .grouping(TextFitGrouping::Uniform),
            )
            .fit_priority(TextFitPriority::PreferredSizeFirst)
            .direction(TextDirection::RightToLeft)
            .rotation_mode(TextRotationMode::AlignAfterRotation)
            .anchor(TextAnchor::center_baseline(-0.25).unwrap())
            .offset(TextOffset::new(-5., 2.5, TextOffsetFrame::TextLocal).unwrap())
            .bounds(TextBounds::new(Some(120.), Some(0.), None).unwrap())
            .wrapping(TextWrapping::NoSoftWrap)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::Middle)
                    .marker("...")
                    .max_lines(None)
                    .distinct(false),
                TextFailure::Hide,
            ))
            .overlap(TextOverlap::Allow)
            .visibility(
                TextVisibility::parity(LabelEndpoints::Both)
                    .separation(1.5)
                    .unwrap()
                    .boundary_tolerance(Some(-2.))
                    .unwrap(),
            );
        let from = DataPosition::new(
            DataCoordinate::category_series("a", "s"),
            DataCoordinate::numeric(0.).unwrap(),
        );
        let to = DataPosition::new(
            DataCoordinate::category("b"),
            DataCoordinate::numeric(3.).unwrap(),
        );
        for orientation in [
            TextOrientation::fixed(TextRotation::degrees(315.).unwrap()),
            TextOrientation::data_direction(from, to),
            TextOrientation::automatic_ticks(vec![
                TextRotation::horizontal(),
                TextRotation::tilt_up(),
            ]),
            TextOrientation::automatic_ticks(Vec::new()),
        ] {
            let text =
                Text::new("Original\r\nsource").layout(layout.clone().orientation(orientation));
            assert_eq!(
                Text::decode(&Item::Value(text.try_encode(None).unwrap()), None).unwrap(),
                text
            );
        }
        for visibility in [
            TextVisibility::all(),
            TextVisibility::hidden(),
            TextVisibility::every(3, 2, LabelEndpoints::First).unwrap(),
            TextVisibility::greedy(LabelEndpoints::Last)
                .separation(2.)
                .unwrap(),
        ] {
            let text = Text::UNSET.layout(TextLayout::default().visibility(visibility));
            assert_eq!(
                Text::decode(&Item::Value(text.try_encode(None).unwrap()), None).unwrap(),
                text
            );
        }
        let text = Text::UNSET.layout(TextLayout::default());
        assert_eq!(
            Text::decode(&Item::Value(text.try_encode(None).unwrap()), None).unwrap(),
            text
        );
        assert_ne!(text, Text::UNSET);
    }
}
