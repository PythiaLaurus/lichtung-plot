//! Reusable multi-axis error arm and range-error data contracts (`DataRole::ErrorArms`).

use super::{
    ArrayValues, AxisValues, CellValueData, CellValues, ComponentPathPart, DataComponentInfo,
    DataDomainInfo, DataDomainRef, DataPayload, InstanceId, MemberAddress, NdArray, QuantityValues,
    SourceMembers,
};
use crate::coordinates::{AxisRef, AxisValue};
use crate::units::{IntoUnit, Unit};
use crate::{BooleanValues, Error, Result};

mod sealed {
    pub trait Sealed {}
}

/// Authored Boolean scalar, aligned column, matrix, or keyed table for directional limit flags.
///
/// The exact branch is preserved for readback; an absent limit declaration is represented as
/// `None` on [`RangeErrors`] rather than a fabricated column of `false`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum BooleanBinding {
    /// One explicit scalar Boolean broadcast across observations.
    Fixed(bool),
    /// An observation-aligned Boolean column.
    Values(BooleanValues),
    /// A rank-two Boolean array.
    Matrix(NdArray<bool, 2>),
    /// An independently keyed Boolean table.
    Keyed(CellValues),
}

impl BooleanBinding {
    /// Construct a keyed Boolean binding, verifying that the table values are Boolean.
    pub fn keyed(values: CellValues) -> Result<Self> {
        if !matches!(values.values(), CellValueData::Boolean(_)) {
            return Err(Error::Data(
                "limit flags keyed table must carry Boolean values".into(),
            ));
        }
        Ok(Self::Keyed(values))
    }

    /// Borrow the fixed scalar Boolean branch.
    #[must_use]
    pub const fn get_fixed(&self) -> Option<bool> {
        match self {
            Self::Fixed(value) => Some(*value),
            _ => None,
        }
    }

    /// Borrow the observation-aligned Boolean column branch.
    #[must_use]
    pub const fn get_values(&self) -> Option<&BooleanValues> {
        match self {
            Self::Values(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow the rank-two Boolean matrix branch.
    #[must_use]
    pub const fn get_matrix(&self) -> Option<&NdArray<bool, 2>> {
        match self {
            Self::Matrix(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow the independently keyed Boolean table branch.
    #[must_use]
    pub const fn get_keyed(&self) -> Option<&CellValues> {
        match self {
            Self::Keyed(values) => Some(values),
            _ => None,
        }
    }

    /// Logical length of this binding.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Fixed(_) => 1,
            Self::Values(values) => values.len(),
            Self::Matrix(values) => values.len(),
            Self::Keyed(values) => values.keys().len(),
        }
    }

    /// Whether no entries are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl From<bool> for BooleanBinding {
    fn from(value: bool) -> Self {
        Self::Fixed(value)
    }
}

impl From<BooleanValues> for BooleanBinding {
    fn from(values: BooleanValues) -> Self {
        Self::Values(values)
    }
}

impl From<NdArray<bool, 2>> for BooleanBinding {
    fn from(values: NdArray<bool, 2>) -> Self {
        Self::Matrix(values)
    }
}

/// Convert a scalar, column, matrix, [`BooleanBinding`], or optional binding into an optional
/// [`BooleanBinding`] for [`RangeErrors::limits`].
pub trait IntoBooleanBinding: sealed::Sealed {
    /// Convert into an optional [`BooleanBinding`].
    fn into_boolean_binding(self) -> Option<BooleanBinding>;
}

impl sealed::Sealed for bool {}
impl IntoBooleanBinding for bool {
    fn into_boolean_binding(self) -> Option<BooleanBinding> {
        Some(BooleanBinding::Fixed(self))
    }
}

impl sealed::Sealed for BooleanValues {}
impl IntoBooleanBinding for BooleanValues {
    fn into_boolean_binding(self) -> Option<BooleanBinding> {
        Some(BooleanBinding::Values(self))
    }
}

impl sealed::Sealed for NdArray<bool, 2> {}
impl IntoBooleanBinding for NdArray<bool, 2> {
    fn into_boolean_binding(self) -> Option<BooleanBinding> {
        Some(BooleanBinding::Matrix(self))
    }
}

impl sealed::Sealed for BooleanBinding {}
impl IntoBooleanBinding for BooleanBinding {
    fn into_boolean_binding(self) -> Option<BooleanBinding> {
        Some(self)
    }
}

impl<T: Into<BooleanBinding>> sealed::Sealed for Option<T> {}
impl<T: Into<BooleanBinding>> IntoBooleanBinding for Option<T> {
    fn into_boolean_binding(self) -> Option<BooleanBinding> {
        self.map(Into::into)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum RangeErrorsKind {
    Symmetric(QuantityValues),
    Offsets {
        minus: QuantityValues,
        plus: QuantityValues,
    },
    Endpoints {
        lower: QuantityValues,
        upper: QuantityValues,
    },
}

/// Authored error specification for one coordinate axis.
///
/// Retains the exact authored representation (`symmetric`, `offsets`, or `endpoints`),
/// scalar-versus-vector branches, optional unit declaration, and directional limit flags
/// without converting offsets into supplied endpoints.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeErrors {
    kind: RangeErrorsKind,
    lower_only: Option<BooleanBinding>,
    upper_only: Option<BooleanBinding>,
    unit: Option<Unit>,
    reference_unit: Option<Unit>,
}

impl RangeErrors {
    /// Declare symmetric nonnegative error magnitudes around each center.
    #[must_use]
    pub fn symmetric(value: impl Into<QuantityValues>) -> Self {
        Self {
            kind: RangeErrorsKind::Symmetric(value.into()),
            lower_only: None,
            upper_only: None,
            unit: None,
            reference_unit: None,
        }
    }

    /// Declare asymmetric nonnegative minus and plus offsets around each center.
    #[must_use]
    pub fn offsets(minus: impl Into<QuantityValues>, plus: impl Into<QuantityValues>) -> Self {
        Self {
            kind: RangeErrorsKind::Offsets {
                minus: minus.into(),
                plus: plus.into(),
            },
            lower_only: None,
            upper_only: None,
            unit: None,
            reference_unit: None,
        }
    }

    /// Declare absolute lower and upper endpoints enclosing each center.
    #[must_use]
    pub fn endpoints(lower: impl Into<QuantityValues>, upper: impl Into<QuantityValues>) -> Self {
        Self {
            kind: RangeErrorsKind::Endpoints {
                lower: lower.into(),
                upper: upper.into(),
            },
            lower_only: None,
            upper_only: None,
            unit: None,
            reference_unit: None,
        }
    }

    /// Attach directional lower-limit (`lower_only`, arrow toward larger values) and
    /// upper-limit (`upper_only`, arrow toward smaller values) flags.
    #[must_use]
    pub fn limits(
        mut self,
        lower_only: impl IntoBooleanBinding,
        upper_only: impl IntoBooleanBinding,
    ) -> Self {
        self.lower_only = lower_only.into_boolean_binding();
        self.upper_only = upper_only.into_boolean_binding();
        self
    }

    /// Set only the lower-limit flag (`lower_only`, arrow toward larger data values).
    #[must_use]
    pub fn lower_only(mut self, lower_only: impl IntoBooleanBinding) -> Self {
        self.lower_only = lower_only.into_boolean_binding();
        self
    }

    /// Set only the upper-limit flag (`upper_only`, arrow toward smaller data values).
    #[must_use]
    pub fn upper_only(mut self, upper_only: impl IntoBooleanBinding) -> Self {
        self.upper_only = upper_only.into_boolean_binding();
        self
    }

    /// Declare an explicit scientific unit for these error magnitudes or endpoints.
    pub fn unit(mut self, unit: impl IntoUnit) -> Result<Self> {
        self.unit = Some(unit.into_unit()?);
        self.reference_unit = None;
        Ok(self)
    }

    /// Clear any explicit unit declaration on this error specification.
    #[must_use]
    pub fn clear_unit(mut self) -> Self {
        self.unit = None;
        self
    }

    /// Borrow the symmetric error magnitude branch, if authored as symmetric.
    #[must_use]
    pub const fn get_symmetric(&self) -> Option<&QuantityValues> {
        match &self.kind {
            RangeErrorsKind::Symmetric(value) => Some(value),
            _ => None,
        }
    }

    /// Borrow the asymmetric `(minus, plus)` offset branch, if authored as offsets.
    #[must_use]
    pub const fn get_offsets(&self) -> Option<(&QuantityValues, &QuantityValues)> {
        match &self.kind {
            RangeErrorsKind::Offsets { minus, plus } => Some((minus, plus)),
            _ => None,
        }
    }

    /// Borrow the absolute `(lower, upper)` endpoint branch, if authored as endpoints.
    #[must_use]
    pub const fn get_endpoints(&self) -> Option<(&QuantityValues, &QuantityValues)> {
        match &self.kind {
            RangeErrorsKind::Endpoints { lower, upper } => Some((lower, upper)),
            _ => None,
        }
    }

    /// Borrow the authored lower-limit flag binding, if declared.
    #[must_use]
    pub const fn get_lower_only(&self) -> Option<&BooleanBinding> {
        self.lower_only.as_ref()
    }

    /// Borrow the authored upper-limit flag binding, if declared.
    #[must_use]
    pub const fn get_upper_only(&self) -> Option<&BooleanBinding> {
        self.upper_only.as_ref()
    }

    /// Borrow the explicit scientific unit declared on this error specification.
    #[must_use]
    pub const fn get_unit(&self) -> Option<&Unit> {
        self.unit.as_ref()
    }

    /// Borrow the physical reference unit captured for bare numeric scalar operands.
    ///
    /// For symmetric and asymmetric offsets this is a difference unit (such as `delta_degC`
    /// for a `degC` axis); for absolute endpoints it is the axis's source position unit.
    /// Bound columns keep their own unit metadata and are never governed by `reference_unit`.
    #[must_use]
    pub const fn get_reference_unit(&self) -> Option<&Unit> {
        self.reference_unit.as_ref()
    }

    /// Whether these errors were authored as symmetric magnitudes.
    #[must_use]
    pub const fn is_symmetric(&self) -> bool {
        matches!(self.kind, RangeErrorsKind::Symmetric(_))
    }

    /// Whether these errors were authored as asymmetric offsets.
    #[must_use]
    pub const fn is_offsets(&self) -> bool {
        matches!(self.kind, RangeErrorsKind::Offsets { .. })
    }

    /// Whether these errors were authored as absolute endpoints.
    #[must_use]
    pub const fn is_endpoints(&self) -> bool {
        matches!(self.kind, RangeErrorsKind::Endpoints { .. })
    }

    pub(crate) fn quantity_parts(&self) -> Vec<(&'static str, &QuantityValues)> {
        match &self.kind {
            RangeErrorsKind::Symmetric(v) => vec![("symmetric", v)],
            RangeErrorsKind::Offsets { minus, plus } => vec![("minus", minus), ("plus", plus)],
            RangeErrorsKind::Endpoints { lower, upper } => vec![("lower", lower), ("upper", upper)],
        }
    }

    pub(crate) fn aligned_vectors(&self) -> Vec<&AxisValues> {
        self.quantity_parts()
            .into_iter()
            .filter_map(|(_, q)| q.get_vector())
            .collect()
    }

    pub(crate) fn aligned_booleans(&self) -> Vec<&BooleanValues> {
        [self.lower_only.as_ref(), self.upper_only.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(BooleanBinding::get_values)
            .collect()
    }

    pub(crate) fn effective_unit(&self) -> Option<&Unit> {
        if let Some(unit) = self.unit.as_ref() {
            return Some(unit);
        }
        let mut found: Option<&Unit> = None;
        for (_, q) in self.quantity_parts() {
            let u = match q {
                QuantityValues::Vector(AxisValues::Numeric(v)) => v.get_unit(),
                _ => None,
            };
            if let Some(u) = u {
                match found {
                    None => found = Some(u),
                    Some(prev) if prev == u => {}
                    Some(_) => return None,
                }
            }
        }
        found
    }

    pub(crate) fn has_numeric_scalar(&self) -> bool {
        self.quantity_parts()
            .into_iter()
            .any(|(_, q)| matches!(q, QuantityValues::Scalar(AxisValue::Numeric(_))))
    }

    pub(crate) fn scalar_reference_for_axis(&self, axis_unit: &Unit) -> Result<Option<Unit>> {
        if self.unit.is_some() || !self.has_numeric_scalar() {
            return Ok(None);
        }
        if self.is_endpoints() {
            Ok(Some(axis_unit.clone()))
        } else {
            Ok(Some(axis_unit.difference()?))
        }
    }

    pub(crate) fn bind_scalar_unit(&mut self, axis_unit: Option<&Unit>) {
        if self.unit.is_some() || !self.has_numeric_scalar() {
            return;
        }
        let Some(axis_unit) = axis_unit else {
            return;
        };
        if let Some(existing) = &self.reference_unit {
            if self.is_endpoints() && existing.completes_temperature_with(axis_unit) {
                self.reference_unit = Some(axis_unit.clone());
            }
            return;
        }
        if let Ok(Some(reference)) = self.scalar_reference_for_axis(axis_unit) {
            self.reference_unit = Some(reference);
        }
    }

    pub(crate) fn clear_reference_unit(&mut self) {
        self.reference_unit = None;
    }

    pub(crate) fn with_reference_unit(mut self, unit: Unit) -> Self {
        self.reference_unit = Some(unit);
        self
    }

    pub(crate) fn push_components(
        &self,
        axis_name: &'static str,
        out: &mut Vec<DataComponentInfo>,
    ) {
        let explicit_unit = self.unit.as_ref();
        let scalar_unit = explicit_unit.or(self.reference_unit.as_ref());
        for (field, quantity) in self.quantity_parts() {
            let path = vec![
                ComponentPathPart::Field(axis_name.to_owned()),
                ComponentPathPart::Field(field.to_owned()),
            ];
            push_quantity_component(path, quantity, explicit_unit, scalar_unit, out);
        }
        for (field, binding) in [
            ("lower_only", self.lower_only.as_ref()),
            ("upper_only", self.upper_only.as_ref()),
        ] {
            let Some(binding) = binding else { continue };
            let path = vec![
                ComponentPathPart::Field(axis_name.to_owned()),
                ComponentPathPart::Field(field.to_owned()),
            ];
            push_boolean_component(path, binding, out);
        }
    }
}

fn push_quantity_component(
    path: Vec<ComponentPathPart>,
    quantity: &QuantityValues,
    explicit_unit: Option<&Unit>,
    scalar_unit: Option<&Unit>,
    out: &mut Vec<DataComponentInfo>,
) {
    match quantity {
        QuantityValues::Scalar(value) => {
            let unit = match value {
                AxisValue::Numeric(_) => scalar_unit,
                _ => explicit_unit,
            };
            let mut info = DataComponentInfo::axis_scalar(path, value, unit);
            if unit.is_some() && info.unit().is_none() {
                info = info.with_unit(unit.cloned());
            }
            out.push(info);
        }
        QuantityValues::Vector(axis) => {
            let mut info = DataComponentInfo::position(path, axis);
            if info.unit().is_none() {
                if let Some(unit) = explicit_unit {
                    info = info.with_unit(Some(unit.clone()));
                }
            }
            out.push(info);
        }
        QuantityValues::Matrix(array) => {
            if let Ok(mut info) =
                DataComponentInfo::captured_at(path, &DataPayload::Array(array.clone()))
            {
                if info.unit().is_none() {
                    if let Some(unit) = explicit_unit {
                        info = info.with_unit(Some(unit.clone()));
                    }
                }
                out.push(info);
            }
        }
        QuantityValues::Keyed(cells) => {
            out.extend(cells.components().iter().cloned());
        }
    }
}

fn push_boolean_component(
    path: Vec<ComponentPathPart>,
    binding: &BooleanBinding,
    out: &mut Vec<DataComponentInfo>,
) {
    match binding {
        BooleanBinding::Fixed(_) => {
            out.push(DataComponentInfo::boolean_scalar(path));
        }
        BooleanBinding::Values(values) => {
            out.push(DataComponentInfo::boolean(path, values));
        }
        BooleanBinding::Matrix(array) => {
            if let Ok(info) = DataComponentInfo::captured_at(
                path,
                &DataPayload::Array(ArrayValues::BoolD2(array.clone())),
            ) {
                out.push(info);
            }
        }
        BooleanBinding::Keyed(cells) => {
            out.extend(cells.components().iter().cloned());
        }
    }
}

/// Reusable multi-axis error arm declaration (`DataRole::ErrorArms`).
///
/// Retains the actual authored `x` and/or `y` [`RangeErrors`] without flattening into
/// synthetic roles or converting offsets into supplied endpoints.
#[derive(Debug, Clone)]
pub struct ErrorArms {
    x: Option<RangeErrors>,
    y: Option<RangeErrors>,
    z: Option<RangeErrors>,
    domain_id: InstanceId,
}

impl PartialEq for ErrorArms {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x && self.y == other.y && self.z == other.z
    }
}

impl ErrorArms {
    /// Construct error arms on the horizontal (`x`) axis only.
    #[must_use]
    pub fn horizontal(x: RangeErrors) -> Self {
        Self {
            x: Some(x),
            y: None,
            z: None,
            domain_id: InstanceId::new(),
        }
    }

    /// Construct error arms on the vertical (`y`) axis only.
    #[must_use]
    pub fn vertical(y: RangeErrors) -> Self {
        Self {
            x: None,
            y: Some(y),
            z: None,
            domain_id: InstanceId::new(),
        }
    }

    /// Construct error arms on both the horizontal (`x`) and vertical (`y`) axes.
    #[must_use]
    pub fn both(x: RangeErrors, y: RangeErrors) -> Self {
        Self {
            x: Some(x),
            y: Some(y),
            z: None,
            domain_id: InstanceId::new(),
        }
    }

    /// Borrow the horizontal (`x`) error specification, if declared.
    #[must_use]
    pub const fn get_x(&self) -> Option<&RangeErrors> {
        self.x.as_ref()
    }

    /// Borrow the vertical (`y`) error specification, if declared.
    #[must_use]
    pub const fn get_y(&self) -> Option<&RangeErrors> {
        self.y.as_ref()
    }

    /// Borrow the third-axis (`z`) error specification, if declared (always `None` in 2D Cartesian).
    #[must_use]
    pub const fn get_z(&self) -> Option<&RangeErrors> {
        self.z.as_ref()
    }

    /// Borrow the error specification for an explicit coordinate axis (`AxisRef::X` or `AxisRef::Y`).
    pub fn get_axis(&self, axis: AxisRef) -> Result<Option<&RangeErrors>> {
        match axis {
            AxisRef::X => Ok(self.x.as_ref()),
            AxisRef::Y => Ok(self.y.as_ref()),
            other => Err(Error::Data(
                format!("error arms only support primary X and Y axes; got {other:?}").into(),
            )),
        }
    }

    /// Inspect component domains declared inside these error arms.
    #[must_use]
    pub fn domains(&self) -> Vec<DataDomainInfo> {
        let mut components = Vec::new();
        if let Some(x) = &self.x {
            x.push_components("x", &mut components);
        }
        if let Some(y) = &self.y {
            y.push_components("y", &mut components);
        }
        let shape = self
            .first_vector_len()
            .map_or_else(Vec::new, |len| vec![len]);
        vec![DataDomainInfo::standalone(
            self.domain_id.clone(),
            shape,
            components,
        )]
    }

    /// Read original members for a standalone domain address, if available.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        at: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        let domains = self.domains();
        if domains.iter().any(|info| info.reference() == domain) {
            let _ = at.into();
            Ok(None)
        } else {
            Err(Error::Data("unknown ErrorArms domain reference".into()))
        }
    }

    pub(crate) fn first_vector_len(&self) -> Option<usize> {
        for range in [self.x.as_ref(), self.y.as_ref()].into_iter().flatten() {
            if let Some(v) = range.aligned_vectors().into_iter().next() {
                return Some(v.len());
            }
            if let Some(b) = range.aligned_booleans().into_iter().next() {
                return Some(b.len());
            }
        }
        None
    }

    pub(crate) fn aligned_vectors(&self) -> Vec<&AxisValues> {
        let mut out = Vec::new();
        if let Some(x) = &self.x {
            out.extend(x.aligned_vectors());
        }
        if let Some(y) = &self.y {
            out.extend(y.aligned_vectors());
        }
        out
    }

    pub(crate) fn aligned_booleans(&self) -> Vec<&BooleanValues> {
        let mut out = Vec::new();
        if let Some(x) = &self.x {
            out.extend(x.aligned_booleans());
        }
        if let Some(y) = &self.y {
            out.extend(y.aligned_booleans());
        }
        out
    }

    pub(crate) fn unique_unit(&self) -> Option<&Unit> {
        match (&self.x, &self.y) {
            (Some(x), None) => x.effective_unit(),
            (None, Some(y)) => y.effective_unit(),
            (Some(x), Some(y)) => match (x.effective_unit(), y.effective_unit()) {
                (Some(ux), Some(uy)) if ux == uy => Some(ux),
                _ => None,
            },
            (None, None) => None,
        }
    }

    pub(crate) fn bind_scalar_units(&mut self, x_unit: Option<&Unit>, y_unit: Option<&Unit>) {
        if let Some(x) = &mut self.x {
            x.bind_scalar_unit(x_unit);
        }
        if let Some(y) = &mut self.y {
            y.bind_scalar_unit(y_unit);
        }
    }

    pub(crate) fn bind_scalar_unit_for_axis(&mut self, axis: usize, unit: Option<&Unit>) {
        match axis {
            0 => {
                if let Some(x) = &mut self.x {
                    x.bind_scalar_unit(unit);
                }
            }
            1 => {
                if let Some(y) = &mut self.y {
                    y.bind_scalar_unit(unit);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn clear_scalar_reference_unit_for_axis(&mut self, axis: usize) {
        match axis {
            0 => {
                if let Some(x) = &mut self.x {
                    x.clear_reference_unit();
                }
            }
            1 => {
                if let Some(y) = &mut self.y {
                    y.clear_reference_unit();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn push_components(&self, out: &mut Vec<DataComponentInfo>) {
        if let Some(x) = &self.x {
            x.push_components("x", out);
        }
        if let Some(y) = &self.y {
            y.push_components("y", out);
        }
    }
}
