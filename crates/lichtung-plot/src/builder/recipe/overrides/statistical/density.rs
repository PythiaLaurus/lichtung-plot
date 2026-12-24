//! Density declarations and their independent coordinate bindings.
use super::{grammar, table, InlineTable, Item, Result, Schema};
use crate::{
    recipe::{
        capture::Capture,
        codec::{field, invalid, Codec, Encode, TryEncode},
        plot_input,
    },
    stats::{
        Bandwidth, DensityBoundary, DistributionNormalization, DistributionScope, Kernel, Stat,
        SupportNorm,
    },
};

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::object(
        [
            ("kind", grammar::literal("density")),
            ("bandwidth", ctx.reference::<Bandwidth>()),
            ("kernel", ctx.reference::<Kernel>()),
            ("adjust", ctx.reference::<f64>()),
            ("support", grammar::pair(ctx.reference::<f64>())),
            ("boundary", ctx.reference::<DensityBoundary>()),
            ("support_norm", ctx.reference::<SupportNorm>()),
            ("cumulative", ctx.reference::<bool>()),
            ("grid_scope", ctx.reference::<DistributionScope>()),
            (
                "normalization",
                ctx.reference::<DistributionNormalization>(),
            ),
            ("grid", plot_input::grid_schema(ctx)),
        ],
        &["kind", "bandwidth"],
    )
}

pub(super) fn encode(
    stat: &Stat,
    fields: &mut InlineTable,
    capture: &mut Capture,
    path: &str,
) -> Result<()> {
    let Some(spec) = stat.density_spec() else {
        return Ok(());
    };
    fields.insert("bandwidth", spec.bandwidth.try_encode(None)?);
    fields.insert("kernel", spec.kernel.try_encode(None)?);
    fields.insert("adjust", spec.adjust.encode());
    if let Some((lo, hi)) = spec.domain.support {
        fields.insert("support", vec![lo, hi].encode());
    }
    fields.insert("boundary", spec.domain.boundary.encode());
    fields.insert("support_norm", spec.domain.norm.encode());
    fields.insert("cumulative", spec.domain.cumulative.encode());
    fields.insert("grid_scope", spec.scope.encode());
    fields.insert("normalization", spec.normalization.encode());
    if let Some(grid) = &spec.grid {
        fields.insert(
            "grid",
            plot_input::capture_grid(grid, capture, &format!("{path}.stat.grid"))?,
        );
    }
    Ok(())
}

pub(super) fn decode(item: &Item) -> Result<Stat> {
    let fields = table(
        item,
        &[
            "kind",
            "bandwidth",
            "kernel",
            "adjust",
            "support",
            "boundary",
            "support_norm",
            "cumulative",
            "grid_scope",
            "normalization",
            "grid",
        ],
    )?;
    let mut density = Stat::density(field(fields, "bandwidth", None)?)
        .kernel(field(fields, "kernel", Some(Kernel::Gaussian))?)
        .adjust(field(fields, "adjust", Some(1.))?)
        .boundary(field(fields, "boundary", Some(DensityBoundary::default()))?)
        .support_norm(field(fields, "support_norm", Some(SupportNorm::default()))?)
        .cumulative(field(fields, "cumulative", Some(false))?)
        .grid_scope(field(fields, "grid_scope", Some(DistributionScope::Group))?)
        .normalization(field(
            fields,
            "normalization",
            Some(DistributionNormalization::WithinGroup),
        )?);
    if let Some(limits) = fields.get("support") {
        let [lo, hi]: [f64; 2] = Vec::<f64>::decode(limits, None)?
            .try_into()
            .map_err(|_| invalid("density support requires two limits"))?;
        density = density.support(lo, hi);
    }
    Ok(density.into())
}
