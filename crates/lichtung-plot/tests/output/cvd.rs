use lichtung_plot::{
    composition::{compose, ImageAsset},
    output::{PixelFormat, PixelOptions, RowOrder},
    scales::{
        contrast_ratio, contrast_ratio_with_backdrop, ColorSpace, CvdSpec, PaletteCapacity,
        QualitativePalette, SequentialGradient,
    },
    style::OpaqueColor as Rgb,
    Color, Result,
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
