//! Full text declarations. Only an intact import can stand in for its tree.

use crate::{
    recipe::{
        boxes,
        codec::{array_items, field, invalid, table_checked, Codec, Encode, TryEncode, Writer},
        schema::{self as grammar, Schema},
    },
    text::{TextLayout, TextRun, TextRunStyle},
    theme::TextTheme,
    Result, Text,
};
use serde_json::{json, Value as Shape};
use toml_edit::{InlineTable, Item, TableLike, Value};

use super::formula;

pub(in crate::recipe) const BLOCK_STYLE: grammar::Field = grammar::optional::<TextTheme>("style");
pub(in crate::recipe) const BLOCK_LAYOUT: grammar::Field =
    grammar::optional::<TextLayout>("layout");

const ROOT: &[grammar::Field] = &[
    grammar::optional::<String>("plain"),
    formula::MATH,
    formula::MARKUP,
    grammar::custom("runs", false, runs_schema),
    grammar::optional::<String>("alt"),
    BLOCK_STYLE,
    BLOCK_LAYOUT,
];
const RUN: &[grammar::Field] = &[
    grammar::optional::<String>("plain"),
    formula::MATH,
    grammar::custom("formula", false, boxes::schema),
    grammar::custom("span", false, runs_schema),
    grammar::custom("subscript", false, run_schema),
    grammar::custom("superscript", false, run_schema),
    grammar::custom("scripts", false, |ctx| grammar::record(ctx, SCRIPTS)),
    grammar::optional::<String>("alt"),
    grammar::optional::<TextRunStyle>("style"),
];
pub(in crate::recipe) const SCRIPTS: &[grammar::Field] = &[
    grammar::custom("base", true, run_schema),
    grammar::custom("left_subscript", false, run_schema),
    grammar::custom("left_superscript", false, run_schema),
    grammar::custom("subscript", false, run_schema),
    grammar::custom("superscript", false, run_schema),
];

const ROOT_KINDS: &[&str] = &["plain", "math", "markup", "runs"];
const RUN_KINDS: &[&str] = &[
    "plain",
    "math",
    "formula",
    "span",
    "subscript",
    "superscript",
    "scripts",
];

fn node_schema(ctx: &mut Schema, spec: &[grammar::Field], kinds: &[&str]) -> Shape {
    let options = formula::OPTIONS.iter().map(|f| f.name).collect::<Vec<_>>();
    let record = grammar::record(ctx, &[spec, formula::OPTIONS].concat());
    let record = grammar::with(
        record,
        json!({
            "if":grammar::required(&["math"]),
            "then":grammar::at_most_one(&["display","math_style"]),
            "else":grammar::forbidden(&options),
        }),
    );
    let record = grammar::with(
        record,
        json!({
            "if":grammar::required(&["macros"]),
            "then":{"properties":{"math":{"type":"string"}}}
        }),
    );
    grammar::with(record, grammar::exclusive(kinds))
}

fn runs_schema(ctx: &mut Schema) -> Shape {
    grammar::array(run_schema(ctx))
}

fn run_schema(ctx: &mut Schema) -> Shape {
    ctx.named("TextRun", |ctx| {
        grammar::any_of([
            ctx.reference::<String>(),
            runs_schema(ctx),
            node_schema(ctx, RUN, RUN_KINDS),
        ])
    })
}

fn node_fields<'a>(
    item: &'a Item,
    spec: &[grammar::Field],
    kinds: &[&'static str],
) -> Result<(&'a dyn TableLike, Option<&'static str>)> {
    let fields = table_checked(item, |key| {
        spec.iter().chain(formula::OPTIONS).any(|f| f.name == key)
    })?;
    let mut present = kinds.iter().copied().filter(|key| fields.contains_key(key));
    let kind = present.next();
    if present.next().is_some() {
        return Err(invalid(format!(
            "expected exactly one of {}",
            kinds.join(", ")
        )));
    }
    if kind != Some("math") {
        for option in formula::OPTIONS {
            if fields.contains_key(option.name) {
                return Err(invalid(format!("{} requires a math body", option.name)));
            }
        }
    }
    Ok((fields, kind))
}

impl Text {
    /// Required content includes an empty literal or run list, but not a
    /// style/layout request on a slot whose content is still absent.
    pub(crate) fn recipe_content_schema(ctx: &mut Schema) -> Shape {
        ctx.named("TextContent", |ctx| {
            grammar::any_of([
                ctx.reference::<String>(),
                node_schema(ctx, ROOT, ROOT_KINDS),
            ])
        })
    }

    pub(crate) fn require_recipe_content(self, role: &str) -> Result<Self> {
        if !self.is_provided() {
            return Err(invalid(format!("{role} requires text content")));
        }
        Ok(self)
    }

    pub(crate) fn validate_recipe_text(&self, role: &str) -> Result<()> {
        self.validate_content(role)?;
        if self.get_markup_source().is_some() {
            return Ok(());
        }
        // Every path starts in the runs array and every parent needs at
        // least one more container, even with the shortest legal spelling.
        // Bound recursion before encoding; the assembled document accounts
        // for the actual wrappers, owner and local appearance.
        let mut pending = vec![self.parts().iter()];
        while let Some(siblings) = pending.last_mut() {
            if let Some(run) = siblings.next() {
                if !run.children().is_empty() {
                    if pending.len() == crate::recipe::TOML_INLINE_LIMIT {
                        return Err(invalid(format!(
                            "{role}: text run tree exceeds TOML nesting limit"
                        )));
                    }
                    pending.push(run.children().iter());
                }
            } else {
                pending.pop();
            }
        }
        Ok(())
    }
}

impl TryEncode for Text {
    fn try_encode(&self, mut writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        if let Some(style) = self.get_style() {
            fields.insert("style", style.encode());
        }
        if let Some(layout) = self.get_layout() {
            fields.insert(
                "layout",
                layout.encode_field(writer.as_deref_mut(), "layout")?,
            );
        }
        if let Some(alt) = self.get_alt_text() {
            fields.insert("alt", alt.into());
        }
        if let Some((syntax, source)) = self.get_markup_source() {
            fields.insert("markup", formula::source(syntax, source));
        } else if self.is_provided() {
            match self.parts() {
                [run]
                    if run.get_style().is_none()
                        && run.get_alt_text().is_none()
                        && matches!(run, TextRun::Plain(_) | TextRun::Math(_)) =>
                {
                    if let TextRun::Plain(_) = run {
                        let plain = run
                            .get_source()
                            .ok_or_else(|| invalid("missing literal source"))?;
                        if fields.is_empty() {
                            return Ok(plain.into());
                        }
                        fields.insert("plain", plain.into());
                    } else {
                        formula::encode(run, &mut fields);
                    }
                }
                runs => {
                    fields.insert("runs", encode_runs(runs, writer)?);
                }
            }
        }
        Ok(fields.into())
    }
}

impl Codec for Text {
    fn schema(ctx: &mut Schema) -> Shape {
        let appearance = grammar::object(
            [
                ("style", ctx.reference::<TextTheme>()),
                ("layout", ctx.reference::<TextLayout>()),
            ],
            &[],
        );
        grammar::any_of([
            Self::recipe_content_schema(ctx),
            grammar::with(appearance, json!({"minProperties":1})),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(plain) = item.as_str() {
            let value = Self::new(plain);
            value.validate_content("text")?;
            return Ok(value);
        }
        let (fields, kind) = node_fields(item, ROOT, ROOT_KINDS)?;
        let mut value = match kind {
            Some("plain") => Self::new(field::<String>(fields, "plain", None)?),
            Some("math") => Self::runs(vec![formula::decode(&item["math"], fields)?]),
            Some("markup") => formula::import(&item["markup"])?,
            Some("runs") => Self::runs(decode_runs(&item["runs"])?),
            None if !fields.is_empty() && !fields.contains_key("alt") => Self::UNSET,
            _ => return Err(invalid("expected text content or a local style/layout")),
        };
        if let Some(alt) = fields.get("alt") {
            value = value.alt_text(String::decode(alt, None)?);
        }
        if value.is_provided() {
            value.validate_content("text")?;
        }
        read_block(value, fields)
    }
}

pub(in crate::recipe) fn read_block(mut text: Text, fields: &dyn TableLike) -> Result<Text> {
    if fields.contains_key("style") {
        text = text.style(field(fields, "style", None)?);
    }
    if fields.contains_key("layout") {
        text = text.layout(field(fields, "layout", None)?);
    }
    Ok(text)
}

fn encode_runs(runs: &[TextRun], mut writer: Writer<'_>) -> Result<Value> {
    runs.iter()
        .map(|run| encode_run(run, writer.as_deref_mut()))
        .collect::<Result<_>>()
        .map(Value::Array)
}

pub(in crate::recipe) fn script_children(
    run: &TextRun,
) -> impl Iterator<Item = (&'static str, &TextRun)> {
    SCRIPTS
        .iter()
        .zip([
            run.get_base(),
            run.get_left_subscript(),
            run.get_left_superscript(),
            run.get_subscript(),
            run.get_superscript(),
        ])
        .filter_map(|(spec, child)| child.map(|child| (spec.name, child)))
}

fn encode_run(run: &TextRun, mut writer: Writer<'_>) -> Result<Value> {
    crate::operation::check()?;
    if run.get_style().is_none() && run.get_alt_text().is_none() {
        match run {
            TextRun::Plain(_) => {
                return Ok(run
                    .get_source()
                    .ok_or_else(|| invalid("missing literal source"))?
                    .into())
            }
            TextRun::Span(_) => return encode_runs(run.children(), writer),
            _ => {}
        }
    }
    let mut fields = InlineTable::new();
    match run {
        TextRun::Plain(_) => {
            fields.insert(
                "plain",
                run.get_source()
                    .ok_or_else(|| invalid("missing literal source"))?
                    .into(),
            );
        }
        TextRun::Formula(_) => {
            fields.insert("formula", boxes::encode(run, writer)?);
        }
        TextRun::Math(_) => formula::encode(run, &mut fields),
        TextRun::Span(_) => {
            fields.insert("span", encode_runs(run.children(), writer)?);
        }
        TextRun::Subscript(_) => {
            fields.insert("subscript", encode_run(&run.children()[0], writer)?);
        }
        TextRun::Superscript(_) => {
            fields.insert("superscript", encode_run(&run.children()[0], writer)?);
        }
        TextRun::Scripts(_) => {
            let mut scripts = InlineTable::new();
            for (name, child) in script_children(run) {
                scripts.insert(name, encode_run(child, writer.as_deref_mut())?);
            }
            fields.insert("scripts", scripts.into());
        }
    }
    if let Some(style) = run.get_style() {
        fields.insert("style", style.encode());
    }
    if let Some(alt) = run.get_alt_text() {
        fields.insert("alt", alt.into());
    }
    Ok(fields.into())
}

// The TOML reader already checked the authored containers. In particular,
// a child array is a span without an additional inline table.
fn decode_runs(item: &Item) -> Result<Vec<TextRun>> {
    let children = array_items(item)?;
    let mut runs = Vec::new();
    crate::data::source::reserve_source(&mut runs, children.len())?;
    for (index, child) in children.enumerate() {
        crate::operation::check()?;
        runs.push(decode_run(child).map_err(|e| e.with_prefix(&format!("text run [{index}]")))?);
    }
    Ok(runs)
}

fn decode_run(item: &Item) -> Result<TextRun> {
    if let Some(plain) = item.as_str() {
        return Ok(plain.into());
    }
    if item.is_array() || item.is_array_of_tables() {
        return Ok(TextRun::span(decode_runs(item)?));
    }
    let (fields, kind) = node_fields(item, RUN, RUN_KINDS)?;
    let mut run = match kind {
        Some("plain") => TextRun::from(field::<String>(fields, "plain", None)?),
        Some("math") => formula::decode(&item["math"], fields)?,
        Some("formula") => boxes::decode(&item["formula"]).map_err(|e| e.with_prefix("formula"))?,
        Some("span") => TextRun::span(decode_runs(&item["span"])?),
        Some("subscript") => TextRun::Subscript(decode_run(&item["subscript"])?.into()),
        Some("superscript") => TextRun::Superscript(decode_run(&item["superscript"])?.into()),
        Some("scripts") => decode_scripts(&item["scripts"])?,
        _ => return Err(invalid("missing text run content")),
    };
    if let Some(style) = fields.get("style") {
        run = run.style(TextRunStyle::decode(style, None)?);
    }
    if let Some(alt) = fields.get("alt") {
        run = run.alt_text(String::decode(alt, None)?);
    }
    Ok(run)
}

fn decode_scripts(item: &Item) -> Result<TextRun> {
    let fields = grammar::record_fields(item, SCRIPTS)?;
    let base = fields
        .get("base")
        .ok_or_else(|| invalid("scripts require a base"))?;
    let mut run = TextRun::scripts(decode_run(base)?);
    if let Some(child) = fields.get("left_subscript") {
        run = run.left_subscript(decode_run(child)?);
    }
    if let Some(child) = fields.get("left_superscript") {
        run = run.left_superscript(decode_run(child)?);
    }
    if let Some(child) = fields.get("subscript") {
        run = run.subscript(decode_run(child)?);
    }
    if let Some(child) = fields.get("superscript") {
        run = run.superscript(decode_run(child)?);
    }
    Ok(run)
}
