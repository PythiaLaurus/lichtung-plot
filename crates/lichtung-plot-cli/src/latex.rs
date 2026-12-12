//! Author-invoked, offline producer of fixed inline formula graphics.

mod raster;
mod tex;

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use lichtung_plot::FormulaBox;

/// Typeset an author's LaTeX with local Tectonic 0.15.0 and Ghostscript 10.
///
/// Only [`math`](Self::math) launches processes. Supply trusted source and local
/// tools; the restricted tool modes are not a sandbox. Prepopulate Tectonic's
/// cache (including packages and fonts) independently. No resources are fetched.
///
/// ```no_run
/// use lichtung_plot::{Text, TextRun};
/// use lichtung_plot_cli::LocalLatex;
///
/// let tex = LocalLatex::default().preamble(r"\usepackage{amsmath}");
/// let fraction = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", 16.0)?;
/// let label = Text::runs(vec![TextRun::formula(fraction)
///     .alt_text("x sub i equals alpha over the square root of one plus t squared")]);
/// # Ok::<(), lichtung_plot_cli::LocalLatexError>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct LocalLatex {
    preamble: String,
    tectonic: PathBuf,
    ghostscript: PathBuf,
}

impl Default for LocalLatex {
    fn default() -> Self {
        Self {
            preamble: String::new(),
            tectonic: "tectonic".into(),
            ghostscript: "gs".into(),
        }
    }
}

impl LocalLatex {
    /// Replace the LaTeX preamble after `\documentclass[10pt]{article}`.
    pub fn preamble(mut self, preamble: impl Into<String>) -> Self {
        self.preamble = preamble.into();
        self
    }

    /// Select a local executable by path or PATH name (default `tectonic`).
    pub fn tectonic(mut self, executable: impl Into<PathBuf>) -> Self {
        self.tectonic = executable.into();
        self
    }

    /// Select a local executable by path or PATH name (default `gs`).
    pub fn ghostscript(mut self, executable: impl Into<PathBuf>) -> Self {
        self.ghostscript = executable.into();
        self
    }

    /// Typeset one inline math body (without `$` delimiters) exactly once.
    ///
    /// `size_px` is the CSS pixel size of the nominal 10 TeX pt em. This
    /// scales the finished box, not the optical design. The returned graphic
    /// owns a transparent 720 dpi PNG at the original TeX size. Its viewport
    /// need not include the pen or trailing space. Only color stack specials
    /// are supported in the formula. No multi-pass references or extra pages.
    /// Preparation allows 64 MiB per guarded RGBA8 crop (16,777,216 pixels
    /// at four bytes each). Larger crops return [`LocalLatexError::Core`]
    /// with a `BudgetExceeded` diagnostic before PNG rasterization.
    pub fn math(&self, source: &str, size_px: f64) -> Result<FormulaBox, LocalLatexError> {
        if source.trim().is_empty() || source.contains('\0') || self.preamble.contains('\0') {
            return Err(LocalLatexError::Input(
                "expected a nonempty math body and NUL-free source and preamble",
            ));
        }
        if !size_px.is_finite() || size_px <= 0. {
            return Err(LocalLatexError::Input(
                "size_px must be finite and positive",
            ));
        }
        let dir = tempfile::tempdir()?;
        let tex = Tool::new(&self.tectonic, dir.path(), Engine::Tectonic)?;
        let [advance, ascent, descent] = tex::compile(&tex, &self.preamble, source)?;
        let gs = Tool::new(&self.ghostscript, dir.path(), Engine::Ghostscript)?;
        let px_per_pt = size_px / 10.;
        let (asset, viewport) = raster::convert(&gs, px_per_pt * (72.27 / 72.))?;
        Ok(FormulaBox::with_metrics(
            asset,
            advance * px_per_pt,
            ascent * px_per_pt,
            descent * px_per_pt,
            viewport,
        )?)
    }
}

/// A failure while preparing an external formula, before native layout.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LocalLatexError {
    /// Invalid author input before invoking the tools.
    #[error("LocalLatex input: {0}")]
    Input(&'static str),
    /// Cannot prepare the working directory or input file.
    #[error("LocalLatex working files: {0}")]
    Io(#[from] std::io::Error),
    /// The named tool was unavailable, failed, or returned unreliable output.
    #[error("LocalLatex {tool} ({program:?}): {detail}")]
    Tool {
        tool: String,
        program: PathBuf,
        detail: String,
    },
    /// Native preparation or geometry failure, retaining the original diagnostic.
    #[error("LocalLatex: {0}")]
    Core(#[from] lichtung_plot::Error),
}

#[derive(Clone, Copy)]
enum Engine {
    Tectonic,
    Ghostscript,
}

struct Tool<'a> {
    program: PathBuf,
    dir: &'a Path,
    name: String,
}

impl<'a> Tool<'a> {
    fn new(program: &Path, dir: &'a Path, engine: Engine) -> Result<Self, LocalLatexError> {
        let program = if program.components().count() > 1 {
            std::path::absolute(program)?
        } else {
            program.to_owned()
        };
        let (name, required) = match engine {
            Engine::Tectonic => ("Tectonic", "0.15.0"),
            Engine::Ghostscript => ("Ghostscript", "10"),
        };
        let mut tool = Self {
            program,
            dir,
            name: name.into(),
        };
        let output = tool.run(&["--version"])?;
        let version = String::from_utf8_lossy(&output.stdout);
        // Tectonic 0.15.0 can concatenate both CLI version banners.
        let version = version.trim().rsplit(' ').next().unwrap_or_default();
        let supported = match engine {
            Engine::Tectonic => version == required,
            Engine::Ghostscript => version.split('.').next() == Some(required),
        };
        if !output.status.success() || !supported {
            return Err(tool.error(format!(
                "expected {name} {required}; {}",
                diagnostics(&output)
            )));
        }
        tool.name = format!("{name} {version}");
        Ok(tool)
    }

    fn run(&self, args: &[&str]) -> Result<Output, LocalLatexError> {
        Command::new(&self.program)
            .current_dir(self.dir)
            .env_remove("GS_OPTIONS")
            .args(args)
            .output()
            .map_err(|err| self.error(format!("could not execute: {err}")))
    }

    fn error(&self, detail: impl std::fmt::Display) -> LocalLatexError {
        LocalLatexError::Tool {
            tool: self.name.clone(),
            program: self.program.clone(),
            detail: detail.to_string(),
        }
    }
}

fn diagnostics(output: &Output) -> String {
    format!(
        "{}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    )
}
