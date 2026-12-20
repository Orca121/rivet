//! Literal and tab-stop expansion. No shell evaluation or command substitution.
use super::*;

pub(super) fn body(value: &Value) -> Option<Arc<str>> {
    let body = if let Some(text) = value.as_str() {
        text.to_owned()
    } else {
        let lines = value.as_array()?;
        if lines.len() > 256 {
            return None;
        }
        lines.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?.join("\n")
    };
    if body.is_empty() || body.len() > 8192 || body.contains('\0') {
        return None;
    }
    Some(Arc::from(body.replace("\r\n", "\n")))
}

impl Profile {
    pub(super) fn add_snippet(&mut self, key: &str, content: Arc<str>, remaining: &mut usize, skipped: &mut usize) {
        if *remaining == 0
            || key.len() > 64
            || key.contains(char::is_whitespace)
            || key.is_empty()
            || expand(&content, Path::new("file.txt"), "").is_none()
        {
            *skipped += 1;
            return;
        }
        *remaining -= 1;
        self.snippets.insert(key.to_owned(), content);
    }

    pub fn snippet(&self, prefix: &str, file: &Path) -> Option<(usize, String, usize)> {
        if prefix.len() > 4096 || prefix.is_empty() || self.snippets.is_empty() {
            return None;
        }
        let indent = &prefix[..prefix.len() - prefix.trim_start().len()];
        if indent.len() > 128 {
            return None;
        }
        let (key, content) = self
            .snippets
            .iter()
            .filter(|(key, _)| {
                prefix
                    .strip_suffix(key.as_str())
                    .is_some_and(|left| !left.ends_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
            })
            .max_by_key(|(key, _)| key.len())?;
        let (text, caret) = expand(content, file, indent)?;
        Some((key.len(), text, caret))
    }
}

fn expand(mut rest: &str, file: &Path, indent: &str) -> Option<(String, usize)> {
    let mut text = String::with_capacity(rest.len());
    let mut caret = None;
    let mut empty = None;
    while let Some(c) = rest.chars().next() {
        if text.len() > 32_768 {
            return None;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\n' => {
                text.push('\n');
                text.push_str(indent);
            }
            '\r' | '\0' => return None,
            '\\' if rest.starts_with(['$', '\\', '}', '\u{60}']) => {
                text.push(rest.chars().next()?);
                rest = &rest[1..];
            }
            '$' => {
                let token = if let Some(after) = rest.strip_prefix('{') {
                    let (token, left) = after.split_once('}')?;
                    if token.contains(['{', '$', '\n']) {
                        return None;
                    }
                    rest = left;
                    token
                } else {
                    let len = if rest.starts_with(|c: char| c.is_ascii_digit()) {
                        rest.bytes().take_while(u8::is_ascii_digit).count()
                    } else {
                        rest.bytes().take_while(|b| b.is_ascii_uppercase() || *b == b'_').count()
                    };
                    if len == 0 {
                        text.push('$');
                        continue;
                    }
                    let token = &rest[..len];
                    rest = &rest[len..];
                    token
                };
                let (id, fallback) = token.split_once(':').unwrap_or((token, ""));
                match id {
                    "TM_FILENAME" => text.push_str(file.file_name()?.to_str()?),
                    "TM_FILENAME_BASE" => text.push_str(file.file_stem()?.to_str()?),
                    "TM_SELECTED_TEXT" => text.push_str(fallback),
                    "0" => {
                        caret.get_or_insert(text.len());
                        text.push_str(fallback);
                    }
                    _ => {
                        let number = id.parse::<u16>().ok()?;
                        if fallback.is_empty() && empty.is_none_or(|(n, _)| number < n) {
                            empty = Some((number, text.len()));
                        }
                        text.push_str(fallback);
                    }
                }
            }
            _ => text.push(c),
        }
    }
    let pos = empty.map(|(_, offset)| offset).or(caret).unwrap_or(text.len());
    Some((text, pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_textmate_snippets_preserve_utf8_indentation_and_default_text() {
        let input = body(&serde_json::json!(["fn ${TM_FILENAME_BASE}(${1:名称}) {", "\t$0", "}"])).unwrap();
        let mut profile = Profile::default();
        let mut limit = 3;
        let mut skipped = 0;
        profile.add_snippet("fnc", input, &mut limit, &mut skipped);
        let path = Path::new("中文.rs");
        let (count, text, pos) = profile.snippet("  fnc", path).unwrap();
        assert_eq!(count, 3);
        assert_eq!(text, "fn 中文(名称) {\n  \t\n  }");
        assert_eq!(&text[pos..], "\n  }");
        assert_eq!(profile.snippet("afnc", path), None);
        assert!(expand("${TM_FILENAME/foo/bar/}", path, "").is_none());
        assert_eq!(expand("a$2b$1c$0", path, ""), Some(("abc".into(), 2)));
    }
}
