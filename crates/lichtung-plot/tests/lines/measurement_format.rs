use super::*;
use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef, TickGeneration, TickSpace},
    elements::ViewTarget,
    formatting::{
        NumericExplanation, NumericOperand, NumericPrefixes, NumericPromotion, NumericPurpose,
        NumericSelection, NumericUnit, NumericUnitPlacement,
    },
    layout::{FacetSpec, PanelPath},
    output::Format,
    text::{TextLayout, TextVisibility},
    units::{LogKind, Quantity, Unit, UnitTarget},
    NumericFormat, Result, Text,
};

fn line(range: [f64; 2]) -> Plot<lichtung_plot::kind::Line> {
    Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("amount", range),
    )
    .y_limits(range[0], range[1])
    .y_tick_generation(TickGeneration::exact_count(3, TickSpace::Data))
}

fn has_text(doc: &str, text: &str) -> bool {
    doc.contains(&format!(">{text}</text>"))
}

fn has_prose_text(doc: &str, alt: &str, fragments: &[&str]) -> bool {
    let parsed = roxmltree::Document::parse(doc).unwrap();
    let has_forbidden_superscript = parsed
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .any(|s| s.chars().any(|c| ('\u{2070}'..='\u{207B}').contains(&c)));
    if has_forbidden_superscript {
        return false;
    }
    parsed.descendants().any(|n| {
        n.attribute("aria-label") == Some(alt)
            && n.descendants()
                .filter(|child| child.has_tag_name("text"))
                .filter_map(|child| child.text())
                .eq(fragments.iter().copied())
    })
}

#[test]
fn percent_rate_and_percent_coordinates_have_distinct_geometry() -> Result<()> {
    let rate = NumericFormat::from_specifier(".1%")?;
    let bare = line([0., 0.25]).y_tick_format(rate.clone());
    let fraction = render_svg(bare, "fraction-rate")?;
    assert!(has_text(&fraction, "12.5%") && has_text(&fraction, "Amount"));

    let percent = line([0., 0.25]).y_unit("1")?.y_target_unit("percent")?;
    let frame = percent.render_for_picking()?;
    let svg = String::from_utf8(
        frame
            .output()
            .encode(Format::svg().preserve_text(true))?
            .to_vec(),
    )
    .unwrap();
    assert!(has_text(&svg, "Amount (%)") && has_text(&svg, "12.5"));
    assert!(!has_text(&svg, "1250.0%"));
    let project = |y: f64| -> Result<f64> { Ok(frame.project((0.5, y))?.unwrap().1) };
    assert!((project(12.5)? - f64::midpoint(project(0.)?, project(25.)?)).abs() < 1e-9);

    // An explicit rate still acts on the effective operand.
    let authored = render_svg(percent.y_tick_format(rate), "explicit-rate")?;
    assert!(has_text(&authored, "1250.0%"));
    let automatic = line([0., 25.])
        .y_unit("%")?
        .y_target_unit(UnitTarget::automatic())?;
    let svg = render_svg(automatic, "percent-auto")?;
    assert!(has_text(&svg, "Amount (%)") && has_text(&svg, "12.5"));
    Ok(())
}

#[test]
fn numeric_prefixes_never_change_a_scientific_power_or_compound() -> Result<()> {
    let si = NumericFormat::from_specifier(".2s")?;
    let compact =
        NumericFormat::from_specifier(".1f")?.prefixes(NumericPrefixes::decimal_compact(
            NumericSelection::WholeSet,
            NumericPromotion::KeepThreshold,
        )?)?;
    for (source, title, fragments) in [
        ("m^2", "Amount (m²)", Some(&["Amount (m", "2", ")"][..])),
        (
            "m/s",
            "Amount (m·s⁻¹)",
            Some(&["Amount (m·s", "−1", ")"][..]),
        ),
        ("cm", "Amount (cm)", None),
    ] {
        for (format, label) in [(&si, "1.0k"), (&compact, "1.0K")] {
            let plot = line([0., 2000.])
                .y_unit(source)?
                .y_tick_format(format.clone());
            let svg = render_svg(plot, "numeric-prefix")?;
            let title_present = match fragments {
                Some(parts) => has_prose_text(&svg, title, parts),
                None => has_text(&svg, title),
            };
            assert!(title_present && has_text(&svg, label), "{title} {label}");
        }
    }
    for (max, title, fragments, label) in [
        (2000., "Amount (m²)", &["Amount (m", "2", ")"][..], "1.0k"),
        (2e6, "Amount (km²)", &["Amount (km", "2", ")"][..], "1.0"),
    ] {
        let plot = line([0., max])
            .y_unit("m²")?
            .y_target_unit(UnitTarget::automatic())?
            .y_tick_format(si.clone());
        let svg = render_svg(plot, "area-auto")?;
        assert!(has_prose_text(&svg, title, fragments) && has_text(&svg, label));
    }
    Ok(())
}

#[test]
fn effective_tick_units_replace_only_automatic_unit_text() -> Result<()> {
    use NumericUnitPlacement::{PerLabel, Shared};
    let base = line([0., 2000.]).y_unit("m^2")?;
    let literal = |text, placement| {
        NumericFormat::from_specifier(".1f")?.unit(Some(NumericUnit::new(text, placement)))
    };
    for (placement, label) in [(PerLabel, "1000.0 plot units"), (Shared, "plot units")] {
        let plot = base
            .clone()
            .y_tick_format(literal("plot units", placement)?);
        let svg = render_svg(plot, "authored-unit")?;
        assert!(has_text(&svg, "Amount") && has_text(&svg, label));
        assert!(!svg.contains("m²"));
    }
    let factor = literal("", Shared)?.prefixes(NumericPrefixes::si(
        NumericSelection::WholeSet,
        NumericPromotion::KeepThreshold,
    )?)?;
    let svg = render_svg(base.clone().y_tick_format(factor), "factor-only")?;
    assert!(
        has_prose_text(&svg, "Amount (m²)", &["Amount (m", "2", ")"])
            && has_prose_text(&svg, "×10³", &["×10", "3"])
    );
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    let formatted = base.clone().y_tick_format(literal("m²", PerLabel)?);
    for plot in [
        formatted
            .clone()
            .y_ticks(vec![(1000., Text::from("middle"))]),
        formatted.y_tick_text_layout(hidden.clone()),
        base.clone().y_tick_format(
            literal("m²", Shared)?.explanation(NumericExplanation::automatic().layout(hidden)),
        ),
    ] {
        assert!(has_prose_text(
            &render_svg(plot, "unused-unit")?,
            "Amount (m²)",
            &["Amount (m", "2", ")"]
        ));
    }
    let svg = render_svg(
        base.y_label("Area as supplied")
            .y_tick_format(literal("m²", Shared)?),
        "explicit-title",
    )?;
    assert!(has_text(&svg, "Area as supplied") && has_text(&svg, "m²"));
    Ok(())
}

#[test]
fn shared_title_accounts_for_visible_local_tick_formats() -> Result<()> {
    let facet = Plot::line(
        NumericValues::new("x", [0., 1., 0., 1.]),
        NumericValues::new("amount", [1., 2., 1., 2.]),
    )
    .y_unit("m")?
    .facet(FacetSpec::column(CategoryValues::new(
        "group",
        ["a", "a", "b", "b"],
    )?));
    let local = AxisOptions::new().format(Some(NumericFormat::default().unit(Some(
        NumericUnit::new("metres", NumericUnitPlacement::PerLabel),
    ))?));
    let first = facet.axis_in(
        ViewTarget::panel(PanelPath::root().facet("a")),
        AxisRef::Y,
        local.clone(),
    )?;
    let both = first.clone().axis_in(
        ViewTarget::panel(PanelPath::root().facet("b")),
        AxisRef::Y,
        local,
    )?;
    let mixed = render_svg(first, "mixed-units")?;
    assert!(mixed.contains("metres") && has_text(&mixed, "Amount (m)"));
    let uniform = render_svg(both, "facet-units")?;
    assert!(uniform.contains("metres") && has_text(&uniform, "Amount"));
    Ok(())
}

#[test]
fn frozen_output_reuses_the_callback_on_effective_operands() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let format = NumericFormat::from_specifier(".1f")?.set_function(move |ctx| {
        if ctx.purpose() == NumericPurpose::ActualSet {
            seen.fetch_add(1, Ordering::SeqCst);
            assert!(matches!(
                ctx.values()[1].operand(),
                NumericOperand::Binary64(12.5)
            ));
        }
        ctx.format_builtin()
    });
    let out = line([0., 0.25])
        .y_unit("1")?
        .y_target_unit("%")?
        .y_tick_format(format)
        .render()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let format = Format::svg().preserve_text(true);
    assert_eq!(out.encode(format.clone())?, out.encode(format)?);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn inferred_level_title_keeps_the_pressure_reference() -> Result<()> {
    let level = Unit::log_level("SPL", Quantity::new(5., "µPa")?, LogKind::RmsSoundPressure)?;
    let svg = render_svg(line([0., 20.]).y_unit(level)?, "level-reference")?;
    assert!(has_text(&svg, "Amount (dB re 5 µPa)"));
    Ok(())
}
