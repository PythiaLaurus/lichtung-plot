//! A binding owns both its original role and validated display declarations.
use crate::{
    data::{
        DataRole, IntoLabelValues, KeyValues, LabelValues, MemberAddress, SourceRows, TextValues,
    },
    errors::{Diagnostic, DiagnosticKind},
    text::{LabelRepel, TextLayout},
    Color, Error, Result, Text, TextSyntax,
};

/// Explicit display requests for labels anchored to observations.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct PointLabels {
    layout: Option<TextLayout>,
    color: Option<Color>,
    alpha: Option<f64>,
    syntax: Option<TextSyntax>,
    repel: Option<std::sync::Arc<LabelRepel>>,
}

impl PointLabels {
    /// Enable collision avoidance in the final panel, or clear it with `None`.
    pub fn repel(mut self, value: impl Into<Option<LabelRepel>>) -> Self {
        self.repel = value.into().map(std::sync::Arc::new);
        self
    }
    /// Authored collision policy; absent for ordinary point labels.
    pub fn get_repel(&self) -> Option<&LabelRepel> {
        self.repel.as_deref()
    }

    /// Select the label group's layout.
    pub fn layout(mut self, layout: TextLayout) -> Self {
        self.layout = Some(layout);
        self
    }
    /// Override the label color independently of the associated marks.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
    /// Replace the label opacity with a finite coefficient in 0..=1.
    pub fn alpha(mut self, alpha: f64) -> Result<Self> {
        self.alpha = Some(crate::alpha::validated_alpha(alpha)?);
        Ok(self)
    }
    /// Parse string inputs using this syntax. Native text stays typed.
    pub const fn syntax(mut self, syntax: TextSyntax) -> Self {
        self.syntax = Some(syntax);
        self
    }
    /// The explicit layout request.
    pub const fn get_layout(&self) -> Option<&TextLayout> {
        self.layout.as_ref()
    }
    /// The explicit color.
    pub const fn get_color(&self) -> Option<Color> {
        self.color
    }
    /// The independent opacity.
    pub const fn get_alpha(&self) -> Option<f64> {
        self.alpha
    }
    /// The explicit string syntax.
    pub const fn get_syntax(&self) -> Option<TextSyntax> {
        self.syntax
    }
}

// As with TextFrame, check Send + Sync once at the boundary: a retained
// scientific description can itself own text with Element-based paint.
#[derive(Clone)]
pub(crate) struct LabelCollection {
    source: std::sync::Arc<dyn std::borrow::Borrow<crate::builder::PlotDescription> + Send + Sync>,
    pub(crate) view: Option<crate::layout::FacetCell>,
}
impl LabelCollection {
    pub(crate) fn new(source: crate::builder::PlotDescription) -> Self {
        Self {
            source: std::sync::Arc::new(source),
            view: None,
        }
    }
    pub(crate) fn source(&self) -> &crate::builder::PlotDescription {
        self.source.as_ref().borrow()
    }
}

// The snapshot is immutable. Installation works on a fresh description,
// so unwinding cannot expose a partially updated collection.
impl std::panic::RefUnwindSafe for LabelCollection {}
impl std::panic::UnwindSafe for LabelCollection {}

#[derive(Clone, Debug)]
pub(crate) struct BoundLabels {
    pub(crate) original: LabelValues,
    pub(crate) display: TextValues,
    pub(crate) options: PointLabels,
    /// The mounted declaration owns only the labels and their original anchors.
    pub(crate) standalone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LabelRecord {
    slot: usize,
    row_id: Option<usize>,
}

impl LabelRecord {
    pub(crate) fn new(rows: Option<&SourceRows>, slot: usize) -> Self {
        Self {
            slot,
            row_id: rows.and_then(|r| r.get(slot)),
        }
    }

    pub(crate) fn annotate(self, error: Error) -> Error {
        annotate(error, Some(self))
    }
}

pub(crate) fn label_error(error: Error, rows: Option<&SourceRows>, slot: Option<usize>) -> Error {
    annotate(error, slot.map(|s| LabelRecord::new(rows, s)))
}

fn annotate(error: Error, record: Option<LabelRecord>) -> Error {
    let annotate = |diagnostic: Diagnostic| {
        let mut context = diagnostic.context().clone().with_role(DataRole::Labels);
        let mut prefix = "labels_at".to_owned();
        if let Some(LabelRecord {
            slot: index,
            row_id: id,
        }) = record
        {
            prefix = match id {
                Some(id) => format!("labels_at[{index}] (row_id {id})"),
                None => format!("labels_at[{index}]"),
            };
            context =
                context.with_member(id.map_or(MemberAddress::Slot(index), MemberAddress::RowId));
        }
        diagnostic.with_context(context).with_prefix(&prefix)
    };
    match error {
        Error::Data(d) => Error::Data(annotate(d)),
        Error::Render(d) => Error::Render(annotate(d)),
        other => other,
    }
}

impl BoundLabels {
    pub(crate) fn bind(
        values: impl IntoLabelValues,
        options: PointLabels,
        length: usize,
        rows: Option<&SourceRows>,
    ) -> Result<Self> {
        if let Some(policy) = options.get_repel() {
            policy.validate()?;
        }
        let original = values
            .into_label_values()
            .map_err(|e| label_error(e, rows, None))?;
        let actual = match &original {
            LabelValues::Strings(v) => v.len(),
            LabelValues::Text(v) => v.len(),
        };
        if actual != length {
            return Err(label_error(
                Error::Data(Diagnostic::new(
                    DiagnosticKind::ShapeMismatch {
                        expected: vec![length],
                        actual: vec![actual],
                    },
                    format!(
                        "labels length {actual} does not match original observation count {length}"
                    ),
                )),
                rows,
                None,
            ));
        }
        let display = match &original {
            LabelValues::Text(v) => v.clone(),
            LabelValues::Strings(v) => {
                let keys = v.key_values();
                TextValues::capture(
                    v.original_name().to_owned(),
                    (0..actual).map(|i| {
                        let source = match &keys {
                            KeyValues::Strings(strings) => strings.get(i).flatten(),
                            KeyValues::Raw(values) => match values.get(i).flatten() {
                                Some(crate::data::RawKey::String(s)) => Some(s.as_str()),
                                None => None,
                                Some(_) => {
                                    let error = Error::Data(
                                        "labels require original strings, not projected non-string keys".into(),
                                    );
                                    return Err(label_error(error, rows, Some(i)));
                                }
                            },
                        };
                        source
                            .map(|source| match options.syntax {
                                Some(syntax) => Text::from_markup(source, syntax),
                                None => Ok(Text::new(source)),
                            })
                            .transpose()
                            .map_err(|e| label_error(e, rows, Some(i)))
                    }),
                )?
            }
        };
        for (index, text) in display.iter().enumerate() {
            crate::operation::check()?;
            if let Some(text) = text {
                text.validate_content("label")
                    .map_err(|e| label_error(e, rows, Some(index)))?;
            }
        }
        Ok(Self {
            original,
            display,
            options,
            standalone: false,
        })
    }
}
