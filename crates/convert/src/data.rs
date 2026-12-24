//! JSON, YAML and TOML, and the way tables turn into them and back.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use doc_core::{DocError, DocResult};
use engine_sheet::{decode_csv_bytes, exact_number};
use serde_json::{Map, Number, Value};

use crate::{NOT_A_TABLE, NOT_FOR_TOML, SheetRows, Target, engine_error};

pub fn read(src: &Path) -> DocResult<Value> {
    fn corrupted(err: impl std::fmt::Display) -> DocError {
        DocError::CorruptedDocument { detail: err.to_string() }
    }
    let text = decode_csv_bytes(&fs::read(src)?);
    match Target::of_file(src) {
        Some(Target::Yaml) => {
            let mut documents = serde_saphyr::from_multiple::<Value>(&text).map_err(corrupted)?;
            Ok(if documents.len() == 1 { documents.remove(0) } else { Value::Array(documents) })
        }
        Some(Target::Toml) => {
            let table = text.parse::<toml::Table>().map_err(corrupted)?;
            Ok(from_toml(toml::Value::Table(table)))
        }
        _ => serde_json::from_str(&text).map_err(corrupted),
    }
}

pub fn write(value: &Value, target: Target) -> DocResult<String> {
    match target {
        Target::Yaml => serde_saphyr::to_string(value).map_err(engine_error),
        Target::Toml if value.is_object() => {
            toml::to_string_pretty(value).map_err(|err| engine_error(format!("{NOT_FOR_TOML}: {err}")))
        }
        Target::Toml => Err(engine_error(NOT_FOR_TOML)),
        _ => serde_json::to_string_pretty(value).map_err(engine_error),
    }
}

/// By hand because Serde would turn a TOML date into a private marker object.
fn from_toml(value: toml::Value) -> Value {
    match value {
        toml::Value::String(text) => text.into(),
        toml::Value::Integer(number) => number.into(),
        toml::Value::Float(number) => {
            Number::from_f64(number).map_or_else(|| number.to_string().into(), Value::Number)
        }
        toml::Value::Boolean(flag) => flag.into(),
        toml::Value::Datetime(date) => date.to_string().into(),
        toml::Value::Array(items) => items.into_iter().map(from_toml).collect(),
        toml::Value::Table(table) => table.into_iter().map(|(k, v)| (k, from_toml(v))).collect(),
    }
}

/// A list is one table; an object holding nothing but lists of records is one table for each.
pub fn to_sheets(value: &Value) -> DocResult<Vec<SheetRows>> {
    let sheets = match value {
        Value::Array(items) => rows_of(items).map(|rows| vec![("Sheet1".to_owned(), rows)]),
        Value::Object(map) if !map.is_empty() => map
            .iter()
            .map(|(name, value)| {
                let records = value.as_array().filter(|items| items.iter().all(Value::is_object))?;
                Some((name.clone(), rows_of(records)?))
            })
            .collect(),
        _ => None,
    };
    sheets.ok_or_else(|| engine_error(NOT_A_TABLE))
}

fn rows_of(items: &[Value]) -> Option<Vec<Vec<String>>> {
    if items.is_empty() {
        return None;
    }
    if let Some(rows) = items.iter().map(Value::as_array).collect::<Option<Vec<_>>>() {
        return Some(rows.into_iter().map(|row| row.iter().map(cell).collect()).collect());
    }
    let Some(records) = items.iter().map(Value::as_object).collect::<Option<Vec<_>>>() else {
        let plain = items.iter().all(|item| !item.is_object() && !item.is_array());
        return plain.then(|| items.iter().map(|item| vec![cell(item)]).collect());
    };
    let mut columns: HashMap<&str, usize> = HashMap::new();
    let mut header = Vec::new();
    for key in records.iter().flat_map(|record| record.keys()) {
        columns.entry(key).or_insert_with(|| {
            header.push(key.clone());
            header.len() - 1
        });
    }
    let width = header.len();
    let mut rows = vec![header];
    for record in records {
        let mut row = vec![String::new(); width];
        for (key, value) in record {
            if let Some(index) = columns.get(key.as_str()) {
                row[*index] = cell(value);
            }
        }
        rows.push(row);
    }
    Some(rows)
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn from_sheets(sheets: &[SheetRows]) -> Value {
    if let [(_, rows)] = sheets {
        return records(rows);
    }
    sheets.iter().map(|(name, rows)| (name.clone(), records(rows))).collect()
}

/// The first row names the fields; a column without a name gets its number.
fn records(rows: &[Vec<String>]) -> Value {
    let Some((header, body)) = rows.split_first() else {
        return Value::Array(Vec::new());
    };
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut used = HashSet::new();
    let mut names = Vec::with_capacity(width);
    for index in 0..width {
        let given = header.get(index).filter(|name| !name.trim().is_empty());
        let base = given.cloned().unwrap_or_else(|| (index + 1).to_string());
        let mut name = base.clone();
        let mut copy = 2;
        while !used.insert(name.clone()) {
            name = format!("{base} ({copy})");
            copy += 1;
        }
        names.push(name);
    }
    let record = |row: &Vec<String>| {
        let field = |(index, name): (usize, &String)| {
            (name.clone(), row.get(index).map_or_else(|| "".into(), |text| scalar(text)))
        };
        Value::Object(names.iter().enumerate().map(field).collect::<Map<_, _>>())
    };
    body.iter().map(record).collect()
}

fn scalar(text: &str) -> Value {
    if exact_number(text).is_none() {
        return text.into();
    }
    // The text is exactly how the number prints, so it is a valid JSON number as it stands.
    serde_json::from_str(text).unwrap_or_else(|_| text.into())
}
