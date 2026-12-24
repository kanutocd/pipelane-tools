//! The table: tab-separated with a header, or JSON Lines.

use crate::expr::Expression;
use crate::summary::{Key, Summary};
use serde_json::Value;
use std::io::{self, Write};

fn number(value: Option<f64>) -> String {
    // JSON has no infinity, which a huge sum can reach.
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "null".to_owned(), |v| v.to_string())
}

/// Keeps a value in its cell.
fn cell(key: &Key) -> String {
    match key {
        Key::Null => "null".to_owned(),
        Key::Bool(b) => b.to_string(),
        Key::Number(n) => number(Some(*n)),
        Key::Text(text) => text
            .replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n")
            .replace('\r', "\\r"),
    }
}

fn json(key: &Key) -> String {
    match key {
        Key::Text(text) => Value::from(text.as_str()).to_string(),
        other => cell(other),
    }
}

pub fn write(
    out: &mut impl Write,
    expression: &Expression,
    summary: &Summary,
    as_json: bool,
) -> io::Result<()> {
    let names: Vec<&str> = expression
        .by
        .iter()
        .map(String::as_str)
        .chain(expression.aggregates.iter().map(|a| a.name.as_str()))
        .collect();
    if !as_json {
        writeln!(out, "{}", names.join("\t"))?;
    }
    for (keys, group) in &summary.groups {
        let values = expression
            .aggregates
            .iter()
            .map(|a| number(group.value(a.function, a.field)));
        if as_json {
            let cells = keys.iter().map(json).chain(values);
            let pairs: Vec<String> = names
                .iter()
                .zip(cells)
                .map(|(name, cell)| format!("{}:{cell}", Value::from(*name)))
                .collect();
            writeln!(out, "{{{}}}", pairs.join(","))?;
        } else {
            let cells: Vec<String> = keys.iter().map(cell).chain(values).collect();
            writeln!(out, "{}", cells.join("\t"))?;
        }
    }
    out.flush()
}
