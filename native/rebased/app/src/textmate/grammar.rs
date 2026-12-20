//! Match top-level TextMate scopes with bounded, line-local expressions.
use super::*;
use crate::colors::Editor;
use regex::{Regex, RegexBuilder};
use std::collections::HashSet;
use std::ops::Range;

#[derive(Clone, Copy)]
enum Kind {
    Comment,
    Keyword,
    String,
    Number,
    Function,
}

impl Kind {
    fn from_scope(scope: &str) -> Option<Self> {
        Some(match scope.split('.').next()? {
            "comment" => Self::Comment,
            "string" | "markup" => Self::String,
            "constant" if scope.contains("numeric") => Self::Number,
            "keyword" | "storage" | "constant" | "support" | "variable" => Self::Keyword,
            "entity" | "function" => Self::Function,
            _ => return None,
        })
    }

    fn color(self, e: Editor) -> u32 {
        match self {
            Self::Comment => e.comment,
            Self::String => e.string,
            Self::Number => e.number,
            Self::Keyword => e.keyword,
            Self::Function => e.function,
        }
    }
}

pub(super) struct Rule {
    matcher: Regex,
    style: Kind,
}

impl Rule {
    fn parse(item: &Value) -> Option<Self> {
        let style = Kind::from_scope(item.get("name")?.as_str()?)?;
        let source = match item.get("match").and_then(Value::as_str) {
            Some(expr) => expr.to_owned(),
            None => {
                let begin = item.get("begin")?.as_str()?;
                let end = item.get("end")?.as_str()?;
                format!("(?:{begin}).*?(?:(?:{end})|$)")
            }
        };
        if source.len() > 1024 {
            return None;
        }
        let matcher = RegexBuilder::new(&source)
            .size_limit(128 * 1024)
            .dfa_size_limit(64 * 1024)
            .nest_limit(48)
            .build()
            .ok()?;
        (!matcher.is_match("")).then_some(Self { matcher, style })
    }
}

struct Rules<'a> {
    source: &'a Value,
    seen: HashSet<&'a str>,
    remaining: &'a mut usize,
    skipped: &'a mut usize,
    out: Vec<Rule>,
}

impl<'a> Rules<'a> {
    fn read(&mut self, item: &'a Value, depth: usize) {
        if depth > 16 || *self.remaining == 0 {
            *self.skipped += 1;
            return;
        }
        *self.remaining -= 1;
        if let Some(target) = item.get("include").and_then(Value::as_str) {
            if let Some(name) = target.strip_prefix('#') {
                if !self.seen.insert(name) {
                    return;
                }
                if let Some(next) = self.source.get("repository").and_then(|v| v.get(name)) {
                    self.read(next, depth + 1);
                    return;
                }
            }
            *self.skipped += 1;
        } else if item.get("match").is_some() || item.get("begin").is_some() {
            if let Some(rule) = Rule::parse(item) {
                self.out.push(rule);
            } else {
                *self.skipped += 1;
            }
        } else if let Some(patterns) = item.get("patterns").and_then(Value::as_array) {
            for child in patterns {
                if *self.remaining == 0 {
                    *self.skipped += 1;
                    break;
                }
                self.read(child, depth + 1);
            }
        }
    }
}

impl Profile {
    pub(super) fn grammar(&mut self, data: &Value, remaining: &mut usize, skipped: &mut usize) {
        if let Some(scope) = word(&data["scopeName"]) {
            self.scope = scope.to_string();
        }
        for ext in strings(&data["fileTypes"]).take(64) {
            self.add_extension(ext);
            if !ext.starts_with('.') && self.filenames.len() < 128 {
                self.filenames.push(ext.to_lowercase());
            }
        }
        let mut rules = Rules {
            source: data,
            seen: HashSet::new(),
            remaining,
            skipped,
            out: Vec::new(),
        };
        rules.read(data, 0);
        self.rules.extend(rules.out);
    }

    pub(crate) fn spans(&self, text: &str, editor: Editor) -> Vec<(Range<usize>, gpui::HighlightStyle)> {
        if text.len() > 4096 {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for (index, rule) in self.rules.iter().enumerate() {
            for matched in rule.matcher.find_iter(text).take(256) {
                if !matched.is_empty() {
                    hits.push((matched.start(), index, matched.end()));
                }
                if hits.len() >= 512 {
                    break;
                }
            }
            if hits.len() >= 512 {
                break;
            }
        }
        hits.sort_unstable();
        let mut next = 0;
        hits.into_iter()
            .filter_map(|(start, index, end)| {
                if start < next {
                    return None;
                }
                next = end;
                let color = self.rules[index].style.color(editor);
                Some((
                    start..end,
                    gpui::HighlightStyle {
                        color: Some(gpui::rgb(color).into()),
                        ..Default::default()
                    },
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_textmate_includes_are_bounded_and_overlapping_rules_respect_order() {
        let source = serde_json::json!({
            "patterns":[{"include":"#comments"},{"match":"\\b(let|const)\\b","name":"keyword.control.demo"},
                {"name":"string.quoted.demo","begin":"\"","end":"\""},
                {"match":"(?=Unsupported)","name":"keyword.control"},{"include":"#cycle"}],
            "repository":{"comments":{"patterns":[{"name":"comment.line.demo","match":"##.*$"}]},"cycle":{"include":"#cycle"}}
        });
        let mut profile = Profile::default();
        let mut skipped = 0;
        let mut limit = 32;
        profile.grammar(&source, &mut limit, &mut skipped);
        assert_eq!(profile.rules.len(), 3);
        assert_eq!(skipped, 1);
        let sample = "let 项目 = \"const\" ## let";
        let hits = profile.spans(sample, Editor::from_name("Islands Dark"));
        assert_eq!(
            hits.iter().map(|(range, _)| &sample[range.clone()]).collect::<Vec<_>>(),
            ["let", "\"const\"", "## let"]
        );
        assert!(profile.spans(&"let ".repeat(2048), Editor::from_name("Islands Dark")).is_empty());
    }
}
