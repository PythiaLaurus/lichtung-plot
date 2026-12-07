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
fn polars_temporal_columns_bind_and_reject_naive_datetime() {
    use polars_core::prelude::*;

    let days = Int32Chunked::new("day".into(), [19_723, 19_754, 19_783])
        .into_date()
        .into_column();
    let a = Column::new("a".into(), [1.0_f64, 2.0, 3.0]);
    let b = Column::new("b".into(), [3.0_f64, 2.0, 1.0]);
    let frame = DataFrame::new_infer_height(vec![days, a, b]).unwrap();
    let plot = crate::Line::from_data(&frame, "day", ["a", "b"])
        .unwrap()
        .x_tick_generation(lichtung_plot::coordinates::TimeTicks::calendar(
            lichtung_plot::coordinates::CalendarUnit::Month,
        ));
    plot.size(640, 360).render().unwrap();

    let naive = Int64Chunked::new("ts".into(), [0_i64, 1_000_000_000])
        .into_datetime(TimeUnit::Nanoseconds, None)
        .into_column();
    let y = Column::new("y".into(), [1.0_f64, 2.0]);
    assert!(crate::Scatter::new(&naive, &y).is_err());

    let aware = Int64Chunked::new("ts".into(), [0_i64, 1_000_000_000])
        .into_datetime(
            TimeUnit::Nanoseconds,
            Some(polars_core::datatypes::TimeZone::UTC),
        )
        .into_column();
    crate::Scatter::new(&aware, &y)
        .unwrap()
        .size(600, 320)
        .render()
        .unwrap();

    let dur = Int64Chunked::new("elapsed".into(), [0_i64, 500])
        .into_duration(TimeUnit::Milliseconds)
        .into_column();
    crate::Scatter::new(&dur, &y)
        .unwrap()
        .size(600, 320)
        .render()
        .unwrap();
}

#[test]
fn polars_unified_edit_elements_and_native_setters() {
    use lichtung_plot::elements::{ElementEdit, ElementQuery, ElementRole};
    use lichtung_plot::output::Format;
    use lichtung_plot::scales::{AlphaEncoding, AlphaValues, ColorChannel};
    use lichtung_plot::Color;

    let x = Column::new("x".into(), [0.0_f64, 1.0, 2.0]);
    let y = Column::new("y".into(), [1.0_f64, 2.0, 3.0]);
    let sc = crate::Scatter::new(&x, &y).unwrap().size(320, 220);
    let root = sc.element_ref(ElementQuery::root()).unwrap();
    let pt = sc
        .element_ref(ElementQuery::children(&root).role(ElementRole::Point))
        .unwrap();

    let obs = AlphaEncoding::observations(AlphaValues::new("a", [0.1, 0.5, 0.9]).unwrap());
    let edited = sc
        .clone()
        .edit_elements([pt.clone()], [ElementEdit::point_alpha(Some(obs.clone()))])
        .unwrap();
    assert_eq!(edited.get_point_alpha(), &obs);
    let svg = String::from_utf8(edited.encode(Format::svg()).unwrap().to_vec()).unwrap();
    assert!(svg.contains("fill-opacity=\"0.1\"") && svg.contains("fill-opacity=\"0.9\""));

    let recolored = sc
        .clone()
        .edit_elements(
            [pt.clone()],
            [ElementEdit::point_color_fixed(Color::rgb(255, 0, 0))],
        )
        .unwrap()
        .point_color(ColorChannel::fixed(Color::rgb(0, 0, 255)));
    let svg_blue = String::from_utf8(recolored.encode(Format::svg()).unwrap().to_vec()).unwrap();
    assert!(svg_blue.contains("#0000FF") || svg_blue.contains("rgb(0,0,255)"));
    assert!(!svg_blue.contains("#FF0000"));

    let bad = AlphaEncoding::observations(AlphaValues::new("bad", [0.1, 0.5]).unwrap());
    assert!(sc
        .edit_elements(
            [pt],
            [
                ElementEdit::point_size(19.0).unwrap(),
                ElementEdit::point_alpha(Some(bad)),
            ],
        )
        .is_err());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "verifies single-table rebind, direct Series independence, wide row scope, and LayerAdapter selectors"
)]
fn polars_component_color_wide_and_layer_adapter_preserve_table_selectors_and_rebind() {
    use crate::data::{BindingSelector, DataRole, RawKey};
    use crate::elements::{Element, Layer, LayerAdapter};
    use crate::output::Format;
    use crate::scales::{
        ColorChannel, ColorLut, ColorSpace, ComponentColorScale, SizeScale, TableSampling,
        WidthScale,
    };
    use crate::style::OpaqueColor;
    use polars_core::prelude::*;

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
    .unwrap();
    let scale = ComponentColorScale::table(lut)
        .unwrap()
        .sampling(TableSampling::Bilinear)
        .unwrap()
        .space(ColorSpace::Srgb)
        .unwrap();

    let df = df!(
        "x" => [1.0_f64, 2.0, 3.0],
        "y" => [1.0_f64, 2.0, 1.0],
        "y2" => [2.0_f64, 1.0, 3.0],
        "u" => [0.0_f64, 50.0, 100.0],
        "v" => [100.0_f64, 50.0, 0.0],
        "w" => [2.0_f64, 5.0, 8.0],
        "grp" => ["a", "b", "a"],
    )
    .unwrap();
    let p = crate::Scatter::from_data(&df, "x", "y")
        .unwrap()
        .point_color_components(["u", "v"], scale.clone())
        .unwrap()
        .point_size("w", SizeScale::default())
        .unwrap()
        .size(640, 420);
    let recipe = p.get_recipe().unwrap();
    assert_eq!(recipe.bindings().len(), 1);
    assert_eq!(recipe.bindings()[0].name(), "data");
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
    let same = recipe
        .build_with(&crate::recipe::Bindings::new().bind("data", &df).unwrap())
        .unwrap();
    let crate::recipe::RecipeFigure::Scatter(same) = same else {
        panic!("expected scatter");
    };
    assert_eq!(
        same.encode(Format::svg()).unwrap().as_ref(),
        p.encode(Format::svg()).unwrap().as_ref()
    );

    let reordered = df!(
        "v" => [0.0_f64, 2.0, 3.0],
        "w" => [9.0_f64, 4.0, 1.0],
        "x" => [1.0_f64, 2.0, 3.0],
        "u" => [2.0_f64, 3.0, 1.0],
        "y" => [1.0_f64, 2.0, 1.0],
    )
    .unwrap();
    let expected = crate::Scatter::from_data(&reordered, "x", "y")
        .unwrap()
        .point_color_components(["u", "v"], scale.clone())
        .unwrap()
        .point_size("w", SizeScale::default())
        .unwrap()
        .size(640, 420);
    let rebuilt = recipe
        .build_with(
            &crate::recipe::Bindings::new()
                .bind("data", &reordered)
                .unwrap(),
        )
        .unwrap();
    let crate::recipe::RecipeFigure::Scatter(rebuilt) = rebuilt else {
        panic!("expected scatter");
    };
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap().as_ref(),
        expected.encode(Format::svg()).unwrap().as_ref()
    );

    // Direct Series stay independent WHOLE bindings even when named like table columns.
    let s_u = Series::new("u".into(), [0.0_f64, 50.0, 100.0]);
    let s_v = Series::new("v".into(), [100.0_f64, 50.0, 0.0]);
    let direct_p = crate::Scatter::from_data(&df, "x", "y")
        .unwrap()
        .point_color_components([&s_u, &s_v], scale.clone())
        .unwrap();
    let direct_names: Vec<String> = direct_p
        .get_recipe()
        .unwrap()
        .bindings()
        .iter()
        .map(|b| b.name().to_owned())
        .collect();
    assert_eq!(direct_names, vec!["data", "point_color_0", "point_color_1"]);

    // Wide scatter & wide line bind row-scoped channels cleanly and rebind byte-identically.
    let wide_sc = crate::Scatter::from_data(&df, "x", ["y", "y2"])
        .unwrap()
        .point_color_components(["u", "v"], scale.clone())
        .unwrap()
        .size(640, 420);
    let wide_recipe = wide_sc.get_recipe().unwrap();
    assert_eq!(wide_recipe.bindings().len(), 1);
    let crate::recipe::RecipeFigure::Scatter(wide_rebuilt) = wide_recipe
        .build_with(&crate::recipe::Bindings::new().bind("data", &df).unwrap())
        .unwrap()
    else {
        panic!("expected scatter");
    };
    assert_eq!(
        wide_rebuilt.encode(Format::svg()).unwrap().as_ref(),
        wide_sc.encode(Format::svg()).unwrap().as_ref()
    );

    let wide_ln = crate::Line::from_data(&df, "x", ["y", "y2"])
        .unwrap()
        .line_width("w", WidthScale::default())
        .unwrap()
        .size(640, 420);
    assert_eq!(wide_ln.get_recipe().unwrap().bindings().len(), 1);

    // Re-attaching a second DataFrame via from_parts_with_data never merges into original `data`.
    let (native, meta) = crate::Scatter::from_data(&df, "x", "y")
        .unwrap()
        .into_parts();
    let separate = crate::PlotAdapter::from_parts_with_data(native, meta, &df)
        .point_color_components(["u", "v"], scale.clone())
        .unwrap();
    let sep_names: Vec<String> = separate
        .get_recipe()
        .unwrap()
        .bindings()
        .iter()
        .map(|b| b.name().to_owned())
        .collect();
    assert_eq!(sep_names, vec!["data", "data_2"]);

    // LayerAdapter::point_color_components preserves same logical source, shared batch, and raw keys.
    let la = LayerAdapter::from_data(&df, Layer::new([Element::point()]))
        .unwrap()
        .x("x")
        .unwrap()
        .y("y")
        .unwrap()
        .point_color_components(["u", "v"], scale)
        .unwrap();
    let x_src = la
        .axis(DataRole::X)
        .unwrap()
        .get_numeric()
        .unwrap()
        .get_source()
        .clone();
    let Some(ColorChannel::Components { values, .. }) = la.properties().point_color().unwrap()
    else {
        panic!("expected component color channel on LayerAdapter");
    };
    assert_eq!(values.len(), 2);
    assert_eq!(
        values[0].get_source().selector(),
        Some(&BindingSelector::Key(RawKey::from("u")))
    );
    assert_eq!(
        values[1].get_source().selector(),
        Some(&BindingSelector::Key(RawKey::from("v")))
    );
    assert!(values[0]
        .get_source()
        .reference()
        .same_source(x_src.reference()));
    assert_eq!(
        values[0].get_source().reference(),
        values[1].get_source().reference()
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end Polars authored layer temporal and channels recipe rebind test"
)]
fn polars_authored_layer_temporal_and_channels_recipe_rebind() {
    use lichtung_plot::coordinates::AxisRef;
    use lichtung_plot::data::DataRole;
    use lichtung_plot::elements::{Element, ElementQuery, ElementSnapshot, Layer, LayerSlot};
    use lichtung_plot::output::Format;
    use lichtung_plot::recipe::{Bindings, Recipe, RecipeFigure};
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
        .size(640, 400)
        .add(layer)
        .unwrap();
    let rec = plot1.get_recipe().unwrap();
    assert_eq!(rec.bindings().len(), 1);
    assert_eq!(rec.bindings()[0].name(), "layer_0_data");

    // Rebind against a reordered Polars DataFrame with shifted exact 1ns timestamps.
    let df2 = DataFrame::new_infer_height(vec![
        Series::new("lw".into(), &[3.0_f64, 1.0]).into_column(),
        Series::new("site".into(), &["B", "A"]).into_column(),
        Series::new("id".into(), &[20_u64, 10]).into_column(),
        Series::new("y".into(), &[9.0_f64, 2.0]).into_column(),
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
    let rec_path =
        std::env::temp_dir().join(format!("lichtung_polars_layer_{}.toml", std::process::id()));
    rec.write(&rec_path).unwrap();
    let reparsed = Recipe::read(&rec_path).unwrap();
    let _ = std::fs::remove_file(&rec_path);
    let RecipeFigure::Drawing(rebuilt) = reparsed
        .build_with(&Bindings::new().bind("layer_0_data", &df2).unwrap())
        .unwrap()
    else {
        panic!("expected drawing");
    };
    let fresh = Plot::drawing()
        .axes([AxisRef::X, AxisRef::Y])
        .unwrap()
        .size(640, 400)
        .add(
            crate::elements::LayerAdapter::from_data(&df2, Layer::new([Element::point()]))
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
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        rebuilt.encode(Format::svg()).unwrap().as_ref(),
        fresh.encode(Format::svg()).unwrap().as_ref()
    );
    let ElementSnapshot::Layer(read_layer) = rebuilt
        .read_element(
            &rebuilt
                .element_ref(ElementQuery::default().slot(LayerSlot::Added(0)))
                .unwrap(),
        )
        .unwrap()
    else {
        panic!("expected layer");
    };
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
    assert!(dd_plot
        .get_recipe()
        .unwrap()
        .build_with(&Bindings::new().bind("layer_0_data", &df2).unwrap())
        .is_ok());

    let naive = Series::new("t".into(), &[t0, t0 + 1])
        .cast(&DataType::Datetime(TimeUnit::Nanoseconds, None))
        .unwrap()
        .into_column();
    assert!(crate::recipe_column(&naive).is_err());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "verifies shared DataFrame PixelData components binding and wide temporal Scatter/Line rebind"
)]
fn pixel_data_components_shared_binding_and_wide_temporal_scatter_line_rebind() {
    use lichtung_plot::{
        elements::Element, output::Format, recipe::Bindings, scales::ComponentColorScale, Color,
        Plot,
    };

    // 1. pixel_data_components from ONE Polars DataFrame shares ONE single binding and survives column reorder.
    let df1 = DataFrame::new(
        2,
        vec![
            Series::new("r0".into(), &[0.0_f64, 0.4]).into_column(),
            Series::new("r1".into(), &[0.6_f64, 1.0]).into_column(),
            Series::new("g0".into(), &[1.0_f64, 0.5]).into_column(),
            Series::new("g1".into(), &[0.2_f64, 0.8]).into_column(),
        ],
    )
    .unwrap();
    let df2 = DataFrame::new(
        2,
        vec![
            Series::new("g1".into(), &[0.9_f64, 0.1]).into_column(),
            Series::new("r0".into(), &[0.8_f64, 0.2]).into_column(),
            Series::new("g0".into(), &[0.3_f64, 0.7]).into_column(),
            Series::new("r1".into(), &[0.1_f64, 0.9]).into_column(),
        ],
    )
    .unwrap();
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
    let pd1 =
        crate::elements::pixel_data_components(&df1, [["r0", "r1"], ["g0", "g1"]], scale.clone())
            .unwrap();
    let p_comp = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(pd1))
        .unwrap();
    let comp_rec = p_comp.get_recipe().unwrap();
    assert_eq!(comp_rec.bindings().len(), 1);
    let bname = comp_rec.bindings()[0].name().to_owned();
    let expected_comp = Plot::drawing()
        .size(120, 80)
        .x_limits(0.0, 2.0)
        .y_limits(0.0, 2.0)
        .add(Element::image(
            crate::elements::pixel_data_components(&df2, [["r0", "r1"], ["g0", "g1"]], scale)
                .unwrap(),
        ))
        .unwrap();
    assert_eq!(
        comp_rec
            .build_with(&Bindings::new().bind(&bname, &df2).unwrap())
            .unwrap()
            .encode(Format::png())
            .unwrap()
            .as_ref(),
        expected_comp.encode(Format::png()).unwrap().as_ref()
    );

    // 2. Wide temporal Scatter & Line with exact 1 ns tz-aware Datetime, Date, and Duration columns.
    let t0 = 1_800_000_000_000_000_000_i64;
    let make_temporal_df = |base_ns: i64, reorder: bool| {
        let utc = TimeZone::opt_try_new(Some(PlSmallStr::from("UTC"))).unwrap();
        let ts = Series::new("t".into(), &[base_ns, base_ns + 1])
            .cast(&DataType::Datetime(TimeUnit::Nanoseconds, utc))
            .unwrap()
            .into_column();
        let day = Series::new("day".into(), &[20_454_i32, 20_455])
            .cast(&DataType::Date)
            .unwrap()
            .into_column();
        let dur = Series::new("dur".into(), &[1_000_i64, 2_500])
            .cast(&DataType::Duration(TimeUnit::Milliseconds))
            .unwrap()
            .into_column();
        let a = Series::new("a".into(), &[1.0_f64, 2.0]).into_column();
        let b = Series::new("b".into(), &[3.0_f64, 4.0]).into_column();
        if reorder {
            DataFrame::new(2, vec![b, dur, ts, a, day]).unwrap()
        } else {
            DataFrame::new(2, vec![ts, day, dur, a, b]).unwrap()
        }
    };
    let tdf1 = make_temporal_df(t0, false);
    let tdf2 = make_temporal_df(t0 + 100, true);
    for col_name in ["t", "day", "dur"] {
        let sc = crate::Scatter::from_data(&tdf1, col_name, ["a", "b"])
            .unwrap()
            .size(640, 400);
        let sc_rec = sc.into_parts().0.get_recipe().unwrap();
        assert_eq!(sc_rec.bindings().len(), 1);
        let name = sc_rec.bindings()[0].name().to_owned();
        let expected_sc = crate::Scatter::from_data(&tdf2, col_name, ["a", "b"])
            .unwrap()
            .size(640, 400)
            .into_parts()
            .0;
        assert_eq!(
            sc_rec
                .build_with(&Bindings::new().bind(&name, &tdf2).unwrap())
                .unwrap()
                .encode(Format::svg())
                .unwrap()
                .as_ref(),
            expected_sc.encode(Format::svg()).unwrap().as_ref()
        );

        let ln = crate::Line::from_data(&tdf1, col_name, ["a", "b"])
            .unwrap()
            .size(640, 400);
        let ln_rec = ln.into_parts().0.get_recipe().unwrap();
        assert_eq!(ln_rec.bindings().len(), 1);
        let ln_name = ln_rec.bindings()[0].name().to_owned();
        let expected_ln = crate::Line::from_data(&tdf2, col_name, ["a", "b"])
            .unwrap()
            .size(640, 400)
            .into_parts()
            .0;
        assert_eq!(
            ln_rec
                .build_with(&Bindings::new().bind(&ln_name, &tdf2).unwrap())
                .unwrap()
                .encode(Format::svg())
                .unwrap()
                .as_ref(),
            expected_ln.encode(Format::svg()).unwrap().as_ref()
        );
    }
}
