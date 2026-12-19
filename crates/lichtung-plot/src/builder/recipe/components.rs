//! Plot components reuse native Plot, ruler, guide and panel prose declarations.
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
    composition::{recipe as placement, style as appearance, GuideSource},
    coordinates::{
        axis_recipe::{self, Band},
        Axis, AxisSide, GridLines,
    },
    data::source::collect_source,
    elements::ViewTarget,
    layout::{ComponentOptions, ComponentSelection, FacetCell, TextPanel},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        guide::GuideStyle,
        schema::{self as grammar, Schema},
    },
    Result,
};

mod fixed;
mod guides;

use super::{
    nested, overrides::local, style, Blueprint, Capture, Inputs, Plot, PlotDescription, Resolver,
};

const FACET: grammar::Field = grammar::optional::<FacetCell>("facet");
const TARGET: grammar::Field = grammar::custom("target", false, ViewTarget::annotation_schema);

const GRID: &[grammar::Field] = &[
    grammar::mandatory::<Band>("band"),
    grammar::custom("axis", true, axis_recipe::axis_schema),
];
const GRID_STYLE: &[grammar::Field] = &[
    grammar::mandatory::<Band>("band"),
    grammar::mandatory::<bool>("visible"),
];

fn plot_placement_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::with(
        placement::ordinary_schema(ctx, &[]),
        grammar::forbidden(&["slot", "boundary"]),
    )
}

const FULL: &[grammar::Field] = &[
    grammar::custom("side", false, |_| {
        grammar::choices(&["bottom", "left", "top", "right"])
    }),
    grammar::custom("gap", false, |_| json!({"type":"number","minimum":0})),
    grammar::optional::<usize>("after_connectors"),
    FACET,
    TARGET,
    grammar::custom("grid_lines", false, |ctx| grammar::record(ctx, GRID)),
    grammar::custom("plot", false, |ctx| table_schema(super::schema(ctx))),
    grammar::optional::<PanelProse>("text"),
    grammar::custom(
        "native",
        false,
        crate::recipe::resolve::DataReference::content_schema,
    ),
    grammar::custom("asset", false, placement::asset_schema),
    grammar::custom(
        "frozen",
        false,
        crate::recipe::resolve::DataReference::content_schema,
    ),
    grammar::custom("drawn", false, placement::drawn_source_schema),
    grammar::custom("element", false, local::schema),
    grammar::custom("placement", false, plot_placement_schema),
    grammar::custom("axis", false, axis_recipe::axis_schema),
    grammar::custom("ticks", false, axis_recipe::ticks_schema),
    grammar::custom("guide", false, |ctx| guides::schema(ctx, false)),
    grammar::optional::<guides::Role>("guide_role"),
];

const STYLE: &[grammar::Field] = &[
    FACET,
    TARGET,
    grammar::custom("grid_lines", false, |ctx| grammar::record(ctx, GRID_STYLE)),
    grammar::custom("plot", false, |ctx| table_schema(style::schema(ctx, false))),
    grammar::custom("text", false, crate::canvas::style::text_panel_schema),
    grammar::custom("asset", false, |_| grammar::object([], &[])),
    grammar::custom("frozen", false, |_| grammar::object([], &[])),
    grammar::custom("element", false, local::style_schema),
    grammar::custom("placement", false, appearance::schema),
    grammar::custom("axis", false, axis_recipe::axis_style_schema),
    grammar::custom("ticks", false, axis_recipe::ticks_style_schema),
    grammar::custom("guide", false, |ctx| guides::schema(ctx, true)),
    grammar::optional::<guides::Role>("guide_role"),
];

fn table_schema(plot: serde_json::Value) -> serde_json::Value {
    grammar::with(plot, json!({"properties":{"kind":{"const":"table"}}}))
}

pub(super) fn schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let mut shape = grammar::record(ctx, if visual { STYLE } else { FULL });
    let mut roles = KEYS.to_vec();
    let shape = if visual {
        shape
    } else {
        // A use site is expanded before the native reader validates the rail type.
        shape["properties"]["use"] = ctx.reference::<String>();
        shape["properties"]["binding_map"] = grammar::dictionary(ctx.reference::<String>());
        roles.extend(["use", "native"]);
        grammar::with(
            shape,
            json!({
                "dependentRequired":{"binding_map":["use"]},
                "if":{"anyOf":[{"required":["grid_lines"]},{"required":["placement"]}]},
                "then":grammar::forbidden(&["side","gap"]),
                "else":{"required":["side"]}
            }),
        )
    };
    grammar::array(grammar::with(
        grammar::with(guides::constrain(shape), grammar::exclusive(&roles)),
        grammar::at_most_one(&["facet", "target"]),
    ))
}

const KEYS: &[&str] = &[
    "plot",
    "text",
    "grid_lines",
    "axis",
    "ticks",
    "guide",
    "element",
    "placement",
    "asset",
    "frozen",
    "drawn",
];

enum Content {
    Fixed(Box<placement::SupplyContent>),
    Native(Box<placement::SupplyContent>),
    Element(Box<local::Blueprint>),
    Placement(placement::SupplyPlacement),
    Grid(Band, Box<axis_recipe::Blueprint>),
    Ruler(Box<axis_recipe::Blueprint>),
    Guide(Box<crate::layout::PlotComponent>),
    Table(Box<Blueprint>),
    Text(PanelProse),
}

enum Edit {
    Fixed { image: bool },
    Element(Box<local::Style>),
    Placement(Box<appearance::PlacementStyle>),
    Grid(Band, bool),
    Guide(guides::Edit),
    Table(Box<style::PlotStyle>),
    Text(TextPanelStyle),
}

fn entries<T>(
    item: Option<&Item>,
    owner: &str,
    visual: bool,
    mut parse: impl FnMut(&dyn TableLike, &str, &Item, &str) -> Result<T>,
) -> Result<Vec<T>> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let items = array_items(item).map_err(|e| e.with_prefix(&format!("{owner}.components")))?;
    collect_source(items.enumerate().map(|(i, item)| {
        let path = format!("{owner}.components[{i}]");
        let mut read = || {
            crate::operation::check()?;
            let fields = grammar::record_fields(item, if visual { STYLE } else { FULL })?;
            let mut payloads = KEYS
                .iter()
                .copied()
                .chain((!visual).then_some("native"))
                .filter_map(|key| fields.get(key).map(|item| (key, item)));
            let (key, value) = payloads
                .next()
                .filter(|_| payloads.next().is_none())
                .ok_or_else(|| invalid("expected exactly one Plot component declaration"))?;
            if matches!(key, "grid_lines" | "placement")
                && (fields.contains_key("side") || fields.contains_key("gap"))
            {
                return Err(invalid(format!("{key} does not accept side or gap")));
            }
            if key == "plot" && value.get("kind").and_then(Item::as_str) != Some("table") {
                return Err(invalid("component plot.kind must be table"));
            }
            if key != "guide" && fields.contains_key("guide_role") {
                return Err(invalid("guide_role requires guide"));
            }
            parse(fields, key, value, &path)
        };
        read().map_err(|e| crate::recipe::codec::at_owner(e, &path))
    }))
}

pub(super) struct Component {
    pub(super) after_connectors: usize,
    path: String,
    selection: ComponentSelection,
    content: Content,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    connector_count: usize,
) -> Result<Vec<Component>> {
    let mut previous = 0;
    entries(item, path, false, |fields, key, item, path| {
        let after_connectors = field(fields, "after_connectors", Some(0_usize))?;
        if !(previous..=connector_count).contains(&after_connectors) {
            return Err(invalid(format!(
                "after_connectors: expected a nondecreasing count in {previous}..={connector_count}, got {after_connectors}"
            )));
        }
        previous = after_connectors;
        let target = ViewTarget::decode_annotation(fields, "component")?;
        let rail = if matches!(key, "grid_lines" | "placement") {
            None
        } else {
            let side = AxisSide::parse(&field::<String>(fields, "side", None)?)?;
            Some(ComponentOptions::side(side).gap(field(fields, "gap", Some(0.))?)?)
        };
        let selection = ComponentSelection { rail, target };
        let content = match key {
            "asset" | "frozen" | "drawn" => Content::Fixed(Box::new(placement::read_content(
                fields, path, fallback, inputs,
            )?)),
            "native" => Content::Native(Box::new(placement::read_content(
                fields, path, fallback, inputs,
            )?)),
            "element" => Content::Element(Box::new(local::Blueprint::read(
                item,
                &format!("{path}.element"),
                fallback,
                inputs,
            )?)),
            "placement" => {
                if item.get("slot").is_some() || item.get("boundary").is_some() {
                    return Err(invalid("Plot placements cannot use slot or boundary"));
                }

                Content::Placement(nested(|| {
                    placement::read_ordinary(
                        item,
                        &format!("{path}.placement"),
                        fallback,
                        inputs,
                        &[],
                    )
                })?)
            }
            "grid_lines" => {
                let grid = grammar::record_fields(item, GRID)?;
                Content::Grid(
                    field(grid, "band", None)?,
                    Box::new(axis_recipe::Blueprint::read(
                        "axis",
                        grid_axis(grid)?,
                        &format!("{path}.grid_lines.axis"),
                        fallback,
                        inputs,
                    )?),
                )
            }
            "axis" | "ticks" => Content::Ruler(Box::new(
                axis_recipe::Blueprint::read(key, item, &format!("{path}.{key}"), fallback, inputs)
                    .map_err(|e| e.with_prefix(key))?,
            )),
            "guide" => {
                let guide = GuideSource::decode(item, None).map_err(|e| e.with_prefix(key))?;
                let declaration = guides::declaration(guide, guides::role(fields)?)?;
                Content::Guide(Box::new(guides::component(declaration)))
            }
            "plot" => Content::Table(Box::new(Blueprint::read(
                item,
                &format!("{path}.plot"),
                fallback,
                inputs,
            )?)),
            "text" => Content::Text(PanelProse::decode(item, None)?),
            _ => unreachable!(),
        };
        Ok(Component {
            after_connectors,
            path: path.to_owned(),
            selection,
            content,
        })
    })
}

impl Component {
    pub(super) fn install(
        self,
        host: PlotDescription,
        resolver: &mut Resolver<'_>,
    ) -> Result<PlotDescription> {
        let attach = || {
            let plot = Plot::<crate::kind::Any>::from_recipe_description(host);
            let selection = self.selection;
            match self.content {
                Content::Fixed(source) => {
                    plot.component_with(source.build_fixed_rail(resolver)?, selection)
                }
                Content::Native(source) => {
                    let item = native_rail(source.build(resolver)?)
                        .map_err(|e| e.with_prefix("native"))?;
                    plot.component_with(item, selection)
                }
                Content::Element(source) => plot.component_with(source.build(resolver)?, selection),
                Content::Placement(source) => {
                    let item = nested(|| resolver.with_nested_plot(|r| source.build(r)))?;
                    plot.component_with(item, selection)
                }
                Content::Grid(band, source) => {
                    plot.component_with(grid_lines(band, &source.build_axis(resolver)?), selection)
                }
                Content::Ruler(source) => {
                    plot.component_with(source.build_rail(resolver)?, selection)
                }
                Content::Guide(guide) => plot.component_with(*guide, selection),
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

fn native_rail(
    source: crate::composition::CompositionSource,
) -> Result<crate::layout::PlotComponent> {
    use crate::{composition::DeclaredContent, elements::ElementSnapshot, layout::PlotComponent};
    let crate::composition::CompositionSource(content, origin, role) = source;
    let mut component: PlotComponent = match content {
        DeclaredContent::Plot(plot) => Plot::<crate::kind::Any>::from_recipe_description(*plot)
            .try_into_family::<crate::kind::Table>()?
            .try_into()?,
        DeclaredContent::Text(text) => match declaration(&text)? {
            PlotTextDeclaration::Text(body) => body.try_into()?,
            PlotTextDeclaration::Panel(panel) => panel.try_into()?,
        },
        DeclaredContent::Guide(guide) => guides::component(guides::declaration(guide, role)?),
        DeclaredContent::Axis(axis) => axis.into_rail()?,
        DeclaredContent::Element(snapshot) => {
            let ElementSnapshot::Element(element) = *snapshot else {
                return Err(invalid(
                    "a native Plot rail cannot contain a scientific Layer",
                ));
            };
            element.try_into()?
        }
        _ => return Err(invalid("incompatible native Plot rail content")),
    };
    component.origin = origin;
    Ok(component)
}

fn grid_axis(grid: &dyn TableLike) -> Result<&Item> {
    grid.get("axis")
        .ok_or_else(|| invalid("grid_lines requires axis"))
}

fn grid_lines(band: Band, axis: &Axis) -> GridLines {
    match band {
        Band::Major => GridLines::major(axis),
        Band::Minor => GridLines::minor(axis),
    }
}

fn grid_band(grid: &GridLines) -> Band {
    if grid.is_minor() {
        Band::Minor
    } else {
        Band::Major
    }
}

fn grid_value(band: Band, key: &str, value: Value) -> Value {
    let mut grid = InlineTable::new();
    grid.insert("band", band.encode());
    grid.insert(key, value);
    grid.into()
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

fn capture_entry(
    host: &PlotDescription,
    entry: ComponentOrder,
    row: &mut InlineTable,
    path: &str,
    full: Option<&mut Capture>,
) -> Result<()> {
    match entry {
        ComponentOrder::Placement(index) => {
            let placement = &host.floating_components_spec()[index].placement;
            let value = nested(|| match full {
                Some(ctx) => ctx.with_nested_plot(|ctx| {
                    placement.capture_recipe(ctx, &format!("{path}.placement"))
                }),
                None => appearance::PlacementStyle::capture(placement),
            })
            .map_err(|e| e.with_prefix(&format!("{path}.placement")))?;
            row.insert("placement", value);
        }
        ComponentOrder::Element(index) => {
            let rail = &host.payload.element_components[index];
            let element = rail.source.root();
            let value = match full {
                Some(ctx) => local::capture(element, ctx, &format!("{path}.element")),
                None => local::Style::capture(element),
            }
            .map_err(|e| e.with_prefix(&format!("{path}.element")))?;
            row.insert("element", value);
        }
        ComponentOrder::GridLines(index) => {
            let grid = &host.grid_lines_spec()[index];
            let axis = grid.get_axis();
            let role = format!("{path}.grid_lines.axis");
            let value = match full {
                Some(ctx) => grid_value(
                    grid_band(grid),
                    "axis",
                    axis.capture_recipe_axis(ctx, &role)
                        .map_err(|e| e.with_prefix(&role))?,
                ),
                None => grid_value(
                    grid_band(grid),
                    "visible",
                    axis.get_options().visible.encode(),
                ),
            };
            row.insert("grid_lines", value);
        }
        ComponentOrder::Guide(index) => {
            let rail = &host.payload.guide_components[index];
            guides::capture(&rail.source, row, path, full)?;
        }
        ComponentOrder::Table(index) => {
            let rail = &host.payload.table_components[index];
            let plot = rail.source.description();
            let value = match full {
                Some(ctx) => {
                    ctx.with_nested_plot(|ctx| plot.capture_recipe(ctx, &format!("{path}.plot")))
                }
                None => plot.capture_style(false),
            }
            .map_err(|e| e.with_prefix(&format!("{path}.plot")))?;
            row.insert("plot", value);
        }
        ComponentOrder::Text(index) => {
            let rail = &host.payload.text_components[index];
            let text = prose(&rail.source.declaration)?;
            let value = match full {
                Some(ctx) => crate::recipe::boxes::capture(ctx, |_, writer| {
                    text.validate_recipe_text()?;
                    text.try_encode(writer)
                }),
                None => TextPanelStyle::capture(&text),
            }
            .map_err(|e| e.with_prefix(&format!("{path}.text")))?;
            row.insert("text", value);
        }
        ComponentOrder::Fixed(index) => {
            let rail = &host.payload.fixed_components[index];
            fixed::capture(rail, row, path, full)?;
        }
    }
    Ok(())
}

pub(super) fn capture(
    host: &PlotDescription,
    fields: &mut InlineTable,
    path: &str,
    mut full: Option<&mut Capture>,
) -> Result<()> {
    let mut items = Array::new();
    let mut after_connectors = 0_usize;
    for (&entry, view) in host
        .component_order_spec()
        .iter()
        .zip(host.component_views())
    {
        crate::operation::check()?;
        // Only connectors have a separate declaration list.
        if matches!(entry, ComponentOrder::Placement(i) if host.floating_components_spec()[i].placement.get_connector().is_some())
        {
            after_connectors += 1;
            continue;
        }
        let path = format!("{path}.components[{}]", items.len());
        let mut row = InlineTable::new();
        match (full.as_deref_mut(), view.origin) {
            (Some(ctx), Some(origin)) if !matches!(entry, ComponentOrder::Fixed(_)) => {
                row.insert(
                    "native",
                    ctx.content_reference(origin, "native", &format!("{path}.native"))?,
                );
            }
            (ctx, _) => capture_entry(host, entry, &mut row, &path, ctx)?,
        }
        if full.is_some() {
            if after_connectors != 0 {
                row.insert("after_connectors", after_connectors.encode());
            }
            if let Some(side) = view.get_side() {
                let gap = view.get_gap();
                row.insert("side", side.as_str().into());
                if gap != 0. {
                    row.insert("gap", gap.encode());
                }
            }
        }
        if let Some(target) = view.get_target() {
            target.check_portable().map_err(|e| e.with_prefix(&path))?;
            target.encode_annotation(&mut row);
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
        false,
        |fields, key, item, _| {
            if key == "native" {
                return Err(invalid(
                    "bound native content requires its actual configuration to extract style",
                ));
            }
            let mut row = InlineTable::new();
            crate::recipe::style::copy_fields(
                fields,
                &mut row,
                &["facet", "target", "guide_role"],
            )?;
            let key = if key == "drawn" { "frozen" } else { key };
            let value = match key {
                "asset" | "frozen" => InlineTable::new().into(),
                "grid_lines" => {
                    let grid = grammar::record_fields(item, GRID)?;
                    let visible = grid_axis(grid)?
                        .get("options")
                        .and_then(|o| o.get("visible"))
                        .and_then(Item::as_bool)
                        .unwrap_or(true);
                    grid_value(field(grid, "band", None)?, "visible", visible.encode())
                }
                "plot" => style::project(item, None, false)?,
                "element" => local::Style::project(item)?,
                "placement" => nested(|| appearance::project_placement(item))?,
                "text" => TextPanelStyle::capture(&PanelProse::decode(item, None)?)?,
                "axis" | "ticks" => axis_recipe::Style::project(fields)?.expect("ruler").1,
                "guide" => GuideStyle::project(item).map_err(|e| e.with_prefix(key))?,
                _ => unreachable!(),
            };
            row.insert(key, value);
            Ok(Value::from(row))
        },
    )?;
    if !rows.is_empty() {
        style.insert("components", Value::Array(rows.into_iter().collect()));
    }
    Ok(())
}

fn read_edit(fields: &dyn TableLike, key: &str, item: &Item, path: &str) -> Result<Edit> {
    Ok(match key {
        "asset" | "frozen" => {
            crate::recipe::codec::table(item, &[])?;
            Edit::Fixed {
                image: key == "asset",
            }
        }
        "element" => Edit::Element(Box::new(local::Style::read(item)?)),
        "placement" => Edit::Placement(Box::new(nested(|| {
            appearance::PlacementStyle::read(item, &format!("{path}.placement"))
        })?)),
        "grid_lines" => {
            let grid = grammar::record_fields(item, GRID_STYLE)?;
            Edit::Grid(field(grid, "band", None)?, field(grid, "visible", None)?)
        }
        "plot" => Edit::Table(Box::new(style::PlotStyle::read(
            item,
            &format!("{path}.plot"),
            false,
        )?)),
        "text" => Edit::Text(TextPanelStyle::read(item)?),
        "axis" | "ticks" => Edit::Guide(guides::Edit::Ruler(Box::new(axis_recipe::Style::read(
            key, item,
        )?))),
        "guide" => {
            if item.get("shared").is_some() || item.get("from_panel").is_some() {
                return Err(invalid("expected authored Plot guide style"));
            }
            Edit::Guide(guides::Edit::Legend(
                guides::role(fields)?,
                GuideStyle::decode(item, None)?,
            ))
        }
        _ => unreachable!(),
    })
}

pub(super) fn read_style(item: Option<&Item>, path: &str) -> Result<style::StyleEdit> {
    let edits = entries(item, path, true, |fields, key, item, path| {
        let target = ViewTarget::decode_annotation(fields, "component")?;
        let edit = read_edit(fields, key, item, path)?;
        Ok((target, edit))
    })?;
    Ok(Box::new(move |host| {
        if edits.is_empty() {
            return Ok(());
        }
        let payload = host.payload_mut();
        let mut slots = payload.component_order.iter().copied();
        for (i, (target, edit)) in edits.into_iter().enumerate() {
            crate::operation::check()?;
            let entry = slots.find(|entry| !matches!(*entry, ComponentOrder::Placement(j) if payload.floating_components[j].placement.get_connector().is_some()));
            let apply = || match (entry, edit) {
                (Some(ComponentOrder::Fixed(index)), Edit::Fixed { image }) => {
                    let rail = &payload.fixed_components[index];
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    fixed::check_role(rail, image)
                }
                (Some(ComponentOrder::Element(index)), Edit::Element(style)) => {
                    let rail = &mut payload.element_components[index];
                    rail.origin = None;
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    style.apply(Arc::make_mut(&mut rail.source).root_mut())
                }
                (Some(ComponentOrder::Placement(index)), Edit::Placement(style)) => {
                    let float = &mut payload.floating_components[index];
                    check_target(float.target.as_ref(), target.as_ref())?;
                    nested(|| style.apply(&mut float.placement))?;
                    float.placement.validate_plot_component()
                }
                (Some(ComponentOrder::GridLines(index)), Edit::Grid(band, visible)) => {
                    let grids = payload.grid_lines.as_mut().expect("grid component");
                    check_target(grids.targets[index].as_ref(), target.as_ref())?;
                    let grid = &mut grids.declarations[index];
                    if grid_band(grid) != band {
                        return Err(invalid("incompatible major/minor grid_lines role"));
                    }
                    let axis = grid.get_axis();
                    let axis = axis
                        .clone()
                        .options(axis.get_options().clone().visible(visible));
                    *grid = grid_lines(band, &axis);
                    Ok(())
                }
                (Some(ComponentOrder::Guide(index)), Edit::Guide(style)) => {
                    let rail = &mut payload.guide_components[index];
                    rail.origin = None;
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    style.apply(rail)
                }
                (Some(ComponentOrder::Table(index)), Edit::Table(style)) => {
                    let rail = &mut payload.table_components[index];
                    rail.origin = None;
                    check_target(rail.target.as_ref(), target.as_ref())?;
                    style.apply(&mut Arc::make_mut(&mut rail.source).description)
                }
                (Some(ComponentOrder::Text(index)), Edit::Text(style)) => {
                    let rail = &mut payload.text_components[index];
                    rail.origin = None;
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

#[test]
fn grid_roles_follow_component_order_and_rebind_without_resolving_the_host() -> Result<()> {
    use crate::{
        coordinates::{AxisOptions, AxisRef},
        layout::{PanelPath, PlacePoint},
        recipe::{PlotRecipeScope, RecipeFigure},
        Element, NumericValues, Text,
    };
    let panel = PanelPath::root().panel_named("supplier");
    let borrowed = Axis::from_panel(panel, AxisRef::X);
    let axis = Axis::bottom(NumericValues::new("depth", [1., 9.]))?
        .options(AxisOptions::new().visible(false));
    let side = ComponentOptions::side(AxisSide::Top);
    let source = Plot::drawing()
        .component_with(Text::new("label"), side)?
        .add_connector(Element::connector(
            PlacePoint::xy(1., 2.)?,
            PlacePoint::xy(3., 4.)?,
        )?)?
        .component(GridLines::major(&axis))?
        .component(GridLines::minor(&borrowed))?;
    let full = source.get_recipe()?;
    let binding = &full.bindings()[0];
    let role = "plot.components[1].grid_lines.axis.values";
    assert_eq!(binding.requirements()[0].role(), role);
    let values = NumericValues::new("depth", [3., 7.]);
    let RecipeFigure::Drawing(rebuilt) = full.build_with([(binding.name(), &values)])? else {
        panic!()
    };
    let components = rebuilt.get_components();
    assert_eq!(
        components
            .get(2)
            .unwrap()
            .get_grid_lines()
            .unwrap()
            .get_axis()
            .get_values(),
        Axis::bottom(values)?.get_values()
    );
    assert_eq!(rebuilt.get_grid_lines()[1], GridLines::minor(&borrowed));
    assert_eq!(
        rebuilt.get_recipe()?.bindings()[0].requirements()[0].role(),
        role
    );
    let target = Axis::from_panel(PanelPath::root(), AxisRef::Y);
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let host = Plot::drawing()
            .axes([AxisRef::Y])?
            .y_limits(0., 4.)
            .y_minor_ticks(crate::coordinates::MinorTicks::positions([2.])?)
            .component_with(Text::new("other"), side)?;
        let mut wrong = host
            .clone()
            .component(GridLines::minor(&target))?
            .component(GridLines::minor(&target))?;
        assert!(style::apply_plot_recipe(&mut wrong, &style).is_err());
        let mut receiver = host
            .component(GridLines::major(&target))?
            .component(GridLines::minor(&target))?;
        style::apply_plot_recipe(&mut receiver, &style)?;
        let axis = receiver.get_grid_lines()[0].get_axis();
        assert_eq!(axis.get_source(), target.get_source());
        assert!(!axis.get_options().visible);
    }
    Ok(())
}

#[test]
fn grid_check_uses_the_enclosing_canvas_supplier() -> Result<()> {
    use crate::{
        coordinates::{AxisRef, MinorTicks},
        Canvas, NumericValues,
    };
    let axis = Axis::from_panel("supplier", AxisRef::X);
    let receiver = Plot::drawing().component(GridLines::minor(&axis))?;
    let local = receiver.get_recipe()?;
    local.build()?;
    assert!(local.check().is_err());
    let x = NumericValues::new("x", [1., 3.]);
    let y = NumericValues::new("y", [3., 1.]);
    let supplier = Plot::scatter(x.clone(), y.clone());
    let check = |plot: Plot<crate::kind::Scatter>| {
        Canvas::grid(1, 2)?
            .panel(0, 0, &receiver)?
            .panel(0, 1, plot)?
            .name_panel(0, 1, "supplier")?
            .get_recipe()?
            .check_with([("supplier_x", &x), ("supplier_y", &y)])
    };
    check(supplier.clone().x_minor_ticks(MinorTicks::positions([2.])?))?;
    assert!(check(supplier).is_err());
    Ok(())
}
