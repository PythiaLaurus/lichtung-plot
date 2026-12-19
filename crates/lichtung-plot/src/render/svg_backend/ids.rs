//! External anchors are derived only from explicit declarations at paint time.
use std::{cell::RefCell, collections::HashMap, fmt::Write};

use super::{EscapedAttribute, SvgSink};
use crate::{recipe::codec::Encode, render::backend::Declaration, Error, Result};

#[derive(Default)]
pub(crate) struct Anchors(RefCell<HashMap<String, usize>>);

impl Anchors {
    pub(super) fn emit(
        &self,
        output: &mut impl SvgSink,
        owner: Option<&Declaration>,
    ) -> Result<()> {
        let Some(owner) = owner else {
            let _ = output.write_str("</g>");
            return output.check();
        };
        crate::operation::checkpoint()?;
        if owner.name.chars().any(
            |c| matches!(c,'\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}'),
        ) {
            return Err(Error::Data(
                "emit_element_ids requires element names representable in XML".into(),
            ));
        }
        // PanelPath and LayerSlot already have stable, typed recipe encodings.
        // Hex escapes include the separators themselves to keep the ID reversible.
        let mut id = String::from("lichtung-");
        for part in [
            owner.panel.encode().to_string(),
            owner.layer.encode().to_string(),
            owner.ordinal.encode().to_string(),
            owner.name.to_string(),
        ] {
            id.push('-');
            for byte in part.bytes() {
                if byte.is_ascii_alphanumeric() {
                    id.push(char::from(byte));
                } else {
                    let _ = write!(id, "_{byte:02x}");
                }
            }
        }
        let mut seen = self.0.borrow_mut();
        let fragment = seen.entry(id.clone()).or_default();
        if *fragment == 0 {
            let _ = write!(
                output,
                "<g id=\"{id}\" data-lichtung-name=\"{}\">",
                EscapedAttribute(&owner.name)
            );
        } else {
            let _ = write!(
                output,
                "<g id=\"{id}-part-{fragment}\" data-lichtung-fragment-of=\"{id}\">"
            );
        }
        *fragment += 1;
        output.check()
    }
}
