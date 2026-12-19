//! Plot components reuse native Plot, axis and panel prose declarations.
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
    coordinates::{
        axis_recipe::{self, Band},
        Axis, AxisSide, GridLines,
    },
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

const GRID: &[grammar::Field] = &[
    grammar::mandatory::<Band>("band"),
    grammar::custom("axis", true, axis_recipe::axis_schema),
];
const GRID_STYLE: &[grammar::Field] = &[
    grammar::mandatory::<Band>("band"),
    grammar::mandatory::<bool>("visible"),
];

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
];

const STYLE: &[grammar::Field] = &[
    FACET,
    TARGET,
    grammar::custom("grid_lines", false, |ctx| grammar::record(ctx, GRID_STYLE)),
    grammar::custom("plot", false, |ctx| table_schema(style::schema(ctx, false))),
    grammar::custom("text", false, crate::canvas::style::text_panel_schema),
];

fn table_schema(plot: serde_json::Value) -> serde_json::Value {
    grammar::with(plot, json!({"properties":{"kind":{"const":"table"}}}))
}

pub(super) fn schema(ctx: &mut Schema, visual: bool) -> serde_json::Value {
    let shape = grammar::record(ctx, if visual { STYLE } else { FULL });
    let shape = if visual {
        shape
    } else {
        grammar::with(
            shape,
            json!({
                "if":{"required":["grid_lines"]},
                "then":grammar::forbidden(&["side","gap"]),
                "else":{"required":["side"]}
            }),
        )
    };
    grammar::array(grammar::with(
        grammar::with(shape, grammar::exclusive(&["plot", "text", "grid_lines"])),
        grammar::at_most_one(&["facet", "target"]),
    ))
}

enum Content<P, T, G> {
    Grid(Band, G),
    Table(P),
    Text(T),
}

fn entries<T>(
    item: Option<&Item>,
    owner: &str,
    visual: bool,
    mut parse: impl FnMut(&dyn TableLike, Content<&Item, &Item, &dyn TableLike>, &str) -> Result<T>,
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
            let content = match (
                fields.get("plot"),
                fields.get("text"),
                fields.get("grid_lines"),
            ) {
                (None, None, Some(grid)) => {
                    if fields.contains_key("side") || fields.contains_key("gap") {
                        return Err(invalid("grid_lines does not accept side or gap"));
                    }
                    let grid =
                        grammar::record_fields(grid, if visual { GRID_STYLE } else { GRID })?;
                    Content::Grid(field(grid, "band", None)?, grid)
                }
                (Some(plot), None, None) => {
                    if plot.get("kind").and_then(Item::as_str) != Some("table") {
                        return Err(invalid("component plot.kind must be table"));
                    }
                    Content::Table(plot)
                }
                (None, Some(text), None) => Content::Text(text),
                _ => {
                    return Err(invalid(
                        "expected exactly one component plot, text or grid_lines",
                    ))
                }
            };
            parse(fields, content, &path)
        };
        read().map_err(|e| e.with_prefix(&path))
    }))
}

pub(super) struct Component {
    pub(super) after_connectors: usize,
    path: String,
    selection: ComponentSelection,
    content: Content<Box<Blueprint>, PanelProse, Box<axis_recipe::Blueprint>>,
}

pub(super) fn read(
    item: Option<&Item>,
    path: &str,
    fallback: Option<&str>,
    inputs: &mut Inputs,
    connector_count: usize,
) -> Result<Vec<Component>> {
    let mut previous = 0;
    entries(item, path, false, |fields, content, path| {
        let after_connectors = field(fields, "after_connectors", Some(0_usize))?;
        if !(previous..=connector_count).contains(&after_connectors) {
            return Err(invalid(format!(
                "after_connectors: expected a nondecreasing count in {previous}..={connector_count}, got {after_connectors}"
            )));
        }
        previous = after_connectors;
        let target = ViewTarget::decode_annotation(fields, "component")?;
        let rail = if matches!(content, Content::Grid(..)) {
            None
        } else {
            let side = AxisSide::parse(&field::<String>(fields, "side", None)?)?;
            Some(ComponentOptions::side(side).gap(field(fields, "gap", Some(0.))?)?)
        };
        let selection = ComponentSelection { rail, target };
        let content = match content {
            Content::Grid(band, grid) => Content::Grid(
                band,
                Box::new(axis_recipe::Blueprint::read(
                    "axis",
                    grid_axis(grid)?,
                    &format!("{path}.grid_lines.axis"),
                    fallback,
                    inputs,
                )?),
            ),
            Content::Table(plot) => Content::Table(Box::new(Blueprint::read(
                plot,
                &format!("{path}.plot"),
                fallback,
                inputs,
            )?)),
            Content::Text(text) => Content::Text(PanelProse::decode(text, None)?),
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
                Content::Grid(band, source) => {
                    plot.component_with(grid_lines(band, &source.build_axis(resolver)?), selection)
                }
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
        // Ordinary floats have already been rejected. Rails and grids
        // advance the component paths used for binding requirements.
        if matches!(entry, ComponentOrder::Placement(_)) {
            after_connectors += 1;
            continue;
        }
        let path = format!("{path}.components[{}]", items.len());
        let mut row = InlineTable::new();
        let rail = match entry {
            ComponentOrder::GridLines(index) => {
                let grid = &host.grid_lines_spec()[index];
                let axis = grid.get_axis();
                let role = format!("{path}.grid_lines.axis");
                let value = match full.as_deref_mut() {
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
                None
            }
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
                Some((rail.side, rail.gap))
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
                Some((rail.side, rail.gap))
            }
            _ => return Err(invalid(format!("{path}: unsupported Plot component"))),
        };
        if full.is_some() {
            if after_connectors != 0 {
                row.insert("after_connectors", after_connectors.encode());
            }
            if let Some((side, gap)) = rail {
                row.insert("side", side.as_str().into());
                if gap != 0. {
                    row.insert("gap", gap.encode());
                }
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
        false,
        |fields, content, _| {
            let mut row = InlineTable::new();
            crate::recipe::style::copy_fields(fields, &mut row, &["facet", "target"])?;
            match content {
                Content::Grid(band, grid) => {
                    let visible = grid_axis(grid)?
                        .get("options")
                        .and_then(|o| o.get("visible"))
                        .and_then(Item::as_bool)
                        .unwrap_or(true);
                    row.insert("grid_lines", grid_value(band, "visible", visible.encode()))
                }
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
    let edits = entries(item, path, true, |fields, content, path| {
        let target = ViewTarget::decode_annotation(fields, "component")?;
        let edit = match content {
            Content::Grid(band, grid) => Content::Grid(band, field::<bool>(grid, "visible", None)?),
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
        let mut slots = payload
            .component_order
            .iter()
            .copied()
            .filter(|entry| !matches!(entry, ComponentOrder::Placement(_)));
        for (i, (target, edit)) in edits.into_iter().enumerate() {
            crate::operation::check()?;
            let apply = || match (slots.next(), edit) {
                (Some(ComponentOrder::GridLines(index)), Content::Grid(band, visible)) => {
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
