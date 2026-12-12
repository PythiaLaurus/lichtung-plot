//! Full text declarations. Only an intact import can stand in for its tree.

use crate::{
    recipe::{
        codec::{array_items, field, invalid, table_checked, Codec},
        schema::{self as grammar, Schema},
    },
    text::{TextLayout, TextRun, TextRunStyle},
    theme::TextTheme,
    Result, Text,
};
use serde_json::{json, Value as Shape};
use toml_edit::{InlineTable, Item, TableLike, Value};

use super::formula;

const ROOT: &[grammar::Field] = &[
    grammar::optional::<String>("plain"),
    formula::MATH,
    formula::MARKUP,
    grammar::custom("runs", false, runs_schema),
    grammar::optional::<String>("alt"),
    grammar::optional::<TextTheme>("style"),
    grammar::optional::<TextLayout>("layout"),
];
const RUN: &[grammar::Field] = &[
    grammar::optional::<String>("plain"),
    formula::MATH,
    grammar::custom("span", false, runs_schema),
    grammar::custom("subscript", false, run_schema),
    grammar::custom("superscript", false, run_schema),
    grammar::custom("scripts", false, |ctx| grammar::record(ctx, SCRIPTS)),
    grammar::optional::<String>("alt"),
    grammar::optional::<TextRunStyle>("style"),
];
const SCRIPTS: &[grammar::Field] = &[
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

// toml_edit admits 80 nested containers. Leave room for the owner, leaf
// style, font stacks and feature records. Imports serialize as one source.
const RUN_BUDGET: usize = 64;
fn descend(budget: usize, cost: usize) -> Result<usize> {
    budget
        .checked_sub(cost)
        .ok_or_else(|| invalid("text run tree exceeds the recipe nesting limit"))
}

impl Text {
    pub(crate) fn validate_recipe_text(&self, role: &str) -> Result<()> {
        self.validate_content(role)?;
        if self.get_markup_source().is_some() {
            return Ok(());
        }
        let mut pending = vec![(self.parts().iter(), RUN_BUDGET)];
        while let Some((siblings, budget)) = pending.last_mut() {
            if let Some(run) = siblings.next() {
                let cost = if matches!(run, TextRun::Span(_) | TextRun::Scripts(_)) {
                    2
                } else {
                    1
                };
                let remaining = descend(*budget, cost).map_err(|e| e.with_prefix(role))?;
                if !run.children().is_empty() {
                    pending.push((run.children().iter(), remaining));
                }
            } else {
                pending.pop();
            }
        }
        Ok(())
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
            ctx.reference::<String>(),
            grammar::with(appearance, json!({"minProperties":1})),
            node_schema(ctx, ROOT, ROOT_KINDS),
        ])
    }

    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(style) = self.get_style() {
            fields.insert("style", style.encode());
        }
        if let Some(layout) = self.get_layout() {
            fields.insert("layout", layout.encode());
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
                        let plain = run.get_source().expect("literal source");
                        if fields.is_empty() {
                            return plain.into();
                        }
                        fields.insert("plain", plain.into());
                    } else {
                        formula::encode(run, &mut fields);
                    }
                }
                runs => {
                    fields.insert("runs", encode_runs(runs));
                }
            }
        }
        fields.into()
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
            Some("runs") => Self::runs(decode_runs(&item["runs"], RUN_BUDGET)?),
            None if !fields.is_empty() && !fields.contains_key("alt") => Self::UNSET,
            _ => return Err(invalid("expected text content or a local style/layout")),
        };
        if let Some(alt) = fields.get("alt") {
            value = value.alt_text(String::decode(alt, None)?);
        }
        if value.is_provided() {
            value.validate_content("text")?;
        }
        if let Some(style) = fields.get("style") {
            value = value.style(TextTheme::decode(style, None)?);
        }
        if let Some(layout) = fields.get("layout") {
            value = value.layout(TextLayout::decode(layout, None)?);
        }
        Ok(value)
    }
}

fn encode_runs(runs: &[TextRun]) -> Value {
    Value::Array(runs.iter().map(encode_run).collect())
}

fn encode_run(run: &TextRun) -> Value {
    let mut fields = InlineTable::new();
    match run {
        TextRun::Plain(_) => {
            fields.insert("plain", run.get_source().expect("literal source").into());
        }
        TextRun::Math(_) => formula::encode(run, &mut fields),
        TextRun::Span(_) => {
            fields.insert("span", encode_runs(run.children()));
        }
        TextRun::Subscript(_) => {
            fields.insert("subscript", encode_run(&run.children()[0]));
        }
        TextRun::Superscript(_) => {
            fields.insert("superscript", encode_run(&run.children()[0]));
        }
        TextRun::Scripts(_) => {
            let mut scripts = InlineTable::new();
            for (spec, child) in SCRIPTS.iter().zip([
                run.get_base(),
                run.get_left_subscript(),
                run.get_left_superscript(),
                run.get_subscript(),
                run.get_superscript(),
            ]) {
                if let Some(child) = child {
                    scripts.insert(spec.name, encode_run(child));
                }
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
    fields.into()
}

fn decode_runs(item: &Item, budget: usize) -> Result<Vec<TextRun>> {
    array_items(item)?
        .enumerate()
        .map(|(index, child)| {
            crate::operation::check()?;
            decode_run(child, budget).map_err(|e| e.with_prefix(&format!("text run [{index}]")))
        })
        .collect()
}

fn decode_run(item: &Item, budget: usize) -> Result<TextRun> {
    let remaining = descend(budget, 1)?;
    if let Some(plain) = item.as_str() {
        return Ok(plain.into());
    }
    if item.is_array() || item.is_array_of_tables() {
        return Ok(TextRun::span(decode_runs(item, descend(remaining, 1)?)?));
    }
    let (fields, kind) = node_fields(item, RUN, RUN_KINDS)?;
    let mut run = match kind {
        Some("plain") => TextRun::from(field::<String>(fields, "plain", None)?),
        Some("math") => formula::decode(&item["math"], fields)?,
        Some("span") => TextRun::span(decode_runs(&item["span"], descend(remaining, 1)?)?),
        Some("subscript") => TextRun::Subscript(decode_run(&item["subscript"], remaining)?.into()),
        Some("superscript") => {
            TextRun::Superscript(decode_run(&item["superscript"], remaining)?.into())
        }
        Some("scripts") => decode_scripts(&item["scripts"], descend(remaining, 1)?)?,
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

fn decode_scripts(item: &Item, budget: usize) -> Result<TextRun> {
    let fields = grammar::record_fields(item, SCRIPTS)?;
    let base = fields
        .get("base")
        .ok_or_else(|| invalid("scripts require a base"))?;
    let mut run = TextRun::scripts(decode_run(base, budget)?);
    if let Some(child) = fields.get("left_subscript") {
        run = run.left_subscript(decode_run(child, budget)?);
    }
    if let Some(child) = fields.get("left_superscript") {
        run = run.left_superscript(decode_run(child, budget)?);
    }
    if let Some(child) = fields.get("subscript") {
        run = run.subscript(decode_run(child, budget)?);
    }
    if let Some(child) = fields.get("superscript") {
        run = run.superscript(decode_run(child, budget)?);
    }
    Ok(run)
}
