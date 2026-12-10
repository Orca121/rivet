//! The Rust port of `docstring_formatter.py`.
//!
//! `convert_markdown_code_blocks` rewrites CommonMark fenced code blocks as
//! reST `code-block` directives. It is a line scan, not a parser.

#![forbid(unsafe_code)]

use serde_json::Value;

/// Port of `convert_markdown_code_blocks` (`docstring_formatter.py:390`).
pub fn convert_markdown_code_blocks(docstring: Value) -> Result<Value, String> {
    let Some(text) = docstring.as_str() else {
        return Err(format!(
            "AttributeError: '{}' object has no attribute 'splitlines'",
            python_type_name(&docstring)
        ));
    };
    Ok(Value::String(convert(text)))
}

fn python_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) => {
            if number.is_i64() || number.is_u64() {
                "int"
            } else {
                "float"
            }
        }
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn convert(text: &str) -> String {
    let lines: Vec<String> = split_lines(text);
    let mut result: Vec<String> = Vec::new();
    let mut index = 0usize;
    let count = lines.len();
    while index < count {
        let Some(fence) = parse_fence(&lines[index]) else {
            result.push(lines[index].clone());
            index += 1;
            continue;
        };
        let mut content: Vec<String> = Vec::new();
        let mut scan = index + 1;
        let mut closed = false;
        while scan < count {
            if is_closing_fence(&lines[scan], fence.character, fence.length) {
                closed = true;
                break;
            }
            content.push(lines[scan].clone());
            scan += 1;
        }
        if !closed {
            result.push(lines[index].clone());
            index += 1;
            continue;
        }
        let mut directive = format!("{}.. code-block::", fence.indent);
        if !fence.info.is_empty() {
            directive.push(' ');
            directive.push_str(&fence.info);
        }
        result.push(directive);
        result.push(String::new());
        let content_indent = format!("{}   ", fence.indent);
        for line in content {
            if line.trim().is_empty() {
                result.push(String::new());
            } else {
                result.push(format!("{content_indent}{line}"));
            }
        }
        result.push(String::new());
        index = scan + 1;
    }
    result.join("\n")
}

struct Fence {
    indent: String,
    character: char,
    length: usize,
    info: String,
}

fn parse_fence(line: &str) -> Option<Fence> {
    let characters: Vec<char> = line.chars().collect();
    let mut position = 0usize;
    while position < characters.len() && matches!(characters[position], ' ' | '\t') {
        position += 1;
    }
    let indent: String = characters[..position].iter().collect();
    let &character = characters.get(position)?;
    if character != '`' && character != '~' {
        return None;
    }
    let start = position;
    while position < characters.len() && characters[position] == character {
        position += 1;
    }
    let length = position - start;
    if length < 3 {
        return None;
    }
    while position < characters.len() && matches!(characters[position], ' ' | '\t') {
        position += 1;
    }
    let info_start = position;
    while position < characters.len()
        && !characters[position].is_whitespace()
        && characters[position] != '`'
        && characters[position] != '~'
    {
        position += 1;
    }
    let info: String = characters[info_start..position].iter().collect();
    while position < characters.len() && matches!(characters[position], ' ' | '\t') {
        position += 1;
    }
    if position != characters.len() {
        return None;
    }
    Some(Fence {
        indent,
        character,
        length,
        info,
    })
}

fn is_closing_fence(line: &str, character: char, min_length: usize) -> bool {
    let stripped = line.trim();
    let characters: Vec<char> = stripped.chars().collect();
    characters.len() >= min_length && characters.iter().all(|value| *value == character)
}

/// `str.splitlines` for the common line endings.
fn split_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\n' => {
                lines.push(std::mem::take(&mut current));
            }
            '\r' => {
                lines.push(std::mem::take(&mut current));
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_a_fenced_block() {
        let input = "Text\n\n```python\nprint(1)\n```\n\nDone.";
        let output = convert(input);
        assert!(output.contains(".. code-block:: python"));
        assert!(output.contains("   print(1)"));
        assert!(!output.contains("```"));
    }

    #[test]
    fn keeps_an_unterminated_fence() {
        let input = "Before\n```\nno close";
        assert_eq!(convert(input), input);
    }

    #[test]
    fn ignores_an_inline_fence() {
        let input = "a ``` b";
        assert_eq!(convert(input), input);
    }
}
