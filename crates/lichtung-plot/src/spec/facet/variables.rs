//! Original field lists for one facet side. A tuple-valued field is still
//! a single dimension; only explicit lists contribute multiple levels.

use std::{collections::HashSet, sync::Arc};

use crate::{
    data::source::{collect_source, source_arc},
    layout::FacetKey,
    CategoryValues, Error, Result,
};

/// Ordered fields sharing one facet axis, from outermost to innermost.
/// Adapter selectors are bound before the core sees the field list.
#[derive(Clone, Debug)]
pub struct FacetVars<T = CategoryValues>(Arc<Vec<T>>);

impl<T> FacetVars<T> {
    /// Group two or more fields by their observed combinations.
    pub fn nested(fields: impl IntoIterator<Item = T>) -> Result<Self> {
        let fields = collect_source(fields.into_iter().map(Ok))?;
        if fields.len() < 2 {
            return Err(Error::Data(
                "nested facet variables require at least two fields".into(),
            ));
        }
        Ok(Self(source_arc(fields)?))
    }

    /// Fields in original declaration order.
    pub fn fields(&self) -> &[T] {
        &self.0
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for crate::CategoryValues {}
    impl Sealed for super::FacetVars {}
}

/// A categorical field or an explicit nested list of bound fields.
pub trait FacetDimension: sealed::Sealed + Clone {
    /// Actual fields, never labels or synthesized tuple keys.
    fn fields(&self) -> &[CategoryValues];
}

impl FacetDimension for CategoryValues {
    fn fields(&self) -> &[CategoryValues] {
        std::slice::from_ref(self)
    }
}

impl FacetDimension for FacetVars {
    fn fields(&self) -> &[CategoryValues] {
        self.fields()
    }
}

pub(super) fn distinct_fields<'a>(fields: impl Iterator<Item = &'a CategoryValues>) -> Result<()> {
    let mut seen = HashSet::new();
    for field in fields {
        crate::operation::check()?;
        seen.try_reserve(1)
            .map_err(|e| Error::Data(format!("facet variable index: {e}").into()))?;
        if !seen.insert(field.original_field()) {
            return Err(Error::Data(
                format!(
                    "facet dimensions must use different columns; repeated field {:?}",
                    field.original_field()
                )
                .into(),
            ));
        }
    }
    Ok(())
}

/// Visit each slot in original order, assigning dense ordinals only to
/// occupied combinations. The first slot for a combination owns its keys.
pub(super) fn visit_groups(
    fields: &[CategoryValues],
    folded: &[bool],
    mut visit: impl FnMut(usize, usize, bool) -> Result<()>,
) -> Result<()> {
    use std::collections::HashMap;
    let kept = collect_source(
        fields
            .iter()
            .zip(folded)
            .filter_map(|(field, &fold)| (!fold).then_some(Ok(field))),
    )?;
    let mut index = HashMap::<Vec<usize>, usize>::new();
    let mut codes = collect_source(kept.iter().map(|_| Ok(0)))?;
    for slot in 0..fields[0].len() {
        crate::operation::check()?;
        for (code, field) in codes.iter_mut().zip(&kept) {
            crate::operation::check()?;
            *code = field.level_index(slot).ok_or_else(|| {
                Error::Data(
                    format!(
                        "missing facet field {:?} at slot {slot}",
                        field.original_field()
                    )
                    .into(),
                )
            })?;
        }
        if let Some(&group) = index.get(&codes) {
            visit(slot, group, false)?;
        } else {
            let group = index.len();
            index
                .try_reserve(1)
                .map_err(|e| Error::Data(format!("facet levels: {e}").into()))?;
            index.insert(collect_source(codes.iter().copied().map(Ok))?, group);
            visit(slot, group, true)?;
        }
    }
    Ok(())
}

pub(super) fn validate(fields: &[CategoryValues]) -> Result<()> {
    distinct_fields(fields.iter())?;
    let rows = fields[0].len();
    for field in fields {
        if field.len() != rows {
            return Err(Error::Data(
                format!(
                    "facet field {:?} has {} values for {rows} rows",
                    field.original_field(),
                    field.len()
                )
                .into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn side_key(
    fields: &[CategoryValues],
    folded: &[bool],
    slot: usize,
) -> Result<FacetKey> {
    let mut levels = fields.iter().zip(folded).map(|(field, &fold)| {
        if fold {
            crate::layout::FacetMargin::total()
        } else {
            FacetKey::raw(field.key_at(slot).expect("valid category code"))
        }
    });
    if fields.len() == 1 {
        Ok(levels.next().expect("one field"))
    } else {
        FacetKey::nested(levels)
    }
}

pub(super) fn nested_levels(fields: &[CategoryValues]) -> Result<Vec<FacetKey>> {
    validate(fields)?;
    let folded = collect_source(fields.iter().map(|_| Ok(false)))?;
    let mut levels = Vec::new();
    visit_groups(fields, &folded, |slot, _, first| {
        if first {
            crate::layout::fit::reserve_growth(&mut levels, 1, "facet levels")?;
            levels.push(side_key(fields, &folded, slot)?);
        }
        Ok(())
    })?;
    Ok(levels)
}
