//! Text and guide declarations are decoded during inventory, before a
//! Resolver exists. Each native blueprint adopts its formula boxes and
//! image keys only when it is built.
use std::{cell::RefCell, collections::HashMap, path::PathBuf};

use serde_json::json;
use toml_edit::{InlineTable, Item, Value};

use crate::{
    composition::{FormulaSizing, ImageAsset},
    guides::symbol::{ImageInput, ImagePart, KeySpec},
    layout::Rect,
    FormulaBox, Result, TextRun,
};

use super::{
    capture::Capture,
    codec::{array_items, field, invalid, Codec, Encode, Writer},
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
        grammar::one_of([
            grammar::with(
                grammar::record(ctx, BASELINE),
                grammar::at_most_one(&["width", "height"]),
            ),
            grammar::record(ctx, METRICS),
            super::keys::object_reference_schema(ctx),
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

enum Graphic {
    Formula(TextRun, Input),
    Image(ImagePart, ImageSource),
    Tile(ImageAsset, PathBuf),
}

enum ImageSource {
    Path(PathBuf),
    Bound(BindingRequirement),
}

struct Leaf {
    graphic: Graphic,
    path: String,
}

#[derive(Default)]
pub(crate) struct Formulas(Vec<Leaf>);

impl Formulas {
    pub(crate) fn resolve(self, resolver: &mut Resolver<'_>) -> Result<()> {
        for leaf in self.0 {
            crate::operation::check()?;
            match leaf.graphic {
                Graphic::Formula(run, input) => {
                    let value = match input {
                        Input::File(path, geometry) => resolver
                            .asset_path(&path)
                            .and_then(|asset| geometry.build(asset))
                            .map_err(|e| e.with_prefix(&leaf.path))?,
                        Input::Bound(req) => resolver
                            .formula_box(&req.reference)
                            .map_err(|e| req.context(e))?,
                    };
                    run.supply_formula(value)?;
                }
                Graphic::Tile(slot, path) => {
                    slot.supply_tile(
                        resolver
                            .asset_path(&path)
                            .map_err(|e| e.with_prefix(&leaf.path))?,
                    )?;
                }
                Graphic::Image(part, source) => {
                    let input = match source {
                        ImageSource::Path(path) => ImageInput {
                            asset: resolver
                                .asset_path(&path)
                                .map_err(|e| e.with_prefix(&leaf.path))?,
                            origin: None,
                        },
                        ImageSource::Bound(req) => {
                            let value = req.content(resolver)?;
                            let crate::composition::DeclaredContent::Fixed(
                                crate::composition::FixedSource::Image(asset),
                            ) = value.0
                            else {
                                return Err(invalid("expected a legend image asset")
                                    .with_prefix(&leaf.path));
                            };
                            ImageInput {
                                asset,
                                origin: value.1,
                            }
                        }
                    };
                    part.supply(input).map_err(|e| e.with_prefix(&leaf.path))?;
                }
            }
        }
        Ok(())
    }
}

// Decoding is synchronous and context-free. Scope its side inputs to one
// blueprint, restoring the enclosing owner even on errors or unwinding.
// Identities are only compared while the borrowed TOML tree is alive.
enum Reading {
    Full(HashMap<*const Item, Leaf>),
    Projection,
    Replay(HashMap<*const Item, ImageAsset>),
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
                "{path}: graphic outside its declaration owner"
            )));
        }
        Ok(formulas)
    }
}

// A mapped draw is decoded once per occurrence. Keep the same native tile
// slots as the enclosing reader, indexed by node identity in the immutable
// copy. Only the enclosing ReadScope resolves them, against its own base.
pub(crate) struct StyleTemplate {
    item: std::sync::Arc<Item>,
    tiles: HashMap<*const Item, ImageAsset>,
}

impl StyleTemplate {
    pub(crate) fn read(item: &Item, path: &str) -> Result<Self> {
        crate::builder::recipe::style::PlotStyle::read(item, path, false)?;
        let mut template = Self {
            item: std::sync::Arc::new(item.clone()),
            tiles: HashMap::new(),
        };
        READING.with_borrow(|scope| {
            if let Some(Reading::Full(pending)) = scope {
                if !pending.is_empty() {
                    copy_slots(
                        item,
                        &template.item,
                        &|node| match &pending.get(&node)?.graphic {
                            Graphic::Tile(slot, _) => Some(slot.clone()),
                            _ => None,
                        },
                        &mut template.tiles,
                    )?;
                }
            }
            Ok(template)
        })
    }

    pub(crate) fn item(&self) -> &std::sync::Arc<Item> {
        &self.item
    }

    // An overlay's scientific primary retains a subset of the draw's
    // roles. Reuse only corresponding nodes, never a file-name lookup.
    pub(crate) fn overlay(
        &self,
        item: &Item,
        primary: bool,
    ) -> Result<crate::builder::recipe::style::PlotStyle> {
        let mut slots = HashMap::new();
        if primary && !self.tiles.is_empty() {
            copy_slots(
                &self.item,
                item,
                &|node| self.tiles.get(&node).cloned(),
                &mut slots,
            )?;
        }
        let _scope = ReadScope(READING.replace(Some(Reading::Replay(slots))));
        crate::builder::recipe::style::PlotStyle::read(item, "map.overlay", false)
    }

    pub(crate) fn plot(&self, path: &str) -> Result<crate::builder::recipe::style::PlotStyle> {
        let _scope = ReadScope(READING.replace(Some(Reading::Replay(self.tiles.clone()))));
        crate::builder::recipe::style::PlotStyle::read(&self.item, path, false)
    }
}

fn copy_slots(
    original: &Item,
    copy: &Item,
    lookup: &impl Fn(*const Item) -> Option<ImageAsset>,
    tiles: &mut HashMap<*const Item, ImageAsset>,
) -> Result<()> {
    crate::operation::check()?;
    if let Some(slot) = lookup(std::ptr::from_ref(original)) {
        tiles.insert(std::ptr::from_ref(copy), slot);
    } else if let Some(fields) = original.as_table_like() {
        for (key, child) in fields.iter() {
            if let Some(target) = copy.get(key) {
                copy_slots(child, target, lookup, tiles)?;
            }
        }
    } else if (original.is_array() || original.is_array_of_tables())
        && (copy.is_array() || copy.is_array_of_tables())
    {
        let source = array_items(original)?;
        let target = array_items(copy)?;
        if source.len() == target.len() {
            for (child, to) in source.zip(target) {
                copy_slots(child, to, lookup, tiles)?;
            }
        }
    }
    Ok(())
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
            if let Graphic::Formula(_, Input::Bound(req))
            | Graphic::Image(_, ImageSource::Bound(req)) = &mut leaf.graphic
            {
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
        let leaf = pending
            .entry(std::ptr::from_ref(item))
            .or_insert_with(|| Leaf {
                graphic: Graphic::Formula(TextRun::pending_formula(), input),
                path: String::new(),
            });
        let Graphic::Formula(run, _) = &leaf.graphic else {
            return Err(invalid("conflicting graphic roles"));
        };
        Ok(run.clone())
    })
}

pub(crate) fn tile(item: &Item) -> Result<ImageAsset> {
    let path = PathBuf::from(
        item.as_str()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| invalid("tile image requires a local path"))?,
    );
    READING.with_borrow_mut(|scope| {
        if let Some(Reading::Replay(tiles)) = scope {
            return tiles
                .get(&std::ptr::from_ref(item))
                .cloned()
                .ok_or_else(|| invalid("tile outside its style template"));
        }
        let Some(Reading::Full(pending)) = scope else {
            // A projection can re-encode the declaration, without opening it.
            return Ok(ImageAsset::pending_tile(path));
        };
        let leaf = pending
            .entry(std::ptr::from_ref(item))
            .or_insert_with(|| Leaf {
                graphic: Graphic::Tile(ImageAsset::pending_tile(path.clone()), path),
                path: String::new(),
            });
        let Graphic::Tile(slot, _) = &leaf.graphic else {
            return Err(invalid("conflicting graphic roles"));
        };
        Ok(slot.clone())
    })
}

pub(super) fn image(item: &Item, key: KeySpec) -> Result<ImagePart> {
    let source = if let Some(path) = item.as_str() {
        if path.is_empty() {
            return Err(invalid("legend image requires a local path"));
        }
        ImageSource::Path(path.into())
    } else {
        super::codec::table(item, &["binding", "key", "index"])?;
        ImageSource::Bound(BindingRequirement::content_role(
            item,
            "asset".into(),
            BindingValueType::Asset,
            None,
        )?)
    };
    READING.with_borrow_mut(|scope| {
        let Some(reader) = scope else {
            return Err(invalid("image requires a guide owner"));
        };
        let part = ImagePart::pending(key);
        let Reading::Full(pending) = reader else {
            return Ok(part);
        };
        let leaf = pending
            .entry(std::ptr::from_ref(item))
            .or_insert_with(|| Leaf {
                graphic: Graphic::Image(part, source),
                path: String::new(),
            });
        let Graphic::Image(part, _) = &leaf.graphic else {
            return Err(invalid("conflicting graphic roles"));
        };
        Ok(part.clone())
    })
}

pub(crate) fn capture<T>(
    context: &mut Capture,
    write: impl FnOnce(&mut Capture, Writer<'_>) -> Result<T>,
) -> Result<T> {
    let mut text = context.text_owner();
    let value = write(context, Some(&mut text))?;
    context.warnings.extend(text.warnings);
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

pub(super) fn encode(run: &TextRun, writer: Writer<'_>) -> Result<Value> {
    let owner = writer.ok_or_else(|| invalid("formula requires a full content owner"))?;
    let value = run
        .get_formula()
        .ok_or_else(|| invalid("unresolved formula in native text"))?;
    encode_box(value, owner)
}
