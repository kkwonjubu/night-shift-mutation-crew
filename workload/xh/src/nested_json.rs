//! Insert value into JSON at an arbitrary location specified by a JSON path.
//!
//! Where JSON path is a string that satisfies the following syntax grammar:
//! ```
//!   start: root_path path*
//!   root_path: (literal | index_path | append_path)
//!   literal: TEXT | NUMBER
//!
//!   path: key_path | index_path | append_path
//!   key_path: LEFT_BRACKET TEXT RIGHT_BRACKET
//!   index_path: LEFT_BRACKET NUMBER RIGHT_BRACKET
//!   append_path: LEFT_BRACKET RIGHT_BRACKET
//! ```
//!
//! Additionally, a backslash character can be used to:
//! - Escape characters with especial meaning such as `\`, `[` and `]`.
//! - Treat numbers as a key rather than as an index.

use std::{fmt, mem};

use anyhow::{Result, anyhow};
use serde_json::Value;
use serde_json::map::Map;

use crate::utils::unescape;

#[derive(Debug, Clone)]
enum Token {
    LeftBracket(usize),
    RightBracket(usize),
    Text(String, (usize, usize)),
    Number(usize, (usize, usize)),
}

impl Token {
    fn literal(json_path: &str, start: Option<usize>, end: Option<usize>) -> Token {
        const SPECIAL_CHARS: &str = "=@:;[]\\";
        let start = start.map_or(0, |s| s + 1);
        let end = end.unwrap_or(json_path.len());
        let span = (start, end);

        if start == 0 {
            // The first token is never interpreted as a number and therefore
            // the number escaping rule doesn't apply to it.
            Token::Text(unescape(&json_path[start..end], SPECIAL_CHARS), span)
        } else {
            let literal = &json_path[start..end];
            if literal.starts_with('\\') && literal[1..].parse::<usize>().is_ok() {
                Token::Text(literal[1..].to_string(), span)
            } else if let Ok(n) = literal.parse::<usize>() {
                Token::Number(n, span)
            } else {
                Token::Text(unescape(literal, SPECIAL_CHARS), span)
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Token::Text(_, (start, end)) => start == end,
            _ => false,
        }
    }
}

fn tokenize(json_path: &str) -> impl IntoIterator<Item = Token> {
    let mut tokens = vec![];
    let mut escaped = false;
    let mut last_delim_pos = None;

    for (i, ch) in json_path.char_indices() {
        if ch == '\\' {
            escaped = !escaped;
        } else if ch == '[' && !escaped {
            tokens.push(Token::literal(json_path, last_delim_pos, Some(i)));
            tokens.push(Token::LeftBracket(i));
            last_delim_pos = Some(i);
            escaped = false;
        } else if ch == ']' && !escaped {
            tokens.push(Token::literal(json_path, last_delim_pos, Some(i)));
            tokens.push(Token::RightBracket(i));
            last_delim_pos = Some(i);
            escaped = false;
        } else {
            escaped = false;
        }
    }
    tokens.push(Token::literal(json_path, last_delim_pos, None));

    tokens.into_iter().filter(|t| !t.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathAction {
    Key(String, (usize, usize)),
    Index(usize, (usize, usize)),
    Append((usize, usize)),
}

pub fn parse_path(json_path: &str) -> Result<Vec<PathAction>> {
    use PathAction::*;
    use Token::*;

    let mut path = vec![];
    let mut tokens_iter = tokenize(json_path).into_iter();

    match tokens_iter.next() {
        Some(LeftBracket(start)) => match tokens_iter.next() {
            Some(Number(index, _)) => {
                if let Some(RightBracket(end)) = tokens_iter.next() {
                    path.push(Index(index, (start, end + 1)));
                } else {
                    return Err(syntax_error("']'", start + 1, json_path));
                }
            }
            Some(RightBracket(end)) => path.push(Append((start, end + 1))),
            Some(Text(..) | LeftBracket(..)) | None => {
                return Err(syntax_error("number or ']'", start + 1, json_path));
            }
        },
        Some(Text(key, span)) => path.push(Key(key, span)),
        Some(Number(..) | RightBracket(..)) | None => {
            return Err(syntax_error("text or '['", 0, json_path));
        }
    }

    while let Some(token) = tokens_iter.next() {
        let start = match token {
            LeftBracket(start) => start,
            RightBracket(start) | Text(_, (start, _)) | Number(_, (start, _)) => {
                return Err(syntax_error("'['", start, json_path));
            }
        };

        match tokens_iter.next() {
            Some(Number(index, span)) => {
                if let Some(RightBracket(end)) = tokens_iter.next() {
                    path.push(Index(index, (start, end + 1)));
                } else {
                    return Err(syntax_error("']'", span.1, json_path));
                }
            }
            Some(Text(key, span)) => {
                if let Some(RightBracket(end)) = tokens_iter.next() {
                    path.push(Key(key, (start, end + 1)));
                } else {
                    return Err(syntax_error("']'", span.1, json_path));
                }
            }
            Some(RightBracket(end)) => path.push(Append((start, end + 1))),
            Some(LeftBracket(..)) | None => {
                return Err(syntax_error("text, number or ']'", start + 1, json_path));
            }
        }
    }

    Ok(path)
}

pub fn insert(
    root: Option<Value>,
    path: &[PathAction],
    value: Value,
) -> std::result::Result<Value, Box<TypeError>> {
    assert!(!path.is_empty(), "path should not be empty");

    Ok(match root {
        Some(Value::Object(mut obj)) => {
            let key = match &path[0] {
                PathAction::Key(v, ..) => v.to_string(),
                path_component @ (PathAction::Index(..) | PathAction::Append(..)) => {
                    return Err(Box::new(TypeError::new(
                        Value::Object(obj),
                        path_component.clone(),
                    )));
                }
            };
            if path.len() == 1 {
                obj.insert(key, value);
            } else {
                let temp = obj.remove(&key);
                let value = insert(temp, &path[1..], value)?;
                obj.insert(key, value);
            };
            Value::Object(obj)
        }
        Some(Value::Array(mut arr)) => {
            let index = match &path[0] {
                path_component @ PathAction::Key(..) => {
                    return Err(Box::new(TypeError::new(
                        Value::Array(arr),
                        path_component.clone(),
                    )));
                }
                PathAction::Index(v, ..) => *v,
                PathAction::Append(..) => arr.len(),
            };
            if path.len() == 1 {
                arr_insert(&mut arr, index, value);
            } else {
                let temp = remove_from_arr(&mut arr, index);
                let value = insert(temp, &path[1..], value)?;
                arr_insert(&mut arr, index, value);
            };
            Value::Array(arr)
        }
        Some(root) => {
            return Err(Box::new(TypeError::new(root, path[0].clone())));
        }
        None => match path[0] {
            PathAction::Key(..) => insert(Some(Value::Object(Map::new())), path, value)?,
            PathAction::Index(..) | PathAction::Append(..) => {
                insert(Some(Value::Array(vec![])), path, value)?
            }
        },
    })
}

/// Inserts value into array at any index and pads empty slots
/// with Value::null if needed
fn arr_insert(arr: &mut Vec<Value>, index: usize, value: Value) {
    while index >= arr.len() {
        arr.push(Value::Null);
    }
    arr[index] = value;
}

/// Removes an element from array and replace it with `Value::Null`.
fn remove_from_arr(arr: &mut [Value], index: usize) -> Option<Value> {
    if index < arr.len() {
        Some(mem::replace(&mut arr[index], Value::Null))
    } else {
        None
    }
}

fn syntax_error(expected: &'static str, pos: usize, json_path: &str) -> anyhow::Error {
    anyhow!(
        "expected {}\n\n{}",
        expected,
        highlight_error(json_path, pos, pos + 1)
    )
}

fn highlight_error(text: &str, start: usize, mut end: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    // Apply right-padding so outside of the text could be highlighted
    let text = format!("{text:<end$}");
    // Ensure end doesn't fall on non-char boundary
    while !text.is_char_boundary(end) && end < text.len() {
        end += 1;
    }
    format!(
        "  {}\n  {}{}",
        text,
        " ".repeat(text[0..start].width()),
        "^".repeat(text[start..end].width())
    )
}

#[derive(Debug, Clone)]
pub struct TypeError {
    root: Value,
    path_component: PathAction,
    json_path: Option<String>,
}

impl TypeError {
    fn new(root: Value, path_component: PathAction) -> Self {
        TypeError {
            root,
            path_component,
            json_path: None,
        }
    }

    pub fn with_json_path(mut self, json_path: String) -> TypeError {
        self.json_path = Some(json_path);
        self
    }
}

impl std::error::Error for TypeError {}

impl fmt::Display for TypeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let root_type = match self.root {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let (access_type, expected_root_type, (start, end)) = match self.path_component {
            PathAction::Append(pos) => ("append", "array", pos),
            PathAction::Index(_, pos) => ("index", "array", pos),
            PathAction::Key(_, pos) => ("key", "object", pos),
        };

        if let Some(json_path) = &self.json_path {
            write!(
                f,
                "Can't perform '{}' based access on '{}' which has a type of '{}' but this operation requires a type of '{}'.\n\n{}",
                access_type,
                &json_path[..start],
                root_type,
                expected_root_type,
                highlight_error(json_path, start, end)
            )
        } else {
            write!(
                f,
                "Can't perform '{access_type}' based access on '{root_type}'"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    #[test]
    fn deeply_nested_object() {
        let root = insert(None, &parse_path("foo[bar][baz]").unwrap(), 5.into());
        assert_eq!(root.unwrap(), json!({"foo": {"bar": {"baz": 5}}}));
    }

    #[test]
    fn deeply_nested_array() {
        let root = insert(None, &parse_path("[0][0][1]").unwrap(), 5.into());
        assert_eq!(root.unwrap(), json!([[[null, 5]]]));
    }

    #[test]
    fn can_override_value() {
        let root = insert(None, &parse_path("foo[x]").unwrap(), 5.into());
        assert_eq!(root.clone().unwrap(), json!({"foo": {"x": 5}}));

        let root = insert(
            root.unwrap().into(),
            &parse_path("foo[y]").unwrap(),
            true.into(),
        );
        assert_eq!(root.clone().unwrap(), json!({"foo": {"x": 5, "y": true}}));

        let root = insert(
            root.unwrap().into(),
            &parse_path("foo[x]").unwrap(),
            6.into(),
        );
        assert_eq!(root.unwrap(), json!({"foo": {"x": 6, "y": true}}));
    }

    #[test]
    fn type_clashes() {
        // object array clash
        let root = insert(None, &parse_path("foo").unwrap(), 5.into());
        let root = insert(root.unwrap().into(), &parse_path("[0]").unwrap(), 5.into());
        assert!(root.is_err());

        // array object clash
        let root = insert(None, &parse_path("[0]").unwrap(), 5.into());
        let root = insert(root.unwrap().into(), &parse_path("foo").unwrap(), 5.into());
        assert!(root.is_err());

        // number object clash
        let root = insert(None, &parse_path("foo").unwrap(), 5.into());
        let root = insert(
            root.unwrap().into(),
            &parse_path("foo[x]").unwrap(),
            5.into(),
        );
        assert!(root.is_err());

        // number array clash
        let root = insert(None, &parse_path("foo").unwrap(), 5.into());
        let root = insert(
            root.unwrap().into(),
            &parse_path("foo[0]").unwrap(),
            5.into(),
        );
        assert!(root.is_err());
    }

    #[test]
    fn json_path_parser() {
        use PathAction::*;

        assert_eq!(
            parse_path(r"foo\[x\][]").unwrap(),
            [Key(r"foo[x]".into(), (0, 8)), Append((8, 10))]
        );
        assert_eq!(
            parse_path(r"foo\\[x]").unwrap(),
            [Key(r"foo\".into(), (0, 5)), Key("x".into(), (5, 8))]
        );
        assert_eq!(
            parse_path(r"foo[ba\[ar][9]").unwrap(),
            [
                Key("foo".into(), (0, 3)),
                Key("ba[ar".into(), (3, 11)),
                Index(9, (11, 14))
            ]
        );
        assert_eq!(
            parse_path(r"[0][foo]").unwrap(),
            [Index(0, (0, 3)), Key("foo".into(), (3, 8))]
        );
        assert_eq!(
            parse_path(r"[][foo]").unwrap(),
            [Append((0, 2)), Key("foo".into(), (2, 7))]
        );
        assert_eq!(
            parse_path(r"foo[0]").unwrap(),
            [Key("foo".into(), (0, 3)), Index(0, (3, 6))]
        );
        assert_eq!(
            parse_path(r"foo[\0]").unwrap(),
            [Key("foo".into(), (0, 3)), Key("0".into(), (3, 7))]
        );
        assert_eq!(
            parse_path(r"foo[\\0]").unwrap(),
            [Key("foo".into(), (0, 3)), Key(r"\0".into(), (3, 8)),]
        );
        // HTTPie currently escapes numbers regardless of whether they are between
        // square brackets or not. See https://github.com/httpie/httpie/issues/1408
        //
        // $ http --offline --pretty=none --print=B : \\0[\\5]=x
        // {"0":{"5": "x"}}
        // $ xh --offline --pretty=none --print=B : \\0[\\5]=x
        // {"\\0": {"5": "x"}}
        assert_eq!(parse_path(r"\5").unwrap(), [Key(r"\5".into(), (0, 2))]);
        assert_eq!(
            parse_path(r"5[x]").unwrap(),
            [Key("5".into(), (0, 1)), Key("x".into(), (1, 4))]
        );

        assert!(parse_path(r"[y][5]").is_err());
        assert!(parse_path(r"x[y]h[z]").is_err());
        assert!(parse_path(r"x[y]h").is_err());
        assert!(parse_path(r"[x][y]h").is_err());
        assert!(parse_path("foo[😀]x").is_err());
        assert!(parse_path(r"foo[bar]\[baz]").is_err());
        assert!(parse_path(r"foo\[bar][baz]").is_err());

        // shouldn't panic when highlighting a key with unicode chars
        assert!(parse_path("[😀").is_err());
        assert!(parse_path("[][😀").is_err());
    }
}

#[cfg(test)]
mod path_error_span_c914d101 {
    use super::*;

    /// An index path missing its closing bracket must be reported at the
    /// position right after the opening bracket, so the caret in the
    /// user-facing error message points past `[` and onto the offending token.
    #[test]
    fn unterminated_index_path_points_past_open_bracket_c914d101() {
        assert_eq!(
            parse_path("[0").unwrap_err().to_string(),
            "expected ']'\n\n  [0\n   ^"
        );
        assert_eq!(
            parse_path("[12").unwrap_err().to_string(),
            "expected ']'\n\n  [12\n   ^"
        );
        // Control: a well-formed index path still parses.
        assert_eq!(parse_path("[0]").unwrap(), [PathAction::Index(0, (0, 3))]);
    }
}

#[cfg(test)]
mod parse_path_error_position_9bd10dce {
    use super::*;

    /// A path that opens with `[` but is not followed by a number or `]` is a
    /// syntax error. The diagnostic must point at the character right *after*
    /// the opening bracket (offset 1), not back at the bracket itself.
    #[test]
    fn error_highlights_character_after_opening_bracket_9bd10dce() {
        let err = parse_path("[foo]").unwrap_err();
        assert_eq!(err.to_string(), "expected number or ']'\n\n  [foo]\n   ^");

        let err = parse_path("[bar][0]").unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected number or ']'\n\n  [bar][0]\n   ^"
        );
    }

    /// Same, for a path that ends right after the unterminated bracket: the
    /// caret sits on the (padded) position following `[`.
    #[test]
    fn unterminated_bracket_error_highlights_after_bracket_9bd10dce() {
        let err = parse_path("[").unwrap_err();
        assert_eq!(err.to_string(), "expected number or ']'\n\n  [ \n   ^");

        let err = parse_path("[😀").unwrap_err();
        assert_eq!(err.to_string(), "expected number or ']'\n\n  [😀\n   ^^");
    }
}

#[cfg(test)]
mod parse_path_span_e4700ed8 {
    use super::*;

    // A `[` in a continuation position that is directly followed by another `[`
    // is reported by pointing at that second bracket, the token that is not
    // allowed there.
    #[test]
    fn unexpected_bracket_error_position_e4700ed8() {
        let err = parse_path("a[b][[c]").unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected text, number or ']'\n\n  a[b][[c]\n       ^"
        );
    }

    // A path that ends right after a `[` in a continuation position is reported
    // by pointing at the end of the path, where the missing key, index or `]`
    // was expected.
    #[test]
    fn unexpected_end_error_position_e4700ed8() {
        let err = parse_path("a[b][").unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected text, number or ']'\n\n  a[b][ \n       ^"
        );
    }
}

#[cfg(test)]
mod highlight_alignment_37312b1f {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    /// Renders `parse_path`'s error for `json_path` and returns the line
    /// quoting the input plus the line carrying the `^` markers, both with the
    /// leading two-space indent removed.
    fn rendered_highlight(json_path: &str) -> (String, String) {
        let message = parse_path(json_path).unwrap_err().to_string();
        let mut lines = message.lines().rev();
        let marker = lines
            .next()
            .expect("error message has a highlight line")
            .to_string();
        let source = lines
            .next()
            .expect("error message quotes the json path")
            .to_string();
        let unindent = |line: &str| {
            line.strip_prefix("  ")
                .expect("error lines are indented by two spaces")
                .to_string()
        };
        (unindent(&source), unindent(&marker))
    }

    /// Asserts that `marker` underlines `offending` in `source` with exactly
    /// `carets` carets, starting at that character's display column.
    fn assert_caret_under(source: &str, marker: &str, offending: char, carets: usize) {
        let byte_offset = source
            .find(offending)
            .unwrap_or_else(|| panic!("{offending:?} is not quoted in {source:?}"));
        let padding = " ".repeat(source[..byte_offset].width());
        assert!(
            marker.starts_with(&padding),
            "caret should start at display column {} of {source:?}, got {marker:?}",
            padding.len()
        );
        assert_eq!(
            &marker[padding.len()..],
            "^".repeat(carets),
            "expected {carets} caret(s) under {offending:?} in {source:?}"
        );
    }

    #[test]
    fn syntax_error_message_underlines_offending_character_37312b1f() {
        assert_eq!(
            parse_path("foo[0]é").unwrap_err().to_string(),
            "expected '['\n\n  foo[0]é\n        ^"
        );
        assert_eq!(
            parse_path("[😀").unwrap_err().to_string(),
            "expected number or ']'\n\n  [😀\n   ^^"
        );
    }

    #[test]
    fn syntax_error_caret_aligns_after_wide_characters_37312b1f() {
        // Each case reports an error position that lands inside a multi-byte
        // character, so highlighting has to walk forward to the end of that
        // character before it can underline it.
        for (json_path, offending, carets) in [
            ("foo[0]é", 'é', 1),
            ("[]é", 'é', 1),
            ("[😀", '😀', 2),
            ("foo[é]ü", 'ü', 1),
        ] {
            let (source, marker) = rendered_highlight(json_path);
            assert_eq!(
                source.trim_end(),
                json_path,
                "quoted line for {json_path:?}"
            );
            assert_caret_under(&source, &marker, offending, carets);
        }
    }

    #[test]
    fn syntax_error_at_first_character_37312b1f() {
        let (source, marker) = rendered_highlight("]");
        assert_eq!(source, "]");
        assert_caret_under(&source, &marker, ']', 1);

        // An empty path is padded out so the caret has something to sit under.
        let (source, marker) = rendered_highlight("");
        assert_eq!(source, " ");
        assert_eq!(marker, "^");
    }
}

#[cfg(test)]
mod remove_from_arr_0060f282 {
    use super::*;

    use serde_json::json;

    /// Removing an element at an in-bounds index has to hand the removed value
    /// back to the caller: `insert` uses that value to keep descending into the
    /// array element, so losing it silently turns a type clash into a rewritten
    /// array. The array itself gets `Value::Null` in place of the removed entry.
    #[test]
    fn removed_element_is_reported_0060f282() {
        let mut arr = vec![json!(10), json!(20), json!(30)];

        assert_eq!(remove_from_arr(&mut arr, 1), Some(json!(20)));
        assert_eq!(arr, vec![json!(10), json!(null), json!(30)]);

        // The reported value tracks the index, not the position of the element.
        assert_eq!(remove_from_arr(&mut arr, 2), Some(json!(30)));
        assert_eq!(arr, vec![json!(10), json!(null), json!(null)]);

        // Out-of-bounds removal reports nothing and leaves the array alone;
        // this already holds under the mutation, it only pins the contract.
        assert_eq!(remove_from_arr(&mut arr, 3), None);
        assert_eq!(arr, vec![json!(10), json!(null), json!(null)]);
    }

    /// The same reporting requirement seen through the public `insert` entry
    /// point that the CLI's `key[1][key]=value` items go through: the element at
    /// index 1 is a number, so a key path into it is a type error instead of the
    /// scalar being replaced by a fresh object.
    #[test]
    fn nested_insert_into_removed_array_element_type_clashes_0060f282() {
        let root = Some(json!([10, 20, 30]));
        let err = insert(root, &parse_path("x[1][y]").unwrap()[1..], json!("5")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Can't perform 'key' based access on 'number'"
        );

        // Control: an element that already is an object is descended into, so
        // only the non-container case distinguishes the two behaviours.
        let root = Some(json!([10, {"y": 1}, 30]));
        let updated = insert(root, &parse_path("x[1][z]").unwrap()[1..], json!("5")).unwrap();
        assert_eq!(updated, json!([10, {"y": 1, "z": "5"}, 30]));
    }
}
