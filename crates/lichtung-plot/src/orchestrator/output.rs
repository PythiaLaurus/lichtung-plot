//! Plot terminal output rendering.

use std::path::Path;

use crate::builder::Plot;
use crate::{Error, Output};

impl<K: crate::kind::Marker> Plot<K> {
    /// Prepare and freeze one complete scene without creating an output file.
    ///
    /// Subsequent publication of the returned snapshot never repeats scientific
    /// preparation, numeric callbacks, or layout.
    pub fn render(&self) -> Result<Output, Error> {
        Ok(Output::new(super::render_scene(
            super::root::RootSource::Plot(self.description()),
        )?))
    }

    /// Borrow this configuration, render once and publish an outlined SVG.
    /// Each call performs a new render and returns a reusable frozen output.
    /// The output filename is completed with `.svg` after conversion.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.render()?.svg(path)
    }

    /// Render once, publish SVG with selectable text, and return a reusable output.
    /// The output filename is completed with `.svg` after rendering.
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.render()?.svg_preserve_text(path)
    }

    /// Render once, publish a balanced 300-DPI PNG, and return a reusable output.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.render()?.png(path)
    }

    /// Render once, publish a balanced source-sized PNG without density metadata.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.render()?.png_preview(path)
    }

    /// Render once and publish a PNG using the exact caller-provided options.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PngOptions,
    ) -> Result<Output, Error> {
        self.render()?.png_with_options(path, options)
    }
}
