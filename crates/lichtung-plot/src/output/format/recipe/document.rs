use crate::data::RawKey;
use crate::output::DocumentMetadata;
use crate::recipe::codec::{field, Codec, Encode};
use crate::recipe::schema::{self as grammar, Schema};
use crate::Result;
use toml_edit::{InlineTable, Item, Value};

const FIELDS: &[grammar::Field] = &[
    grammar::optional::<String>("title"),
    grammar::optional::<String>("author"),
    grammar::optional::<String>("subject"),
    grammar::optional::<Vec<String>>("keywords"),
    grammar::optional::<String>("creator"),
    grammar::custom("creation_time", false, crate::recipe::keys::instant_schema),
];

impl Encode for DocumentMetadata {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (key, value) in [
            ("title", &self.title),
            ("author", &self.author),
            ("subject", &self.subject),
            ("creator", &self.creator),
        ] {
            if let Some(value) = value {
                fields.insert(key, value.encode());
            }
        }
        if !self.keywords.is_empty() {
            fields.insert("keywords", self.keywords.encode());
        }
        if let Some(value) = &self.creation_time {
            fields.insert("creation_time", RawKey::Instant(value.clone()).encode());
        }
        fields.into()
    }
}

impl Codec for DocumentMetadata {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, FIELDS)?;
        let string = |key| fields.get(key).map(|v| String::decode(v, None)).transpose();
        let creation_time = fields
            .get("creation_time")
            .map(crate::recipe::keys::decode_instant)
            .transpose()?;
        Ok(Self {
            title: string("title")?,
            author: string("author")?,
            subject: string("subject")?,
            keywords: field(fields, "keywords", Some(Vec::new()))?,
            creator: string("creator")?,
            creation_time,
        })
    }
}
