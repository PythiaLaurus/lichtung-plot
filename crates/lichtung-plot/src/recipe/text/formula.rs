//! A complete import carries a source map; a detached formula only has its own grammar.

use crate::{
    recipe::{
        codec::{choice, field, invalid, Codec, Encode},
        schema as grammar,
    },
    text::{MathBreaks, MathDirection, MathStyle, TextRun, TextSyntax},
    Result, Text,
};
use toml_edit::{InlineTable, Item, TableLike, Value};

choice!(TextSyntax {Math=>"math",Mathtext=>"mathtext",Mathml=>"mathml",Markdown=>"markdown",Html=>"html"});
choice!(MathBreaks {Explicit=>"explicit",Relations=>"relations",Binary=>"binary",RelationsAndBinary=>"relations_and_binary"});
choice!(MathDirection {LeftToRight=>"left_to_right",RightToLeft=>"right_to_left"});

const SOURCE: grammar::Field = grammar::mandatory::<String>("source");
const IMPORT: &[grammar::Field] = &[grammar::mandatory::<TextSyntax>("syntax"), SOURCE];
const MATHML: &[grammar::Field] = &[
    grammar::custom("syntax", true, |_| grammar::literal("mathml")),
    SOURCE,
];

pub(super) const MARKUP: grammar::Field =
    grammar::custom("markup", false, |ctx| grammar::record(ctx, IMPORT));
pub(super) const MATH: grammar::Field = grammar::custom("math", false, |ctx| {
    grammar::any_of([ctx.reference::<String>(), grammar::record(ctx, MATHML)])
});
pub(super) const OPTIONS: &[grammar::Field] = &[
    grammar::optional::<bool>("display"),
    grammar::custom("math_style", false, |_| {
        grammar::choices(&["script", "script_script"])
    }),
    grammar::optional::<MathBreaks>("math_breaks"),
    grammar::optional::<MathDirection>("math_direction"),
    grammar::custom("macros", false, |ctx| {
        grammar::dictionary(ctx.reference::<String>())
    }),
];

pub(super) fn source(syntax: TextSyntax, source: &str) -> Value {
    let mut fields = InlineTable::new();
    fields.insert("syntax", syntax.encode());
    fields.insert("source", source.into());
    fields.into()
}

pub(super) fn import(item: &Item) -> Result<Text> {
    let fields = grammar::record_fields(item, IMPORT)?;
    Text::from_markup(
        field::<String>(fields, "source", None)?,
        field(fields, "syntax", None)?,
    )
}

pub(super) fn encode(run: &TextRun, fields: &mut InlineTable) {
    let body = run.get_source().expect("formula source");
    let xml = run.get_syntax() == Some(TextSyntax::Mathml);
    fields.insert(
        "math",
        if xml {
            source(TextSyntax::Mathml, body)
        } else {
            body.into()
        },
    );
    // A detached leaf can override display and direction attributes in its XML.
    match run.get_math_style().expect("formula level") {
        MathStyle::Inline if !xml => (),
        MathStyle::Inline => {
            fields.insert("display", false.into());
        }
        MathStyle::Display => {
            fields.insert("display", true.into());
        }
        MathStyle::Script => {
            fields.insert("math_style", "script".into());
        }
        MathStyle::ScriptScript => {
            fields.insert("math_style", "script_script".into());
        }
    }
    let direction = run.get_math_direction().expect("formula direction");
    if xml || direction != MathDirection::default() {
        fields.insert("math_direction", direction.encode());
    }
    let breaks = run.get_math_breaks().expect("formula breaks");
    if breaks != MathBreaks::default() {
        fields.insert("math_breaks", breaks.encode());
    }
    if let Some(macros) = run.get_math_macros().filter(|m| !m.is_empty()) {
        let mut definitions = InlineTable::new();
        for (name, body) in macros {
            definitions.insert(name, body.encode());
        }
        fields.insert("macros", definitions.into());
    }
}

pub(super) fn decode(item: &Item, fields: &dyn TableLike) -> Result<TextRun> {
    let mut run = if let Some(body) = item.as_str() {
        TextRun::Math(body.into())
    } else {
        let xml = grammar::record_fields(item, MATHML)?;
        if field::<TextSyntax>(xml, "syntax", None)? != TextSyntax::Mathml {
            return Err(invalid("a structured math body requires syntax=\"mathml\""));
        }
        let text = Text::from_markup(field::<String>(xml, "source", None)?, TextSyntax::Mathml)?;
        text.parts()[0].clone()
    };
    if let Some(definitions) = fields.get("macros") {
        let macros = definitions
            .as_table_like()
            .ok_or_else(|| invalid("expected a macro table"))?;
        let values = macros
            .iter()
            .map(|(key, value)| Ok((key, String::decode(value, None)?)))
            .collect::<Result<Vec<_>>>()?;
        run = run.math_macros(values)?;
    }
    if let Some(style) = fields.get("math_style") {
        if fields.contains_key("display") {
            return Err(invalid("display and math_style are mutually exclusive"));
        }
        run = run.math_style(match style.as_str() {
            Some("script") => MathStyle::Script,
            Some("script_script") => MathStyle::ScriptScript,
            _ => return Err(invalid("expected script or script_script")),
        });
    } else if let Some(display) = fields.get("display") {
        run = run.math_style(if bool::decode(display, None)? {
            MathStyle::Display
        } else {
            MathStyle::Inline
        });
    }
    if let Some(direction) = fields.get("math_direction") {
        run = run.math_direction(MathDirection::decode(direction, None)?);
    }
    if let Some(breaks) = fields.get("math_breaks") {
        run = run.math_breaks(MathBreaks::decode(breaks, None)?);
    }
    Ok(run)
}
