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
    use crate::data::ArrowMeasurement;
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
    let cf = |units: &str, role: Option<&str>| {
        let ArrowMeasurement::Measurement(t) =
            ArrowMeasurement::decode(Some(b"ACDD-1.3, CF-1.12"), |key| match key {
                "units" => Some(units.as_bytes()),
                "units_metadata" => role.map(str::as_bytes),
                _ => None,
            })
            .unwrap()
        else {
            panic!("temperature measurement")
        };
        t
    };
    let celsius = cf("degree_Celsius", None);
    let kelvin = cf("K", Some("temperature: unknown"));
    assert_eq!(celsius.kind(), QuantityKind::TemperatureUnspecified);
    let source = crate::NumericValues::new("temperature", [20.])
        .unit(&celsius)
        .unwrap();
    assert!(source.clone().unit("K").is_err());
    assert!(source.clone().unit("Δ°F").is_err());
    let points = source.clone().unit("degC").unwrap();
    assert_eq!(points.converted("K").unwrap().get(0), Some(Some(293.15)));
    assert!(points.unit("Δ°C").is_err());
    assert_eq!(
        source.unit("Δ°C").unwrap().converted("Δ°F").unwrap().get(0),
        Some(Some(36.))
    );
    assert!(celsius.converter_to(&kelvin).is_err());
    assert!(celsius.converter_to(&unit("K")).is_err());
    assert_eq!(
        Unit::from_arrow_metadata(&celsius.to_arrow_metadata().unwrap()).unwrap(),
        celsius
    );
    assert_eq!(
        celsius
            .clone()
            .with_kind(QuantityKind::Temperature)
            .unwrap(),
        cf("degree_Celsius", Some("temperature: on_scale"))
    );
    assert_eq!(
        celsius.difference().unwrap(),
        cf("degree_Celsius", Some("temperature: difference"))
    );
    assert_eq!(
        celsius
            .converter_to(&celsius)
            .unwrap()
            .convert(20.)
            .unwrap(),
        20.
    );
}

#[test]
fn physical_dimensions_and_named_quantities_both_constrain_conversion() {
    assert_eq!(convert(1., "Jy", "W/m^2/Hz"), 1e-26);
    assert_eq!(convert(1., "millijansky", "µJy"), 1000.);
    assert!(!unit("Jy").is_compatible(&unit("N/m")));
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
        "m^9999999999",
        "m^(1/0)",
        "m**",
        "()",
        "1//s",
        "pH",
        "dB",
        "km since 2000",
    ] {
        assert!(Unit::parse(bad).is_err(), "{bad}");
    }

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
        ("Da", 3000., "Da"),
        ("mmHg", 1e6, "mmHg"),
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
fn automatic_targets_respect_engineering_boundaries_and_semantic_atoms() -> Result<()> {
    let policy = UnitTarget::automatic();
    for (source, high, expected, value) in [
        ("m", 1000_f64.next_down(), "m", 1000_f64.next_down()),
        ("m", 1000., "km", 1.),
        ("m²", 1000., "m²", 1000.),
        ("m²", 1e6_f64.next_down(), "m²", 1e6_f64.next_down()),
        ("m²", 1e6, "km²", 1.),
        ("1/s", 2000., "1/ms", 2.),
        ("s⁻²", 2e6, "ms⁻²", 2.),
        ("rad", 0.002, "mrad", 2.),
        ("rad/s", 2000., "krad/s", 2.),
        ("deg", 2000., "deg", 2000.),
        ("%", 0.002, "%", 0.002),
        ("percent", 2000., "%", 2000.),
        ("1", 0.125, "1", 0.125),
    ] {
        let source = unit(source);
        let target = policy.resolve(&source, (-high, 0.))?;
        assert_eq!(
            target.canonical_expression(),
            unit(expected).canonical_expression()
        );
        assert_eq!(source.converter_to(&target)?.convert(high)?, value);
    }
    Ok(())
}

#[test]
fn automatic_target_must_represent_the_whole_interval() -> Result<()> {
    let source = unit("m");
    let km = source.converter_to(&unit("km"))?;
    let lo = 1000_f64.next_up();
    for range in [(lo, lo.next_up()), (f64::from_bits(1), 2000.)] {
        assert!(km.convert_interval(range).is_err());
        let selected = UnitTarget::automatic().resolve(&source, range)?;
        assert_eq!(selected.canonical_expression(), "m");
        assert_eq!(
            source.converter_to(&selected)?.convert_interval(range)?,
            range
        );
    }
    for range in [(f64::NAN, -2000.), (2000., f64::INFINITY), (2000., -2000.)] {
        assert_eq!(
            UnitTarget::automatic()
                .resolve(&source, range)?
                .canonical_expression(),
            "km"
        );
    }
    Ok(())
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
    let huge = unit("Qm").pow(4096).unwrap();
    assert!(huge
        .converter_to(&unit("m^4096"))
        .unwrap()
        .convert(1.)
        .is_err());
    assert_eq!(convert(1., "Qm^4096/Qm^4095", "m"), 1e30);
    assert_eq!(convert(1., "Qm^1000000/Qm^1000000", "m/m"), 1.);
    assert_eq!(
        convert(1., "cm^(1/2147483647)", "m^(1/2147483647)"),
        0.999_999_997_855_550_5
    );
    assert_eq!(
        convert(1., "(turn/rad)^(1024/1025)", "m/m"),
        6.271_929_331_044_19
    );
    assert_eq!(
        convert(1., "(deg/rad)^(1/2147483647)", "m/m"),
        0.999_999_998_114_897_4
    );
    // A large positive power can be represented as a finite level even
    // when the corresponding number of watts cannot fit in binary64.
    assert_eq!(convert(1., "W*(Qm/m)^4096", "dBW"), 1_228_800.);
    assert_eq!(convert(1_228_800., "dBW", "W*(Qm/m)^4096"), 1.);
    // 3600 = 60². This must cancel exactly, even at a zero level
    // where two independent logarithm intervals cannot prove equality.
    let ratio = "(h/s)^1000000/(min/s)^2000000";
    assert!(unit(ratio).same_representation(&unit("m/m")));
    assert_eq!(convert(1., &format!("W*{ratio}"), "dBW"), 0.);
    let minute = unit("(h/s)^1000000/(min/s)^1999999");
    assert!(minute.same_representation(&unit("min/s")));
    assert_eq!(convert(1., "(h/s)^1000000", "(min/s)^2000000"), 1.);
    let close = UnitRegistry::standard()
        .define(
            "custom_step",
            Quantity::new(1. + f64::EPSILON, "m").unwrap(),
        )
        .unwrap();
    let huge = close.parse("custom_step^2147483647").unwrap();
    assert_eq!(
        huge.converter_to(&unit("m^2147483647"))
            .unwrap()
            .convert(1.)
            .unwrap(),
        1.000_000_476_837_271_7
    );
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

#[test]
fn deep_groups_retain_powers_without_recursing_and_cancellation_is_preserved() {
    let open = "(".repeat(20_000);
    let close = ")".repeat(20_000);
    let deep = format!("{open}m/s{close}²");
    assert!(unit(&deep).same_representation(&unit("m²/s²")));
    assert!(Unit::parse(&format!("{deep})")).is_err());
    assert!(Unit::parse(&format!("({deep}")).is_err());
    let mut long = "m/m*".repeat(1024);
    long.push('s');
    assert!(unit(&long).same_representation(&unit("s")));
    assert_eq!(unit("m^(1/33)").dimension().exponent("m"), (1, 33));
    assert_eq!(unit("m^1000000").dimension().exponent("m"), (1_000_000, 1));
    assert!(Unit::parse("(m^2147483647)^2").is_err());
    let token = crate::operation::CancelToken::new();
    let options = crate::operation::OperationOptions::default().cancellation(token.clone());
    let result = crate::operation::run(&options, || {
        token.cancel();
        Unit::parse(&deep)
    });
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[test]
fn prefix_grammar_distinguishes_symbols_words_and_reserved_spellings() {
    for token in [
        "degK",
        "°K",
        "delta_°C",
        "ΔmK",
        "kft",
        "kminute",
        "muK",
        "mcg",
        "hbar",
        "pH",
        "Kibitmeter",
        "milliHz",
        "kmeter",
        "kmHg",
        "kbyte",
        "gal",
        "gallon",
    ] {
        assert!(Unit::parse(token).is_err(), "{token}");
    }
    for name in [
        "degC",
        "degF",
        "ΔK",
        "delta_K",
        "ΔdegC",
        "delta_degF",
        "mmHg",
        "cmH2O",
        "kibibyte",
        "KiB",
        "picohenry",
        "hectobar",
        "fm",
        "femtometer",
        "milliarcsecond",
    ] {
        let u = unit(name);
        assert!(
            unit(u.canonical_expression()).same_representation(&u),
            "{name}"
        );
    }
    let difference = unit("mK").difference().unwrap();
    assert_eq!(difference.kind(), QuantityKind::TemperatureDifference);
    let decoded: Unit = serde_json::from_str(&serde_json::to_string(&difference).unwrap()).unwrap();
    assert!(decoded.same_representation(&difference));
    assert_eq!(convert(1., "mmHg", "Pa"), 133.322_387_415);
    assert!(!unit("mmHg").same_representation(&unit("torr")));
}

#[test]
fn measured_constants_cancel_by_identity_only() {
    for (name, identity) in [
        ("m_e", "m_e"),
        ("m_p", "m_p"),
        ("m_n", "m_n"),
        ("Da", "m_u"),
        ("newtonian_constant_of_gravitation", "G"),
        ("R_inf", "R_inf"),
    ] {
        let u = unit(name);
        let (id, record, power) = u.measurements().next().unwrap();
        assert_eq!(id, format!("CODATA-2022:{identity}"));
        assert_eq!(power, (1, 1));
        assert!(!record.nominal().is_empty() && !record.standard_uncertainty().is_empty());
        assert!(u.div(&u).unwrap().measurements().next().is_none());
    }
    assert!(unit("Da").converter_to(&unit("kg")).is_err());
    assert!(unit("m_e").converter_to(&unit("m_p")).is_err());
    assert_eq!(convert(1., "hartree", "rydberg"), 2.);
    assert!(!unit("strain").is_compatible(&unit("1")));
    assert!(!unit("svedberg").is_compatible(&unit("s")));
    assert!(unit("enzyme_unit").is_compatible(&unit("kat")));
}

#[test]
fn semantic_dimensions_preserve_device_print_and_calendar_roles() {
    for (source, target, ratio) in [
        ("px", "pixel", 1.),
        ("CSS_px", "in", 1. / 96.),
        ("ppi", "px/in", 1.),
        ("dpi", "dot/in", 1.),
        ("bpp", "bit/px", 1.),
        ("kBd", "symbol/s", 1000.),
        ("Mpx", "pixel", 1e6),
        ("mRIU", "RIU", 0.001),
        ("kD", "debye", 1000.),
    ] {
        assert_eq!(convert(1., source, target), ratio, "{source} to {target}");
    }
    for (a, b) in [
        ("px", "CSS_px"),
        ("dpi", "ppi"),
        ("dpi", "US_dry_pint"),
        ("dot", "pixel"),
        ("molecule", "particle"),
        ("particle", "mol"),
        ("month", "s"),
        ("Bd", "Hz"),
        ("Bd", "bit/s"),
    ] {
        assert!(!unit(a).is_compatible(&unit(b)), "{a} != {b}");
        assert!(UnitTarget::fixed(b)
            .unwrap()
            .resolve(&unit(a), (0., 1.))
            .is_err());
    }
    for token in [
        "px", "CSS_px", "ppi", "dpi", "Bd", "RIU", "D", "kpx", "month", "symbol", "molecule",
    ] {
        let original = unit(token);
        assert_eq!(
            UnitTarget::automatic()
                .resolve(&original, (0., 1e6))
                .unwrap(),
            original
        );
    }
}

#[test]
fn conditional_scales_cancel_each_identity_and_never_supply_a_nominal_value() {
    let table: serde_json::Value = serde_json::from_str(include_str!("definitions.json")).unwrap();
    let mut contexts = std::collections::BTreeSet::new();
    let mut measurements = std::collections::BTreeSet::new();
    for row in table["definitions"].as_object().unwrap().values() {
        let name = row["spellings"][0].as_str().unwrap();
        let u = unit(name);
        for (id, description) in u.contexts() {
            assert!(id.starts_with("context:"));
            assert_eq!(description, table["contexts"][id].as_str().unwrap());
            contexts.insert(id.to_owned());
        }
        for (id, _, _) in u.measurements() {
            measurements.insert(id.to_owned());
        }
        if u.symbolic_factors().next().is_none() {
            continue;
        }
        let q = Quantity::new(-0., &u).unwrap();
        let reloaded: Quantity = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(reloaded.unit(), &u);
        assert_eq!(
            reloaded.to(&u).unwrap().value().to_bits(),
            (-0.0_f64).to_bits()
        );
        assert_eq!(UnitTarget::automatic().resolve(&u, (0., 1e9)).unwrap(), u);
    }
    assert_eq!(contexts.len(), table["contexts"].as_object().unwrap().len());
    assert_eq!(
        measurements.len(),
        table["measurements"].as_object().unwrap().len()
    );
    assert!(measurements.contains("CODATA-2022:alpha"));
    for (a, b, x) in [
        ("ftHg_32F", "inHg_0C", 12.),
        ("quad", "Btu", 1e15),
        ("cooling_tower_ton", "refrigeration_ton", 1.25),
        ("A_US*ohm_US", "V_US", 1.),
        ("sqrt(A_US*ohm_US/V_US)", "1", 1.),
        ("planck_length/planck_time", "m/s", 299_792_458.),
    ] {
        assert_eq!(convert(1., a, b), x, "{a} -> {b}");
    }
    let residual = unit("A_US*ohm_US/V_it");
    assert_eq!(
        residual.symbolic_factors().collect::<Vec<_>>(),
        [
            ("context:US_international_volt", (1, 1)),
            ("context:mean_international_volt", (-1, 1))
        ]
    );
    for (a, b) in [
        ("ftHg_0C", "inHg_60F"),
        ("sidereal_year", "s"),
        ("Btu", "J"),
        ("alpha", "1"),
        ("A_US*ohm_US", "V_it"),
        ("A_US*ohm_it", "V_US"),
    ] {
        let original = Quantity::new(12., a).unwrap();
        assert!(original.to(b).is_err(), "{a} -> {b}");
        assert!(UnitTarget::fixed(b)
            .unwrap()
            .resolve(original.unit(), (1., 2.))
            .is_err());
        assert_eq!(original.value(), 12.);
        assert_eq!(original.unit().expression(), a);
    }
}

#[test]
fn references_and_ratio_roles_are_explicit_and_distinct() {
    for (from, x, to, y) in [
        ("dBm", 0., "mW", 1.),
        ("dBm", 30., "W", 1.),
        ("dBm", 30., "dBW", 0.),
        ("dBW", 0., "dBm", 30.),
        ("dBμW", 60., "dBW", 0.),
        ("dBuW", 0., "µW", 1.),
        ("dBV", 0., "V", 1.),
        ("mW", 2., "dBm", 3.010_299_956_639_812),
        ("dBm", 3., "mW", 1.995_262_314_968_879_5),
        ("W", 0.001, "dBm", 9.040_569_998_937_066e-17),
        ("1", 100., "decade", 2.),
        ("octave", -0.5, "1", std::f64::consts::FRAC_1_SQRT_2),
        ("1", 0.125, "oct", -3.),
    ] {
        assert_eq!(convert(x, from, to), y, "{x} {from} -> {to}");
    }
    let power = Unit::log_ratio("dB", LogKind::Power).unwrap();
    let amplitude = Unit::log_ratio("decibel", LogKind::Amplitude).unwrap();
    let field = Unit::log_ratio("Np", LogKind::Amplitude).unwrap();
    assert_eq!(
        unit("1")
            .converter_to(&power)
            .unwrap()
            .convert(10.)
            .unwrap(),
        10.
    );
    assert_eq!(
        unit("1")
            .converter_to(&amplitude)
            .unwrap()
            .convert(10.)
            .unwrap(),
        20.
    );
    assert_eq!(
        field.converter_to(&unit("1")).unwrap().convert(1.).unwrap(),
        std::f64::consts::E
    );
    assert_eq!(
        unit("1").converter_to(&field).unwrap().convert(2.).unwrap(),
        std::f64::consts::LN_2
    );
    assert_eq!(
        field.converter_to(&amplitude).unwrap().convert(1.).unwrap(),
        8.685_889_638_065_037
    );
    assert!(power.converter_to(&amplitude).is_err());
    assert!(power.converter_to(&unit("dBm")).is_err());
    assert!(unit("dBm")
        .difference()
        .unwrap()
        .same_representation(&power.difference().unwrap()));
    assert!(unit("dBV")
        .difference()
        .unwrap()
        .same_representation(&amplitude.difference().unwrap()));
    assert!(unit("dBm").converter_to(&unit("dBW")).unwrap().is_affine());
    assert!(unit("dBm").mul(&unit("s")).is_err());
    assert!(unit("dBV").pow(2).is_err());
    assert!(Unit::parse("dBm/Hz").is_err());
    assert!(Unit::parse("Np").is_err());
    assert!(Unit::log_ratio("dB", LogKind::Ratio).is_err());
    assert!(Unit::log_ratio("dBW", LogKind::Power).is_err());
    let ambiguous = Unit::parse("dBu").unwrap_err().to_string();
    for candidate in ["dBu_audio", "dBu_field", "dBµW"] {
        assert!(ambiguous.contains(candidate));
    }
    assert_eq!(unit("dBV").log_kind(), Some(LogKind::RmsVoltage));
    assert!(Unit::parse("dBV")
        .unwrap()
        .format(UnitFormat::Ucum)
        .is_err());
    assert_eq!(unit("dBµW").format(UnitFormat::Ascii).unwrap(), "dBuW");
    assert_eq!(unit("dBm").reference().unwrap().unit(), &unit("mW"));
    assert_eq!(
        power
            .converter_to(&Unit::log_ratio("Np", LogKind::Power).unwrap())
            .unwrap()
            .convert(-0.)
            .unwrap()
            .to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(
        UnitTarget::automatic()
            .resolve(&unit("dBm"), (0., 1e6))
            .unwrap(),
        unit("dBm")
    );
}

#[test]
fn level_replay_validates_roles_references_and_definition_closures() {
    let registry = UnitRegistry::standard()
        .define("lab_power", Quantity::new(0.5, "mW").unwrap())
        .unwrap();
    let level = Unit::log_level(
        "dB",
        Quantity::new(2., registry.parse("lab_power").unwrap()).unwrap(),
        LogKind::Power,
    )
    .unwrap();
    assert_eq!(
        level
            .converter_to(&unit("mW"))
            .unwrap()
            .convert(0.)
            .unwrap(),
        1.
    );
    assert_eq!(
        level
            .converter_to(&unit("dBm"))
            .unwrap()
            .convert(0.)
            .unwrap(),
        0.
    );
    for u in [
        level.clone(),
        unit("dBm"),
        unit("dBV"),
        Unit::log_ratio("Np", LogKind::Power).unwrap(),
    ] {
        let text = serde_json::to_string(&u).unwrap();
        assert_eq!(serde_json::from_str::<Unit>(&text).unwrap(), u);
        let plan = u.converter_to(&u).unwrap();
        let restored: Converter =
            serde_json::from_str(&serde_json::to_string(&plan).unwrap()).unwrap();
        assert_eq!(
            restored.convert(-0.).unwrap().to_bits(),
            (-0.0_f64).to_bits()
        );
    }
    let json = serde_json::to_value(level).unwrap();
    for (key, value) in [("factor", "5"), ("base", "2"), ("kind", "amplitude")] {
        let mut bad = json.clone();
        bad["logarithm"][key] = value.into();
        assert!(serde_json::from_value::<Unit>(bad).is_err());
    }
    for text in [
        "0000000000000000",
        "7ff0000000000000",
        "c000000000000000",
        "1",
    ] {
        let mut bad = json.clone();
        bad["logarithm"]["reference"]["bits"] = text.into();
        assert!(serde_json::from_value::<Unit>(bad).is_err());
    }
    for (name, role) in [
        ("dBm", LogKind::Power),
        ("W", LogKind::Amplitude),
        ("V", LogKind::Power),
        ("K", LogKind::Power),
        ("1", LogKind::Power),
    ] {
        assert!(Unit::log_level("dB", Quantity::new(1., name).unwrap(), role).is_err());
    }
    assert!(registry
        .define("lab_log", Quantity::new(1., "dBW").unwrap())
        .is_err());
}

#[test]
fn physical_domains_and_rounding_are_checked_in_both_directions() {
    let c = unit("mW").converter_to(&unit("dBm")).unwrap();
    assert!(!c.is_affine());
    for x in [0., -0., -1., f64::NAN, f64::INFINITY] {
        assert!(c.convert(x).is_err());
        assert!(c.derivative(x).is_err());
    }
    assert!(c.convert_interval((0., 2.)).is_err());
    let inv = c.inverse().unwrap();
    assert!(inv.convert(f64::MAX).is_err());
    assert!(inv.convert(-f64::MAX).is_err());
    assert_eq!(inv.convert(-3233.).unwrap().to_bits(), 1);
    assert!(inv.convert(-3240.).is_err());
    assert!(inv.convert(3090.).is_err());
    assert!(inv.convert_interval((0., f64::from_bits(1))).is_err());
    assert_eq!(
        inv.convert_interval((-1., 1.)).unwrap(),
        (0.794_328_234_724_281_5, 1.258_925_411_794_167_3)
    );
    assert_eq!(
        c.convert_integer(&crate::data::ExactInteger::from(100u64))
            .unwrap(),
        20.
    );
    assert_eq!(
        unit("1")
            .converter_to(&unit("oct"))
            .unwrap()
            .convert(f64::from_bits(1))
            .unwrap(),
        -1074.
    );
    let mut bad = serde_json::to_value(Quantity::new(1., "mW").unwrap()).unwrap();
    bad["bits"] = "1".into();
    assert!(serde_json::from_value::<Quantity>(bad).is_err());
    assert_eq!(
        unit("oct")
            .converter_to(&unit("1"))
            .unwrap()
            .convert(-1074.)
            .unwrap()
            .to_bits(),
        1
    );
    assert!(unit("oct")
        .converter_to(&unit("1"))
        .unwrap()
        .convert(-1075.)
        .is_err());
}

#[test]
fn derivatives_distinguish_uncertainty_density_and_finite_bins() {
    let c = unit("°C").converter_to(&unit("°F")).unwrap();
    assert_eq!(c.derivative(20.).unwrap(), 1.8);
    assert_eq!(c.propagate_uncertainty(20., 2.).unwrap(), 3.6);
    assert_eq!(c.convert_interval((18., 23.)).unwrap(), (64.4, 73.4));
    let c = unit("mm").converter_to(&unit("cm")).unwrap();
    assert_eq!(c.convert_density(2., 0.05).unwrap(), 0.5);
    assert_eq!(c.convert_bin_density((10., 20.), 0.05).unwrap(), 0.5);
    let c = unit("1").converter_to(&unit("decade")).unwrap();
    assert_eq!(c.convert_density(2., 1.).unwrap(), 4.605_170_185_988_092);
    assert_eq!(c.convert_bin_density((1., 10.), 1.).unwrap(), 9.);
    let c = unit("dBm").converter_to(&unit("mW")).unwrap();
    assert_eq!(c.derivative(0.).unwrap(), 0.230_258_509_299_404_56);
    assert_eq!(
        c.inverse().unwrap().derivative(1.).unwrap(),
        4.342_944_819_032_518
    );
    assert_eq!(
        c.convert_bin_density((-1., 1.), 1.).unwrap(),
        4.304_804_460_099_326
    );
    assert!(c.convert_bin_density((1., 1.), 1.).is_err());
    assert!(c.convert_density(0., -1.).is_err());
    assert!(c.propagate_uncertainty(0., -1.).is_err());
    let spectral = unit("nm")
        .converter_to_with(&unit("Hz"), Equivalency::spectral())
        .unwrap();
    assert_eq!(spectral.derivative(500.).unwrap(), -1_199_169_832_000.);
    assert_eq!(
        spectral.convert_density(500., 1.).unwrap(),
        8.339_102_379_953_801e-13
    );
    assert_eq!(
        spectral.propagate_uncertainty(500., 2.).unwrap(),
        2_398_339_664_000.
    );
    assert!(spectral.convert_bin_density((-1., 1.), 2.).is_err());
    assert_eq!(
        unit("nm")
            .converter_to_with(&unit("eV"), Equivalency::spectral())
            .unwrap()
            .convert(500.)
            .unwrap(),
        2.479_683_968_664_005
    );
    let period = unit("s")
        .converter_to_with(&unit("Hz"), Equivalency::period_frequency())
        .unwrap();
    assert_eq!(period.convert_bin_density((2., 4.), 1.).unwrap(), 8.);
    assert_eq!(period.convert_density(2., 1.).unwrap(), 4.);
    assert_eq!(period.convert_interval((2., 4.)).unwrap(), (0.25, 0.5));
    assert!(period.derivative(0.).is_err());
    assert!(period.convert_interval((-1., 1.)).is_err());
}

#[test]
fn rms_pressure_requires_a_positive_convertible_reference() {
    let rms = LogKind::RmsSoundPressure;
    for token in ["SPL", "dB_SPL", "sound_pressure_level"] {
        let diagnostic = Unit::parse(token).unwrap_err().to_string();
        assert!(diagnostic.contains("20 µPa") && diagnostic.contains("1 µPa"));
        let level = Unit::log_level(token, Quantity::new(5., "µPa").unwrap(), rms).unwrap();
        assert_eq!(level.log_kind(), Some(rms));
        assert_eq!(level.canonical_expression(), "dB re 5 µPa");
        assert_eq!(
            level
                .converter_to(&unit("µPa"))
                .unwrap()
                .convert(0.)
                .unwrap(),
            5.
        );
        assert_eq!(
            level
                .converter_to(&unit("Pa"))
                .unwrap()
                .convert(0.)
                .unwrap(),
            0.000_005
        );
        assert_eq!(
            unit("µPa")
                .converter_to(&level)
                .unwrap()
                .convert(50.)
                .unwrap(),
            20.
        );
        assert_eq!(
            level.difference().unwrap().log_kind(),
            Some(LogKind::Amplitude)
        );
        assert!(Unit::log_level(token, Quantity::new(5., "µPa").unwrap(), LogKind::Power).is_err());
        assert_eq!(
            serde_json::from_str::<Unit>(&serde_json::to_string(&level).unwrap()).unwrap(),
            level
        );
    }
    let level = Unit::log_level("dB", Quantity::new(2., "Pa").unwrap(), rms).unwrap();
    assert_eq!(
        unit("Pa")
            .converter_to(&level)
            .unwrap()
            .convert(2.)
            .unwrap(),
        0.
    );
    for magnitude in [0., -0., -1.] {
        assert!(Unit::log_level("SPL", Quantity::new(magnitude, "Pa").unwrap(), rms).is_err());
        assert!(unit("Pa")
            .converter_to(&level)
            .unwrap()
            .convert(magnitude)
            .is_err());
    }
    for name in ["W", "W/m²", "Pa²*s", "V", "1", "dBm", "inHg_0C"] {
        assert!(
            Unit::log_level("SPL", Quantity::new(1., name).unwrap(), rms).is_err(),
            "{name}"
        );
    }
}
#[test]
fn standard_pressure_references_preserve_aliases_and_physical_zero_points() {
    let table: serde_json::Value = serde_json::from_str(include_str!("definitions.json")).unwrap();
    for (name, magnitude, alias, canonical) in [
        ("dB_SPL_20uPa", 20., "dB_SPL_air", "dB re 20 µPa"),
        ("dB_SPL_1uPa", 1., "dB_SPL_water", "dB re 1 µPa"),
    ] {
        let standard = unit(name);
        assert_eq!(standard.log_kind(), Some(LogKind::RmsSoundPressure));
        assert_eq!(standard.reference().unwrap().value(), magnitude);
        assert_eq!(standard.reference().unwrap().unit(), &unit("µPa"));
        assert!(standard.same_representation(&unit(alias)));
        assert!(standard.same_representation(&unit(canonical)));
        assert_eq!(standard.canonical_expression(), canonical);
        assert_eq!(
            standard.format(UnitFormat::Ascii).unwrap(),
            canonical.replace('µ', "u")
        );
        assert!(standard.format(UnitFormat::Latex).unwrap().contains("\\mu"));
        for spelling in table["additional_levels"][name]["spellings"]
            .as_array()
            .unwrap()
        {
            let spelling = spelling.as_str().unwrap();
            let original = unit(spelling);
            assert!(original.same_representation(&standard), "{spelling}");
            assert_eq!(original.expression(), spelling);
            assert_eq!(original.format(UnitFormat::Unicode).unwrap(), canonical);
            assert_eq!(
                original
                    .converter_to(&unit("µPa"))
                    .unwrap()
                    .convert(0.)
                    .unwrap(),
                magnitude
            );
            assert_eq!(
                unit("µPa")
                    .converter_to(&original)
                    .unwrap()
                    .convert(magnitude)
                    .unwrap(),
                0.
            );
            assert_eq!(
                serde_json::from_str::<Unit>(&serde_json::to_string(&original).unwrap()).unwrap(),
                original
            );
            assert_eq!(
                UnitTarget::automatic()
                    .resolve(&original, (1., 1e6))
                    .unwrap(),
                original
            );
        }
        let custom = Unit::log_level(
            "SPL",
            Quantity::new(magnitude, "µPa").unwrap(),
            LogKind::RmsSoundPressure,
        )
        .unwrap();
        assert!(standard.same_representation(&custom));
        assert!(Unit::log_level(
            name,
            Quantity::new(4., "Pa").unwrap(),
            LogKind::RmsSoundPressure
        )
        .is_err());
        assert!(standard.converter_to(&unit("dBW")).is_err());
        assert!(standard.converter_to(&unit("dBV")).is_err());
        assert!(standard.converter_to(&unit("W/m²")).is_err());
        assert!(standard.converter_to(&unit("Pa²*s")).is_err());
    }
    let a = unit("dB_SPL_air");
    let b = unit("dB_SPL_water");
    assert!(!a.same_representation(&b));
    let map = a.converter_to(&b).unwrap();
    assert!(map.is_affine());
    assert_eq!(map.convert(0.).unwrap(), 26.020_599_913_279_625);
    assert_eq!(
        map.inverse().unwrap().convert(0.).unwrap(),
        -26.020_599_913_279_625
    );
    assert_eq!(map.derivative(10.).unwrap(), 1.);
    assert_eq!(convert(1., "Pa", "dB_SPL_air"), 93.979_400_086_720_37);
    assert_eq!(convert(1., "Pa", "dB_SPL_water"), 120.);
    let restored: Converter = serde_json::from_str(&serde_json::to_string(&map).unwrap()).unwrap();
    assert_eq!(restored.convert(0.).unwrap(), map.convert(0.).unwrap());
    assert_eq!(
        restored.inverse().unwrap().convert(120.).unwrap(),
        93.979_400_086_720_37
    );
    assert!(UnitRegistry::standard()
        .define("dB_SPL_air", Quantity::new(1., "m").unwrap())
        .is_err());
}
#[test]
fn additional_signal_references_retain_their_roles_and_spelling() {
    let table: serde_json::Value = serde_json::from_str(include_str!("definitions.json")).unwrap();
    for (name, role, reference, amount) in [
        ("dBV", LogKind::RmsVoltage, "V", 1.),
        ("dBu_audio", LogKind::RmsVoltage, "mV", 775.),
        ("dBu_field", LogKind::ElectricFieldStrength, "µV/m", 1.),
        ("dBµV", LogKind::RmsVoltage, "µV", 1.),
    ] {
        let u = unit(name);
        assert_eq!(u.reference().unwrap().value(), amount);
        assert_eq!(u.reference().unwrap().unit(), &unit(reference));
        assert_eq!(u.log_kind(), Some(role));
        assert_eq!(convert(0., name, reference), amount);
        assert_eq!(convert(amount, reference, name), 0.);
        assert_eq!(convert(amount * 10., reference, name), 20.);
        assert!(u.same_representation(
            &Unit::log_level("dB", Quantity::new(amount, reference).unwrap(), role).unwrap()
        ));
        if let Some(aliases) = table["additional_levels"][name]["spellings"].as_array() {
            for alias in aliases {
                let other = unit(alias.as_str().unwrap());
                assert!(other.same_representation(&u), "{alias}");
                assert!(
                    unit(other.canonical_expression()).same_representation(&u),
                    "{alias}"
                );
                assert_eq!(
                    serde_json::from_str::<Unit>(&serde_json::to_string(&other).unwrap()).unwrap(),
                    other
                );
            }
        }
    }
    assert_eq!(convert(0., "dBV", "dBµV"), 120.);
    assert_eq!(convert(0., "dBµV", "dBV"), -120.);
    assert_eq!(convert(0., "dB re 0.775 V", "mV"), 775.);
    assert_eq!(convert(0., "dBu_field", "V/m"), 1e-6);
    assert_eq!(convert(0., "dBu_audio", "dBV"), -2.213_965_949_873_794_2);
    assert_eq!(unit("dBµW").log_kind(), Some(LogKind::Power));
    for (a, b) in [
        ("dBu_audio", "dBu_field"),
        ("dBu_audio", "dBµW"),
        ("dBu_field", "dBµV"),
        ("dBu_field", "dB_SPL_water"),
    ] {
        assert!(unit(a).converter_to(&unit(b)).is_err());
    }
    assert!(Unit::log_level("dB", Quantity::new(1., "V/m").unwrap(), LogKind::RmsVoltage).is_err());
    assert!(Unit::log_level(
        "dB",
        Quantity::new(1., "V").unwrap(),
        LogKind::ElectricFieldStrength
    )
    .is_err());
}

#[test]
fn regional_conventions_require_their_qualified_spellings() {
    for (name, target, value) in [
        ("US_therm", "J", 105_480_400.),
        ("EC_therm", "J", 105_506_000.),
        ("FDA_cup", "mL", 240.),
        ("FDA_fluid_ounce", "mL", 30.),
        ("FDA_ounce", "g", 28.),
        ("FDA_tablespoon", "mL", 15.),
        ("FDA_teaspoon", "mL", 5.),
    ] {
        assert_eq!(convert(1., name, target), value);
    }
    assert!(unit("therm").converter_to(&unit("J")).is_err());
    assert!(!unit("FDA_cup").same_representation(&unit("US_cup")));
}

#[test]
fn log_coordinates_drop_only_the_origin_and_keep_the_ratio_role() -> Result<()> {
    for (name, role, token) in [
        ("dBm", LogKind::Power, "ΔdB[power]"),
        ("dBW", LogKind::Power, "ΔdB[power]"),
        ("dBµW", LogKind::Power, "ΔdB[power]"),
        ("dBu_audio", LogKind::Amplitude, "ΔdB[amplitude]"),
        ("dBu_field", LogKind::Amplitude, "ΔdB[amplitude]"),
        ("dB_SPL_air", LogKind::Amplitude, "ΔdB[amplitude]"),
        ("dB_SPL_water", LogKind::Amplitude, "ΔdB[amplitude]"),
        ("decade", LogKind::Ratio, "Δdecade"),
        ("octave", LogKind::FrequencyRatio, "Δoct"),
    ] {
        let position = unit(name);
        let width = position.difference()?;
        assert_eq!(width.log_kind(), Some(role));
        assert_eq!(width.reference(), None);
        assert_eq!(width.canonical_expression(), token);
        assert_eq!(width.difference()?, width);
        assert!(!position.is_compatible(&width));
        assert!(!width.is_compatible(&unit("1")));
        assert!(position.mul(&unit("s")).is_err());
        assert!(unit("1").div(&position).is_err());
        assert!(position.pow(-1).is_err());
        let density = width.pow(-1)?;
        assert!(density.same_representation(&unit("1").div(&width)?));
        assert!(density.mul(&width)?.same_representation(&unit("1")));
        assert!(!density.is_compatible(&unit("1")));
        assert_eq!(density.format(UnitFormat::Unicode)?, format!("{token}⁻¹"));
        assert!(unit(&density.format(UnitFormat::Ascii)?).same_representation(&density));
        assert!(density.format(UnitFormat::Latex)?.contains("\\Delta"));
        assert!(density.format(UnitFormat::Ucum).is_err());
    }
    let spl = Unit::log_level("SPL", Quantity::new(5., "µPa")?, LogKind::RmsSoundPressure)?;
    assert_eq!(spl.difference()?, unit("dBu_audio").difference()?);
    for (a, b) in [
        ("dBm", "dBV"),
        ("dBm", "decade"),
        ("oct", "decade"),
        ("dBV", "oct"),
    ] {
        let (a, b) = (unit(a).difference()?, unit(b).difference()?);
        assert!(a.converter_to(&b).is_err());
        assert!(a.pow(-1)?.converter_to(&b.pow(-1)?).is_err());
        assert!(!a.div(&b)?.is_compatible(&unit("1")));
    }
    Ok(())
}

#[test]
fn log_interval_and_density_scales_agree_with_coordinate_derivatives() -> Result<()> {
    for kind in [LogKind::Power, LogKind::Amplitude] {
        let db = Unit::log_ratio("dB", kind)?;
        let np = Unit::log_ratio("Np", kind)?;
        let position = db.converter_to(&np)?;
        let (a, b) = (db.difference()?, np.difference()?);
        assert!(!a.same_representation(&db));
        assert!(b.converter_to(&np).is_err());
        assert!(db.pow(-1).is_err());
        assert_eq!(
            a.div(&b)?
                .pow((1, i32::MAX))?
                .converter_to(&unit("1"))?
                .convert(1.)?,
            0.999_999_998_993_380_1
        );
        let width = a.converter_to(&b)?;
        let height = a.pow(-1)?.converter_to(&b.pow(-1)?)?;
        assert!(width.is_affine() && height.is_affine());
        assert_eq!(width.convert(-1.)?, -0.115_129_254_649_702_28);
        assert_eq!(width.convert(1.)?, position.derivative(-10.)?);
        assert_eq!(width.convert(2.)?, position.propagate_uncertainty(3., 2.)?);
        assert_eq!(height.convert(1.)?, 8.685_889_638_065_037);
        assert_eq!(height.convert(0.25)?, position.convert_density(-10., 0.25)?);
        assert_eq!(
            height.convert(0.25)?,
            position.convert_bin_density((-10., 10.), 0.25)?
        );
        assert_eq!(
            a.pow(-2)?.converter_to(&b.pow(-2)?)?.convert(1.)?,
            75.444_678_804_645_58
        );
        let slope = a.div(&unit("s"))?.converter_to(&b.div(&unit("ms"))?)?;
        assert_eq!(slope.convert(1.)?, 0.000_115_129_254_649_702_29);
    }
    let pressure = unit("dB_SPL_air").converter_to(&unit("dB_SPL_water"))?;
    let width = pressure
        .source()
        .difference()?
        .converter_to(&pressure.target().difference()?)?;
    assert_ne!(pressure.convert(0.)?, 0.);
    assert_eq!(width.convert(-4.)?, -4.);
    assert_eq!(width.convert(0.)?, 0.);
    Ok(())
}

#[test]
fn nonlinear_density_uses_the_position_before_changing_measure() -> Result<()> {
    for (from, to, at, local, bin, average) in [
        ("1", "decade", 2., 4.605_170_185_988_092, (1., 10.), 9.),
        ("1", "oct", 2., 1.386_294_361_119_890_6, (1., 2.), 1.),
        ("mW", "dBm", 5., 1.151_292_546_497_023, (1., 10.), 0.9),
    ] {
        let position = unit(from).converter_to(&unit(to))?;
        let input = position.source().difference()?.pow(-1)?;
        let output = position.target().difference()?.pow(-1)?;
        assert!(!position.is_affine());
        assert!(input.converter_to(&output).is_err());
        assert_eq!(position.convert_density(at, 1.)?, local);
        assert_eq!(position.convert_bin_density(bin, 1.)?, average);
        let (lo, hi) = position.convert_interval(bin)?;
        assert_eq!(average * (hi - lo), bin.1 - bin.0);
    }
    Ok(())
}

#[test]
fn log_coordinate_replay_rebuilds_the_scale_and_validates_the_role() -> Result<()> {
    let density = unit("dBm").difference()?.pow(-1)?;
    let local = UnitRegistry::standard().define("sample_weight", Quantity::new(2., "g")?)?;
    let weighted = local.parse("sample_weight")?.mul(&density)?;
    let target = unit("g/delta_Np[power]");
    let plan = weighted.converter_to(&target)?;
    let json = serde_json::to_value(&plan).unwrap();
    let restored: Converter = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(plan, restored);
    assert_eq!(restored.convert(0.5)?, 8.685_889_638_065_037);
    for expression in [
        "g/delta_Np[amplitude]",
        "g/delta_Np",
        "g/Np",
        "g/dBm",
        "g/Δdecade",
    ] {
        let mut bad = json.clone();
        bad["target"]["expression"] = expression.into();
        assert!(serde_json::from_value::<Converter>(bad).is_err());
    }
    for key in ["base", "factor", "logarithm"] {
        let mut bad = serde_json::to_value(&density).unwrap();
        bad[key] = serde_json::json!({"kind":"power"});
        assert!(serde_json::from_value::<Unit>(bad).is_err());
    }
    assert!(Unit::log_level("dB", Quantity::new(1., &density)?, LogKind::Power).is_err());
    Ok(())
}

#[cfg(target_os = "linux")]
fn assert_exponent_output(output: &crate::Output, expected_labels: &[&str]) {
    use crate::output::Format;
    let preserve = output.encode(Format::svg().preserve_text(true)).unwrap();
    let svg = std::str::from_utf8(&preserve).unwrap();
    let parsed = roxmltree::Document::parse(svg).unwrap();
    for node in parsed.descendants().filter(|n| n.has_tag_name("text")) {
        if let Some(text) = node.text() {
            assert!(
                !text.chars().any(|c| ('\u{2070}'..='\u{207B}').contains(&c)),
                "rendered <text> contains Unicode superscript: {text:?}"
            );
        }
    }
    assert!(!output
        .encode(Format::svg().preserve_text(false))
        .unwrap()
        .is_empty());
    assert!(output
        .encode(Format::png())
        .unwrap()
        .starts_with(b"\x89PNG"));
    assert!(output.encode(Format::pdf()).unwrap().starts_with(b"%PDF-"));
    let labels: Vec<&str> = output
        .accessibility()
        .nodes()
        .iter()
        .filter_map(|node| node.label())
        .collect();
    for expected in expected_labels {
        assert!(
            labels.iter().any(|label| label.contains(expected)),
            "missing {expected:?} in accessibility labels: {labels:?}"
        );
    }
}

#[cfg(target_os = "linux")]
fn verify_automatic_exponent_outputs() {
    use crate::coordinates::{AxisSide, SecondaryAxis, UnitTransform};
    use crate::formatting::{
        NumericFactor, NumericNotation, NumericPrecision, NumericPrefixes, NumericUnit,
        NumericUnitPlacement,
    };
    use crate::{NumericFormat, NumericValues, Plot};

    // Confirm the isolated Arial-like font genuinely lacks U+207B and U+2074.
    for bad in ["cm⁻¹", "m⁴"] {
        let err = Plot::line(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [0., 1.]),
        )
        .y_label(bad)
        .preflight()
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("U+207B") || err.contains("U+2074"),
            "expected missing superscript glyph for {bad:?}, got: {err}"
        );
    }

    let density = Plot::density(
        NumericValues::new("length", [1., 2., 3.])
            .unit("cm")
            .unwrap(),
    )
    .render()
    .unwrap();
    assert_exponent_output(&density, &["Density (cm⁻¹)"]);

    let compound = Plot::line(
        NumericValues::new("speed", [0., 10.]).unit("m/s").unwrap(),
        NumericValues::new("flow", [1., 2.]).unit("m/s").unwrap(),
    )
    .scale_bar(2.)
    .unwrap()
    .secondary_axis(
        SecondaryAxis::converted(AxisSide::Right, UnitTransform::affine(1., 0.).unwrap())
            .unwrap()
            .result_unit("1/s")
            .unwrap(),
    )
    .unwrap()
    .size(900, 600)
    .render()
    .unwrap();
    assert_exponent_output(
        &compound,
        &["Speed (m·s⁻¹)", "Flow (m·s⁻¹)", "2 m·s⁻¹", "s⁻¹"],
    );

    let power = Plot::line(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("moment", [1., 2.]).unit("m^4").unwrap(),
    )
    .render()
    .unwrap();
    assert_exponent_output(&power, &["Moment (m⁴)"]);

    let matrix = Plot::matrix(vec![
        NumericValues::new("rate", [1., 2., 3.])
            .unit("s^-1")
            .unwrap(),
        NumericValues::new("moment", [2., 4., 6.])
            .unit("m^4")
            .unwrap(),
    ])
    .size(800, 800)
    .render()
    .unwrap();
    assert_exponent_output(&matrix, &["Rate (s⁻¹)", "Moment (m⁴)"]);

    for (exp, values, expected) in [("-6", [1e-6, 2e-6], "×10⁻⁶"), ("6", [1e6, 2e6], "×10⁶")]
    {
        let fmt = NumericFormat::new(NumericNotation::Decimal, NumericPrecision::Fractional(1))
            .unwrap()
            .prefixes(NumericPrefixes::factor(NumericFactor::PowerOfTen(exp.into())).unwrap())
            .unwrap()
            .unit(Some(NumericUnit::new("", NumericUnitPlacement::Shared)))
            .unwrap();
        let explained = Plot::line(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("signal", values),
        )
        .y_tick_format(fmt)
        .render()
        .unwrap();
        assert_exponent_output(&explained, &[expected]);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn automatic_exponents_render_without_unicode_superscript_glyphs() {
    const CHILD: &str = "LICHTUNG_UNIT_SUPERSCRIPT_TEST_FONT";
    if std::env::var_os(CHILD).is_some() {
        verify_automatic_exponent_outputs();
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    // Match Arial's WGL4 subset: ASCII + standard scientific symbols + Latin-1 ¹²³,
    // deliberately omitting U+2070 and U+2074..=U+207B.
    let mut coverage: Vec<char> = (' '..='~').chain("·×°µΔΩ−¹²³".chars()).collect();
    coverage.sort_unstable();
    let family = "Arial-Like Sans";
    let font = crate::font::canonical::tests::build_test_font_with_coverage(family, &coverage);
    std::fs::write(dir.path().join("arial_like.ttf"), font).unwrap();
    let conf = dir.path().join("fonts.conf");
    std::fs::write(
        &conf,
        format!(
            "<fontconfig><dir>{}</dir><alias><family>sans-serif</family><prefer><family>{family}</family></prefer></alias></fontconfig>",
            dir.path().display()
        ),
    )
    .unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "units::tests::automatic_exponents_render_without_unicode_superscript_glyphs",
        ])
        .env(CHILD, "1")
        .env("FONTCONFIG_FILE", conf)
        .status()
        .unwrap();
    assert!(status.success());
}
