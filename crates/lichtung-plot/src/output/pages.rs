//! Ordered publication pages captured independently of their source owners.

use std::sync::Arc;

use crate::{
    composition::{Composite, CompositionSource, DeclaredContent, FixedSource},
    kind::Marker,
    operation::{self, OperationOptions},
    recipe::RecipeFigure,
    Canvas, Error, Faceted, Output, Plot, Result, Text,
};

/// An owned native declaration or an already frozen page.
#[derive(Clone)]
pub struct PageSnapshot {
    pub(crate) name: Option<String>,
    pub(crate) source: Arc<CompositionSource>,
}

impl PageSnapshot {
    /// The occurrence's original local name, when one was declared.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Prepare just this occurrence, reusing an already frozen page.
    pub fn render(&self) -> Result<Output> {
        self.render_with_operation(&OperationOptions::default())
    }

    /// Prepare this occurrence under the caller's cancellation scope.
    pub fn render_with_operation(&self, options: &OperationOptions) -> Result<Output> {
        operation::run(options, || self.freeze())
    }

    pub(crate) fn new(name: Option<String>, source: CompositionSource) -> Result<Self> {
        match &source.0 {
            DeclaredContent::Plot(_)
            | DeclaredContent::Canvas(_)
            | DeclaredContent::Faceted(_)
            | DeclaredContent::Fixed(FixedSource::Frozen { .. }) => Ok(Self {
                name,
                source: Arc::new(source),
            }),
            _ => Err(Error::Data(
                "a page requires a Plot, Canvas, Faceted, Output or Composite".into(),
            )),
        }
    }

    fn freeze(&self) -> Result<Output> {
        match &self.source.0 {
            DeclaredContent::Plot(plot) => Ok(Output::new(crate::orchestrator::render_scene(
                crate::orchestrator::root::RootSource::Plot(plot),
            )?)),
            DeclaredContent::Canvas(canvas) => canvas.freeze(),
            DeclaredContent::Faceted(root) => root.canvas.freeze(),
            DeclaredContent::Fixed(FixedSource::Frozen { output, .. }) => Ok(output.clone()),
            _ => unreachable!("validated page snapshot"),
        }
    }
}

/// An occurrence address. A numeric string is a name, never an index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemSelector {
    /// Exact local name.
    Name(String),
    /// Zero-based occurrence position.
    Index(usize),
}

impl From<usize> for ItemSelector {
    fn from(index: usize) -> Self {
        Self::Index(index)
    }
}
impl From<String> for ItemSelector {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}
impl From<&str> for ItemSelector {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl ItemSelector {
    pub(crate) fn page_index<'a>(
        &self,
        names: impl ExactSizeIterator<Item = Option<&'a str>>,
    ) -> Result<usize> {
        self.item_index(names, "page")
    }

    pub(crate) fn item_index<'a>(
        &self,
        mut names: impl ExactSizeIterator<Item = Option<&'a str>>,
        kind: &str,
    ) -> Result<usize> {
        match self {
            Self::Index(index) if *index < names.len() => Ok(*index),
            Self::Index(index) => Err(Error::Data(
                format!("{kind}s.items: index {index} outside 0..{}", names.len()).into(),
            )),
            Self::Name(name) => names.position(|n| n == Some(name.as_str())).ok_or_else(|| {
                Error::Data(format!("{kind}s.items: unknown {kind} name {name:?}").into())
            }),
        }
    }
}

/// A single figure that can be captured for an ordered publication.
///
/// Implementations retain only the native configuration or frozen output.
/// A source adapter can delegate to its underlying plot.
pub trait PageSource {
    /// Capture the current page without preparing its layout.
    fn snapshot_page(&self) -> Result<PageSnapshot>;
}

impl PageSource for PageSnapshot {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        // Names address occurrences in the original collection.
        Ok(Self {
            name: None,
            source: Arc::clone(&self.source),
        })
    }
}

impl<S: PageSource + ?Sized> PageSource for &S {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        S::snapshot_page(*self)
    }
}

impl<K: Marker> PageSource for Plot<K> {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, self.into())
    }
}

impl PageSource for Canvas {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, self.into())
    }
}

impl PageSource for Faceted {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, self.into())
    }
}

impl PageSource for RecipeFigure {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, CompositionSource::try_from(self)?)
    }
}

impl PageSource for Output {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, self.into())
    }
}

impl PageSource for Composite {
    fn snapshot_page(&self) -> Result<PageSnapshot> {
        PageSnapshot::new(None, self.into())
    }
}

/// A flat document outline entry targeting a particular page occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfBookmark {
    page: usize,
    title: Text,
    logical_title: String,
}

impl PdfBookmark {
    /// Zero-based position in publication order.
    pub const fn page(&self) -> usize {
        self.page
    }

    /// Original author declaration, including styles and descriptions.
    pub const fn title(&self) -> &Text {
        &self.title
    }

    /// Validated Unicode reading, independent of fonts and page layout.
    pub fn logical_title(&self) -> &str {
        &self.logical_title
    }
}

/// A nonempty sequence of independent pages, in publication order.
///
/// Each occurrence retains its own configuration and size. Later edits to
/// a source do not affect the collection. Existing outputs share their scenes.
#[derive(Clone)]
pub struct Pages {
    pub(crate) pages: Vec<PageSnapshot>,
    bookmarks: Vec<PdfBookmark>,
}

impl Pages {
    /// Capture mixed figure types, counting each whole canvas as one page.
    pub fn new(figures: &[&dyn PageSource]) -> Result<Self> {
        Self::from_figures(figures.iter().copied())
    }

    /// Capture an ordered iterator of owned or borrowed figures.
    pub fn from_figures(figures: impl IntoIterator<Item = impl PageSource>) -> Result<Self> {
        let pages = figures
            .into_iter()
            .enumerate()
            .map(|(index, figure)| at_page(index, figure.snapshot_page()))
            .collect::<Result<Vec<_>>>()?;
        Self::from_snapshots(pages)
    }

    pub(crate) fn from_snapshots(pages: Vec<PageSnapshot>) -> Result<Self> {
        if pages.is_empty() {
            return Err(Error::Data(
                "a publication requires at least one page".into(),
            ));
        }
        Ok(Self {
            pages,
            bookmarks: Vec::new(),
        })
    }

    /// Return the captured occurrences in document order.
    pub fn snapshots(&self) -> &[PageSnapshot] {
        &self.pages
    }

    /// Resolve an occurrence by exact name or zero-based index.
    pub fn page_index(&self, selector: impl Into<ItemSelector>) -> Result<usize> {
        selector
            .into()
            .page_index(self.pages.iter().map(|p| p.name.as_deref()))
    }

    /// Borrow the declaration at an occurrence index or exact local name.
    pub fn page(&self, selector: impl Into<ItemSelector>) -> Result<&PageSnapshot> {
        Ok(&self.pages[self.page_index(selector)?])
    }

    /// Replace only this occurrence's content, preserving its name and bookmarks.
    pub fn replace(
        mut self,
        selector: impl Into<ItemSelector>,
        figure: impl PageSource,
    ) -> Result<Self> {
        let index = self.page_index(selector)?;
        self.pages[index].source = at_page(index, figure.snapshot_page())?.source;
        Ok(self)
    }

    /// Append a bookmark in declaration order. Repeated destinations are allowed.
    pub fn bookmark(mut self, page: usize, title: impl Into<Text>) -> Result<Self> {
        if page >= self.pages.len() {
            return Err(Error::Data(
                format!("bookmark page {page} outside 0..{}", self.pages.len()).into(),
            ));
        }
        let title = title.into();
        let logical_title = title
            .semantic_text()
            .map_err(|e| e.with_prefix(&format!("bookmark on page index {page}")))?;
        Text::validate_plain_content(&logical_title, "bookmark title")?;
        self.bookmarks.push(PdfBookmark {
            page,
            title,
            logical_title,
        });
        Ok(self)
    }

    /// Inspect the ordered outline without preparing any page.
    pub fn bookmarks(&self) -> &[PdfBookmark] {
        &self.bookmarks
    }

    /// Remove the outline requirement for future publications.
    #[must_use]
    pub fn clear_bookmarks(mut self) -> Self {
        self.bookmarks.clear();
        self
    }

    /// Prepare every page in order, preserving repeated occurrences.
    pub fn render(&self) -> Result<Vec<Output>> {
        self.render_with_operation(&OperationOptions::default())
    }

    /// Prepare all pages under the same cancellation scope.
    pub fn render_with_operation(&self, options: &OperationOptions) -> Result<Vec<Output>> {
        operation::run(options, || self.freeze())
    }

    pub(super) fn raster_defaults(&self) -> impl Iterator<Item = super::PngSizing> + '_ {
        self.pages.iter().map(|page| match &page.source.0 {
            DeclaredContent::Fixed(FixedSource::Frozen {
                output,
                composite: true,
                ..
            }) if output
                .scene()
                .composition()
                .is_some_and(crate::composition::FrozenComposition::is_flat_base) =>
            {
                super::PngSizing::Source
            }
            _ => super::PngOptions::default().sizing,
        })
    }

    pub(super) fn freeze(&self) -> Result<Vec<Output>> {
        self.map_pages(|_, _, page| Ok(page))
    }

    pub(crate) fn map_pages<T>(
        &self,
        mut consume: impl FnMut(usize, Option<&str>, Output) -> Result<T>,
    ) -> Result<Vec<T>> {
        crate::data::source::collect_source(self.pages.iter().enumerate().map(|(index, page)| {
            operation::checkpoint()?;
            at_page(
                index,
                page.freeze()
                    .and_then(|output| consume(index, page.name(), output)),
            )
        }))
    }
}

fn at_page<T>(index: usize, result: Result<T>) -> Result<T> {
    result.map_err(|error| error.with_prefix(&format!("page {}", index + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::CANVAS_SCENE_RENDER_CALLS, layout::FacetLayout, NumericValues, Theme};

    #[test]
    fn mixed_pages_capture_before_edits_and_reuse_frozen_scenes() -> Result<()> {
        let plot = Plot::scatter(
            NumericValues::new("x", [0., 1.]),
            NumericValues::new("y", [1., 0.]),
        )
        .size(640, 400);
        let canvas = Canvas::grid(1, 1)?
            .reserve(0, 0, (20., 20.))?
            .size(320, 200);
        let faceted = Plot::facet_series([("A", &plot)], FacetLayout::row())?.size(700, 480);
        let recipe = RecipeFigure::Scatter(plot.clone().size(600, 400));
        let output = canvas.render()?;
        let composite = output.compose([])?;
        let before = CANVAS_SCENE_RENDER_CALLS.get();
        let pages = Pages::new(&[
            &plot, &canvas, &plot, &faceted, &recipe, &output, &composite,
        ])?;
        assert_eq!(CANVAS_SCENE_RENDER_CALLS.get(), before);
        let changed = plot.size(800, 600);
        let mut previous = std::sync::Weak::new();
        let spec = crate::output::PublicationSpec::custom(89.)?.without_sampling();
        let reports = pages.map_pages(|i, _, page| {
            assert!(previous.upgrade().is_none());
            // The last two occurrences are supplied frozen and remain owned by the caller.
            if i < 5 {
                previous = page.weak_scene();
            }
            page.publication_report_inner(spec)
        })?;
        let rendered = pages.render()?;
        assert_eq!(reports.len(), rendered.len());
        for (page, report) in rendered.iter().zip(reports) {
            assert_eq!(report, page.publication_report(spec)?);
        }
        assert_eq!(
            rendered.iter().map(Output::width).collect::<Vec<_>>(),
            [640., 320., 640., 700., 600., 320., 320.]
        );
        assert!(std::ptr::eq(rendered[5].scene(), output.scene()));
        assert!(std::ptr::eq(
            rendered[6].scene(),
            composite.output().scene()
        ));
        let later = Pages::from_figures([changed])?.render()?;
        assert_eq!(later.iter().map(Output::width).collect::<Vec<_>>(), [800.]);
        Ok(())
    }

    #[test]
    fn capture_rejects_non_pages_and_defers_layout_until_render() -> Result<()> {
        assert!(Pages::new(&[]).is_err());
        let theme = RecipeFigure::Theme(Box::new(Theme::publication()));
        assert!(Pages::new(&[&theme]).is_err());
        let canvas = Canvas::grid(1, 1)?.reserve(0, 0, (20., 20.))?;
        let figures = [canvas.clone().size(320, 200), canvas.size(0, 0)];
        let pages = Pages::from_figures(figures.iter())?;
        let token = crate::operation::CancelToken::new();
        token.cancel();
        let options = OperationOptions::default().cancellation(token);
        assert!(matches!(
            pages.render_with_operation(&options),
            Err(Error::Cancelled)
        ));
        let before = CANVAS_SCENE_RENDER_CALLS.get();
        assert!(matches!(pages.render(), Err(error) if error.to_string().contains("page 2")));
        assert_eq!(CANVAS_SCENE_RENDER_CALLS.get(), before + 2);
        Ok(())
    }
}
