//! Raw categorical identity is independent of display aliases and palette order.

use std::sync::Arc;

use crate::{data::RawKey, Error, Result};

pub(crate) fn shared_text(source: &str) -> Result<Arc<str>> {
    let bytes = std::alloc::Layout::array::<u8>(source.len())
        .map_err(|_| Error::Render("guide identity text layout overflow".into()))?;
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(bytes)
        .map_err(|_| Error::Render("guide identity Arc layout overflow".into()))?;
    Ok(Arc::from(super::source::copy_source_string(source)?))
}

macro_rules! raw_identity {
    ($name:ident) => {
        #[derive(Debug, Clone)]
        pub(crate) struct $name {
            token: Arc<str>,
            key: Arc<RawKey>,
        }

        impl $name {
            pub(crate) fn new(value: &str) -> Result<Self> {
                Ok(Self::from_shared(shared_text(value)?))
            }

            pub(crate) fn from_shared(token: Arc<str>) -> Self {
                let key = RawKey::from(token.as_ref());
                Self::from_key(token, key)
            }

            pub(crate) fn from_key(token: Arc<str>, key: RawKey) -> Self {
                Self {
                    token,
                    key: Arc::new(key),
                }
            }

            pub(crate) fn as_str(&self) -> &str {
                &self.token
            }

            pub(crate) fn key(&self) -> &RawKey {
                &self.key
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                self.key() == other.key()
            }
        }
        impl Eq for $name {}
    };
}

raw_identity!(RawField);
raw_identity!(RawCategory);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryKey {
    field: RawField,
    value: RawCategory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CategoryRef<'a> {
    pub(crate) field: &'a str,
    pub(crate) value: &'a str,
}

impl CategoryKey {
    /// Share an already-read source value without introducing guide validation.
    #[cfg(test)]
    pub(crate) fn new(field: RawField, value: impl Into<Arc<str>>) -> Self {
        Self {
            field,
            value: RawCategory::from_shared(value.into()),
        }
    }

    pub(crate) fn from_raw(field: RawField, value: RawCategory) -> Self {
        Self { field, value }
    }

    pub(crate) fn parts(&self) -> (&RawField, &RawCategory) {
        (&self.field, &self.value)
    }

    pub(crate) fn raw_key(&self) -> &RawKey {
        self.value.key()
    }

    pub(crate) fn token(&self) -> &str {
        self.value.as_str()
    }

    pub(crate) fn token_arc(&self) -> &Arc<str> {
        &self.value.token
    }

    /// String maps accept only the exact original UTF-8 identities.
    pub(crate) fn mapped_color(
        &self,
        map: &crate::scales::CategoricalColorMap,
    ) -> Result<crate::style::OpaqueColor> {
        let color = match self.value.key() {
            RawKey::String(value) => map.color_in(value),
            _ => None,
        };
        color.ok_or_else(|| {
            Error::Data(
                format!(
                    "categorical color map has no color for used raw key {:?}",
                    self.value.key()
                )
                .into(),
            )
        })
    }

    pub(crate) fn as_ref(&self) -> CategoryRef<'_> {
        CategoryRef {
            field: self.field.as_str(),
            value: self.value.as_str(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CategoryDomain {
    pub(crate) ordered: Vec<CategoryKey>,
}

impl CategoryDomain {
    #[cfg(test)]
    pub(crate) fn from_values(field: Option<&RawField>, values: Vec<String>) -> Result<Self> {
        Ok(Self {
            ordered: super::source::collect_source(values.into_iter().map(|value| {
                Ok(CategoryKey::new(
                    field.expect("prepared categorical field").clone(),
                    value,
                ))
            }))?,
        })
    }

    /// Build an ordered raw-key domain before projecting local renderer tokens.
    pub(crate) fn from_raw_order(field: &RawField, order: &[RawKey]) -> Result<Self> {
        let mut ordered = Vec::new();
        super::source::reserve_source(&mut ordered, order.len())?;
        let mut seen = std::collections::HashSet::new();
        seen.try_reserve(order.len())
            .map_err(|_| Error::Render("cannot reserve categorical raw-key index".into()))?;
        for key in order {
            crate::operation::check()?;
            if !seen.insert(key.clone()) {
                return Err(Error::Data(
                    format!("resolved categorical domain repeats raw key {key:?}").into(),
                ));
            }
            let token_text = crate::labels::format_raw_key_identity(key);
            let token = shared_text(&token_text)?;
            ordered.push(CategoryKey::from_raw(
                field.clone(),
                RawCategory::from_key(token, key.clone()),
            ));
        }
        Ok(Self { ordered })
    }

    pub(crate) fn from_source(
        field: &RawField,
        levels: impl IntoIterator<Item = impl AsRef<str>>,
        values: &crate::CategoryValues,
    ) -> Result<Self> {
        let keys = values.level_keys()?;
        let mut key_by_level = std::collections::HashMap::new();
        key_by_level
            .try_reserve(values.levels().len())
            .map_err(|_| Error::Render("cannot reserve categorical level index".into()))?;
        for (level, key) in values.levels().iter().zip(keys.iter()) {
            key_by_level.insert(level.as_str(), key);
        }
        let mut ordered = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for level in levels {
            let level = level.as_ref();
            let raw = if let Some(key) = key_by_level.get(level) {
                match *key {
                    RawKey::String(value) if value.as_str() == level => RawCategory::new(level)?,
                    _ => RawCategory::from_key(shared_text(level)?, (**key).clone()),
                }
            } else {
                // Preserve the missing-level diagnostic for levels outside the source dictionary.
                values.raw_category(level)?
            };
            let key = CategoryKey::from_raw(field.clone(), raw);
            if !seen.insert(key.raw_key().clone()) {
                return Err(Error::Data(
                    format!(
                        "resolved categorical domain repeats raw key {:?}",
                        key.value.key()
                    )
                    .into(),
                ));
            }
            super::source::reserve_source(&mut ordered, 1)?;
            ordered.push(key);
        }
        Ok(Self { ordered })
    }

    /// Keep the parent's actual ordered categories and use the local owner's
    /// actual captured renderer tokens for the categories it owns.
    pub(crate) fn project_for(
        &self,
        field: &RawField,
        values: &crate::CategoryValues,
    ) -> Result<Self> {
        let keys = values.level_keys()?;
        self.project_for_tokens(
            field,
            values
                .levels()
                .iter()
                .zip(keys.iter())
                .map(|(token, key)| (key, token.as_str())),
        )
    }

    /// Project one prepared local member token/key set onto this raw-key order.
    pub(crate) fn project_for_tokens<'a>(
        &self,
        field: &RawField,
        local: impl IntoIterator<Item = (&'a RawKey, &'a str)>,
    ) -> Result<Self> {
        let mut tokens: std::collections::HashMap<&'a RawKey, Arc<str>> =
            std::collections::HashMap::new();
        let mut occupied: std::collections::HashSet<Arc<str>> = std::collections::HashSet::new();
        for (key, token) in local {
            let token = shared_text(token)?;
            if !tokens.contains_key(key) {
                tokens.insert(key, Arc::clone(&token));
            }
            occupied.insert(token);
        }
        let mut ordered: Vec<CategoryKey> = Vec::new();
        super::source::reserve_source(&mut ordered, self.ordered.len())?;
        for (index, key) in self.ordered.iter().enumerate() {
            let value = if let Some(token) = tokens.get(key.value.key()) {
                RawCategory::from_key(Arc::clone(token), key.value.key().clone())
            } else {
                // An absent category still occupies its parent's palette slot.
                // Its private token cannot alias any of this plot's actual levels.
                let mut value = key.value.clone();
                if occupied.contains(value.as_str()) {
                    let mut token = format!("__lichtung_unused_color_{index}");
                    while occupied.contains(token.as_str()) {
                        super::source::reserve_source_string(&mut token, 1)?;
                        token.push('_');
                    }
                    value.token = shared_text(&token)?;
                }
                value
            };
            occupied.insert(Arc::clone(&value.token));
            ordered.push(CategoryKey::from_raw(field.clone(), value));
        }
        Ok(Self { ordered })
    }

    pub(crate) fn values(&self) -> impl ExactSizeIterator<Item = &str> + Clone {
        self.ordered.iter().map(|key| key.as_ref().value)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum CategoryOrderRef<'a> {
    Raw(&'a [String]),
    Keys(&'a CategoryDomain),
}

impl CategoryOrderRef<'_> {
    pub(crate) fn len(self) -> usize {
        match self {
            Self::Raw(values) => values.len(),
            Self::Keys(domain) => domain.ordered.len(),
        }
    }
}

impl<'a> CategoryOrderRef<'a> {
    pub(crate) fn values(self) -> impl ExactSizeIterator<Item = &'a str> + Clone {
        (0..self.len()).map(move |index| match self {
            Self::Raw(values) => values[index].as_str(),
            Self::Keys(domain) => domain.ordered[index].as_ref().value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_identity_compares_raw_field_and_value_across_independent_storage() {
        let field = || RawField::from_shared(Arc::from("cohort"));
        let first = CategoryKey::new(field(), String::from(" first "));
        let separately_owned = CategoryKey::new(field(), String::from(" first "));
        assert!(!Arc::ptr_eq(
            &first.value.token,
            &separately_owned.value.token
        ));
        assert_eq!(first, separately_owned);
        assert_ne!(first, CategoryKey::new(field(), "first"));
        assert_ne!(
            first,
            CategoryKey::new(RawField::from_shared(Arc::from("other")), " first ")
        );
        assert_eq!(first.as_ref().field, "cohort");
        assert_eq!(first.as_ref().value, " first ");
    }
}
