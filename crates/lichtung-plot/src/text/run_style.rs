//! Sparse per-node overrides. Omission always means inheritance.

use super::{layout::Finite, FontStack, FontStyle, TextWeight};
use crate::{Color, Error, Result};

/// Explicit size, independent of the eventual fitted parent size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextRunSize {
    /// Fixed CSS pixels.
    Px(f64),
    /// Multiple of the direct parent's current em.
    Em(f64),
}

/// Overrides local to a run, applied after the owning block's complete style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextRunStyle {
    color: Option<Color>,
    family: Option<FontStack>,
    math_family: Option<FontStack>,
    weight: Option<TextWeight>,
    font_style: Option<FontStyle>,
    size: Option<(Finite, bool)>,
    underline: Option<bool>,
    strikethrough: Option<bool>,
    offset: Option<(Finite, Finite)>,
    language: Option<String>,
    features: Option<Vec<(String, u32)>>,
}

macro_rules! property {
    ($($name:ident: $ty:ty, $get:ident);+) => {$(
        #[doc=concat!("Override `",stringify!($name),"` on this run.")]
        #[must_use]
        pub fn $name(mut self, value:$ty)->Self {
            self.$name=Some(value);
            self
        }
        #[doc=concat!("Inspect the explicit `",stringify!($name),"` override.")]
        pub fn $get(&self)->Option<$ty> {self.$name.clone()}
    )+};
}

impl TextRunStyle {
    property! {
        family: FontStack, get_family;
        math_family: FontStack, get_math_family;
        color: Color, get_color;
        font_style: FontStyle, get_font_style;
        weight: TextWeight, get_weight;
        underline: bool, get_underline;
        strikethrough: bool, get_strikethrough
    }

    pub(crate) fn family_ref(&self) -> Option<&FontStack> {
        self.family.as_ref()
    }

    pub(crate) fn math_family_ref(&self) -> Option<&FontStack> {
        self.math_family.as_ref()
    }

    /// Set an absolute size in CSS pixels.
    pub fn font_size(self, px: f64) -> Result<Self> {
        self.with_size(px, false)
    }

    /// Set the size as a multiple of the direct parent's em.
    pub fn relative_size(self, em: f64) -> Result<Self> {
        self.with_size(em, true)
    }

    fn with_size(mut self, value: f64, relative: bool) -> Result<Self> {
        if !value.is_finite() || value <= 0.0 {
            return Err(Error::Data("run size must be finite and positive".into()));
        }
        self.size = Some((Finite::new(value)?, relative));
        Ok(self)
    }

    /// Inspect the explicit size and unit.
    pub fn get_font_size(&self) -> Option<TextRunSize> {
        self.size.map(|(v, relative)| {
            if relative {
                TextRunSize::Em(v.get())
            } else {
                TextRunSize::Px(v.get())
            }
        })
    }

    /// Set horizontal and baseline displacements in text-local CSS pixels.
    /// Positive values move right and raise the baseline, respectively.
    /// Nested shifts add without changing the logical advance.
    pub fn offset(mut self, horizontal: f64, baseline: f64) -> Result<Self> {
        self.offset = Some((Finite::new(horizontal)?, Finite::new(baseline)?));
        Ok(self)
    }

    /// Inspect the horizontal and baseline displacements.
    pub fn get_offset(&self) -> Option<(f64, f64)> {
        self.offset.map(|(x, y)| (x.get(), y.get()))
    }

    /// Set the shaping language, retaining its original spelling.
    pub fn language(mut self, language: impl Into<String>) -> Result<Self> {
        let language = language.into();
        if language.contains('_') || language.parse::<icu_locale::Locale>().is_err() {
            return Err(Error::Data("invalid run language tag".into()));
        }
        self.language = Some(language);
        Ok(self)
    }

    /// Inspect the shaping language, before inheritance.
    pub fn get_language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// Set ordered OpenType tag/value pairs. An empty list is an explicit reset.
    pub fn features<S: Into<String>>(
        mut self,
        features: impl IntoIterator<Item = (S, u32)>,
    ) -> Result<Self> {
        let mut checked = Vec::new();
        for (tag, value) in features {
            let tag = tag.into();
            if tag.len() != 4 || !tag.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
                return Err(Error::Data(
                    "OpenType feature tags need four printable ASCII bytes".into(),
                ));
            }
            checked.push((tag, value));
        }
        self.features = Some(checked);
        Ok(self)
    }

    /// Borrow the actual OpenType instructions in declaration order.
    pub fn get_features(&self) -> Option<&[(String, u32)]> {
        self.features.as_deref()
    }
}
