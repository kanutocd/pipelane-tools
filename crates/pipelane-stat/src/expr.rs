//! The expression: `aggregate, ... [by field, ...]`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Count,
    Sum,
    Avg,
    Min,
    Max,
    /// `pNN`, with NN from 1 to 99.
    Percentile(u8),
}

#[derive(Debug)]
pub struct Aggregate {
    pub function: Function,
    /// Index into `Expression::fields`; `count` has none.
    pub field: Option<usize>,
    /// As written, without spaces: the column name.
    pub name: String,
}

#[derive(Debug)]
pub struct Expression {
    pub aggregates: Vec<Aggregate>,
    /// Each field that an aggregate reads, once.
    pub fields: Vec<String>,
    pub by: Vec<String>,
    /// Lines are read as text in the field `line`, not as JSON.
    pub raw: bool,
}

impl Expression {
    /// Whether lines have to be JSON: `count` alone counts any line.
    pub fn needs_json(&self) -> bool {
        !self.raw && (!self.fields.is_empty() || !self.by.is_empty())
    }

    /// Reads lines as text, as `--raw` does. Their only field is `line`.
    pub fn into_raw(mut self) -> Result<Self, String> {
        if let Some(field) = self.fields.iter().chain(&self.by).find(|f| *f != "line") {
            return Err(format!("with --raw the only field is line, not {field}"));
        }
        if !self.fields.is_empty() {
            return Err("with --raw, line is text and not a number".to_owned());
        }
        self.raw = true;
        Ok(self)
    }
}

fn tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let punctuation = matches!(c, ',' | '(' | ')');
        if punctuation || c.is_whitespace() {
            tokens.push(&text[start..at]);
            if punctuation {
                tokens.push(&text[at..=at]);
            }
            start = at + c.len_utf8();
        }
    }
    tokens.push(&text[start..]);
    tokens.retain(|t| !t.is_empty());
    tokens
}

fn function(name: &str) -> Result<Function, String> {
    Ok(match name {
        "count" => Function::Count,
        "sum" => Function::Sum,
        "avg" => Function::Avg,
        "min" => Function::Min,
        "max" => Function::Max,
        _ => name
            .strip_prefix('p')
            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse().ok())
            .filter(|n| (1..=99).contains(n))
            .map(Function::Percentile)
            .ok_or_else(|| format!("unknown aggregate {name:?}"))?,
    })
}

fn field<'a>(token: Option<&'a str>, after: &str) -> Result<&'a str, String> {
    token
        .filter(|t| !matches!(*t, "," | "(" | ")"))
        .ok_or_else(|| format!("expected a field name after {after}"))
}

pub fn parse(text: &str) -> Result<Expression, String> {
    let mut tokens = tokens(text).into_iter();
    let mut parsed = Expression {
        aggregates: Vec::new(),
        fields: Vec::new(),
        by: Vec::new(),
        raw: false,
    };
    loop {
        let name = tokens.next().ok_or("expected an aggregate")?;
        let function = function(name)?;
        let mut aggregate = Aggregate {
            function,
            field: None,
            name: name.to_owned(),
        };
        if function != Function::Count {
            if tokens.next() != Some("(") {
                return Err(format!("expected {name}(field)"));
            }
            let field = field(tokens.next(), "(")?;
            if tokens.next() != Some(")") {
                return Err(format!("expected ) after {field}"));
            }
            let index = parsed.fields.iter().position(|f| f == field);
            aggregate.field = Some(index.unwrap_or_else(|| {
                parsed.fields.push(field.to_owned());
                parsed.fields.len() - 1
            }));
            aggregate.name = format!("{name}({field})");
        }
        parsed.aggregates.push(aggregate);
        match tokens.next() {
            None => break,
            Some(",") => {}
            Some("by") => {
                let mut after = "by";
                loop {
                    parsed.by.push(field(tokens.next(), after)?.to_owned());
                    match tokens.next() {
                        None => break,
                        Some(",") => after = ",",
                        Some(other) => return Err(format!("unexpected {other:?}")),
                    }
                }
                break;
            }
            Some(other) => return Err(format!("unexpected {other:?}")),
        }
    }
    // Two columns of one name would make duplicate keys in the JSON output.
    let mut names: Vec<&str> = parsed.by.iter().map(String::as_str).collect();
    names.extend(parsed.aggregates.iter().map(|a| a.name.as_str()));
    names.sort_unstable();
    if let Some(twice) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("{} is listed twice", twice[0]));
    }
    Ok(parsed)
}
