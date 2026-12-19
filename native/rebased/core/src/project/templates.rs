//! Plain file templates. Substitutions never evaluate code or read external files.
use crate::file_masks::FileMasks;
use crate::settings::Preferences;
use std::path::Path;

pub fn initial_bytes(name: &str, options: &Preferences) -> Vec<u8> {
    let mut out = String::new();
    if options.new_utf8_bom {
        out.push('\u{feff}');
    }
    let files = &options.template_files;
    if !options.template_enabled || !files.split(';').any(|s| !s.trim().is_empty()) || !FileMasks::new("", files).includes(name) {
        return out.into_bytes();
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default();
    let eol = if options.template_crlf { "\r\n" } else { "\n" };
    let replacements = [
        ("${NAME}", stem),
        ("${EXTENSION}", ext),
        ("${FILE_NAME}", name),
        (r"\\", "\\"),
        (r"\n", eol),
        (r"\t", "\t"),
    ];
    let mut template = options.template_body.as_str();
    while !template.is_empty() {
        if let Some((key, value)) = replacements.iter().find(|(key, _)| template.starts_with(key)) {
            out.push_str(value);
            template = &template[key.len()..];
        } else {
            let ch = template.chars().next().unwrap();
            out.push(ch);
            template = &template[ch.len_utf8()..];
        }
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_templates_preserve_utf8_and_do_not_expand_inserted_values() {
        let mut options = Preferences::default();
        assert!(initial_bytes("test.md", &options).is_empty());
        options.template_enabled = true;
        assert_eq!(initial_bytes("你好.md", &options), "# 你好\n".as_bytes());
        options.new_utf8_bom = true;
        options.template_crlf = true;
        options.template_body = r"${FILE_NAME}\n\t${NAME};${EXTENSION}\\n".into();
        assert_eq!(initial_bytes("${NAME}.md", &options), b"\xef\xbb\xbf${NAME}.md\r\n\t${NAME};md\\n");
        assert_eq!(initial_bytes("test.txt", &options), b"\xef\xbb\xbf");
        options.template_files.clear();
        assert_eq!(initial_bytes("test.md", &options), b"\xef\xbb\xbf");
    }
}
