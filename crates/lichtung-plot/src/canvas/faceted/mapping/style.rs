//! Mapped styles describe draws and sparse occurrence roles. Membership
//! belongs to the receiving projection and may change on the next build.
mod edit;
mod regions;
use super::super::{Canvas, FacetCell};
use super::{BoundDraw, FacetMarginMode, RawKey};
use crate::{
    builder::recipe::style::{self as plot, PlotStyle},
    operation,
    recipe::{
        boxes::StyleTemplate,
        codec::{array_items, field, invalid, Codec, TryEncode},
        schema::{self as grammar, Schema},
        style::{copy_fields, project_existing_style},
    },
    Result, Theme,
};
use edit::Edit;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

const DRAW: &[grammar::Field] = &[
    grammar::custom("region_plots", false, regions::schema),
    grammar::custom("plot", false, |ctx| plot::schema(ctx, false)),
    grammar::custom("recipe", false, |ctx| plot::schema(ctx, false)),
];
fn draw_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::record(ctx, DRAW),
        serde_json::json!({"oneOf":[{"required":["plot"]},{"required":["recipe"]}],"dependentRequired":{"region_plots":["recipe"]}}),
    )
}
const MARGIN: &[grammar::Field] = &[
    grammar::mandatory::<Vec<RawKey>>("over"),
    grammar::custom("mode", false, |_| {
        grammar::choices(&["nested", "independent"])
    }),
    grammar::custom("draw", false, draw_schema),
];
const FIELDS: &[grammar::Field] = &[
    grammar::custom("draw", true, draw_schema),
    grammar::custom("margins", false, |ctx| {
        grammar::array(grammar::record(ctx, MARGIN))
    }),
    grammar::custom("edits", false, edit::schema),
];
pub(in crate::canvas::faceted) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("FacetMapStyle", |ctx| grammar::record(ctx, FIELDS))
}

fn table(item: &Item) -> Result<&dyn TableLike> {
    item.as_table_like()
        .ok_or_else(|| invalid("expected a mapped declaration"))
}
fn required<'a>(fields: &'a dyn TableLike, name: &str) -> Result<&'a Item> {
    fields
        .get(name)
        .ok_or_else(|| invalid(format!("missing map.{name}")))
}

fn project_draw(draw: &Item) -> Result<Value> {
    let source = table(draw)?;
    let (role, style) = if let Some(item) = source.get("plot") {
        ("plot", plot::project(item, None, false)?)
    } else {
        let recipe = required(source, "recipe")?;
        let item = match source.get("appearance") {
            Some(value) => value,
            None => recipe
                .get("plot")
                .ok_or_else(|| invalid("missing draw.recipe.plot"))?,
        };
        ("recipe", plot::project(item, None, false)?)
    };
    let mut fields = InlineTable::new();
    fields.insert(role, style);
    if let Some(items) = source.get("region_plots") {
        fields.insert("region_plots", regions::project(items)?);
    }
    Ok(fields.into())
}

pub(in crate::canvas::faceted) fn project(map: &Item) -> Result<Value> {
    let source = table(map)?;
    let mut fields = InlineTable::new();
    fields.insert(
        "draw",
        project_draw(required(source, "draw")?).map_err(|e| e.with_prefix("map.draw"))?,
    );
    if let Some(items) = source.get("margins") {
        let mut margins = Array::new();
        for (i, item) in array_items(items)?.enumerate() {
            operation::check()?;
            let mut margin = InlineTable::new();
            copy_fields(table(item)?, &mut margin, &["over", "mode"])?;
            if let Some(draw) = item.get("draw") {
                margin.insert(
                    "draw",
                    project_draw(draw)
                        .map_err(|e| e.with_prefix(&format!("map.margins[{i}].draw")))?,
                );
            }
            margins.push(Value::from(margin));
        }
        fields.insert("margins", margins.into());
    }
    if let Some(items) = source.get("edits") {
        let mut edits = Array::new();
        for (i, item) in array_items(items)?.enumerate() {
            operation::check()?;
            if let Some(row) = edit::project(table(item)?)
                .map_err(|e| e.with_prefix(&format!("map.edits[{i}]")))?
            {
                edits.push(row);
            }
        }
        if !edits.is_empty() {
            fields.insert("edits", edits.into());
        }
    }
    Ok(fields.into())
}

struct Draw {
    projected: bool,
    appearance: StyleTemplate,
    regions: regions::Requests,
}
impl Draw {
    fn read(item: &Item, path: &str) -> Result<Self> {
        let fields = grammar::record_fields(item, DRAW)?;
        let (projected, style) = match (fields.get("plot"), fields.get("recipe")) {
            (Some(v), None) => (false, v),
            (None, Some(v)) => (true, v),
            _ => return Err(invalid(format!("{path}: expected one draw role"))),
        };
        let role = if projected { "recipe" } else { "plot" };
        if projected {
            crate::recipe::panel_codec::check_assets(style).map_err(|e| e.with_prefix(path))?;
        }
        if !projected && fields.contains_key("region_plots") {
            return Err(invalid("region_plots requires projected draw"));
        }
        Ok(Self {
            regions: regions::read(fields.get("region_plots"), style, path)?,
            projected,
            appearance: StyleTemplate::read(style, &format!("{path}.{role}"))?,
        })
    }
    fn apply(&self, target: &mut Arc<BoundDraw>, path: &str) -> Result<()> {
        target.draw.reject_function(path)?;
        if self.projected != target.draw.get_recipe().is_some() {
            return Err(invalid(format!(
                "{path}: expected matching independent or projected draw"
            )));
        }
        Arc::make_mut(target)
            .draw
            .style_template(&self.appearance, &self.regions, path)
            .map_err(|e| e.with_prefix(path))
    }
    // Validate a projected template against its own receiver before local
    // guides, overlays or replacements can conceal a missing style role.
    fn apply_primary(
        &self,
        target: &mut Arc<BoundDraw>,
        path: &str,
        inputs: &crate::data::PanelInputs,
        group: &crate::spec::FacetMembers,
    ) -> Result<()> {
        self.apply(target, path)?;
        if self.projected {
            target
                .generate(inputs, group)
                .map_err(|e| e.with_prefix(path))?;
        }
        Ok(())
    }

    fn plot(&self) -> Result<PlotStyle> {
        self.appearance.plot("map.draw")
    }
}

struct Margin {
    over: Vec<RawKey>,
    mode: FacetMarginMode,
    draw: Option<Draw>,
}
pub(in crate::canvas::faceted) struct Style {
    draw: Draw,
    margins: Vec<Margin>,
    edits: HashMap<FacetCell, Edit>,
}
impl super::Mapping {
    fn check_portable_draws(&self, canvas: &Canvas) -> Result<()> {
        // Reject opaque declarations even if a role mismatch would otherwise
        // hide them. Never ask a factory for a sample to infer appearance.
        self.draw.draw.reject_function("faceted.map.draw")?;
        for (i, margin) in self.margins.iter().enumerate() {
            margin
                .draw
                .draw
                .reject_function(&format!("faceted.map.margins[{i}].draw"))?;
        }
        for (ordinal, member) in self.members.iter().enumerate() {
            operation::check()?;
            let key = &member.group.cell;
            if let Some(primary) = &member.primary {
                primary
                    .draw
                    .reject_function(&format!("faceted.map.edits[{key:?}].replace"))?;
            }
            if !member.overlays.is_empty() {
                let index = canvas.placements.facets.as_ref().expect("faceted").authored[ordinal];
                let plot = canvas.placements.plot(index).expect("occupied");
                let live = super::installed_slots(plot)?;
                for (i, overlay) in member.overlays.iter().enumerate() {
                    if overlay.slots.iter().any(|s| live.contains(s)) {
                        overlay
                            .draw
                            .draw
                            .reject_function(&format!("faceted.map.edits[{key:?}].overlay[{i}]"))?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Style {
    pub(in crate::canvas::faceted) fn read(item: &Item, path: &str) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        let draw = Draw::read(required(fields, "draw")?, &format!("{path}.draw"))?;
        let mut margins = Vec::new();
        if let Some(items) = fields.get("margins") {
            for (i, item) in array_items(items)?.enumerate() {
                operation::check()?;
                let row = grammar::record_fields(item, MARGIN)?;
                let over: Vec<RawKey> = field(row, "over", None)?;
                for key in &over {
                    crate::recipe::capture::check_portable_key(key)?;
                }
                let mode = match row.get("mode") {
                    None => FacetMarginMode::Nested,
                    Some(m) if m.as_str() == Some("nested") => FacetMarginMode::Nested,
                    Some(m) if m.as_str() == Some("independent") => FacetMarginMode::Independent,
                    _ => return Err(invalid("invalid margin mode")),
                };
                if over.is_empty()
                    || over.iter().collect::<HashSet<_>>().len() != over.len()
                    || margins
                        .iter()
                        .any(|m: &Margin| m.mode == mode && same_fields(&over, &m.over))
                {
                    return Err(invalid(format!("map.margins[{i}]: ambiguous margin role")));
                }
                margins.push(Margin {
                    over,
                    mode,
                    draw: row
                        .get("draw")
                        .map(|v| Draw::read(v, &format!("{path}.margins[{i}].draw")))
                        .transpose()?,
                });
            }
        }
        let mut edits = HashMap::new();
        if let Some(items) = fields.get("edits") {
            for (i, item) in array_items(items)?.enumerate() {
                operation::check()?;
                let owner = format!("{path}.edits[{i}]");
                let (key, edit) = Edit::read(item, &owner)
                    .map_err(|e| crate::recipe::codec::at_owner(e, &owner))?;
                if edits.insert(key, edit).is_some() {
                    return Err(invalid("duplicate map.edits facet key"));
                }
            }
        }
        Ok(Self {
            draw,
            margins,
            edits,
        })
    }

    pub(in crate::canvas::faceted) fn apply(mut self, canvas: &mut Canvas) -> Result<()> {
        let positions = Arc::make_mut(
            Arc::make_mut(&mut canvas.placements)
                .facets
                .as_mut()
                .expect("faceted"),
        );
        let mut mapping = positions
            .mapping
            .take()
            .ok_or_else(|| invalid("expected mapped facets"))?;
        let data = Arc::make_mut(&mut mapping);
        let authored = positions.authored.clone();
        data.check_portable_draws(canvas)?;
        let initial = data.draw.clone();
        self.draw.apply_primary(
            &mut data.draw,
            "faceted.map.draw",
            &data.inputs,
            &data
                .members
                .first()
                .ok_or_else(|| invalid("missing mapped member"))?
                .group,
        )?;
        if data.margins.len() != self.margins.len() {
            return Err(invalid("map.margins: incompatible margin roles"));
        }
        // Keep aliasing between default, implicit margins and members. An
        // explicit replacement remains independent even with the same kind.
        let mut rules = vec![(0, initial.clone(), data.draw.clone(), &self.draw)];
        for (i, margin) in data.margins.iter_mut().enumerate() {
            let path = format!("faceted.map.margins[{i}].draw");
            let style = self
                .margins
                .iter()
                .find(|m| m.mode == margin.mode && same_fields(&m.over, &margin.over))
                .ok_or_else(|| invalid(format!("{path}: missing margin role {:?}", margin.over)))?;
            let old = margin.draw.clone();
            let rule = match (&style.draw, Arc::ptr_eq(&initial, &old)) {
                (None, true) => {
                    margin.draw = data.draw.clone();
                    &self.draw
                }
                (Some(rule), false) => {
                    rule.apply_primary(
                        &mut margin.draw,
                        &path,
                        &data.inputs,
                        &data.members[margin.start].group,
                    )?;
                    rule
                }
                _ => return Err(invalid(format!("{path}: incompatible shared margin draw"))),
            };
            rules.push((margin.start, old, margin.draw.clone(), rule));
        }
        let mut current = 0;
        for (ordinal, member) in data.members.iter_mut().enumerate() {
            operation::check()?;
            if rules.get(current + 1).is_some_and(|r| r.0 == ordinal) {
                current += 1;
            }
            let (_, old, new, style) = &rules[current];
            let key = member.group.cell.try_copy()?;
            let index = authored[ordinal];
            let edit = self.edits.remove(&key).unwrap_or_default();
            edit.apply(canvas, index, member, (old, new, style), &data.inputs)
                .map_err(|e| e.with_prefix(&format!("faceted.map facet {key:?}")))?;
        }
        if let Some(key) = self.edits.keys().next() {
            return Err(invalid(format!(
                "map.edits: missing occupied facet {key:?}"
            )));
        }
        Arc::make_mut(
            Arc::make_mut(&mut canvas.placements)
                .facets
                .as_mut()
                .expect("root"),
        )
        .mapping = Some(mapping);
        Ok(())
    }
}
fn same_fields(left: &[RawKey], right: &[RawKey]) -> bool {
    left.len() == right.len() && left.iter().all(|key| right.contains(key))
}

pub(in crate::canvas::faceted) fn select(
    map: &Item,
    key: &FacetCell,
    parent: &Theme,
    scoped: bool,
) -> Result<Value> {
    let projected;
    let map = if scoped {
        map
    } else {
        projected = Item::Value(project(map)?);
        &projected
    };
    let style = Style::read(map, "faceted.map")?;
    let edit = style.edits.get(key).ok_or_else(|| {
        invalid(format!(
            "faceted.map: no explicit declaration for {key:?}; membership requires bound inputs"
        ))
    })?;
    let mut appearance = edit.selected(key, &style)?;
    if !appearance.contains_key("theme") {
        appearance.insert("theme", parent.try_encode(None)?);
    }
    Ok(appearance.into())
}
