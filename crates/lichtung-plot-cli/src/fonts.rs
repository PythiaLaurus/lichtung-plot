//! Discovery and support reporting use the public native font queries.

use std::io::Write;

use lichtung_plot::text::{self as core, FontFamily, FontFamilyReport, FontScope};
use serde_json::{json, Value};

use super::{
    args::{flag, Arguments},
    usage, Result,
};

const HELP: &str = "\
Usage: lichtung-plot fonts list [--json]
       lichtung-plot fonts check FAMILY... [--json]
       lichtung-plot fonts check --all [--json]

List selectable literal family names, or check actual variants using the native
font discovery and admission policy. A valid support report exits successfully
even when no compatible face was discovered.
";

fn json_output(output: &mut dyn Write, value: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer_pretty(&mut *output, value)?;
    output.write_all(b"\n")?;
    Ok(())
}

fn list(args: &mut Arguments, output: &mut dyn Write) -> Result<()> {
    let mut json = false;
    while let Some(option) = args.next_word()? {
        match option.as_str() {
            "--json" => flag(&mut json, &option)?,
            _ => return Err(usage(format!("unknown fonts list option {option:?}"))),
        }
    }
    let families = core::font_families()?;
    if json {
        json_output(output, &families)?;
    } else {
        for family in families {
            writeln!(output, "{family}")?;
        }
    }
    Ok(())
}

fn report_json(report: &FontFamilyReport) -> Value {
    let variants = report
        .variants
        .iter()
        .map(|variant| {
            json!({
                "style":variant.style.as_str(),
                "weight":variant.weight,
                "width":variant.width,
                "name":variant.name,
                "supported":variant.supported,
                "reason":variant.reason,
            })
        })
        .collect::<Vec<_>>();
    let issues = report
        .source_issues
        .iter()
        .map(|issue| {
            json!({
                "path":issue.path.to_string_lossy(),
                "face_index":issue.face_index,
                "reason":issue.reason,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "requested":report.requested,
        "family":report.family,
        "discovery":report.discovery.as_str(),
        "support":report.support.as_str(),
        "variants":variants,
        "source_issues":issues,
        "reason":report.reason,
    })
}

fn text_report(output: &mut dyn Write, report: &FontFamilyReport) -> Result<()> {
    write!(
        output,
        "{}: {}, {}",
        report.requested,
        report.discovery.as_str(),
        report.support.as_str()
    )?;
    if let Some(family) = &report.family {
        write!(output, " ({family})")?;
    }
    writeln!(output)?;
    if let Some(reason) = &report.reason {
        writeln!(output, "  {reason}")?;
    }
    for variant in &report.variants {
        write!(
            output,
            "  {} weight {} width {}",
            variant.style.as_str(),
            variant.weight,
            variant.width
        )?;
        if let Some(name) = &variant.name {
            write!(output, " ({name})")?;
        }
        write!(
            output,
            ": {}",
            if variant.supported {
                "supported"
            } else {
                "unavailable"
            }
        )?;
        if let Some(reason) = &variant.reason {
            write!(output, " — {reason}")?;
        }
        writeln!(output)?;
    }
    for issue in &report.source_issues {
        write!(output, "  source {}", issue.path.display())?;
        if let Some(index) = issue.face_index {
            write!(output, " (face {index})")?;
        }
        writeln!(output, ": {}", issue.reason)?;
    }
    Ok(())
}

fn check(args: &mut Arguments, output: &mut dyn Write) -> Result<()> {
    let mut all = false;
    let mut json = false;
    let mut selected = Vec::new();
    while let Some(value) = args.next_word()? {
        match value.as_str() {
            "--all" => flag(&mut all, &value)?,
            "--json" => flag(&mut json, &value)?,
            "--" => {
                while let Some(name) = args.literal_word()? {
                    selected.push(FontFamily::parse_selection(&name)?);
                }
            }
            value if value.starts_with('-') => {
                return Err(usage(format!("unknown fonts check option {value:?}")))
            }
            name => selected.push(FontFamily::parse_selection(name)?),
        }
    }
    let scope = match (all, selected.is_empty()) {
        (true, true) => FontScope::All,
        (false, false) => FontScope::Selected(selected),
        _ => {
            return Err(usage(
                "fonts check requires FAMILY... or --all, exclusively",
            ))
        }
    };
    let reports = core::check_fonts(scope)?;
    if json {
        json_output(output, &reports.iter().map(report_json).collect::<Vec<_>>())?;
    } else {
        for report in &reports {
            text_report(output, report)?;
        }
    }
    Ok(())
}

pub(super) fn command(args: &mut Arguments, output: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return Ok(output.write_all(HELP.as_bytes())?);
    }
    let command = args.text("fonts")?;
    if args.help()? {
        return Ok(output.write_all(HELP.as_bytes())?);
    }
    match command.as_str() {
        "list" => list(args, output),
        "check" => check(args, output),
        _ => Err(usage(format!(
            "unknown fonts command {command:?}; use fonts --help"
        ))),
    }
}
