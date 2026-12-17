use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mutant {
    pub name: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub function_name: Option<String>,
    pub fn_start_line: Option<usize>,
    pub fn_end_line: Option<usize>,
    pub genre: String,
}

#[derive(Deserialize)]
struct Outcomes {
    outcomes: Vec<Outcome>,
}
#[derive(Deserialize)]
struct Outcome {
    scenario: Scenario,
    summary: String,
}
#[derive(Deserialize)]
enum Scenario {
    Baseline,
    Mutant(RawMutant),
}
#[derive(Deserialize)]
struct RawMutant {
    name: String,
    file: String,
    function: Option<Function>,
    span: Span,
    genre: String,
}
#[derive(Deserialize)]
struct Function {
    function_name: String,
    span: Span,
}
#[derive(Deserialize)]
struct Span {
    start: Position,
    end: Option<Position>,
}
#[derive(Deserialize)]
struct Position {
    line: usize,
    #[serde(default)]
    column: usize,
}

pub fn survivors(outcomes_json: &str) -> Result<Vec<Mutant>> {
    with_summary(outcomes_json, "MissedMutant")
}

pub fn caught(outcomes_json: &str) -> Result<Vec<Mutant>> {
    let mut result = with_summary(outcomes_json, "CaughtMutant")?;
    result.sort_by(|a, b| {
        (&a.file, a.line, a.column, &a.name).cmp(&(&b.file, b.line, b.column, &b.name))
    });
    Ok(result)
}

fn with_summary(outcomes_json: &str, summary: &str) -> Result<Vec<Mutant>> {
    let outcomes: Outcomes = serde_json::from_str(outcomes_json)?;
    Ok(outcomes
        .outcomes
        .into_iter()
        .filter_map(|outcome| {
            if outcome.summary != summary {
                return None;
            }
            let Scenario::Mutant(m) = outcome.scenario else {
                return None;
            };
            let (function_name, fn_start_line, fn_end_line) = match m.function {
                Some(f) => (
                    Some(f.function_name),
                    Some(f.span.start.line),
                    f.span.end.map(|p| p.line),
                ),
                None => (None, None, None),
            };
            Some(Mutant {
                name: m.name,
                file: m.file,
                line: m.span.start.line,
                column: m.span.start.column,
                function_name,
                fn_start_line,
                fn_end_line,
                genre: m.genre,
            })
        })
        .collect())
}

/// Split from the right so paths containing colons remain intact.
pub fn parse_name(name: &str) -> (&str, usize, usize, &str) {
    if let Some((location, description)) = name.split_once(": ") {
        let mut parts = location.rsplitn(3, ':');
        if let (Some(col), Some(line), Some(file)) = (parts.next(), parts.next(), parts.next()) {
            if let (Ok(line), Ok(col)) = (line.parse(), col.parse()) {
                return (file, line, col, description);
            }
        }
    }
    (name, 0, 0, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_outcomes() {
        let json = r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{"name":"caught","file":"a.rs","span":{"start":{"line":1,"column":1}},"genre":"x"}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"name":"missed","file":"a.rs","span":{"start":{"line":2,"column":3}},"genre":"x"}},"summary":"MissedMutant"},{"scenario":{"Mutant":{"name":"unviable","file":"a.rs","span":{"start":{"line":3,"column":1}},"genre":"x"}},"summary":"Unviable"}]}"#;
        let ms = survivors(json).unwrap();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].line, 2);
        assert_eq!(ms[0].fn_start_line, None);
    }
    #[test]
    fn name() {
        assert_eq!(
            parse_name("src/a.rs:69:5: replace < with <= in Foo::bar"),
            ("src/a.rs", 69, 5, "replace < with <= in Foo::bar")
        );
    }
}
