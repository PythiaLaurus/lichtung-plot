//! Presentation policy for automatically sourced plot labels.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelMode {
    Humanized,
    Raw,
}

/// Immutable presentation rules for labels inferred from data identities.
///
/// Explicit chart text such as axis-label overrides, titles, and captions is
/// always rendered verbatim. Aliases take precedence over the selected
/// humanized or raw fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labels {
    mode: LabelMode,
    aliases: Option<Arc<BTreeMap<String, String>>>,
    key_aliases: Option<Arc<HashMap<crate::data::RawKey, BTreeMap<String, String>>>>,
    captured: Option<Arc<BTreeMap<String, CapturedLabel>>>,
    positions: Option<Arc<BTreeMap<(usize, usize), String>>>,
    grid_axes: [Option<Arc<[String]>>; 2],
    grid_rows: Option<Arc<GridRowLabels>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapturedLabel {
    key: Option<crate::data::RawKey>,
    display: String,
    position: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GridRowLabels {
    values: crate::CategoryValues,
    displays: Vec<String>,
}

impl Default for Labels {
    fn default() -> Self {
        Self::humanized()
    }
}

impl Labels {
    /// Humanize automatically sourced column names and categorical values.
    #[must_use]
    pub const fn humanized() -> Self {
        Self {
            mode: LabelMode::Humanized,
            aliases: None,
            key_aliases: None,
            captured: None,
            positions: None,
            grid_axes: [None, None],
            grid_rows: None,
        }
    }

    /// Render automatically sourced labels exactly as represented by the plot data.
    #[must_use]
    pub const fn raw() -> Self {
        Self {
            mode: LabelMode::Raw,
            aliases: None,
            key_aliases: None,
            captured: None,
            positions: None,
            grid_axes: [None, None],
            grid_rows: None,
        }
    }

    /// Whether automatically sourced labels use the humanized fallback.
    #[must_use]
    pub const fn is_humanized(&self) -> bool {
        matches!(self.mode, LabelMode::Humanized)
    }

    /// Configured alias projections in raw-key order, before text validation.
    ///
    /// `None` preserves the absence of an aliases collection. Reading this view
    /// neither normalizes display text nor checks a complete label domain.
    pub fn get_aliases(&self) -> Option<impl ExactSizeIterator<Item = (&str, &str)> + '_> {
        if self.aliases.is_none() && self.captured.is_none() {
            return None;
        }
        let keys = self
            .aliases
            .iter()
            .flat_map(|aliases| aliases.keys())
            .chain(self.captured.iter().flat_map(|captured| captured.keys()))
            .collect::<std::collections::BTreeSet<_>>();
        Some(
            keys.into_iter()
                .map(|raw| (raw.as_str(), self.alias_display(raw).expect("actual alias"))),
        )
    }

    pub(crate) fn authored_aliases(&self) -> Option<impl Iterator<Item = (&str, &str)> + '_> {
        self.aliases.as_ref().map(|aliases| {
            aliases
                .iter()
                .map(|(raw, display)| (raw.as_str(), display.as_str()))
        })
    }

    pub(crate) fn captured_identity(&self, token: &str) -> Option<(&crate::data::RawKey, &str)> {
        let entry = self.captured.as_ref()?.get(token)?;
        Some((entry.key.as_ref()?, entry.display.as_str()))
    }

    pub(crate) fn authored_key_aliases(
        &self,
    ) -> impl Iterator<Item = (&crate::data::RawKey, &str, &str)> {
        self.key_aliases.iter().flat_map(|aliases| {
            aliases.iter().flat_map(|(key, values)| {
                values
                    .iter()
                    .map(move |(name, label)| (key, name.as_str(), label.as_str()))
            })
        })
    }

    pub(crate) fn key_alias(
        mut self,
        key: crate::data::RawKey,
        name: String,
        label: String,
    ) -> Self {
        Arc::make_mut(
            self.key_aliases
                .get_or_insert_with(|| Arc::new(HashMap::new())),
        )
        .entry(key)
        .or_default()
        .insert(name, label);
        self
    }

    /// Add one exact raw-identity to display-label mapping.
    #[must_use]
    pub fn alias(mut self, raw: impl Into<String>, display: impl Into<String>) -> Self {
        Arc::make_mut(
            self.aliases
                .get_or_insert_with(|| Arc::new(BTreeMap::new())),
        )
        .insert(raw.into(), display.into());
        self
    }

    /// Add exact raw-identity to display-label mappings.
    #[must_use]
    pub fn aliases<I, R, D>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = (R, D)>,
        R: Into<String>,
        D: Into<String>,
    {
        for (raw, display) in aliases {
            self = self.alias(raw, display);
        }
        self
    }

    /// Preserve the actual binding-time projection independently of authored aliases.
    #[doc(hidden)]
    #[must_use]
    pub fn capture_alias(
        mut self,
        raw: impl Into<String>,
        key: Option<crate::data::RawKey>,
        display: impl Into<String>,
    ) -> Self {
        Arc::make_mut(
            self.captured
                .get_or_insert_with(|| Arc::new(BTreeMap::new())),
        )
        .insert(
            raw.into(),
            CapturedLabel {
                key,
                display: display.into(),
                position: None,
            },
        );
        self
    }

    /// Capture the default display of a genuine grid position.
    #[doc(hidden)]
    #[must_use]
    pub fn capture_grid_label(
        mut self,
        raw: impl Into<String>,
        axis: usize,
        index: usize,
        display: impl Into<String>,
    ) -> Self {
        Arc::make_mut(
            self.captured
                .get_or_insert_with(|| Arc::new(BTreeMap::new())),
        )
        .insert(
            raw.into(),
            CapturedLabel {
                key: None,
                display: display.into(),
                position: Some((axis, index)),
            },
        );
        self
    }

    pub(crate) fn captured_position(&self, token: &str) -> Option<(usize, usize)> {
        self.captured.as_ref()?.get(token)?.position
    }

    pub(crate) fn authored_positions(&self) -> impl Iterator<Item = ((usize, usize), &str)> {
        self.positions.iter().flat_map(|values| {
            values
                .iter()
                .map(|(position, label)| (*position, label.as_str()))
        })
    }

    pub(crate) fn position_alias(mut self, axis: usize, index: usize, label: String) -> Self {
        Arc::make_mut(
            self.positions
                .get_or_insert_with(|| Arc::new(BTreeMap::new())),
        )
        .insert((axis, index), label);
        self
    }

    fn clear_grid_axis(&mut self, axis: usize) {
        self.grid_axes[axis] = None;
        if let Some(aliases) = &mut self.positions {
            Arc::make_mut(aliases).retain(|(owner, _), _| *owner != axis);
        }
        if let (Some(aliases), Some(captured)) = (&mut self.aliases, &self.captured) {
            Arc::make_mut(aliases).retain(|token, _| {
                captured
                    .get(token)
                    .and_then(|entry| entry.position)
                    .is_none_or(|(owner, _)| owner != axis)
            });
        }
        if axis == 0 {
            self.grid_rows = None;
        }
    }

    /// Assign literal display labels to the actual grid axis positions.
    #[doc(hidden)]
    #[must_use]
    pub fn grid_axis_labels(mut self, axis: usize, labels: Vec<String>) -> Self {
        self.clear_grid_axis(axis);
        self.grid_axes[axis] = Some(labels.into());
        self
    }

    /// Keep the original row-label binding independently of the resolved text.
    #[doc(hidden)]
    pub fn bind_grid_rows(
        mut self,
        values: crate::CategoryValues,
        displays: Vec<String>,
    ) -> crate::Result<Self> {
        self.clear_grid_axis(0);
        self.restore_grid_rows(values, displays)
    }

    pub(crate) fn restore_grid_rows(
        mut self,
        values: crate::CategoryValues,
        displays: Vec<String>,
    ) -> crate::Result<Self> {
        if values.len() != displays.len()
            || (0..values.len()).any(|slot| values.is_valid(slot) != Some(true))
        {
            return Err(Error::Data(
                "grid row label values must align and be present".into(),
            ));
        }
        self.grid_rows = Some(Arc::new(GridRowLabels { values, displays }));
        Ok(self)
    }

    pub(crate) fn grid_axis_values(&self, axis: usize) -> Option<&[String]> {
        self.grid_axes[axis].as_deref()
    }

    pub(crate) fn validate_grid_labels(&self, shape: &[usize]) -> crate::Result<()> {
        for (axis, labels) in self.grid_axes.iter().enumerate() {
            if let Some(labels) = labels {
                if shape.get(axis) != Some(&labels.len()) {
                    return Err(Error::Data(
                        "literal grid labels must match the actual axis length".into(),
                    ));
                }
            }
        }
        for ((axis, index), _) in self.authored_positions() {
            if shape.get(axis).is_none_or(|extent| index >= *extent) {
                return Err(Error::Data(
                    "grid display position is outside its actual axis".into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn grid_row_values(&self) -> Option<&crate::CategoryValues> {
        self.grid_rows.as_ref().map(|rows| &rows.values)
    }

    pub(crate) fn captured_display(&self, raw: &str) -> Option<&str> {
        self.captured
            .as_ref()?
            .get(raw)
            .map(|entry| entry.display.as_str())
    }

    /// Retain captured identities when replacing an authored label policy.
    pub(crate) fn with_captured_aliases_from(mut self, source: &Self) -> Self {
        if let Some(captured) = &mut self.captured {
            if let Some(source) = &source.captured {
                if !Arc::ptr_eq(captured, source) {
                    let captured = Arc::make_mut(captured);
                    for (raw, entry) in source.iter() {
                        captured.entry(raw.clone()).or_insert_with(|| entry.clone());
                    }
                }
            }
        } else {
            self.captured.clone_from(&source.captured);
        }
        self
    }

    /// Apply this authored parent policy to one actual captured child.
    pub(crate) fn for_captured_source(&self, source: &Self) -> Self {
        Self {
            mode: self.mode,
            aliases: self.aliases.clone(),
            key_aliases: self.key_aliases.clone(),
            captured: source.captured.clone(),
            positions: self.positions.clone(),
            grid_axes: self.grid_axes.clone(),
            grid_rows: None,
        }
    }

    pub(crate) fn alias_display(&self, raw: &str) -> Option<&str> {
        if let Some(display) = self.aliases.as_ref().and_then(|aliases| aliases.get(raw)) {
            return Some(display);
        }
        self.captured_alias_display(raw)
    }

    // An authored source label can disambiguate a typed key. A generated
    // numeric spelling must not inherit the alias of an equal-looking string.
    fn raw_source_alias(&self, raw: &str, key: &crate::data::RawKey) -> Option<&str> {
        let alias = self.aliases.as_ref()?.get(raw)?;
        (!Self::is_internal_token(raw)
            && (matches!(key, crate::data::RawKey::String(_))
                || raw != format_raw_key_display(key)))
        .then_some(alias.as_str())
    }

    // A typed column can have a distinct local spelling for the same
    // string (for example, after an integer with identical display text).
    fn original_string_alias(&self, key: &crate::data::RawKey) -> Option<&str> {
        let crate::data::RawKey::String(original) = key else {
            return None;
        };
        self.aliases.as_ref()?.get(original).map(String::as_str)
    }

    fn host_alias_display(&self, raw: &str, key: &crate::data::RawKey) -> Option<&str> {
        self.raw_source_alias(raw, key)
            .or_else(|| self.captured_alias_display(raw))
    }

    fn captured_alias_display(&self, raw: &str) -> Option<&str> {
        let capture = self.captured.as_ref()?.get(raw)?;
        if let Some((axis, index)) = capture.position {
            if let Some(label) = self
                .positions
                .as_ref()
                .and_then(|values| values.get(&(axis, index)))
            {
                return Some(label);
            }
            if let Some(label) = self.grid_axes[axis]
                .as_ref()
                .and_then(|labels| labels.get(index))
            {
                return Some(label);
            }
            if axis == 0 {
                if let Some(label) = self
                    .grid_rows
                    .as_ref()
                    .and_then(|rows| rows.displays.get(index))
                {
                    return Some(label);
                }
            }
        }
        if let Some(aliases) = capture
            .key
            .as_ref()
            .and_then(|key| self.key_aliases.as_ref()?.get(key))
        {
            if let Some(label) = aliases.get(&capture.display) {
                return Some(label);
            }
        }
        if let Some(crate::data::RawKey::String(original)) = &capture.key {
            if let Some(alias) = self
                .aliases
                .as_ref()
                .and_then(|aliases| aliases.get(original))
            {
                return Some(alias);
            }
        }
        Some(&capture.display)
    }

    /// Resolve one raw name with alias precedence and the selected fallback.
    ///
    /// The result uses the shared display-text syntax, preserving explicit alias
    /// whitespace and mandatory breaks. Collisions between different identities
    /// are checked when the renderer resolves their complete semantic domain.
    ///
    /// ```
    /// use lichtung_plot::formatting::Labels;
    /// let labels = Labels::humanized().alias("mean_score", " Score\r\n(points) ");
    /// assert_eq!(labels.resolve("mean_score")?, " Score\r\n(points) ");
    /// assert_eq!(labels.resolve("control_group")?, "Control group");
    /// assert_eq!(Labels::raw().resolve("control_group")?, "control_group");
    /// assert!(labels.alias("bad", "a\tb").resolve("bad").is_err());
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn resolve(&self, raw: &str) -> Result<String, Error> {
        let display = if let Some(alias) = self.alias_display(raw) {
            copy_label(alias)
        } else if self.mode == LabelMode::Humanized {
            humanize(raw)
        } else {
            copy_label(raw)
        }?;
        crate::text::validate_for(&display, "label")?;
        Ok(display)
    }

    /// Resolve an authored color-title source: explicit and captured aliases
    /// apply, while the raw name keeps its authored spelling.
    pub(crate) fn resolve_color_source(&self, raw: &str) -> Result<String, Error> {
        let display = match self.alias_display(raw) {
            Some(alias) => copy_label(alias),
            None => copy_label(raw),
        }?;
        crate::text::validate_for(&display, "label")?;
        Ok(display)
    }

    pub(crate) fn source_explicit_display(
        &self,
        raw: &str,
        key: &crate::data::RawKey,
    ) -> Option<&str> {
        if let Some(display) = self.host_alias_display(raw, key) {
            return Some(display);
        }
        if let Some(aliases) = self.key_aliases.as_ref().and_then(|map| map.get(key)) {
            if aliases.len() == 1 {
                return aliases.values().next().map(String::as_str);
            }
        }
        self.original_string_alias(key)
    }

    pub(crate) fn with_fallback_from(&self, child: &Self) -> Self {
        let mut out = self.clone();
        if let Some(child_captured) = &child.captured {
            let target = Arc::make_mut(
                out.captured
                    .get_or_insert_with(|| Arc::new(BTreeMap::new())),
            );
            for (raw, entry) in child_captured.iter() {
                target.entry(raw.clone()).or_insert_with(|| entry.clone());
            }
        }
        if let Some(child_aliases) = &child.aliases {
            let target =
                Arc::make_mut(out.aliases.get_or_insert_with(|| Arc::new(BTreeMap::new())));
            for (raw, disp) in child_aliases.iter() {
                target.entry(raw.clone()).or_insert_with(|| disp.clone());
            }
        }
        if let Some(child_keys) = &child.key_aliases {
            let target = Arc::make_mut(
                out.key_aliases
                    .get_or_insert_with(|| Arc::new(HashMap::new())),
            );
            for (k, map) in child_keys.iter() {
                let dest = target.entry(k.clone()).or_default();
                for (name, label) in map {
                    dest.entry(name.clone()).or_insert_with(|| label.clone());
                }
            }
        }
        if let Some(child_positions) = &child.positions {
            let target = Arc::make_mut(
                out.positions
                    .get_or_insert_with(|| Arc::new(BTreeMap::new())),
            );
            for (pos, label) in child_positions.iter() {
                target.entry(*pos).or_insert_with(|| label.clone());
            }
        }
        for axis in 0..2 {
            if out.grid_axes[axis].is_none() {
                out.grid_axes[axis].clone_from(&child.grid_axes[axis]);
            }
        }
        if out.grid_rows.is_none() {
            out.grid_rows.clone_from(&child.grid_rows);
        }
        out
    }

    /// Replace only the explicit authored aliases while keeping internal captured identities.
    /// Explicit authored aliases excluding internal synthetic capture tokens.
    #[doc(hidden)]
    pub fn authored_aliases_public(&self) -> Option<Vec<(&str, &str)>> {
        self.aliases.as_ref().map(|aliases| {
            aliases
                .iter()
                .filter(|(raw, _)| !Self::is_internal_token(raw))
                .map(|(raw, display)| (raw.as_str(), display.as_str()))
                .collect()
        })
    }

    /// Replace only explicit authored aliases while preserving internal captured identities.
    #[doc(hidden)]
    #[must_use]
    pub fn copy_with_authored_public<I, R, D>(&self, humanized: bool, aliases: Option<I>) -> Self
    where
        I: IntoIterator<Item = (R, D)>,
        R: Into<String>,
        D: Into<String>,
    {
        self.copy_with_authored(humanized, aliases)
    }

    pub(crate) fn copy_with_authored<I, R, D>(&self, humanized: bool, aliases: Option<I>) -> Self
    where
        I: IntoIterator<Item = (R, D)>,
        R: Into<String>,
        D: Into<String>,
    {
        let mut out = Self {
            mode: if humanized {
                LabelMode::Humanized
            } else {
                LabelMode::Raw
            },
            aliases: None,
            key_aliases: self.key_aliases.clone(),
            captured: self.captured.clone(),
            positions: self.positions.clone(),
            grid_axes: self.grid_axes.clone(),
            grid_rows: self.grid_rows.clone(),
        };
        if let Some(aliases) = aliases {
            out = out.aliases(aliases);
        }
        out
    }

    pub(crate) fn is_internal_token(raw: &str) -> bool {
        raw.starts_with("__lichtung_python_key_")
            || raw.starts_with("__lichtung_recipe_key_")
            || raw.starts_with("__lichtung_unused_color_")
            || raw.starts_with("__lichtung_variable_")
            || raw.starts_with("__lichtung_grid_")
            || raw.starts_with("__lichtung_matrix_")
    }

    fn is_explicit_alias(
        &self,
        raw: &str,
        key: Option<&crate::data::RawKey>,
        from_host: bool,
    ) -> bool {
        if from_host && self.aliases.as_ref().is_some_and(|a| a.contains_key(raw)) {
            return true;
        }
        if !from_host
            && !Self::is_internal_token(raw)
            && self.aliases.as_ref().is_some_and(|a| a.contains_key(raw))
        {
            return true;
        }
        if let Some(k) = key {
            if self.key_aliases.as_ref().is_some_and(|m| m.contains_key(k)) {
                return true;
            }
            if let crate::data::RawKey::String(orig) = k {
                if self.aliases.as_ref().is_some_and(|a| a.contains_key(orig)) {
                    return true;
                }
            }
        }
        if from_host {
            if let Some(cap) = self.captured.as_ref().and_then(|c| c.get(raw)) {
                if let Some((axis, index)) = cap.position {
                    if self
                        .positions
                        .as_ref()
                        .is_some_and(|p| p.contains_key(&(axis, index)))
                        || self.grid_axes[axis]
                            .as_ref()
                            .is_some_and(|g| index < g.len())
                        || (axis == 0
                            && self
                                .grid_rows
                                .as_ref()
                                .is_some_and(|r| index < r.displays.len()))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn resolve_key_domain(
        &self,
        domain: &str,
        entries: &[(&str, &crate::data::RawKey, Option<&str>, bool)],
    ) -> Result<Vec<String>, Error> {
        self.resolve_key_labels(domain, entries, &HashMap::new())
    }

    pub(crate) fn resolve_alpha_categories(
        &self,
        entries: &[(crate::data::RawKey, f64)],
    ) -> Result<Vec<String>, Error> {
        let names = crate::data::source::collect_source(
            entries
                .iter()
                .map(|(key, _)| Ok(format_raw_key_display(key))),
        )?;
        let pairs = crate::data::source::collect_source(
            names
                .iter()
                .zip(entries)
                .map(|(name, (key, _))| Ok((name.as_str(), key, None, false))),
        )?;
        self.resolve_key_domain("alpha legend categories", &pairs)
    }

    pub(crate) fn axis_category_labels(
        &self,
        keys: &[crate::data::RawKey],
        overrides: &HashMap<crate::data::RawKey, crate::Text>,
    ) -> Result<Vec<crate::Text>, Error> {
        // Like an authored categorical layer, keep each display fallback
        // separate from the key used for aliases and collision detection.
        let names = crate::data::source::collect_source(
            keys.iter().map(|key| Ok(format_raw_key_display(key))),
        )?;
        let entries = crate::data::source::collect_source(
            names
                .iter()
                .zip(keys)
                .map(|(name, key)| Ok((name.as_str(), key, None, false))),
        )?;
        let labels = self.resolve_key_labels("independent axis categories", &entries, overrides)?;
        crate::data::source::collect_source(keys.iter().zip(labels).map(|(key, label)| {
            Ok(overrides
                .get(key)
                .cloned()
                .unwrap_or_else(|| crate::Text::new(label)))
        }))
    }

    fn resolve_key_labels(
        &self,
        domain: &str,
        entries: &[(&str, &crate::data::RawKey, Option<&str>, bool)],
        overrides: &HashMap<crate::data::RawKey, crate::Text>,
    ) -> Result<Vec<String>, Error> {
        let mut seen: HashMap<String, (&str, &crate::data::RawKey, bool, bool)> = HashMap::new();
        let mut resolved = Vec::new();
        seen.try_reserve(entries.len()).map_err(|error| {
            Error::Render(format!("category label index allocation: {error}").into())
        })?;
        crate::data::source::reserve_source(&mut resolved, entries.len())?;
        for &(raw, key, source_display, from_host) in entries {
            crate::operation::check()?;
            let (display, used_humanize_only) = if let Some(label) = overrides.get(key) {
                (label.label_content()?, false)
            } else if from_host {
                if let Some(alias) = self
                    .host_alias_display(raw, key)
                    .or_else(|| self.original_string_alias(key))
                {
                    (copy_label(alias)?, false)
                } else if self.mode == LabelMode::Humanized {
                    match key {
                        crate::data::RawKey::String(orig) => (humanize(orig)?, true),
                        other
                            if Self::is_internal_token(raw)
                                || raw == format_raw_key_display(other) =>
                        {
                            (format_raw_key_display(other), false)
                        }
                        _ => (humanize(raw)?, true),
                    }
                } else {
                    match key {
                        crate::data::RawKey::String(orig) => (copy_label(orig)?, false),
                        other if Self::is_internal_token(raw) => {
                            (format_raw_key_display(other), false)
                        }
                        _ => (copy_label(raw)?, false),
                    }
                }
            } else if let Some(host_key_alias) = self.key_aliases.as_ref().and_then(|map| {
                let inner = map.get(key)?;
                source_display
                    .and_then(|d| inner.get(d))
                    .or_else(|| (inner.len() == 1).then(|| inner.values().next()).flatten())
            }) {
                (copy_label(host_key_alias)?, false)
            } else if let Some(host_str_alias) = self.original_string_alias(key) {
                (copy_label(host_str_alias)?, false)
            } else if let Some(host_raw_alias) = self.raw_source_alias(raw, key) {
                (copy_label(host_raw_alias)?, false)
            } else if let Some(disp) = source_display {
                (copy_label(disp)?, false)
            } else if let crate::data::RawKey::String(orig) = key {
                if self.mode == LabelMode::Humanized {
                    (humanize(orig)?, true)
                } else {
                    (copy_label(orig)?, false)
                }
            } else {
                (format_raw_key_display(key), false)
            };
            crate::text::validate_for(&display, "label")?;
            let collision = seen
                .get(&display)
                .copied()
                .filter(|&(_, previous, _, _)| previous != key);
            if let Some((prev_raw, prev_key, prev_host, prev_humanized)) = collision {
                let both_string = matches!(
                    (prev_key, key),
                    (
                        crate::data::RawKey::String(_),
                        crate::data::RawKey::String(_)
                    )
                );
                let explicit = overrides.contains_key(prev_key)
                    || overrides.contains_key(key)
                    || self.is_explicit_alias(prev_raw, Some(prev_key), prev_host)
                    || self.is_explicit_alias(raw, Some(key), from_host);
                let alias_guidance = if explicit {
                    "change or remove the colliding aliases; Labels::raw() does not override explicit aliases"
                } else if both_string && (prev_humanized || used_humanize_only) {
                    "configure an explicit alias or use Labels::raw()"
                } else {
                    "configure an explicit alias to disambiguate distinct key identities; Labels::raw() does not change identical display text across distinct keys"
                };
                let prev_desc = format_raw_key_identity(prev_key);
                let curr_desc = format_raw_key_identity(key);
                return Err(Error::Render(
                    format!(
                        "label collision in {domain}: raw identities {prev_desc} and {curr_desc} both resolve to {display:?}; {alias_guidance}"
                    )
                    .into(),
                ));
            }
            seen.entry(copy_label(&display)?)
                .or_insert((raw, key, from_host, used_humanize_only));
            resolved.push(display);
        }
        Ok(resolved)
    }

    pub(crate) fn resolve_domain<'a>(
        &self,
        domain: &str,
        raw_labels: impl IntoIterator<Item = &'a str>,
    ) -> Result<Vec<String>, Error> {
        let mut seen = HashMap::<String, &str>::new();
        let mut resolved = Vec::new();
        let raw_labels = raw_labels.into_iter();
        let minimum = raw_labels.size_hint().0;
        let storage_error =
            |error| Error::Render(format!("label index allocation: {error}").into());
        seen.try_reserve(minimum).map_err(storage_error)?;
        crate::data::source::reserve_source(&mut resolved, minimum)?;
        for raw in raw_labels {
            crate::operation::check()?;
            let display = self.resolve(raw)?;
            if let Some(previous) = seen.get(&display).copied().filter(|&key| key != raw) {
                let prev_key = self.captured_identity(previous).map(|(k, _)| k);
                let curr_key = self.captured_identity(raw).map(|(k, _)| k);
                let explicit = self.is_explicit_alias(previous, prev_key, true)
                    || self.is_explicit_alias(raw, curr_key, true);
                let either_captured = self
                    .captured
                    .as_ref()
                    .is_some_and(|c| c.contains_key(previous) || c.contains_key(raw));
                let alias_guidance = if explicit {
                    "change or remove the colliding aliases; Labels::raw() does not override explicit aliases"
                } else if !either_captured && self.mode == LabelMode::Humanized {
                    "configure an explicit alias or use Labels::raw()"
                } else {
                    "configure an explicit alias to disambiguate distinct key identities; Labels::raw() does not change identical display text across distinct keys"
                };
                let prev_desc = self.describe_identity(previous);
                let curr_desc = self.describe_identity(raw);
                return Err(Error::Render(
                    format!(
                        "label collision in {domain}: raw identities {prev_desc} and {curr_desc} both resolve to {display:?}; {alias_guidance}"
                    )
                    .into(),
                ));
            }
            seen.try_reserve(1).map_err(storage_error)?;
            seen.insert(copy_label(&display)?, raw);
            crate::data::source::reserve_source(&mut resolved, 1)?;
            resolved.push(display);
        }
        Ok(resolved)
    }

    pub(crate) fn describe_identity(&self, raw: &str) -> String {
        if let Some((key, _)) = self.captured_identity(raw) {
            return format_raw_key_identity(key);
        }
        if let Some(disp) = self.captured_display(raw) {
            if Self::is_internal_token(raw) {
                return format!("captured label {disp:?}");
            }
        }
        if Self::is_internal_token(raw) {
            return "<internal key>".to_owned();
        }
        format!("{raw:?}")
    }
}

fn format_exact_integer(value: &crate::data::ExactInteger) -> String {
    if let Some(i) = value.to_i128() {
        return i.to_string();
    }
    if let Some(u) = value.to_u128() {
        return u.to_string();
    }
    let mut digits = Vec::new();
    let mut bytes = value.magnitude_be().to_vec();
    while !bytes.is_empty() {
        let mut rem = 0_u16;
        let mut next = Vec::with_capacity(bytes.len());
        for b in bytes {
            let cur = (rem << 8) | u16::from(b);
            let q = u8::try_from(cur / 10).expect("quotient of (9*256+255)/10 fits in u8");
            rem = cur % 10;
            if !next.is_empty() || q != 0 {
                next.push(q);
            }
        }
        let digit = u8::try_from(rem).expect("remainder mod 10 fits in u8");
        digits.push(char::from(b'0' + digit));
        bytes = next;
    }
    if digits.is_empty() {
        return "0".to_owned();
    }
    if value.is_negative() {
        digits.push('-');
    }
    digits.into_iter().rev().collect()
}

fn format_iso_instant(ts: &crate::data::Timestamp) -> String {
    if let Some(zone) = ts.zone() {
        zone.format_instant(ts, "%Y-%m-%dT%H:%M:%S%.f%:z")
    } else {
        crate::data::TimeZone::utc().format_instant(ts, "%Y-%m-%dT%H:%M:%S%.fZ")
    }
    .unwrap_or_else(|_| format!("{}ns", ts.unix_ns()))
}

pub(crate) fn format_raw_key_display(key: &crate::data::RawKey) -> String {
    use crate::data::RawKey;
    match key {
        RawKey::String(s) => s.clone(),
        RawKey::Integer(n) => format_exact_integer(n),
        RawKey::Boolean(b) => if *b { "true" } else { "false" }.to_owned(),
        RawKey::Float(f) => format!("{f}"),
        RawKey::Tuple(items) => {
            let parts: Vec<String> = items
                .iter()
                .map(|item| match item {
                    RawKey::String(s) => format!("{s:?}"),
                    other => format_raw_key_display(other),
                })
                .collect();
            if parts.len() == 1 {
                format!("({},)", parts[0])
            } else {
                format!("({})", parts.join(", "))
            }
        }
        RawKey::Date(d) => d.to_string(),
        RawKey::Instant(ts) => format_iso_instant(ts),
        RawKey::Duration(d) => format!("{}ns", d.nanoseconds()),
        RawKey::LocalTimestamp(ts) => ts.to_string(),
        RawKey::Interval(iv) => {
            let (l, r) = match iv.closed() {
                crate::data::IntervalClosed::Both => ('[', ']'),
                crate::data::IntervalClosed::Neither => ('(', ')'),
                crate::data::IntervalClosed::Left => ('[', ')'),
                crate::data::IntervalClosed::Right => ('(', ']'),
            };
            format!(
                "{l}{}, {}{r}",
                format_raw_key_display(iv.left()),
                format_raw_key_display(iv.right())
            )
        }
        RawKey::Unavailable(u) => format!("<unavailable key: {}>", u.reason()),
    }
}

pub(crate) fn format_raw_key_identity(key: &crate::data::RawKey) -> String {
    use crate::data::RawKey;
    match key {
        RawKey::String(s) => format!("{s:?}"),
        RawKey::Integer(n) => format!("integer {}", format_exact_integer(n)),
        RawKey::Boolean(b) => format!("boolean {b}"),
        RawKey::Float(f) => format!("float {f}"),
        RawKey::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(format_raw_key_identity).collect();
            format!("tuple ({})", parts.join(", "))
        }
        RawKey::Date(d) => format!("date {d}"),
        RawKey::Instant(ts) => {
            format!("instant {}", format_iso_instant(ts))
        }
        RawKey::Duration(d) => format!("duration {}ns", d.nanoseconds()),
        RawKey::LocalTimestamp(ts) => format!("local timestamp {ts}"),
        RawKey::Interval(_) => format!("interval {}", format_raw_key_display(key)),
        RawKey::Unavailable(u) => format!("unavailable key ({})", u.reason()),
    }
}

fn copy_label(raw: &str) -> Result<String, Error> {
    let mut output = String::new();
    reserve_label(&mut output, raw.len())?;
    output.push_str(raw);
    Ok(output)
}

fn reserve_label(output: &mut String, count: usize) -> Result<(), Error> {
    crate::data::source::reserve_source_string(output, count)
}

fn humanize(raw: &str) -> Result<String, Error> {
    let mut split = String::new();
    reserve_label(
        &mut split,
        raw.len()
            .checked_mul(2)
            .ok_or_else(|| Error::Render("humanized label length overflow".into()))?,
    )?;
    let mut chars = raw.chars().peekable();
    let mut previous = None;
    let mut last_was_space = true;
    while let Some(character) = chars.next() {
        let next = chars.peek().copied();
        let prior = previous.replace(character);
        if matches!(character, '_' | '-' | '.' | ' ' | '\t' | '\n' | '\r') {
            if !last_was_space {
                split.push(' ');
                last_was_space = true;
            }
            continue;
        }
        if should_split_before(prior, character, next) && !last_was_space {
            split.push(' ');
        }
        split.push(character);
        last_was_space = false;
    }
    let mut output = String::new();

    for (index, word) in split.split_whitespace().enumerate() {
        let acronym = acronym(word);
        reserve_label(
            &mut output,
            word.len()
                .checked_add(12)
                .ok_or_else(|| Error::Render("humanized word length overflow".into()))?,
        )?;
        if index != 0 {
            output.push(' ');
        }
        if let Some(acronym) = acronym {
            output.push_str(acronym);
        } else if word.len() > 1 && word.bytes().all(|c| c.is_ascii_uppercase()) {
            output.push_str(word);
        } else {
            for (offset, character) in word.chars().enumerate() {
                let character = character.to_ascii_lowercase();
                if index == 0 && offset == 0 {
                    output.extend(character.to_uppercase());
                } else {
                    output.push(character);
                }
            }
        }
    }
    if output.is_empty() {
        copy_label(raw)
    } else {
        Ok(output)
    }
}

fn should_split_before(previous: Option<char>, current: char, next: Option<char>) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    (previous.is_ascii_lowercase() && current.is_ascii_uppercase())
        || (previous.is_ascii_digit() && current.is_ascii_alphabetic())
        || (previous.is_ascii_alphabetic() && current.is_ascii_digit())
        || (previous.is_ascii_uppercase()
            && current.is_ascii_uppercase()
            && next.is_some_and(|character| character.is_ascii_lowercase()))
}

fn acronym(word: &str) -> Option<&'static str> {
    [
        ("ci", "CI"),
        ("dna", "DNA"),
        ("hwe", "HWE"),
        ("id", "ID"),
        ("ms", "MS"),
        ("mz", "m/z"),
        ("m/z", "m/z"),
        ("pca", "PCA"),
        ("qc", "QC"),
        ("rna", "RNA"),
        ("tsne", "t-SNE"),
        ("t-sne", "t-SNE"),
        ("umap", "UMAP"),
        ("x", "X"),
        ("y", "Y"),
        ("z", "Z"),
    ]
    .into_iter()
    .find_map(|(raw, display)| word.eq_ignore_ascii_case(raw).then_some(display))
}
