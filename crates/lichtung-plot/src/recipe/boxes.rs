//! Inline graphics are typed leaves, not formula source strings. Text is
//! decoded during inventory, before a Resolver exists. Each native blueprint
//! adopts its own leaf inputs only when it is actually built.
use std::{cell::RefCell, collections::HashMap, path::PathBuf};

use serde_json::json;
use toml_edit::{InlineTable, Item, Value};

use crate::{
    composition::{FormulaSizing, ImageAsset},
    layout::Rect,
    FormulaBox, Result, TextRun,
};

use super::{
    capture::Capture,
    codec::{array_items, field, invalid, Codec},
    keys::{selector_shape, SELECTOR_FIELDS},
    resolve::Resolver,
    schema::{self as grammar, Schema},
    BindingRequirement, BindingValueType,
};

const ASSET: grammar::Field =
    grammar::custom("asset", true, |_| json!({"type":"string","minLength":1}));
const BASELINE: &[grammar::Field] = &[
    ASSET,
    metric("baseline"),
    grammar::custom("width", false, positive),
    grammar::custom("height", false, positive),
];
const METRICS: &[grammar::Field] = &[
    ASSET,
    metric("advance"),
    metric("ascent"),
    metric("descent"),
    grammar::custom("viewport", true, |ctx| {
        grammar::with(
            ctx.reference::<Rect>(),
            json!({"properties":{"width": positive(ctx), "height":positive(ctx)}}),
        )
    }),
];

const fn metric(name: &'static str) -> grammar::Field {
    grammar::custom(name, true, |_| json!({"type":"number","minimum":0}))
}

fn positive(_: &mut Schema) -> serde_json::Value {
    json!({"type":"number","exclusiveMinimum":0})
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("FormulaBox", |ctx| {
        let selectors = SELECTOR_FIELDS
            .iter()
            .copied()
            .filter(|f| matches!(f.name, "key" | "index"))
            .collect::<Vec<_>>();
        grammar::one_of([
            grammar::with(
                grammar::record(ctx, BASELINE),
                grammar::at_most_one(&["width", "height"]),
            ),
            grammar::record(ctx, METRICS),
            selector_shape(ctx, &[grammar::mandatory::<String>("binding")], &selectors),
        ])
    })
}

enum Geometry {
    Baseline {
        baseline: f64,
        width: Option<f64>,
        height: Option<f64>,
    },
    Metrics {
        advance: f64,
        ascent: f64,
        descent: f64,
        viewport: Rect,
    },
}

impl Geometry {
    fn build(self, asset: ImageAsset) -> Result<FormulaBox> {
        match self {
            Self::Baseline {
                baseline,
                width: Some(width),
                ..
            } => FormulaBox::from_asset_with_width(asset, baseline, width),
            Self::Baseline {
                baseline,
                height: Some(height),
                ..
            } => FormulaBox::from_asset_with_height(asset, baseline, height),
            Self::Baseline { baseline, .. } => FormulaBox::from_asset(asset, baseline),
            Self::Metrics {
                advance,
                ascent,
                descent,
                viewport,
            } => FormulaBox::with_metrics(asset, advance, ascent, descent, viewport),
        }
    }
}

enum Input {
    File(PathBuf, Geometry),
    Bound(BindingRequirement),
}

impl Input {
    fn read(item: &Item) -> Result<Self> {
        if item
            .as_table_like()
            .is_some_and(toml_edit::TableLike::is_empty)
        {
            return Err(invalid(
                "formula requires an asset with metrics or a complete box binding",
            ));
        }
        if item.get("binding").is_some() {
            super::codec::table(item, &["binding", "key", "index"])?;
            return Ok(Self::Bound(BindingRequirement::content_role(
                item,
                "formula".into(),
                BindingValueType::FormulaBox,
                None,
            )?));
        }
        let baseline = item.get("baseline").is_some();
        let fields = grammar::record_fields(item, if baseline { BASELINE } else { METRICS })?;
        let asset: String = field(fields, "asset", None)?;
        if asset.is_empty() {
            return Err(invalid("formula asset requires a local path"));
        }
        let nonnegative = |key| -> Result<f64> {
            let value = field::<f64>(fields, key, None)?;
            if value < 0. {
                return Err(invalid(format!("{key} must be nonnegative")));
            }
            Ok(value)
        };
        let geometry = if baseline {
            let dimension = |key| -> Result<Option<f64>> {
                let value = fields.get(key).map(|v| f64::decode(v, None)).transpose()?;
                if value.is_some_and(|v| v <= 0.) {
                    return Err(invalid(format!("{key} must be positive")));
                }
                Ok(value)
            };
            let width = dimension("width")?;
            let height = dimension("height")?;
            if width.is_some() && height.is_some() {
                return Err(invalid("supply only one of width or height"));
            }
            let baseline = nonnegative("baseline")?;
            if height.is_some_and(|h| baseline > h) {
                return Err(invalid("baseline exceeds height"));
            }
            Geometry::Baseline {
                baseline,
                width,
                height,
            }
        } else {
            let advance = nonnegative("advance")?;
            let ascent = nonnegative("ascent")?;
            let descent = nonnegative("descent")?;
            let viewport = field(fields, "viewport", None)?;
            FormulaBox::validate_metrics(advance, ascent, descent, viewport)?;
            Geometry::Metrics {
                advance,
                ascent,
                descent,
                viewport,
            }
        };
        Ok(Self::File(asset.into(), geometry))
    }
}

struct Leaf {
    run: TextRun,
    input: Input,
    path: String,
}

#[derive(Default)]
pub(crate) struct Formulas(Vec<Leaf>);

impl Formulas {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<()> {
        for leaf in self.0 {
            crate::operation::check()?;
            let value = match leaf.input {
                Input::File(path, geometry) => resolver
                    .asset_path(&path)
                    .and_then(|asset| geometry.build(asset))
                    .map_err(|e| e.with_prefix(&leaf.path))?,
                Input::Bound(req) => resolver
                    .formula_box(&req.reference)
                    .map_err(|e| req.context(e))?,
            };
            leaf.run.supply_formula(value)?;
        }
        Ok(())
    }
}

// Codec is synchronous and context-free. Scope its side inputs to one
// blueprint, restoring the enclosing owner even on errors or unwinding.
// Identities are only compared while the borrowed TOML tree is alive.
enum Reading {
    Full(HashMap<*const Item, Leaf>),
    Projection,
}
thread_local! {
    static READING: RefCell<Option<Reading>> = const { RefCell::new(None) };
}

#[must_use]
pub(crate) struct ReadScope(Option<Reading>);

impl Drop for ReadScope {
    fn drop(&mut self) {
        READING.replace(self.0.take());
    }
}

impl ReadScope {
    pub(crate) fn begin() -> Self {
        Self(READING.replace(Some(Reading::Full(HashMap::new()))))
    }

    // Projection consumes only declaration kinds and local attributes.
    // It never installs these runs on a live figure.
    pub(super) fn project<T>(read: impl FnOnce() -> Result<T>) -> Result<T> {
        let _scope = Self(READING.replace(Some(Reading::Projection)));
        read()
    }

    pub(crate) fn finish(
        self,
        item: &Item,
        path: &str,
        requirements: &mut Vec<BindingRequirement>,
    ) -> Result<Formulas> {
        let Some(Reading::Full(mut pending)) = READING.take() else {
            unreachable!("active full text reader")
        };
        drop(self);
        let mut formulas = Formulas::default();
        formulas.collect(item, path, requirements, &mut pending)?;
        if !pending.is_empty() {
            return Err(invalid(format!(
                "{path}: formula outside its declaration owner"
            )));
        }
        Ok(formulas)
    }
}

impl Formulas {
    fn collect(
        &mut self,
        item: &Item,
        path: &str,
        requirements: &mut Vec<BindingRequirement>,
        pending: &mut HashMap<*const Item, Leaf>,
    ) -> Result<()> {
        if pending.is_empty() {
            return Ok(());
        }
        crate::operation::check()?;
        if let Some(mut leaf) = pending.remove(&std::ptr::from_ref(item)) {
            path.clone_into(&mut leaf.path);
            if let Input::Bound(req) = &mut leaf.input {
                path.clone_into(&mut req.role);
                requirements.push(req.clone());
            }
            self.0.push(leaf);
        } else if let Some(fields) = item.as_table_like() {
            for (name, child) in fields.iter() {
                self.collect(
                    child,
                    &format!("{path}.{}", toml_edit::Key::new(name)),
                    requirements,
                    pending,
                )?;
            }
        } else if item.is_array() || item.is_array_of_tables() {
            for (i, child) in array_items(item)?.enumerate() {
                self.collect(child, &format!("{path}[{i}]"), requirements, pending)?;
            }
        }
        Ok(())
    }
}

pub(super) fn decode(item: &Item) -> Result<TextRun> {
    let input = Input::read(item)?;
    READING.with_borrow_mut(|scope| {
        let Some(reader) = scope else {
            return Err(invalid("formula requires a native text owner"));
        };
        let Reading::Full(pending) = reader else {
            return Ok(TextRun::pending_formula());
        };
        Ok(pending
            .entry(std::ptr::from_ref(item))
            .or_insert_with(|| Leaf {
                run: TextRun::pending_formula(),
                input,
                path: String::new(),
            })
            .run
            .clone())
    })
}

struct Writing {
    context: Capture,
    error: Option<crate::Error>,
}
thread_local! {
    static WRITING: RefCell<Option<Writing>> = const { RefCell::new(None) };
}
struct WriteScope(Option<Writing>);
impl Drop for WriteScope {
    fn drop(&mut self) {
        WRITING.replace(self.0.take());
    }
}

pub(crate) fn capture<T>(
    context: &mut Capture,
    write: impl FnOnce(&mut Capture) -> Result<T>,
) -> Result<T> {
    let scope = WriteScope(WRITING.replace(Some(Writing {
        context: context.text_owner(),
        error: None,
    })));
    let value = write(context)?;
    let result = WRITING.take().expect("active text writer");
    drop(scope);
    if let Some(error) = result.error {
        return Err(error);
    }
    context.warnings.extend(result.context.warnings);
    Ok(value)
}

fn encode_box(value: &FormulaBox, context: &mut Capture) -> Result<Value> {
    if let Some(origin) = &value.origin {
        return context.content_reference(origin, "formula", "formula");
    }
    let Some(path) = value.asset().source_path() else {
        return Ok(context.independent("formula"));
    };
    let mut fields = InlineTable::new();
    fields.insert(
        "asset",
        path.to_str()
            .ok_or_else(|| invalid("formula asset path requires Unicode"))?
            .into(),
    );
    if matches!(value.sizing, FormulaSizing::Metrics) {
        fields.insert("advance", value.advance().encode());
        fields.insert("ascent", value.ascent().encode());
        fields.insert("descent", value.descent().encode());
        fields.insert("viewport", value.viewport().encode());
    } else {
        fields.insert("baseline", value.ascent().encode());
        match value.sizing {
            FormulaSizing::Width => {
                fields.insert("width", value.viewport().width().encode());
            }
            FormulaSizing::Height => {
                fields.insert("height", value.viewport().height().encode());
            }
            _ => {}
        }
    }
    Ok(fields.into())
}

pub(super) fn encode(run: &TextRun) -> Value {
    WRITING.with_borrow_mut(|active| {
        // Codec::encode is infallible. A content leaf outside a Full
        // owner must fail the declaration check, never turn into prose or
        // introduce a binding in a Style document.
        let Some(writer) = active else {
            return InlineTable::new().into();
        };
        let encoded = run
            .get_formula()
            .ok_or_else(|| invalid("unresolved formula in native text"))
            .and_then(|value| encode_box(value, &mut writer.context));
        match encoded {
            Ok(value) => value,
            Err(error) => {
                writer.error = Some(error);
                InlineTable::new().into()
            }
        }
    })
}
