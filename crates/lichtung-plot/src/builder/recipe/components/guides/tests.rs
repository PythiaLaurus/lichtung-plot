use crate::{
    builder::recipe::style::apply_plot_recipe,
    composition::ImageAsset,
    coordinates::{Axis, AxisRef, AxisSide, MinorTicks, Ticks},
    elements::ViewTarget,
    guides::{Legend, LegendEntry, LegendGroup, LegendSymbol},
    layout::{ComponentOptions, FacetSpec, PanelPath},
    recipe::{Bindings, PlotRecipeScope, Recipe, RecipeFigure},
    Canvas, CategoryValues, Color, NumericValues, Plot, Result,
};

#[test]
fn ruler_rails_keep_their_mount_and_rebind_original_facets() -> Result<()> {
    let x = NumericValues::new("x", [1., 2., 3., 4.]);
    let y = NumericValues::new("y", [4., 3., 2., 1.]);
    let sites = |a, b| CategoryValues::new("site", [a, a, b, b]);
    let target = ViewTarget::facet("all");
    let path = PanelPath::root().facet("north");
    let axis = Axis::from_panel(path, AxisRef::X);
    let host = Plot::scatter(x.clone(), y.clone())
        .facet(FacetSpec::column(sites("all", "north")?))
        .x_minor_ticks(MinorTicks::positions([2.])?)
        .component_with(
            Axis::left(NumericValues::new("depth", [1., 2.]))?.show_spine(false),
            ViewTarget::each(),
        )?
        .component_with(
            Ticks::minor(&axis).show_labels(true),
            ComponentOptions::side(AxisSide::Top)
                .gap(7.)?
                .target(target.clone()),
        )?;
    let full = host.get_recipe()?;
    let depth = NumericValues::new("depth", [10., 40.]);
    let binding = full
        .bindings()
        .iter()
        .find(|b| b.requirements()[0].role() == "plot.components[0].axis.values")
        .unwrap();
    let inputs = Bindings::new()
        .bind("x", &x)?
        .bind("y", &y)?
        .bind("facet_column", sites("north", "all")?)?
        .bind(binding.name(), &depth)?;
    full.check_with(&inputs)?;
    let RecipeFigure::Scatter(rebuilt) = full.build_with(&inputs)? else {
        panic!()
    };
    let items = rebuilt.get_components();
    assert_eq!(
        items.get(0).unwrap().get_axis().unwrap().get_values(),
        Axis::left(depth.clone())?.get_values()
    );
    let ticks = items.get(1).unwrap();
    assert_eq!(ticks.get_side(), Some(AxisSide::Top));
    assert_eq!(ticks.get_gap().to_bits(), 7_f64.to_bits());
    assert_eq!(
        ticks.get_ticks(),
        Some(&Ticks::minor(&axis).show_labels(true))
    );
    assert_eq!(ticks.get_target(), Some(&target));
    rebuilt.get_recipe()?.check_with(&inputs)?;
    let local = Axis::from_panel(PanelPath::root(), AxisRef::Y);
    for style in [
        host.get_recipe_with_scope(PlotRecipeScope::Style)?,
        full.style()?,
    ] {
        let mut receiver = Plot::scatter(x.clone(), y.clone())
            .facet(FacetSpec::column(sites("north", "all")?))
            .y_minor_ticks(MinorTicks::positions([2.])?)
            .component_with(Axis::right((5., 9.))?, ViewTarget::each())?
            .component_with(
                Ticks::minor(&local),
                ComponentOptions::side(AxisSide::Right)
                    .gap(3.)?
                    .target(target.clone()),
            )?;
        apply_plot_recipe(&mut receiver, &style)?;
        let items = receiver.get_components();
        let first = items.get(0).unwrap();
        let ruler = first.get_axis().unwrap();
        assert_eq!(ruler.side(), AxisSide::Right);
        assert!(!ruler.spine_visible());
        assert_eq!(
            ruler.get_options().get_axis_limits(),
            Axis::right((5., 9.))?.get_options().get_axis_limits()
        );
        let ticks = items.get(1).unwrap();
        let band = ticks.get_ticks().unwrap();
        assert!(band.is_minor() && band.labels_visible());
        assert_eq!(band.get_axis().get_source(), local.get_source());
        assert_eq!(ticks.get_side(), Some(AxisSide::Right));
        assert_eq!(ticks.get_gap().to_bits(), 3_f64.to_bits());
        assert_eq!(ticks.get_target(), Some(&target));
    }
    Ok(())
}

#[test]
fn borrowed_rail_check_waits_for_the_real_supplier() -> Result<()> {
    let axis = Axis::from_panel("source", AxisRef::X);
    let plot = Plot::drawing()
        .component_with(Ticks::minor(&axis), ComponentOptions::side(AxisSide::Top))?;
    let full = plot.get_recipe()?;
    full.build()?;
    assert!(full.check().unwrap_err().to_string().contains("Plot rail"));
    let source = Plot::drawing().axes([AxisRef::X])?.x_limits(0., 4.);
    let check = |supplier: Plot<crate::kind::Drawing>| {
        Canvas::grid(1, 2)?
            .panel(0, 0, &plot)?
            .panel(0, 1, supplier)?
            .name_panel(0, 1, "source")?
            .get_recipe()?
            .check()
    };
    check(source.clone().x_minor_ticks(MinorTicks::positions([2.])?))?;
    assert!(check(source.clone()).is_err());

    let placed = Plot::drawing().component(crate::composition::Placement::at(
        Ticks::minor(&axis),
        (4., 5.),
    )?)?;
    assert!(placed.get_recipe()?.check().is_err());
    let nested = |supplier: Plot<crate::kind::Drawing>| {
        let group = Canvas::grid(1, 2)?
            .panel(0, 0, &placed)?
            .panel(0, 1, supplier)?
            .name_panel(0, 1, "source")?;
        Canvas::grid(1, 2)?
            .panel(0, 0, group)?
            .panel(0, 1, &source)?
            .name_panel(0, 1, "source")?
            .get_recipe()?
            .check()
    };
    nested(source.clone().x_minor_ticks(MinorTicks::positions([2.])?))?;
    assert!(nested(source.clone()).is_err());
    Ok(())
}

#[test]
fn legend_rail_roles_survive_rebinding_and_style() -> Result<()> {
    let asset=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12"><circle cx="5" cy="5" r="3"/></svg>"#)?;
    let key = LegendSymbol::image(&asset);
    let make = |name: &str, ink, side| {
        let mount = ComponentOptions::side(side);
        let symbol = LegendSymbol::line(ink);
        let entry = LegendEntry::new(name.to_owned(), symbol.clone());
        let group = LegendGroup::entries([entry])?;
        Plot::drawing()
            .component_with(Legend::groups([group.clone()])?, mount)?
            .component_with(group, mount)?
            .component_with(LegendEntry::new(name.to_owned(), key.clone()), mount)?
            .component_with(symbol, mount)
    };
    let ink = Color::rgb(10, 20, 30);
    let source = make("source", ink, AxisSide::Left)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rails.toml");
    source.recipe(&path)?;
    let full = Recipe::read(path)?;
    let binding = &full.bindings()[0];
    let role = "plot.components[2].guide.groups[0].entries[0].symbol[0].asset";
    assert_eq!(binding.requirements()[0].role(), role);
    let replacement=ImageAsset::from_svg_bytes(br#"<svg xmlns="http://www.w3.org/2000/svg" width="22" height="15"><rect width="14" height="9"/></svg>"#)?;
    let RecipeFigure::Drawing(plot) = full.build_with([(binding.name(), &replacement)])? else {
        panic!()
    };
    let items = plot.get_components();
    assert!(items.get(0).unwrap().get_legend().is_some());
    assert!(items.get(1).unwrap().get_legend_group().is_some());
    assert_eq!(
        items.get(2).unwrap().get_legend_entry(),
        Some(&LegendEntry::new(
            "source",
            LegendSymbol::image(&replacement)
        ))
    );
    assert!(items.get(3).unwrap().get_legend_symbol().is_some());
    assert_eq!(
        plot.get_recipe()?.bindings()[0].requirements()[0].role(),
        role
    );
    for style in [
        source.get_recipe_with_scope(PlotRecipeScope::Style)?,
        full.style()?,
    ] {
        assert!(style.bindings().is_empty());
        let mut wrong = Plot::drawing().component_with(
            items.get(1).unwrap(),
            ComponentOptions::side(AxisSide::Right),
        )?;
        let error = apply_plot_recipe(&mut wrong, &style)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("components[0]") && error.contains("role"),
            "{error}"
        );
        let mut receiver = make("receiver", Color::rgb(1, 2, 3), AxisSide::Right)?;
        apply_plot_recipe(&mut receiver, &style)?;
        let items = receiver.get_components();
        assert_eq!(
            items.get(1).unwrap().get_legend_group(),
            Some(&LegendGroup::entries([LegendEntry::new(
                "receiver",
                LegendSymbol::line(ink)
            )])?)
        );
        assert_eq!(
            items.get(3).unwrap().get_legend_symbol(),
            Some(&LegendSymbol::line(ink))
        );
        assert_eq!(items.get(3).unwrap().get_side(), Some(AxisSide::Right));
    }
    let callback = LegendSymbol::build(|| panic!("capture executed callback"));
    let plot = Plot::drawing().component_with(
        LegendEntry::new("label", callback),
        ComponentOptions::side(AxisSide::Left),
    )?;
    for scope in [PlotRecipeScope::Full, PlotRecipeScope::Style] {
        let error = plot.get_recipe_with_scope(scope).unwrap_err().to_string();
        assert!(
            error.contains("components[0].guide")
                && error.contains("symbol")
                && error.contains("callback"),
            "{error}"
        );
    }
    Ok(())
}
