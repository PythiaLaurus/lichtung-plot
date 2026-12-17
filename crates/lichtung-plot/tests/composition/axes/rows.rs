use super::{panel_tick_hit, rulers, tick_positions};
use lichtung_plot::{
    composition::Placement,
    coordinates::{
        Axis, AxisOptions, AxisRef, AxisSide, AxisTick, GridLines, MajorTicks, MinorTicks,
        SecondaryAxis, Ticks,
    },
    data::{KeyValues, RawKey, RawKeyValues, SourceRows},
    elements::{ElementRole, MemberKey, PickFrame, ViewTarget},
    layout::{PanelPath, RectRef},
    output::Format,
    Canvas, CategoryValues, NumericValues, Plot, Result,
};

fn stages() -> Result<CategoryValues> {
    CategoryValues::new("stage", ["base", "part", "base", "total"])?.with_key_values(
        KeyValues::Raw(RawKeyValues::new(
            "stage",
            [true.into(), 7.into(), true.into(), 9.into()],
        )?),
    )
}

fn check_rows(
    frame: &PickFrame,
    role: ElementRole,
    keys: &[RawKey],
    rows: &[usize],
    reversed: bool,
) -> Result<()> {
    let area = frame
        .output()
        .layout_report()?
        .rect(&RectRef::plot_area((0, 0)))?;
    let spine = rulers(frame.output().layout_report()?)
        .iter()
        .find(|n| n.owner() == &PanelPath::from((0, 1)))
        .unwrap()
        .children()[0]
        .allocated();
    let marks: Vec<_> = frame
        .elements()
        .iter()
        .filter(|e| e.role() == role)
        .collect();
    assert_eq!(marks.len(), rows.len());
    for (mark, row) in marks.iter().zip(rows) {
        assert_eq!(mark.source_rows().unwrap().as_slice(), [*row]);
    }
    let mut previous = if reversed { 0. } else { 1. };
    for (i, key) in keys.iter().enumerate() {
        let mark = marks[if role == ElementRole::Point && i > 0 {
            i + 1
        } else {
            i
        }];
        if role == ElementRole::Bar {
            assert_eq!(mark.member_key(), Some(&MemberKey::stage(key.clone())?));
        }
        let bounds = mark.visible_bounds().unwrap();
        let f = (bounds.top() + bounds.height() / 2. - area.top()) / area.height();
        assert!(if reversed { f > previous } else { f < previous });
        previous = f;
        let hit = panel_tick_hit(
            frame,
            (0, 1),
            (spine.left() - 2., spine.top() + spine.height() * f),
            1.,
        )?;
        assert_eq!(hit.category_key(), Some(key));
        assert_eq!(hit.source_index(), i);
        assert!(hit.numeric_operand().is_none());
    }
    Ok(())
}

#[test]
fn waterfall_repeated_stage_slots_exclude_both_totals() -> Result<()> {
    let y = Axis::from_panel((0, 0), AxisRef::Y);
    for reversed in [false, true] {
        let source = Plot::waterfall(stages()?, NumericValues::new("v", [1., -2., 3., 1.]), 2.)
            .source_rows(SourceRows::new([98, 3, 12, 7])?)
            .x_reversed(true)
            .axis_in(
                ViewTarget::each(),
                AxisRef::Y,
                AxisOptions::new().reversed(reversed),
            )?
            .component(GridLines::major(&Axis::from_panel(
                PanelPath::root(),
                AxisRef::Y,
            )))?;
        let frame = Canvas::grid(1, 2)?
            .size(960, 420)
            .panel(0, 0, source)?
            .panel(0, 1, &y)?
            .render_for_picking()?;
        check_rows(
            &frame,
            ElementRole::Bar,
            &[true.into(), 7.into(), true.into(), 9.into()],
            &[98, 3, 12, 7],
            reversed,
        )?;
        let totals: Vec<_> = frame
            .elements()
            .iter()
            .filter(|e| e.role() == ElementRole::DataLabel)
            .collect();
        assert_eq!(totals.len(), 2);
        for (label, level) in totals.iter().zip(["base", "terminal"]) {
            assert_eq!(label.member_key(), Some(&MemberKey::level(level)?));
            assert!(label.source_rows().is_none());
        }
        assert!(
            totals[0].visible_bounds().unwrap().left() > totals[1].visible_bounds().unwrap().left()
        );
        let frozen = frame
            .output()
            .compose([Placement::boxed(Ticks::major(&y), (10., 10., 140., 320.))?])?;
        let svg = frozen.output().encode(Format::svg().preserve_text(true))?;
        let ys = tick_positions(&svg, false);
        let expected = if reversed {
            [40., 120., 200., 280.]
        } else {
            [280., 200., 120., 40.]
        };
        for (y, want) in ys.last_chunk::<4>().unwrap().iter().zip(expected) {
            assert!((y - want).abs() < 0.01, "{ys:?}");
        }
        assert_eq!(
            std::str::from_utf8(&svg)
                .unwrap()
                .matches(">Base</text>")
                .count(),
            6
        );
    }
    Ok(())
}

#[test]
fn beeswarm_keeps_packed_input_slots_and_directed_bands() -> Result<()> {
    let y = Axis::from_panel((0, 0), AxisRef::Y);
    let x = Axis::from_panel(PanelPath::root(), AxisRef::X);
    let source = Plot::beeswarm(stages()?, NumericValues::new("v", [1., -2., 3., 1.]))
        .source_rows(SourceRows::new([98, 3, 12, 7])?)
        .x_limits(-3., 4.)
        .x_reversed(true)
        .x_minor_ticks(MinorTicks::positions([1.5])?)
        .component(Ticks::minor(&x))?;
    let frame = Canvas::grid(1, 2)?
        .size(960, 420)
        .panel(0, 0, source)?
        .panel(0, 1, &y)?
        .render_for_picking()?;
    check_rows(
        &frame,
        ElementRole::Point,
        &[true.into(), 7.into(), 9.into()],
        &[12, 98, 3, 7],
        false,
    )?;
    let xs: Vec<_> = frame
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Point)
        .map(|e| e.visible_bounds().unwrap().left())
        .collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2]);
    let minor = Ticks::minor(&Axis::from_panel((0, 0), AxisRef::X));
    let frozen = frame
        .output()
        .compose([Placement::boxed(minor, (20., 25., 490., 90.))?])?;
    let svg = frozen.output().encode(Format::svg())?;
    assert!((tick_positions(&svg, true).last().unwrap() - 175.).abs() < 0.01);
    Ok(())
}

#[test]
fn row_plot_secondary_grid_uses_the_supplier_direction() -> Result<()> {
    let reference = AxisRef::secondary(AxisSide::Top, 0);
    let s = Axis::from_panel((0, 0), reference.clone());
    let source = Plot::waterfall(stages()?, NumericValues::new("v", [1., -2., 3., 1.]), 2.)
        .secondary_axis(
            SecondaryAxis::independent(AxisSide::Top).options(
                AxisOptions::new()
                    .limits(0., 10.)?
                    .reversed(true)
                    .major(MajorTicks::exact([AxisTick::new(2., "two")]))?,
            )?,
        )?;
    let target = Plot::beeswarm(stages()?, NumericValues::new("v", [1., -2., 3., 1.]))
        .component(GridLines::major(&s))?
        .component(&s)?;
    let out = Canvas::grid(1, 2)?
        .size(1080, 440)
        .panel(0, 0, source)?
        .panel(0, 1, target)?
        .render()?;
    let area = out.layout_report()?.rect(&RectRef::plot_area((0, 1)))?;
    let frozen = out.compose([Placement::boxed(s, (10., 10., 480., 100.))?])?;
    let svg = frozen.output().encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert_eq!(text.matches(">two</text>").count(), 3);
    let doc = roxmltree::Document::parse(text).unwrap();
    let grid = doc
        .descendants()
        .rfind(|n| n.attribute("id").is_some_and(|id| id.ends_with("-grid")))
        .unwrap();
    let xs = tick_positions(&svg[grid.range()], true);
    assert_eq!(xs.len(), 1);
    assert!((xs[0] - area.left() - area.width() * 0.8).abs() < 0.01);
    Ok(())
}

#[test]
fn mounted_grid_uses_each_facet_secondary_axis_and_freezes_its_direction() -> Result<()> {
    use lichtung_plot::{
        coordinates::AxisValue,
        layout::{FacetSpec, InkExtent, PaintRole},
    };
    let secondary = AxisRef::secondary(AxisSide::Top, 0);
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [1., 2., 2., 1.]),
    )
    .facet(FacetSpec::column(CategoryValues::new(
        "key",
        ["a", "a", "b", "b"],
    )?))
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top).options(
            AxisOptions::new()
                .limits(0., 10.)?
                .major(MajorTicks::exact([AxisTick::new(2., "tag")]))?,
        )?,
    )?
    .axis_in(
        ViewTarget::panel(PanelPath::root().facet("b")),
        secondary.clone(),
        AxisOptions::new().reversed(true),
    )?
    .component(GridLines::major(&Axis::from_panel(
        PanelPath::root(),
        secondary.clone(),
    )))?
    .component(GridLines::major(
        &Axis::left((0., 1.))?.options(AxisOptions::new().visible(false)),
    ))?;
    let out = Canvas::grid(1, 1)?
        .panel(0, 0, plot)?
        .size(1120, 500)
        .render()?;
    let report = out.layout_report()?;
    for (key, fraction) in [("a", 0.2), ("b", 0.8)] {
        let owner = PanelPath::from((0, 0)).facet(key);
        let area = report.rect(&RectRef::plot_area(owner.clone()))?;
        let grid = report
            .paint_order()
            .iter()
            .find(|batch| batch.owner() == &owner && batch.role() == PaintRole::Grid)
            .unwrap();
        let InkExtent::Bounds(ink) = grid.ink() else {
            panic!("missing facet grid")
        };
        assert!((ink.left() + ink.width() / 2. - area.left() - fraction * area.width()).abs() < 1.);
        let ruler = Axis::from_panel(owner, secondary.clone());
        let copy = super::copy_axis(&out, ruler, 500., 90.)?;
        let hit = super::copied_tick(&copy, (500. * fraction, 45.), 46.)?;
        assert_eq!(hit.axis(), &secondary);
        assert_eq!(hit.value(), Some(&AxisValue::Numeric(2.)));
    }
    Ok(())
}

#[test]
fn live_facet_supplies_the_selected_mounts_ticks_grid_and_rail() -> Result<()> {
    use super::super::canvases::{nodes_by_role, rail_tick};
    use lichtung_plot::{
        coordinates::{AxisValue, TickGeneration},
        layout::{FacetCell, FacetScales, FacetSpec, LayoutRole, PositionComponent as P},
    };
    use std::sync::{Arc, Mutex};

    // Encode the actual supplier span in the tick so the first mount,
    // the receiving track and preliminary measurements are distinguishable.
    let calls = Arc::new(Mutex::new(Vec::new()));
    let spans = Arc::clone(&calls);
    let keys = RawKeyValues::new("id", ["1".into(), "1".into(), 1.into(), 1.into()])?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 1000., 0., 1000.]),
        NumericValues::new("y", [0., 1., 0., 1.]),
    )
    .facet(
        FacetSpec::column(
            CategoryValues::new("id", ["a", "a", "b", "b"])?
                .with_key_values(KeyValues::Raw(keys))?,
        )
        .scales(FacetScales::FreeX),
    )
    .x_limits(0., 1000.)
    .x_tick_generation(TickGeneration::function(move |ctx| {
        if ctx.owner().facet_cell() == Some(&FacetCell::single(1)) {
            spans.lock().unwrap().push(ctx.span());
            Ok(vec![ctx.span()].into())
        } else {
            Ok(vec![50.].into())
        }
    }));
    let nested = Canvas::grid(1, 1)?
        .panel(0, 0, plot)?
        .name_panel(0, 0, "study")?;
    let page = Canvas::split([P::fraction(0.38)?], [P::fraction(0.56)?])?
        .size(1900, 890)
        .panel(0, 0, &nested)?
        .panel(0, 1, &nested)?
        .name_panel(0, 1, "wide")?;
    let path = PanelPath::from("wide").panel_named("study").facet(1);
    let axis = Axis::from_panel(&path, AxisRef::X);
    page.render()?;
    let expected = std::mem::take(&mut *calls.lock().unwrap());
    let target = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .component(&axis)?
    .component(GridLines::major(&axis))?
    .component(GridLines::major(
        &Axis::left((0., 1.))?.options(AxisOptions::new().visible(false)),
    ))?;
    let frame = page
        .panel(1, 0, Ticks::major(&axis))?
        .panel(1, 1, target)?
        .render_for_picking()?;
    let report = frame.output().layout_report()?;
    let value = report.rect(&RectRef::plot_area(path))?.width();
    let narrow = PanelPath::from((0, 0)).panel(0, 0).facet(1);
    assert!(value > report.rect(&RectRef::plot_area(narrow))?.width());
    assert!(expected.contains(&value));
    let fraction = value / 1000.;
    super::assert_borrowed_grid(report, fraction, fraction)?;
    let spines = nodes_by_role(report, LayoutRole::AxisSpine);
    assert_eq!(spines.len(), 2);
    for spine in spines {
        let s = spine.allocated();
        let tick = rail_tick(
            &frame,
            spine.owner(),
            (s.left() + fraction * s.width(), s.top() + 2.),
        )?;
        assert_eq!(tick.value(), Some(&AxisValue::Numeric(value)));
    }
    assert_eq!(*calls.lock().unwrap(), expected);
    Ok(())
}

#[test]
fn live_secondary_requires_an_occupied_cross_and_uses_its_local_settings() -> Result<()> {
    use lichtung_plot::{coordinates::AxisValue, layout::FacetSpec};
    let second = AxisRef::secondary(AxisSide::Top, 0);
    let source = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [1., 2., 2., 1.]),
    )
    .facet(FacetSpec::grid(
        CategoryValues::new("r", ["N", "N", "S", "S"])?,
        CategoryValues::new("c", ["a", "a", "b", "b"])?,
    )?)
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Top)
            .options(AxisOptions::new().limits(0., 10.)?.visible(false))?,
    )?
    .axis_in(
        ViewTarget::facet(("S", "b")),
        second.clone(),
        AxisOptions::new()
            .visible(true)
            .reversed(true)
            .major(MajorTicks::exact([AxisTick::new(2., "local")]))?,
    )?;
    let anchor = PanelPath::from((0, 0));
    let key = anchor.clone().facet(("S", "b"));
    let page = |path: PanelPath| {
        Canvas::grid(2, 1)?
            .size(1060, 1160)
            .panel(1, 0, Axis::from_panel(path, second.clone()))?
            .panel(0, 0, &source)
    };
    for path in [
        anchor.clone(),
        anchor.facet(("N", "b")),
        key.clone().facet("b"),
    ] {
        let err = page(path)?.preflight().unwrap_err().to_string();
        assert!(
            err.contains("Axis::from_panel") && err.contains("facet"),
            "{err}"
        );
    }
    let frame = page(key.clone())?.render_for_picking()?;
    let out = frame.output();
    let spine = rulers(out.layout_report()?)[1].children()[0].allocated();
    let hit = panel_tick_hit(
        &frame,
        (1, 0),
        (spine.left() + 0.8 * spine.width(), spine.top() - 2.),
        1.5,
    )?;
    assert_eq!(hit.value(), Some(&AxisValue::Numeric(2.)));
    let copy = super::copy_axis(out, Axis::from_panel(key, second), 500., 90.)?;
    assert_eq!(hit, super::copied_tick(&copy, (400., 45.), 46.)?);
    Ok(())
}

#[test]
fn facet_grids_filter_before_default_replacement_and_reproject_sibling_ticks() -> Result<()> {
    use lichtung_plot::layout::{ComponentOptions, FacetSpec, InkExtent, PaintRole};
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 10., 0., 10., 0., 10., 0., 10.]),
        NumericValues::new("y", [0., 1., 0., 1., 0., 1., 0., 1.]),
    )
    .x_limits(0., 10.)
    .x_ticks(vec![(4., "four".into())])
    .facet(FacetSpec::column(CategoryValues::new(
        "tag",
        [
            "host", "host", "hidden", "hidden", "category", "category", "default", "default",
        ],
    )?))
    .axis_in(
        ViewTarget::facet("hidden"),
        AxisRef::X,
        AxisOptions::new().reversed(true),
    )?
    .component(GridLines::major(
        &Axis::left((0., 1.))?.options(AxisOptions::new().visible(false)),
    ))?;
    let path = |key: &str| PanelPath::root().facet(key);
    let hidden = GridLines::major(&Axis::top((0., 1.))?.options(AxisOptions::new().visible(false)));
    assert!(plot
        .clone()
        .component_with(
            &hidden,
            ComponentOptions::side(AxisSide::Top).target(ViewTarget::each())
        )
        .is_err());
    let bad = ViewTarget::members([path("host"), path("missing")])?;
    assert!(plot.clone().component_with(&hidden, bad).is_err());
    let target = ViewTarget::members([path("host"), path("hidden"), path("host")])?;
    let selected = plot.clone().component_with(hidden, target.clone())?;
    let view = selected.get_components().get(1).unwrap();
    assert_eq!(view.get_target(), Some(&target));
    let groups = Axis::top(RawKeyValues::new("group", [1.into(), "1".into()])?)?;
    let plot = plot
        .component(view)?
        .component_with(GridLines::major(&groups), path("category"))?
        .component_with(
            GridLines::major(&Axis::from_panel(path("hidden"), AxisRef::X)),
            ViewTarget::facet("host"),
        )?;
    let out = plot.size(1820, 540).render()?;
    let report = out.layout_report()?;
    let batch = |owner: &PanelPath| {
        report
            .paint_order()
            .iter()
            .find(|b| b.owner() == owner && b.role() == PaintRole::Grid)
    };
    assert!(batch(&path("hidden")).is_none_or(|b| !matches!(b.ink(), InkExtent::Bounds(_))));
    for (key, lo, hi) in [
        ("host", 0.6, 0.6),
        ("category", 0.25, 0.75),
        ("default", 0.4, 0.4),
    ] {
        let owner = path(key);
        let area = report.rect(&RectRef::plot_area(owner.clone()))?;
        let grid = batch(&owner).unwrap();
        if key != "default" {
            assert!(grid.clips().contains(&area));
        }
        let InkExtent::Bounds(ink) = grid.ink() else {
            panic!("missing grid on {key}")
        };
        let line = |f| area.left() + f * area.width();
        assert!((ink.left() - line(lo)).abs() < 1., "{key}");
        assert!((ink.left() + ink.width() - line(hi)).abs() < 1., "{key}");
    }
    Ok(())
}
