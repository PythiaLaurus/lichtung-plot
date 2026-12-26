//! The in-memory side of native Recipe evaluation. Sources are borrowed only
//! for the operation that actually adopts them; the resulting plot owns values.

use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashSet},
    marker::PhantomData,
    rc::Rc,
};

use crate::{
    data::{
        BindingSelector, DataSourceInfo, DataSourceRef, LabelValues, RawKey, RawKeyValues,
        SourceRows, TextValues,
    },
    BooleanValues, CategoryValues, NumericValues, Result,
};

use super::{codec::invalid, keys::selector_pending};
mod measurements;
use measurements::FieldUnit;

/// A lazy native input bridge for adapters. The marker permits another crate
/// to implement this protocol for its own supported external container.
#[doc(hidden)]
pub trait BindingInput<M = ()> {
    /// Describe this input and provide its actually selected native values.
    fn binding_object(&self) -> Result<BindingObject<'_>>;
}

trait Provider {
    fn object(&self) -> Result<BindingObject<'_>>;
}

struct Input<T, M>(T, PhantomData<M>);

impl<T: BindingInput<M>, M> Provider for Input<T, M> {
    fn object(&self) -> Result<BindingObject<'_>> {
        self.0.binding_object()
    }
}

struct NamedInput<'a> {
    key: RawKey,
    provider: Box<dyn Provider + 'a>,
    units: Vec<(BindingSelector, crate::units::Unit)>,
}

impl NamedInput<'_> {
    fn deferred(&self) -> BindingObject<'_> {
        BindingObject::deferred(move || {
            self.provider
                .object()?
                .attach_units(&self.units, |unit| FieldUnit::Memory(unit.clone()))
        })
    }
}

/// A heterogeneous collection of independent named in-memory binding sources.
/// It can also supply a structured object as one binding.
#[derive(Default)]
pub struct Bindings<'a> {
    // A panel recipe can use only declared projections and independent regions.
    pub(super) panel: Option<&'a super::panel::PanelRecipe>,
    pub(super) panel_data: Option<&'a crate::data::PanelData>,
    inputs: Vec<NamedInput<'a>>,
}

impl<'a> Bindings<'a> {
    /// Start an empty binding collection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a borrowed or owned input without reading or converting it.
    pub fn bind<T: BindingInput<M> + 'a, M: 'a>(
        mut self,
        name: impl Into<RawKey>,
        input: T,
    ) -> Result<Self> {
        let key = name.into();
        if self.inputs.iter().any(|existing| existing.key == key) {
            return Err(invalid(format!("duplicate binding {key:?}")));
        }
        self.inputs.push(NamedInput {
            key,
            provider: Box::new(Input(input, PhantomData)),
            units: Vec::new(),
        });
        Ok(self)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &RawKey> {
        self.inputs.iter().map(|input| &input.key)
    }

    pub(super) fn get(&self, name: &RawKey) -> Option<BindingObject<'_>> {
        self.inputs
            .iter()
            .find(|input| &input.key == name)
            .map(NamedInput::deferred)
    }
}

impl BindingInput for &Bindings<'_> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::members(
            self.inputs
                .iter()
                .map(|input| (input.key.clone(), input.deferred()))
                .collect(),
        ))
    }
}

/// Inferred input protocol for either a heterogeneous collection or an
/// ordinary homogeneous sequence of `(name, value)` pairs.
#[doc(hidden)]
pub trait BindingArguments<M> {
    /// Borrow one prepared registry of lazy input sources for the operation.
    fn with_bindings<T>(self, use_bindings: impl FnOnce(&Bindings<'_>) -> Result<T>) -> Result<T>;
}

/// Marker of an explicitly heterogeneous registry.
#[doc(hidden)]
pub struct RegistryArguments;
/// Marker of a sequence using one input protocol.
#[doc(hidden)]
pub struct SequenceArguments<M>(PhantomData<M>);

impl BindingArguments<RegistryArguments> for &Bindings<'_> {
    fn with_bindings<T>(self, use_bindings: impl FnOnce(&Bindings<'_>) -> Result<T>) -> Result<T> {
        use_bindings(self)
    }
}

impl<I, N, V, M> BindingArguments<SequenceArguments<M>> for I
where
    I: IntoIterator<Item = (N, V)>,
    N: Into<RawKey>,
    V: BindingInput<M>,
{
    fn with_bindings<T>(self, use_bindings: impl FnOnce(&Bindings<'_>) -> Result<T>) -> Result<T> {
        let mut bindings = Bindings::new();
        for (name, value) in self {
            bindings = bindings.bind(name, value)?;
        }
        use_bindings(&bindings)
    }
}

/// An actual source field and its lazy selected native value. A field without
/// a key belongs to a positional array, rather than an implicitly named table.
#[doc(hidden)]
#[derive(Clone)]
pub struct BindingField<'a> {
    key: Option<RawKey>,
    name: String,
    numeric: bool,
    value: BindingObject<'a>,
}

impl<'a> BindingField<'a> {
    pub(super) fn logical_key(&self) -> Option<&RawKey> {
        self.key.as_ref()
    }
    pub(super) fn name(&self) -> &str {
        &self.name
    }
    pub(super) fn object(&self) -> &BindingObject<'a> {
        &self.value
    }
    /// Register the original field metadata and the provider for its values.
    pub fn new(
        key: Option<RawKey>,
        name: impl Into<String>,
        numeric: bool,
        value: BindingObject<'a>,
    ) -> Self {
        Self {
            key,
            name: name.into(),
            numeric,
            value,
        }
    }
}

/// The actual logical source, with shared operation-local lazy evaluation.
/// Tables expose a column axis; independently named members do not.
#[doc(hidden)]
#[derive(Clone)]
pub struct BindingObject<'a>(Rc<Object<'a>>);

mod table;

enum Object<'a> {
    Measured {
        input: BindingObject<'a>,
        selector: BindingSelector,
        unit: FieldUnit,
        resolved: OnceCell<crate::units::Unit>,
    },
    TableColumn {
        len: usize,
        load: Box<dyn Fn() -> Result<crate::plots::TableColumn> + 'a>,
        vector: Option<BindingObject<'a>>,
    },
    Column(Column),
    Content(crate::composition::CompositionSource),
    FormulaBox(crate::FormulaBox),
    RaincloudGeometry(crate::plots::RaincloudGeometry, crate::formatting::Labels),
    Path2D(crate::elements::Path2D),
    Rgba8 {
        width: usize,
        height: usize,
        pixels: std::sync::Arc<[u8]>,
    },
    Table {
        rows: usize,
        fields: Vec<BindingField<'a>>,
    },
    Members(Vec<(RawKey, BindingObject<'a>)>),
    Indexed(Vec<BindingObject<'a>>),
    Sequence {
        rows: usize,
        vector: BindingObject<'a>,
        rectangle: BindingObject<'a>,
        rgba8: Option<BindingObject<'a>>,
    },
    Deferred {
        load: Box<dyn Fn() -> Result<BindingObject<'a>> + 'a>,
        ready: OnceCell<BindingObject<'a>>,
    },
}

/// Logical dtype evidence of a selected native value column.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BindingColumnType {
    /// An actual primitive numeric column.
    Numeric,
    /// Numeric storage whose integer observations must survive binary64 projection.
    ExactNumeric,
    /// String or dictionary category identity.
    Category,
    /// An actual Boolean column.
    Boolean,
    /// A column without typed values.
    Null,
    /// Explicit raw keys or untyped values.
    Keys,
}

fn boolean_token(token: &str) -> Option<bool> {
    if token.eq_ignore_ascii_case("true") {
        Some(true)
    } else if token.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
pub(super) enum TextType {
    String,
    Boolean,
    F32,
    F64,
    Signed(u32),
    Unsigned(u32),
}
impl TextType {
    pub(super) fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "string" => Self::String,
            "bool" => Self::Boolean,
            "f32" => Self::F32,
            "f64" => Self::F64,
            "i8" => Self::Signed(8),
            "i16" => Self::Signed(16),
            "i32" => Self::Signed(32),
            "i64" => Self::Signed(64),
            "i128" => Self::Signed(128),
            "u8" => Self::Unsigned(8),
            "u16" => Self::Unsigned(16),
            "u32" => Self::Unsigned(32),
            "u64" => Self::Unsigned(64),
            "u128" => Self::Unsigned(128),
            _ => return Err(invalid(format!("unsupported text dtype {value:?}"))),
        })
    }

    pub(super) fn numeric(self) -> bool {
        !matches!(self, Self::String | Self::Boolean)
    }

    pub(super) fn valid(self, token: &str) -> bool {
        let token = token.trim();
        if token.is_empty() || matches!(self, Self::String) {
            return true;
        }
        match self {
            Self::String => true,
            Self::Boolean => boolean_token(token).is_some(),
            Self::F32 => token.parse::<f32>().is_ok(),
            Self::F64 => token.parse::<f64>().is_ok(),
            Self::Signed(bits) => token.parse::<i128>().is_ok_and(|value| {
                bits == 128 || (-1_i128 << (bits - 1)..1_i128 << (bits - 1)).contains(&value)
            }),
            Self::Unsigned(bits) => token
                .parse::<u128>()
                .is_ok_and(|value| bits == 128 || value < 1_u128 << bits),
        }
    }

    fn key(self, token: &str) -> Result<Option<RawKey>> {
        let raw = token;
        let token = token.trim();
        if matches!(self, Self::String) {
            return Ok(Some(RawKey::from(raw)));
        }
        if token.is_empty() {
            return Ok(None);
        }
        if !self.valid(token) {
            return Err(invalid(format!("invalid typed key token {raw:?}")));
        }
        let key = match self {
            Self::String => unreachable!("handled string tokens"),
            Self::Boolean => RawKey::Boolean(boolean_token(token).expect("validated Boolean")),
            Self::F32 => RawKey::Float(f64::from(token.parse::<f32>().expect("validated f32"))),
            Self::F64 => RawKey::Float(token.parse::<f64>().expect("validated f64")),
            Self::Signed(_) | Self::Unsigned(_) => {
                RawKey::Integer(super::keys::decode_integer(token)?)
            }
        };
        Ok(Some(key))
    }
}

#[derive(Clone)]
pub(super) enum Column {
    Numeric(NumericValues),
    Category(CategoryValues),
    TextValues(TextValues),
    EstimateStatus(std::sync::Arc<crate::data::EstimateStatusBinding>),
    Boolean(BooleanValues),
    Rows(SourceRows),
    Integer(crate::data::IntegerValues),
    Date(crate::data::DateValues),
    Instant(crate::data::TimeValues),
    Duration(crate::data::DurationValues),
    SignificanceTargets(std::sync::Arc<[crate::elements::SignificanceTarget]>),
    SignificanceMarks(std::sync::Arc<[crate::elements::SignificanceMark]>),
    FacetCells(std::sync::Arc<[crate::layout::FacetCell]>),
    Keys {
        values: RawKeyValues,
        dtype: BindingColumnType,
        // Sparse scientific values that cannot be recovered from the key
        // alone (JSON integer -0, or a non-transferable floating key).
        numeric_projections: std::sync::Arc<BTreeMap<usize, f64>>,
        display_labels: Option<std::sync::Arc<std::collections::HashMap<RawKey, String>>>,
    },
    Text {
        values: CategoryValues,
        numeric: bool,
        dtype: Option<TextType>,
    },
}

macro_rules! direct_inputs {
    ($($native:ty => $method:ident,$variant:ident),+ $(,)?) => {$(
        impl BindingObject<'_> {
            #[doc(hidden)]
            pub fn $method(values: $native) -> Self {
                Self(Rc::new(Object::Column(Column::$variant(values))))
            }
        }

        impl BindingInput for &$native {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(BindingObject::$method((*self).clone()))
            }
        }

        impl BindingInput for $native {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(BindingObject::$method(self.clone()))
            }
        }
    )+};
}
// Explicit native conversion methods also let typed adapters preserve their
// existing native column snapshots without an intermediate list of floats.
direct_inputs!(
    NumericValues => numeric, Numeric,
    CategoryValues => category, Category,
    TextValues => text_values, TextValues,
    BooleanValues => boolean, Boolean,
    SourceRows => rows, Rows,
);

impl BindingInput for LabelValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        match self {
            Self::Strings(values) => values.binding_object(),
            Self::Text(values) => values.binding_object(),
        }
    }
}

impl BindingInput for &LabelValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        (*self).binding_object()
    }
}

macro_rules! typed_columns {
    ($($type:ty=>$method:ident,$variant:ident),+ $(,)?)=>{$(
        impl BindingObject<'_>{
            /// Retain an actual native typed declaration sequence.
            pub fn $method(values:impl Into<std::sync::Arc<[$type]>>)->Self{
                Self(Rc::new(Object::Column(Column::$variant(values.into()))))
            }
        }
        impl BindingInput for &[$type]{
            fn binding_object(&self)->Result<BindingObject<'_>>{Ok(BindingObject::$method(*self))}
        }
        impl BindingInput for &Vec<$type>{
            fn binding_object(&self)->Result<BindingObject<'_>>{Ok(BindingObject::$method(self.as_slice()))}
        }
        impl BindingInput for Vec<$type>{
            fn binding_object(&self)->Result<BindingObject<'_>>{Ok(BindingObject::$method(self.as_slice()))}
        }
        impl BindingInput for &std::sync::Arc<[$type]>{
            fn binding_object(&self)->Result<BindingObject<'_>>{Ok(BindingObject::$method((*self).clone()))}
        }
        impl<const N:usize> BindingInput for &[$type;N]{
            fn binding_object(&self)->Result<BindingObject<'_>>{Ok(BindingObject::$method(self.as_slice()))}
        }
    )+};
}
typed_columns!(
    crate::elements::SignificanceTarget=>significance_targets,SignificanceTargets,
    crate::elements::SignificanceMark=>significance_marks,SignificanceMarks,
    crate::layout::FacetCell=>facet_cells,FacetCells,
);

impl BindingObject<'_> {
    /// Capture exact scalar keys, including the logical numeric dtype flag
    /// for a column that may have no present values.
    pub fn keys(values: RawKeyValues, numeric: bool) -> Self {
        Self::typed_keys(
            values,
            if numeric {
                BindingColumnType::Numeric
            } else {
                BindingColumnType::Keys
            },
        )
    }

    /// Capture original scalar keys with their actual logical dtype.
    pub fn typed_keys(values: RawKeyValues, dtype: BindingColumnType) -> Self {
        Self::projected_keys(values, dtype, BTreeMap::new(), None)
    }

    /// Retain the time reference of a decoded temporal field. Plain timestamps
    /// remain available as original scalar keys to non-temporal roles.
    #[doc(hidden)]
    pub fn instants(values: crate::data::TimeValues) -> Result<Self> {
        if values.cf_reference().is_some() {
            return Ok(Self(Rc::new(Object::Column(Column::Instant(values)))));
        }
        Ok(Self::keys(time_keys(&values)?, false))
    }

    pub(super) fn keys_with_integer_zero(
        values: RawKeyValues,
        dtype: BindingColumnType,
        negative_zero: Vec<usize>,
    ) -> Self {
        let numbers = negative_zero.into_iter().map(|row| (row, -0.0)).collect();
        Self::projected_keys(values, dtype, numbers, None)
    }

    /// Retain actual host display projections independently of original key identity.
    pub fn display_keys(
        values: RawKeyValues,
        dtype: BindingColumnType,
        labels: Vec<(RawKey, String)>,
    ) -> Self {
        Self::projected_keys(values, dtype, BTreeMap::new(), Some(labels))
    }

    /// Keep the host's numeric projections separate from the original identities.
    #[doc(hidden)]
    pub fn projected_keys(
        values: RawKeyValues,
        dtype: BindingColumnType,
        numbers: BTreeMap<usize, f64>,
        labels: Option<Vec<(RawKey, String)>>,
    ) -> Self {
        Self(Rc::new(Object::Column(Column::Keys {
            values,
            dtype,
            numeric_projections: std::sync::Arc::new(numbers),
            display_labels: labels.map(|v| std::sync::Arc::new(v.into_iter().collect())),
        })))
    }

    pub(super) fn text(values: CategoryValues, numeric: bool, dtype: Option<TextType>) -> Self {
        Self(Rc::new(Object::Column(Column::Text {
            values,
            numeric,
            dtype,
        })))
    }
}

impl BindingInput for &RawKeyValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys((*self).clone(), false))
    }
}

impl BindingInput for RawKeyValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys(self.clone(), false))
    }
}

impl BindingInput for &crate::data::IntegerValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::integer(self)
    }
}

impl BindingInput for crate::data::IntegerValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::integer(self)
    }
}

impl BindingObject<'_> {
    #[doc(hidden)]
    pub fn integer(column: &crate::data::IntegerValues) -> Result<Self> {
        let values = RawKeyValues::nullable(
            column.name(),
            column
                .iter()
                .map(|value| value.cloned().map(RawKey::Integer)),
        )?;
        Ok(BindingObject::typed_keys(
            values,
            BindingColumnType::Numeric,
        ))
    }
}

fn date_keys(values: &crate::data::DateValues) -> Result<RawKeyValues> {
    RawKeyValues::nullable(
        values.name(),
        values.iter().map(|value| value.map(RawKey::Date)),
    )
}

fn time_keys(values: &crate::data::TimeValues) -> Result<RawKeyValues> {
    RawKeyValues::nullable(
        values.name(),
        values
            .iter()
            .map(|value| value.cloned().map(RawKey::Instant)),
    )
}

fn duration_keys(values: &crate::data::DurationValues) -> Result<RawKeyValues> {
    RawKeyValues::nullable(
        values.name(),
        values.iter().map(|value| value.map(RawKey::Duration)),
    )
}

impl BindingInput for &crate::data::DateValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys(date_keys(self)?, false))
    }
}

impl BindingInput for crate::data::DateValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys(date_keys(self)?, false))
    }
}

impl BindingInput for &crate::data::TimeValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingInput::binding_object(*self)
    }
}

impl BindingInput for crate::data::TimeValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::instants(self.clone())
    }
}

impl BindingInput for &crate::data::DurationValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys(duration_keys(self)?, false))
    }
}

impl BindingInput for crate::data::DurationValues {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::keys(duration_keys(self)?, false))
    }
}

fn status_object<'a>(values: &[crate::data::EstimateStatus]) -> Result<BindingObject<'a>> {
    let values = crate::data::source::collect_source(values.iter().copied().map(Ok))?;
    BindingObject::estimate_status(crate::data::EstimateStatusBinding::new(values))
}
impl BindingInput for &crate::data::EstimateStatusBinding {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::estimate_status((*self).clone())
    }
}
impl BindingInput for &[crate::data::EstimateStatus] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        status_object(self)
    }
}
impl BindingInput for &Vec<crate::data::EstimateStatus> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        status_object(self)
    }
}
impl<const N: usize> BindingInput for &[crate::data::EstimateStatus; N] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        status_object(self.as_slice())
    }
}

// Fixed native objects have no column axis. An ordered input selects a
// complete member lazily, just as a named member of Bindings does.
fn indexed_objects<T: BindingInput>(values: &[T]) -> BindingObject<'_> {
    BindingObject::indexed(
        values
            .iter()
            .map(|value| BindingObject::deferred(move || value.binding_object()))
            .collect(),
    )
}

macro_rules! fixed_inputs {
    ($native:ty, $method:ident $(, $arg:expr)*) => {
        impl BindingInput for $native {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(BindingObject::$method(self.clone() $(, $arg)*))
            }
        }

        impl BindingInput for &$native {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                (*self).binding_object()
            }
        }

        impl BindingInput for &[$native] {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(indexed_objects(self))
            }
        }

        impl<const N: usize> BindingInput for &[$native; N] {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(indexed_objects(self.as_slice()))
            }
        }

        impl BindingInput for Vec<$native> {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(indexed_objects(self))
            }
        }

        impl BindingInput for &Vec<$native> {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(indexed_objects(self))
            }
        }
    };
}

fixed_inputs!(crate::FormulaBox, formula_box);
fixed_inputs!(
    crate::plots::RaincloudGeometry,
    raincloud_geometry,
    crate::formatting::Labels::default()
);
fixed_inputs!(crate::elements::Path2D, path2d);

impl BindingObject<'_> {
    /// Supply all three domains of one native raincloud geometry together.
    pub fn raincloud_geometry(
        value: crate::plots::RaincloudGeometry,
        labels: crate::formatting::Labels,
    ) -> Self {
        Self(Rc::new(Object::RaincloudGeometry(value, labels)))
    }

    pub(super) fn raincloud_value(
        &self,
        projection: &mut KeyProjection,
    ) -> Result<crate::plots::RaincloudGeometry> {
        match self.object()? {
            Object::RaincloudGeometry(value, labels) => {
                projection.labels =
                    std::mem::take(&mut projection.labels).with_captured_aliases_from(labels);
                Ok(value.clone())
            }
            _ => Err(invalid("expected a complete native RaincloudGeometry")),
        }
    }

    /// Supply one native path, including its contours, fill rule and reference area.
    pub fn path2d(value: crate::elements::Path2D) -> Self {
        Self(Rc::new(Object::Path2D(value)))
    }

    pub(super) fn path_value(&self) -> Result<crate::elements::Path2D> {
        match self.object()? {
            Object::Path2D(value) => Ok(value.clone()),
            _ => Err(invalid("expected a fixed native Path2D")),
        }
    }

    /// Supply an already measured, sealed inline graphic.
    pub fn formula_box(value: crate::FormulaBox) -> Self {
        Self(Rc::new(Object::FormulaBox(value)))
    }

    pub(super) fn formula_value(&self) -> Result<crate::FormulaBox> {
        match self.object()? {
            Object::FormulaBox(value) => Ok(value.clone()),
            _ => Err(invalid("expected a FormulaBox with its own pen metrics")),
        }
    }
}

macro_rules! content_inputs {
    ($($ty:ty),+) => {$(
        impl BindingInput for &$ty {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(BindingObject::content((*self).try_into()?))
            }
        }
        impl BindingInput for $ty {
            fn binding_object(&self) -> Result<BindingObject<'_>> {
                Ok(BindingObject::content(self.try_into()?))
            }
        }
    )+};
}
content_inputs!(
    crate::composition::ImageAsset,
    crate::composition::Composite,
    crate::Output,
    crate::Canvas,
    crate::Faceted,
    crate::layout::TextPanel,
    crate::elements::DrawnElement,
    crate::Element,
    crate::Layer,
    crate::elements::ElementSnapshot,
    crate::Text,
    crate::guides::Legend,
    crate::guides::LegendGroup,
    crate::guides::LegendEntry,
    crate::guides::LegendSymbol
);

impl<K: crate::kind::Marker> BindingInput for &crate::Plot<K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content((*self).into()))
    }
}
impl<K: crate::kind::Marker> BindingInput for crate::Plot<K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content(self.into()))
    }
}

fn pixel_buffer_object<'a>(buf: &crate::output::PixelBuffer) -> Result<BindingObject<'a>> {
    let width = usize::try_from(buf.width())
        .map_err(|_| invalid("pixel buffer width exceeds native range"))?;
    let height = usize::try_from(buf.height())
        .map_err(|_| invalid("pixel buffer height exceeds native range"))?;
    let straight = buf.straight_rgba()?.into_owned();
    BindingObject::rgba8(width, height, straight)
}

impl BindingInput for &crate::output::PixelBuffer {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        pixel_buffer_object(self)
    }
}
impl BindingInput for crate::output::PixelBuffer {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        pixel_buffer_object(self)
    }
}

fn rgba8_rows<'a>(rows: &[Vec<[u8; 4]>]) -> Result<BindingObject<'a>> {
    let height = rows.len();
    let width = rows.first().map_or(0, Vec::len);
    if height == 0 || width == 0 {
        return Err(invalid(format!(
            "rgba8 pixel grid dimensions must be positive; got {width}x{height}"
        )));
    }
    if let Some((row_idx, row)) = rows.iter().enumerate().find(|(_, row)| row.len() != width) {
        return Err(invalid(format!(
            "rgba8 pixel grid row {row_idx} expected width {width}; got {}",
            row.len()
        )));
    }
    let byte_len = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid("rgba8 pixel grid size overflow"))?;
    let mut bytes = Vec::new();
    crate::data::source::reserve_source(&mut bytes, byte_len)?;
    for row in rows {
        crate::operation::checkpoint()?;
        for px in row {
            bytes.extend_from_slice(px);
        }
    }
    BindingObject::rgba8(width, height, bytes)
}

impl BindingInput for &[Vec<[u8; 4]>] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        rgba8_rows(self)
    }
}
impl BindingInput for &Vec<Vec<[u8; 4]>> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        rgba8_rows(self)
    }
}
impl BindingInput for Vec<Vec<[u8; 4]>> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        rgba8_rows(self)
    }
}

fn native_variables<'a>(values: &[NumericValues]) -> Result<BindingObject<'a>> {
    let rows = values
        .first()
        .ok_or_else(|| invalid("at least one numeric variable is required"))?
        .len();
    let mut fields = Vec::new();
    for value in values {
        if value.len() != rows {
            return Err(invalid(
                "native variable collection must align on its row axis",
            ));
        }
        let key = value
            .field_key()
            .cloned()
            .unwrap_or_else(|| RawKey::from(value.name()));
        fields.push(BindingField::new(
            Some(key),
            value.name(),
            true,
            BindingObject::numeric(value.clone()),
        ));
    }
    Ok(BindingObject::table(rows, fields))
}
impl BindingInput for &[NumericValues] {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        native_variables(self)
    }
}
impl BindingInput for &Vec<NumericValues> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        native_variables(self)
    }
}
impl BindingInput for Vec<NumericValues> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        native_variables(self)
    }
}

pub(super) fn integer_matrix_columns(
    array: &crate::data::NdArray<crate::data::ExactInteger, 2>,
) -> Result<Vec<crate::data::IntegerValues>> {
    use crate::data::source::collect_source;
    let [rows, cols] = array.shape();
    collect_source((0..cols).map(|c| {
        crate::data::IntegerValues::nullable(
            format!("Column {}", c + 1),
            (0..rows).map(|r| array.get([r, c]).flatten().cloned()),
        )
    }))
}
impl BindingInput for crate::data::NdArray<crate::data::ExactInteger, 2> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::integer_matrix(self)
    }
}
impl BindingInput for &crate::data::NdArray<crate::data::ExactInteger, 2> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::integer_matrix(self)
    }
}
impl BindingObject<'_> {
    /// Retain exact integer columns and nulls of a supplied matrix.
    #[doc(hidden)]
    pub fn integer_matrix(
        array: &crate::data::NdArray<crate::data::ExactInteger, 2>,
    ) -> Result<Self> {
        let fields = crate::data::source::collect_source(
            integer_matrix_columns(array)?.into_iter().map(|column| {
                Ok(BindingField::new(
                    None,
                    column.name().to_owned(),
                    true,
                    BindingObject::integer(&column)?,
                ))
            }),
        )?;
        Ok(Self::table(array.shape()[0], fields))
    }
}
pub(super) fn matrix_columns(array: &crate::data::NdArray<f64, 2>) -> Result<Vec<NumericValues>> {
    use crate::data::source::collect_source;
    let [rows, cols] = array.shape();
    collect_source((0..cols).map(|c| {
        let values = collect_source((0..rows).map(|r| Ok(array.get([r, c]).flatten().copied())))?;
        Ok(NumericValues::nullable(format!("Column {}", c + 1), values))
    }))
}

impl BindingInput for &crate::data::NdArray<f64, 2> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::numeric_matrix(self)
    }
}

impl BindingInput for crate::data::NdArray<f64, 2> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        BindingObject::numeric_matrix(self)
    }
}

impl<'a> BindingObject<'a> {
    /// Read an owned matrix snapshot in logical row order, preserving each null.
    #[doc(hidden)]
    pub fn numeric_matrix(array: &crate::data::NdArray<f64, 2>) -> Result<Self> {
        let fields = crate::data::source::collect_source(matrix_columns(array)?.into_iter().map(
            |column| {
                Ok(BindingField::new(
                    None,
                    column.name().to_owned(),
                    true,
                    BindingObject::numeric(column),
                ))
            },
        ))?;
        Ok(BindingObject::table(array.shape()[0], fields))
    }

    /// Retain a native estimate status declaration as a binding input.
    #[doc(hidden)]
    pub fn estimate_status(values: crate::data::EstimateStatusBinding) -> Result<Self> {
        let values = crate::data::source::source_arc(values)?;
        Ok(Self(Rc::new(Object::Column(Column::EstimateStatus(
            values,
        )))))
    }

    pub(super) fn panel_column(column: &crate::data::PanelColumn) -> Self {
        use crate::data::PanelColumn;
        match column {
            PanelColumn::Date(v) => Self(Rc::new(Object::Column(Column::Date(v.clone())))),
            PanelColumn::Instant(v) => Self(Rc::new(Object::Column(Column::Instant(v.clone())))),
            PanelColumn::Duration(v) => Self(Rc::new(Object::Column(Column::Duration(v.clone())))),
            PanelColumn::Numeric(v) => Self::numeric(v.clone()),
            PanelColumn::Category(v) => Self::category(v.clone()),
            PanelColumn::TextValues(v) => Self::text_values(v.clone()),
            PanelColumn::EstimateStatus(v) => {
                Self(Rc::new(Object::Column(Column::EstimateStatus(v.clone()))))
            }
            PanelColumn::Measures(v, _) => Self::category(
                crate::CategoryValues::new("measure", v.iter().map(|m| m.as_str()))
                    .expect("canonical waterfall measure strings"),
            ),
            PanelColumn::Boolean(v) => Self::boolean(v.clone()),
            PanelColumn::Id(v) => Self(Rc::new(Object::Column(Column::Integer(v.clone())))),
        }
    }

    /// Register a source whose values are read only if actually used.
    pub fn deferred(load: impl Fn() -> Result<Self> + 'a) -> Self {
        Self(Rc::new(Object::Deferred {
            load: Box::new(load),
            ready: OnceCell::new(),
        }))
    }

    /// Register a rectangular source with a real ordered logical column axis.
    pub fn table(rows: usize, fields: Vec<BindingField<'a>>) -> Self {
        Self(Rc::new(Object::Table { rows, fields }))
    }

    /// Register independently shaped named values without a logical column axis.
    pub fn members(fields: Vec<(RawKey, BindingObject<'a>)>) -> Self {
        Self(Rc::new(Object::Members(fields)))
    }

    /// Ordered independent inputs, without a shared row axis or invented keys.
    pub fn indexed(values: Vec<Self>) -> Self {
        Self(Rc::new(Object::Indexed(values)))
    }

    /// An untyped host sequence can denote a vector of complete keys or a
    /// rectangle. Only the actually declared role adopts either interpretation.
    pub fn sequence(rows: usize, vector: Self, rectangle: Self) -> Self {
        Self(Rc::new(Object::Sequence {
            rows,
            vector,
            rectangle,
            rgba8: None,
        }))
    }

    /// Variant of [`Self::sequence`] carrying a deferred rank-three `RGBA8` view.
    #[doc(hidden)]
    pub fn sequence_with_rgba8(rows: usize, vector: Self, rectangle: Self, rgba8: Self) -> Self {
        Self(Rc::new(Object::Sequence {
            rows,
            vector,
            rectangle,
            rgba8: Some(rgba8),
        }))
    }

    pub(super) fn adopt(&self, rectangle: bool) -> Result<Self> {
        if let Object::Measured { .. } = self.loaded_object()? {
            if rectangle {
                return Err(invalid("column_units requires a vector field"));
            }
            return Ok(self.clone());
        }
        match self.object()? {
            Object::Sequence {
                vector,
                rectangle: table,
                ..
            } => Ok(if rectangle {
                table.clone()
            } else {
                vector.clone()
            }),
            _ => Ok(self.clone()),
        }
    }

    fn object(&self) -> Result<&Object<'a>> {
        match self.loaded_object()? {
            Object::Measured { input, .. } => input.object(),
            value => Ok(value),
        }
    }

    fn loaded_object(&self) -> Result<&Object<'a>> {
        if let Object::Deferred { load, ready } = self.0.as_ref() {
            if ready.get().is_none() {
                crate::operation::checkpoint()?;
                let value = load()?;
                let _ = ready.set(value);
            }
            return ready.get().expect("loaded binding").loaded_object();
        }
        Ok(self.0.as_ref())
    }

    /// Adopt an actual native or fixed content snapshot.
    #[doc(hidden)]
    pub fn content(value: crate::composition::CompositionSource) -> Self {
        Self(Rc::new(Object::Content(value)))
    }

    pub(super) fn content_value(&self) -> Result<crate::composition::CompositionSource> {
        match self.object()? {
            Object::Content(value) => Ok(value.clone()),
            _ => Err(invalid("expected a native or fixed content snapshot")),
        }
    }

    /// Adopt an immutable sRGB [`crate::output::PixelBuffer`] as straight `RGBA8` bytes.
    #[doc(hidden)]
    pub fn pixel_buffer(buf: &crate::output::PixelBuffer) -> Result<Self> {
        pixel_buffer_object(buf)
    }

    /// Adopt a row-major straight-alpha `RGBA8` pixel array (`[height, width, 4]`).
    #[doc(hidden)]
    pub fn rgba8(
        width: usize,
        height: usize,
        pixels: impl Into<std::sync::Arc<[u8]>>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(invalid(format!(
                "rgba8 pixel grid dimensions must be positive; got {width}x{height}"
            )));
        }
        let expected = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| invalid("rgba8 pixel grid size overflow"))?;
        let pixels = pixels.into();
        if pixels.len() != expected {
            return Err(invalid(format!(
                "rgba8 pixel grid expected {expected} ({height}x{width}x4) bytes; got {}",
                pixels.len()
            )));
        }
        Ok(Self(Rc::new(Object::Rgba8 {
            width,
            height,
            pixels,
        })))
    }

    pub(super) fn rgba8_value(&self) -> Result<(usize, usize, &std::sync::Arc<[u8]>)> {
        match self.object()? {
            Object::Rgba8 {
                width,
                height,
                pixels,
            } => Ok((*width, *height, pixels)),
            Object::Sequence {
                rgba8: Some(rgba8), ..
            } => rgba8.rgba8_value(),
            _ => Err(invalid(
                "expected an RGBA8 pixel array ([height, width, 4] u8)",
            )),
        }
    }

    /// Whether this actual vector has a primitive numeric dtype.
    pub fn numeric_dtype(&self) -> Result<bool> {
        self.column().map(Column::is_numeric)
    }

    pub(super) fn shape(&self) -> Result<Vec<usize>> {
        match self.object()? {
            Object::TableColumn { len, .. } => Ok(vec![*len]),
            Object::Column(column) => Ok(vec![column.len()]),
            Object::Rgba8 { width, height, .. } => Ok(vec![*height, *width, 4]),
            Object::Table { rows, fields } => Ok(vec![*rows, fields.len()]),
            Object::Members(_)
            | Object::Content(_)
            | Object::FormulaBox(_)
            | Object::RaincloudGeometry(..)
            | Object::Path2D(_) => Ok(Vec::new()),
            Object::Indexed(values) => Ok(vec![values.len()]),
            Object::Sequence { rows, .. } => Ok(vec![*rows]),
            Object::Deferred { .. } | Object::Measured { .. } => unreachable!("resolved input"),
        }
    }

    pub(super) fn column(&self) -> Result<&Column> {
        match self.object()? {
            Object::Column(column) => Ok(column),
            Object::Sequence { vector, .. }
            | Object::TableColumn {
                vector: Some(vector),
                ..
            } => vector.column(),
            _ => Err(invalid(
                "expected a rank-one value, not a table or named object",
            )),
        }
    }

    pub(super) fn table_fields(&self) -> Result<(usize, &[BindingField<'a>])> {
        match self.object()? {
            Object::Table { rows, fields } => Ok((*rows, fields)),
            Object::Sequence { rectangle, .. } => rectangle.table_fields(),
            _ => Err(invalid("expected an object with a logical column axis")),
        }
    }

    pub(super) fn select(&self, selector: &BindingSelector) -> Result<Selection<'a>> {
        if selector_pending(selector) {
            return Err(invalid("original key is still required"));
        }
        if *selector == BindingSelector::Whole {
            return Ok(Selection {
                value: self.clone(),
                source_shape: self.shape()?,
                keys: None,
                names: None,
                positions: None,
            });
        }
        match self.object()? {
            Object::Table { rows, fields } => select_table(*rows, fields, selector),
            Object::Indexed(values) => {
                let BindingSelector::Index(index) = selector else {
                    return Err(invalid("ordered inputs require one index"));
                };
                let slot = position(*index, values.len())?;
                Ok(Selection {
                    value: values[slot].clone(),
                    source_shape: vec![values.len()],
                    keys: None,
                    names: None,
                    positions: Some(vec![slot]),
                })
            }
            Object::Members(members) => select_members(members, selector),
            Object::Sequence { rectangle, .. } => rectangle.select(selector),
            _ => Err(invalid(
                "selection requires a logical column axis or named members",
            )),
        }
    }

    pub(super) fn map_keys(&self, mapping: &[(RawKey, BindingSelector)]) -> Result<Self> {
        if mapping.is_empty() {
            return Ok(self.clone());
        }
        match self.object()? {
            Object::Table { rows, fields } => {
                let mut mapped = fields.clone();
                let mut positions = HashSet::new();
                for (key, selector) in mapping {
                    let indices = table_indices(fields, selector)?;
                    let [index] = indices.as_slice() else {
                        return Err(invalid("key_map must select one actual field"));
                    };
                    if !positions.insert(*index) {
                        return Err(invalid("key_map references the same actual field twice"));
                    }
                    mapped[*index].key = Some(key.clone());
                    mapped[*index].name = key_name(key);
                }
                for (key, _) in mapping {
                    unique_key(mapped.iter().map(|field| field.key.as_ref()), key)?;
                }
                Ok(Self::table(*rows, mapped))
            }
            Object::Members(fields) => {
                let mut mapped = fields.clone();
                let mut positions = HashSet::new();
                for (key, selector) in mapping {
                    let BindingSelector::Key(source) = selector else {
                        return Err(invalid("named object key_map requires one actual key"));
                    };
                    let index = unique_key(fields.iter().map(|(key, _)| Some(key)), source)?;
                    if !positions.insert(index) {
                        return Err(invalid("key_map references the same actual member twice"));
                    }
                    mapped[index].0 = key.clone();
                }
                for (key, _) in mapping {
                    unique_key(mapped.iter().map(|(key, _)| Some(key)), key)?;
                }
                Ok(Self::members(mapped))
            }
            _ => Err(invalid("key_map requires actual source fields")),
        }
    }
}

pub(super) struct Selection<'a> {
    pub(super) value: BindingObject<'a>,
    source_shape: Vec<usize>,
    keys: Option<Vec<RawKey>>,
    names: Option<Vec<String>>,
    positions: Option<Vec<usize>>,
}

impl Selection<'_> {
    // Resolve each step on the previous subset, but keep the positions of
    // the original logical table for capture and scientific member addresses.
    pub(super) fn select_columns(self, selector: &BindingSelector) -> Result<Self> {
        let mut next = self.value.select(selector)?;
        if let Some(original) = self.positions {
            let indices = next
                .positions
                .as_mut()
                .ok_or_else(|| invalid("expected ordered table columns"))?;
            for index in indices {
                *index = *original
                    .get(*index)
                    .ok_or_else(|| invalid("invalid column projection"))?;
            }
            next.source_shape = self.source_shape;
        }
        Ok(next)
    }

    pub(super) fn adopt(&mut self, rectangle: bool) -> Result<()> {
        self.value = self.value.adopt(rectangle)?;
        if self.positions.is_none() {
            self.source_shape = self.value.shape()?;
        }
        Ok(())
    }

    pub(super) fn info(
        &self,
        source: &DataSourceRef,
        name: &str,
        selector: &BindingSelector,
    ) -> Result<DataSourceInfo> {
        let shape = self.value.shape()?;
        let mut info = DataSourceInfo::selected_optional(
            source.clone(),
            selector.clone(),
            self.keys.clone(),
            self.positions.clone(),
            self.source_shape.clone(),
            shape,
        )
        .named(name.to_owned());
        if let Some(names) = &self.names {
            if self.keys.is_some() {
                info = info.with_selected_names(names.clone())?;
            }
        }
        Ok(info)
    }

    pub(super) fn field(&self) -> Option<(RawKey, String)> {
        let keys = self.keys.as_ref()?;
        let names = self.names.as_ref()?;
        match (keys.as_slice(), names.as_slice()) {
            ([key], [name]) => Some((key.clone(), name.clone())),
            _ => None,
        }
    }

    pub(super) fn name(&self) -> Option<&str> {
        match self.names.as_deref() {
            Some([name]) => Some(name),
            _ => None,
        }
    }
}

fn matching_key(actual: &RawKey, query: &RawKey) -> bool {
    if actual == query {
        return true;
    }
    match (actual, query) {
        (RawKey::Instant(actual), RawKey::Instant(query)) => {
            actual.unix_ns() == query.unix_ns()
                && actual.zone() == query.zone()
                && query
                    .offset_seconds()
                    .is_none_or(|offset| actual.offset_seconds() == Some(offset))
                && query.fold().is_none_or(|fold| actual.fold() == Some(fold))
        }
        (RawKey::Tuple(actual), RawKey::Tuple(query)) => {
            actual.len() == query.len()
                && actual
                    .iter()
                    .zip(query)
                    .all(|(actual, query)| matching_key(actual, query))
        }
        _ => false,
    }
}

fn unique_key<'a>(fields: impl Iterator<Item = Option<&'a RawKey>>, key: &RawKey) -> Result<usize> {
    let mut indices = fields.enumerate().filter_map(|(index, candidate)| {
        candidate
            .is_some_and(|candidate| matching_key(candidate, key))
            .then_some(index)
    });
    let Some(index) = indices.next() else {
        return Err(crate::Error::Data(crate::errors::Diagnostic::new(
            crate::errors::DiagnosticKind::UnknownKey {
                key: Some(key.clone()),
            },
            format!("no exact source key {key:?}"),
        )));
    };
    if indices.next().is_some() {
        return Err(invalid(format!("source key {key:?} is ambiguous")));
    }
    Ok(index)
}

pub(super) fn position(value: isize, width: usize) -> Result<usize> {
    let index = if value < 0 {
        width.checked_sub(value.unsigned_abs())
    } else {
        usize::try_from(value).ok()
    };
    index
        .filter(|&index| index < width)
        .ok_or_else(|| invalid(format!("column index {value} is outside width {width}")))
}

impl crate::data::BindingSlice {
    /// Resolve the authored slice against the current logical column axis.
    #[doc(hidden)]
    pub fn positions(&self, width: usize) -> Result<Vec<usize>> {
        let width = isize::try_from(width)
            .map_err(|_| invalid("column axis exceeds signed index range"))?;
        let negative = self.step().is_negative();
        // The exclusive boundary moves from just past the last column to
        // just before the first when traversing in reverse.
        let bounds = if negative { -1..=width - 1 } else { 0..=width };
        let endpoint = |value: Option<isize>, default| -> Result<isize> {
            let Some(value) = value else {
                return Ok(default);
            };
            let resolved = if value < 0 {
                width.checked_add(value)
            } else {
                Some(value)
            };
            resolved
                .filter(|value| bounds.contains(value))
                .ok_or_else(|| invalid("slice endpoint is outside the logical column axis"))
        };
        let start = endpoint(self.start(), if negative { width - 1 } else { 0 })?;
        let stop = endpoint(self.stop(), if negative { -1 } else { width })?;
        let stride = self
            .step()
            .to_i128()
            .and_then(|step| isize::try_from(step).ok());
        let mut index = start;
        let mut positions = Vec::new();
        while if negative { index > stop } else { index < stop } {
            crate::operation::check()?;
            positions.push(usize::try_from(index).map_err(|_| invalid("invalid slice index"))?);
            let Some(next) = stride.and_then(|step| index.checked_add(step)) else {
                break;
            };
            index = next;
        }
        Ok(positions)
    }
}

fn table_indices(fields: &[BindingField<'_>], selector: &BindingSelector) -> Result<Vec<usize>> {
    let key = |key: &RawKey| unique_key(fields.iter().map(|field| field.key.as_ref()), key);
    let indices = match selector {
        BindingSelector::Key(value) => vec![key(value)?],
        BindingSelector::Keys(values) => values.iter().map(key).collect::<Result<_>>()?,
        BindingSelector::Index(index) => vec![position(*index, fields.len())?],
        BindingSelector::Indices(indices) => indices
            .iter()
            .map(|&index| position(index, fields.len()))
            .collect::<Result<_>>()?,
        BindingSelector::Slice(slice) => slice.positions(fields.len())?,
        BindingSelector::Whole | BindingSelector::All => (0..fields.len()).collect(),
        BindingSelector::NumericOnly => fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| field.numeric.then_some(index))
            .collect(),
    };
    check_indices(indices)
}

fn check_indices(indices: Vec<usize>) -> Result<Vec<usize>> {
    let mut seen = HashSet::new();
    if indices.is_empty() {
        return Err(invalid("selection must not be empty"));
    }
    if indices.iter().any(|index| !seen.insert(*index)) {
        return Err(invalid("duplicate selected source field"));
    }
    Ok(indices)
}

fn select_table<'a>(
    rows: usize,
    fields: &[BindingField<'a>],
    selector: &BindingSelector,
) -> Result<Selection<'a>> {
    let indices = table_indices(fields, selector)?;
    let selected: Vec<_> = indices.iter().map(|&index| fields[index].clone()).collect();
    let keys = selected.iter().map(|field| field.key.clone()).collect();
    let names = Some(selected.iter().map(|field| field.name.clone()).collect());
    let value = if matches!(
        selector,
        BindingSelector::Key(_) | BindingSelector::Index(_)
    ) {
        let value = selected[0].value.clone();
        if value.shape()? != [rows] {
            return Err(invalid(
                "selected field is not aligned with its table's row axis",
            ));
        }
        value
    } else {
        BindingObject::table(rows, selected)
    };
    Ok(Selection {
        value,
        source_shape: vec![rows, fields.len()],
        keys,
        names,
        positions: Some(indices),
    })
}

fn select_members<'a>(
    members: &[(RawKey, BindingObject<'a>)],
    selector: &BindingSelector,
) -> Result<Selection<'a>> {
    let key = |key: &RawKey| unique_key(members.iter().map(|(key, _)| Some(key)), key);
    let (indices, single) = match selector {
        BindingSelector::Key(value) => (vec![key(value)?], true),
        BindingSelector::Keys(values) => {
            (values.iter().map(key).collect::<Result<Vec<_>>>()?, false)
        }
        _ => {
            return Err(invalid(
                "named members have no logical column positions or discovery rule",
            ))
        }
    };
    let indices = check_indices(indices)?;
    let selected: Vec<_> = indices
        .iter()
        .map(|&index| members[index].clone())
        .collect();
    let keys = Some(selected.iter().map(|(key, _)| key.clone()).collect());
    let names = Some(selected.iter().map(|(key, _)| key_name(key)).collect());
    let value = if single {
        selected[0].1.clone()
    } else {
        let mut rows = None;
        let mut fields = Vec::new();
        for (key, value) in selected {
            let column = value.column()?;
            if rows
                .replace(column.len())
                .is_some_and(|length| length != column.len())
            {
                return Err(invalid("selected member vectors have different lengths"));
            }
            fields.push(BindingField::new(
                Some(key.clone()),
                key_name(&key),
                column.is_numeric(),
                value,
            ));
        }
        BindingObject::table(rows.unwrap_or(0), fields)
    };
    Ok(Selection {
        source_shape: value.shape()?,
        value,
        keys,
        names,
        positions: None,
    })
}

pub(super) fn key_name(key: &RawKey) -> String {
    match key {
        RawKey::String(value) => value.clone(),
        RawKey::Integer(value) => value.to_bigint().to_string(),
        RawKey::Float(value) => value.to_string(),
        RawKey::Boolean(value) => value.to_string(),
        RawKey::Tuple(values) => format!(
            "({})",
            values.iter().map(key_name).collect::<Vec<_>>().join(", ")
        ),
        RawKey::Date(value) => value.to_string(),
        RawKey::Duration(value) => format!("{} ns", value.nanoseconds()),
        RawKey::Instant(value) => format!("{} ns", value.unix_ns()),
        RawKey::LocalTimestamp(value) => format!(
            "{} {:02}:{:02}:{:02}.{:09}",
            value.date(),
            value.hour(),
            value.minute(),
            value.second(),
            value.nanos()
        ),
        RawKey::Interval(value) => format!(
            "{}{}, {}{}",
            if matches!(
                value.closed(),
                crate::data::IntervalClosed::Left | crate::data::IntervalClosed::Both
            ) {
                "["
            } else {
                "("
            },
            key_name(value.left()),
            key_name(value.right()),
            if matches!(
                value.closed(),
                crate::data::IntervalClosed::Right | crate::data::IntervalClosed::Both
            ) {
                "]"
            } else {
                ")"
            }
        ),
        RawKey::Unavailable(value) => value.reason().to_owned(),
    }
}

// A gathered grid position keeps its raw key, not the parent renderer's
// private token. Its display follows the current selection, even after a
// column moves or an earlier row is absent from the panel.
fn category_display(source: &DataSourceInfo, key: &RawKey, level: &str) -> Result<String> {
    let (Some(axis), RawKey::Integer(index)) = (source.grid_axis(), key) else {
        return Ok(level.to_owned());
    };
    let i = index
        .to_usize()
        .filter(|i| {
            source
                .selected_shape()
                .get(axis)
                .is_some_and(|extent| i < extent)
        })
        .ok_or_else(|| invalid("invalid grid position"))?;
    if axis == 0 {
        return Ok(format!("Row {}", i + 1));
    }
    if let Some((_, name)) = source.field(i) {
        return Ok(name);
    }
    let column = source.selected_indices().map_or(i, |cols| cols[i]);
    Ok(format!("Column {}", column + 1))
}

/// Renderer identities are operation-local; neither a token nor a
/// data-derived alias is persisted in the recipe declaration.
#[derive(Default)]
pub(super) struct KeyProjection {
    tokens: std::collections::HashMap<(RawKey, String), String>,
    reserved: HashSet<String>,
    pub(super) labels: crate::formatting::Labels,
}

impl KeyProjection {
    const PREFIX: &'static str = "__lichtung_recipe_key_";

    pub(super) fn take_labels(&mut self) -> crate::formatting::Labels {
        self.tokens.clear();
        std::mem::take(&mut self.labels)
    }

    pub(super) fn reserve(&mut self, value: &str) {
        if value.starts_with(Self::PREFIX) {
            self.reserved.insert(value.to_owned());
        }
    }

    pub(super) fn reserve_column(&mut self, column: &Column) {
        self.reserve(column.name());
        match column {
            Column::Category(values) | Column::Text { values, .. } => {
                for level in values.levels() {
                    self.reserve(level);
                }
            }
            Column::Keys { values, .. } => {
                for key in values.levels() {
                    if let RawKey::String(value) = key {
                        self.reserve(value);
                    }
                }
            }
            _ => {}
        }
    }

    fn fresh_token(&self) -> Result<String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_TOKEN: AtomicU64 = AtomicU64::new(0);
        loop {
            let index = NEXT_TOKEN
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    value.checked_add(1)
                })
                .map_err(|_| invalid("renderer key identity space exhausted"))?;
            let token = format!("{}{index}", Self::PREFIX);
            if !self.reserved.contains(&token) {
                return Ok(token);
            }
        }
    }

    pub(super) fn position_token(
        &mut self,
        axis: usize,
        index: usize,
        display: &str,
    ) -> Result<String> {
        let token = self.fresh_token()?;
        self.labels =
            std::mem::take(&mut self.labels).capture_grid_label(&token, axis, index, display);
        Ok(token)
    }

    pub(super) fn display(&self, token: &str) -> String {
        self.labels
            .captured_display(token)
            .unwrap_or(token)
            .to_owned()
    }

    pub(super) fn token(&mut self, key: &RawKey, display: &str) -> Result<String> {
        let identity = (key.clone(), display.to_owned());
        if let Some(token) = self.tokens.get(&identity) {
            return Ok(token.clone());
        }
        let token = self.fresh_token()?;
        self.tokens.insert(identity, token.clone());
        self.labels = std::mem::take(&mut self.labels).capture_alias(
            token.clone(),
            Some(key.clone()),
            display,
        );
        Ok(token)
    }

    pub(super) fn categories(
        &mut self,
        values: &RawKeyValues,
        name: &str,
    ) -> Result<CategoryValues> {
        self.categories_with_labels(values, name, None)
    }

    fn categories_with_labels(
        &mut self,
        values: &RawKeyValues,
        name: &str,
        labels: Option<&std::collections::HashMap<RawKey, String>>,
    ) -> Result<CategoryValues> {
        let mut levels = std::collections::HashMap::new();
        for key in values.levels() {
            crate::operation::check()?;
            let display = labels
                .and_then(|labels| labels.get(key))
                .cloned()
                .unwrap_or_else(|| key_name(key));
            let token = if matches!(key,RawKey::String(raw) if raw==&display) {
                display
            } else {
                self.token(key, &display)?
            };
            levels.insert(key, token);
        }
        let projected = crate::data::source::collect_source(
            values
                .iter()
                .map(|key| Ok(key.map(|key| levels[key].clone()))),
        )?;
        CategoryValues::nullable(name, projected)?
            .with_key_values(crate::data::KeyValues::Raw(values.clone().with_name(name)))
    }
}

impl Column {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Integer(values) => values.len(),
            Self::Date(values) => values.len(),
            Self::Instant(values) => values.len(),
            Self::Duration(values) => values.len(),
            Self::Numeric(values) => values.len(),
            Self::TextValues(values) => values.len(),
            Self::EstimateStatus(v) => v.statuses().len(),
            Self::Category(values) | Self::Text { values, .. } => values.len(),
            Self::Boolean(values) => values.len(),
            Self::Rows(values) => values.len(),
            Self::SignificanceTargets(values) => values.len(),
            Self::SignificanceMarks(values) => values.len(),
            Self::FacetCells(values) => values.len(),
            Self::Keys { values, .. } => values.len(),
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Date(values) => values.name(),
            Self::Instant(values) => values.name(),
            Self::Duration(values) => values.name(),
            Self::Numeric(values) => values.name(),
            Self::TextValues(values) => values.name(),
            Self::EstimateStatus(v) => v.field().1,
            Self::Category(values) | Self::Text { values, .. } => values.original_name(),
            Self::Boolean(values) => values.name(),
            Self::Rows(_) => "row_id",
            Self::Integer(values) => values.name(),
            Self::SignificanceTargets(_) => "targets",
            Self::SignificanceMarks(_) => "marks",
            Self::FacetCells(_) => "facets",
            Self::Keys { values, .. } => values.name(),
        }
    }

    pub(super) fn is_numeric(&self) -> bool {
        match self {
            Self::Numeric(_) | Self::Rows(_) => true,
            Self::Keys { dtype, .. } => matches!(
                dtype,
                BindingColumnType::Numeric | BindingColumnType::ExactNumeric
            ),
            Self::Text { numeric, .. } => *numeric,
            _ => false,
        }
    }

    pub(super) fn literal_text(&self, name: &str) -> Result<TextValues> {
        if matches!(self, Self::TextValues(_)) {
            return self.text_values(name);
        }
        let values = self.category_values(name, &mut KeyProjection::default())?;
        TextValues::try_from(&values)
    }

    pub(super) fn text_values(&self, name: &str) -> Result<TextValues> {
        match self {
            Self::TextValues(values) => Ok(values.clone().with_value_name(name)),
            _ => Err(invalid("native text_values requires a TextValues binding")),
        }
    }

    fn numeric_values(&self, name: &str, measured: bool) -> Result<NumericValues> {
        use crate::data::source::collect_source;
        let values = match self {
            Self::Numeric(values) => return Ok(values.clone().with_value_name(name)),
            Self::Rows(values) => collect_source(values.iter().map(|value| {
                crate::numeric::binary::signed_ratio(value.into(), 1_u8.into()).map(Some)
            }))?,
            Self::Keys {
                values,
                dtype:
                    dtype @ (BindingColumnType::Numeric
                    | BindingColumnType::ExactNumeric
                    | BindingColumnType::Keys
                    | BindingColumnType::Null),
                numeric_projections,
                ..
            } => collect_source(values.iter().enumerate().map(|(row, key)| {
                if let Some(&value) = numeric_projections.get(&row) {
                    return Ok(Some(value));
                }
                key.map(|key| {
                    number(
                        key,
                        (measured || *dtype == BindingColumnType::ExactNumeric).then_some(row),
                    )
                })
                .transpose()
            }))?,
            Self::Text { values, dtype, .. } => collect_source(values.iter().map(|value| {
                value
                    .filter(|text| !text.trim().is_empty())
                    .map(|text| {
                        let token = text.trim();
                        let parsed = if matches!(dtype, Some(TextType::F32)) {
                            token.parse::<f32>().map(f64::from)
                        } else {
                            token.parse::<f64>()
                        };
                        parsed.map_err(|_| invalid(format!("invalid numeric token {text:?}")))
                    })
                    .transpose()
            }))?,
            _ => return Err(invalid("numeric role requires actual numeric values")),
        };
        Ok(NumericValues::nullable(name, values))
    }

    pub(super) fn category_values(
        &self,
        name: &str,
        projection: &mut KeyProjection,
    ) -> Result<CategoryValues> {
        match self {
            Self::EstimateStatus(v) => v
                .get_categorical()
                .map(|(values, _)| values.clone().with_field_name(name))
                .ok_or_else(|| invalid("expected a categorical status source")),
            Self::Category(values) => match values.key_values() {
                crate::data::KeyValues::Strings(values) => Ok(values.with_field_name(name)),
                crate::data::KeyValues::Raw(raw) => {
                    let labels: std::collections::HashMap<_, _> = values
                        .level_keys()?
                        .into_iter()
                        .zip(values.levels())
                        .map(|(key, level)| {
                            let display = category_display(values.get_source(), &key, level)?;
                            Ok((key, display))
                        })
                        .collect::<Result<_>>()?;
                    projection.categories_with_labels(&raw, name, Some(&labels))
                }
            },
            Self::Text { values, .. } => Ok(values.clone().with_field_name(name)),
            Self::Keys {
                values,
                dtype:
                    BindingColumnType::Category | BindingColumnType::Keys | BindingColumnType::Null,
                display_labels,
                ..
            } => {
                if values
                    .levels()
                    .iter()
                    .all(|key| matches!(key, RawKey::String(_)))
                {
                    return CategoryValues::nullable(
                        name,
                        values.iter().map(|key| {
                            key.map(|key| match key {
                                RawKey::String(value) => value.as_str(),
                                _ => unreachable!("string key column"),
                            })
                        }),
                    );
                }
                projection.categories_with_labels(values, name, display_labels.as_deref())
            }
            _ => Err(invalid("categorical role requires actual category keys")),
        }
    }

    fn discrete_keys_from_raw(
        values: &RawKeyValues,
        dtype: BindingColumnType,
        display_labels: Option<&std::collections::HashMap<RawKey, String>>,
        name: &str,
        projection: &mut KeyProjection,
    ) -> Result<CategoryValues> {
        if matches!(
            dtype,
            BindingColumnType::Category | BindingColumnType::Keys | BindingColumnType::Null
        ) && values
            .levels()
            .iter()
            .all(|key| matches!(key, RawKey::String(_)))
        {
            return CategoryValues::nullable(
                name,
                values.iter().map(|key| {
                    key.map(|key| match key {
                        RawKey::String(value) => value.as_str(),
                        _ => unreachable!("string key column"),
                    })
                }),
            );
        }
        values.validate_discrete_keys(name)?;
        if matches!(
            dtype,
            BindingColumnType::Numeric
                | BindingColumnType::ExactNumeric
                | BindingColumnType::Boolean
        ) && values.levels().iter().any(|key| {
            !matches!(
                key,
                RawKey::Integer(_) | RawKey::Float(_) | RawKey::Boolean(_)
            )
        }) {
            return Err(invalid(
                "discrete group/hue role requires string, integer, finite float, or Boolean keys",
            ));
        }
        projection.categories_with_labels(values, name, display_labels)
    }

    pub(super) fn discrete_key_category(
        &self,
        name: &str,
        projection: &mut KeyProjection,
    ) -> Result<CategoryValues> {
        match self {
            Self::Category(values) => {
                values.validate_discrete_keys(name)?;
                self.category_values(name, projection)
            }
            Self::Text {
                values,
                dtype: Some(dtype),
                ..
            } if !matches!(dtype, TextType::String) => {
                let keys = crate::data::source::collect_source(values.iter().map(|value| {
                    value
                        .map(|value| dtype.key(value))
                        .transpose()
                        .map(Option::flatten)
                }))?;
                let raw = RawKeyValues::nullable(name, keys)?;
                raw.validate_discrete_keys(name)?;
                projection.categories(&raw, name)
            }
            Self::Text { .. } => self.category_values(name, projection),
            Self::Numeric(values) => {
                if values.get_unit().is_some() {
                    return Err(invalid(
                        "measured numeric column with a physical unit cannot be used as a discrete key",
                    ));
                }
                let raw = RawKeyValues::nullable(
                    name,
                    values.iter().map(|value| value.map(RawKey::Float)),
                )?;
                raw.validate_discrete_keys(name)?;
                projection.categories(&raw, name)
            }
            Self::Integer(values) => {
                let raw = RawKeyValues::nullable(
                    name,
                    values
                        .iter()
                        .map(|value| value.cloned().map(RawKey::Integer)),
                )?;
                projection.categories(&raw, name)
            }
            Self::Boolean(values) => {
                let raw = RawKeyValues::nullable(
                    name,
                    values.iter().map(|value| value.map(RawKey::Boolean)),
                )?;
                projection.categories(&raw, name)
            }
            Self::Keys {
                values,
                dtype:
                    dtype @ (BindingColumnType::Category
                    | BindingColumnType::Keys
                    | BindingColumnType::Null
                    | BindingColumnType::Numeric
                    | BindingColumnType::ExactNumeric
                    | BindingColumnType::Boolean),
                display_labels,
                ..
            } => Self::discrete_keys_from_raw(
                values,
                *dtype,
                display_labels.as_deref(),
                name,
                projection,
            ),
            _ => Err(invalid(
                "discrete group/hue role requires string, integer, finite float, or Boolean keys",
            )),
        }
    }

    pub(super) fn key_category(
        &self,
        name: &str,
        projection: &mut KeyProjection,
    ) -> Result<CategoryValues> {
        use crate::data::source::collect_source;
        let keys = match self {
            Self::Text {
                values,
                dtype: Some(dtype),
                ..
            } if !matches!(dtype, TextType::String) => {
                let keys = crate::data::source::collect_source(values.iter().map(|value| {
                    value
                        .map(|value| dtype.key(value))
                        .transpose()
                        .map(Option::flatten)
                }))?;
                // Retain exact logical keys; numeric scientific roles still use the
                // original text token independently.
                RawKeyValues::nullable(name, keys)?
            }
            Self::Category(_) | Self::Text { .. } => return self.category_values(name, projection),
            Self::Date(v) => date_keys(v)?,
            Self::Instant(v) => time_keys(v)?,
            Self::Duration(v) => duration_keys(v)?,
            Self::Keys { values, .. } => values.clone(),
            Self::Numeric(values) => {
                RawKeyValues::nullable(name, values.iter().map(|value| value.map(RawKey::Float)))?
            }
            Self::Boolean(values) => {
                RawKeyValues::nullable(name, values.iter().map(|value| value.map(RawKey::Boolean)))?
            }
            Self::Integer(values) => RawKeyValues::nullable(
                name,
                values
                    .iter()
                    .map(|value| value.cloned().map(RawKey::Integer)),
            )?,
            Self::Rows(values) => RawKeyValues::new(
                name,
                values.iter().map(|value| RawKey::Integer(value.into())),
            )?,
            _ => {
                return Err(invalid(
                    "explicit typed result members require their own role",
                ))
            }
        };
        if keys
            .levels()
            .iter()
            .all(|key| matches!(key, RawKey::String(_)))
        {
            let values = collect_source(keys.iter().map(|key| {
                Ok(key.map(|key| match key {
                    RawKey::String(value) => value.clone(),
                    _ => unreachable!("actual string key column"),
                }))
            }))?;
            CategoryValues::nullable(name, values)
        } else {
            projection.categories(&keys, name)
        }
    }

    pub(super) fn significance_targets(
        &self,
        projection: &mut KeyProjection,
    ) -> Result<std::sync::Arc<[crate::elements::SignificanceTarget]>> {
        if let Self::SignificanceTargets(values) = self {
            return Ok(values.clone());
        }
        let keys = self.key_category("targets", projection)?.key_values();
        Ok(
            crate::data::source::collect_source((0..keys.len()).map(|slot| {
                keys.key_at(slot)
                    .map(crate::elements::SignificanceTarget::category)
                    .ok_or_else(|| invalid("missing significance target"))
            }))?
            .into(),
        )
    }

    pub(super) fn facet_cells(
        &self,
        projection: &mut KeyProjection,
    ) -> Result<std::sync::Arc<[crate::layout::FacetCell]>> {
        if let Self::FacetCells(values) = self {
            return Ok(values.clone());
        }
        let keys = self.key_category("facets", projection)?.key_values();
        Ok(
            crate::data::source::collect_source((0..keys.len()).map(|slot| {
                keys.key_at(slot)
                    .map(crate::layout::FacetCell::single)
                    .ok_or_else(|| invalid("missing result facet"))
            }))?
            .into(),
        )
    }

    pub(super) fn significance_marks(
        &self,
    ) -> Result<std::sync::Arc<[crate::elements::SignificanceMark]>> {
        use crate::elements::SignificanceMark;
        if let Self::SignificanceMarks(values) = self {
            return Ok(values.clone());
        }
        let text_mark = |value: &str| match value {
            "ns" => Ok(SignificanceMark::NotSignificant),
            "*" => Ok(SignificanceMark::OneStar),
            "**" => Ok(SignificanceMark::TwoStars),
            "***" => Ok(SignificanceMark::ThreeStars),
            "****" => Ok(SignificanceMark::FourStars),
            _ => Err(invalid(format!("unknown significance mark {value:?}"))),
        };
        let marks = match self {
            Self::Category(values) => {
                crate::data::source::collect_source(values.iter().map(|value| {
                    value
                        .ok_or_else(|| invalid("missing significance mark"))
                        .and_then(text_mark)
                }))?
            }
            Self::Text { values, dtype, .. } => {
                crate::data::source::collect_source(values.iter().map(|value| {
                    let value = value.ok_or_else(|| invalid("missing significance mark"))?;
                    let parsed = match dtype {
                        Some(TextType::String | TextType::Boolean) => return text_mark(value),
                        Some(TextType::F32) => value.trim().parse::<f32>().map(f64::from),
                        _ => value.trim().parse::<f64>(),
                    };
                    parsed
                        .map(SignificanceMark::PValue)
                        .or_else(|_| text_mark(value))
                }))?
            }
            Self::Keys {
                values,
                numeric_projections,
                ..
            } => crate::data::source::collect_source(values.iter().enumerate().map(
                |(index, value)| {
                    match value {
                        Some(RawKey::String(value)) => text_mark(value),
                        Some(key) => numeric_projections
                            .get(&index)
                            .copied()
                            .map_or_else(|| number(key, None), Ok)
                            .map(SignificanceMark::PValue),
                        None => Err(invalid("missing significance mark")),
                    }
                },
            ))?,
            Self::Numeric(values) => {
                crate::data::source::collect_source(values.iter().map(|value| {
                    value
                        .map(SignificanceMark::PValue)
                        .ok_or_else(|| invalid("missing significance mark"))
                }))?
            }
            _ => return Err(invalid("expected explicit significance marks")),
        };
        Ok(marks.into())
    }

    pub(super) fn boolean_values(&self, name: &str) -> Result<BooleanValues> {
        use crate::data::source::collect_source;
        let values = match self {
            Self::EstimateStatus(v) => {
                return v
                    .get_boolean()
                    .map(|values| values.clone().with_value_name(name))
                    .ok_or_else(|| invalid("expected a Boolean status source"))
            }
            Self::Boolean(values) => return Ok(values.clone().with_value_name(name)),
            Self::Keys {
                values,
                dtype:
                    BindingColumnType::Boolean | BindingColumnType::Keys | BindingColumnType::Null,
                ..
            } => collect_source(values.iter().map(|key| match key {
                None => Ok(None),
                Some(RawKey::Boolean(value)) => Ok(Some(*value)),
                _ => Err(invalid("Boolean role requires Boolean values")),
            }))?,
            Self::Text { values, .. } => collect_source(values.iter().map(|value| {
                match value.map(str::trim) {
                    None | Some("") => Ok(None),
                    Some(value) => boolean_token(value)
                        .map(Some)
                        .ok_or_else(|| invalid(format!("invalid Boolean token {value:?}"))),
                }
            }))?,
            _ => return Err(invalid("Boolean role requires actual Boolean values")),
        };
        Ok(BooleanValues::nullable(name, values))
    }

    pub(super) fn integer_values(&self, name: &str) -> Result<crate::data::IntegerValues> {
        use crate::data::{source::collect_source, IntegerValues};
        // An ID field is not an observation map: nulls, repeated keys, negative
        // and arbitrary precision integers remain valid until a consumer says otherwise.
        let values = match self {
            Self::Keys { values, .. } => {
                collect_source(values.iter().enumerate().map(|(slot, key)| match key {
                    None => Ok(None),
                    Some(RawKey::Integer(value)) => Ok(Some(value.clone())),
                    Some(other) => Err(invalid(format!(
                        "{name} requires exact integers; got {other:?} at slot {slot}"
                    ))),
                }))?
            }
            Self::Text { values, dtype, .. }
                if !matches!(
                    dtype,
                    Some(TextType::Boolean | TextType::F32 | TextType::F64)
                ) =>
            {
                collect_source(values.iter().map(|v| {
                    v.map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(super::keys::decode_integer)
                        .transpose()
                }))?
            }
            Self::Rows(rows) => return IntegerValues::new(name, rows.iter().map(Into::into)),
            Self::Integer(values) => {
                return IntegerValues::nullable(name, values.iter().map(Option::<&_>::cloned))
            }
            _ => return Err(invalid(format!("{name} requires an exact integer source"))),
        };
        IntegerValues::nullable(name, values)
    }

    pub(super) fn source_rows(&self) -> Result<SourceRows> {
        if let Self::Rows(values) = self {
            return Ok(values.clone());
        }
        SourceRows::new(self.exact_indices("row identities")?)
    }

    pub(super) fn exact_indices(&self, role: &str) -> Result<Vec<usize>> {
        match self {
            Self::Integer(values) => crate::data::source::collect_source(values.iter().map(|v| {
                v.and_then(crate::data::ExactInteger::to_usize)
                    .ok_or_else(|| invalid(format!("{role} require present native indices")))
            })),
            Self::Rows(values) => Ok(values.iter().collect()),
            Self::Keys { values, .. } => values
                .iter()
                .map(|key| match key {
                    Some(RawKey::Integer(value)) => value
                        .to_usize()
                        .ok_or_else(|| invalid(format!("{role} exceed the native index range"))),
                    _ => Err(invalid(format!("{role} require present exact integers"))),
                })
                .collect(),
            Self::Text { values, .. } => values
                .iter()
                .map(|text| {
                    text.and_then(|text| text.trim().parse().ok())
                        .ok_or_else(|| invalid(format!("invalid exact integer token for {role}")))
                })
                .collect(),
            _ => Err(invalid(format!("{role} require an exact integer source"))),
        }
    }
}

fn number(key: &RawKey, exact_row: Option<usize>) -> Result<f64> {
    match key {
        RawKey::Integer(value) => {
            let integer = value.to_bigint();
            if let Some(row) = exact_row {
                if integer.bits() - integer.trailing_zeros().unwrap_or(0)
                    > u64::from(f64::MANTISSA_DIGITS)
                {
                    return Err(invalid(format!(
                        "integer magnitude at row {row} cannot be represented exactly in binary64"
                    )));
                }
            }
            crate::numeric::binary::signed_ratio(integer, 1_u8.into())
        }
        RawKey::Float(value) => Ok(*value),
        _ => Err(invalid(
            "numeric role requires a numeric dtype or numeric token",
        )),
    }
}
