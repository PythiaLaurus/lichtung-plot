//! Shared construction rules for complete, privately stored role values.

macro_rules! field_type {
    (optional $ty:ty) => { Option<$ty> };
    ($kind:ident $ty:ty) => { $ty };
}

macro_rules! field_getter {
    (borrow $field:ident: $ty:ty => $get:ident) => {
        #[doc = concat!("Borrow the complete `", stringify!($field), "` value.")]
        pub fn $get(&self) -> &$ty {
            &self.$field
        }
    };
    (copy $field:ident: $ty:ty => $get:ident) => {
        #[doc = concat!("Inspect `", stringify!($field), "`.")]
        pub fn $get(&self) -> $ty {
            self.$field
        }
    };
    (cloned $field:ident: $ty:ty => $get:ident) => {
        #[doc = concat!("Inspect `", stringify!($field), "`.")]
        pub fn $get(&self) -> $ty { self.$field.clone() }
    };
    (alpha $field:ident: $ty:ty => $get:ident) => {
        super::component::field_getter!(copy $field: $ty => $get);
    };
    (optional $field:ident: $ty:ty => $get:ident) => {
        #[doc = concat!("Borrow the optional `", stringify!($field), "` value; absence is structural.")]
        pub fn $get(&self) -> Option<&$ty> {
            self.$field.as_ref()
        }
    };
}

macro_rules! field_value {
    (alpha $value:ident) => {
        $crate::alpha::validated_alpha($value)?
    };
    ($kind:ident $value:ident) => {
        $value
    };
}

macro_rules! validated_component {
    ($(#[$meta:meta])* $name:ident $($rest:tt)*) => {
        super::component::validated_component!(@impl pub fn new; $(#[$meta])* $name $($rest)*);
    };
    (@impl $vis:vis fn $constructor:ident; $(#[$meta:meta])* $name:ident { $($kind:ident $field:ident: $ty:ty => $get:ident),+ $(,)? }
        validate |$value:ident| $validation:block) => {
        #[derive(Clone, Debug, PartialEq)]
        $(#[$meta])*
        #[doc = concat!("Complete immutable `", stringify!($name), "` appearance component.")]
        pub struct $name {
            $($field: super::component::field_type!($kind $ty)),+
        }

        impl $name {
            #[allow(clippy::too_many_arguments, reason = "the complete constructor follows the approved typed role schema")]
            /// Construct a complete component, validating all fields and sibling constraints.
            $vis fn $constructor($($field: super::component::field_type!($kind $ty)),+) -> $crate::Result<Self> {
                let value = Self { $($field: super::component::field_value!($kind $field)),+ };
                value.validate()?;
                Ok(value)
            }

            #[allow(clippy::unnecessary_wraps, reason = "immutable scalar groups share complete recursive validation")]
            pub(crate) fn validate(&self) -> $crate::Result<()> {
                let $value = self;
                $validation
                Ok(())
            }

            $(
                super::component::field_getter!($kind $field: $ty => $get);

                #[doc = concat!("Replace only `", stringify!($field), "`, validating the complete resulting component.")]
                pub fn $field(mut self, value: super::component::field_type!($kind $ty)) -> $crate::Result<Self> {
                    self.$field = super::component::field_value!($kind value);
                    self.validate()?;
                    Ok(self)
                }
            )+
        }
    };
}

pub(super) use {field_getter, field_type, field_value, validated_component};

// Scalar leaves and optional presence belong to this record. Complete child
// components travel with their own sources, including when moved between roles.
macro_rules! sourced_component {
    ($(#[$meta:meta])* $name:ident, $origins:ident {
        $(($first:ident: $first_ty:ty => $first_read:ident))?
        $($kind:ident $field:ident: $ty:ty => $get:ident),+ $(,)?
    } $(children { $($child:ident: $nested:ty => $read:ident),+ $(,)? })?
    validate |$value:ident| $validation:block) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
        pub(crate) struct $origins {
            $(pub(crate) $field: Option<super::origin::Source>),+
        }

        #[derive(Clone, Debug, PartialEq)]
        $(#[$meta])*
        #[doc = concat!("Complete immutable `", stringify!($name), "` appearance component.")]
        pub struct $name {
            $(pub(super) $first: $first_ty,)?
            $(pub(super) $field: super::component::field_type!($kind $ty),)+
            $($(pub(super) $child: $nested,)+)?
            pub(crate) origins: $origins,
        }

        impl $name {
            pub(super) fn inherit(&mut self, source: super::origin::Source) {
                self.origins = $origins { $($field: Some(source)),+ };
            }

            #[allow(clippy::too_many_arguments, reason = "complete typed role schema")]
            /// Construct a complete value with explicit leaves.
            pub fn new($($first: $first_ty,)? $($field: super::component::field_type!($kind $ty),)+ $($($child: $nested),+)?) -> $crate::Result<Self> {
                let value = Self {
                    $($first,)?
                    $($field: super::component::field_value!($kind $field),)+
                    $($($child,)+)?
                    origins: $origins::default(),
                };
                value.validate()?;
                Ok(value)
            }

            #[allow(clippy::unnecessary_wraps, reason = "uniform recursive validation")]
            pub(crate) fn validate(&self) -> $crate::Result<()> {
                let $value = self;
                $validation
                Ok(())
            }

            #[allow(clippy::too_many_arguments, reason = "each typed component field is independently omissible")]
            /// Apply supplied fields together and validate once. `None` retains
            /// a field; `Some(None)` explicitly disables an optional field.
            pub fn copy_with(mut self, $($first: Option<$first_ty>,)? $($field: Option<super::component::field_type!($kind $ty)>,)+ $($($child: Option<$nested>),+)?) -> $crate::Result<Self> {
                $(if let Some(value) = $first { self.$first = value; })?
                $(if let Some(value) = $field {
                    self.$field = super::component::field_value!($kind value);
                    self.origins.$field = None;
                })+
                $($(if let Some(value) = $child { self.$child = value; })+)?
                self.validate()?;
                Ok(self)
            }

            $(
                super::component::field_getter!($kind $field: $ty => $get);
                #[doc = concat!("Replace only `", stringify!($field), "` and validate the result.")]
                pub fn $field(mut self, value: super::component::field_type!($kind $ty)) -> $crate::Result<Self> {
                    self.$field = super::component::field_value!($kind value);
                    self.origins.$field = None;
                    self.validate()?;
                    Ok(self)
                }
            )+
            $(
                super::component::field_getter!(borrow $first: $first_ty => $first_read);
                #[doc = concat!("Replace the complete `", stringify!($first), "` component.")]
                pub fn $first(mut self, value: $first_ty) -> $crate::Result<Self> {
                    self.$first = value;
                    self.validate()?;
                    Ok(self)
                }
            )?
            $($(
                super::component::field_getter!(borrow $child: $nested => $read);
                #[doc = concat!("Replace the complete `", stringify!($child), "` component.")]
                pub fn $child(mut self, value: $nested) -> $crate::Result<Self> {
                    self.$child = value;
                    self.validate()?;
                    Ok(self)
                }
            )+)?
        }
    };
}

pub(super) use sourced_component;
