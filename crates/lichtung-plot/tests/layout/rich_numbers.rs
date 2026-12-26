//! Numeric sets keep literal labels and one independently authored block.
use lichtung_plot::{
    coordinates::{AxisRef, AxisSide, SecondaryAxis, TickGeneration, TickSpace},
    formatting::{NumericExplanation, NumericLabels, NumericPurpose, NumericRole},
    guides::CanvasLegendPolicy,
    kind,
    output::Format,
    text::{FontFamily, FontStack, TextBounds, TextFit, TextLayout, TextVisibility},
    Canvas, CategoryValues, Color, NumericFormat, NumericValues, Output, Plot, Result, Text,
    TextRun, TextRunStyle, TextTarget, Theme,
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
        .size(800, 480);
    let out = figure.render()?;
    let count = actual.load(Ordering::SeqCst);
    assert!(count > 0);
    let svg = selectable(&out)?;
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
    let tick = doc
        .descendants()
        .find(|node| node.has_tag_name("text") && node.text() == Some("$a_1$"))
        .unwrap();
    for (target, node) in [
        (TextTarget::tick_label(AxisRef::X, 1), tick),
        (TextTarget::axis_explanation(AxisRef::X), run),
    ] {
        let metrics = out.text_metrics(target)?;
        let coord = |attr| node.attribute(attr).unwrap().parse::<f64>().unwrap();
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
    }
    assert_eq!(count, actual.load(Ordering::SeqCst));
    Ok(())
}

#[test]
fn missing_explanation_font_reached_only_in_the_actual_set_reports_its_axis() -> Result<()> {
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
fn matrix_titles_and_explanations_belong_to_the_emitting_outer_edges() -> Result<()> {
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
    let out = matrix.render()?;
    let cell = lichtung_plot::layout::PanelPath::root().matrix("a", "b");
    let column = TextTarget::axis_title(AxisRef::X);
    let row = TextTarget::axis_title(AxisRef::Y);
    let first = lichtung_plot::layout::PanelPath::root().matrix("a", "a");
    let right = lichtung_plot::layout::PanelPath::root().matrix("b", "b");
    assert!(out.text_metrics_in(&first, column.clone()).is_err());
    assert!(out.text_metrics_in(&right, row.clone()).is_err());
    let [start, end] = out.text_metrics_in(&cell, column)?.lines()[0]
        .page_baseline()
        .unwrap();
    assert!(end.0 > start.0 && (end.1 - start.1).abs() < 1e-9);
    let [start, end] = out.text_metrics_in(&first, row)?.lines()[0]
        .page_baseline()
        .unwrap();
    assert!(end.1 < start.1 && (end.0 - start.0).abs() < 1e-9);
    let target = TextTarget::axis_explanation(AxisRef::X);
    assert!(out.text_metrics(target.clone()).is_err());
    let vertical = TextTarget::axis_explanation(AxisRef::Y);
    assert!(out.text_metrics_in(&first, target.clone()).is_err());
    assert!(out.text_metrics_in(&right, vertical.clone()).is_err());
    for (panel, note) in [(&cell, target), (&first, vertical)] {
        assert!(out.text_metrics_in(panel, note)?.visible_bounds().is_some());
    }
    let display = selectable(&out)?;
    for alt in ["column", "row"] {
        assert_eq!(display.matches(&format!("aria-label=\"{alt}\"")).count(), 1);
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
    let out = canvas.render()?;
    let display = selectable(&out)?;
    let note = out.text_metrics(TextTarget::guide_explanation(0))?;
    let first = out.text_metrics(TextTarget::guide_number(0, 0))?;
    assert_ne!(
        first.lines()[0].page_baseline(),
        note.lines()[0].page_baseline()
    );
    assert!(out.text_metrics(TextTarget::guide_entry(0, 0)).is_err());
    assert!(out.text_metrics(TextTarget::guide_number(0, 2)).is_err());
    assert!(out.text_metrics(TextTarget::value_explanation()).is_err());
    let local = |column| {
        out.text_metrics_in(
            &lichtung_plot::layout::PanelPath::root().panel(0, column),
            TextTarget::value_explanation(),
        )
    };
    assert!(
        local(0)?.page_logical_bounds().unwrap().left()
            < local(1)?.page_logical_bounds().unwrap().left()
    );
    for alt in ["shared", "first", "second"] {
        assert_eq!(display.matches(&format!("aria-label=\"{alt}\"")).count(), 1);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn shared_legend_moves_one_merged_set_to_the_claiming_span() -> Result<()> {
    use lichtung_plot::{
        guides::Legend,
        layout::{LayoutReport, LayoutRole, PaintBatch, PaintRole, PanelPath},
    };
    let source = plot().hue(CategoryValues::new("site", ["A", "B", "A", "B"])?);
    let page = Canvas::grid(2, 2)?
        .size(880, 600)
        .legend_policy(CanvasLegendPolicy::Shared)
        .panel(0, 0, &source)?
        .panel(1, 0, source)?
        .panel_span(0, 1, 2, 1, Legend::shared())?;
    let rendered = page.render()?;
    let display = selectable(&rendered)?;
    for key in ["A", "B"] {
        assert_eq!(display.matches(&format!(">{key}</text>")).count(), 1);
    }
    let report = rendered.layout_report()?;
    let destination = report.rect(&lichtung_plot::layout::RectRef::panel((0, 1)))?;
    for index in 0..2 {
        let entry = rendered
            .text_metrics_in(&(0, 1).into(), TextTarget::guide_entry(0, index))?
            .visible_bounds()
            .unwrap();
        assert!(
            entry.left() >= destination.left()
                && entry.left() + entry.width() <= destination.left() + destination.width()
        );
    }
    let batches = report
        .paint_order()
        .iter()
        .filter(|b| b.role() == PaintRole::SharedLegend)
        .map(PaintBatch::owner);
    assert!(batches.eq([&PanelPath::from((0, 1))]));

    // A second, empty outside track would still shrink the grid.
    let grid = |r: &LayoutReport| {
        r.nodes()[0]
            .children()
            .iter()
            .find(|n| n.role() == LayoutRole::Grid)
            .unwrap()
            .allocated()
    };
    let hidden = page
        .legend_policy(CanvasLegendPolicy::Hidden)
        .layout_report()?;
    assert_eq!(grid(report), grid(&hidden));
    Ok(())
}

#[test]
fn per_plot_legend_resolves_aliases_to_one_source() -> Result<()> {
    use lichtung_plot::{
        composition::{ObjectFit, Placement},
        guides::Legend,
    };

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let heat = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"])?,
        CategoryValues::new("y", ["run", "run"])?,
        NumericValues::new("mass", [12., 19.]),
    )
    .color_label_format(NumericFormat::default().set_function(move |ctx| {
        assert_eq!(ctx.owner().canvas_cell(), Some((0, 2)));
        assert_eq!(ctx.domain().unwrap().data_limits(), Some((12., 19.)));
        observed.fetch_add(1, Ordering::SeqCst);
        ctx.format_builtin()
    }));
    let mut page = Canvas::grid(1, 3)?
        .size(1080, 480)
        .panel(0, 0, Legend::from_panel("source"))?
        .panel(0, 1, Legend::from_panel((0, 2)))?
        .panel(0, 2, heat)?
        .name_panel(0, 2, "source")?;
    let error = page.preflight().unwrap_err().to_string();
    assert!(
        error.contains("(0, 0)") && error.contains("(0, 1)"),
        "{error}"
    );

    page.place_panel(0, 1, 1, 1, Text::new("note"), true)?;
    let out = page.render()?;
    let number = |path| out.text_metrics_in(&path, TextTarget::guide_number(0, 1));
    assert_eq!(
        number("source".into())?.page_logical_bounds(),
        Some(number((0, 0).into())?.page_logical_bounds().unwrap())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let pin =
        Placement::boxed(Legend::from_panel((0, 2)), (5., 5., 140., 240.))?.fit(ObjectFit::Fill);
    page.place_panel(0, 1, 1, 1, plot().component(pin)?, true)?;
    let error = page.preflight().unwrap_err().to_string();
    assert!(
        error.contains("source")
            && error.contains("(0, 0)")
            && error.contains("placement 0 on (0, 1)"),
        "{error}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    page.place_panel(0, 0, 1, 1, Text::new("note"), true)?;
    let moved = page.render()?;
    let read = |path| moved.text_metrics_in(&path, TextTarget::guide_number(0, 1));
    let ink = read("source".into())?.visible_bounds().unwrap();
    assert_eq!(Some(ink), read((0, 1).into())?.visible_bounds());
    assert!(ink.left() > number("source".into())?.visible_bounds().unwrap().left());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn log_locator_formats_only_visible_raw_decades() -> Result<()> {
    use lichtung_plot::{
        coordinates::{AxisInterval, AxisScale},
        formatting::NumericOperand,
    };
    let out = plot()
        .x_limits(1., 10000.)
        .x_scale(AxisScale::Log10)
        .x_breaks([AxisInterval::open(11., 800.)?])?
        .x_tick_format(NumericFormat::default().set_function(|ctx| {
            if ctx.purpose() == NumericPurpose::ActualSet {
                let domain = ctx.domain().unwrap();
                assert_eq!(domain.data_limits(), Some((1., 10000.)));
                assert_eq!(domain.scale_limits(), (0., 4.));
                let powers = ctx
                    .values()
                    .iter()
                    .map(|value| match value.operand() {
                        NumericOperand::PowerOfTen { exponent } => exponent,
                        other => panic!("unexpected log operand {other:?}"),
                    })
                    .collect::<Vec<_>>();
                assert_eq!(powers, [1., 3.]);
                return Ok(NumericLabels::new(vec!["U".into(), "V".into()]));
            }
            ctx.format_builtin()
        }))
        .size(990, 630)
        .render()?;
    let display = selectable(&out)?;
    for name in ["U", "V"] {
        assert_eq!(display.matches(&format!(">{name}</text>")).count(), 1);
    }
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 1))?
        .visible_bounds()
        .is_some());
    assert!(out
        .text_metrics(TextTarget::tick_label(AxisRef::X, 2))
        .is_err());
    Ok(())
}

#[test]
fn log_positions_filter_in_their_source_space_before_formatting() -> Result<()> {
    use lichtung_plot::{
        coordinates::{Axis, AxisInterval, AxisOptions, AxisScale, TickPositions},
        formatting::{NumericIdentity, NumericOperand},
    };
    let positions = TickGeneration::function(|ctx| {
        assert_eq!(ctx.domain().scale_limits(), (0., 4.));
        Ok(if ctx.owner().plot_kind().is_some() {
            TickPositions::Data(vec![0., 1., 10., 100., 1000., 10000.])
        } else {
            TickPositions::Log10Exponents(vec![-1., 0., 1., 2., 3., 4.])
        })
    });
    let labels = NumericFormat::default().set_function(|ctx| {
        if ctx.purpose() == NumericPurpose::ActualSet {
            let expected = [(1, 0., 1.), (2, 1., 10.), (4, 3., 1000.), (5, 4., 10000.)];
            assert_eq!(ctx.values().len(), expected.len());
            for (v, (index, power, raw)) in ctx.values().iter().zip(expected) {
                assert!(matches!(v.identity(), NumericIdentity::Tick{source_index,..} if source_index==index));
                match (ctx.owner().plot_kind(),v.operand()) {
                    (Some(_), NumericOperand::Binary64(x)) => assert_eq!(x.to_bits(), f64::to_bits(raw)),
                    (None, NumericOperand::PowerOfTen{exponent}) => assert_eq!(exponent.to_bits(),f64::to_bits(power)),
                    other => panic!("wrong Log10 operand: {other:?}"),
                }
            }
        }
        let labels = if ctx.purpose() != NumericPurpose::ActualSet {
            return ctx.format_builtin();
        } else if ctx.owner().plot_kind().is_some() {
            ["a", "b", "c", "d"]
        } else {
            ["A", "B", "C", "D"]
        };
        Ok(NumericLabels::new(labels.map(str::to_owned).into()))
    });
    let gap = AxisInterval::open(10., 1000.)?;
    let chart = plot()
        .x_limits(1., 10000.)
        .x_scale(AxisScale::Log10)
        .x_breaks([gap])?
        .x_tick_generation(positions.clone())
        .x_tick_format(labels.clone());
    let ruler = Axis::bottom((1., 10000.))?.options(
        AxisOptions::new()
            .scale(AxisScale::Log10)
            .breaks([gap])?
            .generation(positions)
            .format(Some(labels)),
    );
    let out = Canvas::grid(2, 1)?
        .panel(0, 0, chart)?
        .panel(1, 0, ruler)?
        .size(900, 640)
        .render()?;
    let display = selectable(&out)?;
    let doc = roxmltree::Document::parse(&display).unwrap();
    for (row, name) in [(0, "d"), (1, "D")] {
        let text = doc
            .descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(name))
            .unwrap();
        let coord = |attr| text.attribute(attr).unwrap().parse::<f64>().unwrap();
        let metrics =
            out.text_metrics_in(&(row, 0).into(), TextTarget::tick_label(AxisRef::X, 3))?;
        assert_eq!(
            metrics.lines()[0].page_baseline().unwrap()[0],
            (coord("x"), coord("y"))
        );
    }
    Ok(())
}

#[test]
fn minor_explanations_do_not_alias_major_slots_on_primary_or_secondary_axes() -> Result<()> {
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
                .generation(three)
                .minor_ticks(minor("secondary minor")?),
        )?
        .size(940, 640);
    let out = figure.render()?;
    let svg = selectable(&out)?;
    for axis in [AxisRef::X, AxisRef::secondary(AxisSide::Right, 0)] {
        let major = out.text_metrics(TextTarget::tick_label(axis.clone(), 0))?;
        let minor = out.text_metrics(TextTarget::minor_tick_label(axis.clone(), 0))?;
        assert_ne!(
            major.lines()[0].page_baseline(),
            minor.lines()[0].page_baseline()
        );
        let note = out.text_metrics(TextTarget::minor_tick_explanation(axis.clone()))?;
        let main = out.text_metrics(TextTarget::axis_explanation(axis.clone()));
        if matches!(axis, AxisRef::Secondary { .. }) {
            assert!(main.is_err());
        } else {
            assert_ne!(
                main?.lines()[0].page_baseline(),
                note.lines()[0].page_baseline()
            );
        }
    }
    for alt in ["major", "primary minor", "secondary minor"] {
        assert_eq!(svg.matches(&format!("aria-label=\"{alt}\"")).count(), 1);
    }
    Ok(())
}

#[test]
fn point_size_representative_keeps_its_original_slot_and_literal_label() -> Result<()> {
    use lichtung_plot::{
        elements::LayerSlot,
        formatting::NumericTarget,
        layout::PanelPath,
        scales::{ScaleChannel, ScaleRef, SizeScale},
    };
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
    let out = plot()
        .point_size(
            NumericValues::new("weight", [1., 2., 3., 4.]),
            SizeScale::area(2., 6.)?,
        )
        .numeric_format(&size, NumericTarget::POINT_SIZE_LABEL)?
        .render()?;
    let svg = selectable(&out)?;
    let scale = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointSize,
    );
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let mid = doc
        .descendants()
        .find(|node| node.has_tag_name("text") && node.text() == Some("$mid$"))
        .unwrap();
    let coord = |attr| mid.attribute(attr).unwrap().parse::<f64>().unwrap();
    let label = out.text_metrics(TextTarget::scale_number(scale.clone(), 1))?;
    assert_eq!(
        label.lines()[0].page_baseline().unwrap()[0],
        (coord("x"), coord("y"))
    );
    let note = out.text_metrics(TextTarget::scale_explanation(scale))?;
    assert_ne!(
        label.lines()[0].page_baseline(),
        note.lines()[0].page_baseline()
    );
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
    let channels = [("first", "mass"), ("second", "speed")];
    let scalar = ContinuousColorScale::sequential(None, None)?;
    let scale =
        ComponentColorScale::combine(vec![scalar; channels.len()], ColorCombination::SrgbAdd)?;
    let values = channels.map(|(name, _)| NumericValues::new(name, [1., 3., 2., 4.]));
    let mut figure = plot().point_color(ColorChannel::components(values, scale)?);
    let scale = ScaleRef::at(
        PanelPath::root(),
        LayerSlot::Primary,
        ScaleChannel::PointColor,
    );
    for (index, (_, unit)) in channels.into_iter().enumerate() {
        figure = figure.numeric_format(
            &format(Text::new(unit)),
            NumericTarget::color_label_for(scale.clone().component(index)),
        )?;
    }
    let out = figure.size(960, 540).render()?;
    let display = selectable(&out)?;
    assert!(out
        .text_metrics(TextTarget::scale_title(scale.clone()))
        .is_err());
    assert!(out
        .text_metrics(TextTarget::scale_combination(scale.clone()))?
        .visible_bounds()
        .is_some());
    let doc = roxmltree::Document::parse(&display).unwrap();
    for (index, (name, unit)) in channels.into_iter().enumerate() {
        let owner = scale.clone().component(index);
        for (target, expected) in [
            (TextTarget::scale_title(owner.clone()), name),
            (TextTarget::scale_explanation(owner), unit),
        ] {
            let text = doc
                .descendants()
                .find(|n| n.has_tag_name("text") && n.text() == Some(expected))
                .unwrap();
            let coord = |attr| text.attribute(attr).unwrap().parse::<f64>().unwrap();
            assert_eq!(
                out.text_metrics(target)?.lines()[0]
                    .page_baseline()
                    .unwrap()[0],
                (coord("x"), coord("y")),
                "{expected}"
            );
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
    assert!(display.contains("aria-label=\"visible\""));
    assert!(!display.contains("obsolete"));
    assert!(area(&visible).height() < area(&plain).height());
    Ok(())
}

#[test]
fn callback_structure_is_checked_even_if_hidden_and_disabled_owners_never_run() -> Result<()> {
    use lichtung_plot::{formatting::NumericTarget, scales::SizeScale};
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let invalid = NumericFormat::default().set_function(move |ctx| {
        observed.fetch_add(1, Ordering::SeqCst);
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
    figure.clone().show_point_size_legend(false).preflight()?;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let error = figure.preflight().unwrap_err().to_string();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(
        error.contains("PointSizeLabels") && error.contains("numeric function explanation"),
        "{error}"
    );
    Ok(())
}
