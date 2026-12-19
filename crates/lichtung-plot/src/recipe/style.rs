//! A data-independent visual declaration, applied to an existing native owner.

pub(crate) mod prose;
pub(crate) use prose::ProseStyle;

use std::path::{Path, PathBuf};

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::canvas::faceted::style as facets;
use crate::layout::PanelStep;
use crate::{operation::OperationOptions, Result, Text, Theme};

use super::{
    codec::{field, invalid, Codec, TryEncode},
    Recipe,
};

/// Borrow an existing style recipe or read one from a local path.
pub enum StyleSource<'a> {
    /// A previously extracted or read recipe.
    Recipe(&'a Recipe),
    /// A local recipe file.
    Path(PathBuf),
}

impl<'a> From<&'a Recipe> for StyleSource<'a> {
    fn from(recipe: &'a Recipe) -> Self {
        Self::Recipe(recipe)
    }
}

macro_rules! style_paths {
    ($($ty:ty),+ $(,)?) => {$(
        impl From<$ty> for StyleSource<'_> {
            fn from(path: $ty) -> Self {
                Self::Path(PathBuf::from(path))
            }
        }
    )+};
}
style_paths!(&str, String, &String, &Path, PathBuf, &PathBuf);

impl StyleSource<'_> {
    pub(crate) fn with_recipe<T>(self, apply: impl FnOnce(&Recipe) -> Result<T>) -> Result<T> {
        match self {
            Self::Recipe(recipe) => apply(recipe),
            Self::Path(path) => apply(&Recipe::read_document(&path)?),
        }
    }
}

pub(crate) fn is_style(item: &Item) -> bool {
    item.get("scope").and_then(Item::as_str) == Some("style")
}

pub(crate) fn style_theme(
    fields: &dyn TableLike,
    root: bool,
) -> Result<Option<std::sync::Arc<Theme>>> {
    let theme = fields
        .get("theme")
        .map(|item| Theme::decode(item, None))
        .transpose()?;
    if root && theme.is_none() {
        return Err(invalid(
            "a style root requires its effective complete theme",
        ));
    }
    Ok(theme.map(std::sync::Arc::new))
}

pub(crate) fn copy_fields(
    source: &dyn TableLike,
    target: &mut InlineTable,
    names: &[&str],
) -> Result<()> {
    for &name in names {
        if let Some(item) = source.get(name) {
            target.insert(
                name,
                item.clone()
                    .into_value()
                    .map_err(|_| invalid("empty declaration field"))?,
            );
        }
    }
    Ok(())
}

pub(crate) fn project_text(
    source: &dyn TableLike,
    target: &mut InlineTable,
    names: &[&str],
) -> Result<()> {
    for &name in names {
        if let Some(text) = source.get(name) {
            ProseStyle::insert(target, name, &Text::decode(text, None)?)?;
        }
    }
    Ok(())
}

pub(crate) fn effective_theme(fields: &dyn TableLike, parent: Option<&Theme>) -> Result<Theme> {
    if let Some(theme) = field::<Option<Theme>>(fields, "theme", Some(None))? {
        return Ok(theme);
    }
    if let Some(theme) = parent {
        return Ok(theme.clone());
    }
    Ok(field::<Option<Theme>>(fields, "default_theme", Some(None))?
        .unwrap_or_else(Theme::publication))
}

pub(crate) fn project_existing_style(
    item: &Item,
    parent: Option<&Theme>,
    root: bool,
) -> Result<InlineTable> {
    let fields = item
        .as_table_like()
        .ok_or_else(|| invalid("expected a style owner"))?;
    let Value::InlineTable(mut value) = item
        .clone()
        .into_value()
        .map_err(|_| invalid("invalid style owner"))?
    else {
        return Err(invalid("expected a style table"));
    };
    if root {
        value.insert(
            "theme",
            effective_theme(fields, parent)?.encode_field(None, "theme")?,
        );
    }
    Ok(value)
}

impl Recipe {
    /// Project the declared visual scope without resolving observation bindings.
    pub fn style(&self) -> Result<Self> {
        self.style_with_operation(&OperationOptions::default())
    }

    /// Project the visual scope under one cancellable operation.
    pub fn style_with_operation(&self, options: &OperationOptions) -> Result<Self> {
        crate::operation::run(options, || self.project_style_root())
    }

    fn project_style_root(&self) -> Result<Self> {
        let registry = super::resolve::Registry::read(self.document.get("bindings"))?;
        let document = self.expanded_document(&registry)?;
        let (root, value) = super::boxes::ReadScope::project(|| {
            if let Some(plot) = document.get("plot") {
                Ok((
                    "plot",
                    crate::builder::recipe::style::project(plot, None, true)?,
                ))
            } else if let Some(canvas) = document.get("canvas") {
                Ok(("canvas", crate::canvas::style::project(canvas, None, true)?))
            } else if let Some(item) = document.get("faceted") {
                if document.contains_key("base") {
                    return Err(invalid(
                        "Faceted composition style requires an independent scientific root",
                    ));
                }
                Ok(("faceted", facets::project(item, None, true)?))
            } else {
                Err(invalid(
                    "recipe has no native Plot, Canvas or Faceted style root",
                ))
            }
        })?;
        self.projected_style(root, value)
    }

    /// Project a native panel's style with its effective inherited theme.
    /// Full Canvas recipes accept paths through named, grid and free panels.
    pub fn style_in(&self, owner: impl Into<crate::layout::PanelPath>) -> Result<Self> {
        self.style_in_with_operation(owner, &OperationOptions::default())
    }

    /// Project a selected visual owner under one cancellable operation.
    pub fn style_in_with_operation(
        &self,
        owner: impl Into<crate::layout::PanelPath>,
        options: &OperationOptions,
    ) -> Result<Self> {
        crate::operation::run(options, || {
            let owner = owner.into();
            if owner.is_root() {
                return self.project_style_root();
            }
            let registry = super::resolve::Registry::read(self.document.get("bindings"))?;
            let document = self.expanded_document(&registry)?;
            let selected = |item: &Item, steps: &[PanelStep], parent: Option<&Theme>| {
                let [PanelStep::Facet(key)] = steps else {
                    return Err(invalid("Faceted selection requires one original facet key"));
                };
                let value = super::boxes::ReadScope::project(|| facets::select(item, key, parent))?;
                self.projected_style("plot", value)
            };
            if let Some(item) = document.get("faceted") {
                return selected(item, owner.steps(), None);
            }
            let mut canvas = document
                .get("canvas")
                .and_then(Item::as_table_like)
                .ok_or_else(|| invalid("a selected panel style requires a Canvas declaration"))?;
            let (leaf, mounts) = owner.steps().split_last().expect("non-root owner");
            let mut parent = effective_theme(canvas, None)?;
            for (i, step) in mounts.iter().enumerate() {
                crate::operation::check()?;
                let panel = style_panel(canvas, step)?;
                parent = mount_theme(canvas, panel, parent)?;
                if let Some(item) = panel.get("faceted") {
                    return selected(item, &owner.steps()[i + 1..], Some(&parent));
                }
                canvas = panel
                    .get("canvas")
                    .and_then(Item::as_table_like)
                    .ok_or_else(|| {
                        invalid(format!("expected a nested Canvas style at {step:?}"))
                    })?;
                parent = effective_theme(canvas, Some(&parent))?;
            }
            let panel = style_panel(canvas, leaf)?;
            parent = mount_theme(canvas, panel, parent)?;
            let (kind, value) = super::boxes::ReadScope::project(|| {
                if let Some(plot) = panel.get("plot") {
                    Ok((
                        "plot",
                        crate::builder::recipe::style::project(plot, Some(&parent), true)?,
                    ))
                } else if let Some(child) = panel.get("faceted") {
                    Ok(("faceted", facets::project(child, Some(&parent), true)?))
                } else if let Some(child) = panel.get("canvas") {
                    Ok((
                        "canvas",
                        crate::canvas::style::project(child, Some(&parent), true)?,
                    ))
                } else {
                    Err(invalid(format!("selected panel {owner:?} has no independently declared Plot, Canvas or Faceted style")))
                }
            })?;
            self.projected_style(kind, value)
        })
    }

    fn projected_style(&self, root: &str, value: Value) -> Result<Self> {
        let mut style = Self::from_capture(root, value, super::capture::Capture::new())?;
        style.base.clone_from(&self.base);
        Ok(style)
    }

    pub(crate) fn read_style<T>(
        &self,
        root: &str,
        read: impl FnOnce(&Item, &str, bool) -> Result<T>,
    ) -> Result<T> {
        let item = self.style_root(root)?;
        let scope = super::boxes::ReadScope::begin();
        let style = read(item, root, true)?;
        let registry = super::resolve::Registry::default();
        let inputs = super::Bindings::new();
        let mut resolver = super::resolve::Resolver::new(&registry, &inputs, &self.base)?;
        scope
            .finish(item, root, &mut Vec::new())?
            .resolve(&mut resolver)?;
        Ok(style)
    }

    pub(crate) fn style_kind(&self) -> Result<&str> {
        self.document
            .get("plot")
            .and_then(|p| p.get("kind"))
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("expected a declared plot kind"))
    }

    pub(crate) fn style_root(&self, root: &str) -> Result<&Item> {
        self.document
            .get(root)
            .filter(|item| is_style(item))
            .ok_or_else(|| {
                invalid(format!(
                    "apply_style requires a {root} recipe with scope=\"style\""
                ))
            })
    }

    pub(crate) fn has_style_root(&self) -> bool {
        ["plot", "canvas", "faceted"]
            .iter()
            .filter_map(|root| self.document.get(root))
            .any(is_style)
    }
}

// An exact reserved-slot borrower uses the reservation's owner, which
// may be a descendant of the Canvas declaring the placement. Insetting
// the box or merely borrowing coordinates does not transfer that theme.
fn mount_theme(mut canvas: &dyn TableLike, panel: &Item, mut theme: Theme) -> Result<Theme> {
    use crate::layout::BoxTarget;
    let target = if let Some(item) = panel.get("box") {
        BoxTarget::decode(item, None)?
    } else if let Some(slot) = panel.get("slot") {
        crate::composition::recipe::read_slot(slot)?
    } else {
        return Ok(theme);
    };
    if target.has_inset() {
        return Ok(theme);
    }
    if let Some((owner, _, _)) = target.reservation_slot() {
        for step in owner.steps() {
            crate::operation::check()?;
            canvas = style_panel(canvas, step)?
                .get("canvas")
                .and_then(Item::as_table_like)
                .ok_or_else(|| {
                    invalid(format!(
                        "missing declared Canvas theme at slot owner {owner:?}"
                    ))
                })?;
            theme = effective_theme(canvas, Some(&theme))?;
        }
    }
    Ok(theme)
}

fn style_panel<'a>(canvas: &'a dyn TableLike, step: &crate::layout::PanelStep) -> Result<&'a Item> {
    let Some(panels) = canvas.get("panels") else {
        return Err(invalid("Canvas has no declared panel styles"));
    };
    let mut matched = None;
    let mut free_ordinal = 0;
    for item in super::codec::array_items(panels)? {
        crate::operation::check()?;
        let equal = match step {
            PanelStep::Named(name) => {
                item.get("name").and_then(Item::as_str) == Some(name.as_str())
            }
            PanelStep::Cell(row, column) => {
                let coordinate = |key: &str| {
                    item.get(key)
                        .and_then(Item::as_integer)
                        .and_then(|value| usize::try_from(value).ok())
                };
                coordinate("row") == Some(*row) && coordinate("column") == Some(*column)
            }
            PanelStep::Free(id) => {
                if !["at", "box", "slot", "rect"]
                    .iter()
                    .any(|name| item.get(name).is_some())
                {
                    continue;
                }
                let current = item
                    .get("free_panel")
                    .map(|v| u32::decode(v, None))
                    .transpose()?
                    .map_or(free_ordinal, |n| n as usize);
                free_ordinal += 1;
                current == *id
            }
            _ => return Err(invalid("style selection requires a direct Canvas panel")),
        };
        if equal && matched.replace(item).is_some() {
            return Err(invalid("ambiguous style panel address"));
        }
    }
    matched.ok_or_else(|| invalid(format!("no declared style owner at {step:?}")))
}

impl<K: crate::kind::Marker> crate::Plot<K> {
    /// Apply a compatible visual declaration while retaining this plot's data,
    /// authored text, scientific configuration and construction default.
    pub fn apply_style<'a>(self, source: impl Into<StyleSource<'a>>) -> Result<Self> {
        self.apply_style_with_operation(source, &OperationOptions::default())
    }

    /// Apply a style under the caller's cancellation options.
    pub fn apply_style_with_operation<'a>(
        mut self,
        source: impl Into<StyleSource<'a>>,
        options: &OperationOptions,
    ) -> Result<Self> {
        crate::operation::run(options, || {
            source.into().with_recipe(|recipe| {
                crate::builder::recipe::style::apply_plot_recipe(&mut self, recipe)
            })?;
            crate::operation::checkpoint()?;
            Ok(self)
        })
    }
}

// Occurrence edits use the native mount path to preserve edit ownership.
// A style has no bindings, external assets or scientific paths to resolve.
pub(crate) fn with_style_resolver<T>(
    run: impl FnOnce(&mut super::resolve::Resolver<'_>) -> Result<T>,
) -> Result<T> {
    let registry = super::resolve::Registry::read(None)?;
    let inputs = super::Bindings::new();
    let mut resolver = super::resolve::Resolver::new(&registry, &inputs, Path::new(""))?;
    run(&mut resolver)
}
