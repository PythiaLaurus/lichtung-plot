use lichtung_plot::{
    data::{DataPayload, DataRole, RawKey},
    recipe::{
        BindingInfo, BindingRequirement, BindingSelector, BindingSource, Bindings, Recipe,
        RecipeFigure,
    },
    units::{Unit, UnitTarget},
    NumericValues as N, Plot, Result,
};

fn role<'a>(recipe: &'a Recipe, path: &str) -> &'a BindingRequirement {
    recipe
        .bindings()
        .iter()
        .flat_map(BindingInfo::requirements)
        .find(|r| r.role() == path)
        .expect("captured role")
}

fn read(text: &str) -> Result<Recipe> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("input.toml");
    std::fs::write(&file, format!("recipe_version=\"0.7.0\"\n{text}"))?;
    Recipe::read(file)
}

fn round_trip(recipe: &Recipe) -> Result<Recipe> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("full.toml");
    recipe.write(&file)?;
    Recipe::read(file)
}

fn y(figure: RecipeFigure) -> Result<N> {
    let RecipeFigure::Line(plot) = figure else {
        panic!("line")
    };
    plot.data(DataRole::Y)?.numeric()
}

#[test]
fn source_declarations_and_inherited_observations_have_distinct_rebinding_rules() -> Result<()> {
    let x = N::new("t", [0., 1.]);
    let bare = N::new("distance", [10., 20.]);
    let original = bare.clone().unit("mm")?;
    let replacement = N::new("distance", [1., 2.]).unit("cm")?;
    let plot = Plot::line(x.clone(), original.clone())
        .x_unit("s")?
        .y_target_unit("cm")?;
    let mut inherited = round_trip(&plot.get_recipe()?)?;
    inherited.rename_binding("y", "measurements")?;
    let input = role(&inherited, "plot.input.xy.y");
    assert_eq!(input.observed_unit(), original.get_unit());
    assert_eq!(input.source_unit(), None);
    assert_eq!(
        input.target_unit().unwrap().fixed_unit(),
        replacement.get_unit()
    );
    assert_eq!(
        role(&inherited, "plot.input.xy.x").source_unit(),
        Some(&Unit::parse("s")?)
    );
    let supply = |v: &N| inherited.build_with([("x", &x), ("measurements", v)]);
    let missing = supply(&bare).err().expect("bare replacement").to_string();
    for detail in ["plot.input.xy.y", "measurements", "mm"] {
        assert!(missing.contains(detail), "{missing}");
    }
    assert!(supply(&bare.clone().unit("kg")?).is_err());
    let rebound = supply(&replacement)?;
    assert_eq!(
        role(&rebound.get_recipe()?, "plot.input.xy.y").observed_unit(),
        replacement.get_unit()
    );
    let values = y(rebound)?;
    assert_eq!(values.get_unit(), replacement.get_unit());
    assert_eq!(values.iter().collect::<Vec<_>>(), [Some(1.), Some(2.)]);

    let explicit = round_trip(&plot.y_unit("mm")?.get_recipe()?)?;
    assert_eq!(
        role(&explicit, "plot.input.xy.y").source_unit(),
        original.get_unit()
    );
    assert!(explicit
        .build_with([("x", &x), ("y", &replacement)])
        .is_err());
    let RecipeFigure::Line(rebound) = explicit.build_with([("x", &x), ("y", &bare)])? else {
        panic!("line")
    };
    assert_eq!(rebound.get_y_unit(), original.get_unit());
    Ok(())
}

#[test]
fn file_units_follow_actual_keys_and_are_bypassed_by_memory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let csv = dir.path().join("observations.csv");
    let file = dir.path().join("line.toml");
    std::fs::write(&csv, "t,rain(mm),unused\n0,1,red\n1,2,blue\n")?;
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
[bindings.raw]
path="observations.csv"
schema={"rain(mm)"="f64"}
column_units={"rain(mm)"="cm",unused="unknown_unselected_unit"}
key_map={distance="rain(mm)"}
[bindings.dist]
binding="raw"
key="distance"
[plot]
kind="line"
input.xy={x={binding="raw",key="t"},y={binding="dist"}}
"#,
    )?;
    let mut recipe = Recipe::read(file)?;
    let values = y(round_trip(&recipe)?.build()?)?;
    assert_eq!(values.get_unit(), Some(&Unit::parse("cm")?));
    assert_eq!(values.get(1), Some(Some(2.)));
    let fields = vec![N::new("t", [1., 2.]), N::new("distance", [3., 4.])];
    std::fs::remove_file(csv)?;
    assert!(y(recipe.build_with([("raw", &fields)])?)?
        .get_unit()
        .is_none());
    let memory = Bindings::new()
        .bind("raw", &fields)?
        .column_units("raw", [("distance", "mm")])?;
    assert_eq!(
        y(recipe.build_with(&memory)?)?.get_unit(),
        Some(&Unit::parse("mm")?)
    );
    let other = dir.path().join("other.csv");
    std::fs::write(&other, "t,d\n0,20\n1,40\n")?;
    recipe.set_binding_source(
        "raw",
        BindingSource::file(&other)
            .column_units([(BindingSelector::index(-1), "mm")])?
            .key_map([("distance", "d")]),
    )?;
    assert_eq!(
        y(round_trip(&recipe)?.build()?)?.get_unit(),
        Some(&Unit::parse("mm")?)
    );
    Ok(())
}

#[test]
fn metadata_is_consumed_only_by_numeric_roles_and_reports_the_actual_selector() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("line.toml");
    std::fs::write(dir.path().join("data.csv"), "group,v\n1,2\n2,3\n")?;
    std::fs::write(
        &file,
        r#"
recipe_version="0.7.0"
[bindings.raw]
path="data.csv"
column_units={group="invalid_unit_xyz"}
[bindings.data]
binding="raw"
[plot]
kind="bar"
input.estimates={binding="data",category="group",value="v"}
"#,
    )?;
    let mut recipe = Recipe::read(file)?;
    recipe.build()?;
    recipe.set_selector("plot.input.estimates.value", "group")?;
    let error = recipe.build().err().expect("bad numeric unit").to_string();
    for detail in [
        "plot.input.estimates.value",
        "bindings.raw",
        "data",
        "group",
    ] {
        assert!(error.contains(detail), "{error}");
    }
    Ok(())
}

#[test]
fn mixed_wide_columns_keep_units_masks_and_original_cell_slots() -> Result<()> {
    let recipe = read(
        r#"
[bindings.data]
[plot]
kind="line"
input.wide={binding="data",x="time",y={keys=["A","B"]}}
"#,
    )?;
    let fields = vec![
        N::new("B", [1., 2.]),
        N::new("time", [0., 1.]),
        N::nullable("A", [Some(10.), None]),
    ];
    let memory = Bindings::new().bind("data", &fields)?.column_units(
        "data",
        [
            (BindingSelector::index(1), "s"),
            (BindingSelector::key("A"), "mm"),
            (BindingSelector::index(0), "cm"),
        ],
    )?;
    let RecipeFigure::Line(plot) = recipe.build_with(&memory)? else {
        panic!("line")
    };
    let plot = plot.y_target_unit("cm")?;
    let x = plot.data(DataRole::X)?.numeric()?;
    assert_eq!(x.get_unit(), Some(&Unit::parse("s")?));
    assert_eq!(
        x.iter().collect::<Vec<_>>(),
        [Some(0.), Some(0.), Some(1.), Some(1.)]
    );
    let data = plot.data(DataRole::Y)?;
    assert!(data.numeric().is_err());
    let DataPayload::Variables(variables) = data.value() else {
        panic!("mixed source")
    };
    let a = variables.get(&"A".into())?;
    let b = variables.get(&"B".into())?;
    assert_eq!(a.get_unit(), Some(&Unit::parse("mm")?));
    assert_eq!(b.get_unit(), Some(&Unit::parse("cm")?));
    assert_eq!(a.iter().collect::<Vec<_>>(), [Some(10.), None]);
    assert_eq!(b.iter().collect::<Vec<_>>(), [Some(1.), Some(2.)]);
    assert_eq!([a.source_slot(1), b.source_slot(1)], [Some(2), Some(3)]);
    let full = round_trip(&plot.get_recipe()?)?;
    let observations = role(&full, "plot.input.wide.y").observed_column_units();
    assert_eq!(
        observations,
        [
            (BindingSelector::key("A"), Unit::parse("mm")?),
            (BindingSelector::key("B"), Unit::parse("cm")?),
        ]
    );
    let replace = |unit| -> Result<RecipeFigure> {
        let bindings = Bindings::new()
            .bind("data", &fields)?
            .column_units("data", [("time", "s"), ("A", "cm"), ("B", unit)])?;
        full.build_with(&bindings)
    };
    assert!(replace("kg").is_err());
    let homogeneous = y(replace("cm")?)?;
    assert_eq!(homogeneous.get_unit(), Some(&Unit::parse("cm")?));
    assert_eq!(
        homogeneous.iter().collect::<Vec<_>>(),
        [Some(10.), Some(1.), None, Some(2.)]
    );
    Ok(())
}

#[test]
fn matrix_unit_requirements_follow_typed_keys_across_discovery_and_shared_columns() -> Result<()> {
    let recipe = read(
        r#"
[bindings.data]
[plot]
kind="matrix"
input.pairs={binding="data",x_vars={keys=[7,"7"]},y_vars={numeric_only=true}}
"#,
    )?;
    let distance = N::new("distance", [1., 2.])
        .with_field_key(RawKey::from(7), "distance")
        .unit("mm")?;
    let duration = N::new("7", [1., 2.]).unit("s")?;
    let fields = vec![duration.clone(), distance.clone()];
    let full = round_trip(&recipe.build_with([("data", &fields)])?.get_recipe()?)?;
    let x = role(&full, "plot.input.pairs.x_vars");
    assert_eq!(x.observed_column_units()[0].0, BindingSelector::key(7));
    assert_eq!(x.observed_column_units()[1].0, BindingSelector::key("7"));
    let next = vec![
        distance.converted("cm")?,
        N::new("new", [1., 2.]).unit("kg")?,
        duration,
    ];
    let RecipeFigure::Matrix(plot) = full.build_with([("data", &next)])? else {
        panic!("matrix")
    };
    let data = plot.data(DataRole::Variables)?;
    let DataPayload::Variables(variables) = data.value() else {
        panic!("variables")
    };
    assert_eq!(
        variables.get(&7.into())?.get_unit(),
        Some(&Unit::parse("cm")?)
    );
    assert_eq!(
        variables.get(&"7".into())?.get_unit(),
        Some(&Unit::parse("s")?)
    );
    assert_eq!(
        variables.get(&"new".into())?.get_unit(),
        Some(&Unit::parse("kg")?)
    );
    let conflict = Bindings::new()
        .bind("data", &fields)?
        .column_units("data", [(BindingSelector::key(7), "cm")])?;
    assert!(full.build_with(&conflict).is_err());
    Ok(())
}

#[test]
fn projected_wide_recipe_preserves_noncontiguous_slots_from_each_original_column() -> Result<()> {
    use lichtung_plot::{
        data::{DataSourceInfo, DataSourceRef, PanelDraw, PanelInputs, PanelRole},
        layout::{FacetSpec, PanelPath},
        CategoryValues,
    };
    let recipe = read(
        r#"
[bindings.data]
[plot]
kind="scatter"
input.indexed.y={binding="data"}
axes.y.target_unit="cm"
"#,
    )?;
    let origin = DataSourceInfo::selected(
        DataSourceRef::capture(),
        BindingSelector::keys(["A", "B"]),
        Some(vec!["A".into(), "B".into()]),
        vec![2, 0],
        vec![3, 3],
        vec![3, 2],
    );
    let inputs = PanelInputs::new().with_collection(
        None,
        None,
        origin,
        vec![
            N::new("A", [10., 20., 30.]).unit("mm")?,
            N::nullable("B", [Some(1.), Some(2.), None]).unit("cm")?,
        ],
    )?;
    let draw = inputs.attach_to(PanelDraw::recipe(&recipe).bind("data", PanelRole::Data)?)?;
    let panels = Plot::facet_map(
        FacetSpec::column(CategoryValues::new("site", ["N", "S", "N"])?),
        PanelInputs::observations(3),
        draw,
    )?;
    let panel = panels.get_panel(&PanelPath::root().facet("N"))?;
    let data = panel.data(DataRole::Y)?;
    let DataPayload::Variables(variables) = data.value() else {
        panic!("mixed projection")
    };
    let a = variables.get(&"A".into())?;
    let b = variables.get(&"B".into())?;
    assert_eq!(a.get_unit(), Some(&Unit::parse("mm")?));
    assert_eq!(b.get_unit(), Some(&Unit::parse("cm")?));
    assert_eq!(a.iter().collect::<Vec<_>>(), [Some(10.), Some(30.)]);
    assert_eq!(b.iter().collect::<Vec<_>>(), [Some(1.), None]);
    assert_eq!([a.source_slot(1), b.source_slot(1)], [Some(4), Some(5)]);
    assert_eq!([a.row_slot(1), b.row_slot(1)], [Some(2), Some(2)]);
    Ok(())
}

#[test]
fn file_and_observed_units_replay_their_own_custom_definitions() -> Result<()> {
    use lichtung_plot::units::{Quantity, UnitRegistry};

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("custom.csv");
    std::fs::write(&path, "t,d\n0,2\n1,3\n")?;
    let registry = UnitRegistry::standard().define("lab_step", Quantity::new(3., "mm")?)?;
    let step = registry.parse("lab_step")?;
    let mut recipe = read(
        r#"
[bindings.data]
[plot]
kind="line"
input.xy={binding="data",x="t",y="d"}
axes.y.target_unit="cm"
"#,
    )?;
    recipe.set_binding_source(
        "data",
        BindingSource::file(path).column_units([("d", &step)])?,
    )?;
    let built = round_trip(&recipe)?.build()?;
    let full = round_trip(&built.get_recipe()?)?;
    assert_eq!(role(&full, "plot.input.xy.y").observed_unit(), Some(&step));
    assert_eq!(y(built)?.get_unit(), Some(&step));
    let fields = vec![N::new("t", [0., 1.]), N::new("d", [6., 9.]).unit("mm")?];
    assert_eq!(
        y(full.build_with([("data", &fields)])?)?.get_unit(),
        fields[1].get_unit()
    );
    Ok(())
}

#[test]
fn inherited_matrix_units_are_required_on_rebinding_even_for_unselected_columns() -> Result<()> {
    let x = N::new("x", [0.001, 0.002, 0.004]).unit("m")?;
    let y = N::new("y", [1., 2., 4.]);
    let plot = Plot::matrix(vec![x.clone(), y.clone().unit("kg")?])
        .matrix_target_unit("x", UnitTarget::automatic())?
        .matrix_target_unit("y", "g")?;
    let recipe = round_trip(&plot.get_recipe()?)?;
    let replace = |column| recipe.build_with([("variables", &vec![x.clone(), column])]);
    assert!(replace(y.clone()).is_err());
    assert!(replace(y.clone().unit("s")?).is_err());
    let RecipeFigure::Matrix(restored) = replace(y.unit("g")?)? else {
        panic!("matrix")
    };
    assert_eq!(restored.get_matrix_unit_declaration("y")?, Some("g"));
    Ok(())
}

#[test]
fn positional_variable_requirements_survive_reordered_selection_and_renamed_headers() -> Result<()>
{
    let recipe = read(
        r#"
[bindings.data]
[plot]
kind="matrix"
input.columns={binding="data",variables={indices=[2,0]}}
"#,
    )?;
    let fields = vec![
        N::new("A", [1., 2.]),
        N::new("B", [3., 4.]),
        N::new("C", [5., 6.]),
    ];
    let memory = Bindings::new().bind("data", &fields)?.column_units(
        "data",
        [
            (BindingSelector::index(0), "mm"),
            (BindingSelector::index(-1), "s"),
        ],
    )?;
    let mut full = round_trip(&recipe.build_with(&memory)?.get_recipe()?)?;
    let path = "plot.input.columns.variables";
    assert_eq!(
        role(&full, path).observed_column_units(),
        [
            (BindingSelector::index(2), Unit::parse("s")?),
            (BindingSelector::index(0), Unit::parse("mm")?),
        ]
    );
    full.set_selector(path, BindingSelector::indices([0, 2]))?;
    let renamed = vec![
        N::new("u", [1., 2.]),
        fields[1].clone(),
        N::new("v", [3., 4.]),
    ];
    assert!(full.build_with([("data", &renamed)]).is_err());
    let memory = Bindings::new()
        .bind("data", &renamed)?
        .column_units("data", [("u", "cm"), ("v", "ms")])?;
    full.build_with(&memory)?;
    Ok(())
}

#[test]
fn rebinding_a_wavelength_column_keeps_the_relation_on_its_display_axis() -> Result<()> {
    let relation = lichtung_plot::units::Equivalency::spectral();
    let time = N::new("t", [0., 1.]).unit("s")?;
    let wavelength = N::new("wavelength", [500., 600.]).unit("nm")?;
    let plot = Plot::line(time.clone(), wavelength).y_target_unit_with("Hz", relation)?;
    let recipe = round_trip(&plot.get_recipe()?)?;
    assert_eq!(
        role(&recipe, "plot.input.xy.y").equivalency(),
        Some(relation)
    );
    assert_eq!(role(&recipe, "plot.input.xy.x").equivalency(), None);
    let replace = |column: &N| recipe.build_with([("x", &time), ("y", column)]);
    let microns = N::new("wavelength", [0.5, 0.6]).unit("µm")?;
    let restored = replace(&microns)?;
    let RecipeFigure::Line(ref line) = restored else {
        panic!("line")
    };
    line.render()?;
    assert_eq!(y(restored)?.get_unit(), microns.get_unit());
    assert!(replace(&N::new("frequency", [5e14, 6e14]).unit("Hz")?).is_err());
    assert!(replace(&N::new("untyped", [500., 600.])).is_err());
    Ok(())
}

#[test]
fn waterfall_rebinds_contributions_in_difference_units_and_preserves_the_base() -> Result<()> {
    use lichtung_plot::{stats::WaterfallField, CategoryValues};
    let labels = CategoryValues::new("stage", ["one", "two"])?;
    let values = N::new("change", [5., -10.]).unit("Δ°C")?;
    let chart = Plot::waterfall(labels.clone(), values.clone(), 68.)
        .x_unit("°F")?
        .x_target_unit("°C")?;
    let recipe = round_trip(&chart.get_recipe()?)?;
    let input = role(&recipe, "plot.input.deltas.deltas");
    assert_eq!(input.source_unit(), Some(&Unit::parse("Δ°F")?));
    assert_eq!(input.observed_unit(), values.get_unit());
    assert_eq!(
        input.target_unit().unwrap().fixed_unit(),
        Some(&Unit::parse("Δ°C")?)
    );
    let build = |changes: &N| {
        let bindings = Bindings::new()
            .bind("labels", &labels)?
            .bind("deltas", changes)?;
        recipe.build_with(&bindings)
    };
    for changes in [values, N::new("change", [9., -18.])] {
        let RecipeFigure::Waterfall(rebuilt) = build(&changes)? else {
            panic!("waterfall")
        };
        let result = rebuilt.stat_result()?;
        let DataPayload::Numeric(end) = result.values(WaterfallField::End).unwrap() else {
            panic!("numeric endpoints")
        };
        assert_eq!(end.iter().collect::<Vec<_>>(), [Some(25.), Some(15.)]);
    }
    assert!(build(&N::new("change", [9., -18.]).unit("°F")?).is_err());
    Ok(())
}

#[test]
fn logarithmic_coordinates_keep_their_reference_and_distinct_interval_measures() -> Result<()> {
    use lichtung_plot::units::{LogKind, Quantity};
    let level = Unit::log_level("dB", Quantity::new(2., "mW")?, LogKind::Power)?;
    let interval = level.difference()?;
    assert!(interval.same_representation(&Unit::parse("dBm")?.difference()?));
    assert!(!interval.is_compatible(&Unit::parse("dBV")?.difference()?));
    assert!(!interval.is_compatible(&Unit::parse("1")?));
    assert!(interval
        .pow(-1)?
        .same_representation(&Unit::parse("1/delta_dB[power]")?));
    assert!(level.pow(-1).is_err());
    let x = N::new("t", [1., 2.]);
    let y = N::new("signal", [2., 4.]).unit("mW")?;
    let plot = Plot::line(x.clone(), y.clone()).y_target_unit(&level)?;
    let recipe = round_trip(&plot.get_recipe()?)?;
    let RecipeFigure::Line(restored) = recipe.build_with([("x", x), ("y", y)])? else {
        panic!("line")
    };
    assert_eq!(
        restored.get_y_target_unit().unwrap().fixed_unit(),
        Some(&level)
    );
    Ok(())
}

#[test]
fn replacement_preserves_the_estimator_coordinate_and_original_columns() -> Result<()> {
    use lichtung_plot::{
        plots::{BarInput, HistogramInput},
        stats::{BinField, HistogramBins, SummaryField},
        CategoryValues,
    };

    let length = N::new("length", [0., 4., 10., 20.]).unit("mm")?;
    let histogram = Plot::histogram(HistogramInput::samples(length.clone()))
        .bins(HistogramBins::Width(10.))
        .x_target_unit("cm")?;
    let mut recipe = round_trip(&histogram.get_recipe()?)?;
    for unit in ["cm", "m"] {
        let column = length.converted(unit)?;
        let RecipeFigure::Histogram(rebuilt) = recipe.build_with([("values", &column)])? else {
            panic!("histogram")
        };
        assert_eq!(rebuilt.data(DataRole::Samples)?.numeric()?, column);
        let result = rebuilt.stat_result()?;
        let DataPayload::Numeric(widths) = result.bins().values(BinField::Width)? else {
            panic!("numeric bin widths")
        };
        assert_eq!(widths.iter().collect::<Vec<_>>(), [Some(1.), Some(1.)]);
        assert_eq!(widths.get_unit(), Some(&Unit::parse("cm")?));
        recipe = rebuilt.clear_x_unit()?.get_recipe()?;
    }

    let bare = N::new("reading", [0., 4., 10., 20.]);
    let declared = Plot::histogram(HistogramInput::samples(bare.clone())).x_unit("mm")?;
    let RecipeFigure::Histogram(rebuilt) =
        declared.get_recipe()?.build_with([("values", &bare)])?
    else {
        panic!("histogram")
    };
    let redefined = rebuilt.clear_x_unit()?.x_unit("s")?;
    let replay = round_trip(&redefined.get_recipe()?)?.build_with([("values", &bare)])?;
    assert!(
        matches!(replay, RecipeFigure::Histogram(p) if p.get_x_unit_declaration() == Some("s"))
    );

    // Averaging levels and averaging powers estimate different quantities.
    let group = CategoryValues::new("group", ["a", "a"])?;
    let levels = N::new("power", [0., 20.]).unit("dBm")?;
    let power = levels.converted("mW")?;
    let bar = Plot::bar(group.clone(), BarInput::samples(levels)).y_target_unit("mW")?;
    let bindings = Bindings::new()
        .bind("category", &group)?
        .bind("value", &power)?;
    let RecipeFigure::Bar(rebuilt) = bar.get_recipe()?.build_with(&bindings)? else {
        panic!("sample bar")
    };
    let result = rebuilt.stat_result()?;
    let DataPayload::Numeric(values) = result.values(SummaryField::Estimate)? else {
        panic!("numeric estimate")
    };
    assert_eq!(values.get(0), Some(Some(10.)));
    Ok(())
}

#[test]
fn cf_temperature_role_is_supplied_by_the_source_and_never_by_the_target() -> Result<()> {
    use lichtung_plot::units::QuantityKind;
    let unknown = Unit::parse("degC")?.with_kind(QuantityKind::TemperatureUnspecified)?;
    let x = N::new("time", [0., 1.]);
    let readings = N::new("sample", [10., 20.]).unit(&unknown)?;
    let original = Plot::line(x.clone(), readings.clone()).y_limits(0., 25.);
    assert!(original.clone().y_target_unit("K").is_err());
    assert!(original.clone().y_unit("K").is_err());
    for (source, target, expected) in [("°C", "K", 293.15), ("Δ°C", "Δ°F", 36.)] {
        let plot = original.clone().y_unit(source)?.y_target_unit(target)?;
        plot.render()?;
        let recipe = round_trip(&plot.get_recipe()?)?;
        let restored = recipe.build_with([("x", &x), ("y", &readings)])?;
        let RecipeFigure::Line(rebound) = restored else {
            panic!("line")
        };
        rebound.render()?;
        let values = rebound.data(DataRole::Y)?.numeric()?;
        assert_eq!(values.converted(target)?.get(1), Some(Some(expected)));
        let wrong =
            N::new("sample", [10., 20.]).unit(if source == "°C" { "Δ°C" } else { "°C" })?;
        assert!(recipe.build_with([("x", &x), ("y", &wrong)]).is_err());
    }
    assert_eq!(
        original.data(DataRole::Y)?.numeric()?.get_unit(),
        Some(&unknown)
    );
    Ok(())
}
