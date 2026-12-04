use lichtung_plot::{data::Bounds, plots::BarInput, CategoryValues, NumericValues, Plot};

struct IntervalData {
    category: CategoryValues,
    value: NumericValues,
    lower: NumericValues,
    upper: NumericValues,
}

fn identity_interval_plot(data: &IntervalData, horizontal: bool) -> Plot {
    if horizontal {
        Plot::horizontal_bar(
            data.category.clone(),
            BarInput::estimates_with_error_bars(
                data.value.clone(),
                Bounds::new(data.lower.clone(), data.upper.clone()),
            ),
        )
        .erase()
    } else {
        Plot::bar(
            data.category.clone(),
            BarInput::estimates_with_error_bars(
                data.value.clone(),
                Bounds::new(data.lower.clone(), data.upper.clone()),
            ),
        )
        .erase()
    }
}

#[test]
fn identity_bar_rejects_invalid_endpoint_order_during_preflight() {
    let data = IntervalData {
        category: CategoryValues::new("category", ["a"]).unwrap(),
        value: NumericValues::new("value", [2.0]),
        lower: NumericValues::new("lower", [3.0]),
        upper: NumericValues::new("upper", [4.0]),
    };
    let error = identity_interval_plot(&data, false)
        .preflight()
        .unwrap_err();

    assert!(error.to_string().contains("lower <= value <= upper"));
}
#[test]
fn svg_keeps_full_alpha_and_png_samples_it_at_the_device_boundary() {
    use lichtung_plot::{guides::LegendPolicy, theme::SurfaceTheme, Color, Theme};

    let transparent = Color::rgba(0, 0, 0, 0.0).unwrap();
    let theme = Theme::publication()
        .customize()
        .surfaces(SurfaceTheme::new(transparent, transparent).unwrap())
        .build()
        .unwrap();
    let plot = Plot::scatter(
        NumericValues::new("x", [0.73, 1.73, 1.23, 1.23]),
        NumericValues::new("y", [0.83, 1.83, 1.33, 1.33]),
    )
    .point_alpha(lichtung_plot::scales::AlphaEncoding::observations(
        lichtung_plot::scales::AlphaValues::new(
            "alpha",
            [
                f64::from_bits(0.5_f64.to_bits() - 1),
                128.0 / 255.0,
                0.5,
                0.5,
            ],
        )
        .unwrap(),
    ))
    .unwrap()
    .hide_point_outline()
    .legend(LegendPolicy::Hidden)
    .x_limits(0.0, 2.0)
    .y_limits(0.0, 2.0)
    .size(800, 600)
    .theme(theme);
    let directory = tempfile::tempdir().unwrap();
    let svg_path = directory.path().join("alpha.svg");
    let png_path = directory.path().join("alpha.png");
    let output = plot.render().unwrap();
    output.svg_preserve_text(&svg_path).unwrap();
    output.png_preview(&png_path).unwrap();
    let svg = std::fs::read_to_string(svg_path).unwrap();
    assert_eq!(svg.matches("fill-opacity=\"0.5\"").count(), 2);
    assert_eq!(
        svg.matches("fill-opacity=\"0.49999999999999994\"").count(),
        1
    );
    assert_eq!(
        svg.matches("fill-opacity=\"0.5019607843137255\"").count(),
        1
    );
    let png = resvg::tiny_skia::Pixmap::decode_png(&std::fs::read(png_path).unwrap()).unwrap();
    let points = super::support::parse_circles(&svg);
    assert_eq!(points.len(), 4);
    assert_eq!(points[2], points[3]);
    for (index, (x, y)) in points.into_iter().enumerate() {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the actual point centers lie within the positive raster viewport"
        )]
        let pixel = png.pixel(x.floor() as u32, y.floor() as u32).unwrap();
        assert_eq!(pixel.alpha(), [127, 128, 191, 191][index]);
    }
}
