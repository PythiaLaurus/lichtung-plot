//! A Guide holds groups or one symbol. Preserve narrower group and entry
//! roles for component readback and Style matching.
use crate::{
    builder::description::{
        PlotComponentKind, PlotGuideComponent, PlotGuideDeclaration as Declaration,
    },
    composition::GuideSource,
    coordinates::axis_recipe,
    guides::{Legend, LegendBody, LegendGroup, LegendSource},
    layout::PlotComponent,
    recipe::{
        capture::Capture,
        codec::{array_items, choice, invalid, Codec, Encode},
        guide::{Guide, GuideStyle},
        schema::{self as grammar, Schema},
    },
    Result,
};
use serde_json::json;
use std::sync::Arc;
use toml_edit::{InlineTable, Item, TableLike, Value};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    Group,
    Entry,
}
choice!(Role { Group => "group", Entry => "entry" });

pub(super) fn schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let guide = if visual {
        ctx.reference::<GuideStyle>()
    } else {
        ctx.reference::<GuideSource>()
    };
    grammar::with(guide, grammar::forbidden(&["shared", "from_panel"]))
}

pub(super) fn constrain(shape: serde_json::Value) -> serde_json::Value {
    grammar::with(
        shape,
        json!({
            "if":{"required":["guide_role"]},
            "then":{
                "anyOf":[{"required":["guide"]},{"required":["use"]}],
                "properties":{"guide":{"required":["groups"],"properties":{"groups":{"maxItems":1}}}},
                "if":{"properties":{"guide_role":{"const":"entry"}}},
                "then":{"properties":{"guide":{"properties":{"groups":{"items":{
                    "required":["entries"], "not":{"required":["title"]},
                    "properties":{"entries":{"maxItems":1}}
                }}}}}}
            }
        }),
    )
}

pub(super) fn role(fields: &dyn TableLike) -> Result<Option<Role>> {
    let Some(item) = fields.get("guide_role") else {
        return Ok(None);
    };
    let role = Role::decode(item, None)?;
    let groups = fields
        .get("guide")
        .and_then(|g| g.get("groups"))
        .ok_or_else(|| invalid("guide_role requires guide.groups"))?;
    let mut groups = array_items(groups)?;
    let group = groups
        .next()
        .filter(|_| groups.next().is_none())
        .ok_or_else(|| invalid("guide_role requires exactly one group"))?;
    if role == Role::Entry
        && (group.get("title").is_some()
            || group
                .get("entries")
                .map(array_items)
                .transpose()?
                .is_none_or(|items| items.len() != 1))
    {
        return Err(invalid(
            "entry guide_role requires exactly one entry without a group title",
        ));
    }
    Ok(Some(role))
}

fn portable(declaration: &Declaration) -> Result<(Option<Role>, GuideSource)> {
    Ok(match declaration {
        Declaration::Legend(legend) => (None, GuideSource::Legend(legend.clone())),
        Declaration::Group(group) => (
            Some(Role::Group),
            GuideSource::Legend(Legend::groups([group.clone()])?),
        ),
        Declaration::Entry(entry) => (
            Some(Role::Entry),
            GuideSource::Legend(Legend::groups([LegendGroup::entries([entry.clone()])?])?),
        ),
        Declaration::Symbol(symbol) => (None, GuideSource::Symbol(symbol.clone())),
        _ => return Err(invalid("expected a legend rail")),
    })
}

pub(super) fn declaration(source: GuideSource, role: Option<Role>) -> Result<Declaration> {
    match (source, role) {
        (GuideSource::Symbol(symbol), None) => Ok(Declaration::Symbol(symbol)),
        (GuideSource::Legend(legend), role) => {
            let LegendSource::Groups(groups) = legend.source() else {
                return Err(invalid("Plot guide rails require authored groups"));
            };
            match role {
                None => Ok(Declaration::Legend(legend)),
                Some(Role::Group) => Ok(Declaration::Group(groups[0].clone())),
                Some(Role::Entry) => {
                    let LegendBody::Entries(entries) = &groups[0].body else {
                        return Err(invalid("expected an entry rail"));
                    };
                    Ok(Declaration::Entry(entries[0].clone()))
                }
            }
        }
        _ => Err(invalid("incompatible Plot guide role")),
    }
}

pub(super) fn component(declaration: Declaration) -> PlotComponent {
    PlotComponent {
        target: None,
        kind: PlotComponentKind::Guide {
            declaration,
            options: None,
        },
    }
}

pub(super) fn capture(
    source: &Declaration,
    row: &mut InlineTable,
    path: &str,
    full: Option<&mut Capture>,
) -> Result<()> {
    if let Some(axis) = source.axis() {
        if let Some(ctx) = full {
            return axis.capture_recipe(row, ctx, path);
        }
        let field = if matches!(source, Declaration::Ticks(_)) {
            "ticks.axis"
        } else {
            "axis"
        };
        let (key, value) = axis_recipe::Style::capture(axis)
            .map_err(|e| e.with_prefix(&format!("{path}.{field}")))?;
        row.insert(key, value);
    } else {
        let (role, source) = portable(source)?;
        if let Some(role) = role {
            row.insert("guide_role", role.encode());
        }
        let guide = Guide::source(&source)?;
        let value = match full {
            Some(ctx) => guide.capture(ctx, path)?,
            None => guide
                .style()
                .map_err(|e| e.with_prefix(&format!("{path}.guide")))?,
        };
        row.insert("guide", value);
    }
    Ok(())
}

pub(super) enum Edit {
    Ruler(Box<axis_recipe::Style>),
    Legend(Option<Role>, GuideStyle),
}

impl Edit {
    pub(super) fn apply(self, rail: &mut PlotGuideComponent) -> Result<()> {
        let updated = match self {
            Self::Ruler(style) => {
                let source = rail
                    .source
                    .axis()
                    .ok_or_else(|| invalid("expected a ruler rail"))?;
                let PlotComponentKind::Guide {
                    mut declaration, ..
                } = style.rail(source)?.kind
                else {
                    unreachable!()
                };
                // Borrowed axes can be mounted on the opposite parallel edge.
                let axis = declaration.axis_source_mut().expect("ruler");
                Arc::make_mut(axis).side = rail.side;
                declaration
            }
            Self::Legend(role, style) => {
                let (current, mut source) = portable(&rail.source)?;
                if current != role {
                    return Err(invalid("incompatible Plot guide role"));
                }
                match &mut source {
                    GuideSource::Legend(legend) => style.apply_legend(legend)?,
                    GuideSource::Symbol(symbol) => style.apply_symbol(symbol)?,
                    GuideSource::Frozen(_) => unreachable!(),
                }
                declaration(source, role)?
            }
        };
        rail.source = crate::data::source::source_arc(updated)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
