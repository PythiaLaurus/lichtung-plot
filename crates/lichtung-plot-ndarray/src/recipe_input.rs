//! The core's lazy recipe input bridge uses the same logical ndarray slots
//! and explicit validity as the ordinary adapter.

use ndarray::{ArrayView1, ArrayView2, ArrayView3, Axis};

use crate::{
    binding::{ArrayElement, LabelInput},
    data::{LabelValues, RawKeyValues},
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

pub(crate) fn labels<'a>(input: impl LabelInput) -> Result<BindingObject<'a>> {
    match input.bind_labels(None, None).map_err(native_error)? {
        LabelValues::Text(values) => Ok(BindingObject::text_values(values)),
        LabelValues::Strings(values) => Ok(BindingObject::category(values)),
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

fn view_provider<'a, T: ArrayElement>(
    view: ArrayView1<'a, T>,
    validity: Option<ArrayView1<'a, bool>>,
    name: impl Into<String>,
) -> BindingObject<'a> {
    let name = name.into();
    let len = view.len();
    let vector = BindingObject::deferred({
        let name = name.clone();
        move || vector(view, validity, &name)
    });
    vector.with_table_column(len, move || {
        crate::frontend::column_from_view(view, validity).map_err(native_error)
    })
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
        let value = view_provider(column, present, name.clone());
        fields.push(BindingField::new(None, name, T::NUMERIC, value));
    }
    Ok(BindingObject::table(rows, fields))
}

impl<T: ArrayElement> BindingInput<NdarrayBinding> for ArrayView1<'_, T> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(view_provider(self.view(), None, "value"))
    }
}
impl<T: ArrayElement> BindingInput<NdarrayBinding> for (ArrayView1<'_, T>, ArrayView1<'_, bool>) {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(view_provider(self.0.view(), Some(self.1.view()), "value"))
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

fn rgba8<'a>(view: ArrayView3<'_, u8>) -> Result<BindingObject<'a>> {
    let (height, width, channels) = view.dim();
    if height == 0 || width == 0 {
        return Err(Error::Data(
            format!(
                "rgba8 pixel array dimensions must be positive; got [{height}, {width}, {channels}]"
            )
            .into(),
        ));
    }
    if channels != 4 {
        return Err(Error::Data(
            format!("rgba8 pixel array must have 4 channels (R, G, B, A); got {channels}").into(),
        ));
    }
    let byte_len = height
        .checked_mul(width)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| Error::Data("rgba8 pixel array size overflow".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(byte_len)
        .map_err(|error| Error::Data(format!("rgba8 pixel reservation: {error}").into()))?;
    for r in 0..height {
        for c in 0..width {
            for ch in 0..4 {
                bytes.push(view[[r, c, ch]]);
            }
        }
    }
    BindingObject::rgba8(width, height, bytes)
}

impl BindingInput<NdarrayBinding> for ArrayView3<'_, u8> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        rgba8(self.view())
    }
}

impl<K: crate::kind::Marker> BindingInput<NdarrayBinding> for &crate::frontend::PlotAdapter<'_, K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content((*self).into()))
    }
}
impl<K: crate::kind::Marker> BindingInput<NdarrayBinding> for crate::frontend::PlotAdapter<'_, K> {
    fn binding_object(&self) -> Result<BindingObject<'_>> {
        Ok(BindingObject::content(self.into()))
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
    fn text_fields_preserve_ndarray_positions_across_file_and_memory(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::recipe::{BindingSelector, BindingSource};
        let data = array![[0., 250.5], [1., 300.5]];
        let mut recipe = Line::from_data(data.view(), 0, 1)?.get_recipe()?;
        let source = BindingSource::file(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/no_header.csv"
        ))
        .has_header(false)
        .schema([(BindingSelector::index(-1), "u8")])
        .field_null_values([(BindingSelector::index(1), ["missing"])]);
        recipe.set_binding_source("data", source)?;
        let RecipeFigure::Line(file) = recipe.build()? else {
            panic!("line")
        };
        assert_eq!(
            file.data(DataRole::Y)?
                .numeric()?
                .iter()
                .collect::<Vec<_>>(),
            [Some(3.), None]
        );
        let RecipeFigure::Line(memory) = recipe.build_with([("data", data.view())])? else {
            panic!("line")
        };
        assert_eq!(
            memory.data(DataRole::Y)?.numeric()?.get(1),
            Some(Some(300.5))
        );
        Ok(())
    }

    #[test]
    fn matrix_numeric_policy_uses_original_selected_column() {
        use crate::{formatting::NumericTarget, Matrix, NumericFormat};
        let data = array![[1., 2., 3.], [2., 4., 1.], [4., 5., 6.]];
        let format = NumericFormat::default().prefix("selected:").unwrap();
        let matrix = Matrix::from_data(data.view(), [2, 0])
            .unwrap()
            .matrix_tick_format(2, format.clone())
            .unwrap();
        assert_eq!(
            matrix
                .get_numeric_format(NumericTarget::matrix_tick(2))
                .unwrap(),
            Some(&format)
        );
        assert!(matrix
            .get_numeric_format(NumericTarget::matrix_tick(1))
            .is_err());
    }

    #[test]
    fn borrowed_ndarray_recipe_arguments_select_logical_positions_and_preserve_masks() {
        let original = array![[0., 20.], [2., 23.]];
        let recipe = Line::from_data(original.view(), 0, 1)
            .unwrap()
            .get_recipe()
            .unwrap();
        assert_eq!(recipe.bindings()[0].name(), "data");
        let replacement = array![[0., 21.], [1., 22.], [2., 24.]];
        let valid = array![[true, false], [true, true], [true, true]];
        let view = replacement.slice(s![..;-1,..]);
        let mask = valid.slice(s![..;-1,..]);
        let RecipeFigure::Line(plot) = recipe.build_with([("data", (view, mask))]).unwrap() else {
            panic!("Line")
        };
        let values = plot.data(DataRole::Y).unwrap().numeric().unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [Some(24.), Some(22.), None]
        );
        assert_eq!(
            values.get_source().selector(),
            Some(&crate::data::BindingSelector::Index(1))
        );
    }
    #[test]
    fn wide_recipe_preserves_ordered_rectangles_and_actual_row_coordinates() {
        use crate::data::{BindingGeneration, BindingSelector, RawKey};
        let original = array![
            [0., 2., 4., 1., 3., 3., 5.],
            [5., 3., 5., 2., 4., 4., 6.],
            [20., 4., 6., 3., 5., 5., 7.]
        ];
        let plot = Line::from_data(original.view(), 0, [2, 1])
            .unwrap()
            .band([4, 3], [6, 5])
            .unwrap();
        let recipe = plot.get_recipe().unwrap();
        assert_eq!(recipe.bindings().len(), 1);
        let binding = &recipe.bindings()[0];
        let y = binding
            .requirements()
            .iter()
            .find(|r| r.role() == "plot.input.wide.y")
            .unwrap();
        assert_eq!(y.selector(), &BindingSelector::Indices(vec![2, 1]));
        assert_eq!(y.shape(), ["plot.rows", "plot.columns"]);
        let x = binding
            .requirements()
            .iter()
            .find(|r| r.role() == "plot.input.wide.x")
            .unwrap();
        assert_eq!(x.shape(), ["plot.rows"]);
        let RecipeFigure::Line(built) = recipe.build_with([("data", original.view())]).unwrap()
        else {
            panic!("Line")
        };
        assert_eq!(
            built
                .data(DataRole::X)
                .unwrap()
                .numeric()
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            [Some(0.), Some(0.), Some(5.), Some(5.), Some(20.), Some(20.)]
        );
        let values = built.data(DataRole::Y).unwrap().numeric().unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [Some(4.), Some(2.), Some(5.), Some(3.), Some(6.), Some(4.)]
        );
        assert_eq!(
            values.get_source().generation(),
            Some(BindingGeneration::WideExpansion)
        );
        let hue = built.data(DataRole::Hue).unwrap();
        let crate::data::DataPayload::RawKeys(identities) = hue.value() else {
            panic!("raw generated keys")
        };
        assert_eq!(identities.levels(), [RawKey::from(2), RawKey::from(1)]);
        let lower = built.data(DataRole::Lower).unwrap().numeric().unwrap();
        let upper = built.data(DataRole::Upper).unwrap().numeric().unwrap();
        assert_eq!(
            lower.iter().flatten().collect::<Vec<_>>(),
            [3., 1., 4., 2., 5., 3.]
        );
        assert_eq!(
            upper.iter().flatten().collect::<Vec<_>>(),
            [5., 3., 6., 4., 7., 5.]
        );
    }
    #[test]
    fn heatmap_recipe_keeps_shape_and_original_positional_keys() {
        use crate::{data::RawKey, Heatmap};
        let data = array![[1., 3., 5.], [2., 4., 6.]];
        let cells = data.slice(s![.., ..;-1]);
        let highlights = array![[false, true, false], [true, false, true]];
        let ids = array![[11_u64, 12, 13], [21, 22, 23]];
        let plot = Heatmap::new(cells)
            .unwrap()
            .x_labels(["West", "Center", "East"])
            .unwrap()
            .y_labels(["Top", "Bottom"])
            .unwrap()
            .highlight_cells(highlights.view())
            .unwrap()
            .source_rows_cells(ids.view())
            .unwrap();
        let recipe = plot.get_recipe().unwrap();
        let registry = Bindings::new()
            .bind("fill", cells)
            .unwrap()
            .bind("highlight_cells", highlights.view())
            .unwrap()
            .bind("source_rows", ids.view())
            .unwrap();
        let RecipeFigure::Heatmap(built) = recipe.build_with(&registry).unwrap() else {
            panic!("heatmap")
        };
        let values = built.data(DataRole::X).unwrap();
        let crate::data::DataPayload::RawKeys(values) = values.value() else {
            panic!("grid keys")
        };
        assert_eq!(
            values.iter().flatten().cloned().collect::<Vec<_>>(),
            [0_usize, 1, 2, 0, 1, 2].map(RawKey::from)
        );
        let svg = built
            .encode(crate::output::Format::svg().preserve_text(true))
            .unwrap();
        let text = std::str::from_utf8(&svg).unwrap();
        for label in ["West", "Center", "East", "Top", "Bottom"] {
            assert!(text.contains(label), "missing grid label {label}");
        }
        let fill = built.data(DataRole::Fill).unwrap();
        assert_eq!(
            fill.numeric().unwrap().iter().flatten().collect::<Vec<_>>(),
            [5., 3., 1., 6., 4., 2.]
        );
        assert_eq!(fill.source_rows().unwrap().get(3), Some(21));
        let flags = built
            .data(DataRole::HighlightCells)
            .unwrap()
            .boolean()
            .unwrap();
        assert_eq!(
            flags.iter().flatten().collect::<Vec<_>>(),
            [false, true, false, true, false, true]
        );
        let wrong = Bindings::new()
            .bind("fill", cells)
            .unwrap()
            .bind("highlight_cells", highlights.t())
            .unwrap()
            .bind("source_rows", ids.view())
            .unwrap();
        assert!(recipe.build_with(&wrong).is_err());
    }
}
