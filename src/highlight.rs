//! Incremental, time-budgeted syntax highlighting on top of syntect.
//!
//! The parse state is checkpointed every `CHECKPOINT` lines. Lines are only
//! parsed up to what is on screen, a few milliseconds per frame, so opening a
//! huge file or jumping to its end never freezes the window.

use crate::theme::{ROLE_SCOPES, Role};
use ropey::Rope;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use syntect::highlighting::{
    Color, HighlightIterator, HighlightState, Highlighter, ScopeSelectors, StyleModifier, Theme,
    ThemeItem, ThemeSettings,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

const CHECKPOINT: usize = 32;
/// Beyond this many unparsed lines, highlight the view from a fresh state.
const APPROX_GAP: usize = 20_000;
/// Lines parsed above the view to settle the fresh state.
const APPROX_LEAD: usize = 300;
/// Lines longer than this (minified files) are shown unhighlighted.
const MAX_LINE_BYTES: usize = 8 * 1024;
/// A single line taking longer than this turns highlighting off for the
/// document: some grammars need minutes for lines made to be slow.
const MAX_LINE_TIME: Duration = Duration::from_millis(150);

/// The same for all lines that have to be parsed for one frame.
const MAX_JUMP_TIME: Duration = Duration::from_millis(600);

/// Processor time of this thread: a pause of the computer does not count.
fn busy() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills in the struct.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Make the regex engine give up early on patterns that explode. Ordinary
/// code stays far below this.
fn limit_regex_engine() {
    // SAFETY: plain setters of global defaults.
    unsafe {
        onig_sys::onig_set_retry_limit_in_match(20_000);
        onig_sys::onig_set_retry_limit_in_search(50_000);
    }
}

pub struct Syntaxes {
    pub set: SyntaxSet,
    pub theme: Theme,
}

static SYNTAXES: OnceLock<Syntaxes> = OnceLock::new();

/// Load the grammars on a background thread so the window opens instantly.
pub fn start_loading(ctx: eframe::egui::Context) {
    limit_regex_engine();
    std::thread::spawn(move || {
        let set = two_face::syntax::extra_newlines();
        let _ = SYNTAXES.set(Syntaxes { set, theme: role_theme() });
        ctx.request_repaint();
    });
}

/// Load the grammars on this thread (tests).
#[cfg(test)]
pub fn start_loading_blocking() {
    if get().is_none() {
        limit_regex_engine();
        let _ = SYNTAXES.set(Syntaxes { set: two_face::syntax::extra_newlines(), theme: role_theme() });
    }
}

pub fn get() -> Option<&'static Syntaxes> {
    SYNTAXES.get()
}

/// A syntect theme whose "colours" are role numbers.
fn role_theme() -> Theme {
    let role_color = |r: Role| Color { r: r as u8, g: 0, b: 0, a: 255 };
    let scopes = ROLE_SCOPES
        .iter()
        .filter_map(|(role, sel)| {
            Some(ThemeItem {
                scope: ScopeSelectors::from_str(sel).ok()?,
                style: StyleModifier { foreground: Some(role_color(*role)), background: None, font_style: None },
            })
        })
        .collect();
    Theme {
        name: Some("roles".into()),
        author: None,
        settings: ThemeSettings { foreground: Some(role_color(Role::Text)), ..Default::default() },
        scopes,
    }
}

/// Pick a grammar from a file name and the first line of the file.
pub fn detect(path: Option<&std::path::Path>, first_line: &str) -> Option<String> {
    let s = get()?;
    let by_path = path.and_then(|p| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        if let Some(n) = container_file(&name, first_line, &s.set) {
            return s.set.find_syntax_by_name(n);
        }
        // Whole file names first (Makefile, Dockerfile, .bashrc...), then extensions.
        s.set.find_syntax_by_extension(&name)
            .filter(|s| s.name != "nginx" || is_nginx(p, first_line))
            .or_else(|| other_name(p, &name, first_line, &s.set))
            .or_else(|| {
                let ext = p.extension()?.to_string_lossy().into_owned();
                s.set.find_syntax_by_extension(&ext).or_else(|| s.set.find_syntax_by_extension(&ext.to_lowercase()))
            })
            .or_else(|| extra_extension(&name).and_then(|n| s.set.find_syntax_by_name(n)))
    });
    let syn = by_path.or_else(|| s.set.find_syntax_by_first_line(first_line))?;
    if syn.name == "Plain Text" { None } else { Some(syn.name.clone()) }
}

/// `.conf` files are only nginx's if something says so.
fn is_nginx(p: &std::path::Path, first_line: &str) -> bool {
    p.to_string_lossy().to_lowercase().contains("nginx") || first_line.contains("nginx") || first_line.trim_end().ends_with('{')
}

/// Well-known names the grammars do not list.
fn other_name<'a>(p: &std::path::Path, name: &str, first_line: &str, set: &'a SyntaxSet) -> Option<&'a SyntaxReference> {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    let want: &[&str] = match (lower.as_str(), ext) {
        ("justfile" | ".justfile", _) | (_, "just") => &["Just", "Makefile"],
        ("config" | "known_config", "") if p.parent().is_some_and(|d| d.ends_with(".ssh")) => &["SSH Config"],
        (_, "jsonc" | "json5" | "code-workspace") => &["JSON"],
        (_, "conf") if !is_nginx(p, first_line) => &["INI"],
        _ => return None,
    };
    want.iter().find_map(|n| set.find_syntax_by_name(n))
}

/// Also colours the shell commands in `RUN`, unlike the plain one.
const DOCKERFILE: &str = "Dockerfile (with bash)";

/// `# syntax=docker/dockerfile:1` can only be a Dockerfile.
fn is_docker_directive(line: &str) -> bool {
    let l: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    l.strip_prefix("#syntax=").is_some_and(|l| l.contains("docker/dockerfile"))
}

/// Docker and Podman files, which the grammars mostly do not know by name.
fn container_file(name: &str, first_line: &str, set: &SyntaxSet) -> Option<&'static str> {
    if is_docker_directive(first_line) {
        return Some(DOCKERFILE);
    }
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    if matches!(ext, "dockerignore" | "containerignore") {
        return Some("Git Ignore");
    }
    if matches!(lower.as_str(), "containers.conf" | "registries.conf" | "storage.conf") {
        return Some("TOML");
    }
    if matches!(ext, "dockerfile" | "containerfile") {
        return Some(DOCKERFILE);
    }
    if let Some(rest) = lower.strip_prefix("dockerfile").or_else(|| lower.strip_prefix("containerfile")) {
        // `Dockerfile.go` builds a Go program, but `dockerfile.go` is one.
        let known = !ext.is_empty() && set.find_syntax_by_extension(ext).is_some();
        let variant = match rest.chars().next() {
            None => true,
            Some('.') => !known || name.starts_with(['D', 'C']) && !matches!(ext, "md" | "markdown" | "html" | "txt"),
            Some('-' | '_') => !known,
            _ => false,
        };
        if variant {
            return Some(DOCKERFILE);
        }
    }
    // Podman's systemd units (Quadlet). `.pod` is also Perl documentation and
    // `.build` a NAnt project, so those need to look like a unit.
    let unit = first_line.trim_start().starts_with(['[', '#', ';']);
    match ext {
        "container" | "volume" | "network" | "kube" | "image" => Some("INI"),
        "pod" | "build" if unit => Some("INI"),
        _ => None,
    }
}

/// File types Notepad++ knows that the grammars do not list.
fn extra_extension(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    Some(match ext {
        "nfo" | "diz" | "log" => return None,
        "ps1" | "psm1" | "psd1" => "PowerShell",
        "vbs" | "vba" | "bas" | "cls" => "VBScript",
        "iss" => "INI",
        "inf" | "reg" | "properties" | "cfg" | "conf" | "desktop" | "service" | "timer" | "socket" => "INI",
        "nsi" | "nsh" => "NSIS",
        "f90" | "f95" | "f03" | "f" | "for" => "Fortran (Modern)",
        "ahk" => "AutoHotkey",
        "qml" => "QML",
        "kt" | "kts" => "Kotlin",
        _ => return None,
    })
}

/// The grammar for the language name of a Markdown code block.
pub fn by_token(token: &str) -> Option<String> {
    let t = token.trim_matches(['{', '}', '.']).to_ascii_lowercase();
    let t = match t.as_str() {
        "shell" | "console" | "zsh" | "shellsession" | "sh-session" => "sh",
        "jsonc" | "json5" => "json",
        "js" | "mjs" | "node" => "javascript",
        "c++" => "cpp",
        "docker" | "dockerfile" | "containerfile" => return Some(get()?.set.find_syntax_by_name(DOCKERFILE)?.name.clone()),
        "compose" | "docker-compose" => "yaml",
        "golang" => "go",
        "text" | "txt" | "plain" | "plaintext" | "none" | "output" => return None,
        t => t,
    };
    Some(get()?.set.find_syntax_by_token(t)?.name.clone())
}

pub fn syntax_by_name(name: &str) -> Option<&'static SyntaxReference> {
    get()?.set.find_syntax_by_name(name)
}

/// One coloured piece of a line: byte range and role.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub role: u8,
}

#[derive(Clone)]
struct State {
    parse: ParseState,
    hl: HighlightState,
}

pub struct DocHighlight {
    pub syntax: Option<String>,
    /// checkpoints[k] is the state at the start of line k * CHECKPOINT.
    checkpoints: Vec<State>,
    /// State at the start of line `parsed_upto`.
    cur: Option<State>,
    parsed_upto: usize,
    cache: HashMap<usize, Arc<[Span]>>,
    /// Highlighting this text is too slow: it is shown plain.
    pub too_slow: bool,
}

impl DocHighlight {
    pub fn new(syntax: Option<String>) -> Self {
        let mut d = DocHighlight { syntax, checkpoints: Vec::new(), cur: None, parsed_upto: 0, cache: HashMap::new(), too_slow: false };
        d.reset();
        d
    }

    pub fn set_syntax(&mut self, syntax: Option<String>) {
        self.too_slow = false;
        self.syntax = syntax;
        self.reset();
    }

    fn initial_state(&self) -> Option<State> {
        let s = get()?;
        let syn = self.syntax.as_deref().and_then(|n| s.set.find_syntax_by_name(n))?;
        let hl = Highlighter::new(&s.theme);
        Some(State { parse: ParseState::new(syn), hl: HighlightState::new(&hl, ScopeStack::new()) })
    }

    fn reset(&mut self) {
        self.checkpoints.clear();
        self.cache.clear();
        self.parsed_upto = 0;
        self.cur = self.initial_state();
        if let Some(c) = &self.cur {
            self.checkpoints.push(c.clone());
        }
    }

    /// Forget everything from `line` on (called after an edit).
    pub fn invalidate_from(&mut self, line: usize) {
        if self.cur.is_none() && self.syntax.is_some() {
            // Grammars finished loading since this document was opened.
            self.reset();
            return;
        }
        self.cache.retain(|&l, _| l < line);
        if line >= self.parsed_upto {
            return;
        }
        let k = line / CHECKPOINT;
        self.checkpoints.truncate(k + 1);
        if let Some(st) = self.checkpoints.last() {
            self.parsed_upto = (self.checkpoints.len() - 1) * CHECKPOINT;
            self.cur = Some(st.clone());
        }
    }

    fn give_up(&mut self, n: usize) -> (Vec<Option<Arc<[Span]>>>, bool) {
        self.too_slow = true;
        self.cache.clear();
        self.checkpoints.truncate(1);
        self.parsed_upto = 0;
        self.cur = self.checkpoints.first().cloned();
        (vec![None; n], false)
    }

    /// Spans for lines `[first, last)`. `None` means "not highlighted yet"
    /// (draw plain text and ask for another frame).
    pub fn spans(&mut self, rope: &Rope, first: usize, last: usize, deadline: Instant) -> (Vec<Option<Arc<[Span]>>>, bool) {
        let n = last.saturating_sub(first);
        if self.too_slow {
            return (vec![None; n], false);
        }
        if self.cur.is_none() {
            if self.syntax.is_some() && get().is_some() {
                self.reset();
            }
            if self.cur.is_none() {
                return (vec![None; n], self.syntax.is_some() && get().is_none());
            }
        }
        let Some(s) = get() else { return (vec![None; n], true) };
        let highlighter = Highlighter::new(&s.theme);
        let total = rope.len_lines();
        let last = last.min(total);
        let mut out: Vec<Option<Arc<[Span]>>> = (first..last).map(|l| self.cache.get(&l).cloned()).collect();
        let mut pending = false;

        // Far beyond what has been parsed (a jump to the end of a huge file):
        // start from a clean state a little above the view instead of parsing
        // everything before it. Nearly always identical, and costs one frame.
        if first > self.parsed_upto + APPROX_GAP {
            if out.iter().any(Option::is_none) {
                let Some(mut st) = self.initial_state() else { return (out, false) };
                let mut line_buf = String::new();
                let began = busy();
                for l in first.saturating_sub(APPROX_LEAD)..last {
                    let t0 = busy();
                    let spans = parse_line(rope, l, &mut st, &highlighter, &s.set, &mut line_buf);
                    if busy() - t0 > MAX_LINE_TIME || busy() - began > MAX_JUMP_TIME {
                        return self.give_up(n);
                    }
                    if l >= first {
                        let arc: Arc<[Span]> = spans.into();
                        self.cache.insert(l, arc.clone());
                        out[l - first] = Some(arc);
                    }
                }
            }
            return (out, false);
        }

        // 1. Advance the running state towards the end of the visible range.
        let mut line_buf = String::new();
        while self.parsed_upto < last {
            if Instant::now() > deadline {
                pending = true;
                break;
            }
            let l = self.parsed_upto;
            let cur = self.cur.as_mut().unwrap();
            let t0 = busy();
            let spans = parse_line(rope, l, cur, &highlighter, &s.set, &mut line_buf);
            if busy() - t0 > MAX_LINE_TIME {
                return self.give_up(n);
            }
            if l >= first && l < last {
                let arc: Arc<[Span]> = spans.into();
                self.cache.insert(l, arc.clone());
                out[l - first] = Some(arc);
            }
            self.parsed_upto += 1;
            if self.parsed_upto % CHECKPOINT == 0 {
                self.checkpoints.push(self.cur.clone().unwrap());
            }
        }

        // 2. Lines already passed but not cached: re-parse from a checkpoint.
        if let Some(missing) = out.iter().position(|o| o.is_none()) {
            let l0 = first + missing;
            if l0 < self.parsed_upto {
                let k = l0 / CHECKPOINT;
                if let Some(cp) = self.checkpoints.get(k) {
                    let mut st = cp.clone();
                    let end = last.min(self.parsed_upto);
                    let began = busy();
                    for l in k * CHECKPOINT..end {
                        let t0 = busy();
                        let spans = parse_line(rope, l, &mut st, &highlighter, &s.set, &mut line_buf);
                        if busy() - t0 > MAX_LINE_TIME || busy() - began > MAX_JUMP_TIME {
                            return self.give_up(n);
                        }
                        if l >= first {
                            let arc: Arc<[Span]> = spans.into();
                            self.cache.insert(l, arc.clone());
                            out[l - first] = Some(arc);
                        }
                    }
                }
            }
        }
        if self.cache.len() > 4096 {
            self.cache.retain(|&l, _| l + 400 >= first && l <= last + 400);
        }
        (out, pending)
    }
}

fn parse_line(
    rope: &Rope,
    line: usize,
    st: &mut State,
    highlighter: &Highlighter,
    set: &SyntaxSet,
    buf: &mut String,
) -> Vec<Span> {
    let slice = rope.line(line);
    if slice.len_bytes() > MAX_LINE_BYTES {
        return Vec::new();
    }
    buf.clear();
    for chunk in slice.chunks() {
        buf.push_str(chunk);
    }
    if !buf.ends_with('\n') {
        buf.push('\n');
    }
    let Ok(ops) = st.parse.parse_line(buf, set) else {
        return Vec::new();
    };
    let mut spans = Vec::new();
    let mut pos = 0u32;
    for (style, text) in HighlightIterator::new(&mut st.hl, &ops, buf, highlighter) {
        let end = pos + text.len() as u32;
        let role = style.foreground.r;
        if role != Role::Text as u8 {
            if let Some(last) = spans.last_mut().filter(|s: &&mut Span| s.end == pos && s.role == role) {
                last.end = end;
            } else {
                spans.push(Span { start: pos, end, role });
            }
        }
        pos = end;
    }
    spans
}

/// All grammar names, for the Language menu.
pub fn language_names() -> Vec<&'static str> {
    let Some(s) = get() else { return Vec::new() };
    let mut v: Vec<&'static str> = s.set.syntaxes().iter().filter(|s| !s.hidden).map(|s| s.name.as_str()).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    v
}

/// Line-comment and block-comment markers of a grammar.
pub fn comment_tokens(syntax: Option<&str>) -> (Option<String>, Option<(String, String)>) {
    let Some(name) = syntax else { return (None, None) };
    let Some(syn) = syntax_by_name(name) else { return (None, None) };
    // The grammars do not say, so this is a table keyed by their names.
    let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    let (line, block) = match syn.name.as_str() {
        "Rust" | "C" | "C++" | "C#" | "Java" | "JavaScript" | "JavaScript (Babel)" | "JavaScript (Rails)" | "TypeScript"
        | "TypeScriptReact" | "Go" | "Swift" | "Kotlin" | "Scala" | "Dart" | "PHP" | "Objective-C" | "Objective-C++" | "D"
        | "Groovy" | "JSON" | "Protocol Buffer" | "QML" | "GLSL" | "WGSL" | "Solidity" | "Verilog" | "SystemVerilog"
        | "ActionScript" | "Less" | "SCSS" | "Sass" | "Stylus" | "Typst" | "jsonnet" | "Odin" | "CMake C Header"
        | "CMake C++ Header" | "Graphviz (DOT)" => ("//", pair("/*", "*/")),
        "Zig" | "Gomod" | "CUE" | "AsciiDoc (Asciidoctor)" => ("//", None),
        "F#" => ("//", pair("(*", "*)")),
        "Pascal" => ("//", pair("{", "}")),
        "CSS" => ("", pair("/*", "*/")),
        "HTML" | "XML" | "Markdown" | "MultiMarkdown" | "Vue Component" | "Svelte" | "MediaWiki" | "NAnt Build File" | "Textile"
        | "HTML (ASP)" | "HTML (EEx)" | "HTML (Erlang)" | "HTML (Rails)" | "HTML (Tcl)" => ("", pair("<!--", "-->")),
        "HTML (Jinja2)" | "HTML (Twig)" | "Jinja2" => ("", pair("{#", "#}")),
        "Java Server Page (JSP)" => ("", pair("<%--", "--%>")),
        "CFML" => ("", pair("<!---", "--->")),
        "OCaml" | "OCamllex" | "OCamlyacc" | "camlp4" | "SML" => ("", pair("(*", "*)")),
        "SQL" | "SQL (Rails)" => ("--", pair("/*", "*/")),
        "Lua" | "Ada" | "VHDL" | "Cabal" => ("--", None),
        "Haskell" | "Elm" | "PureScript" | "Idris" => ("--", pair("{-", "-}")),
        "Lean 4" => ("--", pair("/-", "-/")),
        "AppleScript" => ("--", pair("(*", "*)")),
        "Lisp" | "Clojure" | "Racket" | "x86_64 Assembly" | "INI" | "NSIS" | "LLVM" => (";", None),
        "ARM Assembly" => ("@", None),
        "Batch File" => ("REM ", None),
        "ASP" => ("'", None),
        "LaTeX" | "TeX" | "Erlang" | "MATLAB" | "BibTeX" | "Literate Haskell" | "Rd (R Documentation)" => ("%", None),
        "Fortran (Modern)" | "Fortran (Fixed Form)" | "Fortran Namelist" => ("!", None),
        "COBOL" | "ACUCOBOL" | "OpenCOBOL" => ("*>", None),
        "jcl" => ("//*", None),
        "VimL" => ("\"", None),
        "Groff/troff" => (".\\\"", None),
        "reStructuredText" => (".. ", None),
        "Ruby Haml" => ("-#", None),
        "Ruby Slim" => ("/", None),
        // These have no comments: a sign would only damage them.
        "Plain Text" | "Separated Values" | "Comma Separated Values" | "Tab Separated Values" | "Pipe Separated Values"
        | "Semi-Colon Separated Values" | "Command Help" | "CpuInfo" | "MemInfo" | "Email" | "Git Link" | "Git Log" | "Gosum"
        | "group" | "passwd" | "Highlight non-printables" | "LaTeX Log" | "log" | "syslog" | "Strace" | "Manpage" | "Private Key"
        | "Todo.txt" | "Unit Test Report" | "VimHelp" | "dir" | "Diff" | "Regular Expression" => ("", None),
        _ => ("#", None),
    };
    let line = (!line.is_empty()).then(|| line.to_string());
    (line, block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn ensure_loaded() {
        if get().is_none() {
            let _ = SYNTAXES.set(Syntaxes { set: two_face::syntax::extra_newlines(), theme: role_theme() });
        }
    }

    #[test]
    fn detects_common_files() {
        ensure_loaded();
        let d = |p: &str, first: &str| detect(Some(Path::new(p)), first);
        eprintln!("{} languages", language_names().len());
        assert!(language_names().len() > 150);
        assert_eq!(d("a.rs", "").as_deref(), Some("Rust"));
        assert_eq!(d("README.md", "").as_deref(), Some("Markdown"));
        assert_eq!(d("x.json", "").as_deref(), Some("JSON"));
        assert_eq!(d("Makefile", "").as_deref(), Some("Makefile"));
        for n in [
            "Dockerfile", "dockerfile", "Dockerfile.dev", "Dockerfile.go", "Dockerfile-alpine", "dockerfile.prod", "app.Dockerfile",
            "Containerfile", "Containerfile.prod", "app.containerfile",
        ] {
            assert_eq!(d(n, "").as_deref(), Some(DOCKERFILE), "{n}");
        }
        assert_eq!(d("build", "# syntax=docker/dockerfile:1").as_deref(), Some(DOCKERFILE));
        assert_eq!(by_token("containerfile").as_deref(), Some(DOCKERFILE));
        assert_eq!(d("dockerfile.go", "").as_deref(), Some("Go"));
        assert_eq!(d("dockerfile-parser.js", "").as_deref(), d("a.js", "").as_deref());
        assert_eq!(d("Dockerfile.md", "").as_deref(), Some("Markdown"));
        for n in [".dockerignore", ".containerignore", "Dockerfile.dockerignore"] {
            assert_eq!(d(n, "").as_deref(), Some("Git Ignore"), "{n}");
        }
        for n in ["web.container", "data.volume", "lan.network", "app.kube", "app.image"] {
            assert_eq!(d(n, "").as_deref(), Some("INI"), "{n}");
        }
        assert_eq!(d("app.pod", "[Pod]").as_deref(), Some("INI"));
        assert_eq!(d("perl.pod", "=head1 NAME").as_deref(), Some("Perl"));
        assert_eq!(d("containers.conf", "").as_deref(), Some("TOML"));
        assert_eq!(d("compose.yaml", "").as_deref(), Some("YAML"));
        assert_eq!(d("script", "#!/usr/bin/env python3").as_deref(), Some("Python"));
        assert_eq!(d("run", "#!/bin/bash").as_deref(), Some("Bourne Again Shell (bash)"));
        assert_eq!(d("c.yaml", "").as_deref(), Some("YAML"));
        assert_eq!(d("s.ps1", "").as_deref(), Some("PowerShell"));
        assert_eq!(d("notes.txt", ""), None);
    }

    #[test]
    fn highlights_rust_keywords() {
        ensure_loaded();
        let rope = Rope::from_str("fn main() {\n    let x = \"hi\"; // c\n}\n");
        let mut h = DocHighlight::new(Some("Rust".into()));
        let (spans, pending) = h.spans(&rope, 0, 3, Instant::now() + std::time::Duration::from_secs(5));
        assert!(!pending);
        let line1 = spans[1].as_ref().unwrap();
        let role_at = |b: u32| line1.iter().find(|s| s.start <= b && b < s.end).map(|s| s.role);
        assert_eq!(role_at(4), Some(Role::Storage as u8)); // let
        assert_eq!(role_at(13), Some(Role::String as u8)); // "hi"
        assert_eq!(role_at(20), Some(Role::Comment as u8)); // // c
    }
}

#[cfg(test)]
mod slow_tests {
    use super::*;

    #[test]
    fn jumping_into_slow_lines_does_not_hang() {
        start_loading_blocking();
        let rope = Rope::from_str(&format!("{}{}", "a\n".repeat(APPROX_GAP + 500), format!("{}\n", "](".repeat(150)).repeat(700)));
        let mut h = DocHighlight::new(Some("SystemVerilog".into()));
        let n = rope.len_lines();
        for k in 0..3 {
            let t0 = Instant::now();
            h.spans(&rope, n - 60 - k, n - k, Instant::now() + Duration::from_millis(12));
            assert!(t0.elapsed() < Duration::from_millis(1500), "{:?}", t0.elapsed());
        }
    }

    /// Lines built to make the grammars explode must not freeze the window.
    #[test]
    fn hostile_lines_do_not_hang() {
        start_loading_blocking();
        let cases = [
            ("INI", " ".repeat(8000)),
            ("SystemVerilog", "](".repeat(4000)),
            ("Markdown", "`".repeat(8000)),
            ("Markdown", "[".repeat(8000)),
            ("Markdown", "*a ".repeat(2600)),
            ("C++", "a::".repeat(2600)),
            ("C#", "a::".repeat(2600)),
            ("CoffeeScript", "a::".repeat(2600)),
            ("JavaScript", "(".repeat(8000)),
            ("Ruby", "a ".repeat(4000)),
            (DOCKERFILE, format!("RUN {}", "$(".repeat(4000))),
            (DOCKERFILE, format!("RUN {}", "a=b ".repeat(2000))),
            ("Git Ignore", "*[".repeat(4000)),
            ("TOML", "[".repeat(8000)),
        ];
        for (lang, line) in cases {
            if get().unwrap().set.find_syntax_by_name(lang).is_none() {
                panic!("no grammar {lang}");
            }
            let rope = Rope::from_str(&format!("{line}\n").repeat(40));
            let mut h = DocHighlight::new(Some(lang.into()));
            let t0 = Instant::now();
            for _ in 0..50 {
                let (_, pending) = h.spans(&rope, 0, 40, Instant::now() + Duration::from_millis(12));
                if !pending {
                    break;
                }
            }
            let worst = t0.elapsed();
            eprintln!("{lang:15} {worst:?} gave up: {}", h.too_slow);
            assert!(worst < Duration::from_secs(12), "{lang} took {worst:?}");
        }
    }
}
