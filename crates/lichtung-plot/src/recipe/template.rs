//! Commented templates of the actual declaration modes.

use std::fmt::Write;

use crate::{plots::PlotKind, Result};

use super::{
    codec::invalid,
    figure::FAMILIES,
    plot_input::modes::{modes, Mode},
    schema::{Example, Field},
    Recipe, RECIPE_VERSION,
};

const GEOMETRY_MODES: &[&str] = &["points", "segments", "rects", "paths", "polygons"];

const DOCUMENT_TASKS: &[&str] = &[
    "geometry",
    "theme",
    "canvas",
    "faceted",
    "faceted_style",
    "canvas_layout",
    "canvas_style",
    "composition",
    "placement",
];

fn family(name: &str) -> Option<PlotKind> {
    FAMILIES
        .iter()
        .find_map(|(kind, declared)| (*declared == name).then_some(*kind))
}

fn input_mode(kind: PlotKind, requested: Option<&str>) -> Result<Mode> {
    let available = modes(kind);
    if let Some(requested) = requested {
        if let Some(mode) = available.iter().find(|mode| mode.name == requested) {
            return Ok(*mode);
        }
    } else if let [mode] = available.as_slice() {
        return Ok(*mode);
    }
    let choices = available
        .iter()
        .map(|mode| mode.name)
        .collect::<Vec<_>>()
        .join(", ");
    Err(invalid(match requested {
        Some(mode) => format!(
            "{} has no input mode {mode:?}; choose from {choices}",
            kind.name()
        ),
        None => format!(
            "{} requires an input mode; choose from {choices}",
            kind.name()
        ),
    }))
}

fn unknown_task(task: &str) -> crate::Error {
    if task == "funnel" {
        return invalid(
            "ambiguous template task \"funnel\"; use \"stage_funnel\" for ordered stage retention and volume funnels (effect/standard-error diagnostic funnels are not provided)",
        );
    }
    if task == "funnel_style" {
        return invalid(
            "ambiguous template task \"funnel_style\"; use \"stage_funnel_style\" for stage funnel visual recipes",
        );
    }
    let tasks = FAMILIES
        .iter()
        .map(|(_, name)| *name)
        .chain(DOCUMENT_TASKS.iter().copied())
        .collect::<Vec<_>>()
        .join(", ");
    invalid(format!(
        "unknown template task {task:?}; choose from {tasks}, or <plot kind>_style"
    ))
}

fn binding(text: &mut String, name: &str, prefix: &str) {
    writeln!(
        text,
        "\n{prefix}[bindings.{name}]\n{prefix}# Supply the local source, or replace the entire binding in memory.\n{prefix}# path = \"{name}.csv\""
    ).expect("write to String");
}

fn bindings(text: &mut String, mode: Mode) {
    if mode.grouped && mode.name != "function" {
        binding(text, "data", "");
    }
    // A grouped input can also require an independently keyed table.
    for field in mode.fields {
        if field.needed
            && matches!(
                field.example,
                Some(Example::Group(_) | Example::IndependentColumn(_))
            )
        {
            binding(text, field.name, "");
        }
    }
}

fn scalar_fields(text: &mut String, fields: &[Field], prefix: &str) -> Result<()> {
    for field in fields {
        let name = field.name;
        let optional = if field.needed { "" } else { "# " };
        match field.example {
            Some(Example::Column(description)) => {
                writeln!(
                    text,
                    "{prefix}# {} {description}; example: {name} = {name:?}.",
                    if field.needed { "Required" } else { "Optional" }
                )
                .expect("write to String");
                if field.needed && prefix.is_empty() {
                    writeln!(text, "{name} = {{ key = {{}} }}").expect("write to String");
                } else {
                    writeln!(text, "{prefix}{optional}{name} = {name:?}").expect("write to String");
                }
            }
            Some(Example::IndependentColumn(description)) => {
                writeln!(text, "{prefix}# Separate source: {description}; set key to the column name.\n{prefix}{name} = {{ binding = {name:?}, key = {{}} }}")
                    .expect("write to String");
            }
            Some(Example::Variables) => {
                if field.needed {
                    writeln!(text, "{prefix}# Select ordered numeric columns: {{ keys = [\"a\", \"b\"] }}, {{ indices = [0, 1] }}\n{prefix}# or discover the current numeric columns with {{ numeric_only = true }}.")
                        .expect("write to String");
                }
                writeln!(text, "{prefix}{optional}{name} = {{ keys = [{{}}] }}")
                    .expect("write to String");
            }
            Some(Example::Grid) => {
                writeln!(text,"{prefix}# Supply a rectangular numeric array or table (e.g. a local NPY file).\n{prefix}{name} = {{}}")
                    .expect("write to String");
            }
            Some(Example::Literal(value)) => {
                if field.needed {
                    writeln!(text,"{prefix}# Required declaration; edit this example value.\n{prefix}{name} = {value}").expect("write to String");
                } else {
                    writeln!(text, "{prefix}# {name} = {value}").expect("write to String");
                }
            }
            None if field.needed => {
                return Err(invalid(format!(
                    "required template field {name:?} has no example"
                )));
            }
            Some(Example::Group(_)) | None => {}
        }
    }
    Ok(())
}

fn plot(text: &mut String, owner: &str, kind: PlotKind, mode: Mode) -> Result<()> {
    writeln!(
        text,
        "\n[{owner}]\nkind = {:?}\n# title = \"Title\"\n# theme = {{ preset = \"publication\" }}",
        kind.name()
    )
    .expect("write to String");
    if kind == PlotKind::Euler {
        writeln!(text, "# Use mode = \"venn\" for schematic regions, including zero quantities.\n# mode = \"euler\"\n# shape = \"circle\"\n# seed = 0\n# max_iterations = 2000\n# area_tolerance = 0.01\n# allow_approximate = false\n# region_labels = true").expect("write to String");
    }
    if kind == PlotKind::Horizon {
        text.push_str("# One strip per group. Omit band_width for shared automatic training.\n# bands = 4\n# band_width = 2.0\n# baseline = 0.0\n# negative = \"mirror\"\n# saturate = false\n# interpolate = \"linear\"\n");
    }
    if kind == PlotKind::Waffle {
        text.push_str("rows = 10\n");
        if mode.name == "mass" {
            text.push_str("columns = 10\nrounding = \"largest_remainder\"\n");
        }
    }
    let input = format!("{owner}.input.{}", mode.name);
    if mode.name == "sample_sets"
        || matches!(kind, PlotKind::Stackplot | PlotKind::LinePath) && mode.name == "series"
    {
        writeln!(text, "\n[[{input}]]").expect("write to String");
    } else {
        writeln!(text, "\n[{input}]").expect("write to String");
    }
    if mode.grouped && mode.name != "function" {
        text.push_str("binding = \"data\"\n");
    }
    if mode.name == "function" {
        text.push_str("# To sample a column instead, replace the interval with nodes = { binding = \"data\", key = \"t\" } and declare [bindings.data].\n");
        if kind == PlotKind::Line {
            text.push_str("domain = [-1.0, 1.0]\n");
        } else {
            text.push_str("parameter = [0.0, 6.283185307179586]\nperiodic = true\n");
        }
    }
    if kind == PlotKind::Table {
        match mode.name {
            "columns" => text.push_str(
                "all = true\n# Or select original keys instead, e.g. keys = [\"station\", \"n\"]\n",
            ),
            "empty" => text.push_str("rows = 2\ncolumns = 2\n"),
            _ => {}
        }
    }
    if matches!(mode.name, "heights_matrix" | "estimates_matrix") {
        text.push_str(
            "# For text series keys, uncomment the next line.\n\
             # series_keys_type = \"category\"\n\
             # For error bars, supply either lower and upper or error_minus and error_plus.\n",
        );
    }
    scalar_fields(text, mode.fields, "")?;
    if kind == PlotKind::Errorbar {
        text.push_str("# Supply at least one of x_error or y_error (symmetric, minus+plus, or lower+upper).\ny_error = { minus = 1.0, plus = 3.0 }\n");
    }
    for field in mode.fields {
        if let Some(Example::Group(fields)) = field.example {
            let prefix = if field.needed { "" } else { "# " };
            if !field.needed {
                writeln!(text, "\n# Optional independently supplied {}:", field.name)
                    .expect("write to String");
                binding(text, field.name, prefix);
            }
            writeln!(
                text,
                "\n{prefix}[{input}.{}]\n{prefix}binding = {:?}",
                field.name, field.name
            )
            .expect("write to String");
            scalar_fields(text, fields, prefix)?;
        }
    }
    Ok(())
}

fn output(text: &mut String) {
    text.push_str("\n[output]\n# Select an action and its destination, or supply them at execution time.\n# action = \"image\"\n# image = \"figure.svg\"\n# layout = \"layout.json\"\n");
}

fn style(text: &mut String, kind: Option<PlotKind>) {
    text.push_str("\n# Apply this style to a compatible existing native owner.\n# Omitted visual requests use the native default appearance.\n");
    if let Some(kind) = kind {
        writeln!(text, "[plot]\nscope = \"style\"\nkind = {:?}", kind.name())
            .expect("write to String");
    } else {
        text.push_str("[canvas]\nscope = \"style\"\n");
    }
    text.push_str("theme = { preset = \"publication\" }\n");
}

const SERIES: [(&str, PlotKind); 2] = [
    ("trend", PlotKind::Line),
    ("observations", PlotKind::Scatter),
];

fn document_task(text: &mut String, task: &str) -> Result<()> {
    match task {
        "theme" => text.push_str("\n[theme]\n# Select a preset and override its actual theme fields as needed.\npreset = \"publication\"\n"),
        "canvas" => {
            let mode = input_mode(PlotKind::Line,Some("xy"))?;
            bindings(text,mode);
            text.push_str("\n[canvas]\nrows = 1\ncolumns = 2\n\n[[canvas.panels]]\nname = \"overview\"\nrow = 0\ncolumn = 0\n");
            plot(text,"canvas.panels.plot",PlotKind::Line,mode)?;
            text.push_str("\n[[canvas.panels]]\nname = \"notes\"\nrow = 0\ncolumn = 1\ntext = { title = \"Notes\", body = \"Describe the figure here.\" }\n");
            output(text);
        }
        "faceted" => {
            binding(text, "data", "");
            text.push_str("\n[faceted]\nlayout = \"column\"\nscales = \"fixed\"\n# Both panels use the same table. Select each plot's fields below.\n");
            for (key, kind) in SERIES {
                writeln!(text,"\n[[faceted.panels]]\nfacet = {key:?}").expect("write to String");
                plot(text,"faceted.panels.plot",kind,input_mode(kind,Some("xy"))?)?;
            }
            output(text);
        }
        "canvas_layout" => text.push_str("\n[canvas]\nscope = \"layout\"\nrows = 1\ncolumns = 2\n# Fill the declared footprints through the Canvas API by name or anchor.\n\n[[canvas.panels]]\nname = \"overview\"\nrow = 0\ncolumn = 0\n\n[[canvas.panels]]\nname = \"detail\"\nrow = 0\ncolumn = 1\n"),
        "faceted_style" => {
            text.push_str("\n[faceted]\nscope = \"style\"\ntheme = { preset = \"publication\" }\n# Match each original key and its plot family on the receiving series.\n");
            for (key, kind) in SERIES {
                writeln!(text,"\n[[faceted.panels]]\nfacet = {key:?}\n[faceted.panels.plot]\nscope = \"style\"\nkind = {:?}",kind.name()).expect("write to String");
            }
        }
        "canvas_style" => style(text,None),
        "composition" | "placement" => {
            if task == "composition" {
                text.push_str("\n[base]\n# Existing local SVG or PNG to use as the base.\nasset = \"base.svg\"\n");
            }
            text.push_str("\n[[placements]]\n# Supply the local overlay; the box is left, top, width, height in CSS pixels.\nasset = \"overlay.svg\"\nbox = [40, 20, 180, 120]\nfit = \"contain\"\n# position = \"center\"\n");
            if task == "composition" {
                text.push_str("\n[composition]\nexpand_canvas = false\n");
                output(text);
            }
        }
        _ => return Err(unknown_task(task)),
    }
    Ok(())
}

fn geometry(text: &mut String, mode: &str) -> Result<()> {
    let (element, fields) = match mode {
        "points" => (r#"kind = "point""#, &["x", "y"][..]),
        "segments" => (r#"kind = "segment""#, &["x0", "y0", "x1", "y1"][..]),
        "rects" => (r#"kind = "rects""#, &["x0", "x1", "y0", "y1"][..]),
        "paths" => (
            r#"kind = "paths", shapes = [{commands = [{op="M", x=0, y=0}, {op="L", x=1, y=2}]}]"#,
            &[][..],
        ),
        "polygons" => (
            r#"kind = "polygons", shapes = {fill_rule="evenodd", faces=[{exterior=[[0,0],[2,0],[1,1]],holes=[],fill_rule="evenodd"}]}"#,
            &[][..],
        ),
        _ => return Err(invalid(format!("unknown geometry input mode {mode:?}"))),
    };
    if !fields.is_empty() {
        binding(text, "data", "");
    }
    text.push_str(
        r#"
[plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false

[[plot.added_layers]]
slot = 0
"#,
    );
    writeln!(text, "elements = [{{ {element} }}]").expect("write to String");
    if !fields.is_empty() {
        text.push_str("geometry_columns = true\nbinding = \"data\"\n");
        for key in fields {
            writeln!(text, "{key} = {key:?}").expect("write to String");
        }
    }
    output(text);
    Ok(())
}

impl Recipe {
    /// The current template tasks, including visual and document scopes.
    pub fn template_tasks() -> Vec<String> {
        FAMILIES
            .iter()
            .map(|(_, name)| (*name).to_owned())
            .chain(DOCUMENT_TASKS.iter().map(|name| (*name).to_owned()))
            .chain(FAMILIES.iter().map(|(_, name)| format!("{name}_style")))
            .collect()
    }

    /// Input modes of this task. An empty list indicates a document or visual
    /// task that does not take an input mode.
    pub fn template_modes(task: &str) -> Result<Vec<&'static str>> {
        if task == "geometry" {
            Ok(GEOMETRY_MODES.to_vec())
        } else if let Some(kind) = family(task) {
            Ok(modes(kind).iter().map(|mode| mode.name).collect())
        } else if DOCUMENT_TASKS.contains(&task)
            || task.strip_suffix("_style").and_then(family).is_some()
        {
            Ok(Vec::new())
        } else {
            Err(unknown_task(task))
        }
    }

    /// Generate commented TOML for a current native task. If the task has
    /// distinct input modes, choose one with [`Self::template_for`].
    pub fn template(task: &str) -> Result<String> {
        Self::template_inner(task, None)
    }

    /// Generate a template for the explicitly selected native input mode.
    pub fn template_for(task: &str, mode: &str) -> Result<String> {
        Self::template_inner(task, Some(mode))
    }

    fn template_inner(task: &str, requested: Option<&str>) -> Result<String> {
        let mut text = format!(
            "# Lichtung Plot native Recipe\n# Schema: specs/recipe-{RECIPE_VERSION}.schema.json\n# Complete the marked inputs before checking or executing.\nrecipe_version = {RECIPE_VERSION:?}\n"
        );
        if task == "geometry" {
            let mode = requested.ok_or_else(|| {
                invalid(format!(
                    "geometry requires an input mode; choose from {}",
                    GEOMETRY_MODES.join(", ")
                ))
            })?;
            geometry(&mut text, mode)?;
        } else if let Some(kind) = family(task) {
            let mode = input_mode(kind, requested)?;
            bindings(&mut text, mode);
            plot(&mut text, "plot", kind, mode)?;
            output(&mut text);
        } else {
            let style_kind = task.strip_suffix("_style").and_then(family);
            if style_kind.is_none() && !DOCUMENT_TASKS.contains(&task) {
                return Err(unknown_task(task));
            }
            if requested.is_some() {
                return Err(invalid(format!("template task {task:?} has no input mode")));
            }
            if let Some(kind) = style_kind {
                style(&mut text, Some(kind));
            } else {
                document_task(&mut text, task)?;
            }
        }
        // Templates are authored declarations too. Check their structure
        // through the native reader; never open a suggested file or asset.
        let document = text
            .parse::<toml_edit::DocumentMut>()
            .map_err(|error| invalid(format!("invalid template declaration: {error}")))?;
        Self::inventory(&document)?;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::RecipeFigure;

    #[test]
    fn matrix_bar_template_leaves_error_pairs_optional() -> Result<()> {
        let text = Recipe::template_for("bar", "heights_matrix")?;
        let document = text.parse::<toml_edit::DocumentMut>().unwrap();
        let input = &document["plot"]["input"]["heights_matrix"];
        assert!(input.get("heights").is_some());
        for field in ["lower", "upper", "error_minus", "error_plus"] {
            assert!(input.get(field).is_none());
        }
        Ok(())
    }

    #[test]
    fn the_parametric_template_builds_a_closed_curve_without_a_table() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("circle.toml");
        std::fs::write(&path, Recipe::template_for("line_path", "function")?)?;
        let RecipeFigure::LinePath(circle) = Recipe::read(path)?.build()? else {
            panic!("expected a parametric path");
        };
        assert!(circle.sample_result()?.closed());
        Ok(())
    }
}
