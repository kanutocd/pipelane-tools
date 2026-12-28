//! The table: tab-separated with a header, or JSON Lines.

use crate::expr::{Column, Expression};
use crate::summary::{Group, Key, Summary};
use serde_json::Value;
use std::cmp::Ordering;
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

/// The groups in the order to print them, no more than the limit.
fn rows<'a>(expression: &Expression, summary: &'a Summary) -> Vec<(&'a Vec<Key>, &'a Group)> {
    let mut rows: Vec<_> = summary.groups.iter().collect();
    if let Some(order) = expression.order {
        // The sort is stable, so ties keep the group order either way.
        let directed = |ordering: Ordering| {
            if order.descending {
                ordering.reverse()
            } else {
                ordering
            }
        };
        match order.column {
            Column::Group(at) => rows.sort_by(|a, b| directed(a.0[at].cmp(&b.0[at]))),
            Column::Aggregate(at) => {
                let aggregate = &expression.aggregates[at];
                let mut valued: Vec<_> = rows
                    .into_iter()
                    .map(|row| {
                        let value = row.1.value(aggregate.function, aggregate.field);
                        // Adding zero turns -0 into 0, so that they tie.
                        (value.map(|v| v + 0.0), row)
                    })
                    .collect();
                valued.sort_by(|a, b| {
                    directed(match (a.0, b.0) {
                        (Some(a), Some(b)) => a.total_cmp(&b),
                        (a, b) => a.is_some().cmp(&b.is_some()),
                    })
                });
                rows = valued.into_iter().map(|(_, row)| row).collect();
            }
        }
    }
    rows.truncate(expression.limit.unwrap_or(usize::MAX));
    rows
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
    for (keys, group) in rows(expression, summary) {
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
