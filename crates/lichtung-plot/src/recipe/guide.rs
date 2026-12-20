//! Portable native guides. Grid slots and composition content use the same
//! declarations; only a host with an automatic baseline can admit references.
mod content;
mod reference;
mod style;
mod symbol;
pub(crate) use content::style::ContentStyle;
pub(crate) use style::GuideStyle;

use crate::{
    composition::GuideSource,
    coordinates::Orientation,
    guides::{
        Legend, LegendBody, LegendEntry, LegendEntryContent, LegendGroup, LegendRef, LegendSource,
        LegendSymbol,
    },
    layout::PanelPath,
    recipe::{
        boxes,
        capture::Capture,
        codec::{
            array, choice, field, invalid, table, try_array, Codec, Encode, TryEncode, Writer,
        },
        schema::{self as g, Schema},
        style::ProseStyle,
    },
    scales::{AlphaMapping, ContinuousColorScale},
    Color, NumericFormat, Result, Text,
};
use serde_json::{json, Value as Shape};
use symbol::SymbolStyle;
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

choice!(Orientation{Horizontal=>"horizontal",Vertical=>"vertical"});

fn optional<T: Codec>(t: &dyn TableLike, key: &str) -> Result<Option<T>> {
    t.get(key).map(|_| field(t, key, None)).transpose()
}
fn pair<T: Codec>(item: &Item) -> Result<[T; 2]> {
    Vec::<T>::decode(item, None)?
        .try_into()
        .map_err(|_| invalid("expected an ordered pair"))
}
fn nonempty(item: Shape) -> Shape {
    g::with(g::array(item), json!({"minItems":1}))
}
fn indexed<T>(
    values: &[T],
    key: &str,
    mut encode: impl FnMut(&T) -> Result<Value>,
) -> Result<Value> {
    let mut result = Array::new();
    for (i, value) in values.iter().enumerate() {
        crate::operation::check()?;
        result.push(encode(value).map_err(|e| e.with_prefix(&format!("{key}[{i}]")))?);
    }
    Ok(result.into())
}

fn text_value(text: &Text, writer: Writer<'_>, style: bool) -> Result<Value> {
    if style {
        return ProseStyle::capture(text)?.try_encode(None);
    }
    text.validate_recipe_text("legend text")?;
    text.try_encode(writer)
}

fn symbol_value(symbol: &LegendSymbol, writer: Writer<'_>, style: bool) -> Result<Value> {
    if style {
        SymbolStyle::capture(symbol)
    } else {
        symbol.try_encode(writer)
    }
    .map_err(|e| e.with_prefix("symbol"))
}

const ENTRY: &[g::Field] = &[
    g::custom("label", true, Text::recipe_content_schema),
    g::mandatory::<LegendSymbol>("symbol"),
];
const NATIVE: &[g::Field] = &[g::mandatory::<LegendRef>("reference")];

impl Codec for LegendEntry {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of([g::record(ctx, ENTRY), g::record(ctx, NATIVE)])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("reference").is_some() {
            let t = g::record_fields(item, NATIVE)?;
            let reference = field::<LegendRef>(t, "reference", None)?;
            reference.validate_entry()?;
            return Ok(reference.into());
        }
        let t = g::record_fields(item, ENTRY)?;
        let label = field::<Text>(t, "label", None)?.require_recipe_content("label")?;
        Ok(Self::new(label, field(t, "symbol", None)?))
    }
}
impl TryEncode for LegendEntry {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        entry_value(self, writer, false)
    }
}
fn entry_value(entry: &LegendEntry, mut writer: Writer<'_>, style: bool) -> Result<Value> {
    let mut t = InlineTable::new();
    match &entry.content {
        LegendEntryContent::Authored { label, symbol } => {
            t.insert(
                "label",
                text_value(label, writer.as_deref_mut(), style)
                    .map_err(|e| e.with_prefix("label"))?,
            );
            t.insert("symbol", symbol_value(symbol, writer, style)?);
        }
        LegendEntryContent::Native(reference) => {
            reference.validate_entry()?;
            t.insert("reference", reference.encode_field(writer, "reference")?);
        }
    }
    Ok(t.into())
}

#[derive(Clone, Copy)]
enum Scope {
    Independent,
    Referenced,
    Style,
    ContentStyle,
}

fn group_fields(kind: &str, scope: Scope) -> Result<Vec<g::Field>> {
    let style = matches!(scope, Scope::Style | Scope::ContentStyle);
    let mut fields = vec![
        if style {
            g::optional::<ProseStyle>("title")
        } else {
            g::custom("title", false, Text::recipe_content_schema)
        },
        g::optional::<Orientation>("orientation"),
    ];
    if matches!(kind, "colorbar" | "alpha") {
        fields.push(g::custom(
            "format",
            false,
            if style {
                NumericFormat::style_schema
            } else {
                NumericFormat::schema
            },
        ));
    }
    match kind {
        "entries" => fields.push(match scope {
            Scope::Referenced => g::custom("entries", true, |ctx| {
                nonempty(ctx.reference::<LegendEntry>())
            }),
            Scope::Independent => g::custom("entries", true, |ctx| nonempty(g::record(ctx, ENTRY))),
            Scope::ContentStyle => g::custom("entries", true, |ctx| {
                nonempty(ctx.reference::<content::style::Referenced<style::EntryStyle>>())
            }),
            Scope::Style => g::custom("entries", true, |ctx| {
                nonempty(ctx.reference::<style::EntryStyle>())
            }),
        }),
        "colorbar" => fields.push(g::custom("colorbar", true, |ctx| {
            g::with(
                ctx.reference::<ContinuousColorScale>(),
                json!({
                    "if":{"properties":{"kind":{"enum":["sequential","diverging"]}}},
                    "then":{"required":["domain"],"properties":{"domain":{"not":{"const":false}}}}
                }),
            )
        })),
        "swatches" => fields.extend([
            g::custom("swatches", true, |ctx| nonempty(ctx.reference::<Color>())),
            g::optional::<f64>("cell_size"),
            if style {
                g::optional::<Vec<ProseStyle>>("labels")
            } else {
                g::custom("labels", false, |ctx| {
                    nonempty(Text::recipe_content_schema(ctx))
                })
            },
        ]),
        "alpha" => {
            fields.push(g::custom("alpha", true, |ctx| {
                g::with(ctx.reference::<AlphaMapping>(), g::primitive("object"))
            }));
            fields.push(if style {
                g::mandatory::<SymbolStyle>("symbol")
            } else {
                g::mandatory::<LegendSymbol>("symbol")
            });
            fields.push(g::optional::<usize>("component"));
            if !style {
                fields.push(g::custom("examples", false, |ctx| {
                    nonempty(ctx.reference::<f64>())
                }));
            }
        }
        "reference" if matches!(scope, Scope::Referenced) => return Ok(NATIVE.to_vec()),
        _ => {
            return Err(invalid(
                "expected entries, swatches, colorbar or alpha legend group",
            ))
        }
    }
    Ok(fields)
}

const BODIES: [&str; 4] = ["entries", "swatches", "colorbar", "alpha"];

fn group_schema(ctx: &mut Schema, scope: Scope) -> Shape {
    let mut variants = BODIES
        .into_iter()
        .map(|kind| {
            let shape = g::record(ctx, &group_fields(kind, scope).expect("known body"));
            match kind {
                "entries" | "alpha" => g::with(
                    shape,
                    json!({"properties":{"orientation":{"const":"vertical"}}}),
                ),
                _ => shape,
            }
        })
        .collect::<Vec<_>>();
    if matches!(scope, Scope::Referenced) {
        variants.push(g::record(ctx, NATIVE));
    }
    g::one_of(variants)
}

fn read_group(item: &Item, scope: Scope) -> Result<(&'static str, &dyn TableLike)> {
    let kind = BODIES
        .into_iter()
        .chain(["reference"])
        .find(|key| item.get(key).is_some())
        .ok_or_else(|| invalid("missing legend group body"))?;
    Ok((kind, g::record_fields(item, &group_fields(kind, scope)?)?))
}

impl Codec for LegendGroup {
    fn schema(ctx: &mut Schema) -> Shape {
        group_schema(ctx, Scope::Referenced)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let (kind, t) = read_group(item, Scope::Referenced)?;
        let mut group = match kind {
            "entries" => Self::entries(field::<Vec<LegendEntry>>(t, "entries", None)?)?,
            "colorbar" => Self::colorbar(field(t, "colorbar", None)?)?,
            "swatches" => {
                let mut group = Self::swatches(field::<Vec<Color>>(t, "swatches", None)?)?;
                if let Some(labels) = optional::<Vec<Text>>(t, "labels")? {
                    if labels.iter().any(|label| !label.is_provided()) {
                        return Err(invalid("swatch label requires text content"));
                    }
                    group = group.labels(labels)?;
                }
                if let Some(size) = optional(t, "cell_size")? {
                    group = group.cell_size(size)?;
                }
                group
            }
            "alpha" => {
                let mut group = Self::alpha(field(t, "alpha", None)?, field(t, "symbol", None)?)?;
                if let Some(component) = optional(t, "component")? {
                    group = group.component(component)?;
                }
                if let Some(samples) = optional::<Vec<f64>>(t, "examples")? {
                    group = group.examples(samples)?;
                }
                group
            }
            "reference" => Self::from(field::<LegendRef>(t, "reference", None)?),
            _ => unreachable!("known body"),
        };
        if let Some(orientation) = optional(t, "orientation")? {
            group = group.orientation(orientation);
        }
        if let Some(title) = optional::<Text>(t, "title")? {
            group = group.title(title.require_recipe_content("title")?);
        }
        if let Some(format) = t.get("format") {
            group = group.format(
                NumericFormat::from_recipe_value(format).map_err(|e| e.with_prefix("format"))?,
            );
        }
        group.validate()?;
        Ok(group)
    }
}
impl TryEncode for LegendGroup {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        group_value(self, writer, false)
    }
}
fn group_value(group: &LegendGroup, mut writer: Writer<'_>, style: bool) -> Result<Value> {
    group.validate()?;
    let mut t = InlineTable::new();
    match &group.body {
        LegendBody::Native(reference) => {
            t.insert("reference", reference.encode_field(writer, "reference")?);
            return Ok(t.into());
        }
        LegendBody::Entries(entries) => {
            let values = if style {
                indexed(entries, "entries", |entry| entry_value(entry, None, true))?
            } else {
                try_array(entries, writer.as_deref_mut()).map_err(|e| e.with_prefix("entries"))?
            };
            t.insert("entries", values);
        }
        LegendBody::Colorbar(scale) => {
            if !scale.is_portable() {
                return Err(invalid(
                    "colorbar.normalization callback cannot be serialized",
                ));
            }
            t.insert("colorbar", scale.try_encode(None)?);
        }
        LegendBody::Swatches(strip) => {
            t.insert("swatches", array(&strip.colors));
            if let Some(size) = strip.cell_size {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "Swatches::span bounds the cell width to 2^53 exact quanta"
                )]
                t.insert("cell_size", (size.quanta() as f64 / 1024.).encode());
            }
            if !strip.labels.is_empty() {
                t.insert(
                    "labels",
                    indexed(&strip.labels, "labels", |text| {
                        text_value(text, writer.as_deref_mut(), style)
                    })?,
                );
            }
        }
        LegendBody::Alpha(alpha) => {
            if let AlphaMapping::Categorical(values) = &*alpha.mapping {
                for (key, _) in values {
                    crate::recipe::capture::check_portable_key(key)?;
                }
            }
            t.insert("alpha", alpha.mapping.encode());
            t.insert(
                "symbol",
                symbol_value(&alpha.symbol, writer.as_deref_mut(), style)?,
            );
            if let Some(part) = alpha.component {
                t.insert("component", part.encode());
            }
            if let Some(samples) = alpha.examples.as_ref().filter(|_| !style) {
                t.insert("examples", array(samples.as_slice()));
            }
        }
    }
    t.insert("orientation", group.orientation.encode());
    if let Some(title) = &group.title {
        t.insert(
            "title",
            text_value(title, writer.as_deref_mut(), style).map_err(|e| e.with_prefix("title"))?,
        );
    }
    if let Some(format) = &group.format {
        let value = if style {
            format.style_recipe_value(true)
        } else {
            format.recipe_value(writer)
        };
        t.insert("format", value.map_err(|e| e.with_prefix("format"))?);
    }
    Ok(t.into())
}

impl Codec for Legend {
    fn schema(ctx: &mut Schema) -> Shape {
        let groups = nonempty(ctx.named("AuthoredLegendGroup", |ctx| {
            group_schema(ctx, Scope::Independent)
        }));
        g::one_of([
            g::object([("shared", g::literal(true))], &["shared"]),
            g::object(
                [("from_panel", ctx.reference::<PanelPath>())],
                &["from_panel"],
            ),
            g::object([("groups", groups)], &["groups"]),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("shared").is_some() {
            let t = table(item, &["shared"])?;
            if !field::<bool>(t, "shared", None)? {
                return Err(invalid("expected shared=true"));
            }
            Ok(Self::shared())
        } else if item.get("from_panel").is_some() {
            let t = table(item, &["from_panel"])?;
            Ok(Self::from_panel(field::<PanelPath>(t, "from_panel", None)?))
        } else {
            let t = table(item, &["groups"])?;
            Self::groups(field::<Vec<LegendGroup>>(t, "groups", None)?)
        }
    }
}
impl TryEncode for Legend {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut t = InlineTable::new();
        match self.source() {
            LegendSource::Shared => {
                t.insert("shared", true.into());
            }
            LegendSource::Panel(path) => {
                t.insert("from_panel", path.encode());
            }
            LegendSource::Groups(groups) => {
                t.insert(
                    "groups",
                    try_array(groups, writer).map_err(|e| e.with_prefix("groups"))?,
                );
            }
        }
        Ok(t.into())
    }
}

impl Codec for GuideSource {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of([
            ctx.reference::<Legend>(),
            g::object([("symbol", ctx.reference::<LegendSymbol>())], &["symbol"]),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("symbol").is_some() {
            Ok(Self::Symbol(field(
                table(item, &["symbol"])?,
                "symbol",
                None,
            )?))
        } else {
            Ok(Self::Legend(Legend::decode(item, None)?))
        }
    }
}

pub(crate) enum Guide<'a> {
    Legend(&'a Legend),
    Symbol(&'a LegendSymbol),
}

impl<'a> Guide<'a> {
    pub(crate) fn source(source: &'a GuideSource) -> Result<Self> {
        match source {
            GuideSource::Legend(legend) => Ok(Self::Legend(legend)),
            GuideSource::Symbol(symbol) => Ok(Self::Symbol(symbol)),
            GuideSource::Frozen(_) => Err(invalid("a frozen guide has no portable declaration")),
        }
    }
    pub(crate) fn capture(&self, context: &mut Capture, path: &str) -> Result<Value> {
        boxes::capture(context, |_, writer| match self {
            Self::Legend(legend) => legend.try_encode(writer),
            Self::Symbol(symbol) => {
                let mut t = InlineTable::new();
                t.insert("symbol", symbol.encode_field(writer, "symbol")?);
                Ok(t.into())
            }
        })
        .map_err(|e| e.with_prefix(&format!("{path}.guide")))
    }
}
