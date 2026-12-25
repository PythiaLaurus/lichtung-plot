//! Bind a composite to its outer observation domain. Each ordered Matrix
//! axis and regional DATA recipe refers to slots in the same projection.
use std::collections::HashMap;

use lichtung_plot::{
    data::{BindingSelector, DataPayload, PanelData, PanelDraw, PanelInputs},
    recipe::BindingValueType as Type,
    NumericValues, Plot,
};
use pyo3::{exceptions::PyTypeError, prelude::*};

use super::{
    binding::{Selected, Source},
    collection, copies, recipe,
    recipe::Column,
    InputRoots,
};

struct Field {
    alias: String,
    kind: Type,
    position: usize,
}

struct Region {
    draw: PanelDraw,
    fields: Vec<Field>,
}

#[pyclass(frozen, skip_from_py_object)]
#[derive(Default)]
pub(crate) struct Composite {
    active: bool,
    pub(crate) columns: Option<super::PreparedColumns>,
    pub(crate) x_columns: Option<super::PreparedColumns>,
    positions: HashMap<BindingSelector, Vec<(Type, usize)>>,
    fields: HashMap<String, usize>,
    x: Vec<usize>,
    y: Vec<usize>,
    regions: HashMap<String, Region>,
}

impl Composite {
    pub(crate) fn new(mode: &str) -> Self {
        Self {
            active: mode == "composite",
            ..Self::default()
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.active
    }

    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        self.fields.get(name).copied()
    }

    fn keep_schema(&mut self, x: bool, schema: super::binding::Y) {
        if !self.active {
            let slot = if x {
                &mut self.x_columns
            } else {
                &mut self.columns
            };
            *slot = Some(super::PreparedColumns(Some(schema)));
        }
    }

    fn role_recipe(
        &mut self,
        name: &str,
        value: &Bound<'_, PyAny>,
        parent: Option<&PanelInputs>,
        inputs: &mut PanelInputs,
    ) -> PyResult<()> {
        let mut draw = value
            .cast::<crate::recipe::PyPanelRecipe>()?
            .get()
            .draw
            .clone();
        recipe::restore_into(&mut draw, parent, Some(name), inputs)?;
        self.regions.insert(
            name.to_owned(),
            Region {
                draw,
                fields: Vec::new(),
            },
        );
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one declaration in the current panel capture"
    )]
    pub(super) fn capture(
        &mut self,
        source: Option<&Source<'_>>,
        value: &Bound<'_, PyAny>,
        kind: &str,
        name: &str,
        inputs: &mut PanelInputs,
        parent: Option<&PanelInputs>,
        roots: &mut InputRoots,
        aliases: &mut Vec<(String, String)>,
    ) -> PyResult<bool> {
        if collection::is_collection(kind) {
            let x = matches!(name, "x_columns" | "x_cells");
            let (bound, schema) = collection::prepare(
                std::mem::take(inputs),
                source,
                value,
                kind,
                x,
                roots,
                aliases,
            )?;
            *inputs = bound;
            self.keep_schema(x, schema);
            return Ok(true);
        }
        let Some(source) = source else {
            return match kind {
                "recipe" => self.role_recipe(name, value, parent, inputs).map(|()| true),
                "variables" => Err(crate::data_error(format!("{name} requires a source table"))),
                _ => Ok(false),
            };
        };
        let offset = parent.map_or(0, |p| p.field_sources().count());
        let repeat = copies(parent.and_then(PanelInputs::rectangle_source));
        let mut bind = |column: Column, roots: &mut InputRoots| -> PyResult<usize> {
            let selector = &column.selected.selector;
            let slots = self.positions.entry(selector.clone()).or_default();
            if let Some((_, slot)) = slots.iter().find(|(ty, _)| *ty == column.kind) {
                return Ok(*slot);
            }
            let existing = recipe::existing(parent, roots, selector, column.kind, name)?;
            let position = if let Some(position) = existing {
                position
            } else {
                let position = offset + inputs.field_sources().count();
                *inputs = column.capture(
                    value.py(),
                    std::mem::take(inputs),
                    source,
                    roots,
                    aliases,
                    repeat,
                )?;
                position
            };
            slots.push((column.kind, position));
            Ok(position)
        };
        if kind == "recipe" {
            let recipe = value.cast::<crate::recipe::PyPanelRecipe>()?.get();
            let recipe::Plan {
                draw,
                columns,
                collections,
            } = recipe::plan(source, &recipe.draw, None, roots)?;
            let mut fields = Vec::new();
            for mut column in columns {
                column.role = format!("{name}.{}", column.role);
                fields.push(Field {
                    alias: column.role.clone(),
                    kind: column.kind,
                    position: bind(column, roots)?,
                });
            }
            collection::capture(inputs, Some(name), collections, source, roots, aliases)?;
            self.regions
                .insert(name.to_owned(), Region { draw, fields });
            return Ok(true);
        }
        if kind != "variables" {
            let ty = match kind {
                "numeric" => Type::Numeric,
                "category" => Type::Category,
                _ => return Ok(false),
            };
            let Some(selected) = source.resolve(value)? else {
                return Ok(false);
            };
            let position = bind(
                Column {
                    selected,
                    kind: ty,
                    temporal: false,
                    role: name.to_owned(),
                },
                roots,
            )?;
            self.fields.insert(name.to_owned(), position);
            return Ok(true);
        }
        let axis = if name == "y_vars" {
            &mut self.y
        } else {
            &mut self.x
        };
        Self::axis(source, value, name, axis, |column| bind(column, roots))?;
        Ok(true)
    }

    fn axis(
        source: &Source<'_>,
        value: &Bound<'_, PyAny>,
        name: &str,
        axis: &mut Vec<usize>,
        mut bind: impl FnMut(Column) -> PyResult<usize>,
    ) -> PyResult<()> {
        let selected = source
            .resolve(value)?
            .filter(|s| s.collection)
            .ok_or_else(|| {
                PyTypeError::new_err(format!(
                    "matrix {name} requires an ordered column collection"
                ))
            })?;
        for (slot, index) in selected.indices.into_iter().enumerate() {
            let selector = match &selected.selector {
                BindingSelector::Keys(keys) => BindingSelector::Key(keys[slot].clone()),
                BindingSelector::Indices(indices) => BindingSelector::Index(indices[slot]),
                _ => {
                    return Err(PyTypeError::new_err(format!(
                        "matrix {name} requires explicit keys or indices in a panel projection"
                    )))
                }
            };
            axis.push(bind(Column {
                selected: Selected::column(index, selector),
                kind: Type::Numeric,
                temporal: false,
                role: format!("{name}[{slot}]"),
            })?);
        }
        Ok(())
    }

    pub(crate) fn region(&self, data: &PanelData, name: &str) -> lichtung_plot::Result<PanelDraw> {
        let region = self.regions.get(name).ok_or_else(|| {
            lichtung_plot::Error::Data(format!("missing projected region {name}").into())
        })?;
        // The compact recipe selects from the end, after the regional
        // positions. Attach only its own requested fields, in that order.
        let mut inputs = PanelInputs::observations(data.len());
        for field in &region.fields {
            let role = data
                .data_roles()
                .nth(field.position)
                .ok_or_else(|| {
                    lichtung_plot::Error::Data("missing projected regional field".into())
                })?
                .reference();
            let alias = field.alias.as_str();
            inputs = match field.kind {
                Type::Numeric => inputs.numeric(alias, data.numeric(role)?)?,
                Type::Category => inputs.category(alias, data.category(role)?)?,
                Type::Key => inputs.axis(alias, data.values(role)?.axis()?)?,
                Type::RecordId | Type::Frequency => inputs.id(alias, data.id(role)?)?,
                Type::Boolean => inputs.boolean(alias, data.boolean(role)?)?,
                Type::TextValues => {
                    let value = match data.values(role)?.value() {
                        DataPayload::TextValues(value) => value.clone(),
                        _ => {
                            return Err(lichtung_plot::Error::Data(
                                "projected regional field is not native TextValues".into(),
                            ))
                        }
                    };
                    inputs.text_values(alias, value)?
                }
                Type::EstimateStatus => match data.values(role)?.value() {
                    DataPayload::EstimateStatuses(_) => {
                        inputs.estimate_status(alias, data.estimate_status(role)?)?
                    }
                    _ => inputs.category(alias, data.category(role)?)?,
                },
                _ => {
                    return Err(lichtung_plot::Error::Data(
                        "unsupported regional field".into(),
                    ))
                }
            };
        }
        inputs.attach_to(data.regional_draw(name, region.draw.clone()))
    }

    pub(crate) fn matrix(&self, data: &PanelData, corner: bool) -> lichtung_plot::Result<Plot> {
        let fields: Vec<_> = data.data_roles().collect();
        let values = |indices: &[usize]| -> lichtung_plot::Result<Vec<NumericValues>> {
            indices
                .iter()
                .map(|&i| {
                    let field = fields.get(i).ok_or_else(|| {
                        lichtung_plot::Error::Data("missing projected Matrix variable".into())
                    })?;
                    let v = data.numeric(field.reference())?;
                    let name = v.name().to_owned();
                    Ok(v.with_field_key(data.key(field.reference())?, name))
                })
                .collect()
        };
        let plot = if !data.collection().is_empty() {
            Plot::matrix(data.collection().to_vec())
        } else if self.y.is_empty() {
            Plot::matrix(values(&self.x)?)
        } else {
            Plot::matrix_pairs(values(&self.x)?, values(&self.y)?)
        };
        Ok(plot.corner(corner).erase())
    }
}
