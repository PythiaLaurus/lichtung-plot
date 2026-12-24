//! Print a recipe's final-size measurements without executing its output declaration.

use super::{
    args::{flag, once, Arguments},
    context, recipes, usage, Result,
};
use lichtung_plot::{
    elements::LayerSlot,
    operation::OperationOptions,
    output::{
        PublicationCheck, PublicationFinding, PublicationReport, PublicationSite, PublicationSpec,
    },
    recipe::{Bindings, PublicationOccurrence},
    style::OpaqueColor,
};
use serde_json::{json, Value};
use std::{io::Write, path::PathBuf};

const HELP: &str = "\
Inspect a recipe's rendered figures at final size and print a publication report without writing images.

Usage: lichtung-plot publication-report RECIPE (--preset PRESET --columns N | --width-mm MM)
       [--dpi DPI | --raster-width-px PX | --no-sampling] [--transparent] [--matte '#RRGGBB'] [--json]

RECIPE is a TOML path. Check the complete figure, composition, pages or frames
in order. The command leaves [output] unused. Use check for input validation
and run to execute an action.

  --preset nature|science|chi  Use with --columns (1 or 2; Science also 3).
  --width-mm MM                Custom final width without publisher rules.
  --dpi DPI                    Sample at final size. Defaults: Nature main
                               figures and CHI 450, Science and custom 300.
                               CHI's 450 is a library choice.
  --raster-width-px PX         Sample the whole page at a fixed device width.
  --no-sampling                Skip pixels; retain geometry, static visibility and embedded PPI.
  --transparent                Remove native paper before sampling.
  --matte '#RRGGBB'            Place a solid color behind the page.
  --json                       Print machine-readable measurements and findings.

Sampling never raises the effective PPI of embedded bitmaps. Whole-page
contrast is an upper bound. Local findings describe sampled sites or static visibility.
Exit 0 means the report was generated, even if it includes warnings.

Examples (from the response example directory):
  lichtung-plot publication-report response.toml --preset nature --columns 1
  lichtung-plot publication-report response.toml --preset nature --columns 1 --dpi 300
  lichtung-plot publication-report response.toml --width-mm 89 --no-sampling
  lichtung-plot publication-report response.toml --width-mm 89 --raster-width-px 750
  lichtung-plot publication-report response.toml --width-mm 89 --json > report.json
";

fn parse(args: &mut Arguments) -> Result<(PathBuf, PublicationSpec, bool)> {
    let path = args.path("publication-report RECIPE")?;
    if path.extension().is_some_and(|ext| {
        ["pdf", "png", "svg", "svgz"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
    }) {
        return Err(usage("publication-report requires a TOML recipe"));
    }
    let (mut preset, mut columns, mut width) = (None, None, None);
    let (mut dpi, mut pixels, mut disabled) = (None, None, false);
    let (mut transparent, mut matte, mut json) = (false, None, false);
    while let Some(option) = args.next_word()? {
        match option.as_str() {
            "--preset" => once(&mut preset, args.text(&option)?, &option)?,
            "--columns" => once(&mut columns, args.value(&option)?, &option)?,
            "--width-mm" => once(&mut width, args.value(&option)?, &option)?,
            "--dpi" => once(&mut dpi, args.value(&option)?, &option)?,
            "--raster-width-px" => once(&mut pixels, args.value(&option)?, &option)?,
            "--no-sampling" => flag(&mut disabled, &option)?,
            "--transparent" => flag(&mut transparent, &option)?,
            "--matte" => once(&mut matte, OpaqueColor::hex(&args.text(&option)?)?, &option)?,
            "--json" => flag(&mut json, &option)?,
            _ => {
                return Err(usage(format!(
                    "unknown publication-report option {option:?}"
                )))
            }
        }
    }
    let spec = match (preset.as_deref(), columns, width) {
        (Some("nature"), Some(n), None) => PublicationSpec::nature(n)?,
        (Some("science"), Some(n), None) => PublicationSpec::science(n)?,
        (Some("chi"), Some(n), None) => PublicationSpec::chi(n)?,
        (None, None, Some(mm)) => PublicationSpec::custom(mm)?,
        _ => {
            return Err(usage(
                "choose --preset nature|science|chi with --columns N, or --width-mm MM",
            ))
        }
    };
    let spec = match (dpi, pixels, disabled) {
        (None, None, false) => spec,
        (Some(d), None, false) => spec.dpi(d)?,
        (None, Some(px), false) => spec.raster_width_px(px)?,
        (None, None, true) => spec.without_sampling(),
        _ => {
            return Err(usage(
                "--dpi, --raster-width-px and --no-sampling are mutually exclusive",
            ))
        }
    };
    Ok((path, spec.transparent(transparent).matte(matte), json))
}

pub(super) fn command(args: &mut Arguments, stdout: &mut dyn Write) -> Result<()> {
    if args.help()? {
        return Ok(stdout.write_all(HELP.as_bytes())?);
    }
    let (path, spec, json) = parse(args).map_err(|error| {
        usage(format!(
            "{error}\nExample: lichtung-plot publication-report response.toml --preset nature --columns 1"
        ))
    })?;
    let recipe = recipes::read(&path)?;
    let reports = context(
        recipe.publication_reports(spec, &Bindings::new(), &OperationOptions::default()),
        format!("inspecting {}", path.display()),
    )?;
    if json {
        if let [(PublicationOccurrence::Image, report)] = reports.as_slice() {
            serde_json::to_writer_pretty(&mut *stdout, &record(report))?;
        } else {
            // Report generation is complete. Serialize one member at a time
            // to avoid keeping a second copy of the collection in JSON form.
            stdout.write_all(b"{\n  \"reports\": [\n")?;
            for (index, (item, report)) in reports.iter().enumerate() {
                if index != 0 {
                    stdout.write_all(b",\n")?;
                }
                let mut value = record(report);
                value["occurrence"] = occurrence(item);
                serde_json::to_writer(&mut *stdout, &value)?;
            }
            stdout.write_all(b"\n  ]\n}")?;
        }
        writeln!(stdout)?;
    } else {
        for (item, report) in &reports {
            summary(stdout, item, report)?;
        }
    }
    Ok(())
}

fn occurrence(item: &PublicationOccurrence) -> Value {
    match item {
        PublicationOccurrence::Page { index, name } => {
            json!({"kind": "page", "index": index, "name": name})
        }
        PublicationOccurrence::Frame {
            index,
            name,
            duration,
        } => json!({
            "kind": "frame",
            "index": index,
            "name": name,
            "duration": format!("{duration}s")
        }),
        _ => unreachable!("collection member"),
    }
}

fn matte(spec: PublicationSpec) -> Option<String> {
    spec.get_matte()
        .map(|c| format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue()))
}

const LOCAL_CHECKS: [PublicationCheck; 3] = [
    PublicationCheck::TextContrast,
    PublicationCheck::MarkContrast,
    PublicationCheck::MarkVisibility,
];

fn local_coverage(report: &PublicationReport, check: PublicationCheck) -> Value {
    let c = report
        .local_coverage(check)
        .expect("local appearance check");
    json!({
        "measured": c.measured, "partial": c.partial, "unknown": c.unknown,
        "disabled": c.disabled, "invisible": c.invisible, "attempted_sites": c.attempted_sites,
        "measured_sites": c.measured_sites, "weak_sites": c.weak_sites
    })
}

fn site_record(site: &PublicationSite) -> Value {
    let layer = match site.layer {
        Some(LayerSlot::Primary) => json!("primary"),
        Some(LayerSlot::Added(index)) => json!(index),
        _ => Value::Null,
    };
    json!({
        "item": site.item, "position_css_px": site.position_css_px,
        "owner": site.owner, "panel": site.panel.as_ref().map(|panel| format!("{panel:?}")),
        "role": site.role.map(lichtung_plot::output::AccessibilityRole::as_str),
        "layer": layer, "placement": site.placement
    })
}

fn finding_record(f: &PublicationFinding) -> Value {
    let mut value = json!({
        "severity": f.severity().as_str(),
        "check": f.check().as_str(),
        "measured": f.measured(),
        "unit": f.unit(),
        "message": f.message()
    });
    if let Some(site) = f.site() {
        value["scope"] = json!("local");
        value["site"] = site_record(site);
        value["reason"] = json!(f.reason());
        value["affected"] = json!(f.affected());
        value["checked"] = json!(f.checked());
    } else if matches!(
        f.check(),
        PublicationCheck::ColorScale
            | PublicationCheck::ColorSeparation
            | PublicationCheck::GuideMatch
    ) {
        value["scope"] = json!("static");
        value["reason"] = json!(f.reason());
        value["affected"] = json!(f.affected());
        value["checked"] = json!(f.checked());
        if let Some(scope) = f.scale_scope() {
            let layer = match scope.layer {
                Some(LayerSlot::Primary) => json!("primary"),
                Some(LayerSlot::Added(index)) => json!(index),
                _ => Value::Null,
            };
            value["scale_scope"] = json!({
                "owner": scope.owner, "panel": format!("{:?}", scope.panel),
                "channel": scope.channel.as_str(), "layer": layer,
                "placement": scope.placement
            });
        }
    } else if f.check() == PublicationCheck::MarkContrast {
        value["scope"] = json!("whole_page");
    }
    value
}

fn record(report: &PublicationReport) -> Value {
    let spec = report.spec();
    let findings: Vec<_> = report.findings().iter().map(finding_record).collect();
    let sampled = report.sample_width_px().is_some();
    let bound = match report.non_opaque_pixel_count() {
        None => "not_sampled",
        Some(0) => "whole_page_upper_bound",
        Some(_) => "unknown_background",
    };
    json!({
        "spec": {
            "preset": spec.preset().as_str(), "columns": spec.columns(),
            "width_mm": spec.width_mm(), "width_in": spec.width_in(), "max_height_mm": spec.max_height_mm(),
            "dpi": spec.get_dpi(), "raster_width_px": spec.get_raster_width_px(),
            "transparent": spec.get_transparent(), "matte": matte(spec)
        },
        "coverage": {
            "whole_page_sampling": if sampled { "performed" } else { "disabled" },
            "max_pixel_contrast": bound,
            "local_checks": {
                "text_contrast": local_coverage(report, PublicationCheck::TextContrast),
                "mark_contrast": local_coverage(report, PublicationCheck::MarkContrast),
                "mark_visibility": local_coverage(report, PublicationCheck::MarkVisibility),
                "source_values": "not_performed",
                "color_separation": local_coverage(report, PublicationCheck::ColorSeparation),
                "guide_match": local_coverage(report, PublicationCheck::GuideMatch),
                "color_scale": local_coverage(report, PublicationCheck::ColorScale)
            }
        },
        "findings": findings,
        "sample_width_px": report.sample_width_px(),
        "sample_height_px": report.sample_height_px(),
        "non_opaque_pixel_count": report.non_opaque_pixel_count(),
        "max_pixel_contrast": report.max_pixel_contrast(),
        "source_width_mm": report.source_width_mm(),
        "source_height_mm": report.source_height_mm(),
        "final_height_mm": report.final_height_mm(),
        "scale": report.scale(),
        "min_text_pt": report.min_text_pt(),
        "max_text_pt": report.max_text_pt(),
        "text_run_count": report.text_run_count(),
        "ordinary_text_min_pt": report.ordinary_text_min_pt(),
        "ordinary_text_max_pt": report.ordinary_text_max_pt(),
        "panel_tag_min_pt": report.panel_tag_min_pt(),
        "panel_tag_max_pt": report.panel_tag_max_pt(),
        "panel_tag_count": report.panel_tag_count(),
        "math_run_count": report.math_run_count(),
        "min_stroke_pt": report.min_stroke_pt(),
        "max_stroke_pt": report.max_stroke_pt(),
        "stroke_count": report.stroke_count(),
        "min_raster_dpi": report.min_raster_dpi(),
        "max_raster_dpi": report.max_raster_dpi(),
        "raster_image_count": report.raster_image_count(),
        "external_svg_count": report.external_svg_count(),
        "min_marker_pt": report.min_marker_pt(),
        "max_marker_pt": report.max_marker_pt(),
        "marker_count": report.marker_count(),
        "font_count": report.font_count(),
        "embeddable_font_count": report.embeddable_font_count(),
        "subsettable_font_count": report.subsettable_font_count(),
        "has_warnings": report.has_warnings(),
        "has_limitations": report.has_limitations()
    })
}

fn summary(
    stdout: &mut dyn Write,
    item: &PublicationOccurrence,
    r: &PublicationReport,
) -> Result<()> {
    let spec = r.spec();
    match item {
        PublicationOccurrence::Page { index, name } => {
            heading(stdout, "Page", *index, name.as_deref())?;
        }
        PublicationOccurrence::Frame {
            index,
            name,
            duration,
        } => {
            heading(stdout, "Frame", *index, name.as_deref())?;
            write!(stdout, "{duration}s; ")?;
        }
        _ => {}
    }
    write!(stdout, "{}", spec.preset().as_str())?;
    if let Some(n) = spec.columns() {
        write!(stdout, " (columns: {n})")?;
    }
    writeln!(
        stdout,
        " — final size {} × {:.3} mm (scale {:.4})",
        spec.width_mm(),
        r.final_height_mm(),
        r.scale()
    )?;
    if let (Some(w), Some(h)) = (r.sample_width_px(), r.sample_height_px()) {
        write!(stdout, "Whole-page sampling: ")?;
        if let Some(dpi) = spec.get_dpi() {
            write!(stdout, "{dpi} DPI")?;
        } else if let Some(px) = spec.get_raster_width_px() {
            write!(stdout, "fixed width {px} px")?;
        }
        writeln!(
            stdout,
            ", {w} × {h} px; transparent: {}; matte: {}",
            spec.get_transparent(),
            matte(spec).as_deref().unwrap_or("none")
        )?;
        match r.max_pixel_contrast() {
            Some(ratio) => writeln!(stdout, "Whole-page pixel contrast upper bound: {ratio}:1")?,
            None => writeln!(
                stdout,
                "Whole-page pixel contrast upper bound: unknown background ({} non-opaque pixels)",
                r.non_opaque_pixel_count().unwrap_or_default()
            )?,
        }
    } else {
        writeln!(
            stdout,
            "Whole-page sampling: disabled; pixel contrast upper bound not measured."
        )?;
    }
    match r.min_raster_dpi() {
        Some(ppi) => {
            // Hide placement roundoff at integral PPI in human-readable
            // summaries, within the same tolerance as the raster guidance.
            let nearest = ppi.round();
            let value = if (ppi - nearest).abs() <= 8. * f64::EPSILON * nearest {
                nearest
            } else {
                ppi
            };
            writeln!(
                stdout,
                "Minimum effective embedded bitmap resolution: {value} PPI"
            )?;
        }
        None => writeln!(
            stdout,
            "Minimum effective embedded bitmap resolution: unavailable"
        )?,
    }
    for check in LOCAL_CHECKS {
        let counts = r.local_coverage(check).expect("local appearance check");
        writeln!(stdout,
            "Local {}: {} measured ({} partial), {} unknown, {} not sampled, {} statically invisible; {}/{} attributable sites, {} weak.",
            check.as_str(), counts.measured, counts.partial, counts.unknown, counts.disabled,
            counts.invisible, counts.measured_sites, counts.attempted_sites, counts.weak_sites
        )?;
    }
    for check in [
        PublicationCheck::ColorScale,
        PublicationCheck::ColorSeparation,
        PublicationCheck::GuideMatch,
    ] {
        let counts = r.local_coverage(check).expect("static color check");
        writeln!(
            stdout,
            "Static {}: {} measured ({} partial), {} unknown.",
            check.as_str(),
            counts.measured,
            counts.partial,
            counts.unknown
        )?;
    }
    writeln!(stdout, "Local checks not performed: source values.")?;
    writeln!(stdout, "Findings: {}", r.findings().len())?;
    for finding in r.findings() {
        write_finding(stdout, finding)?;
    }
    Ok(())
}

fn write_finding(stdout: &mut dyn Write, finding: &PublicationFinding) -> Result<()> {
    write!(
        stdout,
        "  {} [{}]",
        finding.severity().as_str(),
        finding.check().as_str()
    )?;
    if let Some(site) = finding.site() {
        write!(
            stdout,
            " (local item {} at {:.2}, {:.2} CSS px",
            site.item, site.position_css_px.0, site.position_css_px.1
        )?;
        if let Some(panel) = &site.panel {
            write!(stdout, ", {panel:?}")?;
        }
        if let Some(role) = site.role {
            write!(stdout, ", {}", role.as_str())?;
        }
        if let Some(owner) = site.owner {
            write!(stdout, ", owner {owner}")?;
        }
        if let Some(layer) = site.layer {
            write!(stdout, ", layer {layer:?}")?;
        }
        if let Some(placement) = site.placement {
            write!(stdout, ", placement {placement}")?;
        }
        if let Some(reason) = finding.reason() {
            write!(stdout, "; {reason}")?;
        }
        if let Some((affected, checked)) = finding.affected().zip(finding.checked()) {
            write!(stdout, ", {affected}/{checked} affected")?;
        }
        write!(stdout, ")")?;
    } else if let Some(scope) = finding.scale_scope() {
        write!(
            stdout,
            " ({:?}, layer {:?}, {}",
            scope.panel,
            scope.layer,
            scope.channel.as_str()
        )?;
        if let Some(placement) = scope.placement {
            write!(stdout, ", placement {placement}")?;
        }
        if let Some(reason) = finding.reason() {
            write!(stdout, "; {reason}")?;
        }
        if let Some((affected, checked)) = finding.affected().zip(finding.checked()) {
            write!(stdout, ", {affected}/{checked} affected")?;
        }
        write!(stdout, ")")?;
    } else if finding.check() == PublicationCheck::MarkContrast {
        write!(stdout, " (whole page)")?;
    }
    // The raster message already includes the effective PPI.
    if let Some(value) = finding
        .measured()
        .filter(|_| finding.check() != PublicationCheck::RasterResolution)
    {
        write!(stdout, " {value:.4} {}", finding.unit().unwrap_or(""))?;
    }
    writeln!(stdout, ": {}", finding.message())?;
    Ok(())
}

fn heading(stdout: &mut dyn Write, kind: &str, index: usize, name: Option<&str>) -> Result<()> {
    write!(stdout, "{kind} {}", index + 1)?;
    if let Some(name) = name {
        write!(stdout, " {name:?}")?;
    }
    write!(stdout, ": ")?;
    Ok(())
}
