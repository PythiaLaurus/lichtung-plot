use lichtung_plot::{
    coordinates::{Axis, AxisRef, GridLines, MinorTicks, TickGeneration, TimeTicks},
    data::{TimeValues, TimeZone},
    formatting::NumericLocale,
    layout::{AxisCollectionKind, CollectAxes, InkExtent, PaintRole, PanelPath, RectRef},
    output::Format,
    scales::RangeShare,
    Canvas, NumericFormat, NumericValues, Plot, Result, TextTarget,
};

fn weather() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("time", [0., 10.]),
        NumericValues::new("value", [0., 10.]),
    )
    .x_label("Time")
    .y_label("Temperature")
}

#[test]
fn inner_ticks_keep_grid_projection_and_shared_callback_budget() -> Result<()> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    };
    let calls = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let locator = calls.clone();
    let formatter = calls.clone();
    let top = weather()
        .x_tick_generation(TickGeneration::function(move |ctx| {
            assert!(ctx.owner().is_shared());
            locator[0].fetch_add(1, Relaxed);
            Ok(vec![2., 8.].into())
        }))
        .x_tick_format(NumericFormat::default().set_function(move |set| {
            formatter[1].fetch_add(1, Relaxed);
            set.format_builtin()
        }))
        .x_minor_ticks(MinorTicks::positions([5.])?.show_labels(true))
        .component(GridLines::major(&Axis::from_panel("top", AxisRef::X)))?;
    let page = Canvas::mosaic([["top"], ["bottom"]])?
        .size(600, 540)
        .panel_named("top", top)?
        .panel_named("bottom", weather())?
        .range_group_with(AxisRef::X, RangeShare::Ticks, ["bottom", "top"])?;
    assert_eq!(page.get_collect_axes(), CollectAxes::None);
    let before = page.clone().render_for_picking()?;
    let budget = calls.each_ref().map(|v| v.swap(0, Relaxed));
    assert!(budget.iter().all(|&n| n > 0));
    let selected = page.collect_axes(CollectAxes::X)?;
    let after = selected.clone().render_for_picking()?;
    let report = after.output().layout_report()?;
    let [group] = report.axis_collections() else {
        panic!("{:?}", report.axis_collections())
    };
    assert_eq!(group.axis(), &AxisRef::X);
    assert_eq!(group.kind(), AxisCollectionKind::Ticks);
    assert_eq!(group.owner(), &PanelPath::from((1, 0)));
    let inner = PanelPath::from((0, 0));
    for target in [
        TextTarget::tick_label(AxisRef::X, 1),
        TextTarget::minor_tick_label(AxisRef::X, 0),
    ] {
        assert!(after
            .output()
            .text_metrics_in(&inner, target.clone())?
            .is_hidden());
        assert!(!after
            .output()
            .text_metrics_in(group.owner(), target)?
            .is_hidden());
    }
    assert!(!after
        .output()
        .text_metrics_in(&inner, TextTarget::axis_title(AxisRef::X))?
        .is_hidden());
    let projected = before.project_in(&inner, (2., 5.))?.unwrap();
    assert_eq!(Some(projected), after.project_in(&inner, (2., 5.))?);
    let grid = |report: &lichtung_plot::layout::LayoutReport| {
        report
            .paint_order()
            .iter()
            .find(|batch| batch.owner() == &inner && batch.role() == PaintRole::Grid)
            .unwrap()
            .ink()
    };
    assert!(matches!(grid(report), InkExtent::Bounds(_)));
    assert_eq!(grid(report), grid(before.output().layout_report()?));
    let format = Format::svg().preserve_text(true);
    after.output().encode(format)?;
    assert_eq!(budget, calls.each_ref().map(|v| v.load(Relaxed)));
    let restored = selected.collect_axes(CollectAxes::None)?.render()?;
    for target in [
        TextTarget::tick_label(AxisRef::X, 1),
        TextTarget::minor_tick_label(AxisRef::X, 0),
    ] {
        let original = before.output().text_metrics_in(&inner, target.clone())?;
        let visible = original.visible_bounds().unwrap();
        assert_eq!(
            restored.text_metrics_in(&inner, target)?.visible_bounds(),
            Some(visible)
        );
    }
    assert!(!restored
        .layout_report()?
        .to_json()?
        .contains("axis_collections"));
    Ok(())
}

#[test]
fn title_owner_is_the_outer_panel_or_the_explicit_canvas_band() -> Result<()> {
    let plot = weather();
    let page = Canvas::grid(1, 3)?
        .size(1050, 320)
        .panel(0, 0, &plot)?
        .panel(0, 1, &plot)?
        .panel(0, 2, plot.y_label("Rain"))?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])?
        .collect_axis_titles(CollectAxes::Both)?;
    assert_eq!(page.get_collect_axis_titles(), CollectAxes::Both);
    let output = page.clone().render()?;
    let target = TextTarget::axis_title(AxisRef::Y);
    let [group] = output.layout_report()?.axis_collections() else {
        panic!("missing Y title group")
    };
    assert_eq!(group.kind(), AxisCollectionKind::Title);
    assert_eq!(group.owner(), &PanelPath::from((0, 0)));
    assert!(output
        .text_metrics_in(&(0, 1).into(), target.clone())?
        .is_hidden());
    assert!(!output
        .text_metrics_in(&(0, 1).into(), TextTarget::tick_label(AxisRef::Y, 0))?
        .is_hidden());
    let output = page
        .y_label("Degrees Celsius")
        .collect_axes(CollectAxes::Both)?
        .render()?;
    let report = output.layout_report()?;
    let groups = report.axis_collections();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].owner(), &PanelPath::from((0, 0)));
    assert!(groups[1].owner().is_root());
    assert_eq!(groups[0].kind(), AxisCollectionKind::Ticks);
    assert_eq!(groups[1].kind(), AxisCollectionKind::Title);
    for group in groups {
        assert_eq!(group.axis(), &AxisRef::Y);
        assert_eq!(
            group.members(),
            &[PanelPath::from((0, 0)), PanelPath::from((0, 1))]
        );
    }
    assert!(output
        .text_metrics_in(&(0, 0).into(), target.clone())?
        .is_hidden());
    assert!(!output
        .text_metrics_in(&(0, 2).into(), target.clone())?
        .is_hidden());
    assert!(!output.text_metrics(target)?.is_hidden());
    assert!(report.to_json()?.contains("axis_collections"));
    let svg = output.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    for (title, copies) in [("Temperature", 0), ("Rain", 1), ("Degrees Celsius", 1)] {
        assert_eq!(
            text.matches(&format!(">{title}</text>")).count(),
            copies,
            "{title}"
        );
    }
    Ok(())
}

#[test]
fn unequal_format_and_direction_stay_local_and_forced_title_names_the_conflict() -> Result<()> {
    let page = |other| -> Result<Canvas> {
        Canvas::grid(2, 1)?
            .size(520, 560)
            .panel(0, 0, weather())?
            .panel(1, 0, other)?
            .range_group(AxisRef::X, [(0, 0), (1, 0)])?
            .collect_axes(CollectAxes::Both)?
            .collect_axis_titles(CollectAxes::X)
    };
    let fr = NumericFormat::default().locale(NumericLocale::named("fr-FR")?)?;
    let localized = page(weather().x_tick_format(fr))?;
    for canvas in [localized.clone(), page(weather().x_reversed(true))?] {
        let out = canvas.render()?;
        assert!(out.layout_report()?.axis_collections().is_empty());
        for row in [0, 1] {
            let panel = (row, 0).into();
            for target in [
                TextTarget::tick_label(AxisRef::X, 0),
                TextTarget::axis_title(AxisRef::X),
            ] {
                assert!(out
                    .text_metrics_in(&panel, target)?
                    .visible_bounds()
                    .is_some());
            }
        }
    }
    let error = localized
        .x_label("Elapsed")
        .layout_report()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("group 0 X") && error.contains("format") && error.contains("Cell(1, 0)"),
        "{error}"
    );
    Ok(())
}

#[test]
fn mounted_neighbors_use_the_declaring_group_and_actual_outer_edges() -> Result<()> {
    let child = Canvas::grid(1, 1)?.panel(0, 0, weather())?;
    let leaf = |row| PanelPath::from((row, 0)).panel(0, 0);
    let page = Canvas::grid(4, 1)?
        .size(540, 1080)
        .panel(0, 0, &child)?
        .panel(1, 0, &child)?
        .panel(3, 0, &child)?
        .range_group(AxisRef::X, [leaf(0), leaf(1), leaf(3)])?
        .collect_axes(CollectAxes::X)?;
    let mounted = page.render()?;
    let report = mounted.layout_report()?;
    for row in [0, 1, 3] {
        assert_eq!(
            mounted
                .text_metrics_in(&leaf(row), TextTarget::tick_label(AxisRef::X, 0))?
                .is_hidden(),
            row == 0
        );
    }
    let [group] = report.axis_collections() else {
        panic!("missing nested collection")
    };
    assert_eq!(group.members(), &[leaf(0), leaf(1)]);
    assert_eq!(group.owner(), &leaf(1));
    let page = Canvas::grid(2, 1)?
        .size(600, 540)
        .panel(0, 0, weather())?
        .panel(
            1,
            0,
            weather().aspect(lichtung_plot::coordinates::Aspect::Equal),
        )?
        .range_group(AxisRef::X, [(0, 0), (1, 0)])?
        .collect_axes(CollectAxes::X)?;
    let report = page.layout_report()?;
    assert_ne!(
        report.rect(&RectRef::plot_area((0, 0)))?.width().to_bits(),
        report.rect(&RectRef::plot_area((1, 0)))?.width().to_bits()
    );
    assert!(report.axis_collections().is_empty());
    Ok(())
}

#[test]
fn temporal_display_zone_survives_shared_exact_bounds() -> Result<()> {
    let station = |zone| -> Result<_> {
        Ok(Plot::scatter(
            TimeValues::unix_ns("time", [Some(0), Some(10_000_000_000)])?,
            NumericValues::new("y", [0., 10.]),
        )
        .x_tick_generation(TimeTicks::automatic().zone(zone)?))
    };
    let page = Canvas::grid(2, 1)?
        .size(900, 560)
        .panel(0, 0, station(TimeZone::utc())?)?
        .panel(1, 0, station(TimeZone::iana("Europe/Paris")?)?)?
        .range_group(AxisRef::X, [(0, 0), (1, 0)])?
        .collect_axes(CollectAxes::X)?;
    let out = page.clone().render()?;
    assert!(out.layout_report()?.axis_collections().is_empty());
    let svg = out.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    for clock in ["00:00:00", "01:00:00"] {
        assert_eq!(
            text.matches(&format!(">{clock}</text>")).count(),
            1,
            "{clock}"
        );
    }
    let error = page
        .collect_axis_titles(CollectAxes::X)?
        .x_label("Local time")
        .layout_report()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("group 0 X") && error.contains("display zones"),
        "{error}"
    );
    Ok(())
}

#[test]
fn parallel_outer_axes_share_only_the_title_and_skip_a_spanning_anchor() -> Result<()> {
    let page = Canvas::mosaic([["overview", "overview"], ["left", "right"]])?
        .size(900, 640)
        .panel_named("overview", weather())?
        .panel_named("left", weather())?
        .panel_named("right", weather())?
        .x_label("Elapsed hours")
        .range_group_with(AxisRef::X, RangeShare::Ticks, ["overview", "left", "right"])?
        .collect_axes(CollectAxes::X)?
        .collect_axis_titles(CollectAxes::X)?;
    let out = page.render()?;
    let [group] = out.layout_report()?.axis_collections() else {
        panic!("expected just the outer title group")
    };
    assert_eq!(group.kind(), AxisCollectionKind::Title);
    assert_eq!(
        group.members(),
        &[PanelPath::from((1, 0)), PanelPath::from((1, 1))]
    );
    assert!(group.owner().is_root());
    assert!(out
        .text_metrics(TextTarget::axis_title(AxisRef::X))?
        .visible_bounds()
        .is_some());
    for name in ["left", "right", "overview"] {
        let path = PanelPath::from(name);
        assert!(!out
            .text_metrics_in(&path, TextTarget::tick_label(AxisRef::X, 0))?
            .is_hidden());
        assert_eq!(
            out.text_metrics_in(&path, TextTarget::axis_title(AxisRef::X))?
                .is_hidden(),
            name != "overview"
        );
    }
    Ok(())
}

#[test]
fn a_single_title_must_not_relabel_distinct_unit_groups() -> Result<()> {
    use lichtung_plot::formatting::{NumericUnit, NumericUnitPlacement};
    let measured = |unit| -> Result<_> {
        let format = NumericFormat::default()
            .unit(Some(NumericUnit::new(unit, NumericUnitPlacement::Shared)))?;
        Ok(weather().y_label("Measurement").y_tick_format(format))
    };
    let page = Canvas::grid(2, 2)?
        .size(900, 650)
        .panel(0, 0, measured("°C")?)?
        .panel(0, 1, measured("°C")?)?
        .panel(1, 0, measured("mm")?)?
        .panel(1, 1, measured("mm")?)?
        .range_group(AxisRef::Y, [(0, 0), (0, 1)])?
        .range_group(AxisRef::Y, [(1, 0), (1, 1)])?
        .collect_axis_titles(CollectAxes::Y)?;
    let report = page.layout_report()?;
    assert_eq!(report.axis_collections().len(), 2);
    for row in [0, 1] {
        let group = report
            .axis_collections()
            .iter()
            .find(|group| group.owner() == &PanelPath::from((row, 0)))
            .unwrap();
        assert_eq!(
            group.members(),
            &[PanelPath::from((row, 0)), PanelPath::from((row, 1))]
        );
        assert_eq!(group.kind(), AxisCollectionKind::Title);
    }
    let error = page
        .y_label("Temperature (°C)")
        .layout_report()
        .expect_err("one total title would relabel rainfall")
        .to_string();
    assert!(
        error.contains("groups 0 and 1") && error.contains('Y') && error.contains("units"),
        "{error}"
    );
    Ok(())
}
