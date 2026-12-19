//! Expansion of user templates and a bounded subset of HTML abbreviations.
use rebased_core::{file_masks::FileMasks, settings::Preferences};
use std::path::Path;

pub(super) struct Expansion {
    pub before: usize,
    pub text: String,
    pub caret: usize,
}

fn matches(patterns: &str, name: &str) -> bool {
    FileMasks::new("", patterns).includes(name)
}

fn live(template: &str, name: &str, indent: &str) -> (String, usize) {
    let mut output = String::new();
    let mut caret = None;
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix("$END$") {
            caret.get_or_insert(output.len());
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("$FILE_NAME$") {
            output.push_str(name);
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix(r"\n") {
            output.push('\n');
            output.push_str(indent);
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix(r"\t") {
            output.push('\t');
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix(r"\\") {
            output.push('\\');
            rest = tail;
        } else {
            let ch = rest.chars().next().unwrap();
            output.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    let end = caret.unwrap_or(output.len());
    (output, end)
}

pub(super) fn expand(prefix: &str, file: &Path, settings: &Preferences) -> Option<Expansion> {
    if prefix.len() > 4096 || prefix.is_empty() || prefix.ends_with(char::is_whitespace) {
        return None;
    }
    let name = file.file_name()?.to_str()?;
    let indent = &prefix[..prefix.len() - prefix.trim_start().len()];
    if indent.len() > 128 {
        return None;
    }
    if settings.live_enabled && !settings.live_key.is_empty() && !settings.live_body.is_empty() {
        if let Some(left) = prefix.strip_suffix(&settings.live_key) {
            if !left.ends_with(|c: char| c.is_alphanumeric() || c == '_') && matches(&settings.live_files, name) {
                let (text, caret) = live(&settings.live_body, name, indent);
                return Some(Expansion {
                    before: settings.live_key.len(),
                    text,
                    caret,
                });
            }
        }
    }
    if !settings.emmet_enabled || settings.emmet_files.trim_matches([';', ' ']).is_empty() || !matches(&settings.emmet_files, name) {
        return None;
    }
    let abbreviation = prefix.trim_start();
    if abbreviation.len() > 256 {
        return None;
    }
    let unit = if settings.hard_tabs {
        "\t".to_string()
    } else {
        " ".repeat(settings.tab_size as usize)
    };
    let (text, caret) = if abbreviation == "!" {
        let template = format!("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n{unit}<meta charset=\"UTF-8\">\n{unit}<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n{unit}<title>Document</title>\n</head>\n<body>\n{unit}$END$\n</body>\n</html>");
        live(&template.replace('\n', r"\n"), name, indent)
    } else {
        let mut html = Html {
            out: String::new(),
            caret: None,
            remaining: 100,
            unit,
            slash: settings.emmet_self_close,
        };
        html.elements(abbreviation, indent, 0, 1)?;
        let caret = html.caret.unwrap_or(html.out.len());
        (html.out, caret)
    };
    Some(Expansion {
        before: abbreviation.len(),
        text,
        caret,
    })
}

struct Html {
    out: String,
    caret: Option<usize>,
    remaining: usize,
    unit: String,
    slash: bool,
}

fn parse_tag(element: &str) -> Option<(&str, String)> {
    let end = element.find(['.', '#']).unwrap_or(element.len());
    let mut name = &element[..end];
    if name.is_empty() {
        name = "div";
    }
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return None;
    }
    let mut rest = &element[end..];
    let mut id = None;
    let mut classes = vec![];
    while !rest.is_empty() {
        let is_id = rest.starts_with('#');
        rest = &rest[1..];
        let length = rest.find(['.', '#']).unwrap_or(rest.len());
        let value = &rest[..length];
        if value.is_empty() || !value.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'$')) {
            return None;
        }
        if is_id {
            if id.replace(value).is_some() {
                return None;
            }
        } else {
            classes.push(value);
        }
        rest = &rest[length..];
    }
    let mut attributes = String::new();
    if let Some(id) = id {
        attributes.push_str(&format!(" id=\"{id}\""));
    }
    if !classes.is_empty() {
        attributes.push_str(&format!(" class=\"{}\"", classes.join(" ")));
    }
    Some((name, attributes))
}

impl Html {
    fn newline(&mut self, indent: &str) {
        self.out.push('\n');
        self.out.push_str(indent);
    }

    fn elements(&mut self, source: &str, indent: &str, depth: usize, index: usize) -> Option<()> {
        if depth > 16 {
            return None;
        }
        let (siblings, children) = source.split_once('>').map_or((source, None), |(a, b)| (a, Some(b)));
        let mut parts = siblings.split('+').peekable();
        let mut first = true;
        while let Some(part) = parts.next() {
            if part.is_empty() {
                return None;
            }
            let (element, count) = if let Some((name, n)) = part.split_once('*') {
                if name.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                (name, n.parse::<usize>().ok()?)
            } else {
                (part, 1)
            };
            if count == 0 || count > self.remaining {
                return None;
            }
            let (tag, attributes) = parse_tag(element)?;
            let child = children.filter(|_| parts.peek().is_none());
            let empty = matches!(
                tag,
                "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "source" | "track" | "wbr"
            );
            if empty && child.is_some() {
                return None;
            }
            for item in 1..=count {
                self.remaining = self.remaining.checked_sub(1)?;
                let index = if count == 1 { index } else { item };
                if !first {
                    self.newline(indent);
                }
                first = false;
                self.out.push('<');
                self.out.push_str(tag);
                self.out.push_str(&attributes.replace('$', &index.to_string()));
                if empty {
                    self.out.push_str(if self.slash { " />" } else { ">" });
                    continue;
                }
                self.out.push('>');
                if let Some(child) = child {
                    let next = format!("{indent}{}", self.unit);
                    self.newline(&next);
                    self.elements(child, &next, depth + 1, index)?;
                    self.newline(indent);
                } else {
                    self.caret.get_or_insert(self.out.len());
                }
                self.out.push_str("</");
                self.out.push_str(tag);
                self.out.push('>');
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_live_template_uses_utf8_byte_offsets_and_the_line_indent() {
        let mut options = Preferences::default();
        options.live_key = "注".into();
        options.live_files = "*.rs".into();
        options.live_body = r"// $FILE_NAME$\n// $END$!".into();
        let item = expand("    注", Path::new("包/程序.rs"), &options).unwrap();
        assert_eq!(item.before, "注".len());
        assert_eq!(item.text, "// 程序.rs\n    // !");
        assert_eq!(&item.text[item.caret..], "!");
        assert!(expand("其它注", Path::new("程序.rs"), &options).is_none());
        assert!(expand("注", Path::new("text.md"), &options).is_none());
        options.live_enabled = false;
        assert!(expand("注", Path::new("程序.rs"), &options).is_none());
    }

    #[test]
    fn m5_html_abbreviations_bound_nesting_and_repetition() {
        let mut opts = Preferences {
            hard_tabs: false,
            tab_size: 2,
            ..Default::default()
        };
        let file = Path::new("index.html");
        let item = expand("  ul>li.item$*2", file, &opts).unwrap();
        assert_eq!(
            item.text,
            "<ul>\n    <li class=\"item1\"></li>\n    <li class=\"item2\"></li>\n  </ul>"
        );
        assert!(item.text[item.caret..].starts_with("</li>"));
        assert_eq!(
            expand("#content>a+br", file, &opts).unwrap().text,
            "<div id=\"content\">\n  <a></a>\n  <br>\n</div>"
        );
        for text in [
            "",
            "   ",
            "div#x#y",
            "div>",
            "div.*4",
            "a*",
            "ul*100>li*100",
            "br>b",
            "a+b ",
            "x*0",
            "<div>",
            "a + b",
        ] {
            assert!(expand(text, file, &opts).is_none(), "{text}");
        }
        assert!(expand("p", Path::new("notes.txt"), &opts).is_none());
        opts.emmet_self_close = true;
        assert_eq!(expand("br", file, &opts).unwrap().text, "<br />");
        opts.emmet_enabled = false;
        assert!(expand("p", file, &opts).is_none());
    }
}
