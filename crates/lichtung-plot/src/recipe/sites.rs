//! The public content sites of a document. Definitions and local file
//! relocation must follow the same owners, including independent panel draws.
//! A projected draw's embedded recipe has its own private namespace.
use super::codec::array_items;
use crate::{operation, Result};
use toml_edit::{DocumentMut, Item};

type Visit<'a> = dyn FnMut(&str, &Item) -> Result<()> + 'a;

fn child(path: &str, field: &str) -> String {
    if path.is_empty() {
        field.to_owned()
    } else {
        format!("{path}.{field}")
    }
}

pub(super) fn content(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    operation::check()?;
    crate::orchestrator::RenderStack::CanvasPlots.check()?;
    visit(path, item)?;
    if item.get("use").is_some() {
        return Ok(());
    }
    nested_plot(item, path, visit)?;
    for key in ["canvas", "faceted"] {
        if let Some(owner) = item.get(key) {
            canvas_sites(owner, &child(path, key), visit)?;
        }
    }
    if let Some(layer) = item.get("element").and_then(|el| el.get("layer")) {
        nested_plot(layer, &child(path, "element.layer"), visit)?;
    }
    Ok(())
}

fn nested_plot(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    if let Some(plot) = item.get("plot") {
        plot_sites(plot, &child(path, "plot"), visit)?;
    }
    if let Some(plot) = item.get("layer").and_then(|layer| layer.get("plot")) {
        plot_sites(plot, &child(path, "layer.plot"), visit)?;
    }
    Ok(())
}

fn draw(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    nested_plot(item, path, visit)?;
    if let Some(regions) = item.get("region_plots").and_then(Item::as_table_like) {
        for (name, region) in regions.iter() {
            nested_plot(
                region,
                &format!("{path}.region_plots.{}", toml_edit::Key::new(name)),
                visit,
            )?;
        }
    }
    Ok(())
}

fn mount(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    operation::check()?;
    crate::orchestrator::RenderStack::CanvasPlots.check()?;
    for key in ["draw", "replace"] {
        if let Some(rule) = item.get(key) {
            draw(rule, &child(path, key), visit)?;
        }
    }
    for key in ["overlays", "replacements", "overlay", "regions"] {
        if let Some(list) = item.get(key) {
            for (i, entry) in array_items(list)?.enumerate() {
                let at = format!("{path}.{key}[{i}]");
                match key {
                    "regions" => mount(entry, &at, visit)?,
                    "overlay" => draw(entry, &at, visit)?,
                    _ => nested_plot(entry, &at, visit)?,
                }
            }
        }
    }
    Ok(())
}

pub(super) fn plot_sites(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    operation::check()?;
    crate::orchestrator::RenderStack::CanvasPlots.check()?;
    if let Some(layers) = item.get("added_layers") {
        for (i, layer) in array_items(layers)?.enumerate() {
            nested_plot(layer, &format!("{path}.added_layers[{i}]"), visit)?;
        }
    }
    for key in ["matrix", "marginal"] {
        if let Some(fields) = item.get(key).and_then(Item::as_table_like) {
            for (role, rule) in fields.iter() {
                let at = format!("{path}.{key}.{}", toml_edit::Key::new(role));
                if matches!(role, "pairs" | "edits") {
                    for (i, entry) in array_items(rule)?.enumerate() {
                        mount(entry, &format!("{at}[{i}]"), visit)?;
                    }
                } else {
                    mount(rule, &at, visit)?;
                }
            }
        }
    }
    if let Some(components) = item.get("components") {
        for (i, component) in array_items(components)?.enumerate() {
            let mount = format!("{path}.components[{i}]");
            if let Some(placement) = component.get("placement") {
                content(placement, &child(&mount, "placement"), visit)?;
            } else {
                content(component, &mount, visit)?;
            }
        }
    }
    if let Some(insets) = item.get("insets") {
        list_sites(insets, &child(path, "insets"), visit)?;
    }
    Ok(())
}

fn list_sites(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    for (index, item) in array_items(item)?.enumerate() {
        content(item, &format!("{path}[{index}]"), visit)?;
    }
    Ok(())
}

fn canvas_sites(item: &Item, path: &str, visit: &mut Visit<'_>) -> Result<()> {
    if let Some(map) = item.get("map") {
        let at = child(path, "map");
        mount(map, &at, visit)?;
        for key in ["margins", "edits"] {
            if let Some(list) = map.get(key) {
                for (i, entry) in array_items(list)?.enumerate() {
                    let row = format!("{at}.{key}[{i}]");
                    nested_plot(entry, &row, visit)?;
                    mount(entry, &row, visit)?;
                }
            }
        }
    }
    if let Some(panels) = item.get("panels") {
        list_sites(panels, &child(path, "panels"), visit)?;
    }
    Ok(())
}

pub(super) fn document(
    document: &DocumentMut,
    include_library: bool,
    visit: &mut Visit<'_>,
) -> Result<()> {
    if include_library {
        if let Some(library) = document.get("definitions").and_then(Item::as_table_like) {
            for (name, item) in library.iter() {
                content(
                    item,
                    &format!("definitions.{}", toml_edit::Key::new(name)),
                    visit,
                )?;
            }
        }
    }
    for key in ["pages", "frames"] {
        if let Some(items) = document.get(key).and_then(|set| set.get("items")) {
            list_sites(items, &format!("{key}.items"), visit)?;
        }
    }
    if let Some(sources) = document.get("sources").and_then(Item::as_table_like) {
        for (name, node) in sources.iter() {
            let path = format!("sources.{}", toml_edit::Key::new(name));
            if let Some(base) = node.get("base") {
                content(base, &child(&path, "base"), visit)?;
                if let Some(placements) = node.get("placements") {
                    list_sites(placements, &child(&path, "placements"), visit)?;
                }
            } else {
                content(node, &path, visit)?;
            }
        }
    }
    if let Some(plot) = document.get("plot") {
        plot_sites(plot, "plot", visit)?;
    }
    for key in ["canvas", "faceted"] {
        if let Some(canvas) = document.get(key) {
            canvas_sites(canvas, key, visit)?;
        }
    }
    if let Some(base) = document.get("base") {
        content(base, "base", visit)?;
    }
    if let Some(placements) = document.get("placements") {
        list_sites(placements, "placements", visit)?;
    }
    if let Some(steps) = document
        .get("composition")
        .and_then(|item| item.get("steps"))
    {
        for (index, step) in array_items(steps)?.enumerate() {
            if let Some(placements) = step.get("placements") {
                list_sites(
                    placements,
                    &format!("composition.steps[{index}].placements"),
                    visit,
                )?;
            }
        }
    }
    Ok(())
}
