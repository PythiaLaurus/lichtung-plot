//! Translate verified producer definitions, never display strings or converted data.
use super::{
    array::{self, Scratch},
    external::version,
    instance, pandas,
};
use lichtung_plot::units::{Quantity, Unit, UnitRegistry};
use pyo3::{
    exceptions::PyTypeError,
    prelude::*,
    types::{PyBool, PyDict, PyInt},
};

pub(super) fn is_vector(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(instance(v, "pint", "Quantity")?
        || instance(v, "pint_pandas", "PintArray")?
        || instance(v, "astropy.units", "Quantity")?
        || instance(v, "astropy.table", "Column")?)
}

fn unsupported(name: &str) -> PyErr {
    PyTypeError::new_err(format!(
        "unverified external unit {name:?}; provide raw values and an explicit native unit"
    ))
}

fn expression(factors: Vec<(String, i32)>) -> String {
    let mut terms = Vec::new();
    for (symbol, power) in factors {
        if power == 1 {
            terms.push(symbol);
        } else {
            terms.push(format!("{symbol}^{power}"));
        }
    }
    if terms.is_empty() {
        "1".to_owned()
    } else {
        terms.join("*")
    }
}

fn exponent(value: &Bound<'_, PyAny>) -> PyResult<i32> {
    if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
        return Err(unsupported("non-integer exponent"));
    }
    value.extract()
}

// Check whole names before splitting. Only these producer bases have
// corresponding decimal-prefix families in the scientific grammar.
fn astropy_base(name: &str) -> Option<&str> {
    match name {
        "m" | "s" | "g" | "K" | "mol" | "A" | "cd" | "rad" | "sr" | "Hz" | "N" | "J" | "W"
        | "Pa" | "V" | "C" | "Bq" | "eV" | "lm" | "lx" | "T" | "Wb" | "H" | "F" | "S" | "Gy"
        | "Sv" | "kat" | "bar" | "arcsec" | "pc" | "Jy" | "bit" | "G" => Some(name),
        "l" => Some("L"),
        "byte" => Some("B"),
        "Ohm" => Some("Ω"),
        _ => None,
    }
}

fn prefixed(prefix: &str, base: &str) -> String {
    match (prefix, base) {
        ("d", "B") => "decibyte".into(),
        ("p", "H") => "picohenry".into(),
        ("h", "bar") => "hectobar".into(),
        ("f", "m") => "femtometer".into(),
        _ => format!("{prefix}{base}"),
    }
}

fn astropy_symbol(name: &str) -> PyResult<String> {
    let symbol = match name {
        "min" | "h" | "d" | "yr" | "deg" | "arcmin" | "mas" | "erg" | "lyr" | "t" => name,
        "ct" => "count",
        "percent" => "%",
        "Angstrom" => "Å",
        "AU" => "au",
        "deg_C" => "°C",
        _ => {
            if let Some(base) = astropy_base(name) {
                return Ok(base.to_owned());
            }
            for (_, symbol, _) in PREFIXES {
                let spelling = if symbol == "µ" { "u" } else { symbol };
                if let Some(base) = name.strip_prefix(spelling).and_then(astropy_base) {
                    return Ok(prefixed(symbol, base));
                }
            }
            return Err(unsupported(name));
        }
    };
    Ok(symbol.to_owned())
}

fn astropy(unit: &Bound<'_, PyAny>) -> PyResult<String> {
    let units = PyModule::import(unit.py(), "astropy.units")?;
    if !instance(unit, "astropy.units", "UnitBase")? || !unit.getattr("scale")?.eq(1)? {
        return Err(unsupported("scaled or nonstandard Astropy unit"));
    }
    let bases = unit.getattr("bases")?;
    let powers = unit.getattr("powers")?;
    if bases.len()? != powers.len()? {
        return Err(unsupported("Astropy factors"));
    }
    let mut terms = Vec::new();
    for i in 0..bases.len()? {
        unit.py().check_signals()?;
        let base = bases.get_item(i)?;
        let name = base.getattr("name")?.extract::<String>()?;
        let symbol = astropy_symbol(&name)?;
        if !base.is(units.getattr(&name)?) {
            return Err(unsupported(&name));
        }
        terms.push((symbol, exponent(&powers.get_item(i)?)?));
    }
    Ok(expression(terms))
}

// These are producer-side signatures only. No measurement is rescaled here.
// References are traversed so a redefined parent cannot hide behind a prefix.
type Signature = (
    &'static str,
    f64,
    Option<f64>,
    &'static [(&'static str, i32)],
);
fn signature(name: &str) -> Option<Signature> {
    let scale: (&'static str, f64, &'static [(&'static str, i32)]) = match name {
        "meter" => ("m", 1., &[("[length]", 1)]),
        "second" => ("s", 1., &[("[time]", 1)]),
        "gram" => ("g", 1., &[("[mass]", 1)]),
        "kelvin" => ("K", 1., &[("[temperature]", 1)]),
        "ampere" => ("A", 1., &[("[current]", 1)]),
        "candela" => ("cd", 1., &[("[luminosity]", 1)]),
        "mole" => ("mol", 1., &[("[substance]", 1)]),
        "radian" => ("rad", 1., &[("[]", 1)]),
        "degree" => ("deg", 1. / 180., &[("π", 1), ("radian", 1)]),
        "π" => ("π", std::f64::consts::PI, &[]),
        "minute" => ("min", 60., &[("second", 1)]),
        "hour" => ("h", 60., &[("minute", 1)]),
        "day" => ("d", 24., &[("hour", 1)]),
        "hertz" => ("Hz", 1., &[("second", -1)]),
        "newton" => ("N", 1., &[("kilogram", 1), ("meter", 1), ("second", -2)]),
        "pascal" => ("Pa", 1., &[("newton", 1), ("meter", -2)]),
        "joule" => ("J", 1., &[("newton", 1), ("meter", 1)]),
        "watt" => ("W", 1., &[("joule", 1), ("second", -1)]),
        "volt" => ("V", 1., &[("joule", 1), ("coulomb", -1)]),
        "coulomb" => ("C", 1., &[("ampere", 1), ("second", 1)]),
        "liter" => ("L", 1., &[("decimeter", 3)]),
        "steradian" => ("sr", 1., &[("radian", 2)]),
        "arcminute" => ("arcmin", 1. / 60., &[("degree", 1)]),
        "arcsecond" => ("arcsec", 1. / 60., &[("arcminute", 1)]),
        "angstrom" => ("Å", 1e-10, &[("meter", 1)]),
        "astronomical_unit" => ("au", 149_597_870_700., &[("meter", 1)]),
        "year" => ("yr", 365.25, &[("day", 1)]),
        "speed_of_light" => ("c", 299_792_458., &[("m", 1), ("s", -1)]),
        "light_year" => ("ly", 1., &[("speed_of_light", 1), ("julian_year", 1)]),
        "elementary_charge" => ("e", 1.602_176_634e-19, &[("C", 1)]),
        "electron_volt" => ("eV", 1., &[("e", 1), ("volt", 1)]),
        "ohm" => ("Ω", 1., &[("volt", 1), ("ampere", -1)]),
        "farad" => ("F", 1., &[("coulomb", 1), ("volt", -1)]),
        "weber" => ("Wb", 1., &[("volt", 1), ("second", 1)]),
        "tesla" => ("T", 1., &[("weber", 1), ("meter", -2)]),
        "henry" => ("H", 1., &[("weber", 1), ("ampere", -1)]),
        "siemens" => ("S", 1., &[("ampere", 1), ("volt", -1)]),
        "lumen" => ("lm", 1., &[("candela", 1), ("steradian", 1)]),
        "lux" => ("lx", 1., &[("lumen", 1), ("meter", -2)]),
        "gray" => ("Gy", 1., &[("joule", 1), ("kilogram", -1)]),
        "sievert" => ("Sv", 1., &[("joule", 1), ("kilogram", -1)]),
        "katal" => ("kat", 1., &[("mole", 1), ("second", -1)]),
        "bar" => ("bar", 1e5, &[("pascal", 1)]),
        "standard_atmosphere" => ("atm", 101_325., &[("Pa", 1)]),
        "count" => ("count", 1., &[("[]", 1)]),
        "counts_per_second" => ("cps", 1., &[("count", 1), ("second", -1)]),
        "becquerel" => ("Bq", 1., &[("counts_per_second", 1)]),
        "percent" => ("%", 0.01, &[]),
        "bit" => ("bit", 1., &[("[]", 1)]),
        "byte" => ("B", 8., &[("bit", 1)]),
        "metric_ton" => ("t", 1000., &[("kilogram", 1)]),
        "dyne" => ("dyn", 1., &[("gram", 1), ("centimeter", 1), ("second", -2)]),
        "erg" => ("erg", 1., &[("dyne", 1), ("centimeter", 1)]),
        "watt_hour" => ("Wh", 1., &[("watt", 1), ("hour", 1)]),
        "degree_Celsius" => return Some(("°C", 1., Some(273.15), &[("kelvin", 1)])),
        "degree_Fahrenheit" => {
            return Some((
                "°F",
                5. / 9.,
                Some(255.372_222_222_222_23),
                &[("kelvin", 1)],
            ))
        }
        "delta_degree_Celsius" => ("Δ°C", 1., &[("kelvin", 1)]),
        "delta_degree_Fahrenheit" => ("Δ°F", 5. / 9., &[("kelvin", 1)]),
        _ => return None,
    };
    Some((scale.0, scale.1, None, scale.2))
}

const PREFIXES: [(&str, &str, f64); 24] = [
    ("quecto", "q", 1e-30),
    ("ronto", "r", 1e-27),
    ("yocto", "y", 1e-24),
    ("zepto", "z", 1e-21),
    ("atto", "a", 1e-18),
    ("femto", "f", 1e-15),
    ("pico", "p", 1e-12),
    ("nano", "n", 1e-9),
    ("micro", "µ", 1e-6),
    ("milli", "m", 1e-3),
    ("centi", "c", 1e-2),
    ("deci", "d", 1e-1),
    ("deca", "da", 1e1),
    ("hecto", "h", 1e2),
    ("kilo", "k", 1e3),
    ("mega", "M", 1e6),
    ("giga", "G", 1e9),
    ("tera", "T", 1e12),
    ("peta", "P", 1e15),
    ("exa", "E", 1e18),
    ("zetta", "Z", 1e21),
    ("yotta", "Y", 1e24),
    ("ronna", "R", 1e27),
    ("quetta", "Q", 1e30),
];

// Pint's constant definitions can refer to short aliases. Confirm that
// each alias still identifies the reviewed parent before following it.
fn canonical_parent(key: &str) -> &str {
    match key {
        "m" => "meter",
        "s" => "second",
        "C" => "coulomb",
        "e" => "elementary_charge",
        "Pa" => "pascal",
        "julian_year" => "year",
        _ => key,
    }
}

fn definition(defs: &Bound<'_, PyAny>, name: &str) -> PyResult<String> {
    let def = defs.get_item(name)?;
    let reference = def.getattr("reference")?;
    let (symbol, scale, offset) = if let Some((symbol, scale, offset, parents)) = signature(name) {
        if parents.len() != reference.len()? {
            return Err(unsupported(name));
        }
        for &(key, power) in parents {
            if exponent(&reference.get_item(key)?)? != power {
                return Err(unsupported(name));
            }
            if !key.starts_with('[') {
                let parent = canonical_parent(key);
                if parent != key && !defs.get_item(key)?.is(defs.get_item(parent)?) {
                    return Err(unsupported(key));
                }
                definition(defs, parent)?;
            }
        }
        (symbol.to_owned(), scale, offset)
    } else {
        let (prefix, symbol, scale) = PREFIXES
            .into_iter()
            .find(|(p, _, _)| name.starts_with(p))
            .ok_or_else(|| unsupported(name))?;
        let parent = &name[prefix.len()..];
        if signature(parent).is_none()
            || reference.len()? != 1
            || exponent(&reference.get_item(parent)?)? != 1
        {
            return Err(unsupported(name));
        }
        let base = definition(defs, parent)?;
        let token = match base.as_str() {
            "erg" => format!("{prefix}erg"),
            "m" | "s" | "g" | "K" | "mol" | "A" | "cd" | "rad" | "sr" | "Hz" | "N" | "J" | "W"
            | "Pa" | "V" | "C" | "Bq" | "eV" | "lm" | "lx" | "T" | "Wb" | "H" | "F" | "S"
            | "Gy" | "Sv" | "kat" | "bar" | "arcsec" | "bit" | "B" | "Ω" | "L" | "dyn" | "Wh" => {
                prefixed(symbol, &base)
            }
            _ => return Err(unsupported(name)),
        };
        (token, scale, None)
    };
    let converter = def.getattr("converter")?;
    let (module, class) = if offset.is_some() {
        (
            "pint.facets.nonmultiplicative.definitions",
            "OffsetConverter",
        )
    } else {
        ("pint.facets.plain.definitions", "ScaleConverter")
    };
    if !converter
        .get_type()
        .is(PyModule::import(defs.py(), module)?.getattr(class)?)
        || !converter.getattr("scale")?.eq(scale)?
    {
        return Err(unsupported(name));
    }
    if let Some(offset) = offset {
        if !converter.getattr("offset")?.eq(offset)? {
            return Err(unsupported(name));
        }
    }
    Ok(symbol)
}

// Translate each custom definition once. A registry may contain shared
// parents, cycles or arbitrarily long chains; never recurse into user data.
#[derive(Default)]
struct Definitions {
    scope: UnitRegistry,
    resolved: std::collections::HashMap<String, String>,
}

impl Definitions {
    fn resolve(&mut self, registry: &Bound<'_, PyAny>, mut name: String) -> PyResult<String> {
        use std::collections::HashSet;
        let defs = registry.getattr("_units")?;
        let mut seen = HashSet::new();
        let mut chain = Vec::new();
        let mut base = loop {
            registry.py().check_signals()?;
            if let Some(known) = self.resolved.get(&name) {
                break known.clone();
            }
            if signature(&name).is_some()
                || PREFIXES.iter().any(|(prefix, _, _)| {
                    name.strip_prefix(prefix)
                        .is_some_and(|s| signature(s).is_some())
                })
            {
                let symbol = definition(&defs, &name)?;
                self.resolved.insert(name, symbol.clone());
                break symbol;
            }
            if !seen.insert(name.clone()) {
                return Err(unsupported(&name));
            }
            let (parent, factor) = relative(registry, &defs, &name)?;
            chain.push((name, factor));
            name = parent;
        };
        for (name, factor) in chain.into_iter().rev() {
            registry.py().check_signals()?;
            let unit = self.scope.parse(&base).map_err(crate::native_error)?;
            let quantity = Quantity::new(factor, unit).map_err(crate::native_error)?;
            self.scope = self
                .scope
                .define(&name, quantity)
                .map_err(crate::native_error)?;
            self.resolved.insert(name.clone(), name.clone());
            base = name;
        }
        Ok(base)
    }
}

// Accept an explicitly named, single-parent relative definition after
// checking the producer's converter and canonicalizing its parent alias.
fn relative(
    registry: &Bound<'_, PyAny>,
    defs: &Bound<'_, PyAny>,
    name: &str,
) -> PyResult<(String, f64)> {
    let def = defs.get_item(name)?;
    let reference = def.getattr("reference")?;
    let converter = def.getattr("converter")?;
    if !def.getattr("name")?.eq(name)?
        || reference.len()? != 1
        || !converter.get_type().is(PyModule::import(
            registry.py(),
            "pint.facets.plain.definitions",
        )?
        .getattr("ScaleConverter")?)
    {
        return Err(unsupported(name));
    }
    let key = reference
        .try_iter()?
        .next()
        .ok_or_else(|| unsupported(name))??;
    if exponent(&reference.get_item(&key)?)? != 1 || key.extract::<String>()?.starts_with('[') {
        return Err(unsupported(name));
    }
    let parent = registry
        .call_method1("get_name", (&key,))?
        .extract::<String>()?;
    let scalar = converter.getattr("scale")?;
    let factor = scalar.extract::<f64>()?;
    if !scalar.eq(factor)? {
        return Err(unsupported(name));
    }
    Ok((parent, factor))
}

fn pint(unit: &Bound<'_, PyAny>) -> PyResult<Unit> {
    version(&PyModule::import(unit.py(), "pint")?, &["0.24.4", "0.26.2"])?;
    if !instance(unit, "pint", "Unit")? {
        return Err(unsupported("unknown Pint carrier"));
    }
    let registry = unit.getattr("_REGISTRY")?;
    let mut definitions = Definitions::default();
    let units = unit.getattr("_units")?;
    let mut terms = Vec::new();
    for name in units.try_iter()? {
        let name = name?;
        terms.push((
            definitions.resolve(&registry, name.extract()?)?,
            exponent(&units.get_item(&name)?)?,
        ));
    }
    definitions
        .scope
        .parse(&expression(terms))
        .map_err(crate::native_error)
}

pub(super) fn pint_array(array: &Bound<'_, PyAny>) -> PyResult<Scratch> {
    version(
        &PyModule::import(array.py(), "pint_pandas")?,
        &["0.7.1", "0.8.0"],
    )?;
    let dtype = array.getattr("dtype")?;
    if !instance(array, "pint_pandas", "PintArray")?
        || !instance(&dtype, "pint_pandas", "PintType")?
    {
        return Err(unsupported("PintArray"));
    }
    let unit = pint(&dtype.getattr("units")?)?;
    let data = array.getattr("data")?;
    let storage = dtype.getattr("subdtype")?;
    if !data.getattr("dtype")?.eq(&storage)? || data.len()? != array.len()? {
        return Err(crate::data_error("PintArray storage mismatch"));
    }
    let kind = pandas::logical_dtype(&storage)?
        .filter(|k| k.numeric())
        .ok_or_else(|| unsupported("PintArray storage"))?;
    let mask = array.call_method0("isna")?;
    let kwargs = PyDict::new(array.py());
    kwargs.set_item(
        "dtype",
        PyModule::import(array.py(), "numpy")?.getattr("object_")?,
    )?;
    kwargs.set_item("copy", true)?;
    kwargs.set_item("na_value", array.py().None())?;
    let payload = data.call_method("to_numpy", (), Some(&kwargs))?;
    let rows = array.len()?;
    let values = array::boxed(
        &array::list_payload(&payload)?,
        &array::missing(&mask, &[rows])?,
        (rows, 1),
        kind,
    )?;
    values.measured(unit)
}

pub(super) fn vector(value: &Bound<'_, PyAny>) -> PyResult<Scratch> {
    if instance(value, "pint_pandas", "PintArray")? {
        return pint_array(value);
    }
    let (magnitude, unit) = if instance(value, "pint", "Quantity")? {
        (
            value.getattr("magnitude")?,
            Some(pint(&value.getattr("units")?)?),
        )
    } else {
        version(
            &PyModule::import(value.py(), "astropy")?,
            super::external::ASTROPY,
        )?;
        let unit = value.getattr("unit")?;
        let unit = if unit.is_none() {
            None
        } else {
            Some(Unit::parse(&astropy(&unit)?).map_err(crate::native_error)?)
        };
        let data = value.getattr("value")?;
        let data = if instance(&data, "astropy.utils.masked", "MaskedNDArray")? {
            let kwargs = PyDict::new(value.py());
            kwargs.set_item("mask", data.getattr("mask")?)?;
            PyModule::import(value.py(), "numpy")?
                .getattr("ma")?
                .call_method("array", (data.getattr("unmasked")?,), Some(&kwargs))?
        } else {
            data
        };
        (data, unit)
    };
    let (values, rank) = array::numpy(&magnitude)?;
    if rank != 1 {
        return Err(PyTypeError::new_err(
            "external quantities require a one-dimensional variable",
        ));
    }
    match unit {
        Some(unit) => values.measured(unit),
        None => Ok(values),
    }
}
