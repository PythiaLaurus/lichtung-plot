//! The complete native Theme contract. A preset supplies a deterministic
//! initial value; authored component fields replace complete native roles.

use num_bigint::BigUint;
use toml_edit::{InlineTable, Item, Value};

use crate::{
    layout::{GridGap, Insets, Length, LengthUnit, RelativeSpacing},
    scales::{
        AccentPalette, ColorSpace, ColorStop, DivergingGradient, GamutPolicy, HueDirection,
        PaletteCapacity, QualitativePalette, SequentialGradient,
    },
    style::{LinePattern, OpaqueColor, PointShape},
    text::{FontFamily, FontStack, TextAlignment, TextWeight},
    theme::{
        AnnotationTextRoles, AnnotationTheme, AxisSpacing, AxisTextRoles, AxisTheme, BandFillRoles,
        BodyFillRoles, CategoryMarkGeometry, CellAnnotationGeometry, CellMarkRoles, ColorScales,
        CompositionTextRoles, CompositionTheme, ConnectorStrokeRoles, ContrastTextRoles,
        CurveStrokeRoles, DataFillTheme, DataLineRoles, DataLineTheme, DataOutlineTheme,
        DensityFillRoles, EstimateAnnotationGeometry, FacetStripSpacing, FillRoles, FixedFillTheme,
        FrameSides, FrameTheme, GradientLengths, GuideTextRoles, HeaderSpacing, LegendFrameTheme,
        LegendSpacing, LegendTheme, MarkExtentTheme, MarkTheme, NeutralPaintRoles, OutlineTheme,
        PointOutlineTheme, PointRadii, PointRoles, PointTheme, ReferenceStrokeRoles, RootTextRoles,
        RootTitleSpacing, SignificanceGeometry, SizedPointTheme, SolidStrokeTheme, StrokeRoles,
        StrokeTheme, SummaryStrokeRoles, SupplementalPointTheme, SurfaceTheme, TextFrameTheme,
        TextPanelSpacing, TextTheme, TickDirection, TickTheme, TypographyTheme, ValueShelfSpacing,
    },
    Color, Result, Theme,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::codec::{
    array, choice, default_field, encode_field, field, invalid, record, retained, table, Codec,
    Encode, TryEncode, Writer,
};

fn rgb(red: u8, green: u8, blue: u8) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}

impl Encode for OpaqueColor {
    fn encode(&self) -> Value {
        rgb(self.red(), self.green(), self.blue()).encode()
    }
}

impl Codec for OpaqueColor {
    fn schema(_: &mut Schema) -> serde_json::Value {
        serde_json::json!({"type":"string","pattern":"^#[0-9a-fA-F]{6}$"})
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::hex(
            item.as_str()
                .ok_or_else(|| invalid("expected opaque #RRGGBB"))?,
        )
    }
}

const COLOR_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<OpaqueColor>("rgb"),
    grammar::mandatory::<f64>("alpha"),
];

impl Encode for Color {
    fn encode(&self) -> Value {
        let color = rgb(self.red(), self.green(), self.blue());
        if self.get_alpha().to_bits() == 1.0_f64.to_bits() {
            color.encode()
        } else {
            let mut value = InlineTable::new();
            value.insert("rgb", color.encode());
            value.insert("alpha", self.get_alpha().encode());
            value.into()
        }
    }
}

impl Codec for Color {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            serde_json::json!({"type":"string","pattern":"^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$"}),
            grammar::record(ctx, COLOR_FIELDS),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(color) = item.as_str() {
            return Self::hex(color);
        }
        let fields = grammar::record_fields(item, COLOR_FIELDS)?;
        let opaque: OpaqueColor = field(fields, "rgb", None)?;
        Self::from(opaque).alpha(field(fields, "alpha", None)?)
    }
}

fn exact_integer(value: &BigUint) -> Value {
    i64::try_from(value).map_or_else(|_| Value::from(value.to_string()), Value::from)
}

fn nonnegative_integer(item: &Item) -> Result<BigUint> {
    if let Some(value) = item.as_integer() {
        return BigUint::try_from(value).map_err(|_| invalid("ratio integers must be nonnegative"));
    }
    // Exact preset-derived ratios can have terms larger than TOML's integer
    // domain, even though the represented local metric is an ordinary length.
    let text = item
        .as_str()
        .ok_or_else(|| invalid("expected a nonnegative ratio integer"))?;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid(
            "ratio integer string must contain only decimal digits",
        ));
    }
    text.parse()
        .map_err(|_| invalid("invalid exact ratio integer"))
}

fn ratio_integer_schema(_: &mut Schema) -> serde_json::Value {
    grammar::any_of([
        serde_json::json!({"type":"integer","minimum":0}),
        serde_json::json!({"type":"string","pattern":"^[0-9]+$"}),
    ])
}
const RATIO_FIELDS: &[grammar::Field] = &[
    grammar::custom("numerator", true, ratio_integer_schema),
    grammar::custom("denominator", true, ratio_integer_schema),
];

impl Encode for RelativeSpacing {
    fn encode(&self) -> Value {
        let approximate = self.as_f64();
        if Self::new(approximate).is_ok_and(|value| &value == self) {
            return approximate.encode();
        }
        let (numerator, denominator) = self.exact_parts();
        let mut value = InlineTable::new();
        value.insert("numerator", exact_integer(numerator));
        value.insert("denominator", exact_integer(denominator));
        value.into()
    }
}

impl Codec for RelativeSpacing {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            serde_json::json!({"type":"number","minimum":0}),
            grammar::record(ctx, RATIO_FIELDS),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_table_like().is_none() {
            return Self::new(f64::decode(item, None)?);
        }
        let fields = grammar::record_fields(item, RATIO_FIELDS)?;
        let term = |name: &str| {
            let value = fields
                .get(name)
                .ok_or_else(|| invalid(format!("missing ratio {name}")))?;
            nonnegative_integer(value)
        };
        Self::from_exact_parts(term("numerator")?, term("denominator")?)
    }
}

const LENGTH_FIELDS: &[grammar::Field] = &[
    grammar::optional::<RelativeSpacing>("em"),
    grammar::optional::<RelativeSpacing>("px"),
    grammar::optional::<RelativeSpacing>("short_side"),
];

impl Encode for Length {
    fn encode(&self) -> Value {
        let name = match self.unit() {
            LengthUnit::Em => "em",
            LengthUnit::Px => "px",
            LengthUnit::ShortSide => "short_side",
        };
        let mut value = InlineTable::new();
        value.insert(name, self.value().encode());
        value.into()
    }
}

impl Codec for Length {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, LENGTH_FIELDS),
            grammar::exclusive(&["em", "px", "short_side"]),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, LENGTH_FIELDS)?;
        if fields.len() != 1 {
            return Err(invalid(
                "length requires exactly one of em, px or short_side",
            ));
        }
        if let Some(value) = fields.get("em") {
            Ok(Self::Em(RelativeSpacing::decode(value, None)?))
        } else if let Some(value) = fields.get("px") {
            Ok(Self::Px(RelativeSpacing::decode(value, None)?))
        } else {
            Ok(Self::ShortSide(field(fields, "short_side", None)?))
        }
    }
}

const INSET_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Length>("left"),
    grammar::optional::<Length>("right"),
    grammar::optional::<Length>("top"),
    grammar::optional::<Length>("bottom"),
];

fn absolute_length_schema(ctx: &mut Schema) -> serde_json::Value {
    let zero = grammar::any_of([
        grammar::literal(0),
        grammar::with(
            grammar::record(ctx, RATIO_FIELDS),
            serde_json::json!({
                "properties":{"numerator":{"anyOf":[{"const":0},{"type":"string","pattern":"^0+$"}]}}
            }),
        ),
    ]);
    let mut length = grammar::record(ctx, LENGTH_FIELDS);
    grammar::declare_property(&mut length, "em", zero.clone());
    grammar::declare_property(&mut length, "short_side", zero);
    grammar::with(length, grammar::exclusive(&grammar::names(LENGTH_FIELDS)))
}

pub(crate) fn absolute_insets_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("AbsoluteInsets", |ctx| {
        let length = ctx.named("AbsoluteLength", absolute_length_schema);
        grammar::one_of([
            length.clone(),
            grammar::object(
                INSET_FIELDS
                    .iter()
                    .map(|field| (field.name, length.clone())),
                &[],
            ),
        ])
    })
}

impl Encode for Insets {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        for (name, length) in [
            ("left", self.get_left()),
            ("right", self.get_right()),
            ("top", self.get_top()),
            ("bottom", self.get_bottom()),
        ] {
            value.insert(name, length.encode());
        }
        value.into()
    }
}

impl Codec for Insets {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            ctx.reference::<Length>(),
            grammar::record(ctx, INSET_FIELDS),
        ])
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        if item.as_table_like().is_some_and(|table| {
            ["em", "px", "short_side"]
                .iter()
                .any(|name| table.contains_key(name))
        }) {
            return Length::decode(item, None).map(Self::all);
        }
        let fields = grammar::record_fields(item, INSET_FIELDS)?;
        let base = base.unwrap_or_else(Self::zero);
        Ok(Self::zero()
            .left(field(fields, "left", Some(base.get_left().clone()))?)
            .right(field(fields, "right", Some(base.get_right().clone()))?)
            .top(field(fields, "top", Some(base.get_top().clone()))?)
            .bottom(field(fields, "bottom", Some(base.get_bottom().clone()))?))
    }
}

const GAP_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Length>("row"),
    grammar::optional::<Length>("column"),
];

impl Encode for GridGap {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        value.insert("row", self.get_row().encode());
        value.insert("column", self.get_column().encode());
        value.into()
    }
}

impl Codec for GridGap {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([ctx.reference::<Length>(), grammar::record(ctx, GAP_FIELDS)])
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        if item.as_table_like().is_some_and(|table| {
            ["em", "px", "short_side"]
                .iter()
                .any(|name| table.contains_key(name))
        }) {
            return Length::decode(item, None).map(Self::all);
        }
        let fields = grammar::record_fields(item, GAP_FIELDS)?;
        let base = base.unwrap_or_else(Self::zero);
        Ok(Self::zero()
            .row(field(fields, "row", Some(base.get_row().clone()))?)
            .column(field(fields, "column", Some(base.get_column().clone()))?))
    }
}

impl Encode for FontStack {
    fn encode(&self) -> Value {
        let selections: Vec<_> = self.families().iter().map(FontFamily::selection).collect();
        selections.encode()
    }
}

impl Codec for FontStack {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([ctx.reference::<String>(), ctx.reference::<Vec<String>>()])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let selections = if let Some(selection) = item.as_str() {
            vec![selection.to_owned()]
        } else {
            Vec::<String>::decode(item, None)?
        };
        let families = crate::data::source::collect_source(
            selections
                .iter()
                .map(|selection| FontFamily::parse_selection(selection)),
        )?;
        Self::new(families)
    }
}

choice!(TextWeight {Normal=>"normal",Semibold=>"semibold",Bold=>"bold"});
choice!(TextAlignment {Start=>"start",Center=>"center",End=>"end"});
impl TryEncode for LinePattern {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        Ok(match self {
            Self::Solid => Value::from("solid"),
            Self::ShortDash => Value::from("short_dash"),
            Self::MediumDash => Value::from("medium_dash"),
            Self::Dashed => Value::from("dashed"),
            Self::Dashes(dp) => {
                let mut t = InlineTable::new();
                let mut arr = toml_edit::Array::new();
                for &v in dp.lengths() {
                    arr.push(v);
                }
                t.insert("dashes", Value::Array(arr));
                if dp.offset() != 0.0 {
                    t.insert("offset", Value::from(dp.offset()));
                }
                if dp.unit() != crate::style::DashUnit::Px {
                    t.insert("unit", Value::from(dp.unit().as_str()));
                }
                if let Some(gp) = dp.gap_paint() {
                    t.insert("gap_paint", gp.encode_field(writer, "gap_paint")?);
                }
                Value::InlineTable(t)
            }
        })
    }
}

impl Codec for LinePattern {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        let gap_paint = ctx.reference::<crate::style::Paint>();
        grammar::any_of([
            crate::recipe::schema::choices(&["solid", "short_dash", "medium_dash", "dashed"]),
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["dashes"],
                "properties": {
                    "dashes": { "type": "array", "items": { "type": "number", "minimum": 0.0 } },
                    "offset": { "type": "number" },
                    "unit": { "type": "string", "enum": ["px", "line_width"] },
                    "gap_paint": gap_paint
                }
            }),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(s) = item.as_str() {
            return match s {
                "solid" => Ok(Self::Solid),
                "short_dash" => Ok(Self::ShortDash),
                "medium_dash" => Ok(Self::MediumDash),
                "dashed" => Ok(Self::Dashed),
                _ => Err(invalid(
                    "expected solid, short_dash, medium_dash, or dashed",
                )),
            };
        }
        let table = item
            .as_table_like()
            .ok_or_else(|| invalid("expected line pattern string or dashes table"))?;
        for (k, _) in table.iter() {
            if !matches!(k, "dashes" | "offset" | "unit" | "gap_paint") {
                return Err(invalid(format!("unknown line pattern field {k:?}")));
            }
        }
        let arr = table
            .get("dashes")
            .and_then(Item::as_array)
            .ok_or_else(|| invalid("line pattern table requires array field `dashes`"))?;
        let mut lengths = Vec::with_capacity(arr.len());
        for v in arr {
            #[allow(
                clippy::cast_precision_loss,
                reason = "TOML integer dash lengths convert to CSS pixel f64"
            )]
            let n = v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .ok_or_else(|| invalid("dash length must be numeric"))?;
            lengths.push(n);
        }
        let offset = table
            .get("offset")
            .map(|it| {
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "TOML integer dash offset converts to CSS pixel f64"
                )]
                it.as_float()
                    .or_else(|| it.as_integer().map(|i| i as f64))
                    .ok_or_else(|| invalid("dash offset must be numeric"))
            })
            .transpose()?
            .unwrap_or(0.0);
        let unit = table
            .get("unit")
            .map(|it| {
                it.as_str()
                    .ok_or_else(|| invalid("dash unit must be a string"))
                    .and_then(crate::style::DashUnit::parse_str)
            })
            .transpose()?
            .unwrap_or(crate::style::DashUnit::Px);
        let gap_paint = table
            .get("gap_paint")
            .map(|item| crate::style::Paint::decode(item, None))
            .transpose()?;
        let pat = Self::dashes(lengths, offset)?.dash_unit(unit);
        Ok(match (pat, gap_paint) {
            (Self::Dashes(dp), Some(gp)) => Self::Dashes(Box::new(dp.with_gap_paint(gp))),
            (other, _) => other,
        })
    }
}

pub(crate) const BUILTIN_POINT_SHAPES: [&str; 5] = [
    "circle",
    "square",
    "diamond",
    "triangle_up",
    "triangle_down",
];

pub(crate) fn point_shape_schema(path: serde_json::Value) -> serde_json::Value {
    grammar::any_of([
        grammar::choices(&BUILTIN_POINT_SHAPES),
        grammar::object([("path", path)], &["path"]),
    ])
}

impl Encode for PointShape {
    fn encode(&self) -> Value {
        match self {
            Self::Circle => Value::from("circle"),
            Self::Square => Value::from("square"),
            Self::Diamond => Value::from("diamond"),
            Self::TriangleUp => Value::from("triangle_up"),
            Self::TriangleDown => Value::from("triangle_down"),
            Self::Path(p) => {
                let mut t = InlineTable::new();
                t.insert("path", crate::builder::recipe::overrides::encode_path2d(p));
                Value::from(t)
            }
        }
    }
}

impl Codec for PointShape {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        point_shape_schema(crate::builder::recipe::overrides::path2d_schema(ctx))
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        match item.as_str() {
            Some("circle") => Ok(Self::Circle),
            Some("square") => Ok(Self::Square),
            Some("diamond") => Ok(Self::Diamond),
            Some("triangle_up") => Ok(Self::TriangleUp),
            Some("triangle_down") => Ok(Self::TriangleDown),
            None if item.as_table_like().is_some() => {
                let t = crate::recipe::codec::table(item, &["path"])?;
                let p = crate::builder::recipe::overrides::decode_path2d(
                    t.get("path")
                        .ok_or_else(|| invalid("point_shape table requires 'path'"))?,
                )?;
                Self::path(p)
            }
            _ => Err(invalid(
                "expected one of: circle, square, diamond, triangle_up, triangle_down, or { path = ... }",
            )),
        }
    }
}

record!(TextTheme {
    family=>get_stack[borrow],
    color=>get_color[copy],
    font_size=>get_font_size[copy],
    weight=>get_weight[copy],
    line_height=>get_line_height[copy],
});
record!(RootTextRoles {title=>get_title[borrow],subtitle=>get_subtitle[borrow],caption=>get_caption[borrow]});
record!(AxisTextRoles {axis_title=>get_axis_title[borrow],tick_label=>get_tick_label[borrow]});
record!(GuideTextRoles {legend_title=>get_legend_title[borrow],legend_label=>get_legend_label[borrow]});
record!(CompositionTextRoles {
    facet_header=>get_facet_header[borrow],composition_header=>get_composition_header[borrow],
    text_panel_title=>get_text_panel_title[borrow],body=>get_body[borrow],
});
record!(ContrastTextRoles {light=>get_light[borrow],dark=>get_dark[borrow]});
record!(@construct from_parts; AnnotationTextRoles {
    significance_label=>get_significance_label[borrow],estimate_detail=>get_estimate_detail[borrow],
    waterfall_total=>get_waterfall_total[borrow],point_layer_label=>get_point_layer_label[borrow],
    panel_text=>get_panel_text[borrow],panel_tag=>get_panel_tag[borrow],contrast=>get_contrast[borrow],
});
record!(TypographyTheme {
    root=>get_root[borrow],axes=>get_axes[borrow],guides=>get_guides[borrow],
    composition=>get_composition[borrow],annotations=>get_annotations[borrow],
});
record!(SurfaceTheme {canvas_root=>get_canvas_root[copy],plot_panel=>get_plot_panel[copy]});

const OUTLINE_FIXED: &[grammar::Field] = &[
    grammar::custom("kind", false, |_| grammar::literal("fixed")),
    grammar::optional::<SolidStrokeTheme>("stroke"),
];
const OUTLINE_MAPPED: &[grammar::Field] = &[
    grammar::custom("kind", false, |_| grammar::literal("mapped")),
    grammar::optional::<f64>("width"),
    grammar::optional::<f64>("alpha"),
];
impl Encode for DataOutlineTheme {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        if let Some(outline) = self.fixed_stroke() {
            value.insert("kind", Value::from("fixed"));
            value.insert("stroke", outline.encode());
        } else {
            value.insert("kind", Value::from("mapped"));
            value.insert(
                "width",
                self.mapped_width().expect("mapped outline").encode(),
            );
            value.insert(
                "alpha",
                self.mapped_alpha().expect("mapped outline").encode(),
            );
        }
        value.into()
    }
}

impl Codec for DataOutlineTheme {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::one_of([
            grammar::with(
                grammar::record(ctx, OUTLINE_FIXED),
                grammar::required(&["kind", "stroke"]),
            ),
            grammar::with(
                grammar::record(ctx, OUTLINE_MAPPED),
                grammar::required(&["kind", "width", "alpha"]),
            ),
        ])
    }
    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            grammar::object(
                [
                    ("kind", grammar::literal("fixed")),
                    ("stroke", SolidStrokeTheme::schema_with_default(ctx)),
                ],
                &[],
            ),
            grammar::record(ctx, OUTLINE_MAPPED),
        ])
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let all = table(item, &["kind", "stroke", "width", "alpha"])?;
        let kind = if let Some(kind) = all.get("kind") {
            String::decode(kind, None)?
        } else if let Some(base) = &base {
            if base.fixed_stroke().is_some() {
                "fixed"
            } else {
                "mapped"
            }
            .to_owned()
        } else {
            return Err(invalid("data outline needs a kind"));
        };
        match kind.as_str() {
            "fixed" => {
                let fields = grammar::record_fields(item, OUTLINE_FIXED)?;
                Ok(Self::fixed(field(
                    fields,
                    "stroke",
                    base.as_ref().and_then(|base| base.fixed_stroke().cloned()),
                )?))
            }
            "mapped" => {
                let fields = grammar::record_fields(item, OUTLINE_MAPPED)?;
                Self::mapped(
                    field(fields, "width", base.as_ref().and_then(Self::mapped_width))?,
                    field(fields, "alpha", base.as_ref().and_then(Self::mapped_alpha))?,
                )
            }
            _ => Err(invalid("data outline kind must be fixed or mapped")),
        }
    }
}

choice!(PaletteCapacity {Fixed=>"fixed",Extendable=>"extendable"});

const PALETTE_FIELDS: &[grammar::Field] = &[
    grammar::optional::<PaletteCapacity>("capacity"),
    grammar::optional::<Vec<OpaqueColor>>("colors"),
];

impl Encode for QualitativePalette {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        value.insert("capacity", self.capacity().encode());
        value.insert("colors", array(self.colors()));
        value.into()
    }
}

impl Codec for QualitativePalette {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, PALETTE_FIELDS),
            grammar::required(&grammar::names(PALETTE_FIELDS)),
        )
    }
    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, PALETTE_FIELDS)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, PALETTE_FIELDS)?;
        let policy: PaletteCapacity = field(fields, "capacity", base.as_ref().map(Self::capacity))?;
        let colors: Vec<OpaqueColor> = field(
            fields,
            "colors",
            base.as_ref().map(|base| base.colors().to_vec()),
        )?;
        match policy {
            PaletteCapacity::Fixed => Self::fixed(colors),
            PaletteCapacity::Extendable => Self::extendable(colors),
        }
    }
}

impl Encode for AccentPalette {
    fn encode(&self) -> Value {
        array(self.seeds())
    }
}

impl Codec for AccentPalette {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.reference::<Vec<OpaqueColor>>()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::new(Vec::<OpaqueColor>::decode(item, None)?)
    }
}

record!(ColorStop {offset=>offset[copy],color=>color[copy]});

choice!(ColorSpace {
    Srgb => "srgb",
    SrgbLinear => "srgb_linear",
    Hsl => "hsl",
    Hsv => "hsv",
    Hsluv => "hsluv",
    Oklab => "oklab",
    Oklch => "oklch",
    CieLab => "cielab",
    CieLch => "cielch",
    DisplayP3 => "display_p3"
});
choice!(HueDirection {
    Shorter => "shorter",
    Longer => "longer",
    Increasing => "increasing",
    Decreasing => "decreasing"
});
choice!(GamutPolicy {
    ReduceChroma => "reduce_chroma",
    ClipRgb => "clip_rgb",
    Error => "error"
});

const SEQ_GRADIENT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Vec<ColorStop>>("stops"),
    grammar::optional::<ColorSpace>("space"),
    grammar::optional::<HueDirection>("hue_direction"),
    grammar::optional::<GamutPolicy>("gamut"),
    grammar::optional::<bool>("cyclic"),
];

const DIV_GRADIENT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<Vec<ColorStop>>("stops"),
    grammar::optional::<ColorSpace>("space"),
    grammar::optional::<HueDirection>("hue_direction"),
    grammar::optional::<GamutPolicy>("gamut"),
];

impl Encode for SequentialGradient {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        value.insert("stops", array(self.stops()));
        if self.space() != ColorSpace::Oklab {
            value.insert("space", self.space().encode());
        }
        if self.hue_direction() != HueDirection::Shorter {
            value.insert("hue_direction", self.hue_direction().encode());
        }
        if self.gamut() != GamutPolicy::ReduceChroma {
            value.insert("gamut", self.gamut().encode());
        }
        if self.is_cyclic() {
            value.insert("cyclic", Value::from(true));
        }
        value.into()
    }
}

impl Codec for SequentialGradient {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, SEQ_GRADIENT_FIELDS),
            grammar::required(&["stops"]),
        )
    }
    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, SEQ_GRADIENT_FIELDS)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, SEQ_GRADIENT_FIELDS)?;
        let stops: Vec<ColorStop> =
            field(fields, "stops", base.as_ref().map(|b| b.stops().to_vec()))?;
        let space: ColorSpace = field(
            fields,
            "space",
            Some(base.as_ref().map_or(ColorSpace::Oklab, Self::space)),
        )?;
        let hue_direction: HueDirection = field(
            fields,
            "hue_direction",
            Some(
                base.as_ref()
                    .map_or(HueDirection::Shorter, Self::hue_direction),
            ),
        )?;
        let gamut: GamutPolicy = field(
            fields,
            "gamut",
            Some(base.as_ref().map_or(GamutPolicy::ReduceChroma, Self::gamut)),
        )?;
        let cyclic: bool = field(
            fields,
            "cyclic",
            Some(base.as_ref().is_some_and(Self::is_cyclic)),
        )?;
        Self::with_options(stops, space, hue_direction, gamut, cyclic)
    }
}

impl Encode for DivergingGradient {
    fn encode(&self) -> Value {
        let mut value = InlineTable::new();
        value.insert("stops", array(self.stops()));
        if self.space() != ColorSpace::Oklab {
            value.insert("space", self.space().encode());
        }
        if self.hue_direction() != HueDirection::Shorter {
            value.insert("hue_direction", self.hue_direction().encode());
        }
        if self.gamut() != GamutPolicy::ReduceChroma {
            value.insert("gamut", self.gamut().encode());
        }
        value.into()
    }
}

impl Codec for DivergingGradient {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, DIV_GRADIENT_FIELDS),
            grammar::required(&["stops"]),
        )
    }
    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, DIV_GRADIENT_FIELDS)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, DIV_GRADIENT_FIELDS)?;
        let stops: Vec<ColorStop> =
            field(fields, "stops", base.as_ref().map(|b| b.stops().to_vec()))?;
        let space: ColorSpace = field(
            fields,
            "space",
            Some(base.as_ref().map_or(ColorSpace::Oklab, Self::space)),
        )?;
        let hue_direction: HueDirection = field(
            fields,
            "hue_direction",
            Some(
                base.as_ref()
                    .map_or(HueDirection::Shorter, Self::hue_direction),
            ),
        )?;
        let gamut: GamutPolicy = field(
            fields,
            "gamut",
            Some(base.as_ref().map_or(GamutPolicy::ReduceChroma, Self::gamut)),
        )?;
        Self::with_options(stops, space, hue_direction, gamut)
    }
}
record!(FrameSides {
    top => get_top [copy],
    right => get_right [copy],
    bottom => get_bottom [copy],
    left => get_left [copy],
});

record!(try FrameTheme {
    sides => get_sides [borrow],
    stroke => get_stroke [borrow],
});

choice!(TickDirection {
    Outward => "outward",
    Inward => "inward",
    Both => "both",
});

const TICK_THEME_FIELDS: &[grammar::Field] = &[
    grammar::optional::<StrokeTheme>("stroke"),
    grammar::optional::<u32>("length"),
    grammar::optional::<TickDirection>("x_major_direction"),
    grammar::optional::<TickDirection>("x_minor_direction"),
    grammar::optional::<TickDirection>("y_major_direction"),
    grammar::optional::<TickDirection>("y_minor_direction"),
];

const TICK_THEME_INHERITED_FIELDS: &[grammar::Field] = &[
    grammar::custom("stroke", false, StrokeTheme::schema_with_default),
    grammar::optional::<u32>("length"),
    grammar::optional::<TickDirection>("x_major_direction"),
    grammar::optional::<TickDirection>("x_minor_direction"),
    grammar::optional::<TickDirection>("y_major_direction"),
    grammar::optional::<TickDirection>("y_minor_direction"),
];

impl TryEncode for TickTheme {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut record = InlineTable::new();
        record.insert(
            "stroke",
            self.get_stroke()
                .encode_field(writer.as_deref_mut(), "stroke")?,
        );
        record.insert("length", self.get_length().encode_field(writer, "length")?);
        if self.get_x_major_direction() != TickDirection::Outward {
            record.insert("x_major_direction", self.get_x_major_direction().encode());
        }
        if self.get_x_minor_direction() != TickDirection::Outward {
            record.insert("x_minor_direction", self.get_x_minor_direction().encode());
        }
        if self.get_y_major_direction() != TickDirection::Outward {
            record.insert("y_major_direction", self.get_y_major_direction().encode());
        }
        if self.get_y_minor_direction() != TickDirection::Outward {
            record.insert("y_minor_direction", self.get_y_minor_direction().encode());
        }
        Ok(record.into())
    }
}

impl Codec for TickTheme {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::with(
            grammar::record(ctx, TICK_THEME_FIELDS),
            grammar::required(&["stroke", "length"]),
        )
    }

    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        ctx.named(
            &format!("Inherited<{}>", std::any::type_name::<Self>()),
            |ctx| grammar::record(ctx, TICK_THEME_INHERITED_FIELDS),
        )
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, TICK_THEME_FIELDS)?;
        let stroke: StrokeTheme = field(
            fields,
            "stroke",
            base.as_ref().map(|value| value.get_stroke().clone()),
        )?;
        let length: u32 = field(fields, "length", base.as_ref().map(Self::get_length))?;
        let x_major_direction: TickDirection = field(
            fields,
            "x_major_direction",
            Some(
                base.as_ref()
                    .map_or(TickDirection::Outward, Self::get_x_major_direction),
            ),
        )?;
        let x_minor_direction: TickDirection = field(
            fields,
            "x_minor_direction",
            Some(
                base.as_ref()
                    .map_or(TickDirection::Outward, Self::get_x_minor_direction),
            ),
        )?;
        let y_major_direction: TickDirection = field(
            fields,
            "y_major_direction",
            Some(
                base.as_ref()
                    .map_or(TickDirection::Outward, Self::get_y_major_direction),
            ),
        )?;
        let y_minor_direction: TickDirection = field(
            fields,
            "y_minor_direction",
            Some(
                base.as_ref()
                    .map_or(TickDirection::Outward, Self::get_y_minor_direction),
            ),
        )?;
        Self::from_parts(
            stroke,
            length,
            x_major_direction,
            x_minor_direction,
            y_major_direction,
            y_minor_direction,
        )
    }
}

record!(AxisSpacing {
    x_tick_label_gap => get_x_tick_label_gap [borrow],
    y_tick_label_gap => get_y_tick_label_gap [borrow],
    x_title_tick_label_gap => get_x_title_tick_label_gap [borrow],
    x_title_without_tick_labels_gap => get_x_title_without_tick_labels_gap [borrow],
    y_title_tick_label_gap => get_y_title_tick_label_gap [borrow],
    y_title_edge_padding => get_y_title_edge_padding [borrow],
});

record!(try AxisTheme {
    frame => get_frame [optional],
    cell_frame => get_cell_frame [optional],
    ticks => get_ticks [optional],
    grid => get_grid [optional],
    spacing => get_spacing [borrow],
});

record!(@construct from_parts; LegendSpacing {
    padding => get_padding [borrow],
    key_width => get_key_width [borrow],
    key_label_gap => get_key_label_gap [borrow],
    outside_gap => get_outside_gap [borrow],
    shared_gap => get_shared_gap [borrow],
    entry_gap => get_entry_gap [borrow],
    title_gap => get_title_gap [borrow],
    section_gap => get_section_gap [borrow],
    glyph_edge_padding => get_glyph_edge_padding [borrow],
    inside_inset => get_inside_inset [borrow],
    outside_inset => get_outside_inset [borrow],
});

record!(@construct from_parts; GradientLengths {
    minimum => get_minimum [borrow],
    preferred => get_preferred [borrow],
    thickness => get_thickness [optional],
    heatmap_fraction => get_heatmap_fraction [optional_copy],
});

record!(LegendFrameTheme {
    fill => get_fill [copy],
    outline => get_outline [optional],
    radius => get_radius [borrow],
});

record!(@construct from_parts; LegendTheme {
    spacing => get_spacing [borrow],
    gradient_lengths => get_gradient_lengths [borrow],
    frame => get_frame [optional],
    colorbar_tick_direction => get_colorbar_tick_direction [optional_copy],
});

record!(RootTitleSpacing {
    title_subtitle_gap => get_title_subtitle_gap [borrow],
    title_block_to_content_clearance => get_title_block_to_content_clearance [borrow],
    caption_to_content_clearance => get_caption_to_content_clearance [borrow],
});

record!(TextPanelSpacing {
    padding => get_padding [borrow],
    gap => get_gap [borrow],
});

record!(HeaderSpacing {
    column_header_padding => get_column_header_padding [borrow],
    row_header_padding => get_row_header_padding [borrow],
    row_title_padding => get_row_title_padding [borrow],
});

record!(FacetStripSpacing {
    padding => get_padding [borrow],
    content_clearance => get_content_clearance [borrow],
});

record!(CompositionTheme {
    root_title_alignment => get_root_title_alignment [copy],
    root_subtitle_alignment => get_root_subtitle_alignment [optional_copy],
    root_caption_alignment => get_root_caption_alignment [copy],
    root_title_block => get_root_title_block [borrow],
    root_padding => get_root_padding [borrow],
    panel_edge_clearance => get_panel_edge_clearance [borrow],
    text_panel => get_text_panel [borrow],
    facet_gap => get_facet_gap [borrow],
    canvas_grid_gap => get_canvas_grid_gap [borrow],
    matrix_gap => get_matrix_gap [borrow],
    marginal_gap => get_marginal_gap [borrow],
    headers => get_headers [borrow],
    facet_strip => get_facet_strip [borrow],
});

record!(SizedPointTheme {
    appearance => get_appearance [borrow],
    radius => get_radius [copy],
});

record!(SupplementalPointTheme {
    radius => get_radius [copy],
    fill_alpha => get_fill_alpha [copy],
});

record!(PointRadii {
    scatter => get_scatter [copy],
    path => get_path [copy],
    trajectory => get_trajectory [copy],
    regression => get_regression [copy],
    qq => get_qq [copy],
    marginal => get_marginal [copy],
    matrix => get_matrix [copy],
    interval_estimate => get_interval_estimate [copy],
    dumbbell => get_dumbbell [copy],
    interaction => get_interaction [copy],
    beeswarm => get_beeswarm [copy],
    box_flier => get_box_flier [copy],
});

record!(PointRoles {
    primary => get_primary [borrow],
    raw_overlay => get_raw_overlay [borrow],
    mandatory_strip => get_mandatory_strip [borrow],
    radii => get_radii [borrow],
    supplemental => get_supplemental [borrow],
});

record!(BodyFillRoles {
    bar_body => get_bar_body [borrow],
    box_body => get_box_body [borrow],
    violin_body => get_violin_body [borrow],
    inner_summary => get_inner_summary [borrow],
    histogram_bin => get_histogram_bin [borrow],
    waterfall_bar => get_waterfall_bar [borrow],
});

record!(BandFillRoles {
    line_band => get_line_band [borrow],
    regression_band => get_regression_band [borrow],
});

record!(DensityFillRoles {
    density_area => get_density_area [borrow],
    marginal_density => get_marginal_density [borrow],
    matrix_density => get_matrix_density [borrow],
});

record!(FillRoles {
    bodies => get_bodies [borrow],
    bands => get_bands [borrow],
    densities => get_densities [borrow],
});

record!(try DataLineRoles {
    series_line => get_series_line [borrow],
    path_line => get_path_line [borrow],
    density_line => get_density_line [borrow],
    interaction_interval => get_interaction_interval [borrow],
    interaction_connector => get_interaction_connector [borrow],
});

record!(NeutralPaintRoles {
    path => get_path [copy],
    box_flier => get_box_flier [copy],
});

record!(try ReferenceStrokeRoles {
    bar_zero => get_bar_zero [borrow],
    waterfall_reference => get_waterfall_reference [borrow],
    beeswarm_reference => get_beeswarm_reference [borrow],
    point_interval_reference => get_point_interval_reference [borrow],
    estimate_reference => get_estimate_reference [borrow],
    qq_reference => get_qq_reference [borrow],
});

record!(try ConnectorStrokeRoles {
    waterfall_connector => get_waterfall_connector [borrow],
    dumbbell_connector => get_dumbbell_connector [borrow],
});

record!(try SummaryStrokeRoles {
    uncertainty => get_uncertainty [borrow],
    summary => get_summary [borrow],
    estimate_interval => get_estimate_interval [borrow],
    median => get_median [borrow],
});

record!(try CurveStrokeRoles {
    histogram_curve => get_histogram_curve [borrow],
    histogram_rug => get_histogram_rug [borrow],
    regression_fit => get_regression_fit [borrow],
});

record!(try StrokeRoles {
    references => get_references [borrow],
    connectors => get_connectors [borrow],
    summaries => get_summaries [borrow],
    curves => get_curves [borrow],
});

record!(try CellMarkRoles {
    fill_alpha => get_fill_alpha [copy],
    cell_outline => get_cell_outline [optional],
    missing_fill => get_missing_fill [copy],
    missing_row_outline => get_missing_row_outline [optional],
    missing_key_outline => get_missing_key_outline [optional],
    missing_cross => get_missing_cross [borrow],
    missing_cross_inset => get_missing_cross_inset [borrow],
});

record!(CategoryMarkGeometry {
    vertical_body_breadth => get_vertical_body_breadth [borrow],
    horizontal_body_breadth => get_horizontal_body_breadth [borrow],
    vertical_group_span => get_vertical_group_span [borrow],
    horizontal_group_span => get_horizontal_group_span [borrow],
    uncertainty_cap_ratio => get_uncertainty_cap_ratio [borrow],
});

record!(MarkExtentTheme {
    categories => get_categories [borrow],
    waterfall_body_category_breadth => get_waterfall_body_category_breadth [borrow],
    point_interval_cap_half_height => get_point_interval_cap_half_height [copy],
    sampled_rug_height => get_sampled_rug_height [borrow],
    marginal_density_fraction => get_marginal_density_fraction [borrow],
    matrix_density_fraction => get_matrix_density_fraction [borrow],
});

record!(try MarkTheme {
    accents => get_accents [borrow],
    points => get_points [borrow],
    fills => get_fills [borrow],
    data_lines => get_data_lines [borrow],
    neutral_paints => get_neutral_paints [borrow],
    strokes => get_strokes [borrow],
    cells => get_cells [borrow],
    extents => get_extents [borrow],
});

record!(SignificanceGeometry {
    bracket_stroke => get_bracket_stroke [borrow],
    label_gap => get_label_gap [borrow],
    tick_height => get_tick_height [borrow],
    data_gap => get_data_gap [borrow],
    level_step => get_level_step [borrow],
    panel_padding => get_panel_padding [borrow],
    attached_extra_clearance => get_attached_extra_clearance [borrow],
});

record!(CellAnnotationGeometry {
    highlight_outline => get_highlight_outline [borrow],
    value_padding => get_value_padding [borrow],
    null_row_padding => get_null_row_padding [borrow],
});

record!(EstimateAnnotationGeometry {
    panel_inset => get_panel_inset [borrow],
    guide_clearance => get_guide_clearance [borrow],
    numeric_label_gap => get_numeric_label_gap [borrow],
});

record!(ValueShelfSpacing {
    padding => get_padding [borrow],
    gap => get_gap [borrow],
    row_gap => get_row_gap [borrow],
});

record!(try TextFrameTheme {
    padding => get_padding [borrow],
    fill => get_fill [optional],
    stroke => get_stroke [optional],
});

record!(try AnnotationTheme {
    significance => get_significance [borrow],
    cells => get_cells [borrow],
    estimates => get_estimates [borrow],
    point_label_gap => get_point_label_gap [borrow],
    panel_text_padding => get_panel_text_padding [borrow],
    waterfall_shelf => get_waterfall_shelf [borrow],
    planning_backdrop => get_planning_backdrop [copy],
    text_frame => get_text_frame [borrow],
    label_leader => get_label_leader [borrow],
});

record!(try StrokeTheme {
    color => get_color [copy],
    width => get_width [copy],
    pattern => get_pattern [copy],
});

record!(SolidStrokeTheme {
    color => get_color [copy],
    width => get_width [copy],
});

record!(OutlineTheme {
    color => get_color [copy],
    width => get_width [copy],
});

record!(PointOutlineTheme {
    color => get_color [copy],
    width_ratio => get_width_ratio [borrow],
});

record!(DataFillTheme {
    fill_alpha => get_fill_alpha [copy],
    outline => get_outline [optional],
});

record!(FixedFillTheme {
    color => get_color [copy],
    outline => get_outline [optional],
});

record!(PointTheme {
    fill_alpha => get_fill_alpha [copy],
    shape => get_shape [copy],
    outline => get_outline [optional],
});

record!(try DataLineTheme {
    width => get_width [copy],
    alpha => get_alpha [copy],
    pattern => get_pattern [copy],
});

const COLOR_SCALES_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<QualitativePalette>("qualitative"),
    grammar::mandatory::<SequentialGradient>("sequential"),
    grammar::mandatory::<DivergingGradient>("diverging"),
    grammar::optional::<bool>("sequential_explicit"),
    grammar::optional::<bool>("diverging_explicit"),
];

impl Encode for ColorScales {
    fn encode(&self) -> Value {
        let mut record = InlineTable::new();
        record.insert("qualitative", self.get_qualitative().encode());
        record.insert("sequential", self.get_sequential().encode());
        record.insert("diverging", self.get_diverging().encode());
        record.insert(
            "sequential_explicit",
            self.sequential_is_explicit().encode(),
        );
        record.insert("diverging_explicit", self.diverging_is_explicit().encode());
        record.into()
    }
}

impl Codec for ColorScales {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, COLOR_SCALES_FIELDS)
    }

    fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
        ctx.named(
            &format!("Inherited<{}>", std::any::type_name::<Self>()),
            |ctx| {
                grammar::object(
                    [
                        (
                            "qualitative",
                            grammar::inherited_borrowed(ctx, Self::get_qualitative),
                        ),
                        (
                            "sequential",
                            grammar::inherited_borrowed(ctx, Self::get_sequential),
                        ),
                        (
                            "diverging",
                            grammar::inherited_borrowed(ctx, Self::get_diverging),
                        ),
                        (
                            "sequential_explicit",
                            grammar::inherited_getter(ctx, Self::sequential_is_explicit),
                        ),
                        (
                            "diverging_explicit",
                            grammar::inherited_getter(ctx, Self::diverging_is_explicit),
                        ),
                    ],
                    &[],
                )
            },
        )
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, COLOR_SCALES_FIELDS)?;
        let base_ref = base.as_ref();
        let qualitative = field(
            fields,
            "qualitative",
            base_ref.map(|value| value.get_qualitative().clone()),
        )?;
        let sequential_present = fields.get("sequential").is_some();
        let sequential = field(
            fields,
            "sequential",
            base_ref.map(|value| value.get_sequential().clone()),
        )?;
        let diverging_present = fields.get("diverging").is_some();
        let diverging = field(
            fields,
            "diverging",
            base_ref.map(|value| value.get_diverging().clone()),
        )?;
        let sequential_explicit = if fields.get("sequential_explicit").is_some() {
            field(fields, "sequential_explicit", None)?
        } else if sequential_present {
            true
        } else {
            base_ref.is_some_and(ColorScales::sequential_is_explicit)
        };
        let diverging_explicit = if fields.get("diverging_explicit").is_some() {
            field(fields, "diverging_explicit", None)?
        } else if diverging_present {
            true
        } else {
            base_ref.is_some_and(ColorScales::diverging_is_explicit)
        };
        Ok(Self::from_parts(
            qualitative,
            sequential,
            diverging,
            sequential_explicit,
            diverging_explicit,
        ))
    }
}

// The author can start from any actual built-in Theme, including a
// complete custom value expressed as a matching preset plus all fields.
type Preset = (&'static str, fn() -> Theme);
const PRESETS: [Preset; 4] = [
    ("publication", Theme::publication),
    ("nature", Theme::nature),
    ("science", Theme::science),
    ("chi", Theme::chi),
];

fn same_theme(left: &Theme, right: &Theme) -> bool {
    left == right
        && left
            .typography()
            .roles()
            .into_iter()
            .zip(right.typography().roles())
            .all(|(left, right)| {
                left.get_stack()
                    .families()
                    .iter()
                    .map(FontFamily::selection)
                    .eq(right
                        .get_stack()
                        .families()
                        .iter()
                        .map(FontFamily::selection))
            })
}

const THEME_FIELDS: &[grammar::Field] = &[
    grammar::custom("preset", false, |_| {
        grammar::choices(&PRESETS.iter().map(|(name, _)| *name).collect::<Vec<_>>())
    }),
    grammar::custom("surfaces", false, SurfaceTheme::schema_with_default),
    grammar::custom("typography", false, TypographyTheme::schema_with_default),
    grammar::custom("axes", false, AxisTheme::schema_with_default),
    grammar::custom("legend", false, LegendTheme::schema_with_default),
    grammar::custom("composition", false, CompositionTheme::schema_with_default),
    grammar::custom("marks", false, MarkTheme::schema_with_default),
    grammar::custom("annotations", false, AnnotationTheme::schema_with_default),
    grammar::custom("color_scales", false, ColorScales::schema_with_default),
];

impl TryEncode for Theme {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut value = InlineTable::new();
        if let Some((name, _)) = PRESETS
            .iter()
            .find(|(_, preset)| same_theme(self, &preset()))
        {
            value.insert("preset", Value::from(*name));
        } else {
            // Every component, including both annotation roles, is encoded
            // below, so any preset can provide the construction baseline.
            value.insert("preset", Value::from("publication"));
            value.insert("surfaces", self.surfaces().encode());
            value.insert("typography", self.typography().encode());
            value.insert(
                "axes",
                self.axes().encode_field(writer.as_deref_mut(), "axes")?,
            );
            value.insert("legend", self.legend().encode());
            value.insert("composition", self.composition().encode());
            value.insert(
                "marks",
                self.marks().encode_field(writer.as_deref_mut(), "marks")?,
            );
            value.insert(
                "annotations",
                self.annotations().encode_field(writer, "annotations")?,
            );
            value.insert("color_scales", self.color_scales().encode());
        }
        Ok(value.into())
    }
}

impl Codec for Theme {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, THEME_FIELDS)
    }

    fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, THEME_FIELDS)?;
        let initial = if let Some(preset) = fields.get("preset") {
            let name = String::decode(preset, None)?;
            let (_, constructor) = PRESETS
                .iter()
                .find(|(value, _)| *value == name)
                .ok_or_else(|| invalid(format!("unknown theme preset {name:?}")))?;
            constructor()
        } else {
            base.unwrap_or_else(Theme::publication)
        };
        Self::new(
            field(fields, "surfaces", Some(initial.surfaces().clone()))?,
            field(fields, "typography", Some(initial.typography().clone()))?,
            field(fields, "axes", Some(initial.axes().clone()))?,
            field(fields, "legend", Some(initial.legend().clone()))?,
            field(fields, "composition", Some(initial.composition().clone()))?,
            field(fields, "marks", Some(initial.marks().clone()))?,
            field(fields, "annotations", Some(initial.annotations().clone()))?,
            field(fields, "color_scales", Some(initial.color_scales().clone()))?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_point_shapes_roundtrip_through_recipe_codec() -> Result<()> {
        for (shape, name) in [
            (PointShape::Circle, "circle"),
            (PointShape::Square, "square"),
            (PointShape::Diamond, "diamond"),
            (PointShape::TriangleUp, "triangle_up"),
            (PointShape::TriangleDown, "triangle_down"),
        ] {
            let encoded = shape.encode();
            assert_eq!(encoded.as_str(), Some(name));
            let item = Item::Value(encoded);
            assert_eq!(PointShape::decode(&item, None)?, shape);
        }
        Ok(())
    }
}
