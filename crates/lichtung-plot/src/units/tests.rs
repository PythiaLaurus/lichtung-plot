#![allow(
    clippy::float_cmp,
    reason = "each expected measurement is correctly rounded to binary64"
)]
use super::*;

fn unit(text: &str) -> Unit {
    Unit::parse(text).unwrap()
}
fn convert(x: f64, a: &str, b: &str) -> f64 {
    Quantity::new(x, a).unwrap().to(b).unwrap().value()
}

#[test]
fn measurements_retain_binary_values_until_the_last_rounding() {
    assert_eq!(convert(3., "mm", "cm"), 0.3);
    assert_eq!(convert(1e308, "km", "Mm"), 1e305);
    assert_eq!(convert(f64::from_bits(1), "mm", "µm").to_bits(), 1000);
    assert_eq!(convert(-0., "mm", "m").to_bits(), (-0.0_f64).to_bits());
    assert!(unit("mm")
        .converter_to(&unit("cm"))
        .unwrap()
        .convert(f64::from_bits(5))
        .is_err());
    let third = UnitRegistry::standard()
        .define("triple", Quantity::new(3., "m").unwrap())
        .unwrap()
        .parse("triple")
        .unwrap();
    let x = crate::data::ExactInteger::from((1_u64 << 53) + 1);
    assert_eq!(
        unit("m")
            .converter_to(&third)
            .unwrap()
            .convert_integer(&x)
            .unwrap(),
        3_002_399_751_580_331.
    );
}

#[test]
fn temperature_points_and_differences_are_distinct() {
    assert_eq!(convert(0., "degC", "K"), 273.15);
    assert_eq!(convert(-40., "°F", "°C"), -40.);
    assert_eq!(convert(20., "°C", "°F"), 68.);
    assert_eq!(convert(2., "Δ°C", "delta_degF"), 3.6);
    assert_eq!(convert(4., "Δ°C²", "Δ°F^2"), 12.96);
    assert!(unit("K")
        .difference()
        .unwrap()
        .same_representation(&unit("Δ°C")));
    assert!(!unit("ΔK").is_compatible(&unit("K")));
    assert!(Unit::parse("°C/s").is_err());
    assert!(Unit::parse("°F²").is_err());
    assert!(Unit::parse("W/(m²*K)").is_ok());
}

#[test]
fn physical_dimensions_and_named_quantities_both_constrain_conversion() {
    for (x, a, b, y) in [
        (3.6, "km/h", "m/s", 1.),
        (1., "N", "kg·m·s⁻²", 1.),
        (1., "kPa", "N/m²", 1000.),
        (1., "mmol/L", "mol/m^3", 1.),
        (1., "kg/L", "kg/m³", 1000.),
        (1., "cm³", "mm^3", 1000.),
        (1., "V²/Hz", "mV²/kHz", 1e9),
        (1., "V/√MHz", "V/sqrt(Hz)", 0.001),
        (1., "V/√Hz", "mV/√kHz", 31_622.776_601_683_792),
        (1., "KiB", "bit", 8192.),
        (1., "Da", "kDa", 0.001),
        (180., "deg", "rad", std::f64::consts::PI),
        (360., "°", "turn", 1.),
    ] {
        assert_eq!(convert(x, a, b), y, "{a} -> {b}");
    }
    for (a, b) in [
        ("mol", "1"),
        ("mol/L", "1/L"),
        ("J/mol", "J"),
        ("kat", "Hz"),
        ("rad/s", "Hz"),
        ("Hz", "Bq"),
        ("Gy", "Sv"),
        ("W", "VA"),
        ("N*m", "J"),
        ("Pa", "pA"),
    ] {
        assert!(!unit(a).is_compatible(&unit(b)), "{a}, {b}");
    }
    assert!(unit("N*m")
        .with_kind(QuantityKind::Energy)
        .unwrap()
        .is_compatible(&unit("J")));
    assert!(!unit("N*m")
        .with_kind(QuantityKind::Torque)
        .unwrap()
        .is_compatible(&unit("J")));
    assert_eq!(unit("V/√Hz").dimension().exponent("s"), (-5, 2));
}

#[test]
fn syntax_and_definition_identity_are_not_inferred_from_the_spelling() {
    assert!(unit("µm").same_representation(&unit("um")));
    assert!(unit("μm").same_representation(&unit("micrometer")));
    assert!(!unit("mm").same_representation(&unit("cm")));
    assert_eq!(unit("ft").format(UnitFormat::Ucum).unwrap(), "[ft_i]");
    assert!(Unit::parse_with("[ft_i]", UnitSyntax::Ucum)
        .unwrap()
        .same_representation(&unit("ft")));
    let ft = Unit::parse_with("ft", UnitSyntax::Ucum).unwrap();
    assert_eq!(
        Quantity::new(1., ft).unwrap().to("kg").unwrap().value(),
        1e-12
    );
    assert!(Unit::parse_with("kg.m/s2", UnitSyntax::Ucum)
        .unwrap()
        .same_representation(&unit("N")));
    assert_eq!(
        Unit::parse_with("m120.m120", UnitSyntax::Ucum)
            .unwrap()
            .dimension()
            .exponent("m"),
        (240, 1)
    );
    for bad in [
        "",
        "[ft_i]",
        "kcm",
        "kkg",
        "m^999999999",
        "m^(1/0)",
        "m^(1/33)",
        "m**",
        "()",
        "1//s",
        "pH",
        "dB",
        "km since 2000",
    ] {
        assert!(Unit::parse(bad).is_err(), "{bad}");
    }
    assert!(Unit::parse(&"(".repeat(40)).is_err());
    assert!(unit("V/√Hz").format(UnitFormat::Ucum).is_err());
}

#[test]
fn custom_snapshots_replay_only_the_validated_dependency_closure() {
    let registry = UnitRegistry::standard()
        .define("lab_step", Quantity::new(0.5, "mm").unwrap())
        .unwrap();
    let first = registry.parse("lab_step").unwrap();
    let other = UnitRegistry::standard()
        .define("lab_step", Quantity::new(2., "mm").unwrap())
        .unwrap()
        .parse("lab_step")
        .unwrap();
    assert_eq!(
        Quantity::new(4., &first).unwrap().to("mm").unwrap().value(),
        2.
    );
    assert_eq!(
        Quantity::new(4., &other).unwrap().to("mm").unwrap().value(),
        8.
    );
    assert!(!first.same_representation(&other));
    assert!(first.mul(&other).is_err());
    let next = registry
        .define("stride", Quantity::new(3., first).unwrap())
        .unwrap()
        .define("unrelated", Quantity::new(1., "g").unwrap())
        .unwrap();
    let stride = next.parse("stride/s").unwrap();
    let text = serde_json::to_string(&stride).unwrap();
    assert!(!text.contains("unrelated"));
    assert_eq!(serde_json::from_str::<Unit>(&text).unwrap(), stride);
    assert!(serde_json::from_str::<Unit>(&text.replace("scientific-1", "fake")).is_err());
    assert!(serde_json::from_str::<Unit>(&text.replacen('{', "{\"scale\":1,", 1)).is_err());
    assert!(registry
        .define("mm", Quantity::new(1., "m").unwrap())
        .is_err());
    assert!(registry
        .define("bad", Quantity::new(-1., "m").unwrap())
        .is_err());
    assert!(registry
        .define("bad", Quantity::new(1., "°C").unwrap())
        .is_err());
}

#[test]
fn automatic_targets_rebuild_legal_units_with_the_actual_exponent() {
    for (a, x, b) in [
        ("m", 0.0018, "mm"),
        ("cm", 300_000., "km"),
        ("m²", 3e6, "km²"),
        ("kg", 0.003, "g"),
        ("m/s", 2000., "km/s"),
        ("mm", 0., "mm"),
        ("°C", 0.001, "°C"),
    ] {
        let result = UnitTarget::automatic().resolve(&unit(a), (-x, x)).unwrap();
        assert!(
            result.same_representation(&unit(b)),
            "{a} -> {}",
            result.expression()
        );
    }
}

#[test]
fn equivalencies_are_scoped_and_certified() {
    let wavelength = Quantity::new(500., "nm").unwrap();
    assert!(wavelength.to("Hz").is_err());
    assert_eq!(
        wavelength
            .to_with("Hz", Equivalency::spectral())
            .unwrap()
            .value(),
        599_584_916_000_000.
    );
    let c = unit("nm")
        .converter_to_with(&unit("Hz"), Equivalency::spectral())
        .unwrap();
    assert_eq!(
        c.inverse()
            .unwrap()
            .convert(c.convert(500.).unwrap())
            .unwrap(),
        500.
    );
    assert!(c.convert(0.).is_err());
    assert_eq!(
        c.convert_interval((500., 1000.)).unwrap(),
        (299_792_458_000_000., 599_584_916_000_000.)
    );
    assert_eq!(
        Quantity::new(1., "Hz")
            .unwrap()
            .to_with("rad/s", Equivalency::frequency_angular_frequency())
            .unwrap()
            .value(),
        std::f64::consts::TAU
    );
    assert_eq!(
        Quantity::new(1., "ms")
            .unwrap()
            .to_with("kHz", Equivalency::period_frequency())
            .unwrap()
            .value(),
        1.
    );
}

#[test]
fn captured_configuration_and_compiled_relations_revalidate_on_replay() {
    fn roundtrip<
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    >(
        input: &T,
    ) {
        let bytes = serde_json::to_vec(input).unwrap();
        assert_eq!(&serde_json::from_slice::<T>(&bytes).unwrap(), input);
    }
    let local = UnitRegistry::standard()
        .define_with(
            "sample_step",
            Quantity::new(0.5, "mm").unwrap(),
            &["lab_stride"],
            true,
        )
        .unwrap();
    let parsed = local.parse("klab_stride").unwrap();
    assert_eq!(
        Quantity::new(2., &parsed).unwrap().to("m").unwrap().value(),
        1.
    );
    roundtrip(&local);
    roundtrip(&Quantity::new(-0., &parsed).unwrap());
    roundtrip(&UnitTarget::fixed(&parsed).unwrap());
    roundtrip(&UnitTarget::automatic().domain(UnitTargetDomain::Visible));
    roundtrip(&unit("N*m").with_kind(QuantityKind::Torque).unwrap());
    roundtrip(&parsed.converter_to(&unit("cm")).unwrap());
    roundtrip(
        &unit("nm")
            .converter_to_with(&unit("Hz"), Equivalency::spectral())
            .unwrap(),
    );
    assert!(local
        .define("ksample_step", Quantity::new(1., "m").unwrap())
        .is_err());
}

#[test]
fn unit_algebra_round_trips_signed_powers_and_preserves_exact_cancellation() {
    let density = unit("V").div(&unit("MHz").pow((1, 2)).unwrap()).unwrap();
    assert!(density.same_representation(&unit("V/√MHz")));
    assert!(unit("m")
        .mul(&unit("m"))
        .unwrap()
        .same_representation(&unit("m²")));
    assert!(unit("m").pow((i32::MIN, 0)).is_err());
    assert!(unit("Qm").pow(4096).is_err());
    for text in ["µm/s²", "Δ°F/s", "V/√MHz", "Ω·m", "kg*m/(s^2)"] {
        let u = unit(text);
        for format in [UnitFormat::Ascii, UnitFormat::Unicode] {
            assert!(unit(&u.format(format).unwrap()).same_representation(&u));
        }
    }
    assert_eq!(
        convert(1., "sqrt(cm)*sqrt(mm)", "mm"),
        3.162_277_660_168_379_5
    );
    assert_eq!(convert(1., "sqrt(cm)*sqrt(cm)", "mm"), 10.);
}
