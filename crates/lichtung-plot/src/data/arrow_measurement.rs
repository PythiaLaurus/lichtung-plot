//! Scientific metadata of a selected Arrow field, shared by Parquet and
//! in-memory adapters. A free-standing array has no parent field metadata.
use super::CfTimeReference;
use crate::{
    units::{QuantityKind, Unit},
    Error, Result,
};

fn invalid(message: impl Into<String>) -> Error {
    Error::Data(message.into().into())
}

impl Unit {
    /// Encode the UTF-8 value of the Arrow field key `org.lichtung.plot.unit`.
    /// This includes the syntax, quantity kind, logarithmic reference and the
    /// exact closure of user definitions required to reconstruct the unit.
    pub fn to_arrow_metadata(&self) -> Result<String> {
        serde_json::to_string(self)
            .map(|declaration| format!("v1:{declaration}"))
            .map_err(|e| invalid(format!("cannot encode Arrow unit: {e}")))
    }

    /// Decode a versioned Arrow field value. `v1:mm` is the short form for
    /// a standard scientific expression. Use [`Self::to_arrow_metadata`] for
    /// other declarations, including custom definitions and explicit kinds.
    pub fn from_arrow_metadata(value: &str) -> Result<Self> {
        let value = value
            .strip_prefix("v1:")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("expected v1:<scientific unit or JSON declaration>"))?;
        if value.trim_start().starts_with('{') {
            serde_json::from_str(value).map_err(|e| invalid(format!("invalid Arrow unit: {e}")))
        } else {
            Self::parse(value)
        }
    }
}

/// A selected field's source type, before any conversion for display.
#[doc(hidden)]
pub enum ArrowMeasurement {
    Plain,
    Measurement(Unit),
    Time(CfTimeReference),
}

fn text(value: &[u8]) -> Result<&str> {
    std::str::from_utf8(value).map_err(|_| invalid("invalid UTF-8 in Arrow unit metadata"))
}

impl ArrowMeasurement {
    /// Read only the metadata owned by a recognized producer. Unknown binary
    /// attributes and arbitrary third-party `units` keys have no meaning here.
    pub fn decode<'a>(
        conventions: Option<&[u8]>,
        metadata: impl Fn(&str) -> Option<&'a [u8]>,
    ) -> Result<Self> {
        if metadata("ARROW:extension:name").is_some()
            || metadata("ARROW:extension:metadata").is_some()
        {
            return Err(invalid("unsupported Arrow extension metadata"));
        }
        let field = |key: &str| metadata(key).map(text).transpose();
        let native = field("org.lichtung.plot.unit")?
            .map(Unit::from_arrow_metadata)
            .transpose()?;
        // CF §2.6.1 allows the Conventions attribute to name other
        // conventions as well. Keep unrelated metadata opaque.
        let conventions = conventions.unwrap_or_default();
        let comma_separated = conventions.contains(&b',');
        let mut versions = conventions
            .split(|c| {
                if comma_separated {
                    *c == b','
                } else {
                    c.is_ascii_whitespace()
                }
            })
            .map(<[u8]>::trim_ascii)
            .filter(|v| v.starts_with(b"CF-"));
        let Some(version) = versions.next() else {
            return Ok(native.map_or(Self::Plain, Self::Measurement));
        };
        let Some(units) = field("units")? else {
            return Ok(native.map_or(Self::Plain, Self::Measurement));
        };
        if versions.any(|other| other != version) {
            return Err(invalid("conflicting CF versions"));
        }
        if !matches!(version, b"CF-1.10" | b"CF-1.11" | b"CF-1.12") {
            return Err(invalid("unsupported CF version"));
        }
        if units.split_whitespace().nth(1) == Some("since") {
            if native.is_some() {
                return Err(invalid("conflicting physical unit and CF time"));
            }
            let scale = field("time_scale")?;
            let policy = field("units_metadata")?;
            if policy.is_some_and(|s| s != "leap_seconds: none") {
                return Err(invalid("unsupported CF leap second policy"));
            }
            return CfTimeReference::parse(units, field("calendar")?, scale.or(policy))
                .map(Self::Time);
        }
        let cf = cf_measurement(units, field("units_metadata")?)?;
        if let Some(unit) = native {
            if !cf.accepts_declaration(&unit)? {
                return Err(invalid("conflicting physical units"));
            }
            return Ok(Self::Measurement(unit));
        }
        Ok(Self::Measurement(cf))
    }
}

// CF units have UDUNITS semantics. Restrict the exchange grammar to reviewed
// spellings; a valid scientific expression can have another meaning in CF.
fn cf_measurement(units: &str, policy: Option<&str>) -> Result<Unit> {
    let symbol = match units {
        "m" | "km" | "mm" | "cm" | "s" | "ms" | "h" | "kg" | "g" | "Pa" | "hPa" | "K" | "mol"
        | "1" | "Hz" | "W" | "J" | "A" | "V" | "N" | "%" | "rad" => units,
        "degree_Celsius" | "degrees_Celsius" | "degC" => "°C",
        "m s-1" | "m/s" => "m/s",
        "kg m-2" => "kg/m^2",
        "kg m-2 s-1" => "kg/m^2/s",
        "W m-2" => "W/m^2",
        _ => return Err(invalid(format!("unsupported CF unit {units:?}"))),
    };
    let unit = Unit::parse(symbol)?;
    match (symbol, policy) {
        // CF §3.1.2: even older files with no units_metadata must not
        // acquire an implicit on-scale temperature interpretation.
        ("K" | "°C", None | Some("temperature: unknown")) => {
            unit.with_kind(QuantityKind::TemperatureUnspecified)
        }
        (_, None) | ("K" | "°C", Some("temperature: on_scale")) => Ok(unit),
        ("K" | "°C", Some("temperature: difference")) => unit.difference(),
        (_, Some(value)) => Err(invalid(format!("unsupported CF units_metadata {value:?}"))),
    }
}
