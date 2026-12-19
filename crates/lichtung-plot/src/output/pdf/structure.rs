//! Connect semantic nodes to their own marked content in the page or a form.
//! An MCID is local to its stream. The reverse number tree therefore uses a
//! different StructParents key for each form, even when two forms share a page.
use super::writer::{types::StructRole, Content, TextStr};
use super::{allocate, count, operation, Document, Error, Name, Ref, Result};

pub(super) struct Structure {
    pub root: Ref,
    document: Ref,
    pages: Vec<Ref>,
    parents: Vec<Vec<Ref>>,
}

impl Structure {
    pub(super) fn new(next: &mut i32) -> Result<Self> {
        Ok(Self {
            root: allocate(next)?,
            document: allocate(next)?,
            pages: Vec::new(),
            parents: Vec::new(),
        })
    }

    pub(super) fn write(self, doc: &mut Document) -> Result<()> {
        let tree = doc.id()?;
        {
            let mut root = doc.pdf.indirect(self.root).dict();
            root.pair(Name(b"Type"), Name(b"StructTreeRoot"))
                .pair(Name(b"K"), self.document)
                .pair(Name(b"ParentTree"), tree)
                .pair(Name(b"ParentTreeNextKey"), count(self.parents.len())?);
        }
        {
            let mut document = doc.pdf.struct_element(self.document);
            document.kind(StructRole::Document).parent(self.root);
            let mut kids = document.children();
            for page in self.pages {
                kids.struct_element(page);
            }
        }
        let mut index = doc.pdf.indirect(tree).dict();
        let mut numbers = index.insert(Name(b"Nums")).array();
        for (i, parents) in self.parents.into_iter().enumerate() {
            operation::checkpoint()?;
            numbers.item(count(i)?).push().array().items(parents);
        }
        Ok(())
    }

    fn stream(&mut self) -> Result<i32> {
        let key = count(self.parents.len())?;
        self.parents.push(Vec::new());
        Ok(key)
    }
}

enum Child {
    Node(Ref),
    Mark { stream: Option<Ref>, id: i32 },
}

struct Element {
    id: Ref,
    parent: Ref,
    role: StructRole,
    title: Option<String>,
    alt: Option<String>,
    actual: Option<String>,
    cell: Option<Cell>,
    children: Vec<Child>,
}

pub(super) struct PageTags {
    page: Ref,
    nodes: Vec<Element>,
    owners: Vec<Option<usize>>,
}

impl PageTags {
    fn add(
        &mut self,
        next: &mut i32,
        tree: &mut Structure,
        parent: Option<usize>,
        role: StructRole,
    ) -> Result<usize> {
        let id = allocate(next)?;
        let parent = if let Some(parent) = parent {
            let node = self
                .nodes
                .get_mut(parent)
                .ok_or_else(|| Error::Render("unknown parent in the page structure".into()))?;
            node.children.push(Child::Node(id));
            node.id
        } else {
            tree.pages.push(id);
            tree.document
        };
        let index = self.nodes.len();
        self.nodes.push(Element {
            id,
            parent,
            role,
            title: None,
            alt: None,
            actual: None,
            cell: None,
            children: Vec::new(),
        });
        Ok(index)
    }

    pub(super) fn write(self, doc: &mut Document) -> Result<()> {
        for node in self.nodes {
            operation::checkpoint()?;
            let mut item = doc.pdf.struct_element(node.id);
            item.parent(node.parent).kind(node.role).page(self.page);
            if let Some(text) = &node.title {
                item.title(TextStr(text));
            }
            if let Some(text) = &node.alt {
                item.alt(TextStr(text));
            }
            if let Some(text) = &node.actual {
                // A structure replacement applies to every linked MCID in
                // some readers. Embedded runs already carry the selectable
                // text; retain the semantic label without replacing them.
                if doc.fonts.is_some() {
                    item.title(TextStr(text));
                } else {
                    item.actual_text(TextStr(text));
                }
            }
            if let Some(cell) = node.cell {
                let mut attr = item.insert(Name(b"A")).dict();
                attr.pair(Name(b"O"), Name(b"Table"));
                if let Some(scope) = cell.scope {
                    attr.pair(Name(b"Scope"), scope);
                }
                if cell.span[0] > 1 {
                    attr.pair(Name(b"RowSpan"), count(cell.span[0])?);
                }
                if cell.span[1] > 1 {
                    attr.pair(Name(b"ColSpan"), count(cell.span[1])?);
                }
            }
            if !node.children.is_empty() {
                let mut kids = item.children();
                for child in node.children {
                    match child {
                        Child::Node(id) => {
                            kids.struct_element(id);
                        }
                        Child::Mark { stream: None, id } => {
                            kids.marked_content_id(id);
                        }
                        Child::Mark {
                            stream: Some(form),
                            id,
                        } => {
                            kids.marked_content_ref()
                                .page(self.page)
                                .stream(form)
                                .marked_content_id(id);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn begin(
        &mut self,
        tree: &mut Structure,
        group: &mut StreamTags,
        index: usize,
        content: &mut Content,
    ) -> Result<()> {
        let Some(owner) = self
            .owners
            .get(index)
            .ok_or_else(|| Error::Render("incomplete page structure".into()))?
        else {
            content.begin_marked_content(Name(b"Artifact"));
            return Ok(());
        };
        let node = &mut self.nodes[*owner];
        let key = if let Some(key) = group.key {
            key
        } else {
            let key = tree.stream()?;
            group.key = Some(key);
            key
        };
        let parents = &mut tree.parents[usize::try_from(key).expect("nonnegative StructParents")];
        let id = count(parents.len())?;
        parents.push(node.id);
        node.children.push(Child::Mark {
            stream: group.form,
            id,
        });
        content
            .begin_marked_content_with_properties(node.role.to_name())
            .properties()
            .identify(id);
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct StreamTags {
    pub key: Option<i32>,
    pub form: Option<Ref>,
}

use crate::output::{AccessibilityNode, AccessibilityRole as Role, PublicationPage};

fn role(source: Role) -> StructRole {
    match source {
        Role::Figure | Role::Image | Role::Series => StructRole::Figure,
        Role::Panel => StructRole::Sect,
        Role::Heading => StructRole::H1,
        Role::Subtitle | Role::Header => StructRole::H2,
        Role::Axis | Role::Guide | Role::Overlay => StructRole::Div,
        Role::AxisTitle | Role::GuideTitle | Role::GuideEntry | Role::Tick => StructRole::Lbl,
        Role::Caption => StructRole::Caption,
        Role::Annotation | Role::Explanation => StructRole::Note,
        Role::Text => StructRole::Span,
        Role::Table => StructRole::Table,
        Role::ColumnHeader | Role::RowHeader => StructRole::TH,
        Role::Cell => StructRole::TD,
    }
}

struct Cell {
    span: [usize; 2],
    scope: Option<Name<'static>>,
}

impl Element {
    fn describe(&mut self, node: &AccessibilityNode) {
        self.alt = node
            .alt_text()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        let label = node
            .label()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        match node.role() {
            Role::Figure
            | Role::Panel
            | Role::Axis
            | Role::Guide
            | Role::Overlay
            | Role::Series
            | Role::Image
            | Role::Table => self.title = label,
            _ => self.actual = label,
        }
        if matches!(
            node.role(),
            Role::RowHeader | Role::ColumnHeader | Role::Cell
        ) {
            self.cell = Some(Cell {
                span: node.span(),
                scope: match node.role() {
                    Role::RowHeader => Some(Name(b"Row")),
                    Role::ColumnHeader => Some(Name(b"Column")),
                    _ => None,
                },
            });
        }
    }
}

impl PageTags {
    /// A crop entirely outside the page only paints the optional paper.
    /// Advertise the page without assigning it the source's hidden content.
    pub(super) fn blank(page: Ref, tree: &mut Structure, next: &mut i32) -> Result<Self> {
        let mut tags = Self {
            page,
            nodes: Vec::new(),
            owners: Vec::new(),
        };
        tags.add(next, tree, None, StructRole::Sect)?;
        Ok(tags)
    }

    pub(super) fn prepare(
        page: &PublicationPage,
        id: Ref,
        tree: &mut Structure,
        next: &mut i32,
    ) -> Result<Self> {
        let report = page.accessibility();
        let mut tags = Self {
            page: id,
            nodes: Vec::new(),
            owners: Vec::with_capacity(page.items().len()),
        };
        let mut by_node = vec![None; report.nodes().len()];
        // The canonical child order can differ from both allocation and paint
        // order, for example in a right-to-left grid. Keep it in /K.
        let mut stack = vec![(report.root().index(), None)];
        let mut rows = std::collections::HashMap::new();
        while let Some((index, mut parent)) = stack.pop() {
            operation::checkpoint()?;
            let node = &report.nodes()[index];
            if matches!(
                node.role(),
                Role::RowHeader | Role::ColumnHeader | Role::Cell
            ) {
                // Column headings form the leading row; row headings share
                // their data row. A spanning cell appears at its anchor once.
                let key = (parent, node.row());
                let row = match rows.entry(key) {
                    std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        *entry.insert(tags.add(next, tree, parent, StructRole::TR)?)
                    }
                };
                parent = Some(row);
            }
            let owner = tags.add(next, tree, parent, role(node.role()))?;
            tags.nodes[owner].describe(node);
            by_node[index] = Some(owner);
            stack.extend(
                node.children()
                    .iter()
                    .rev()
                    .map(|&child| (child, Some(owner))),
            );
        }
        for i in 0..page.items().len() {
            tags.owners.push(
                page.item_node(i)
                    .map(|node| {
                        by_node.get(node).copied().flatten().ok_or_else(|| {
                            Error::Render("unreachable semantic owner of a PDF mark".into())
                        })
                    })
                    .transpose()?,
            );
        }
        Ok(tags)
    }
}
