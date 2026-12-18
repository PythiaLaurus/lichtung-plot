//! Measured Plot rails reuse the native Plot and panel prose declarations.
//! Only the mount belongs to the enclosing Plot.
use std::sync::Arc;

use serde_json::json;
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use crate::{
    builder::{
        description::{ComponentOrder, PlotTextDeclaration},
        panel_selection::PanelTarget,
    },
    canvas::{style::TextPanelStyle, PanelProse},
    coordinates::AxisSide,
    data::source::collect_source,
    elements::ViewTarget,
    layout::{ComponentOptions, ComponentSelection, FacetCell, TextPanel},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        schema::{self as grammar, Schema},
    },
    Result,
};

use super::{style, Blueprint, Capture, Inputs, Plot, PlotDescription, Resolver};

const FACET: grammar::Field = grammar::optional::<FacetCell>("facet");
const TARGET: grammar::Field = grammar::custom("target", false, ViewTarget::annotation_schema);

const FULL: &[grammar::Field] = &[
    grammar::custom("side", true, |_| {
        grammar::choices(&["bottom", "left", "top", "right"])
    }),
    grammar::custom("gap", false, |_| json!({"type":"number","minimum":0})),
    grammar::optional::<usize>("after_connectors"),
    FACET,
    TARGET,
    grammar::custom("plot", false, |ctx| table_schema(super::schema(ctx))),
    grammar::optional::<PanelProse>("text"),
];

const STYLE: &[grammar::Field] = &[
    FACET,
    TARGET,
    grammar::custom("plot", false, |ctx| table_schema(style::schema(ctx, false))),
    grammar::custom("text", false, crate::canvas::style::text_panel_schema),
];

fn table_schema(plot: serde_json::Value) -> serde_json::Value {
    grammar::with(plot, json!({"properties":{"kind":{"const":"table"}}}))
}

pub(super) fn schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let shape = grammar::record(ctx, if visual { STYLE } else { FULL });
    grammar::array(grammar::with(
        grammar::with(shape, grammar::exclusive(&["plot", "text"])),
        grammar::at_most_one(&["facet", "target"]),
    ))
}

enum Content<P, T> {
    Table(P),
    Text(T),
}

fn entries<T>(
    item: Option<&Item>,
    owner: &str,
    spec: &[grammar::Field],
    mut parse: impl FnMut(&dyn TableLike, Content<&Item, &Item>, &str) -> Result<T>,
) -> Result<Vec<T>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let items = array_items(item).map_err(|e| e.with_prefix(&format!("{owner}.components")))?;
    collect_source(items.enumerate().map(|(i, item)| {
        let path = format!("{owner}.components[{i}]");
        let mut read = || {
            crate::operation::check()?;
            let fields = grammar::record_fields(item, spec)?;
            let content = match (fields.get("plot"), fields.get("text")) {
                (Some(plot), None) => {
                    if plot.get("kind").and_then(Item::as_str) != Some("table") {
                        return Err(invalid("component plot.kind must be table"));
                    }
                    Content::Table(plot)
                }
                (None, Some(text)) => Content::Text(text),
                _ => return Err(invalid("expected exactly one component plot or text")),
            };
            parse(fields, content, &path)
        };
        read().map_err(|e| e.with_prefix(&path))
    }))
}

pub(super) struct Rail {
    pub(super) after_connectors: usize,
    path: String,
    selection: ComponentSelection,
    content: Content<Box<Blueprint>, PanelProse>,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    connector_count: usize,
) -> Result<Vec<Rail>> {
    let mut previous = 0;
    entries(item, path, FULL, |fields, content, path| {
        let after_connectors = field(fields, "after_connectors", Some(0_usize))?;
        if !(previous..=connector_count).contains(&after_connectors) {
            return Err(invalid(format!(
                "after_connectors: expected a nondecreasing count in {previous}..={connector_count}, got {after_connectors}"
            )));
        }
        previous = after_connectors;
        let side = AxisSide::parse(&field::<String>(fields, "side", None)?)?;
        let options = ComponentOptions::side(side).gap(field(fields, "gap", Some(0.))?)?;
        let selection = match ViewTarget::decode_annotation(fields, "component")? {
            Some(target) => options.target(target),
            None => options.into(),
        };
        let content = match content {
            Content::Table(plot) => Content::Table(Box::new(Blueprint::read(
                plot,
                &format!("{path}.plot"),
                fallback,
                inputs,
            )?)),
            Content::Text(text) => Content::Text(PanelProse::decode(text, None)?),
        };
        Ok(Rail {
            after_connectors,
            path: path.to_owned(),
            selection,
            content,
        })
    })
}

impl Rail {
    pub(super) fn install(
        self,
        host: PlotDescription,
        resolver: &mut Resolver<'_>,
    ) -> Result<PlotDescription> {
        let attach = || {
            let plot = Plot::<crate::kind::Any>::from_recipe_description(host);
            let selection = self.selection;
            match self.content {
                Content::Table(source) => {
                    let table = resolver.with_nested_plot(|r| source.build_description(r))?;
                    plot.component_with(
                        Plot::<crate::kind::Table>::from_recipe_description(table),
                        selection,
                    )
                }
                Content::Text(text) => match declaration(&text)? {
                    PlotTextDeclaration::Text(body) => plot.component_with(body, selection),
                    PlotTextDeclaration::Panel(panel) => plot.component_with(panel, selection),
                },
            }
        };
        attach()
            .map(Plot::into_description)
            .map_err(|e| e.with_prefix(&self.path))
    }
}

fn prose(source: &PlotTextDeclaration) -> Result<PanelProse> {
    match source {
        PlotTextDeclaration::Text(text) => PanelProse::body_only(text.try_copy()?),
        PlotTextDeclaration::Panel(panel) => Ok(panel.clone().into()),
    }
}

fn declaration(text: &PanelProse) -> Result<PlotTextDeclaration> {
    let text = text.as_ref();
    let body = text.body.try_copy()?;
    match text.title {
        Some(title) => Ok(PlotTextDeclaration::Panel(TextPanel::new(
            title.try_copy()?,
            body,
        )?)),
        None => Ok(PlotTextDeclaration::Text(body)),
    }
}

pub(super) fn capture(
    host: &PlotDescription,
    fields: &mut InlineTable,
    path: &str,
    mut full: Option<&mut Capture>,
) -> Result<()> {
    let mut items = Array::new();
    let mut after_connectors = 0_usize;
    for &entry in host.component_order_spec() {
        crate::operation::check()?;
        // Ordinary floats have already been rejected. Only measured rails
        // advance the component paths used for binding requirements.
        if matches!(entry, ComponentOrder::Placement(_)) {
            after_connectors += 1;
            continue;
        }
        let path = format!("{path}.components[{}]", items.len());
        let mut row = InlineTable::new();
        let (side, gap) = match entry {
            ComponentOrder::Table(index) => {
                let rail = &host.payload.table_components[index];
                let plot = rail.source.description();
                let value = match full.as_deref_mut() {
                    Some(ctx) => ctx
                        .with_nested_plot(|ctx| plot.capture_recipe(ctx, &format!("{path}.plot"))),
                    None => plot.capture_style(false),
                }
                .map_err(|e| e.with_prefix(&format!("{path}.plot")))?;
                row.insert("plot", value);
                (rail.side, rail.gap)
            }
            ComponentOrder::Text(index) => {
                let rail = &host.payload.text_components[index];
                let text = prose(&rail.source.declaration)?;
                let value = match full.as_deref_mut() {
                    Some(ctx) => crate::recipe::boxes::capture(ctx, |_, writer| {
                        text.validate_recipe_text()?;
                        text.try_encode(writer)
                    }),
                    None => TextPanelStyle::capture(&text),
                }
                .map_err(|e| e.with_prefix(&format!("{path}.text")))?;
                row.insert("text", value);
                (rail.side, rail.gap)
            }
            _ => return Err(invalid(format!("{path}: unsupported Plot rail"))),
        };
        if full.is_some() {
            row.insert("side", side.as_str().into());
            if after_connectors != 0 {
                row.insert("after_connectors", after_connectors.encode());
            }
            if gap != 0. {
                row.insert("gap", gap.encode());
            }
        }
        if let Some(target) = host.component_target(entry) {
            target
                .declaration()
                .check_portable()
                .map_err(|e| e.with_prefix(&path))?;
            target.declaration().encode_annotation(&mut row);
        }
        items.push(Value::from(row));
    }
    if !items.is_empty() {
        fields.insert("components", items.into());
    }
    Ok(())
}

pub(super) fn project(source: &dyn TableLike, style: &mut InlineTable) -> Result<()> {
    let rows = entries(
        source.get("components"),
        "plot",
        FULL,
        |fields, content, _| {
            let mut row = InlineTable::new();
            crate::recipe::style::copy_fields(fields, &mut row, &["facet", "target"])?;
            match content {
                Content::Table(plot) => row.insert("plot", style::project(plot, None, false)?),
                Content::Text(text) => row.insert(
                    "text",
                    TextPanelStyle::capture(&PanelProse::decode(text, None)?)?,
                ),
            };
            Ok(Value::from(row))
        },
    )?;
    if !rows.is_empty() {
        style.insert("components", Value::Array(rows.into_iter().collect()));
    }
    Ok(())
}

pub(super) fn read_style(item: Option<&Item>, path: &str) -> Result<style::StyleEdit> {
    let edits = entries(item, path, STYLE, |fields, content, path| {
        let target = ViewTarget::decode_annotation(fields, "component")?;
        let edit = match content {
            Content::Table(plot) => Content::Table(Box::new(style::PlotStyle::read(
                plot,
                &format!("{path}.plot"),
                false,
            )?)),
            Content::Text(text) => Content::Text(TextPanelStyle::read(text)?),
        };
        Ok((target, edit))
    })?;
    Ok(Box::new(move |host| {
        if edits.is_empty() {
            return Ok(());
        }
        let payload = host.payload_mut();
        let mut slots = ComponentOrder::rails(&payload.component_order);
        for (i, (target, edit)) in edits.into_iter().enumerate() {
            crate::operation::check()?;
            let apply = || match (slots.next(), edit) {
                (Some(ComponentOrder::Table(index)), Content::Table(style)) => {
                    let rail = &mut payload.table_components[index];
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    style.apply(&mut Arc::make_mut(&mut rail.source).description)
                }
                (Some(ComponentOrder::Text(index)), Content::Text(style)) => {
                    let rail = &mut payload.text_components[index];
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    let mut text = prose(&rail.source.declaration)?;
                    style.apply(&mut text)?;
                    Arc::make_mut(&mut rail.source).declaration = declaration(&text)?;
                    Ok(())
                }
                _ => Err(invalid("missing or incompatible Plot component role")),
            };
            apply().map_err(|e| e.with_prefix(&format!("components[{i}]")))?;
        }
        Ok(())
    }))
}

fn check_target(actual: Option<&PanelTarget>, requested: Option<&ViewTarget>) -> Result<()> {
    if actual.map(PanelTarget::declaration) != requested {
        return Err(invalid("incompatible component facet target"));
    }
    Ok(())
}

#[test]
fn missing_text_title_rolls_back_the_host_and_preceding_table() -> Result<()> {
    use crate::{recipe::PlotRecipeScope, Text, Theme};

    let side = ComponentOptions::side(AxisSide::Bottom);
    let style = Plot::drawing()
        .theme(Theme::nature())
        .component_with(Plot::table([[1]])?.theme(Theme::science()), side)?
        .component_with(TextPanel::new("title", "body")?, side)?
        .get_recipe_with_scope(PlotRecipeScope::Style)?;
    let mut target = Plot::drawing()
        .component_with(Plot::table([[2]])?, side)?
        .component_with(Text::new("body"), side)?;
    let error = style::apply_plot_recipe(&mut target, &style)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("components[1]") && error.contains("title"),
        "{error}"
    );
    assert!(target.get_theme().is_none());
    let first = target.get_components().get(0).unwrap();
    assert!(first.get_table().unwrap().get_theme().is_none());
    Ok(())
}
