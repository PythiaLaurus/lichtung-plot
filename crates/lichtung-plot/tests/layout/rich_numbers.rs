//! Numeric sets keep literal labels and one independently authored block.
use lichtung_plot::{
    coordinates::{
        AxisRef, AxisSide, AxisTick, FloatingAxis, SecondaryAxis, TickGeneration, TickSpace,
    },
    formatting::{NumericExplanation, NumericLabels, NumericPurpose, NumericRole},
    guides::{CanvasLegendPolicy, LegendPolicy, LegendPosition},
    kind,
    output::Format,
    plots::CoefficientInput,
    scales::{AlphaEncoding, AlphaValues},
    text::{FontFamily, FontStack, TextBounds, TextFit, TextLayout, TextVisibility},
    Canvas, CategoryValues, Color, NumericFormat, NumericValues, Output, Plot, Result, Text,
    TextRun, TextRunStyle, Theme,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn plot() -> Plot<kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [1., 2., 3., 4.]),
        NumericValues::new("y", [2., 1., 4., 3.]),
    )
}

fn ratio(alt: &str) -> Text {
    Text::math(r"\frac{1}{2}").alt_text(alt)
}

fn format(text: Text) -> NumericFormat {
    NumericFormat::default().explanation(NumericExplanation::text(text))
}

fn callback(alt: &'static str) -> NumericFormat {
    NumericFormat::default()
        .set_function(move |ctx| Ok(ctx.format_builtin()?.explanation(ratio(alt))))
}

fn selectable(out: &Output) -> Result<String> {
    Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

fn check_ratio(svg: &str, alt: &str) {
    let doc = roxmltree::Document::parse(svg).unwrap();
    let mut groups = doc
        .descendants()
        .filter(|n| n.attribute("aria-label") == Some(alt));
    let group = groups.next().unwrap_or_else(|| panic!("missing {alt}"));
    assert!(groups.next().is_none(), "duplicated {alt}");
    let visible: String = group
        .descendants()
        .filter(|n| n.has_tag_name("text"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(visible, "12", "{alt}");
    assert!(group.descendants().any(|n| n.has_tag_name("rect")));
}

fn missing() -> Result<Text> {
    Ok(Text::runs(vec![TextRun::from("unused").style(
        TextRunStyle::default().family(FontStack::new([FontFamily::named(
            "Missing explanation family",
        )?])?),
    )]))
}

#[test]
fn reached_sets_replace_before_admission_and_replay_the_fitted_tree() -> Result<()> {
    let actual = Arc::new(AtomicUsize::new(0));
    let calls = actual.clone();
    let style = Theme::publication()
        .typography()
        .get_axes()
        .get_tick_label()
        .clone()
        .font_size(28.)?
        .color(Color::rgb(17, 51, 85))?;
    let policy = format(
        missing()?.style(style).layout(
            TextLayout::default()
                .bounds(TextBounds::new(Some(42.), None, None)?)
                .fit(TextFit::shrink_to(3.)?),
        ),
    )
    .set_function(move |ctx| {
        assert_eq!(ctx.role(), NumericRole::XAxis);
        let alt = if ctx.purpose() == NumericPurpose::ActualSet {
            calls.fetch_add(1, Ordering::SeqCst);
            "selected"
        } else {
            "probe"
        };
        let labels = (0..ctx.values().len())
            .map(|i| format!("$a_{i}$"))
            .collect();
        Ok(NumericLabels::new(labels).explanation(
            Text::runs(vec!["MMMMMM".into(), TextRun::Math("x_2".into())]).alt_text(alt),
        ))
    });
    let figure = plot()
        .x_limits(0., 5.)
        .x_tick_generation(TickGeneration::exact_count(3, TickSpace::Data))
        .x_tick_format(policy)
        .y_tick_format(format(ratio("vertical")))
        .size(800, 480);
    assert!(figure.get_recipe().is_err());
    let out = figure.render()?;
    let count = actual.load(Ordering::SeqCst);
    assert!(count > 0);
    let svg = selectable(&out)?;
    check_ratio(&svg, "vertical");
    assert!(svg.contains(">$a_1$<") && !svg.contains("probe") && !svg.contains("unused"));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let group = doc
        .descendants()
        .find(|n| n.attribute("aria-label") == Some("selected"))
        .unwrap();
    let run = group
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("MMMMMM"))
        .unwrap();
    assert_eq!(run.attribute("fill"), Some("#113355"));
    assert!(run.attribute("font-size").unwrap().parse::<f64>().unwrap() < 28.);
    assert!(!out.encode(Format::svg())?.is_empty());
    assert!(!out.pixels()?.as_bytes().is_empty());
    assert_eq!(count, actual.load(Ordering::SeqCst));
    Ok(())
}

#[test]
fn exact_hidden_and_invalid_explanations_are_distinct() -> Result<()> {
    let hidden = TextLayout::default().visibility(TextVisibility::hidden());
    let figure = plot()
        .x_tick_format(format(missing()?).set_function(|_| panic!("exact")))
        .x_ticks(vec![AxisTick::new(2., "$literal$")])
        .y_tick_format(format(missing()?.layout(hidden.clone())));
    let svg = selectable(&figure.render()?)?;
    assert!(svg.contains(">$literal$<") && !svg.contains("unused"));
    let bad =
        format(Text::math(r"\frac{1}").layout(hidden)).set_function(|_| panic!("invalid metadata"));
    assert!(plot().x_tick_format(bad).preflight().is_err());
    let absent = missing()?;
    let error = plot()
        .x_tick_format(NumericFormat::default().set_function(move |ctx| {
            let labels = ctx.format_builtin()?;
            Ok(if ctx.purpose() == NumericPurpose::ActualSet {
                labels.explanation(absent.clone())
            } else {
                labels
            })
        }))
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Missing explanation family") && error.contains("XAxis"),
        "{error}"
    );
    Ok(())
}

#[test]
fn equal_projections_retain_distinct_trees_across_axis_owners() -> Result<()> {
    let literal = Text::new(r"\frac{1}{2}").alt_text("literal");
    assert_eq!(literal.as_str(), ratio("math").as_str());
    let axes = plot()
        .x_tick_format(format(literal))
        .y_tick_format(callback("math"))
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top)
                .limits(0., 10.)?
                .format(Some(callback("secondary"))),
        )?
        .floating_axis(
            FloatingAxis::at(AxisRef::Y, 2.)?
                .name("mid")
                .format(Some(format(ratio("floating")))),
        )?
        .size(860, 600);
    let svg = selectable(&axes.render()?)?;
    for alt in ["math", "secondary", "floating"] {
        check_ratio(&svg, alt);
    }
    assert_eq!(svg.matches(r">\frac{1}{2}<").count(), 1);
    let matrix = Plot::matrix(vec![
        NumericValues::new("a", [1., 2., 3., 4.]),
        NumericValues::new("b", [4., 2., 1., 3.]),
    ])
    .matrix_tick_format(
        "a",
        NumericFormat::default().set_function(|ctx| {
            let alt = if ctx.role() == NumericRole::XAxis {
                "column"
            } else {
                "row"
            };
            Ok(ctx.format_builtin()?.explanation(ratio(alt)))
        }),
    )?
    .size(920, 820);
    let display = selectable(&matrix.render()?)?;
    for alt in ["column", "row"] {
        check_ratio(&display, alt);
    }
    Ok(())
}

#[test]
fn shared_color_and_local_values_keep_separate_blocks() -> Result<()> {
    let heatmap = |alt| -> Result<_> {
        Ok(Plot::heatmap(
            CategoryValues::new("x", ["A", "B"])?,
            CategoryValues::new("y", ["C", "C"])?,
            NumericValues::new("mass", [1., 2.]),
        )
        .annotations(true)
        .cell_value_format(format(ratio(alt))))
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let color = NumericFormat::default().set_function(move |ctx| {
        assert!(ctx.owner().is_shared());
        observed.fetch_add(1, Ordering::SeqCst);
        Ok(ctx.format_builtin()?.explanation(ratio("shared")))
    });
    let canvas = Canvas::grid(1, 2)?
        .size(1200, 540)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, heatmap("first")?.color_label_format(color.clone()))?
        .panel(0, 1, heatmap("second")?.color_label_format(color))?;
    let display = selectable(&canvas.render()?)?;
    for alt in ["shared", "first", "second"] {
        check_ratio(&display, alt);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn estimates_totals_and_alpha_use_their_own_census_and_geometry() -> Result<()> {
    let labels = CategoryValues::new("label", ["A", "B"])?;
    let values = NumericValues::new("value", [6., -2.]);
    let estimates = Plot::coefficient(labels.clone(), CoefficientInput::estimates(values.clone()))
        .estimate_labels(true)
        .estimate_label_format(callback("estimates"));
    let totals = Plot::waterfall(labels, values, 10.)
        .x_limits(6., 18.)
        .total_format(callback("totals"));
    let alpha = AlphaValues::linear(
        NumericValues::new("alpha", [1., 2., 3., 4.]),
        (1., 4.),
        (0.25, 0.75),
    )?;
    let scatter = plot()
        .point_alpha(AlphaEncoding::observations(alpha))?
        .legend(LegendPolicy::Visible(LegendPosition::Auto))
        .point_alpha_label_format(callback("opacity"));
    for (figure, alt) in [
        (estimates.erase(), "estimates"),
        (totals.erase(), "totals"),
        (scatter.erase(), "opacity"),
    ] {
        check_ratio(&selectable(&figure.size(900, 500).render()?)?, alt);
    }
    Ok(())
}

#[test]
fn labeled_minor_sets_have_independent_explanations_on_each_spine() -> Result<()> {
    use lichtung_plot::coordinates::MinorTicks;
    let minor = |name| -> Result<_> {
        Ok(MinorTicks::subdivisions(2)?
            .show_labels(true)
            .format(Some(callback(name))))
    };
    let three = TickGeneration::exact_count(3, TickSpace::Data);
    let figure = plot()
        .x_tick_generation(three.clone())
        .x_tick_format(callback("major"))
        .x_minor_ticks(minor("primary minor")?)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Right)
                .limits(0., 10.)?
                .generation(three.clone())
                .minor_ticks(minor("secondary minor")?),
        )?
        .floating_axis(
            FloatingAxis::at(AxisRef::Y, 2.)?
                .name("middle")
                .format(Some(callback("floating major")))
                .generation(three)
                .minor_ticks(minor("floating minor")?),
        )?
        .size(940, 640);
    let svg = selectable(&figure.render()?)?;
    for alt in [
        "major",
        "primary minor",
        "floating major",
        "secondary minor",
        "floating minor",
    ] {
        check_ratio(&svg, alt);
    }
    Ok(())
}

#[test]
fn channel_guides_keep_representatives_and_their_own_explanation() -> Result<()> {
    use lichtung_plot::{
        formatting::NumericTarget,
        scales::{ColorChannel, SizeScale, WidthScale},
    };
    let values = || NumericValues::new("weight", [1., 2., 3., 4.]);
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let size = NumericFormat::default().set_function(move |ctx| {
        assert_eq!(ctx.role(), NumericRole::PointSizeLabels);
        assert_eq!(ctx.values().len(), 4);
        count.fetch_add(1, Ordering::SeqCst);
        Ok(NumericLabels::new(vec![
            "$min$".into(),
            "$mid$".into(),
            "$high$".into(),
            "$max$".into(),
        ])
        .explanation(ratio("size")))
    });
    let points = plot()
        .point_size(values(), SizeScale::area(2., 6.)?)
        .point_color(ColorChannel::numeric(values()))
        .numeric_format(&size, NumericTarget::POINT_SIZE_LABEL)?
        .color_label_format(format(ratio("color")));
    let line = Plot::line(values(), NumericValues::new("v", [1., 4., 3., 2.]))
        .line_width(values(), WidthScale::linear(1., 4.)?)
        .numeric_format(&callback("width"), NumericTarget::LINE_WIDTH_LABEL)?;
    let out = Canvas::grid(1, 2)?
        .size(1350, 520)
        .panel(0, 0, points)?
        .panel(0, 1, line)?
        .render()?;
    let svg = selectable(&out)?;
    for alt in ["size", "color", "width"] {
        check_ratio(&svg, alt);
    }
    assert!(svg.contains(">$mid$<"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn component_guides_keep_one_block_per_original_scale() -> Result<()> {
    use lichtung_plot::{
        elements::LayerSlot,
        formatting::NumericTarget,
        layout::PanelPath,
        scales::{
            ColorChannel, ColorCombination, ComponentColorScale, ContinuousColorScale,
            ScaleChannel, ScaleRef,
        },
    };
    for names in [&["first", "second"][..], &["first", "second", "third"][..]] {
        let scalar = ContinuousColorScale::sequential(None, None)?;
        let scale =
            ComponentColorScale::combine(vec![scalar; names.len()], ColorCombination::SrgbAdd)?;
        let values = names
            .iter()
            .map(|&name| NumericValues::new(name, [1., 3., 2., 4.]));
        let mut figure = plot().point_color(ColorChannel::components(values, scale)?);
        for (index, &name) in names.iter().enumerate() {
            let owner = ScaleRef::at(
                PanelPath::root(),
                LayerSlot::Primary,
                ScaleChannel::PointColor,
            )
            .component(index);
            figure =
                figure.numeric_format(&callback(name), NumericTarget::color_label_for(owner))?;
        }
        let display = selectable(&figure.size(960, 540).render()?)?;
        for name in names {
            check_ratio(&display, name);
        }
    }
    Ok(())
}

#[test]
fn fitted_explanation_owns_real_gutter_and_an_explicit_layout_reset() -> Result<()> {
    use lichtung_plot::layout::{PanelPath, RectRef};
    let area = |out: &Output| {
        out.layout_report()
            .unwrap()
            .rect(&RectRef::plot_area(PanelPath::root()))
            .unwrap()
    };
    let base = plot().size(800, 510).x_limits(0., 5.).y_limits(0., 5.);
    let plain = base
        .clone()
        .x_tick_format(NumericFormat::default())
        .render()?;
    let hidden = format(
        missing()?
            .alt_text("obsolete")
            .layout(TextLayout::default().visibility(TextVisibility::hidden())),
    );
    let inherited = hidden
        .clone()
        .set_function(|ctx| Ok(ctx.format_builtin()?.explanation(missing()?)));
    let suppressed = base.clone().x_tick_format(inherited).render()?;
    assert_eq!(area(&plain), area(&suppressed));
    let reset = hidden.set_function(|ctx| {
        Ok(ctx
            .format_builtin()?
            .explanation(ratio("visible").layout(TextLayout::default())))
    });
    let visible = base.x_tick_format(reset).render()?;
    let display = selectable(&visible)?;
    check_ratio(&display, "visible");
    assert!(!display.contains("obsolete"));
    assert!(area(&visible).height() < area(&plain).height());
    Ok(())
}

#[test]
fn callback_structure_is_checked_even_if_hidden_and_disabled_owners_never_run() -> Result<()> {
    use lichtung_plot::{formatting::NumericTarget, scales::SizeScale};
    let invalid = NumericFormat::default().set_function(|ctx| {
        Ok(ctx.format_builtin()?.explanation(
            Text::math(r"\frac{1}")
                .alt_text("covered")
                .layout(TextLayout::default().visibility(TextVisibility::hidden())),
        ))
    });
    let figure = plot()
        .point_size(
            NumericValues::new("weight", [1., 2., 3., 4.]),
            SizeScale::default(),
        )
        .numeric_format(&invalid, NumericTarget::POINT_SIZE_LABEL)?;
    figure.clone().point_size_legend(false).preflight()?;
    let error = figure.preflight().unwrap_err().to_string();
    assert!(
        error.contains("PointSizeLabels") && error.contains("numeric function explanation"),
        "{error}"
    );
    Ok(())
}
