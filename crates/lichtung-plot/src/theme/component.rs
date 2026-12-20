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
