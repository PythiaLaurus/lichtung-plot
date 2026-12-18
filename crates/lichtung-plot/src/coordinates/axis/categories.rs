//! The original vector owns source slots. The distinct raw keys own band slots.
use super::{Axis, AxisData, AxisOrigin, AxisSource, Observed, NAME};
use crate::coordinates::CategoryLabelSelection;
use crate::data::{source::collect_source, AxisValues, KeyValues, RawKey};
use crate::formatting::Labels;
use crate::layout::DisplayTick;
use crate::{Error, Result, Text};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Categories {
    pub(super) keys: Vec<RawKey>,
    pub(super) ordered: bool,
    pub(super) labels: Labels,
    overrides: HashMap<RawKey, Text>,
    pub(super) selection: CategoryLabelSelection,
}

impl Categories {
    pub(super) fn collect(values: &AxisValues) -> Result<Option<Self>> {
        // Both dictionaries already deduplicate in first-observed order. An
        // adapter's string projection can be private; use its original keys.
        let source = match values {
            AxisValues::Category(column) => column.key_values(),
            AxisValues::Keys(column) => KeyValues::Raw(column.clone()),
            _ => return Ok(None),
        };
        let keys = match source {
            KeyValues::Strings(column) => {
                collect_source(column.levels().iter().map(|s| Ok(RawKey::from(s))))?
            }
            KeyValues::Raw(column) => collect_source(column.levels().iter().map(|key| {
                validate_key(key)?;
                Ok(key.clone())
            }))?,
        };
        Ok(Some(Self {
            keys,
            ..Self::default()
        }))
    }
}

fn validate_key(key: &RawKey) -> Result<()> {
    match key {
        RawKey::Unavailable(value) => Err(Error::Data(
            format!("{NAME}: unavailable category key: {}", value.reason()).into(),
        )),
        RawKey::Float(value) if !value.is_finite() => Err(Error::Data(
            format!("{NAME}: nonfinite category key {value}").into(),
        )),
        RawKey::Tuple(keys) => keys.iter().try_for_each(validate_key),
        RawKey::Interval(interval) => {
            validate_key(interval.left())?;
            validate_key(interval.right())
        }
        _ => Ok(()),
    }
}

impl AxisData {
    fn categories(&self) -> Option<&Categories> {
        match &self.observed {
            Observed::Categories(categories) => Some(categories),
            _ => None,
        }
    }
}

impl Axis {
    pub(super) fn categories(&self) -> Option<&Categories> {
        self.data()?.categories()
    }

    fn edit_categories(&mut self) -> Result<&mut Categories> {
        match &mut self.origin {
            AxisOrigin::Panel(_) => Err(Error::Data(
                "borrowed Canvas axis cannot configure independent category settings".into(),
            )),
            AxisOrigin::Data(data) => {
                if matches!(data.observed, Observed::Categories(_)) {
                    self.identity = crate::data::InstanceId::new();
                    if let Observed::Categories(categories) = &mut Arc::make_mut(data).observed {
                        return Ok(categories);
                    }
                }
                Err(Error::Data(
                    format!("{NAME}: category settings require categorical values").into(),
                ))
            }
            AxisOrigin::Window => Err(Error::Data(
                format!("{NAME}: category settings require categorical values").into(),
            )),
        }
    }

    /// The exact key at each zero-based tick index, before visual reversal.
    /// Repeated observations share one slot. See [Self::get_values] for source rows.
    pub fn get_category_keys(&self) -> Option<&[RawKey]> {
        Some(&self.categories()?.keys)
    }

    /// Supply a permutation of the complete original key domain, never display aliases.
    pub fn category_order(
        mut self,
        keys: impl IntoIterator<Item = impl Into<RawKey>>,
    ) -> Result<Self> {
        let categories = self.edit_categories()?;
        let mut remaining = HashSet::new();
        remaining
            .try_reserve(categories.keys.len())
            .map_err(|error| {
                Error::Data(format!("{NAME}: category order storage: {error}").into())
            })?;
        remaining.extend(categories.keys.iter());
        let ordered = collect_source(keys.into_iter().map(|key| {
            let key = key.into();
            if !remaining.remove(&key) {
                return Err(Error::Data(
                    format!("{NAME}: unknown or repeated category key {key:?}").into(),
                ));
            }
            Ok(key)
        }))?;
        if let Some(key) = categories.keys.iter().find(|key| remaining.contains(key)) {
            return Err(Error::Data(
                format!("{NAME}: category order omits {key:?}").into(),
            ));
        }
        categories.keys = ordered;
        categories.ordered = true;
        Ok(self)
    }

    /// Select which category labels to paint without dropping or renumbering ticks.
    pub fn category_labels(mut self, selection: CategoryLabelSelection) -> Result<Self> {
        self.edit_categories()?.selection = selection;
        Ok(self)
    }

    /// Apply automatic category display rules. Canvas-wide rules can replace them.
    pub fn labels(mut self, labels: Labels) -> Result<Self> {
        self.edit_categories()?.labels = labels;
        Ok(self)
    }

    /// Set a verbatim label on one original category key. This takes precedence
    /// over automatic labels, including a Canvas-wide policy.
    pub fn category_label(
        mut self,
        key: impl Into<RawKey>,
        label: impl Into<Text>,
    ) -> Result<Self> {
        let key = key.into();
        let categories = self.edit_categories()?;
        if !categories.keys.contains(&key) {
            return Err(Error::Data(
                format!("{NAME}: unknown category key {key:?}").into(),
            ));
        }
        let label = label.into();
        label.validate_content("independent category label")?;
        categories.overrides.insert(key, label);
        Ok(self)
    }

    /// Borrow the authored override for this key, without resolving automatic labels.
    pub fn get_category_label(&self, key: &RawKey) -> Option<&Text> {
        self.categories()?.overrides.get(key)
    }
}

impl AxisSource {
    pub(crate) fn category_keys(&self) -> Option<&[RawKey]> {
        Some(&self.standalone_data()?.categories()?.keys)
    }

    pub(crate) fn category_ticks(&self, canvas: Option<&Labels>) -> Result<Vec<DisplayTick>> {
        let Some(categories) = self.standalone_data().and_then(AxisData::categories) else {
            return Ok(Vec::new());
        };
        let policy = canvas.unwrap_or(&categories.labels);
        let labels = policy.axis_category_labels(&categories.keys, &categories.overrides)?;
        crate::layout::panel::category_ticks(labels, false, false, DisplayTick::new)
    }
}
