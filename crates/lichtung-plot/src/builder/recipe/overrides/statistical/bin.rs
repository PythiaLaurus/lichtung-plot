//! Portable histogram statistics use the native bin selectors and policies.
use super::{grammar, table, InlineTable, Item, Result, Schema};
use crate::{
    recipe::codec::{field, Encode, TryEncode},
    stats::{
        BinClosure, BinMeasure, BinSpace, Cumulative, DistributionNormalization, DistributionScope,
        HistogramBins, Stat,
    },
};

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::object(
        [
            ("kind", grammar::literal("bin")),
            ("bins", ctx.reference::<HistogramBins>()),
            ("bin_space", ctx.reference::<BinSpace>()),
            ("bin_measure", ctx.reference::<BinMeasure>()),
            ("closed", ctx.reference::<BinClosure>()),
            ("cumulative", ctx.reference::<Cumulative>()),
            ("bin_scope", ctx.reference::<DistributionScope>()),
            (
                "normalization",
                ctx.reference::<DistributionNormalization>(),
            ),
        ],
        &["kind", "bins"],
    )
}

pub(super) fn encode(stat: &Stat, fields: &mut InlineTable) -> Result<()> {
    let Some(spec) = stat.bin_spec() else {
        return Ok(());
    };
    fields.insert("bins", spec.bins.try_encode(None)?);
    fields.insert("bin_space", spec.space.encode());
    fields.insert("bin_measure", spec.measure.encode());
    fields.insert("closed", spec.closure.encode());
    fields.insert("cumulative", spec.cumulative.encode());
    fields.insert("bin_scope", spec.scope.encode());
    fields.insert("normalization", spec.normalization.encode());
    Ok(())
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    let fields = table(
        item,
        &[
            "kind",
            "bins",
            "bin_space",
            "bin_measure",
            "closed",
            "cumulative",
            "bin_scope",
            "normalization",
        ],
    )?;
    Ok(Stat::bin(field::<HistogramBins>(fields, "bins", None)?)
        .bin_space(field(fields, "bin_space", Some(BinSpace::Data))?)
        .bin_measure(field(fields, "bin_measure", Some(BinMeasure::Data))?)
        .bin_closure(field(fields, "closed", Some(BinClosure::Left))?)
        .cumulative(field(fields, "cumulative", Some(Cumulative::Off))?)
        .bin_scope(field(fields, "bin_scope", Some(DistributionScope::Panel))?)
        .normalization(field(
            fields,
            "normalization",
            Some(DistributionNormalization::WithinGroup),
        )?)
        .into())
}
