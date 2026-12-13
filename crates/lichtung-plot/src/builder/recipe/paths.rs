//! Full path leaves own the operation that installs their native geometry.
//! Inventory validates inline values immediately; a dependent leaf waits
//! for the resolver. No path or source identity is synthesized for it.

mod target;

use toml_edit::{Item, Value};

use crate::{
    coordinates::DataClip,
    elements::{Element, Path2D},
    layout::PanelPath,
    recipe::{
        codec::{choice, field, invalid, table, Codec},
        declaration::{Inputs, SourceLink},
        keys::object_reference_schema,
        resolve::Resolver,
        schema::{self as grammar, Schema},
        BindingRequirement, BindingValueType,
    },
    style::PointShape,
    text::OutlineSpace,
    Result, TextTarget,
};

use super::overrides::{decode_path2d, path2d_schema};

const STATIC_MARKER: &str = "Style requires a fixed point shape; build the Full recipe first";

pub(super) fn check_marker(item: Option<&Item>, field: &str) -> Result<()> {
    let Some(path) = item.and_then(|i| i.get("path")) else {
        return Ok(());
    };
    if let Some(binding) = path.get("binding").and_then(Item::as_str) {
        return Err(invalid(format!(
            "{field}.path (binding {binding:?}): {STATIC_MARKER}"
        )));
    }
    if let Some(outline) = path.get("text_outline") {
        let source = outline
            .get("source")
            .and_then(Item::as_str)
            .unwrap_or_default();
        return Err(invalid(format!(
            "{field}.path.text_outline.source (source {source:?}): {STATIC_MARKER}"
        )));
    }
    Ok(())
}

// An attached scientific plot projects a subset of its visual fields. Check
// marker dependencies before that projection can omit the original owner.
pub(super) fn check_plot_markers(plot: &Item) -> Result<()> {
    check_marker(
        plot.get("point_shape_override"),
        "plot.point_shape_override",
    )?;
    if let Some(styles) = plot
        .get("interaction_styles")
        .filter(|v| v.as_bool() != Some(false))
    {
        for (i, style) in crate::recipe::codec::array_items(styles)?.enumerate() {
            check_marker(
                style.get("point_shape"),
                &format!("plot.interaction_styles[{i}].point_shape"),
            )?;
        }
    }
    Ok(())
}

choice!(OutlineSpace { Page => "page", Local => "local" });

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathInput", |ctx| {
        let outline = grammar::object(
            [
                ("source", serde_json::json!({"type":"string","minLength":1})),
                ("target", target::schema(ctx)),
                ("panel", ctx.reference::<PanelPath>()),
                ("space", ctx.reference::<OutlineSpace>()),
            ],
            &["source", "target"],
        );
        grammar::one_of([
            path2d_schema(ctx),
            object_reference_schema(ctx),
            grammar::object([("text_outline", outline)], &["text_outline"]),
        ])
    })
}

pub(super) fn shape_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PointShapeInput", |ctx| {
        crate::recipe::theme::point_shape_schema(schema(ctx))
    })
}

pub(super) enum Input<T> {
    Fixed(T),
    Deferred(Box<Pending<T>>),
}

enum PathSource {
    Binding(BindingRequirement),
    Outline {
        source: SourceLink,
        target: TextTarget,
        panel: Option<PanelPath>,
        space: OutlineSpace,
    },
}

impl PathSource {
    fn outline(item: &Item, role: &str, inputs: &mut Inputs) -> Result<Self> {
        let fields = table(item, &["source", "target", "panel", "space"])
            .map_err(|e| e.with_prefix(role))?;
        let source = inputs.source(fields, role)?;
        let target = fields
            .get("target")
            .ok_or_else(|| invalid("missing text target"))
            .and_then(target::read)
            .map_err(|e| e.with_prefix(&format!("{role}.target")))?;
        let panel = fields
            .get("panel")
            .map(|item| PanelPath::decode(item, None))
            .transpose()
            .map_err(|e| e.with_prefix(&format!("{role}.panel")))?;
        let space =
            field(fields, "space", Some(OutlineSpace::Page)).map_err(|e| e.with_prefix(role))?;
        Ok(Self::Outline {
            source,
            target,
            panel,
            space,
        })
    }

    fn context(&self, error: crate::Error) -> crate::Error {
        match self {
            Self::Binding(requirement) => requirement.context(error),
            Self::Outline { source, .. } => source.context(error),
        }
    }
}

pub(super) struct Pending<T> {
    source: PathSource,
    install: Box<dyn FnOnce(Path2D) -> Result<T>>,
}

impl<T> Pending<T> {
    pub(super) fn style_error(&self) -> crate::Error {
        self.source.context(invalid(STATIC_MARKER))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<T> {
        let path = match &self.source {
            PathSource::Binding(requirement) => resolver.path2d(&requirement.reference),
            PathSource::Outline {
                source,
                target,
                panel,
                space,
            } => resolver
                .output(source)?
                .read_text_outline(target, panel.as_ref(), *space),
        };
        path.and_then(self.install)
            .map_err(|e| self.source.context(e))
    }
}

impl<T> Input<T> {
    pub(super) fn read(
        item: &Item,
        role: String,
        requirements: &mut Inputs,
        install: impl FnOnce(Path2D) -> Result<T> + 'static,
    ) -> Result<Self> {
        let source = if let Some(outline) = item.get("text_outline") {
            table(item, &["text_outline"]).map_err(|e| e.with_prefix(&role))?;
            PathSource::outline(outline, &format!("{role}.text_outline"), requirements)?
        } else if item.get("binding").is_some() {
            table(item, &["binding", "key", "index"]).map_err(|e| e.with_prefix(&role))?;
            let requirement =
                BindingRequirement::content_role(item, role, BindingValueType::Path2D, None)?;
            requirements.bindings.push(requirement.clone());
            PathSource::Binding(requirement)
        } else {
            return decode_path2d(item)
                .and_then(install)
                .map(Self::Fixed)
                .map_err(|e| e.with_prefix(&role));
        };
        Ok(Self::Deferred(Box::new(Pending {
            source,
            install: Box::new(install),
        })))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<T> {
        match self {
            Self::Fixed(value) => Ok(value),
            Self::Deferred(pending) => pending.build(resolver),
        }
    }

    pub(super) fn stage(self, slot: &mut Option<Box<Pending<T>>>) -> Option<T> {
        match self {
            Self::Fixed(value) => Some(value),
            Self::Deferred(pending) => {
                *slot = Some(pending);
                None
            }
        }
    }
}

pub(super) fn shape(
    item: &Item,
    owner: &str,
    requirements: &mut Inputs,
) -> Result<Input<PointShape>> {
    if let Some(path) = item.get("path") {
        table(item, &["path"]).map_err(|e| e.with_prefix(owner))?;
        Input::read(
            path,
            format!("{owner}.path"),
            requirements,
            PointShape::path,
        )
    } else {
        PointShape::decode(item, None).map(Input::Fixed)
    }
}

#[derive(Default)]
pub(super) struct Fields {
    pub(super) shape: Option<Box<Pending<PointShape>>>,
    pub(super) clip: Option<Box<Pending<DataClip>>>,
}

impl Fields {
    pub(super) fn apply(
        self,
        resolver: &mut Resolver<'_>,
        shape: &mut Option<PointShape>,
        clip: &mut Option<DataClip>,
    ) -> Result<()> {
        if let Some(pending) = self.shape {
            *shape = Some(pending.build(resolver)?);
        }
        if let Some(pending) = self.clip {
            *clip = Some(pending.build(resolver)?);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct ElementPaths {
    pub(super) geometry: Option<Box<Pending<Element>>>,
    pub(super) fields: Fields,
}

impl ElementPaths {
    pub(super) fn is_empty(&self) -> bool {
        self.geometry.is_none() && self.fields.shape.is_none() && self.fields.clip.is_none()
    }

    pub(super) fn apply(self, resolver: &mut Resolver<'_>, element: &mut Element) -> Result<()> {
        if let Some(pending) = self.geometry {
            let native = pending.build(resolver)?;
            element.kind = native.kind;
            element.fill_rule = element.fill_rule.or(native.fill_rule);
            element.range_effect = element.range_effect.or(native.range_effect);
        }
        self.fields
            .apply(resolver, &mut element.point_shape, &mut element.clip)
    }
}
