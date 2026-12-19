//! Same-document content definitions. Expansion preserves actual owning slots
//! and remaps the complete set of typed data references at each use point.

use std::{borrow::Cow, collections::HashMap};

use toml_edit::{DocumentMut, InlineTable, Item, TableLike, Value};

use crate::{
    composition::recipe::{read_content, CONTENT_FIELDS},
    operation, Result,
};

use super::{
    address::Address,
    codec::{array_items, invalid, table},
    resolve::Registry,
    BindingRequirement, Recipe,
};

pub(super) struct Expansion<'a> {
    pub(super) document: Cow<'a, DocumentMut>,
    pub(super) requirements: Vec<BindingRequirement>,
}

struct UseSite {
    path: String,
    name: String,
}

struct Definition<'a> {
    path: String,
    item: &'a Item,
    sites: Vec<UseSite>,
}

struct Resolved {
    item: Item,
    path: String,
    requirements: Vec<BindingRequirement>,
}

fn child(path: &str, field: &str) -> String {
    if path.is_empty() {
        field.to_owned()
    } else if field.is_empty() {
        path.to_owned()
    } else {
        format!("{path}.{field}")
    }
}

fn definition_path(name: &str) -> String {
    format!("definitions.{}", toml_edit::Key::new(name))
}

fn content_sites(item: &Item, path: &str, sites: &mut Vec<UseSite>) -> Result<()> {
    operation::check()?;
    let fields = item
        .as_table_like()
        .ok_or_else(|| invalid(format!("{path}: expected a content table")))?;
    if let Some(reference) = fields.get("use") {
        let name = reference
            .as_str()
            .ok_or_else(|| invalid(format!("{path}.use requires a definition name")))?;
        if CONTENT_FIELDS.iter().any(|key| fields.contains_key(key))
            || fields.contains_key("binding")
        {
            return Err(invalid(format!(
                "{path}: use cannot be combined with another content source or binding"
            )));
        }
        sites.push(UseSite {
            path: path.to_owned(),
            name: name.to_owned(),
        });
    } else if fields.contains_key("binding_map") {
        return Err(invalid(format!("{path}.binding_map requires use")));
    } else if let Some(plot) = fields.get("plot") {
        plot_sites(plot, &child(path, "plot"), sites)?;
    } else if let Some(canvas) = fields.get("canvas").or_else(|| fields.get("faceted")) {
        canvas_sites(
            canvas,
            &child(
                path,
                if fields.contains_key("canvas") {
                    "canvas"
                } else {
                    "faceted"
                },
            ),
            sites,
        )?;
    }
    Ok(())
}

fn plot_sites(item: &Item, path: &str, sites: &mut Vec<UseSite>) -> Result<()> {
    operation::check()?;
    if let Some(components) = item.get("components") {
        for (i, component) in array_items(components)?.enumerate() {
            let mount = format!("{path}.components[{i}]");
            if let Some(placement) = component.get("placement") {
                content_sites(placement, &child(&mount, "placement"), sites)?;
            } else if component.get("use").is_some() || component.get("binding_map").is_some() {
                content_sites(component, &mount, sites)?;
            }
        }
    }
    if let Some(insets) = item.get("insets") {
        list_sites(insets, &child(path, "insets"), sites)?;
    }
    Ok(())
}

fn list_sites(item: &Item, path: &str, sites: &mut Vec<UseSite>) -> Result<()> {
    for (index, item) in array_items(item)?.enumerate() {
        content_sites(item, &format!("{path}[{index}]"), sites)?;
    }
    Ok(())
}

fn canvas_sites(item: &Item, path: &str, sites: &mut Vec<UseSite>) -> Result<()> {
    if let Some(panels) = item.get("panels") {
        list_sites(panels, &child(path, "panels"), sites)?;
    }
    Ok(())
}

fn document_sites(document: &DocumentMut) -> Result<Vec<UseSite>> {
    let mut sites = Vec::new();
    if let Some(sources) = document.get("sources").and_then(Item::as_table_like) {
        for (name, node) in sources.iter() {
            let path = format!("sources.{}", toml_edit::Key::new(name));
            if let Some(base) = node.get("base") {
                content_sites(base, &child(&path, "base"), &mut sites)?;
                if let Some(placements) = node.get("placements") {
                    list_sites(placements, &child(&path, "placements"), &mut sites)?;
                }
            } else {
                content_sites(node, &path, &mut sites)?;
            }
        }
    }
    if let Some(plot) = document.get("plot") {
        plot_sites(plot, "plot", &mut sites)?;
    }
    for key in ["canvas", "faceted"] {
        if let Some(canvas) = document.get(key) {
            canvas_sites(canvas, key, &mut sites)?;
        }
    }
    if let Some(base) = document.get("base") {
        content_sites(base, "base", &mut sites)?;
    }
    if let Some(placements) = document.get("placements") {
        list_sites(placements, "placements", &mut sites)?;
    }
    if let Some(steps) = document
        .get("composition")
        .and_then(|item| item.get("steps"))
    {
        for (index, step) in array_items(steps)?.enumerate() {
            if let Some(placements) = step.get("placements") {
                list_sites(
                    placements,
                    &format!("composition.steps[{index}].placements"),
                    &mut sites,
                )?;
            }
        }
    }
    Ok(sites)
}

fn definition_order(
    definitions: &[Definition<'_>],
    names: &HashMap<&str, usize>,
) -> Result<Vec<usize>> {
    let mut dependencies = Vec::new();
    for definition in definitions {
        let targets = definition
            .sites
            .iter()
            .map(|site| {
                names.get(site.name.as_str()).copied().ok_or_else(|| {
                    invalid(format!(
                        "{}: unknown definition {:?}",
                        child(&definition.path, &site.path),
                        site.name
                    ))
                })
            })
            .collect::<Result<Vec<_>>>()?;
        dependencies.push(targets);
    }
    // An explicit DFS stack also handles long chains of aliases.
    let mut complete = vec![false; definitions.len()];
    let mut active = vec![false; definitions.len()];
    let mut ordered = Vec::new();
    for start in 0..definitions.len() {
        if complete[start] {
            continue;
        }
        let mut stack = vec![(start, dependencies[start].iter())];
        active[start] = true;
        while let Some((index, children)) = stack.last_mut() {
            operation::check()?;
            if let Some(&next) = children.next() {
                if complete[next] {
                    continue;
                }
                if active[next] {
                    let cycle = stack
                        .iter()
                        .skip_while(|(index, _)| *index != next)
                        .map(|(index, _)| definitions[*index].path.as_str())
                        .chain(std::iter::once(definitions[next].path.as_str()))
                        .collect::<Vec<_>>()
                        .join(" -> ");
                    return Err(invalid(format!("cyclic definition dependency: {cycle}")));
                }
                active[next] = true;
                stack.push((next, dependencies[next].iter()));
            } else {
                complete[*index] = true;
                active[*index] = false;
                ordered.push(*index);
                stack.pop();
            }
        }
    }
    Ok(ordered)
}

impl Resolved {
    fn read(
        mut item: Item,
        path: String,
        registry: &Registry,
        document: &DocumentMut,
    ) -> Result<Self> {
        let fields = table(&item, CONTENT_FIELDS)?;
        let mut inputs = super::declaration::Inputs::default();
        read_content(fields, &path, registry.default.as_deref(), &mut inputs)?;
        for link in inputs.sources {
            let exists = if link.name == "base" {
                document.contains_key("base")
            } else {
                document
                    .get("sources")
                    .and_then(|s| s.get(&link.name))
                    .is_some()
            };
            if !exists {
                return Err(link.missing());
            }
        }
        let requirements = inputs.bindings;
        for requirement in &requirements {
            registry
                .get(&requirement.reference.binding)
                .map_err(|error| requirement.context(error))?;
            for name in Self::address(&path, requirement)?.group_bindings(&item)? {
                registry
                    .get(name)
                    .map_err(|error| requirement.context(error))?;
            }
        }
        // Resolve group/default shorthand at the definition's own declaration.
        // Subsequent use-site maps therefore act on references, not field names.
        for requirement in &requirements {
            Self::address(&path, requirement)?
                .set_reference(&mut item, requirement.reference.encode())?;
        }
        Ok(Self {
            item,
            path,
            requirements,
        })
    }

    fn address(path: &str, requirement: &BindingRequirement) -> Result<Address> {
        let relative = requirement
            .role()
            .strip_prefix(path)
            .and_then(|suffix| suffix.strip_prefix('.'))
            .ok_or_else(|| invalid("invalid definition role address"))?;
        Address::parse(relative)
    }

    fn instantiate(&self, fields: &mut dyn TableLike, registry: &Registry) -> Result<()> {
        let mut content = self.item.clone();
        if let Some(map) = fields.remove("binding_map") {
            let map = map
                .as_table_like()
                .ok_or_else(|| invalid("binding_map must be a table"))?;
            for (source, target) in map.iter() {
                if !self
                    .requirements
                    .iter()
                    .any(|role| role.reference.binding == source)
                {
                    return Err(invalid(format!("unused binding_map source {source:?}")));
                }
                let target = target
                    .as_str()
                    .ok_or_else(|| invalid("binding_map target must be a binding name"))?;
                registry.get(target)?;
            }
            for requirement in &self.requirements {
                if let Some(target) = map
                    .get(&requirement.reference.binding)
                    .and_then(Item::as_str)
                {
                    let mut reference = requirement.reference.clone();
                    target.clone_into(&mut reference.binding);
                    Self::address(&self.path, requirement)?
                        .set_reference(&mut content, reference.encode())?;
                }
            }
        }
        fields.remove("use");
        for (key, item) in content.as_table_like().expect("resolved content").iter() {
            fields.insert(key, item.clone());
        }
        Ok(())
    }
}

fn expand_sites(
    root: &mut Item,
    prefix: &str,
    sites: &[UseSite],
    registry: &Registry,
    names: &HashMap<&str, usize>,
    resolved: &[Option<Resolved>],
) -> Result<()> {
    for site in sites {
        operation::check()?;
        let path = child(prefix, &site.path);
        let index = names
            .get(site.name.as_str())
            .ok_or_else(|| invalid(format!("{path}: unknown definition {:?}", site.name)))?;
        let definition = resolved[*index]
            .as_ref()
            .expect("validated definition order");
        let item = if site.path.is_empty() {
            &mut *root
        } else {
            Address::parse(&site.path)?.item_mut(root)?
        };
        let fields = item
            .as_table_like_mut()
            .ok_or_else(|| invalid("invalid use point"))?;
        definition
            .instantiate(fields, registry)
            .map_err(|error| error.with_prefix(&path))?;
    }
    Ok(())
}

pub(super) fn expand<'a>(document: &'a DocumentMut, registry: &Registry) -> Result<Expansion<'a>> {
    let Some(library) = document.get("definitions") else {
        return Ok(Expansion {
            document: Cow::Borrowed(document),
            requirements: Vec::new(),
        });
    };
    let library = library
        .as_table_like()
        .ok_or_else(|| invalid("definitions must be a table"))?;
    let mut allowed = CONTENT_FIELDS.to_vec();
    allowed.extend(["use", "binding_map"]);
    let mut definitions = Vec::new();
    let mut names = HashMap::new();
    for (name, item) in library.iter() {
        let path = definition_path(name);
        if name.is_empty() {
            return Err(invalid("definition names must not be empty"));
        }
        table(item, &allowed).map_err(|error| error.with_prefix(&path))?;
        let mut sites = Vec::new();
        content_sites(item, "", &mut sites).map_err(|error| error.with_prefix(&path))?;
        names.insert(name, definitions.len());
        definitions.push(Definition { path, item, sites });
    }
    let order = definition_order(&definitions, &names)?;
    let mut resolved = (0..definitions.len())
        .map(|_| None)
        .collect::<Vec<Option<Resolved>>>();
    for index in order {
        operation::check()?;
        let definition = &definitions[index];
        let mut item = definition.item.clone();
        expand_sites(
            &mut item,
            &definition.path,
            &definition.sites,
            registry,
            &names,
            &resolved,
        )?;
        resolved[index] = Some(
            Resolved::read(item, definition.path.clone(), registry, document)
                .map_err(|error| error.with_prefix(&definition.path))?,
        );
    }
    let sites = document_sites(document)?;
    let mut document = document.clone();
    expand_sites(
        document.as_item_mut(),
        "",
        &sites,
        registry,
        &names,
        &resolved,
    )?;
    let mut requirements = Vec::new();
    let library = document["definitions"]
        .as_table_like_mut()
        .expect("validated definition library");
    for ((_, target), definition) in library.iter_mut().zip(resolved) {
        let definition = definition.expect("validated definition order");
        *target = definition.item;
        requirements.extend(definition.requirements);
    }
    Ok(Expansion {
        document: Cow::Owned(document),
        requirements,
    })
}

pub(super) fn rename_mappings(document: &mut DocumentMut, old: &str, new: &str) -> Result<()> {
    let mut sites = document_sites(document)?;
    if let Some(library) = document.get("definitions").and_then(Item::as_table_like) {
        for (name, item) in library.iter() {
            content_sites(item, &definition_path(name), &mut sites)?;
        }
    }
    for site in sites {
        let item = Address::parse(&site.path)?.item_mut(document.as_item_mut())?;
        if let Some(map) = item
            .as_table_like_mut()
            .and_then(|fields| fields.get_mut("binding_map"))
        {
            let fields = map.as_table_like().expect("validated binding_map");
            let mut renamed = InlineTable::new();
            for (source, target) in fields.iter() {
                let target = target.as_str().expect("validated mapping target");
                renamed.insert(
                    if source == old { new } else { source },
                    Value::from(if target == old { new } else { target }),
                );
            }
            *map = Item::Value(renamed.into());
        }
    }
    Ok(())
}

impl Recipe {
    pub(super) fn expanded_document(&self, registry: &Registry) -> Result<Cow<'_, DocumentMut>> {
        Ok(expand(&self.document, registry)?.document)
    }
}
