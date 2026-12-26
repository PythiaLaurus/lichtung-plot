//! Local Element ownership for grid panels, composition sources and placements.
//! Geometry, paths and text use the authored Element reader and its real inputs.
use super::{
    array_items, capture_appearance, capture_element, decode_local_record, encode_local_record,
    field, grammar, invalid, nested_element, ops, pair_f64_decode, path_text, paths, read_element,
    record_field_to_edit, str_field, table, vec_f64_decode, Array, Capture, Codec, Element,
    ElementEdit, ElementEditField, ElementKind, ElementOwner, ElementRole, Encode, InlineTable,
    Inputs, Item, LocalEditRecord, Path2D, PendingElement, ProseStyle, Resolver, Result, Schema,
    TableLike, Text, Transform2D, Value, Writer,
};
use crate::{
    builder::recipe::style::{BracketStyle, GuideAppearance, STYLE_GUIDE},
    canvas::element_panel::{validate_component_declaration, ElementPanelSource},
    layout::BadgeLayout,
    recipe::{boxes, style::copy_fields},
};
use serde_json::{json, Value as Json};

pub(crate) struct Blueprint {
    element: PendingElement,
    formulas: boxes::Formulas,
    path: String,
}

impl Blueprint {
    pub(crate) fn read(
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let formulas = boxes::ReadScope::begin();
        let element = read_element(item, path, fallback, inputs, &mut ElementOwner::Local)
            .map_err(|e| e.with_prefix(path))?;
        Ok(Self {
            element,
            formulas: formulas.finish(item, path, &mut inputs.bindings)?,
            path: path.to_owned(),
        })
    }

    pub(crate) fn build(self, resolver: &mut Resolver<'_>) -> Result<Element> {
        self.formulas.resolve(resolver)?;
        let element = self
            .element
            .build(resolver)
            .map_err(|e| e.with_prefix(&self.path))?;
        if !ElementPanelSource::accepts(&element).map_err(|e| e.with_prefix(&self.path))? {
            return Err(invalid(format!(
                "{}: expected standalone local geometry and transforms",
                self.path
            )));
        }
        validate_component_declaration(&element).map_err(|e| e.with_prefix(&self.path))?;
        Ok(element)
    }
}

pub(crate) fn capture(element: &Element, context: &mut Capture, path: &str) -> Result<Value> {
    boxes::capture(context, |context, writer| {
        capture_element(element, None, Some(context), writer, path, true)
    })
}

// A callback can force a declaration into a scientific host. Inspect the
// original children before reporting a generic unsupported host or binding.
pub(crate) fn check_programs(element: &Element, path: &str) -> Result<()> {
    nested_element(|| {
        if element
            .component_layout
            .as_ref()
            .is_some_and(|layout| !layout.is_native_flow())
        {
            return Err(invalid(format!(
                "{path}.layout: non-portable ComponentLayout callback"
            )));
        }
        if matches!(element.kind, ElementKind::Custom { .. }) {
            return Err(invalid(format!(
                "{path}: non-portable Element.custom callback"
            )));
        }
        for (index, child) in element
            .get_elements()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            check_programs(child, &format!("{path}.children[{index}]"))?;
        }
        if let Some(symbol) = element.get_symbol() {
            check_programs(symbol, &format!("{path}.symbol"))?;
        }
        Ok(())
    })
}

pub(super) fn capture_fields(
    element: &Element,
    fields: &mut InlineTable,
    mut writer: Writer<'_>,
    path: &str,
) -> Result<()> {
    if let Some(layout) = &element.component_layout {
        if !layout.is_native_flow() {
            return Err(invalid(format!(
                "{path}.layout: non-portable ComponentLayout callback"
            )));
        }
        fields.insert("layout", "badge".into());
    }
    if let Some(record) = element.local_record() {
        fields.insert(
            "edits",
            encode_local_record(record, false, writer.as_deref_mut())
                .map_err(|e| e.with_prefix(&format!("{path}.edits")))?
                .into(),
        );
    }
    let mut rows = Array::new();
    for (slot, record) in element.local_rows()? {
        crate::operation::check()?;
        let mut row = InlineTable::new();
        row.insert("row_slot", slot.encode());
        row.insert(
            "properties",
            encode_local_record(record, false, writer.as_deref_mut())
                .map_err(|e| {
                    e.with_prefix(&format!("{path}.row_edits[{}].properties", rows.len()))
                })?
                .into(),
        );
        rows.push(Value::from(row));
    }
    if !rows.is_empty() {
        fields.insert("row_edits", rows.into());
    }
    Ok(())
}

pub(super) fn configure_group(mut group: Element, fields: &dyn TableLike) -> Result<Element> {
    if let Some(space) = fields.get("space") {
        if space.as_str() != Some("local_css_px") || fields.contains_key("transform") {
            return Err(invalid(
                "group space requires local_css_px and excludes transform",
            ));
        }
        group = group.transform(Transform2D::local());
    }
    if let Some(layout) = fields.get("layout") {
        if layout.as_str() != Some("badge") {
            return Err(invalid("group layout must be badge"));
        }
        group = group.layout(BadgeLayout)?;
    }
    Ok(group)
}

pub(super) fn quad(item: &Item, label: &str) -> Result<[f64; 4]> {
    vec_f64_decode(item, label)?
        .try_into()
        .map_err(|_| invalid(format!("{label} requires [x,y,width,height]")))
}

pub(super) fn rectangle(fields: &dyn TableLike) -> Result<Element> {
    if ["x", "y", "width", "height"]
        .iter()
        .any(|key| fields.contains_key(key))
    {
        return Err(invalid("rect box excludes x, y, width and height"));
    }
    let [x, y, w, h] = quad(fields.get("box").expect("box variant"), "box")?;
    Element::rect(x, y, w, h)
}

pub(super) fn point_path(fields: &dyn TableLike) -> Result<Element> {
    if fields.contains_key("path") {
        return Err(invalid("path and points are mutually exclusive"));
    }
    let points = array_items(
        fields
            .get("points")
            .ok_or_else(|| invalid("closed requires points"))?,
    )?
    .map(|p| pair_f64_decode(p, "points"))
    .collect::<Result<Vec<_>>>()?;
    Ok(Element::path(Path2D::from_points(
        points,
        field(fields, "closed", Some(false))?,
    )?))
}

pub(super) fn admits(kind: &str, field: &str) -> bool {
    match field {
        "kind" | "name" | "transform" | "at" | "clip" | "anchor" | "offset" | "viewport"
        | "range_effect" | "edits" => true,
        "row_edits" => matches!(
            kind,
            "point" | "segment" | "arc" | "curve" | "paths" | "polygons"
        ),
        "shapes" => matches!(kind, "paths" | "face" | "polygons" | "multi_polygon"),
        "x" => matches!(kind, "point" | "line" | "rect" | "ribbon" | "crossbar"),
        "y" => matches!(kind, "point" | "line" | "rect"),
        "x0" | "y0" | "x1" | "y1" => matches!(kind, "segment" | "curve"),
        "cx" | "cy" | "radius" | "start" | "end" | "is_sweep" | "unit" => kind == "arc",
        "curvature" | "angle" | "control_points" | "square" | "inflect" => kind == "curve",
        "space" => matches!(kind, "group" | "curve"),
        "layout" | "children" => kind == "group",
        "box" => kind == "rect",
        "points" | "closed" => kind == "path",
        "path" => matches!(kind, "path" | "polygon"),
        "width" | "height" => matches!(kind, "rect" | "image_asset"),
        "asset" | "rendering" => kind == "image_asset",
        "connection" => kind == "line",
        "lower" | "upper" => matches!(kind, "ribbon" | "crossbar"),
        "middle" | "notch_lower" | "notch_upper" | "orientation" | "body_width"
        | "notch_width_ratio" | "notches_enabled" | "middle_stroke" | "middle_visible"
        | "position" => kind == "crossbar",
        "text" => kind == "text",
        _ => APPEARANCE.iter().any(|f| f.name == field),
    }
}

pub(super) fn role(kind: &str) -> Result<ElementRole> {
    use ElementRole as R;
    Ok(match kind {
        "point" => R::Point,
        "line" => R::Line,
        "segment" => R::Segment,
        "path" | "paths" | "arc" | "curve" => R::Path,
        "rect" => R::Rectangle,
        "polygon" | "face" | "multi_polygon" | "polygons" => R::Polygon,
        "ribbon" => R::Band,
        "crossbar" => R::BoxBody,
        "text" => R::Text,
        path_text::KIND => R::PathText,
        "group" => R::Group,
        "image_asset" => R::Image,
        "frozen" => R::Frozen,
        _ => {
            return Err(invalid(format!(
                "unsupported standalone local element kind {kind:?}"
            )))
        }
    })
}

pub(crate) fn schema(ctx: &mut Schema) -> Json {
    super::element_schema_for(ctx, true)
}

pub(super) fn variants(ctx: &mut Schema, variants: impl IntoIterator<Item = Json>) -> Json {
    let quad = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"number"}});
    let edits = ctx.named("LocalElementEdits", |ctx| {
        json!({
            "type": "object", "minProperties": 1,
            "properties": {
                "text": false,
                "point_shape": paths::shape_schema(ctx),
                "clip": super::clip_schema(ctx),
                "text_layout": ctx.reference::<super::TextLayout>()
            }
        })
    });
    grammar::one_of(variants.into_iter().filter_map(|mut variant| {
        let kind = variant["properties"]["kind"]["const"].as_str()?.to_owned();
        role(&kind).ok()?;
        let props = &mut variant["properties"];
        props["viewport"] = grammar::any_of([ctx.reference::<crate::layout::Rect>(), quad.clone()]);
        if kind != "frozen" {
            props["edits"] = edits.clone();
        }
        if admits(&kind, "row_edits") {
            props["row_edits"] = grammar::array(grammar::object(
                [
                    ("row_slot", ctx.reference::<usize>()),
                    ("properties", edits.clone()),
                ],
                &["row_slot", "properties"],
            ));
        }
        match kind.as_str() {
            "group" => {
                props["layout"] = grammar::literal("badge");
                props["space"] = grammar::literal("local_css_px");
                variant = grammar::with(variant, grammar::at_most_one(&["space", "transform"]));
            }
            "rect" => {
                props["box"] = quad.clone();
                variant["required"] = json!(["kind"]);
                variant = grammar::with(
                    variant,
                    grammar::one_of([
                        grammar::exact_values(&["box", "x", "y", "width", "height"], &["box"]),
                        grammar::exact_values(
                            &["box", "x", "y", "width", "height"],
                            &["x", "y", "width", "height"],
                        ),
                    ]),
                );
            }
            "path" => {
                props["points"] = grammar::array(grammar::pair(ctx.reference::<f64>()));
                props["closed"] = ctx.reference::<bool>();
                variant["required"] = json!(["kind"]);
                variant = grammar::with(
                    variant,
                    grammar::one_of([
                        grammar::exact_values(&["path", "points", "closed"], &["path"]),
                        grammar::exact_values(&["path", "points"], &["points"]),
                    ]),
                );
            }
            "text" => {
                props.as_object_mut()?.remove("text_position");
            }
            path_text::KIND => {
                props["guide"] =
                    grammar::with(path_text::schema(ctx), grammar::required(&["path"]));
                variant["required"] = json!(["kind", "text", "guide", "transform"]);
            }
            _ => {}
        }
        Some(variant)
    }))
}

// Sparse edits are installed after their actual path geometry is available.
pub(super) struct Edits {
    slot: Option<usize>,
    record: LocalEditRecord,
    fields: Vec<ElementEditField>,
    paths: paths::Fields,
}

impl Edits {
    fn read(
        item: &Item,
        slot: Option<usize>,
        path: &str,
        inputs: &mut Inputs,
        style: bool,
    ) -> Result<Self> {
        let mut paths = paths::Fields::default();
        let table = item
            .as_table_like()
            .ok_or_else(|| invalid("expected element edit properties"))?;
        if table.contains_key("text") {
            return Err(invalid("local text belongs on the text element"));
        }
        let (record, fields, _) =
            decode_local_record(table.iter(), style, path, inputs, &mut paths)?;
        Ok(Self {
            slot,
            record,
            fields,
            paths,
        })
    }

    fn apply(self, element: &mut Element) -> Result<()> {
        if self
            .slot
            .is_some_and(|slot| slot >= ops::local::row_count(element))
        {
            return Err(invalid("unknown local element row_slot"));
        }
        let supported = ops::local::fields(element, self.slot.is_some());
        let edits = self
            .fields
            .into_iter()
            .map(|field| {
                if !supported.contains(&field) {
                    return Err(invalid(format!(
                        "unsupported local {:?} edit {field:?}",
                        element.role()
                    )));
                }
                let edit = property(&self.record, field)?;
                crate::orchestrator::elements_draw::validate_local_edit(&edit)?;
                Ok(edit)
            })
            .collect::<Result<Vec<_>>>()?;
        element.apply_local(self.slot, &edits)
    }

    pub(super) fn install(
        mut self,
        element: &mut Element,
        resolver: &mut Resolver<'_>,
    ) -> Result<()> {
        std::mem::take(&mut self.paths).apply(
            resolver,
            &mut self.record.point_shape,
            &mut self.record.clip,
        )?;
        self.apply(element)
    }
}

fn property(record: &LocalEditRecord, field: ElementEditField) -> Result<ElementEdit> {
    record_field_to_edit(record, field)
        .ok_or_else(|| invalid(format!("invalid element property {field:?}")))
}

pub(super) fn read_edits(item: &Item, path: &str, inputs: &mut Inputs) -> Result<Vec<Edits>> {
    let mut edits = Vec::new();
    if let Some(fields) = item.get("edits") {
        edits.push(Edits::read(
            fields,
            None,
            &format!("{path}.edits"),
            inputs,
            false,
        )?);
    }
    if let Some(rows) = item.get("row_edits") {
        let mut slots = std::collections::HashSet::new();
        for (i, row) in array_items(rows)?.enumerate() {
            let fields = table(row, &["row_slot", "properties"])?;
            let slot = field(fields, "row_slot", None)?;
            if !slots.insert(slot) {
                return Err(invalid(format!("{path}: duplicate row_slot {slot}")));
            }
            let properties = fields
                .get("properties")
                .ok_or_else(|| invalid("row_edits requires properties"))?;
            edits.push(Edits::read(
                properties,
                Some(slot),
                &format!("{path}.row_edits[{i}].properties"),
                inputs,
                false,
            )?);
        }
    }
    Ok(edits)
}

const APPEARANCE: &[grammar::Field] = &[
    grammar::optional::<bool>("visible"),
    grammar::optional::<f64>("opacity"),
    grammar::optional::<f64>("rotation"),
    grammar::optional::<String>("blend"),
    grammar::optional::<String>("isolation"),
    grammar::optional::<Option<crate::style::Paint>>("fill"),
    grammar::optional::<Option<crate::style::Stroke>>("stroke"),
    grammar::optional::<String>("fill_rule"),
    grammar::optional::<crate::style::PointShape>("point_shape"),
    grammar::optional::<f64>("point_radius"),
    grammar::optional::<Option<crate::style::Stroke>>("point_outline"),
    grammar::custom("path_effects", false, |_| grammar::primitive("array")),
    grammar::optional::<super::ArrowStyle>("arrow"),
];

const ROLES: &[&str] = &[
    "point",
    "line",
    "segment",
    "path",
    "rectangle",
    "polygon",
    "band",
    "text",
    "path_text",
    "group",
    "image",
    "frozen",
];
const STYLE: &[grammar::Field] = &[
    grammar::custom("role", true, |_| grammar::choices(ROLES)),
    grammar::custom("children", false, |ctx| grammar::array(style_schema(ctx))),
    grammar::optional::<ProseStyle>("text"),
    grammar::custom("edits", false, |ctx| {
        json!({
            "type": "object", "minProperties": 1,
            "properties": {
                "text": false, "clip": false, "transform": false,
                "placement_anchor": false, "placement_offset": false,
                "text_layout": super::prose::layout_schema(ctx),
                "point_shape": ctx.reference::<crate::style::PointShape>()
            }
        })
    }),
    grammar::optional::<crate::composition::ImageRendering>("rendering"),
];

const SCIENTIFIC_ROLES: &[&str] = &[
    "panel_tag",
    "bracket",
    "reference_band",
    "reference_line",
    "scale_bar",
];
const SCIENTIFIC: &[grammar::Field] = &[
    grammar::custom("guide", false, |ctx| grammar::record(ctx, STYLE_GUIDE)),
    grammar::custom("symbol", false, style_schema),
];
const BRACKET: &[grammar::Field] = &[
    grammar::optional::<super::BracketShape>("shape"),
    grammar::optional::<super::BracketSide>("side"),
    grammar::optional::<f64>("bracket_depth_px"),
    grammar::optional::<f64>("bracket_offset_px"),
];

pub(super) fn scientific_schema(ctx: &mut Schema) -> Json {
    ctx.named("ScientificElementStyle", |ctx| {
        let mut shape = style_shape(ctx, true);
        shape["properties"]["role"] = grammar::choices(&[ROLES, SCIENTIFIC_ROLES].concat());
        shape["properties"]["children"] = grammar::array(scientific_schema(ctx));
        shape
    })
}

enum Detail {
    Symbol(Box<Style>),
    Guide(GuideAppearance),
    Bracket(BracketStyle),
}

impl Detail {
    fn read(fields: &dyn TableLike, role: ElementRole) -> Result<Option<Box<Self>>> {
        let guide = fields.get("guide");
        let symbol = fields.get("symbol");
        if guide.is_some()
            != matches!(
                role,
                ElementRole::ReferenceBand | ElementRole::ReferenceLine | ElementRole::ScaleBar
            )
            || (symbol.is_some() && role != ElementRole::Point)
            || (role != ElementRole::Bracket && BRACKET.iter().any(|f| fields.contains_key(f.name)))
        {
            return Err(invalid("incompatible scientific appearance role"));
        }
        let detail = if let Some(guide) = guide {
            Self::Guide(GuideAppearance::read(guide)?)
        } else if let Some(symbol) = symbol {
            Self::Symbol(Box::new(Style::read(symbol)?))
        } else if role == ElementRole::Bracket {
            Self::Bracket(BracketStyle::read(fields, "bracket")?)
        } else {
            return Ok(None);
        };
        Ok(Some(Box::new(detail)))
    }
    fn apply(self, element: &mut Element) -> Result<()> {
        match (self, &mut element.kind) {
            (Self::Symbol(style), ElementKind::Markers { symbol, .. }) => style.apply(symbol),
            (Self::Guide(style), ElementKind::Guide { guide }) => style.apply(guide),
            (Self::Bracket(style), _) => style.apply(element),
            _ => Err(invalid("incompatible scientific appearance target")),
        }
    }
}
pub(crate) fn style_schema(ctx: &mut Schema) -> Json {
    ctx.named("LocalElementStyle", |ctx| style_shape(ctx, false))
}
fn style_fields(scientific: bool) -> Vec<grammar::Field> {
    if scientific {
        [APPEARANCE, STYLE, SCIENTIFIC, BRACKET]
            .concat()
            .into_iter()
            .filter(|f| f.name != "edits")
            .collect()
    } else {
        [APPEARANCE, STYLE].concat()
    }
}

fn style_shape(ctx: &mut Schema, scientific: bool) -> Json {
    let mut shape = grammar::record(ctx, &style_fields(scientific));
    let text_roles = if scientific {
        json!(["text", "path_text", "panel_tag", "bracket"])
    } else {
        json!(["text", "path_text"])
    };
    shape["allOf"] = json!([
        {
            "if": {"properties": {"role": {"const": "group"}}},
            "then": {"required": ["children"]},
            "else": {"properties": {"children": false}}
        },
        {
            "if": {"required": ["text"]},
            "then": {"properties": {"role": {"enum": text_roles}}}
        },
        {
            "if": {"required": ["rendering"]},
            "then": {"properties": {"role": {"const": "image"}}}
        }
    ]);
    shape
}

// Structure is matched in declaration order. Identity, placement and local
// transforms stay on the existing nodes, including when a group reflows.
pub(crate) struct Style {
    role: ElementRole,
    detail: Option<Box<Detail>>,
    appearance: Vec<ElementEdit>,
    edits: Option<Box<Edits>>,
    text: Option<ProseStyle>,
    children: Vec<Style>,
    rendering: Option<crate::composition::ImageRendering>,
}

impl Style {
    pub(crate) fn capture(element: &Element) -> Result<Value> {
        check_programs(element, "element")?;
        Self::capture_node(element)
    }

    fn capture_node(element: &Element) -> Result<Value> {
        nested_element(|| {
            let mut fields = InlineTable::new();
            fields.insert("role", element.role().as_str().into());
            capture_appearance(element, &mut fields, None)?;
            match &element.kind {
                ElementKind::Markers { symbol, .. } => {
                    fields.insert("symbol", Self::capture_node(symbol)?);
                }
                ElementKind::Guide { guide } => {
                    fields.insert("guide", GuideAppearance::capture(guide)?);
                }
                ElementKind::Bracket { spec } => {
                    BracketStyle::capture(element, spec).insert(&mut fields, "bracket")?;
                }
                _ => {}
            }
            if let Some(rotation) = element.rotation {
                fields.insert("rotation", rotation.encode());
            }
            if let Some(text) = element.get_text() {
                ProseStyle::insert(&mut fields, "text", text)?;
            }
            if let ElementKind::ImageAsset { rendering, .. } = element.kind {
                fields.insert("rendering", rendering.encode());
            }
            if let Some(record) = element.local_record() {
                let edits = encode_local_record(record, true, None)?;
                if !edits.is_empty() {
                    fields.insert("edits", edits.into());
                }
            }
            if let Some(children) = element.get_elements() {
                fields.insert(
                    "children",
                    children
                        .iter()
                        .map(Self::capture_node)
                        .collect::<Result<Array>>()?
                        .into(),
                );
            }
            Ok(fields.into())
        })
    }

    pub(crate) fn project(item: &Item) -> Result<Value> {
        nested_element(|| {
            let source = item
                .as_table_like()
                .ok_or_else(|| invalid("expected element"))?;
            let kind = str_field(source, "kind")?;
            let mut fields = InlineTable::new();
            let role = match kind {
                "markers" => {
                    fields.insert(
                        "symbol",
                        Self::project(
                            source
                                .get("symbol")
                                .ok_or_else(|| invalid("missing marker symbol"))?,
                        )?,
                    );
                    ElementRole::Point
                }
                "guide" => {
                    let guide = field::<crate::elements::GuideSpec>(source, "guide", None)?;
                    fields.insert("guide", GuideAppearance::capture(&guide)?);
                    if guide.is_scale_bar() {
                        ElementRole::ScaleBar
                    } else if guide.is_band() {
                        ElementRole::ReferenceBand
                    } else {
                        ElementRole::ReferenceLine
                    }
                }
                "bracket" => {
                    BracketStyle::projected(source, "bracket")?.insert(&mut fields, "bracket")?;
                    ElementRole::Bracket
                }
                "panel_tag" => ElementRole::PanelTag,
                "pixel_image" => ElementRole::Image,
                _ => role(kind)?,
            };
            fields.insert("role", role.as_str().into());
            paths::check_marker(source.get("point_shape"), "point_shape")?;
            copy_fields(source, &mut fields, &grammar::names(APPEARANCE))?;
            if let Some(text) = source.get("text") {
                ProseStyle::insert(&mut fields, "text", &Text::decode(text, None)?)?;
            }
            if kind == "image_asset" {
                fields.insert("rendering", super::image_rendering(source)?.encode());
            }
            if let Some(item) = source.get("edits") {
                paths::check_marker(item.get("point_shape"), "edits.point_shape")?;
                let edits = Edits::read(item, None, "edits", &mut Inputs::default(), false)?;
                let fields_to_apply = encode_local_record(&edits.record, true, None)?;
                if !fields_to_apply.is_empty() {
                    fields.insert("edits", fields_to_apply.into());
                }
            }
            if let Some(children) = source.get("children") {
                fields.insert(
                    "children",
                    array_items(children)?
                        .map(Self::project)
                        .collect::<Result<Array>>()?
                        .into(),
                );
            }
            Ok(fields.into())
        })
    }

    pub(crate) fn read(item: &Item) -> Result<Self> {
        Self::read_node(item, false)
    }
    pub(super) fn read_scientific(item: &Item) -> Result<Self> {
        Self::read_node(item, true)
    }
    fn read_node(item: &Item, scientific: bool) -> Result<Self> {
        nested_element(|| {
            let fields = grammar::record_fields(item, &style_fields(scientific))?;
            let name = str_field(fields, "role")?;
            let role = ElementRole::from_name(name)
                .filter(|_| {
                    ROLES.contains(&name) || (scientific && SCIENTIFIC_ROLES.contains(&name))
                })
                .ok_or_else(|| invalid(format!("invalid local element role {name:?}")))?;
            if fields.contains_key("children") != (role == ElementRole::Group) {
                return Err(invalid("only group styles require children"));
            }
            let children = fields
                .get("children")
                .map(|items| {
                    array_items(items)?
                        .map(|child| Self::read_node(child, scientific))
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?
                .unwrap_or_default();
            let text = fields
                .get("text")
                .map(|item| ProseStyle::decode(item, None))
                .transpose()?;
            if text.is_some()
                && !matches!(
                    role,
                    ElementRole::Text
                        | ElementRole::PathText
                        | ElementRole::PanelTag
                        | ElementRole::Bracket
                )
            {
                return Err(invalid("text appearance requires a text or path_text role"));
            }
            if role == ElementRole::PathText {
                path_text::check_layout(text.as_ref().and_then(ProseStyle::layout))?;
            }
            let rendering = field(fields, "rendering", Some(None))?;
            if rendering.is_some() && role != ElementRole::Image {
                return Err(invalid("rendering requires image role"));
            }
            let mut properties = APPEARANCE
                .iter()
                .filter_map(|f| {
                    let key = if f.name == "point_radius" {
                        "point_size"
                    } else {
                        f.name
                    };
                    fields.get(f.name).map(|v| (key, v))
                })
                .peekable();
            let mut appearance = Vec::new();
            if properties.peek().is_some() {
                let (record, keys, _) = decode_local_record(
                    properties,
                    true,
                    "element",
                    &mut Inputs::default(),
                    &mut paths::Fields::default(),
                )?;
                for key in keys {
                    appearance.push(property(&record, key)?);
                }
            }
            let edits = fields
                .get("edits")
                .map(|item| {
                    Edits::read(item, None, "edits", &mut Inputs::default(), true).map(Box::new)
                })
                .transpose()?;
            Ok(Self {
                role,
                detail: Detail::read(fields, role)?,
                appearance,
                edits,
                text,
                children,
                rendering,
            })
        })
    }

    pub(crate) fn apply(self, element: &mut Element) -> Result<()> {
        if !ElementPanelSource::accepts(element)? {
            return Err(invalid("expected standalone local element"));
        }
        self.apply_node(element)
    }

    pub(super) fn validate_tree(&self, element: &Element) -> Result<()> {
        nested_element(|| {
            let children = element.get_elements().unwrap_or_default();
            if self.role != element.role()
                || self.children.len() != children.len()
                || matches!(self.detail.as_deref(), Some(Detail::Symbol(_)))
                    != element.get_symbol().is_some()
            {
                return Err(invalid("incompatible scientific element tree"));
            }
            for (node, child) in self.children.iter().zip(children) {
                node.validate_tree(child)?;
            }
            Ok(())
        })
    }

    // Scientific nodes can have non-local transforms and mapped channels.
    // Apply their paint through the same owner as an authored edit.
    pub(super) fn apply_scientific_paint(
        &mut self,
        host: &mut crate::builder::PlotDescription,
        path: &mut Vec<usize>,
    ) -> Result<()> {
        nested_element(|| {
            for edit in self.appearance.drain(..) {
                ops::apply_authored_element_edit(host, 0, path, &edit)?;
            }
            for (i, child) in self.children.iter_mut().enumerate() {
                path.push(i);
                child.apply_scientific_paint(host, path)?;
                path.pop();
            }
            Ok(())
        })
    }

    pub(super) fn apply_node(self, element: &mut Element) -> Result<()> {
        nested_element(|| {
            if element.role() != self.role {
                return Err(invalid(format!(
                    "expected element role {}, found {}",
                    self.role.as_str(),
                    element.role().as_str()
                )));
            }
            if let Some(detail) = self.detail {
                detail.apply(element)?;
            }
            if let Some(style) = self.text {
                style.apply(
                    element
                        .kind
                        .declared_text_mut()
                        .ok_or_else(|| invalid("missing text"))?,
                    "text",
                )?;
            }
            if let ElementKind::ImageAsset { rendering, .. } = &mut element.kind {
                if let Some(request) = self.rendering {
                    *rendering = request;
                }
            }
            if !self.appearance.is_empty() {
                element.apply_local(None, &self.appearance)?;
            }
            if let Some(edits) = self.edits {
                edits.apply(element)?;
            }
            if let ElementKind::Group { children } = &mut element.kind {
                if children.len() != self.children.len() {
                    return Err(invalid("incompatible group child count"));
                }
                for (index, (style, child)) in self.children.into_iter().zip(children).enumerate() {
                    style
                        .apply_node(child)
                        .map_err(|e| e.with_prefix(&format!("children[{index}]")))?;
                }
            }
            Ok(())
        })
    }
}
