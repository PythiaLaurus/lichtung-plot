//! A CF reference describes the original field. Values supplied to an
//! instant axis have already been decoded by the data producer.
use crate::data::CfTimeReference;
use crate::recipe::{
    codec::{field, table, Codec, Encode},
    schema::{self, Schema},
};
use crate::Result;
use toml_edit::{InlineTable, Item, Value};

impl Codec for CfTimeReference {
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["units", "calendar", "time_scale"])?;
        Self::parse(
            &field::<String>(fields, "units", None)?,
            Some(&field::<String>(fields, "calendar", None)?),
            Some(&field::<String>(fields, "time_scale", None)?),
        )
    }

    fn schema(_: &mut Schema) -> serde_json::Value {
        schema::object(
            [
                (
                    "units",
                    serde_json::json!({"type":"string","maxLength":512}),
                ),
                (
                    "calendar",
                    schema::choices(&["standard", "gregorian", "proleptic_gregorian"]),
                ),
                (
                    "time_scale",
                    schema::choices(&["unix", "posix", "leap_seconds: none"]),
                ),
            ],
            &["units", "calendar", "time_scale"],
        )
    }
}

impl Encode for CfTimeReference {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("units", self.units().into());
        fields.insert("calendar", self.calendar().into());
        fields.insert("time_scale", self.time_scale().into());
        fields.into()
    }
}
