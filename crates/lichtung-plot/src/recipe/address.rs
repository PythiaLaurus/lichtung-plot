//! Addresses emitted by the native declaration readers.

use toml_edit::{Item, Value};

use crate::Result;

use super::codec::invalid;

#[derive(Clone)]
enum Part {
    Field(String),
    Index(usize),
}

pub(super) struct Address(Vec<Part>);

impl Address {
    pub(super) fn parse(role: &str) -> Result<Self> {
        let mut parts = Vec::new();
        let mut rest = role;
        loop {
            let end = field_end(rest)?;
            let key = rest[..end]
                .parse::<toml_edit::Key>()
                .map_err(|_| invalid(format!("invalid role field in {role:?}")))?;
            parts.push(Part::Field(key.get().to_owned()));
            rest = &rest[end..];
            while let Some(suffix) = rest.strip_prefix('[') {
                let (index, after) = suffix
                    .split_once(']')
                    .ok_or_else(|| invalid(format!("invalid role address {role:?}")))?;
                let index = index
                    .parse::<usize>()
                    .map_err(|_| invalid(format!("invalid role address {role:?}")))?;
                parts.push(Part::Index(index));
                rest = after;
            }
            if rest.is_empty() {
                return Ok(Self(parts));
            }
            rest = rest
                .strip_prefix('.')
                .ok_or_else(|| invalid(format!("invalid role address {role:?}")))?;
        }
    }

    pub(super) fn item<'a>(&self, mut item: &'a Item) -> Result<&'a Item> {
        for part in &self.0 {
            item = part
                .get(item)
                .ok_or_else(|| invalid("invalid role address"))?;
        }
        Ok(item)
    }

    pub(super) fn item_mut<'a>(&self, mut item: &'a mut Item) -> Result<&'a mut Item> {
        for part in &self.0 {
            item = part
                .get_mut(item)
                .ok_or_else(|| invalid("invalid role address"))?;
        }
        Ok(item)
    }

    pub(super) fn group_bindings<'a>(&self, mut item: &'a Item) -> Result<Vec<&'a str>> {
        let mut names = Vec::new();
        for (index, part) in self.0.iter().enumerate() {
            if matches!(part, Part::Field(_)) {
                let fields = item
                    .as_table_like()
                    .ok_or_else(|| invalid("invalid role group"))?;
                if let Some(name) = fields.get("binding").and_then(Item::as_str) {
                    names.push(name);
                }
            }
            if index + 1 < self.0.len() {
                item = part
                    .get(item)
                    .ok_or_else(|| invalid("invalid role address"))?;
            }
        }
        Ok(names)
    }

    pub(super) fn set_reference(&self, mut item: &mut Item, value: Value) -> Result<()> {
        for (index, part) in self.0.iter().enumerate() {
            if let Part::Field(name) = part {
                let fields = item
                    .as_table_like_mut()
                    .ok_or_else(|| invalid("invalid role group"))?;
                if fields.get("binding").is_some_and(Item::is_str) {
                    fields.remove("binding");
                }
                if index + 1 == self.0.len() {
                    fields.insert(name, Item::Value(value));
                    return Ok(());
                }
            }
            item = part
                .get_mut(item)
                .ok_or_else(|| invalid("invalid role address"))?;
        }
        Err(invalid("role path does not select a data field"))
    }

    /// Find the actual authored use point supplying this expanded role.
    pub(super) fn enclosing_use(&self, mut item: &Item) -> Result<Option<Self>> {
        for (index, part) in self.0.iter().enumerate() {
            if item.get("use").is_some_and(Item::is_str) {
                return Ok(Some(Self(self.0[..index].to_vec())));
            }
            item = part
                .get(item)
                .ok_or_else(|| invalid("invalid authored role address"))?;
        }
        Ok(None)
    }
}

impl Part {
    fn get<'a>(&self, item: &'a Item) -> Option<&'a Item> {
        match self {
            Self::Field(name) => item.get(name.as_str()),
            Self::Index(index) => item.get(*index),
        }
    }

    fn get_mut<'a>(&self, item: &'a mut Item) -> Option<&'a mut Item> {
        match self {
            Self::Field(name) => item.as_table_like_mut()?.get_mut(name),
            Self::Index(index) => item.get_mut(*index),
        }
    }
}

fn field_end(rest: &str) -> Result<usize> {
    if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
        let mut escaped = false;
        for (index, character) in rest.char_indices().skip(1) {
            if escaped {
                escaped = false;
            } else if quote == '"' && character == '\\' {
                escaped = true;
            } else if character == quote {
                return Ok(index + character.len_utf8());
            }
        }
        Err(invalid("unterminated quoted role field"))
    } else {
        Ok(rest.find(['.', '[']).unwrap_or(rest.len()))
    }
}
