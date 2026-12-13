use lichtung_plot::{
    coordinates::AxisScale,
    data::{Duration, DurationUnit, DurationValues, SourceRows},
    elements::{Element, ElementEdit, ElementQuery, ElementRole, Layer, LayerSlot},
    layout::PanelPath,
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::{ScaleChannel, ScaleShare, SizeScale},
    style::{LinePattern, Paint, Stroke},
    Canvas, Color, NumericValues, Plot,
};

fn recipe_toml(recipe: &Recipe) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("recipe.toml");
    recipe.write(&path).expect("write recipe");
    std::fs::read_to_string(path).expect("read toml")
}

fn read_toml(toml: &str) -> lichtung_plot::Result<Recipe> {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("recipe.toml");
    std::fs::write(&path, toml).expect("write toml");
    Recipe::read(&path)
}

#[test]
fn portable_row_id_override_follows_the_reordered_point() -> lichtung_plot::Result<()> {
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2., 3.]),
        NumericValues::new("y", [2., 4., 6.]),
    )
    .source_rows(SourceRows::new([17, 42, 71])?)
    .size(480, 320);
    let point = plot.element_ref(
        ElementQuery::children(&plot.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let recipe = plot
        .edit_elements([point.row_id(42)], [ElementEdit::point_size(18.)?])?
        .get_recipe()?;
    let toml = recipe_toml(&recipe);
    assert!(
        toml.contains("row_id = 42") && !toml.to_lowercase().contains("instance"),
        "{toml}"
    );
    let recipe = read_toml(&toml)?;
    let bind = |ids| -> lichtung_plot::Result<_> {
        recipe.build_with(
            &Bindings::new()
                .bind("x", NumericValues::new("x", [3., 1., 2.]))?
                .bind("y", NumericValues::new("y", [6., 2., 4.]))?
                .bind("source_rows", SourceRows::new(ids)?)?,
        )
    };
    let RecipeFigure::Scatter(rebuilt) = bind([71, 17, 42])? else {
        panic!("expected scatter")
    };
    let point = rebuilt.element_ref(
        ElementQuery::children(&rebuilt.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let out = rebuilt.render()?;
    let width = |slot| -> lichtung_plot::Result<_> {
        Ok(out.drawn_element(&point.row_slot(slot))?.width())
    };
    assert!(width(2)? > width(1)? && width(1)?.to_bits() == width(0)?.to_bits());
    let err = bind([71, 17, 99])
        .err()
        .expect("edited row missing")
        .to_string();
    assert!(
        err.contains("row_id 42 does not exist in rebound source_rows"),
        "{err}"
    );
    Ok(())
}

#[test]
fn duration_unit_and_dash_gap_paint_roundtrip_and_dag_rejects_reserved_base() {
    let durs = DurationValues::nullable(
        "elapsed",
        DurationUnit::Millisecond,
        [
            Some(Duration::from_units(10, DurationUnit::Millisecond).expect("d0")),
            Some(Duration::from_units(25, DurationUnit::Millisecond).expect("d1")),
        ],
    )
    .expect("duration col");
    let ys = NumericValues::new("y", [1.0, 3.0]);
    let plot = Plot::scatter(durs, ys);
    let toml = recipe_toml(&plot.get_recipe().expect("capture"));
    assert!(
        toml.contains("x_duration_unit = \"ms\""),
        "DurationUnit lost in recipe:\n{toml}"
    );

    // Reserved [sources.base] is rejected during composition admission.
    let bad_dag = r#"recipe_version = "0.5.0"
placements = []
base.text = { title = "t", body = "hello" }
sources.base.text = { title = "t", body = "clash" }"#;
    let base_err = read_toml(bad_dag).expect_err("reserved base").to_string();
    assert!(
        base_err.contains("sources key \"base\" is reserved"),
        "{base_err}"
    );

    // Extraneous keys in AxisScale recipes are rejected.
    let bad_scale = r#"recipe_version = "0.5.0"
[bindings.x]
[bindings.y]
[plot]
kind = "scatter"
input.xy = { x = { binding = "x" }, y = { binding = "y" } }
axes.x.scale = { kind = "log", base = 10.0, linear_width = 1.0 }"#;
    let scale_err = read_toml(bad_scale)
        .expect_err("extraneous AxisScale field")
        .to_string();
    assert!(
        scale_err.contains("unexpected field \"linear_width\"")
            && scale_err.contains("axis scale kind \"log\""),
        "{scale_err}"
    );

    // DashPattern::gap_paint survives recipe capture.
    let pat = LinePattern::dashes([6.0, 4.0], 0.0)
        .expect("dash")
        .gap_paint(Paint::solid(Color::rgb(255, 0, 0)));
    let stroke = Stroke::new(Color::rgb(0, 0, 255), 2.5)
        .expect("stroke")
        .pattern(pat);
    let layer = Layer::new([Element::line().stroke(stroke)])
        .x(NumericValues::new("x", [0.0, 1.0]))
        .expect("x")
        .y(NumericValues::new("y", [0.0, 1.0]))
        .expect("y");
    let p_gap = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .add(layer)
    .expect("add");
    let gap_toml = recipe_toml(&p_gap.get_recipe().expect("recipe"));
    assert!(
        gap_toml.contains("gap_paint"),
        "gap_paint lost:\n{gap_toml}"
    );

    // Canvas full share rejects incompatible Area vs Radius size scales.
    let p1 = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_size(
        NumericValues::new("s", [1.0, 5.0]),
        SizeScale::area(2.0, 8.0).expect("area"),
    );
    let p2 = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_size(
        NumericValues::new("s", [1.0, 10.0]),
        SizeScale::radius(2.0, 8.0).expect("radius"),
    );
    let canvas_err = Canvas::grid(1, 2)
        .expect("grid")
        .panel(0, 0, p1)
        .expect("p0")
        .panel(0, 1, p2)
        .expect("p1")
        .scale_group_channel_with(
            ScaleShare::Full,
            ScaleChannel::PointSize,
            [PanelPath::from((0, 0)), PanelPath::from((0, 1))],
        );
    assert!(
        canvas_err.is_err(),
        "full share of Area and Radius must fail"
    );
}

#[test]
fn domain_frame_hole_clip_isoline_split_mesh_boundary_and_grid_order() {
    use lichtung_plot::coordinates::{CoordinateFrame, CoordinateGrid, Coordinates, Domain2D};
    let dom = Domain2D::polygon(
        vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        vec![vec![[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]]],
    )
    .expect("polygon with hole");
    // Hole boundary stays in closed domain; strictly interior point is excluded.
    assert!(dom.contains([3.0, 5.0]));
    assert!(!dom.contains([5.0, 5.0]));

    let coords = Coordinates::affine([[1.0, 0.0], [0.0, 1.0]], [0.0, 0.0], Some(dom.clone()))
        .expect("affine")
        .frame(CoordinateFrame::Domain);
    assert!(coords.forward([5.0, 5.0]).is_err());

    let overlay_dom =
        Domain2D::polygon(vec![[1.0, 1.0], [9.0, 1.0], [5.0, 9.0]], Vec::new()).expect("tri");
    let overlay_grid = CoordinateGrid::new(
        Coordinates::affine([[1.0, 0.0], [0.0, 1.0]], [0.0, 0.0], Some(overlay_dom))
            .expect("ov affine"),
    )
    .name("tri")
    .frame(CoordinateFrame::Domain)
    .color(Color::rgb(20, 120, 40))
    .width(1.25)
    .expect("width");

    let plot = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 8.0, 9.0]),
        NumericValues::new("y", [1.0, 8.0, 2.0, 9.0]),
    )
    .coordinates(coords)
    .coordinate_grid(overlay_grid)
    .expect("grid")
    .size(500, 400);
    let svg = String::from_utf8(
        plot.encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(
        svg.contains("fill-rule=\"evenodd\""),
        "expected non-rectangular evenodd domain clipPath in SVG"
    );
    // Overlay grid roundtrips color & width in recipe.
    let toml = recipe_toml(&plot.get_recipe().expect("recipe"));
    assert!(toml.contains("width = 1.25"), "grid width missing:\n{toml}");
    let rebuilt_b = Bindings::new()
        .bind("x", NumericValues::new("x", [1.0, 2.0, 8.0, 9.0]))
        .expect("bx")
        .bind("y", NumericValues::new("y", [1.0, 8.0, 2.0, 9.0]))
        .expect("by");
    let rebuilt = read_toml(&toml)
        .expect("read")
        .build_with(&rebuilt_b)
        .expect("rebuild");
    assert!(matches!(rebuilt, RecipeFigure::Scatter(_)));

    // L-shaped triangulated mesh keeps real 6-vertex boundary loop (not 4-vertex bbox).
    let l_mesh = Coordinates::triangulated(
        vec![0.0, 2.0, 2.0, 1.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0],
        vec![[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]],
        vec![0.0, 2.0, 2.0, 1.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0],
    )
    .expect("L-mesh");
    let l_dom = l_mesh.domain().expect("domain");
    assert!(
        !l_dom.contains([1.75, 1.75]),
        "L-mesh concave cutout must be excluded"
    );
    assert!(l_dom.contains([0.5, 1.5]), "L-mesh arm must be included");

    // Multi-branch Domain2D roundtrips cleanly in recipe.
    let branches = Domain2D::branches(vec![
        Domain2D::rect((0.0, 1.0), (0.0, 1.0)).expect("b0"),
        Domain2D::rect((2.0, 3.0), (0.0, 1.0)).expect("b1"),
    ])
    .expect("branches");
    let b_coords = Coordinates::affine([[1.0, 0.0], [0.0, 1.0]], [0.0, 0.0], Some(branches))
        .expect("b_coords");
    let bp = Plot::scatter(
        NumericValues::new("x", [0.5, 2.5]),
        NumericValues::new("y", [0.5, 0.5]),
    )
    .coordinates(b_coords);
    let b_toml = recipe_toml(&bp.get_recipe().expect("b recipe"));
    assert!(
        b_toml.contains("kind = \"branches\""),
        "missing branches:\n{b_toml}"
    );
    let bb = Bindings::new()
        .bind("x", NumericValues::new("x", [0.5, 2.5]))
        .expect("bx")
        .bind("y", NumericValues::new("y", [0.5, 0.5]))
        .expect("by");
    assert!(read_toml(&b_toml).and_then(|r| r.build_with(&bb)).is_ok());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end integration test covering secondary, floating, breaks, roles, and axis_in"
)]
fn secondary_converted_validation_hidden_offset_roles_breaks_and_floating_options() {
    use lichtung_plot::coordinates::{
        AxisInterval, AxisOptions, AxisRef, AxisSide, AxisTick, FloatingAxis, MinorTicks,
        SecondaryAxis, TickGeneration, UnitTransform,
    };
    use lichtung_plot::formatting::{NumericOperand, NumericRole};
    use lichtung_plot::NumericFormat;
    use std::sync::{Arc, Mutex};

    // Reciprocal pole at 0 inside [-1, 1] must fail on render (even if axis is hidden!).
    let hidden_pole = Plot::line(
        NumericValues::new("x", [-1.0, 1.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .secondary_axis(
        SecondaryAxis::converted(
            AxisSide::Top,
            UnitTransform::reciprocal(1.0).expect("recip"),
        )
        .expect("sec")
        .visible(false),
    )
    .expect("attach");
    assert!(
        hidden_pole.encode(Format::svg()).is_err(),
        "reciprocal pole at 0 must fail even when secondary axis is hidden"
    );

    // Non-monotonic custom UnitTransform (x^2 on [-1, 1]) must fail.
    let non_mono = Plot::line(
        NumericValues::new("x", [-1.0, 1.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .secondary_axis(
        SecondaryAxis::converted(
            AxisSide::Top,
            UnitTransform::function(|x| Ok(x * x), |y| Ok(y.sqrt())),
        )
        .expect("sec"),
    )
    .expect("attach");
    assert!(
        non_mono.encode(Format::svg()).is_err(),
        "non-monotonic x^2 converted transform must fail"
    );

    // Hidden first right axis must NOT shift second visible right axis out of slot 0.
    let with_hidden = Plot::line(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 10.0]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 10.0)
            .expect("lim")
            .visible(false),
    )
    .expect("s0")
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 20.0)
            .expect("lim")
            .label("VisibleRight"),
    )
    .expect("s1")
    .size(520, 360)
    .encode(Format::svg())
    .expect("svg hidden");
    let only_visible = Plot::line(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 10.0]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 20.0)
            .expect("lim")
            .label("VisibleRight"),
    )
    .expect("s0")
    .size(520, 360)
    .encode(Format::svg())
    .expect("svg only");
    assert_eq!(
        with_hidden, only_visible,
        "hidden secondary axis must not shift visible secondary axis position"
    );

    // Exact NumericRole, distinct AxisRef identity, Log10 PowerOfTen operands, and Independent breaks.
    let seen: Arc<Mutex<Vec<(NumericRole, String, bool)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = Arc::clone(&seen);
    let spy = NumericFormat::default().set_function(move |ctx| {
        let role = ctx.role();
        let mut labels = Vec::new();
        for v in ctx.values() {
            let is_pow10 = matches!(v.operand(), NumericOperand::PowerOfTen { .. });
            let id = format!("{:?}", v.identity());
            seen_cb.lock().expect("lock").push((role, id, is_pow10));
            labels.push(format!("{:?}:{}", role, labels.len()));
        }
        Ok(lichtung_plot::formatting::NumericLabels::new(labels))
    });
    let sec_log = SecondaryAxis::independent(AxisSide::Right)
        .limits(1.0, 1000.0)
        .expect("lim")
        .scale(AxisScale::Log10)
        .expect("log10")
        .format(Some(spy.clone()))
        .minor_ticks(
            MinorTicks::log_subdivisions()
                .show_labels(true)
                .format(Some(spy.clone())),
        );
    let flt = FloatingAxis::at(AxisRef::Y, 5.0)
        .expect("flt")
        .name("mid")
        .generation(TickGeneration::exact_count(
            3,
            lichtung_plot::coordinates::TickSpace::Data,
        ))
        .format(Some(spy.clone()))
        .minor_ticks(
            MinorTicks::subdivisions(2)
                .expect("sub")
                .show_labels(true)
                .format(Some(spy)),
        )
        .tick_side_positive(false)
        .label_side_positive(false);
    let p_roles = Plot::line(
        NumericValues::new("x", [0.0, 10.0]),
        NumericValues::new("y", [0.0, 10.0]),
    )
    .secondary_axis(sec_log)
    .expect("sec")
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Left)
            .limits(0.0, 100.0)
            .expect("l")
            .breaks([AxisInterval::open(30.0, 70.0).expect("br")])
            .expect("breaks")
            .ticks(vec![
                AxisTick::new(0.0, "LOW"),
                AxisTick::new(100.0, "HIGH"),
            ]),
    )
    .expect("sec2")
    .floating_axis(flt)
    .expect("flt")
    .size(640, 420);
    let _ = p_roles.encode(Format::svg()).expect("render roles");
    let log = seen.lock().expect("lock");
    assert!(log
        .iter()
        .any(|(r, id, p10)| *r == NumericRole::SecondaryAxis && id.contains("Right") && *p10));
    assert!(log
        .iter()
        .any(|(r, id, _)| *r == NumericRole::SecondaryMinorAxis && id.contains("Right")));
    assert!(log
        .iter()
        .any(|(r, id, _)| *r == NumericRole::FloatingAxis && id.contains("mid")));
    assert!(log
        .iter()
        .any(|(r, id, _)| *r == NumericRole::FloatingMinorAxis && id.contains("mid")));

    // SecondaryAxis exact_ticks survive recipe roundtrip, and AxisOptions portable cross-variant fails.
    let p_exact = Plot::line(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 10.0)
            .expect("lim")
            .ticks(vec![AxisTick::new(2.0, "TWO"), AxisTick::new(8.0, "EIGHT")]),
    )
    .expect("sec")
    .axis_in(
        lichtung_plot::elements::ViewTarget::each(),
        AxisRef::X,
        AxisOptions::new()
            .limits(0.2, 0.8)
            .expect("w")
            .ticks(vec![AxisTick::new(0.2, "S"), AxisTick::new(0.8, "E")])
            .reversed(true),
    )
    .expect("axis_in");
    let ex_toml = recipe_toml(&p_exact.get_recipe().expect("rec"));
    assert!(
        ex_toml.contains("TWO") && ex_toml.contains("EIGHT"),
        "sec exact_ticks missing:\n{ex_toml}"
    );
    assert!(
        ex_toml.contains("reversed = true"),
        "axis_in reversed missing:\n{ex_toml}"
    );
    let ex_b = Bindings::new()
        .bind("x", NumericValues::new("x", [0.0, 1.0]))
        .expect("bx")
        .bind("y", NumericValues::new("y", [0.0, 1.0]))
        .expect("by");
    let RecipeFigure::Line(rebuilt_line) = read_toml(&ex_toml)
        .expect("read")
        .build_with(&ex_b)
        .expect("build")
    else {
        panic!("expected Line");
    };
    let s_svg = String::from_utf8(
        rebuilt_line
            .encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(
        s_svg.contains("TWO")
            && s_svg.contains("EIGHT")
            && s_svg.contains(">S<")
            && s_svg.contains(">E<")
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end integration test covering overlay inheritance, bare-side ambiguity, temporal axis_in, logit FreeY, and projected guides"
)]
fn overlay_inherits_full_axis_options_checks_bare_side_ambiguity_and_axis_in_temporal() {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, AxisValue, SecondaryAxis,
    };
    use lichtung_plot::data::{Date, DateValues};
    use lichtung_plot::elements::{Overlay, ViewTarget};
    use lichtung_plot::layout::FacetSpec;
    use lichtung_plot::CategoryValues;

    let temp = Plot::line(
        NumericValues::new("h", [0.0, 1.0, 2.0]),
        NumericValues::new("temp", [20.0, 23.0, 21.0]),
    )
    .y_limits(15.0, 25.0);
    let rain = Plot::line(
        NumericValues::new("h", [0.0, 1.0, 2.0]),
        NumericValues::new("rain", [0.0, 12.0, 5.0]),
    )
    .y_limits(0.0, 20.0)
    .y_reversed(true)
    .y_label("Rain (mm)")
    .y_ticks(vec![AxisTick::new(0.0, "DRY"), AxisTick::new(20.0, "WET")]);
    let combined = temp
        .overlay_with(rain, Overlay::default().y_axis(AxisSide::Right))
        .expect("overlay");
    let right0 = combined
        .get_secondary_axis(&AxisRef::secondary(AxisSide::Right, 0))
        .expect("auto-created right axis");
    assert_eq!(right0.get_options().window, Some((0.0, 20.0)));
    assert!(right0.get_options().reversed);
    assert_eq!(
        right0
            .get_options()
            .label
            .as_ref()
            .map(lichtung_plot::Text::as_str),
        Some("Rain (mm)")
    );
    assert_eq!(
        right0.get_options().exact_ticks.as_ref().map(Vec::len),
        Some(2)
    );

    // Second right axis makes bare AxisSide::Right ambiguous!
    let two_right = combined
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right))
        .expect("second right");
    let extra = Plot::line(
        NumericValues::new("h", [0.0, 1.0]),
        NumericValues::new("z", [1.0, 2.0]),
    );
    assert!(
        two_right
            .clone()
            .overlay_with(extra.clone(), Overlay::default().y_axis(AxisSide::Right))
            .is_err(),
        "bare AxisSide::Right must error when 2 right secondary axes exist"
    );
    assert!(
        two_right
            .overlay_with(
                extra,
                Overlay::default().y_axis(AxisRef::secondary(AxisSide::Right, 1)),
            )
            .is_ok(),
        "explicit AxisRef::secondary(Right, 1) must succeed"
    );

    // get_secondary_axis_in resolves facet-targeted axis_in overrides.
    let faceted = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0, 0.0, 1.0]),
        NumericValues::new("y", [1.0, 2.0, 3.0, 4.0]),
    )
    .facet(
        FacetSpec::wrap(
            CategoryValues::new("site", ["A", "A", "B", "B"]).expect("cat"),
            2,
        )
        .expect("wrap"),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 10.0)
            .expect("lim"),
    )
    .expect("sec")
    .axis_in(
        ViewTarget::facet("B"),
        AxisRef::secondary(AxisSide::Right, 0),
        AxisOptions::new().limits(0.0, 50.0).expect("limB"),
    )
    .expect("axis_in B");
    let in_b = faceted
        .get_secondary_axis_in(
            &PanelPath::root().facet("B"),
            &AxisRef::secondary(AxisSide::Right, 0),
        )
        .expect("get B");
    assert_eq!(in_b.get_options().window, Some((0.0, 50.0)));
    let in_a = faceted
        .get_secondary_axis_in(
            &PanelPath::root().facet("A"),
            &AxisRef::secondary(AxisSide::Right, 0),
        )
        .expect("get A");
    assert_eq!(in_a.get_options().window, Some((0.0, 10.0)));

    // Temporal axis_in rejects numeric window & accepts Date window + roundtrips cleanly.
    let d0 = Date::new(2025, 1, 1).expect("d0");
    let d1 = Date::new(2025, 1, 10).expect("d1");
    let d2 = Date::new(2025, 1, 20).expect("d2");
    let dates = DateValues::new("day", [d0, d1, d2]).expect("dates");
    let tp = Plot::line(dates, NumericValues::new("y", [1.0, 2.0, 3.0]));
    assert!(
        tp.clone()
            .axis_in(
                ViewTarget::each(),
                AxisRef::X,
                AxisOptions::new().limits(0.0, 10.0).expect("num"),
            )
            .is_err(),
        "numeric axis_in window on Date axis must fail"
    );
    let tp_ok = tp
        .axis_in(
            ViewTarget::each(),
            AxisRef::X,
            AxisOptions::new()
                .axis_limits(AxisValue::Date(d0), AxisValue::Date(d1))
                .expect("date win")
                .axis_ticks(vec![
                    AxisTick::new(AxisValue::Date(d0), "JAN1"),
                    AxisTick::new(AxisValue::Date(d1), "JAN10"),
                ])
                .expect("date ticks"),
        )
        .expect("date axis_in");
    let t_toml = recipe_toml(&tp_ok.get_recipe().expect("t recipe"));
    let t_b = Bindings::new()
        .bind("x", DateValues::new("day", [d0, d1, d2]).expect("dates"))
        .expect("bd")
        .bind("y", NumericValues::new("y", [1.0, 2.0, 3.0]))
        .expect("by");
    let RecipeFigure::Line(tp_rebuilt) = read_toml(&t_toml)
        .expect("read")
        .build_with(&t_b)
        .expect("build")
    else {
        panic!("expected Line");
    };
    let t_svg = String::from_utf8(
        tp_rebuilt
            .encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(t_svg.contains("JAN1") && t_svg.contains("JAN10"));

    // Raw f64 guide rejected on temporal x-axis.
    let bad_guide = Plot::line(
        DateValues::new("day", [d0, d1]).expect("d"),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .guide(lichtung_plot::elements::GuideSpec::vertical(1.0));
    assert!(bad_guide.encode(Format::svg()).is_err());

    // Independent secondary axis with Logit scale auto-pads strictly inside (0, 1),
    // and FreeY facets scope independent secondary bounds per facet cell.
    let prob_overlay = Plot::scatter(
        NumericValues::new("x", [10.0, 20.0, 10.0, 20.0]),
        NumericValues::new("p", [0.1, 0.2, 0.8, 0.9]),
    );
    let free_sec = Plot::scatter(
        NumericValues::new("x", [10.0, 20.0, 10.0, 20.0]),
        NumericValues::new("y", [10.0, 20.0, 10.0, 20.0]),
    )
    .facet(
        FacetSpec::wrap(
            CategoryValues::new("site", ["A", "A", "B", "B"]).expect("cat"),
            2,
        )
        .expect("wrap")
        .scales(lichtung_plot::layout::FacetScales::FreeY),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .scale(lichtung_plot::coordinates::AxisScale::logit())
            .expect("logit scale"),
    )
    .expect("logit sec")
    .overlay_with(
        prob_overlay,
        Overlay::split(CategoryValues::new("site", ["A", "A", "B", "B"]).expect("split"))
            .y_axis(AxisRef::secondary(AxisSide::Right, 0)),
    )
    .expect("overlay logit");
    let free_svg = String::from_utf8(
        free_sec
            .encode(Format::svg().preserve_text(true))
            .expect("logit free_y secondary must render without domain error")
            .to_vec(),
    )
    .expect("utf8");
    assert!(
        free_svg.contains("0.1") && free_svg.contains("0.8"),
        "expected facet-scoped logit ticks in:\n{free_svg}"
    );
    assert!(
        !free_svg.contains(">0.5<"),
        "FreeY facets should scope [0.1,0.2] and [0.8,0.9] independently without spanning 0.5"
    );

    // LineSpace::Projected guide renders under custom curvilinear coordinates.
    let curved_guide = Plot::scatter(
        NumericValues::new("u", [-1.0, 0.0, 1.0]),
        NumericValues::new("v", [0.0, 0.5, 1.0]),
    )
    .coordinates(
        lichtung_plot::coordinates::Coordinates::curvilinear_forward_only(
            lichtung_plot::coordinates::Domain2D::rect((-1.0, 1.0), (0.0, 1.0)).expect("rect"),
            |[u, v]| Ok([u, v + u * u]),
        )
        .expect("coords"),
    )
    .guide(
        lichtung_plot::elements::GuideSpec::segment(-0.5, 0.5, 0.5, 0.5)
            .space(lichtung_plot::elements::LineSpace::Projected),
    );
    let cg_svg = String::from_utf8(
        curved_guide
            .encode(Format::svg())
            .expect("projected guide under custom coordinates must render")
            .to_vec(),
    )
    .expect("utf8");
    assert!(cg_svg.contains("<svg"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end semantic test covering Phase 2 drawing, raster flip, frozen paint shift, host category/temporal coords, arrows, tiles, canvas placement, data roles, and member/geometry edits"
)]
fn drawing_raster_frozen_host_axes_arrows_tiles_canvas_roles_and_edits() {
    use lichtung_plot::coordinates::{AxisRef, AxisSide, SecondaryAxis, Transform2D};
    use lichtung_plot::data::{DataRole, Date, DateValues};
    use lichtung_plot::elements::{
        AngleUnit, ArcEnd, CurveShape, Element, ElementEdit, ElementRole, Layer, Path2D, PixelData,
    };
    use lichtung_plot::layout::Rect;
    use lichtung_plot::scales::{ColorChannel, SizeScale};
    use lichtung_plot::style::{
        ArrowEnds, ArrowHead, ArrowStyle, ColorStop, FillRule, LinePattern, Paint, PaintSpace,
        PointShape, Stroke,
    };
    use lichtung_plot::{Canvas, CategoryValues, Color};

    // 1. PixelData rejects non-finite present values while accepting None masks.
    assert!(PixelData::scalar(2, 1, [Some(1.0), Some(f64::NAN)]).is_err());
    assert!(PixelData::scalar(2, 1, [Some(f64::INFINITY), None]).is_err());
    assert!(PixelData::scalar(2, 1, [Some(1.0), None]).is_ok());

    // 2. PixelImage flips encoded PNG pixels under reversed x and y axes.
    let rgba = vec![
        255, 0, 0, 255, // top-left red
        0, 255, 0, 255, // top-right green
        0, 0, 255, 255, // bottom-left blue
        255, 255, 0, 255, // bottom-right yellow
    ];
    let pd = PixelData::rgba8(2, 2, rgba)
        .expect("rgba")
        .extent(0.0, 2.0, 0.0, 2.0)
        .expect("extent");
    let normal_svg = String::from_utf8(
        Plot::scatter(
            NumericValues::new("x", [0.0, 2.0]),
            NumericValues::new("y", [0.0, 2.0]),
        )
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(pd.clone()))
        .expect("add")
        .encode(Format::svg())
        .expect("svg")
        .to_vec(),
    )
    .expect("utf8");
    let flipped_horiz_svg = String::from_utf8(
        Plot::scatter(
            NumericValues::new("x", [0.0, 2.0]),
            NumericValues::new("y", [0.0, 2.0]),
        )
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .x_reversed(true)
        .add(Element::image(pd.clone()))
        .expect("add")
        .encode(Format::svg())
        .expect("svg")
        .to_vec(),
    )
    .expect("utf8");
    let flipped_vert_svg = String::from_utf8(
        Plot::scatter(
            NumericValues::new("x", [0.0, 2.0]),
            NumericValues::new("y", [0.0, 2.0]),
        )
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .y_reversed(true)
        .add(Element::image(pd))
        .expect("add")
        .encode(Format::svg())
        .expect("svg")
        .to_vec(),
    )
    .expect("utf8");
    let extract_png_uri = |svg: &str| -> String {
        let marker = "data:image/png;base64,";
        let start = svg.find(marker).expect("embedded png uri");
        let tail = &svg[start..];
        let end = tail.find('"').expect("closing quote");
        tail[..end].to_owned()
    };
    let u_norm = extract_png_uri(&normal_svg);
    let uri_horiz = extract_png_uri(&flipped_horiz_svg);
    let uri_vert = extract_png_uri(&flipped_vert_svg);
    assert_ne!(
        u_norm, uri_horiz,
        "reversed x-axis must flip PixelImage PNG"
    );
    assert_ne!(u_norm, uri_vert, "reversed y-axis must flip PixelImage PNG");
    assert_ne!(
        uri_horiz, uri_vert,
        "x-flip and y-flip must produce distinct PNGs"
    );

    // 3. Frozen nested user-space linear gradient translates when placed at a new anchor.
    let grad_rect = Element::rect(0.0, 0.0, 40.0, 20.0)
        .expect("rect")
        .fill(
            Paint::linear(
                (0.0, 0.0),
                (40.0, 0.0),
                vec![
                    ColorStop::new(0.0, Color::rgb(255, 0, 0)).expect("s0"),
                    ColorStop::new(1.0, Color::rgb(0, 0, 255)).expect("s1"),
                ],
            )
            .expect("lin")
            .space(PaintSpace::Coordinates(Box::new(Transform2D::local())))
            .expect("space"),
        )
        .name("grad_box")
        .expect("name");
    let src_plot = lichtung_plot::Drawing::new()
        .add(grad_rect)
        .expect("add")
        .size(120, 80);
    let src_out = src_plot.render().expect("render");
    let box_ref = src_plot
        .elements(ElementQuery::default().name("grad_box"))
        .expect("query")
        .into_iter()
        .next()
        .expect("grad_box ref");
    let drawn = src_out.drawn_element(&box_ref).expect("drawn");
    let placed_svg = String::from_utf8(
        lichtung_plot::Drawing::new()
            .add(
                Element::frozen(drawn)
                    .at((50.0, 30.0), Transform2D::local())
                    .expect("at"),
            )
            .expect("add frozen")
            .size(200, 120)
            .encode(Format::svg())
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(
        placed_svg.contains("x1=\"50\"") && placed_svg.contains("x2=\"90\""),
        "expected translated user-space gradient x1=50 x2=90 in:\n{placed_svg}"
    );

    // 4. Authored layer resolves category coordinates by host original key order (not local index 0)
    //    and renders Layer::text labels + exact host temporal Date coordinates.
    let bar_host = Plot::boxplot(
        CategoryValues::new("cat", ["Alpha", "Alpha", "Beta", "Beta", "Gamma", "Gamma"])
            .expect("host cats"),
        NumericValues::new("val", [8.0, 12.0, 18.0, 22.0, 28.0, 32.0]),
    );
    let cat_overlay = Layer::new([Element::point()])
        .x(CategoryValues::new("cat", ["Gamma", "Alpha"]).expect("ov cats"))
        .expect("x")
        .y(NumericValues::new("val", [30.0, 10.0]))
        .expect("y")
        .text(CategoryValues::new("lbl", ["LAST_CAT", "FIRST_CAT"]).expect("lbl"))
        .expect("text");
    let cat_svg = String::from_utf8(
        bar_host
            .add(cat_overlay)
            .expect("add")
            .size(480, 320)
            .encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    let x_of_text = |svg: &str, needle: &str| -> f64 {
        let pos = svg.find(needle).expect("needle in svg");
        let start = svg[..pos].rfind("<text ").expect("<text tag");
        let tag = &svg[start..pos];
        let x_attr = tag.find("x=\"").expect("x attr") + 3;
        let rest = &tag[x_attr..];
        let end = rest.find('"').expect("end quote");
        rest[..end].parse::<f64>().expect("f64 x")
    };
    assert!(
        x_of_text(&cat_svg, ">LAST_CAT<") > x_of_text(&cat_svg, ">FIRST_CAT<"),
        "Gamma must land to the RIGHT of Alpha using host original key order"
    );

    let d0 = Date::new(2025, 1, 1).expect("d0");
    let d1 = Date::new(2025, 1, 11).expect("d1");
    let d2 = Date::new(2025, 1, 21).expect("d2");
    let date_host = Plot::line(
        DateValues::new("day", [d0, d2]).expect("dates"),
        NumericValues::new("y", [0.0, 10.0]),
    )
    .add(
        Layer::new([Element::text("")])
            .x(DateValues::new("day", [d1]).expect("mid"))
            .expect("x")
            .y(NumericValues::new("y", [5.0]))
            .expect("y")
            .text(CategoryValues::new("t", ["MID_DATE"]).expect("t"))
            .expect("text"),
    )
    .expect("add date layer");
    let date_svg = String::from_utf8(
        date_host
            .encode(Format::svg().preserve_text(true))
            .expect("date svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(date_svg.contains(">MID_DATE<"));

    // 5. Cubic Bézier arrow uses true endpoint tangent (pointing DOWN at (100, 100), not diagonal chord)
    //    and Paint::Tile emits stroke-dasharray + gap_paint + portable recipe roundtrips cleanly.
    let cubic = Path2D::new()
        .move_to(0.0, 0.0)
        .expect("m")
        .cubic_to(100.0, 0.0, 100.0, 0.0, 100.0, 100.0)
        .expect("c");
    let dashed_tile_el = Element::rect(2.0, 2.0, 12.0, 12.0)
        .expect("tile rect")
        .stroke(
            Stroke::new(Color::rgb(10, 20, 30), 2.0)
                .expect("st")
                .pattern(LinePattern::MediumDash.gap_paint(Paint::Solid(Color::rgb(255, 200, 0)))),
        );
    let tile_paint = Paint::tile_element(dashed_tile_el, (16.0, 16.0)).expect("tile");
    let curve_el = Element::curve(
        (10.0, 10.0),
        (90.0, 10.0),
        CurveShape::new(0.4, 60.0, 5)
            .expect("cs")
            .square(true)
            .inflect(true)
            .space(lichtung_plot::elements::LineSpace::Data),
    )
    .expect("curve");
    let tile_plot = lichtung_plot::Drawing::new()
        .x_limits(0.0, 100.0)
        .y_limits(0.0, 100.0)
        .add(
            Element::path(cubic)
                .transform(Transform2D::local())
                .arrow(ArrowStyle::new(ArrowHead::Filled, ArrowEnds::End, 10.0, 6.0).expect("ar")),
        )
        .expect("cubic")
        .add(
            Element::rect(0.0, 0.0, 40.0, 40.0)
                .expect("rect")
                .fill(tile_paint),
        )
        .expect("tile rect")
        .add(curve_el)
        .expect("curve");
    let tile_svg =
        String::from_utf8(tile_plot.encode(Format::svg()).expect("svg").to_vec()).expect("utf8");
    assert!(
        tile_svg.contains("stroke-dasharray=") && tile_svg.contains("#FFC800"),
        "expected dashed tile stroke and gap_paint inside SVG pattern"
    );
    assert!(
        tile_svg.contains("97 90") && tile_svg.contains("103 90"),
        "expected cubic Bézier arrowhead aligned to vertical tangent (97,90)/(103,90)"
    );
    // Adding this sweep to its start loses precision before a reader can recover it.
    let arc = Path2D::arc(
        (0., 0.),
        116.,
        2_f64.powi(41),
        ArcEnd::sweep(-90.0002),
        AngleUnit::Degree,
    )
    .unwrap();
    let tile_plot = tile_plot
        .add_named(Element::path(arc.clone()), "arc")
        .unwrap();
    let tile_toml = recipe_toml(&tile_plot.get_recipe().expect("tile recipe"));
    assert!(
        tile_toml.contains("kind = \"tile\"")
            && tile_toml.contains("square = true")
            && tile_toml.contains("inflect = true")
            && tile_toml.contains("space = \"data\""),
        "missing tile/curve recipe fields:\n{tile_toml}"
    );
    let RecipeFigure::Drawing(rebuilt) = read_toml(&tile_toml)
        .expect("read tile")
        .build()
        .expect("rebuild tile/curve")
    else {
        panic!("expected drawing")
    };
    let layer = rebuilt.element_ref("arc").unwrap();
    let leaf = rebuilt.element_ref(ElementQuery::children(&layer)).unwrap();
    let snapshot = rebuilt.read_element(&leaf).unwrap();
    assert_eq!(snapshot.get_element().unwrap().get_path(), Some(&arc));

    // 6. Fill-rule-aware filled_area (same-winding concentric squares: EvenOdd subtracts hole, NonZero keeps outer)
    //    and SizeMode::Area rejects zero-area open path without reference_area.
    let outer = Path2D::rect(-2.0, -2.0, 4.0, 4.0).expect("outer");
    let inner = Path2D::rect(-1.0, -1.0, 2.0, 2.0).expect("inner");
    let eo_ring = outer
        .clone()
        .extend_path(&inner)
        .fill_rule(FillRule::EvenOdd);
    let nz_ring = outer.extend_path(&inner).fill_rule(FillRule::NonZero);
    assert!((eo_ring.filled_area() - 12.0).abs() < 1e-6);
    assert!((nz_ring.filled_area() - 16.0).abs() < 1e-6);

    let open_cross = Path2D::new()
        .move_to(-1.0, 0.0)
        .expect("m")
        .line_to(1.0, 0.0)
        .expect("l");
    let bad_area = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_shape(PointShape::Path(Box::new(open_cross.clone())))
    .point_size(
        NumericValues::new("s", [1.0, 4.0]),
        SizeScale::area(3.0, 8.0).expect("ss"),
    );
    assert!(bad_area.encode(Format::svg()).is_err());
    let ok_area = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_shape(PointShape::Path(Box::new(
        open_cross.reference_area(4.0).expect("ref_area"),
    )))
    .point_size(
        NumericValues::new("s", [1.0, 4.0]),
        SizeScale::area(3.0, 8.0).expect("ss"),
    );
    assert!(ok_area.encode(Format::svg()).is_ok());

    // 7. Canvas bare local Element in panel (0, 1) lands in the right column (not root (0, 0)).
    let left_panel = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    );
    let right_badge = Element::rect(0.0, 0.0, 20.0, 20.0)
        .expect("badge")
        .fill(Paint::Solid(Color::rgb(222, 33, 44)))
        .viewport(Rect::new(-5.0, -5.0, 30.0, 30.0).expect("vp"));
    let canvas_svg = String::from_utf8(
        Canvas::grid(1, 2)
            .expect("grid")
            .panel(0, 0, left_panel)
            .expect("p00")
            .panel(0, 1, right_badge)
            .expect("p01")
            .size(600, 300)
            .encode(Format::svg())
            .expect("canvas svg")
            .to_vec(),
    )
    .expect("utf8");
    let badge_pos = canvas_svg.find("#DE212C").expect("badge fill");
    let badge_path_start = canvas_svg[..badge_pos].rfind("d=\"M ").expect("d attr") + 5;
    let first_x: f64 = canvas_svg[badge_path_start..]
        .split_whitespace()
        .next()
        .expect("x tok")
        .parse()
        .expect("x f64");
    assert!(
        first_x > 250.0,
        "bare local Element in Canvas panel (0, 1) must land in right column; got x={first_x}"
    );

    // 8. Layer::text reports DataRole::Text (not Labels) and bumps DataRoleRef revision on rebind;
    //    arc_sweep reports DataRole::Sweep (not Stop).
    let text_layer = Layer::new([Element::text("")])
        .text(CategoryValues::new("t", ["a", "b"]).expect("t"))
        .expect("text");
    let text_infos = text_layer.data_roles();
    assert!(
        text_infos
            .iter()
            .all(|i| i.role() != Some(DataRole::Labels)),
        "Layer::text must report DataRole::Text, not Labels"
    );
    let rev_before = text_infos
        .iter()
        .find(|i| i.role() == Some(DataRole::Text))
        .expect("text info")
        .reference()
        .clone();
    let rev_after = text_layer
        .text(CategoryValues::new("t2", ["c", "d"]).expect("t2"))
        .expect("text2")
        .data_roles()
        .into_iter()
        .find(|i| i.role() == Some(DataRole::Text))
        .expect("text info 2")
        .reference()
        .clone();
    assert_ne!(
        rev_before, rev_after,
        "rebinding Layer::text must bump DataRoleRef revision"
    );

    let arc_sweep_layer = Layer::new([Element::arc()])
        .arc_sweep(
            NumericValues::new("cx", [0.0]),
            NumericValues::new("cy", [0.0]),
            NumericValues::new("r", [5.0]),
            NumericValues::new("st", [0.0]),
            NumericValues::new("sw", [90.0]),
            AngleUnit::Degree,
        )
        .expect("arc_sweep");
    let as_roles: Vec<DataRole> = arc_sweep_layer
        .data_roles()
        .iter()
        .filter_map(lichtung_plot::data::DataRoleInfo::role)
        .collect();
    assert!(as_roles.contains(&DataRole::Sweep) && !as_roles.contains(&DataRole::Stop));

    // 9. Member-selected (row_id) override on authored Layer changes rendered SVG output,
    //    and Waterfall bar_width edit updates rendered bar geometry.
    let authored_pts = Layer::new([Element::point().name("apts").expect("apts")])
        .x(NumericValues::new("x", [0.0, 1.0, 2.0]))
        .expect("x")
        .y(NumericValues::new("y", [0.0, 1.0, 2.0]))
        .expect("y")
        .source_rows(SourceRows::new([10, 20, 30]).expect("sr"))
        .expect("sr")
        .y_axis(AxisRef::secondary(AxisSide::Right, 0))
        .expect("ya");
    let host_ap = Plot::scatter(
        NumericValues::new("x", [0.0, 2.0]),
        NumericValues::new("y", [0.0, 2.0]),
    )
    .secondary_axis(
        SecondaryAxis::independent(AxisSide::Right)
            .limits(0.0, 4.0)
            .expect("lim"),
    )
    .expect("sec")
    .add(authored_pts)
    .expect("add");
    let added_ref = host_ap.element_ref(LayerSlot::Added(0)).expect("added 0");
    let apts_ref = host_ap
        .elements(ElementQuery::default().parent(added_ref).name("apts"))
        .expect("q")
        .into_iter()
        .next()
        .expect("apts ref");
    let host_edited = host_ap
        .clone()
        .edit_elements(
            [apts_ref.row_id(20)],
            [ElementEdit::point_color(ColorChannel::fixed(Color::rgb(
                255, 16, 128,
            )))],
        )
        .expect("edit row_id");
    let ap_svg =
        String::from_utf8(host_edited.encode(Format::svg()).expect("svg").to_vec()).expect("utf8");
    assert!(
        ap_svg.contains("#FF1080"),
        "authored Layer row_id(20) override must render #ff1080"
    );

    let wf = Plot::waterfall(
        CategoryValues::new("step", ["Start", "Gain", "Loss"]).expect("step"),
        NumericValues::new("delta", [10.0, 5.0, -3.0]),
        0.0,
    );
    let wf_prim = wf.element_ref(LayerSlot::Primary).expect("wf prim");
    let wf_bar = wf
        .elements(
            ElementQuery::default()
                .parent(wf_prim)
                .role(ElementRole::Bar),
        )
        .expect("wf q")
        .into_iter()
        .next()
        .expect("wf bar");
    let wf_narrow = wf
        .clone()
        .edit_elements([wf_bar], [ElementEdit::bar_width(0.2).expect("bw")])
        .expect("edit wf");
    assert_ne!(
        wf.encode(Format::svg()).expect("wf0"),
        wf_narrow.encode(Format::svg()).expect("wf1"),
        "Waterfall bar_width override must change rendered bar geometry"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end Phase 3 semantic verification of color spaces (22), adaptive stops, binned/diverging guides, bilinear 22a, and overlay scales"
)]
fn color_spaces_adaptive_stops_binned_guides_bilinear_22a_and_scale_consumers() {
    use lichtung_plot::elements::Overlay;
    use lichtung_plot::scales::{
        ColorChannel, ColorDomain, ColorExtremes, ColorLut, ColorSpace, ColorStop,
        ComponentColorScale, ContinuousColorScale, DivergingGradient, GamutPolicy, Normalization,
        SequentialGradient, TableSampling, TableShape,
    };
    use lichtung_plot::style::OpaqueColor;
    use lichtung_plot::CategoryValues;

    // 1. Negative-zero endpoints & HSLuv / HSL / HSV gamut validation.
    let c_black = OpaqueColor::rgb(0, 0, 0);
    let c_white = OpaqueColor::rgb(255, 255, 255);
    assert_eq!(c_black.mix(c_white, -0.0).expect("mix -0.0"), c_black);
    assert!(
        OpaqueColor::from_components(ColorSpace::Hsluv, [120.0, 0.5, 1.2], GamutPolicy::Error)
            .is_err(),
        "HSLuv lightness > 1 must fail under GamutPolicy::Error"
    );
    assert!(
        OpaqueColor::from_components(ColorSpace::Hsluv, [120.0, 0.5, -0.2], GamutPolicy::Error)
            .is_err(),
        "HSLuv lightness < 0 must fail under GamutPolicy::Error"
    );
    assert!(
        OpaqueColor::from_components(ColorSpace::Hsl, [120.0, -0.2, 0.5], GamutPolicy::Error)
            .is_err(),
        "negative HSL saturation must fail"
    );
    assert!(
        OpaqueColor::from_components(ColorSpace::Hsv, [120.0, -0.2, 0.5], GamutPolicy::Error)
            .is_err(),
        "negative HSV saturation must fail"
    );

    // 2. Single-pass 4-corner bilinear LUT interpolation avoids double RGB8 quantization error.
    //    Corners: (0,0)=0, (1,0)=1, (0,1)=0, (1,1)=1 in red? Better: (0,0)=0, (1,0)=3, (0,1)=0, (1,1)=3
    //    No — pick corners where 2-pass rounding diverges from exact 1-pass:
    //    r00=0, r10=1, r01=0, r11=1 gives 0.5*0.5 -> check tx=0.5, ty=0.5 with (0, 1, 1, 0):
    //    1-pass exact = 0.25*0 + 0.25*1 + 0.25*1 + 0.25*0 = 0.5 -> round(0.5) = 1.
    //    With (0, 2, 2, 1): top = round(1.5)=2, bot = round(1.0)=1, avg = round(1.5)=2;
    //    Wait: 1-pass exact = (0+2+2+1)/4 = 1.25 -> round(1.25) = 1! (2-pass gives 2!)
    let lut_quant = ColorLut::new(
        2,
        2,
        vec![
            Color::rgb(0, 0, 0),
            Color::rgb(2, 0, 0),
            Color::rgb(2, 0, 0),
            Color::rgb(1, 0, 0),
        ],
    )
    .expect("lut");
    let bilin_srgb = ComponentColorScale::table(lut_quant)
        .expect("table")
        .sampling(TableSampling::Bilinear)
        .expect("sampling")
        .space(ColorSpace::Srgb)
        .expect("space")
        .table_domains([
            Some(ColorDomain::exact(0.0, 1.0).expect("d0")),
            Some(ColorDomain::exact(0.0, 1.0).expect("d1")),
        ])
        .expect("domains");
    let mid_col = bilin_srgb
        .at(&[Some(0.5), Some(0.5)], None)
        .expect("at mid");
    assert_eq!(
        mid_col.red(),
        1,
        "single-pass bilinear exact (0+2+2+1)/4 = 1.25 must round to 1, not double-rounded 2"
    );

    // Zero jointly valid tuples with automatic domain must return Error::Data.
    let auto_table = ComponentColorScale::table(
        ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(0, 0, 0),
                Color::rgb(255, 0, 0),
                Color::rgb(0, 255, 0),
                Color::rgb(255, 255, 0),
            ],
        )
        .expect("lut"),
    )
    .expect("table");
    let col_a = [Some(1.0), None];
    let col_b = [None, Some(2.0)];
    assert!(
        auto_table.train_domains(&[&col_a, &col_b]).is_err(),
        "zero jointly valid tuples must fail automatic domain training"
    );

    // 3. Exact SequentialGradient::truncated & concat preserve per-segment spaces and avoid endpoint drift.
    let g_oklab = SequentialGradient::blend([c_black, c_white], ColorSpace::Oklab).expect("g");
    let g_trunc = g_oklab.truncated(0.15, 0.85).expect("trunc");
    for t in [0.0, 0.5, 1.0] {
        assert_eq!(
            g_trunc.at(t).expect("trunc at"),
            g_oklab.at(0.15 + 0.70 * t).expect("base at"),
            "truncated gradient must match G(lo + (hi - lo) * t) exactly at t={t}"
        );
    }
    let seg_srgb =
        SequentialGradient::blend([c_black, c_white], ColorSpace::Srgb).expect("seg srgb");
    let seg_oklab =
        SequentialGradient::blend([OpaqueColor::rgb(255, 0, 0), c_white], ColorSpace::Oklab)
            .expect("seg oklab");
    let joined =
        SequentialGradient::concat(&[(0.0, 0.5, seg_srgb.clone()), (0.5, 1.0, seg_oklab.clone())])
            .expect("concat");
    assert_eq!(
        joined.at(0.25).expect("left"),
        seg_srgb.at(0.5).expect("srgb mid"),
        "concat left half must preserve sRGB interpolation"
    );
    assert_eq!(
        joined.at(0.5).expect("seam"),
        OpaqueColor::rgb(255, 0, 0),
        "concat seam must preserve half-open jump to right segment start"
    );
    assert_eq!(
        joined.at(0.75).expect("right"),
        seg_oklab.at(0.5).expect("oklab mid"),
        "concat right half must preserve Oklab interpolation"
    );

    // 4. Oklab linear colorbar emits adaptive interior stops hitting Oklab midpoint #636363 (not sRGB #808080).
    let bw_scale = ContinuousColorScale::sequential(
        Some(SequentialGradient::blend([c_black, c_white], ColorSpace::Oklab).expect("bw")),
        Some(ColorDomain::exact(0.0, 1.0).expect("dom")),
    )
    .expect("bw scale");
    let hm_oklab = Plot::heatmap(
        CategoryValues::new("x", ["A", "B"]).expect("x"),
        CategoryValues::new("y", ["R1", "R1"]).expect("y"),
        NumericValues::new("v", [0.0, 1.0]),
    )
    .continuous_color_scale(bw_scale);
    let hm_oklab_svg =
        String::from_utf8(hm_oklab.encode(Format::svg()).expect("svg").to_vec()).expect("utf8");
    let stop_count = hm_oklab_svg.matches("<stop ").count();
    assert!(
        stop_count >= 5 && hm_oklab_svg.contains("#636363"),
        "Oklab black-to-white colorbar must emit adaptive interior stops including #636363 (got {stop_count} stops)"
    );

    // 5. Normalization::Binned renders discrete blocks, boundary labels, and under/over end caps
    //    through the shared continuous colorbar engine without failing validate_linear_gradient.
    let binned_norm = Normalization::binned([0.0, 2.0, 5.0, 10.0], false).expect("binned");
    let binned_scale = ContinuousColorScale::sequential(None, None)
        .expect("seq")
        .normalization(binned_norm)
        .expect("norm")
        .extremes(ColorExtremes::with(
            Some(Color::rgb(0, 0, 180)),
            Some(Color::rgb(180, 0, 0)),
            None,
        ));
    let hm_binned = Plot::heatmap(
        CategoryValues::new("x", ["A", "B", "C"]).expect("x"),
        CategoryValues::new("y", ["R1", "R1", "R1"]).expect("y"),
        NumericValues::new("v", [-1.0, 3.0, 12.0]),
    )
    .continuous_color_scale(binned_scale);
    let hm_binned_svg = String::from_utf8(
        hm_binned
            .encode(Format::svg().preserve_text(true))
            .expect("hm binned")
            .to_vec(),
    )
    .expect("utf8");
    for boundary in [">0<", ">2<", ">5<", ">10<"] {
        assert!(
            hm_binned_svg.contains(boundary),
            "binned Heatmap colorbar missing boundary label {boundary}"
        );
    }
    assert!(
        hm_binned_svg.contains("#0000B4") && hm_binned_svg.contains("#B40000"),
        "binned Heatmap colorbar must render under (#0000B4) and over (#B40000) end caps"
    );

    // 6. Diverging center under TwoSlope places tick label at exact normalized midpoint (0.5),
    //    not linear (center - lo)/(hi - lo) = 0.2.
    let div_grad = DivergingGradient::new([
        ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 255)).expect("s0"),
        ColorStop::new(0.5, OpaqueColor::rgb(240, 240, 240)).expect("s1"),
        ColorStop::new(1.0, OpaqueColor::rgb(255, 0, 0)).expect("s2"),
    ])
    .expect("div");
    let div_scale = ContinuousColorScale::diverging(
        20.0,
        Some(div_grad),
        Some(ColorDomain::exact(0.0, 100.0).expect("dom")),
    )
    .expect("div scale")
    .normalization(Normalization::two_slope(20.0).expect("ts"))
    .expect("norm");
    let hm_div = Plot::heatmap(
        CategoryValues::new("x", ["A", "B", "C"]).expect("x"),
        CategoryValues::new("y", ["R1", "R1", "R1"]).expect("y"),
        NumericValues::new("v", [0.0, 20.0, 100.0]),
    )
    .continuous_color_scale(div_scale);
    let hm_div_svg = String::from_utf8(
        hm_div
            .encode(Format::svg().preserve_text(true))
            .expect("hm div")
            .to_vec(),
    )
    .expect("utf8");
    let y_of = |needle: &str| -> f64 {
        let pos = hm_div_svg.find(needle).expect("label needle");
        let start = hm_div_svg[..pos].rfind("<text ").expect("text tag");
        let tag = &hm_div_svg[start..pos];
        let y_attr = tag.find("y=\"").expect("y attr") + 3;
        let rest = &tag[y_attr..];
        rest[..rest.find('"').expect("q")]
            .parse::<f64>()
            .expect("f64 y")
    };
    let y0 = y_of(">0<");
    let y20 = y_of(">20<");
    let y100 = y_of(">100<");
    let frac = (y20 - y0) / (y100 - y0);
    assert!(
        (frac - 0.5).abs() < 0.05,
        "TwoSlope vcenter=20 on [0,100] must place guide tick near normalized 0.5; got frac={frac:.3}"
    );

    // 7. ComponentColorScale recipe roundtrip (representative non-sRGB DisplayP3) + Circle clip + >24 cells + strict keys.
    let sc = ComponentColorScale::table(
        ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(20, 40, 60),
                Color::rgb(200, 40, 60),
                Color::rgb(20, 200, 60),
                Color::rgb(220, 220, 220),
            ],
        )
        .expect("lut"),
    )
    .expect("tbl")
    .space(ColorSpace::DisplayP3)
    .expect("sp")
    .shape(TableShape::Circle)
    .expect("circle")
    .labels([Some(String::new()), None])
    .expect("labels");
    let p = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_color(
        ColorChannel::components(
            [
                NumericValues::new("u", [0.0, 1.0]),
                NumericValues::new("v", [0.0, 1.0]),
            ],
            sc,
        )
        .expect("comp"),
    );
    let recipe = p.get_recipe().expect("recipe");
    let txt = recipe_toml(&recipe);
    let parsed = read_toml(&txt).expect("parse component recipe");
    let bindings = Bindings::new()
        .bind("x", NumericValues::new("x", [0.0, 1.0]))
        .expect("bx")
        .bind("y", NumericValues::new("y", [0.0, 1.0]))
        .expect("by")
        .bind("point_color_0", NumericValues::new("u", [0.0, 1.0]))
        .expect("bu")
        .bind("point_color_1", NumericValues::new("v", [0.0, 1.0]))
        .expect("bv");
    let RecipeFigure::Scatter(rebuilt) = parsed.build_with(&bindings).expect("build") else {
        panic!("expected scatter figure");
    };
    let svg =
        String::from_utf8(rebuilt.encode(Format::svg()).expect("svg").to_vec()).expect("utf8");
    assert!(
        svg.contains("clipPath") && svg.contains(" A "),
        "TableShape::Circle guide must emit circular SVG clipPath"
    );
    let bad_txt = txt.replace("kind = \"table\"", "kind = \"table\"\nmode = \"srgb_add\"");
    assert_ne!(bad_txt, txt, "expected kind = \"table\" in captured recipe");
    let bad_err = read_toml(&bad_txt)
        .expect_err("table ComponentColorScale must reject combine-only key `mode`")
        .to_string();
    assert!(
        bad_err.contains("unknown declaration field \"mode\""),
        "expected disallowed table scale field `mode` error, got: {bad_err}"
    );

    // TableSampling::Cells > 24 rows/cols without .min(24) truncation (26x26 = 676 cells).
    let mut big_entries = Vec::with_capacity(26 * 26);
    for j in 0..26_u8 {
        for i in 0..26_u8 {
            big_entries.push(Color::rgb(i * 9, j * 9, 120));
        }
    }
    let big_scale = ComponentColorScale::table(ColorLut::new(26, 26, big_entries).expect("26x26"))
        .expect("tbl")
        .sampling(TableSampling::Cells)
        .expect("cells");
    let big_p = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
    )
    .point_color(
        ColorChannel::components(
            [
                NumericValues::new("u", [0.0, 1.0]),
                NumericValues::new("v", [0.0, 1.0]),
            ],
            big_scale,
        )
        .expect("comp"),
    );
    let big_svg =
        String::from_utf8(big_p.encode(Format::svg()).expect("big svg").to_vec()).expect("utf8");
    assert!(
        big_svg.matches("<polygon ").count() >= 676 || big_svg.matches("<path ").count() >= 676,
        "26x26 Cells guide must emit all 676 cells without .min(24) truncation"
    );

    // 8. Overlaid layer preserves its own continuous_color_scale and surfaces PreparedRowColors errors.
    let ov_bad_scale = ContinuousColorScale::sequential(None, None)
        .expect("seq")
        .normalization(Normalization::log(10.0).expect("log"))
        .expect("log norm");
    let ov_bad = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("c", [-5.0, 2.0])))
    .continuous_color_scale(ov_bad_scale);
    let host_err = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .overlay_with(ov_bad, Overlay::default())
    .expect("overlay");
    assert!(
        host_err.encode(Format::svg()).is_err(),
        "overlay with Log color scale and negative value must return Error, not silently swallow"
    );

    let ov_green_grad = SequentialGradient::blend(
        [OpaqueColor::rgb(0, 200, 0), OpaqueColor::rgb(0, 250, 0)],
        ColorSpace::Srgb,
    )
    .expect("green");
    let ov_green = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [2.0, 3.0]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("c", [0.0, 1.0])))
    .continuous_color_scale(
        ContinuousColorScale::sequential(
            Some(ov_green_grad),
            Some(ColorDomain::exact(0.0, 1.0).expect("d")),
        )
        .expect("s"),
    );
    let host_red_grad = SequentialGradient::blend(
        [OpaqueColor::rgb(200, 0, 0), OpaqueColor::rgb(250, 0, 0)],
        ColorSpace::Srgb,
    )
    .expect("red");
    let host_ok = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("c", [0.0, 1.0])))
    .continuous_color_scale(
        ContinuousColorScale::sequential(
            Some(host_red_grad),
            Some(ColorDomain::exact(0.0, 1.0).expect("d")),
        )
        .expect("s"),
    )
    .overlay_with(ov_green, Overlay::default())
    .expect("overlay green");
    let dual_svg =
        String::from_utf8(host_ok.encode(Format::svg()).expect("dual svg").to_vec()).expect("utf8");
    assert!(
        dual_svg.contains("#C80000") && dual_svg.contains("#00C800"),
        "host (#C80000) and overlay (#00C800) must each retain their own continuous_color_scale"
    );
}

#[test]
fn drawn_selector_distinguishes_the_declaration_from_its_members() -> lichtung_plot::Result<()> {
    use lichtung_plot::{elements::DrawnSelector, CategoryValues};
    let sc = Plot::scatter(
        NumericValues::new("x", [1., 5., 9.]),
        NumericValues::new("y", [2., 6., 2.]),
    )
    .hue(CategoryValues::new("g", ["A", "B", "A"])?)
    .source_rows(SourceRows::new([100, 200, 300])?);
    let point = sc.element_ref(
        ElementQuery::children(&sc.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let out = sc.render()?;
    let selector = DrawnSelector::new()
        .slot(LayerSlot::Primary)
        .role(ElementRole::Point);
    // The declaration remains unique even when there are row and group entries.
    let all = out.select_drawn(&selector)?;
    let one = out.drawn_element(&point.row_slot(1))?;
    assert!(!one.is_empty() && one.width() < all.width());
    assert_eq!(
        all.width().to_bits(),
        out.drawn_element(&point)?.width().to_bits()
    );
    // Width alone cannot tell two identically sized points apart.
    assert_ne!(
        one.origin(),
        out.drawn_element(&point.row_slot(0))?.origin()
    );
    for member in [selector.clone().row_id(200), selector.group("B")] {
        let selected = out.select_drawn(&member)?;
        assert_eq!(selected.origin(), one.origin());
        assert_eq!(selected.width().to_bits(), one.width().to_bits());
    }

    // A DAG recipe DrawnSelector rejects mutually exclusive row_id + row_slot.
    let bad_dag = r#"
recipe_version = "0.5.0"
[bindings.x]
[bindings.y]
[sources.s.plot]
kind = "scatter"
input.xy = { x = { binding = "x" }, y = { binding = "y" } }
[base.plot]
kind = "drawing"
input.blank = {}
[[placements]]
drawn = { source = "s", selector = { slot = "primary", role = "point", row_id = 1, row_slot = 0 } }
at = [10.0, 10.0]
"#;
    let dag_err = read_toml(bad_dag)
        .expect_err("DAG DrawnSelector with both row_id and row_slot must be rejected")
        .to_string();
    assert!(
        dag_err.contains("row_id, row_slot") && dag_err.contains("mutually exclusive"),
        "expected mutual-exclusion selector error, got: {dag_err}"
    );

    read_toml(&bad_dag.replace(", row_slot = 0", ""))?;
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "focused cross-cutting semantic regression verifying unified whole-owner declarations across setters, edit_elements, overlays, authored layers, scale_groups, and full/style recipes"
)]
fn unified_whole_owner_declarations_alpha_channels_and_recipes() {
    use lichtung_plot::data::SourceRows;
    use lichtung_plot::elements::{
        ElementEdit, ElementEditField, ElementQuery, ElementRole, ElementSide, LayerSlot,
    };
    use lichtung_plot::layout::PanelPath;
    use lichtung_plot::plots::DumbbellEndpoints;
    use lichtung_plot::recipe::PlotRecipeScope;
    use lichtung_plot::scales::{
        AlphaEncoding, AlphaValues, ColorChannel, ScaleChannel, ScaleRef, ScaleShare, SizeScale,
        WidthScale,
    };
    use lichtung_plot::style::{Paint, Stroke, StyleOverride};
    use lichtung_plot::{CategoryValues, Color, Text};

    let render_svg = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf8 svg");

    // 1. Observation alpha edit writes native payload.alpha, paints actual fill-opacity, and updates getter.
    let sc = Plot::scatter(
        NumericValues::new("x", [0.0, 1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0, 3.0]),
    )
    .size(320, 220);
    let sc_root = sc.element_ref(ElementQuery::root()).expect("sc root");
    let pt = sc
        .element_ref(ElementQuery::children(&sc_root).role(ElementRole::Point))
        .expect("point ref");
    let obs_alpha =
        AlphaEncoding::observations(AlphaValues::new("a", [0.1, 0.5, 0.9]).expect("alpha vals"));
    let sc_obs = sc
        .clone()
        .edit_elements(
            [pt.clone()],
            [ElementEdit::point_alpha(Some(obs_alpha.clone()))],
        )
        .expect("obs alpha edit");
    assert_eq!(sc_obs.get_point_alpha(), &obs_alpha);
    assert_eq!(
        sc_obs
            .element_properties(&pt)
            .expect("props")
            .point_alpha()
            .expect("pa"),
        Some(obs_alpha.clone())
    );
    let svg_obs = render_svg(sc_obs.encode(Format::svg()).expect("svg").to_vec());
    assert!(svg_obs.contains("fill-opacity=\"0.1\""));
    assert!(svg_obs.contains("fill-opacity=\"0.5\""));
    assert!(svg_obs.contains("fill-opacity=\"0.9\""));
    let full_toml = recipe_toml(&sc_obs.get_recipe().expect("full recipe"));
    assert!(
        !full_toml.contains("element_overrides"),
        "no dual-write in full recipe:\n{full_toml}"
    );

    // 2. Whole-owner fixed alpha replaces observation binding; clear resets to Theme (no resurrection).
    let sc_fixed = sc_obs
        .clone()
        .edit_elements(
            [pt.clone()],
            [ElementEdit::point_alpha(Some(
                AlphaEncoding::fixed(0.7).expect("0.7"),
            ))],
        )
        .expect("fixed alpha");
    assert_eq!(sc_fixed.get_point_alpha().get_fixed(), Some(0.7));
    assert!(sc_fixed.get_point_alpha().get_observations().is_none());
    let sc_cleared = sc_fixed
        .edit_elements(
            [pt.clone()],
            [ElementEdit::clear(ElementEditField::PointAlpha)],
        )
        .expect("clear alpha");
    assert!(sc_cleared.get_point_alpha().is_theme());
    assert_eq!(
        sc_cleared
            .element_properties(&pt)
            .expect("props")
            .point_alpha()
            .expect("pa"),
        None
    );

    // 3. Normal setter replaces earlier whole-owner edit_elements color write.
    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let sc_red = sc
        .clone()
        .edit_elements([pt.clone()], [ElementEdit::point_color_fixed(red)])
        .expect("red edit");
    let sc_blue = sc_red.point_color(ColorChannel::fixed(blue));
    let svg_blue = render_svg(sc_blue.encode(Format::svg()).expect("svg").to_vec());
    assert!(svg_blue.contains("#0000FF") || svg_blue.contains("rgb(0,0,255)"));
    assert!(!svg_blue.contains("#FF0000") && !svg_blue.contains("rgb(255,0,0)"));

    // 4. Atomic batch failure: mismatched observation alpha + point_size(19.0) leaves state untouched.
    let bad_alpha =
        AlphaEncoding::observations(AlphaValues::new("bad", [0.1, 0.5]).expect("bad alpha"));
    assert!(sc
        .clone()
        .edit_elements(
            [pt.clone()],
            [
                ElementEdit::point_size(19.0).expect("sz"),
                ElementEdit::point_alpha(Some(bad_alpha)),
            ],
        )
        .is_err());

    // 5. Member row_id(42) fixed alpha persists across native binding update, and clear reveals new binding.
    let sc_rows = sc
        .clone()
        .source_rows(SourceRows::new([10, 42, 99]).expect("sr"))
        .point_alpha(obs_alpha)
        .expect("pa1");
    let rows_root = sc_rows
        .element_ref(ElementQuery::root())
        .expect("rows root");
    let pt_rows = sc_rows
        .element_ref(ElementQuery::children(&rows_root).role(ElementRole::Point))
        .expect("pt_rows");
    let row42 = pt_rows.row_id(42);
    let sc_m = sc_rows
        .edit_elements(
            [row42.clone()],
            [ElementEdit::point_alpha(Some(
                AlphaEncoding::fixed(0.7).expect("0.7"),
            ))],
        )
        .expect("row42 alpha")
        .point_alpha(AlphaEncoding::observations(
            AlphaValues::new("a2", [0.2, 0.4, 0.8]).expect("a2"),
        ))
        .expect("pa2");
    let svg_m = render_svg(sc_m.encode(Format::svg()).expect("svg").to_vec());
    assert!(svg_m.contains("fill-opacity=\"0.2\""));
    assert!(svg_m.contains("fill-opacity=\"0.7\""));
    assert!(svg_m.contains("fill-opacity=\"0.8\""));
    let sc_m_clr = sc_m
        .edit_elements([row42], [ElementEdit::clear(ElementEditField::PointAlpha)])
        .expect("clear row42");
    let svg_m_clr = render_svg(sc_m_clr.encode(Format::svg()).expect("svg").to_vec());
    assert!(svg_m_clr.contains("fill-opacity=\"0.2\""));
    assert!(svg_m_clr.contains("fill-opacity=\"0.4\""));
    assert!(svg_m_clr.contains("fill-opacity=\"0.8\""));

    // 6. Mapped rejection on non-owning roles (Line::Point point_color/point_size, Trajectory::Line line_width).
    let line = Plot::line(
        NumericValues::new("x", [0.0, 1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0, 3.0]),
    )
    .show_markers(true)
    .size(320, 220);
    let line_root = line.element_ref(ElementQuery::root()).expect("lr");
    let line_pt = line
        .element_ref(ElementQuery::children(&line_root).role(ElementRole::Point))
        .expect("lp");
    assert!(line
        .clone()
        .edit_elements(
            [line_pt.clone()],
            [ElementEdit::point_color(ColorChannel::numeric(
                NumericValues::new("c", [1.0, 2.0, 3.0]),
            ))],
        )
        .is_err());
    assert!(line
        .clone()
        .edit_elements(
            [line_pt],
            [ElementEdit::point_size_mapped(
                NumericValues::new("s", [1.0, 2.0, 3.0]),
                SizeScale::default(),
            )],
        )
        .is_err());
    let traj = Plot::trajectory(
        NumericValues::new("x", [0.0, 1.0]),
        NumericValues::new("y", [0.0, 1.0]),
        CategoryValues::new("g", ["A", "A"]).expect("g"),
    );
    let traj_root = traj.element_ref(ElementQuery::root()).expect("tr");
    let traj_line = traj
        .element_ref(ElementQuery::children(&traj_root).role(ElementRole::Line))
        .expect("tl");
    assert!(traj
        .edit_elements(
            [traj_line],
            [ElementEdit::line_width_mapped(
                NumericValues::new("w", [1.0, 2.0]),
                WidthScale::default(),
            )],
        )
        .is_err());

    // 7. Line::Line stroke clears line_width, and line_width set after stroke overrides width.
    let line_child = line
        .element_ref(ElementQuery::children(&line_root).role(ElementRole::Line))
        .expect("lc");
    let l1 = line
        .clone()
        .edit_elements(
            [line_child.clone()],
            [ElementEdit::line_width(7.0).expect("lw")],
        )
        .expect("set lw")
        .edit_elements(
            [line_child.clone()],
            [ElementEdit::stroke(StyleOverride::Set(
                Stroke::new(red, 3.0).expect("st"),
            ))],
        )
        .expect("set stroke");
    assert_eq!(
        l1.element_properties(&line_child)
            .unwrap()
            .line_width()
            .unwrap(),
        Some(3.0)
    );
    assert!(l1
        .element_properties(&line_child)
        .unwrap()
        .line_width_mapped()
        .unwrap()
        .is_none());
    let l2 = l1
        .edit_elements([line_child], [ElementEdit::line_width(9.0).expect("lw9")])
        .expect("set lw9");
    let l2_svg = render_svg(l2.encode(Format::svg()).expect("svg").to_vec());
    assert!(
        l2_svg.contains("stroke-width=\"9\""),
        "expected width 9 over stroke:\n{l2_svg}"
    );

    // 8. Joint-root alpha on Dumbbell (root accepts mapped PointAlpha, endpoint rejects mapped and rejects Clear point_color).
    let db = Plot::dumbbell(
        CategoryValues::new("cat", ["A", "B"]).expect("cat"),
        NumericValues::new("l", [1.0, 2.0]),
        NumericValues::new("r", [3.0, 4.0]),
        DumbbellEndpoints::new("Before", red, "After", blue).expect("ep"),
    );
    let db_root = db.element_ref(ElementQuery::root()).expect("dbr");
    let db_left = db
        .element_ref(
            ElementQuery::children(&db_root)
                .role(ElementRole::Endpoint)
                .side(ElementSide::Left),
        )
        .expect("dbl");
    let db_alpha = AlphaEncoding::observations(AlphaValues::new("a", [0.3, 0.9]).expect("a"));
    assert!(db
        .clone()
        .edit_elements(
            [db_left.clone()],
            [ElementEdit::point_alpha(Some(db_alpha.clone()))],
        )
        .is_err());
    assert!(db
        .clone()
        .edit_elements(
            [db_left.clone()],
            [ElementEdit::clear(ElementEditField::PointColor)],
        )
        .is_err());
    let db_ok = db
        .edit_elements(
            [db_root],
            [ElementEdit::point_alpha(Some(db_alpha.clone()))],
        )
        .expect("root joint alpha")
        .edit_elements(
            [db_left.clone()],
            [ElementEdit::point_color_fixed(Color::rgb(0, 128, 0))],
        )
        .expect("left fixed color");
    assert_eq!(db_ok.get_point_alpha(), &db_alpha);
    assert_eq!(
        db_ok
            .element_properties(&db_left)
            .unwrap()
            .point_color()
            .unwrap()
            .and_then(|c| c.fixed_color()),
        Some(Color::rgb(0, 128, 0))
    );

    // 9. Structural final-state validation: edge_color while point_outline disabled fails atomically.
    let sc_no_outline = sc.clone().hide_point_outline();
    assert!(sc_no_outline
        .edit_elements(
            [pt.clone()],
            [ElementEdit::edge_color(Some(ColorChannel::fixed(red)))],
        )
        .is_err());

    // 10. Style recipe captures fixed point_color/point_size, equals projected full style, and protects mapped target.
    let sc_styled = sc
        .clone()
        .edit_elements(
            [pt.clone()],
            [
                ElementEdit::point_color_fixed(red),
                ElementEdit::point_size(6.5).expect("6.5"),
            ],
        )
        .expect("styled");
    let style_rec = sc_styled
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .expect("style");
    let proj_rec = sc_styled
        .get_recipe()
        .expect("full")
        .style()
        .expect("project");
    assert_eq!(recipe_toml(&style_rec), recipe_toml(&proj_rec));
    let target_plain = sc.clone().apply_style(&style_rec).expect("apply style");
    assert_eq!(
        target_plain
            .element_properties(&pt)
            .unwrap()
            .point_size()
            .unwrap(),
        Some(6.5)
    );
    let target_mapped = sc.clone().point_size(
        NumericValues::new("s", [1.0, 2.0, 3.0]),
        SizeScale::default(),
    );
    assert!(
        target_mapped.apply_style(&style_rec).is_err(),
        "fixed point_size style must not overwrite mapped target"
    );

    // 11. Independent scientific overlay row count validated against overlay (2 rows), not host (3 rows).
    let ov = Plot::scatter(
        NumericValues::new("ox", [0.0, 1.0]),
        NumericValues::new("oy", [1.0, 2.0]),
    );
    let hosted = sc.clone().overlay(ov).expect("overlay");
    let ov_root = hosted
        .elements(ElementQuery::root())
        .expect("roots")
        .into_iter()
        .nth(1)
        .expect("ov root");
    let ov_pt = hosted
        .element_ref(ElementQuery::children(&ov_root).role(ElementRole::Point))
        .expect("ov pt");
    assert!(hosted
        .clone()
        .edit_elements(
            [ov_pt.clone()],
            [ElementEdit::point_alpha(Some(AlphaEncoding::observations(
                AlphaValues::new("a3", [0.1, 0.5, 0.9]).unwrap(),
            )))],
        )
        .is_err());
    hosted
        .edit_elements(
            [ov_pt],
            [ElementEdit::point_alpha(Some(AlphaEncoding::observations(
                AlphaValues::new("a2", [0.2, 0.8]).unwrap(),
            )))],
        )
        .expect("2-row overlay accepts 2-row alpha");

    // 12. AuthoredLayer Text element rejects Clear and preserves style via replace_from; hatch_spacing rejected on solid fill.
    let txt_el = Element::text(
        Text::new("old").style(
            lichtung_plot::Theme::publication()
                .typography()
                .get_root()
                .get_title()
                .clone(),
        ),
    );
    let rect_el = Element::rect(0.0, 0.0, 1.0, 1.0)
        .expect("rect")
        .fill(Paint::solid(red));
    let drawing = Plot::drawing()
        .add(Layer::new([txt_el, rect_el]))
        .expect("add");
    let draw_root = drawing.element_ref(ElementQuery::root()).unwrap();
    let txt_ref = drawing
        .element_ref(ElementQuery::children(&draw_root).role(ElementRole::Text))
        .unwrap();
    let rect_ref = drawing
        .element_ref(ElementQuery::children(&draw_root).role(ElementRole::Rectangle))
        .unwrap();
    assert!(drawing
        .clone()
        .edit_elements(
            [txt_ref.clone()],
            [ElementEdit::clear(ElementEditField::Text)],
        )
        .is_err());
    let d_upd = drawing
        .clone()
        .edit_elements([txt_ref.clone()], [ElementEdit::text(Text::new("new"))])
        .expect("text replace");
    let t_after = d_upd
        .element_properties(&txt_ref)
        .unwrap()
        .text()
        .unwrap()
        .unwrap();
    assert_eq!(t_after.as_str(), "new");
    assert!(
        t_after.get_style().is_some(),
        "source-only Text edit must preserve existing style"
    );
    assert!(drawing
        .edit_elements([rect_ref], [ElementEdit::hatch_spacing(4.0).unwrap()])
        .is_err());

    // 13. Intra-plot ScaleGroup refreshed & dangling clear rejected atomically by edit_elements.
    let sc_a = sc.point_color(ColorChannel::numeric(NumericValues::new(
        "c",
        [0.0, 5.0, 10.0],
    )));
    let sc_b = Plot::scatter(
        NumericValues::new("x2", [0.0, 1.0]),
        NumericValues::new("y2", [1.0, 2.0]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new(
        "c2",
        [10.0, 20.0],
    )));
    let grouped = sc_a
        .overlay(sc_b)
        .expect("ov")
        .scale_group_with(
            ScaleShare::Domain,
            [
                ScaleRef::at(
                    PanelPath::root(),
                    LayerSlot::Primary,
                    ScaleChannel::PointColor,
                ),
                ScaleRef::at(
                    PanelPath::root(),
                    LayerSlot::Added(0),
                    ScaleChannel::PointColor,
                ),
            ],
        )
        .expect("sg");
    let g_root = grouped.elements(ElementQuery::root()).unwrap()[0].clone();
    let g_pt = grouped
        .element_ref(ElementQuery::children(&g_root).role(ElementRole::Point))
        .unwrap();
    assert!(
        grouped
            .clone()
            .edit_elements(
                [g_pt.clone()],
                [ElementEdit::clear(ElementEditField::PointColor)],
            )
            .is_err(),
        "clearing a scale_group member channel must fail atomically"
    );
    let grouped_upd = grouped
        .edit_elements(
            [g_pt],
            [ElementEdit::point_color(ColorChannel::numeric(
                NumericValues::new("c", [0.0, 15.0, 50.0]),
            ))],
        )
        .expect("retrain shared domain");
    assert_eq!(
        grouped_upd.get_scale(&ScaleRef::at(
            PanelPath::root(),
            LayerSlot::Primary,
            ScaleChannel::PointColor,
        )),
        Some((0.0, 50.0))
    );
}

#[test]
fn overlay_component_keys_survive_a_slot_hole() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{BindingSelector, DataSourceInfo, DataSourceRef, RawKey},
        scales::{ColorChannel, ColorLut, ComponentColorScale},
    };
    let colors = [(0, 0), (255, 0), (0, 255), (255, 255)].map(|(r, g)| Color::rgb(r, g, 0));
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, colors.to_vec())?)?;
    let src = DataSourceRef::capture();
    let sel_num = |name: &str, idx: usize, vals: [f64; 3], r: &DataSourceRef| {
        let info = DataSourceInfo::selected(
            r.clone(),
            BindingSelector::Key(RawKey::from(name)),
            Some(vec![RawKey::from(name)]),
            vec![idx],
            vec![3, 5],
            vec![3],
        );
        NumericValues::new(name, vals)
            .with_source(info)
            .expect("source")
    };
    let batch2 = src.recapture();
    let p = Plot::scatter(
        sel_num("x", 0, [1.0, 2.0, 3.0], &src),
        sel_num("y", 1, [1.0, 2.0, 1.0], &src),
    )
    .point_color(
        ColorChannel::components(
            [
                sel_num("u", 2, [0.0, 50.0, 100.0], &batch2),
                sel_num("v", 3, [100.0, 50.0, 0.0], &batch2),
            ],
            scale,
        )
        .expect("components"),
    )
    .point_size(
        sel_num("w", 4, [2.0, 4.0, 6.0], &batch2),
        SizeScale::default(),
    )
    .size(480, 320);
    let recipe = p.get_recipe()?;
    assert_eq!(recipe.bindings().len(), 1);
    let input = &recipe.bindings()[0];
    assert_eq!(input.name(), "data");
    for req in input.requirements() {
        assert_eq!(req.shape(), &["plot.rows"], "{}", req.role());
    }
    for (role, key) in [
        ("plot.point_color.values.c0", "u"),
        ("plot.point_color.values.c1", "v"),
        ("plot.point_size.values", "w"),
    ] {
        assert!(
            input
                .requirements()
                .iter()
                .any(|r| r.role() == role && r.selector() == &BindingSelector::Key(key.into())),
            "{role}"
        );
    }
    assert!(recipe.style()?.bindings().is_empty());

    // Clones share capture provenance but each installed layer owns its input.
    let plot = p.clone().overlay(p.clone())?.overlay(p)?;
    let both = plot.get_recipe()?;
    let names = |r: &Recipe| {
        r.bindings()
            .iter()
            .map(|b| b.name().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&both), ["data", "layer_0_data", "layer_1_data"]);
    let removed = plot.element_ref(LayerSlot::Added(0))?;
    let mut recipe = plot.remove_elements([removed])?.get_recipe()?;
    assert_eq!(names(&recipe), ["data", "layer_0_data"]);
    // Binding roles use array positions; the surviving layer still owns slot 1.
    recipe.rename_binding("layer_0_data", "overlay_obs")?;
    let role = "plot.added_layers[0].plot.point_color.values.c0";
    recipe.set_selector(role, BindingSelector::Key("replacement".into()))?;
    let table = |component| -> lichtung_plot::Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", [1., 2.]))?
            .bind("y", NumericValues::new("y", [3., 4.]))?
            .bind(component, NumericValues::new(component, [5., 6.]))?
            .bind("v", NumericValues::new("v", [7., 8.]))?
            .bind("w", NumericValues::new("w", [2., 3.]))
    };
    let RecipeFigure::Scatter(rebuilt) = read_toml(&recipe_toml(&recipe))?.build_with(
        &Bindings::new()
            .bind("data", &table("u")?)?
            .bind("overlay_obs", &table("replacement")?)?,
    )?
    else {
        panic!("expected scatter")
    };
    rebuilt.element_ref(LayerSlot::Added(1))?;
    assert!(rebuilt.element_ref(LayerSlot::Added(0)).is_err());
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "rebind original rows and facet routes against independent layer tables, including rejected replacements"
)]
fn authored_rows_and_overlay_facets_resolve_against_the_rebound_owner() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{
        coordinates::AxisRef,
        data::{
            BindingSelector, CapturedValue, DataRole, DataSourceInfo, DataSourceRef, RawKey,
            TimeValues,
        },
        elements::Overlay,
        layout::FacetCell,
        recipe::{BindingInfo, PlotRecipeScope},
        CategoryValues,
    };
    let sel_info = |sref: &DataSourceRef, key: &str, col_idx: usize, rows: usize, cols: usize| {
        DataSourceInfo::selected(
            sref.clone(),
            BindingSelector::Key(RawKey::from(key)),
            Some(vec![RawKey::from(key)]),
            vec![col_idx],
            vec![rows, cols],
            vec![rows],
        )
        .with_selected_names(vec![key.to_owned()])
        .expect("selected names")
    };

    // Both the layer and a nested marker collection select the same table.
    let source = DataSourceRef::capture();
    let selected = |key, index| sel_info(&source, key, index, 2, 3);
    let layer = |x: NumericValues, y: NumericValues, ids: SourceRows| -> lichtung_plot::Result<_> {
        let markers = Element::markers(x.clone(), y.clone(), Element::rect(-1., -1., 2., 2.)?)?
            .marker_source_rows(ids.clone())?;
        let layer = Layer::new([Element::point(), Element::group([markers])])
            .x(x)?
            .y(y)?
            .source_rows(ids)?;
        let drawing = Plot::drawing()
            .axes([AxisRef::X, AxisRef::Y])?
            .size(640, 420)
            .add(layer)?;
        let point = drawing.element_ref(
            ElementQuery::children(&drawing.element_ref(LayerSlot::Added(0))?)
                .role(ElementRole::Point),
        )?;
        drawing.edit_elements([point.row_id(42)], [ElementEdit::point_size(11.)?])
    };
    let original = layer(
        NumericValues::new("u", [1., 2.]).retain(selected("u", 0), 1, None)?,
        NumericValues::new("v", [10., 20.]).retain(selected("v", 1), 1, None)?,
        SourceRows::new([17, 42])?.retain(selected("id", 2), 1, None)?,
    )?;
    let recipe = read_toml(&recipe_toml(&original.get_recipe()?))?;
    assert_eq!(recipe.bindings().len(), 1);
    let input = &recipe.bindings()[0];
    assert_eq!(input.name(), "layer_0_data");
    let keys: std::collections::BTreeSet<_> = input
        .requirements()
        .iter()
        .map(|req| {
            let BindingSelector::Key(RawKey::String(key)) = req.selector() else {
                panic!("lost original key for {}", req.role())
            };
            key.as_str()
        })
        .collect();
    assert_eq!(keys, ["id", "u", "v"].into());
    let x = NumericValues::new("u", [9., 3.]);
    let y = NumericValues::new("v", [90., 30.]);
    let bind_rows = |ids| -> lichtung_plot::Result<_> {
        let table = Bindings::new()
            .bind("id", SourceRows::new(ids)?)?
            .bind("v", &y)?
            .bind("u", &x)?;
        let bindings = Bindings::new().bind("layer_0_data", &table)?;
        recipe.build_with(&bindings)
    };
    let RecipeFigure::Drawing(rebuilt) = bind_rows([42, 17])? else {
        panic!("expected drawing")
    };
    let missing = bind_rows([99, 17])
        .err()
        .expect("edited row missing")
        .to_string();
    assert!(
        missing.contains("source row id 42 is not present in bound source_rows"),
        "{missing}"
    );
    let fresh = layer(x, y, SourceRows::new([42, 17])?)?;
    assert_eq!(rebuilt.encode(Format::svg())?, fresh.encode(Format::svg())?);
    let captured = rebuilt.get_recipe()?;
    assert_eq!(captured.bindings().len(), 1);
    assert_eq!(captured.bindings()[0].name(), input.name());
    assert_eq!(
        captured.bindings()[0].requirements().len(),
        input.requirements().len()
    );

    // Whole-axis bindings use a different codec than the table keys above.
    let epoch = 1_800_000_000_000_000_000_i128;
    let instants = |t| TimeValues::unix_ns("t", [Some(t), Some(t + 1)]);
    let durations =
        |d| DurationValues::from_units("d", [Some(d), Some(d + 1)], DurationUnit::Millisecond);
    let direct = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(
            Layer::new([Element::point()])
                .x(instants(epoch)?)?
                .y(durations(5)?)?,
        )?
        .get_recipe()?;
    assert!(direct
        .bindings()
        .iter()
        .all(|b| b.requirements()[0].selector() == &BindingSelector::Whole));
    let RecipeFigure::Drawing(rebuilt) = direct.build_with(
        &Bindings::new()
            .bind("layer_0_x", instants(epoch + 5000)?)?
            .bind("layer_0_y", durations(20)?)?,
    )?
    else {
        panic!("expected drawing")
    };
    let snapshot = rebuilt.read_element(&rebuilt.element_ref(LayerSlot::Added(0))?)?;
    let time = snapshot.axis(DataRole::X)?;
    let bound = time.get_instant().unwrap();
    assert_eq!(
        [0, 1].map(|i| bound.get(i).flatten().unwrap().unix_ns()),
        [epoch + 5000, epoch + 5001]
    );
    assert_eq!(
        snapshot.axis(DataRole::Y)?.get_duration().unwrap().unit(),
        DurationUnit::Millisecond
    );

    // Rebind the overlay split, not the identically named host facet.
    let href = DataSourceRef::capture();
    let oref = DataSourceRef::capture();
    let host = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]).retain(sel_info(&href, "x", 0, 2, 3), 1, None)?,
        NumericValues::new("y", [1.0, 2.0]).retain(sel_info(&href, "y", 1, 2, 3), 1, None)?,
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("site", ["A", "B"])?.retain(
            sel_info(&href, "site", 2, 2, 3),
            1,
            None,
        )?,
    ))
    .size(800, 400);
    let ov = Plot::scatter(
        NumericValues::new("x", [1.5, 2.5]).retain(sel_info(&oref, "x", 0, 2, 4), 1, None)?,
        NumericValues::new("y", [1.5, 2.5]).retain(sel_info(&oref, "y", 1, 2, 4), 1, None)?,
    )
    .source_rows(SourceRows::new([17_usize, 42])?.retain(
        sel_info(&oref, "row", 2, 2, 4),
        1,
        None,
    )?);
    let ov_split = CategoryValues::new("site", ["A", "B"])?.retain(
        sel_info(&oref, "site", 3, 2, 4),
        1,
        None,
    )?;
    let combined = host
        .clone()
        .overlay_with(ov.clone(), Overlay::split(ov_split))?;
    let comb_rec = combined.get_recipe()?;
    let comb_names: Vec<&str> = comb_rec.bindings().iter().map(BindingInfo::name).collect();
    assert_eq!(comb_names, vec!["data", "layer_0_data"]);
    let host_tbl = Bindings::new()
        .bind("x", NumericValues::new("x", [1.0, 2.0]))?
        .bind("y", NumericValues::new("y", [1.0, 2.0]))?
        .bind("site", CategoryValues::new("site", ["A", "B"])?)?;
    let bind_sites = |sites| -> lichtung_plot::Result<_> {
        let overlay = Bindings::new()
            .bind("x", NumericValues::new("x", [1.5, 2.5]))?
            .bind("y", NumericValues::new("y", [1.5, 2.5]))?
            .bind("row", SourceRows::new([17, 42])?)?
            .bind("site", CategoryValues::new("site", sites)?)?;
        let bindings = Bindings::new()
            .bind("data", &host_tbl)?
            .bind("layer_0_data", &overlay)?;
        comb_rec.build_with(&bindings)
    };
    let expected =
        host.overlay_with(ov, Overlay::split(CategoryValues::new("site", ["B", "A"])?))?;
    let svg = expected.encode(Format::svg())?;
    assert_eq!(bind_sites(["B", "A"])?.encode(Format::svg())?, svg);
    let style = combined.get_recipe_with_scope(PlotRecipeScope::Style)?;
    assert_eq!(expected.apply_style(&style)?.encode(Format::svg())?, svg);
    let err = bind_sites(["Z", "A"])
        .err()
        .expect("unknown split key")
        .to_string();
    assert!(
        err.contains("unknown original facet key") && err.contains('Z'),
        "{err}"
    );

    // Faceted overlay `source_view` re-validates on rebind when source cell disappears.
    let f_src = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [3.0, 4.0]),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("grp", ["K1", "K2"])?,
    ));
    let f_host = Plot::scatter(
        NumericValues::new("x", [0.0, 3.0]),
        NumericValues::new("y", [0.0, 5.0]),
    )
    .overlay_with(
        f_src,
        Overlay::default().source_view(FacetCell::single("K2")),
    )?;
    let f_rec = f_host.get_recipe()?;
    let bad_sv = Bindings::new()
        .bind("x", NumericValues::new("x", [0.0, 3.0]))?
        .bind("y", NumericValues::new("y", [0.0, 5.0]))?
        .bind("layer_0_x", NumericValues::new("x", [1.0, 2.0]))?
        .bind("layer_0_y", NumericValues::new("y", [3.0, 4.0]))?
        .bind(
            "layer_0_facet_column",
            CategoryValues::new("grp", ["K1", "K3"])?,
        )?;
    let err = f_rec
        .build_with(&bad_sv)
        .err()
        .expect("missing source facet")
        .to_string();
    assert!(
        err.contains("source_view")
            && err.contains("unknown original facet key")
            && err.contains("K2"),
        "{err}"
    );

    // Inline non-fixed ColorChannel in element_overrides is rejected.
    let bad_override_toml = r#"
recipe_version = "0.5.0"
[bindings.data]
[plot]
kind = "scatter"
input.xy = { binding = "data", x = "u", y = "v" }
[[plot.element_overrides]]
selector = { layer = "primary", role = "point" }
properties = { point_color = { kind = "numeric", values = { name = "u", values = [1.0, 2.0] } } }
"#;
    let err = read_toml(bad_override_toml).unwrap_err().to_string();
    assert!(
        err.contains("element_overrides only admit fixed colors"),
        "{err}"
    );

    let dup_slot_toml = r#"
recipe_version = "0.5.0"
[plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{ kind = "rect", x = 0.0, y = 0.0, width = 1.0, height = 1.0 }]
[[plot.added_layers]]
slot = 0
elements = [{ kind = "rect", x = 1.0, y = 1.0, width = 1.0, height = 1.0 }]
"#;
    let err = read_toml(dup_slot_toml)?
        .build()
        .err()
        .expect("duplicate slot")
        .to_string();
    assert!(err.contains("duplicate added_layer slot 0"), "{err}");

    let misalign_toml = r#"
recipe_version = "0.5.0"
[bindings.bx]
[bindings.by]
[plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{ kind = "point" }]
x = { binding = "bx" }
y = { binding = "by" }
"#;
    let err = read_toml(misalign_toml)?
        .build_with(
            &Bindings::new()
                .bind("bx", NumericValues::new("x", [1., 2.]))?
                .bind("by", NumericValues::new("y", [1., 2., 3.]))?,
        )
        .err()
        .expect("unaligned layer columns")
        .to_string();
    assert!(
        err.contains(r#"layer column "y" has length 3, expected 2 to match "x""#),
        "{err}"
    );
    Ok(())
}

fn rect_binding(rows: &[&[Option<f64>]]) -> Vec<NumericValues> {
    let ncols = rows[0].len();
    let mut cols = Vec::with_capacity(ncols);
    for c in 0..ncols {
        let name = format!("c{c}");
        let col: Vec<Option<f64>> = rows.iter().map(|r| r[c]).collect();
        cols.push(NumericValues::nullable(&name, col));
    }
    cols
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "covers scalar, rgba8, components, auto/explicit domain, style protection, and callback rejection"
)]
fn pixel_data_scalar_rgba8_and_components_portable_recipes_and_limits() {
    use lichtung_plot::{
        coordinates::AxisRef,
        elements::{ImageOrigin, ImageSampling, InterpolationStage, PixelData},
        output::{PixelFormat, PixelOptions},
        recipe::{BindingValueType, PlotRecipeScope},
        scales::{ColorDomain, ColorLut, ComponentColorScale, ContinuousColorScale, Normalization},
        style::BlendMode,
    };

    // 1. Scalar grid with missing cell, missing_color, extent, origin, sampling, stage, explicit domain.
    let raw_tbl = rect_binding(&[&[Some(0.0), None], &[Some(2.0), Some(3.0)]]);
    let raw_flat = vec![Some(0.0), None, Some(2.0), Some(3.0)];
    let new_tbl = rect_binding(&[&[Some(3.0), Some(2.0)], &[None, Some(0.0)]]);
    let new_flat = vec![Some(3.0), Some(2.0), None, Some(0.0)];
    let explicit_scale =
        ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0.0, 3.0).unwrap()))
            .unwrap()
            .normalization(Normalization::power(0.5).unwrap())
            .unwrap();
    let missing = Color::rgba(90, 80, 70, 1.0).unwrap();
    let make_scalar = |flat: Vec<Option<f64>>, scale: Option<ContinuousColorScale>| {
        let mut pd = PixelData::scalar(2, 2, flat)
            .unwrap()
            .extent(0.0, 4.0, 1.0, 5.0)
            .unwrap()
            .origin(ImageOrigin::Lower)
            .sampling(ImageSampling::Bilinear)
            .interpolation_stage(InterpolationStage::Values)
            .unwrap()
            .missing_color(missing)
            .unwrap();
        if let Some(sc) = scale {
            pd = pd.color_scale(sc).unwrap();
        }
        Plot::drawing()
            .size(160, 120)
            .axes([AxisRef::X, AxisRef::Y])
            .unwrap()
            .x_limits(0.0, 4.0)
            .y_limits(1.0, 5.0)
            .add(Element::image(pd))
            .unwrap()
    };
    let scalar_plot = make_scalar(raw_flat.clone(), Some(explicit_scale.clone()));
    let scalar_rec = scalar_plot.get_recipe().unwrap();
    let scalar_toml = recipe_toml(&scalar_rec);
    assert!(
        scalar_toml.contains(r#"kind = "pixel_image""#),
        "{scalar_toml}"
    );
    assert!(scalar_toml.contains(r#"mode = "scalar""#), "{scalar_toml}");
    assert_eq!(scalar_rec.bindings().len(), 1);
    let scalar_name = scalar_rec.bindings()[0].name().to_owned();
    assert_eq!(
        scalar_rec.bindings()[0].requirements()[0].value_type(),
        BindingValueType::NumericVariables
    );
    let scalar_png = scalar_plot.encode(Format::png()).unwrap();
    let rebind_png = scalar_rec
        .build_with(&Bindings::new().bind(&scalar_name, &new_tbl).unwrap())
        .unwrap()
        .encode(Format::png())
        .unwrap();
    assert_eq!(
        rebind_png.as_ref(),
        make_scalar(new_flat, Some(explicit_scale))
            .encode(Format::png())
            .unwrap()
            .as_ref()
    );
    assert_ne!(rebind_png.as_ref(), scalar_png.as_ref());

    // Auto domain re-trains on rebound data rather than freezing the old domain;
    // Style recipe protects the target scientific source pixels.
    let auto_plot = make_scalar(raw_flat, None);
    let auto_rec = auto_plot.get_recipe().unwrap();
    let auto_name = auto_rec.bindings()[0].name().to_owned();
    let scaled_tbl = rect_binding(&[&[Some(10.0), None], &[Some(20.0), Some(30.0)]]);
    let scaled_flat = vec![Some(10.0), None, Some(20.0), Some(30.0)];
    let scaled_auto_plot = make_scalar(scaled_flat, None);
    let scaled_auto_png = scaled_auto_plot.encode(Format::png()).unwrap();
    let auto_rebuilt = auto_rec
        .build_with(&Bindings::new().bind(&auto_name, &scaled_tbl).unwrap())
        .unwrap();
    assert_eq!(
        auto_rebuilt.encode(Format::png()).unwrap().as_ref(),
        scaled_auto_png.as_ref()
    );

    let style = scalar_plot
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let target = scaled_auto_plot.apply_style(&style).unwrap();
    assert_eq!(
        target.encode(Format::png()).unwrap().as_ref(),
        scaled_auto_png.as_ref()
    );

    // Non-portable Normalization::function callback rejected explicitly.
    let cb_scale = ContinuousColorScale::sequential(None, None)
        .unwrap()
        .normalization(Normalization::function(Ok, Ok))
        .unwrap();
    let cb_plot = Plot::drawing()
        .size(80, 60)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::scalar(2, 2, [Some(0.0), Some(1.0), Some(2.0), Some(3.0)])
                .unwrap()
                .color_scale(cb_scale)
                .unwrap(),
        ))
        .unwrap();
    let err = cb_plot.get_recipe().unwrap_err().to_string();
    assert!(
        err.contains("non-portable") || err.contains("callback") || err.contains("normalization"),
        "unexpected error: {err}"
    );

    // 2. RGBA8 bytes via Vec<Vec<[u8; 4]>> and PixelBuffer (Rgb8 -> straight RGBA8).
    let rgba_grid: Vec<Vec<[u8; 4]>> = vec![
        vec![[255, 0, 0, 255], [0, 255, 0, 128]],
        vec![[0, 0, 255, 255], [255, 255, 0, 255]],
    ];
    let rgba_flat: Vec<u8> = rgba_grid.iter().flatten().flatten().copied().collect();
    let rgba_plot = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(
            Element::image(
                PixelData::rgba8(2, 2, rgba_flat)
                    .unwrap()
                    .extent(0.0, 2.0, 0.0, 2.0)
                    .unwrap()
                    .sampling(ImageSampling::Nearest),
            )
            .blend(BlendMode::Multiply),
        )
        .unwrap();
    let rgba_rec = rgba_plot.get_recipe().unwrap();
    assert_eq!(rgba_rec.bindings().len(), 1);
    let rgba_name = rgba_rec.bindings()[0].name().to_owned();
    assert_eq!(
        rgba_rec.bindings()[0].requirements()[0].value_type(),
        BindingValueType::Rgba8
    );
    assert_eq!(
        rgba_rec
            .build_with(&Bindings::new().bind(&rgba_name, &rgba_grid).unwrap())
            .unwrap()
            .encode(Format::png())
            .unwrap()
            .as_ref(),
        rgba_plot.encode(Format::png()).unwrap().as_ref()
    );
    let buf_source = Plot::drawing()
        .size(64, 48)
        .add(
            Element::rect(0.0, 0.0, 64.0, 48.0)
                .unwrap()
                .fill(Paint::solid(Color::rgb(20, 140, 220))),
        )
        .unwrap();
    let pixel_buf = buf_source
        .pixels_with_options(PixelOptions::default().pixel_format(PixelFormat::Rgb8))
        .unwrap();
    assert!(rgba_rec
        .build_with(&Bindings::new().bind(&rgba_name, &pixel_buf).unwrap())
        .is_ok());
    assert!(rgba_rec
        .build_with(&Bindings::new().bind(&rgba_name, &raw_tbl).unwrap())
        .is_err());

    // 3. Components ordered aligned grids + shape mismatch rejection.
    let comp_scale = ComponentColorScale::table(
        ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(0, 0, 0),
                Color::rgb(255, 0, 0),
                Color::rgb(0, 255, 0),
                Color::rgb(255, 255, 0),
            ],
        )
        .unwrap(),
    )
    .unwrap();
    let c0_tbl = rect_binding(&[
        &[Some(0.0), Some(1.0), Some(0.5)],
        &[Some(0.2), Some(0.8), Some(0.4)],
    ]);
    let c1_tbl = rect_binding(&[
        &[Some(1.0), Some(0.0), Some(0.5)],
        &[Some(0.7), Some(0.3), Some(0.9)],
    ]);
    let c0_flat = vec![
        Some(0.0),
        Some(1.0),
        Some(0.5),
        Some(0.2),
        Some(0.8),
        Some(0.4),
    ];
    let c1_flat = vec![
        Some(1.0),
        Some(0.0),
        Some(0.5),
        Some(0.7),
        Some(0.3),
        Some(0.9),
    ];
    let comp_plot = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 3.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            PixelData::components(vec![(2, 3, c0_flat), (2, 3, c1_flat)], comp_scale)
                .unwrap()
                .extent(0.0, 3.0, 0.0, 2.0)
                .unwrap(),
        ))
        .unwrap();
    let comp_rec = comp_plot.get_recipe().unwrap();
    assert_eq!(comp_rec.bindings().len(), 2);
    let b0 = comp_rec.bindings()[0].name().to_owned();
    let b1 = comp_rec.bindings()[1].name().to_owned();
    assert_eq!(
        comp_rec
            .build_with(
                &Bindings::new()
                    .bind(&b0, &c0_tbl)
                    .unwrap()
                    .bind(&b1, &c1_tbl)
                    .unwrap(),
            )
            .unwrap()
            .encode(Format::png())
            .unwrap()
            .as_ref(),
        comp_plot.encode(Format::png()).unwrap().as_ref()
    );
    let transposed_tbl = rect_binding(&[
        &[Some(0.0), Some(1.0)],
        &[Some(0.5), Some(0.2)],
        &[Some(0.8), Some(0.4)],
    ]);
    assert!(comp_rec
        .build_with(
            &Bindings::new()
                .bind(&b0, &c0_tbl)
                .unwrap()
                .bind(&b1, &transposed_tbl)
                .unwrap(),
        )
        .is_err());

    // Present NaN remains strictly rejected on rebind.
    let nan_tbl = rect_binding(&[&[Some(0.0), Some(f64::NAN)], &[Some(1.0), Some(2.0)]]);
    assert!(scalar_rec
        .build_with(&Bindings::new().bind(&scalar_name, &nan_tbl).unwrap())
        .is_err());
}

#[test]
fn frozen_recipe_rebinds_a_fragment_but_rejects_a_whole_output() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{DataClip, Transform2D},
        layout::Anchor,
        recipe::BindingValueType,
    };
    let make_piece = |color, width| -> lichtung_plot::Result<_> {
        let rect = Element::rect(10., 20., width, 35.)?
            .fill(Paint::solid(color))
            .transform(Transform2D::figure_px());
        let src = Plot::drawing().size(100, 80).add(rect)?;
        let out = src.render()?;
        Ok((
            out.drawn_element(&src.element_ref(ElementQuery::root())?)?,
            out,
        ))
    };
    let (piece_a, full_output) = make_piece(Color::rgb(200, 0, 0), 30.)?;
    let (piece_b, _) = make_piece(Color::rgb(0, 120, 220), 45.)?;
    let placed = |piece| -> lichtung_plot::Result<_> {
        let el = Element::frozen(piece)
            .at((40., 30.), Transform2D::figure_px())?
            .anchor(Anchor::Center)
            .offset(5., -4.)?
            .opacity(0.6)?
            .clip(DataClip::Panel);
        Plot::drawing()
            .size(180, 140)
            .add(Layer::new([Element::group([el])]))
    };
    let original = placed(piece_a.clone())?;
    let mut recipe = original.get_recipe()?;
    assert_eq!(recipe.bindings().len(), 1);
    assert_eq!(
        recipe.bindings()[0].requirements()[0].value_type(),
        BindingValueType::Frozen
    );
    let old = recipe.bindings()[0].name().to_owned();
    recipe.rename_binding(&old, "kept")?;
    let recipe = read_toml(&recipe_toml(&recipe))?;
    let rebound = |piece: &lichtung_plot::elements::DrawnElement| -> lichtung_plot::Result<_> {
        recipe
            .build_with(&Bindings::new().bind("kept", piece)?)?
            .encode(Format::png())
    };
    let before = original.encode(Format::png())?;
    assert_eq!(rebound(&piece_a)?, before);
    let after = rebound(&piece_b)?;
    assert_ne!(after, before);
    assert_eq!(after, placed(piece_b)?.encode(Format::png())?);

    let err = recipe
        .build_with(&Bindings::new().bind("kept", &full_output)?)
        .err()
        .expect("whole output supplied instead of a fragment")
        .to_string();
    assert!(err.contains("requires a DrawnElement fragment"), "{err}");

    // Base drawn dependency referencing undeclared source fails structural validation.
    let bad_base = r#"
recipe_version = "0.5.0"
placements = []
[base]
drawn = { source = "ghost_source", selector = { name = "x" } }
"#;
    let base_err = read_toml(bad_base)
        .expect_err("undeclared drawn base source must fail structural validation")
        .to_string();
    assert!(
        base_err.contains("undeclared source") && base_err.contains("ghost_source"),
        "expected undeclared source error, got: {base_err}"
    );
    Ok(())
}

#[test]
fn wide_temporal_rebind_preserves_exact_instants_and_column_order() -> lichtung_plot::Result<()> {
    use lichtung_plot::data::{DataRole, TimeValues};
    let t0 = 1_800_000_000_000_000_000_i128;
    let wide_instant = r#"
recipe_version = "0.5.0"
[bindings.data]
[plot]
kind = "scatter"
size = { width = 640, height = 400 }
input.wide = { binding = "data", x = "t", x_type = "instant", y = { keys = ["a", "b"] } }
"#;
    let recipe = read_toml(wide_instant)?;
    let first = Bindings::new()
        .bind("t", TimeValues::unix_ns("t", [Some(t0), Some(t0 + 1)])?)?
        .bind("a", NumericValues::new("a", [1., 2.]))?
        .bind("b", NumericValues::new("b", [3., 4.]))?;
    let RecipeFigure::Scatter(plot) = recipe.build_with(&Bindings::new().bind("data", &first)?)?
    else {
        panic!("expected scatter")
    };
    let roundtrip = read_toml(&recipe_toml(&plot.get_recipe()?))?;
    assert_eq!(roundtrip.bindings().len(), 1);
    let table = Bindings::new()
        .bind("b", NumericValues::new("b", [8., 9.]))?
        .bind(
            "t",
            TimeValues::unix_ns("t", [Some(t0 + 50), Some(t0 + 51)])?,
        )?
        .bind("a", NumericValues::new("a", [5., 6.]))?;
    let RecipeFigure::Scatter(plot) =
        roundtrip.build_with(&Bindings::new().bind("data", &table)?)?
    else {
        panic!("expected scatter")
    };
    let x = plot.data(DataRole::X)?.axis()?;
    let t = x.get_instant().unwrap();
    let y = plot.data(DataRole::Y)?.numeric()?;
    // Each physical row expands in declared key order, even after the
    // supplying columns are reordered. A changed SVG cannot establish either.
    assert_eq!(t.len(), 4);
    assert_eq!(
        [0, 1, 2, 3].map(|i| t.get(i).flatten().unwrap().unix_ns()),
        [t0 + 50, t0 + 50, t0 + 51, t0 + 51]
    );
    assert_eq!(
        [0, 1, 2, 3].map(|i| y.get(i).flatten().unwrap().to_bits()),
        [5., 8., 6., 9.].map(f64::to_bits)
    );

    // 1-column wide line with Duration and explicit duration_unit.
    let wide_dur = r#"
recipe_version = "0.5.0"
[bindings.data]
[plot]
kind = "line"
size = { width = 640, height = 400 }
input.wide = { binding = "data", x = "d", x_type = "duration", x_duration_unit = "ms", y = { keys = ["only"] } }
"#;
    let d_vals = DurationValues::new(
        "d",
        DurationUnit::Millisecond,
        [
            Duration::from_nanos(1_000_000),
            Duration::from_nanos(2_500_000),
        ],
    )?;
    let dur_tbl = Bindings::new()
        .bind("d", d_vals)?
        .bind("only", NumericValues::new("only", [10.0, 20.0]))?;
    let RecipeFigure::Line(dur_plot) =
        read_toml(wide_dur)?.build_with(&Bindings::new().bind("data", &dur_tbl)?)?
    else {
        panic!("expected line");
    };
    let dur_rt = recipe_toml(&dur_plot.get_recipe()?);
    assert!(dur_rt.contains(r#"x_type = "duration""#), "{dur_rt}");
    assert!(dur_rt.contains(r#"x_duration_unit = "ms""#), "{dur_rt}");

    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "covers temporal markers auto domain training, exact picking, eligibility rules, and audited codec round-trips"
)]
fn standalone_temporal_markers_train_axes_and_audited_codecs_roundtrip() {
    use lichtung_plot::{
        composition::ImageAsset,
        coordinates::{AxisOptions, AxisRef, AxisSide, SecondaryAxis, TimeTicks, Transform2D},
        data::{AxisValues, TimeValues, Timestamp},
        elements::{DomainUse, GuideRangeEffect, Overlay, Path2D},
        recipe::PlotRecipeScope,
        style::BlendMode,
    };

    let t0 = 1_800_000_000_000_000_000_i128;
    let tv = TimeValues::new(
        "t",
        [
            Timestamp::from_unix_ns(t0).unwrap(),
            Timestamp::from_unix_ns(t0 + 1).unwrap(),
        ],
    )
    .unwrap();
    let sym = Element::path(Path2D::circle(0.0, 0.0, 2.5).unwrap())
        .fill(Paint::solid(Color::rgb(200, 0, 0)));
    let markers = Element::markers(
        AxisValues::Instant(tv),
        AxisValues::Numeric(NumericValues::new("y", [1.0, 2.0])),
        sym,
    )
    .unwrap()
    .marker_source_rows(SourceRows::new([17_usize, 42]).unwrap())
    .unwrap();

    // 1. Standalone temporal markers train X and Y automatically, including exact picking & row_id.
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(800, 600)
        .add(markers.clone())
        .unwrap();
    let pick = plot.render_for_picking().unwrap();
    let pts: Vec<_> = pick
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Point)
        .collect();
    assert_eq!(pts.len(), 2);
    assert_eq!(pts[0].source_rows().unwrap().as_slice(), &[17]);
    assert_eq!(pts[1].source_rows().unwrap().as_slice(), &[42]);
    assert!(pts[1].ink_bounds().unwrap().left() - pts[0].ink_bounds().unwrap().left() > 100.0);

    // Style projection from full temporal Drawing recipe matches direct style recipe and applies cleanly.
    let full = plot.get_recipe().unwrap();
    let projected = full.style().unwrap();
    let direct_style = plot.get_recipe_with_scope(PlotRecipeScope::Style).unwrap();
    assert_eq!(recipe_toml(&projected), recipe_toml(&direct_style));
    let _styled = plot.apply_style(&projected).unwrap();

    // Excluded / invisible / DomainUse::Ignore / Transform2D::panel do NOT train the missing domain.
    let excluded = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(markers.clone().range_effect(GuideRangeEffect::Exclude))
        .unwrap();
    assert!(excluded.encode(Format::svg()).is_err());
    let invisible = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(markers.clone().visible(false))
        .unwrap();
    assert!(invisible.encode(Format::svg()).is_err());
    let ignored = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add_with(
            Layer::new([markers.clone()]),
            Overlay::default().domain(DomainUse::Ignore),
        )
        .unwrap();
    assert!(ignored.encode(Format::svg()).is_err());
    let panel_space = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(markers.clone().transform(Transform2D::panel()))
        .unwrap();
    assert!(panel_space.encode(Format::svg()).is_err());

    // Group recursion DOES train the domain.
    let grouped = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 400)
        .add(Element::group([markers.clone()]))
        .unwrap();
    assert!(!grouped.encode(Format::svg()).unwrap().is_empty());

    // Temporal markers targeting a numeric host scatter axis fail explicitly instead of silently dropping.
    let mismatch = Plot::scatter(
        NumericValues::new("x", [0.0, 10.0]),
        NumericValues::new("y", [0.0, 10.0]),
    )
    .add(markers)
    .unwrap();
    assert!(mismatch.encode(Format::svg()).is_err());

    // 2. Audited Step 6 codec round-trips: BlendMode, rotation, range_effect, pathless ImageAsset, relative ImageAsset, SecondaryAxis temporal options & TimeTicks::function rejection.
    let mem_svg = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="blue"/></svg>"#,
    )
    .unwrap();
    let sec_opts = AxisOptions::default()
        .time_generation(TimeTicks::elapsed(Duration::from_nanos(1_000_000_000)).unwrap());
    let sec = SecondaryAxis::independent(AxisSide::Top)
        .options(sec_opts)
        .unwrap();
    let audited = Plot::drawing()
        .size(320, 240)
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 10.0)
        .secondary_axis(sec)
        .unwrap()
        .add(
            Element::rect(1.0, 1.0, 3.0, 3.0)
                .unwrap()
                .fill(Paint::solid(Color::rgb(120, 60, 180)))
                .blend(BlendMode::ColorDodge)
                .range_effect(GuideRangeEffect::Exclude),
        )
        .unwrap()
        .add(
            Element::rect(2.0, 2.0, 3.0, 3.0)
                .unwrap()
                .fill(Paint::solid(Color::rgb(60, 180, 120)))
                .blend(BlendMode::SoftLight),
        )
        .unwrap()
        .add(Element::image_asset(mem_svg.clone()).range_effect(GuideRangeEffect::Include))
        .unwrap();
    let audited_rec = audited.get_recipe().unwrap();
    let audited_toml = recipe_toml(&audited_rec);
    assert!(
        audited_toml.contains(r#"blend = "color_dodge""#),
        "{audited_toml}"
    );
    assert!(
        audited_toml.contains(r#"blend = "soft_light""#),
        "{audited_toml}"
    );
    assert!(
        audited_toml.contains(r#"range_effect = "exclude""#),
        "{audited_toml}"
    );
    assert!(
        audited_toml.contains(r#"range_effect = "include""#),
        "{audited_toml}"
    );
    assert!(audited_toml.contains("time_generation"), "{audited_toml}");
    let img_binding = audited_rec.bindings()[0].name().to_owned();
    let rebuilt_audited = audited_rec
        .build_with(&Bindings::new().bind(&img_binding, &mem_svg).unwrap())
        .unwrap();
    assert_eq!(
        rebuilt_audited.encode(Format::svg()).unwrap().as_ref(),
        audited.encode(Format::svg()).unwrap().as_ref()
    );

    // Relative path ImageAsset resolves against the recipe file's directory, not CWD.
    let tmp = tempfile::tempdir().unwrap();
    let sub = tmp.path().join("nested");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(
        sub.join("pic.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6" fill="green"/></svg>"#,
    )
    .unwrap();
    let rel_recipe_path = sub.join("rel.toml");
    std::fs::write(
        &rel_recipe_path,
        r#"
recipe_version = "0.5.0"
[plot]
kind = "drawing"
size = { width = 120, height = 80 }
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{ kind = "image_asset", asset = "pic.svg", width = 16.0, height = 16.0 }]
"#,
    )
    .unwrap();
    assert!(Recipe::read(&rel_recipe_path).unwrap().build().is_ok());

    // SecondaryAxis with TimeTicks::function callback rejects portable export.
    let cb_sec = SecondaryAxis::independent(AxisSide::Top)
        .options(
            AxisOptions::default().time_generation(TimeTicks::function(|_| {
                Ok(lichtung_plot::coordinates::TimeTickPositions::Dates(
                    Vec::new(),
                ))
            })),
        )
        .unwrap();
    let cb_sec_plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .x_limits(0.0, 1.0)
        .y_limits(0.0, 1.0)
        .secondary_axis(cb_sec)
        .unwrap();
    assert!(cb_sec_plot.get_recipe().is_err());

    // SecondaryAxis temporal date window & exact_ticks round-trip.
    let sec_date_toml = r#"
recipe_version = "0.5.0"
[plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false
axes.x.window = [0.0, 10.0]
axes.y.window = [0.0, 10.0]
secondary_axes = [{ side = "top", kind = "independent", window = [{ date = "2026-01-01" }, { date = "2026-01-10" }], exact_ticks = [{ position = { date = "2026-01-05" }, label = "mid" }] }]
"#;
    let RecipeFigure::Drawing(sec_date_plot) = read_toml(sec_date_toml).unwrap().build().unwrap()
    else {
        panic!("expected drawing");
    };
    let sec_rt = recipe_toml(&sec_date_plot.get_recipe().unwrap());
    assert!(sec_rt.contains("2026-01-01"), "{sec_rt}");
    assert!(sec_rt.contains("2026-01-05"), "{sec_rt}");

    // Element rotation survives read_element -> get_recipe round-trip.
    let rot_toml = r#"
recipe_version = "0.5.0"
[plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{ kind = "rect", x = 1.0, y = 1.0, width = 2.0, height = 2.0, rotation = 25.0 }]
"#;
    let RecipeFigure::Drawing(rot_plot) = read_toml(rot_toml).unwrap().build().unwrap() else {
        panic!("expected drawing");
    };
    assert!(recipe_toml(&rot_plot.get_recipe().unwrap()).contains("rotation = 25"));
}

#[test]
fn detached_text_rebound_through_a_frozen_recipe_keeps_its_glyphs() -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::Transform2D;

    fn paths(bytes: &[u8]) -> Vec<&str> {
        std::str::from_utf8(bytes)
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("<path "))
            .collect()
    }

    // Drop the source and its output before capturing and rebuilding the binding.
    let (piece, expected_png, expected_svg) = {
        let src = Plot::drawing().size(200, 100).add(
            Element::text("Frozen words")
                .transform(Transform2D::figure_px())
                .offset(80., 40.)?,
        )?;
        let out = src.render()?;
        let piece = out.drawn_element(&src.element_ref(ElementQuery::root())?)?;
        (
            piece,
            out.encode(Format::png())?,
            out.encode(Format::svg())?,
        )
    };
    let mut recipe = Plot::drawing()
        .size(200, 100)
        .add(Element::frozen(piece.clone()))?
        .get_recipe()?;
    let old = recipe.bindings()[0].name().to_owned();
    recipe.rename_binding(&old, "kept")?;
    let rebuilt = recipe
        .build_with(&Bindings::new().bind("kept", &piece)?)?
        .render()?;
    assert_eq!(rebuilt.encode(Format::png())?, expected_png);
    let outlined = rebuilt.encode(Format::svg())?;
    let actual = paths(&outlined);
    assert!(!actual.is_empty());
    assert_eq!(actual, paths(&expected_svg));
    let preserved = rebuilt.encode(Format::svg().preserve_text(true))?;
    assert!(std::str::from_utf8(&preserved)
        .unwrap()
        .contains(">Frozen words<"));
    Ok(())
}

#[test]
fn standalone_fresh_text_uses_the_selected_panel_and_expands_custom_units_once(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ComposeOptions, ImageAsset, Placement},
        coordinates::Transform2D,
        elements::{CustomElementCallback, CustomElementScope},
        operation::{CancelToken, OperationOptions},
        CategoryValues, Error,
    };
    use std::sync::{Arc, Mutex};

    let display = |out: &lichtung_plot::Output| -> lichtung_plot::Result<String> {
        Ok(String::from_utf8(out.encode(Format::svg().preserve_text(true))?.to_vec()).unwrap())
    };
    // Only the right panel can project this data-space label into its domain.
    let panel = |limit| {
        Plot::scatter(
            NumericValues::new("x", [0., limit]),
            NumericValues::new("y", [0., limit]),
        )
    };
    let two_panel = Canvas::grid(1, 2)?
        .size(360, 160)
        .panel(0, 0, panel(1.))?
        .panel(0, 1, panel(20.))?
        .render()?;
    let data_label = Element::text("Peak").at((5., 10.), Transform2D::data())?;
    let borrowed = two_panel.compose([
        Placement::at(data_label, (0., 0.))?.projection_from(PanelPath::root().panel(0, 1))
    ])?;
    let svg = display(borrowed.output())?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let peak = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("Peak"))
        .unwrap();
    let x = peak.attribute("x").unwrap().parse::<f64>().unwrap();
    assert!(
        (two_panel.width() / 2. ..two_panel.width()).contains(&x),
        "{x}"
    );

    // The local fallback on a flat base has no borrowed font environment.
    let flat = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="230" height="140"></svg>"#,
    )?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let groups = Layer::new([Element::custom(
        CustomElementScope::Group,
        CustomElementCallback::new(move |ctx| {
            let Some(lichtung_plot::data::RawKey::String(key)) = &ctx.group else {
                panic!("expected an original string key")
            };
            seen.lock()
                .unwrap()
                .push((key.clone(), ctx.row_slots.clone()));
            Ok(vec![Element::text(format!("Group {key}"))
                .transform(Transform2D::figure_px())
                .offset(50., if key == "B" { 40. } else { 80. })?])
        }),
    )
    .viewport(lichtung_plot::layout::Rect::new(0., 0., 230., 140.)?)])
    .x(NumericValues::new("x", [1., 2., 3.]))?
    .y(NumericValues::new("y", [4., 5., 6.]))?
    .group(CategoryValues::new("g", ["B", "A", "B"])?)?;
    let composed = flat.compose([Placement::at(groups, (0., 0.))?])?;
    let expected = [("B".to_owned(), vec![0, 2]), ("A".to_owned(), vec![1])];
    assert_eq!(*calls.lock().unwrap(), expected);
    let svg = display(composed.output())?;
    assert!(svg.contains("Group B") && svg.contains("Group A"));
    composed.output().encode(Format::png())?;
    assert_eq!(*calls.lock().unwrap(), expected);

    // Cancel during expansion, after the first real row has been reached.
    let base = Plot::drawing().size(230, 140).render()?;
    let mid_token = CancelToken::new();
    let mid_token_cb = mid_token.clone();
    let mid_calls = Arc::new(Mutex::new(Vec::<usize>::new()));
    let mid_calls_cb = Arc::clone(&mid_calls);
    let mid_layer = Layer::new([Element::custom(
        CustomElementScope::Row,
        CustomElementCallback::new(move |ctx| {
            mid_calls_cb.lock().unwrap().push(ctx.row_slots[0]);
            mid_token_cb.cancel();
            Ok(vec![Element::text("Row 0")])
        }),
    )])
    .x(NumericValues::new("x", [1.0, 2.0]))?
    .y(NumericValues::new("y", [3.0, 4.0]))?;
    let mid_err = base
        .compose_with_operation(
            [Placement::at(mid_layer, (0., 0.))?],
            ComposeOptions::default(),
            &OperationOptions::default().cancellation(mid_token),
        )
        .unwrap_err();
    assert!(matches!(mid_err, Error::Cancelled));
    assert_eq!(*mid_calls.lock().unwrap(), vec![0]);
    Ok(())
}
