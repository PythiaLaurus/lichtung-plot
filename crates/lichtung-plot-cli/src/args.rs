//! Argument handling shared by the actual commands.

use std::{collections::VecDeque, ffi::OsString, fmt::Display, path::PathBuf, str::FromStr};

use super::{usage, Result};

pub(super) struct Arguments {
    remaining: VecDeque<OsString>,
    attached: Option<OsString>,
}

impl Arguments {
    pub(super) fn new(arguments: Vec<OsString>) -> Self {
        Self {
            remaining: arguments.into(),
            attached: None,
        }
    }

    pub(super) fn next_word(&mut self) -> Result<Option<String>> {
        let Some(value) = self.literal_word()? else {
            return Ok(None);
        };
        if let Some((flag, operand)) = value
            .split_once('=')
            .filter(|(flag, _)| flag.starts_with("--"))
        {
            self.attached = Some(operand.into());
            return Ok(Some(flag.to_owned()));
        }
        Ok(Some(value))
    }

    pub(super) fn literal_word(&mut self) -> Result<Option<String>> {
        if self.attached.is_some() {
            return Err(usage("option does not accept an attached argument"));
        }
        self.remaining
            .pop_front()
            .map(|value| {
                value
                    .into_string()
                    .map_err(|_| usage("command options require Unicode"))
            })
            .transpose()
    }

    pub(super) fn help(&mut self) -> Result<bool> {
        if self
            .remaining
            .front()
            .is_some_and(|item| item == "--help" || item == "-h")
        {
            self.remaining.pop_front();
            self.finish()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn required(&mut self, label: &str) -> Result<OsString> {
        if let Some(value) = self.attached.take() {
            return Ok(value);
        }
        let value = self
            .remaining
            .pop_front()
            .ok_or_else(|| usage(format!("{label} requires an argument")))?;
        if value.as_encoded_bytes().starts_with(b"--") || value == "-o" || value == "-h" {
            return Err(usage(format!("{label} requires an argument")));
        }
        Ok(value)
    }

    pub(super) fn text(&mut self, label: &str) -> Result<String> {
        self.required(label)?
            .into_string()
            .map_err(|_| usage(format!("{label} requires Unicode text")))
    }

    pub(super) fn path(&mut self, label: &str) -> Result<PathBuf> {
        let path = PathBuf::from(self.required(label)?);
        if path.as_os_str().is_empty() {
            return Err(usage(format!("{label} requires a nonempty local path")));
        }
        Ok(path)
    }

    pub(super) fn value<T>(&mut self, label: &str) -> Result<T>
    where
        T: FromStr,
        T::Err: Display,
    {
        let text = self.text(label)?;
        text.parse()
            .map_err(|error| usage(format!("{label}: {error}")))
    }

    pub(super) fn finish(&self) -> Result<()> {
        if self.attached.is_some() {
            return Err(usage("option does not accept an attached argument"));
        }
        if let Some(value) = self.remaining.front() {
            return Err(usage(format!("unexpected argument {}", value.display())));
        }
        Ok(())
    }
}

pub(super) fn once<T>(slot: &mut Option<T>, value: T, label: &str) -> Result<()> {
    if slot.is_some() {
        return Err(usage(format!(
            "{label} was specified more than once or conflicts with an earlier option"
        )));
    }
    *slot = Some(value);
    Ok(())
}

pub(super) fn flag(slot: &mut bool, label: &str) -> Result<()> {
    if *slot {
        return Err(usage(format!("{label} was specified more than once")));
    }
    *slot = true;
    Ok(())
}
