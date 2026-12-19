//! File name exclusions and path masks shared by the project tree and search.
#[derive(Clone, Debug, Default)]
pub struct FileMasks {
    ignored: Vec<String>,
    scope: Vec<String>,
}

fn patterns(text: &str) -> Vec<String> {
    text.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| part.replace('\\', "/"))
        .collect()
}

fn matches(mut mask: &str, mut name: &str) -> bool {
    let mut star = None;
    while !name.is_empty() {
        let next = mask.chars().next();
        if next == Some('*') {
            mask = &mask[1..];
            if mask.is_empty() {
                return true;
            }
            star = Some((mask, name));
            continue;
        }
        let ch = name.chars().next().unwrap();
        if let Some(token) = next.filter(|c| *c == '?' || c.eq_ignore_ascii_case(&ch)) {
            name = &name[ch.len_utf8()..];
            mask = &mask[token.len_utf8()..];
        } else if let Some((suffix, rest)) = star {
            mask = suffix;
            name = &rest[rest.chars().next().unwrap().len_utf8()..];
            star = Some((suffix, name));
        } else {
            return false;
        }
    }
    mask.bytes().all(|ch| ch == b'*')
}

impl FileMasks {
    pub fn new(ignored: &str, scope: &str) -> Self {
        Self {
            ignored: patterns(ignored),
            scope: patterns(scope),
        }
    }

    pub fn ignores_name(&self, name: &str) -> bool {
        self.ignored.iter().any(|pattern| matches(pattern, name))
    }

    pub fn includes(&self, path: &str) -> bool {
        if !self.ignored.is_empty() && path.split('/').any(|part| self.ignores_name(part)) {
            return false;
        }
        if self.scope.is_empty() {
            return true;
        }
        let file = path.rsplit('/').next().unwrap_or(path);
        self.scope
            .iter()
            .any(|pattern| matches(pattern, if pattern.contains('/') { path } else { file }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_file_masks_cover_directory_names_and_unicode_files() {
        let masks = FileMasks::new(" *.tmp ; target ; .cache;", "src/*.rs;*.md;测试?.txt");
        assert!(masks.includes("src/目录/Lib.RS"));
        assert!(masks.includes("docs/README.md"));
        assert!(masks.includes("测试文.txt"));
        assert!(!masks.includes("测试文件.txt"));
        assert!(!masks.includes("target/README.md"));
        assert!(!masks.includes("src/.cache/test.rs"));
        assert!(!masks.includes("else/main.rs"));
        assert!(!masks.includes("src/file.tmp"));
        assert!(FileMasks::default().includes("src/.cache/test.rs"));
        assert!(matches("*a*b*c", "aabbaacabc"));
        assert!(matches("*a*b*c", "aabbaac"));
        assert!(!matches("*a*b*c", "bbaac"));
        assert!(matches("**", ""));
    }
}
