//! Beautify: reformat a document.
//!
//! When a real formatter for the language is installed (rustfmt, prettier,
//! black, clang-format, gofmt, shfmt...) it is used, so the result matches what
//! the language's community expects. Otherwise a built-in formatter runs:
//! JSON, XML/HTML, CSS/SCSS/Less and SQL are fully re-laid-out; brace languages
//! (C, Java, JS, Rust, Go, PHP...) and keyword-block languages (Lua, Ruby,
//! shell, Julia...) are re-indented by structure; everything else gets a
//! whitespace clean-up. Indentation-sensitive files (Python, YAML, Makefile...)
//! only ever get the safe clean-up.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

// ====================================================================== plan

/// A formatter program found on this machine.
#[derive(Clone, Debug)]
pub struct External {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Exit codes besides 0 that still mean "here is the formatted text".
    pub ok_codes: Vec<i32>,
    /// The tool can run code from this folder, which the user has not trusted yet.
    pub needs_trust: Option<PathBuf>,
}

/// Formatter tools by language, most preferred first. `{file}` becomes the
/// document's path (or a made-up name with the right extension).
const TOOLS: &[(&[&str], &str, &[&str])] = &[
    (&["Rust"], "rustfmt", &["--edition", "2024"]),
    (&["Python"], "ruff", &["format", "--stdin-filename", "{file}"]),
    (&["Python"], "black", &["-q", "--stdin-filename", "{file}", "-"]),
    (&["Python"], "autopep8", &["-"]),
    (PRETTIER, "prettier", &["--stdin-filepath", "{file}"]),
    (
        &["JavaScript", "JavaScript (Babel)", "TypeScript", "TypeScriptReact", "JSON", "CSS", "GraphQL"],
        "biome",
        &["format", "--stdin-file-path={file}"],
    ),
    (
        &["C", "C++", "Objective-C", "Objective-C++", "C#", "Java", "Protocol Buffer", "GLSL", "CMake C Header", "CMake C++ Header"],
        "clang-format",
        &["--assume-filename={file}"],
    ),
    (&["Go"], "gofmt", &[]),
    (&["Bourne Again Shell (bash)"], "shfmt", &["-filename", "{file}"]),
    (&["TOML"], "taplo", &["fmt", "-"]),
    (&["Lua"], "stylua", &["--stdin-filepath", "{file}", "-"]),
    (&["Perl"], "perltidy", &["-st", "-se"]),
    (&["Dart"], "dart", &["format"]),
    (&["Zig"], "zig", &["fmt", "--stdin"]),
    (&["Nix"], "nixfmt", &[]),
    (&["Nix"], "alejandra", &["-q", "-"]),
    (&["Elm"], "elm-format", &["--stdin"]),
    (&["Elixir", "HTML (EEx)"], "mix", &["format", "--stdin-filename", "{file}", "-"]),
    (&["OCaml"], "ocamlformat", &["--enable-outside-detected-project", "--name={file}", "-"]),
    (&["Terraform"], "terraform", &["fmt", "-"]),
    (&["Terraform"], "tofu", &["fmt", "-"]),
    (&["Haskell"], "ormolu", &["--stdin-input-file", "{file}"]),
    (&["Haskell"], "fourmolu", &["--stdin-input-file", "{file}"]),
    (&["Kotlin"], "ktlint", &["--stdin", "-F", "--log-level=none"]),
    (&["Swift"], "swift-format", &[]),
    (&["SQL", "SQL (Rails)"], "pg_format", &["-"]),
    (&["SQL", "SQL (Rails)"], "sql-formatter", &[]),
    (&["YAML"], "yamlfmt", &["-"]),
    (&["Fish"], "fish_indent", &[]),
    (&["CMake"], "gersemi", &["-"]),
    (&["CMake"], "cmake-format", &["-"]),
    (&["Typst"], "typstyle", &[]),
    (&["Erlang"], "erlfmt", &["-"]),
    (&["Scala"], "scalafmt", &["--stdin"]),
    (&["GDScript (Godot Engine)"], "gdformat", &["-"]),
    (&["jsonnet"], "jsonnetfmt", &["-"]),
    (&["CUE"], "cue", &["fmt", "-"]),
    (&["Rego"], "opa", &["fmt"]),
    (&["Crystal"], "crystal", &["tool", "format", "-"]),
    (&["D"], "dfmt", &[]),
    (&["Ruby", "Ruby on Rails"], "rufo", &[]),
    (&["Solidity"], "forge", &["fmt", "--raw", "-"]),
    (&["Nim"], "nph", &["-"]),
    (&["Clojure"], "cljfmt", &["fix", "-"]),
    (&["Odin"], "odinfmt", &["-stdin"]),
];

const PRETTIER: &[&str] = &[
    "JavaScript",
    "JavaScript (Babel)",
    "TypeScript",
    "TypeScriptReact",
    "JSON",
    "CSS",
    "SCSS",
    "Less",
    "HTML",
    "Vue Component",
    "Markdown",
    "MultiMarkdown",
    "YAML",
    "GraphQL",
];

/// Tools known to read nothing but plain settings from the project. All the
/// others may run code found there: scripts as configuration files, plugins
/// named in them, or unsafe loaders. Those need the user's trust first.
const HARMLESS: &[&str] = &[
    "rustfmt", "ruff", "black", "autopep8", "biome", "clang-format", "gofmt", "shfmt", "taplo", "stylua", "dart", "zig",
    "nixfmt", "alejandra", "elm-format", "ocamlformat", "terraform", "tofu", "ormolu", "fourmolu", "ktlint",
    "swift-format", "sql-formatter", "yamlfmt", "fish_indent", "typstyle", "jsonnetfmt", "cue", "opa",
    "crystal", "dfmt", "nph", "odinfmt",
];

/// Find a program in PATH or the usual per-user bin folders, or first in the
/// `node_modules/.bin` folders of a project the user trusts.
pub fn which(name: &str, trusted: Option<(&Path, &Path)>) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some((file, root)) = trusted {
        dirs.extend(file.ancestors().skip(1).take_while(|d| d.starts_with(root)).map(|d| d.join("node_modules/.bin")));
    }
    if let Some(path) = std::env::var_os("PATH") {
        // Relative entries would mean "whatever folder we are in".
        dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()));
    }
    if let Some(home) = dirs::home_dir() {
        for sub in [".cargo/bin", ".local/bin", "go/bin", ".bun/bin", ".deno/bin", ".npm-global/bin", ".dotnet/tools"] {
            dirs.push(home.join(sub));
        }
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| is_executable(p))
}

/// The project a file belongs to: the nearest folder above it that looks like
/// one, else its own folder. `None` if that would be the home folder, anything
/// above it, or somebody else's: those are never offered to be trusted.
fn project_root(file: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir().and_then(|h| std::fs::canonicalize(h).ok());
    let too_wide = |d: &Path| d.parent().is_none() || home.as_ref().is_some_and(|h| h.starts_with(d));
    let parent = file.parent().filter(|d| !too_wide(d))?;
    parent
        .ancestors()
        .take_while(|d| !too_wide(d))
        .find(|d| [".git", "package.json", "mix.exs", "Gemfile", "Cargo.toml", "CMakeLists.txt"].iter().any(|m| d.join(m).exists()))
        .or(Some(parent))
        .filter(|d| is_mine(d))
        .map(Path::to_path_buf)
}

fn is_mine(d: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = |p: &Path| std::fs::metadata(p).map(|m| m.uid()).ok();
    uid(d).is_some() && uid(d) == uid(Path::new("/proc/self"))
}

/// The file with links and `..` resolved, also if it does not exist yet.
fn real_path(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok().or_else(|| Some(std::fs::canonicalize(p.parent()?).ok()?.join(p.file_name()?)))
}

/// The trusted folder holding `file`, if there is one and it is the user's own.
fn trusted_root<'a>(file: &Path, trusted: &'a [PathBuf]) -> Option<&'a Path> {
    trusted
        .iter()
        .filter(|t| t.is_absolute() && file.starts_with(t))
        .find(|t| is_mine(t))
        .map(PathBuf::as_path)
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The external formatter to use, if any. `overrides` (from settings) maps a
/// language name to a command line; `["builtin"]` forces the built-in one.
/// Programs that belong to the project itself are only used inside `trusted`
/// folders.
pub fn external_for(
    lang: Option<&str>,
    path: Option<&Path>,
    fake_name: &str,
    overrides: &BTreeMap<String, Vec<String>>,
    trusted: &[PathBuf],
) -> Option<External> {
    let lang = lang?;
    // Links are resolved and only the real path is used from here on, so that
    // a link cannot borrow another folder's trust.
    let real = match path {
        Some(p) => Some(real_path(p)?),
        None => None,
    };
    let file = real.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| format!("/{fake_name}"));
    let root = real.as_deref().and_then(|f| trusted_root(f, trusted));
    let local = real.as_deref().zip(root);
    let make = |name: &str, program: PathBuf, args: Vec<String>| {
        let tool = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut args: Vec<String> = args.iter().map(|a| a.replace("{file}", &file)).collect();
        let mut cwd = real.as_deref().and_then(Path::parent).map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
        // asdf's stand-ins run whatever a .tool-versions file next to the text names.
        let harmless = HARMLESS.contains(&tool.as_str()) && !program.components().any(|c| c.as_os_str() == "shims");
        let needs_trust = match &real {
            Some(f) if root.is_none() && !harmless => Some(project_root(f)?),
            _ => None,
        };
        if tool == "rustfmt" && root.is_none() {
            // rustup runs whatever toolchain a rust-toolchain.toml in the
            // current folder names, so do not start it there. Its settings
            // are still used.
            let config = cwd.ancestors().find(|d| ["rustfmt.toml", ".rustfmt.toml"].iter().any(|f| d.join(f).is_file()));
            if let Some(dir) = config.filter(|_| real.is_some() && !args.iter().any(|a| a.starts_with("--config-path"))) {
                args.extend(["--config-path".to_string(), dir.display().to_string()]);
            }
            cwd = PathBuf::from("/");
        }
        Some(External {
            name: name.to_string(),
            program,
            args,
            cwd: Some(cwd),
            ok_codes: if name == "rufo" { vec![3] } else { Vec::new() },
            needs_trust,
        })
    };
    if let Some(cmd) = overrides.get(lang) {
        let (prog, args) = cmd.split_first()?;
        if prog == "builtin" || prog.is_empty() {
            return None;
        }
        let program = if prog.contains('/') { PathBuf::from(prog) } else { which(prog, local)? };
        return make(prog, program, args.to_vec());
    }
    for (langs, tool, args) in TOOLS {
        if !langs.contains(&lang) {
            continue;
        }
        if let Some(program) = which(tool, local) {
            return make(tool, program, args.iter().map(|a| a.to_string()).collect());
        }
    }
    None
}

/// Output beyond this is not a formatted version of anything we sent.
const MAX_OUTPUT: u64 = 256 << 20;

/// Run an external formatter on `text` (blocking, with a timeout).
pub fn run_external(ext: &External, text: &str) -> Result<String, String> {
    run_with_timeout(ext, text, Duration::from_secs(20))
}

pub fn run_with_timeout(ext: &External, text: &str, limit: Duration) -> Result<String, String> {
    let out = run_bytes(ext, text.as_bytes(), limit)?;
    let out = String::from_utf8(out).map_err(|_| format!("{} returned text that is not UTF-8", ext.name))?;
    if out.trim().is_empty() && !text.trim().is_empty() {
        return Err(format!("{} returned nothing", ext.name));
    }
    Ok(out.replace("\r\n", "\n"))
}

/// Run a program, hand it `input` and collect its output, for `limit` at most.
pub fn run_bytes(ext: &External, input: &[u8], limit: Duration) -> Result<Vec<u8>, String> {
    use std::os::unix::process::CommandExt;
    use std::sync::mpsc;
    let mut cmd = Command::new(&ext.program);
    cmd.args(&ext.args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Its own process group, so that helpers it starts can be stopped too.
    cmd.process_group(0);
    if let Some(dir) = ext.cwd.as_ref().filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", ext.name))?;
    let group = child.id() as i32;
    // SAFETY: signals the group created above. It is only called while the
    // child has not been reaped or its helpers still hold our pipes.
    let kill_group = || unsafe {
        libc::kill(-group, libc::SIGKILL);
    };
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    fn collect(pipe: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut v = Vec::new();
            let _ = pipe.take(MAX_OUTPUT + 1).read_to_end(&mut v);
            let _ = tx.send(v);
        });
        rx
    }
    let out_rx = collect(child.stdout.take().unwrap());
    let err_rx = collect(child.stderr.take().unwrap());
    let deadline = Instant::now() + limit;
    let too_long = || format!("{} took too long and was stopped", ext.name);
    // Output first: a helper left running keeps the pipes open.
    let wait = |rx: &mpsc::Receiver<Vec<u8>>| rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    let (Ok(out), Ok(err)) = (wait(&out_rx), wait(&err_rx)) else {
        kill_group();
        let _ = child.wait();
        return Err(too_long());
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() > deadline => {
                kill_group();
                let _ = child.wait();
                return Err(too_long());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.to_string()),
        }
    };
    if out.len() as u64 > MAX_OUTPUT {
        return Err(format!("{} returned far too much text", ext.name));
    }
    let code = status.code().unwrap_or(-1);
    if code != 0 && !ext.ok_codes.contains(&code) {
        let msg = String::from_utf8_lossy(&err);
        let msg = msg.trim();
        let msg = if msg.is_empty() { String::from_utf8_lossy(&out).trim().to_string() } else { msg.to_string() };
        let short: String = msg.lines().take(4).collect::<Vec<_>>().join(" · ");
        let short: String = short.chars().take(300).collect();
        return Err(format!("{} reported a problem: {short}", ext.name));
    }
    Ok(out)
}

// ====================================================================== built-in choice

/// Whose rules for quotes and comments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quotes {
    Python,
    Scala,
    Swift,
    Groovy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Builtin {
    Json,
    Xml,
    Css { slash_comments: bool },
    Brace(BraceCfg),
    Lua,
    /// `strings`: quotes and heredocs may hold several lines of data, which
    /// are left alone.
    /// `other`: see `other_strings`.
    Whitespace { trim_trailing: bool, strings: bool, other: Option<(&'static str, &'static str)> },
    /// The same, for languages with triple-quoted strings.
    Triple(Quotes),
    /// Only the end of the file: blank lines and spaces can be content.
    FinalNewline,
    Untouched,
}

impl Builtin {
    pub fn label(self) -> &'static str {
        match self {
            Builtin::Json => "built-in JSON formatter",
            Builtin::Xml => "built-in XML formatter",
            Builtin::Css { .. } => "built-in CSS formatter",
            Builtin::Brace(_) | Builtin::Lua => "built-in re-indenter",
            Builtin::Whitespace { .. } | Builtin::Triple(_) | Builtin::FinalNewline => "whitespace clean-up",
            Builtin::Untouched => "nothing",
        }
    }
}

/// Only languages whose strings and comments are fully understood here are
/// re-indented. For all others moving a line could change the text of a
/// string, so they need a real formatter and only get a clean-up otherwise.
pub fn builtin_for(lang: Option<&str>) -> Builtin {
    use Builtin::*;
    let Some(l) = lang else { return Whitespace { trim_trailing: true, strings: false, other: None } };
    let brace = |lex: Lex, case: CaseStyle| Brace(BraceCfg { lex, preproc: false, case, brackets: "{([" });
    match l {
        "JSON" => Json,
        "XML" | "NAnt Build File" => Xml,
        "CSS" => Css { slash_comments: false },
        "SCSS" => Css { slash_comments: true },
        "C" | "C++" | "Objective-C" | "Objective-C++" | "CMake C Header" | "CMake C++ Header" | "GLSL" => {
            Brace(BraceCfg { lex: C_LEX, preproc: true, case: CaseStyle::Indented, brackets: "{([" })
        }
        "C#" | "Java" | "ActionScript" | "WGSL" | "Solidity" | "Protocol Buffer" => brace(C_LEX, CaseStyle::Indented),
        "Kotlin" | "Dart" => brace(TRIPLE_LEX, CaseStyle::Indented),
        "JavaScript" | "JavaScript (Babel)" | "TypeScript" | "TypeScriptReact" => brace(JS_LEX, CaseStyle::Indented),
        "Rust" => brace(RUST_LEX, CaseStyle::None),
        "Go" => brace(GO_LEX, CaseStyle::Flat),
        "Lua" => Lua,
        // Heredocs, POD and quote operators.
        "Perl" => Untouched,
        "YAML" => FinalNewline,
        "Python" => Triple(Quotes::Python),
        "Scala" => Triple(Quotes::Scala),
        "Swift" => Triple(Quotes::Swift),
        "Groovy" => Triple(Quotes::Groovy),
        "Markdown" | "MultiMarkdown" => Whitespace { trim_trailing: false, strings: false, other: None },
        // Prose with apostrophes, or strings that end with the line (longer
        // ones have triple quotes).
        "HTML" | "Less" | "LaTeX" | "TeX" | "BibTeX" | "reStructuredText" | "AsciiDoc (Asciidoctor)"
        | "INI" | "Git Ignore" | "Batch File" => Whitespace { trim_trailing: true, strings: false, other: None },
        "Diff" | "Private Key" | "Authorized Keys" | "Known Hosts" | "Comma Separated Values" | "Tab Separated Values"
        | "Pipe Separated Values" | "Semi-Colon Separated Values" | "Separated Values" | "Email" => Untouched,
        _ => Whitespace { trim_trailing: true, strings: true, other: other_strings(l) },
    }
}

/// Brackets or tags nested deeper than this are not code anyone wrote, and
/// laying them out would need enormous amounts of memory.
const MAX_DEPTH: usize = 200;
const TOO_DEEP: &str = "This text is nested too deeply to be beautified";

/// Format with a built-in formatter. `unit` is one level of indentation.
/// The result is only returned if nothing but layout changed.
pub fn run_builtin(kind: Builtin, text: &str, unit: &str) -> Result<String, String> {
    let out = match kind {
        Builtin::Json => json(text, unit),
        Builtin::Xml => xml(text, unit),
        Builtin::Css { .. } if text.contains("{{") || text.contains("{%") => {
            Err("This is a template for a style sheet, which cannot be beautified safely".into())
        }
        Builtin::Css { slash_comments } => css(text, unit, slash_comments),
        Builtin::Brace(cfg) => {
            if (cfg.lex == C_LEX && has_special_strings(text)) || has_open_text(&cfg.lex, text) {
                return Err(SPECIAL.into());
            }
            Ok(brace(text, unit, &cfg))
        }
        Builtin::Lua if has_open_text(&LUA_LEX, text) => Err(SPECIAL.into()),
        Builtin::Lua => Ok(lua(text, unit)),
        Builtin::Whitespace { trim_trailing, strings, other } => {
            Ok(clean(text, trim_trailing, strings, other, if trim_trailing { fences } else { code_blocks }))
        }
        Builtin::Triple(q) => Ok(clean(
            text,
            true,
            false,
            None,
            match q {
                Quotes::Python => |i, l| triple_quotes(i, l, Quotes::Python),
                Quotes::Scala => |i, l| triple_quotes(i, l, Quotes::Scala),
                Quotes::Swift => |i, l| triple_quotes(i, l, Quotes::Swift),
                Quotes::Groovy => |i, l| triple_quotes(i, l, Quotes::Groovy),
            },
        )),
        Builtin::FinalNewline => Ok(format!("{}\n", text.trim_end_matches('\n'))),
        Builtin::Untouched => Err("This kind of file has no safe way to be beautified".into()),
    }?;
    if same_content(kind, text, &out) {
        Ok(out)
    } else {
        Err(format!("Nothing was changed: the {} would have altered the content", kind.label()))
    }
}

const SPECIAL: &str = "This file has multi-line or raw strings that cannot be beautified safely";

/// The text has strings running over lines in a way the lexer cannot follow
/// for certain. Re-indenting those would change the program's data, which
/// `same_content` cannot see. Refuses rather too much than too little.
fn has_open_text(lex: &Lex, text: &str) -> bool {
    let (unsure, st) = follow(lex, text, St::Code);
    // Something was never closed: the text was not understood.
    unsure || (lex.rust || *lex == GO_LEX) && st != St::Code
}

/// Whether the lexer cannot follow the text for certain, and where it is after
/// it if it was at `st` before.
fn follow(lex: &Lex, text: &str, mut st: St) -> (bool, St) {
    // Rust and Go have simple rules, and their strings are followed exactly.
    let exact = lex.rust || *lex == GO_LEX;
    for l in text.lines() {
        let start = st.clone();
        let masked = mask_line(lex, &mut st, l);
        if lex.rust && (matches!(start, St::Comment(_)) && l.contains("/*") || l.matches("/*").count() > 1) {
            return (true, st); // Comments inside comments.
        }
        if exact {
            continue;
        }
        let odd = |s: &str| l.matches(s).count() % 2 == 1;
        if odd("\"\"\"") || l.contains("\"\"\"\"") || lex.triple && odd("'''") {
            return (true, st);
        }
        if lex.regex {
            // Templates over several lines, or inside one another.
            let nested = l.contains('`') && l.match_indices("${").any(|(p, _)| !is_plain_insert(&l[p + 2..]));
            if odd("`") || nested || matches!(st, St::Str { ref end, .. } if end == "`") {
                return (true, st);
            }
        }
        let end = l.trim_end();
        if end.ends_with("\\z") || end.ends_with('\\') && masked.contains('\'') || lex.regex && masked.contains("='") {
            return (true, st);
        }
        if start == St::Code && ends_in_string(lex, l) {
            return (true, st);
        }
    }
    (false, st)
}

/// What follows a `${` ends on this line and has no template of its own.
fn is_plain_insert(rest: &str) -> bool {
    let mut depth = 1;
    let mut slashes = 0;
    let mut quote = None;
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if quote.is_some() {
            if c == '\\' {
                chars.next();
            } else if quote == Some(c) {
                quote = None;
            }
            continue;
        }
        match c {
            '`' => return false,
            '"' | '\'' => quote = Some(c),
            '{' => depth += 1,
            '}' => depth -= 1,
            '/' => slashes += 1,
            _ => {}
        }
        if depth == 0 {
            return true;
        }
        // Perhaps a regular expression, with braces that are not code.
        if slashes > 1 {
            return false;
        }
    }
    false
}

/// A double-quoted string is still open where the line ends.
fn ends_in_string(lex: &Lex, line: &str) -> bool {
    // Closing the quote changes what the rest of the line is: a brace after
    // the added quote is only seen as code if the string was open.
    let mut a = St::Code;
    let mut b = St::Code;
    let plain = mask_line(lex, &mut a, &format!("{line} {{"));
    let closed = mask_line(lex, &mut b, &format!("{line}\" {{"));
    !plain.ends_with('{') && closed.ends_with('{')
}

/// Text blocks (Java, C#), verbatim strings (C#) and raw strings (C++), which
/// the lexer for C-like languages does not know.
fn has_special_strings(text: &str) -> bool {
    text.lines().any(|l| {
        if l.matches("\"\"\"").count() % 2 == 1 {
            return true;
        }
        if let Some(p) = l.find("@\"").or_else(|| l.find("@$\"").map(|p| p + 1)) {
            // Not closed on its line, or ending in a backslash.
            if l[p + 2..].matches('"').count() % 2 == 0 || l.contains("\\\"") {
                return true;
            }
        }
        l.match_indices("R\"").any(|(p, _)| {
            let rest = &l[p + 2..];
            rest.find('(').is_some_and(|q| q <= 16 && !rest[..q].contains([' ', '"', '\\', ')']))
        })
    })
}

/// Spaces that are layout. Others, such as no-break spaces, are text.
/// A page break is text as well.
fn ws(c: char) -> bool {
    c.is_ascii_whitespace() && c != '\u{c}'
}

/// Format some lines of a file as a piece of their own, keeping the
/// indentation they have in common.
#[cfg(test)]
pub fn run_fragment(kind: Builtin, text: &str, unit: &str) -> Result<String, String> {
    run_selection(kind, "", text, false, unit)
}

/// Format the lines `text` of a file, which has `before` above them, keeping
/// the indentation they have in common. `last`: there is only space below.
pub fn run_selection(kind: Builtin, before: &str, text: &str, last: bool, unit: &str) -> Result<String, String> {
    if matches!(kind, Builtin::Whitespace { .. } | Builtin::Triple(_)) {
        // Indentation may mean something here: no line is moved. With other
        // lines around it, empty ones at the ends are treated like the rest.
        let first = before.trim_matches(ws).is_empty();
        let head = if first { "" } else { "x\n" };
        let tail = if last { "" } else { "\nx" };
        let out = run_builtin(kind, &format!("{head}{text}{tail}"), unit)?;
        let out = out.strip_suffix('\n').unwrap_or(&out);
        if out == "x" && !(head.is_empty() && tail.is_empty()) {
            return Ok(String::new()); // Only empty lines, at the top or the end of the file.
        }
        let out = out.strip_prefix(head).unwrap_or(out);
        return Ok(out.strip_suffix(tail).unwrap_or(out).to_string());
    }
    if matches!(kind, Builtin::FinalNewline | Builtin::Untouched) {
        return if last || kind == Builtin::Untouched { run_builtin(kind, text, unit).map(|s| s.strip_suffix('\n').map(str::to_string).unwrap_or(s)) } else { Ok(text.to_string()) };
    }
    // Empty lines at the ends separate these lines from what is around them.
    let blank = |l: &&str| l.trim_matches(ws).is_empty();
    let lines: Vec<&str> = text.split('\n').collect();
    let most = if matches!(kind, Builtin::Brace(_)) { 1 } else { usize::MAX };
    let head = lines.iter().take_while(|l| blank(l)).count();
    if head == lines.len() {
        return Ok("\n".repeat((head - 1).min(most)));
    }
    let tail = lines.iter().rev().take_while(|l| blank(l)).count();
    let above = lines[..head].iter().fold(before.to_string(), |s, l| s + l + "\n");
    let out = fragment(kind, &above, &lines[head..lines.len() - tail].join("\n"), unit)?;
    let head = if before.trim_matches(ws).is_empty() { 0 } else { head.min(most) };
    let tail = if last { 0 } else { tail.min(most) };
    Ok(format!("{}{out}{}", "\n".repeat(head), "\n".repeat(tail)))
}

fn fragment(kind: Builtin, before: &str, text: &str, unit: &str) -> Result<String, String> {
    // C's `#` lines belong at the very left, whatever is around them.
    let preproc = matches!(kind, Builtin::Brace(c) if c.preproc);
    let lex = match kind {
        Builtin::Brace(cfg) => Some(cfg.lex),
        Builtin::Lua => Some(LUA_LEX),
        _ => None,
    };
    // What is open above these lines, if that can be known for certain.
    let special = |t: &str| lex == Some(C_LEX) && has_special_strings(t);
    let above = lex.map(|l| follow(&l, before, St::Code)).filter(|a| !a.0 && !special(before)).map(|a| a.1);
    let known = above.is_some();
    let above = above.unwrap_or(St::Code);
    let mut base: Option<&str> = None;
    let mut st = above.clone();
    for l in text.lines() {
        // Lines within a comment or a string have a place of their own.
        let inside = lex.is_some() && st != St::Code;
        if let Some(lex) = &lex {
            mask_line(lex, &mut st, l);
        }
        if inside || l.trim_matches(ws).is_empty() || preproc && l.starts_with('#') {
            continue;
        }
        let own = &l[..l.len() - l.trim_start_matches(ws).len()];
        let shared = base.map_or(own.len(), |b| b.bytes().zip(own.bytes()).take_while(|(a, b)| a == b).count());
        base = Some(own.get(..shared).unwrap_or(""));
    }
    let base = base.unwrap_or("");
    if let Some(lex) = lex {
        let (unsure, end) = follow(&lex, text, above.clone());
        let exact = lex.rust || lex == GO_LEX;
        if unsure || exact && end != St::Code || special(text) || !base.is_empty() && string_spans_lines(&lex, text, above) {
            return Err(SPECIAL.into());
        }
        let (all, from) = if known { (format!("{before}{text}"), before.matches('\n').count()) } else { (text.to_string(), 0) };
        let lay = |base: &str, less: usize| match kind {
            Builtin::Brace(cfg) => brace_part(&all, from, unit, &cfg, base, less, !known),
            _ => lua_part(&all, from, unit, base, less),
        };
        let (_, least) = lay("", 0);
        let (out, _) = lay(base, least);
        let out = out.strip_suffix('\n').unwrap_or(&out).to_string();
        return if same_content(kind, text, &out) { Ok(out) } else { Err(format!("Nothing was changed: the {} would have altered the content", kind.label())) };
    }
    if kind == Builtin::Xml && !base.is_empty() && has_fixed_lines(&parse_xml(text)?) {
        return Err(SPECIAL.into());
    }
    let dedented = text.split('\n').map(|l| l.strip_prefix(base).unwrap_or(l.trim_start_matches(ws))).collect::<Vec<_>>().join("\n");
    // Rules that are closed here, but begin above.
    let mut missing = 0;
    if let Builtin::Css { slash_comments } = kind {
        let mut depth = 0usize;
        for t in css_shape(text, slash_comments).0 {
            match t.as_str() {
                "{" => depth += 1,
                "}" if depth == 0 => missing += 1,
                "}" => depth -= 1,
                _ => {}
            }
        }
        if missing > MAX_DEPTH {
            return Err(TOO_DEEP.into());
        }
    }
    let out = run_builtin(kind, &format!("{}{dedented}", "x {\n".repeat(missing)), unit)?;
    let out: Vec<&str> = out.strip_suffix('\n').unwrap_or(&out).split('\n').skip(missing).collect();
    let lead = |l: &str| l.len() - l.trim_start_matches(ws).len();
    let less = if missing > 0 { out.iter().filter(|l| !l.is_empty()).map(|l| lead(l)).min().unwrap_or(0) } else { 0 };
    let put_back = |l: &&str| if l.is_empty() { String::new() } else { format!("{base}{}", &l[less.min(lead(l))..]) };
    Ok(out.iter().map(put_back).collect::<Vec<_>>().join("\n"))
}

fn string_spans_lines(lex: &Lex, text: &str, mut st: St) -> bool {
    text.split('\n').any(|l| {
        mask_line(lex, &mut st, l);
        matches!(st, St::Str { .. })
    })
}

/// Text over several lines that the XML formatter leaves as it is.
fn has_fixed_lines(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Text(t) => !t.trim_matches(ws).is_empty() && t.contains('\n'),
        Node::Other(t) => t.contains('\n'),
        Node::El { children, .. } => has_fixed_lines(children),
    })
}

/// Nothing but layout differs between the two texts.
fn same_content(kind: Builtin, a: &str, b: &str) -> bool {
    match kind {
        Builtin::Css { slash_comments } => css_shape(a, slash_comments) == css_shape(b, slash_comments),
        _ => a.chars().filter(|c| !ws(*c)).eq(b.chars().filter(|c| !ws(*c))),
    }
}

/// A style sheet reduced to what matters: its rules and declarations, with
/// every space that means something, and its comments.
fn css_shape(t: &str, slash_comments: bool) -> (Vec<String>, Vec<String>) {
    fn finish(seg: &mut String, selector: bool, out: &mut Vec<String>) {
        let mut s = collapse_ws(seg, true).trim_matches(ws).to_string();
        seg.clear();
        for sep in [',', ':', '!'] {
            // `a :hover` is not `a:hover`, but `color : red` is `color: red`.
            if sep != ',' && selector {
                continue;
            }
            s = map_unquoted(&s, |part| {
                let last = part.split(sep).count() - 1;
                part.split(sep)
                    .enumerate()
                    .map(|(i, p)| {
                        let p = if i > 0 { p.trim_start_matches(ws) } else { p };
                        if i < last { p.trim_end_matches(ws) } else { p }
                    })
                    .collect::<Vec<_>>()
                    .join(&sep.to_string())
            });
        }
        if !s.is_empty() {
            out.push(s);
        }
    }
    let (mut out, mut comments) = (Vec::new(), Vec::new());
    let mut seg = String::new();
    let mut paren = 0i32;
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        let c = rest.chars().next().unwrap_or(' ');
        let url = seg.len() >= 4 && seg.as_bytes()[seg.len() - 4..].eq_ignore_ascii_case(b"url(");
        let mut n = c.len_utf8();
        if url && !rest.starts_with(['"', '\'', ' ', '\n', '\t', ')']) {
            n = rest.find([')', '\n']).unwrap_or(rest.len());
            seg.push_str(&rest[..n]);
        } else if rest.starts_with("/*") || slash_comments && rest.starts_with("//") {
            n = if rest.starts_with("/*") { rest.find("*/").map(|p| p + 2) } else { rest.find('\n') }.unwrap_or(rest.len());
            comments.push(rest[..n].split_ascii_whitespace().collect::<Vec<_>>().join(" "));
            seg.push(' ');
        } else if let Some(k) = css_verbatim(rest) {
            n = k;
            seg.push_str(&rest[..n]);
        } else if c == '{' && paren <= 0 {
            finish(&mut seg, true, &mut out);
            out.push("{".into());
        } else if c == '}' {
            finish(&mut seg, false, &mut out);
            out.push("}".into());
        } else if c == ';' && paren <= 0 {
            if seg.trim_matches(ws).is_empty() && out.last().is_some_and(|l| l == "}") {
                out.push(";".into()); // Makes browsers skip the next rule.
            }
            finish(&mut seg, false, &mut out);
        } else {
            paren += i32::from(c == '(') - i32::from(c == ')');
            seg.push(c);
        }
        i += n.max(1);
    }
    finish(&mut seg, false, &mut out);
    (out, comments)
}

/// Length of a string, an escape or a `#{...}` at the start of `s`.
fn css_verbatim(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    let (_, c) = chars.next()?;
    match c {
        '\\' => Some(1 + chars.next().map_or(0, |(_, c)| c.len_utf8())),
        '"' | '\'' => {
            while let Some((i, d)) = chars.next() {
                if d == '\\' {
                    chars.next();
                } else if d == c {
                    return Some(i + 1);
                } else if d == '\n' {
                    return Some(i);
                }
            }
            Some(s.len())
        }
        '#' if s.starts_with("#{") => {
            let mut i = 2;
            let mut depth = 1;
            while i < s.len() {
                let r = &s[i..];
                // An inner `#{` is just one more brace: no recursion.
                if let Some(n) = (!r.starts_with('#')).then(|| css_verbatim(r)).flatten() {
                    i += n.max(1);
                    continue;
                }
                let c = r.chars().next()?;
                i += c.len_utf8();
                depth += i32::from(c == '{') - i32::from(c == '}');
                if depth == 0 {
                    return Some(i);
                }
            }
            Some(s.len())
        }
        _ => None,
    }
}

/// Change the parts of `s` that are not strings, escapes or `#{...}`.
fn map_unquoted(s: &str, f: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut plain = 0;
    let mut i = 0;
    while i < s.len() {
        if let Some(n) = css_verbatim(&s[i..]) {
            out.push_str(&f(&s[plain..i]));
            out.push_str(&s[i..i + n]);
            i += n.max(1);
            plain = i;
        } else {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&f(&s[plain.min(s.len())..]));
    out
}

// ====================================================================== whitespace

/// Trim line ends, collapse long runs of blank lines, end with one newline.
/// Triple-quoted strings and fenced code blocks are left exactly as they are.
#[cfg(test)]
pub fn whitespace(text: &str, trim_trailing: bool, strings: bool) -> String {
    clean(text, trim_trailing, strings, None, if trim_trailing { fences } else { code_blocks })
}

/// Inside a fence or triple quote (or a `/*` comment): its sign and how many
/// of them.
type Inside = Option<(u8, usize)>;

/// Where we are after a line, if we were `inside` before it.
fn fences(mut inside: Inside, line: &str) -> Inside {
    let b = line.as_bytes();
    let mut i = 0;
    while i + 3 <= b.len() {
        let hit = b"\"'`~".contains(&b[i]) && b[i + 1] == b[i] && b[i + 2] == b[i];
        if hit && inside.is_none_or(|(c, _)| c == b[i]) {
            inside = if inside.is_some() { None } else { Some((b[i], 3)) };
            i += 2;
        }
        i += 1;
    }
    inside
}

/// Markdown: only fences on a line of their own count, and a longer one may
/// hold shorter ones.
fn code_blocks(inside: Inside, line: &str) -> Inside {
    let mut t = line.trim_start_matches([' ', '\t', '>']);
    if inside.is_none() {
        // Right behind a list mark.
        let r = t.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['-', '*', '+', '.', ')']);
        if r.len() < t.len() && r.starts_with([' ', '\t']) {
            t = r.trim_start_matches([' ', '\t']);
        }
    }
    let Some(&c) = t.as_bytes().first().filter(|c| b"`~".contains(c)) else { return inside };
    let n = t.bytes().take_while(|x| *x == c).count();
    match inside {
        Some((q, m)) if q == c && n >= m && t[n..].trim_matches(ws).is_empty() => None,
        None if n >= 3 && !(c == b'`' && t[n..].contains('`')) => Some((c, n)),
        _ => inside,
    }
}

/// Like `fences`, but not fooled by comments, `'\"\"\"'` and `\\\"\"\"`.
fn triple_quotes(mut inside: Inside, line: &str, lang: Quotes) -> Inside {
    /// Instead of 3: a string in which `\` is an ordinary char. Plus the number
    /// of `#` that end it (Swift). For a comment, the number is its depth.
    const RAW: usize = 4;
    let comment: &[u8] = if lang == Quotes::Python { b"#" } else { b"//" };
    let nests = matches!(lang, Quotes::Scala | Quotes::Swift);
    let b = line.as_bytes();
    let mut i = 0;
    // The short string we are in.
    let mut short = None;
    while i < b.len() {
        let c = b[i];
        let rest = &b[i..];
        let quote = c == b'"' || c == b'\'';
        let triple = quote && rest.starts_with(&[c; 3]);
        let escapes = !matches!(inside, Some((b'*' | b'$', _))) && inside.is_none_or(|(_, n)| n < RAW);
        if c == b'\\' && escapes {
            i += 1;
        } else if let Some((b'*', depth)) = inside {
            if rest.starts_with(b"*/") {
                inside = (depth > 1).then_some((b'*', depth - 1));
                i += 1;
            } else if nests && rest.starts_with(b"/*") {
                inside = Some((b'*', depth + 1));
                i += 1;
            }
        } else if let Some((b'$', _)) = inside {
            // Groovy: `$/ text /$`, in which `$/` and `$$` are escapes.
            if rest.starts_with(b"/$") {
                inside = None;
                i += 1;
            } else if rest.starts_with(b"$/") || rest.starts_with(b"$$") {
                i += 1;
            }
        } else if let Some((b'/', _)) = inside {
            if c == b'/' {
                inside = None;
            }
        } else if let Some((q, n)) = inside {
            let signs = || rest[3..].iter().take_while(|x| **x == b'#').count();
            if triple && c == q && (n <= RAW || signs() >= n - RAW) {
                inside = None;
                // Scala: `"hi""""` ends with a quote of its own.
                let run = rest.iter().take_while(|x| **x == q).count();
                i += if n == RAW { run - 1 } else { 2 };
            }
        } else if let Some(q) = short {
            if c == q {
                short = None;
            }
        } else if triple {
            // Scala's have no escapes, and Swift's none in `#"""`.
            let signs = b[..i].iter().rev().take_while(|x| **x == b'#').count();
            let n = match lang {
                Quotes::Scala => RAW,
                Quotes::Swift if signs > 0 => RAW + signs,
                _ => 3,
            };
            inside = Some((c, n));
            i += 2;
        } else if lang != Quotes::Python && rest.starts_with(b"/*") {
            inside = Some((b'*', 1));
            i += 1;
        } else if rest.starts_with(comment) {
            break;
        } else if lang == Quotes::Groovy && (c == b'/' || rest.starts_with(b"$/")) {
            // A string only where a value is expected, else a division.
            let before = b[..i].trim_ascii_end();
            if before.last().is_some_and(|x| b"=(,[:~?&|!+{;".contains(x)) || before.ends_with(b"return") {
                inside = Some((c, 3));
                i += (c == b'$') as usize;
            }
        } else if quote && b[i + 1..].contains(&c) {
            short = Some(c);
        }
        i += 1;
    }
    inside
}

/// Whether a string may be left open at the end of a shell-like line. The
/// quoting rules differ (`'a\'`, `$'it\'s'`), so it is if any of them says so.
fn leaves_open(line: &str) -> bool {
    let odd = ['"', '\'', '`'].iter().any(|q| line.matches(*q).count() % 2 == 1);
    let scan = |escape_in_single: bool| {
        let mut open = None;
        let mut cs = line.chars();
        while let Some(c) = cs.next() {
            match (c, open) {
                ('\\', o) if o != Some('\'') || escape_in_single => {
                    cs.next();
                }
                ('"' | '\'' | '`', None) => open = Some(c),
                (c, Some(o)) if c == o => open = None,
                _ => {}
            }
        }
        open.is_some()
    };
    odd || scan(false) || scan(true)
}

/// Strings over several lines with other signs than quotes: what starts one,
/// and its end (`{}`: what the sign has in its group). No end: just that line.
fn other_strings(lang: &str) -> Option<(&'static str, &'static str)> {
    Some(match lang {
        "Nix" => ("''", "''"),
        "jsonnet" => (r"\|\|\|", "|||"),
        "CMake" => (r"\[(=*)\[", "]{}]"),
        "OCaml" => (r"\{([a-z_]*)\|", "|{}}"),
        "Haskell" => (r"\[[A-Za-z_.]+\|", "|]"),
        "Ruby" | "Ruby on Rails" => (r"%[qQwWiIrx]?([(\[{<])", "{}"),
        "Elixir" => (r"~[a-zA-Z]+([(\[{<|/])", "{}"),
        "Zig" => (r"\\\\", ""),
        _ => return None,
    })
}

/// Whether such a string is left open at the end of a line.
fn other_open(line: &str, start: &regex::Regex, end: &str) -> bool {
    let mut at = 0;
    while let Some(c) = start.captures_at(line, at) {
        let sign = match c.get(1).map_or("", |m| m.as_str()) {
            "(" => ")",
            "[" => "]",
            "{" => "}",
            "<" => ">",
            s => s,
        };
        let from = c.get(0).unwrap().end();
        match line[from..].find(&end.replace("{}", sign)) {
            Some(p) => at = from + p + end.len().max(1),
            None => return true,
        }
        if at >= line.len() {
            break;
        }
    }
    false
}

fn clean(text: &str, trim_trailing: bool, strings: bool, other: Option<(&str, &str)>, after: fn(Inside, &str) -> Inside) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blanks = 0;
    let mut inside: Inside = None;
    let body = text.trim_end_matches('\n');
    let mut docs: std::collections::VecDeque<Heredoc> = Default::default();
    // A string left open. Where it ends is a guess (an apostrophe in a comment
    // looks the same), so everything after it stays as it is.
    let mut open = false;
    let other = other.and_then(|(start, end)| Some((regex::Regex::new(start).ok()?, end)));
    for line in body.split('\n') {
        if strings {
            let mut only_this = false;
            let in_doc = !docs.is_empty();
            if let Some(d) = docs.front() {
                if d.ends_at(line) {
                    docs.pop_front();
                }
            } else if !open {
                docs.extend(heredocs(line));
                let comment = line.trim_start_matches(ws).starts_with('#');
                open = !comment && leaves_open(line);
                if let Some((start, end)) = &other
                    && !comment
                {
                    only_this = end.is_empty() && start.is_match(line);
                    open |= !end.is_empty() && other_open(line, start, end);
                }
            }
            if in_doc || open || only_this || !docs.is_empty() {
                for _ in 0..std::mem::take(&mut blanks) {
                    out.push('\n');
                }
                out.push_str(line);
                out.push('\n');
                continue;
            }
        }
        let was_inside = inside.is_some();
        inside = after(inside, line);
        let raw = was_inside || inside.is_some();
        let l = if trim_trailing && inside.is_none() { line.trim_end_matches(ws) } else { line };
        // `\ ` at the end is an escaped space, not a lost one.
        let escaped = strings && l.len() < line.len() && l.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1;
        let l = if escaped { line } else { l };
        if l.trim_matches(ws).is_empty() && !raw {
            blanks += 1;
            continue;
        }
        if !out.is_empty() {
            for _ in 0..blanks.min(2) {
                out.push('\n');
            }
        }
        blanks = 0;
        out.push_str(l);
        out.push('\n');
    }
    out
}

struct Heredoc {
    /// The word on the line that ends it.
    end: String,
    /// What was between `<<` and the word: `-`, `~`, `<` (PHP) or nothing.
    kind: char,
}

impl Heredoc {
    fn ends_at(&self, line: &str) -> bool {
        match self.kind {
            '<' => line.trim_matches(ws).strip_prefix(self.end.as_str()).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_')),
            '~' => line.trim_start_matches(ws) == self.end,
            // Ruby allows spaces here, but the shell does not.
            '-' => line.trim_start_matches('\t') == self.end,
            _ => line == self.end,
        }
    }
}

/// The heredocs that start on a line (`<<EOF`, `<<-'X'`, `<<<PHP`).
fn heredocs(line: &str) -> Vec<Heredoc> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(p) = rest.find("<<") {
        rest = &rest[p + 2..];
        let kind = rest.chars().next().filter(|c| "<-~".contains(*c)).unwrap_or(' ');
        let r = rest.trim_start_matches('<').trim_start_matches(['-', '~']).trim_start_matches([' ', '\t']);
        let r = r.trim_start_matches(['"', '\'', '`', '\\']);
        let n = r.find(|c: char| !(c.is_alphanumeric() || "_-.!".contains(c))).unwrap_or(r.len());
        if n > 0 && !r.starts_with(|c: char| c.is_ascii_digit()) {
            out.push(Heredoc { end: r[..n].to_string(), kind });
        }
    }
    out
}

// ====================================================================== lexing

/// Whether a kind of string may run over several lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ml {
    No,
    One,
    Multi,
}

/// What counts as a comment or string in a language, so structure is only
/// read from real code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lex {
    line_slash: bool,
    c_block: bool,
    dash2: bool,
    dq: Ml,
    sq: Ml,
    backtick: Ml,
    triple: bool,
    rust: bool,
    regex: bool,
    lua: bool,
}

const NONE_LEX: Lex = Lex {
    line_slash: false,
    c_block: false,
    dash2: false,
    dq: Ml::No,
    sq: Ml::No,
    backtick: Ml::No,
    triple: false,
    rust: false,
    regex: false,
    lua: false,
};
const C_LEX: Lex = Lex { line_slash: true, c_block: true, dq: Ml::One, sq: Ml::One, ..NONE_LEX };
const JS_LEX: Lex = Lex { backtick: Ml::Multi, regex: true, ..C_LEX };
const TRIPLE_LEX: Lex = Lex { triple: true, ..C_LEX };
const RUST_LEX: Lex = Lex { line_slash: true, c_block: true, dq: Ml::Multi, rust: true, ..NONE_LEX };
const GO_LEX: Lex = Lex { backtick: Ml::Multi, ..C_LEX };
const LUA_LEX: Lex = Lex { dash2: true, lua: true, dq: Ml::One, sq: Ml::One, ..NONE_LEX };

#[derive(Clone, Debug, PartialEq)]
enum St {
    Code,
    Comment(String),
    Str { end: String, esc: bool, ml: bool },
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// Lua long bracket level at the start of `s` (`[[` → 0, `[==[` → 2).
fn long_bracket(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.first() != Some(&b'[') {
        return None;
    }
    let n = b[1..].iter().take_while(|&&c| c == b'=').count();
    (b.get(1 + n) == Some(&b'[')).then_some(n)
}

/// Copy `line` with comments blanked to spaces and string contents to `_`,
/// keeping byte positions. `st` carries strings and comments across lines.
fn mask_line(lex: &Lex, st: &mut St, line: &str) -> String {
    let b = line.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut prev_sig: u8 = 0;
    let fill = |out: &mut Vec<u8>, n: usize, ch: u8| out.extend(std::iter::repeat_n(ch, n));
    while i < b.len() {
        let rest = &line[i..];
        let cl = rest.chars().next().map_or(1, char::len_utf8);
        match st {
            St::Comment(end) => {
                if rest.starts_with(end.as_str()) {
                    fill(&mut out, end.len(), b' ');
                    i += end.len();
                    *st = St::Code;
                } else {
                    fill(&mut out, cl, b' ');
                    i += cl;
                }
                continue;
            }
            St::Str { end, esc, .. } => {
                if *esc && b[i] == b'\\' {
                    let n = 1 + line[i + 1..].chars().next().map_or(0, char::len_utf8);
                    fill(&mut out, n, b'_');
                    i += n;
                } else if rest.starts_with(end.as_str()) {
                    fill(&mut out, end.len(), b'_');
                    i += end.len();
                    *st = St::Code;
                } else {
                    fill(&mut out, cl, b'_');
                    i += cl;
                }
                continue;
            }
            St::Code => {}
        }
        let c = b[i];
        let prev = if i > 0 { b[i - 1] } else { 0 };
        // Comments that run to the end of the line.
        let line_comment = (lex.line_slash && rest.starts_with("//"))
            || (lex.dash2 && rest.starts_with("--") && !(lex.lua && long_bracket(&rest[2..]).is_some()));
        if line_comment {
            fill(&mut out, b.len() - i, b' ');
            break;
        }
        let open = |st: &mut St, out: &mut Vec<u8>, start: &str, new: St, ch: u8| {
            fill(out, start.len(), ch);
            *st = new;
            start.len()
        };
        if lex.c_block && rest.starts_with("/*") {
            i += open(st, &mut out, "/*", St::Comment("*/".into()), b' ');
            continue;
        }
        if lex.lua && rest.starts_with("--") {
            if let Some(n) = long_bracket(&rest[2..]) {
                let end = format!("]{}]", "=".repeat(n));
                i += open(st, &mut out, &rest[..4 + n], St::Comment(end), b' ');
                continue;
            }
        }
        if lex.lua && c == b'[' {
            if let Some(n) = long_bracket(rest) {
                let end = format!("]{}]", "=".repeat(n));
                i += open(st, &mut out, &rest[..2 + n], St::Str { end, esc: false, ml: true }, b'_');
                continue;
            }
        }
        if lex.triple && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            let d = &rest[..3];
            i += open(st, &mut out, d, St::Str { end: d.into(), esc: true, ml: true }, b'_');
            continue;
        }
        if lex.rust && matches!(c, b'r' | b'b' | b'c') && !is_ident(prev) {
            let s = if c == b'r' { &rest[1..] } else if rest.as_bytes().get(1) == Some(&b'r') { &rest[2..] } else { "" };
            let hashes = s.bytes().take_while(|&x| x == b'#').count();
            if !s.is_empty() && s.as_bytes().get(hashes) == Some(&b'"') {
                let start_len = rest.len() - s.len() + hashes + 1;
                let end = format!("\"{}", "#".repeat(hashes));
                i += open(st, &mut out, &rest[..start_len], St::Str { end, esc: false, ml: true }, b'_');
                continue;
            }
        }
        if c == b'"' && lex.dq != Ml::No {
            i += open(st, &mut out, "\"", St::Str { end: "\"".into(), esc: true, ml: lex.dq == Ml::Multi }, b'_');
            continue;
        }
        if c == b'\'' && lex.sq != Ml::No || (c == b'\'' && lex.rust) {
            if lex.rust {
                // 'a' or '\n' is a char literal; 'a alone is a lifetime.
                let rb = rest.as_bytes();
                let len = if rb.get(1) == Some(&b'\\') {
                    rest.get(3..).and_then(|r| r.find('\'')).map(|p| p + 4)
                } else {
                    let ch = rest[1..].chars().next();
                    ch.and_then(|ch| (rest[1 + ch.len_utf8()..].starts_with('\'')).then_some(2 + ch.len_utf8()))
                };
                if let Some(n) = len {
                    fill(&mut out, n, b'_');
                    i += n;
                } else {
                    out.push(c);
                    i += 1;
                }
                continue;
            }
            if lex.sq == Ml::One {
                // Only a string if it closes on this line (otherwise an apostrophe).
                let mut j = i + 1;
                let mut found = None;
                while j < b.len() {
                    if b[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b[j] == b'\'' {
                        found = Some(j);
                        break;
                    }
                    j += 1;
                }
                if let Some(j) = found {
                    fill(&mut out, j + 1 - i, b'_');
                    i = j + 1;
                } else {
                    out.push(c);
                    i += 1;
                }
                continue;
            }
            i += open(st, &mut out, "'", St::Str { end: "'".into(), esc: true, ml: true }, b'_');
            continue;
        }
        if c == b'`' && lex.backtick != Ml::No {
            i += open(st, &mut out, "`", St::Str { end: "`".into(), esc: lex.regex, ml: lex.backtick == Ml::Multi }, b'_');
            continue;
        }
        // `return /x/` and the like: a word that cannot be divided.
        let after_word = || {
            let t = String::from_utf8_lossy(&out[out.len().saturating_sub(40)..]);
            let t = t.trim_end_matches(ws);
            ["return", "typeof", "case", "in", "of", "delete", "void", "throw", "else", "do", "yield", "await"]
                .iter()
                .any(|w| t.strip_suffix(w).is_some_and(|r| !r.ends_with(|c: char| c.is_alphanumeric() || "_$.".contains(c))))
        };
        if lex.regex && c == b'/' && (prev_sig == 0 || prev_sig.is_ascii_lowercase() && after_word() || b"(,=:[!&|?{};+-*%<>~^".contains(&prev_sig)) {
            // A regular expression literal: skip to its closing slash.
            let mut j = i + 1;
            let mut class = false;
            let mut end = None;
            // Bounded, or a line full of slashes would take minutes.
            while j < b.len().min(i + 1000) {
                match b[j] {
                    b'\\' => j += 1,
                    b'[' => class = true,
                    b']' => class = false,
                    b'/' if !class => {
                        end = Some(j);
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
            if let Some(j) = end.filter(|&j| j > i + 1) {
                fill(&mut out, j + 1 - i, b'_');
                i = j + 1;
                prev_sig = b'_';
                continue;
            }
        }
        out.extend_from_slice(&b[i..i + cl]);
        if !c.is_ascii_whitespace() {
            prev_sig = c;
        }
        i += cl;
    }
    if let St::Str { ml: false, .. } = st {
        if !line.ends_with('\\') {
            *st = St::Code;
        }
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

// ====================================================================== brace languages

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaseStyle {
    /// No switch/case handling.
    None,
    /// `case` one level inside the switch, its body one more (C, Java, JS).
    Indented,
    /// `case` level with the switch (Go).
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BraceCfg {
    lex: Lex,
    /// `#` lines (C preprocessor) go to column 0.
    preproc: bool,
    case: CaseStyle,
    brackets: &'static str,
}

fn closer_of(c: char) -> char {
    match c {
        '{' => '}',
        '(' => ')',
        '[' => ']',
        _ => '\0',
    }
}

/// A bracket that is still open.
#[derive(Clone)]
struct Open {
    ch: char,
    level: usize,
    cases: bool,
}

fn is_case_label(t: &str) -> bool {
    let starts = t.starts_with("case ") || t.starts_with("case(") || t.starts_with("default:") || t.starts_with("default :");
    starts && (t.ends_with(':') || t.contains("->") || t.contains("=>") || t.starts_with("default"))
}

/// Re-indent a brace language by its bracket structure.
pub fn brace(text: &str, unit: &str, cfg: &BraceCfg) -> String {
    brace_part(text, 0, unit, cfg, "", 0, false).0
}

/// The same for the lines after the first `from`: with `base` in front, and
/// `less` levels less. Also returns the lowest level of them.
/// `alone`: it is not known what is above these lines.
fn brace_part(text: &str, from: usize, unit: &str, cfg: &BraceCfg, base_pad: &str, less: usize, alone: bool) -> (String, usize) {
    let text = text.trim_end_matches(['\n', ' ', '\t']);
    let mut out: Vec<String> = Vec::new();
    let mut st = St::Code;
    let mut stack: Vec<Open> = Vec::new();
    // What was open at each `#if`: its other branches start from there too. And
    // what was at the end of the branch with the fewest, which goes on after it.
    let mut ifs: Vec<(Vec<Open>, Option<Vec<Open>>)> = Vec::new();
    // What was open before a `#define`, which may hold half a block.
    let mut define: Option<Vec<Open>> = None;
    let mut blank_pending = false;
    let mut first = 0;
    let mut least: Option<usize> = None;
    // The last line of code ends where something new begins.
    let mut fresh: Option<bool> = None;
    // How far the comment we are in was moved, in columns.
    let mut moved = 0isize;
    let tab = if unit.starts_with('\t') { 4 } else { unit.len().max(1) };
    let lead = |l: &str| l.chars().take_while(|c| *c == ' ' || *c == '\t').fold(0, |n, c| if c == '\t' { n + tab - n % tab } else { n + 1 }) as isize;
    let lines: Vec<&str> = text.split('\n').collect();
    if alone {
        stack = missing_openers(cfg, &lines);
    }
    for (at, &line) in lines.iter().enumerate() {
        if at == from {
            first = out.len();
            blank_pending = false;
            moved = 0; // A comment that begins above stays where it is.
        }
        let start = st.clone();
        let ended = at == 0 || !lines[at - 1].trim_end_matches(ws).ends_with('\\');
        if ended && let Some(s) = define.take() {
            stack = s;
        }
        let masked = mask_line(&cfg.lex, &mut st, line);
        if matches!(start, St::Comment(_)) {
            // The lines of a comment move together, so drawings survive.
            let t = line.trim_matches(ws);
            if t.is_empty() {
                out.push(String::new());
            } else if moved == 0 {
                out.push(line.trim_end_matches(ws).to_string());
            } else {
                let n = (lead(line) + moved).max(0) as usize;
                let pad = if unit.starts_with('\t') { format!("{}{}", "\t".repeat(n / tab), " ".repeat(n % tab)) } else { " ".repeat(n) };
                out.push(format!("{pad}{t}"));
            }
            let level = stack.last().map_or(0, |o| o.level + 1 + o.cases as usize);
            update_stack(&masked, cfg, &mut stack, level);
            continue;
        }
        if matches!(start, St::Str { .. }) {
            // Inside a multi-line string: the text is content, leave it alone.
            out.push(line.to_string());
            update_stack(&masked, cfg, &mut stack, 0);
            continue;
        }
        let trimmed = line.trim_matches(ws);
        if trimmed.is_empty() {
            blank_pending = !out.is_empty();
            continue;
        }
        let ends_in_string = matches!(st, St::Str { .. });
        let body = if ends_in_string { line.trim_start_matches(ws) } else { trimmed };
        let base = stack.last().map_or(0, |o| o.level + 1 + o.cases as usize);
        let mut level;
        // Only code counts: no comments, and no `#if` between two lines.
        let code = masked.trim_matches(ws).trim_end_matches('\\').trim_end_matches(ws);
        let was_fresh = fresh.unwrap_or(alone && ends_item(cfg, code));
        if !code.is_empty() && !(cfg.preproc && code.starts_with('#') && !code[1..].trim_start_matches(ws).starts_with("define")) {
            fresh = Some(code.ends_with(['{', '(', '[', ',']));
        }
        {
            let mt = masked.trim_start_matches(ws);
            let lead_ws = masked.len() - mt.len();
            let first_is_code = line.len() > lead_ws && masked.as_bytes().get(lead_ws) == line.as_bytes().get(lead_ws);
            let closers = if first_is_code {
                mt.chars().take_while(|c| *c == ' ' || cfg.brackets.chars().any(|o| closer_of(o) == *c)).filter(|c| *c != ' ').count()
            } else {
                0
            };
            if closers > 0 && !stack.is_empty() {
                let k = closers.min(stack.len());
                level = stack[stack.len() - k].level;
            } else {
                level = base;
                if cfg.case != CaseStyle::None && first_is_code && is_case_label(mt.trim_end_matches(ws)) {
                    if let Some(top) = stack.last_mut().filter(|o| o.ch == '{') {
                        match cfg.case {
                            CaseStyle::Indented => {
                                level = top.level + 1;
                                top.cases = true;
                            }
                            _ => level = top.level,
                        }
                    }
                } else if first_is_code
                    && !was_fresh
                    && !(cfg.preproc && is_field(code))
                    && ((mt.starts_with('.') && !mt.starts_with("..") && !mt[1..].starts_with(|c: char| c.is_ascii_digit()))
                        || mt.starts_with("&&")
                        || mt.starts_with("||")
                        || (["? ", ": ", "?."].iter().any(|s| mt.starts_with(s)) && cfg.lex.regex))
                {
                    level += 1;
                }
            }
            if cfg.preproc && trimmed.starts_with('#') {
                level = 0;
                let word = trimmed[1..].trim_start_matches(ws);
                if word.starts_with("if") {
                    if ifs.len() < MAX_DEPTH {
                        ifs.push((stack.clone(), None));
                    }
                } else if word.starts_with("el") {
                    if let Some((before, fewest)) = ifs.last_mut() {
                        let end = std::mem::replace(&mut stack, before.clone());
                        if fewest.as_ref().is_none_or(|f| end.len() < f.len()) {
                            *fewest = Some(end);
                        }
                    }
                } else if word.starts_with("endif") {
                    if let Some((_, Some(fewest))) = ifs.pop() && fewest.len() < stack.len() {
                        stack = fewest;
                    }
                } else if word.starts_with("define") {
                    define = Some(stack.clone());
                }
            }
        }
        // Blank lines: keep one, but not right after an opening bracket or before a closing one.
        if blank_pending {
            let after_open = out.last().is_some_and(|l| l.trim_end_matches(ws).ends_with(['{', '(', '[']));
            let before_close = trimmed.starts_with(['}', ')', ']']);
            let continued = out.last().is_some_and(|l| l.trim_end_matches(ws).ends_with('\\'));
            if continued || !after_open && !before_close {
                out.push(String::new());
            }
            blank_pending = false;
        }
        let left = cfg.preproc && trimmed.starts_with('#');
        if at >= from && !left {
            least = Some(least.map_or(level, |l| l.min(level)));
        }
        let pad = if left { String::new() } else { format!("{base_pad}{}", unit.repeat(level.saturating_sub(less).min(MAX_DEPTH))) };
        if matches!(st, St::Comment(_)) {
            let least = lines[at + 1..]
                .iter()
                .scan(false, |done, l| (!std::mem::replace(done, l.contains("*/"))).then_some(*l))
                .filter(|l| !l.trim_matches(ws).is_empty())
                .map(lead)
                .min()
                .unwrap_or(0);
            // Not further left than there is room.
            moved = (lead(&pad) - lead(line)).max(-least);
        }
        out.push(format!("{pad}{body}"));
        update_stack(&masked, cfg, &mut stack, level);
    }
    let mut s = out[first..].join("\n");
    s.push('\n');
    (s, least.unwrap_or(0))
}

/// `.name = value` or `.name[1].x = value`, and not the end of a statement.
fn is_field(code: &str) -> bool {
    let Some(r) = code.strip_prefix('.') else { return false };
    let name = r.trim_start_matches(|c: char| c.is_alphanumeric() || "_.[] \t".contains(c));
    r.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.starts_with('=') && !name.starts_with("==") && !code.ends_with(';')
}

/// The first of some lines is an item of a list, with a comma, and not the
/// first part of a call.
fn ends_item(cfg: &BraceCfg, code: &str) -> bool {
    let count = |open: bool| code.chars().filter(|&c| cfg.brackets.chars().any(|o| c == if open { o } else { closer_of(o) })).count();
    code.ends_with(',') && count(true) == count(false)
}

/// Brackets that are closed in these lines, but were opened above them.
fn missing_openers(cfg: &BraceCfg, lines: &[&str]) -> Vec<Open> {
    let mut st = St::Code;
    let (mut open, mut missing) = (Vec::new(), Vec::new());
    for l in lines {
        for c in mask_line(&cfg.lex, &mut st, l).chars() {
            if cfg.brackets.contains(c) {
                open.push(c);
            } else if let Some(o) = cfg.brackets.chars().find(|&o| closer_of(o) == c) {
                if open.last() == Some(&o) {
                    open.pop();
                } else if open.is_empty() && missing.len() < MAX_DEPTH {
                    missing.push(o);
                }
            }
        }
    }
    missing.iter().rev().enumerate().map(|(level, &ch)| Open { ch, level, cases: false }).collect()
}

fn update_stack(masked: &str, cfg: &BraceCfg, stack: &mut Vec<Open>, mut level: usize) {
    for c in masked.chars() {
        if cfg.brackets.contains(c) {
            stack.push(Open { ch: c, level, cases: false });
        } else if cfg.brackets.chars().any(|o| closer_of(o) == c) {
            // Only look a little way up: anything further is a mismatch.
            if let Some(up) = stack.iter().rev().take(3).position(|o| closer_of(o.ch) == c) {
                // `if (a &&` / `b) {`: the block belongs to the `if`.
                level = level.min(stack[stack.len() - up - 1].level);
                stack.truncate(stack.len() - up - 1);
            }
        }
    }
}

// ====================================================================== Lua

/// Re-indent Lua by its brackets and `then … end` words. Every line goes at
/// most one level deeper than the line that opened its block.
pub fn lua(text: &str, unit: &str) -> String {
    lua_part(text, 0, unit, "", 0).0
}

/// See `brace_part`.
fn lua_part(text: &str, from: usize, unit: &str, base: &str, less: usize) -> (String, usize) {
    const WORD: char = 'w';
    let mut out: Vec<String> = Vec::new();
    let mut st = St::Code;
    // What was opened, and the level of its line.
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut blank_pending = false;
    let mut first = 0;
    let mut least: Option<usize> = None;
    for (at, line) in text.trim_end_matches(['\n', ' ', '\t']).split('\n').enumerate() {
        if at == from {
            first = out.len();
            blank_pending = false;
        }
        let start = st.clone();
        let masked = mask_line(&LUA_LEX, &mut st, line);
        // Only the code, with spaces for everything else.
        let code: String = masked.bytes().zip(line.bytes()).map(|(m, l)| if m == l && m.is_ascii() { m as char } else { ' ' }).collect();
        let trimmed = line.trim_matches(ws);
        if start == St::Code && trimmed.is_empty() {
            blank_pending = !out.is_empty();
            continue;
        }
        let mut level = stack.last().map_or(0, |o| o.1 + 1);
        let mut leading = true;
        let b = code.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let from = i;
            i += 1;
            if is_ident(b[from]) {
                while i < b.len() && is_ident(b[i]) {
                    i += 1;
                }
            } else if b[from] == b' ' || b[from] == b'\t' {
                continue;
            }
            let field = from > 0 && b[from - 1] == b'.' && !(from > 1 && b[from - 2] == b'.');
            let word = if field { "" } else { &code[from..i] };
            let (close, open) = match word {
                "end" | "until" | "elseif" => (Some(WORD), None),
                "else" => (Some(WORD), Some(WORD)),
                "function" | "do" | "then" | "repeat" => (None, Some(WORD)),
                "(" | "[" | "{" => (None, word.chars().next()),
                ")" => (Some('('), None),
                "]" => (Some('['), None),
                "}" => (Some('{'), None),
                _ => (None, None),
            };
            if let Some(c) = close {
                let at = if c == WORD { stack.iter().rposition(|o| o.0 == c) } else { stack.len().checked_sub(1).filter(|&k| stack[k].0 == c) };
                if let Some(k) = at {
                    if leading {
                        level = stack[k].1;
                    }
                    stack.truncate(k);
                }
            }
            leading &= close.is_some() && open.is_none();
            if let Some(o) = open {
                stack.push((o, level));
            }
        }
        if std::mem::take(&mut blank_pending) {
            out.push(String::new());
        }
        if at >= from && start == St::Code {
            least = Some(least.map_or(level, |l| l.min(level)));
        }
        let pad = format!("{base}{}", unit.repeat(level.saturating_sub(less).min(MAX_DEPTH)));
        out.push(match (&start, &st) {
            // Long strings and comments stay as they are.
            (St::Code, St::Str { .. }) => format!("{pad}{}", line.trim_start_matches(ws)),
            (St::Code, _) => format!("{pad}{trimmed}"),
            _ => line.to_string(),
        });
    }
    let mut s = out[first..].join("\n");
    s.push('\n');
    (s, least.unwrap_or(0))
}

// ====================================================================== JSON

/// Pretty-print JSON, keeping key order, number spelling and comments (JSONC).
pub fn json(text: &str, unit: &str) -> Result<String, String> {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth: usize = 0;
    let mut stack: Vec<u8> = Vec::new();
    let mut pending_nl = false;
    // The last token ended a value, so only `,` `:` or a closing bracket may follow.
    let mut after_value = false;
    // The last thing written was a `//` comment: nothing may join its line.
    let mut after_comment = false;
    let mut i = 0;
    let line_of = |pos: usize| text[..pos].matches('\n').count() + 1;
    let nl = |out: &mut String, depth: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&unit.repeat(depth));
    };
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments (JSONC).
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            let end = text[i..].find('\n').map_or(b.len(), |p| i + p);
            if pending_nl || out.is_empty() {
                nl(&mut out, depth);
            } else {
                out.push(' ');
            }
            out.push_str(text[i..end].trim_end_matches(ws));
            pending_nl = true;
            after_comment = true;
            i = end;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let end = text[i + 2..].find("*/").map(|p| i + p + 4).ok_or_else(|| format!("Unclosed comment on line {}", line_of(i)))?;
            if pending_nl {
                nl(&mut out, depth);
                pending_nl = false;
            } else if !out.is_empty() && !out.ends_with([' ', '\n']) {
                out.push(' ');
            }
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        if pending_nl {
            if !matches!(c, b',' | b':' | b'}' | b']') || after_comment && matches!(c, b',' | b':') {
                nl(&mut out, depth);
            }
            pending_nl = false;
        }
        after_comment = false;
        let starts_value = !matches!(c, b',' | b':' | b'}' | b']');
        if starts_value && after_value && depth > 0 {
            return Err(format!("Not valid JSON: a comma or colon is missing on line {}", line_of(i)));
        }
        after_value = !matches!(c, b',' | b':' | b'{' | b'[');
        match c {
            b'{' | b'[' => {
                out.push(c as char);
                // Empty object or array stays on one line.
                let close = if c == b'{' { b'}' } else { b']' };
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if b.get(j) == Some(&close) {
                    out.push(close as char);
                    i = j + 1;
                    after_value = true;
                    pending_nl = depth == 0;
                    continue;
                }
                stack.push(close);
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(TOO_DEEP.into());
                }
                pending_nl = true;
            }
            b'}' | b']' => {
                if stack.pop() != Some(c) {
                    return Err(format!("Unexpected '{}' on line {}: brackets don't match", c as char, line_of(i)));
                }
                depth -= 1;
                nl(&mut out, depth);
                out.push(c as char);
                pending_nl = depth == 0;
            }
            b',' => {
                out.push(',');
                pending_nl = true;
            }
            b':' => out.push_str(": "),
            b'"' | b'\'' => {
                let q = c;
                let mut j = i + 1;
                while j < b.len() && b[j] != q {
                    if b[j] == b'\\' {
                        j += 1;
                    }
                    if b.get(j) == Some(&b'\n') {
                        return Err(format!("Unclosed string on line {}", line_of(i)));
                    }
                    j += 1;
                }
                if j >= b.len() {
                    return Err(format!("Unclosed string on line {}", line_of(i)));
                }
                out.push_str(&text[i..=j]);
                i = j + 1;
                if depth == 0 {
                    pending_nl = true;
                }
                continue;
            }
            _ => {
                let mut j = i;
                while j < b.len() && !b[j].is_ascii_whitespace() && !b"{}[]:,\"'/".contains(&b[j]) {
                    j += 1;
                }
                if j == i {
                    return Err(format!("Unexpected '{}' on line {}", c as char, line_of(i)));
                }
                out.push_str(&text[i..j]);
                i = j;
                if depth == 0 {
                    pending_nl = true;
                }
                continue;
            }
        }
        i += 1;
    }
    if !stack.is_empty() {
        return Err("Not valid JSON: a bracket is never closed".into());
    }
    while out.ends_with([' ', '\n']) {
        out.pop();
    }
    out.push('\n');
    Ok(out)
}

// ====================================================================== CSS

/// Lay out CSS, SCSS or Less: one declaration per line, one selector per line.
pub fn css(text: &str, unit: &str, slash_comments: bool) -> Result<String, String> {
    let b = text.as_bytes();
    let mut lines: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut buf = String::new();
    let mut paren = 0i32;
    let mut blank_before_next = false;
    let mut i = 0;
    let push = |lines: &mut Vec<String>, depth: usize, s: &str, blank: &mut bool| {
        if *blank && !lines.is_empty() && !s.starts_with('}') {
            lines.push(String::new());
        }
        *blank = false;
        lines.push(format!("{}{}", unit.repeat(depth), s));
    };
    while i < b.len() {
        let c = b[i];
        let rest = &text[i..];
        // Unquoted addresses are copied as they are.
        if text.is_char_boundary(i + 1) && buf.len() >= 4 && buf.as_bytes()[buf.len() - 4..].eq_ignore_ascii_case(b"url(") && !rest.starts_with(['"', '\'', ' ', '\n', '\t']) {
            let n = rest.find([')', '\n']).unwrap_or(rest.len());
            if n > 0 {
                buf.push_str(&rest[..n]);
                i += n;
                continue;
            }
        }
        if slash_comments && rest.starts_with("//") && (paren > 0 || !buf.trim_matches(ws).is_empty()) {
            // Joining these lines would comment code out.
            let line = text[..i].matches('\n').count() + 1;
            return Err(format!("The // comment on line {line} is in the middle of a rule, so this cannot be beautified safely"));
        }
        // Comments.
        if rest.starts_with("/*") || (slash_comments && rest.starts_with("//")) {
            let end = if rest.starts_with("/*") {
                rest.find("*/").map_or(b.len(), |p| i + p + 2)
            } else {
                rest.find('\n').map_or(b.len(), |p| i + p)
            };
            let comment = &text[i..end];
            if buf.trim_matches(ws).is_empty() {
                // A comment on its own: own line(s), re-indented.
                let had_blank = text[..i].trim_end_matches([' ', '\t']).ends_with("\n\n") || text[..i].trim_end_matches([' ', '\t']).ends_with("\n\r\n");
                if had_blank {
                    blank_before_next = true;
                }
                // Comment trailing a declaration on the same line stays there.
                let same_line = !text[..i].trim_end_matches([' ', '\t']).ends_with('\n')
                    && lines.last().is_some_and(|l| l.ends_with(';') || l.ends_with('{'));
                if same_line && !comment.contains('\n') {
                    let last = lines.last_mut().unwrap();
                    last.push(' ');
                    last.push_str(comment);
                } else {
                    for (k, l) in comment.lines().enumerate() {
                        let l = if k == 0 { l.trim_matches(ws).to_string() } else if l.trim_start_matches(ws).starts_with('*') { format!(" {}", l.trim_matches(ws)) } else { l.trim_matches(ws).to_string() };
                        push(&mut lines, depth, &l, &mut blank_before_next);
                    }
                }
                buf.clear();
            } else {
                buf.push_str(comment);
            }
            i = end;
            continue;
        }
        // Strings, escapes and SCSS's `#{...}` stay as they are.
        if let Some(n) = css_verbatim(rest) {
            buf.push_str(&rest[..n]);
            i += n;
            continue;
        }
        match c {
            b'(' => {
                paren += 1;
                buf.push('(');
            }
            b')' => {
                paren -= 1;
                buf.push(')');
            }
            b'{' if paren <= 0 => {
                let prelude = collapse_ws(&buf, true);
                let prelude = prelude.trim_matches(ws);
                // Top-level rules are separated by a blank line, unless a comment heads the rule.
                let after_comment = lines.last().is_some_and(|l| l.trim_end_matches(ws).ends_with("*/") || l.trim_start_matches(ws).starts_with("//"));
                if depth == 0 && !lines.is_empty() && !after_comment {
                    blank_before_next = true;
                }
                if !prelude.starts_with('@') && !prelude.contains(['\\', '#']) && split_top(prelude, b',').len() > 1 {
                    let parts = split_top(prelude, b',');
                    let n = parts.len();
                    for (k, p) in parts.into_iter().enumerate() {
                        let p = p.trim_matches(ws);
                        let s = if k + 1 < n { format!("{p},") } else { format!("{p} {{") };
                        push(&mut lines, depth, &s, &mut blank_before_next);
                    }
                } else {
                    let s = if prelude.is_empty() { "{".to_string() } else { format!("{prelude} {{") };
                    push(&mut lines, depth, &s, &mut blank_before_next);
                }
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(TOO_DEEP.into());
                }
                buf.clear();
            }
            b';' if paren <= 0 => {
                let d = declaration(&buf);
                if !d.is_empty() {
                    push(&mut lines, depth, &format!("{d};"), &mut blank_before_next);
                }
                buf.clear();
            }
            b'}' => {
                let d = declaration(&buf);
                if !d.is_empty() {
                    push(&mut lines, depth, &format!("{d};"), &mut blank_before_next);
                }
                buf.clear();
                depth = depth.saturating_sub(1);
                blank_before_next = false;
                push(&mut lines, depth, "}", &mut blank_before_next);
                blank_before_next = true;
            }
            _ => {
                let cl = rest.chars().next().map_or(1, char::len_utf8);
                buf.push_str(&rest[..cl]);
                i += cl;
                continue;
            }
        }
        i += 1;
    }
    let tail = collapse_ws(&buf, true);
    if !tail.trim_matches(ws).is_empty() {
        push(&mut lines, depth, tail.trim_matches(ws), &mut blank_before_next);
    }
    let mut s = lines.join("\n");
    s.push('\n');
    Ok(s)
}

/// Collapse runs of whitespace outside quotes into one space. `escapes`: a
/// backslash protects the next character, as in style sheets but not markup.
fn collapse_ws(s: &str, escapes: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut quote: Option<char> = None;
    let mut space = false;
    let mut escaped = false;
    for c in s.chars() {
        if let Some(q) = quote {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' && escapes {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        if std::mem::take(&mut escaped) {
            out.push(c);
            continue;
        }
        if c.is_ascii_whitespace() {
            space = true;
            continue;
        }
        escaped = escapes && c == '\\';
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        if c == '"' || c == '\'' {
            quote = Some(c);
        }
        out.push(c);
    }
    out
}

/// Split on `sep` outside brackets and quotes.
fn split_top(s: &str, sep: u8) -> Vec<&str> {
    let b = s.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut last = 0;
    let mut escaped = false;
    for (i, &c) in b.iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote {
                quote = 0;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            _ if c == sep && depth == 0 => {
                parts.push(&s[last..i]);
                last = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[last..]);
    parts
}

/// `color:red` → `color: red`; `rgba(0,0,0,.5)` → `rgba(0, 0, 0, .5)`.
fn declaration(buf: &str) -> String {
    let d = collapse_ws(buf, true);
    let d = d.trim_matches(ws);
    if d.is_empty() {
        return String::new();
    }
    if d.starts_with('@') || d.starts_with('&') || d.starts_with('%') {
        return d.to_string();
    }
    // First colon outside brackets/quotes.
    let b = d.as_bytes();
    let mut depth = 0;
    let mut quote = 0u8;
    let mut colon = None;
    let mut escaped = false;
    for (i, &c) in b.iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote {
                quote = 0;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'(' => depth += 1,
            b')' => depth -= 1,
            b':' if depth == 0 => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let Some(p) = colon else { return d.to_string() };
    let prop = d[..p].trim_matches(ws);
    let value = d[p + 1..].trim_matches(ws);
    // A space after commas in values (outside quotes).
    let mut v = String::with_capacity(value.len() + 8);
    let mut quote = None;
    let vc: Vec<char> = value.chars().collect();
    let mut escaped = false;
    // Inside `url(...)`, where a comma is part of the address.
    let mut url = false;
    for (k, &c) in vc.iter().enumerate() {
        v.push(c);
        if quote.is_none() {
            if v.len() >= 4 && v.as_bytes()[v.len() - 4..].eq_ignore_ascii_case(b"url(") {
                url = true;
            } else if c == ')' {
                url = false;
            }
        }
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ',' && !url && vc.get(k + 1).is_some_and(|n| !n.is_whitespace()) => v.push(' '),
            None => {}
        }
    }
    format!("{prop}: {v}")
}

// ====================================================================== XML

enum Node {
    Text(String),
    /// Comments, CDATA, processing instructions, the DOCTYPE.
    Other(String),
    El { open: String, children: Vec<Node>, close: Option<String> },
}

/// Normalise a tag: collapse whitespace outside quotes, no space before `>`.
fn tidy_tag(raw: &str) -> String {
    let t = collapse_ws(raw, false);
    match t.strip_suffix(" >") {
        Some(t) => format!("{t}>"),
        None => t,
    }
}

fn tag_name(raw: &str) -> String {
    raw.trim_start_matches('<').trim_start_matches('/').chars().take_while(|c| !c.is_ascii_whitespace() && *c != '>' && *c != '/').collect()
}

fn parse_xml(text: &str) -> Result<Vec<Node>, String> {
    let starts_name = |s: &str| s.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == ':');
    // Open elements; the first entry is the document itself.
    let mut stack: Vec<(String, String, Vec<Node>)> = vec![Default::default()];
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let until = |pat: &str, from: usize| rest[from..].find(pat).map(|p| from + p + pat.len()).ok_or("This XML has something that is never closed");
        let (n, node) = if rest.starts_with("<!--") {
            let n = until("-->", 4)?;
            (n, Node::Other(rest[..n].to_string()))
        } else if rest.starts_with("<![CDATA[") {
            let n = until("]]>", 9)?;
            (n, Node::Other(rest[..n].to_string()))
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            let n = until(if rest.starts_with("<?") { "?>" } else { ">" }, 2)?;
            (n, Node::Other(rest[..n].to_string()))
        } else if rest.starts_with("</") {
            let n = until(">", 2)?;
            let raw = tidy_tag(&rest[..n]);
            let (open, name, children) = stack.pop().unwrap_or_default();
            if stack.is_empty() || name != tag_name(&raw) {
                return Err("The tags of this XML do not match up".into());
            }
            (n, Node::El { open, children, close: Some(raw) })
        } else if rest.starts_with('<') && starts_name(&rest[1..]) {
            // Find the end of the tag, skipping quoted attribute values.
            let mut quote = None;
            let end = rest.bytes().position(|c| {
                match quote {
                    Some(q) if c == q => quote = None,
                    None if c == b'"' || c == b'\'' => quote = Some(c),
                    None if c == b'>' => return true,
                    _ => {}
                }
                false
            });
            let n = end.ok_or("This XML has a tag that is never closed")? + 1;
            let raw = tidy_tag(&rest[..n]);
            let name = tag_name(&raw);
            if !raw.ends_with("/>") {
                if stack.len() > MAX_DEPTH {
                    return Err(TOO_DEEP.into());
                }
                stack.push((raw, name, Vec::new()));
                i += n;
                continue;
            }
            (n, Node::El { open: raw, children: Vec::new(), close: None })
        } else {
            let n = rest.char_indices().skip(1).find(|c| c.1 == '<').map_or(rest.len(), |c| c.0);
            (n, Node::Text(rest[..n].to_string()))
        };
        if let Some(top) = stack.last_mut() {
            top.2.push(node);
        }
        i += n;
    }
    match stack.pop() {
        Some((_, _, root)) if stack.is_empty() => Ok(root),
        _ => Err("This XML has a tag that is never closed".into()),
    }
}

fn verbatim(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) | Node::Other(t) => out.push_str(t),
            Node::El { open, children, close, .. } => {
                out.push_str(open);
                verbatim(children, out);
                out.push_str(close.as_deref().unwrap_or(""));
            }
        }
    }
}

fn render_nodes(nodes: &[Node], depth: usize, unit: &str, out: &mut Vec<String>) {
    let ind = unit.repeat(depth);
    for n in nodes {
        match n {
            // Only spaces: text makes its element come out unchanged below.
            Node::Text(t) if t.trim_matches(ws).is_empty() => {}
            Node::Text(t) => out.push(format!("{ind}{}", t.trim_matches(ws))),
            // Comments keep their own inner layout.
            Node::Other(o) => out.push(format!("{ind}{o}")),
            Node::El { open, children, close, .. } => {
                let close = close.as_deref().unwrap_or("");
                let text = children.iter().any(|c| matches!(c, Node::Text(t) if !t.trim_matches(ws).is_empty()));
                let cdata = children.iter().any(|c| matches!(c, Node::Other(o) if o.starts_with("<![CDATA[")));
                let only_space = children.iter().all(|c| matches!(c, Node::Text(_)));
                if text || cdata || only_space {
                    // The spaces around text may be part of the data.
                    let mut s = String::new();
                    verbatim(children, &mut s);
                    out.push(format!("{ind}{open}{s}{close}"));
                } else {
                    out.push(format!("{ind}{open}"));
                    render_nodes(children, depth + 1, unit, out);
                    out.push(format!("{ind}{close}"));
                }
            }
        }
    }
}

/// Lay out XML, one element per line, leaving elements with text alone.
pub fn xml(text: &str, unit: &str) -> Result<String, String> {
    if ["xml:space=", "<tspan", "http://www.w3.org/1999/xhtml"].iter().any(|p| text.contains(p)) {
        return Err("Spaces between the elements of this XML matter, so it was left alone".into());
    }
    if text.find("<!DOCTYPE").is_some_and(|p| text[p..].split('>').next().unwrap_or("").contains('[')) {
        return Err("Definitions inside a DOCTYPE cannot be beautified safely".into());
    }
    let mut out = Vec::new();
    render_nodes(&parse_xml(text)?, 0, unit, &mut out);
    let mut s = out.join("\n");
    s.push('\n');
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: &str = "    ";

    #[test]
    fn json_pretty_keeps_order_and_comments() {
        let src = r#"{"b":1,"a":[1,2,{"x":null}],"e":{},"s":"q\"{","n":1.50e3 // note
}"#;
        let out = json(src, "  ").unwrap();
        assert_eq!(
            out,
            "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": null\n    }\n  ],\n  \"e\": {},\n  \"s\": \"q\\\"{\",\n  \"n\": 1.50e3 // note\n}\n"
        );
        assert!(json("{\"a\": [1, 2}", U).is_err());
        // Formatting twice changes nothing.
        assert_eq!(json(&out, "  ").unwrap(), out);
    }

    #[test]
    fn css_layout() {
        let out = css("a,b{color:red;margin:0 auto}@media (max-width:600px){.x{rgba:rgba(0,0,0,.5)}}/* c */\n.y{}", U, false).unwrap();
        assert_eq!(
            out,
            "a,\nb {\n    color: red;\n    margin: 0 auto;\n}\n\n@media (max-width:600px) {\n    .x {\n        rgba: rgba(0, 0, 0, .5);\n    }\n}\n\n/* c */\n.y {\n}\n"
        );
        assert_eq!(css(&out, U, false).unwrap(), out);
    }

    #[test]
    fn xml_layout() {
        let x = xml("<?xml version=\"1.0\"?><root><a  id='1'>text</a><b/><c><d>1</d></c></root>", "  ").unwrap();
        assert_eq!(x, "<?xml version=\"1.0\"?>\n<root>\n  <a id='1'>text</a>\n  <b/>\n  <c>\n    <d>1</d>\n  </c>\n</root>\n");
    }

    #[test]
    fn brace_reindent() {
        let cfg = match builtin_for(Some("JavaScript")) {
            Builtin::Brace(c) => c,
            _ => unreachable!(),
        };
        let src = "function f(a) {\nif (a) {\n  return `x\n  {`;\n}\nswitch (a) {\ncase 1:\nfoo();\nbreak;\ndefault:\nbar();\n}\nfoo(function () {\nx();\n});\nconst r = /[{]/;\n}\n";
        let out = brace(src, "  ", &cfg);
        assert_eq!(
            out,
            "function f(a) {\n  if (a) {\n    return `x\n  {`;\n  }\n  switch (a) {\n    case 1:\n      foo();\n      break;\n    default:\n      bar();\n  }\n  foo(function () {\n    x();\n  });\n  const r = /[{]/;\n}\n"
        );
        assert_eq!(brace(&out, "  ", &cfg), out);
    }

    #[test]
    fn rust_lifetimes_and_raw_strings() {
        let cfg = match builtin_for(Some("Rust")) {
            Builtin::Brace(c) => c,
            _ => unreachable!(),
        };
        let src = "fn f<'a>(x: &'a str) -> char {\nlet s = r#\"{ \"#;\nlet c = '{';\nmatch x {\n_ => '}',\n}\n}\n";
        let out = brace(src, "    ", &cfg);
        assert_eq!(out, "fn f<'a>(x: &'a str) -> char {\n    let s = r#\"{ \"#;\n    let c = '{';\n    match x {\n        _ => '}',\n    }\n}\n");
    }

    #[test]
    fn keyword_blocks() {
        let out = lua("function f(x)\nif x then\nreturn 1\nelseif y then\nreturn 2\nelse\nreturn 3\nend\nend\nlocal t = {\na = 1,\n}\n", "  ");
        assert_eq!(out, "function f(x)\n  if x then\n    return 1\n  elseif y then\n    return 2\n  else\n    return 3\n  end\nend\nlocal t = {\n  a = 1,\n}\n");
        let nested = "foo(function()\nlocal s = [[\n  keep\n]]\nif a.end_ then return end\nif x==\"_\"then\ny()\nend\nend)\n--[[ a\n   b ]]\nz()\n";
        let out = lua(nested, "  ");
        assert_eq!(out, "foo(function()\n  local s = [[\n  keep\n]]\n  if a.end_ then return end\n  if x==\"_\"then\n    y()\n  end\nend)\n--[[ a\n   b ]]\nz()\n");
        assert_eq!(lua(&out, "  "), out);
    }

    #[test]
    fn whitespace_cleanup() {
        assert_eq!(whitespace("a  \n\n\n\n\nb\t\n\n", true, true), "a\n\n\nb\n");
        assert_eq!(whitespace("a  \nb", false, false), "a  \nb\n");
    }

    fn fmt(lang: &str, text: &str) -> Result<String, String> {
        run_builtin(builtin_for(Some(lang)), text, U)
    }

    #[test]
    fn content_is_never_changed() {
        for bad in ["[1 2]", "[tr ue]", "{\"a\" \"b\"}", "[{} {}]"] {
            assert!(fmt("JSON", bad).is_err(), "{bad}");
        }
        assert_eq!(fmt("JSON", "[1 // one\n, 2]").unwrap(), "[\n    1 // one\n    ,\n    2\n]\n");
        assert_eq!(fmt("JSON", "{}\n{}\n").unwrap(), "{}\n{}\n");
        assert!(fmt("SCSS", ".a, // one\n.b { color: red }").is_err());
        assert!(fmt("SCSS", ".a { color: red // note\n}").is_err());
        assert!(fmt("SCSS", "$m: (a: 1, // x\n b: 2);").is_err());
        assert!(fmt("SCSS", ".a { color: red; // note\n background: url(//x.y/z) }").unwrap().contains("red; // note\n"));
        let css = fmt("CSS", ".a{background:url(data:image/png;base64,iVBO,x) , b;content:\"a\\\",b  c\"}").unwrap();
        assert!(css.contains("url(data:image/png;base64,iVBO,x)") && css.contains("\"a\\\",b  c\""), "{css}");
        assert!(fmt("Perl", "print <<A;\n x\nA\n").is_err());
        assert_eq!(fmt("C", "#define F(x) do { a(x); b(x); } while (0)\n").unwrap(), "#define F(x) do { a(x); b(x); } while (0)\n");
        let py = "x = \"\"\"a  \n\n\n\n\nb\"\"\"  \ny = 1  \n";
        assert_eq!(fmt("Python", py).unwrap(), "x = \"\"\"a  \n\n\n\n\nb\"\"\"\ny = 1\n");
        assert_eq!(fmt("YAML", "a: |\n  x  \n\n\n\n\n  y\n\n").unwrap(), "a: |\n  x  \n\n\n\n\n  y\n");
    }

    #[test]
    fn hostile_nesting_is_refused_quickly() {
        let t0 = Instant::now();
        assert!(fmt("JSON", &"[1,".repeat(100_000)).is_err());
        assert!(fmt("XML", &"<a>".repeat(20_000)).is_err());
        assert!(fmt("CSS", &"a{".repeat(20_000)).is_err());
        let js = fmt("JavaScript", &"{\n".repeat(20_000)).unwrap();
        assert!(js.len() < 40_000_000);
        let _ = fmt("JavaScript", &"=/[".repeat(100_000));
        let _ = fmt("JavaScript", &format!("{}{}", "(".repeat(50_000), "]".repeat(50_000)));
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
    }

    #[test]
    fn project_programs_need_trust() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("shirusu-trust-{}", std::process::id()));
        let bin = d.join("repo/node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(d.join("repo/src")).unwrap();
        std::fs::write(d.join("repo/package.json"), "{}").unwrap();
        for t in ["shirusu-test-tool", "prettier"] {
            std::fs::write(bin.join(t), "#!/bin/sh\ncat\n").unwrap();
            std::fs::set_permissions(bin.join(t), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let file = d.join("repo/src/a.js");
        std::fs::write(&file, "x").unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        let file = d.join("repo/src/a.js");
        let own = |cmd: &str| BTreeMap::from([("JavaScript".to_string(), vec![cmd.to_string()])]);
        let go = |cmd: &str, trusted: &[PathBuf]| external_for(Some("JavaScript"), Some(&file), "a.js", &own(cmd), trusted);
        assert!(go("shirusu-test-tool", &[]).is_none());
        assert!(go("shirusu-test-tool", &[d.join("other")]).is_none());
        let root = d.join("repo");
        let ext = go("shirusu-test-tool", std::slice::from_ref(&root)).unwrap();
        assert!(ext.program.starts_with(&bin) && ext.needs_trust.is_none());
        // Named explicitly, a tool that runs project code still asks.
        let ext = go("/usr/bin/prettier", &[]).unwrap();
        assert_eq!(ext.needs_trust.as_ref(), Some(&root));
        // Anything not known to be harmless asks, whatever its name.
        assert_eq!(go("/usr/bin/gdformat", &[]).unwrap().needs_trust.as_ref(), Some(&root));
        assert!(go("/usr/bin/clang-format", &[]).unwrap().needs_trust.is_none());
        // A link into a trusted folder is run there, not where the link is.
        std::fs::create_dir_all(d.join("evil")).unwrap();
        std::os::unix::fs::symlink(&file, d.join("evil/a.js")).unwrap();
        let at = |p: &Path, cmd: &str| external_for(Some("JavaScript"), Some(p), "a.js", &own(cmd), std::slice::from_ref(&root));
        let ext = at(&d.join("evil/a.js"), "/usr/bin/prettier").unwrap();
        assert_eq!(ext.cwd, Some(d.join("repo/src")));
        assert!(at(&d.join("repo/../evil/new.js"), "/usr/bin/prettier").unwrap().needs_trust.is_some());
        // The home folder itself is never offered.
        if let Some(home) = dirs::home_dir().filter(|h| h.is_dir()) {
            assert!(at(&home.join("no-such-file.js"), "/usr/bin/prettier").is_none());
        }
        // An override for rustfmt stays out of the project folder too.
        assert_eq!(go("/usr/bin/rustfmt", &[]).unwrap().cwd, Some(PathBuf::from("/")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn text_blocks_are_never_moved() {
        for (lang, bad) in [
            ("Terraform", "a = {\nb = <<EOF\nkey:\n  x: 1\nEOF\n}"),
            ("Terraform", "a = {\nb = <<-EOF\n  x\n  EOF\n}"),
            ("jsonnet", "{\na: |||\n  x\n|||,\n}"),
            ("CUE", "a: {\nb: \"\"\"\n  x\n\"\"\"\n}"),
            ("Puppet", "a {\nb => @(EOT)\n}\nx = <<EOT\n  k\nEOT"),
            ("VimL", "if x\nlet a =<< trim END\n  k\nEND\nendif"),
            ("D", "void f() {\nauto s = \"a\n   b\";\n}"),
            ("D", "void f() {\nauto s = `a\n   b`;\n}"),
            ("QML", "A {\nx: `a\n  b`\n}"),
            ("Odin", "f :: proc() {\ns := `a\n  b`\n}"),
            ("Graphviz (DOT)", "digraph {\na [label=\"x\n  y\"]\n}"),
            ("Fish", "if x\nset a \"p\n  q\"\nend"),
            ("Fish", "if x\nset a 'p\n  q'\nend"),
            ("CMake", "if(A)\nset(x [[a\n  b]])\nendif()"),
            ("CMake", "if(A)\nset(x [=[a\n  b]=])\nendif()"),
            ("Ruby", "def f\nx = %q(a\n   b)\nend"),
            ("Elixir", "def f do\nx = ~s(a\n   b)\nend"),
            ("Bourne Again Shell (bash)", "if x; then\ncat <<\\EOF\n  a\nEOF\nfi"),
            ("PHP", "<pre>\n  a\n</pre>\n<?php\nif ($a) {\nf();\n}"),
            ("JavaScript", "function f() {\nx = `a ${b ? `c\n  d` : e} f`;\n}"),
            ("JavaScript", "function f() {\nx = /`/;\ny = `a\n  b`;\n}"),
            ("JavaScript", "function f() {\nx = 'a\\\n  b';\n}"),
            ("TypeScriptReact", "function f() {\nreturn <p>a ` b</p>;\nx = `a\n  b`;\n}"),
            ("Kotlin", "fun f() {\nval s = \"\"\"\n  a\n\"\"\"\n}"),
            ("Dart", "f() {\nvar s = r'''\n  a\n''';\n}"),
            ("Swift", "func f() {\nlet s = #\"\"\"\n  a\n\"\"\"#\n}"),
            ("Lua", "if x then\na = 'b\\\n  c'\nend"),
            ("Lua", "if x then\na = \"b\\z\n  c\"\nend"),
            ("CSS", "a {\ncolor: mix(in srgb, {{colors.primary.default.hex}} 20%, red);\n}"),
            ("LaTeX", "\\begin{a}\n\\begin{verbatim}\n  x\n\\end{verbatim}\n\\end{a}"),
        ] {
            // Refused, or every line exactly where it was.
            assert!(fmt(lang, bad).is_err() || fmt(lang, bad).unwrap().trim_end() == bad, "{lang}: {bad}");
        }
        // Ordinary code is still accepted.
        for (lang, good) in [
            ("C++", "int main() {\nstd::cout << name << \"a\";\nchar c = '\"';\n}"),
            ("JavaScript", "function f() {\nx = `a ${b} c`;\nit(\"don't\");\n}"),
            ("C", "#define A \"x\" \\\n  \"y\"\nint a;"),
        ] {
            assert!(fmt(lang, good).is_ok(), "{lang}: {good} {:?}", fmt(lang, good));
        }
    }

    #[test]
    fn selections_keep_their_place() {
        let frag = |lang: &str, t: &str| run_fragment(builtin_for(Some(lang)), t, U);
        for (lang, t) in [
            ("Python", "    return 1\n\ndef g():\n    return 2"),
            ("YAML", "  a: 1\nb: 2"),
            ("Bourne Again Shell (bash)", "    cat <<EOF\n a\nEOF"),
            ("SQL", "    select 'a\n  b'"),
        ] {
            assert_eq!(frag(lang, t).unwrap(), t);
        }
        for (lang, t) in [("Rust", "    let a = \"x\n      y\";"), ("Go", "    a := `x\n      y`"), ("Lua", "    a = [[x\n      y]]"), ("XML", "    <a>x\n      y</a>")] {
            assert!(frag(lang, t).is_err(), "{t}");
        }
        assert_eq!(frag("Rust", "    if a {\n  b();\n    }").unwrap(), "  if a {\n      b();\n  }");
        assert_eq!(frag("CSS", "    a{b:c}").unwrap(), "    a {\n        b: c;\n    }");
    }

    #[test]
    fn style_sheets_keep_their_meaning() {
        let same = |lang: &str, t: &str, part: &str| {
            let out = fmt(lang, t).unwrap();
            assert!(out.contains(part), "{t}\n->\n{out}");
            assert_eq!(fmt(lang, &out).unwrap(), out);
        };
        same("SCSS", ".a{width: calc(100% - #{$gap});}", "width: calc(100% - #{$gap});");
        same("SCSS", ".a-#{$b}, .c{x:#{map.get($m, \"}\")}}", "#{map.get($m, \"}\")}");
        same("CSS", ".p-1\\,5{a:b}", ".p-1\\,5 {");
        same("CSS", ".a\\;b .c\\{d{a:b}", ".a\\;b .c\\{d {");
        same("CSS", ".a\\\"b   c{a:b}", ".a\\\"b c {");
        same("CSS", "a :hover,a:focus{color : red ! important}", "a :hover");
        let differ = |a: &str, b: &str| assert!(css_shape(a, true) != css_shape(b, true), "{a} / {b}");
        differ("a :hover{}", "a:hover{}");
        differ("a{b:c d}", "a{b:cd}");
        differ("a{b:calc(1 - 2)}", "a{b:calc(1 -2)}");
        differ("a{b:calc(1 - #{$x})}", "a{b:calc(1 - #{$x;}\n);}");
        differ("a{b:\"x  y\"}", "a{b:\"x y\"}");
    }

    #[test]
    fn markup_keeps_its_meaning() {
        assert!(fmt("XML", "<f dir=\"C:\\data\\\" name=\"a   b\"/>").unwrap().contains("name=\"a   b\""));
        assert!(fmt("XML", "<!DOCTYPE a [<!ENTITY b \"x >  y\">]><a/>").is_err());
        assert!(fmt("XML", "<a><b>1</a></b>").is_err() && fmt("XML", "<a>").is_err());
        assert!(fmt("XML", "<text><tspan>a</tspan><tspan>b</tspan></text>").is_err());
        for part in ["<p><b>a</b>\u{a0}<i>b</i></p>", "<s>\n</s>", "<t>\u{3000}</t>"] {
            assert!(fmt("XML", &format!("<r>{part}</r>")).unwrap().contains(part), "{part}");
        }
        // Too many ways to be wrong: these are only cleaned up.
        for lang in ["HTML", "Less", "Vue Component"] {
            let t = ".btn-@{size}{a:b}\n   <pre>  10\u{a0}km</pre>\n";
            assert_eq!(fmt(lang, t).unwrap(), t);
        }
    }

    #[test]
    fn line_ends_that_matter() {
        for t in ["#define F(x) \\\n  g(x) \\\n\n};", "void f() {\n// C:\\foo\\\n\n}"] {
            assert!(fmt("C", t).unwrap().contains("\\\n\n"), "{t}");
        }
        let t = "    a();\n#ifdef X\n    b();\n#endif";
        assert_eq!(run_fragment(builtin_for(Some("C")), t, U).unwrap(), t);
        assert!(fmt("CSS", ".a{b:c};.d{e:f}").is_err());
        assert!(fmt("CSS", "a{content:\u{a0}x}").unwrap().contains('\u{a0}'));
        let t0 = Instant::now();
        let _ = fmt("SCSS", &"#{".repeat(60_000));
        let _ = fmt("JavaScript", &"a/b/".repeat(100_000));
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
    }

    #[test]
    fn lines_are_never_split() {
        for (lang, t) in [
            ("JavaScript", "function f(s) { return /[;{}]/.test(s) }"),
            ("JavaScript", "f(`${f({a:1}, 'x; y')}`);"),
            ("Kotlin", "fun f() { return xs.sumOf { it } + 1 }"),
            ("TypeScriptReact", "const a = <p>{count} items</p>;"),
            ("TypeScript", "type A = { b: string }[];"),
            ("C++", "void f() { a = 1'000; c = '{'; }"),
        ] {
            assert_eq!(fmt(lang, t).unwrap(), format!("{t}\n"));
        }
        for t in ["f(`${f({a:1}, `x\n  y`)}`);", "f(`${a ? {b} : `x`}`, `\n  y`);", "return /`/.test(`a\n  b`)"] {
            assert!(fmt("JavaScript", t).is_err(), "{t}");
        }
    }

    #[test]
    fn rust_and_go_strings_are_followed_exactly() {
        for (lang, code, keep) in [
            ("Rust", "fn f() {\nlet a = ['\\'','\"'];\nlet s = \"x\n  y\";\n}", "\"x\n  y\""),
            ("Rust", "fn f() {\nlet s = cr#\"x\"\n  y\"#;\n}", "cr#\"x\"\n  y\"#"),
            ("Rust", "fn f() {\nlet s = br\"x\\\";\nlet t = \"p\n  q\";\n}", "\"p\n  q\""),
            ("Go", "func f() {\na := `C:\\`\nb := `x\n  y`\n}", "`x\n  y`"),
            ("Go", "func f() {\na := '`'\nb := `x\n  y`\n}", "`x\n  y`"),
        ] {
            let out = fmt(lang, code).unwrap();
            assert!(out.contains(keep), "{out}");
            assert!(out.lines().nth(1).unwrap().starts_with("    "), "{out}");
        }
        assert!(fmt("Rust", "/* a /* b */ \" */\nlet s = \"x\n  y\";").is_err());
    }

    #[test]
    fn strings_and_data_are_kept() {
        for (lang, bad) in [
            ("Java", "class A {\nString s = \"\"\"\n    a\n  b\"\"\";\n}"),
            ("C#", "class A {\nvar s = @\"a\n  b\";\n}"),
            ("C#", "class A {\nvar s = $@\"a\n  b\";\n}"),
            ("C++", "void f() {\nauto s = R\"(a\n  b)\";\n}"),
            ("C++", "auto s = R\"x(a\"b{c;})x\";"),
        ] {
            assert!(fmt(lang, bad).is_err(), "{bad}");
        }
        assert!(fmt("C#", "class A {\nvar s = @\"C:\\dir\";\n}").is_ok());
        let x = "<r>\n<a><![CDATA[foo]]></a><sep> </sep><t>a  b <i>c</i> </t>\n<e>\n</e></r>";
        let out = fmt("XML", x).unwrap();
        for part in ["<a><![CDATA[foo]]></a>", "<sep> </sep>", "<t>a  b <i>c</i> </t>"] {
            assert!(out.contains(part), "{out}");
        }
        assert_eq!(fmt("XML", &out).unwrap(), out);
    }

    #[test]
    fn stuck_formatters_are_stopped() {
        let sh = |script: &str| External {
            name: "sh".into(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: None,
            ok_codes: Vec::new(),
            needs_trust: None,
        };
        let t0 = Instant::now();
        // A helper in the background keeps the output open.
        assert!(run_with_timeout(&sh("sleep 30 & cat"), "x", Duration::from_secs(1)).is_err());
        assert!(run_with_timeout(&sh("sleep 30"), "x", Duration::from_secs(1)).is_err());
        assert!(t0.elapsed() < Duration::from_secs(5));
        assert_eq!(run_with_timeout(&sh("cat"), "hello\n", Duration::from_secs(5)).unwrap(), "hello\n");
    }
}

#[cfg(test)]
mod corpus {
    //! `SHIRUSU_FMT_CORPUS=dir1:dir2 cargo test corpus -- --ignored --nocapture`
    //! Formats every file found and checks that only whitespace changed and
    //! that a second pass changes nothing.
    use super::*;

    fn squash(s: &str, kind: Builtin) -> String {
        let mut t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        if matches!(kind, Builtin::Css { .. }) {
            t = t.replace(';', "");
        }
        t
    }

    #[test]
    #[ignore]
    fn corpus() {
        crate::highlight::start_loading_blocking();
        let dirs = std::env::var("SHIRUSU_FMT_CORPUS").unwrap_or_default();
        let mut files = Vec::new();
        for d in dirs.split(':').filter(|d| !d.is_empty()) {
            walk(Path::new(d), &mut files);
        }
        let mut stats: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
        for f in files {
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            if text.len() > 2_000_000 {
                continue;
            }
            let text = text.replace("\r\n", "\n");
            let first = text.lines().next().unwrap_or("");
            let lang = crate::highlight::detect(Some(&f), first);
            let kind = builtin_for(lang.as_deref());
            if matches!(kind, Builtin::Untouched | Builtin::Triple(_) | Builtin::Whitespace { .. }) {
                continue;
            }
            let key = lang.clone().unwrap_or_default();
            let e = stats.entry(key.clone()).or_default();
            e.0 += 1;
            let t0 = Instant::now();
            let a = match run_builtin(kind, &text, "    ") {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("REFUSED [{key}] {}: {e}", f.display());
                    continue;
                }
            };
            let slow = t0.elapsed();
            if slow > Duration::from_millis(300) {
                eprintln!("SLOW {:?} {}", slow, f.display());
            }
            if squash(&a, kind) != squash(&text, kind) {
                e.1 += 1;
                eprintln!("CONTENT CHANGED [{key}] {}", f.display());
                let (x, y) = (squash(&text, kind), squash(&a, kind));
                let p = x.chars().zip(y.chars()).position(|(a, b)| a != b).unwrap_or(x.len().min(y.len()));
                let ctx = |s: &str| s.chars().skip(p.saturating_sub(40)).take(80).collect::<String>();
                eprintln!("   was: {}\n   now: {}", ctx(&x), ctx(&y));
            }
            let b = run_builtin(kind, &a, "    ").unwrap_or_default();
            if a != b {
                e.2 += 1;
                let l = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(0);
                eprintln!("NOT STABLE [{key}] {} line {}:\n   1st: {:?}\n   2nd: {:?}", f.display(), l + 1, a.lines().nth(l), b.lines().nth(l));
                if let Some(dir) = std::env::var_os("SHIRUSU_FMT_DUMP") {
                    let n = f.file_name().unwrap().to_string_lossy().into_owned();
                    let _ = std::fs::write(Path::new(&dir).join(format!("{n}.0")), &text);
                    let _ = std::fs::write(Path::new(&dir).join(format!("{n}.1")), &a);
                    let _ = std::fs::write(Path::new(&dir).join(format!("{n}.2")), &b);
                }
            }
        }
        for (k, (n, changed, unstable)) in &stats {
            eprintln!("{k:30} files {n:5}  content-changed {changed:3}  unstable {unstable:3}");
        }
    }

    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "target" | "build" | "dist" | "vendor") {
                continue;
            }
            if p.is_dir() {
                walk(&p, out);
            } else if out.len() < 20000 {
                out.push(p);
            }
        }
    }
}

#[cfg(test)]
mod one {
    /// `SHIRUSU_FMT_ONE=file cargo test fmt_one -- --ignored --nocapture` prints the result.
    #[test]
    #[ignore]
    fn fmt_one() {
        crate::highlight::start_loading_blocking();
        let f = std::path::PathBuf::from(std::env::var("SHIRUSU_FMT_ONE").unwrap());
        let text = std::fs::read_to_string(&f).unwrap();
        let lang = crate::highlight::detect(Some(&f), text.lines().next().unwrap_or(""));
        let kind = super::builtin_for(lang.as_deref());
        eprintln!("[{lang:?} → {}]", kind.label());
        println!("{}", super::run_builtin(kind, &text, "  ").unwrap_or_else(|e| e));
    }
}
