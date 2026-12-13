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
#[expect(
    clippy::too_many_lines,
    reason = "verifies single-table rebind, direct Series independence, wide row scope, and LayerAdapter selectors"
)]
fn polars_component_color_wide_and_layer_adapter_preserve_table_selectors_and_rebind() {
    use crate::data::{BindingSelector, DataRole, RawKey};
    use crate::elements::{Element, Layer, LayerAdapter, LayerSlot};
    use crate::scales::{ColorChannel, ColorLut, ComponentColorScale, SizeScale, WidthScale};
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
    let scale = ComponentColorScale::table(lut).unwrap();

    let df = df!(
        "x" => [1.0_f64, 2.0, 3.0],
        "y" => [1.0_f64, 2.0, 1.0],
        "y2" => [2.0_f64, 1.0, 3.0],
        "u" => [0.0_f64, 50.0, 100.0],
        "v" => [100.0_f64, 50.0, 0.0],
        "w" => [2.0_f64, 5.0, 8.0],
    )
    .unwrap();
    let p = crate::Scatter::from_data(&df, "x", ["y", "y2"])
        .unwrap()
        .point_color_components(["u", "v"], scale.clone())
        .unwrap()
        .point_size("w", SizeScale::default())
        .unwrap();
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
    let primary = p
        .read_element(&p.element_ref(LayerSlot::Primary).unwrap())
        .unwrap();
    let Some(ColorChannel::Components { values, .. }) = primary.properties().point_color().unwrap()
    else {
        panic!("expected captured components");
    };
    assert_eq!(
        values[0].iter().flatten().collect::<Vec<_>>(),
        [0., 0., 50., 50., 100., 100.]
    );
    let sizes = p.data(DataRole::PointSize).unwrap().numeric().unwrap();
    assert_eq!(
        sizes.iter().flatten().collect::<Vec<_>>(),
        [2., 2., 5., 5., 8., 8.]
    );

    let reordered = df!(
        "y2" => [2.0_f64, 1.0, 3.0],
        "v" => [0.0_f64, 2.0, 3.0],
        "w" => [9.0_f64, 4.0, 1.0],
        "x" => [1.0_f64, 2.0, 3.0],
        "u" => [2.0_f64, 3.0, 1.0],
        "y" => [1.0_f64, 2.0, 1.0],
    )
    .unwrap();
    let crate::recipe::RecipeFigure::Scatter(rebuilt) =
        recipe.build_with([("data", &reordered)]).unwrap()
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
        values[0].iter().flatten().collect::<Vec<_>>(),
        [2., 2., 3., 3., 1., 1.]
    );
    assert_eq!(
        values[1].iter().flatten().collect::<Vec<_>>(),
        [0., 0., 2., 2., 3., 3.]
    );
    let sizes = rebuilt
        .data(DataRole::PointSize)
        .unwrap()
        .numeric()
        .unwrap();
    assert_eq!(
        sizes.iter().flatten().collect::<Vec<_>>(),
        [9., 9., 4., 4., 1., 1.]
    );

    // Direct Series stay independent WHOLE bindings even when named like table columns.
    let s_u = Series::new("u".into(), [0.0_f64, 50.0, 100.0]);
    let s_v = Series::new("v".into(), [100.0_f64, 50.0, 0.0]);
    let direct_p = crate::Scatter::from_data(&df, "x", "y")
        .unwrap()
        .point_color_components([&s_u, &s_v], scale.clone())
        .unwrap();
    let direct = direct_p.get_recipe().unwrap();
    let direct_names: Vec<_> = direct
        .bindings()
        .iter()
        .map(crate::recipe::BindingInfo::name)
        .collect();
    assert_eq!(direct_names, vec!["data", "point_color_0", "point_color_1"]);

    let wide_ln = crate::Line::from_data(&df, "x", ["y", "y2"])
        .unwrap()
        .line_width("w", WidthScale::default())
        .unwrap();
    let widths = wide_ln
        .data(DataRole::LineWidth)
        .unwrap()
        .numeric()
        .unwrap();
    assert_eq!(
        widths.iter().flatten().collect::<Vec<_>>(),
        [2., 2., 5., 5., 8., 8.]
    );
    assert_eq!(wide_ln.get_recipe().unwrap().bindings().len(), 1);

    // Re-attaching a second DataFrame via from_parts_with_data never merges into original `data`.
    let (native, meta) = crate::Scatter::from_data(&df, "x", "y")
        .unwrap()
        .into_parts();
    let separate = crate::PlotAdapter::from_parts_with_data(native, meta, &df)
        .point_color_components(["u", "v"], scale.clone())
        .unwrap();
    let separate = separate.get_recipe().unwrap();
    let sep_names: Vec<_> = separate
        .bindings()
        .iter()
        .map(crate::recipe::BindingInfo::name)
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
