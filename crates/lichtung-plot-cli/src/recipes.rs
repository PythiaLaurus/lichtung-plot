//! Local recipe commands call the native reader, checker and execution path.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use lichtung_plot::recipe::{Recipe, RunAction, RunOptions, RECIPE_VERSION};

use super::{
    args::{once, Arguments},
    context, usage, Result,
};

const RUN_HELP: &str = "\
Usage: lichtung-plot run FILE [--action image|pages|animation|layout] [-o PATH]

Choose --action or set output.action in the recipe. Use -o PATH or --output PATH
to override that action's destination relative to the working directory.
A declared encoder or recognized recipe suffix takes precedence over the
override suffix. Publication appends the device suffix if none matches.

  image      One figure or composition (.zip selects a PGF bundle).
  pages      A pages document: .pdf, .ps, .tif/.tiff, .avif, .tex or .zip.
  animation  A frames document with durations such as \"0.2s\" or \"1/30s\":
             .apng/.png, .gif, .webp, .avif/.avifs, .mp4, .webm, .mkv,
             .mov, .html/.htm or .zip. Options: output.animation_options.
             For video, set fps = 20 or fps = \"30000/1001\" to resample.
  layout     Native layout as indented JSON, sent to stdout without a path.
             For a collection, set output.layout_target in TOML to select
             an editable item by name or zero-based index, e.g. {frame = 0}
             or {page = 0}.
";

const CHECK_HELP: &str = "\
Usage: lichtung-plot check FILE

Check the declaration and required inputs without publishing a file.
For headerless CSV/TSV, set has_header = false and select columns in schema
and null_values records with source = { index = 0 } (first) or { index = -1 }
(last). These positions refer to the original file before key_map.
Drawn selectors and text outlines may require rendering source figures.
A successful check does not guarantee layout or encoding will succeed.
";

pub(super) fn read(path: &Path) -> Result<Recipe> {
    context(Recipe::read(path), format!("reading {}", path.display()))
}

pub(super) fn run(args: &mut Arguments, stdout: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return Ok(stdout.write_all(RUN_HELP.as_bytes())?);
    }
    let path = args.path("run FILE")?;
    let mut action = None;
    let mut output = None;
    while let Some(option) = args.next_word()? {
        match option.as_str() {
            "--action" => once(&mut action, args.value::<RunAction>(&option)?, &option)?,
            "-o" | "--output" => once(&mut output, args.path(&option)?, &option)?,
            _ => return Err(usage(format!("unknown run option {option:?}"))),
        }
    }
    let mut options = RunOptions::default().layout_writer(stdout);
    if let Some(action) = action {
        options = options.action(action);
    }
    if let Some(path) = output {
        options = options.output(path);
    }
    let recipe = read(&path)?;
    context(
        recipe.run_with(options),
        format!("executing {}", path.display()),
    )?;
    Ok(())
}

pub(super) fn check(args: &mut Arguments, stdout: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return Ok(stdout.write_all(CHECK_HELP.as_bytes())?);
    }
    let path = args.path("check FILE")?;
    args.finish()?;
    let recipe = read(&path)?;
    context(recipe.check(), format!("checking {}", path.display()))
}

fn template_help(stdout: &mut dyn Write) -> Result<()> {
    writeln!(stdout,"Usage: lichtung-plot template TASK [--input-mode MODE] [-o FILE]\n\nGenerate commented TOML for the native Recipe grammar ({RECIPE_VERSION}).\nSchema: specs/recipe-{RECIPE_VERSION}.schema.json\n\nTasks and input modes:")?;
    for task in Recipe::template_tasks() {
        let modes = Recipe::template_modes(&task)?;
        if modes.is_empty() {
            writeln!(stdout, "  {task}")?;
        } else {
            writeln!(stdout, "  {task}: {}", modes.join(", "))?;
        }
    }
    Ok(())
}

fn write_template(path: &Path, text: &str) -> std::io::Result<()> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    staged.write_all(text.as_bytes())?;
    staged.as_file_mut().flush()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(super) fn template(args: &mut Arguments, stdout: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return template_help(stdout);
    }
    let task = args.text("template TASK")?;
    let mut mode = None;
    let mut output: Option<PathBuf> = None;
    while let Some(option) = args.next_word()? {
        match option.as_str() {
            "--input-mode" => once(&mut mode, args.text(&option)?, &option)?,
            "-o" | "--output" => once(&mut output, args.path(&option)?, &option)?,
            _ => return Err(usage(format!("unknown template option {option:?}"))),
        }
    }
    let text = if let Some(mode) = mode {
        Recipe::template_for(&task, &mode)?
    } else {
        Recipe::template(&task)?
    };
    if let Some(path) = output {
        context(
            write_template(&path, &text),
            format!("writing {}", path.display()),
        )?;
    } else {
        stdout.write_all(text.as_bytes())?;
    }
    Ok(())
}
