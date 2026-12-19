//! Flat document outlines refer to actual page objects, including repeats.
use super::{count, operation, writer::TextStr, Document, PdfBookmark, Ref, Result};

impl Document {
    pub(super) fn outline(
        &mut self,
        root: Ref,
        marks: &[PdfBookmark],
        pages: &[Ref],
    ) -> Result<()> {
        let total = count(marks.len())?;
        let first = self.id()?;
        let mut current = first;
        let mut previous = None;
        for (index, mark) in marks.iter().enumerate() {
            operation::checkpoint()?;
            let next = (index + 1 < marks.len()).then(|| self.id()).transpose()?;
            let mut item = self.pdf.outline_item(current);
            item.parent(root).title(TextStr(mark.logical_title()));
            item.dest().page(pages[mark.page()]).fit();
            if let Some(id) = previous {
                item.prev(id);
            }
            if let Some(id) = next {
                item.next(id);
                previous = Some(current);
                current = id;
            }
        }
        self.pdf
            .outline(root)
            .first(first)
            .last(current)
            .count(total);
        Ok(())
    }
}
