//! Native selectors name scientific keys, never displayed labels.
use super::{optional, pair};
use crate::{
    data::RawKey,
    guides::{LegendGroupKind, LegendRef},
    layout::PanelPath,
    recipe::{
        capture::portable_key,
        codec::{array_items, choice, field, invalid, Codec, Encode, TryEncode, Writer},
        schema::{self as g, Schema},
    },
    scales::{AlphaTarget, AlphaUnitKind, ScaleChannel},
    Result,
};
use toml_edit::{Array, InlineTable, Item, Value};

choice!(LegendGroupKind {Entries=>"entries", Swatches=>"swatches", Colorbar=>"colorbar", Alpha=>"alpha"});
choice!(AlphaTarget {Point=>"point",Line=>"line",Fill=>"fill"});
choice!(AlphaUnitKind {Observation=>"observation",Series=>"series",Aggregate=>"aggregate",Bin=>"bin",Single=>"single"});
choice!(ScaleChannel {
    Color=>"color",PointColor=>"point_color",LineColor=>"line_color",FillColor=>"fill_color",EdgeColor=>"edge_color",TextColor=>"text_color",
    Size=>"size",PointSize=>"point_size",Width=>"width",LineWidth=>"line_width",PointAlpha=>"point_alpha",LineAlpha=>"line_alpha",FillAlpha=>"fill_alpha"
});

const SELECTORS: &[&str] = &["entry", "entry_pair", "alpha_sample", "alpha_interval"];
const FIELDS: &[g::Field] = &[
    g::mandatory::<LegendGroupKind>("kind"),
    g::optional::<RawKey>("field"),
    g::custom("fields", false, |ctx| {
        super::nonempty(ctx.reference::<RawKey>())
    }),
    g::optional::<ScaleChannel>("channel"),
    g::optional::<AlphaTarget>("target"),
    g::optional::<AlphaUnitKind>("unit"),
    g::optional::<PanelPath>("owner"),
    g::custom("domain", false, |ctx| g::pair(ctx.reference::<f64>())),
    g::optional::<RawKey>("entry"),
    g::custom("entry_pair", false, |ctx| {
        g::pair(g::pair(ctx.reference::<RawKey>()))
    }),
    g::optional::<RawKey>("alpha_sample"),
    g::custom("alpha_interval", false, |ctx| {
        g::pair(ctx.reference::<Option<f64>>())
    }),
];

impl Codec for LegendRef {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        g::with(
            g::with(g::record(ctx, FIELDS), g::at_most_one(SELECTORS)),
            g::at_most_one(&["field", "fields"]),
        )
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let t = g::record_fields(item, FIELDS)?;
        let mut value = Self::group(field(t, "kind", None)?);
        if let Some(raw) = optional::<RawKey>(t, "field")? {
            value = value.field(raw);
        }
        if let Some(keys) = optional::<Vec<RawKey>>(t, "fields")? {
            value = value.fields(keys)?;
        }
        if let Some(channel) = optional(t, "channel")? {
            value = value.channel(channel);
        }
        if let Some(target) = optional(t, "target")? {
            value = value.target(target);
        }
        if let Some(unit) = optional(t, "unit")? {
            value = value.unit(unit);
        }
        if let Some(owner) = optional::<PanelPath>(t, "owner")? {
            value = value.owner(owner);
        }
        if let Some(domain) = t.get("domain") {
            let [low, high] = pair(domain)?;
            value = value.domain(low, high)?;
        }
        if SELECTORS.iter().filter(|name| t.contains_key(name)).count() > 1 {
            return Err(invalid("LegendRef member selectors are mutually exclusive"));
        }
        if let Some(key) = optional::<RawKey>(t, "entry")? {
            value = value.entry(key);
        }
        if let Some(pairs) = t.get("entry_pair") {
            let pairs = array_items(pairs)?
                .map(|item| {
                    let [field, key] = pair::<RawKey>(item)?;
                    Ok((field, key))
                })
                .collect::<Result<Vec<_>>>()?;
            value = value.entry_pair(pairs)?;
        }
        if let Some(key) = optional::<RawKey>(t, "alpha_sample")? {
            value = value.alpha_sample(key);
        }
        if let Some(interval) = t.get("alpha_interval") {
            let [low, high] = pair::<Option<f64>>(interval)?;
            value = value.alpha_interval(low, high);
        }
        value.validate()?;
        Ok(value)
    }
}

impl TryEncode for LegendRef {
    fn try_encode(&self, _: Writer<'_>) -> Result<Value> {
        self.validate()?;
        let mut t = InlineTable::new();
        t.insert("kind", self.kind().encode());
        if let Some(key) = self.field_key() {
            t.insert("field", portable_key(key)?);
        }
        if let Some(keys) = self.fields_keys() {
            t.insert(
                "fields",
                keys.iter()
                    .map(portable_key)
                    .collect::<Result<Array>>()?
                    .into(),
            );
        }
        if let Some(channel) = self.channel_value() {
            t.insert("channel", channel.encode());
        }
        if let Some(target) = self.target_value() {
            t.insert("target", target.encode());
        }
        if let Some(unit) = self.unit_value() {
            t.insert("unit", unit.encode());
        }
        if let Some(owner) = self.owner_path() {
            t.insert("owner", owner.encode());
        }
        if let Some((low, high)) = self.domain_bounds() {
            t.insert("domain", crate::recipe::codec::array(&[low, high]));
        }
        if let Some(key) = self.entry_value() {
            t.insert("entry", portable_key(key)?);
        }
        if let Some(pairs) = self.entry_pairs() {
            let mut values = Array::new();
            for (field, key) in pairs {
                let mut pair = Array::new();
                pair.push(portable_key(field)?);
                pair.push(portable_key(key)?);
                values.push(pair);
            }
            t.insert("entry_pair", values.into());
        }
        if let Some(key) = self.alpha_sample_value() {
            t.insert("alpha_sample", portable_key(key)?);
        }
        if let Some((low, high)) = self.alpha_interval_bounds() {
            t.insert("alpha_interval", crate::recipe::codec::array(&[low, high]));
        }
        Ok(t.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guides::{Legend, LegendEntry, LegendGroup};

    #[test]
    fn native_selectors_keep_key_types_owners_and_open_bounds() -> Result<()> {
        let entries = LegendRef::group(LegendGroupKind::Entries)
            .channel(ScaleChannel::PointColor)
            .owner(PanelPath::from("plot").facet("north"));
        let alpha = LegendRef::group(LegendGroupKind::Alpha)
            .target(AlphaTarget::Fill)
            .unit(AlphaUnitKind::Bin);
        for reference in [
            entries
                .clone()
                .field("category")
                .entry(9_007_199_254_740_993_i64),
            entries
                .fields(["x", "y"])?
                .entry_pair([("x", "01"), ("y", "02")])?,
            alpha.clone().domain(0., 4.)?.alpha_sample(1.5),
            alpha.alpha_interval(None, 2.5),
        ] {
            let entry = LegendEntry::from(reference);
            assert_eq!(
                LegendEntry::decode(&Item::Value(entry.try_encode(None)?), None)?,
                entry
            );
        }
        let group = LegendGroup::from(LegendRef::group(LegendGroupKind::Colorbar).domain(1., 1.)?);
        assert_eq!(
            LegendGroup::decode(&Item::Value(group.try_encode(None)?), None)?,
            group
        );
        assert!(Legend::groups([group]).is_err());
        Ok(())
    }
}
