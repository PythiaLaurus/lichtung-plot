//! Both directions of a Matrix variable share one physical reference.
use super::{Plot, PlotDescription};
use crate::{
    data::{NamedNumericValues, RawKey},
    kind::MatrixFamily,
    units::{Equivalency, IntoUnit, IntoUnitTarget, Unit, UnitTarget},
    Error, Result,
};

#[derive(Clone, Default)]
pub(crate) struct MatrixUnits {
    pub(crate) source: Option<Unit>,
    pub(crate) target: Option<UnitTarget>,
    pub(crate) equivalency: Option<Equivalency>,
    // Only the operation's copy stores a trained target.
    pub(crate) effective: Option<Unit>,
}

impl PlotDescription {
    pub(crate) fn matrix_source<'a>(
        &'a self,
        variable: &'a NamedNumericValues,
    ) -> Option<&'a Unit> {
        self.payload
            .matrix_units
            .get(&variable.key)
            .and_then(|units| units.source.as_ref())
            .or_else(|| variable.get_unit())
    }

    pub(crate) fn matrix_display<'a>(
        &'a self,
        variable: &'a NamedNumericValues,
    ) -> Option<&'a Unit> {
        self.payload
            .matrix_units
            .get(&variable.key)
            .and_then(|units| units.effective.as_ref())
            .or_else(|| self.matrix_source(variable))
    }

    pub(crate) fn matrix_equivalency(&self, key: &RawKey) -> Option<Equivalency> {
        self.payload.matrix_units.get(key)?.equivalency
    }

    pub(crate) fn resolve_matrix_display(
        &self,
        variable: &NamedNumericValues,
    ) -> Result<Option<Unit>> {
        let source = self.matrix_source(variable);
        let Some(target) = self
            .payload
            .matrix_units
            .get(&variable.key)
            .and_then(|u| u.target.as_ref())
        else {
            return Ok(source.cloned());
        };
        let source = source.ok_or_else(|| {
            Error::Data(format!("Matrix variable {:?} has no source unit", variable.key).into())
        })?;
        if let Some(relation) = self.matrix_equivalency(&variable.key) {
            let unit = target.fixed_unit().expect("fixed equivalency target");
            source.converter_to_with(unit, relation)?;
            return Ok(Some(unit.clone()));
        }
        let maximum = if target.fixed_unit().is_none() {
            self.matrix_training_maximum(variable, source, target)?
        } else {
            0.
        };
        target.resolve(source, (0., maximum)).map(Some)
    }

    /// Move the selected variable declarations onto an extracted panel's
    /// physical axes. A native diagonal's second axis belongs to Density.
    pub(crate) fn extract_matrix_units(&mut self, keys: [&RawKey; 2]) {
        let diagonal = self.kind() == crate::plots::PlotKind::Density;
        let payload = self.payload_mut();
        let variables = std::mem::take(&mut payload.matrix_units);
        for (side, key) in keys.into_iter().enumerate() {
            if side == 1 && diagonal {
                continue;
            }
            if let Some(units) = variables.get(key) {
                let axis = payload.axes[side].units_mut();
                axis.source.clone_from(&units.source);
                axis.target.clone_from(&units.target);
                axis.equivalency = units.equivalency;
            }
        }
    }

    pub(super) fn edit_matrix_units(
        &mut self,
        key: RawKey,
        edit: impl FnOnce(&mut MatrixUnits),
    ) -> Result<()> {
        let grid = self
            .matrix_variables()
            .ok_or_else(|| Error::Data("expected Matrix variables".into()))?;
        let original = grid.get(&key)?.get_unit();
        let mut units = self
            .payload
            .matrix_units
            .get(&key)
            .cloned()
            .unwrap_or_default();
        edit(&mut units);
        if let (Some(declared), Some(column)) = (&units.source, original) {
            if !declared.same_representation(column) {
                return Err(Error::Data(format!("Matrix variable {key:?}: source unit {} conflicts with column {}; use matrix_target_unit to convert", declared.expression(), column.expression()).into()));
            }
        }
        if let (Some(source), Some(target)) = (
            units.source.as_ref().or(original),
            units.target.as_ref().and_then(UnitTarget::fixed_unit),
        ) {
            match units.equivalency {
                Some(relation) => source.converter_to_with(target, relation),
                None => source.converter_to(target),
            }
            .map_err(|e| e.with_prefix(&format!("Matrix variable {key:?}")))?;
        }
        let declarations = &mut self.payload_mut().matrix_units;
        if units.source.is_none() && units.target.is_none() {
            declarations.remove(&key);
        } else {
            declarations.insert(key, units);
        }
        Ok(())
    }
}

impl<K: MatrixFamily> Plot<K> {
    /// Declare the source unit of a bare Matrix variable by its original key.
    pub fn matrix_unit(mut self, variable: impl Into<RawKey>, unit: impl IntoUnit) -> Result<Self> {
        let source = unit.into_unit()?;
        let key = variable.into();
        if self
            .get_matrix_unit(key.clone())?
            .is_some_and(|old| !old.same_representation(&source))
        {
            return Err(Error::Data(format!("Matrix variable {key:?}: clear the original unit before declaring a different source").into()));
        }
        self.description
            .edit_matrix_units(key, |u| u.source = Some(source))?;
        Ok(self)
    }

    /// Set one variable's display policy on all its occupied axes. Native
    /// diagonal KDEs are still estimated in that variable's source unit.
    pub fn matrix_target_unit(
        mut self,
        variable: impl Into<RawKey>,
        target: impl IntoUnitTarget,
    ) -> Result<Self> {
        let target = target.into_unit_target()?;
        self.description.edit_matrix_units(variable.into(), |u| {
            u.target = Some(target);
            u.equivalency = None;
        })?;
        Ok(self)
    }

    /// Apply an explicit physical relation only to the named variable.
    pub fn matrix_target_unit_with(
        mut self,
        variable: impl Into<RawKey>,
        target: impl IntoUnit,
        relation: Equivalency,
    ) -> Result<Self> {
        let target = UnitTarget::fixed(target)?;
        self.description.edit_matrix_units(variable.into(), |u| {
            u.target = Some(target);
            u.equivalency = Some(relation);
        })?;
        Ok(self)
    }

    /// Physical relation selected for an original Matrix key, if any.
    pub fn get_matrix_equivalency(
        &self,
        variable: impl Into<RawKey>,
    ) -> Result<Option<Equivalency>> {
        let key = variable.into();
        self.description
            .matrix_variables()
            .expect("Matrix")
            .get(&key)?;
        Ok(self.description.matrix_equivalency(&key))
    }

    /// Return the source declaration or the original column's own unit.
    pub fn get_matrix_unit(&self, variable: impl Into<RawKey>) -> Result<Option<&Unit>> {
        let key = variable.into();
        let column = self
            .description
            .matrix_variables()
            .expect("Matrix")
            .get(&key)?;
        Ok(self
            .description
            .payload
            .matrix_units
            .get(&key)
            .and_then(|u| u.source.as_ref())
            .or_else(|| column.get_unit()))
    }

    /// Original expression of the variable's resolved source unit.
    pub fn get_matrix_unit_declaration(&self, variable: impl Into<RawKey>) -> Result<Option<&str>> {
        Ok(self.get_matrix_unit(variable)?.map(Unit::expression))
    }

    /// Inspect a variable's display policy without estimating its density.
    pub fn get_matrix_target_unit(
        &self,
        variable: impl Into<RawKey>,
    ) -> Result<Option<&UnitTarget>> {
        let key = variable.into();
        self.description
            .matrix_variables()
            .expect("Matrix")
            .get(&key)?;
        Ok(self
            .description
            .payload
            .matrix_units
            .get(&key)
            .and_then(|u| u.target.as_ref()))
    }

    /// Clear the explicit source while retaining the original column metadata.
    pub fn clear_matrix_unit(mut self, variable: impl Into<RawKey>) -> Result<Self> {
        self.description
            .edit_matrix_units(variable.into(), |u| u.source = None)?;
        Ok(self)
    }

    /// Return a variable's display to its original measurement unit.
    pub fn clear_matrix_target_unit(mut self, variable: impl Into<RawKey>) -> Result<Self> {
        self.description.edit_matrix_units(variable.into(), |u| {
            u.target = None;
            u.equivalency = None;
        })?;
        Ok(self)
    }
}
