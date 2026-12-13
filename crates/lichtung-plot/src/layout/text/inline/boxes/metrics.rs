//! OpenType MATH values in design units. Constants belong to the reference
//! face; each attachment is read from the actual shaped glyph's own face.

use super::{
    push, text, FaceIdentity, FontScale, Level, PreparedFontEnvironment, Result, TextPlanError, Q,
};
use crate::Error;
use ttf_parser::{math, GlyphId};

pub(super) struct Reference {
    pub face: FaceIdentity,
    pub nominal: crate::font::canonical::DesignMetrics,
    pub upem: u16,
    pub script: i16,
    pub nested: i16,
    pub axis: Option<Q>,
    pub thickness: Option<i16>,
    pub operator_min: u16,
    pub delimiter_min: u16,
    pub raise: i16,
    pub values: Option<Values>,
}

macro_rules! constants {
    ($($field:ident),+ $(,)?) => {
        pub(super) struct Values { $(pub $field:i16,)+ }
        impl From<math::Constants<'_>> for Values {
            fn from(c:math::Constants<'_>)->Self {
                Self { $($field:c.$field().value,)+ }
            }
        }
    }
}
constants!(
    math_leading,
    radical_rule_thickness,
    radical_vertical_gap,
    radical_display_style_vertical_gap,
    radical_extra_ascender,
    radical_kern_before_degree,
    radical_kern_after_degree,
    overbar_vertical_gap,
    overbar_rule_thickness,
    overbar_extra_ascender,
    underbar_vertical_gap,
    underbar_rule_thickness,
    underbar_extra_descender,
    accent_base_height,
    stretch_stack_gap_above_min,
    stretch_stack_gap_below_min,
    subscript_shift_down,
    subscript_top_max,
    subscript_baseline_drop_min,
    superscript_shift_up,
    superscript_shift_up_cramped,
    superscript_bottom_min,
    superscript_baseline_drop_max,
    sub_superscript_gap_min,
    superscript_bottom_max_with_subscript,
    space_after_script,
    lower_limit_gap_min,
    lower_limit_baseline_drop_min,
    upper_limit_gap_min,
    upper_limit_baseline_rise_min,
    fraction_numerator_shift_up,
    fraction_numerator_display_style_shift_up,
    fraction_denominator_shift_down,
    fraction_denominator_display_style_shift_down,
    fraction_numerator_gap_min,
    fraction_num_display_style_gap_min,
    fraction_denominator_gap_min,
    fraction_denom_display_style_gap_min,
    stack_gap_min,
    stack_display_style_gap_min,
    stack_top_shift_up,
    stack_top_display_style_shift_up,
    stack_bottom_shift_down,
    stack_bottom_display_style_shift_down,
);

impl Reference {
    pub fn read(env: &PreparedFontEnvironment, face: FaceIdentity) -> Result<Self> {
        let nominal = env.face_metrics(face)?;
        Ok(env.inspect_face(face, |font| {
            let constants = font.tables().math.and_then(|m| m.constants);
            let x_height = font.x_height().filter(|&v| v > 0).or_else(|| {
                font.glyph_bounding_box(font.glyph_index('x')?)
                    .map(|b| b.y_max)
                    .filter(|&v| v > 0)
            });
            let axis = constants
                .map(|c| Q::Small(c.axis_height().value.into(), 1))
                .or_else(|| x_height.map(|v| Q::Small(v.into(), 2)));
            Self {
                face,
                nominal,
                upem: font.units_per_em(),
                script: constants.map_or(71, |c| c.script_percent_scale_down()),
                nested: constants.map_or(0, |c| c.script_script_percent_scale_down()),
                axis,
                thickness: constants
                    .map(|c| c.fraction_rule_thickness().value)
                    .or_else(|| font.underline_metrics().map(|m| m.thickness))
                    .filter(|&v| v > 0),
                operator_min: constants.map_or(0, |c| c.display_operator_min_height()),
                delimiter_min: constants.map_or(0, |c| c.delimited_sub_formula_min_height()),
                raise: constants.map_or(60, |c| c.radical_degree_bottom_raise_percent()),
                values: constants.map(Values::from),
            }
        })?)
    }

    pub fn factor(&self, level: Level) -> Result<Q> {
        let percent = match level {
            Level::Inline | Level::Display => 100,
            Level::Script => self.script,
            Level::ScriptScript if self.values.is_none() => return Ok(Q::Small(5041, 10000)),
            Level::ScriptScript => self.nested,
        };
        if !(1..=100).contains(&percent) {
            return Err(self.error("invalid script percentage"));
        }
        Q::new(percent.into(), 100)
    }

    pub fn error(&self, what: &str) -> TextPlanError {
        Error::Render(format!("math {what} for reference face {:?}", self.face).into()).into()
    }

    pub fn default_rule(&self, scale: FontScale<'_>, what: &str) -> Result<Q> {
        let thickness = self.thickness.ok_or_else(|| self.error(what))?;
        text::scale_design(i64::from(thickness), scale, self.upem)
    }

    pub fn dimension(
        &self,
        scale: FontScale<'_>,
        value: impl FnOnce(&Values) -> i16,
        fallback: &Q,
    ) -> Result<i64> {
        let distance = if let Some(constants) = &self.values {
            text::scale_design(i64::from(value(constants)), scale, self.upem)?
        } else {
            text::scale_design(1, scale, 1)?.multiply(fallback)?
        };
        distance.nearest_even_i64("math constant")
    }
}

type KernTable = Vec<(Option<i16>, i16)>;

#[derive(Default)]
pub(super) struct Attachment {
    pub italic: i16,
    pub accent: Option<i16>,
    // Left/right, then bottom/top. Final interval has no upper threshold.
    kern: [[KernTable; 2]; 2],
}

impl Attachment {
    pub(super) fn simple_script_spacing(&self) -> bool {
        self.italic >= 0 && self.kern.iter().flatten().all(Vec::is_empty)
    }

    pub fn read(env: &PreparedFontEnvironment, face: FaceIdentity, glyph: u16) -> Result<Self> {
        env.inspect_face(face, |font| Self::from_font(font, face, glyph))?
    }
    pub fn from_font(font: &ttf_parser::Face<'_>, face: FaceIdentity, glyph: u16) -> Result<Self> {
        let Some(info) = font.tables().math.and_then(|m| m.glyph_info) else {
            return Ok(Self::default());
        };
        let gid = GlyphId(glyph);
        let italic = info
            .italic_corrections
            .and_then(|v| v.get(gid))
            .map_or(0, |v| v.value);
        let accent = info
            .top_accent_attachments
            .and_then(|v| v.get(gid))
            .map(|v| v.value);
        let mut result = Self {
            italic,
            accent,
            ..Self::default()
        };
        if let Some(k) = info.kern_infos.and_then(|v| v.get(gid)) {
            for (pairs, entries) in result
                .kern
                .iter_mut()
                .zip([[k.bottom_left, k.top_left], [k.bottom_right, k.top_right]])
            {
                for (values, table) in pairs.iter_mut().zip(entries) {
                    if let Some(table) = table {
                        for i in 0..=table.count() {
                            let height = table.height(i).map(|v| v.value);
                            let amount = table.kern(i).ok_or_else(|| {
                                Error::Render(
                                    format!("invalid math kern in {face:?}, glyph {glyph}").into(),
                                )
                            })?;
                            push(values, (height, amount.value))?;
                        }
                    }
                }
            }
        }
        Ok(result)
    }

    pub fn kern(
        &self,
        right: bool,
        top: bool,
        height: i64,
        scale: FontScale<'_>,
        upem: u16,
    ) -> Result<Q> {
        for &(limit, amount) in &self.kern[usize::from(right)][usize::from(top)] {
            if let Some(limit) = limit {
                let boundary = text::scale_design(i64::from(limit), scale, upem)?
                    .ceil_i64("math kern threshold")?;
                if height >= boundary {
                    continue;
                }
            }
            return text::scale_design(i64::from(amount), scale, upem);
        }
        Ok(Q::ZERO)
    }
}
