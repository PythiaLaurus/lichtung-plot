//! Visual roles of an owner's baseline edits. Structural moves and removals
//! have no appearance. Native selectors identify roles; they are never applied.
use super::super::{
    style::{apply_roles, EntryStyle, GroupStyle},
    ProseStyle, NATIVE,
};
use super::{
    content_schema, edit_schema, field, g, group_schema, has_appearance, invalid, item_schema,
    optional, sections, table, Codec, InlineTable, Item, LegendAnchor, LegendContent, LegendEdit,
    LegendEditItem, LegendEditKind, LegendEntry, LegendGroup, LegendRef, Result, Schema, Scope,
    Shape, SymbolStyle, TableLike,
};
use crate::guides::LegendContentPlan;
use std::sync::Arc;

pub(in crate::recipe::guide) enum Referenced<T> {
    Native(LegendRef),
    Authored(T),
}

impl<T> Referenced<T> {
    fn read(item: &Item, decode: impl FnOnce() -> Result<T>) -> Result<Self> {
        if item.get("reference").is_some() {
            Ok(Self::Native(field(
                g::record_fields(item, NATIVE)?,
                "reference",
                None,
            )?))
        } else {
            decode().map(Self::Authored)
        }
    }
}

impl Codec for Referenced<EntryStyle> {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of([ctx.reference::<EntryStyle>(), g::record(ctx, NATIVE)])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let role = Self::read(item, || EntryStyle::decode(item, None))?;
        if let Self::Native(reference) = &role {
            reference.validate_entry()?;
        }
        Ok(role)
    }
}

impl Referenced<EntryStyle> {
    pub(in crate::recipe::guide) fn apply(self, target: &mut LegendEntry) -> Result<()> {
        match self {
            Self::Native(reference) if target.native_ref() == Some(&reference) => Ok(()),
            Self::Native(_) => Err(invalid("incompatible native entry reference")),
            Self::Authored(style) => style.apply(target),
        }
    }
}

impl Codec for Referenced<GroupStyle> {
    fn schema(ctx: &mut Schema) -> Shape {
        g::one_of([
            group_schema(ctx, Scope::ContentStyle),
            g::record(ctx, NATIVE),
        ])
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::read(item, || GroupStyle::read(item, Scope::ContentStyle))
    }
}

impl Referenced<GroupStyle> {
    fn apply(self, target: &mut LegendGroup) -> Result<()> {
        match self {
            Self::Native(reference) if target.native_ref() == Some(&reference) => Ok(()),
            Self::Native(_) => Err(invalid("incompatible native group reference")),
            Self::Authored(style) => style.apply(target),
        }
    }
}

enum ItemStyle {
    Group(Box<Referenced<GroupStyle>>),
    Entry(Referenced<EntryStyle>),
}

impl Codec for ItemStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        item_schema::<Referenced<GroupStyle>, Referenced<EntryStyle>>(ctx)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("entry").is_some() {
            Ok(Self::Entry(field(table(item, &["entry"])?, "entry", None)?))
        } else {
            Ok(Self::Group(Box::new(field(
                table(item, &["group"])?,
                "group",
                None,
            )?)))
        }
    }
}

impl ItemStyle {
    fn apply(self, target: &mut LegendEditItem) -> Result<()> {
        match (self, target) {
            (Self::Group(style), LegendEditItem::Group(group)) => style.apply(group),
            (Self::Entry(style), LegendEditItem::Entry(entry)) => style.apply(entry),
            _ => Err(invalid("incompatible legend edit item role")),
        }
    }
}

enum EditStyle {
    Insert(LegendAnchor, Vec<ItemStyle>),
    Replace(LegendRef, Box<ItemStyle>),
    Update(LegendRef, Option<ProseStyle>, Option<SymbolStyle>),
}

impl Codec for EditStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        edit_schema::<ItemStyle>(ctx, true)
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.get("insert").is_some() {
            let t = table(item, &["insert", "items"])?;
            let items: Vec<ItemStyle> = field(t, "items", None)?;
            let anchor: LegendAnchor = field(t, "insert", None)?;
            if items.is_empty()
                || items.iter().any(|item| {
                    matches!(item, ItemStyle::Entry(_)) != anchor.reference().selector().is_some()
                })
            {
                return Err(invalid("expected items matching the legend anchor"));
            }
            Ok(Self::Insert(anchor, items))
        } else if item.get("replace").is_some() {
            let t = table(item, &["replace", "item"])?;
            let target: LegendRef = field(t, "replace", None)?;
            let item = field(t, "item", None)?;
            if matches!(item, ItemStyle::Entry(_)) != target.selector().is_some() {
                return Err(invalid("expected a matching legend replacement"));
            }
            Ok(Self::Replace(target, Box::new(item)))
        } else {
            let t = table(item, &["update", "label", "symbol"])?;
            let target: LegendRef = field(t, "update", None)?;
            let label = optional(t, "label")?;
            let symbol = optional(t, "symbol")?;
            if label.is_none() && symbol.is_none()
                || symbol.is_some() && target.selector().is_none()
            {
                return Err(invalid("expected a label or entry symbol style"));
            }
            Ok(Self::Update(target, label, symbol))
        }
    }
}

impl EditStyle {
    fn apply(self, edit: &mut LegendEdit) -> Result<()> {
        match (self, &mut edit.kind) {
            (Self::Insert(source, styles), LegendEditKind::Insert { anchor, items })
                if *anchor == source =>
            {
                apply_roles(styles, Arc::make_mut(items), "items", ItemStyle::apply)?;
            }
            (Self::Replace(source, style), LegendEditKind::Replace { target, item })
                if *target == source =>
            {
                style.apply(item)?;
            }
            (Self::Update(source, label, symbol), LegendEditKind::Update(update))
                if update.target == source =>
            {
                match (label, &mut update.label) {
                    (Some(style), Some(text)) => style.apply(Arc::make_mut(text), "label")?,
                    (None, None) => {}
                    _ => return Err(invalid("incompatible legend update label")),
                }
                match (symbol, &mut update.symbol) {
                    (Some(style), Some(target)) => style.apply(target)?,
                    (None, None) => {}
                    _ => return Err(invalid("incompatible legend update symbol")),
                }
            }
            _ => return Err(invalid("incompatible legend edit role")),
        }
        edit.validate()
    }
}

pub(crate) struct ContentStyle(Plan);

enum Plan {
    Replace(Vec<Referenced<GroupStyle>>),
    Extend {
        prepend: Vec<GroupStyle>,
        append: Vec<GroupStyle>,
        edits: Vec<EditStyle>,
    },
}

impl Codec for ContentStyle {
    fn schema(ctx: &mut Schema) -> Shape {
        let authored = ctx.reference::<GroupStyle>();
        content_schema::<Referenced<GroupStyle>, EditStyle>(ctx, authored)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = sections(item)?;
        if let Some(groups) = optional(t, "replace")? {
            return Ok(Self(Plan::Replace(groups)));
        }
        Ok(Self(Plan::Extend {
            prepend: field(t, "prepend", Some(Vec::new()))?,
            append: field(t, "append", Some(Vec::new()))?,
            edits: field(t, "edit", Some(Vec::new()))?,
        }))
    }
}

impl ContentStyle {
    pub(crate) fn project(source: &dyn TableLike, fields: &mut InlineTable) -> Result<()> {
        if let Some(plan) = optional::<LegendContent>(source, "legend_content")? {
            plan.capture_content_style(fields)?;
        }
        Ok(())
    }

    pub(crate) fn read(fields: &dyn TableLike) -> Result<Option<Self>> {
        optional(fields, "legend_content")
    }

    pub(crate) fn apply(self, target: &mut LegendContent) -> Result<()> {
        self.apply_plan(&mut target.plan)
            .map_err(|e| e.with_prefix("legend_content"))
    }

    fn apply_plan(self, plan: &mut LegendContentPlan) -> Result<()> {
        match (self.0, plan) {
            (Plan::Replace(styles), LegendContentPlan::Replace(groups)) => apply_roles(
                styles,
                Arc::make_mut(groups),
                "replace",
                Referenced::<GroupStyle>::apply,
            ),
            (
                Plan::Extend {
                    prepend,
                    append,
                    edits,
                },
                LegendContentPlan::Extend {
                    prepend: first,
                    append: last,
                    edits: requests,
                },
            ) => {
                apply_roles(prepend, Arc::make_mut(first), "prepend", GroupStyle::apply)?;
                apply_roles(append, Arc::make_mut(last), "append", GroupStyle::apply)?;
                let mut styles = edits.into_iter();
                for (index, edit) in Arc::make_mut(requests).iter_mut().enumerate() {
                    crate::operation::check()?;
                    if has_appearance(edit) {
                        let style = styles
                            .next()
                            .ok_or_else(|| invalid("incompatible legend edit count"))?;
                        style
                            .apply(edit)
                            .map_err(|e| e.with_prefix(&format!("edit[{index}]")))?;
                    }
                }
                if styles.len() != 0 {
                    return Err(invalid("incompatible legend edit count"));
                }
                Ok(())
            }
            _ => Err(invalid("incompatible legend content plan")),
        }
    }
}
