//! Logical strip producers and their physical occurrences.
use super::{
    grammar, invalid, mounted, overrides, Capture, InlineTable, Inputs, Item, PlotDescription,
    Resolver, Result, Schema,
};
use crate::{
    plots::marginal::{MarginalStrip, StripPanel},
    recipe::panel_codec::{DrawBlueprint, Projection},
};

const SIDES: &[grammar::Field] = &[
    grammar::custom(MarginalStrip::Joint.field(), false, |ctx| {
        region_schema(ctx, Projection::Pair)
    }),
    grammar::custom(MarginalStrip::Top.field(), false, strip_schema),
    grammar::custom(MarginalStrip::Right.field(), false, strip_schema),
];

const DRAW: grammar::Field = grammar::custom("draw", true, DrawBlueprint::schema);

fn region_schema(ctx: &mut Schema, projection: Projection) -> serde_json::Value {
    let mut schema = grammar::record(ctx, &[mounted::FIELDS, &[DRAW]].concat());
    schema["properties"]["draw"] = projection.schema(ctx);
    schema
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        grammar::record(ctx, SIDES),
        serde_json::json!({"minProperties":1}),
    )
}

fn strip_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("MarginalStrip", |ctx| region_schema(ctx, Projection::Value))
}

pub(super) struct Strip {
    side: MarginalStrip,
    path: String,
    draw: DrawBlueprint,
    edits: mounted::Edits,
}

impl Strip {
    pub(super) fn independent(name: &str, draw: DrawBlueprint) -> Result<Self> {
        let side = MarginalStrip::ALL
            .into_iter()
            .find(|s| s.field() == name)
            .ok_or_else(|| invalid(format!("unknown Marginal region {name:?}")))?;
        Ok(Self {
            side,
            path: format!("plot.{}", side.name()),
            draw,
            edits: mounted::Edits::default(),
        })
    }
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
) -> Result<Vec<Strip>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let sides = grammar::record_fields(item, SIDES)
        .map_err(|e| e.with_prefix(&format!("{path}.marginal")))?;
    if sides.is_empty() {
        return Err(invalid(format!(
            "{path}.marginal requires joint, top or right"
        )));
    }
    let fields = [mounted::FIELDS, &[DRAW]].concat();
    let mut result = Vec::new();
    for side in MarginalStrip::ALL {
        let Some(item) = sides.get(side.field()) else {
            continue;
        };
        let path = format!("{path}.{}", side.name());
        let fields = grammar::record_fields(item, &fields).map_err(|e| e.with_prefix(&path))?;
        let projection = match side {
            MarginalStrip::Joint => Projection::Pair,
            MarginalStrip::Top | MarginalStrip::Right => Projection::Value,
        };
        let draw = projection.read(
            fields
                .get("draw")
                .ok_or_else(|| invalid(format!("{path}.draw is required")))?,
            &format!("{path}.draw"),
            fallback,
            inputs,
            domain,
        )?;
        let edits = mounted::Edits::read(fields, &path, fallback, inputs)
            .map_err(|e| e.with_prefix(&path))?;
        result.push(Strip {
            side,
            path,
            draw,
            edits,
        });
    }
    Ok(result)
}
pub(super) fn install(
    strips: Vec<Strip>,
    host: &mut PlotDescription,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    if !strips.is_empty() {
        host.validate_value_alignment()?;
    }
    for strip in strips {
        let draw = strip
            .draw
            .build(resolver)
            .map_err(|e| e.with_prefix(&format!("{}.draw", strip.path)))?;
        // This is the sole exchange of logical axes on Right. All following
        // edits already refer to physical coordinates.
        let mut panel = StripPanel::bind(host, strip.side, draw)
            .map_err(|e| e.with_prefix(&format!("{}.draw", strip.path)))?;

        let edits = strip
            .edits
            .install(&mut panel, resolver)
            .map_err(|e| e.with_prefix(&strip.path))?;
        host.payload_mut().strips[strip.side.slot()] = Some(panel);
        let path = crate::layout::PanelPath::root().marginal(strip.side.region());
        overrides::resolve_mount_edits(host, &path, edits, resolver)
            .map_err(|e| e.with_prefix(&format!("{}.element_overrides", strip.path)))?;
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    ctx: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut sides = InlineTable::new();
    for panel in host.payload.strips.iter().flatten() {
        let path = format!("{path}.{}", panel.binding.strip.name());
        let side = panel.binding.strip.field();
        let mut strip = InlineTable::new();
        strip.insert(
            "draw",
            DrawBlueprint::capture(&panel.binding.draw, &format!("{path}.draw"), side, ctx)?,
        );

        mounted::capture(panel, &path, side, ctx, &mut strip)?;
        sides.insert(side, strip.into());
    }
    if !sides.is_empty() {
        fields.insert("marginal", sides.into());
    }
    Ok(())
}
