//! Match section, label and glyph roles in declaration order. Routes and
//! image inputs stay with the receiver, as do prose and numeric examples.
use super::content::style::Referenced;
use super::{
    field, g, group_schema, group_value, indexed, invalid, nonempty, optional, read_group,
    symbol_value, table, Codec, Guide, GuideSource, InlineTable, Item, Legend, LegendBody,
    LegendEntry, LegendEntryContent, LegendGroup, LegendSource, LegendSymbol, NumericFormat,
    Orientation, ProseStyle, Result, Schema, Scope, Shape, SymbolStyle, Value,
};
use crate::{guides::LegendKind, numeric::format::NumericFormatStyle, scales::AlphaMapping};
use std::sync::Arc;

pub(crate) struct GuideStyle(Appearance);
enum Appearance {
    Shared,
    FromPanel,
    Groups(Vec<GroupStyle>),
    Symbol(SymbolStyle),
}
pub(super) struct EntryStyle {
    label: ProseStyle,
    symbol: SymbolStyle,
}
pub(super) struct GroupStyle {
    title: Option<ProseStyle>,
    orientation: Orientation,
    format: Option<NumericFormatStyle>,
    body: Body,
}
enum Body {
    Entries(Vec<Referenced<EntryStyle>>),
    Swatches(LegendGroup, Vec<ProseStyle>),
    Colorbar(LegendGroup),
    Alpha(LegendGroup),
}

impl Codec for EntryStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        g::object(
            [
                ("label", ctx.reference::<ProseStyle>()),
                ("symbol", ctx.reference::<SymbolStyle>()),
            ],
            &["label", "symbol"],
        )
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = table(item, &["label", "symbol"])?;
        Ok(Self {
            label: field(t, "label", None)?,
            symbol: field(t, "symbol", None)?,
        })
    }
}

impl EntryStyle {
    pub(super) fn apply(self, target: &mut LegendEntry) -> Result<()> {
        let LegendEntryContent::Authored { label, symbol } = &mut target.content else {
            return Err(invalid("expected an authored legend entry"));
        };
        self.label.apply(Arc::make_mut(label), "label")?;
        self.symbol.apply(symbol)
    }
}

impl Codec for GroupStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        group_schema(ctx, Scope::Style)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::read(item, Scope::Style)
    }
}
impl GroupStyle {
    pub(super) fn read(item: &Item, scope: Scope) -> Result<Self> {
        let (kind, t) = read_group(item, scope)?;
        let default = if kind == "swatches" {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        };
        let orientation = field(t, "orientation", Some(default))?;
        let format = t
            .get("format")
            .map(NumericFormat::from_style_value)
            .transpose()?;
        let validate = |mut group: LegendGroup| -> Result<LegendGroup> {
            if let Some(style) = &format {
                group = group.format(style.format.clone());
            }
            group = group.orientation(orientation);
            group.validate()?;
            Ok(group)
        };
        let body = match kind {
            "entries" => {
                let entries: Vec<_> = if matches!(scope, Scope::ContentStyle) {
                    field(t, "entries", None)?
                } else {
                    field::<Vec<EntryStyle>>(t, "entries", None)?
                        .into_iter()
                        .map(Referenced::Authored)
                        .collect()
                };
                if entries.is_empty() || orientation != Orientation::Vertical {
                    return Err(invalid("expected nonempty vertical legend entries"));
                }
                Body::Entries(entries)
            }
            "swatches" => {
                let colors: Vec<crate::Color> = field(t, "swatches", None)?;
                let labels: Vec<ProseStyle> = field(t, "labels", Some(Vec::new()))?;
                if !labels.is_empty() && colors.len() != labels.len() {
                    return Err(invalid("expected one label role per swatch"));
                }
                let mut group = LegendGroup::swatches(colors)?;
                if let Some(size) = optional(t, "cell_size")? {
                    group = group.cell_size(size)?;
                }
                Body::Swatches(validate(group)?, labels)
            }
            "colorbar" => Body::Colorbar(validate(LegendGroup::colorbar(field(
                t, "colorbar", None,
            )?)?)?),
            "alpha" => {
                let symbol: SymbolStyle = field(t, "symbol", None)?;
                let mut group =
                    LegendGroup::alpha(field(t, "alpha", None)?, LegendSymbol(symbol.0))?;
                if let Some(part) = optional(t, "component")? {
                    group = group.component(part)?;
                }
                Body::Alpha(validate(group)?)
            }
            _ => unreachable!("known authored group"),
        };
        Ok(Self {
            title: optional(t, "title")?,
            orientation,
            format,
            body,
        })
    }
}

pub(super) fn apply_roles<S, T>(
    styles: Vec<S>,
    targets: &mut [T],
    role: &str,
    apply: impl Fn(S, &mut T) -> Result<()>,
) -> Result<()> {
    if styles.len() != targets.len() {
        return Err(invalid(format!("incompatible legend {role} count")));
    }
    for (i, (style, target)) in styles.into_iter().zip(targets).enumerate() {
        crate::operation::check()?;
        apply(style, target).map_err(|e| e.with_prefix(&format!("{role}[{i}]")))?;
    }
    Ok(())
}

// Match categorical paint by raw key while retaining the receiver's order.
fn matched_mapping(style: &AlphaMapping, receiver: &AlphaMapping) -> Result<AlphaMapping> {
    if let (AlphaMapping::Categorical(values), AlphaMapping::Categorical(target)) =
        (style, receiver)
    {
        let coefficients: std::collections::HashMap<_, _> =
            values.iter().map(|(key, value)| (key, *value)).collect();
        if coefficients.len() != target.len() {
            return Err(invalid("incompatible legend alpha categories"));
        }
        let ordered = crate::data::source::collect_source(target.iter().map(|(key, _)| {
            let value = coefficients
                .get(key)
                .ok_or_else(|| invalid("incompatible legend alpha category key"))?;
            Ok((key.clone(), *value))
        }))?;
        return Ok(AlphaMapping::Categorical(ordered));
    }
    if std::mem::discriminant(style) != std::mem::discriminant(receiver) {
        return Err(invalid("incompatible legend alpha mapping"));
    }
    Ok(style.clone())
}

impl GroupStyle {
    pub(super) fn apply(self, target: &mut LegendGroup) -> Result<()> {
        match (self.title, &mut target.title) {
            (Some(style), Some(title)) => style.apply(Arc::make_mut(title), "title")?,
            (None, None) => {}
            _ => return Err(invalid("incompatible legend title role")),
        }
        let old = target.format.as_deref();
        if self.format.as_ref().and_then(|s| s.format.unit_reference())
            != old.and_then(NumericFormat::unit_reference)
        {
            return Err(invalid("incompatible legend format unit reference"));
        }
        let format = NumericFormat::apply_recipe_style(self.format, old)?;
        match (self.body, &mut target.body) {
            (Body::Entries(styles), LegendBody::Entries(entries)) => {
                apply_roles(
                    styles,
                    Arc::make_mut(entries),
                    "entries",
                    Referenced::<EntryStyle>::apply,
                )?;
            }
            (Body::Swatches(group, labels), LegendBody::Swatches(strip)) => {
                let LegendBody::Swatches(style) = group.body else {
                    unreachable!()
                };
                if strip.colors.len() != style.colors.len() {
                    return Err(invalid("incompatible legend swatch count"));
                }
                apply_roles(
                    labels,
                    Arc::make_mut(&mut strip.labels),
                    "labels",
                    |style, text| style.apply(text, "label"),
                )?;
                strip.colors = style.colors;
                strip.cell_size = style.cell_size;
            }
            (Body::Colorbar(group), LegendBody::Colorbar(_)) => target.body = group.body,
            (Body::Alpha(group), LegendBody::Alpha(alpha)) => {
                let LegendBody::Alpha(style) = group.body else {
                    unreachable!()
                };
                if alpha.component != style.component {
                    return Err(invalid("incompatible legend alpha component"));
                }
                let mapping = matched_mapping(&style.mapping, &alpha.mapping)?;
                let mut symbol = (*alpha.symbol).clone();
                SymbolStyle(style.symbol.0.clone()).apply(&mut symbol)?;
                let mut updated = LegendGroup::alpha(mapping, symbol)?;
                if let Some(index) = alpha.component {
                    updated = updated.component(index)?;
                }
                if let Some(samples) = &alpha.examples {
                    updated = updated.examples(samples.as_slice().iter().copied())?;
                }
                target.body = updated.body;
            }
            _ => return Err(invalid("incompatible legend group role")),
        }
        target.format = format.map(Arc::new);
        target.orientation = self.orientation;
        target.validate()
    }
}

impl Codec for GuideStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of([
            g::object([("shared", g::literal(true))], &["shared"]),
            g::object([("from_panel", g::literal(true))], &["from_panel"]),
            g::object(
                [("groups", nonempty(ctx.reference::<GroupStyle>()))],
                &["groups"],
            ),
            g::object([("symbol", ctx.reference::<SymbolStyle>())], &["symbol"]),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let value = if item.get("shared").is_some() || item.get("from_panel").is_some() {
            let shared = item.get("shared").is_some();
            let key = if shared { "shared" } else { "from_panel" };
            if !field::<bool>(table(item, &[key])?, key, None)? {
                return Err(invalid("expected a guide routing role"));
            }
            if shared {
                Appearance::Shared
            } else {
                Appearance::FromPanel
            }
        } else if item.get("symbol").is_some() {
            Appearance::Symbol(field(table(item, &["symbol"])?, "symbol", None)?)
        } else {
            let groups: Vec<GroupStyle> = field(table(item, &["groups"])?, "groups", None)?;
            if groups.is_empty() {
                return Err(invalid("expected at least one legend group style"));
            }
            Appearance::Groups(groups)
        };
        Ok(Self(value))
    }
}
impl Guide<'_> {
    pub(crate) fn style(&self) -> Result<Value> {
        let mut t = InlineTable::new();
        let (key, value) = match self {
            Self::Legend(legend) => match legend.source() {
                LegendSource::Shared => ("shared", true.into()),
                LegendSource::Panel(_) => ("from_panel", true.into()),
                LegendSource::Groups(groups) => (
                    "groups",
                    indexed(groups, "groups", |group| group_value(group, None, true))?,
                ),
            },
            Self::Symbol(symbol) => ("symbol", symbol_value(symbol, None, true)?),
        };
        t.insert(key, value);
        Ok(t.into())
    }
}
impl GuideStyle {
    pub(crate) fn project(item: &Item) -> Result<Value> {
        Guide::source(&GuideSource::decode(item, None)?)?.style()
    }
    pub(crate) fn apply_legend(self, target: &mut Legend) -> Result<()> {
        match (self.0, &mut target.kind) {
            (Appearance::Shared, LegendKind::Shared)
            | (Appearance::FromPanel, LegendKind::Panel(_)) => Ok(()),
            (Appearance::Groups(groups), LegendKind::Authored(targets)) => {
                apply_roles(groups, Arc::make_mut(targets), "groups", GroupStyle::apply)
            }
            _ => Err(invalid("incompatible legend source role")),
        }
    }
    pub(crate) fn apply_symbol(self, target: &mut LegendSymbol) -> Result<()> {
        let Appearance::Symbol(style) = self.0 else {
            return Err(invalid("expected standalone legend symbol style"));
        };
        style.apply(target)
    }
}
