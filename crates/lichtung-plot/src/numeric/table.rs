//! Required operation-local materialization, independent of optional layout caches.

use std::sync::Arc;

use super::context::{ContextInfo, NumericPurpose, NumericSetContext, NumericValue};
use super::format::{NumericFormat, NumericPrecision};
use super::set::FormattedSet;
use crate::{Error, Result};

#[derive(Debug)]
struct Entry {
    policy: NumericFormat,
    info: Arc<ContextInfo>,
    result: FormattedSet,
}

#[derive(Debug, Default)]
pub(crate) struct PresentationTable {
    entries: Vec<Entry>,
    pub(crate) sealed: bool,
}

impl PresentationTable {
    pub(crate) fn seal(&mut self) {
        self.sealed = true;
        self.entries.clear();
    }
}

impl FormattedSet {
    pub(crate) fn admit_explanation(
        &self,
        theme: &crate::text::TextRequestContext<'_, '_>,
        role: &crate::theme::TextTheme,
    ) -> Result<()> {
        if let Some(text) = &self.explanation {
            theme.text.admit_explanation(text, role).map_err(|error| {
                let error = error.with_prefix("numeric explanation admission");
                match &self.context {
                    Some(info) => contextual(error, info),
                    None => error,
                }
            })?;
        }
        Ok(())
    }
}

impl NumericFormat {
    pub(crate) fn materialize(
        &self,
        operation: &crate::font::canonical::OperationContext,
        info: ContextInfo,
        require_distinct: bool,
    ) -> Result<Option<FormattedSet>> {
        let table = operation.numeric_presentations.lock().map_err(|_| {
            Error::Render("numeric presentation table synchronization failed".into())
        })?;
        if table.sealed {
            return Err(Error::Render(
                "numeric presentation requested after final root sealing".into(),
            ));
        }
        let probe = info.purpose == NumericPurpose::IntrinsicProbe;
        if let Some(entry) = table
            .entries
            .iter()
            .find(|entry| entry.policy == *self && entry.info.as_ref() == &info)
        {
            let result = entry.result.try_copy()?;
            return accept(
                result,
                require_distinct && !probe,
                self.emitter.is_builtin() && !probe,
                self.get_precision(),
            );
        }
        drop(table);
        let values = crate::data::source::collect_source(
            info.values.iter().map(|value| Ok(value.operand.clone())),
        )?;
        for value in &values {
            value.validate()?;
        }
        let mut result = if self.emitter.is_builtin() {
            self.function_builtin(&values)?
        } else {
            self.function_metadata(&values)?
        };
        if !values.is_empty() && !self.emitter.is_builtin() {
            let (labels, explanation, precision) =
                self.call_function(&info, &values, &result, require_distinct)?;
            if labels.len() != values.len() {
                return Err(Error::Data(
                    format!(
                        "{:?} numeric function returned {} labels for {} occurrences",
                        info.role,
                        labels.len(),
                        values.len()
                    )
                    .into(),
                ));
            }
            for (index, label) in labels.iter().enumerate() {
                crate::text::validate_for(
                    label,
                    &format!("{:?} numeric function occurrence {index}", info.role),
                )?;
            }
            result.labels = labels;
            result.precision = precision;
            if let Some(explanation) = explanation {
                explanation
                    .validate_content("numeric function explanation")
                    .map_err(|error| contextual(error, &info))?;
                result.explanation = Some(
                    self.units
                        .explanation
                        .replace_callback(result.explanation.take(), explanation)?,
                );
            }
        }
        let info = crate::data::source::source_arc(info)?;
        result.context = Some(info.clone());
        let mut table = operation.numeric_presentations.lock().map_err(|_| {
            Error::Render("numeric presentation table synchronization failed".into())
        })?;
        crate::data::source::reserve_source(&mut table.entries, 1)?;
        table.entries.push(Entry {
            policy: self.try_copy()?,
            info,
            result: result.try_copy()?,
        });
        accept(
            result,
            require_distinct && !probe,
            self.emitter.is_builtin() && !probe,
            self.get_precision(),
        )
    }

    fn call_function(
        &self,
        info: &ContextInfo,
        operands: &[super::operand::Operand],
        metadata: &FormattedSet,
        required: bool,
    ) -> Result<(Vec<String>, Option<crate::Text>, u8)> {
        let values = crate::data::source::collect_source(
            info.values.iter().map(|value| Ok(NumericValue(value))),
        )?;
        let helper = std::cell::OnceCell::new();
        let context = NumericSetContext {
            info,
            values: &values,
            format: self,
            metadata,
            operands,
            required,
            helper: &helper,
        };
        let (labels, explanation) = self
            .emitter
            .call(&context)
            .map_err(|error| contextual(error, info))?
            .into_parts();
        Ok((
            labels,
            explanation,
            helper.get().map_or(metadata.precision, |set| set.precision),
        ))
    }
}

fn adaptive(precision: NumericPrecision) -> bool {
    matches!(
        precision,
        NumericPrecision::AdaptiveFractional { .. } | NumericPrecision::AdaptiveSignificant { .. }
    )
}

fn accept(
    result: FormattedSet,
    required: bool,
    builtin: bool,
    precision: NumericPrecision,
) -> Result<Option<FormattedSet>> {
    if (required || (builtin && adaptive(precision))) && !distinct(&result)? {
        Ok(None)
    } else {
        Ok(Some(result))
    }
}

fn distinct(set: &FormattedSet) -> Result<bool> {
    let mut order = crate::data::source::collect_source((0..set.members.len()).map(Ok))?;
    crate::data::source::sort_source_by(&mut order, |a, b| set.labels[*a].cmp(&set.labels[*b]))?;
    Ok(order.windows(2).all(|pair| {
        let (a, b) = (pair[0], pair[1]);
        set.labels[a] != set.labels[b] || set.members[a].scientifically_equal(&set.members[b])
    }))
}

fn contextual(error: Error, info: &ContextInfo) -> Error {
    let context = format!(
        "{:?} numeric function for {:?} ({:?})",
        info.role, info.owner, info.purpose
    );
    error.with_prefix(&context)
}
