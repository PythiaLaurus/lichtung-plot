//! Full path leaves own the operation that installs their native geometry.
//! Inventory validates inline values immediately; only a named leaf waits
//! for the resolver. No path or source identity is synthesized for it.

use toml_edit::Item;

use crate::{
    coordinates::DataClip,
    elements::{Element, Path2D},
    recipe::{
        codec::{invalid, table, Codec},
        keys::object_reference_schema,
        resolve::Resolver,
        schema::{self as grammar, Schema},
        BindingRequirement, BindingValueType,
    },
    style::PointShape,
    Result,
};

use super::overrides::{decode_path2d, path2d_schema};

const STATIC_MARKER: &str = "Style requires a fixed point shape; build the Full recipe first";

pub(super) fn check_marker(item: Option<&Item>, field: &str) -> Result<()> {
    if let Some(binding) = item
        .and_then(|i| i.get("path"))
        .and_then(|p| p.get("binding"))
        .and_then(Item::as_str)
    {
        return Err(invalid(format!(
            "{field}.path (binding {binding:?}): {STATIC_MARKER}"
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

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PathInput", |ctx| {
        grammar::one_of([path2d_schema(ctx), object_reference_schema(ctx)])
    })
}

pub(super) fn shape_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("PointShapeInput", |ctx| {
        crate::recipe::theme::point_shape_schema(schema(ctx))
    })
}

pub(super) enum Input<T> {
    Fixed(T),
    Bound(Box<Pending<T>>),
}

pub(super) struct Pending<T> {
    requirement: BindingRequirement,
    install: Box<dyn FnOnce(Path2D) -> Result<T>>,
}

impl<T> Pending<T> {
    pub(super) fn style_error(&self) -> crate::Error {
        self.requirement.context(invalid(STATIC_MARKER))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<T> {
        resolver
            .path2d(&self.requirement.reference)
            .and_then(self.install)
            .map_err(|e| self.requirement.context(e))
    }
}

impl<T> Input<T> {
    pub(super) fn read(
        item: &Item,
        role: String,
        requirements: &mut Vec<BindingRequirement>,
        install: impl FnOnce(Path2D) -> Result<T> + 'static,
    ) -> Result<Self> {
        if item.get("binding").is_none() {
            return decode_path2d(item)
                .and_then(install)
                .map(Self::Fixed)
                .map_err(|e| e.with_prefix(&role));
        }
        table(item, &["binding", "key", "index"]).map_err(|e| e.with_prefix(&role))?;
        let requirement =
            BindingRequirement::content_role(item, role, BindingValueType::Path2D, None)?;
        requirements.push(requirement.clone());
        Ok(Self::Bound(Box::new(Pending {
            requirement,
            install: Box::new(install),
        })))
    }

    pub(super) fn build(self, resolver: &mut Resolver<'_>) -> Result<T> {
        match self {
            Self::Fixed(value) => Ok(value),
            Self::Bound(pending) => pending.build(resolver),
        }
    }

    pub(super) fn stage(self, slot: &mut Option<Box<Pending<T>>>) -> Option<T> {
        match self {
            Self::Fixed(value) => Some(value),
            Self::Bound(pending) => {
                *slot = Some(pending);
                None
            }
        }
    }
}

pub(super) fn shape(
    item: &Item,
    owner: &str,
    requirements: &mut Vec<BindingRequirement>,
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
