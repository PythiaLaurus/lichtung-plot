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
fn portable_row_id_override_survives_reorder_and_rejects_missing_row_without_birth_tokens() {
    let x = NumericValues::new("x", [1.0, 2.0, 3.0]);
    let y = NumericValues::new("y", [2.0, 4.0, 6.0]);
    let rows = SourceRows::new([17, 42, 71]).expect("unique source rows");
    let plot = Plot::scatter(x, y).source_rows(rows).size(480, 320);
    let prim = plot.element_ref(LayerSlot::Primary).expect("primary ref");
    let pt = plot
        .elements(
            ElementQuery::default()
                .parent(prim)
                .role(ElementRole::Point),
        )
        .expect("point children")
        .into_iter()
        .next()
        .expect("point ref");
    let row_42 = pt.row_id(42);
    let plot = plot
        .edit_elements([row_42], [ElementEdit::point_size(18.0).expect("size")])
        .expect("edit row 42");

    let recipe = plot.get_recipe().expect("capture recipe");
    let toml = recipe_toml(&recipe);
    assert!(
        toml.contains("row_id = 42"),
        "missing portable row_id:\n{toml}"
    );
    assert!(
        !toml.to_lowercase().contains("instance"),
        "leaked birth token:\n{toml}"
    );

    // Reorder rows so original id 42 moves from slot 1 to slot 2.
    let reordered = Bindings::new()
        .bind("x", NumericValues::new("x", [3.0, 1.0, 2.0]))
        .expect("bind x")
        .bind("y", NumericValues::new("y", [6.0, 2.0, 4.0]))
        .expect("bind y")
        .bind("source_rows", SourceRows::new([71, 17, 42]).expect("rows"))
        .expect("bind source_rows");
    let RecipeFigure::Scatter(rebuilt) = recipe.build_with(&reordered).expect("rebuild reordered")
    else {
        panic!("expected rebuilt Scatter figure");
    };
    let svg_rebuilt = rebuilt.encode(Format::svg()).expect("render rebuilt");
    let svg_plain = Plot::scatter(
        NumericValues::new("x", [3.0, 1.0, 2.0]),
        NumericValues::new("y", [6.0, 2.0, 4.0]),
    )
    .source_rows(SourceRows::new([71, 17, 42]).expect("rows"))
    .size(480, 320)
    .encode(Format::svg())
    .expect("render plain");
    assert_ne!(
        svg_rebuilt, svg_plain,
        "row_id(42) override did not render after reorder"
    );

    // Missing original id 42 must fail atomically.
    let missing = Bindings::new()
        .bind("x", NumericValues::new("x", [1.0, 2.0, 3.0]))
        .expect("x")
        .bind("y", NumericValues::new("y", [2.0, 4.0, 6.0]))
        .expect("y")
        .bind("source_rows", SourceRows::new([17, 99, 71]).expect("rows"))
        .expect("rows");
    assert!(
        recipe.build_with(&missing).is_err(),
        "missing row_id 42 must fail recipe rebind"
    );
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
    let bad_dag = r#"
recipe_version = "0.4.0"
[base]
text = { content = "hello" }
[sources.base]
text = { content = "clash" }
placements = []
"#;
    assert!(
        read_toml(bad_dag).and_then(|r| r.composition()).is_err(),
        "reserved source node name 'base' must be rejected"
    );

    // Extraneous keys in AxisScale recipes are rejected.
    let bad_scale = r#"
recipe_version = "0.4.0"
[plot]
kind = "scatter"
[plot.input.xy]
x = [1.0, 2.0]
y = [1.0, 2.0]
[plot.axes.x]
scale = { kind = "log", base = 10.0, linear_width = 1.0 }
"#;
    assert!(
        read_toml(bad_scale).and_then(|r| r.build()).is_err(),
        "extraneous AxisScale field must be rejected"
    );

    // AxisScale::log requires base > 1.0.
    assert!(AxisScale::log(0.5).is_err());
    assert!(AxisScale::log(1.0).is_err());
    assert!(AxisScale::log(2.0).is_ok());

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
    let t_svg = String::from_utf8(
        tp_ok
            .encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(t_svg.contains("JAN1") && t_svg.contains("JAN10"));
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
    let t_svg2 = String::from_utf8(
        tp_rebuilt
            .encode(Format::svg().preserve_text(true))
            .expect("svg")
            .to_vec(),
    )
    .expect("utf8");
    assert!(t_svg2.contains("JAN1") && t_svg2.contains("JAN10"));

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
    use lichtung_plot::scales::{ColorChannel, SizeScale, WidthScale};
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
    let tile_toml = recipe_toml(&tile_plot.get_recipe().expect("tile recipe"));
    assert!(
        tile_toml.contains("kind = \"tile\"")
            && tile_toml.contains("square = true")
            && tile_toml.contains("inflect = true")
            && tile_toml.contains("space = \"data\""),
        "missing tile/curve recipe fields:\n{tile_toml}"
    );
    let _ = read_toml(&tile_toml)
        .expect("read tile")
        .build()
        .expect("rebuild tile/curve");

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

    // 8. Complete authored DataRole inventory (endpoints, arc sweep vs stop, text, channels)
    //    with bumped DataRoleRef revision on rebind.
    let ep_layer = Layer::new([Element::segment_template()])
        .endpoints(
            NumericValues::new("x0", [0.0, 1.0]),
            NumericValues::new("y0", [0.0, 1.0]),
            NumericValues::new("x1", [2.0, 3.0]),
            NumericValues::new("y1", [2.0, 3.0]),
        )
        .expect("ep")
        .text(CategoryValues::new("t", ["a", "b"]).expect("t"))
        .expect("text")
        .point_color(ColorChannel::numeric(NumericValues::new("c", [1.0, 2.0])))
        .expect("pc")
        .point_size(
            NumericValues::new("s", [1.0, 2.0]),
            SizeScale::radius(2.0, 6.0).expect("ss"),
        )
        .expect("ps")
        .line_width(
            NumericValues::new("w", [1.0, 2.0]),
            WidthScale::linear(1.0, 3.0).expect("ws"),
        )
        .expect("lw");
    let ep_infos = ep_layer.data_roles();
    let ep_roles: Vec<DataRole> = ep_infos
        .iter()
        .filter_map(lichtung_plot::data::DataRoleInfo::role)
        .collect();
    for expected in [
        DataRole::X0,
        DataRole::Y0,
        DataRole::X1,
        DataRole::Y1,
        DataRole::Text,
        DataRole::PointColor,
        DataRole::PointSize,
        DataRole::LineWidth,
    ] {
        assert!(ep_roles.contains(&expected), "missing role {expected:?}");
    }
    assert!(
        !ep_roles.contains(&DataRole::Labels),
        "Layer::text must report DataRole::Text, not Labels"
    );
    let rev_before = ep_infos
        .iter()
        .find(|i| i.role() == Some(DataRole::Text))
        .expect("text info")
        .reference()
        .clone();
    let ep_updated = ep_layer
        .text(CategoryValues::new("t2", ["c", "d"]).expect("t2"))
        .expect("text2");
    let rev_after = ep_updated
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
    assert!(as_roles.contains(&DataRole::Radius));
    assert!(as_roles.contains(&DataRole::Start));
    assert!(as_roles.contains(&DataRole::Sweep));
    assert!(!as_roles.contains(&DataRole::Stop));
    assert!(Path2D::arc((0.0, 0.0), 5.0, 0.0, ArcEnd::sweep(90.0), AngleUnit::Degree).is_ok());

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
    for k in 0..=10 {
        let t = f64::from(k) / 10.0;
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

    // 5. Normalization::Binned renders discrete blocks + all boundary labels without crashing validate_linear_gradient
    //    across Heatmap, Beeswarm, and Scatter.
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
    .continuous_color_scale(binned_scale.clone());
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

    let bee_binned = Plot::beeswarm_colored(
        CategoryValues::new("g", ["G1", "G1", "G1"]).expect("g"),
        NumericValues::new("y", [1.0, 2.0, 3.0]),
        NumericValues::new("c", [1.0, 4.0, 9.0]),
    )
    .continuous_color_scale(binned_scale.clone());
    let bee_svg = String::from_utf8(
        bee_binned
            .encode(Format::svg().preserve_text(true))
            .expect("bee binned")
            .to_vec(),
    )
    .expect("utf8");
    assert!(bee_svg.contains(">2<") && bee_svg.contains(">5<"));

    let scat_binned = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0, 3.0]),
        NumericValues::new("y", [1.0, 2.0, 3.0]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new(
        "c",
        [1.0, 4.0, 9.0],
    )))
    .continuous_color_scale(binned_scale);
    let scat_svg = String::from_utf8(
        scat_binned
            .encode(Format::svg().preserve_text(true))
            .expect("scat binned")
            .to_vec(),
    )
    .expect("utf8");
    assert!(scat_svg.contains(">2<") && scat_svg.contains(">5<"));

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

    // 7. ComponentColorScale recipe roundtrip for CieLab/CieLch/DisplayP3 + Circle clip + >24 cells + strict keys.
    for sp in [
        ColorSpace::CieLab,
        ColorSpace::CieLch,
        ColorSpace::DisplayP3,
    ] {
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
        .space(sp)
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
                sc.clone(),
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
        let bad_txt = txt.replace("kind = \"table\"", "kind = \"table\", mode = \"srgb_add\"");
        assert!(
            read_toml(&bad_txt).is_err(),
            "table ComponentColorScale must reject combine-only key `mode`"
        );
    }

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
#[expect(
    clippy::too_many_lines,
    reason = "verifies primary/authored sub-member drawn_element, DrawnSelector, Composite forwarding, and portability"
)]
fn drawn_selector_submember_extraction_composite_forwarding_and_portability() {
    use lichtung_plot::composition::{CompositionSource, Placement};
    use lichtung_plot::data::SourceRows;
    use lichtung_plot::elements::{DrawnSelector, ElementSide};
    use lichtung_plot::layout::Rect;
    use lichtung_plot::scales::{ColorChannel, Normalization};
    use lichtung_plot::CategoryValues;

    // 1. Primary Scatter sub-member drawn_element(row_id / row_slot / group) + select_drawn + Composite forwarding.
    let sc = Plot::scatter(
        NumericValues::new("x", [1.0, 5.0, 9.0]),
        NumericValues::new("y", [2.0, 6.0, 2.0]),
    )
    .hue(CategoryValues::new("g", ["A", "B", "A"]).expect("hue"))
    .source_rows(SourceRows::new([100, 200, 300]).expect("rows"));
    let prim = sc.element_ref(LayerSlot::Primary).expect("prim");
    let pt_ref = sc
        .elements(
            ElementQuery::default()
                .parent(prim)
                .role(ElementRole::Point),
        )
        .expect("q")
        .into_iter()
        .next()
        .expect("pt");
    let out = sc.render().expect("render");
    let all_drawn = out.drawn_element(&pt_ref).expect("whole pts");
    let one_id = out
        .drawn_element(&pt_ref.row_id(200))
        .expect("row_id 200 drawn");
    let one_slot = out
        .drawn_element(&pt_ref.row_slot(1))
        .expect("row_slot 1 drawn");
    assert!(
        !one_id.is_empty() && one_id.width() < all_drawn.width(),
        "single row_id point width ({}) must be strictly smaller than full scatter width ({})",
        one_id.width(),
        all_drawn.width()
    );
    assert!(
        (one_id.width() - one_slot.width()).abs() < 1e-6,
        "row_id(200) and row_slot(1) must extract the exact same frozen point"
    );
    let sel_id = out
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Primary)
                .role(ElementRole::Point)
                .row_id(200),
        )
        .expect("select_drawn row_id");
    assert!((sel_id.width() - one_id.width()).abs() < 1e-6);
    let sel_grp = out
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Primary)
                .role(ElementRole::Point)
                .group("B"),
        )
        .expect("select_drawn group B");
    assert!(!sel_grp.is_empty() && sel_grp.width() < all_drawn.width());

    // Declaration-only selector must NOT become ambiguous because sub-member entries exist.
    let sel_decl = out
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Primary)
                .role(ElementRole::Point),
        )
        .expect("declaration selector stays unique");
    assert!((sel_decl.width() - all_drawn.width()).abs() < 1e-6);

    // Composite forwards drawn_element / drawn_element_in / select_drawn directly.
    let comp = out
        .compose([Placement::boxed(
            one_id.clone(),
            Rect::new(10.0, 10.0, 30.0, 30.0).expect("rect"),
        )
        .expect("place")])
        .expect("compose");
    assert!(!comp
        .drawn_element(&pt_ref.row_id(200))
        .expect("comp drawn")
        .is_empty());
    assert!(!comp
        .drawn_element_in(&PanelPath::root(), &pt_ref.row_id(200))
        .expect("comp drawn_in")
        .is_empty());
    assert!(!comp
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Primary)
                .role(ElementRole::Point)
                .row_id(200),
        )
        .expect("comp select_drawn")
        .is_empty());

    // 2. Boxplot side + group selector.
    let bp = Plot::boxplot(
        CategoryValues::new("c", ["L", "L", "L", "L", "R", "R", "R", "R"]).expect("c"),
        NumericValues::new("v", [1.0, 2.0, 3.0, 9.0, 4.0, 5.0, 6.0, 12.0]),
    );
    let bp_out = bp.render().expect("bp render");
    let upper_whisker = bp_out
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Primary)
                .role(ElementRole::Whisker)
                .side(ElementSide::Upper)
                .group("L"),
        )
        .expect("boxplot upper whisker for L");
    assert!(!upper_whisker.is_empty());

    // 3. Authored layer per-row sub-member drawn_element (without PickFrame) + element_path.
    let auth_layer = Layer::new([Element::point().name("dot").expect("nm")])
        .x(NumericValues::new("x", [1.0, 8.0]))
        .expect("x")
        .y(NumericValues::new("y", [2.0, 7.0]))
        .expect("y")
        .source_rows(SourceRows::new([55, 66]).expect("sr"))
        .expect("bind sr");
    let auth_plot = lichtung_plot::Drawing::new()
        .x_limits(0.0, 10.0)
        .y_limits(0.0, 10.0)
        .add(auth_layer)
        .expect("add");
    let auth_layer_ref = auth_plot
        .element_ref(LayerSlot::Added(0))
        .expect("layer ref");
    let dot_ref = auth_plot
        .elements(ElementQuery::default().parent(auth_layer_ref).name("dot"))
        .expect("dot q")
        .into_iter()
        .next()
        .expect("dot ref");
    let auth_out = auth_plot.render().expect("auth render");
    let dot_66 = auth_out
        .drawn_element(&dot_ref.row_id(66))
        .expect("authored row_id 66");
    let dot_all = auth_out.drawn_element(&dot_ref).expect("authored all");
    assert!(!dot_66.is_empty() && dot_66.width() < dot_all.width());
    let dot_by_path = auth_out
        .select_drawn(
            &DrawnSelector::new()
                .slot(LayerSlot::Added(0))
                .element_path([0])
                .row_id(66),
        )
        .expect("select authored by element_path + row_id");
    assert!((dot_by_path.width() - dot_66.width()).abs() < 1e-6);

    // 4. DAG recipe DrawnSelector rejects mutually exclusive row_id + row_slot.
    let bad_dag = r#"
[recipe]
version = "0.4.0"

[composition.sources.s]
plot = { kind = "scatter", x = { binding = "x" }, y = { binding = "y" } }

[composition]
base = { source = "s" }

[[composition.items]]
drawn = { source = "s", selector = { slot = "primary", role = "point", row_id = 1, row_slot = 0 } }
at = { x = 10.0, y = 10.0 }
"#;
    assert!(
        read_toml(bad_dag).is_err(),
        "DAG DrawnSelector with both row_id and row_slot must be rejected"
    );

    // 5. Authored layer with non-portable custom normalization in ComponentColorScale fails portability.
    let custom_norm = Normalization::function(Ok, Ok);
    let non_port_scale = lichtung_plot::scales::ComponentColorScale::table(
        lichtung_plot::scales::ColorLut::new(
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
    .expect("tbl")
    .table_normalizations([custom_norm, Normalization::linear()])
    .expect("norms");
    let np_layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [0.0, 1.0]))
        .expect("x")
        .y(NumericValues::new("y", [0.0, 1.0]))
        .expect("y")
        .point_color(
            ColorChannel::components(
                [
                    NumericValues::new("u", [0.0, 1.0]),
                    NumericValues::new("v", [0.0, 1.0]),
                ],
                non_port_scale,
            )
            .expect("cc"),
        )
        .expect("pc");
    let plan = lichtung_plot::composition::CompositionPlan::new(
        CompositionSource::from(sc),
        [Placement::boxed(np_layer, Rect::new(0.0, 0.0, 50.0, 50.0).expect("r")).expect("p")],
    )
    .expect("plan");
    assert!(
        plan.get_recipe().is_err(),
        "non-portable ComponentColorScale inside Layer must fail CompositionPlan::get_recipe"
    );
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
#[expect(
    clippy::too_many_lines,
    reason = "verifies component color recipe domains, overlay ownership, and slot addressing end to end"
)]
fn component_color_recipe_domains_overlay_ownership_and_slot_addressing() {
    use lichtung_plot::{
        data::{BindingSelector, DataSourceInfo, DataSourceRef, RawKey},
        elements::{ElementQuery, LayerSlot},
        output::Format,
        recipe::{Bindings, RecipeFigure},
        scales::{
            ColorChannel, ColorLut, ColorSpace, ComponentColorScale, SizeScale, TableSampling,
            WidthScale,
        },
        style::OpaqueColor,
        CategoryValues, NumericValues, Plot,
    };

    let lut = ColorLut::from_opaque(
        2,
        2,
        [
            OpaqueColor::rgb(0, 0, 0),
            OpaqueColor::rgb(255, 0, 0),
            OpaqueColor::rgb(0, 255, 0),
            OpaqueColor::rgb(255, 255, 0),
        ],
    )
    .expect("lut");
    let scale = ComponentColorScale::table(lut)
        .expect("table")
        .sampling(TableSampling::Bilinear)
        .expect("bilinear")
        .space(ColorSpace::Srgb)
        .expect("srgb");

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
            scale.clone(),
        )
        .expect("components"),
    )
    .point_size(
        sel_num("w", 4, [2.0, 4.0, 6.0], &batch2),
        SizeScale::default(),
    )
    .size(480, 320);

    let recipe = p.get_recipe().expect("recipe");
    assert_eq!(recipe.bindings().len(), 1);
    assert_eq!(recipe.bindings()[0].name(), "data");
    for req in recipe.bindings()[0].requirements() {
        assert_eq!(
            req.shape(),
            &["plot.rows"],
            "role {} should share plot.rows",
            req.role()
        );
    }
    let reqs: Vec<(&str, &BindingSelector)> = recipe.bindings()[0]
        .requirements()
        .iter()
        .map(|r| (r.role(), r.selector()))
        .collect();
    assert!(reqs.contains(&(
        "plot.point_color.values.c0",
        &BindingSelector::Key(RawKey::from("u"))
    )));
    assert!(reqs.contains(&(
        "plot.point_color.values.c1",
        &BindingSelector::Key(RawKey::from("v"))
    )));
    assert!(reqs.contains(&(
        "plot.point_size.values",
        &BindingSelector::Key(RawKey::from("w"))
    )));

    // Style projection strips mapped point_color / point_size bindings cleanly.
    let style = recipe.style().expect("style");
    assert!(style.bindings().is_empty());

    // Line width also shares plot.rows on a single table binding.
    let ln = Plot::line(
        sel_num("x", 0, [1.0, 2.0, 3.0], &src),
        sel_num("y", 1, [2.0, 3.0, 4.0], &src),
    )
    .line_width(
        sel_num("w", 4, [1.0, 2.0, 3.0], &batch2),
        WidthScale::default(),
    );
    let ln_recipe = ln.get_recipe().expect("line recipe");
    assert_eq!(ln_recipe.bindings().len(), 1);
    for req in ln_recipe.bindings()[0].requirements() {
        assert_eq!(req.shape(), &["plot.rows"]);
    }

    // Categorical point_color shares plot.rows too.
    let cat_info = DataSourceInfo::selected(
        batch2,
        BindingSelector::Key(RawKey::from("g")),
        Some(vec![RawKey::from("g")]),
        vec![4],
        vec![3, 5],
        vec![3],
    );
    let sc_cat = Plot::scatter(
        sel_num("x", 0, [1.0, 2.0, 3.0], &src),
        sel_num("y", 1, [1.0, 2.0, 1.0], &src),
    )
    .point_color(ColorChannel::categorical(
        CategoryValues::new("g", ["a", "b", "a"])
            .expect("cat")
            .with_source(cat_info)
            .expect("src"),
    ));
    let cat_recipe = sc_cat.get_recipe().expect("cat recipe");
    assert_eq!(cat_recipe.bindings().len(), 1);
    for req in cat_recipe.bindings()[0].requirements() {
        assert_eq!(req.shape(), &["plot.rows"]);
    }

    // Channel-level `binding = "obs"` is honored on components color channel.
    let ch_binding_toml = r##"
recipe_version = "0.4.0"
[bindings.obs]
[plot]
kind = "scatter"
input.xy = { binding = "obs", x = "x", y = "y" }
point_color = { kind = "components", binding = "obs", values = { c0 = "u", c1 = "v" }, scale = { kind = "table", rows = 2, cols = 2, entries = ["#000000", "#FF0000", "#00FF00", "#FFFF00"], sampling = "bilinear", space = "srgb" } }
"##;
    let parsed_cb = read_toml(ch_binding_toml).expect("parse channel binding");
    assert_eq!(parsed_cb.bindings().len(), 1);
    assert_eq!(parsed_cb.bindings()[0].name(), "obs");
    let tbl = Bindings::new()
        .bind("v", NumericValues::new("v", [10.0, 20.0]))
        .expect("v")
        .bind("x", NumericValues::new("x", [1.0, 2.0]))
        .expect("x")
        .bind("u", NumericValues::new("u", [0.0, 10.0]))
        .expect("u")
        .bind("y", NumericValues::new("y", [3.0, 4.0]))
        .expect("y");
    let b = Bindings::new().bind("obs", &tbl).expect("bind obs");
    let RecipeFigure::Scatter(built_cb) = parsed_cb.build_with(&b).expect("build") else {
        panic!("expected scatter");
    };
    assert!(!built_cb.encode(Format::svg()).expect("svg").is_empty());

    // Scientific overlay of p.clone() MUST NOT accidentally merge with host `data`,
    // and removing slot 0 keeps array-index addressing valid for rename_binding / set_selector.
    let mut with_overlays = p
        .clone()
        .overlay(p.clone())
        .expect("ov0")
        .overlay(p.clone())
        .expect("ov1");
    let r_both = with_overlays.get_recipe().expect("both overlays");
    let names_both: Vec<&str> = r_both
        .bindings()
        .iter()
        .map(lichtung_plot::recipe::BindingInfo::name)
        .collect();
    assert_eq!(names_both, vec!["data", "layer_0_data", "layer_1_data"]);

    let slot0_ref = with_overlays
        .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
        .expect("slot 0 ref");
    with_overlays = with_overlays
        .remove_elements([slot0_ref])
        .expect("remove slot 0");
    let mut r_after = with_overlays.get_recipe().expect("after remove");
    assert_eq!(
        r_after
            .bindings()
            .iter()
            .map(lichtung_plot::recipe::BindingInfo::name)
            .collect::<Vec<_>>(),
        vec!["data", "layer_0_data"]
    );
    r_after
        .rename_binding("layer_0_data", "overlay_obs")
        .expect("rename surviving overlay binding");
    r_after
        .set_selector(
            "plot.added_layers[0].plot.point_color.values.c0",
            BindingSelector::Key(RawKey::from("v")),
        )
        .expect("set_selector on surviving overlay after slot 0 removal");
    assert!(r_after
        .bindings()
        .iter()
        .any(|bi| bi.name() == "overlay_obs"));
}

#[test]
#[expect(
    clippy::similar_names,
    clippy::too_many_lines,
    reason = "end-to-end authored layer, overlay split, and temporal recipe contract test"
)]
fn authored_layer_and_overlay_split_portable_rebind_and_temporal_contracts() {
    use lichtung_plot::data::{
        BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, Date, DateValues, RawKey,
        TimeValues, TimeZone, Timestamp,
    };
    use lichtung_plot::elements::{AngleUnit, Overlay};
    use lichtung_plot::layout::FacetCell;
    use lichtung_plot::recipe::{BindingInfo, PlotRecipeScope};
    use lichtung_plot::scales::{ColorChannel, ColorLut, ComponentColorScale, WidthScale};
    use lichtung_plot::CategoryValues;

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

    // 1. Authored Layer bound to one table with points, channels, row IDs, endpoints, bounds, text,
    //    split, and markers nested inside a Group -> single `layer_0_data` binding with exact keys.
    let sref = DataSourceRef::capture();
    let cols = 16;
    let rows = 2;
    let mk_num = |k: &str, idx: usize, v: [f64; 2]| {
        NumericValues::new(k, v)
            .retain(
                sel_info(&sref, k, idx, rows, cols),
                1,
                Some((RawKey::from(k), k.to_owned())),
            )
            .expect("retain num")
    };
    let mk_cat = |k: &str, idx: usize, v: [&str; 2]| {
        CategoryValues::new(k, v)
            .expect("cat")
            .retain(
                sel_info(&sref, k, idx, rows, cols),
                1,
                Some((RawKey::from(k), k.to_owned())),
            )
            .expect("retain cat")
    };
    let sr = SourceRows::new([17_usize, 42])
        .expect("sr")
        .retain(
            sel_info(&sref, "id", 2, rows, cols),
            1,
            Some((RawKey::from("id"), "id".to_owned())),
        )
        .expect("retain sr");
    let bi_scale = ComponentColorScale::table(
        ColorLut::new(
            2,
            2,
            vec![
                Color::rgb(20, 20, 20),
                Color::rgb(220, 20, 20),
                Color::rgb(20, 200, 20),
                Color::rgb(240, 220, 20),
            ],
        )
        .expect("lut"),
    )
    .expect("table");
    let markers_el = Element::markers(
        mk_num("u", 0, [1.0, 2.0]),
        mk_num("v", 1, [10.0, 20.0]),
        Element::rect(-1.0, -1.0, 2.0, 2.0).expect("sym rect"),
    )
    .expect("markers")
    .marker_source_rows(sr.clone())
    .expect("marker sr");
    let authored = Layer::new([
        Element::point(),
        Element::segment_template(),
        Element::ribbon_template(),
        Element::group([markers_el]),
    ])
    .name("obs")
    .expect("name")
    .x(mk_num("u", 0, [1.0, 2.0]))
    .expect("x")
    .y(mk_num("v", 1, [10.0, 20.0]))
    .expect("y")
    .source_rows(sr)
    .expect("sr")
    .hue(mk_cat("h", 3, ["g1", "g2"]))
    .expect("hue")
    .group(mk_cat("grp", 4, ["p", "p"]))
    .expect("grp")
    .endpoints(
        mk_num("x0", 5, [0.0, 1.0]),
        mk_num("y0", 6, [5.0, 15.0]),
        mk_num("x1", 7, [1.0, 2.0]),
        mk_num("y1", 8, [10.0, 20.0]),
    )
    .expect("endpoints")
    .lower(mk_num("lo", 9, [8.0, 18.0]))
    .expect("lower")
    .upper(mk_num("hi", 10, [12.0, 22.0]))
    .expect("upper")
    .text(mk_cat("lbl", 11, ["first", "second"]))
    .expect("text")
    .point_color(
        ColorChannel::components(
            [mk_num("c0", 12, [0.0, 1.0]), mk_num("c1", 13, [1.0, 0.0])],
            bi_scale.clone(),
        )
        .expect("components"),
    )
    .expect("point_color")
    .point_size(
        mk_num("sz", 14, [1.0, 4.0]),
        SizeScale::area(3.0, 9.0).expect("ss"),
    )
    .expect("ps")
    .line_width(
        mk_num("lw", 15, [1.0, 2.0]),
        WidthScale::linear(1.0, 4.0).expect("ws"),
    )
    .expect("lw");

    let drawing = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .expect("axes")
        .size(640, 420)
        .add(authored)
        .expect("add authored");
    let added_ref = drawing.element_ref(LayerSlot::Added(0)).expect("added 0");
    let pt_ref = drawing
        .element_ref(
            ElementQuery::default()
                .parent(added_ref)
                .role(ElementRole::Point),
        )
        .expect("point ref")
        .row_id(42);
    let drawing = drawing
        .edit_elements([pt_ref], [ElementEdit::point_size(11.0).unwrap()])
        .expect("edit row 42");
    let rec = drawing.get_recipe().expect("drawing recipe");
    assert_eq!(rec.bindings().len(), 1);
    assert_eq!(rec.bindings()[0].name(), "layer_0_data");
    let keys: std::collections::BTreeSet<String> = rec.bindings()[0]
        .requirements()
        .iter()
        .filter_map(|req| match req.selector() {
            BindingSelector::Key(RawKey::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    for expected_key in [
        "u", "v", "id", "h", "grp", "x0", "y0", "x1", "y1", "lo", "hi", "lbl", "c0", "c1", "sz",
        "lw",
    ] {
        assert!(keys.contains(expected_key), "missing key {expected_key}");
    }

    // Rebind with reversed rows (row_id 42 now at slot 0, row_id 17 at slot 1) + new coordinates.
    let new_tbl = Bindings::new()
        .bind("u", NumericValues::new("u", [9.0, 3.0]))
        .unwrap()
        .bind("v", NumericValues::new("v", [90.0, 30.0]))
        .unwrap()
        .bind("id", SourceRows::new([42_usize, 17]).unwrap())
        .unwrap()
        .bind("h", CategoryValues::new("h", ["g2", "g1"]).unwrap())
        .unwrap()
        .bind("grp", CategoryValues::new("grp", ["p", "p"]).unwrap())
        .unwrap()
        .bind("x0", NumericValues::new("x0", [8.0, 2.0]))
        .unwrap()
        .bind("y0", NumericValues::new("y0", [80.0, 20.0]))
        .unwrap()
        .bind("x1", NumericValues::new("x1", [9.0, 3.0]))
        .unwrap()
        .bind("y1", NumericValues::new("y1", [90.0, 30.0]))
        .unwrap()
        .bind("lo", NumericValues::new("lo", [88.0, 28.0]))
        .unwrap()
        .bind("hi", NumericValues::new("hi", [92.0, 32.0]))
        .unwrap()
        .bind(
            "lbl",
            CategoryValues::new("lbl", ["second", "first"]).unwrap(),
        )
        .unwrap()
        .bind("c0", NumericValues::new("c0", [1.0, 0.0]))
        .unwrap()
        .bind("c1", NumericValues::new("c1", [0.0, 1.0]))
        .unwrap()
        .bind("sz", NumericValues::new("sz", [4.0, 1.0]))
        .unwrap()
        .bind("lw", NumericValues::new("lw", [2.0, 1.0]))
        .unwrap();
    let rec_text = recipe_toml(&rec);
    let reparsed = read_toml(&rec_text).expect("reparse");
    let RecipeFigure::Drawing(rebuilt) = reparsed
        .build_with(&Bindings::new().bind("layer_0_data", &new_tbl).unwrap())
        .expect("rebind authored drawing")
    else {
        panic!("expected drawing");
    };
    let fresh_markers = Element::markers(
        NumericValues::new("u", [9.0, 3.0]),
        NumericValues::new("v", [90.0, 30.0]),
        Element::rect(-1.0, -1.0, 2.0, 2.0).unwrap(),
    )
    .unwrap()
    .marker_source_rows(SourceRows::new([42_usize, 17]).unwrap())
    .unwrap();
    let fresh_layer = Layer::new([
        Element::point(),
        Element::segment_template(),
        Element::ribbon_template(),
        Element::group([fresh_markers]),
    ])
    .name("obs")
    .unwrap()
    .x(NumericValues::new("u", [9.0, 3.0]))
    .unwrap()
    .y(NumericValues::new("v", [90.0, 30.0]))
    .unwrap()
    .source_rows(SourceRows::new([42_usize, 17]).unwrap())
    .unwrap()
    .hue(CategoryValues::new("h", ["g2", "g1"]).unwrap())
    .unwrap()
    .group(CategoryValues::new("grp", ["p", "p"]).unwrap())
    .unwrap()
    .endpoints(
        NumericValues::new("x0", [8.0, 2.0]),
        NumericValues::new("y0", [80.0, 20.0]),
        NumericValues::new("x1", [9.0, 3.0]),
        NumericValues::new("y1", [90.0, 30.0]),
    )
    .unwrap()
    .lower(NumericValues::new("lo", [88.0, 28.0]))
    .unwrap()
    .upper(NumericValues::new("hi", [92.0, 32.0]))
    .unwrap()
    .text(CategoryValues::new("lbl", ["second", "first"]).unwrap())
    .unwrap()
    .point_color(
        ColorChannel::components(
            [
                NumericValues::new("c0", [1.0, 0.0]),
                NumericValues::new("c1", [0.0, 1.0]),
            ],
            bi_scale,
        )
        .unwrap(),
    )
    .unwrap()
    .point_size(
        NumericValues::new("sz", [4.0, 1.0]),
        SizeScale::area(3.0, 9.0).unwrap(),
    )
    .unwrap()
    .line_width(
        NumericValues::new("lw", [2.0, 1.0]),
        WidthScale::linear(1.0, 4.0).unwrap(),
    )
    .unwrap();
    let fresh = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .unwrap()
        .size(640, 420)
        .add(fresh_layer)
        .unwrap();
    let fresh_added = fresh.element_ref(LayerSlot::Added(0)).unwrap();
    let fresh_r42 = fresh
        .element_ref(
            ElementQuery::default()
                .parent(fresh_added)
                .role(ElementRole::Point),
        )
        .unwrap()
        .row_id(42);
    let fresh = fresh
        .edit_elements([fresh_r42], [ElementEdit::point_size(11.0).unwrap()])
        .unwrap();
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap().as_ref(),
        fresh.encode(Format::svg()).unwrap().as_ref()
    );
    // Repeat export keeps the exact same binding name & requirement count.
    let rec2 = rebuilt.get_recipe().expect("repeat export");
    assert_eq!(rec2.bindings().len(), 1);
    assert_eq!(rec2.bindings()[0].name(), "layer_0_data");
    assert_eq!(
        rec2.bindings()[0].requirements().len(),
        rec.bindings()[0].requirements().len()
    );

    // Removing edited row_id 42 rejects rebind cleanly.
    let missing_id_tbl = Bindings::new()
        .bind("u", NumericValues::new("u", [9.0, 3.0]))
        .unwrap()
        .bind("v", NumericValues::new("v", [90.0, 30.0]))
        .unwrap()
        .bind("id", SourceRows::new([99_usize, 17]).unwrap())
        .unwrap()
        .bind("h", CategoryValues::new("h", ["g2", "g1"]).unwrap())
        .unwrap()
        .bind("grp", CategoryValues::new("grp", ["p", "p"]).unwrap())
        .unwrap()
        .bind("x0", NumericValues::new("x0", [8.0, 2.0]))
        .unwrap()
        .bind("y0", NumericValues::new("y0", [80.0, 20.0]))
        .unwrap()
        .bind("x1", NumericValues::new("x1", [9.0, 3.0]))
        .unwrap()
        .bind("y1", NumericValues::new("y1", [90.0, 30.0]))
        .unwrap()
        .bind("lo", NumericValues::new("lo", [88.0, 28.0]))
        .unwrap()
        .bind("hi", NumericValues::new("hi", [92.0, 32.0]))
        .unwrap()
        .bind(
            "lbl",
            CategoryValues::new("lbl", ["second", "first"]).unwrap(),
        )
        .unwrap()
        .bind("c0", NumericValues::new("c0", [1.0, 0.0]))
        .unwrap()
        .bind("c1", NumericValues::new("c1", [0.0, 1.0]))
        .unwrap()
        .bind("sz", NumericValues::new("sz", [4.0, 1.0]))
        .unwrap()
        .bind("lw", NumericValues::new("lw", [2.0, 1.0]))
        .unwrap();
    assert!(reparsed
        .build_with(
            &Bindings::new()
                .bind("layer_0_data", &missing_id_tbl)
                .unwrap()
        )
        .is_err());

    // 2. Arc sweep columns + AngleUnit::Radian rebind cleanly.
    let arc_ref = DataSourceRef::capture();
    let arc_layer = Layer::new([Element::arc()])
        .arc_sweep(
            NumericValues::new("cx", [0.0, 1.0])
                .retain(sel_info(&arc_ref, "cx", 0, 2, 5), 1, None)
                .unwrap(),
            NumericValues::new("cy", [0.0, 1.0])
                .retain(sel_info(&arc_ref, "cy", 1, 2, 5), 1, None)
                .unwrap(),
            NumericValues::new("r", [1.0, 2.0])
                .retain(sel_info(&arc_ref, "r", 2, 2, 5), 1, None)
                .unwrap(),
            NumericValues::new("st", [0.0, 0.5])
                .retain(sel_info(&arc_ref, "st", 3, 2, 5), 1, None)
                .unwrap(),
            NumericValues::new("sw", [1.0, 1.5])
                .retain(sel_info(&arc_ref, "sw", 4, 2, 5), 1, None)
                .unwrap(),
            AngleUnit::Radian,
        )
        .unwrap();
    let arc_plot = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .unwrap()
        .add(arc_layer)
        .unwrap();
    let arc_rec = arc_plot.get_recipe().unwrap();
    assert_eq!(arc_rec.bindings().len(), 1);
    let arc_tbl = Bindings::new()
        .bind("cx", NumericValues::new("cx", [2.0, 3.0]))
        .unwrap()
        .bind("cy", NumericValues::new("cy", [4.0, 5.0]))
        .unwrap()
        .bind("r", NumericValues::new("r", [0.5, 1.5]))
        .unwrap()
        .bind("st", NumericValues::new("st", [0.2, 0.4]))
        .unwrap()
        .bind("sw", NumericValues::new("sw", [1.2, 2.0]))
        .unwrap();
    let RecipeFigure::Drawing(arc_rebuilt) = arc_rec
        .build_with(&Bindings::new().bind("layer_0_data", &arc_tbl).unwrap())
        .unwrap()
    else {
        panic!("expected drawing");
    };
    assert!(!arc_rebuilt.encode(Format::svg()).unwrap().is_empty());

    // 3. Fixed literal author geometry keeps zero recipe bindings.
    let fixed = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .unwrap()
        .add(Layer::new([
            Element::rect(0.0, 0.0, 4.0, 3.0).unwrap(),
            Element::point_at(1.0, 2.0).unwrap(),
            Element::text("note"),
        ]))
        .unwrap();
    let fixed_rec = fixed.get_recipe().unwrap();
    assert!(fixed_rec.bindings().is_empty());
    let RecipeFigure::Drawing(fixed_rebuilt) = fixed_rec.build().unwrap() else {
        panic!("expected drawing");
    };
    assert_eq!(
        fixed_rebuilt.encode(Format::svg()).unwrap().as_ref(),
        fixed.encode(Format::svg()).unwrap().as_ref()
    );

    // 4. Exact temporal Date, Instant (1ns delta), and Duration (non-ns unit) — direct AND table.
    let utc = TimeZone::iana("UTC").unwrap();
    let t0 = Timestamp::from_unix_ns(1_800_000_000_000_000_000)
        .unwrap()
        .with_zone(Some(utc.clone()))
        .unwrap();
    let t1 = Timestamp::from_unix_ns(1_800_000_000_000_000_001)
        .unwrap()
        .with_zone(Some(utc.clone()))
        .unwrap();
    let tv = TimeValues::new("t", [t0, t1]).unwrap();
    let dv = DurationValues::new(
        "d",
        DurationUnit::Millisecond,
        [
            Duration::from_nanos(5_000_000),
            Duration::from_nanos(12_000_000),
        ],
    )
    .unwrap();
    let direct_temp = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .unwrap()
        .size(640, 400)
        .add(Layer::new([Element::point()]).x(tv).unwrap().y(dv).unwrap())
        .unwrap();
    let direct_rec = direct_temp.get_recipe().unwrap();
    let direct_names: Vec<&str> = direct_rec
        .bindings()
        .iter()
        .map(BindingInfo::name)
        .collect();
    assert_eq!(direct_names, vec!["layer_0_x", "layer_0_y"]);
    assert!(direct_rec
        .bindings()
        .iter()
        .all(|b| b.requirements()[0].selector() == &BindingSelector::Whole));
    let t2 = Timestamp::from_unix_ns(1_800_000_000_000_005_000)
        .unwrap()
        .with_zone(Some(utc.clone()))
        .unwrap();
    let t3 = Timestamp::from_unix_ns(1_800_000_000_000_005_001)
        .unwrap()
        .with_zone(Some(utc))
        .unwrap();
    let new_tv = TimeValues::new("t", [t2.clone(), t3.clone()]).unwrap();
    let new_dv = DurationValues::new(
        "d",
        DurationUnit::Millisecond,
        [
            Duration::from_nanos(20_000_000),
            Duration::from_nanos(30_000_000),
        ],
    )
    .unwrap();
    let RecipeFigure::Drawing(rebuilt_dt) = direct_rec
        .build_with(
            &Bindings::new()
                .bind("layer_0_x", &new_tv)
                .unwrap()
                .bind("layer_0_y", &new_dv)
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected drawing");
    };
    let read_dt = rebuilt_dt
        .read_element(
            &rebuilt_dt
                .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
                .unwrap(),
        )
        .unwrap();
    let lichtung_plot::elements::ElementSnapshot::Layer(read_dt_layer) = read_dt else {
        panic!("expected layer snapshot");
    };
    let got_inst = read_dt_layer
        .axis(lichtung_plot::data::DataRole::X)
        .unwrap()
        .get_instant()
        .unwrap()
        .clone();
    assert_eq!(got_inst.get(0).flatten().unwrap().unix_ns(), t2.unix_ns());
    assert_eq!(got_inst.get(1).flatten().unwrap().unix_ns(), t3.unix_ns());
    let got_dur = read_dt_layer
        .axis(lichtung_plot::data::DataRole::Y)
        .unwrap()
        .get_duration()
        .unwrap()
        .clone();
    assert_eq!(got_dur.unit(), DurationUnit::Millisecond);

    // Table-bound Date axis also groups into one binding.
    let dref = DataSourceRef::capture();
    let dates = lichtung_plot::data::AxisValues::Date(
        DateValues::new(
            "day",
            [
                Date::new(2025, 1, 1).unwrap(),
                Date::new(2025, 1, 2).unwrap(),
            ],
        )
        .unwrap(),
    )
    .retain(sel_info(&dref, "day", 0, 2, 2), 1, None)
    .unwrap();
    let yvals = NumericValues::new("y", [1.0, 2.0])
        .retain(sel_info(&dref, "y", 1, 2, 2), 1, None)
        .unwrap();
    let date_plot = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])
        .unwrap()
        .add(
            Layer::new([Element::point()])
                .x(dates)
                .unwrap()
                .y(yvals)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(date_plot.get_recipe().unwrap().bindings().len(), 1);

    // 5. Scientific overlay `split` shares overlay's own binding (never host's), routes new keys,
    //    rejects unknown split keys, and validates `source_view` on rebind.
    let href = DataSourceRef::capture();
    let oref = DataSourceRef::capture();
    let host = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0])
            .retain(sel_info(&href, "x", 0, 2, 3), 1, None)
            .unwrap(),
        NumericValues::new("y", [1.0, 2.0])
            .retain(sel_info(&href, "y", 1, 2, 3), 1, None)
            .unwrap(),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("site", ["A", "B"])
            .unwrap()
            .retain(sel_info(&href, "site", 2, 2, 3), 1, None)
            .unwrap(),
    ))
    .size(800, 400);
    let ov = Plot::scatter(
        NumericValues::new("x", [1.5, 2.5])
            .retain(sel_info(&oref, "x", 0, 2, 4), 1, None)
            .unwrap(),
        NumericValues::new("y", [1.5, 2.5])
            .retain(sel_info(&oref, "y", 1, 2, 4), 1, None)
            .unwrap(),
    )
    .source_rows(
        SourceRows::new([17_usize, 42])
            .unwrap()
            .retain(sel_info(&oref, "row", 2, 2, 4), 1, None)
            .unwrap(),
    );
    let ov_split = CategoryValues::new("site", ["A", "B"])
        .unwrap()
        .retain(sel_info(&oref, "site", 3, 2, 4), 1, None)
        .unwrap();
    let combined = host.overlay_with(ov, Overlay::split(ov_split)).unwrap();
    let comb_rec = combined.get_recipe().unwrap();
    let comb_names: Vec<&str> = comb_rec.bindings().iter().map(BindingInfo::name).collect();
    assert_eq!(comb_names, vec!["data", "layer_0_data"]);
    let host_tbl = Bindings::new()
        .bind("x", NumericValues::new("x", [1.0, 2.0]))
        .unwrap()
        .bind("y", NumericValues::new("y", [1.0, 2.0]))
        .unwrap()
        .bind("site", CategoryValues::new("site", ["A", "B"]).unwrap())
        .unwrap();
    let swapped_ov = Bindings::new()
        .bind("x", NumericValues::new("x", [1.5, 2.5]))
        .unwrap()
        .bind("y", NumericValues::new("y", [1.5, 2.5]))
        .unwrap()
        .bind("row", SourceRows::new([17_usize, 42]).unwrap())
        .unwrap()
        .bind("site", CategoryValues::new("site", ["B", "A"]).unwrap())
        .unwrap();
    let RecipeFigure::Scatter(rebuilt_comb) = comb_rec
        .build_with(
            &Bindings::new()
                .bind("data", &host_tbl)
                .unwrap()
                .bind("layer_0_data", &swapped_ov)
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected scatter");
    };
    let expected_comb = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [1.0, 2.0]),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("site", ["A", "B"]).unwrap(),
    ))
    .size(800, 400)
    .overlay_with(
        Plot::scatter(
            NumericValues::new("x", [1.5, 2.5]),
            NumericValues::new("y", [1.5, 2.5]),
        )
        .source_rows(SourceRows::new([17_usize, 42]).unwrap()),
        Overlay::split(CategoryValues::new("site", ["B", "A"]).unwrap()),
    )
    .unwrap();
    assert_eq!(
        rebuilt_comb.encode(Format::svg()).unwrap().as_ref(),
        expected_comb.encode(Format::svg()).unwrap().as_ref()
    );
    // Unknown new split key `"Z"` must fail validation on rebind.
    let bad_ov = Bindings::new()
        .bind("x", NumericValues::new("x", [1.5, 2.5]))
        .unwrap()
        .bind("y", NumericValues::new("y", [1.5, 2.5]))
        .unwrap()
        .bind("row", SourceRows::new([17_usize, 42]).unwrap())
        .unwrap()
        .bind("site", CategoryValues::new("site", ["Z", "A"]).unwrap())
        .unwrap();
    assert!(comb_rec
        .build_with(
            &Bindings::new()
                .bind("data", &host_tbl)
                .unwrap()
                .bind("layer_0_data", &bad_ov)
                .unwrap(),
        )
        .is_err());

    // Faceted overlay `source_view` re-validates on rebind when source cell disappears.
    let f_src = Plot::scatter(
        NumericValues::new("x", [1.0, 2.0]),
        NumericValues::new("y", [3.0, 4.0]),
    )
    .facet(lichtung_plot::layout::FacetSpec::column(
        CategoryValues::new("grp", ["K1", "K2"]).unwrap(),
    ));
    let f_host = Plot::scatter(
        NumericValues::new("x", [0.0, 3.0]),
        NumericValues::new("y", [0.0, 5.0]),
    )
    .overlay_with(
        f_src,
        Overlay::default().source_view(FacetCell::single("K2")),
    )
    .unwrap();
    let f_rec = f_host.get_recipe().unwrap();
    let bad_sv = Bindings::new()
        .bind("x", NumericValues::new("x", [0.0, 3.0]))
        .unwrap()
        .bind("y", NumericValues::new("y", [0.0, 5.0]))
        .unwrap()
        .bind("layer_0_x", NumericValues::new("x", [1.0, 2.0]))
        .unwrap()
        .bind("layer_0_y", NumericValues::new("y", [3.0, 4.0]))
        .unwrap()
        .bind(
            "layer_0_facet_column",
            CategoryValues::new("grp", ["K1", "K3"]).unwrap(),
        )
        .unwrap();
    assert!(f_rec.build_with(&bad_sv).is_err());

    // 6. Style recipe preserves target's added_layers data; Canvas panel direct Layer rebinds;
    //    read_element reuse preserves isolation; definitions + DAG [sources.*] remap layer roles.
    let style_rec = combined
        .get_recipe_with_scope(PlotRecipeScope::Style)
        .unwrap();
    let styled_target = expected_comb
        .clone()
        .apply_style(&style_rec)
        .expect("apply style");
    assert_eq!(
        styled_target.encode(Format::svg()).unwrap().as_ref(),
        expected_comb.encode(Format::svg()).unwrap().as_ref()
    );

    let cref = DataSourceRef::capture();
    let c_layer = Layer::new([Element::point()])
        .x(NumericValues::new("u", [1.0, 2.0])
            .retain(sel_info(&cref, "u", 0, 2, 2), 1, None)
            .unwrap())
        .unwrap()
        .y(NumericValues::new("v", [3.0, 4.0])
            .retain(sel_info(&cref, "v", 1, 2, 2), 1, None)
            .unwrap())
        .unwrap();
    let canvas = Canvas::grid(1, 1).unwrap().panel(0, 0, c_layer).unwrap();
    let canvas_rec = canvas.get_recipe().unwrap();
    assert_eq!(canvas_rec.bindings().len(), 1);
    let c_bname = canvas_rec.bindings()[0].name().to_owned();
    let c_tbl = Bindings::new()
        .bind("u", NumericValues::new("u", [10.0, 20.0]))
        .unwrap()
        .bind("v", NumericValues::new("v", [30.0, 40.0]))
        .unwrap();
    assert!(canvas_rec
        .build_with(&Bindings::new().bind(&c_bname, &c_tbl).unwrap())
        .is_ok());

    let reused_snap = rebuilt
        .read_element(
            &rebuilt
                .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
                .unwrap(),
        )
        .unwrap();
    let with_reused = rebuilt
        .add_with(reused_snap, Overlay::default().name("obs_copy"))
        .unwrap();
    let reused_rec = with_reused.get_recipe().unwrap();
    assert!(recipe_toml(&reused_rec).contains("from_read_element = true"));

    // Definition reuse + binding_map + binding reference + DAG [composition.sources.*]
    let dag_toml = r#"
recipe_version = "0.4.0"
[bindings.layer_0_data]
[bindings.raw_a]
[bindings.derived_a]
binding = "raw_a"
[definitions.layer_tpl.plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false
[[definitions.layer_tpl.plot.added_layers]]
slot = 0
elements = [{ kind = "point" }]
x = { binding = "layer_0_data", key = "u" }
y = { binding = "layer_0_data", key = "v" }
[canvas]
rows = 1
columns = 1
panels = [{ row = 0, column = 0, use = "layer_tpl", binding_map = { layer_0_data = "derived_a" } }]
"#;
    let dag_rec = read_toml(dag_toml).expect("dag definition recipe");
    assert!(dag_rec
        .build_with(&Bindings::new().bind("raw_a", &c_tbl).unwrap())
        .is_ok());

    let comp_dag_toml = r#"
recipe_version = "0.4.0"
[bindings.raw_a]
[sources.layer_src.plot]
kind = "drawing"
input.blank = {}
drawing_axes = ["x", "y"]
primary_present = false
size = { width = 320, height = 240 }
[[sources.layer_src.plot.added_layers]]
slot = 0
name = "obs"
elements = [{ kind = "point" }]
x = { binding = "raw_a", key = "u" }
y = { binding = "raw_a", key = "v" }
[base.plot]
kind = "drawing"
input.blank = {}
size = { width = 320, height = 240 }
[[placements]]
drawn = { source = "layer_src", selector = { name = "obs" } }
box = [0, 0, 320, 240]
"#;
    let comp_dag_rec = read_toml(comp_dag_toml).expect("composition dag recipe");
    assert!(comp_dag_rec
        .composition_with(&Bindings::new().bind("raw_a", &c_tbl).unwrap())
        .is_ok());

    // Inline non-fixed ColorChannel in element_overrides is rejected.
    let bad_override_toml = r#"
recipe_version = "0.4.0"
[bindings.data]
[plot]
kind = "scatter"
input.xy = { binding = "data", x = "u", y = "v" }
[[plot.element_overrides]]
selector = { layer = "primary", role = "point" }
properties = { point_color = { kind = "numeric", values = { name = "u", values = [1.0, 2.0] } } }
"#;
    assert!(read_toml(bad_override_toml).is_err());

    // Duplicate slot, duplicate sibling name, and misaligned layer columns fail on rebuild.
    let dup_slot_toml = r#"
recipe_version = "0.4.0"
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
    assert!(read_toml(dup_slot_toml).unwrap().build().is_err());

    let misalign_toml = r#"
recipe_version = "0.4.0"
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
    let misalign = read_toml(misalign_toml).unwrap();
    assert!(misalign
        .build_with(
            &Bindings::new()
                .bind("bx", NumericValues::new("x", [1.0, 2.0]))
                .unwrap()
                .bind("by", NumericValues::new("y", [1.0, 2.0, 3.0]))
                .unwrap(),
        )
        .is_err());
}
