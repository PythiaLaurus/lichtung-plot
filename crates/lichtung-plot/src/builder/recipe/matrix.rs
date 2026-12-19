//! Store rules once. Only edits on effective occurrences are keyed by cell.
use std::collections::HashSet;

use super::{
    array_items, field, grammar, invalid, mounted, overrides, Capture, InlineTable, Inputs, Item,
    PlotDescription, Resolver, Result, Schema,
};
use crate::{
    data::{source::collect_source, RawKey},
    layout::PanelPath,
    plots::{
        matrix::regions::{Regions, Rules},
        MatrixMark,
    },
    recipe::{
        capture::portable_key,
        panel_codec::{DrawBlueprint, Projection},
    },
};
use toml_edit::{Array, TableLike};

const KEYS: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("x"),
    grammar::mandatory::<RawKey>("y"),
];
const MARK: &[grammar::Field] = &[
    grammar::custom("mark", false, |_| grammar::choices(&["pair", "blank"])),
    grammar::custom("draw", false, |ctx| Projection::Either.schema(ctx)),
];
const FIELDS: &[grammar::Field] = &[
    grammar::custom("diagonal", false, |ctx| rule_schema(ctx, Projection::Value)),
    grammar::custom("off_diagonal", false, pair_schema),
    grammar::custom("lower", false, pair_schema),
    grammar::custom("upper", false, pair_schema),
    grammar::custom("pairs", false, |ctx| {
        let rule = grammar::with(
            grammar::record(ctx, &[KEYS, MARK].concat()),
            grammar::exclusive(&["mark", "draw"]),
        );
        grammar::with(grammar::array(rule), serde_json::json!({"minItems":1}))
    }),
    grammar::custom("edits", false, |ctx| {
        let row = grammar::record(ctx, &[KEYS, mounted::FIELDS].concat());
        grammar::array(grammar::with(row, serde_json::json!({"minProperties":3})))
    }),
];

fn rule_schema(ctx: &mut Schema, projection: Projection) -> serde_json::Value {
    grammar::with(
        grammar::object(
            [
                ("mark", grammar::choices(&["pair", "blank"])),
                ("draw", projection.schema(ctx)),
            ],
            &[],
        ),
        grammar::exclusive(&["mark", "draw"]),
    )
}

fn pair_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("MatrixPairRule", |ctx| rule_schema(ctx, Projection::Pair))
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::record(ctx, FIELDS),
        grammar::any_of(
            FIELDS
                .iter()
                .filter(|f| f.name != "edits")
                .map(|f| grammar::required(&[f.name])),
        ),
    )
}

type Keys = [RawKey; 2];
enum Mark {
    Pair,
    Blank,
    Draw(Box<DrawBlueprint>),
}

impl Mark {
    fn read(
        fields: &dyn TableLike,
        projection: Projection,
        path: &str,
        domain: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        match (fields.get("mark"), fields.get("draw")) {
            (Some(mark), None) if mark.as_str() == Some("blank") => Ok(Self::Blank),
            (Some(mark), None) if mark.as_str() == Some("pair") => Ok(Self::Pair),
            (None, Some(item)) => {
                let path = format!("{path}.draw");
                let draw = projection.read(item, &path, fallback, inputs, domain)?;
                Ok(Self::Draw(Box::new(draw)))
            }
            _ => Err(invalid(format!(
                "{path}: expected one draw or mark = 'pair' or 'blank'"
            ))),
        }
    }

    fn build(self, path: &str, resolver: &mut Resolver<'_>) -> Result<MatrixMark> {
        match self {
            Self::Pair => Ok(MatrixMark::Pair),
            Self::Blank => Ok(MatrixMark::Blank),
            Self::Draw(draw) => draw
                .build(resolver)
                .map(MatrixMark::Draw)
                .map_err(|e| e.with_prefix(&format!("{path}.draw"))),
        }
    }
}

#[derive(Default)]
pub(super) struct Plan {
    path: String,
    diagonal: Option<Mark>,
    off_diagonal: Option<Mark>,
    lower: Option<Mark>,
    upper: Option<Mark>,
    pairs: Vec<(Keys, Mark)>,
    edits: Vec<(Keys, mounted::Edits)>,
}

fn keyed<T>(
    item: Option<&Item>,
    path: &str,
    extra: &[grammar::Field],
    mut read: impl FnMut(&dyn TableLike, &Keys, &str) -> Result<T>,
) -> Result<Vec<(Keys, T)>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let spec = [KEYS, extra].concat();
    let mut seen = HashSet::new();
    collect_source(
        array_items(item)
            .map_err(|e| e.with_prefix(path))?
            .enumerate()
            .map(|(i, item)| {
                crate::operation::check()?;
                let path = format!("{path}[{i}]");
                let fields =
                    grammar::record_fields(item, &spec).map_err(|e| e.with_prefix(&path))?;
                let key = |name| {
                    field::<RawKey>(fields, name, None)
                        .map_err(|e| e.with_prefix(&format!("{path}.{name}")))
                };
                let keys = [key("x")?, key("y")?];
                if !seen.insert(keys.clone()) {
                    return Err(invalid(format!("{path}: duplicate Matrix pair {keys:?}")));
                }
                let value = read(fields, &keys, &path)?;
                Ok((keys, value))
            }),
    )
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Option<Plan>> {
    let Some(item) = item else { return Ok(None) };
    let path = format!("{path}.matrix");
    let fields = grammar::record_fields(item, FIELDS).map_err(|e| e.with_prefix(&path))?;
    let mut rule = |name: &str, projection| {
        fields
            .get(name)
            .map(|item| {
                let path = format!("{path}.{name}");
                let fields =
                    grammar::record_fields(item, MARK).map_err(|e| e.with_prefix(&path))?;
                Mark::read(fields, projection, &path, domain, fallback, inputs)
            })
            .transpose()
    };
    let diagonal = rule("diagonal", Projection::Value)?;
    let off_diagonal = rule("off_diagonal", Projection::Pair)?;
    let lower = rule("lower", Projection::Pair)?;
    let upper = rule("upper", Projection::Pair)?;
    let pairs = keyed(
        fields.get("pairs"),
        &format!("{path}.pairs"),
        MARK,
        |fields, [x, y], path| {
            let projection = if x == y {
                Projection::Value
            } else {
                Projection::Pair
            };
            Mark::read(fields, projection, path, domain, fallback, inputs)
        },
    )?;
    if fields.contains_key("pairs") && pairs.is_empty() {
        return Err(invalid(format!("{path}.pairs requires at least one pair")));
    }
    if diagonal.is_none()
        && off_diagonal.is_none()
        && lower.is_none()
        && upper.is_none()
        && pairs.is_empty()
    {
        return Err(invalid(format!("{path} requires a regional rule or pair")));
    }
    let edits = keyed(
        fields.get("edits"),
        &format!("{path}.edits"),
        mounted::FIELDS,
        |fields, _, path| {
            if fields.len() == KEYS.len() {
                return Err(invalid(format!("{path}: missing mounted edits")));
            }
            mounted::Edits::read(fields, path, fallback, inputs)
                .map_err(|e| crate::recipe::codec::at_owner(e, path))
        },
    )?;
    Ok(Some(Plan {
        path,
        diagonal,
        off_diagonal,
        lower,
        upper,
        pairs,
        edits,
    }))
}

impl Plan {
    pub(super) fn empty() -> Box<Self> {
        Box::new(Self {
            path: "plot.matrix".into(),
            ..Self::default()
        })
    }

    pub(super) fn add(&mut self, name: &str, draw: DrawBlueprint) -> Result<()> {
        let target = match name {
            "diagonal" => &mut self.diagonal,
            "off_diagonal" => &mut self.off_diagonal,
            "lower" => &mut self.lower,
            "upper" => &mut self.upper,
            _ => return Err(invalid(format!("unknown Matrix region {name:?}"))),
        };
        *target = Some(Mark::Draw(Box::new(draw)));
        Ok(())
    }

    pub(super) fn install(
        self,
        host: &mut PlotDescription,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        let path = self.path;
        let mut build = |name: &str, rule: Option<Mark>| {
            rule.map(|m| m.build(&format!("{path}.{name}"), resolver))
                .transpose()
        };
        let grid = host.matrix_variables().expect("Matrix");
        let mut rules = Rules {
            diagonal: build("diagonal", self.diagonal)?,
            off_diagonal: build("off_diagonal", self.off_diagonal)?,
            lower: build("lower", self.lower)?,
            upper: build("upper", self.upper)?,
            pairs: std::collections::BTreeMap::new(),
        };
        // Keep document ordinals for errors even when variable order differs.
        let order = collect_source(self.pairs.into_iter().enumerate().map(|(i, (keys, mark))| {
            let p = format!("{path}.pairs[{i}]");
            let key = grid
                .cell(&keys[0], &keys[1])
                .map_err(|e| e.with_prefix(&p))?;
            rules.pairs.insert(key, (keys, mark.build(&p, resolver)?));
            Ok(key)
        }))?;
        let mut regions = Regions::bind(host, rules, false, &path, &order)?;
        let mut edits = Vec::new();
        for (i, ([x, y], edit)) in self.edits.into_iter().enumerate() {
            let p = format!("{path}.edits[{i}]");
            let (col, row) = grid.cell(&x, &y).map_err(|e| e.with_prefix(&p))?;
            let cell = regions
                .cells
                .get_mut(&(row, col))
                .ok_or_else(|| invalid(format!("{p}: no mounted child at ({x:?}, {y:?})")))?;
            let entries = edit
                .install(cell, resolver)
                .map_err(|e| e.with_prefix(&p))?;
            if !entries.is_empty() {
                edits.push((p, PanelPath::root().matrix(x, y), entries));
            }
        }
        host.payload_mut().matrix_regions = Some(Box::new(regions));
        for (p, panel, entries) in edits {
            overrides::resolve_mount_edits(host, &panel, entries, resolver)
                .map_err(|e| e.with_prefix(&p))?;
        }
        Ok(())
    }
}

fn put_keys(row: &mut InlineTable, keys: [&RawKey; 2], path: &str) -> Result<()> {
    for (name, key) in ["x", "y"].into_iter().zip(keys) {
        row.insert(
            name,
            portable_key(key).map_err(|e| e.with_prefix(&format!("{path}.{name}")))?,
        );
    }
    Ok(())
}

fn capture_mark(
    mark: &MatrixMark,
    path: &str,
    owner: &str,
    ctx: &mut Capture,
) -> Result<InlineTable> {
    let mut row = InlineTable::new();
    match mark {
        MatrixMark::Blank => row.insert("mark", "blank".into()),
        MatrixMark::Pair => row.insert("mark", "pair".into()),
        MatrixMark::Draw(draw) => row.insert(
            "draw",
            DrawBlueprint::capture(draw, &format!("{path}.draw"), owner, ctx)?,
        ),
    };
    Ok(row)
}

pub(super) fn capture(
    host: &PlotDescription,
    ctx: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let Some(regions) = &host.payload.matrix_regions else {
        return Ok(());
    };
    let path = format!("{path}.matrix");
    let rules = &regions.rules;
    let mut matrix = InlineTable::new();
    for (name, mark) in rules.regional() {
        if let Some(mark) = mark {
            matrix.insert(
                name,
                capture_mark(mark, &format!("{path}.{name}"), name, ctx)?.into(),
            );
        }
    }
    let mut pairs = Array::new();
    for (i, ([x, y], mark)) in rules.pairs.values().enumerate() {
        crate::operation::check()?;
        let p = format!("{path}.pairs[{i}]");
        let mut row = capture_mark(mark, &p, &format!("pair_{i}"), ctx)?;
        put_keys(&mut row, [x, y], &p)?;
        pairs.push(row);
    }
    if !pairs.is_empty() {
        matrix.insert("pairs", pairs.into());
    }
    let vars = host.matrix_variables().expect("Matrix").variables();
    let mut edits = Array::new();
    for (&(y, x), cell) in &regions.cells {
        crate::operation::check()?;
        let i = edits.len();
        let p = format!("{path}.edits[{i}]");
        let mut row = InlineTable::new();
        mounted::capture(cell, &p, &format!("cell_{i}"), ctx, &mut row)?;
        if !row.is_empty() {
            put_keys(&mut row, [&vars[x].key, &vars[y].key], &p)?;
            edits.push(row);
        }
    }
    if !edits.is_empty() {
        matrix.insert("edits", edits.into());
    }
    // Clearing the last pair leaves a typed editor but no regional declaration.
    if !matrix.is_empty() {
        fields.insert("matrix", matrix.into());
    }
    Ok(())
}
