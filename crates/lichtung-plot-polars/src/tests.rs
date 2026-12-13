use std::error::Error as _;

use polars_core::prelude::*;

use crate::{category, numeric, provenance, AdapterError as Error};

#[test]
fn numeric_chunks_and_sliced_validity_preserve_null_nan_and_signed_zero() {
    let mut series = Series::new("measured".into(), [Some(99.0), Some(-0.0), None]);
    series
        .append(&Series::new(
            "measured".into(),
            [Some(f64::NAN), Some(f64::INFINITY), Some(5.0)],
        ))
        .unwrap();
    let column = series.slice(1, 4).into_column();
    assert_eq!(column.as_materialized_series().n_chunks(), 2);
    let values = numeric::values(&column).unwrap();
    assert_eq!(values.len(), 4);
    assert_eq!(values[0].unwrap().to_bits(), (-0.0_f64).to_bits());
    assert!(values[1].is_none());
    assert!(values[2].unwrap().is_nan());
    assert_eq!(values[3].unwrap().to_bits(), f64::INFINITY.to_bits());
}

#[test]
fn categorical_and_enum_decode_observations_not_codes_or_unobserved_levels() {
    let strings = Series::new(
        "raw group".into(),
        [Some(" B "), None, Some("é"), Some(" B ")],
    );
    let categories = Categories::new(
        "adapter identities".into(),
        "lichtung-plot tests".into(),
        CategoricalPhysical::U8,
    );
    let categorical = strings
        .strict_cast(&DataType::from_categories(categories))
        .unwrap()
        .into_column();
    let levels = FrozenCategories::new(["unused", "é", " B "]).unwrap();
    let enumeration = strings
        .strict_cast(&DataType::from_frozen_categories(levels))
        .unwrap()
        .into_column();
    let expected = vec![
        Some(" B ".into()),
        None,
        Some("é".into()),
        Some(" B ".into()),
    ];
    assert_eq!(category::values(&categorical).unwrap(), expected);
    assert_eq!(category::values(&enumeration).unwrap(), expected);
    let owned = category::values(&strings.into_column()).unwrap();
    drop(categorical);
    drop(enumeration);
    assert_eq!(owned, expected);
}

#[test]
fn provenance_is_exact_and_never_accepts_numeric_coercion() {
    let column = Column::new("sample".into(), [9_007_199_254_740_993_u64, 42]);
    if usize::BITS > 53 {
        assert_eq!(
            provenance::ids(&column).unwrap()[0],
            usize::try_from(9_007_199_254_740_993_u64).unwrap()
        );
    }
    let negative = Column::new("sample".into(), [Some(10_i128), Some(-1), None]);
    assert!(matches!(
        provenance::source_rows(&negative),
        Err(Error::SourceRow { slot: 1, .. })
    ));
    assert!(matches!(
        provenance::source_rows(&negative.slice(2, 1)),
        Err(Error::SourceRow { slot: 0, .. })
    ));
    assert!(matches!(
        provenance::source_rows(&Column::new("too wide".into(), [u128::MAX])),
        Err(Error::SourceRow { slot: 0, .. })
    ));
    assert!(matches!(
        provenance::source_rows(&Column::new("float".into(), [1.0])),
        Err(Error::UnsupportedDtype { .. })
    ));
    let duplicate = provenance::source_rows(&Column::new("sample".into(), [4, 4])).unwrap_err();
    assert!(duplicate.source().is_some());
    assert!(duplicate.to_string().contains("duplicate 4"));
}

#[test]
fn empty_semantic_dtypes_are_rejected_before_physical_materialization() {
    let date = Column::new_empty("date".into(), &DataType::Date);
    assert!(matches!(
        numeric::numeric(&date),
        Err(Error::UnsupportedDtype {
            dtype: DataType::Date,
            ..
        })
    ));
    let nested = Column::new_empty("nested".into(), &DataType::List(Box::new(DataType::Int64)));
    assert!(matches!(
        category::categories(&nested),
        Err(Error::UnsupportedDtype { .. })
    ));
    let null_id = Column::new_empty("unknown ID".into(), &DataType::Null);
    assert!(matches!(
        provenance::source_rows(&null_id),
        Err(Error::UnsupportedDtype { .. })
    ));
}

#[test]
fn polars_component_color_wide_and_layer_adapter_preserve_table_selectors_and_rebind() {
    use crate::data::DataRole;
    use crate::elements::{Element, Layer, LayerAdapter, LayerSlot};
    use crate::scales::{ColorChannel, ColorLut, ComponentColorScale};

    let scale = ComponentColorScale::table(ColorLut::from_rgb8(1, 1, &[0; 3]).unwrap()).unwrap();
    let frame = df!(
        "x" => [1., 2.], "a" => [3., 4.], "b" => [5., 6.],
        "u" => [7., 8.], "v" => [9., 10.]
    )
    .unwrap();
    let scatter = crate::Scatter::from_data(&frame, "x", ["a", "b"])
        .unwrap()
        .point_color_components(["u", "v"], scale.clone())
        .unwrap();
    assert_eq!(scatter.get_recipe().unwrap().bindings().len(), 1);

    // Reattach the very same frame, then replace only the new lookup's data.
    let (native, metadata) = scatter.into_parts();
    let scatter = crate::Scatter::from_parts_with_data(native, metadata, &frame)
        .point_color_components(["u", "v"], scale.clone())
        .unwrap();
    let colors = df!("v" => [20., 40.], "u" => [10., 30.]).unwrap();
    let recipe = scatter.get_recipe().unwrap();
    let crate::recipe::RecipeFigure::Scatter(rebuilt) = recipe
        .build_with([("data", &frame), ("data_2", &colors)])
        .unwrap()
    else {
        panic!("expected scatter");
    };
    let primary = rebuilt
        .read_element(&rebuilt.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let Some(ColorChannel::Components { values, .. }) = primary.properties().point_color().unwrap()
    else {
        panic!("expected rebound components");
    };
    assert_eq!(
        values[0].iter().collect::<Vec<_>>(),
        [10., 10., 30., 30.].map(Some)
    );
    assert_eq!(
        values[1].iter().collect::<Vec<_>>(),
        [20., 20., 40., 40.].map(Some)
    );

    // A single component call captures both fields together, after the x capture.
    let layer = LayerAdapter::from_data(&frame, Layer::new([Element::point()]))
        .unwrap()
        .x("x")
        .unwrap()
        .point_color_components(["v", "u"], scale)
        .unwrap();
    let Some(ColorChannel::Components { values, .. }) = layer.properties().point_color().unwrap()
    else {
        panic!("expected layer components");
    };
    let x = layer.numeric(DataRole::X).unwrap();
    let batch = values[0].get_source().reference();
    assert!(batch.same_source(x.get_source().reference()));
    assert_eq!(batch, values[1].get_source().reference());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end Polars authored layer temporal and channels recipe rebind test"
)]
fn polars_authored_layer_temporal_and_channels_recipe_rebind() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::data::DataRole;
    use lichtung_plot::elements::{Element, Layer, LayerSlot};
    use lichtung_plot::recipe::RecipeFigure;
    use lichtung_plot::scales::{SizeScale, WidthScale};
    use lichtung_plot::Plot;
    use polars_core::prelude::{DataFrame, DataType, IntoColumn, Series, TimeUnit, TimeZone};

    let t0 = 1_800_000_000_000_000_000_i64;
    let t_col = Series::new("t".into(), &[t0, t0 + 1])
        .cast(&DataType::Datetime(
            TimeUnit::Nanoseconds,
            Some(TimeZone::UTC),
        ))
        .unwrap()
        .into_column();
    let d_col = Series::new("day".into(), &[20_089_i32, 20_090])
        .cast(&DataType::Date)
        .unwrap()
        .into_column();
    let dur_col = Series::new("dur".into(), &[500_i64, 1_500])
        .cast(&DataType::Duration(TimeUnit::Microseconds))
        .unwrap()
        .into_column();
    let df1 = DataFrame::new_infer_height(vec![
        t_col,
        d_col,
        dur_col,
        Series::new("y".into(), &[1.0_f64, 4.0]).into_column(),
        Series::new("id".into(), &[10_u64, 20]).into_column(),
        Series::new("site".into(), &["A", "B"]).into_column(),
        Series::new("sz".into(), &[2.0_f64, 6.0]).into_column(),
        Series::new("lw".into(), &[1.0_f64, 3.0]).into_column(),
    ])
    .unwrap();

    let layer = crate::elements::LayerAdapter::from_data(&df1, Layer::new([Element::point()]))
        .unwrap()
        .x("t")
        .unwrap()
        .y("y")
        .unwrap()
        .source_rows("id")
        .unwrap()
        .hue("site")
        .unwrap()
        .point_size("sz", SizeScale::area(3.0, 9.0).unwrap())
        .unwrap()
        .line_width("lw", WidthScale::linear(1.0, 4.0).unwrap())
        .unwrap();
    let plot1 = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(layer)
        .unwrap();
    let rec = plot1.get_recipe().unwrap();
    assert_eq!(rec.bindings().len(), 1);
    assert_eq!(rec.bindings()[0].name(), "layer_0_data");

    // Rebind against a reordered Polars DataFrame with shifted exact 1ns timestamps.
    let df2 = DataFrame::new_infer_height(vec![
        Series::new("y".into(), &[9.0_f64, 2.0]).into_column(),
        Series::new("lw".into(), &[3.0_f64, 1.0]).into_column(),
        Series::new("site".into(), &["B", "A"]).into_column(),
        Series::new("id".into(), &[20_u64, 10]).into_column(),
        Series::new("sz".into(), &[8.0_f64, 3.0]).into_column(),
        Series::new("t".into(), &[t0 + 10_000, t0 + 10_001])
            .cast(&DataType::Datetime(
                TimeUnit::Nanoseconds,
                Some(TimeZone::UTC),
            ))
            .unwrap()
            .into_column(),
        Series::new("day".into(), &[20_100_i32, 20_105])
            .cast(&DataType::Date)
            .unwrap()
            .into_column(),
        Series::new("dur".into(), &[2_500_i64, 4_500])
            .cast(&DataType::Duration(TimeUnit::Microseconds))
            .unwrap()
            .into_column(),
    ])
    .unwrap();
    let RecipeFigure::Drawing(rebuilt) = rec.build_with([("layer_0_data", &df2)]).unwrap() else {
        panic!("expected drawing");
    };
    let read_layer = rebuilt
        .read_element(&rebuilt.element_ref(LayerSlot::Added(0)).unwrap())
        .unwrap();
    let y = read_layer.values(DataRole::Y).unwrap();
    assert_eq!(
        y.source_rows().unwrap(),
        &crate::data::SourceRows::new([20, 10]).unwrap()
    );
    let y = y.numeric().unwrap();
    assert_eq!(y.field_key(), Some(&"y".into()));
    assert_eq!(y.iter().collect::<Vec<_>>(), [Some(9.), Some(2.)]);
    let hue = read_layer.category(DataRole::Hue).unwrap();
    assert_eq!(hue.iter().collect::<Vec<_>>(), [Some("B"), Some("A")]);
    let sizes = read_layer.numeric(DataRole::PointSize).unwrap();
    let widths = read_layer.numeric(DataRole::LineWidth).unwrap();
    assert_eq!(sizes.iter().flatten().collect::<Vec<_>>(), [8., 3.]);
    assert_eq!(widths.iter().flatten().collect::<Vec<_>>(), [3., 1.]);
    let x_axis = read_layer.axis(DataRole::X).unwrap();
    let inst = x_axis.get_instant().unwrap();
    assert_eq!(
        inst.get(0).flatten().unwrap().unix_ns(),
        i128::from(t0 + 10_000)
    );
    assert_eq!(
        inst.get(1).flatten().unwrap().unix_ns(),
        i128::from(t0 + 10_001)
    );

    // Date and Duration columns also rebind via Polars recipe_column; naive Datetime fails.
    let dd_plot = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .add(
            crate::elements::LayerAdapter::from_data(&df1, Layer::new([Element::point()]))
                .unwrap()
                .x("day")
                .unwrap()
                .y("dur")
                .unwrap(),
        )
        .unwrap();
    let RecipeFigure::Drawing(rebuilt) = dd_plot
        .get_recipe()
        .unwrap()
        .build_with([("layer_0_data", &df2)])
        .unwrap()
    else {
        panic!("expected drawing");
    };
    let layer = rebuilt
        .read_element(&rebuilt.element_ref(LayerSlot::Added(0)).unwrap())
        .unwrap();
    let dates = layer.axis(DataRole::X).unwrap();
    let durations = layer.axis(DataRole::Y).unwrap();
    let date = dates.get_date().unwrap().get(0).flatten().unwrap();
    let duration = durations.get_duration().unwrap().get(1).flatten().unwrap();
    assert_eq!(date.days_since_epoch(), 20_100);
    assert_eq!(duration.nanoseconds(), 4_500_000);

    let naive = Series::new("t".into(), &[t0, t0 + 1])
        .cast(&DataType::Datetime(TimeUnit::Nanoseconds, None))
        .unwrap()
        .into_column();
    assert!(crate::recipe_column(&naive).is_err());
}

#[test]
fn pixel_data_components_shared_binding_and_wide_temporal_scatter_line_rebind() {
    use lichtung_plot::{
        data::DataRole,
        elements::{Element, ElementKind, ElementQuery, LayerSlot, PixelData},
        output::Format,
        recipe::RecipeFigure,
        scales::ComponentColorScale,
        Color, Plot,
    };

    let df1 = df!("r0"=>[0.,0.4],"r1"=>[0.6,1.],"g0"=>[1.,0.5],"g1"=>[0.2,0.8]).unwrap();
    let df2 = df!("g1"=>[0.9,0.1],"r0"=>[0.8,0.2],"g0"=>[0.3,0.7],"r1"=>[0.1,0.9]).unwrap();
    let scale = ComponentColorScale::table(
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
        .unwrap(),
    )
    .unwrap();
    let pixels =
        crate::elements::pixel_data_components(&df1, [["r0", "r1"], ["g0", "g1"]], scale).unwrap();
    let PixelData::Components { components, .. } = &pixels else {
        panic!("expected captured grids");
    };
    assert_eq!(components[0], [0., 0.6, 0.4, 1.].map(Some));
    let plot = Plot::drawing().add(Element::image(pixels)).unwrap();
    let recipe = plot.get_recipe().unwrap();
    let [shared] = recipe.bindings() else {
        panic!("both component grids must bind to one frame");
    };
    let RecipeFigure::Drawing(rebuilt) = recipe.build_with([(shared.name(), &df2)]).unwrap() else {
        panic!("expected drawing");
    };
    let layer = rebuilt.element_ref(LayerSlot::Added(0)).unwrap();
    let child = rebuilt.element_ref(ElementQuery::children(&layer)).unwrap();
    let image = rebuilt.read_element(&child).unwrap();
    let ElementKind::PixelImage {
        pixels: PixelData::Components { components, .. },
    } = image.get_element().unwrap().kind()
    else {
        panic!("expected component grids");
    };
    assert_eq!(components[0], [0.8, 0.1, 0.2, 0.9].map(Some));
    assert_eq!(components[1], [0.3, 0.9, 0.7, 0.1].map(Some));

    // Repeat exact instants by observation, not by variable.
    let t0 = 1_800_000_000_000_000_000_i64;
    let time = |start: i64| {
        Int64Chunked::new("t".into(), [start, start + 1])
            .into_datetime(TimeUnit::Nanoseconds, Some(TimeZone::UTC))
            .into_column()
    };
    let rain = Column::new("rain_rate".into(), [1., 2.]);
    let wind = Column::new("wind_speed".into(), [3., 4.]);
    let frame = DataFrame::new(2, vec![time(t0), rain.clone(), wind.clone()]).unwrap();
    let fields = ["rain_rate", "wind_speed"];
    let scatter = crate::Scatter::from_data(&frame, "t", fields).unwrap();
    let x = scatter.data(DataRole::X).unwrap().axis().unwrap();
    let times = x.get_instant().unwrap();
    assert_eq!(
        times
            .iter()
            .map(|t| t.unwrap().unix_ns())
            .collect::<Vec<_>>(),
        [t0, t0, t0 + 1, t0 + 1].map(i128::from)
    );

    let line = crate::Line::from_data(&frame, "t", fields).unwrap();
    let recipe = line.get_recipe().unwrap();
    assert_eq!(recipe.bindings().len(), 1);
    let updated = DataFrame::new(2, vec![wind, time(t0 + 100), rain]).unwrap();
    let RecipeFigure::Line(rebuilt) = recipe.build_with([("data", &updated)]).unwrap() else {
        panic!("expected line");
    };
    let x = rebuilt.data(DataRole::X).unwrap().axis().unwrap();
    let times = x.get_instant().unwrap();
    assert_eq!(
        times.get(2).flatten().unwrap().unix_ns(),
        i128::from(t0 + 101)
    );
    let group = rebuilt.data(DataRole::Group).unwrap().category().unwrap();
    assert_eq!(group.levels(), fields);
    // Ordinary named variables must not acquire verbatim labels on rebuild.
    let svg = rebuilt.encode(Format::svg().preserve_text(true)).unwrap();
    let text = std::str::from_utf8(&svg).unwrap();
    assert!(text.contains("Rain rate") && text.contains("Wind speed"));
}
