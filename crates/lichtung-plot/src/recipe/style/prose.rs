//! Content-free Text appearances. An address names declaration roles, never
//! source text, sibling ordinals, or positions in a formula's parsed tree.
use std::collections::{BTreeMap, BTreeSet};

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    recipe::{
        codec::{field, invalid, Codec},
        schema::{self as grammar, Schema},
        text::{read_block, script_children, BLOCK_LAYOUT, BLOCK_STYLE, SCRIPTS},
    },
    text::{TextRun, TextRunStyle},
    Result, Text,
};

#[derive(PartialEq)]
pub(crate) struct ProseStyle {
    block: Text,
    fragments: BTreeMap<String, TextRunStyle>,
}

const FIELDS: &[grammar::Field] = &[
    BLOCK_STYLE,
    BLOCK_LAYOUT,
    grammar::custom("fragments", false, |ctx| {
        let slots = grammar::names(SCRIPTS);
        let mut map = grammar::dictionary(ctx.reference::<TextRunStyle>());
        map["propertyNames"] = serde_json::json!({
            "pattern": format!(r"^((span|subscript|superscript|scripts\.({}))\.)*(plain|math|span|scripts|subscript|superscript)$", slots.join("|"))
        });
        map
    }),
];

fn valid_role(path: &str) -> bool {
    let mut steps = path.split('.').peekable();
    while let Some(step) = steps.next() {
        match step {
            "plain" | "math" => return steps.peek().is_none(),
            "span" | "subscript" | "superscript" => {}
            "scripts" if steps.peek().is_none() => return true,
            "scripts" => {
                if !steps
                    .next()
                    .is_some_and(|slot| SCRIPTS.iter().any(|s| s.name == slot))
                    || steps.peek().is_none()
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

// Both paths are scratch space. Only the role is portable; the ordinal
// path is used for a native edit after resolving against this exact target.
fn visit(
    text: &Text,
    mut inspect: impl FnMut(&str, &[usize], &TextRun) -> Result<()>,
) -> Result<()> {
    let mut role = String::new();
    let mut location = Vec::new();
    let mut stack = vec![(None::<&TextRun>, text.parts().iter().enumerate(), 0)];
    while let Some((parent, siblings, prefix)) = stack.last_mut() {
        crate::operation::check()?;
        let Some((index, run)) = siblings.next() else {
            stack.pop();
            location.pop();
            continue;
        };
        role.truncate(*prefix);
        if !role.is_empty() {
            role.push('.');
        }
        if let Some(parent @ TextRun::Scripts(_)) = parent {
            let (slot, _) = script_children(parent)
                .nth(index)
                .expect("actual script child");
            role.push_str(slot);
            role.push('.');
        }
        role.push_str(match run {
            TextRun::Plain(_) => "plain",
            TextRun::Math(_) => "math",
            TextRun::Span(_) => "span",
            TextRun::Subscript(_) => "subscript",
            TextRun::Superscript(_) => "superscript",
            TextRun::Scripts(_) => "scripts",
        });
        location.push(index);
        inspect(&role, &location, run)?;
        if run.children().is_empty() {
            location.pop();
        } else {
            stack.push((Some(run), run.children().iter().enumerate(), role.len()));
        }
    }
    Ok(())
}

impl ProseStyle {
    fn empty() -> Self {
        Self {
            block: Text::UNSET,
            fragments: BTreeMap::new(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.block == Text::UNSET && self.fragments.is_empty()
    }

    pub(crate) fn capture(text: &Text) -> Result<Self> {
        let mut style = Self {
            block: text.appearance_only(),
            fragments: BTreeMap::new(),
        };
        visit(text, |role, _, run| {
            if let Some(local) = run.get_style() {
                style.fragments.insert(role.to_owned(), local.clone());
            }
            Ok(())
        })?;
        // Unstyled siblings also participate in uniqueness.
        style.resolve(text, |_, _, _| {})?;
        Ok(style)
    }

    fn resolve(
        &self,
        text: &Text,
        mut matched: impl FnMut(&[usize], &TextRun, &TextRunStyle),
    ) -> Result<()> {
        if self.fragments.is_empty() {
            return Ok(());
        }
        let mut seen = BTreeSet::new();
        visit(text, |role, location, run| {
            if let Some((key, style)) = self.fragments.get_key_value(role) {
                if !seen.insert(key) {
                    return Err(invalid(format!("ambiguous fragments.{role}")));
                }
                matched(location, run, style);
            }
            Ok(())
        })?;
        if let Some(role) = self.fragments.keys().find(|key| !seen.contains(*key)) {
            return Err(invalid(format!("missing target for fragments.{role}")));
        }
        Ok(())
    }

    pub(crate) fn insert(fields: &mut InlineTable, name: &str, text: &Text) -> Result<()> {
        let style = Self::capture(text).map_err(|e| e.with_prefix(name))?;
        if !style.is_empty() {
            fields.insert(name, style.encode());
        }
        Ok(())
    }

    pub(crate) fn read(fields: &dyn TableLike, name: &str) -> Result<Self> {
        field(fields, name, Some(Self::empty()))
    }

    pub(crate) fn apply(&self, target: &mut Text, name: &str) -> Result<()> {
        let mut edits = Vec::new();
        self.resolve(target, |location, run, style| {
            if run.get_style() != Some(style) {
                edits.push((location.to_vec(), run.clone().style(style.clone())));
            }
        })
        .map_err(|e| e.with_prefix(name))?;
        // Parents precede their descendants, so no later patch can undo a
        // child edit. Native replacement owns alt and import invalidation.
        let mut updated = target.clone();
        for (location, replacement) in edits {
            updated = updated
                .replace_run(location, replacement)
                .map_err(|e| e.with_prefix(name))?;
        }
        updated.apply_appearance(self.block.clone());
        *target = updated;
        Ok(())
    }
}

impl Codec for ProseStyle {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, FIELDS)
    }

    fn encode(&self) -> Value {
        let mut value = self.block.encode();
        if !self.fragments.is_empty() {
            let fragments: InlineTable = self
                .fragments
                .iter()
                .map(|(key, style)| (key.as_str(), style.encode()))
                .collect();
            value
                .as_inline_table_mut()
                .expect("content-free block")
                .insert("fragments", fragments.into());
        }
        value
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        let mut style = Self {
            block: read_block(Text::UNSET, fields)?,
            fragments: BTreeMap::new(),
        };
        if let Some(fragments) = fields.get("fragments") {
            let map = fragments
                .as_table_like()
                .ok_or_else(|| invalid("expected a fragments table"))?;
            for (key, item) in map.iter() {
                if !valid_role(key) {
                    return Err(invalid(format!("invalid fragment role {key:?}")));
                }
                let local = TextRunStyle::decode(item, None)
                    .map_err(|e| e.with_prefix(&format!("fragments.{key}")))?;
                style.fragments.insert(key.to_owned(), local);
            }
        }
        Ok(style)
    }
}
