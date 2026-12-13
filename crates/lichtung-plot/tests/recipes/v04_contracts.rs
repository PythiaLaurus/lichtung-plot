use lichtung_plot::{
    coordinates::AxisScale,
    data::{Duration, DurationUnit, DurationValues, SourceRows},
    elements::{Element, ElementEdit, ElementQuery, ElementRole, Layer, LayerSlot},
    layout::PanelPath,
    output::Format,
    recipe::{Bindings, Recipe, RecipeFigure},
    scales::SizeScale,
    style::Paint,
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
fn recipe_admission_rejects_reserved_sources_and_foreign_scale_fields() -> lichtung_plot::Result<()>
{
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
    read_toml(&bad_dag.replace("sources.base.", "sources.other."))?;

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

    read_toml(&bad_scale.replace(", linear_width = 1.0", ""))?;
    Ok(())
}

#[test]
fn rebuilt_domain_keeps_the_hole_and_the_grid_has_its_own_boundary() -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::{CoordinateFrame, CoordinateGrid, Coordinates, Domain2D};
    let affine = |domain| Coordinates::affine([[1., 0.], [0., 1.]], [0., 0.], Some(domain));
    let domain = Domain2D::polygon(
        vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]],
        vec![vec![[3., 3.], [7., 3.], [7., 7.], [3., 7.]]],
    )?;
    let triangle = Domain2D::polygon(vec![[1., 1.], [9., 1.], [5., 9.]], vec![])?;
    let color = Color::rgb(20, 120, 40);
    let grid = CoordinateGrid::new(affine(triangle)?)
        .frame(CoordinateFrame::Domain)
        .color(color)
        .width(1.25)?;
    let x = NumericValues::new("x", [1., 2., 8., 9.]);
    let y = NumericValues::new("y", [1., 8., 2., 9.]);
    let plot = Plot::scatter(x.clone(), y.clone())
        .coordinates(affine(domain)?.frame(CoordinateFrame::Domain))
        .coordinate_grid(grid)?;
    let RecipeFigure::Scatter(rebuilt) = read_toml(&recipe_toml(&plot.get_recipe()?))?
        .build_with(&Bindings::new().bind("x", x)?.bind("y", y)?)?
    else {
        panic!("expected scatter")
    };
    let coords = rebuilt.get_coordinates();
    assert_eq!(coords.get_frame(), CoordinateFrame::Domain);
    assert!(coords.domain().unwrap().contains([3., 5.]));
    assert!(!coords.domain().unwrap().contains([5., 5.]));
    assert!(coords.forward([5., 5.]).is_err());
    let [grid] = rebuilt.get_coordinate_grids() else {
        panic!("expected one grid")
    };
    assert!(grid.coordinates.domain().unwrap().contains([5., 5.]));
    assert_eq!((grid.color, grid.width), (Some(color), Some(1.25)));
    let svg = rebuilt.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("fill-rule") == Some("evenodd")
            && n.ancestors().any(|a| a.has_tag_name("clipPath"))
            && n.attribute("d")
                .is_some_and(|d| d.matches('M').count() >= 2)));

    // L-shaped triangulated mesh keeps real 6-vertex boundary loop (not 4-vertex bbox).
    let l_mesh = Coordinates::triangulated(
        vec![0.0, 2.0, 2.0, 1.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0],
        vec![[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5]],
        vec![0.0, 2.0, 2.0, 1.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0],
    )?;
    let l_dom = l_mesh.domain().unwrap();
    assert!(!l_dom.contains([1.75, 1.75]));
    assert!(l_dom.contains([0.5, 1.5]));
    Ok(())
}

#[test]
fn hidden_secondary_axes_still_validate_but_only_visible_axes_own_ticks(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::{
        AxisRef, AxisSide, FloatingAxis, MinorTicks, SecondaryAxis, TickGeneration, UnitTransform,
    };
    use lichtung_plot::formatting::{NumericIdentity, NumericLabels, NumericOperand, NumericRole};
    use lichtung_plot::NumericFormat;
    use std::sync::{Arc, Mutex};
    let line = Plot::line(
        NumericValues::new("x", [-1., 1.]),
        NumericValues::new("y", [0., 10.]),
    )
    .size(640, 420);
    let pole =
        SecondaryAxis::converted(AxisSide::Top, UnitTransform::reciprocal(1.)?)?.visible(false);
    let err = line
        .clone()
        .secondary_axis(pole)?
        .encode(Format::svg())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("singularity at 0 inside displayed domain"),
        "{err}"
    );

    // Involutive, so inverse consistency cannot mask the monotonicity error.
    let flip_middle = |x: f64| Ok(if x.abs() < 0.5 { -x } else { x });
    let transform = UnitTransform::function(flip_middle, flip_middle);
    let err = line
        .clone()
        .secondary_axis(SecondaryAxis::converted(AxisSide::Top, transform)?)?
        .encode(Format::svg())
        .unwrap_err()
        .to_string();
    assert!(err.contains("not strictly monotonic"), "{err}");

    let right = SecondaryAxis::independent(AxisSide::Right)
        .limits(0., 20.)?
        .label("VisibleRight");
    let hidden = SecondaryAxis::independent(AxisSide::Right)
        .limits(0., 10.)?
        .visible(false);
    assert_eq!(
        line.clone()
            .secondary_axis(hidden)?
            .secondary_axis(right.clone())?
            .encode(Format::svg())?,
        line.clone().secondary_axis(right)?.encode(Format::svg())?
    );

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = seen.clone();
    let spy = NumericFormat::default().set_function(move |ctx| {
        let mut labels = Vec::new();
        for v in ctx.values() {
            let NumericIdentity::Tick { axis, .. } = v.identity() else {
                panic!("expected axis tick")
            };
            let power = matches!(v.operand(), NumericOperand::PowerOfTen { .. });
            seen_cb.lock().unwrap().push((ctx.role(), axis, power));
            labels.push(labels.len().to_string());
        }
        Ok(NumericLabels::new(labels))
    });
    let sec_log = SecondaryAxis::independent(AxisSide::Right)
        .limits(1.0, 1000.0)?
        .scale(AxisScale::Log10)?
        .format(Some(spy.clone()))
        .minor_ticks(
            MinorTicks::log_subdivisions()
                .show_labels(true)
                .format(Some(spy.clone())),
        );
    let flt = FloatingAxis::at(AxisRef::Y, 5.0)?
        .name("mid")
        .generation(TickGeneration::exact_count(
            3,
            lichtung_plot::coordinates::TickSpace::Data,
        ))
        .format(Some(spy.clone()))
        .minor_ticks(
            MinorTicks::subdivisions(2)?
                .show_labels(true)
                .format(Some(spy)),
        );
    line.secondary_axis(sec_log)?.floating_axis(flt)?.render()?;
    let seen = seen.lock().unwrap();
    let right = AxisRef::secondary(AxisSide::Right, 0);
    let mid = AxisRef::floating("mid");
    assert!(seen.contains(&(NumericRole::SecondaryAxis, right.clone(), true)));
    assert!(seen
        .iter()
        .any(|(role, id, _)| *role == NumericRole::SecondaryMinorAxis && id == &right));
    assert!(seen
        .iter()
        .any(|(role, id, _)| *role == NumericRole::FloatingAxis && id == &mid));
    assert!(seen
        .iter()
        .any(|(role, id, _)| *role == NumericRole::FloatingMinorAxis && id == &mid));
    Ok(())
}

#[test]
fn overlay_axis_options_follow_the_selected_side_and_facet() -> lichtung_plot::Result<()> {
    use lichtung_plot::coordinates::{
        AxisOptions, AxisRef, AxisSide, AxisTick, AxisValue, SecondaryAxis,
    };
    use lichtung_plot::data::{Date, DateValues};
    use lichtung_plot::elements::{Overlay, ViewTarget};
    use lichtung_plot::layout::FacetSpec;
    use lichtung_plot::CategoryValues;

    let d0 = Date::new(2025, 1, 1)?;
    let d1 = Date::new(2025, 1, 10)?;
    let dates = DateValues::new("day", [d0, d1, Date::new(2025, 1, 20)?])?;
    let temps = NumericValues::new("temp", [20., 23., 21.]);
    let rainfall = NumericValues::new("rain", [0., 12., 5.]);
    let temp = Plot::line(dates.clone(), temps.clone()).y_limits(15., 25.);
    let rain = Plot::line(dates.clone(), rainfall.clone())
        .y_limits(0.0, 20.0)
        .y_reversed(true)
        .y_label("Rain (mm)")
        .y_ticks(vec![AxisTick::new(0.0, "DRY"), AxisTick::new(20.0, "WET")]);
    let combined = temp.overlay_with(rain, Overlay::default().y_axis(AxisSide::Right))?;
    let axis = AxisRef::secondary(AxisSide::Right, 0);
    let right = combined.get_secondary_axis(&axis).unwrap();
    let options = right.get_options();
    assert_eq!(options.window, Some((0., 20.)));
    assert!(options.reversed);
    assert_eq!(options.label.as_ref().unwrap().as_str(), "Rain (mm)");
    let two = combined
        .clone()
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right))?;
    let extra = Plot::line(dates.clone(), temps.clone());
    let err = two
        .clone()
        .overlay_with(extra.clone(), Overlay::default().y_axis(AxisSide::Right))
        .err()
        .expect("ambiguous side")
        .to_string();
    assert!(err.contains("ambiguous bare axis side Right"), "{err}");
    two.overlay_with(
        extra,
        Overlay::default().y_axis(AxisRef::secondary(AxisSide::Right, 1)),
    )?;

    let sites = CategoryValues::new("site", ["A", "A", "B", "B"])?;
    let x = NumericValues::new("x", [10., 20., 10., 20.]);
    let faceted = Plot::scatter(x.clone(), x.clone()).facet(
        FacetSpec::wrap(sites.clone(), 2)?.scales(lichtung_plot::layout::FacetScales::FreeY),
    );
    let local = faceted
        .clone()
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right).limits(0., 10.)?)?
        .axis_in(
            ViewTarget::facet("B"),
            axis.clone(),
            AxisOptions::new().limits(0., 50.)?,
        )?;
    for (site, limit) in [("A", 10.), ("B", 50.)] {
        let right = local
            .get_secondary_axis_in(&PanelPath::root().facet(site), &axis)
            .unwrap();
        assert_eq!(right.get_options().window, Some((0., limit)));
    }

    let probabilities = Plot::scatter(x, NumericValues::new("p", [0.1, 0.2, 0.8, 0.9]));
    let free = faceted
        .secondary_axis(SecondaryAxis::independent(AxisSide::Right).scale(AxisScale::logit())?)?
        .overlay_with(probabilities, Overlay::split(sites).y_axis(axis))?;
    let svg = free.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains(">0.1<") && text.contains(">0.8<") && !text.contains(">0.5<"));

    // Apply the date window to the shared axis, retaining the inherited right ticks.
    let window = |options| {
        combined
            .clone()
            .axis_in(ViewTarget::each(), AxisRef::X, options)
    };
    let err = window(AxisOptions::new().limits(0., 10.)?)
        .err()
        .expect("numeric Date window")
        .to_string();
    assert!(
        err.contains("axis_in on temporal") && err.contains("cannot set numeric window"),
        "{err}"
    );
    let tp_ok = window(
        AxisOptions::new()
            .axis_limits(AxisValue::Date(d0), AxisValue::Date(d1))?
            .axis_ticks(vec![
                AxisTick::new(AxisValue::Date(d0), "JAN1"),
                AxisTick::new(AxisValue::Date(d1), "JAN10"),
            ])?,
    )?;
    let t_toml = recipe_toml(&tp_ok.get_recipe()?);
    let t_b = Bindings::new()
        .bind("x", &dates)?
        .bind("y", temps)?
        .bind("layer_0_x", &dates)?
        .bind("layer_0_y", rainfall)?;
    let tp_rebuilt = read_toml(&t_toml)?.build_with(&t_b)?;
    let svg = tp_rebuilt.encode(Format::svg().preserve_text(true))?;
    let text = std::str::from_utf8(&svg).unwrap();
    for label in [">JAN1<", ">JAN10<", ">WET<", ">DRY<"] {
        assert!(text.contains(label), "{label}");
    }
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "compare authored image, paint and path coordinates against the original operands"
)]
fn authored_geometry_keeps_its_frame_and_path_operands() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::Transform2D,
        elements::{AngleUnit, ArcEnd, Path2D, PixelData},
        style::{ArrowEnds, ArrowHead, ArrowStyle, ColorStop, LinePattern, PaintSpace, Stroke},
        CategoryValues,
    };
    // Inspect the embedded pixels: different PNGs alone would also allow the axes to be swapped.
    let pixels: Vec<_> = [1, 2, 3, 4]
        .into_iter()
        .flat_map(|r| [r, 0, 0, 255])
        .collect();
    let image = PixelData::rgba8(2, 2, pixels)?.extent(0., 2., 0., 2.)?;
    let plot = Plot::scatter(
        NumericValues::new("x", [0., 2.]),
        NumericValues::new("y", [0., 2.]),
    )
    .x_limits(0., 2.)
    .y_limits(0., 2.)
    .add(Element::image(image))?;
    for (view, expected) in [
        (plot.clone().x_reversed(true), [2, 1, 4, 3]),
        (plot.y_reversed(true), [3, 4, 1, 2]),
    ] {
        let svg = view.encode(Format::svg())?;
        let uri = std::str::from_utf8(&svg)
            .unwrap()
            .split_once("data:image/png;base64,")
            .unwrap()
            .1;
        let png = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            uri.split('"').next().unwrap(),
        )
        .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut bytes = [0; 16];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((info.width, info.height), (2, 2));
        assert_eq!([bytes[0], bytes[4], bytes[8], bytes[12]], expected);
    }

    // The user-space gradient must move with the frozen path.
    let gradient = Paint::linear(
        (0., 0.),
        (40., 0.),
        vec![
            ColorStop::new(0., Color::rgb(255, 0, 0))?,
            ColorStop::new(1., Color::rgb(0, 0, 255))?,
        ],
    )?
    .space(PaintSpace::Coordinates(Box::new(Transform2D::local())))?;
    let source = Plot::drawing().size(120, 80).add(
        Element::rect(0., 0., 40., 20.)?
            .fill(gradient)
            .name("box")?,
    )?;
    let drawn = source
        .render()?
        .drawn_element(&source.element_ref(ElementQuery::default().name("box"))?)?;
    let svg = Plot::drawing()
        .size(200, 120)
        .add(Element::frozen(drawn).at((50., 30.), Transform2D::local())?)?
        .encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc.descendants().any(|n| n.has_tag_name("linearGradient")
        && n.attribute("x1") == Some("50")
        && n.attribute("x2") == Some("90")));

    // Overlay row zero is the last original category on the host.
    let bar_host = Plot::boxplot(
        CategoryValues::new("cat", ["Alpha", "Alpha", "Beta", "Beta", "Gamma", "Gamma"])?,
        NumericValues::new("val", [8.0, 12.0, 18.0, 22.0, 28.0, 32.0]),
    );
    let cat_overlay = Layer::new([Element::point()])
        .x(CategoryValues::new("cat", ["Gamma", "Alpha"])?)?
        .y(NumericValues::new("val", [30.0, 10.0]))?
        .text(CategoryValues::new("lbl", ["LAST_CAT", "FIRST_CAT"])?)?;
    let svg = bar_host
        .add(cat_overlay)?
        .encode(Format::svg().preserve_text(true))?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let x = |label| {
        doc.descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(label))
            .unwrap()
            .attribute("x")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(x("LAST_CAT") > x("FIRST_CAT"));

    let cubic = Path2D::new()
        .move_to(0.0, 0.0)?
        .cubic_to(100.0, 0.0, 100.0, 0.0, 100.0, 100.0)?;
    let dashed_tile_el = Element::rect(2.0, 2.0, 12.0, 12.0)?.stroke(
        Stroke::new(Color::rgb(10, 20, 30), 2.0)?
            .pattern(LinePattern::MediumDash.gap_paint(Paint::Solid(Color::rgb(255, 200, 0)))),
    );
    let tile_paint = Paint::tile_element(dashed_tile_el, (16.0, 16.0))?;

    let arrow = ArrowStyle::new(ArrowHead::Filled, ArrowEnds::End, 10., 6.)?;
    let tile_plot = Plot::drawing()
        .x_limits(0., 100.)
        .y_limits(0., 100.)
        .add(
            Element::path(cubic)
                .transform(Transform2D::local())
                .arrow(arrow),
        )?
        .add(Element::rect(0., 0., 40., 40.)?.fill(tile_paint))?;
    // Adding this sweep to its start loses precision before a reader can recover it.
    let arc = Path2D::arc(
        (0., 0.),
        116.,
        2_f64.powi(41),
        ArcEnd::sweep(-90.0002),
        AngleUnit::Degree,
    )?;
    let tile_plot = tile_plot.add_named(Element::path(arc.clone()), "arc")?;
    let tile_toml = recipe_toml(&tile_plot.get_recipe()?);
    let RecipeFigure::Drawing(rebuilt) = read_toml(&tile_toml)?.build()? else {
        panic!("expected drawing")
    };
    let layer = rebuilt.element_ref("arc")?;
    let leaf = rebuilt.element_ref(ElementQuery::children(&layer))?;
    let snapshot = rebuilt.read_element(&leaf)?;
    assert_eq!(snapshot.get_element().unwrap().get_path(), Some(&arc));
    let svg = rebuilt.encode(Format::svg())?;
    let tile_svg = std::str::from_utf8(&svg).unwrap();
    assert!(
        tile_svg.contains("stroke-dasharray=") && tile_svg.contains("#FFC800"),
        "expected dashed tile stroke and gap_paint inside SVG pattern"
    );
    assert!(
        tile_svg.contains("97 90") && tile_svg.contains("103 90"),
        "expected cubic Bézier arrowhead aligned to vertical tangent (97,90)/(103,90)"
    );
    Ok(())
}

#[test]
fn component_table_keeps_the_sampling_rule_and_the_full_guide() -> lichtung_plot::Result<()> {
    use lichtung_plot::scales::{
        ColorChannel, ColorDomain, ColorLut, ColorSpace, ComponentColorScale, TableSampling,
        TableShape,
    };
    // Rounding the two intermediate rows gives 2 instead of round((0+2+2+1)/4).
    let corners = [0, 2, 2, 1].map(|r| Color::rgb(r, 0, 0));
    let table = ComponentColorScale::table(ColorLut::new(2, 2, corners.to_vec())?)?;
    let err = table
        .train_domains(&[&[Some(1.), None], &[None, Some(2.)]])
        .unwrap_err()
        .to_string();
    assert!(err.contains("no jointly valid observations"), "{err}");
    let domain = Some(ColorDomain::exact(0., 1.)?);
    let bilinear = table
        .clone()
        .sampling(TableSampling::Bilinear)?
        .space(ColorSpace::Srgb)?
        .table_domains([domain.clone(), domain])?;
    assert_eq!(bilinear.at(&[Some(0.5), Some(0.5)], None)?.red(), 1);

    let values = |name| NumericValues::new(name, [0., 1.]);
    let plot = |scale| -> lichtung_plot::Result<_> {
        Ok(Plot::scatter(values("x"), values("y"))
            .point_color(ColorChannel::components([values("u"), values("v")], scale)?))
    };
    let circle = table
        .space(ColorSpace::DisplayP3)?
        .shape(TableShape::Circle)?
        .labels([Some(String::new()), None])?;
    let txt = recipe_toml(&plot(circle)?.get_recipe()?);
    let bindings = Bindings::new()
        .bind("x", values("x"))?
        .bind("y", values("y"))?
        .bind("point_color_0", values("u"))?
        .bind("point_color_1", values("v"))?;
    let RecipeFigure::Scatter(rebuilt) = read_toml(&txt)?.build_with(&bindings)? else {
        panic!("expected scatter")
    };
    let point = rebuilt.element_ref(
        ElementQuery::children(&rebuilt.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let Some(ColorChannel::Components { scale, .. }) =
        rebuilt.element_properties(&point)?.point_color()?
    else {
        panic!("lost component channel")
    };
    assert_eq!(scale.get_space(), Some(ColorSpace::DisplayP3));
    assert_eq!(scale.get_labels(), &[Some(String::new()), None]);
    let svg = rebuilt.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    assert!(doc
        .descendants()
        .any(|n| n.attribute("d").is_some_and(|d| d.contains(" A "))
            && n.ancestors().any(|a| a.has_tag_name("clipPath"))));
    let bad_txt = txt.replace("kind = \"table\"", "kind = \"table\"\nmode = \"srgb_add\"");
    assert_ne!(bad_txt, txt, "expected kind = \"table\" in captured recipe");
    let bad_err = read_toml(&bad_txt)
        .expect_err("table ComponentColorScale must reject combine-only key `mode`")
        .to_string();
    assert!(
        bad_err.contains("unknown declaration field \"mode\""),
        "expected disallowed table scale field `mode` error, got: {bad_err}"
    );

    // Check every cell color, excluding unrelated paths and text outlines.
    let entries: Vec<_> = (0..26_u8)
        .flat_map(|j| (0..26_u8).map(move |i| Color::rgb(i * 9, j * 9, 120)))
        .collect();
    let cells = ComponentColorScale::table(ColorLut::new(26, 26, entries)?)?
        .sampling(TableSampling::Cells)?;
    let svg = plot(cells)?.encode(Format::svg())?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
    let fills: std::collections::HashSet<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("polygon") || n.has_tag_name("path"))
        .filter_map(|n| n.attribute("fill"))
        .collect();
    for j in 0..26 {
        for i in 0..26 {
            let color = format!("#{:02X}{:02X}78", i * 9, j * 9);
            assert!(
                fills.contains(color.as_str()),
                "missing guide cell {i},{j}: {color}"
            );
        }
    }
    Ok(())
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
    reason = "follow point edits through replacement, clearing and a shared domain with a different row owner"
)]
fn point_edits_distinguish_native_channels_from_row_overrides() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::ElementEditField,
        scales::{AlphaEncoding, AlphaValues, ColorChannel, ScaleChannel, ScaleRef, ScaleShare},
    };
    let host = Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [1., 2., 3.]),
    )
    .source_rows(SourceRows::new([10, 42, 99])?);
    let point = host.element_ref(
        ElementQuery::children(&host.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let observations = AlphaEncoding::observations(AlphaValues::new("a", [0.1, 0.5, 0.9])?);
    let mapped = host.clone().edit_elements(
        [point.clone()],
        [ElementEdit::point_alpha(Some(observations.clone()))],
    )?;
    assert_eq!(mapped.get_point_alpha(), &observations);
    assert_eq!(
        mapped.element_properties(&point)?.point_alpha()?,
        Some(observations.clone())
    );
    assert!(!recipe_toml(&mapped.get_recipe()?).contains("element_overrides"));

    let fixed = ElementEdit::point_alpha(Some(AlphaEncoding::fixed(0.7)?));
    let clear = ElementEdit::clear(ElementEditField::PointAlpha);
    let replaced = mapped
        .clone()
        .edit_elements([point.clone()], [fixed.clone()])?;
    assert_eq!(replaced.get_point_alpha().get_fixed(), Some(0.7));
    let cleared = replaced.edit_elements([point.clone()], [clear.clone()])?;
    assert!(cleared.get_point_alpha().is_theme());
    assert_eq!(cleared.element_properties(&point)?.point_alpha()?, None);

    // Clearing a member must instead reveal the newest native binding.
    let row = point.row_id(42);
    let updated = AlphaEncoding::observations(AlphaValues::new("new", [0.2, 0.4, 0.8])?);
    let local = mapped
        .clone()
        .edit_elements([row.clone()], [fixed])?
        .point_alpha(updated)?;
    let after = local.clone().edit_elements([row], [clear])?;
    for (plot, expected) in [
        (mapped, ["0.1", "0.5", "0.9"]),
        (local, ["0.2", "0.7", "0.8"]),
        (after, ["0.2", "0.4", "0.8"]),
    ] {
        let svg = plot.encode(Format::svg())?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        let alpha = doc
            .descendants()
            .filter_map(|node| node.attribute("fill-opacity"))
            .collect::<Vec<_>>();
        assert_eq!(alpha, expected);
    }

    let styled = host
        .clone()
        .edit_elements([point.clone()], [ElementEdit::point_size(6.5)?])?;
    let style = styled.get_recipe()?.style()?;
    let direct = styled.get_recipe_with_scope(lichtung_plot::recipe::PlotRecipeScope::Style)?;
    assert_eq!(recipe_toml(&direct), recipe_toml(&style));
    assert_eq!(
        host.clone()
            .apply_style(&style)?
            .element_properties(&point)?
            .point_size()?,
        Some(6.5)
    );
    let sized = host
        .clone()
        .point_size(NumericValues::new("s", [1., 2., 3.]), SizeScale::default());
    let err = sized
        .apply_style(&style)
        .err()
        .expect("mapped size protected")
        .to_string();
    assert!(
        err.contains("fixed point_size style would replace a mapped point_size domain"),
        "{err}"
    );

    // A different owner in the same panel has its own row count but shares the color domain.
    let color = |values: Vec<f64>| ColorChannel::numeric(NumericValues::new("c", values));
    let overlay = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
    .point_color(color(vec![10., 20.]));
    let scale = |slot| ScaleRef::at(PanelPath::root(), slot, ScaleChannel::PointColor);
    let primary = scale(LayerSlot::Primary);
    let added = scale(LayerSlot::Added(0));
    let grouped = host
        .point_color(color(vec![0., 5., 10.]))
        .overlay(overlay)?
        .scale_group_with(ScaleShare::Domain, [primary.clone(), added.clone()])?;
    let child = grouped.element_ref(
        ElementQuery::children(&grouped.element_ref(LayerSlot::Added(0))?).role(ElementRole::Point),
    )?;
    let err = grouped
        .clone()
        .edit_elements(
            [child.clone()],
            [ElementEdit::point_alpha(Some(observations))],
        )
        .err()
        .expect("wrong owner length")
        .to_string();
    assert!(
        err.contains("has length 3, expected all 2 original input slots"),
        "{err}"
    );
    let alpha = AlphaEncoding::observations(AlphaValues::new("layer", [0.2, 0.8])?);
    let grouped = grouped.edit_elements(
        [child.clone()],
        [ElementEdit::point_alpha(Some(alpha.clone()))],
    )?;
    assert_eq!(
        grouped.element_properties(&child)?.point_alpha()?,
        Some(alpha)
    );
    assert!(grouped.get_point_alpha().is_theme());
    let err = grouped
        .clone()
        .edit_elements(
            [point.clone()],
            [ElementEdit::clear(ElementEditField::PointColor)],
        )
        .err()
        .expect("dangling scale")
        .to_string();
    assert!(
        err.contains("no active PointColor scale on Primary"),
        "{err}"
    );
    assert_eq!(grouped.get_scale(&added), Some((0., 20.)));
    let edited = grouped.edit_elements(
        [point],
        [ElementEdit::point_color(color(vec![0., 15., 50.]))],
    )?;
    assert_eq!(edited.get_scale(&primary), Some((0., 50.)));
    assert_eq!(edited.get_scale(&added), Some((0., 50.)));
    Ok(())
}

#[test]
fn overlay_component_keys_survive_a_slot_hole() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{BindingSelector, DataSourceInfo, DataSourceRef, RawKey},
        scales::{ColorChannel, ColorLut, ComponentColorScale, ScaleChannel, ScaleRef},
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
    .point_color(ColorChannel::components(
        [
            sel_num("u", 2, [0.0, 50.0, 100.0], &batch2),
            sel_num("v", 3, [100.0, 50.0, 0.0], &batch2),
        ],
        scale,
    )?)
    .point_size(
        sel_num("w", 4, [2.0, 4.0, 6.0], &batch2),
        SizeScale::default(),
    );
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
    let table = |component, values: [f64; 2]| -> lichtung_plot::Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", [1., 2.]))?
            .bind("y", NumericValues::new("y", [3., 4.]))?
            .bind(component, NumericValues::new(component, values))?
            .bind("v", NumericValues::new("v", [7., 8.]))?
            .bind("w", NumericValues::new("w", [2., 3.]))
    };
    let RecipeFigure::Scatter(rebuilt) = read_toml(&recipe_toml(&recipe))?.build_with(
        &Bindings::new()
            .bind("data", &table("u", [5., 6.])?)?
            .bind("overlay_obs", &table("replacement", [50., 60.])?)?,
    )?
    else {
        panic!("expected scatter")
    };
    let domain = |slot| {
        rebuilt.get_scale(
            &ScaleRef::at(PanelPath::root(), slot, ScaleChannel::PointColor).component(0),
        )
    };
    assert_eq!(domain(LayerSlot::Primary), Some((5., 6.)));
    assert_eq!(domain(LayerSlot::Added(1)), Some((50., 60.)));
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
        layout::FacetSpec,
        recipe::{BindingInfo, PlotRecipeScope},
        CategoryValues,
    };
    let sel_info = |sref: &DataSourceRef, key: &str, col_idx: usize, cols: usize| {
        DataSourceInfo::selected(
            sref.clone(),
            BindingSelector::Key(RawKey::from(key)),
            Some(vec![RawKey::from(key)]),
            vec![col_idx],
            vec![2, cols],
            vec![2],
        )
        .with_selected_names(vec![key.to_owned()])
        .expect("selected names")
    };

    // Both the layer and a nested marker collection select the same table.
    let source = DataSourceRef::capture();
    let selected = |key, index| sel_info(&source, key, index, 3);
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
    let roles = |b: &BindingInfo| {
        b.requirements()
            .iter()
            .map(|r| (r.role().to_owned(), r.selector().clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let selectors = roles(input);
    for owner in [
        "plot.added_layers[0]",
        "plot.added_layers[0].elements[1].children[0]",
    ] {
        for (field, key) in [("x", "u"), ("y", "v"), ("source_rows", "id")] {
            assert_eq!(
                selectors[&format!("{owner}.{field}")],
                BindingSelector::Key(key.into())
            );
        }
    }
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
    assert_eq!(roles(&captured.bindings()[0]), selectors);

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
    let bind_axes = |y| -> lichtung_plot::Result<_> {
        direct.build_with(
            &Bindings::new()
                .bind("layer_0_x", instants(epoch + 5000)?)?
                .bind("layer_0_y", y)?,
        )
    };
    let RecipeFigure::Drawing(rebuilt) = bind_axes(durations(20)?)? else {
        panic!("expected drawing")
    };
    let snapshot = rebuilt.read_element(&rebuilt.element_ref(LayerSlot::Added(0))?)?;
    let time = snapshot.axis(DataRole::X)?;
    let bound = time.get_instant().unwrap();
    assert_eq!(
        [0, 1].map(|i| bound.get(i).flatten().unwrap().unix_ns()),
        [epoch + 5000, epoch + 5001]
    );
    let y = snapshot.axis(DataRole::Y)?;
    let d = y.get_duration().unwrap();
    assert_eq!(d.unit(), DurationUnit::Millisecond);
    assert_eq!(d.get(0).flatten().unwrap().nanoseconds(), 20_000_000);
    let bad = DurationValues::from_units(
        "d",
        [Some(20), Some(21), Some(22)],
        DurationUnit::Millisecond,
    )?;
    let err = bind_axes(bad)
        .err()
        .expect("unaligned layer columns")
        .to_string();
    assert!(
        err.contains(r#"layer column "y" has length 3, expected 2 to match "x""#),
        "{err}"
    );

    // Rebind the overlay split, not the identically named host facet.
    let href = DataSourceRef::capture();
    let oref = DataSourceRef::capture();
    let sites = CategoryValues::new("site", ["A", "B"])?;
    let rows = SourceRows::new([17, 42])?;
    let xy = |source: &DataSourceRef, cols, values: [f64; 2]| -> lichtung_plot::Result<_> {
        let column = |name: &str, index| {
            NumericValues::new(name, values).retain(sel_info(source, name, index, cols), 1, None)
        };
        Ok(Plot::scatter(column("x", 0)?, column("y", 1)?))
    };
    let facet = sites
        .clone()
        .retain(sel_info(&href, "site", 2, 3), 1, None)?;
    let host = xy(&href, 3, [1., 2.])?
        .facet(FacetSpec::column(facet))
        .size(800, 400);
    let ov = xy(&oref, 4, [1.5, 2.5])?.source_rows(rows.clone().retain(
        sel_info(&oref, "row", 2, 4),
        1,
        None,
    )?);
    let split = sites
        .clone()
        .retain(sel_info(&oref, "site", 3, 4), 1, None)?;
    let combined = host
        .clone()
        .overlay_with(ov.clone(), Overlay::split(split))?;
    let comb_rec = read_toml(&recipe_toml(&combined.get_recipe()?))?;
    let comb_names: Vec<&str> = comb_rec.bindings().iter().map(BindingInfo::name).collect();
    assert_eq!(comb_names, vec!["data", "layer_0_data"]);
    let table = |values: [f64; 2], sites| -> lichtung_plot::Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", values))?
            .bind("y", NumericValues::new("y", values))?
            .bind("site", CategoryValues::new("site", sites)?)
    };
    let host_tbl = table([1., 2.], ["A", "B"])?;
    let bind_sites = |sites| -> lichtung_plot::Result<_> {
        let overlay = table([1.5, 2.5], sites)?.bind("row", rows.clone())?;
        let bindings = Bindings::new()
            .bind("data", &host_tbl)?
            .bind("layer_0_data", &overlay)?;
        comb_rec.build_with(&bindings)
    };
    let RecipeFigure::Scatter(rebound) = bind_sites(["B", "A"])? else {
        panic!("expected scatter")
    };
    let style = combined.get_recipe_with_scope(PlotRecipeScope::Style)?;
    for plot in [rebound.clone(), rebound.apply_style(&style)?] {
        let pick = plot.render_for_picking()?;
        let points: Vec<_> = pick
            .elements()
            .iter()
            .filter(|e| {
                e.layer_slot() == Some(LayerSlot::Added(0)) && e.role() == ElementRole::Point
            })
            .collect();
        assert_eq!(points.len(), 2);
        for (site, row) in [("A", 42), ("B", 17)] {
            let path = PanelPath::root().facet(site);
            let point = points.iter().find(|e| e.panel() == &path).unwrap();
            assert_eq!(point.source_rows().unwrap().as_slice(), &[row]);
        }
    }
    let err = bind_sites(["Z", "A"])
        .err()
        .expect("unknown split key")
        .to_string();
    assert!(
        err.contains("unknown original facet key") && err.contains('Z'),
        "{err}"
    );

    // Reverse the owners: the faceted plot is now a source restricted to B.
    let source = ov
        .overlay_with(host, Overlay::default().source_view("B"))?
        .get_recipe()?;
    let primary = table([1.5, 2.5], ["A", "B"])?.bind("row", rows)?;
    let bind_source = |sites| -> lichtung_plot::Result<_> {
        let source_table = table([1., 2.], sites)?;
        let bindings = Bindings::new()
            .bind("data", &primary)?
            .bind("layer_0_data", &source_table)?;
        source.build_with(&bindings)
    };
    bind_source(["B", "A"])?;
    let err = bind_source(["Z", "A"])
        .err()
        .expect("missing source facet")
        .to_string();
    assert!(
        err.contains("source_view")
            && err.contains("unknown original facet key")
            && err.contains(r#""B""#),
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

    let fixed = bad_override_toml.replace(
        r#"{ kind = "numeric", values = { name = "u", values = [1.0, 2.0] } }"#,
        r##""#123456""##,
    );
    read_toml(&fixed)?;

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
    read_toml(&dup_slot_toml.replacen("slot = 0", "slot = 1", 1))?.build()?;

    Ok(())
}

#[test]
fn pixel_rebind_keeps_domains_and_grid_shape() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ImageOrigin, PixelData},
        scales::{ColorDomain, ColorLut, ComponentColorScale, ContinuousColorScale, Normalization},
    };
    let drawing = Plot::drawing()
        .size(64, 64)
        .x_limits(0., 4.)
        .y_limits(1., 5.);
    let scalar =
        |flat: [Option<f64>; 4], scale: Option<ContinuousColorScale>| -> lichtung_plot::Result<_> {
            let mut data = PixelData::scalar(2, 2, flat)?
                .extent(0., 4., 1., 5.)?
                .origin(ImageOrigin::Lower)
                .missing_color(Color::rgb(90, 80, 70))?;
            if let Some(scale) = scale {
                data = data.color_scale(scale)?;
            }
            drawing.clone().add(Element::image(data))
        };
    let raw = [Some(0.), None, Some(2.), Some(3.)];
    let replacement = [Some(30.), Some(20.), None, Some(10.)];
    // Column-major bindings must restore both the mask and row-major order.
    let columns = vec![
        NumericValues::nullable("c0", [Some(30.), None]),
        NumericValues::new("c1", [20., 10.]),
    ];
    let scale = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 40.)?))?
        .normalization(Normalization::power(0.5)?)?;
    let explicit = scalar(raw, Some(scale.clone()))?;
    let automatic = scalar(replacement, None)?;
    let auto_png = automatic.encode(Format::png())?;
    let fixed_png = scalar(replacement, Some(scale))?.encode(Format::png())?;
    assert_ne!(fixed_png, auto_png);
    let auto = scalar(raw, None)?;
    for (source, expected) in [(&explicit, fixed_png), (&auto, auto_png.clone())] {
        let recipe = read_toml(&recipe_toml(&source.get_recipe()?))?;
        let [input] = recipe.bindings() else {
            panic!("expected one pixel grid")
        };
        let image = recipe.build_with(&Bindings::new().bind(input.name(), &columns)?)?;
        assert_eq!(image.encode(Format::png())?, expected);
    }
    let recipe = explicit.get_recipe()?;
    let styled = automatic.apply_style(&recipe.style()?)?;
    assert_eq!(styled.encode(Format::png())?, auto_png);
    let invalid = vec![
        NumericValues::new("a", [0., 1.]),
        NumericValues::new("b", [f64::NAN, 2.]),
    ];
    let err = recipe
        .build_with(&Bindings::new().bind(recipe.bindings()[0].name(), &invalid)?)
        .err()
        .expect("present NaN")
        .to_string();
    assert!(
        err.contains("scalar pixel grid value at row 0, col 1 must be finite")
            && err.contains("NaN"),
        "{err}"
    );
    let callback = ContinuousColorScale::sequential(None, None)?
        .normalization(Normalization::function(Ok, Ok))?;
    let err = scalar(raw, Some(callback))?
        .get_recipe()
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("non-portable custom normalization callback on pixel_image"),
        "{err}"
    );

    // Equal lengths do not make a row and a column aligned component grids.
    let colors = [(0, 0), (255, 0), (0, 255), (255, 255)].map(|(r, g)| Color::rgb(r, g, 0));
    let scale = ComponentColorScale::table(ColorLut::new(2, 2, colors.to_vec())?)?;
    let u = (2, 1, vec![Some(0.), Some(1.)]);
    let v = (2, 1, vec![Some(1.), Some(0.)]);
    let image = PixelData::components(vec![u, v], scale)?.extent(0., 4., 1., 5.)?;
    let plot = drawing.add(Element::image(image))?;
    let recipe = plot.get_recipe()?;
    let [first, second] = recipe.bindings() else {
        panic!("expected two component grids")
    };
    let column = vec![NumericValues::new("u", [0., 1.])];
    let bind = |other: &Vec<NumericValues>| -> lichtung_plot::Result<_> {
        recipe.build_with(
            &Bindings::new()
                .bind(first.name(), &column)?
                .bind(second.name(), other)?,
        )
    };
    let aligned = vec![NumericValues::new("v", [1., 0.])];
    assert_eq!(
        bind(&aligned)?.encode(Format::png())?,
        plot.encode(Format::png())?
    );
    let row = vec![NumericValues::new("a", [1.]), NumericValues::new("b", [0.])];
    let err = bind(&row).err().expect("transposed component").to_string();
    assert!(
        err.contains("shape mismatch at component 1: got [1, 2], expected [2, 1]"),
        "{err}"
    );
    Ok(())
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
    let source = r##"
[sources.ghost_source.plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[sources.ghost_source.plot.added_layers]]
slot = 0
elements = [{ kind = "rect", name = "x", x = 10.0, y = 15.0, width = 31.0, height = 19.0, fill = "#112233" }]
"##;
    let composed = read_toml(&format!("{bad_base}{source}"))?
        .composition()?
        .compose()?;
    let svg = composed.output().encode(Format::svg())?;
    assert!(std::str::from_utf8(&svg).unwrap().contains("#112233"));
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
fn grouped_temporal_markers_train_only_eligible_axes_and_keep_source_rows(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        coordinates::{AxisRef, Transform2D},
        data::TimeValues,
        elements::{DomainUse, GuideRangeEffect, Overlay, Path2D},
    };
    let t0 = 1_800_000_000_000_000_000_i128;
    let markers = Element::markers(
        TimeValues::unix_ns("t", [Some(t0), Some(t0 + 1)])?,
        NumericValues::new("y", [1., 2.]),
        Element::path(Path2D::circle(0., 0., 2.5)?).fill(Paint::solid(Color::rgb(200, 0, 0))),
    )?
    .marker_source_rows(SourceRows::new([17, 42])?)?;
    let drawing = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .size(800, 600);
    let plot = drawing.clone().add(Element::group([markers.clone()]))?;
    let pick = plot.render_for_picking()?;
    let pts: Vec<_> = pick
        .elements()
        .iter()
        .filter(|e| e.role() == ElementRole::Point)
        .collect();
    assert_eq!(pts.len(), 2);
    assert_eq!(pts[0].source_rows().unwrap().as_slice(), &[17]);
    assert_eq!(pts[1].source_rows().unwrap().as_slice(), &[42]);
    for (pt, expected) in pts.iter().zip([t0, t0 + 1]) {
        let x = pt.data_position().unwrap().get_x();
        assert_eq!(x.get_instant_value().unwrap().unix_ns(), expected);
    }
    assert!(pts[1].ink_bounds().unwrap().left() - pts[0].ink_bounds().unwrap().left() > 100.0);

    let excluded = markers.clone().range_effect(GuideRangeEffect::Exclude);
    let hidden = markers.clone().visible(false);
    let panel = markers.clone().transform(Transform2D::panel());
    let ignored = drawing.clone().add_with(
        Layer::new([markers.clone()]),
        Overlay::default().domain(DomainUse::Ignore),
    )?;
    // Excluded markers still declare the instant type; hidden and panel-space
    // markers never contribute a data axis at all.
    let empty = "instant axis has no valid observations";
    let absent = r#"Drawing axis "x" requires an explicit domain"#;
    for (plot, reason) in [
        (drawing.clone().add(excluded)?, empty),
        (ignored, empty),
        (drawing.clone().add(hidden)?, absent),
        (drawing.add(panel)?, absent),
    ] {
        let err = plot.encode(Format::svg()).unwrap_err().to_string();
        assert!(err.contains(reason), "{err}");
    }
    let mismatch = Plot::scatter(
        NumericValues::new("x", [0., 10.]),
        NumericValues::new("y", [0., 10.]),
    )
    .add(markers)?;
    let err = mismatch.encode(Format::svg()).unwrap_err().to_string();
    assert!(
        err.contains("authored data onto a non-temporal host axis"),
        "{err}"
    );
    Ok(())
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
    let rebuilt = read_toml(&recipe_toml(&recipe))?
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
fn standalone_fresh_text_uses_the_selected_panel_and_prepares_groups_once(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        composition::{ComposeOptions, ImageAsset, Placement},
        coordinates::Transform2D,
        elements::{CustomElementCallback, CustomElementScope},
        operation::{CancelToken, OperationOptions},
        scales::ColorChannel,
        text::{FontFamily, FontStack},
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
    let data_label = {
        let peak = Element::text("Peak").at((5., 10.), Transform2D::data())?;
        let source = Plot::drawing().add(peak.name("peak")?)?;
        let label = source.element_ref(ElementQuery::default().name("peak"))?;
        let mono = FontStack::new([FontFamily::parse_selection("monospace")?])?;
        let edits = [
            ElementEdit::family(mono),
            ElementEdit::font_size(19.)?,
            ElementEdit::text_color(Some(ColorChannel::fixed(Color::rgb(180, 30, 20)))),
        ];
        let edited = source.edit_elements([label.clone()], edits)?;
        edited.read_element(&label)?
    };
    let borrowed = two_panel.compose([
        Placement::at(data_label, (0., 0.))?.projection_from(PanelPath::root().panel(0, 1))
    ])?;
    let svg = display(borrowed.output())?;
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let peak = doc
        .descendants()
        .find(|n| n.has_tag_name("text") && n.text() == Some("Peak"))
        .unwrap();
    assert_eq!(peak.attribute("font-size"), Some("19"));
    assert_eq!(peak.attribute("fill"), Some("#B41E14"));
    assert!(peak.attribute("font-family").unwrap().contains("monospace"));
    let x = peak.attribute("x").unwrap().parse::<f64>().unwrap();
    let width = two_panel.width();
    assert!(x > width / 2. && x < width, "{x}");

    // The local fallback on a flat base has no borrowed font environment.
    let flat = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="230" height="140"></svg>"#,
    )?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let groups = |cancel: Option<CancelToken>| -> lichtung_plot::Result<_> {
        let seen = calls.clone();
        let callback = CustomElementCallback::new(move |ctx| {
            let Some(lichtung_plot::data::RawKey::String(key)) = &ctx.group else {
                panic!("expected an original string key")
            };
            seen.lock()
                .unwrap()
                .push((key.clone(), ctx.row_slots.clone()));
            if let Some(token) = &cancel {
                token.cancel();
            }
            let y = if key == "B" { 40. } else { 80. };
            Ok(vec![
                Element::text(format!("Group {key}")).at((50., y), Transform2D::figure_px())?
            ])
        });
        let viewport = lichtung_plot::layout::Rect::new(0., 0., 230., 140.)?;
        let element = Element::custom(CustomElementScope::Group, callback).viewport(viewport);
        Layer::new([element])
            .x(NumericValues::new("x", [1., 2., 3.]))?
            .y(NumericValues::new("y", [4., 5., 6.]))?
            .group(CategoryValues::new("g", ["B", "A", "B"])?)
    };
    let composed = flat.compose([Placement::at(groups(None)?, (0., 0.))?])?;
    let expected = [("B".to_owned(), vec![0, 2]), ("A".to_owned(), vec![1])];
    assert_eq!(*calls.lock().unwrap(), expected);
    let svg = display(composed.output())?;
    assert!(svg.contains("Group B") && svg.contains("Group A"));
    composed.output().encode(Format::png())?;
    assert_eq!(*calls.lock().unwrap(), expected);

    // The same preparation must stop between groups if the first callback cancels.
    calls.lock().unwrap().clear();
    let token = CancelToken::new();
    let item = Placement::at(groups(Some(token.clone()))?, (0., 0.))?;
    let operation = OperationOptions::default().cancellation(token);
    let err = flat
        .compose_with_operation([item], ComposeOptions::default(), &operation)
        .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert_eq!(*calls.lock().unwrap(), expected[..1]);
    Ok(())
}
