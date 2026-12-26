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
fn measurements_retain_binary_values_until_the_last_rounding() -> Result<()> {
    let registry = UnitRegistry::standard().define("triple", Quantity::new(3., "m")?)?;
    let third = registry.parse("triple")?;
    let x = crate::data::ExactInteger::from((1_u64 << 53) + 1);
    // x is divisible by three. Rounding x to f64 before dividing loses one metre.
    assert_eq!(
        unit("m").converter_to(&third)?.convert_integer(&x)?,
        3_002_399_751_580_331.
    );
    Ok(())
}

#[test]
fn temperature_points_and_differences_are_distinct() -> Result<()> {
    use crate::data::ArrowMeasurement;
    let ArrowMeasurement::Measurement(celsius) =
        ArrowMeasurement::decode(Some(b"CF-1.12"), |key| {
            (key == "units").then_some(b"degree_Celsius".as_slice())
        })?
    else {
        panic!("expected a temperature measurement")
    };
    let source = crate::NumericValues::new("temperature", [20.]).unit(&celsius)?;
    assert!(source.converted("K").is_err());
    let points = source.clone().unit("degC")?;
    assert_eq!(points.converted("K")?.get(0), Some(Some(293.15)));
    assert_eq!(
        source.unit("Δ°C")?.converted("Δ°F")?.get(0),
        Some(Some(36.))
    );
    Ok(())
}

#[test]
fn the_same_dimension_does_not_turn_torque_into_energy() {
    let work = unit("N*m");
    let joule = unit("J");
    assert_eq!(work.dimension(), joule.dimension());
    assert!(!work.is_compatible(&joule));
    assert!(work
        .clone()
        .with_kind(QuantityKind::Energy)
        .unwrap()
        .is_compatible(&joule));
    assert!(!work
        .with_kind(QuantityKind::Torque)
        .unwrap()
        .is_compatible(&joule));
}

#[test]
fn ucum_ft_is_a_mass_while_scientific_ft_is_a_length() -> Result<()> {
    let mass = Unit::parse_with("ft", UnitSyntax::Ucum)?;
    assert_eq!(Quantity::new(1., mass)?.to("kg")?.value(), 1e-12);
    let foot = unit("ft");
    assert_eq!(foot.format(UnitFormat::Ucum)?, "[ft_i]");
    assert!(Unit::parse_with("[ft_i]", UnitSyntax::Ucum)?.same_representation(&foot));
    Ok(())
}

#[test]
fn custom_snapshots_replay_only_the_validated_dependency_closure() -> Result<()> {
    let registry = UnitRegistry::standard().define("lab_step", Quantity::new(0.5, "mm")?)?;
    let units = registry
        .define("stride", Quantity::new(3., registry.parse("lab_step")?)?)?
        .define("unrelated", Quantity::new(1., "g")?)?;
    let encoded = serde_json::to_string(&units.parse("stride/s")?).unwrap();
    assert!(!encoded.contains("unrelated"));
    let restored: Unit = serde_json::from_str(&encoded).unwrap();
    assert_eq!(restored.converter_to(&unit("mm/s"))?.convert(2.)?, 3.);
    assert!(serde_json::from_str::<Unit>(&encoded.replacen('{', "{\"scale\":1,", 1)).is_err());
    Ok(())
}

#[test]
fn automatic_prefix_changes_at_the_squared_boundary() -> Result<()> {
    let source = unit("m²");
    let target = |high: f64| UnitTarget::automatic().resolve(&source, (-high, 0.));
    assert!(target(1e6_f64.next_down())?.same_representation(&source));
    let square_km = target(1e6)?;
    assert!(square_km.same_representation(&unit("km²")));
    assert_eq!(source.converter_to(&square_km)?.convert(1e6)?, 1.);
    Ok(())
}

#[test]
fn automatic_target_must_represent_the_whole_interval() -> Result<()> {
    let source = unit("m");
    let lo = 1000_f64.next_up();
    let range = (lo, lo.next_up());
    assert!(source
        .converter_to(&unit("km"))?
        .convert_interval(range)
        .is_err());
    let selected = UnitTarget::automatic().resolve(&source, range)?;
    assert_eq!(
        source.converter_to(&selected)?.convert_interval(range)?,
        range
    );
    Ok(())
}

#[test]
fn spectral_conversion_requires_opt_in_and_reverses_the_interval() -> Result<()> {
    let wavelength = unit("nm");
    let frequency = unit("Hz");
    assert!(wavelength.converter_to(&frequency).is_err());
    let relation = wavelength.converter_to_with(&frequency, Equivalency::spectral())?;
    assert_eq!(
        relation.convert_interval((500., 1000.))?,
        (299_792_458_000_000., 599_584_916_000_000.)
    );
    assert!(relation.convert(0.).is_err());
    Ok(())
}

#[test]
fn a_prefixed_alias_keeps_its_definition_on_converter_replay() -> Result<()> {
    let local = UnitRegistry::standard().define_with(
        "sample_step",
        Quantity::new(0.5, "mm")?,
        &["lab_stride"],
        true,
    )?;
    let relation = local.parse("klab_stride")?.converter_to(&unit("cm"))?;
    let saved = serde_json::to_vec(&relation).unwrap();
    let restored: Converter = serde_json::from_slice(&saved).unwrap();
    assert_eq!(restored.convert(2.)?, 100.);
    Ok(())
}

#[test]
fn common_factors_cancel_before_evaluating_a_zero_log_level() {
    // One hour is 60² seconds. Computing the two powers in binary64 would overflow.
    assert_eq!(convert(1., "W*(h/s)^256/(min/s)^512", "dBW"), 0.);
}

#[test]
fn a_reserved_symbol_does_not_block_the_spelled_out_unit() {
    assert!(Unit::parse("pH").is_err());
    assert_eq!(convert(1., "picohenry", "H"), 1e-12);
}

#[test]
fn measured_constants_cancel_by_identity_only() {
    let electron = unit("m_e");
    assert!(electron
        .div(&electron)
        .unwrap()
        .measurements()
        .next()
        .is_none());
    assert!(electron.converter_to(&unit("m_p")).is_err());
}

#[test]
fn a_device_pixel_has_no_fixed_physical_length() {
    assert_eq!(convert(1., "CSS_px", "in"), 1. / 96.);
    assert!(unit("px").converter_to(&unit("in")).is_err());
}

#[test]
fn electrical_units_cancel_only_within_the_same_realization() {
    let voltage = Quantity::new(12., "A_US*ohm_US").unwrap();
    assert_eq!(voltage.to("V_US").unwrap().value(), 12.);
    assert!(voltage.to("V_it").is_err());
}

#[test]
fn a_tenfold_ratio_depends_on_the_declared_decibel_role() -> Result<()> {
    let power = Unit::log_ratio("dB", LogKind::Power)?;
    let amplitude = Unit::log_ratio("dB", LogKind::Amplitude)?;
    let one = unit("1");
    assert_eq!(one.converter_to(&power)?.convert(10.)?, 10.);
    assert_eq!(one.converter_to(&amplitude)?.convert(10.)?, 20.);
    assert!(power.converter_to(&amplitude).is_err());
    assert!(power.converter_to(&unit("dBm")).is_err());
    Ok(())
}

#[test]
fn a_replayed_level_must_validate_its_local_reference() -> Result<()> {
    let registry = UnitRegistry::standard().define("lab_power", Quantity::new(0.5, "mW")?)?;
    let level = Unit::log_level(
        "dB",
        Quantity::new(2., registry.parse("lab_power")?)?,
        LogKind::Power,
    )?;
    let mut json = serde_json::to_value(level).unwrap();
    let restored: Unit = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(restored.converter_to(&unit("dBm"))?.convert(0.)?, 0.);
    json["logarithm"]["reference"]["bits"] = "0000000000000000".into();
    assert!(serde_json::from_value::<Unit>(json).is_err());
    Ok(())
}

#[test]
fn a_logarithmic_interval_must_have_two_distinct_physical_endpoints() -> Result<()> {
    let level = unit("mW").converter_to(&unit("dBm"))?;
    assert!(level.convert_interval((0., 2.)).is_err());
    let physical = level.inverse()?;
    assert_eq!(physical.convert(-3233.)?.to_bits(), 1);
    assert!(physical.convert(-3240.).is_err());
    // Both finite endpoints round to the same milliwatt reading.
    assert!(physical.convert_interval((0., f64::from_bits(1))).is_err());
    Ok(())
}

#[test]
fn reciprocal_axes_propagate_uncertainty_and_density_in_opposite_directions() -> Result<()> {
    let period = unit("s").converter_to_with(&unit("Hz"), Equivalency::period_frequency())?;
    assert_eq!(period.derivative(2.)?, -0.25);
    assert_eq!(period.propagate_uncertainty(2., 1.)?, 0.25);
    assert_eq!(period.convert_density(2., 1.)?, 4.);
    assert_eq!(period.convert_bin_density((2., 4.), 1.)?, 8.);
    assert!(period.convert_interval((-1., 1.)).is_err());
    Ok(())
}

#[test]
fn rms_pressure_requires_a_positive_convertible_reference() -> Result<()> {
    let rms = LogKind::RmsSoundPressure;
    assert!(Unit::parse("SPL").is_err());
    assert!(Unit::log_level("SPL", Quantity::new(0., "Pa")?, rms).is_err());
    assert!(Unit::log_level("SPL", Quantity::new(1., "W")?, rms).is_err());
    let level = Unit::log_level("SPL", Quantity::new(5., "µPa")?, rms)?;
    assert_eq!(unit("µPa").converter_to(&level)?.convert(50.)?, 20.);
    Ok(())
}

#[test]
fn air_and_water_pressure_zero_points_use_different_amplitude_references() {
    assert_eq!(convert(0., "dB_SPL_air", "µPa"), 20.);
    assert_eq!(convert(0., "dB_SPL_water", "µPa"), 1.);
    let offset = convert(0., "dB_SPL_air", "dB_SPL_water");
    assert!((offset - 20. * 20_f64.log10()).abs() < 1e-12);
}

#[test]
fn field_and_voltage_levels_cannot_be_interchanged() {
    assert!(unit("dBu_audio").converter_to(&unit("dBu_field")).is_err());
    assert_eq!(convert(0., "dBu_audio", "mV"), 775.);
    assert_eq!(convert(0., "dBu_field", "V/m"), 1e-6);
}

#[test]
fn regional_conventions_require_their_qualified_spellings() {
    assert_eq!(convert(1., "US_therm", "J"), 105_480_400.);
    assert_eq!(convert(1., "EC_therm", "J"), 105_506_000.);
    assert!(unit("therm").converter_to(&unit("J")).is_err());
}

#[test]
fn log_coordinates_drop_only_the_origin_and_keep_the_ratio_role() -> Result<()> {
    let power = unit("dBm").difference()?;
    let amplitude = unit("dBV").difference()?;
    assert_eq!(power, unit("dBW").difference()?);
    assert!(!power.is_compatible(&unit("dBm")));
    assert!(power.pow(-1)?.converter_to(&amplitude.pow(-1)?).is_err());
    assert!(!power.div(&amplitude)?.is_compatible(&unit("1")));
    Ok(())
}

#[test]
fn changing_the_logarithm_base_inverts_the_density_factor() -> Result<()> {
    let db = Unit::log_ratio("dB", LogKind::Power)?.difference()?;
    let np = Unit::log_ratio("Np", LogKind::Power)?.difference()?;
    assert_eq!(
        db.converter_to(&np)?.convert(-1.)?,
        -0.115_129_254_649_702_28
    );
    let density = db.pow(-1)?.converter_to(&np.pow(-1)?)?;
    assert_eq!(density.convert(1.)?, 8.685_889_638_065_037);
    Ok(())
}

#[test]
fn nonlinear_density_uses_the_position_before_changing_measure() -> Result<()> {
    let position = unit("mW").converter_to(&unit("dBm"))?;
    let input = position.source().difference()?.pow(-1)?;
    let output = position.target().difference()?.pow(-1)?;
    assert!(input.converter_to(&output).is_err());
    assert_eq!(position.convert_density(5., 1.)?, 1.151_292_546_497_023);
    // Nine milliwatts of support span ten decibels; the midpoint Jacobian is wrong.
    assert_eq!(position.convert_bin_density((1., 10.), 1.)?, 0.9);
    Ok(())
}

#[test]
fn log_coordinate_replay_rebuilds_the_scale_and_validates_the_role() -> Result<()> {
    let density = unit("dBm").difference()?.pow(-1)?;
    let local = UnitRegistry::standard().define("sample_weight", Quantity::new(2., "g")?)?;
    let weighted = local.parse("sample_weight")?.mul(&density)?;
    let target = unit("g/delta_Np[power]");
    let mut json = serde_json::to_value(weighted.converter_to(&target)?).unwrap();
    let restored: Converter = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(restored.convert(0.5)?, 8.685_889_638_065_037);
    json["target"]["expression"] = "g/delta_Np[amplitude]".into();
    assert!(serde_json::from_value::<Converter>(json).is_err());
    Ok(())
}
