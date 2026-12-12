//! Exercise the merged axis requests from live and projected styles.
use crate::{
    coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, AxisValue, CalendarUnit, SecondaryAxis,
        TimeTickPositions, TimeTicks,
    },
    data::{Date, DateValues},
    elements::{Overlay, ViewTarget},
    formatting::{TimeFormat, TimeGranularity},
    kind::{Line, Marker, Scatter},
    layout::{FacetSpec, PanelPath},
    output::Format,
    recipe::{PlotRecipeScope, Recipe},
    CategoryValues, NumericValues, Plot, Result,
};

fn values() -> NumericValues {
    NumericValues::new("value", [1., 2.])
}

fn days(year: i32) -> Result<Plot<Line>> {
    let dates = DateValues::ymd("date", [(year, 2, 28), (year, 3, 2)])?;
    Ok(Plot::line(dates, values()).x_limits(Date::new(year, 2, 28)?, Date::new(year, 3, 2)?))
}

fn daily() -> Result<TimeTicks> {
    Ok(TimeTicks::calendar(CalendarUnit::Day).format(
        TimeFormat::concise()
            .locale("fr")?
            .context_formats([(TimeGranularity::Day, "Année %Y")])?,
    ))
}

fn exact() -> Result<AxisOptions> {
    AxisOptions::new().axis_ticks(vec![
        AxisTick::new(AxisValue::Date(Date::new(2024, 2, 28)?), "handwritten"),
        AxisTick::new(AxisValue::Date(Date::new(2024, 3, 2)?), ""),
    ])
}

fn styles<K: Marker>(plot: &Plot<K>) -> Result<[Recipe; 2]> {
    Ok([
        plot.get_recipe_with_scope(PlotRecipeScope::Style)?,
        plot.get_recipe()?.style()?,
    ])
}

fn svg<K: Marker>(plot: &Plot<K>) -> Result<String> {
    Ok(String::from_utf8(plot.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
}

#[test]
fn local_time_respects_exact_ticks_and_explicit_clears_in_declaration_order() -> Result<()> {
    let edit = |p: Plot<Line>, opts| p.axis_in(ViewTarget::each(), AxisRef::X, opts);
    let source = edit(
        days(2024)?,
        AxisOptions::new().clear_ticks().time_generation(daily()?),
    )?;
    let masked = edit(days(2024)?.x_tick_generation(daily()?), exact()?)?;
    let restored = edit(masked.clone(), AxisOptions::new().clear_ticks())?;
    let old = TimeFormat::pattern("old-%d")?;
    let target = edit(
        days(2025)?,
        AxisOptions::new().time_generation(
            TimeTicks::function(|_| panic!("style application must not locate ticks"))
                .format(old.clone()),
        ),
    )?;
    let received = |style: &Recipe| -> Result<TimeTicks> {
        let applied = target.clone().apply_style(style)?;
        let (axis, _, _, _) =
            applied
                .description()
                .effective_primary_axis_spec(0, None, &PanelPath::root());
        let ticks = axis.time_generation.unwrap();
        assert!(ticks.is_function());
        Ok(ticks)
    };
    let source_styles = styles(&source)?;
    let manual = svg(&masked.clone().apply_style(&source_styles[0])?)?;
    assert!(manual.contains("handwritten") && !manual.contains("Année"));
    let expected = daily()?;
    for pair in [source_styles, styles(&restored)?] {
        for style in pair {
            assert_eq!(received(&style)?.get_format(), expected.get_format());
        }
    }
    let mut clear = AxisOptions::new().clear_ticks();
    clear.patch.time_generation_clear = true;
    for plot in [masked.clone(), edit(masked, clear)?] {
        for style in styles(&plot)? {
            assert_eq!(received(&style)?.get_format(), Some(&old));
        }
    }
    Ok(())
}

fn host(year: i32, label: &str, ticks: TimeTicks) -> Result<Plot<Scatter>> {
    let top = SecondaryAxis::independent(AxisSide::Top)
        .options(AxisOptions::new().time_generation(ticks))?
        .label(label);
    Ok(Plot::scatter(values(), values())
        .secondary_axis(top)?
        .overlay_with(days(year)?, Overlay::default().x_axis(AxisSide::Top))?
        .size(850, 450))
}

#[test]
fn independent_time_style_matches_side_index_and_retains_receiving_overlay() -> Result<()> {
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let source = host(2024, "Source", daily()?)?;
    let target = host(2025, "Receiver", TimeTicks::automatic())?.axis_in(
        ViewTarget::each(),
        axis.clone(),
        AxisOptions::new().time_generation(TimeTicks::function(|_| {
            Ok(TimeTickPositions::Dates(vec![
                Date::new(2025, 2, 28)?,
                Date::new(2025, 3, 2)?,
            ]))
        })),
    )?;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("secondary.toml");
    for style in styles(&source)? {
        style.write(&path)?;
        let style = Recipe::read(&path)?;
        let applied = target.clone().apply_style(&style)?;
        let text = svg(&applied)?;
        assert!(text.contains("Année 2025") && text.contains("Receiver"));
        assert!(!text.contains("1 mars") && !text.contains("Source"));
        let effective = applied.get_secondary_axis_in(&PanelPath::root(), &axis)?;
        assert!(effective
            .get_options()
            .time_generation
            .as_ref()
            .unwrap()
            .is_function());
        let numeric = Plot::scatter(values(), values());
        let wrong = numeric
            .clone()
            .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 1.)?)?;
        for mut incompatible in [numeric, wrong] {
            let error = super::super::apply_plot_recipe(&mut incompatible, &style).unwrap_err();
            let message = error.to_string();
            assert!(
                message.contains("local_axis_overrides[0]")
                    && message.contains("secondary_axes.top[0]"),
                "{error}"
            );
            assert!(incompatible.get_theme().is_none());
        }
    }
    Ok(())
}

#[test]
fn facet_time_exceptions_follow_original_keys_not_panel_order() -> Result<()> {
    let plot = |labels| -> Result<_> {
        let dates = DateValues::ymd(
            "d",
            [(2024, 2, 28), (2024, 3, 2), (2024, 2, 28), (2024, 3, 2)],
        )?;
        Ok(
            Plot::scatter(dates, NumericValues::new("v", [1., 2., 3., 4.]))
                .facet(FacetSpec::wrap(CategoryValues::new("site", labels)?, 2)?),
        )
    };
    let source = plot(["A", "A", "B", "B"])?
        .x_tick_generation(daily()?)
        .axis_in(
            ViewTarget::facet("A"),
            AxisRef::X,
            exact()?.label(ink("previous")),
        )?;
    let old = TimeTicks::calendar(CalendarUnit::Month).format(TimeFormat::pattern("target-%d")?);
    let target = plot(["B", "B", "A", "A"])?
        .x_tick_generation(old.clone())
        .axis_in(
            ViewTarget::facet("B"),
            AxisRef::X,
            AxisOptions::new().label("other"),
        )?
        .axis_in(
            ViewTarget::facet("A"),
            AxisRef::X,
            AxisOptions::new().label(crate::Text::math("current")),
        )?;
    for style in styles(&source)? {
        let applied = target.clone().apply_style(&style)?;
        let reapplied = applied.clone().apply_style(&style)?;
        assert_eq!(
            applied.description().local_axis_overrides_spec(),
            reapplied.description().local_axis_overrides_spec()
        );
        for (name, expected) in [
            ("A", old.clone()),
            (
                "B",
                TimeTicks::calendar(CalendarUnit::Month)
                    .format(daily()?.get_format().unwrap().clone()),
            ),
        ] {
            let panel = PanelPath::root().facet(name);
            let (spec, label, _, _) =
                applied
                    .description()
                    .effective_primary_axis_spec(0, Some(&name.into()), &panel);
            assert_eq!(
                label,
                Some(if name == "A" {
                    ink("current")
                } else {
                    crate::Text::new("other")
                })
            );
            assert_eq!(spec.time_generation, Some(expected));
            assert!(spec.temporal_exact_ticks.is_none());
        }
    }
    Ok(())
}

#[test]
fn local_secondary_role_counts_only_axes_on_the_selected_side() -> Result<()> {
    let role = AxisRef::secondary(AxisSide::Top, 1);
    let pair = |year| -> Result<_> {
        Plot::scatter(values(), values())
            .secondary_axis(SecondaryAxis::independent(AxisSide::Top).limits(0., 2.)?)?
            .secondary_axis(SecondaryAxis::independent(AxisSide::Top).options(
                AxisOptions::new().time_generation(TimeTicks::calendar(CalendarUnit::Day)),
            )?)?
            .overlay_with(days(year)?, Overlay::default().x_axis(role.clone()))
    };
    let source = pair(2024)?.axis_in(
        ViewTarget::each(),
        role.clone(),
        AxisOptions::new().time_generation(daily()?),
    )?;
    let target =
        pair(2025)?.secondary_axis(SecondaryAxis::independent(AxisSide::Right).limits(0., 2.)?)?;
    for style in styles(&source)? {
        let applied = target.clone().apply_style(&style)?;
        let primary_top = AxisRef::secondary(AxisSide::Top, 0);
        assert_eq!(
            applied.get_secondary_axis(&primary_top),
            target.get_secondary_axis(&primary_top)
        );
        let second = applied.get_secondary_axis(&role).unwrap();
        assert_eq!(second.get_options().time_generation, Some(daily()?));
        let wrong = host(2025, "Top", TimeTicks::automatic())?;
        let error = wrong.apply_style(&style).err().unwrap();
        assert!(
            error.to_string().contains("secondary_axes.top[1]"),
            "{error}"
        );
    }
    Ok(())
}

fn ink(value: &str) -> crate::Text {
    crate::Text::runs(vec![
        crate::TextRun::Math(value.into()).style(crate::TextRunStyle::default().underline(true))
    ])
    .alignment(crate::text::TextAlignment::End)
}

#[test]
fn exact_label_style_keeps_positions_empty_slots_and_dormant_policies() -> Result<()> {
    use crate::{
        formatting::{NumericUnit, NumericUnitPlacement},
        NumericFormat, Text,
    };
    let source = days(2024)?.x_tick_generation(daily()?).x_ticks(vec![
        (Date::new(2024, 2, 28)?, ink("a").alt_text("previous")),
        (Date::new(2024, 2, 29)?, Text::new("")),
        (Date::new(2024, 3, 2)?, ink("b")),
    ]);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("exact.toml");
    let direct = source.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let text = std::fs::read_to_string(&path)?;
    assert!(
        text.contains("tick_label")
            && !text.contains("previous")
            && !text.contains("2024-02")
            && !text.contains("time_generation")
    );
    let target = days(2025)?
        .x_tick_generation(TimeTicks::calendar(CalendarUnit::Month))
        .x_reversed(true)
        .x_ticks(vec![
            (Date::new(2025, 2, 28)?, Text::new("")),
            (Date::new(2025, 3, 1)?, Text::math("z").alt_text("live")),
        ]);
    let format = NumericFormat::default()
        .unit(Some(NumericUnit::new("kg", NumericUnitPlacement::Shared)))?;
    let numeric = Plot::line(values(), values())
        .x_tick_format(format.clone())
        .x_tick_generation(crate::coordinates::TickGeneration::exact_count(
            4,
            crate::coordinates::TickSpace::Data,
        ))
        .x_ticks(vec![
            (1., Text::math("u")),
            (1.5, Text::math("v")),
            (2., Text::math("w")),
        ]);
    for style in [direct, Recipe::read(&path)?, source.get_recipe()?.style()?] {
        assert!(style.bindings().is_empty());
        let applied = target.clone().apply_style(&style)?;
        let mut expected = target.description().x_axis_spec().clone();
        expected.temporal_exact_ticks.as_mut().unwrap()[1].label = ink("z").alt_text("live");
        assert_eq!(applied.description().x_axis_spec(), &expected);
        let applied = numeric.clone().apply_style(&style)?;
        let mut expected = numeric.description().x_axis_spec().clone();
        for (tick, s) in expected
            .exact_ticks
            .as_mut()
            .unwrap()
            .iter_mut()
            .zip(["u", "v", "w"])
        {
            tick.label = ink(s);
        }
        assert_eq!(applied.description().x_axis_spec(), &expected);
    }
    let plain = Plot::line(values(), values()).x_ticks(vec![AxisTick::new(1., "one")]);
    for style in styles(&plain)? {
        let applied = numeric.clone().apply_style(&style)?;
        assert_eq!(
            applied.description().x_axis_spec(),
            numeric.description().x_axis_spec()
        );
    }
    Ok(())
}

#[test]
fn exact_label_style_refuses_lossy_or_missing_matches_atomically() -> Result<()> {
    use crate::Text;
    let base = Plot::line(values(), values());
    let different = base
        .clone()
        .x_ticks(vec![(1., ink("a")), (2., Text::math("a"))]);
    for error in [
        different
            .get_recipe_with_scope(PlotRecipeScope::Style)
            .unwrap_err(),
        different.get_recipe()?.style().unwrap_err(),
    ] {
        assert!(
            error.to_string().contains("axes.x.ticks[1].label"),
            "{error}"
        );
    }
    let source = base.clone().x_ticks(vec![(1., ink("a"))]);
    let style = source.get_recipe()?.style()?;
    for mut target in [
        base.clone(),
        base.clone().x_ticks(vec![(1., Text::new(""))]),
        base.x_ticks(vec![(1., Text::math("a")), (2., Text::new("a"))]),
    ] {
        let before = target.description().x_axis_spec().clone();
        let error = super::super::apply_plot_recipe(&mut target, &style).unwrap_err();
        assert!(error.to_string().contains("axes.x.tick_label"), "{error}");
        assert!(target.get_theme().is_none());
        assert_eq!(target.description().x_axis_spec(), &before);
    }
    Ok(())
}

#[test]
fn axis_text_matches_secondary_mode_and_named_floating_slots() -> Result<()> {
    use crate::{
        coordinates::{FloatingAxis, UnitTransform},
        formatting::NumericExplanation,
        NumericFormat, Text,
    };
    let axis = AxisRef::secondary(AxisSide::Top, 0);
    let top = SecondaryAxis::independent(AxisSide::Top).limits(0., 3.)?;
    let floating = |at| Ok::<_, crate::Error>(FloatingAxis::at(AxisRef::X, at)?.name("cut"));
    let base = Plot::scatter(values(), values());
    let source = base
        .clone()
        .secondary_axis(top.clone().label(ink("a")))?
        .floating_axis(floating(1.125)?.label(ink("b")).format(Some(
            NumericFormat::default().explanation(NumericExplanation::text(ink("c"))),
        )))?;
    let format = NumericFormat::default().prefix("keep:")?;
    let receiver = floating(1.625)?.label(Text::math("y")).format(Some(
        format
            .clone()
            .explanation(NumericExplanation::text(Text::math("z"))),
    ));
    let other = FloatingAxis::at(AxisRef::Y, 1.5)?
        .name("other")
        .label("unrelated");
    let target = base
        .clone()
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right).limits(1., 4.)?)?
        .secondary_axis(top.label(Text::math("x")))?
        .floating_axis(other.clone())?
        .floating_axis(receiver)?;
    for style in styles(&source)? {
        let applied = target.clone().apply_style(&style)?;
        assert_eq!(
            applied
                .get_secondary_axis(&axis)
                .unwrap()
                .get_options()
                .label,
            Some(ink("x"))
        );
        assert_eq!(
            applied.get_floating_axes(),
            &[
                other.clone(),
                floating(1.625)?.label(ink("y")).format(Some(
                    format
                        .clone()
                        .explanation(NumericExplanation::text(ink("z")))
                ))
            ]
        );
        let wrong = base.clone().secondary_axis(
            SecondaryAxis::converted(AxisSide::Top, UnitTransform::affine(2., 0.)?)?
                .label(Text::math("x")),
        )?;
        let err = wrong.apply_style(&style).err().unwrap();
        assert!(
            err.to_string().contains("axis_text[0]") && err.to_string().contains("mode"),
            "{err}"
        );
    }
    let anonymous = base.floating_axis(FloatingAxis::at(AxisRef::Y, 1.5)?.label(ink("x")))?;
    for err in [
        anonymous
            .get_recipe_with_scope(PlotRecipeScope::Style)
            .unwrap_err(),
        anonymous.get_recipe()?.style().unwrap_err(),
    ] {
        assert!(err.to_string().contains("floating_axes[0]"), "{err}");
    }
    Ok(())
}
