use lichtung_plot::{
    data::SourceRows,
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
fn full_keeps_primary_editing_local_to_the_converted_scatter() -> lichtung_plot::Result<()> {
    let x = NumericValues::new("x", [1., 2.]);
    let y = NumericValues::new("y", [3., 4.]);
    let plot = Plot::scatter(x.clone(), y.clone());
    let inputs = [("x", &x), ("y", &y)];
    let RecipeFigure::Scatter(ordinary) = plot.get_recipe()?.build_with(inputs)? else {
        panic!("expected scatter")
    };
    let primary = ordinary.element_ref(LayerSlot::Primary)?;
    assert!(ordinary.remove_elements([primary]).is_err());
    let recipe = read_toml(&recipe_toml(&plot.into_drawing().get_recipe()?))?;
    let RecipeFigure::Scatter(editable) = recipe.build_with(inputs)? else {
        panic!("expected scatter")
    };
    let primary = editable.element_ref(LayerSlot::Primary)?;
    editable.remove_elements([primary])?;
    Ok(())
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
fn path_recipe_preserves_a_sweep_that_rounds_away_in_the_stop_angle() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::{AngleUnit, ArcEnd, Path2D};

    // Forming start + sweep here would lose the fractional turn before decoding.
    let arc = Path2D::arc(
        (0., 0.),
        116.,
        2_f64.powi(41),
        ArcEnd::sweep(-90.0002),
        AngleUnit::Degree,
    )?;
    let drawing = Plot::drawing().add_named(Element::path(arc.clone()), "arc")?;
    let RecipeFigure::Drawing(rebuilt) =
        read_toml(&recipe_toml(&drawing.get_recipe()?))?.build()?
    else {
        panic!("expected drawing")
    };
    let leaf = rebuilt.element_ref(ElementQuery::children(&rebuilt.element_ref("arc")?))?;
    let snapshot = rebuilt.read_element(&leaf)?;
    assert_eq!(snapshot.get_element().unwrap().get_path(), Some(&arc));
    Ok(())
}

#[test]
fn drawn_placement_selects_the_original_row_and_rejects_a_second_address(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{composition::Placement, CategoryValues};

    let valid = r#"recipe_version = "0.7.0"
[bindings.image]
[sources.s]
frozen = { binding = "image" }
[[placements]]
drawn = { source = "s", selector = { slot = "primary", role = "point", row_id = 200 } }
at = [30.0, 30.0]
"#;
    let conflict = valid.replace("row_id = 200", "row_id = 200, row_slot = 0");
    let err = read_toml(&conflict)
        .expect_err("two member addresses")
        .to_string();
    assert!(
        err.contains("row_id, row_slot") && err.contains("mutually exclusive"),
        "{err}"
    );

    let plot = Plot::scatter(
        NumericValues::new("x", [1., 5., 9.]),
        NumericValues::new("y", [2., 6., 2.]),
    )
    .hue(CategoryValues::new("g", ["A", "B", "A"])?)
    .source_rows(SourceRows::new([100, 200, 300])?);
    let point = plot.element_ref(
        ElementQuery::children(&plot.element_ref(LayerSlot::Primary)?).role(ElementRole::Point),
    )?;
    let out = plot.render()?;
    let base = Plot::drawing().size(60, 60);
    let manual = |slot| -> lichtung_plot::Result<_> {
        let piece = out.drawn_element(&point.row_slot(slot))?;
        base.compose([Placement::at(piece, (30., 30.))?])?
            .encode(Format::png())
    };
    // Same-size points with different colors distinguish the two addresses after placement.
    let expected = manual(1)?;
    assert_ne!(expected, manual(0)?);
    let items = read_toml(valid)?.placements_with(&Bindings::new().bind("image", &out)?)?;
    assert_eq!(base.compose(items)?.encode(Format::png())?, expected);
    Ok(())
}

#[test]
fn row_alpha_overrides_the_latest_point_binding_until_cleared() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::ElementEditField,
        recipe::{BindingInfo, BindingValueType},
        scales::{AlphaEncoding, AlphaValues},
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
    let mapped = host.edit_elements(
        [point.clone()],
        [ElementEdit::point_alpha(Some(observations.clone()))],
    )?;
    assert_eq!(mapped.get_point_alpha(), &observations);
    let recipe = mapped.get_recipe()?;
    assert!(recipe
        .bindings()
        .iter()
        .flat_map(BindingInfo::requirements)
        .any(|req| req.role() == "plot.point_alpha.values"
            && req.value_type() == BindingValueType::Numeric));

    // Replacing the channel changes every row except the edited one; clearing
    // that row must reveal the replacement, not the original observation.
    let fixed = ElementEdit::point_alpha(Some(AlphaEncoding::fixed(0.7)?));
    let clear = ElementEdit::clear(ElementEditField::PointAlpha);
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
    let sel_num = |key: &str, idx: usize, vals: [f64; 3], r: &DataSourceRef| {
        let info = DataSourceInfo::selected(
            r.clone(),
            BindingSelector::Key(RawKey::from(key)),
            Some(vec![RawKey::from(key)]),
            vec![idx],
            vec![3, 5],
            vec![3],
        );
        NumericValues::new(format!("display {key}"), vals)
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
    // The cloned overlays share provenance, but each is a separate binding owner.
    let plot = p.clone().overlay(p.clone())?.overlay(p)?;
    let removed = plot.element_ref(LayerSlot::Added(0))?;
    let mut recipe = plot.remove_elements([removed])?.get_recipe()?;
    let [host, overlay] = recipe.bindings() else {
        panic!("expected two independent tables")
    };
    assert_eq!((host.name(), overlay.name()), ("data", "layer_0_data"));
    for (role, key) in [
        ("plot.point_color.values.c0", "u"),
        ("plot.point_color.values.c1", "v"),
        ("plot.point_size.values", "w"),
    ] {
        let req = host
            .requirements()
            .iter()
            .find(|r| r.role() == role)
            .unwrap();
        assert_eq!(req.shape(), &["plot.rows"]);
        assert_eq!(req.selector(), &BindingSelector::Key(key.into()));
    }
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
    assert!(rebuilt.elements(LayerSlot::Added(0).into())?.is_empty());
    Ok(())
}

#[test]
fn overlay_split_rebind_routes_original_rows_by_the_overlay_site() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        data::{BindingSelector, CapturedValue, DataSourceInfo, DataSourceRef, RawKey},
        elements::Overlay,
        errors::DiagnosticKind,
        layout::FacetSpec,
        CategoryValues, Error,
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

    // Rebind the overlay split, not the identically named host facet.
    let href = DataSourceRef::capture();
    let oref = DataSourceRef::capture();
    let sites = CategoryValues::new("site", ["A", "B"])?;
    let original_rows = SourceRows::new([1, 2])?;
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
    let ov = xy(&oref, 4, [1.5, 2.5])?.source_rows(original_rows.retain(
        sel_info(&oref, "row", 2, 4),
        1,
        None,
    )?);
    let split = sites.retain(sel_info(&oref, "site", 3, 4), 1, None)?;
    let combined = host.overlay_with(ov, Overlay::split(split))?;
    let recipe = read_toml(&recipe_toml(&combined.get_recipe()?))?;
    let [host, overlay] = recipe.bindings() else {
        panic!("expected host and overlay tables")
    };
    assert_eq!((host.name(), overlay.name()), ("data", "layer_0_data"));
    assert!(overlay
        .requirements()
        .iter()
        .any(|r| r.role() == "plot.added_layers[0].split"
            && r.selector() == &BindingSelector::Key("site".into())));
    let table = |values: [f64; 2], sites| -> lichtung_plot::Result<_> {
        Bindings::new()
            .bind("x", NumericValues::new("x", values))?
            .bind("y", NumericValues::new("y", values))?
            .bind("site", CategoryValues::new("site", sites)?)
    };
    let host_tbl = table([1., 2.], ["A", "B"])?;
    let bind_sites = |sites| -> lichtung_plot::Result<_> {
        let overlay = table([1.5, 2.5], sites)?.bind("row", SourceRows::new([17, 42])?)?;
        let bindings = Bindings::new()
            .bind("data", &host_tbl)?
            .bind("layer_0_data", &overlay)?;
        recipe.build_with(&bindings)
    };
    let RecipeFigure::Scatter(rebound) = bind_sites(["B", "A"])? else {
        panic!("expected scatter")
    };
    let pick = rebound.render_for_picking()?;
    let points: Vec<_> = pick
        .elements()
        .iter()
        .filter(|e| e.layer_slot() == Some(LayerSlot::Added(0)) && e.role() == ElementRole::Point)
        .collect();
    assert_eq!(points.len(), 2);
    for (site, row) in [("A", 42), ("B", 17)] {
        let path = PanelPath::root().facet(site);
        let point = points.iter().find(|e| e.panel() == &path).unwrap();
        assert_eq!(point.source_rows().unwrap().as_slice(), &[row]);
    }

    let err = bind_sites(["Z", "A"]).err().expect("unknown split key");
    let Error::Data(diagnostic) = &err else {
        panic!("{err}")
    };
    assert_eq!(
        diagnostic.kind(),
        &DiagnosticKind::UnknownKey {
            key: Some(RawKey::from("Z"))
        }
    );
    assert!(
        diagnostic.message().contains(r#"in facet column "site""#),
        "{err}"
    );
    Ok(())
}

#[test]
fn color_log_recipe_keeps_reciprocal_base_and_rejects_folded_symlog() -> lichtung_plot::Result<()> {
    use lichtung_plot::scales::{ColorChannel, ContinuousColorScale, Normalization};

    let scale =
        ContinuousColorScale::sequential(None, None)?.normalization(Normalization::log(0.5)?)?;
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [3., 4.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("z", [0.25, 4.])))
    .continuous_color_scale(scale);
    let toml = recipe_toml(&plot.get_recipe()?);
    let loaded = read_toml(&toml)?;
    assert!(recipe_toml(&loaded).contains("base = 0.5"));
    let folded = toml.replace("kind = \"log\"", "kind = \"symlog\", linthresh = 1.0");
    assert!(read_toml(&folded).is_err());
    Ok(())
}

#[test]
fn scalar_grid_rebind_retrains_only_the_automatic_color_domain() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::PixelData,
        scales::{ColorDomain, ContinuousColorScale},
    };

    let grid = |values: [Option<f64>; 6], domain| -> lichtung_plot::Result<_> {
        let scale = ContinuousColorScale::sequential(None, domain)?;
        let pixels = PixelData::scalar(3, 2, values)?
            .extent(0., 3., 0., 2.)?
            .color_scale(scale)?;
        Plot::drawing()
            .size(90, 60)
            .x_limits(0., 3.)
            .y_limits(0., 2.)
            .add(Element::image(pixels))
    };
    // The same replacement columns must give different colors depending on
    // whether the original range was declared or inferred from the samples.
    let original = [
        Some(0.),
        Some(8.),
        Some(16.),
        Some(24.),
        Some(32.),
        Some(40.),
    ];
    let columns = vec![
        NumericValues::nullable("a", [Some(30.), None]),
        NumericValues::new("b", [20., 10.]),
        NumericValues::new("c", [15., 25.]),
    ];
    let replacement = [Some(30.), Some(20.), Some(15.), None, Some(10.), Some(25.)];
    let fixed = Some(ColorDomain::exact(0., 40.)?);
    let auto_png = grid(replacement, None)?.encode(Format::png())?;
    let fixed_png = grid(replacement, fixed.clone())?.encode(Format::png())?;
    assert_ne!(auto_png, fixed_png);
    for (domain, expected) in [(None, auto_png), (fixed, fixed_png)] {
        let recipe = read_toml(&recipe_toml(&grid(original, domain)?.get_recipe()?))?;
        let [input] = recipe.bindings() else {
            panic!("expected one pixel grid")
        };
        let image = recipe.build_with(&Bindings::new().bind(input.name(), &columns)?)?;
        assert_eq!(image.encode(Format::png())?, expected);
    }
    Ok(())
}

#[test]
fn cf_reference_replays_on_the_current_decoded_source() -> lichtung_plot::Result<()> {
    use lichtung_plot::data::{CfTimeReference, DataRole, TimeValues};
    let original = CfTimeReference::parse(
        &format!("hours{}since 1970-01-01 01:00:00 +01", " ".repeat(1024)),
        Some("gregorian"),
        Some("leap_seconds: none"),
    )?;
    let times = TimeValues::from_cf("clock", [Some(0), Some(1)], original.clone())?;
    let y = NumericValues::new("measured", [1., 2.]);
    let plot = Plot::scatter(times.clone(), y.clone());
    let text = recipe_toml(&plot.get_recipe()?);
    let saved = read_toml(&text)?;
    let observed = saved
        .bindings()
        .iter()
        .flat_map(lichtung_plot::recipe::BindingInfo::requirements)
        .find_map(lichtung_plot::recipe::BindingRequirement::cf_reference);
    assert_eq!(observed, Some(&original));
    assert!(read_toml(&text.replace("gregorian", "360_day")).is_err());
    assert!(read_toml(&text.replace("leap_seconds: none", "leap_seconds: utc")).is_err());
    let inputs = |x| Bindings::new().bind("x", x)?.bind("y", y.clone());
    let replacement =
        CfTimeReference::parse("ns since 2000-01-01 00:00:00.000000123Z", None, None)?;
    let new = TimeValues::from_cf("clock", [Some(1), Some(2)], replacement.clone())?;
    for (values, expected) in [(times, original), (new, replacement)] {
        let RecipeFigure::Scatter(figure) = saved.build_with(&inputs(values.clone())?)? else {
            panic!("expected scatter")
        };
        let x = figure.data(DataRole::X)?;
        assert_eq!(x.info().cf_reference(), Some(&expected));
        let values_now = x.axis()?;
        let clock = values_now.get_instant().unwrap();
        assert_eq!(clock.get(0), values.get(0));
        assert_eq!(clock.get(1), values.get(1));
        let next = figure.get_recipe()?;
        assert!(recipe_toml(&next).contains(expected.units()));
    }
    let plain = TimeValues::unix_ns("clock", [Some(0), Some(1)])?;
    assert!(saved.build_with(&inputs(plain)?).is_err());
    Ok(())
}

#[test]
fn wide_temporal_rebind_preserves_exact_instants_and_column_order() -> lichtung_plot::Result<()> {
    use lichtung_plot::data::{DataRole, TimeValues};
    let t0 = 1_800_000_000_000_000_000_i128;
    let wide_instant = r#"
recipe_version = "0.7.0"
[bindings.data]
[plot]
kind = "scatter"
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

    Ok(())
}

#[test]
fn grouped_markers_pick_the_original_rows_one_nanosecond_apart() -> lichtung_plot::Result<()> {
    use lichtung_plot::{coordinates::AxisRef, data::TimeValues, elements::Path2D};
    let t0 = 1_800_000_000_000_000_000_i128;
    let markers = Element::markers(
        TimeValues::unix_ns("t", [Some(t0), Some(t0 + 1)])?,
        NumericValues::new("y", [1., 2.]),
        Element::path(Path2D::circle(0., 0., 2.5)?).fill(Paint::solid(Color::rgb(200, 0, 0))),
    )?
    .marker_source_rows(SourceRows::new([17, 42])?)?;
    let plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])?
        .add(Element::group([markers]))?;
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
    // Keeping typed metadata alone is insufficient if the projected positions collapse.
    let first = pts[0].ink_bounds().unwrap();
    assert!(first.left() + first.width() < pts[1].ink_bounds().unwrap().left());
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

#[test]
fn legacy_guides_rebuild_once_with_real_slots_and_style() -> lichtung_plot::Result<()> {
    use lichtung_plot::elements::GuideSpec;
    let donor = Plot::drawing()
        .x_limits(0., 2.)
        .add_named(Element::line_xy([1., 2.], [3., 4.])?, "other")?;
    let legacy = recipe_toml(&donor.get_recipe()?)
        .replace("[plot]\n", "[plot]\nguides = [{vertical=1.5,width=3.0}]\n");
    let RecipeFigure::Drawing(plot) = read_toml(&legacy)?.build()? else {
        panic!("expected drawing")
    };
    assert_eq!(
        plot.element_ref("other")?.layer_slot(),
        donor.element_ref("other")?.layer_slot()
    );
    let recipe = plot.get_recipe()?;
    let RecipeFigure::Drawing(rebuilt) = recipe.build()? else {
        panic!("expected drawing")
    };
    assert!(rebuilt
        .get_guides()
        .eq([&GuideSpec::vertical(1.5).width(3.)?]));
    let target = donor
        .guide(GuideSpec::vertical(1.25))
        .apply_style(&recipe.style()?)?;
    assert!(target
        .get_guides()
        .eq([&GuideSpec::vertical(1.25).width(3.)?]));
    Ok(())
}

#[test]
fn remounted_guides_keep_sparse_pen_edits_through_full_recipe() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::{ElementEditField, GuideSpec},
        style::{LineCap, LineJoin},
    };
    let donor = Plot::drawing()
        .x_limits(0., 10.)
        .guide(GuideSpec::vertical(4.))
        .guide_x_band(6., 8.)?;
    let line_layer = donor.element_ref(LayerSlot::Added(0))?;
    let band_layer = donor.element_ref(LayerSlot::Added(1))?;
    let line = donor.element_ref(ElementQuery::children(&line_layer))?;
    let band = donor.element_ref(ElementQuery::children(&band_layer))?;
    let edited = donor
        .edit_elements(
            [line.clone()],
            [
                ElementEdit::line_width(3.1)?,
                ElementEdit::line_cap(LineCap::Butt),
                ElementEdit::line_join(LineJoin::Bevel),
            ],
        )?
        .edit_elements([band], [ElementEdit::edge_width(2.7)?])?;
    let mounted = Plot::drawing()
        .x_limits(0., 10.)
        .add_named(edited.read_element(&band_layer)?, "band")?
        .add_named(edited.read_element(&line)?, "line")?;
    let RecipeFigure::Drawing(rebuilt) =
        read_toml(&recipe_toml(&mounted.get_recipe()?))?.build()?
    else {
        panic!("expected drawing")
    };
    let line = rebuilt.element_ref(ElementQuery::children(&rebuilt.element_ref("line")?))?;
    let pen = rebuilt.element_properties(&line)?;
    assert_eq!(pen.line_width()?, Some(3.1));
    assert_eq!(pen.line_cap()?, Some(LineCap::Butt));
    assert_eq!(pen.line_join()?, Some(LineJoin::Bevel));
    assert!(pen.line_color()?.is_none() && pen.line_pattern()?.is_none());
    let edge = rebuilt.element_properties(&rebuilt.element_ref("band")?)?;
    assert_eq!(edge.edge_width()?, Some(2.7));
    assert!(edge.edge_color()?.is_none() && edge.fill_color()?.is_none());
    let reset = rebuilt.edit_elements(
        [line.clone()],
        [ElementEdit::clear(ElementEditField::LineWidth)],
    )?;
    assert_eq!(reset.element_properties(&line)?.line_width()?, None);
    let updated = reset.edit_elements([line.clone()], [ElementEdit::line_width(5.)?])?;
    assert_eq!(updated.element_properties(&line)?.line_width()?, Some(5.));
    Ok(())
}
