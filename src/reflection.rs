//! What Roblox knows about its own classes, enums and property types.
//!
//! Properties, defaults and enums come from `rbx_reflection_database`. That crate has no methods,
//! events or callbacks, so those are listed in `runtime/members.txt`.

use rbx_dom_weak::types::{
    BrickColor, CFrame, Color3, ContentId, Enum, Variant, VariantType, Vector2, Vector3,
};
use rbx_reflection::{
    ClassDescriptor, ClassTag, DataType, PropertyDescriptor, PropertyKind, PropertySerialization,
    ReflectionDatabase, Scriptability,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::LazyLock;

const MEMBERS_FILE: &str = include_str!("runtime/members.txt");

static MEMBERS: LazyLock<HashMap<&'static str, HashMap<&'static str, MemberKind>>> =
    LazyLock::new(|| parse_members(MEMBERS_FILE));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    Function,
    Event,
    Callback,
}

impl MemberKind {
    pub fn name(self) -> &'static str {
        match self {
            MemberKind::Function => "Function",
            MemberKind::Event => "Event",
            MemberKind::Callback => "Callback",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Member {
    Property {
        type_name: String,
        default: Option<Value>,
    },
    /// An old name of a property, with the name of today.
    Alias(&'static str),
    Other(MemberKind),
}

fn parse_members(text: &'static str) -> HashMap<&'static str, HashMap<&'static str, MemberKind>> {
    let mut classes = HashMap::new();
    for line in text
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("Enum."))
    {
        let mut words = line.split(' ');
        let Some(class) = words.next() else { continue };
        let mut members = HashMap::new();
        for group in words {
            let Some((kind, names)) = group.split_once(':') else {
                continue;
            };
            let kind = match kind {
                "f" => MemberKind::Function,
                "e" => MemberKind::Event,
                _ => MemberKind::Callback,
            };
            members.extend(names.split(',').map(|name| (name, kind)));
        }
        classes.insert(class, members);
    }
    classes
}

// The bundled database, so that results do not depend on files of the machine.
fn database() -> &'static ReflectionDatabase<'static> {
    rbx_reflection_database::get_bundled()
}

fn class(name: &str) -> Option<&'static ClassDescriptor<'static>> {
    database().classes.get(name)
}

/// The class and everything it inherits from, starting with the class itself.
pub fn ancestors(class_name: &str) -> Option<Vec<&'static str>> {
    let descriptor = class(class_name)?;
    Some(
        database()
            .superclasses_iter(descriptor)
            .map(|c| c.name)
            .collect(),
    )
}

pub fn is_service(class_name: &str) -> bool {
    class(class_name).is_some_and(|c| c.tags.contains(&ClassTag::Service))
}

/// Whether the class only exists for others to inherit from, such as `BasePart`.
pub fn is_abstract(class_name: &str) -> bool {
    class(class_name).is_some_and(|c| c.tags.contains(&ClassTag::NotCreatable))
        && database()
            .classes
            .values()
            .any(|c| c.superclass == Some(class_name))
}

fn find_property(class_name: &str, property: &str) -> Option<&'static PropertyDescriptor<'static>> {
    let descriptor = class(class_name)?;
    database()
        .superclasses_iter(descriptor)
        .find_map(|c| c.properties.get(property))
}

fn find_default(class_name: &str, property: &PropertyDescriptor) -> Option<Variant> {
    let descriptor = class(class_name)?;
    let stored = |name: &str| database().find_default_property(descriptor, name);
    if let Some(value) = stored(property.name) {
        return Some(value.clone());
    }
    match &property.kind {
        PropertyKind::Canonical {
            serialization: PropertySerialization::SerializesAs(name),
        } => stored(name).cloned(),
        PropertyKind::Canonical {
            serialization: PropertySerialization::Migrate(migration),
        } => old_value(property, stored(migration.new_property_names().first()?)?),
        _ => None,
    }
}

/// Files keep only the new property when Roblox renames one, for example `ImageContent` for
/// `Image`. Scripts can still use the old one, so this finds the old value for a new value.
fn old_value(property: &PropertyDescriptor, new_value: &Variant) -> Option<Variant> {
    let PropertyKind::Canonical {
        serialization: PropertySerialization::Migrate(migration),
    } = &property.kind
    else {
        return None;
    };
    let candidates: Vec<Variant> = match (&property.data_type, new_value) {
        (DataType::Value(VariantType::ContentId), Variant::Content(content)) => {
            vec![ContentId::from(content.as_uri().unwrap_or_default()).into()]
        }
        (DataType::Value(VariantType::Bool), _) => vec![true.into(), false.into()],
        (DataType::Enum(name), _) => enum_items(name)?
            .into_iter()
            .map(|(_, value)| Enum::from_u32(value).into())
            .collect(),
        _ => return None,
    };
    if candidates.len() == 1 {
        return candidates.into_iter().next();
    }
    candidates
        .into_iter()
        .find(|old| migration.perform(old).is_ok_and(|new| new == *new_value))
}

/// The properties of an instance in a place or model file, by the names scripts use.
pub fn script_properties(class_name: &str, name: &str, value: &Variant) -> Vec<(String, Value)> {
    let mut found = Vec::new();
    let enum_of = |property: Option<&PropertyDescriptor<'static>>| {
        property.and_then(|p| enum_name(&p.data_type))
    };
    if let Some(json) = variant_to_json(value, enum_of(find_property(class_name, name))) {
        found.push((name.to_string(), json));
    }
    let Some(descriptor) = class(class_name) else {
        return found;
    };
    for old in database()
        .superclasses_iter(descriptor)
        .flat_map(|c| c.properties.values())
    {
        if let PropertyKind::Canonical {
            serialization: PropertySerialization::Migrate(migration),
        } = &old.kind
            && migration.new_property_names().contains(&name)
            && let Some(json) = old_value(old, value)
                .and_then(|value| variant_to_json(&value, enum_name(&old.data_type)))
        {
            found.push((old.name.to_string(), json));
        }
    }
    found
}

pub fn member(class_name: &str, name: &str) -> Option<Member> {
    if let Some(property) = find_property(class_name, name)
        && !matches!(property.scriptability, Scriptability::None)
    {
        if let PropertyKind::Alias { alias_for } = &property.kind {
            return Some(Member::Alias(alias_for));
        }
        let enum_name = enum_name(&property.data_type);
        return Some(Member::Property {
            type_name: luau_type(&property.data_type),
            default: find_default(class_name, property)
                .and_then(|value| variant_to_json(&value, enum_name)),
        });
    }
    ancestors(class_name)?
        .into_iter()
        .chain(["Object"])
        .find_map(|c| MEMBERS.get(c)?.get(name))
        .map(|kind| Member::Other(*kind))
}

/// The items of an enum, sorted by value.
pub fn enum_items(name: &str) -> Option<Vec<(&'static str, u32)>> {
    let mut items: Vec<_> = database()
        .enums
        .get(name)?
        .items
        .iter()
        .map(|(item, value)| (*item, *value))
        .collect();
    items.sort_by_key(|(item, value)| (*value, *item));
    Some(items)
}

/// The Roblox version that the class and enum data come from.
pub fn roblox_version() -> String {
    database().version.map(|part| part.to_string()).join(".")
}

pub fn enum_names() -> Vec<&'static str> {
    let mut names: Vec<_> = database().enums.keys().map(|name| &**name).collect();
    names.sort_unstable();
    names
}

/// Old names of enum items, such as `Blacklist` for `Exclude`, with the new name.
pub fn old_enum_names(name: &str) -> Vec<(&'static str, &'static str)> {
    MEMBERS_FILE
        .lines()
        .filter_map(|line| line.strip_prefix("Enum.")?.split_once(' '))
        .filter(|(enum_name, _)| *enum_name == name)
        .flat_map(|(_, names)| names.split(' '))
        .filter_map(|pair| pair.split_once('='))
        .collect()
}

fn enum_name<'a>(data_type: &DataType<'a>) -> Option<&'a str> {
    match data_type {
        DataType::Enum(name) => Some(name),
        _ => None,
    }
}

/// The name scripts see from `typeof`, with the enum for enum items and "integer" for whole numbers.
fn luau_type(data_type: &DataType) -> String {
    if let DataType::Enum(name) = data_type {
        return format!("Enum.{name}");
    }
    match data_type.ty() {
        VariantType::Bool => "boolean",
        VariantType::Float32 | VariantType::Float64 => "number",
        VariantType::Int32 | VariantType::Int64 => "integer",
        VariantType::String | VariantType::ContentId | VariantType::BinaryString => "string",
        VariantType::Color3uint8 => "Color3",
        VariantType::OptionalCFrame => "CFrame",
        VariantType::Ref => "Instance",
        other => return format!("{other:?}"),
    }
    .to_string()
}

/// The JSON form of a place or model property. `DataTypes.deserialize` in Luau reads it back.
/// `enum_name` is the enum of the property, because a file stores only the number.
pub fn variant_to_json(value: &Variant, enum_name: Option<&str>) -> Option<Value> {
    Some(match value {
        Variant::Bool(b) => json!(b),
        Variant::Float32(f) => number(f64::from(*f)),
        Variant::Float64(f) => number(*f),
        Variant::Int32(i) => json!(i),
        Variant::Int64(i) => json!(i),
        Variant::String(s) => json!(s),
        Variant::ContentId(id) => json!(id.as_str()),
        Variant::Content(content) => tagged("Content", json!([content.as_uri().unwrap_or("")])),
        Variant::Vector3(v) => tagged("Vector3", vector3(v)),
        Variant::Vector2(v) => tagged("Vector2", vector2(v)),
        Variant::Color3(c) => tagged("Color3", color3(c)),
        Variant::Color3uint8(c) => tagged("Color3uint8", json!([c.r, c.g, c.b])),
        Variant::BrickColor(b) => tagged("BrickColor", json!([*b as u16])),
        Variant::CFrame(cf) | Variant::OptionalCFrame(Some(cf)) => tagged("CFrame", cframe(cf)),
        Variant::UDim(u) => tagged("UDim", json!([u.scale, u.offset])),
        Variant::UDim2(u) => tagged(
            "UDim2",
            json!([u.x.scale, u.x.offset, u.y.scale, u.y.offset]),
        ),
        Variant::NumberRange(r) => tagged(
            "NumberRange",
            json!([wide_number(r.min), wide_number(r.max)]),
        ),
        Variant::Rect(r) => tagged("Rect", json!([r.min.x, r.min.y, r.max.x, r.max.y])),
        Variant::NumberSequence(s) => tagged(
            "NumberSequence",
            s.keypoints
                .iter()
                .map(|k| json!([k.time, k.value, k.envelope]))
                .collect(),
        ),
        Variant::ColorSequence(s) => tagged(
            "ColorSequence",
            s.keypoints
                .iter()
                .map(|k| json!([k.time, k.color.r, k.color.g, k.color.b]))
                .collect(),
        ),
        Variant::Font(f) => tagged(
            "Font",
            json!([f.family, f.weight.as_u16(), i32::from(f.style.as_u8())]),
        ),
        Variant::Enum(item) => tagged("Enum", json!([enum_name?, item.to_u32()])),
        Variant::EnumItem(item) => tagged("Enum", json!([item.ty, item.value])),
        _ => return None,
    })
}

fn tagged(type_name: &str, values: Value) -> Value {
    json!({ "__type": type_name, "v": values })
}

fn wide_number(f: f32) -> Value {
    number(f64::from(f))
}

// JSON has no infinity and no NaN.
fn number(f: f64) -> Value {
    serde_json::Number::from_f64(f)
        .map_or_else(|| tagged("Number", json!([f.to_string()])), Value::Number)
}

fn vector3(v: &Vector3) -> Value {
    json!([wide_number(v.x), wide_number(v.y), wide_number(v.z)])
}

fn vector2(v: &Vector2) -> Value {
    json!([wide_number(v.x), wide_number(v.y)])
}

fn color3(c: &Color3) -> Value {
    json!([c.r, c.g, c.b])
}

fn cframe(cf: &CFrame) -> Value {
    let (p, m) = (&cf.position, &cf.orientation);
    json!([
        p.x, p.y, p.z, m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z
    ])
}

/// Turns a property from a Rojo project into the same JSON form. Rojo allows a short form, such
/// as `"Neon"` or `[1, 2, 3]`, and a long one that names the type, such as `{"Vector3": [1, 2, 3]}`.
pub fn resolve_rojo_value(class_name: &str, property: &str, value: &Value) -> Value {
    let descriptor = find_property(class_name, property);
    let enum_of_property = descriptor.and_then(|p| enum_name(&p.data_type));
    if let Value::Object(object) = value
        && object.len() == 1
        && let Some((type_name, inner)) = object.iter().next()
        && let Some(resolved) = typed_rojo_value(type_name, inner, enum_of_property)
    {
        return resolved;
    }
    let resolved = match descriptor.map(|p| &p.data_type) {
        Some(DataType::Enum(name)) => match value {
            Value::String(_) => Some(tagged("Enum", json!([name, value]))),
            _ => None,
        },
        Some(DataType::Value(ty)) if value.is_array() => {
            typed_rojo_value(&format!("{ty:?}"), value, None)
        }
        _ => None,
    };
    resolved.unwrap_or_else(|| value.clone())
}

fn typed_rojo_value(type_name: &str, inner: &Value, enum_name: Option<&str>) -> Option<Value> {
    let numbers = |length: usize| {
        inner
            .as_array()
            .filter(|items| items.len() == length && items.iter().all(Value::is_number))
    };
    match type_name {
        "String" | "Bool" | "Int32" | "Int64" | "Float32" | "Float64" | "ContentId" => {
            Some(inner.clone())
        }
        "Content" if inner.is_string() => Some(tagged("Content", json!([inner]))),
        "Vector3" | "Color3" | "Color3uint8" => {
            numbers(3).map(|_| tagged(type_name, inner.clone()))
        }
        "Vector2" | "UDim" | "NumberRange" => numbers(2).map(|_| tagged(type_name, inner.clone())),
        "UDim2" => {
            let nested: Option<Vec<Value>> = inner.as_array().map(|items| {
                items
                    .iter()
                    .flat_map(|item| item.as_array().cloned().unwrap_or_default())
                    .collect()
            });
            nested
                .filter(|items| items.len() == 4)
                .map(|items| tagged("UDim2", Value::Array(items)))
        }
        "CFrame" if inner.is_array() => numbers(12).map(|_| tagged("CFrame", inner.clone())),
        "CFrame" => {
            let mut values = inner.get("position")?.as_array()?.clone();
            for row in inner.get("orientation")?.as_array()? {
                values.extend(row.as_array()?.iter().cloned());
            }
            (values.len() == 12).then(|| tagged("CFrame", Value::Array(values)))
        }
        "BrickColor" if inner.is_number() => Some(tagged("BrickColor", json!([inner]))),
        "Enum" if inner.is_number() => Some(tagged("Enum", json!([enum_name?, inner]))),
        _ => None,
    }
}

pub struct NamedColor {
    pub name: String,
    pub number: u16,
    pub rgb: [u8; 3],
}

fn describe_brick_color(color: BrickColor) -> NamedColor {
    let rgb = color.to_color3uint8();
    NamedColor {
        name: color.to_string(),
        number: color as u16,
        rgb: [rgb.r, rgb.g, rgb.b],
    }
}

pub fn brick_color_by_name(name: &str) -> Option<NamedColor> {
    BrickColor::from_name(name).map(describe_brick_color)
}

pub fn brick_color_by_number(number: u16) -> Option<NamedColor> {
    BrickColor::from_number(number).map(describe_brick_color)
}

/// The closest named color, which is what `BrickColor.new(Color3)` gives. Parts are from 0 to 1.
pub fn nearest_brick_color(r: f64, g: f64, b: f64) -> NamedColor {
    let distance = |color: &BrickColor| {
        let rgb = color.to_color3uint8();
        [(rgb.r, r), (rgb.g, g), (rgb.b, b)]
            .into_iter()
            .map(|(have, want)| (f64::from(have) - want * 255.0).powi(2))
            .sum::<f64>()
    };
    let nearest = (1..=1032)
        .filter_map(BrickColor::from_number)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(BrickColor::MediumStoneGrey);
    describe_brick_color(nearest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_inherited_members_and_rejects_unknown_ones() {
        assert_eq!(
            member("Part", "Touched"),
            Some(Member::Other(MemberKind::Event))
        );
        assert_eq!(
            member("RemoteFunction", "OnServerInvoke"),
            Some(Member::Other(MemberKind::Callback))
        );
        assert!(matches!(
            member("Part", "Anchored"),
            Some(Member::Property { type_name, default: Some(Value::Bool(false)) }) if type_name == "boolean"
        ));
        assert_eq!(member("Part", "Frob"), None);
        assert_eq!(member("Prat", "Anchored"), None);
        assert_eq!(
            member("Part", "className"),
            Some(Member::Alias("ClassName"))
        );
        // An old spelling that files use but scripts cannot.
        assert_eq!(member("Part", "Color3uint8"), None);
    }

    #[test]
    fn tells_abstract_classes_from_others() {
        assert!(is_abstract("BasePart"));
        assert!(is_abstract("GuiObject"));
        assert!(!is_abstract("Part"));
        assert!(!is_abstract("Player"));
        assert!(!is_abstract("Model"));
    }

    #[test]
    fn members_file_matches_the_database() {
        let version = format!("# Roblox {}.", database().version[1]);
        assert!(MEMBERS_FILE.starts_with(&version));
        for class_name in MEMBERS.keys() {
            assert!(
                class(class_name).is_some() || *class_name == "Object",
                "{class_name}"
            );
        }
    }
}
