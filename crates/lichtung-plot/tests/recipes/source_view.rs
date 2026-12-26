use lichtung_plot::{
    data::SourceRows,
    elements::{ElementQuery, ElementRole, LayerOrder, Overlay},
    layout::FacetSpec,
    recipe::{Bindings, Recipe, RecipeFigure},
    Canvas, CategoryValues, Element, Layer, NumericValues, Plot, Result,
};

fn picked(page: &Canvas, role: ElementRole) -> Result<Vec<Vec<usize>>> {
    Ok(page
        .render_for_picking()?
        .elements()
        .iter()
        .filter(|p| p.role() == role)
        .map(|p| {
            p.source_rows()
                .expect("visible record has an ID")
                .as_slice()
                .to_vec()
        })
        .collect())
}

#[test]
fn detached_split_uses_its_own_keys_after_rows_move() -> Result<()> {
    let v = |name, value| NumericValues::new(name, [value; 3]);
    let layer = Layer::new([Element::segment_template()])
        .endpoints(v("x0", 1.), v("y0", 1.), v("x1", 2.), v("y1", 2.))?
        .source_rows(SourceRows::new([71, 83, 95])?)?;
    let source = Plot::scatter(v("x", 1.), v("y", 2.))
        .facet(FacetSpec::column(CategoryValues::new(
            "facet",
            ["a", "b", "a"],
        )?))
        .add_with(
            layer,
            Overlay::split(CategoryValues::new("track", ["b", "a", "a"])?).name("track"),
        )?;
    let installed = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])?
        .overlay_with(source, Overlay::default().source_view("b"))?;
    let root = installed.element_ref("track")?;
    let leaf = installed.element_ref(ElementQuery::children(&root))?;
    let snapshot = installed.read_element(&root)?;
    let old = snapshot.get_layer().unwrap();
    let rewritten = old.clone().source_rows(SourceRows::new([101, 102, 103])?)?;
    for (layer, expected) in [(rewritten, 101), (old.clone(), 71)] {
        let page = Canvas::grid(1, 1)?.panel(0, 0, layer)?;
        assert_eq!(picked(&page, ElementRole::Segment)?, [vec![expected]]);
    }
    let rebound = |full: &Recipe| -> Result<RecipeFigure> {
        let mut inputs = Bindings::new();
        for binding in full.bindings() {
            let field = binding.requirements()[0].role().rsplit('.').next().unwrap();
            inputs = match field {
                "x0" | "y0" => inputs.bind(binding.name(), NumericValues::new(field, [1.; 3]))?,
                "x1" | "y1" => inputs.bind(binding.name(), NumericValues::new(field, [2.; 3]))?,
                "source_rows" => inputs.bind(binding.name(), SourceRows::new([83, 71, 95])?)?,
                "split" => inputs.bind(
                    binding.name(),
                    CategoryValues::new("track", ["a", "a", "b"])?,
                )?,
                _ => panic!("unrelated input {field}"),
            };
        }
        full.build_with(&inputs)
    };
    for item in [&root, &leaf] {
        let page = Canvas::grid(1, 1)?.panel(0, 0, installed.read_element(item)?)?;
        assert_eq!(picked(&page, ElementRole::Segment)?, [vec![71]]);
        let full = page.get_recipe()?;
        let RecipeFigure::Canvas(rebuilt) = rebound(&full)? else {
            panic!("Canvas")
        };
        assert_eq!(picked(&rebuilt, ElementRole::Segment)?, [vec![95]]);
        assert_eq!(picked(&page, ElementRole::Segment)?, [vec![71]]);
    }
    let host = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])?
        .add_named(Element::text("other"), "other")?
        .add_named(installed.read_element(&root)?, "again")?;
    let remounted = host.clone().move_elements(
        [host.element_ref("again")?],
        LayerOrder::before(host.element_ref("other")?),
    )?;
    let RecipeFigure::Drawing(plot) = rebound(&remounted.get_recipe()?)? else {
        panic!("Drawing")
    };
    let track = plot.element_ref("again")?;
    let frame = plot.render_for_picking()?;
    let drawn: Vec<_> = frame
        .elements()
        .iter()
        .filter(|p| p.role() == ElementRole::Segment)
        .map(|p| p.source_rows().unwrap().as_slice())
        .collect();
    assert_eq!(drawn, [&[95][..]]);
    assert!(plot.element_info(&track.row_id(83)).is_err());
    let replaced = plot
        .clone()
        .replace_element(&track, Layer::new([Element::text("new")]))?;
    assert!(replaced.get_recipe()?.bindings().is_empty());
    assert_eq!(plot.get_recipe()?.bindings().len(), 6);
    Ok(())
}

#[test]
fn primary_view_survives_read_element_and_remount() -> Result<()> {
    let source = Plot::scatter(
        NumericValues::new("x", [1., 1.]),
        NumericValues::new("y", [2., 2.]),
    )
    .source_rows(SourceRows::new([7, 8])?)
    .facet(FacetSpec::column(CategoryValues::new("site", ["a", "b"])?));
    let plot = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])?
        .overlay_with(source, Overlay::default().source_view("b").name("dots"))?;
    let root = plot.element_ref("dots")?;
    let child = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    let host = Plot::drawing().axes([
        lichtung_plot::coordinates::AxisRef::X,
        lichtung_plot::coordinates::AxisRef::Y,
    ])?;
    let remounted = host.add_with(plot.read_element(&root)?, Overlay::default().name("again"))?;
    let again = remounted.element_ref("again")?;
    for item in [&root, &child] {
        let page = Canvas::grid(1, 1)?.panel(
            0,
            0,
            if item == &root {
                remounted.read_element(&again)?
            } else {
                plot.read_element(item)?
            },
        )?;
        assert_eq!(picked(&page, ElementRole::Point)?, [vec![8]]);
        let full = page.get_recipe()?;
        let mut inputs = Bindings::new();
        for binding in full.bindings() {
            let field = binding.requirements()[0].role().rsplit('.').next().unwrap();
            inputs = match field {
                "x" => inputs.bind(binding.name(), NumericValues::new("x", [1.; 3]))?,
                "y" => inputs.bind(binding.name(), NumericValues::new("y", [2.; 3]))?,
                "source_rows" => inputs.bind(binding.name(), SourceRows::new([9, 7, 8])?)?,
                "column" | "split" => inputs.bind(
                    binding.name(),
                    CategoryValues::new("site", ["b", "a", "a"])?,
                )?,
                _ => panic!("unexpected role {field}"),
            };
        }
        let RecipeFigure::Canvas(rebuilt) = full.build_with(&inputs)? else {
            panic!("Canvas")
        };
        assert_eq!(picked(&rebuilt, ElementRole::Point)?, [vec![9]]);
        let RecipeFigure::Canvas(again) = rebuilt.get_recipe()?.build_with(&inputs)? else {
            panic!("Canvas")
        };
        assert_eq!(picked(&again, ElementRole::Point)?, [vec![9]]);
        assert_eq!(picked(&page, ElementRole::Point)?, [vec![8]]);
    }
    Ok(())
}

#[test]
fn nested_view_intersects_independent_site_columns() -> Result<()> {
    use lichtung_plot::data::{BindingSelector, DataSourceInfo, DataSourceRef};
    let source = DataSourceRef::capture();
    let info = |name: &str, i| {
        DataSourceInfo::selected(
            source.clone(),
            BindingSelector::Key(name.into()),
            Some(vec![name.into()]),
            vec![i],
            vec![3, 4],
            vec![3],
        )
    };
    let v = |name| NumericValues::new(name, [1.; 3]);
    let sites = || CategoryValues::new("site", ["a", "b", "b"]);
    let inner = Plot::scatter(
        v("x").with_source(info("x", 0))?,
        v("y").with_source(info("y", 1))?,
    )
    .source_rows(SourceRows::new([11, 22, 33])?.with_source(info("id", 2))?)
    .facet(FacetSpec::column(sites()?.with_source(info("site", 3))?));
    let outer = Plot::scatter(v("x"), v("y"))
        .facet(FacetSpec::column(sites()?))
        .overlay_with(
            inner,
            Overlay::split(sites()?).source_view("b").name("inner"),
        )?;
    let plot = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])?
        .overlay_with(outer, Overlay::default().source_view("b"))?;
    let root = plot.element_ref("inner")?;
    let child = plot.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    for item in [&root, &child] {
        let page = Canvas::grid(1, 1)?.panel(0, 0, plot.read_element(item)?)?;
        let full = page.get_recipe()?;
        let table = Bindings::new()
            .bind("x", v("x"))?
            .bind("y", v("y"))?
            .bind("site", CategoryValues::new("site", ["b", "a", "b"])?)?
            .bind("id", SourceRows::new([44, 33, 22])?)?;
        assert_eq!(full.bindings().len(), 2);
        let mut inputs = Bindings::new();
        for binding in full.bindings() {
            inputs = match binding.requirements().len() {
                4 => inputs.bind(binding.name(), &table)?,
                1 => inputs.bind(
                    binding.name(),
                    CategoryValues::new("site", ["b", "b", "a"])?,
                )?,
                _ => panic!("unexpected site owner"),
            };
        }
        let RecipeFigure::Canvas(rebuilt) = full.build_with(&inputs)? else {
            panic!("Canvas")
        };
        assert_eq!(picked(&rebuilt, ElementRole::Point)?, [vec![44]]);
        let RecipeFigure::Canvas(again) = rebuilt.get_recipe()?.build_with(&inputs)? else {
            panic!("Canvas")
        };
        assert_eq!(picked(&again, ElementRole::Point)?, [vec![44]]);
        assert_eq!(picked(&page, ElementRole::Point)?, [vec![22], vec![33]]);
    }
    Ok(())
}

#[test]
fn detached_line_path_rebinds_grid_keys_before_carrier_validation() -> Result<()> {
    use lichtung_plot::layout::FacetCell;
    let x = || NumericValues::new("x", [0., 1., 1., 0.]);
    let y = || NumericValues::new("y", [1., 1., 2., 2.]);
    let row = || CategoryValues::new("row", ["a", "a", "b", "b"]);
    let col = || CategoryValues::new("column", ["u", "v", "u", "v"]);
    let source = Plot::line(x(), y())
        .facet(FacetSpec::grid(row()?, col()?)?)
        .overlay_with(
            Plot::line_path(x(), y()),
            Overlay::split_grid(row()?, CategoryValues::new("column", ["u", "u", "v", "v"])?)
                .name("road"),
        )?;
    let host = || {
        Plot::line(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [0., 3.]),
        )
    };
    let plot = host().overlay_with(
        source,
        Overlay::default().source_view(FacetCell::grid("b", "v")),
    )?;
    let road = plot.element_ref("road")?;
    let leaf = plot.element_ref(ElementQuery::children(&road).role(ElementRole::Line))?;
    for item in [&road, &leaf] {
        let attached = host().add_named(plot.read_element(item)?, "route")?;
        let route = attached.element_ref("route")?;
        let attached = attached.add_named(Element::pathtext(route, "N").upright(false), "name")?;
        let direction = |plot: &Plot<lichtung_plot::kind::Line>| -> Result<f64> {
            Ok(plot
                .render()?
                .text_metrics(plot.element_ref("name")?)?
                .path()
                .unwrap()
                .tangent()
                .0)
        };
        assert!(direction(&attached)? < -0.99);
        let orphan = attached.read_element(&attached.element_ref("name")?)?;
        let err = host()
            .add_named(orphan, "label")
            .err()
            .expect("missing carrier")
            .to_string();
        assert!(err.contains("carrier"), "{err}");
        let full = attached.get_recipe()?;
        let mut inputs = Bindings::new();
        for binding in full.bindings() {
            let role = binding.requirements()[0].role();
            let added = role.contains("added_layers");
            inputs = match role.rsplit('.').next().unwrap() {
                "x" if added => inputs.bind(binding.name(), x())?,
                "y" if added => inputs.bind(binding.name(), y())?,
                "x" => inputs.bind(binding.name(), NumericValues::new("x", [0., 1.]))?,
                "y" => inputs.bind(binding.name(), NumericValues::new("y", [0., 3.]))?,
                "split" => inputs.bind(
                    binding.name(),
                    CategoryValues::new("row", ["b", "b", "a", "b"])?,
                )?,
                "split_col" => inputs.bind(
                    binding.name(),
                    CategoryValues::new("column", ["v", "v", "v", "u"])?,
                )?,
                _ => panic!("unexpected {role}"),
            };
        }
        let RecipeFigure::Line(rebuilt) = full.build_with(&inputs)? else {
            panic!("Line")
        };
        assert!(direction(&rebuilt)? > 0.99);
        let RecipeFigure::Line(again) = rebuilt.get_recipe()?.build_with(&inputs)? else {
            panic!("Line")
        };
        assert!(direction(&again)? > 0.99);
        assert!(direction(&attached)? < -0.99);
    }
    Ok(())
}

#[test]
fn detached_label_collection_uses_the_rebound_facet() -> Result<()> {
    use lichtung_plot::{elements::PointLabels, output::Format};
    let source = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::new("y", [2., 1.]),
    )
    .labels_at(["first", "second"], PointLabels::default())?
    .facet(FacetSpec::column(CategoryValues::new("site", ["a", "b"])?));
    let plot = Plot::drawing()
        .axes([
            lichtung_plot::coordinates::AxisRef::X,
            lichtung_plot::coordinates::AxisRef::Y,
        ])?
        .overlay_with(source, Overlay::default().source_view("b").name("dots"))?;
    let root = plot.element_ref("dots")?;
    let labels = plot.element_ref(ElementQuery::children(&root).role(ElementRole::DataLabel))?;
    let page = Canvas::grid(1, 1)?.panel(0, 0, plot.read_element(&labels)?)?;
    let labels = |page: &Canvas| -> Result<Vec<String>> {
        let svg = page.encode(Format::svg().preserve_text(true))?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(&svg).unwrap()).unwrap();
        Ok(doc
            .descendants()
            .filter(|n| n.has_tag_name("text"))
            .filter_map(|n| n.text())
            .filter(|x| matches!(*x, "first" | "second" | "retained" | "excluded"))
            .map(str::to_owned)
            .collect())
    };
    assert_eq!(labels(&page)?, ["second"]);
    let full = page.get_recipe()?;
    let mut inputs = Bindings::new();
    for binding in full.bindings() {
        let field = binding.requirements()[0].role().rsplit('.').next().unwrap();
        inputs = match field {
            "x" => inputs.bind(binding.name(), NumericValues::new("x", [1., 2.]))?,
            "y" => inputs.bind(binding.name(), NumericValues::new("y", [2., 1.]))?,
            "column" => inputs.bind(binding.name(), CategoryValues::new("site", ["b", "a"])?)?,
            "values" => inputs.bind(
                binding.name(),
                CategoryValues::new("labels", ["retained", "excluded"])?,
            )?,
            _ => panic!("unexpected role {field}"),
        };
    }
    let RecipeFigure::Canvas(rebuilt) = full.build_with(&inputs)? else {
        panic!("Canvas")
    };
    assert_eq!(labels(&rebuilt)?, ["retained"]);
    assert_eq!(labels(&page)?, ["second"]);
    Ok(())
}
