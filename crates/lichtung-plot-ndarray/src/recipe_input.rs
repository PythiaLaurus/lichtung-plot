//! The core's lazy recipe input bridge uses the same logical ndarray slots
//! and explicit validity as the ordinary adapter.

use ndarray::{ArrayView1, ArrayView2, Axis};

use crate::{
    binding::ArrayElement,
    data::RawKeyValues,
    recipe::{BindingColumnType, BindingField, BindingInput, BindingObject},
    Error, Result,
};

/// Inferred marker for the ndarray source protocol.
#[doc(hidden)]
pub struct NdarrayBinding;

fn native_error(error: crate::AdapterError) -> Error {
    match error {
        crate::AdapterError::Native(error) => error,
        error => Error::Data(error.to_string().into()),
    }
}

fn vector<'a, T: ArrayElement>(
    view: ArrayView1<'_, T>,
    validity: Option<ArrayView1<'_, bool>>,
    name: &str,
) -> Result<BindingObject<'a>> {
    let dtype = if T::NUMERIC {
        BindingColumnType::Numeric
    } else if T::CATEGORY {
        BindingColumnType::Category
    } else {
        BindingColumnType::Boolean
    };
    let values = crate::snapshot::values(view, validity, ArrayElement::recipe_key, "recipe values")
        .map_err(native_error)?;
    Ok(BindingObject::typed_keys(
        RawKeyValues::nullable(name, values)?,
        dtype,
    ))
}

fn table<'a, T: ArrayElement>(
    view: ArrayView2<'a, T>,
    validity: Option<ArrayView2<'a, bool>>,
) -> Result<BindingObject<'a>> {
    if validity
        .as_ref()
        .is_some_and(|validity| validity.shape() != view.shape())
    {
        return Err(Error::Data(
            "recipe ndarray validity must match its actual shape".into(),
        ));
    }
    let (rows, columns) = view.dim();
    let mut fields = Vec::new();
    for index in 0..columns {
        let name = crate::source::name(index);
        let column = view.index_axis_move(Axis(1), index);
        let present = validity.map(|present| present.index_axis_move(Axis(1), index));
        let value = BindingObject::deferred({
            let name = name.clone();
            move || {
                vector(
                    column.view(),
                    present.as_ref().map(|mask| mask.view()),
                    &name,
                )
            }
        });
        fields.push(BindingField::new(None, name, T::NUMERIC, value));
    }
    Ok(BindingObject::table(rows, fields))
}

impl<T: ArrayElement> BindingInput<NdarrayBinding> for ArrayView1<'_, T> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        vector(self.view(), None, "value")
    }
}
impl<T: ArrayElement> BindingInput<NdarrayBinding> for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        vector(self.0.view(), Some(self.1.view()), "value")
    }
}
impl<T: ArrayElement> BindingInput<NdarrayBinding> for ArrayView2<'_, T> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        table(self.view(), None)
    }
}
impl<T: ArrayElement> BindingInput<NdarrayBinding> for (ArrayView2<'_, T>, ArrayView2<'_, bool>) {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        table(self.0.view(), Some(self.1.view()))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        data::DataRole,
        recipe::{Bindings, RecipeFigure},
        Line,
    };
    use ndarray::{array, s};

    #[test]
    fn borrowed_ndarray_recipe_arguments_select_logical_positions_and_preserve_masks() {
        let original = array![[0., 20.], [2., 23.]];
        let recipe = Line::from_data(original.view(), 0, 1)
            .unwrap()
            .get_recipe()
            .unwrap();
        assert_eq!(recipe.bindings()[0].name(), "data");
        let replacement = array![[0., 21.], [1., 22.], [2., 24.]];
        let valid = array![[true, true], [true, false], [true, true]];
        let view = replacement.slice(s![..;-1,..]);
        let mask = valid.slice(s![..;-1,..]);
        let RecipeFigure::Line(plot) = recipe.build_with([("data", (view, mask))]).unwrap() else {
            panic!("Line")
        };
        let values = plot.data(DataRole::Y).unwrap().numeric().unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [Some(24.), None, Some(21.)]
        );
        assert_eq!(
            values.get_source().selector(),
            Some(&crate::data::BindingSelector::Index(1))
        );
        let direct = Line::new(original.column(0), original.column(1))
            .unwrap()
            .get_recipe()
            .unwrap();
        let registry = Bindings::new()
            .bind("x", replacement.column(0))
            .unwrap()
            .bind("y", replacement.column(1))
            .unwrap();
        assert!(direct.build_with(&registry).is_ok());
    }
}
