//! In-memory ZIP for publication devices. Callers own the member layout
//! and order. Only generated relative names reach the central directory.
use std::{
    collections::BTreeSet,
    io::{Cursor, Write},
    sync::Arc,
};

use crate::{operation, Error, Result};
use zip::{result::ZipError, write::FileOptions, CompressionMethod, DateTime, ZipWriter};

pub(super) struct Package {
    writer: ZipWriter<Cursor<Vec<u8>>>,
    names: BTreeSet<String>,
    label: &'static str,
}

fn failure(label: &str, error: ZipError) -> Error {
    match error {
        ZipError::Io(cause) => Error::Io(cause),
        other => Error::Render(format!("{label}: {other}").into()),
    }
}

impl Package {
    pub(super) fn new(label: &'static str) -> Self {
        Self {
            writer: ZipWriter::new(Cursor::new(Vec::new())),
            names: BTreeSet::new(),
            label,
        }
    }

    pub(super) fn member(
        &mut self,
        name: &str,
        bytes: &[u8],
        compression: CompressionMethod,
    ) -> Result<()> {
        if name.contains(['\\', ':', '\0'])
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
            || !self.names.insert(name.to_owned())
        {
            return Err(Error::Render(
                format!("{}: unsafe or duplicate ZIP member {name:?}", self.label).into(),
            ));
        }
        operation::checkpoint()?;
        let options = FileOptions::default()
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644)
            .large_file(bytes.len() >= u32::MAX as usize)
            .compression_method(compression);
        self.writer
            .start_file(name, options)
            .map_err(|error| failure(self.label, error))?;
        for chunk in bytes.chunks(64 * 1024) {
            operation::checkpoint()?;
            self.writer.write_all(chunk)?;
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Arc<[u8]>> {
        operation::checkpoint()?;
        let bytes = self
            .writer
            .finish()
            .map_err(|error| failure(self.label, error))?;
        operation::checkpoint()?;
        Ok(bytes.into_inner().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pgf_and_image_archives_reject_ambiguous_members() -> Result<()> {
        let mut package = Package::new("test");
        let member = "resources/asset-1.png";
        package.member(member, b"first", CompressionMethod::Stored)?;
        for invalid in [member, "../escape", "/absolute", "a//b", "C:/bad", r"a\b"] {
            assert!(package
                .member(invalid, b"other", CompressionMethod::Stored)
                .is_err());
        }
        let bytes = package.finish()?;
        let zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(zip.file_names().collect::<Vec<_>>(), [member]);
        Ok(())
    }
}
