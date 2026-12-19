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
fn reviewed_names_are_exhaustive_and_safe_to_emit() {
    let table: serde_json::Value = serde_json::from_str(include_str!("definitions.json")).unwrap();
    for row in table["definitions"].as_object().unwrap().values() {
        for key in ["spellings", "delta_spellings"] {
            let Some(names) = row[key].as_array() else {
                continue;
            };
            let base = unit(names[0].as_str().unwrap());
            for spelling in names {
                let u = unit(spelling.as_str().unwrap());
                assert!(u.same_representation(&base), "{spelling}");
                assert_eq!(u.family(), row["family"].as_str());
                assert!(
                    unit(u.canonical_expression()).same_representation(&u),
                    "{spelling}"
                );
                u.format(UnitFormat::Ascii)
                    .unwrap_or_else(|e| panic!("{spelling}: {e}"));
            }
        }
    }
    for name in table["reserved"].as_array().unwrap() {
        assert!(Unit::parse(name.as_str().unwrap()).is_err(), "{name}");
    }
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
fn every_admitted_prefix_product_round_trips_and_preserves_its_exact_scale() {
    use num_rational::BigRational;
    use num_traits::One;
    let table: serde_json::Value = serde_json::from_str(include_str!("definitions.json")).unwrap();
    for row in table["definitions"].as_object().unwrap().values() {
        for (family, forms) in row["prefix_forms"].as_object().unwrap() {
            let base = unit(row["spellings"][0].as_str().unwrap());
            for (prefix, entry) in table["prefixes"].as_object().unwrap() {
                if !(entry["family"] == *family
                    || family == "column" && matches!(prefix.as_str(), "milli" | "centi"))
                {
                    continue;
                }
                let factor: BigRational = entry["scale"].as_str().unwrap().parse().unwrap();
                let mut expected = base.0.form.clone();
                expected
                    .scale
                    .multiply(&algebra::Scale::rational(factor), algebra::Power::one())
                    .unwrap();
                for style in ["short", "long"] {
                    for part in entry[style].as_array().unwrap() {
                        for tail in forms[style].as_array().unwrap() {
                            let name =
                                format!("{}{}", part.as_str().unwrap(), tail.as_str().unwrap());
                            if table["prefix_exceptions"].get(&name).is_some() {
                                continue;
                            }
                            let parsed = unit(&name);
                            assert_eq!(parsed.0.form, expected, "{name}");
                            assert!(
                                parsed.same_representation(&unit(parsed.canonical_expression())),
                                "{name}"
                            );
                            parsed
                                .format(UnitFormat::Ascii)
                                .unwrap_or_else(|e| panic!("{name}: {e}"));
                        }
                    }
                }
            }
        }
    }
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
