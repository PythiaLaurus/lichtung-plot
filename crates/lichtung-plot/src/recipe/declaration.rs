//! Typed role requirements and prepared declaration constructors.

use toml_edit::{Item, TableLike};

use crate::{data::BindingSelector, Result};

use super::{
    codec::{invalid, table},
    resolve::{DataReference, Resolver},
};

/// The logical value type required by an authored role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BindingValueType {
    /// Scientific numeric values.
    Numeric,
    /// Exact categorical values.
    Category,
    /// Exact original keys of an explicitly keyed relation.
    Key,
    /// Boolean values.
    Boolean,
    /// Exact nonnegative record identities.
    RecordId,
    /// Explicit estimate availability values.
    EstimateStatus,
    /// Actual explicitly supplied significance targets.
    SignificanceTargets,
    /// Actual explicitly supplied significance marks.
    SignificanceMarks,
    /// Actual explicitly supplied facet addresses.
    FacetCells,
    /// An ordered collection of numeric variables.
    NumericVariables,
}

/// A real role and the relationship its shape bears to other input roles.
#[derive(Debug, Clone)]
pub struct BindingRequirement {
    pub(crate) role: String,
    pub(crate) reference: DataReference,
    pub(crate) value_type: BindingValueType,
    pub(crate) shape: Vec<String>,
    pub(super) upstream: Vec<(String, BindingSelector)>,
}

impl BindingRequirement {
    /// Actual declaration path. It can be passed to Recipe selector editing.
    pub fn role(&self) -> &str {
        &self.role
    }
    /// The exact original selection rule.
    pub fn selector(&self) -> &BindingSelector {
        self.selectors()
            .find(|selector| **selector != BindingSelector::Whole)
            .unwrap_or(&self.reference.selector)
    }
    /// The default dependency path, ending at the role's directly named binding.
    pub fn binding_path(&self) -> impl Iterator<Item = &str> {
        self.upstream
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(std::iter::once(self.reference.binding.as_str()))
    }
    /// The ordered selection operations on that path, including whole-object selections.
    pub fn selectors(&self) -> impl Iterator<Item = &BindingSelector> {
        self.upstream
            .iter()
            .map(|(_, selector)| selector)
            .chain(std::iter::once(&self.reference.selector))
    }
    pub(super) fn is_direct(&self) -> bool {
        self.upstream.is_empty()
    }
    /// The native logical value type required by this role.
    pub const fn value_type(&self) -> BindingValueType {
        self.value_type
    }
    /// Named, shared dimensions, without old observation counts.
    pub fn shape(&self) -> &[String] {
        &self.shape
    }

    pub(crate) fn numeric(&self, resolver: &mut Resolver<'_>) -> Result<crate::NumericValues> {
        resolver
            .numeric(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn category(&self, resolver: &mut Resolver<'_>) -> Result<crate::CategoryValues> {
        resolver
            .category(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn key_category(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::CategoryValues> {
        resolver
            .key_category(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn significance_targets(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceTarget]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .significance_targets(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn significance_marks(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::elements::SignificanceMark]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .significance_marks(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn facet_cells(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<(
        std::sync::Arc<[crate::layout::FacetCell]>,
        crate::data::DataSourceInfo,
    )> {
        resolver
            .facet_cells(&self.reference)
            .map_err(|error| self.context(error))
    }

    pub(crate) fn boolean(&self, resolver: &mut Resolver<'_>) -> Result<crate::BooleanValues> {
        resolver
            .boolean(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn source_rows(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::data::SourceRows> {
        resolver
            .source_rows(&self.reference)
            .map_err(|error| self.context(error))
    }
    pub(crate) fn variables(
        &self,
        resolver: &mut Resolver<'_>,
    ) -> Result<Vec<crate::NumericValues>> {
        resolver
            .variables(&self.reference)
            .map_err(|error| self.context(error))
    }

    fn context(&self, error: crate::Error) -> crate::Error {
        error.with_prefix(&format!(
            "{} (binding {:?})",
            self.role, self.reference.binding
        ))
    }
}

pub(crate) struct Group<'a, 'r> {
    pub(crate) fields: &'a dyn TableLike,
    binding: Option<String>,
    path: String,
    domain: String,
    requirements: &'r mut Vec<BindingRequirement>,
}

impl<'a, 'r> Group<'a, 'r> {
    pub(crate) fn new(
        item: &'a Item,
        allowed: &[&str],
        path: impl Into<String>,
        domain: impl Into<String>,
        fallback: Option<&str>,
        requirements: &'r mut Vec<BindingRequirement>,
    ) -> Result<Self> {
        let mut keys = allowed.to_vec();
        keys.push("binding");
        let fields = table(item, &keys)?;
        let binding = if let Some(binding) = fields.get("binding") {
            Some(
                binding
                    .as_str()
                    .ok_or_else(|| invalid("binding name must be a string"))?
                    .to_owned(),
            )
        } else {
            fallback.map(str::to_owned)
        };
        Ok(Self {
            fields,
            binding,
            path: path.into(),
            domain: domain.into(),
            requirements,
        })
    }

    pub(crate) fn binding(&self) -> Option<&str> {
        self.binding.as_deref()
    }

    pub(crate) fn required(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<BindingRequirement> {
        self.optional(key, value_type)?
            .ok_or_else(|| invalid(format!("{}.{} is required", self.path, key)))
    }

    pub(crate) fn optional(
        &mut self,
        key: &str,
        value_type: BindingValueType,
    ) -> Result<Option<BindingRequirement>> {
        let Some(item) = self.fields.get(key) else {
            return Ok(None);
        };
        let role = format!("{}.{}", self.path, key);
        let reference = DataReference::read(item, self.binding.as_deref())
            .map_err(|error| error.with_prefix(&role))?;
        let collection = matches!(
            reference.selector,
            BindingSelector::Keys(_)
                | BindingSelector::Indices(_)
                | BindingSelector::Slice(_)
                | BindingSelector::All
                | BindingSelector::NumericOnly
        );
        if collection && value_type != BindingValueType::NumericVariables {
            return Err(invalid(format!(
                "{role}: a vector cannot use a column collection selector"
            )));
        }
        let shape = if value_type == BindingValueType::NumericVariables {
            vec![self.domain.clone(), format!("{}.variables", self.domain)]
        } else {
            vec![self.domain.clone()]
        };
        let requirement = BindingRequirement {
            role,
            reference,
            value_type,
            shape,
            upstream: Vec::new(),
        };
        self.requirements.push(requirement.clone());
        Ok(Some(requirement))
    }
}
