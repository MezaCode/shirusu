//! How one file is indented: what the user chose for it, what `.editorconfig`
//! says, what its kind needs (Makefiles), or what is in it already.

use ropey::Rope;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub spaces: Option<bool>,
    pub width: Option<usize>,
    /// Done when saving; only `.editorconfig` asks for these.
    pub trim: Option<bool>,
    pub final_newline: Option<bool>,
}

impl Style {
    /// What is set here, and the rest from `other`.
    pub fn or(self, other: Style) -> Style {
        Style {
            spaces: self.spaces.or(other.spaces),
            width: self.width.or(other.width),
            trim: self.trim.or(other.trim),
            final_newline: self.final_newline.or(other.final_newline),
        }
    }
}

pub fn of(path: Option<&Path>, text: &Rope, markdown: bool) -> Style {
    let written = path.map(editorconfig).unwrap_or_default();
    let kind = path.map(by_name).unwrap_or_default();
    written.or(kind).or(if markdown { Style::default() } else { detect(text) })
}

/// Files that do not work with spaces.
fn by_name(p: &Path) -> Style {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let make = matches!(name.as_str(), "makefile" | "gnumakefile" | "bsdmakefile" | "kbuild") || name.starts_with("makefile.") || name.ends_with(".mk") || name.ends_with(".mak");
    if make || name.ends_with(".go") || name == "go.mod" || name == ".gitmodules" {
        return Style { spaces: Some(false), ..Default::default() };
    }
    Style::default()
}

/// What most of the indented lines do.
fn detect(text: &Rope) -> Style {
    let (mut tabs, mut spaces) = (0, 0);
    let mut steps = [0usize; 9];
    let mut last = 0usize;
    for line in text.lines().take(3000) {
        let mut n = 0;
        let mut first = None;
        let mut blank = true;
        for c in line.chars().take(200) {
            match c {
                ' ' | '\t' => {
                    first.get_or_insert(c);
                    n += 1;
                }
                '\n' => break,
                // The inside of a /** comment */ is one to the right.
                '*' if n % 2 == 1 => break,
                _ => {
                    blank = false;
                    break;
                }
            }
        }
        if blank {
            continue;
        }
        match first {
            Some('\t') => {
                tabs += 1;
                last = 0;
                continue;
            }
            Some(_) if n >= 2 => spaces += 1,
            _ => {}
        }
        if n > last && n - last <= 8 {
            steps[n - last] += 1;
        }
        last = n;
    }
    if tabs >= 2 && tabs > spaces * 2 {
        return Style { spaces: Some(false), ..Default::default() };
    }
    if spaces < 3 || spaces <= tabs * 2 {
        return Style::default();
    }
    let width = [2, 3, 4, 8].into_iter().max_by_key(|&w| (steps[w], std::cmp::Reverse(w))).filter(|&w| steps[w] >= 2);
    Style { spaces: Some(true), width, ..Default::default() }
}

/// Everything the `.editorconfig` files above a file say about it.
fn editorconfig(path: &Path) -> Style {
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    for dir in path.ancestors().skip(1).take(64) {
        let Ok((bytes, _)) = crate::fileio::read_regular(&dir.join(".editorconfig"), 1 << 20) else { continue };
        let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string();
        let top = text.lines().take_while(|l| !l.trim_start().starts_with('[')).any(|l| l.to_lowercase().replace(' ', "").trim() == "root=true");
        files.push((dir.to_path_buf(), text));
        if top {
            break;
        }
    }
    let mut set = std::collections::HashMap::new();
    // The nearest file has the last word.
    for (dir, text) in files.iter().rev() {
        let Ok(rel) = path.strip_prefix(dir) else { continue };
        let mut fits = false;
        for l in text.lines().map(str::trim) {
            if l.is_empty() || l.starts_with(['#', ';']) {
                continue;
            }
            if let Some(g) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                fits = matches(g, rel);
            } else if let Some((k, v)) = l.split_once('=').filter(|_| fits) {
                let v = v.split([';', '#']).next().unwrap_or_default();
                set.insert(k.trim().to_lowercase(), v.trim().to_lowercase());
            }
        }
    }
    let get = |k: &str| set.get(k).map(String::as_str);
    let number = |k: &str| get(k).and_then(|v| v.parse::<usize>().ok()).filter(|n| (1..=64).contains(n));
    let yes = |k: &str| get(k).and_then(|v| v.parse::<bool>().ok());
    let spaces = match get("indent_style") {
        Some("space") => Some(true),
        Some("tab") => Some(false),
        _ => None,
    };
    let (size, tab) = (number("indent_size"), number("tab_width"));
    Style { spaces, width: if spaces == Some(false) { tab.or(size) } else { size.or(tab) }, trim: yes("trim_trailing_whitespace"), final_newline: yes("insert_final_newline") }
}

fn matches(glob: &str, rel: &Path) -> bool {
    if glob.len() > 1000 {
        return false;
    }
    let g = match glob.strip_prefix('/') {
        Some(g) => g.to_string(),
        None if glob.contains('/') => glob.to_string(),
        None => format!("**/{glob}"),
    };
    regex::Regex::new(&format!("^(?s:{})$", pattern(&g))).is_ok_and(|r| r.is_match(&rel.to_string_lossy()))
}

/// The regular expression of a pattern: `*` stays in a folder, `**` does not.
fn pattern(glob: &str) -> String {
    let g: Vec<char> = glob.chars().collect();
    let mut out = String::new();
    let plain = |c: char| regex::escape(&c.to_string());
    // Of each open brace: whether it stands for alternatives.
    let mut open = 0;
    let mut i = 0;
    while i < g.len() {
        let rest = &g[i..];
        let until = |c: char| rest.iter().position(|x| *x == c);
        match g[i] {
            '\\' if rest.len() > 1 => {
                out += &plain(rest[1]);
                i += 1;
            }
            '/' if rest.starts_with(&['/', '*', '*', '/']) => {
                out += "/(?:.*/)?";
                i += 3;
            }
            '*' if i == 0 && rest.starts_with(&['*', '*', '/']) => {
                out += "(?:.*/)?";
                i += 2;
            }
            '*' if rest.get(1) == Some(&'*') => {
                out += ".*";
                i += 1;
            }
            '*' => out += "[^/]*",
            '?' => out += "[^/]",
            '[' => match until(']').filter(|&e| e > 1 && !rest[..e].contains(&'/')) {
                Some(e) => {
                    let not = matches!(rest[1], '!' | '^');
                    let inside: String = rest[1 + not as usize..e].iter().flat_map(|c| if *c == '-' { "-".into() } else { plain(*c) }.chars().collect::<Vec<_>>()).collect();
                    out += &format!("[{}{inside}]", if not { "^/" } else { "" });
                    i += e;
                }
                None => out += "\\[",
            },
            '{' => {
                let end = until('}');
                let inside: String = rest[1..end.unwrap_or(1)].iter().collect();
                let range = inside.split_once("..").and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)));
                if let Some((a, b)) = range.filter(|(a, b)| a.abs_diff(*b) <= 1000) {
                    let all: Vec<String> = (a.min(b)..=a.max(b)).map(|n| n.to_string()).collect();
                    out += &format!("(?:{})", all.join("|"));
                    i += end.unwrap();
                } else if closes(rest) {
                    out += "(?:";
                    open += 1;
                } else {
                    out += "\\{";
                }
            }
            ',' if open > 0 => out.push('|'),
            '}' if open > 0 => {
                out.push(')');
                open -= 1;
            }
            c => out += &plain(c),
        }
        i += 1;
    }
    out
}

/// Whether the brace at the start is closed and holds more than one thing.
fn closes(rest: &[char]) -> bool {
    let (mut deep, mut several) = (0, false);
    for (i, c) in rest.iter().enumerate() {
        match c {
            _ if i > 0 && rest[i - 1] == '\\' => {}
            '{' => deep += 1,
            ',' if deep == 1 => several = true,
            '}' => {
                deep -= 1;
                if deep == 0 {
                    return several;
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (g, yes, no) in [
            ("*", "a a.b x/y/z", ""),
            ("*.js", "a.js x/a.js", "a.jsx ajs"),
            ("lib/**.js", "lib/a.js lib/x/y/a.js", "a.js x/lib/a.js lib/a.ts"),
            ("lib/*.js", "lib/a.js", "lib/x/a.js"),
            ("src/**/x.c", "src/x.c src/a/b/x.c", "src/ax.c x.c"),
            ("/top.c", "top.c", "x/top.c"),
            ("a{1..3}", "a1 a3 x/a2", "a0 a4 a12"),
            ("a{-2..1}", "a-2 a0 a1", "a-3 a2"),
            ("*.{a,b{c,d}}", "x.a x.bc x.bd", "x.b x.c"),
            ("{a}.x", "{a}.x", "a.x"),
            ("a{b", "a{b", "ab"),
            ("a[!bc]d", "axd", "abd a/d"),
            ("a[b-d]", "ab ac ad", "ae a-"),
            ("a[b", "a[b", "ab"),
            ("a\\*b", "a*b", "axb"),
            ("a?.c", "ab.c", "a.c a/.c"),
            ("a+(b).c", "a+(b).c", "aab.c"),
        ] {
            for (names, want) in [(yes, true), (no, false)] {
                for n in names.split_whitespace() {
                    assert_eq!(matches(g, Path::new(n)), want, "{g} {n}");
                }
            }
        }
    }

    fn seen(t: &str) -> (Option<bool>, Option<usize>) {
        let s = of(None, &Rope::from_str(t), false);
        (s.spaces, s.width)
    }

    #[test]
    fn what_is_there_already() {
        assert_eq!(seen("a {\n\tb\n\tc\n}\n"), (Some(false), None));
        assert_eq!(seen("a:\n  b:\n    c\n  d:\n    e\n"), (Some(true), Some(2)));
        assert_eq!(seen("a {\n    b {\n        c\n    }\n}\nd {\n    e\n}\n"), (Some(true), Some(4)));
        // Too little to tell.
        assert_eq!(seen("a\n  b\n"), (None, None));
        assert_eq!(seen(""), (None, None));
        // Comments are one to the right.
        assert_eq!(seen("/**\n * a\n * b\n * c\n */\nx {\n\ty\n\tz\n}\n"), (Some(false), None));
    }

    #[test]
    fn makefiles_and_editorconfig() {
        let d = std::env::temp_dir().join(format!("shirusu-indent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub/deep")).unwrap();
        std::fs::write(d.join(".editorconfig"), "root = true\n# all\n[*]\nindent_style = space\nindent_size = 2\ntrim_trailing_whitespace = true\n\n[*.{py,rs}]\nindent_size=4 ; four\n[Makefile]\nindent_style=tab\n[/top.c]\nindent_size=3\n[sub/**.txt]\nindent_size = 5\n").unwrap();
        std::fs::write(d.join("sub/deep/.editorconfig"), "[*]\ninsert_final_newline=true\nindent_size=99999\n[*.py]\nindent_style=tab\ntab_width = 8\n").unwrap();
        let e = Rope::from_str("\ta\n\tb\n\tc\n");
        let s = |f: &str| of(Some(&d.join(f)), &e, false);
        assert_eq!((s("a.js").spaces, s("a.js").width, s("a.js").trim), (Some(true), Some(2), Some(true)));
        assert_eq!(s("sub/a.py").width, Some(4));
        assert_eq!((s("Makefile").spaces, s("top.c").width, s("sub/top.c").width), (Some(false), Some(3), Some(2)));
        assert_eq!((s("sub/deep/x.txt").width, s("sub/deep/x.txt").final_newline), (None, Some(true)));
        assert_eq!((s("sub/deep/a.py").spaces, s("sub/deep/a.py").width), (Some(false), Some(8)));
        std::fs::remove_file(d.join(".editorconfig")).unwrap();
        assert_eq!(of(Some(&d.join("Makefile")), &Rope::new(), false).spaces, Some(false));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
