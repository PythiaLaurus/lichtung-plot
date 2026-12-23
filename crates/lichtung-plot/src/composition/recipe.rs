//! Portable source and fixed-frame declarations shared by grid and composition.

use std::path::PathBuf;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    builder::recipe::{
        overrides::{connector, declaration, local},
        Blueprint,
    },
    coordinates::axis_recipe,
    recipe::{
        capture::Capture,
        codec::{choice, field, invalid, table, Codec, Encode, TryEncode},
        declaration::{BindingRequirement, BindingValueType, Inputs, SourceLink},
        resolve::Resolver,
    },
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::{
    fixed::FixedSource, placement::Source, CompositionSource, FixedPanel, ImageRendering,
    ObjectFit, ObjectPosition, PanelImage, ProjectionFrom,
};
mod plan;
mod projection;
pub(crate) use plan::{
    build_plan, freeze_composition_source, schema as plan_schema, BaseBlueprint,
    SourceNodeBlueprint, StepBlueprint,
};
use projection::Projection;

pub(crate) const CONTENT_FIELDS: &[&str] = &[
    "plot", "text", "asset", "frozen", "native", "canvas", "faceted", "drawn", "axis", "ticks",
    "guide", "element", "layer",
];
pub(crate) const FIXED_FIELDS: &[&str] = &["width", "height", "fit", "position", "image_rendering"];

const MEMBER_FIELDS: &[&str] = &["row_id", "row_slot", "group", "member"];

/// Schema for a stable `36a` drawn-element selector.
pub(crate) fn drawn_selector_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("DrawnSelector", |ctx| {
        let selector = serde_json::json!({
            "type": "object",
            "minProperties": 1,
            "additionalProperties": false,
            "properties": {
                "panel": ctx.reference::<crate::layout::PanelPath>(),
                "slot": ctx.reference::<crate::elements::LayerSlot>(),
                "name": {"type": "string", "minLength": 1},
                "role": {"type": "string", "minLength": 1},
                "side": grammar::choices(&["lower", "upper", "left", "right"]),
                "axis": ctx.reference::<crate::coordinates::AxisRef>(),
                "element_path": {
                    "type": "array",
                    "minItems": 1,
                    "items": ctx.reference::<usize>()
                },
                "row_id": ctx.reference::<usize>(),
                "row_slot": ctx.reference::<usize>(),
                "group": {"type": "array", "minItems": 1, "items": ctx.reference::<crate::data::RawKey>()},
                "member": crate::builder::recipe::overrides::member_key_schema(ctx)
            }
        });
        grammar::with(selector, grammar::at_most_one(MEMBER_FIELDS))
    })
}

/// Schema for a `36a` DAG fragment extraction content item (`drawn = { source, selector }`).
pub(crate) fn drawn_source_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("DrawnSource", |ctx| {
        serde_json::json!({
            "type": "object",
            "required": ["source", "selector"],
            "additionalProperties": false,
            "properties": {
                "source": {"type": "string", "minLength": 1},
                "selector": drawn_selector_schema(ctx)
            }
        })
    })
}

/// Schema for one named entry under top-level `[sources.<id>]` in a `36a` DAG composition recipe.
pub(crate) fn source_node_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("SourceNode", |ctx| {
        let content = content_rules(grammar::object(content_properties(ctx), &[]));
        let composite = serde_json::json!({
            "type": "object",
            "required": ["base"],
            "additionalProperties": false,
            "properties": {
                "base": base_schema(ctx),
                "placements": grammar::array(placement_schema(ctx)),
                "expand_canvas": {"type": "boolean"}
            }
        });
        grammar::any_of([content, composite])
    })
}

pub(crate) fn asset_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::any_of([
        ctx.reference::<String>(),
        crate::recipe::resolve::DataReference::content_schema(ctx),
    ])
}

pub(crate) fn content_properties(ctx: &mut Schema) -> Vec<(&'static str, serde_json::Value)> {
    let mut properties = CONTENT_FIELDS
        .iter()
        .map(|&name| {
            let value = match name {
                "element" => declaration::element_schema(ctx),
                "layer" => declaration::schema(ctx),
                "plot" => crate::builder::recipe::schema(ctx),
                "canvas" => crate::canvas::recipe::schema(ctx),
                "faceted" => crate::canvas::faceted::recipe::schema(ctx),
                "guide" => ctx.named("GuideSource", super::GuideSource::schema),
                "text" => ctx.named("TextPanel", crate::canvas::PanelProse::schema),
                "asset" => asset_schema(ctx),
                "frozen" | "native" => crate::recipe::resolve::DataReference::content_schema(ctx),
                "drawn" => drawn_source_schema(ctx),
                "axis" => axis_recipe::axis_schema(ctx),
                "ticks" => axis_recipe::ticks_schema(ctx),
                _ => unreachable!("current content field"),
            };
            (name, value)
        })
        .collect::<Vec<_>>();
    properties.push(("use", ctx.reference::<String>()));
    properties.push((
        "binding_map",
        grammar::dictionary(ctx.reference::<String>()),
    ));
    properties
}

pub(crate) fn content_names() -> Vec<&'static str> {
    CONTENT_FIELDS
        .iter()
        .copied()
        .chain(std::iter::once("use"))
        .collect()
}

pub(crate) fn content_rules(shape: serde_json::Value) -> serde_json::Value {
    let shape = grammar::with(shape, grammar::exclusive(&content_names()));
    grammar::with(
        shape,
        serde_json::json!({
            "dependentRequired":{"binding_map":["use"]},
            "not":{"required":["use","binding"]}
        }),
    )
}

pub(crate) fn definition_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Definition", |ctx| {
        content_rules(grammar::object(content_properties(ctx), &[]))
    })
}

pub(crate) fn base_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("CompositionBase", |ctx| {
        let mut properties = content_properties(ctx);
        let native = properties
            .iter_mut()
            .find(|(name, _)| *name == "native")
            .expect("native source");
        native.1 = grammar::any_of([grammar::literal(true), native.1.clone()]);
        content_rules(grammar::object(properties, &[]))
    })
}

pub(crate) fn fixed_properties(
    ctx: &mut Schema,
    panel: bool,
) -> Vec<(&'static str, serde_json::Value)> {
    FIXED_FIELDS
        .iter()
        .map(|&name| {
            let value = match name {
                "width" | "height" => ctx.reference::<Option<f64>>(),
                "fit" if panel => ctx.reference::<ObjectFit>(),
                "fit" => ctx.reference::<Option<ObjectFit>>(),
                "position" if panel => ctx.reference::<ObjectPosition>(),
                "position" => ctx.reference::<Option<ObjectPosition>>(),
                "image_rendering" if panel => ctx.reference::<ImageRendering>(),
                "image_rendering" => ctx.reference::<Option<ImageRendering>>(),
                _ => unreachable!("current fixed-frame field"),
            };
            (name, value)
        })
        .collect()
}

const PLACEMENT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<crate::layout::PlacePoint>("at"),
    grammar::optional::<crate::layout::BoxTarget>("box"),
    grammar::custom("slot", false, |ctx| {
        grammar::any_of([
            grammar::pair(ctx.reference::<usize>()),
            crate::layout::recipe::slot_reference_schema(ctx),
        ])
    }),
    grammar::optional::<Option<crate::layout::Anchor>>("anchor"),
    grammar::optional::<Option<crate::layout::BoundaryRef>>("boundary"),
    grammar::custom("projection_from", false, projection::schema),
    grammar::custom("x_axis", false, |ctx| projection::axis_schema(ctx, true)),
    grammar::custom("y_axis", false, |ctx| projection::axis_schema(ctx, false)),
    grammar::optional::<String>("binding"),
];

const CONNECTOR_PLACEMENT: &[grammar::Field] = &[
    grammar::custom("connector", true, connector::schema),
    grammar::optional::<Option<crate::layout::BoundaryRef>>("boundary"),
];

pub(crate) fn placement_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("Placement", |ctx| {
        grammar::one_of([
            ordinary_schema(ctx, &[]),
            grammar::record(ctx, CONNECTOR_PLACEMENT),
        ])
    })
}

/// The receiving owner supplies any local address fields. They never become
/// options of the standalone Placement.
pub(crate) fn ordinary_schema(ctx: &mut Schema, mount: &[grammar::Field]) -> serde_json::Value {
    let mut properties = content_properties(ctx);
    properties.extend(fixed_properties(ctx, false));
    let spec = [PLACEMENT_FIELDS, mount].concat();
    let positions = grammar::record(ctx, &spec);
    let positions = positions["properties"]
        .as_object()
        .expect("placement fields");
    properties.extend(
        spec.iter()
            .map(|field| (field.name, positions[field.name].clone())),
    );
    let shape = content_rules(grammar::object(properties, &[]));
    let shape = grammar::with(shape, grammar::exclusive(&["at", "box", "slot"]));
    grammar::with(
        shape,
        serde_json::json!({"allOf":[
            {"if":{"anyOf":[{"required":["projection_from"]},{"required":["x_axis"]},{"required":["y_axis"]}]},"then":{"anyOf":[{"required":["native"]},{"required":["use"]},{"required":["element"]},{"required":["layer"]}]}},
            {"if":{"required":["at"]},"then":{"properties":{"fit":{"const":false},"position":{"const":false}}}},
            {"if":{"anyOf":[{"required":["box"]},{"required":["slot"]}]},"then":{"properties":{"anchor":{"const":false},"width":{"const":false},"height":{"const":false}}}},
            {"if":{"required":["image_rendering"],"properties":{"image_rendering":{"not":{"const":false}}}},"then":{"anyOf":[{"required":["asset"]},{"required":["use"]}]}}
        ]}),
    )
}

choice!(ObjectFit {Contain=>"contain",Cover=>"cover",Fill=>"fill",None=>"none",ScaleDown=>"scale-down"});
choice!(ImageRendering {Auto=>"auto",CrispEdges=>"crisp-edges"});

const POSITION_COMPONENT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<f64>("fraction"),
    grammar::optional::<f64>("offset"),
];

impl Encode for crate::layout::PositionComponent {
    fn encode(&self) -> Value {
        let (fraction, offset) = self.components();
        let mut fields = InlineTable::new();
        fields.insert("fraction", fraction.encode());
        fields.insert("offset", offset.encode());
        fields.into()
    }
}

impl Codec for crate::layout::PositionComponent {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, POSITION_COMPONENT_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, POSITION_COMPONENT_FIELDS)?;
        Self::new(
            field(fields, "fraction", Some(0.0))?,
            field(fields, "offset", Some(0.0))?,
        )
    }
}

const OBJECT_POSITION_FIELDS: &[grammar::Field] = &[
    grammar::mandatory::<crate::layout::PositionComponent>("x"),
    grammar::mandatory::<crate::layout::PositionComponent>("y"),
];

impl Encode for ObjectPosition {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("x", self.x.encode());
        fields.insert("y", self.y.encode());
        fields.into()
    }
}

impl Codec for ObjectPosition {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        // The same native position reader also accepts percentages, CSS
        // pixel values and whitespace/underscore-separated keywords.
        // It checks which coordinate accepts each component.
        let component = r"(?:left|right|top|bottom|center|0|[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?(?:%|px))";
        let pattern = format!(r"^[\s_\u0085]*{component}(?:[\s_\u0085]+{component})?[\s_\u0085]*$");
        grammar::any_of([
            serde_json::json!({"type":"string","pattern":pattern}),
            grammar::record(ctx, OBJECT_POSITION_FIELDS),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(position) = item.as_str() {
            return position.parse();
        }
        let fields = grammar::record_fields(item, OBJECT_POSITION_FIELDS)?;
        Ok(Self::new(
            field(fields, "x", None)?,
            field(fields, "y", None)?,
        ))
    }
}

/// Parsed `36a` `drawn = { source = ..., selector = { ... } }` reference.
#[derive(Debug, Clone)]
pub(crate) struct DrawnSourceBlueprint {
    source: SourceLink,
    pub(crate) selector: crate::elements::DrawnSelector,
}

pub(crate) enum SupplyContent {
    Axis(Box<axis_recipe::Blueprint>),
    Plot(Box<Blueprint>),
    Element(Box<local::Blueprint>),
    Declaration(Box<declaration::Blueprint>),
    Canvas(Box<crate::canvas::recipe::Blueprint>),
    Faceted(Box<crate::canvas::faceted::recipe::Blueprint>),
    Text(crate::canvas::PanelProse, crate::recipe::boxes::Formulas),
    Asset(PathBuf),
    Guide(super::GuideSource, crate::recipe::boxes::Formulas),
    Bound(BindingRequirement),
    Drawn(DrawnSourceBlueprint),
}

impl SupplyContent {
    pub(crate) fn build_fixed_rail(
        self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::layout::PlotComponent> {
        use super::PlotFixedSource as Rail;
        use crate::builder::description::PlotComponentKind;
        let CompositionSource(source, origin, _) = self.build(resolver)?;
        let media = match source {
            Source::Fixed(FixedSource::Image(image)) => Rail::Image(image),
            Source::Fixed(FixedSource::Frozen {
                output,
                composite: true,
                ..
            }) => Rail::Composite(super::Composite { output }),
            Source::Fixed(FixedSource::Frozen { output, .. }) => Rail::Output(output),
            Source::Drawn(piece) => Rail::Drawn(piece),
            _ => return Err(invalid("expected an image or frozen rail")),
        };
        Ok(crate::layout::PlotComponent {
            origin,
            target: None,
            kind: PlotComponentKind::Fixed {
                declaration: Box::new(media),
                options: None,
            },
        })
    }

    pub(crate) fn is_flat_asset(&self) -> bool {
        matches!(self, Self::Asset(_))
            || matches!(self, Self::Bound(binding) if binding.value_type() == BindingValueType::Asset)
    }

    pub(crate) fn permits_native_layout(&self) -> bool {
        match self {
            Self::Plot(_)
            | Self::Canvas(_)
            | Self::Faceted(_)
            | Self::Text(..)
            | Self::Guide(..) => true,
            Self::Bound(binding) => binding.value_type() == BindingValueType::Native,
            Self::Asset(_)
            | Self::Drawn(_)
            | Self::Axis(_)
            | Self::Element(_)
            | Self::Declaration(_) => false,
        }
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<CompositionSource> {
        match self {
            Self::Element(element) => Ok(element.build(resolver)?.into()),
            Self::Declaration(layer) => {
                CompositionSource::from_panel_recipe(layer.build(resolver)?)
            }
            Self::Plot(plot) => Ok(CompositionSource::unbound(Source::Plot(Box::new(
                plot.build_description(resolver)?,
            )))),
            Self::Canvas(canvas) => Ok(canvas.build(resolver)?.into()),
            Self::Axis(axis) => Ok(CompositionSource::unbound(Source::Axis(Box::new(
                axis.build(resolver)?,
            )))),
            Self::Faceted(root) => resolver.with_nested_plot(|r| Ok(root.build(r)?.into())),
            Self::Text(text, formulas) => {
                formulas.resolve(resolver)?;
                Ok(CompositionSource::unbound(Source::Text(text)))
            }
            Self::Guide(guide, graphics) => {
                graphics.resolve(resolver)?;
                Ok(CompositionSource::unbound(Source::Guide(guide)))
            }
            Self::Asset(path) => Ok(resolver.asset_path(&path)?.into()),
            Self::Bound(binding) => binding.content(resolver),
            Self::Drawn(spec) => {
                let piece = resolver
                    .output(&spec.source)?
                    .select_drawn(&spec.selector)
                    .map_err(|e| spec.source.context(e))?;
                Ok(CompositionSource::from(piece))
            }
        }
    }

    pub(crate) fn permits_plot(&self) -> bool {
        match self {
            Self::Plot(_) | Self::Declaration(_) => true,
            Self::Bound(binding) => binding.value_type() == BindingValueType::Native,
            _ => false,
        }
    }
}

fn read_drawn_source(item: &Item, path: &str, inputs: &mut Inputs) -> Result<DrawnSourceBlueprint> {
    let fields = table(item, &["source", "selector"])?;
    let source = inputs.source(fields, path)?;
    let selector = fields
        .get("selector")
        .ok_or_else(|| invalid("missing drawn selector table"))
        .and_then(read_drawn_selector)
        .map_err(|e| e.with_prefix(&format!("{path}.selector")))?;
    Ok(DrawnSourceBlueprint { source, selector })
}

/// Decode the portable address without resolving a declaration or extracting paint.
pub(crate) fn read_drawn_selector(item: &Item) -> Result<crate::elements::DrawnSelector> {
    use crate::builder::recipe::overrides::{decode_group_key, decode_member_key};
    use crate::elements::{DrawnSelector, ElementRole, ElementSelection, ElementSide};

    fn optional<T: Codec>(fields: &dyn TableLike, key: &str) -> Result<Option<T>> {
        fields
            .get(key)
            .map(|item| T::decode(item, None).map_err(|e| e.with_prefix(key)))
            .transpose()
    }

    let fields = crate::recipe::codec::table_checked(item, |key| {
        matches!(
            key,
            "panel" | "slot" | "name" | "role" | "side" | "axis" | "element_path"
        ) || MEMBER_FIELDS.contains(&key)
    })?;
    let name = optional::<String>(fields, "name")?;
    if name.as_deref() == Some("") {
        return Err(invalid("selector name must not be empty"));
    }
    let role = optional::<String>(fields, "role")?
        .map(|s| {
            ElementRole::from_name(&s)
                .ok_or_else(|| invalid(format!("role: unknown ElementRole {s:?}")))
        })
        .transpose()?;
    let side = optional::<String>(fields, "side")?
        .map(|s| {
            ElementSide::from_name(&s)
                .ok_or_else(|| invalid(format!("side: unknown ElementSide {s:?}")))
        })
        .transpose()?;
    let element_path = optional::<Vec<usize>>(fields, "element_path")?;
    if element_path.as_ref().is_some_and(Vec::is_empty) {
        return Err(invalid("element_path: must not be empty when supplied"));
    }
    let mut keys = MEMBER_FIELDS
        .iter()
        .filter_map(|&key| fields.get(key).map(|item| (key, item)));
    let member = keys.next();
    if keys.next().is_some() {
        return Err(invalid(
            "row_id, row_slot, group, and member are mutually exclusive",
        ));
    }
    let selection = member
        .map(|(key, value)| {
            match key {
                "row_id" => usize::decode(value, None).map(ElementSelection::RowId),
                "row_slot" => usize::decode(value, None).map(ElementSelection::RowSlot),
                "group" => decode_group_key(value).map(ElementSelection::Group),
                "member" => decode_member_key(value).map(ElementSelection::Member),
                _ => unreachable!("selector member field"),
            }
            .map_err(|e| e.with_prefix(key))
        })
        .transpose()?;
    let selector = DrawnSelector {
        panel: optional(fields, "panel")?,
        slot: optional(fields, "slot")?,
        name,
        role,
        side,
        axis: optional(fields, "axis")?,
        element_path: element_path.unwrap_or_default(),
        selection,
    };
    if !selector.is_non_empty() {
        return Err(invalid("requires at least one narrowing constraint"));
    }
    Ok(selector)
}

pub(crate) fn read_content(
    fields: &dyn TableLike,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
) -> Result<SupplyContent> {
    let mut content = CONTENT_FIELDS
        .iter()
        .filter_map(|key| fields.get(key).map(|item| (*key, item)));
    let (key, item) = content
        .next()
        .ok_or_else(|| invalid(format!("{path}: missing content")))?;
    if content.next().is_some() {
        return Err(invalid(format!(
            "{path}: content sources are mutually exclusive"
        )));
    }
    let field = format!("{path}.{key}");
    match key {
        "layer" | "element" if key == "layer" || item.get("layer").is_some() => Ok(
            SupplyContent::Declaration(Box::new(declaration::Blueprint::read(
                item,
                key == "element",
                &field,
                fallback,
                requirements,
            )?)),
        ),
        "element" => Ok(SupplyContent::Element(Box::new(local::Blueprint::read(
            item,
            &field,
            fallback,
            requirements,
        )?))),
        "plot" => {
            let plot = Blueprint::read(item, &field, fallback, requirements)?;
            Ok(SupplyContent::Plot(Box::new(plot)))
        }
        "canvas" => {
            let canvas =
                crate::canvas::recipe::Blueprint::read(item, &field, fallback, requirements)?;
            Ok(SupplyContent::Canvas(Box::new(canvas)))
        }
        "faceted" => {
            let root = crate::canvas::faceted::recipe::Blueprint::read(
                item,
                &field,
                fallback,
                requirements,
            )?;
            Ok(SupplyContent::Faceted(Box::new(root)))
        }
        "text" => {
            let formulas = crate::recipe::boxes::ReadScope::begin();
            let text = crate::canvas::PanelProse::decode(item, None)?;
            Ok(SupplyContent::Text(
                text,
                formulas.finish(item, &field, &mut requirements.bindings)?,
            ))
        }
        "axis" | "ticks" => axis_recipe::Blueprint::read(key, item, &field, fallback, requirements)
            .map(Box::new)
            .map(SupplyContent::Axis)
            .map_err(|error| error.with_prefix(&field)),
        "guide" => {
            let graphics = crate::recipe::boxes::ReadScope::begin();
            let guide =
                super::GuideSource::decode(item, None).map_err(|e| e.with_prefix(&field))?;
            Ok(SupplyContent::Guide(
                guide,
                graphics.finish(item, &field, &mut requirements.bindings)?,
            ))
        }
        "asset" if item.is_str() => {
            let path = PathBuf::from(item.as_str().expect("local path"));
            Ok(SupplyContent::Asset(path))
        }
        "asset" | "frozen" | "native" => {
            let value_type = match key {
                "asset" => BindingValueType::Asset,
                "frozen" => BindingValueType::Frozen,
                _ => BindingValueType::Native,
            };
            let binding = BindingRequirement::content_role(item, field, value_type, fallback)?;
            requirements.bindings.push(binding.clone());
            Ok(SupplyContent::Bound(binding))
        }
        "drawn" => Ok(SupplyContent::Drawn(read_drawn_source(
            item,
            &field,
            requirements,
        )?)),
        _ => unreachable!("closed content declarations"),
    }
}

pub(crate) fn capture_content(
    source: &CompositionSource,
    fields: &mut InlineTable,
    context: &mut Capture,
    path: &str,
) -> Result<()> {
    if let Some(origin) = &source.1 {
        let role = match &source.0 {
            Source::Fixed(FixedSource::Image(_)) => "asset",
            Source::Fixed(FixedSource::Frozen { .. } | FixedSource::Empty) | Source::Drawn(_) => {
                "frozen"
            }
            _ => "native",
        };
        fields.insert(
            role,
            context.content_reference(origin, role, &format!("{path}.{role}"))?,
        );
        return Ok(());
    }
    match &source.0 {
        Source::Plot(plot) => {
            fields.insert(
                "plot",
                plot.capture_recipe(context, &format!("{path}.plot"))?,
            );
        }
        Source::Faceted(root) => {
            fields.insert(
                "faceted",
                root.canvas
                    .capture_faceted(context, &format!("{path}.faceted"))?,
            );
        }
        Source::Canvas(canvas) => {
            fields.insert(
                "canvas",
                canvas.capture_recipe(
                    context,
                    &format!("{path}.canvas"),
                    crate::recipe::CanvasRecipeScope::Full,
                )?,
            );
        }
        Source::Text(text) => {
            text.validate_recipe_text()?;
            fields.insert(
                "text",
                crate::recipe::boxes::capture(context, |_, writer| text.try_encode(writer))?,
            );
        }
        Source::Guide(guide) => {
            fields.insert(
                "guide",
                crate::recipe::guide::Guide::source(guide)?.capture(context, path)?,
            );
        }
        Source::Fixed(source) => capture_fixed(source, fields, context)?,
        Source::Drawn(_) => {
            fields.insert("frozen", context.independent("frozen"));
        }
        Source::DrawnRef(_) => {
            return Err(invalid(format!(
                "{path}: process-local ElementRef shorthand cannot be serialized directly; supply a DrawnElement binding (frozen) or an explicit drawn = {{ source, selector }} node"
            )));
        }
        Source::Panel(panel) => {
            declaration::capture(&panel.host, fields, context, path)?;
        }
        Source::Local(source) => {
            fields.insert(
                "element",
                local::capture(source.root(), context, &format!("{path}.element"))?,
            );
        }
        Source::Element(snapshot) => {
            if let Some(element) = snapshot.get_element() {
                let field = format!("{path}.element");
                validate_portable_element(element, &field)?;
                if crate::canvas::element_panel::ElementPanelSource::accepts(element)? {
                    fields.insert("element", local::capture(element, context, &field)?);
                    return Ok(());
                }
            }
            let host = crate::canvas::panel_host((**snapshot).clone(), false)
                .map_err(|e| e.with_prefix(path))?;
            declaration::capture(&host, fields, context, path)?;
        }
        Source::Axis(axis) => axis.capture_recipe(fields, context, path)?,
    }
    Ok(())
}

impl CompositionSource {
    pub(crate) fn recipe_layout_report(&self) -> Result<crate::layout::LayoutReport> {
        use crate::orchestrator::root::RootSource;
        match &self.0 {
            Source::Plot(plot) => crate::orchestrator::layout_report(RootSource::Plot(plot)),
            Source::Canvas(canvas) => canvas.layout_report_inner(),
            Source::Faceted(root) => root.canvas.layout_report_inner(),
            Source::Text(text) => super::text::layout_report(text, None),
            Source::Guide(guide) => super::guide::layout_report(guide, None),
            Source::Fixed(_)
            | Source::Drawn(_)
            | Source::DrawnRef(_)
            | Source::Element(_)
            | Source::Panel(_)
            | Source::Local(_)
            | Source::Axis(_) => Err(invalid("layout action requires an editable native base")),
        }
    }

    pub(crate) fn validate_recipe_content(&self) -> Result<()> {
        let mut context = Capture::new();
        let (root, value) = match &self.0 {
            Source::Text(text) => return text.validate_recipe_text(),
            Source::Faceted(root) => ("faceted", root.capture_recipe(&mut context)?),
            Source::Plot(plot) => ("plot", plot.capture_recipe(&mut context, "plot")?),
            Source::Canvas(canvas) => (
                "canvas",
                canvas.capture_recipe(
                    &mut context,
                    "canvas",
                    crate::recipe::CanvasRecipeScope::Full,
                )?,
            ),
            Source::DrawnRef(_) => {
                return Err(invalid(
                    "process-local ElementRef shorthand cannot be serialized directly in a portable recipe",
                ));
            }
            Source::Panel(panel) => {
                return validate_element_snapshot_portability(&panel.snapshot()?, "native")
            }
            Source::Local(source) => return validate_portable_element(source.root(), "native"),
            Source::Element(snapshot) => {
                validate_element_snapshot_portability(snapshot, "native")?;
                return Ok(());
            }
            Source::Guide(guide) => {
                crate::recipe::guide::Guide::source(guide)?.capture(&mut context, "native")?;
                return Ok(());
            }
            Source::Axis(axis) => {
                let mut fields = InlineTable::new();
                axis.capture_recipe(&mut fields, &mut context, "native")?;
                return context.warnings.first().map_or(Ok(()), |w| {
                    Err(invalid(format!("{}: {}", w.field(), w.reason())))
                });
            }
            _ => return Ok(()),
        };
        let recipe = crate::recipe::Recipe::from_capture(root, value, context)?;
        recipe.check_warnings()
    }
}

fn validate_portable_element(el: &crate::Element, path: &str) -> Result<()> {
    el.visit_text(&mut crate::Text::validate_content)?;
    local::check_programs(el, path)?;
    if el.has_custom_callback() {
        return Err(invalid(format!(
            "{path}: non-portable Element.custom build callback cannot be exported in a portable recipe"
        )));
    }
    Ok(())
}

fn validate_element_snapshot_portability(
    snapshot: &crate::elements::ElementSnapshot,
    path: &str,
) -> Result<()> {
    match snapshot {
        crate::elements::ElementSnapshot::Element(el) => {
            validate_portable_element(el, path)?;
        }
        crate::elements::ElementSnapshot::Layer(layer) => match &layer.declaration {
            crate::elements::LayerDeclaration::Authored(al) => {
                for element in &al.elements {
                    if element.has_component_layout_in_tree() {
                        return Err(invalid(format!(
                            "{path}: non-portable responsive Element group layout cannot be exported in a portable recipe"
                        )));
                    }
                    element.visit_text(&mut crate::Text::validate_content)?;
                }
                if let crate::elements::LayerKey::Label(text) = &al.layer_key {
                    text.validate_content("layer key")?;
                }
                if al
                    .stat
                    .as_ref()
                    .is_some_and(crate::stats::Stat::is_function)
                {
                    return Err(invalid(format!("{path}.stat: process-local statistical functions cannot be exported in a portable recipe")));
                }
                if al.has_custom_callback() {
                    return Err(invalid(format!(
                        "{path}: non-portable custom callback or normalization in authored layer cannot be exported in a portable recipe"
                    )));
                }
            }
            crate::elements::LayerDeclaration::Primary(desc, ..) => {
                let mut probe = Capture::new();
                let value = desc.capture_recipe(&mut probe, path)?;
                let recipe = crate::recipe::Recipe::from_capture("plot", value, probe)?;
                recipe.check_warnings()?;
            }
            crate::elements::LayerDeclaration::Points(snapshot) => {
                if let Some(text) = snapshot.layer.legend_content() {
                    text.validate_content("point layer legend label")?;
                }
            }
            crate::elements::LayerDeclaration::BarPoints(_) => {}
        },
    }
    Ok(())
}

fn capture_fixed(
    source: &FixedSource,
    fields: &mut InlineTable,
    context: &mut Capture,
) -> Result<()> {
    match source {
        FixedSource::Image(asset) => {
            let value = if let Some(path) = asset.declared_path() {
                Value::from(
                    path.to_str()
                        .ok_or_else(|| invalid("image paths require valid Unicode"))?,
                )
            } else {
                context.independent("asset")
            };
            fields.insert("asset", value);
        }
        FixedSource::Frozen { .. } | FixedSource::Empty => {
            fields.insert("frozen", context.independent("frozen"));
        }
    }
    Ok(())
}

pub(crate) struct FixedOptions {
    requested: [Option<f64>; 2],
    fit: ObjectFit,
    position: ObjectPosition,
    rendering: ImageRendering,
}

impl FixedOptions {
    pub(crate) fn read(fields: &dyn TableLike) -> Result<Self> {
        let requested = [
            field(fields, "width", Some(None))?,
            field(fields, "height", Some(None))?,
        ];
        if requested
            .into_iter()
            .flatten()
            .any(|n: f64| !n.is_finite() || n <= 0.)
        {
            return Err(invalid(
                "fixed frame dimensions must be positive and finite",
            ));
        }
        Ok(Self {
            requested,
            fit: field(fields, "fit", Some(ObjectFit::Contain))?,
            position: field(fields, "position", Some(ObjectPosition::default()))?,
            rendering: field(fields, "image_rendering", Some(ImageRendering::Auto))?,
        })
    }

    pub(crate) fn admit(self, source: FixedSource) -> Result<FixedPanel> {
        let mut panel = PanelImage::from_fixed(source);
        if let Some(width) = self.requested[0] {
            panel = panel.width(width);
        }
        if let Some(height) = self.requested[1] {
            panel = panel.height(height);
        }
        panel
            .fit(self.fit)
            .position(self.position)
            .image_rendering(self.rendering)
            .admit()
    }
}

pub(crate) fn capture_fixed_panel(
    panel: &FixedPanel,
    fields: &mut InlineTable,
    context: &mut Capture,
    origin: Option<&crate::data::DataSourceInfo>,
    path: &str,
) -> Result<()> {
    if let Some(origin) = origin {
        let role = if panel.is_frozen() { "frozen" } else { "asset" };
        fields.insert(
            role,
            context.content_reference(origin, role, &format!("{path}.{role}"))?,
        );
    } else {
        capture_fixed(&panel.source, fields, context)?;
    }
    for (key, value) in ["width", "height"].into_iter().zip(panel.requested) {
        if let Some(value) = value {
            fields.insert(key, value.encode());
        }
    }
    fields.insert("fit", panel.fit.encode());
    fields.insert("position", panel.position.encode());
    fields.insert("image_rendering", panel.rendering.encode());
    Ok(())
}
use super::{placement::Target, Placement};
use crate::layout::{Anchor, BoundaryRef, BoxTarget, PlacePoint};

pub(crate) enum SupplyPlacement {
    Single(Box<SinglePlacement>),
    Connector(Box<connector::Connector>, Option<BoundaryRef>),
}

pub(crate) struct SinglePlacement {
    source: SupplyContent,
    target: Target,
    fit: Option<ObjectFit>,
    position: Option<ObjectPosition>,
    anchor: Option<Anchor>,
    requested: [Option<f64>; 2],
    rendering: Option<ImageRendering>,
    boundary: Option<BoundaryRef>,
    projection_from: Option<Projection>,
    content_axes: super::placement::ContentAxes,
}

impl SupplyPlacement {
    pub(crate) fn editable_slot_target(
        &self,
    ) -> Result<Option<(&crate::layout::PanelPath, usize, usize)>> {
        let Self::Single(item) = self else {
            return Err(invalid("layout connectors belong in canvas.connectors"));
        };
        if item.boundary.is_some() {
            return Err(invalid(
                "editable Canvas placements cannot use a frozen paint boundary",
            ));
        }
        Ok(match &item.target {
            Target::Box(target) => target.reservation_slot(),
            Target::Connector | Target::At(_) => None,
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<Placement> {
        let item = match self {
            Self::Single(item) => item,
            Self::Connector(link, boundary) => {
                let mut placement = link.install(resolver, Placement::connector)?;
                placement.boundary = boundary;
                return Ok(placement);
            }
        };
        let placement = Placement {
            source: item.source.build(resolver)?,
            target: item.target,
            fit: item.fit,
            position: item.position,
            anchor: item.anchor,
            requested: item.requested,
            rendering: item.rendering,
            boundary: item.boundary,
            projection_from: item
                .projection_from
                .as_ref()
                .map(|p| p.build(resolver))
                .transpose()?,
            content_axes: item.content_axes,
        };
        placement.validate()?;
        if let Some(binding) = item
            .projection_from
            .and_then(|projection| projection.frozen)
        {
            placement
                .external_projection_transform_ids()
                .map_err(|error| binding.context(error))?;
        }
        Ok(placement)
    }
}

pub(crate) fn read_placement(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
) -> Result<SupplyPlacement> {
    if let Some(link) = item.get("connector") {
        let fields = grammar::record_fields(item, CONNECTOR_PLACEMENT)
            .map_err(|e| e.with_prefix(&format!("{path}.connector")))?;
        return Ok(SupplyPlacement::Connector(
            Box::new(connector::Connector::read(
                link,
                &format!("{path}.connector"),
                requirements,
            )?),
            field(fields, "boundary", Some(None))?,
        ));
    }
    read_ordinary(item, path, fallback, requirements, &[])
}

pub(crate) fn read_slot(slot: &Item) -> Result<BoxTarget> {
    let reference = if slot.is_array() {
        let [row, column]: [usize; 2] = Vec::<usize>::decode(slot, None)?
            .try_into()
            .map_err(|_| invalid("slot requires a row and column"))?;
        crate::layout::RectRef::slot(row, column)
    } else {
        crate::layout::RectRef::decode(slot, None)?
    };
    if reference.reservation_slot().is_none() {
        return Err(invalid("slot placement requires a reserved-grid RectRef"));
    }
    Ok(reference.into())
}

pub(crate) fn read_ordinary(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Inputs,
    mount: &[grammar::Field],
) -> Result<SupplyPlacement> {
    let mut allowed = grammar::names(PLACEMENT_FIELDS);
    allowed.extend(grammar::names(mount));
    allowed.extend(CONTENT_FIELDS);
    allowed.extend(FIXED_FIELDS);
    let fields = table(item, &allowed)?;
    let binding = fields
        .get("binding")
        .map(|binding| String::decode(binding, None))
        .transpose()?;
    let fallback = binding.as_deref().or(fallback);
    let target = match (fields.get("at"), fields.get("box"), fields.get("slot")) {
        (Some(at), None, None) => Target::At(PlacePoint::decode(at, None)?),
        (None, Some(target), None) => Target::Box(BoxTarget::decode(target, None)?),
        (None, None, Some(slot)) => Target::Box(read_slot(slot)?),
        _ => {
            return Err(invalid(format!(
                "{path}: placement requires exactly one point, box or slot"
            )))
        }
    };
    let options = SinglePlacement {
        source: read_content(fields, path, fallback, requirements)?,
        target,
        fit: field(fields, "fit", Some(None))?,
        position: field(fields, "position", Some(None))?,
        anchor: field(fields, "anchor", Some(None))?,
        requested: [
            field(fields, "width", Some(None))?,
            field(fields, "height", Some(None))?,
        ],
        rendering: field(fields, "image_rendering", Some(None))?,
        boundary: field(fields, "boundary", Some(None))?,
        projection_from: fields
            .get("projection_from")
            .map(|item| Projection::read(item, path, fallback, requirements))
            .transpose()?,
        content_axes: projection::read_axes(fields)?,
    };
    if (options.projection_from.is_some() || !options.content_axes.is_empty())
        && !fields.contains_key("native")
        && !fields.contains_key("element")
        && !fields.contains_key("layer")
    {
        return Err(invalid(format!(
            "{path}: projection_from and content axes require native Element/Layer content"
        )));
    }
    if options
        .requested
        .into_iter()
        .flatten()
        .any(|n| !n.is_finite() || n <= 0.)
    {
        return Err(invalid("placement dimensions must be positive and finite"));
    }
    match options.target {
        Target::At(_) if options.fit.is_some() || options.position.is_some() => {
            return Err(invalid("fit and position require a placement box"))
        }
        Target::Box(_)
            if options.anchor.is_some() || options.requested.iter().any(Option::is_some) =>
        {
            return Err(invalid("anchor and dimensions require a point placement"))
        }
        _ => {}
    }
    if options.rendering.is_some() && !fields.contains_key("asset") {
        return Err(invalid("image_rendering requires image content"));
    }
    Ok(SupplyPlacement::Single(Box::new(options)))
}

fn check_canvas(canvas: &crate::Canvas, parent: Option<&crate::Theme>) -> Result<()> {
    if let Some(theme) = parent.filter(|_| canvas.get_theme().is_none()) {
        return canvas.clone().theme(theme.clone()).check_recipe_science();
    }
    canvas.check_recipe_science()
}

impl CompositionSource {
    pub(super) fn check_recipe_base(&self, axes: &[&crate::coordinates::AxisSource]) -> Result<()> {
        if matches!(&self.0, Source::Axis(ruler) if ruler.is_borrowed()) {
            return Err(invalid(
                "a borrowed Axis or Ticks cannot supply its own composition base",
            ));
        }
        if axes.is_empty() {
            return self.check_recipe_science(None);
        }
        match &self.0 {
            Source::Canvas(canvas) => canvas.check_recipe_with_axes(axes),
            Source::Faceted(root) => root.canvas.check_recipe_with_axes(axes),
            Source::Plot(plot) => crate::recipe::figure::check_plot_with_axes(plot, axes),
            Source::Fixed(FixedSource::Frozen { output, .. }) => {
                let base = super::placement::FullPlacementBase::for_output(output)?;
                for axis in axes {
                    let reference = axis.borrowed_ref().expect("borrowed placement axis");
                    crate::canvas::standalone_axis::resolve_frozen_axis(
                        axis,
                        &reference.path,
                        &reference.axis,
                        Some(&base),
                    )?;
                }
                Ok(())
            }
            _ => Err(invalid(
                "borrowed Axis or Ticks requires a base with native panel axes",
            )),
        }
    }

    pub(crate) fn check_recipe_science(&self, parent: Option<&crate::Theme>) -> Result<()> {
        match &self.0 {
            Source::Plot(plot) => {
                let mut plot = (**plot).clone();
                if let Some(theme) = parent {
                    plot.inherit_composition_theme(theme);
                }
                crate::recipe::figure::check_plot(&plot)
            }
            Source::Canvas(canvas) => check_canvas(canvas, parent),
            Source::Faceted(root) => check_canvas(&root.canvas, parent),
            Source::Axis(axis) => {
                axis.category_ticks(None)?;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

impl Placement {
    pub(crate) fn borrowed_axis(&self) -> Option<&crate::coordinates::AxisSource> {
        match &self.source.0 {
            Source::Axis(axis) if axis.is_borrowed() => Some(axis),
            _ => None,
        }
    }

    pub(crate) fn check_recipe_science(&self, parent: Option<&crate::Theme>) -> Result<()> {
        self.source.check_recipe_science(parent)
    }

    pub(crate) fn capture_recipe(&self, context: &mut Capture, path: &str) -> Result<Value> {
        let mut fields = InlineTable::new();
        self.validate().map_err(|e| e.with_prefix(path))?;
        if let Some(link) = self.get_connector() {
            fields.insert(
                "connector",
                connector::capture(link, context)
                    .map_err(|e| e.with_prefix(&format!("{path}.connector")))?,
            );
        } else {
            capture_content(&self.source, &mut fields, context, path)?;
        }
        match &self.target {
            Target::Connector => {}
            Target::At(at) => {
                fields.insert("at", at.try_encode(None)?);
            }
            Target::Box(target) => {
                fields.insert("box", target.try_encode(None)?);
            }
        }
        if let Some(fit) = self.fit {
            fields.insert("fit", fit.encode());
        }
        if let Some(position) = self.position {
            fields.insert("position", position.encode());
        }
        if let Some(anchor) = self.anchor {
            fields.insert("anchor", anchor.encode());
        }
        for (key, value) in ["width", "height"].into_iter().zip(self.requested) {
            if let Some(value) = value {
                fields.insert(key, value.encode());
            }
        }
        if let Some(rendering) = self.rendering {
            fields.insert("image_rendering", rendering.encode());
        }
        if let Some(boundary) = &self.boundary {
            fields.insert("boundary", boundary.encode());
        }
        if let Some(projection) = &self.projection_from {
            fields.insert("projection_from", projection.capture(context, path)?);
        }
        for (field, axis) in [
            ("x_axis", &self.content_axes.x),
            ("y_axis", &self.content_axes.y),
        ] {
            if let Some(axis) = axis {
                fields.insert(field, axis.encode());
            }
        }
        Ok(fields.into())
    }
}
