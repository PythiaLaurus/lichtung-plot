//! Portable native declarations stored in versioned TOML documents.
//! Reading and extracting declarations never prepares a rendered scene.

mod codec;
mod theme;

use std::path::Path;

use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

use crate::{
    operation::{self, OperationOptions},
    Result, Theme,
};

use codec::{invalid, table, Codec};

/// Initial stable recipe grammar version. Compatible declaration additions
/// do not depend on the package's patch version.
pub const RECIPE_VERSION: &str = "0.3.0";

/// One independent, validated native declaration document.
///
/// A Recipe retains the authored TOML rather than a rendered image. Reading
/// and writing it never looks up fonts or prepares scientific layout.
#[derive(Debug, Clone)]
pub struct Recipe {
    document: DocumentMut,
}

impl Recipe {
    fn from_theme(theme: &Theme) -> Self {
        let mut document = DocumentMut::new();
        document["recipe_version"] = toml_edit::value(RECIPE_VERSION);
        let toml_edit::Value::InlineTable(value) = theme.encode() else {
            unreachable!("complete theme table")
        };
        document["theme"] = Item::Table(section(value));
        Self { document }
    }

    /// Read a versioned recipe from a real local TOML file.
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        Self::read_with_operation(path, &OperationOptions::default())
    }

    /// Read and validate declarations under one cancellable operation.
    pub fn read_with_operation(path: impl AsRef<Path>, options: &OperationOptions) -> Result<Self> {
        operation::run(options, || {
            let path = path.as_ref();
            let source = operation::external(|| std::fs::read_to_string(path))?;
            operation::checkpoint()?;
            let document = source
                .parse::<DocumentMut>()
                .map_err(|error| invalid(format!("recipe {}: {error}", path.display())))?;
            let recipe = Self { document };
            recipe
                .validate()
                .map_err(|error| error.with_prefix(&format!("recipe {}", path.display())))?;
            Ok(recipe)
        })
    }

    fn validate(&self) -> Result<()> {
        let root = self.document.as_item();
        let fields = table(root, &["recipe_version", "theme"])?;
        let version = fields
            .get("recipe_version")
            .and_then(Item::as_str)
            .ok_or_else(|| invalid("missing recipe_version"))?;
        if version != RECIPE_VERSION {
            return Err(invalid(format!(
                "recipe_version must be {RECIPE_VERSION:?}, got {version:?}"
            )));
        }
        self.theme()?;
        Ok(())
    }

    /// Restore the independent Theme declaration. No construction context
    /// or installed font can change the result.
    pub fn theme(&self) -> Result<Theme> {
        let value = self
            .document
            .get("theme")
            .ok_or_else(|| invalid("recipe has no independent theme"))?;
        Theme::decode(value, None).map_err(|error| error.with_prefix("theme"))
    }

    /// Write this declaration to the supplied local TOML path atomically.
    pub fn write(&self, path: impl AsRef<Path>) -> Result<()> {
        self.write_with_operation(path, &OperationOptions::default())
    }

    /// Write a complete recipe under one cancellable operation.
    pub fn write_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<()> {
        operation::run(options, || self.write_document(path.as_ref()))
    }

    fn write_document(&self, path: &Path) -> Result<()> {
        let source = self.document.to_string();
        operation::checkpoint()?;
        crate::orchestrator::write_atomic(path, source.as_bytes())
    }
}

// Keep scalar compound values inline while giving the author's complete
// role groups their own ordinary TOML sections.
fn section(value: InlineTable) -> Table {
    let mut table = Table::new();
    for (key, value) in value {
        let item = match value {
            Value::InlineTable(value) if !atomic_table(&value) => Item::Table(section(value)),
            value => Item::Value(value),
        };
        table.insert(&key, item);
    }
    table
}

fn atomic_table(value: &InlineTable) -> bool {
    value.contains_key("rgb")
        || value.contains_key("numerator")
        || ["em", "px", "short_side"]
            .iter()
            .any(|name| value.contains_key(name))
}

impl Theme {
    /// Capture this complete immutable Theme as a portable native declaration.
    pub fn get_recipe(&self) -> Result<Recipe> {
        self.get_recipe_with_operation(&OperationOptions::default())
    }

    /// Capture the Theme under one declaration operation.
    pub fn get_recipe_with_operation(&self, options: &OperationOptions) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = Recipe::from_theme(self);
            operation::checkpoint()?;
            Ok(recipe)
        })
    }

    /// Write a Theme recipe to a local file and return that same declaration.
    pub fn recipe(&self, path: impl AsRef<Path>) -> Result<Recipe> {
        self.recipe_with_operation(path, &OperationOptions::default())
    }

    /// Capture and write this Theme under one operation.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &OperationOptions,
    ) -> Result<Recipe> {
        operation::run(options, || {
            let recipe = Recipe::from_theme(self);
            recipe.write_document(path.as_ref())?;
            Ok(recipe)
        })
    }
}
