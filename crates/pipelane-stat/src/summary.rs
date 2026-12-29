//! What a lane knows about the lines it has read, and how two of those merge.

use crate::expr::{Expression, Function};
use crate::sketch::Sketch;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// A `by` value. The variant order is the row order.
#[derive(Debug, Clone)]
pub enum Key {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        let rank = |key: &Self| match key {
            Self::Null => 0,
            Self::Bool(_) => 1,
            Self::Number(_) => 2,
            Self::Text(_) => 3,
        };
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            _ => rank(self).cmp(&rank(other)),
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Key {}

/// Neumaier's compensated sum.
#[derive(Default, Clone, Copy, Debug)]
struct Sum {
    sum: f64,
    lost: f64,
}

impl Sum {
    fn add(&mut self, value: f64) {
        let total = self.sum + value;
        self.lost += if self.sum.abs() >= value.abs() {
            (self.sum - total) + value
        } else {
            (value - total) + self.sum
        };
        self.sum = total;
    }

    fn merge(&mut self, other: Self) {
        self.add(other.sum);
        self.lost += other.lost;
    }

    fn total(self) -> f64 {
        self.sum + self.lost
    }
}

/// The values of one field in one group.
#[derive(Debug)]
struct Field {
    sum: Sum,
    min: f64,
    max: f64,
    /// Kept only if a percentile of the field is asked for.
    sketch: Option<Sketch>,
}

#[derive(Debug)]
pub struct Group {
    count: u64,
    fields: Vec<Field>,
}

impl Group {
    fn new(expression: &Expression) -> Self {
        let field = |index| Field {
            sum: Sum::default(),
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            sketch: expression
                .aggregates
                .iter()
                .any(|a| a.field == Some(index) && matches!(a.function, Function::Percentile(_)))
                .then(Sketch::default),
        };
        Self {
            count: 0,
            fields: (0..expression.fields.len()).map(field).collect(),
        }
    }

    fn add(&mut self, values: &[f64]) {
        self.count += 1;
        for (field, &value) in self.fields.iter_mut().zip(values) {
            field.sum.add(value);
            field.min = field.min.min(value);
            field.max = field.max.max(value);
            if let Some(sketch) = &mut field.sketch {
                sketch.add(value);
            }
        }
    }

    fn merge(&mut self, other: Self) {
        self.count += other.count;
        for (field, other) in self.fields.iter_mut().zip(other.fields) {
            field.sum.merge(other.sum);
            field.min = field.min.min(other.min);
            field.max = field.max.max(other.max);
            if let (Some(sketch), Some(other)) = (&mut field.sketch, other.sketch) {
                sketch.merge(other);
            }
        }
    }

    /// The value of one aggregate, or `None` if there is nothing to take it of.
    pub fn value(&self, function: Function, field: Option<usize>) -> Option<f64> {
        #[allow(clippy::cast_precision_loss)]
        let count = self.count as f64;
        let Some(field) = field.map(|i| &self.fields[i]) else {
            return Some(count);
        };
        if function == Function::Sum {
            return Some(field.sum.total());
        }
        if self.count == 0 {
            return None;
        }
        match function {
            Function::Count | Function::Sum => None,
            Function::Avg => Some(field.sum.total() / count),
            Function::Min => Some(field.min),
            Function::Max => Some(field.max),
            // The exact value is between the extremes, so clamping only helps.
            Function::Percentile(percent) => Some(
                field
                    .sketch
                    .as_ref()?
                    .percentile(percent)?
                    .clamp(field.min, field.max),
            ),
        }
    }
}

/// More groups than `--max-groups` allows.
#[derive(Debug)]
pub struct TooManyGroups;

#[derive(Default, Debug)]
pub struct Summary {
    pub groups: BTreeMap<Vec<Key>, Group>,
    /// Lines left out: not JSON, a field missing or of the wrong type, or with
    /// `--raw` not a number.
    pub skipped: u64,
}

/// Looks up `a.b.c` in nested objects.
fn lookup<'a>(record: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(record, |value, key| value.get(key))
}

fn key(value: &Value) -> Option<Key> {
    Some(match value {
        Value::Null => Key::Null,
        Value::Bool(b) => Key::Bool(*b),
        // Adding zero turns -0 into 0, so they group together.
        Value::Number(n) => Key::Number(n.as_f64()? + 0.0),
        Value::String(s) => Key::Text(s.clone()),
        Value::Array(_) | Value::Object(_) => return None,
    })
}

impl Summary {
    /// Adds the lines of a block.
    pub fn add(
        &mut self,
        expression: &Expression,
        max_groups: usize,
        block: &[u8],
    ) -> Result<(), TooManyGroups> {
        for line in block.split_inclusive(|&b| b == b'\n') {
            let (key, values) = if expression.raw {
                let mut values = Vec::new();
                // The only field is `line`, so there is at most one.
                if !expression.fields.is_empty() {
                    let Some(value) = number(line) else {
                        self.skipped += 1;
                        continue;
                    };
                    values.push(value);
                }
                let by = !expression.by.is_empty();
                (by.then(|| text(line)).into_iter().collect(), values)
            } else if expression.needs_json() {
                let Some(found) = read(expression, line) else {
                    self.skipped += 1;
                    continue;
                };
                found
            } else {
                Default::default()
            };
            self.groups
                .entry(key)
                .or_insert_with(|| Group::new(expression))
                .add(&values);
            self.check(max_groups)?;
        }
        Ok(())
    }

    pub fn merge(&mut self, other: Self, max_groups: usize) -> Result<(), TooManyGroups> {
        self.skipped += other.skipped;
        for (key, group) in other.groups {
            match self.groups.get_mut(&key) {
                Some(mine) => mine.merge(group),
                None => {
                    self.groups.insert(key, group);
                    self.check(max_groups)?;
                }
            }
        }
        Ok(())
    }

    fn check(&self, max_groups: usize) -> Result<(), TooManyGroups> {
        if self.groups.len() > max_groups {
            Err(TooManyGroups)
        } else {
            Ok(())
        }
    }

    /// Without `by` there is one row, even when no line was counted.
    pub fn finish(&mut self, expression: &Expression) {
        if expression.by.is_empty() {
            self.groups
                .entry(Vec::new())
                .or_insert_with(|| Group::new(expression));
        }
    }
}

/// A raw line as a key, without its `\n` or `\r\n`. Bytes that are not UTF-8
/// are replaced.
fn text(line: &[u8]) -> Key {
    let line = match line.strip_suffix(b"\n") {
        Some(line) => line.strip_suffix(b"\r").unwrap_or(line),
        None => line,
    };
    Key::Text(String::from_utf8_lossy(line).into_owned())
}

/// A raw line as a finite number, ignoring the spaces around it.
fn number(line: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(line.trim_ascii()).ok()?;
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

/// The group and the field values of one line, if it has all of them.
fn read(expression: &Expression, line: &[u8]) -> Option<(Vec<Key>, Vec<f64>)> {
    let record: Value = serde_json::from_slice(line).ok()?;
    let by = expression.by.iter().map(|f| key(lookup(&record, f)?));
    let values = expression
        .fields
        .iter()
        .map(|f| lookup(&record, f)?.as_f64());
    Some((by.collect::<Option<_>>()?, values.collect::<Option<_>>()?))
}
