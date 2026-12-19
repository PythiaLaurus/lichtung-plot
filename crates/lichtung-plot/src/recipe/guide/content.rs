//! A content plan belongs to an automatic legend owner. Its references
//! address the original baseline, including when the plan is dormant.
pub(super) mod style;
use super::{
    entry_value, field, g, group_schema, group_value, indexed, invalid, nonempty, optional,
    symbol_value, table, text_value, Codec, InlineTable, Item, LegendEntry, LegendGroup, LegendRef,
    LegendSymbol, Result, Schema, Scope, Shape, SymbolStyle, TableLike, Text, TryEncode, Value,
    Writer,
};
use crate::guides::{LegendAnchor, LegendContent, LegendEdit, LegendEditItem, LegendEditKind};
use serde_json::json;

impl Codec for LegendAnchor {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of(
            ["before", "after"].map(|key| g::object([(key, ctx.reference::<LegendRef>())], &[key])),
        )
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("after").is_some() {
            Ok(Self::after(field(table(item, &["after"])?, "after", None)?))
        } else {
            Ok(Self::before(field(
                table(item, &["before"])?,
                "before",
                None,
            )?))
        }
    }
}

impl TryEncode for LegendAnchor {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        let mut row = InlineTable::new();
        let key = if self.is_after() { "after" } else { "before" };
        row.insert(key, self.reference().encode_field(writer, key)?);
        Ok(row.into())
    }
}

fn item_schema<G: Codec, E: Codec>(ctx: &mut Schema) -> Shape {
    g::one_of([
        g::object([("group", ctx.reference::<G>())], &["group"]),
        g::object([("entry", ctx.reference::<E>())], &["entry"]),
    ])
}

impl Codec for LegendEditItem {
    fn schema(ctx: &mut Schema) -> Shape {
        item_schema::<LegendGroup, LegendEntry>(ctx)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("entry").is_some() {
            Ok(Self::Entry(field(table(item, &["entry"])?, "entry", None)?))
        } else {
            Ok(Self::Group(field(table(item, &["group"])?, "group", None)?))
        }
    }
}

fn item_value(item: &LegendEditItem, writer: Writer<'_>, style: bool) -> Result<Value> {
    let mut row = InlineTable::new();
    let (key, value) = match item {
        LegendEditItem::Group(group) => ("group", group_value(group, writer, style)),
        LegendEditItem::Entry(entry) => ("entry", entry_value(entry, writer, style)),
    };
    row.insert(key, value.map_err(|e| e.with_prefix(key))?);
    Ok(row.into())
}

fn edit_schema<I: Codec>(ctx: &mut Schema, style: bool) -> Shape {
    let reference = ctx.reference::<LegendRef>();
    let label = if style {
        ctx.reference::<super::ProseStyle>()
    } else {
        Text::recipe_content_schema(ctx)
    };
    let symbol = if style {
        ctx.reference::<SymbolStyle>()
    } else {
        ctx.reference::<LegendSymbol>()
    };
    let mut shapes = vec![
        g::object(
            [
                ("insert", ctx.reference::<LegendAnchor>()),
                ("items", nonempty(ctx.reference::<I>())),
            ],
            &["insert", "items"],
        ),
        g::object(
            [
                ("replace", reference.clone()),
                ("item", ctx.reference::<I>()),
            ],
            &["replace", "item"],
        ),
        g::with(
            g::object(
                [
                    ("update", reference.clone()),
                    ("label", label),
                    ("symbol", symbol),
                ],
                &["update"],
            ),
            json!({"minProperties":2}),
        ),
    ];
    if !style {
        shapes.push(g::object([("remove", reference.clone())], &["remove"]));
        shapes.push(g::object(
            [("move", reference), ("to", ctx.reference::<LegendAnchor>())],
            &["move", "to"],
        ));
    }
    g::one_of(shapes)
}

impl Codec for LegendEdit {
    fn schema(ctx: &mut Schema) -> Shape {
        edit_schema::<LegendEditItem>(ctx, false)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let edit = if item.get("insert").is_some() {
            let t = table(item, &["insert", "items"])?;
            Self::insert(
                field(t, "insert", None)?,
                field::<Vec<LegendEditItem>>(t, "items", None)?,
            )?
        } else if item.get("remove").is_some() {
            Self::remove(field(table(item, &["remove"])?, "remove", None)?)
        } else if item.get("move").is_some() {
            let t = table(item, &["move", "to"])?;
            Self::move_to(field(t, "move", None)?, field(t, "to", None)?)
        } else if item.get("replace").is_some() {
            let t = table(item, &["replace", "item"])?;
            Self::replace(
                field(t, "replace", None)?,
                field::<LegendEditItem>(t, "item", None)?,
            )
        } else {
            let t = table(item, &["update", "label", "symbol"])?;
            let mut update = Self::update(field(t, "update", None)?);
            if let Some(label) = optional::<Text>(t, "label")? {
                update = update.label(label.require_recipe_content("label")?);
            }
            if let Some(symbol) = optional(t, "symbol")? {
                update = update.symbol(symbol);
            }
            update.into()
        };
        edit.validate()?;
        Ok(edit)
    }
}

fn edit_value(edit: &LegendEdit, mut writer: Writer<'_>, style: bool) -> Result<Value> {
    let mut row = InlineTable::new();
    match &edit.kind {
        LegendEditKind::Insert { anchor, items } => {
            row.insert("insert", anchor.encode_field(None, "insert")?);
            row.insert(
                "items",
                indexed(items, "items", |item| {
                    item_value(item, writer.as_deref_mut(), style)
                })?,
            );
        }
        LegendEditKind::Remove { target } => {
            row.insert("remove", target.encode_field(None, "remove")?);
        }
        LegendEditKind::MoveTo { target, anchor } => {
            row.insert("move", target.encode_field(None, "move")?);
            row.insert("to", anchor.encode_field(None, "to")?);
        }
        LegendEditKind::Replace { target, item } => {
            row.insert("replace", target.encode_field(None, "replace")?);
            row.insert(
                "item",
                item_value(item, writer, style).map_err(|e| e.with_prefix("item"))?,
            );
        }
        LegendEditKind::Update(update) => {
            row.insert("update", update.target.encode_field(None, "update")?);
            if let Some(label) = &update.label {
                row.insert(
                    "label",
                    text_value(label, writer.as_deref_mut(), style)
                        .map_err(|e| e.with_prefix("label"))?,
                );
            }
            if let Some(symbol) = &update.symbol {
                row.insert("symbol", symbol_value(symbol, writer, style)?);
            }
        }
    }
    Ok(row.into())
}

fn content_schema<G: Codec, E: Codec>(ctx: &mut Schema, authored: Shape) -> Shape {
    g::one_of([
        g::object([("replace", nonempty(ctx.reference::<G>()))], &["replace"]),
        g::with(
            g::object(
                [
                    ("prepend", nonempty(authored.clone())),
                    ("append", nonempty(authored)),
                    ("edit", nonempty(ctx.reference::<E>())),
                ],
                &[],
            ),
            json!({"minProperties":1}),
        ),
    ])
}

fn sections(item: &Item) -> Result<&dyn TableLike> {
    let t = if item.get("replace").is_some() {
        table(item, &["replace"])?
    } else {
        table(item, &["prepend", "append", "edit"])?
    };
    if t.is_empty() {
        return Err(invalid("expected a legend content plan"));
    }
    for (key, value) in t.iter() {
        if crate::recipe::codec::array_items(value)
            .map_err(|e| e.with_prefix(key))?
            .len()
            == 0
        {
            return Err(invalid(format!("{key} must not be empty")));
        }
    }
    Ok(t)
}

impl Codec for LegendContent {
    fn schema(ctx: &mut Schema) -> Shape {
        let authored = ctx.named("AuthoredLegendGroup", |ctx| {
            group_schema(ctx, Scope::Independent)
        });
        content_schema::<LegendGroup, LegendEdit>(ctx, authored)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = sections(item)?;
        if let Some(groups) = optional::<Vec<LegendGroup>>(t, "replace")? {
            return Self::replace(groups);
        }
        Self::extend_with_edits(
            field::<Vec<LegendGroup>>(t, "prepend", Some(Vec::new()))?,
            field::<Vec<LegendGroup>>(t, "append", Some(Vec::new()))?,
            field::<Vec<LegendEdit>>(t, "edit", Some(Vec::new()))?,
        )
    }
}

fn has_appearance(edit: &LegendEdit) -> bool {
    !matches!(
        edit.kind,
        LegendEditKind::MoveTo { .. } | LegendEditKind::Remove { .. }
    )
}

impl LegendContent {
    pub(crate) fn capture_content(
        &self,
        fields: &mut InlineTable,
        writer: Writer<'_>,
        path: &str,
    ) -> Result<()> {
        self.write_content(fields, writer, false)
            .map_err(|e| e.with_prefix(&format!("{path}.legend_content")))
    }

    pub(crate) fn capture_content_style(&self, fields: &mut InlineTable) -> Result<()> {
        self.write_content(fields, None, true)
            .map_err(|e| e.with_prefix("legend_content"))
    }

    fn write_content(
        &self,
        fields: &mut InlineTable,
        mut writer: Writer<'_>,
        style: bool,
    ) -> Result<()> {
        if self.is_auto() {
            return Ok(());
        }
        let mut plan = InlineTable::new();
        for (key, groups) in [
            ("prepend", self.prepend_groups()),
            ("append", self.append_groups()),
            ("replace", self.replace_groups().unwrap_or_default()),
        ] {
            if !groups.is_empty() {
                plan.insert(
                    key,
                    indexed(groups, key, |group| {
                        group_value(group, writer.as_deref_mut(), style)
                    })?,
                );
            }
        }
        let mut edits = super::Array::new();
        for (index, edit) in self.edits().iter().enumerate() {
            crate::operation::check()?;
            if !style || has_appearance(edit) {
                edits.push(
                    edit_value(edit, writer.as_deref_mut(), style)
                        .map_err(|e| e.with_prefix(&format!("edit[{index}]")))?,
                );
            }
        }
        if !edits.is_empty() {
            plan.insert("edit", edits.into());
        }
        if !plan.is_empty() {
            fields.insert("legend_content", plan.into());
        }
        Ok(())
    }
}
