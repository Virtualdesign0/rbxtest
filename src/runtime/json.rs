//! `HttpService:JSONEncode` and `JSONDecode` as Roblox does them.

use mlua::{Lua, LuaString, Result, Table, Value};
use serde_json::{Map, Number, Value as Json};

/// Returns the JSON text, or `nil` and the error message.
pub fn encode(_: &Lua, value: Value) -> Result<(Option<String>, Option<String>)> {
    Ok(match to_json(&value, &mut Vec::new())? {
        Some(json) => (Some(json.to_string()), None),
        None => (None, Some("tables cannot be cyclic".to_owned())),
    })
}

/// Returns the value, or `nil` and the error message.
pub fn decode(lua: &Lua, text: LuaString) -> Result<(Value, Option<&'static str>)> {
    match serde_json::from_slice(&text.as_bytes()) {
        Ok(json) => Ok((from_json(lua, &json)?, None)),
        Err(_) => Ok((Value::Nil, Some("Can't parse JSON"))),
    }
}

/// JSON has no infinity, NaN or bytes, so Roblox wraps them in an object with these keys.
fn wrapped(kind: &str, key: &str, content: &str) -> Json {
    serde_json::json!({ "m": null, "t": kind, key: content })
}

fn number_to_json(number: f64) -> Json {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        return Json::from(number as i64);
    }
    Number::from_f64(number).map_or_else(
        || {
            let text = if number.is_nan() {
                "NaN"
            } else if number > 0.0 {
                "inf"
            } else {
                "-inf"
            };
            wrapped("numeric", "v", text)
        },
        Json::Number,
    )
}

/// `None` for a table that contains itself.
fn to_json(value: &Value, parents: &mut Vec<Table>) -> Result<Option<Json>> {
    Ok(Some(match value {
        Value::Boolean(value) => Json::Bool(*value),
        Value::Integer(number) => Json::from(*number),
        Value::Number(number) => number_to_json(*number),
        Value::String(text) => Json::String(text.to_string_lossy()),
        Value::Buffer(buffer) => wrapped("buffer", "base64", &base64::encode(buffer.to_vec())),
        Value::Table(table) if !is_roblox_object(table) => {
            if parents.contains(table) {
                return Ok(None);
            }
            parents.push(table.clone());
            let Some(json) = table_to_json(table, parents)? else {
                return Ok(None);
            };
            parents.pop();
            json
        }
        // Functions, instances and types such as Vector3.
        _ => Json::Null,
    }))
}

/// A table with a list part becomes an array of that part; its other keys are ignored.
fn table_to_json(table: &Table, parents: &mut Vec<Table>) -> Result<Option<Json>> {
    let length = table.raw_len();
    if length > 0 {
        let mut items = Vec::with_capacity(length);
        for index in 1..=length {
            match to_json(&table.raw_get(index)?, parents)? {
                Some(item) => items.push(item),
                None => return Ok(None),
            }
        }
        return Ok(Some(Json::Array(items)));
    }
    let mut object = Map::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        match to_json(&value, parents)? {
            Some(item) => object.insert(key.to_string()?, item),
            None => return Ok(None),
        };
    }
    Ok(Some(if object.is_empty() {
        Json::Array(Vec::new())
    } else {
        Json::Object(object)
    }))
}

fn is_roblox_object(table: &Table) -> bool {
    table.metatable().is_some_and(|meta| {
        meta.raw_get("__rbxtype")
            .is_ok_and(|kind: Value| !kind.is_nil())
    })
}

/// `null` becomes `nil`, so it leaves no key in a table and a hole in a list.
fn from_json(lua: &Lua, json: &Json) -> Result<Value> {
    Ok(match json {
        Json::Null => Value::Nil,
        Json::Bool(value) => Value::Boolean(*value),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index + 1, from_json(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(object) => {
            if let Some(value) = unwrap(lua, object)? {
                return Ok(value);
            }
            let table = lua.create_table_with_capacity(0, object.len())?;
            for (key, item) in object {
                table.raw_set(key.as_str(), from_json(lua, item)?)?;
            }
            Value::Table(table)
        }
    })
}

/// Reads what `wrapped` wrote.
fn unwrap(lua: &Lua, object: &Map<String, Json>) -> Result<Option<Value>> {
    if object.len() != 3 || object.get("m") != Some(&Json::Null) {
        return Ok(None);
    }
    let text = |key: &str| object.get(key).and_then(Json::as_str);
    Ok(match (text("t"), text("v"), text("base64")) {
        (Some("numeric"), Some("inf"), _) => Some(Value::Number(f64::INFINITY)),
        (Some("numeric"), Some("-inf"), _) => Some(Value::Number(f64::NEG_INFINITY)),
        (Some("numeric"), Some("NaN"), _) => Some(Value::Number(f64::NAN)),
        (Some("buffer"), _, Some(content)) => match base64::decode(content) {
            Ok(bytes) => Some(Value::Buffer(lua.create_buffer(bytes)?)),
            Err(_) => None,
        },
        _ => None,
    })
}
