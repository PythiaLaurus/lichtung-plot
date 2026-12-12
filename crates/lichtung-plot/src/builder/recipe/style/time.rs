//! Only the presentation part of TimeTicks crosses a style boundary.

use toml_edit::{InlineTable, Item};

use crate::{
    coordinates::TimeTicks,
    recipe::{
        codec::{invalid, table},
        schema::{self as grammar, Schema},
    },
    spec::PlotKind,
    Result,
};

use super::PlotDescription;

const FIELDS: &[&str] = &["format", "zone"];

pub(super) fn supported(kind: PlotKind) -> bool {
    matches!(
        kind,
        PlotKind::Line
            | PlotKind::LinePath
            | PlotKind::Scatter
            | PlotKind::Trajectory
            | PlotKind::Drawing
    )
}

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TimeTickStyle", |ctx| {
        grammar::with(
            TimeTicks::schema(ctx),
            serde_json::json!({"propertyNames": grammar::choices(FIELDS), "minProperties": 1}),
        )
    })
}

pub(super) fn read(item: &Item) -> Result<TimeTicks> {
    if table(item, FIELDS)?.is_empty() {
        return Err(invalid("time tick style requires format or zone"));
    }
    TimeTicks::from_recipe_value(item)
}

// Never serialize or replace a locator, even when it is an application callback.
fn with_presentation(mut ticks: TimeTicks, style: &TimeTicks) -> Result<TimeTicks> {
    if let Some(zone) = style.get_zone() {
        ticks = ticks.zone(zone.clone())?;
    }
    if let Some(format) = style.get_format() {
        ticks = ticks.format(format.clone());
    }
    Ok(ticks)
}

pub(super) fn capture(axes: &mut InlineTable, key: &str, ticks: &TimeTicks) -> Result<()> {
    let style = with_presentation(TimeTicks::automatic(), ticks)?;
    if !style.is_automatic() {
        let mut value = style.recipe_value()?;
        value
            .as_inline_table_mut()
            .expect("TimeTicks table")
            .retain(|name, _| FIELDS.contains(&name));
        let mut fields = InlineTable::new();
        fields.insert("time_generation", value);
        axes.insert(key, fields.into());
    }
    Ok(())
}

pub(super) fn apply(
    target: &mut PlotDescription,
    index: usize,
    key: &str,
    style: &TimeTicks,
) -> Result<()> {
    let path = format!("axes.{key}.time_generation");
    let kind = target
        .temporal_axis_kind(index == 0)
        .ok_or_else(|| invalid(format!("{path}: target has no compatible temporal axis")))?;
    let axis = &mut target.payload_mut().axes[index];
    let ticks = with_presentation(axis.time_generation.clone().unwrap_or_default(), style)?;
    ticks.validate_for(kind, &path)?;
    axis.time_generation = Some(ticks);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        coordinates::{AxisTick, CalendarUnit, TickGeneration, TimeTicks},
        data::{
            DateValues, Duration, DurationUnit, DurationValues, TimeValues, TimeZone, Timestamp,
        },
        formatting::{TimeFormat, TimeGranularity},
        recipe::PlotRecipeScope,
        NumericValues, Plot, Result,
    };

    fn values() -> NumericValues {
        NumericValues::new("reading", [1., 2.])
    }

    #[test]
    fn style_transfers_all_time_slots_without_capturing_the_source_callback() -> Result<()> {
        let slots = TimeGranularity::ALL;
        let format = TimeFormat::concise()
            .locale("fr")?
            .show_context(false)
            .formats(slots.map(|g| (g, format!("{}-%S", g.as_str()))))?
            .zero_formats(slots.map(|g| (g, format!("{}-%d", g.as_str()))))?
            .context_formats(slots.map(|g| (g, format!("{}-%Y", g.as_str()))))?;
        let zone = TimeZone::iana("Asia/Tokyo")?;
        let source = Plot::scatter(values(), TimeValues::unix_ns("start", [Some(0), Some(1)])?)
            .y_tick_generation(
                TimeTicks::function(|_| panic!("style extraction must not locate ticks"))
                    .zone(zone.clone())?
                    .format(format.clone()),
            );
        let style = source.get_recipe_with_scope(PlotRecipeScope::Style)?;
        assert!(style.bindings().is_empty());
        let step = Duration::from_nanos(2);
        let target = Plot::scatter(values(), TimeValues::unix_ns("end", [Some(20), Some(24)])?)
            .y_limits(Timestamp::from_unix_ns(18)?, Timestamp::from_unix_ns(26)?)
            .y_tick_generation(TimeTicks::elapsed(step)?);
        let applied = target.clone().apply_style(&style)?;
        let axis = applied.description().y_axis_spec();
        assert_eq!(
            axis.temporal_window,
            target.description().y_axis_spec().temporal_window
        );
        assert_eq!(
            axis.time_generation,
            Some(TimeTicks::elapsed(step)?.zone(zone)?.format(format))
        );
        Ok(())
    }

    #[test]
    fn time_style_rejects_incompatible_axes_before_installing_any_edit() -> Result<()> {
        let dates = DateValues::ymd("day", [(2024, 1, 1), (2024, 1, 2)])?;
        let style = Plot::scatter(values(), dates)
            .x_tick_generation(TickGeneration::target(7)?)
            .y_tick_generation(TimeTicks::calendar(CalendarUnit::Day).format(TimeFormat::concise()))
            .get_recipe_with_scope(PlotRecipeScope::Style)?;
        let durations = DurationValues::from_units("dt", [Some(1), Some(2)], DurationUnit::Second)?;
        for mut target in [
            Plot::scatter(values(), values()),
            Plot::scatter(values(), durations),
        ] {
            let error = super::super::apply_plot_recipe(&mut target, &style).unwrap_err();
            assert!(error.to_string().contains("axes.y"), "{error}");
            assert!(target.get_theme().is_none());
            assert!(target.description().x_axis_spec().generation.is_automatic());
        }
        Ok(())
    }

    #[test]
    fn pattern_and_zone_do_not_transfer_or_replace_exact_ticks() -> Result<()> {
        let times = TimeValues::unix_ns("t", [Some(0), Some(1_000_000_000)])?;
        let plot = Plot::line(times, values()).x_tick_generation(
            TimeTicks::automatic()
                .zone(TimeZone::fixed_offset(3600)?)?
                .format(TimeFormat::pattern("%H:%M:%S")?),
        );
        let exact = plot.clone().x_ticks(vec![
            AxisTick::new(Timestamp::from_unix_ns(0)?, "start"),
            AxisTick::new(Timestamp::from_unix_ns(1_000_000_000)?, ""),
        ]);
        for style in [
            exact.get_recipe_with_scope(PlotRecipeScope::Style)?,
            exact.get_recipe()?.style()?,
        ] {
            assert!(style.style_root("plot")?["axes"].get("x").is_none());
        }
        let style = plot.get_recipe()?.style()?;
        let later = TimeValues::unix_ns("later", [Some(2_000_000_000), Some(4_000_000_000)])?;
        let output = Plot::line(later, values())
            .x_tick_generation(TimeTicks::elapsed(Duration::from_secs(2))?)
            .apply_style(&style)?
            .encode(crate::output::Format::svg().preserve_text(true))?;
        let svg = std::str::from_utf8(output.as_ref()).unwrap();
        assert!(svg.contains("01:00:02") && svg.contains("01:00:04"));
        assert!(!svg.contains("01:00:03"));
        let target = exact
            .clone()
            .x_tick_generation(TimeTicks::calendar(CalendarUnit::Second));
        let applied = target.apply_style(&style)?;
        let axis = applied.description().x_axis_spec();
        assert_eq!(
            axis.temporal_exact_ticks,
            exact.description().x_axis_spec().temporal_exact_ticks
        );
        let ticks = axis.time_generation.as_ref().unwrap();
        assert_eq!(ticks.get_calendar_unit(), Some(CalendarUnit::Second));
        assert_eq!(ticks.get_zone(), Some(&TimeZone::fixed_offset(3600)?));
        assert_eq!(
            ticks.get_format().and_then(TimeFormat::get_pattern),
            Some("%H:%M:%S")
        );
        Ok(())
    }
}
