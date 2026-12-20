use lichtung_plot::{
    composition::{compose, ImageAsset},
    output::{Format, PixelFormat, PixelOptions, RowOrder},
    scales::{
        contrast_ratio, contrast_ratio_with_backdrop, ColorChannel, ColorDomain, ColorSpace,
        ColorStop, ContinuousColorScale, CvdSpec, Normalization, PaletteCapacity,
        QualitativePalette, SequentialGradient,
    },
    style::OpaqueColor as Rgb,
    CategoryValues, Color, NumericValues, Plot, Result, Theme,
};

const RED: Rgb = Rgb::rgb(255, 0, 0);
const BLUE: Rgb = Rgb::rgb(0, 0, 255);
const WHITE: Rgb = Rgb::rgb(255, 255, 255);
const BLACK: Rgb = Rgb::rgb(0, 0, 0);

fn observe(color: Rgb, spec: CvdSpec) -> Result<Rgb> {
    Ok(QualitativePalette::fixed([color])?
        .simulate_cvd(spec)?
        .colors()[0])
}

struct Paints {
    marks: Vec<Rgb>,
    stops: Vec<(f64, Rgb)>,
    bins: Vec<Rgb>,
}

fn render_paints<K: lichtung_plot::kind::Marker>(plot: &Plot<K>) -> Result<Paints> {
    let bytes = plot.render()?.encode(Format::svg().preserve_text(true))?;
    let svg = std::str::from_utf8(&bytes).unwrap();
    let doc = roxmltree::Document::parse(svg).unwrap();
    let fills = |tag: &str| -> Result<Vec<Rgb>> {
        doc.descendants()
            .filter(|node| node.has_tag_name(tag))
            .filter_map(|node| node.attribute("fill"))
            .filter(|value| value.starts_with('#') && value.len() == 7)
            .map(Rgb::hex)
            .collect()
    };
    let mut stops: Vec<(f64, Rgb)> = doc
        .descendants()
        .filter(|node| node.has_tag_name("stop"))
        .map(|node| {
            Ok((
                node.attribute("offset").unwrap().parse::<f64>().unwrap(),
                Rgb::hex(node.attribute("stop-color").unwrap())?,
            ))
        })
        .collect::<Result<_>>()?;
    stops.sort_by(|left, right| left.0.total_cmp(&right.0));
    Ok(Paints {
        marks: fills("circle")?,
        stops,
        bins: fills("polygon")?,
    })
}

fn check_visible(colors: &[Rgb], minimum: f64) -> Result<()> {
    for &color in colors {
        let ratio = contrast_ratio(color, WHITE)?;
        assert!(
            ratio >= minimum,
            "{color:?} has contrast {ratio} < {minimum}"
        );
    }
    Ok(())
}

fn check_distinct(colors: &[Rgb], minimum: f64) -> Result<()> {
    let palette = QualitativePalette::fixed(colors.iter().copied())?;
    for view in [
        None,
        Some(CvdSpec::protan(1.)?),
        Some(CvdSpec::deutan(1.)?),
        Some(CvdSpec::tritan(1.)?),
        Some(CvdSpec::grayscale()),
    ] {
        let (distance, _, _) = palette.min_perceptual_distance(view)?.unwrap();
        assert!(distance > minimum, "{view:?}: {distance} <= {minimum}");
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "covers preset defaults, binned/power mappings, diverging neutral and explicit gradient controls"
)]
fn check_default_point_paints() -> Result<()> {
    let low = Rgb::hex("#58749F")?;
    let middle = Rgb::hex("#315285")?;
    let high = Rgb::hex("#08306B")?;
    let domain = Some(ColorDomain::exact(0., 2.)?);
    for build_theme in [
        Theme::publication as fn() -> Theme,
        Theme::nature,
        Theme::science,
        Theme::chi,
    ] {
        let scatter = Plot::scatter(
            NumericValues::new("x", [0., 1., 2.]),
            NumericValues::new("y", [0., 1., 2.]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new("z", [0., 1., 2.])))
        .continuous_color_scale(ContinuousColorScale::sequential(None, domain.clone())?)
        .theme(build_theme())
        .size(520, 400);
        let paint = render_paints(&scatter)?;
        assert_eq!((paint.marks.len(), paint.bins.len()), (3, 0));
        assert!(paint.marks.contains(&low) && paint.marks.contains(&high));
        assert_eq!(
            paint.stops.first().map(|stop| stop.1),
            Some(low),
            "point guide start"
        );
        assert_eq!(
            paint.stops.last().map(|stop| stop.1),
            Some(high),
            "point guide end"
        );
        assert!(paint
            .marks
            .iter()
            .all(|color| paint.stops.iter().any(|stop| stop.1 == *color)));
        check_visible(&paint.marks, 3.)?;
        check_visible(
            &paint.stops.iter().map(|stop| stop.1).collect::<Vec<_>>(),
            3.,
        )?;
        check_distinct(&[low, high], 0.05)?;
    }

    let diverging = |theme: Theme| -> Result<Plot<lichtung_plot::kind::Scatter>> {
        Ok(Plot::scatter(
            NumericValues::new("x", [0., 1., 2.]),
            NumericValues::new("y", [0., 1., 2.]),
        )
        .point_color(ColorChannel::numeric(NumericValues::new(
            "z",
            [-1., 0., 1.],
        )))
        .continuous_color_scale(ContinuousColorScale::diverging(
            0.,
            None,
            Some(ColorDomain::exact(-1., 1.)?),
        )?)
        .theme(theme)
        .size(520, 400))
    };
    for build_theme in [
        Theme::publication as fn() -> Theme,
        Theme::nature,
        Theme::science,
        Theme::chi,
    ] {
        let paint = render_paints(&diverging(build_theme())?)?;
        let low = Rgb::hex("#0C3C78")?;
        let neutral = Rgb::hex("#707070")?;
        let high = Rgb::hex("#A61E1E")?;
        assert!(neutral.red() == neutral.green() && neutral.green() == neutral.blue());
        assert!(paint.marks.contains(&low) && paint.marks.contains(&high));
        assert!(paint.marks.contains(&neutral));
        let center = paint
            .stops
            .iter()
            .find(|(offset, _)| (*offset - 0.5).abs() < 1e-12)
            .map(|(_, color)| *color);
        assert_eq!(center, Some(neutral));
        check_visible(&paint.marks, 3.)?;
        check_visible(
            &paint.stops.iter().map(|stop| stop.1).collect::<Vec<_>>(),
            3.,
        )?;
        check_distinct(&[low, neutral, high], 0.05)?;
    }

    let binned = Plot::scatter(
        NumericValues::new("x", [0., 1., 2., 3.]),
        NumericValues::new("y", [0., 1., 2., 3.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new(
        "power",
        [-25., -15., -5., -1.],
    )))
    .continuous_color_scale(ContinuousColorScale::binned(
        [-30., -20., -10., 0.],
        false,
        None,
    )?)
    .size(520, 400);
    let paint = render_paints(&binned)?;
    assert_eq!(paint.bins.len(), 3);
    assert_eq!(paint.marks.len(), 4);
    assert!(
        paint.bins.contains(&low) && paint.bins.contains(&middle) && paint.bins.contains(&high)
    );
    assert!(paint.marks.iter().all(|color| paint.bins.contains(color)));
    check_visible(&paint.marks, 3.)?;
    check_visible(&paint.bins, 3.)?;

    let powered = Plot::scatter(
        NumericValues::new("x", [0., 1., 2.]),
        NumericValues::new("y", [0., 1., 2.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new(
        "power",
        [0., 0.5, 1.],
    )))
    .continuous_color_scale(
        ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 1.)?))?
            .normalization(Normalization::power(2.)?)?,
    )
    .size(520, 400);
    let paint = render_paints(&powered)?;
    assert!(paint.marks.contains(&low) && paint.marks.contains(&high));
    check_visible(&paint.marks, 3.)?;

    let beeswarm = Plot::beeswarm_colored(
        CategoryValues::new("group", ["A", "A", "B", "B"])?,
        NumericValues::new("y", [0., 1., 0., 1.]),
        NumericValues::new("z", [0., 2., 2., 1.]),
    )
    .continuous_color_scale(ContinuousColorScale::sequential(None, domain.clone())?)
    .size(520, 400);
    let paint = render_paints(&beeswarm)?;
    assert!(paint.marks.contains(&low) && paint.marks.contains(&high));
    assert_eq!(paint.stops.first().map(|stop| stop.1), Some(low));
    assert_eq!(paint.stops.last().map(|stop| stop.1), Some(high));
    check_visible(&paint.marks, 3.)?;
    check_visible(
        &paint.stops.iter().map(|stop| stop.1).collect::<Vec<_>>(),
        3.,
    )?;

    let custom = SequentialGradient::new([
        ColorStop::new(0., Rgb::hex("#E8F1F8")?)?,
        ColorStop::new(1., Rgb::hex("#1D4E89")?)?,
    ])?;
    let custom_low = Rgb::hex("#E8F1F8")?;
    let custom_high = Rgb::hex("#1D4E89")?;
    let explicit = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("z", [0., 1.])))
    .continuous_color_scale(ContinuousColorScale::sequential(
        Some(custom.clone()),
        Some(ColorDomain::exact(0., 1.)?),
    )?)
    .size(520, 400);
    let paint = render_paints(&explicit)?;
    assert_eq!(paint.stops.first().map(|stop| stop.1), Some(custom_low));
    assert_eq!(paint.stops.last().map(|stop| stop.1), Some(custom_high));
    assert!(paint.marks.contains(&custom_low) && paint.marks.contains(&custom_high));
    assert!(!paint.stops.iter().any(|stop| stop.1 == low));

    let base = Theme::publication();
    let scales = base.color_scales().clone().sequential(custom)?;
    let themed = base.customize().color_scales(scales).build()?;
    let themed_scatter = Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [0., 1.]),
    )
    .point_color(ColorChannel::numeric(NumericValues::new("z", [0., 1.])))
    .theme(themed.clone())
    .size(520, 400);
    let paint = render_paints(&themed_scatter)?;
    assert_eq!(paint.stops.first().map(|stop| stop.1), Some(custom_low));
    assert_eq!(paint.stops.last().map(|stop| stop.1), Some(custom_high));
    assert!(paint.marks.contains(&custom_low) && paint.marks.contains(&custom_high));

    let themed_heatmap = Plot::heatmap(
        CategoryValues::new("column", ["a", "b"])?,
        CategoryValues::new("row", ["r", "r"])?,
        NumericValues::new("value", [0., 1.]),
    )
    .theme(themed)
    .size(520, 400);
    let paint = render_paints(&themed_heatmap)?;
    assert_eq!(paint.stops.first().map(|stop| stop.1), Some(custom_low));
    assert_eq!(paint.stops.last().map(|stop| stop.1), Some(custom_high));
    assert!(paint.bins.contains(&custom_low) && paint.bins.contains(&custom_high));
    Ok(())
}

#[test]
fn reference_channels_and_validation() -> Result<()> {
    for s in [-0.01, 1.01, f64::INFINITY, f64::NAN] {
        assert!(CvdSpec::deutan(s).is_err());
        assert!(CvdSpec::protan(s).is_err());
        assert!(CvdSpec::tritan(s).is_err());
    }
    for (spec, rgb) in [
        (CvdSpec::deutan(1.)?, Rgb::rgb(163, 144, 0)),
        (CvdSpec::protan(1.)?, Rgb::rgb(109, 95, 0)),
        (CvdSpec::tritan(1.)?, Rgb::rgb(255, 0, 15)),
        (CvdSpec::deutan(0.37)?, Rgb::rgb(207, 107, 0)),
        (CvdSpec::protan(0.37)?, Rgb::rgb(198, 79, 0)),
        (CvdSpec::tritan(0.37)?, Rgb::rgb(248, 37, 28)),
        (CvdSpec::grayscale(), Rgb::rgb(127, 127, 127)),
    ] {
        assert_eq!(observe(RED, spec)?, rgb);
    }
    let ramp = QualitativePalette::fixed((0..=255).map(|r| Rgb::rgb(r, 255 - r, 42)))?;
    assert_eq!(ramp.simulate_cvd(CvdSpec::deutan(0.)?)?, ramp);
    Ok(())
}

#[test]
fn observe_actual_colors_after_extension_and_interpolation() -> Result<()> {
    let spec = CvdSpec::deutan(1.)?;
    let seeds = QualitativePalette::extendable([RED, BLUE])?;
    assert!(seeds.simulate_cvd(spec).is_err());
    assert!(seeds.min_perceptual_distance(None).is_err());
    let gradient = SequentialGradient::blend([RED, BLUE], ColorSpace::Oklab)?;
    for actual in [seeds.sample(5)?, gradient.sample(3)?] {
        let preview = actual.simulate_cvd(spec)?;
        assert_eq!(preview.capacity(), PaletteCapacity::Fixed);
        assert!(preview.sample(actual.colors().len() + 1).is_err());
        for (i, color) in actual.colors().iter().enumerate() {
            assert_eq!(preview.colors()[i], observe(*color, spec)?);
        }
        assert_eq!(
            actual.min_perceptual_distance(Some(spec))?,
            preview.min_perceptual_distance(None)?
        );
    }
    let midpoint = gradient.sample(3)?.simulate_cvd(spec)?.colors()[1];
    assert_eq!(midpoint, observe(gradient.at(0.5)?, spec)?);
    assert_ne!(
        midpoint,
        observe(RED, spec)?.mix(observe(BLUE, spec)?, 0.5)?
    );
    Ok(())
}

#[test]
fn first_closest_pair_and_visible_contrast() -> Result<()> {
    check_default_point_paints()?;
    let palette = QualitativePalette::fixed([RED, BLUE, BLUE, RED])?;
    assert_eq!(palette.min_perceptual_distance(None)?, Some((0., 0, 3)));
    assert_eq!(palette.sample(1)?.min_perceptual_distance(None)?, None);
    let (distance, i, j) = palette.sample(2)?.min_perceptual_distance(None)?.unwrap();
    assert_eq!((i, j), (0, 1));
    assert!((distance - 0.537_089_82).abs() < 1e-7);
    let half = Color::rgba(0, 0, 0, 0.5)?;
    assert!((contrast_ratio(BLACK, WHITE)? - 21.).abs() < 1e-12);
    assert!((contrast_ratio(RED, RED)? - 1.).abs() < 1e-12);
    assert!((contrast_ratio(half, WHITE)? - 1.05 / 0.55).abs() < 1e-12);
    assert!(contrast_ratio(WHITE, half).is_err());
    assert!((contrast_ratio_with_backdrop(half, half, WHITE)? - 0.55 / 0.30).abs() < 1e-12);
    Ok(())
}

#[test]
fn frozen_pixels_observe_composition_before_formatting() -> Result<()> {
    let asset = ImageAsset::from_svg_bytes(
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="2"><rect width="1" height="1" fill="red" fill-opacity="0.5"/></svg>"#,
    )?;
    let scene = compose(&asset, [])?;
    let out = scene.output();
    let spec = CvdSpec::deutan(1.)?;
    let original = out.pixels()?;
    assert_eq!(
        out.simulate_cvd(spec)?.as_bytes(),
        &[163, 144, 0, 128, 0, 0, 0, 0]
    );
    for matte in [BLUE, WHITE] {
        let opts = PixelOptions::default()
            .matte(matte)
            .pixel_format(PixelFormat::Rgb8);
        let source = out.pixels_with_options(opts.clone())?;
        let preview = out.simulate_cvd_with_options(spec, opts)?;
        let rgb = source.as_bytes();
        let seen = observe(Rgb::rgb(rgb[0], rgb[1], rgb[2]), spec)?;
        assert_eq!(
            &preview.as_bytes()[..3],
            &[seen.red(), seen.green(), seen.blue()]
        );
        if matte == BLUE {
            assert_ne!(seen, Rgb::rgb(82, 103, 126));
        }
    }
    let opts = PixelOptions::default()
        .row_order(RowOrder::BottomUp)
        .pixel_format(PixelFormat::PremultipliedBgra8);
    let preview = out.simulate_cvd_with_options(spec, opts.clone())?;
    assert_eq!(preview.as_bytes(), &[0, 0, 0, 0, 0, 72, 82, 128]);
    assert_eq!(
        out.simulate_cvd_with_options(CvdSpec::protan(0.)?, opts.clone())?
            .as_bytes(),
        out.pixels_with_options(opts)?.as_bytes()
    );
    assert_eq!(out.pixels()?.as_bytes(), original.as_bytes());
    Ok(())
}
