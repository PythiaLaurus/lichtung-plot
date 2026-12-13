use lichtung_plot::{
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
fn named_sources_validate_the_source_name_and_the_declared_axis_kind() -> lichtung_plot::Result<()>
{
    let valid = r#"recipe_version = "0.5.0"
placements = []
base.text = { title = "t", body = "hello" }
[bindings.data]
[sources.sample.plot]
kind = "scatter"
input.xy = { binding = "data", x = "x", y = "y" }
axes.x.scale = { kind = "log", base = 10.0 }"#;
    read_toml(valid)?;

    let reserved = valid.replace("sources.sample", "sources.base");
    let err = read_toml(&reserved).expect_err("reserved base").to_string();
    assert!(err.contains(r#"sources key "base" is reserved"#), "{err}");

    let wrong_kind = valid.replace("base = 10.0", "base = 10.0, linear_width = 1.0");
    let err = read_toml(&wrong_kind)
        .expect_err("asinh field on log")
        .to_string();
    assert!(
        err.contains(r#"unexpected field "linear_width" for axis scale kind "log""#),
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
fn table_scale_rejects_the_combine_only_mode_field() -> lichtung_plot::Result<()> {
    let valid = r##"recipe_version = "0.5.0"
[bindings.data]
[plot]
kind = "scatter"
input.xy = { binding = "data", x = "x", y = "y" }
[plot.point_color]
kind = "components"
binding = "data"
values = { c0 = "u", c1 = "v" }
[plot.point_color.scale]
kind = "table"
rows = 2
cols = 2
entries = ["#000000", "#FF0000", "#00FF00", "#FFFF00"]
"##;
    read_toml(valid)?;
    let wrong_kind = format!(r#"{valid}mode = "srgb_add""#);
    let err = read_toml(&wrong_kind)
        .expect_err("combine mode on table")
        .to_string();
    assert!(err.contains(r#"unknown declaration field "mode""#), "{err}");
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
fn row_alpha_overrides_the_latest_point_binding_until_cleared() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        elements::ElementEditField,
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
    assert_eq!(
        mapped.element_properties(&point)?.point_alpha()?,
        Some(observations)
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
