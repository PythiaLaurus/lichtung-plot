//! Exercise the actual merged axis requests, including read-back of the style file.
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
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("axis.toml");
    plot.recipe_with_scope(&path, PlotRecipeScope::Style)?;
    let direct = Recipe::read(&path)?;
    plot.recipe(&path)?;
    let projected = Recipe::read(&path)?.style()?;
    for style in [&direct, &projected] {
        assert!(style.bindings().is_empty());
        style.check()?;
    }
    Ok([direct, projected])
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
    let target = edit(
        days(2025)?,
        AxisOptions::new().time_generation(
            TimeTicks::function(|_| {
                Ok(TimeTickPositions::Dates(vec![
                    Date::new(2025, 2, 28)?,
                    Date::new(2025, 3, 2)?,
                ]))
            })
            .format(TimeFormat::pattern("old-%d")?),
        ),
    )?;
    for plot in [source, restored] {
        for style in styles(&plot)? {
            let text = svg(&target.clone().apply_style(&style)?)?;
            assert!(
                text.contains("Année 2025") && !text.contains("old-") && !text.contains("1 mars")
            );
            let manual = svg(&masked.clone().apply_style(&style)?)?;
            assert!(manual.contains("handwritten") && !manual.contains("Année"));
        }
    }
    let mut clear = AxisOptions::new().clear_ticks();
    clear.patch.time_generation_clear = true;
    for plot in [masked.clone(), edit(masked, clear)?] {
        for style in styles(&plot)? {
            assert!(style.style_root("plot")?["axes"].get("x").is_none());
            let text = svg(&target.clone().apply_style(&style)?)?;
            assert!(text.contains("old-28") && !text.contains("Année"));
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
    for style in styles(&source)? {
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
        .axis_in(ViewTarget::facet("A"), AxisRef::X, exact()?)?;
    let old = TimeTicks::calendar(CalendarUnit::Month).format(TimeFormat::pattern("target-%d")?);
    let target = plot(["B", "B", "A", "A"])?.x_tick_generation(old.clone());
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
            let (spec, _, _, _) =
                applied
                    .description()
                    .effective_primary_axis_spec(0, Some(&name.into()), &panel);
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
