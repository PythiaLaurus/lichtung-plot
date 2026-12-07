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
