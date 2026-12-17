//! Mapped draws have a private Plot binding namespace. Only the scalar
//! projections below participate in the enclosing recipe's input graph.
use std::collections::HashSet;

use serde_json::json;
use toml_edit::{Array, DocumentMut, InlineTable, Item, TableLike, Value};

use crate::{
    data::{
        original_role_accepts, DataRole, DataSelector, PanelColumn, PanelColumnKind, PanelDraw,
        PanelInputs, PanelRole, RawKey, ORIGINAL_PANEL_ROLES,
    },
    Result,
};

use super::{
    capture::{portable_key, with_value_name, Capture},
    codec::{array_items, choice, field, invalid, Codec},
    declaration::{Group, Inputs},
    keys::{selector_shape, SELECTOR_FIELDS},
    resolve::{DataReference, Resolver},
    schema::{self as grammar, Schema},
    source::{item_value, BINDING_REFERENCE_FIELDS},
    BindingRequirement, BindingValueType, Recipe, RECIPE_VERSION,
};

choice!(PanelRole {X=>"x", Y=>"y", Value=>"value", Data=>"data"});

const DOMAIN: &str = "faceted.rows";
const INPUTS: &[grammar::Field] = &[
    grammar::custom("fields", false, |ctx| fields_schema(ctx, false)),
    grammar::custom("source_rows", false, DataReference::vector_schema),
];
const DRAW: &[grammar::Field] = &[
    grammar::custom("recipe", true, |ctx| grammar::record(ctx, INNER)),
    grammar::custom("bind", true, |ctx| {
        grammar::dictionary(ctx.reference::<PanelRole>())
    }),
    grammar::custom("fields", false, |ctx| fields_schema(ctx, true)),
];
const INNER: &[grammar::Field] = &[
    grammar::custom("recipe_version", true, |_| grammar::literal(RECIPE_VERSION)),
    grammar::custom("bindings", false, |ctx| {
        grammar::dictionary(grammar::one_of([
            grammar::object([], &[]),
            selector_shape(ctx, BINDING_REFERENCE_FIELDS, SELECTOR_FIELDS),
        ]))
    }),
    grammar::custom("plot", true, crate::builder::recipe::schema),
];

pub(crate) struct InputsBlueprint {
    fields: Vec<Scalar>,
    rows: Option<BindingRequirement>,
}

impl InputsBlueprint {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("PanelInputs", |ctx| grammar::group(ctx, INPUTS))
    }

    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let mut group = Group::new(
            item,
            &grammar::names(INPUTS),
            path,
            DOMAIN,
            fallback,
            &mut inputs.bindings,
        )?;
        let rows = group.optional("source_rows", BindingValueType::RecordId)?;
        let fallback = group.binding().map(str::to_owned);
        let fields = read_fields(group.fields, path, fallback.as_deref(), inputs, false)?;
        Ok(Self { fields, rows })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>, len: usize) -> Result<PanelInputs> {
        let mut inputs = PanelInputs::observations(len);
        if let Some(rows) = self.rows {
            inputs = inputs
                .source_rows(rows.source_rows(resolver)?)
                .map_err(|e| rows.context(e))?;
        }
        for field in self.fields {
            let column = field.build(resolver)?;
            inputs = inputs
                .bind(field.selector, column)
                .map_err(|e| field.values.context(e))?;
        }
        Ok(inputs)
    }

    pub(crate) fn capture(inputs: &PanelInputs, path: &str, ctx: &mut Capture) -> Result<Value> {
        let mut table = InlineTable::new();
        if let Some(rows) = inputs.get_source_rows() {
            table.insert(
                "source_rows",
                ctx.rows(rows, "source_rows", &format!("{path}.source_rows"))?,
            );
        }
        capture_fields(&mut table, inputs.fields(), path, ctx)?;
        Ok(table.into())
    }
}

pub(crate) struct DrawBlueprint {
    draw: PanelDraw,
    fields: Vec<Scalar>,
}

impl DrawBlueprint {
    pub(crate) fn schema(ctx: &mut Schema) -> serde_json::Value {
        ctx.named("PanelDraw", |ctx| grammar::group(ctx, DRAW))
    }

    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let group = Group::new(
            item,
            &grammar::names(DRAW),
            path,
            DOMAIN,
            fallback,
            &mut inputs.bindings,
        )?;
        let draw = read_draw(group.fields).map_err(|e| e.with_prefix(path))?;
        let fallback = group.binding().map(str::to_owned);
        let fields = read_fields(group.fields, path, fallback.as_deref(), inputs, true)?;
        Ok(Self { draw, fields })
    }

    pub(crate) fn build(mut self, resolver: &mut Resolver<'_>) -> Result<PanelDraw> {
        for field in self.fields {
            let column = field.build(resolver)?;
            self.draw.attach(field.selector, column);
        }
        Ok(self.draw)
    }

    pub(crate) fn capture(draw: &PanelDraw, path: &str, ctx: &mut Capture) -> Result<Value> {
        let recipe = draw.get_recipe().ok_or_else(|| {
            invalid(format!(
                "{path}: a function cannot be captured as a portable panel recipe"
            ))
        })?;
        draw.recipe_requirements()
            .map_err(|e| e.with_prefix(path))?;
        let mut table = InlineTable::new();
        let mut bind = InlineTable::new();
        for (name, role) in draw.recipe_bindings() {
            bind.insert(name, role.encode());
        }
        table.insert(
            "recipe",
            capture_inner(recipe, &bind).map_err(|e| e.with_prefix(path))?,
        );
        table.insert("bind", bind.into());
        capture_fields(&mut table, draw.fields(), path, ctx)?;
        Ok(table.into())
    }
}

fn capture_inner(recipe: &Recipe, bind: &InlineTable) -> Result<Value> {
    // Materialize shorthand group defaults before stripping the reader.
    // References above a substituted binding are not adopted dependencies.
    let document = recipe.explicit_document()?;
    let plot = &document["plot"];
    check_assets(plot)?;
    let mut bindings = InlineTable::new();
    for info in recipe.bindings() {
        let reference = info
            .source()
            .filter(|source| source.reference().is_some() && !bind.contains_key(info.name()));
        bindings.insert(
            info.name(),
            reference.map_or_else(|| InlineTable::new().into(), Codec::encode),
        );
    }
    let mut inner = InlineTable::new();
    inner.insert("recipe_version", RECIPE_VERSION.into());
    inner.insert("bindings", bindings.into());
    inner.insert("plot", item_value(plot)?);
    Ok(inner.into())
}

fn read_draw(fields: &dyn TableLike) -> Result<PanelDraw> {
    let inner = grammar::record_fields(
        fields
            .get("recipe")
            .ok_or_else(|| invalid("missing panel recipe"))?,
        INNER,
    )?;
    let plot = inner
        .get("plot")
        .ok_or_else(|| invalid("panel recipe requires a Full Plot"))?;
    check_assets(plot)?;
    let mut document = DocumentMut::new();
    for (name, item) in inner.iter() {
        document[name] = item.clone();
    }
    let (bindings, warnings) = Recipe::inventory(&document)?;
    if bindings
        .iter()
        .any(|info| info.source().is_some_and(|s| s.path().is_some()))
    {
        return Err(invalid("panel recipe bindings cannot contain file sources"));
    }
    let recipe = Recipe {
        document,
        base: std::path::PathBuf::new(),
        bindings,
        warnings,
    };
    let mut draw = PanelDraw::recipe(&recipe);
    let bind = fields
        .get("bind")
        .and_then(Item::as_table_like)
        .ok_or_else(|| invalid("panel draw requires a bind table"))?;
    for (name, role) in bind.iter() {
        draw = draw.bind(name, PanelRole::decode(role, None)?)?;
    }
    draw.recipe_requirements()?;
    Ok(draw)
}

// Assets embedded in Plot configuration bypass the binding registry.
fn check_assets(plot: &Item) -> Result<()> {
    let mut pending = vec![plot];
    while let Some(item) = pending.pop() {
        crate::operation::check()?;
        if let Some(table) = item.as_table_like() {
            if (matches!(
                table.get("kind").and_then(Item::as_str),
                Some("image_asset" | "tile")
            ) && table.get("asset").is_some_and(Item::is_str))
                || table
                    .get("formula")
                    .and_then(|f| f.get("asset"))
                    .is_some_and(Item::is_str)
            {
                return Err(invalid("panel recipe cannot depend on a local asset file"));
            }
            pending.extend(table.iter().map(|(_, item)| item));
        } else if item.is_array() || item.is_array_of_tables() {
            pending.extend(array_items(item)?);
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Kind {
    Numeric,
    Category,
    Boolean,
    Id,
}
choice!(Kind {Numeric=>"numeric", Category=>"category", Boolean=>"boolean", Id=>"id"});

const FIELD: &[grammar::Field] = &[
    grammar::mandatory::<Kind>("kind"),
    grammar::custom("alias", false, |_| json!({"type":"string","pattern":r"\S"})),
    grammar::optional::<String>("role"),
    grammar::mandatory::<RawKey>("key"),
    grammar::custom("values", true, DataReference::vector_schema),
];

impl Kind {
    const fn column_kind(self) -> PanelColumnKind {
        match self {
            Self::Numeric => PanelColumnKind::Numeric,
            Self::Category => PanelColumnKind::Category,
            Self::Boolean => PanelColumnKind::Boolean,
            Self::Id => PanelColumnKind::Id,
        }
    }

    fn roles(self) -> Vec<DataRole> {
        let kind = self.column_kind();
        ORIGINAL_PANEL_ROLES
            .iter()
            .filter_map(|(role, kinds)| kinds.contains(&kind).then_some(*role))
            .collect()
    }

    fn role_schema(self) -> serde_json::Value {
        let names: Vec<_> = self.roles().iter().map(|r| r.as_str()).collect();
        json!({
            "required":["role"], "not":{"required":["alias"]},
            "properties":{"kind":{"const":super::codec::json_value(self.encode())},"role":{"enum":names}}
        })
    }
}

fn fields_schema(ctx: &mut Schema, attached: bool) -> serde_json::Value {
    let named = json!({"required":["alias"],"not":{"required":["role"]}});
    let target = if attached {
        named
    } else {
        let mut alternatives = vec![named];
        for kind in [Kind::Numeric, Kind::Category, Kind::Boolean, Kind::Id] {
            if !kind.roles().is_empty() {
                alternatives.push(kind.role_schema());
            }
        }
        grammar::one_of(alternatives)
    };
    grammar::array(grammar::with(grammar::group(ctx, FIELD), target))
}

struct Scalar {
    selector: DataSelector,
    key: RawKey,
    kind: Kind,
    values: BindingRequirement,
}

fn read_fields(
    owner: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    attached: bool,
) -> Result<Vec<Scalar>> {
    let Some(fields) = owner.get("fields") else {
        return Ok(Vec::new());
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for (index, item) in array_items(fields)?.enumerate() {
        crate::operation::check()?;
        let path = format!("{path}.fields[{index}]");
        let mut group = Group::new(
            item,
            &grammar::names(FIELD),
            &path,
            DOMAIN,
            fallback,
            &mut inputs.bindings,
        )?;
        let kind: Kind = field(group.fields, "kind", None)?;
        let key = field(group.fields, "key", None)?;
        super::capture::check_portable_key(&key).map_err(|e| e.with_prefix(&path))?;
        let (is_role, target) = match (group.fields.get("role"), group.fields.get("alias")) {
            (None, Some(alias)) => (false, alias),
            (Some(role), None) if !attached => (true, role),
            _ => {
                return Err(invalid(format!(
                    "{path}: expected a distinct role or named alias"
                )))
            }
        };
        let name = target
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| invalid(format!("{path}: expected a nonempty field name")))?;
        if !seen.insert((is_role, name)) {
            return Err(invalid(format!("{path}: duplicate panel field {name:?}")));
        }
        let selector = if is_role {
            let role = DataRole::from_name(name)
                .filter(|role| original_role_accepts(*role, kind.column_kind()))
                .ok_or_else(|| invalid(format!("{path}: invalid role {name:?} for field type")))?;
            DataSelector::Role(role)
        } else {
            DataSelector::Named(name.to_owned())
        };
        let values = group.required(
            "values",
            match kind {
                Kind::Numeric => BindingValueType::Numeric,
                Kind::Boolean => BindingValueType::Boolean,
                Kind::Category | Kind::Id => BindingValueType::Key,
            },
        )?;
        result.push(Scalar {
            selector,
            key,
            kind,
            values,
        });
    }
    Ok(result)
}

impl Scalar {
    fn build(&self, resolver: &mut Resolver<'_>) -> Result<PanelColumn> {
        // The projection's key is stable across outer selector edits. The
        // vector source still identifies the actual newly selected field.
        let key = self.key.clone();
        Ok(match self.kind {
            Kind::Numeric => {
                let v = self.values.numeric(resolver)?;
                let name = v.name().to_owned();
                PanelColumn::Numeric(v.with_field_key(key, name))
            }
            Kind::Category => {
                let v = self.values.key_category(resolver)?;
                let name = v.original_name().to_owned();
                PanelColumn::Category(v.with_field_key(key, name))
            }
            Kind::Boolean => {
                let v = self.values.boolean(resolver)?;
                let name = v.name().to_owned();
                PanelColumn::Boolean(v.with_field_key(key, name))
            }
            Kind::Id => PanelColumn::Id(
                resolver
                    .integer(&self.values.reference)
                    .map_err(|e| self.values.context(e))?
                    .with_field_key(key),
            ),
        })
    }
}

fn capture_fields<'a>(
    table: &mut InlineTable,
    columns: impl Iterator<Item = (DataSelector, &'a PanelColumn)>,
    path: &str,
    ctx: &mut Capture,
) -> Result<()> {
    let mut fields = Array::new();
    for (index, (selector, column)) in columns.enumerate() {
        crate::operation::check()?;
        let path = format!("{path}.fields[{index}].values");
        let mut field = InlineTable::new();
        let role = match &selector {
            DataSelector::Named(alias) => {
                field.insert("alias", alias.as_str().into());
                alias.as_str()
            }
            DataSelector::Role(role) => {
                field.insert("role", role.as_str().into());
                role.as_str()
            }
            DataSelector::Reference(_) => {
                return Err(invalid(format!("{path}: invalid panel field reference")))
            }
        };
        let (kind, name, values) = match column {
            PanelColumn::Numeric(v) => (Kind::Numeric, v.name(), ctx.numeric(v, role, &path)?),
            PanelColumn::Category(v) => (
                Kind::Category,
                v.original_name(),
                ctx.category(v, role, &path)?,
            ),
            PanelColumn::Boolean(v) => (Kind::Boolean, v.name(), ctx.boolean(v, role, &path)?),
            PanelColumn::Id(v) => (Kind::Id, v.name(), ctx.integer(v, role, &path)?),
        };
        field.insert("kind", kind.encode());
        field.insert(
            "key",
            portable_key(&column.key()).map_err(|e| e.with_prefix(&path))?,
        );
        field.insert("values", with_value_name(values, name));
        fields.push(field);
    }
    if !fields.is_empty() {
        table.insert("fields", fields.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::{IntegerValues, SourceRows},
        layout::PanelPath,
        recipe::{resolve::Registry, Bindings},
        BooleanValues, NumericValues, Plot,
    };

    #[test]
    fn draw_fields_rebind_nullable_scalars_on_an_empty_parent_projection() -> Result<()> {
        let recipe = Plot::scatter(NumericValues::new("x", [0.]), NumericValues::new("y", [1.]))
            .get_recipe()?;
        let draw = PanelDraw::recipe(&recipe)
            .bind("x", PanelRole::X)?
            .bind("y", PanelRole::Y)?
            .boolean("x", BooleanValues::new("flag", [true]))
            .id("unit", IntegerValues::new("participant", [0.into()])?);
        let mut ctx = Capture::new();
        let empty =
            InputsBlueprint::capture(&PanelInputs::observations(1), "root.inputs", &mut ctx)?;
        let mut captured = Item::Value(DrawBlueprint::capture(&draw, "root.draw", &mut ctx)?);
        let mut tile = InlineTable::new();
        tile.insert("kind", "tile".into());
        tile.insert("asset", "local.png".into());
        captured["recipe"]["plot"]["fill"] = Item::Value(tile.into());
        let err = DrawBlueprint::read(&captured, "root.draw", None, &mut Inputs::default())
            .err()
            .expect("reject file assets before reading Plot configuration");
        assert!(err.to_string().contains("local asset file"));
        captured["recipe"]["plot"]
            .as_table_like_mut()
            .unwrap()
            .remove("fill");
        let mut inputs = Inputs::default();
        let parent = InputsBlueprint::read(&Item::Value(empty), "root.inputs", None, &mut inputs)?;
        let draw = DrawBlueprint::read(&captured, "root.draw", None, &mut inputs)?;
        assert_eq!(inputs.bindings[1].role(), "root.draw.fields[1].values");
        let registry = Registry::read(Some(&Item::Table(ctx.bindings())))?;
        let ids = IntegerValues::nullable(
            "other",
            [
                Some(u128::MAX.into()),
                None,
                Some((-7).into()),
                Some((-7).into()),
            ],
        )?;
        let bindings = Bindings::new().bind("unit", &ids)?.bind(
            "x",
            BooleanValues::nullable("other", [None, Some(true), Some(false), None]),
        )?;
        let mut resolver = Resolver::new(&registry, &bindings, std::path::Path::new(""))?;
        let parent = parent.build(&mut resolver, 4)?;
        assert_eq!(parent.len(), 4);
        let base = parent
            .numeric(DataRole::X, NumericValues::new("a", [0.; 4]))?
            .numeric(DataRole::Y, NumericValues::new("b", [1.; 4]))?
            .source_rows(SourceRows::new([10, 11, 12, 13])?)?;
        let draw = draw.build(&mut resolver)?;
        let panel = draw
            .bind_inputs(&base)?
            .project_on(&base, PanelPath::root(), &[2, 0, 1, 3])?;
        assert_eq!(
            panel.boolean("x")?.iter().collect::<Vec<_>>(),
            [Some(false), None, Some(true), None]
        );
        assert_eq!(panel.key("x")?, "flag".into());
        let rebound = panel.id("unit")?;
        assert_eq!(rebound.name(), "participant");
        assert_eq!(rebound.get(1).flatten().unwrap().to_u128(), Some(u128::MAX));
        assert_eq!(rebound.get(0), rebound.get(3));
        assert_eq!(rebound.get(2), Some(None));
        assert_eq!(
            draw.generate(&panel)?
                .data(DataRole::X)?
                .source_rows()
                .unwrap()
                .as_slice(),
            [12, 10, 11, 13]
        );
        Ok(())
    }
}
