use crate::mutants::Mutant;
use anyhow::Result;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Probe {
    Compiled,
    NotCompiled,
    SuspectCfg,
    Unknown(String),
}

/// The plain marker says the function is compiled; the line marker says a `#[cfg(...)]` whose item
/// contains the mutated line is true as well.
const PROBE: &str = "ns-probe";
const LINE_PROBE: &str = "ns-probe-line";

struct Restore {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = fs::write(&self.path, &self.bytes);
    }
}

fn instrument_with(text: &str, start: usize, extra: &str) -> Option<String> {
    let mut offset = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        offset += line.len();
        if i + 1 >= start && line.trim_end().ends_with('{') {
            let mut result = text.to_owned();
            let marker = format!("{extra}compile_error!(\"{PROBE}\");\n");
            let probe = if line.ends_with('\n') {
                marker
            } else {
                format!("\n{marker}")
            };
            result.insert_str(offset, &probe);
            return Some(result);
        }
    }
    None
}

fn suspect(text: &str, line: usize) -> bool {
    if line == 0 {
        return false;
    }
    let lines: Vec<_> = text.lines().collect();
    let Some(current) = lines.get(line - 1) else {
        return false;
    };
    if current.contains("Prefix::") || current.contains("Prefix(") {
        return true;
    }
    lines[line.saturating_sub(9)..line.min(lines.len())]
        .iter()
        .rev()
        .find(|l| l.contains("cfg(") || l.contains("cfg!("))
        .is_some_and(|l| l.contains("windows") || l.contains("not(unix)"))
}

/// One lexed piece of source: punctuation, a word, or a literal whose contents are opaque.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tok {
    Punct(u8),
    Word,
    Value,
}

struct Lexeme {
    tok: Tok,
    start: usize,
    end: usize,
}

/// Lex enough Rust to find where an item ends: comments and literals are skipped whole, so a brace
/// or a semicolon inside them never looks like syntax.
fn lex(text: &str) -> Vec<Lexeme> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte.is_ascii_whitespace() {
            at += 1;
        } else if bytes[at..].starts_with(b"//") {
            at = end_of_line(bytes, at);
        } else if bytes[at..].starts_with(b"/*") {
            at = end_of_block(bytes, at);
        } else if let Some(end) = literal_end(text, at) {
            out.push(Lexeme {
                tok: Tok::Value,
                start: at,
                end,
            });
            at = end;
        } else if byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80 {
            let end = end_of_word(bytes, at);
            out.push(Lexeme {
                tok: Tok::Word,
                start: at,
                end,
            });
            at = end;
        } else {
            out.push(Lexeme {
                tok: Tok::Punct(byte),
                start: at,
                end: at + 1,
            });
            at += 1;
        }
    }
    out
}

fn end_of_line(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .position(|b| *b == b'\n')
        .map_or(bytes.len(), |at| from + at)
}

/// A block comment nests, so its end is the matching `*/`.
fn end_of_block(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0;
    let mut at = from;
    while at + 1 < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if bytes[at..].starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    bytes.len()
}

fn end_of_word(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while at < bytes.len() {
        let byte = bytes[at];
        if !(byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80) {
            break;
        }
        at += 1;
    }
    at
}

/// The end of a string, character, byte or raw literal that starts at `from`, if one does.
fn literal_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    match bytes[from] {
        b'"' => Some(end_of_string(bytes, from)),
        b'\'' => char_end(text, from),
        b'r' => raw_end(text, from),
        b'b' | b'c' => match bytes.get(from + 1) {
            Some(b'"') => Some(end_of_string(bytes, from + 1)),
            Some(b'r') => raw_end(text, from + 1),
            Some(b'\'') if bytes[from] == b'b' => char_end(text, from + 1),
            _ => None,
        },
        _ => None,
    }
}

fn end_of_string(bytes: &[u8], quote: usize) -> usize {
    let mut at = quote + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// A raw string carries `#`s between `r` and `"`, and the same count closes it.
fn raw_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'r') {
        return None;
    }
    let mut quote = at + 1;
    while bytes.get(quote) == Some(&b'#') {
        quote += 1;
    }
    if bytes.get(quote) != Some(&b'"') {
        return None;
    }
    let hashes = quote - at - 1;
    let mut at = quote + 1;
    while at < bytes.len() {
        if at + 1 + hashes > bytes.len() {
            break;
        }
        if bytes[at] == b'"' && bytes[at + 1..at + 1 + hashes].iter().all(|b| *b == b'#') {
            return Some(at + 1 + hashes);
        }
        at += 1;
    }
    Some(bytes.len())
}

/// A character literal closes with a quote; a lifetime does not, so it returns `None`.
fn char_end(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at + 1..)?;
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    if first == '\\' {
        return Some(at + 1 + rest.find('\'')? + 1);
    }
    let (offset, second) = chars.next()?;
    (second == '\'').then_some(at + 1 + offset + 1)
}

/// A `#[cfg(...)]` attribute inside a function: its condition and where its item starts.
struct Cfg {
    condition: String,
    start: usize,
    item: usize,
}

fn cfg_attributes(text: &str, lexemes: &[Lexeme]) -> Vec<Cfg> {
    let mut out = Vec::new();
    for at in 0..lexemes.len() {
        if let Some(cfg) = cfg_at(text, lexemes, at) {
            out.push(cfg);
        }
    }
    out
}

fn cfg_at(text: &str, lexemes: &[Lexeme], at: usize) -> Option<Cfg> {
    let hash = lexemes.get(at)?;
    let bracket = lexemes.get(at + 1)?;
    let name = lexemes.get(at + 2)?;
    let open = lexemes.get(at + 3)?;
    if hash.tok != Tok::Punct(b'#')
        || bracket.tok != Tok::Punct(b'[')
        || open.tok != Tok::Punct(b'(')
        || !is_word(text, name, "cfg")
    {
        return None;
    }
    let (condition, close) = condition(text, lexemes, at + 3)?;
    if lexemes.get(close + 1)?.tok != Tok::Punct(b']') {
        return None;
    }
    Some(Cfg {
        condition,
        start: hash.start,
        item: close + 2,
    })
}

/// The condition of `cfg(...)`, which may hold nested groups and span lines, and the index of its
/// closing paren.
fn condition(text: &str, lexemes: &[Lexeme], open: usize) -> Option<(String, usize)> {
    let mut depth = 0usize;
    for (offset, lexeme) in lexemes[open..].iter().enumerate() {
        match lexeme.tok {
            Tok::Punct(b'(') => depth += 1,
            Tok::Punct(b')') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    let inner = text[lexemes[open].end..lexeme.start].trim();
                    return Some((inner.to_owned(), open + offset));
                }
            }
            _ => {}
        }
    }
    None
}

/// The end of the item the attribute at `from` is attached to. A block ends the item at its closing
/// brace (following `else` branches), a statement at its `;` and a field or match arm at its `,`.
/// Anything the scan cannot follow returns `None`, which keeps the answer the probe gives today.
fn item_end(text: &str, lexemes: &[Lexeme], from: usize) -> Option<usize> {
    let mut stack: Vec<u8> = Vec::new();
    let mut at = from;
    while at < lexemes.len() {
        let lexeme = &lexemes[at];
        if let Tok::Punct(punct) = lexeme.tok {
            if matches!(punct, b'{' | b'(' | b'[') {
                stack.push(closer(punct));
            } else if matches!(punct, b'}' | b')' | b']') {
                if stack.pop() != Some(punct) {
                    return None;
                }
                if stack.is_empty() && punct == b'}' {
                    let (next, chained) = else_chain(text, lexemes, at + 1);
                    if !chained {
                        return Some(lexeme.end);
                    }
                    at = next;
                    continue;
                }
            } else if stack.is_empty() && (punct == b';' || punct == b',') {
                return Some(lexeme.end);
            }
        }
        at += 1;
    }
    None
}

fn closer(punct: u8) -> u8 {
    match punct {
        b'{' => b'}',
        b'(' => b')',
        _ => b']',
    }
}

/// Step over the `else` (and `else if`) branches that keep an `if` expression going.
fn else_chain(text: &str, lexemes: &[Lexeme], from: usize) -> (usize, bool) {
    let mut at = from;
    let mut chained = false;
    while lexemes.get(at).is_some_and(|l| is_word(text, l, "else")) {
        chained = true;
        at += 1;
        if lexemes.get(at).is_some_and(|l| is_word(text, l, "if")) {
            at += 1;
        }
    }
    (at, chained)
}

fn is_word(text: &str, lexeme: &Lexeme, word: &str) -> bool {
    lexeme.tok == Tok::Word && &text[lexeme.start..lexeme.end] == word
}

/// The conditions of every `#[cfg(...)]` inside the function whose item contains `line`, in
/// source order. All of them must be true for the line to be in the build.
fn covering_cfg(text: &str, line: usize, start: usize, end: Option<usize>) -> Vec<String> {
    let Some((line_start, line_end)) = line_span(text, line) else {
        return Vec::new();
    };
    if line_start < start || end.is_some_and(|last| line > last) {
        return Vec::new();
    }
    let lexemes = lex(text);
    cfg_attributes(text, &lexemes)
        .into_iter()
        .filter(|cfg| cfg.start >= start)
        .filter_map(|cfg| {
            let end = item_end(text, &lexemes, cfg.item)?;
            (cfg.start <= line_start && line_end <= end).then_some(cfg.condition)
        })
        .collect()
}

fn line_span(text: &str, line: usize) -> Option<(usize, usize)> {
    if line == 0 {
        return None;
    }
    let mut start = 0;
    let mut current = 1;
    for (at, ch) in text.char_indices() {
        if current == line {
            break;
        }
        if ch == '\n' {
            start = at + 1;
            current += 1;
        }
    }
    if current != line {
        return None;
    }
    let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    Some((start, end))
}

fn function_span(text: &str, start: usize, end: Option<usize>) -> (usize, Option<usize>) {
    let begin = line_span(text, start).map_or(0, |(begin, _)| begin);
    let stop = end
        .and_then(|line| line_span(text, line))
        .map(|(_, stop)| stop);
    (begin, stop)
}

/// The attribute that reports whether the conditions around the mutated line hold, or nothing when
/// no `#[cfg(...)]` in the function contains that line.
fn marker(covering: &[String]) -> String {
    let mut conditions: Vec<&str> = covering
        .iter()
        .map(|condition| condition.trim())
        .filter(|condition| !condition.is_empty())
        .collect();
    conditions.sort_unstable();
    conditions.dedup();
    match conditions.len() {
        0 => String::new(),
        1 => format!(
            "#[cfg({})] compile_error!(\"{LINE_PROBE}\");\n",
            conditions[0]
        ),
        _ => format!(
            "#[cfg(all({}))] compile_error!(\"{LINE_PROBE}\");\n",
            conditions.join(", ")
        ),
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

pub fn check(workdir: &Path, mutant: &Mutant) -> Result<Probe> {
    check_with_features(workdir, mutant, &crate::features::Features::default())
}

pub fn check_with_features(
    workdir: &Path,
    mutant: &Mutant,
    features: &crate::features::Features,
) -> Result<Probe> {
    features.validate()?;
    let Some(start) = mutant.fn_start_line.filter(|n| *n > 0) else {
        return Ok(Probe::Unknown("nospan".into()));
    };
    let path = workdir.join(&mutant.file);
    let bytes = fs::read(&path)?;
    let text = std::str::from_utf8(&bytes)?;
    let (begin, stop) = function_span(text, start, mutant.fn_end_line);
    let cfg = suspect(text, mutant.line);
    let covering = covering_cfg(text, mutant.line, begin, stop);
    let Some(changed) = instrument_with(text, start, &marker(&covering)) else {
        return Ok(Probe::Unknown("nobrace".into()));
    };
    let guard = Restore { path, bytes };
    fs::write(&guard.path, changed)?;
    let mut command = Command::new("cargo");
    command.args(["check", "--all-targets", "-q"]);
    features.apply(&mut command)?;
    let output = command.current_dir(workdir).output()?;
    fs::write(&guard.path, &guard.bytes)?;
    drop(guard);
    let reported = |needle: &str| {
        [&output.stdout, &output.stderr]
            .iter()
            .any(|text| contains(text, needle.as_bytes()))
    };
    if output.status.success() {
        Ok(Probe::NotCompiled)
    } else if !reported(PROBE) {
        Ok(Probe::Unknown("other".into()))
    } else if !covering.is_empty() && !reported(LINE_PROBE) {
        Ok(Probe::NotCompiled)
    } else if cfg {
        Ok(Probe::SuspectCfg)
    } else {
        Ok(Probe::Compiled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = r##"pub fn run(a: bool, b: bool) -> u32 {
    #[cfg(feature = "extra")]
    if a && b {
        return 1;
    }
    let value = a && b;
    value as u32
}
"##;

    const MULTILINE_IF: &str = r##"fn run() {
    #[cfg(feature = "extra")]
    if a
        && b
    {
        tick();
    }
    let x = 1;
}
"##;

    const IF_ELSE: &str = r##"fn run() {
    #[cfg(feature = "extra")]
    if a {
        one();
    } else if b {
        two();
    }
    let y = a && b;
}
"##;

    const MATCH_ARM: &str = r##"fn run(key: Key) -> u32 {
    match key {
        #[cfg(feature = "extra")]
        Key::A => one(a && b),
        Key::B => two() && three(),
    }
}
"##;

    const CALL: &str = r##"fn run() {
    #[cfg(feature = "extra")]
    call(one,
        two(a && b));
    let z = a && b;
}
"##;

    const NESTED: &str = r##"fn run() {
    #[cfg(all(
        feature = "extra",
        unix,
    ))]
    #[cfg(not(windows))]
    let v = a
        && b;
}
"##;

    const NESTED_BLOCKS: &str = r##"fn run() {
    #[cfg(unix)]
    {
        #[cfg(feature = "extra")]
        let v = a && b;
    }
    let w = a && b;
}
"##;

    const LITERALS: &str = r##"fn run(a: bool, b: bool) {
    #[cfg(feature = "extra")]
    let s = "} /* not a comment */ \"";
    let c = '}';
    let r = r#"}"#;
    let q: &'static str = "x";
    /* nested /* block */ still } */
    let u = a && b;
}
"##;

    const FAKE: &str = r##"fn run(a: bool, b: bool) {
    let s = "#[cfg(feature = \"extra\")]";
    let u = a && b;
}
"##;

    fn covered(source: &str, line: usize) -> Vec<String> {
        covering_cfg(source, line, 0, Some(source.lines().count()))
    }

    fn mutant(line: usize) -> Mutant {
        Mutant {
            name: "example".into(),
            file: "source.rs".into(),
            line,
            column: 1,
            function_name: None,
            fn_start_line: None,
            fn_end_line: None,
            genre: "test".into(),
        }
    }

    fn package() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::create_dir(dir.path().join(".cargo")).unwrap();
        fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"probe-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\nextra = []\n",
        )
        .unwrap();
        fs::write(
            dir.path().join(".cargo/config.toml"),
            "[net]\noffline = true\n",
        )
        .unwrap();
        fs::write(dir.path().join("src/lib.rs"), PACKAGE).unwrap();
        dir
    }

    #[test]
    fn unknown_span_or_missing_brace_leaves_source_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.rs");
        let source = "fn declaration();\n";
        fs::write(&path, source).unwrap();
        let mut example = mutant(1);
        assert_eq!(
            check(dir.path(), &example).unwrap(),
            Probe::Unknown("nospan".into())
        );
        example.fn_start_line = Some(1);
        assert_eq!(
            check(dir.path(), &example).unwrap(),
            Probe::Unknown("nobrace".into())
        );
        assert_eq!(fs::read_to_string(path).unwrap(), source);
    }

    #[test]
    fn guard_restores_on_unwind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source");
        let original = b"original\r\n";
        fs::write(&path, original).unwrap();
        let result = std::panic::catch_unwind(|| {
            let _guard = Restore {
                path: path.clone(),
                bytes: original.to_vec(),
            };
            fs::write(&path, "modified").unwrap();
            panic!("test unwind");
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn braces() {
        assert_eq!(
            instrument_with("fn x()\n{  \nbody\n}", 1, "").unwrap(),
            "fn x()\n{  \ncompile_error!(\"ns-probe\");\nbody\n}"
        );
        assert!(instrument_with("fn x();", 1, "").is_none());
        assert_eq!(
            instrument_with("fn x()\n{\nbody\n}", 1, "#[cfg(unix)]\n").unwrap(),
            "fn x()\n{\n#[cfg(unix)]\ncompile_error!(\"ns-probe\");\nbody\n}"
        );
    }

    #[test]
    fn cfg_and_prefix() {
        assert!(suspect("#[cfg(windows)]\nfoo", 2));
        assert!(suspect("#[cfg(not(unix))]\nfoo", 2));
        assert!(suspect("Prefix::Disk", 1));
        assert!(suspect("Prefix(x)", 1));
        assert!(!suspect("#[cfg(windows)]\n#[cfg(unix)]\nfoo", 3));
    }

    #[test]
    fn feature_gated_statement_is_not_compiled() {
        let dir = package();
        let mut example = mutant(3);
        example.file = "src/lib.rs".into();
        example.fn_start_line = Some(1);
        example.fn_end_line = Some(8);
        assert_eq!(check(dir.path(), &example).unwrap(), Probe::NotCompiled);
        let extra = crate::features::Features {
            no_default: false,
            names: vec!["extra".into()],
        };
        assert_eq!(
            check_with_features(dir.path(), &example, &extra).unwrap(),
            Probe::Compiled
        );
        example.line = 6;
        assert_eq!(check(dir.path(), &example).unwrap(), Probe::Compiled);
        assert_eq!(
            fs::read_to_string(dir.path().join("src/lib.rs")).unwrap(),
            PACKAGE
        );
    }

    #[test]
    fn gated_statement_on_several_lines_is_covered() {
        assert_eq!(covered(MULTILINE_IF, 3), vec!["feature = \"extra\""]);
        assert_eq!(covered(MULTILINE_IF, 4), vec!["feature = \"extra\""]);
        assert!(covered(MULTILINE_IF, 8).is_empty());
    }

    #[test]
    fn an_else_chain_keeps_the_attribute_on_its_whole_item() {
        assert_eq!(covered(IF_ELSE, 3), vec!["feature = \"extra\""]);
        assert_eq!(covered(IF_ELSE, 6), vec!["feature = \"extra\""]);
        assert!(covered(IF_ELSE, 8).is_empty());
    }

    #[test]
    fn a_match_arm_ends_where_it_ends() {
        assert_eq!(covered(MATCH_ARM, 4), vec!["feature = \"extra\""]);
        assert!(covered(MATCH_ARM, 6).is_empty());
    }

    #[test]
    fn a_call_over_several_lines_is_covered_and_the_line_after_it_is_not() {
        assert_eq!(covered(CALL, 4), vec!["feature = \"extra\""]);
        assert!(covered(CALL, 5).is_empty());
    }

    #[test]
    fn several_and_nested_conditions_are_all_needed() {
        assert_eq!(
            covered(NESTED, 8),
            vec![
                "all(\n        feature = \"extra\",\n        unix,\n    )",
                "not(windows)"
            ]
        );
    }

    #[test]
    fn a_cfg_nested_in_another_cfg_block_is_covered_by_both() {
        assert_eq!(
            covered(NESTED_BLOCKS, 5),
            vec!["unix", "feature = \"extra\""]
        );
        assert!(covered(NESTED_BLOCKS, 7).is_empty());
    }

    #[test]
    fn literals_lifetimes_and_comments_do_not_move_the_end_of_an_item() {
        assert_eq!(covered(LITERALS, 3), vec!["feature = \"extra\""]);
        assert!(covered(LITERALS, 8).is_empty());
    }

    #[test]
    fn an_attribute_in_a_string_is_not_an_attribute() {
        assert!(covered(FAKE, 2).is_empty());
        assert!(covered(FAKE, 3).is_empty());
    }

    #[test]
    fn a_condition_outside_the_function_and_a_missing_span_are_not_used() {
        assert!(covered(FAKE, 0).is_empty());
        assert!(covered(IF_ELSE, 99).is_empty());
        assert!(covering_cfg(IF_ELSE, 6, 1000, None).is_empty());
        assert!(covered("fn run() {\n    let s = 1;\n}\n", 2).is_empty());
    }

    #[test]
    fn marker_names_the_conditions_once() {
        assert_eq!(marker(&[]), String::new());
        assert_eq!(
            marker(&["unix".into(), "unix".into()]),
            "#[cfg(unix)] compile_error!(\"ns-probe-line\");\n"
        );
        assert_eq!(
            marker(&["b".into(), "a".into()]),
            "#[cfg(all(a, b))] compile_error!(\"ns-probe-line\");\n"
        );
    }
}
