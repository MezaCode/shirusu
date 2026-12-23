//! Markdown → a small HTML-like tree.
//!
//! Markdown files mix Markdown and HTML freely (`<details>` around a list,
//! a centred `<h1>` holding an image). The only way to treat both alike is
//! to do what browsers do: turn the Markdown into HTML, then parse that.
//! Afterwards the tree gets everything that is in neither standard:
//! callouts, wiki links, highlights, emoji names, bare links, tables of
//! contents and footnotes gathered at the end.

use crate::markdown::{NOTE_SCHEME, front_matter, limit_nesting};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Marks the source of an `![[embed]]`.
pub const EMBED_SCHEME: &str = "shirusu-embed:";
/// Elements nested deeper than this are flattened.
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Text(String),
    El(El),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct El {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
}

impl El {
    pub fn new(tag: &str) -> El {
        El { tag: tag.into(), ..Default::default() }
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        self.attrs.retain(|(k, _)| k != name);
        self.attrs.push((name.into(), value.into()));
    }
    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
    }
    /// A value from the `style` attribute.
    pub fn style(&self, name: &str) -> Option<&str> {
        self.attr("style")?.split(';').find_map(|d| {
            let (k, v) = d.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then_some(v.trim())
        })
    }
}

impl Node {
    pub fn el(&self) -> Option<&El> {
        if let Node::El(e) = self { Some(e) } else { None }
    }
    pub fn is_blank(&self) -> bool {
        matches!(self, Node::Text(t) if t.trim().is_empty())
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.push_text(&mut s);
        s
    }
    fn push_text(&self, out: &mut String) {
        match self {
            Node::Text(t) => out.push_str(t),
            Node::El(e) if e.tag == "br" => out.push('\n'),
            Node::El(e) if e.tag == "img" => out.push_str(e.attr("alt").unwrap_or("")),
            Node::El(e) => e.kids.iter().for_each(|k| k.push_text(out)),
        }
    }
}

pub fn text_of(nodes: &[Node]) -> String {
    nodes.iter().map(Node::text).collect()
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

macro_rules! regex {
    ($pat:expr) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        re(&RE, $pat)
    }};
}

// ---------------------------------------------------------------- the source

/// Apply `f` to the parts of a line outside `code spans`.
fn outside_code(line: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(p) = rest.find('`') {
        let ticks = rest[p..].bytes().take_while(|&b| b == b'`').count();
        let delim = &rest[p..p + ticks];
        let Some(q) = rest[p + ticks..].find(delim) else { break };
        out.push_str(&f(&rest[..p]));
        let end = p + ticks + q + ticks;
        out.push_str(&rest[p..end]);
        rest = &rest[end..];
    }
    out.push_str(&f(rest));
    out
}

pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_WIKILINKS
}

#[derive(Clone, Copy, PartialEq)]
enum Code {
    No,
    Fenced,
    Indented,
}

/// Which lines are code. The parser itself has to say: that depends on the
/// lists and quotes around it.
fn code_lines(lines: &[&str]) -> Vec<Code> {
    let mut code = vec![Code::No; lines.len()];
    if !lines.iter().any(|l| l.contains("```") || l.contains("~~~") || l.contains("    ") || l.contains('\t')) {
        return code;
    }
    let mut text = String::new();
    let mut starts = Vec::with_capacity(lines.len());
    for l in lines {
        starts.push(text.len());
        text.push_str(&limit_nesting(l));
        text.push('\n');
    }
    for (e, at) in Parser::new_ext(&text, options()).into_offset_iter() {
        if let Event::Start(Tag::CodeBlock(kind)) = e {
            let from = starts.partition_point(|&s| s <= at.start).saturating_sub(1);
            let to = starts.partition_point(|&s| s < at.end);
            let kind = if matches!(kind, pulldown_cmark::CodeBlockKind::Fenced(_)) { Code::Fenced } else { Code::Indented };
            code[from..to.max(from)].fill(kind);
        }
    }
    code
}

/// Syntax that has to be rewritten before the Markdown parser sees it. Also
/// returns where the text of each source line starts in the result.
fn prepare(body: &str) -> (String, Vec<usize>) {
    let mut starts = Vec::new();
    let mut out = String::with_capacity(body.len() + 256);
    let mut lines: Vec<&str> = body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut code = code_lines(&lines);
    // Where the current comment began, and how often it moved the code.
    let (mut began, mut moved) = (0, 0);
    let mut in_comment = false;
    let mut in_math = false;
    let mut boxes = 0;
    let mut notes: Vec<String> = Vec::new();
    // A comment that is never closed is not a comment: show it.
    let last_mark = body.split('\n').enumerate().filter(|(_, l)| l.contains("%%")).map(|(i, _)| i).last().unwrap_or(0);
    for number in 0..lines.len() {
        starts.push(out.len());
        let line = lines[number];
        if code[number] != Code::No && !in_comment && !in_math {
            out.push_str(&if code[number] == Code::Fenced { line.to_string() } else { limit_nesting(line) });
            out.push('\n');
            continue;
        }
        // %% multi-line comments %% are hidden.
        let mut line = line.to_string();
        if in_comment {
            match line.find("%%") {
                Some(p) => {
                    // A ``` in the comment starts no code after it.
                    let hidden = &lines[began..=number];
                    let opens = |l: &&str| l.contains("```") || l.contains("~~~") || l.contains('<');
                    if hidden.iter().any(opens) && moved < 50 {
                        lines[began..number].fill("");
                        lines[number] = &lines[number][p + 2..];
                        code = code_lines(&lines);
                        moved += 1;
                    }
                    line = line[p + 2..].to_string();
                    in_comment = false;
                }
                None => continue,
            }
        }
        // \[ display math \], the way chat programs write it.
        let t = line.trim();
        if in_math {
            if let Some(m) = t.strip_suffix("\\]") {
                if !m.trim().is_empty() {
                    out.push_str(m);
                    out.push('\n');
                }
                out.push_str("$$\n");
                in_math = false;
            } else {
                out.push_str(&line);
                out.push('\n');
            }
            continue;
        }
        if let Some(m) = t.strip_prefix("\\[") {
            if let Some(m) = m.strip_suffix("\\]") {
                out.push_str(&format!("$$\n{m}\n$$\n"));
                continue;
            }
            if m.is_empty() {
                out.push_str("$$\n");
                in_math = true;
                continue;
            }
        }
        // ::: note Title ... ::: boxes.
        if let Some(rest) = t.strip_prefix(":::") {
            let rest = rest.trim_start_matches(':').trim();
            if rest.is_empty() && boxes > 0 {
                boxes -= 1;
                out.push_str("\n</x-callout>\n\n");
                continue;
            }
            let kind: String = rest.trim_start_matches('{').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if !kind.is_empty() {
                let title = rest[rest.find(&kind).unwrap_or(0) + kind.len()..].trim().trim_matches(['[', ']', '}', '{']);
                boxes += 1;
                out.push_str(&format!("\n<x-callout type=\"{}\" title=\"{}\">\n\n", kind.to_lowercase(), escape(title)));
                continue;
            }
        }
        let line = limit_nesting(&line);
        let t = line.trim();
        if t.starts_with("%%") {
            let marks = t.matches("%%").count();
            if marks == 1 && last_mark > number {
                in_comment = true;
                began = number;
                continue;
            }
            if marks == 2 && t.len() >= 4 && t.ends_with("%%") {
                out.push('\n');
                continue;
            }
        }
        let line = outside_code(&line, |s| {
            let mut s = s.to_string();
            if s.contains("%%") {
                // `50%% of it and 60%%` is not a comment.
                s = regex!(r"(^|\s)%%.*?%%").replace_all(&s, "$1").into_owned();
            }
            if s.contains("^[") {
                s = regex!(r"\^\[([^\[\]]+(?:\[[^\[\]]*\](?:\([^()]*\))?[^\[\]]*)*)\]")
                    .replace_all(&s, |c: &regex::Captures| {
                        notes.push(c[1].to_string());
                        format!("[^shirusu-inline-{}]", notes.len())
                    })
                    .into_owned();
            }
            if s.contains("\\(") {
                s = regex!(r"\\\((.+?)\\\)")
                    .replace_all(&s, |c: &regex::Captures| {
                        let m = c[1].trim();
                        if m.contains(['\\', '^', '_', '=', '{', '+']) || m.chars().count() <= 2 {
                            format!("${m}$")
                        } else {
                            c[0].to_string()
                        }
                    })
                    .into_owned();
            }
            if s.contains(" =") && s.contains("](") {
                // ![](picture.png =200x100)
                s = regex!(r#"!\[([^\]]*)\]\(([^\s)]+)((?:\s+"[^"]*")?)\s+=(\d*)x(\d*)\)"#)
                    .replace_all(&s, "![$1|${4}x$5]($2$3)")
                    .into_owned();
            }
            s
        });
        out.push_str(&line);
        out.push('\n');
    }
    if in_math {
        out.push_str("$$\n");
    }
    for _ in 0..boxes {
        out.push_str("\n</x-callout>\n");
    }
    starts.push(out.len());
    for (i, n) in notes.iter().enumerate() {
        out.push_str(&format!("\n[^shirusu-inline-{}]: {n}\n", i + 1));
    }
    (out, starts)
}

/// Where the ` ` or `x` of a task (`- [ ] text`) is in its line.
pub fn task_mark(line: &str) -> Option<usize> {
    let c = regex!(r"^[\s>]*(?:(?::|\[\^[^\]]+\]:)\s+)?(?:(?:[-*+]|\d{1,9}[.)])\s+)+\[([ xX])\]").captures(line)?;
    Some(line[..c.get(1)?.start()].chars().count())
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The whole document as a tree.
pub fn parse(text: &str) -> Vec<Node> {
    parse_page(text, false)
}

/// The same; with `lines`, blocks know their line in the text: `x-src`.
pub fn parse_page(text: &str, lines: bool) -> Vec<Node> {
    let (props, body) = front_matter(text);
    let mut nodes = Vec::new();
    if !props.is_empty() {
        let mut t = El::new("table");
        t.set("class", "x-props");
        for (k, v) in props {
            let cell = |tag: &str, s: String| Node::El(El { kids: vec![Node::Text(s)], ..El::new(tag) });
            t.kids.push(Node::El(El { kids: vec![cell("th", k), cell("td", v)], ..El::new("tr") }));
        }
        nodes.push(Node::El(t));
    }
    let (src, starts) = prepare(body);
    // Lines before the body, so that task boxes know their line in the file.
    let skipped = text[..text.len() - body.len()].matches('\n').count();
    // HTML in the document must not be able to name a line itself: a click
    // there would change some other task.
    let secret = {
        use std::hash::{BuildHasher, Hasher};
        format!("{:016x}-", std::collections::hash_map::RandomState::new().build_hasher().finish())
    };
    // Whether each part that is open is a quote.
    let mut open: Vec<bool> = Vec::new();
    let marked = Parser::new_ext(&src, options()).into_offset_iter().flat_map(|(e, at)| {
        // Also rows and what is in a quote: they may be long.
        let outside = open.last().is_none_or(|q| *q) || matches!(e, Event::Start(Tag::Item | Tag::TableRow));
        match &e {
            Event::Start(t) => open.push(matches!(t, Tag::BlockQuote(_))),
            Event::End(_) => drop(open.pop()),
            _ => {}
        }
        let line = starts.partition_point(|&s| s <= at.start).saturating_sub(1);
        // A comment: it is not part of the page.
        let mark = (lines && outside && line + 1 < starts.len() && matches!(e, Event::Start(_) | Event::Rule))
            .then(|| (Event::Html(format!("<!--{secret}{}-->\n", skipped + line).into()), at.clone()));
        mark.into_iter().chain([(e, at)])
    });
    let events = marked.map(|(e, at)| match e {
        Event::TaskListMarker(on) => {
            let line = starts.partition_point(|&s| s <= at.start).saturating_sub(1);
            let on = if on { " checked" } else { "" };
            // Inline notes were moved behind the last line.
            let line = if line + 1 < starts.len() { format!(" x-line=\"{secret}{}\"", skipped + line) } else { String::new() };
            Event::InlineHtml(format!("<input type=\"checkbox\"{line}{on}>").into())
        }
        Event::Start(Tag::Strikethrough) if lowered(&src, &at) => Event::InlineHtml("<sub>".into()),
        Event::End(pulldown_cmark::TagEnd::Strikethrough) if lowered(&src, &at) => Event::InlineHtml("</sub>".into()),
        Event::InlineMath(m) => Event::InlineHtml(format!("<x-math>{}</x-math>", escape(m.trim_matches('`'))).into()),
        Event::DisplayMath(m) => Event::InlineHtml(format!("<x-dmath>{}</x-dmath>", escape(&m)).into()),
        Event::Start(Tag::Link { link_type: LinkType::WikiLink { .. }, dest_url, id, .. }) => Event::Start(Tag::Link {
            link_type: LinkType::Inline,
            dest_url: format!("{NOTE_SCHEME}{}", wiki(&dest_url)).into(),
            title: "".into(),
            id,
        }),
        Event::Start(Tag::Image { link_type: LinkType::WikiLink { .. }, dest_url, id, .. }) => Event::Start(Tag::Image {
            link_type: LinkType::Inline,
            dest_url: format!("{EMBED_SCHEME}{}", wiki(&dest_url)).into(),
            title: "".into(),
            id,
        }),
        e => e,
    });
    let mut html = String::with_capacity(src.len() * 3 / 2);
    pulldown_cmark::html::push_html(&mut html, events);
    let mut found = parse_marked(&html, &secret);
    own_lines(&mut found, &secret);
    nodes.extend(found);
    finish(nodes)
}

/// `**H**~2~`: one sign, right after a letter or other formatting. The parser takes it for struck text.
fn lowered(src: &str, at: &std::ops::Range<usize>) -> bool {
    let before = src[..at.start].chars().last();
    // `*`, `_` and `>` may also begin something: then there is no letter before them.
    let open = src[..at.start].trim_end_matches(['*', '_']);
    let after = match open.chars().last() {
        Some('>') => regex!(r"</[A-Za-z][^<>]*>$").is_match(open),
        Some(c) => c.is_alphanumeric() || "`)]^~".contains(c),
        None => false,
    };
    after && before.is_some() && regex!(r"^~[\p{L}\p{N}+-]{1,40}~$").is_match(&src[at.clone()])
}

/// In a table `[[note\|text]]` has a backslash that is for the table only.
fn wiki(target: &str) -> &str {
    target.strip_suffix('\\').unwrap_or(target)
}

/// Keeps only the task lines that `parse` wrote.
fn own_lines(nodes: &mut [Node], secret: &str) {
    for n in nodes {
        if let Node::El(e) = n {
            e.attrs.retain_mut(|(k, v)| {
                if k != "x-line" && k != "x-src" {
                    return true;
                }
                match v.strip_prefix(secret).map(str::to_string) {
                    Some(line) => {
                        *v = line;
                        true
                    }
                    None => false,
                }
            });
            own_lines(&mut e.kids, secret);
        }
    }
}

// ---------------------------------------------------------------- HTML

const VOID: &[&str] = &["br", "img", "hr", "input", "source", "col", "wbr", "meta", "link", "area", "base", "track", "embed"];
/// Elements whose text is not shown at all.
const HIDDEN: &[&str] = &["script", "style", "title", "template"];
const KNOWN: &[&str] = &[
    "a", "abbr", "address", "article", "aside", "audio", "b", "bdi", "bdo", "big", "blockquote", "body", "button", "caption",
    "center", "cite", "code", "colgroup", "data", "dd", "del", "details", "dfn", "div", "dl", "dt", "em", "fieldset",
    "figcaption", "figure", "font", "head", "noscript", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "html", "i", "iframe",
    "ins", "kbd", "label", "legend", "li", "main", "mark", "math", "menu", "nav", "object", "ol", "option", "output", "p",
    "picture", "pre", "q", "rp", "rt", "ruby", "s", "samp", "section", "select", "small", "span", "strike", "strong", "sub",
    "summary", "sup", "svg", "table", "tbody", "td", "textarea", "tfoot", "th", "thead", "time", "tr", "tt", "u", "ul", "var",
    "video", "x-math", "x-dmath", "x-callout",
];
const BLOCK: &[&str] = &[
    "address", "article", "aside", "blockquote", "body", "center", "dd", "details", "div", "dl", "dt", "fieldset", "figcaption",
    "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "html", "legend", "li", "main", "menu",
    "nav", "ol", "p", "pre", "section", "summary", "table", "tbody", "td", "tfoot", "th", "thead", "tr", "ul", "caption",
    "x-dmath", "x-callout", "x-embed", "x-toc",
];

pub fn is_block(n: &Node) -> bool {
    match n {
        Node::Text(_) => false,
        Node::El(e) => BLOCK.contains(&e.tag.as_str()) || e.kids.iter().any(is_block),
    }
}

pub fn parse_html(s: &str) -> Vec<Node> {
    parse_marked(s, "")
}

/// A comment that starts with `secret` names the line of the next element.
fn parse_marked(s: &str, secret: &str) -> Vec<Node> {
    let mut mark: Option<String> = None;
    let mut root = El::default();
    let mut stack: Vec<El> = Vec::new();
    let mut i = 0;
    fn add_text(top: &mut El, t: &str) {
        if t.is_empty() {
            return;
        }
        if let Some(Node::Text(last)) = top.kids.last_mut() {
            last.push_str(t);
        } else {
            top.kids.push(Node::Text(t.to_string()));
        }
    }
    fn close(stack: &mut Vec<El>, root: &mut El) {
        if let Some(e) = stack.pop() {
            stack.last_mut().unwrap_or(root).kids.push(Node::El(e));
        }
    }
    while i < s.len() {
        let rest = &s[i..];
        let Some(p) = rest.find('<') else {
            add_text(stack.last_mut().unwrap_or(&mut root), &unescape(rest));
            break;
        };
        if p > 0 {
            add_text(stack.last_mut().unwrap_or(&mut root), &unescape(&rest[..p]));
            i += p;
            continue;
        }
        if let Some(c) = rest.strip_prefix("<!--") {
            if let Some((line, _)) = c.split_once("-->").filter(|(l, _)| !secret.is_empty() && l.starts_with(secret)) {
                mark = Some(line.to_string());
                i += line.len() + 8; // With the line break.
                continue;
            }
            i += c.find("-->").map_or(rest.len(), |e| e + 7);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            i += rest.find('>').map_or(rest.len(), |e| e + 1);
            continue;
        }
        let closing = rest.starts_with("</");
        let name_at = if closing { 2 } else { 1 };
        let name: String =
            rest[name_at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase();
        let known = KNOWN.contains(&name.as_str()) || VOID.contains(&name.as_str()) || HIDDEN.contains(&name.as_str());
        let Some((attrs, len)) = known.then(|| read_tag(rest, name_at + name.len())).flatten() else {
            // `Vec<T>` or a stray `<`: show it.
            add_text(stack.last_mut().unwrap_or(&mut root), "<");
            i += 1;
            continue;
        };
        i += len;
        if closing {
            if let Some(k) = stack.iter().rposition(|e| e.tag == name) {
                while stack.len() > k {
                    close(&mut stack, &mut root);
                }
            }
            continue;
        }
        if HIDDEN.contains(&name.as_str()) {
            let end = find_ci(&s[i..], &format!("</{name}")).unwrap_or(s.len() - i);
            i += end;
            i += s[i..].find('>').map_or(s.len() - i, |e| e + 1);
            continue;
        }
        if name == "svg" {
            // Drawn as a picture.
            let end = find_ci(&s[i..], "</svg>").map_or(s.len(), |e| i + e + 6);
            let mut e = El::new("img");
            e.attrs = attrs.into_iter().filter(|(k, _)| k == "width" || k == "height").collect();
            e.set("src", format!("data:image/svg+xml,{}", &s[i - len..end]));
            stack.last_mut().unwrap_or(&mut root).kids.push(Node::El(e));
            i = end;
            continue;
        }
        // Elements that end where the next one like them starts.
        let ends: (&[&str], &[&str]) = match name.as_str() {
            "li" => (&["li", "p"], &["ul", "ol", "menu"]),
            "dt" | "dd" => (&["dt", "dd", "p"], &["dl"]),
            "td" | "th" => (&["td", "th", "p"], &["tr", "table"]),
            "tr" => (&["td", "th", "tr", "p", "caption"], &["table"]),
            "thead" | "tbody" | "tfoot" => (&["td", "th", "tr", "thead", "tbody", "tfoot", "caption"], &["table"]),
            n if BLOCK.contains(&n) && n != "x-dmath" => (&["p"], &["td", "th", "li", "div", "details", "blockquote", "table", "x-callout"]),
            _ => (&[], &[]),
        };
        if !ends.0.is_empty() {
            let bound = stack.iter().rposition(|e| ends.1.contains(&e.tag.as_str())).map_or(0, |b| b + 1);
            if let Some(k) = stack[bound..].iter().position(|e| ends.0.contains(&e.tag.as_str())) {
                while stack.len() > bound + k {
                    close(&mut stack, &mut root);
                }
            }
        }
        let mut e = El { tag: name.clone(), attrs, kids: Vec::new() };
        if let Some(line) = mark.take() {
            e.set("x-src", line);
        }
        if VOID.contains(&name.as_str()) || s[..i].ends_with("/>") && !BLOCK.contains(&name.as_str()) {
            stack.last_mut().unwrap_or(&mut root).kids.push(Node::El(e));
        } else if stack.len() < MAX_DEPTH {
            stack.push(e);
        }
    }
    while !stack.is_empty() {
        close(&mut stack, &mut root);
    }
    root.kids
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Attributes of the tag at the start of `s`, and the tag's length.
fn read_tag(s: &str, mut i: usize) -> Option<(Vec<(String, String)>, usize)> {
    let b = s.as_bytes();
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() || b[i] == b'<' {
            return None;
        }
        if b[i] == b'>' {
            return Some((attrs, i + 1));
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/' | b'<') {
            i += 1;
        }
        let key = s[start..i].to_ascii_lowercase();
        if i == start {
            // A stray `=`.
            i += 1;
            continue;
        }
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if b.get(i) == Some(&b'=') {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            match b.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    let end = s[i + 1..].find(q as char)? + i + 1;
                    value = unescape(&s[i + 1..end]);
                    i = end + 1;
                }
                _ => {
                    let start = i;
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                        i += 1;
                    }
                    value = unescape(&s[start..i]);
                }
            }
        }
        attrs.push((key, value));
        if attrs.len() > 60 {
            return None;
        }
    }
}

/// HTML entities. The Markdown parser has already handled those in Markdown
/// text, so this covers the ones it writes and the ones people use in HTML.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    const NAMED: &[(&str, &str)] = &[
        ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{a0}"), ("ensp", "\u{2002}"),
        ("emsp", "\u{2003}"), ("thinsp", "\u{2009}"), ("copy", "©"), ("reg", "®"), ("trade", "™"), ("hellip", "…"),
        ("mdash", "—"), ("ndash", "–"), ("lsquo", "‘"), ("rsquo", "’"), ("ldquo", "“"), ("rdquo", "”"), ("laquo", "«"),
        ("raquo", "»"), ("bull", "•"), ("middot", "·"), ("times", "×"), ("divide", "÷"), ("plusmn", "±"), ("deg", "°"),
        ("micro", "µ"), ("para", "¶"), ("sect", "§"), ("euro", "€"), ("pound", "£"), ("yen", "¥"), ("cent", "¢"),
        ("larr", "←"), ("uarr", "↑"), ("rarr", "→"), ("darr", "↓"), ("harr", "↔"), ("rArr", "⇒"), ("lArr", "⇐"),
        ("hArr", "⇔"), ("ne", "≠"), ("le", "≤"), ("ge", "≥"), ("asymp", "≈"), ("infin", "∞"), ("sum", "∑"), ("radic", "√"),
        ("check", "✓"), ("star", "☆"), ("starf", "★"), ("hearts", "♥"), ("frac12", "½"), ("frac14", "¼"), ("frac34", "¾"),
        ("sup2", "²"), ("sup3", "³"), ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("lambda", "λ"),
        ("mu", "μ"), ("pi", "π"), ("sigma", "σ"), ("omega", "ω"), ("Omega", "Ω"), ("Delta", "Δ"), ("eacute", "é"),
        ("egrave", "è"), ("agrave", "à"), ("ccedil", "ç"), ("uuml", "ü"), ("ouml", "ö"), ("auml", "ä"), ("szlig", "ß"),
        ("ntilde", "ñ"), ("zwj", "\u{200d}"), ("zwnj", "\u{200c}"), ("shy", ""),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            if let Some(n) = name.strip_prefix('#') {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.parse().ok()?,
                };
                return char::from_u32(code).filter(|c| !c.is_control()).map(String::from);
            }
            NAMED.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string())
        });
        match (decoded, end) {
            (Some(d), Some(e)) => {
                out.push_str(&d);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

// ---------------------------------------------------------------- finishing

/// GitHub's name for a heading, used by `[links](#like-this)`.
pub fn slug(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' | '-' => Some('-'),
            '_' => Some('_'),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

pub fn heading_level(tag: &str) -> Option<u8> {
    let b = tag.as_bytes();
    (b.len() == 2 && b[0] == b'h' && (b'1'..=b'6').contains(&b[1])).then(|| b[1] - b'0')
}

fn finish(nodes: Vec<Node>) -> Vec<Node> {
    let mut nodes = rewrite(nodes, false);
    // Footnotes go to the end, whereever they were written.
    let mut notes = Vec::new();
    take_footnotes(&mut nodes, &mut notes);
    if !notes.is_empty() {
        sort_footnotes(&mut nodes, &mut notes);
        let mut line = El::new("hr");
        // Not one of the text.
        line.set("class", "x-notes");
        nodes.push(Node::El(line));
        nodes.append(&mut notes);
    }
    // Names for headings, and a table of contents where one is asked for.
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut toc = Vec::new();
    name_headings(&mut nodes, &mut used, &mut toc);
    fill_toc(&mut nodes, &mut Some(toc));
    nodes
}

/// The names of the footnotes that are referred to, in the order of the text,
/// then those that these refer to. `notes`: where they are.
pub fn used_footnotes(nodes: &[Node], notes: &[Node]) -> Vec<String> {
    fn walk(nodes: &[Node], seen: &mut HashSet<String>, out: &mut Vec<String>) {
        for e in nodes.iter().filter_map(Node::el) {
            if e.has_class("footnote-reference")
                && let Some(h) = e.kids.first().and_then(Node::el).and_then(|a| a.attr("href"))
            {
                let h = percent_decode(h.trim_start_matches('#'));
                if seen.insert(h.clone()) {
                    out.push(h);
                }
            }
            walk(&e.kids, seen, out);
        }
    }
    let there: HashMap<&str, &Node> = notes.iter().filter(|n| is_footnote(n)).filter_map(|n| Some((n.el()?.attr("id")?, n))).collect();
    let (mut seen, mut out) = (HashSet::new(), Vec::new());
    walk(nodes, &mut seen, &mut out);
    let mut i = 0;
    while i < out.len() {
        if let Some(n) = there.get(out[i].as_str()) {
            walk(std::slice::from_ref(*n), &mut seen, &mut out);
        }
        i += 1;
    }
    out
}

pub fn is_footnote(n: &Node) -> bool {
    n.el().is_some_and(|e| e.has_class("footnote-definition"))
}

/// Number them in the order of the text, whereever they are written. Those
/// nobody refers to come last.
fn sort_footnotes(nodes: &mut [Node], notes: &mut [Node]) {
    let order = used_footnotes(nodes, notes);
    let mut numbers = HashMap::new();
    let all = order.into_iter().chain(notes.iter().filter_map(|n| n.el()?.attr("id").map(str::to_string)));
    for id in all {
        let next = numbers.len() + 1;
        numbers.entry(id).or_insert(next);
    }
    number_notes(nodes, &numbers);
    number_notes(notes, &numbers);
    notes.sort_by_key(|n| n.el().and_then(|e| numbers.get(e.attr("id")?)).copied());
}

fn number_notes(nodes: &mut [Node], numbers: &HashMap<String, usize>) {
    for n in nodes {
        let Node::El(e) = n else { continue };
        if e.has_class("footnote-reference") {
            if let Some(Node::El(a)) = e.kids.first_mut()
                && let Some(n) = a.attr("href").and_then(|h| numbers.get(&percent_decode(h.trim_start_matches('#'))))
            {
                a.kids = vec![Node::Text(n.to_string())];
            }
            continue;
        }
        if e.has_class("footnote-definition") {
            let n = e.attr("id").and_then(|i| numbers.get(i)).copied();
            if let (Some(n), Some(Node::El(l))) = (n, e.kids.first_mut()) {
                l.kids = vec![Node::Text(n.to_string())];
            }
        }
        number_notes(&mut e.kids, numbers);
    }
}

fn take_footnotes(nodes: &mut Vec<Node>, notes: &mut Vec<Node>) {
    for n in std::mem::take(nodes) {
        match n {
            Node::El(e) if e.has_class("footnote-definition") => notes.push(Node::El(e)),
            Node::El(mut e) => {
                take_footnotes(&mut e.kids, notes);
                nodes.push(Node::El(e));
            }
            n => nodes.push(n),
        }
    }
}

fn name_headings(nodes: &mut [Node], used: &mut HashMap<String, usize>, toc: &mut Vec<(u8, String, String)>) {
    for n in nodes {
        let Node::El(e) = n else { continue };
        if let Some(level) = heading_level(&e.tag) {
            fn words(nodes: &[Node]) -> String {
                nodes.iter().map(|n| match n {
                    Node::El(e) if e.has_class("footnote-reference") => String::new(),
                    Node::El(e) if matches!(e.tag.as_str(), "br" | "img") => format!("{} ", n.text()),
                    Node::El(e) => words(&e.kids),
                    n => n.text(),
                }).collect()
            }
            let text = words(&e.kids).split_whitespace().collect::<Vec<_>>().join(" ");
            // A name below it (`^abc`) is one more, not in place of its own.
            let named = e.attr("id").is_some_and(|i| i.starts_with('^')) && e.attr("name").is_none();
            if e.attr("id").is_none() || named {
                let base = slug(&text);
                let n = used.entry(base.clone()).or_insert(0);
                let id = if *n == 0 { base } else { format!("{base}-{n}") };
                *n += 1;
                e.set(if named { "name" } else { "id" }, id);
            }
            toc.push((level, text, e.attr("id").unwrap_or("").to_string()));
        } else {
            name_headings(&mut e.kids, used, toc);
        }
    }
}

/// The first one gets the contents, any others are shown as written.
fn fill_toc(nodes: &mut [Node], left: &mut Option<Vec<(u8, String, String)>>) {
    for n in nodes {
        let Node::El(e) = n else { continue };
        if e.tag == "x-toc" {
            let Some(toc) = left.take() else {
                *e = El { kids: vec![Node::Text("[TOC]".into())], ..El::new("p") };
                continue;
            };
            let top = toc.iter().map(|t| t.0).min().unwrap_or(1);
            e.kids = toc
                .iter()
                .map(|(level, text, id)| {
                    let mut a = El::new("a");
                    a.set("href", format!("#{id}"));
                    a.kids = vec![Node::Text(text.clone())];
                    let mut d = El::new("div");
                    d.set("x-indent", (level - top).to_string());
                    d.kids = vec![Node::El(a)];
                    Node::El(d)
                })
                .collect();
        } else {
            fill_toc(&mut e.kids, left);
        }
    }
}

/// `literal`: inside code or a formula, where nothing is special.
fn rewrite(nodes: Vec<Node>, literal: bool) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        match n {
            Node::Text(t) if literal => out.push(Node::Text(t)),
            Node::Text(mut t) => {
                // Lowered or raised after something bold, a link and the like.
                if after_letter(&out)
                    && let Some(m) = regex!(r"^~[\p{L}\p{N}+-]{1,40}~").find(&t)
                {
                    let mut e = El::new("sub");
                    e.kids = vec![Node::Text(m.as_str().trim_matches('~').to_string())];
                    let end = m.end();
                    out.push(Node::El(e));
                    t.drain(..end);
                }
                if after_letter(&out)
                    && let Some(end) = raised(&t)
                {
                    out.push(sup(&t[..end]));
                    t.drain(..end);
                }
                rewrite_text(&t, &mut out);
            }
            Node::El(mut e) => {
                let lit = literal || matches!(e.tag.as_str(), "code" | "pre" | "x-math" | "x-dmath" | "a" | "samp" | "kbd" | "textarea");
                e.kids = rewrite(std::mem::take(&mut e.kids), lit);
                if !lit {
                    e.kids = marks(std::mem::take(&mut e.kids));
                }
                let done = Node::El(match e.tag.as_str() {
                    "a" => wiki_label(e),
                    "img" => image(e),
                    "picture" => picture(e),
                    "blockquote" => callout(e),
                    "pre" => math_fence(e),
                    "table" => {
                        table(e, &mut out);
                        continue;
                    }
                    "p" => {
                        let e = paragraph(e);
                        // A name alone is that of the block before it.
                        if e.attr("id").is_some_and(|i| i.starts_with('^'))
                            && e.kids.iter().all(Node::is_blank)
                            && let Some(Node::El(b)) = out.iter_mut().rev().find(|n| !n.is_blank())
                            && b.attr("id").is_none()
                        {
                            b.set("id", e.attr("id").unwrap_or_default());
                            continue;
                        }
                        e
                    }
                    "li" => item(e),
                    "div" if e.has_class("footnote-definition") => footnote(e),
                    _ => e,
                });
                out.push(done);
            }
        }
    }
    out
}

/// Whether something formatted that ends with a letter or bracket comes before.
fn after_letter(out: &[Node]) -> bool {
    let last = out.last().filter(|n| n.el().is_some()).and_then(|n| text_of(std::slice::from_ref(n)).chars().last());
    last.is_some_and(|c| c.is_alphanumeric() || ")]".contains(c))
}

/// `^…^` at the start of the text: where it ends. `x^2+y^2` is a sum, nothing raised.
fn raised(t: &str) -> Option<usize> {
    let end = regex!(r"^\^[^\^\s]{1,40}\^").find(t)?.end();
    (!t[end..].starts_with(char::is_alphanumeric)).then_some(end)
}

fn sup(t: &str) -> Node {
    let mut e = El::new("sup");
    e.kids = vec![Node::Text(t.trim_matches('^').to_string())];
    Node::El(e)
}

/// Each letter of the page with what it is in, but for bold and italic.
pub fn frame(text: &str) -> Vec<(char, u64)> {
    use std::hash::{Hash, Hasher};
    fn walk(n: &Node, at: u64, out: &mut Vec<(char, u64)>) {
        match n {
            Node::Text(t) => out.extend(t.chars().filter(|c| !c.is_whitespace()).map(|c| (c, at))),
            Node::El(e) => {
                let mut h = std::hash::DefaultHasher::new();
                if !matches!(e.tag.as_str(), "strong" | "b" | "em" | "i") {
                    (at, &e.tag, &e.attrs).hash(&mut h);
                }
                let to = if matches!(e.tag.as_str(), "strong" | "b" | "em" | "i") { at } else { h.finish() };
                e.kids.iter().for_each(|k| walk(k, to, out));
            }
        }
    }
    let mut out = Vec::new();
    parse(text).iter().for_each(|n| walk(n, 0, &mut out));
    out
}

/// The names of all links and notes (`^name`) the page has a definition for,
/// as the parser finds them: in quotes and lists, over two lines, not in code.
pub fn defined(text: &str) -> Vec<String> {
    // Without this there is none, and nothing has to be read.
    if !text.contains("]:") {
        return Vec::new();
    }
    let (src, _) = prepare(front_matter(text).1);
    let parser = Parser::new_ext(&src, options());
    let mut out: Vec<String> = parser.reference_definitions().iter().map(|(n, _)| n.to_string()).collect();
    if src.contains("[^") {
        out.extend(parser.filter_map(|e| match e {
            Event::Start(Tag::FootnoteDefinition(n)) if !n.starts_with("shirusu-inline-") => Some(format!("^{n}")),
            _ => None,
        }));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What a text without formatting has in it that only works as a whole: tags,
/// addresses, emoji; and (true) names that are not shown.
pub fn known(t: &str, callout: bool, ends: bool) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    if callout && let Some(m) = regex!(r"^\s*\[!([\w -]+)(?:\|[^\]]*)?\]([+-]?)").find(t) {
        out.push((0, m.end(), true));
    }
    if t.trim().eq_ignore_ascii_case("[toc]") {
        return vec![(0, t.len(), true)];
    }
    let find = regex!(
        r"(?x) (?P<url> \b(?:https?://|www\.)[^\s<>]+ ) | (?P<mail> \b[\w.+-]+@[\w-]+(?:\.[\w-]+)+\b ) | (?P<tag> (?:^|[\s(])\#[\p{L}_][\w/-]* )
          | (?P<sup> [\p{L}\p{N})\]]+ \^[^\^\s]{1,40}\^ ) | (?P<emoji> :[a-zA-Z0-9_+-]+: )"
    );
    for c in find.captures_iter(t) {
        let m = c.get(0).unwrap();
        let (mut start, mut end) = (m.start(), m.end());
        if c.name("tag").is_some() {
            start += t[start..].find('#').unwrap_or(0);
        } else if c.name("emoji").is_some() {
            if emojis::get_by_shortcode(m.as_str().trim_matches(':')).is_none() {
                continue;
            }
        } else if c.name("url").is_some() {
            end = start + address(&t[start..end], t[..start].matches("==").count() % 2 == 1).len();
        }
        if start < end {
            out.push((start, end, false));
        }
    }
    if ends && let Some(m) = regex!(r"(?:^|\s)\^([A-Za-z0-9-]+)\s*$").find(t) {
        out.retain(|o| o.1 <= m.start());
        out.push((m.start(), t.len(), true));
    }
    out
}

/// Punctuation after a web address is not part of it.
/// `marked`: it is in a highlight, which may end with it.
fn address(t: &str, marked: bool) -> &str {
    let ends = |i: &usize| !t[i + 2..].starts_with(|c: char| c == '=' || c.is_alphanumeric());
    let mut t = match t.match_indices("==").map(|m| m.0).find(ends) {
        Some(i) if marked => &t[..i],
        _ => t,
    };
    let (mut closing, opening) = (t.matches(')').count(), t.matches('(').count());
    while let Some(l) = t.chars().last() {
        let unbalanced = l == ')' && closing > opening;
        closing -= usize::from(unbalanced);
        if !unbalanced && !".,;:!?'\"*_~]}".contains(l) {
            break;
        }
        t = &t[..t.len() - l.len_utf8()];
    }
    t
}

/// Bare links, `:emoji:` names and #tags in plain text.
fn rewrite_text(t: &str, out: &mut Vec<Node>) {
    let mut t = t.to_string();
    if t.contains(':') {
        t = regex!(r":([a-zA-Z0-9_+-]+):")
            .replace_all(&t, |c: &regex::Captures| match emojis::get_by_shortcode(&c[1]) {
                Some(e) => e.as_str().to_string(),
                None => c[0].to_string(),
            })
            .into_owned();
    }
    let find = regex!(
        r"(?x) (?P<url> \b(?:https?://|www\.)[^\s<>]+ ) | (?P<mail> \b[\w.+-]+@[\w-]+(?:\.[\w-]+)+\b ) | (?P<tag> (?:^|[\s(])\#[\p{L}_][\w/-]* )
          | (?P<sub> [\p{L}\p{N})\]] ~[\p{L}\p{N}+-]{1,40}~ ) | (?P<sup> [\p{L}\p{N})\]] \^[^\^\s]{1,40}\^ )"
    );
    let mut last = 0;
    for c in find.captures_iter(&t) {
        let m = c.get(0).unwrap();
        if m.start() < last {
            continue;
        }
        let (mut start, mut end) = (m.start(), m.end());
        let mut e;
        if c.name("tag").is_some() {
            start += t[start..].find('#').unwrap_or(0);
            e = El::new("x-tag");
        } else if c.name("sub").is_some() || c.name("sup").is_some() {
            if c.name("sup").is_some() && t[end..].chars().next().is_some_and(char::is_alphanumeric) {
                continue;
            }
            // `H~2~O` and `x^2^`: the character before belongs to the text.
            start += t[start..].chars().next().map_or(0, char::len_utf8);
            e = El::new(if c.name("sub").is_some() { "sub" } else { "sup" });
            out.push(Node::Text(t[last..start].to_string()));
            e.kids = vec![Node::Text(t[start + 1..end - 1].to_string())];
            out.push(Node::El(e));
            last = end;
            // `SO~4~^2-^`
            if let Some(n) = raised(&t[last..]) {
                out.push(sup(&t[last..last + n]));
                last += n;
            }
            continue;
        } else {
            e = El::new("a");
            if c.name("url").is_some() {
                let before = out.iter().map(|n| if let Node::Text(t) = n { t.matches("==").count() } else { 0 }).sum::<usize>();
                end = start + address(&t[start..end], (before + t[last..start].matches("==").count()) % 2 == 1).len();
                let u = &t[start..end];
                e.set("href", if u.starts_with("www.") { format!("https://{u}") } else { u.to_string() });
            } else {
                e.set("href", format!("mailto:{}", m.as_str()));
            }
        }
        if start > last {
            out.push(Node::Text(t[last..start].to_string()));
        }
        e.kids = vec![Node::Text(t[start..end].to_string())];
        out.push(Node::El(e));
        last = end;
    }
    if last < t.len() {
        out.push(Node::Text(t[last..].to_string()));
    }
}

/// `==highlight==`, which may have other formatting inside.
fn marks(nodes: Vec<Node>) -> Vec<Node> {
    let has = |n: &Node| matches!(n, Node::Text(t) if t.contains("=="));
    if !nodes.iter().any(has) {
        return nodes;
    }
    // Split at the delimiters, then pair them up.
    enum P {
        N(Node),
        Delim { opens: bool, closes: bool },
    }
    let mut parts = Vec::new();
    // What stands before, also in something bold and the like.
    let mut before = ' ';
    for n in nodes {
        let last = match &n {
            Node::Text(t) => t.chars().last(),
            // A picture has no text, but it is there.
            Node::El(e) if e.tag == "br" => Some('\n'),
            Node::El(_) => Some(text_of(std::slice::from_ref(&n)).chars().last().unwrap_or('x')),
        };
        match n {
            Node::Text(t) if t.contains("==") => {
                let mut rest = t.as_str();
                while let Some(p) = rest.find("==") {
                    let run = rest[p..].bytes().take_while(|&b| b == b'=').count();
                    let after = rest[p + run..].chars().next();
                    let prev = rest[..p].chars().last().unwrap_or(before);
                    if p > 0 {
                        parts.push(P::N(Node::Text(rest[..p].to_string())));
                    }
                    if run == 2 {
                        parts.push(P::Delim { opens: after.is_none_or(|c| !c.is_whitespace()), closes: !prev.is_whitespace() });
                    } else {
                        parts.push(P::N(Node::Text("=".repeat(run))));
                    }
                    before = '=';
                    rest = &rest[p + run..];
                }
                if !rest.is_empty() {
                    parts.push(P::N(Node::Text(rest.to_string())));
                }
            }
            n => parts.push(P::N(n)),
        }
        before = last.unwrap_or(before);
    }
    let mut out: Vec<Node> = Vec::new();
    let mut open: Option<usize> = None;
    for p in parts {
        match p {
            P::N(n) => out.push(n),
            P::Delim { closes: true, .. } if open.is_some_and(|o| out.len() > o) => {
                let kids = out.split_off(open.take().unwrap());
                out.push(Node::El(El { kids, ..El::new("mark") }));
            }
            P::Delim { opens: true, .. } if open.is_none() => open = Some(out.len()),
            P::Delim { .. } => out.push(Node::Text("==".into())),
        }
    }
    if let Some(o) = open {
        out.insert(o, Node::Text("==".into()));
    }
    out
}

/// `[[Note#Part]]` without its own text reads "Note › Part".
fn wiki_label(mut e: El) -> El {
    let Some(target) = e.attr("href").and_then(|h| h.strip_prefix(NOTE_SCHEME)).map(percent_decode) else { return e };
    if text_of(&e.kids) == target {
        let shown = target.replace(".md#", "#").replace("#^", "#").trim_end_matches(".md").trim_start_matches('#').replace('#', " › ");
        e.kids = vec![Node::Text(shown)];
    }
    e
}

/// Obsidian's `![alt|300](pic)`, `![[pic|300x200]]` and `![[note]]`.
fn image(mut e: El) -> El {
    let src = e.attr("src").unwrap_or("").to_string();
    let alt = e.attr("alt").unwrap_or("").to_string();
    let (name, size) = match alt.rsplit_once('|') {
        Some((n, s)) => (n.to_string(), s.to_string()),
        None if src.starts_with(EMBED_SCHEME) => (String::new(), alt.clone()),
        None => (alt.clone(), String::new()),
    };
    if let Some(c) = regex!(r"^\s*(\d*)(?:x(\d*))?\s*$").captures(&size).filter(|_| !size.trim().is_empty()) {
        for (i, k) in [(1, "width"), (2, "height")] {
            if let Some(m) = c.get(i).filter(|m| !m.is_empty()) {
                e.set(k, m.as_str());
            }
        }
        e.set("alt", name);
    }
    if let Some(t) = src.strip_prefix(EMBED_SCHEME) {
        let t = percent_decode(t);
        let file = t.split('#').next().unwrap_or("");
        let ext = file.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
        if crate::markdown::IMAGE_EXT.contains(&ext.as_str()) {
            e.set("src", file);
            if e.attr("alt").is_none_or(|a| a.is_empty() || a == t) {
                e.set("alt", file);
            }
        } else {
            e.tag = "x-embed".into();
            e.set("src", t);
        }
    }
    e
}

/// Keep both choices of a light/dark `<picture>`; the view picks one.
fn picture(e: El) -> El {
    let mut img = e.kids.iter().filter_map(Node::el).find(|k| k.tag == "img").cloned().unwrap_or_else(|| El::new("img"));
    for s in e.kids.iter().filter_map(Node::el).filter(|k| k.tag == "source") {
        let media = s.attr("media").unwrap_or("");
        let set = s.attr("srcset").and_then(|v| v.split([',', ' ']).find(|p| !p.is_empty()));
        for theme in ["dark", "light"] {
            if let Some(src) = set.filter(|_| media.contains(theme)) {
                img.set(&format!("x-{theme}"), src);
            }
        }
    }
    img
}

/// `> [!type]+ Title` boxes. Any type name is accepted.
fn callout(mut e: El) -> El {
    let Some(first) = e.kids.iter().position(|k| !k.is_blank()) else { return e };
    let Node::El(p) = &mut e.kids[first] else { return e };
    if p.tag != "p" {
        return e;
    }
    let Some(Node::Text(t)) = p.kids.first_mut() else { return e };
    let Some(c) = regex!(r"^\s*\[!([\w -]+)(?:\|[^\]]*)?\]([+-]?)[ \t]*").captures(t) else { return e };
    let (kind, fold, len) = (c[1].trim().to_lowercase(), c[2].to_string(), c[0].len());
    *t = t[len..].to_string();
    // The title runs to the end of the first line.
    let mut title = Vec::new();
    let mut body = Vec::new();
    for k in std::mem::take(&mut p.kids) {
        match k {
            k if !body.is_empty() => body.push(k),
            Node::Text(t) if t.contains('\n') => {
                let (a, b) = t.split_once('\n').unwrap();
                title.push(Node::Text(a.to_string()));
                body.push(Node::Text(b.to_string()));
            }
            Node::El(k) if k.tag == "br" => body.push(Node::Text(String::new())),
            k => title.push(k),
        }
    }
    p.kids = body;
    if text_of(&p.kids).trim().is_empty() && !p.kids.iter().any(|k| k.el().is_some()) {
        e.kids.remove(first);
    }
    let mut c = El::new("x-callout");
    c.set("type", kind);
    c.set("fold", fold);
    c.kids = e.kids;
    c.kids.insert(0, Node::El(El { kids: title, ..El::new("x-title") }));
    c
}

/// Puts a table in order the way browsers do: cells get rows, and anything
/// that is not in a cell goes in front of the table instead of being lost.
fn table(mut e: El, out: &mut Vec<Node>) {
    fn row(e: &mut El) {
        for k in &mut e.kids {
            let cell = matches!(k, Node::El(c) if c.tag == "td" || c.tag == "th");
            if !cell && !k.is_blank() {
                let inner = std::mem::replace(k, Node::Text(String::new()));
                *k = Node::El(El { kids: vec![inner], ..El::new("td") });
            }
        }
    }
    fn rows(e: &mut El, out: &mut Vec<Node>) {
        let mut kids: Vec<Node> = Vec::new();
        let mut open = false;
        for k in std::mem::take(&mut e.kids) {
            match k {
                Node::El(mut k) if k.tag == "tr" => {
                    row(&mut k);
                    kids.push(Node::El(k));
                    open = false;
                }
                Node::El(mut k) if matches!(k.tag.as_str(), "thead" | "tbody" | "tfoot") => {
                    rows(&mut k, out);
                    kids.push(Node::El(k));
                    open = false;
                }
                Node::El(k) if matches!(k.tag.as_str(), "td" | "th") => {
                    if !open {
                        kids.push(Node::El(El::new("tr")));
                        open = true;
                    }
                    if let Some(Node::El(r)) = kids.last_mut() {
                        r.kids.push(Node::El(k));
                    }
                }
                Node::El(k) if matches!(k.tag.as_str(), "caption" | "colgroup" | "col") => kids.push(Node::El(k)),
                k if k.is_blank() => {}
                k => out.push(k),
            }
        }
        e.kids = kids;
    }
    rows(&mut e, out);
    out.push(Node::El(e));
}

fn math_fence(e: El) -> El {
    if let [Node::El(code)] = &e.kids[..] {
        if code.has_class("language-math") || code.has_class("language-latex") && text_of(&code.kids).trim_start().starts_with("\\begin") {
            return El { kids: code.kids.clone(), ..El::new("x-dmath") };
        }
    }
    e
}

fn paragraph(mut e: El) -> El {
    let real: Vec<&Node> = e.kids.iter().filter(|k| !k.is_blank()).collect();
    match real[..] {
        [Node::Text(t)] if t.trim().eq_ignore_ascii_case("[toc]") => return El::new("x-toc"),
        [Node::El(a)] if a.attr("href") == Some("shirusu-note:_TOC_") => return El::new("x-toc"),
        _ => {}
    }
    // `^block-id` at the end names the paragraph.
    if let Some(Node::Text(t)) = e.kids.last_mut() {
        let id = regex!(r"(?:^|\s)\^([A-Za-z0-9-]+)\s*$").captures(t).map(|c| (c[1].to_string(), c.get(0).unwrap().start()));
        if let Some((id, at)) = id {
            t.truncate(at);
            e.set("id", format!("^{id}"));
        }
    }
    e
}

/// `^name` at the end of the text of an item, before the items in it.
fn item(mut e: El) -> El {
    let end = e.kids.iter().position(is_block).unwrap_or(e.kids.len());
    if let Some(Node::Text(t)) = e.kids[..end].iter_mut().rev().find(|k| !k.is_blank()) {
        let id = regex!(r"\s\^([A-Za-z0-9-]+)\s*$").captures(t).map(|c| (c[1].to_string(), c.get(0).unwrap().start()));
        if let Some((id, at)) = id {
            t.truncate(at);
            e.set("id", format!("^{id}"));
        }
    }
    e
}

/// `<sup>1</sup><p>text</p>` → a numbered item with a way back.
fn footnote(mut e: El) -> El {
    e.kids.retain(|k| !k.is_blank());
    e
}

/// The part of a note a link like `#Heading` or `#^block` means.
pub fn section(nodes: &[Node], anchor: &str) -> Option<Vec<Node>> {
    let id = if anchor.starts_with('^') { anchor.to_string() } else { slug(anchor.rsplit('#').next().unwrap_or(anchor)) };
    let Some(at) = nodes.iter().position(|n| n.el().is_some_and(|e| e.attr("id") == Some(&id) || heading_level(&e.tag).is_some() && e.attr("name") == Some(&id))) else {
        return nodes.iter().filter_map(Node::el).find_map(|e| {
            let mut found = section(&e.kids, anchor)?;
            // An item keeps its number.
            if let ("ol", [Node::El(li)]) = (e.tag.as_str(), found.as_slice())
                && li.tag == "li"
                && e.kids.iter().filter_map(Node::el).any(|k| k.tag == "li" && k.attr("id") == Some(&id))
            {
                let step = if e.attr("reversed").is_some() { -1 } else { 1 };
                let items = e.kids.iter().filter_map(Node::el).filter(|k| k.tag == "li");
                let mut n: i64 = e.attr("start").and_then(|v| v.parse().ok()).unwrap_or(if step < 0 { items.clone().count() as i64 } else { 1 });
                for k in items {
                    n = k.attr("value").and_then(|v| v.parse().ok()).unwrap_or(n);
                    if k.attr("id") == Some(&id) {
                        break;
                    }
                    n = n.saturating_add(step);
                }
                let mut ol = El { kids: Vec::new(), ..e.clone() };
                ol.attrs.retain(|a| a.0 != "id" && a.0 != "start");
                ol.set("start", n.to_string());
                ol.kids = std::mem::take(&mut found);
                found = vec![Node::El(ol)];
            }
            Some(found)
        });
    };
    let Some(level) = nodes[at].el().and_then(|e| heading_level(&e.tag)) else { return Some(vec![nodes[at].clone()]) };
    let len = nodes[at + 1..]
        .iter()
        .position(|n| n.el().and_then(|e| heading_level(&e.tag)).is_some_and(|l| l <= level))
        .unwrap_or(nodes.len() - at - 1);
    Some(nodes[at..=at + len].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree written out, for comparing.
    fn show(nodes: &[Node]) -> String {
        nodes
            .iter()
            .map(|n| match n {
                Node::Text(t) => t.replace('\n', " "),
                Node::El(e) => {
                    let a: String = e.attrs.iter().filter(|(k, _)| k != "class" && k != "style").map(|(k, v)| format!(" {k}={v}")).collect();
                    format!("<{}{a}>{}</>", e.tag, show(&e.kids))
                }
            })
            .collect()
    }
    /// The same without the line breaks between blocks.
    fn md(s: &str) -> String {
        fn squeeze(nodes: &mut Vec<Node>) {
            nodes.retain(|n| !matches!(n, Node::Text(t) if t.trim().is_empty() && t.contains('\n')));
            for n in nodes {
                if let Node::El(e) = n {
                    squeeze(&mut e.kids);
                }
            }
        }
        let mut n = parse(s);
        squeeze(&mut n);
        show(&n)
    }

    #[test]
    fn blocks_know_their_line() {
        fn first(nodes: &[Node]) -> Vec<(String, usize)> {
            nodes.iter().filter_map(Node::el).filter_map(|e| Some((e.tag.clone(), e.attr("x-src")?.parse().ok()?))).collect()
        }
        let t = "---\na: b\n---\n# One\n\ntext\nmore\n\n- x\n- y\n\n<div x-src=7>raw</div>\n\n---\n\n```\ncode\n```\n\n> q\n";
        let got = first(&parse_page(t, true));
        let want = [("h1", 3), ("p", 5), ("ul", 8), ("div", 11), ("hr", 13), ("pre", 15), ("blockquote", 19)];
        assert_eq!(got, want.map(|(t, l)| (t.to_string(), l)));
        assert!(first(&parse(t)).is_empty());
        // Apart from that both are the same.
        fn clear(nodes: &mut [Node]) {
            for n in nodes {
                if let Node::El(e) = n {
                    e.attrs.retain(|(k, _)| k != "x-src");
                    clear(&mut e.kids);
                }
            }
        }
        for t in [t, include_str!("../README.md"), "<p align=center>\n\n![a](b)\n\n</p>\n\n<table><tr><td>\n\n**x**\n\n</td></tr></table>\n\n<details>\n<summary>S</summary>\n\n- a\n\n</details>\n\ntext <b>x\n\ny</b>\n\n[^1]\n\n[^1]: note"] {
            let mut marked = parse_page(t, true);
            clear(&mut marked);
            assert_eq!(show(&marked), show(&parse(t)));
        }
    }

    #[test]
    fn html_and_markdown_mix() {
        assert_eq!(md("<details>\n<summary>S</summary>\n\n**b**\n\n- x\n\n</details>\n\nafter"), "<details><summary>S</><p><strong>b</></><ul><li>x</></></><p>after</>");
        assert_eq!(md("a <b>x <i>y</b> z</i>"), "<p>a <b>x <i>y</></> z</>");
        assert_eq!(md("Vec<T> and a < b"), "<p>Vec<T> and a < b</>");
        assert_eq!(md("<script>alert(1)</script>\n\nok"), "<p>ok</>");
        assert_eq!(show(&parse_html("<ul><li>a<li>b</ul><table><tr><td>1<td>2<tr><td>3</table>")), "<ul><li>a</><li>b</></><table><tr><td>1</><td>2</></><tr><td>3</></></>");
        assert_eq!(show(&parse_html("&copy;&#x41;&bogus; &")), "©A&bogus; &");
    }

    #[test]
    fn extras() {
        assert_eq!(md("==a **b** c== d == e"), "<p><mark>a <strong>b</> c</> d == e</>");
        assert_eq!(md("`==a==` :rocket: :nope: 10:30:20"), "<p><code>==a==</> 🚀 :nope: 10:30:20</>");
        assert_eq!(md("see https://a.b/c_(d)). x"), "<p>see <a href=https://a.b/c_(d)>https://a.b/c_(d)</>). x</>");
        assert_eq!(md("[[Note#Part]] [[Note|alias]]"), "<p><a href=shirusu-note:Note#Part>Note › Part</> <a href=shirusu-note:Note>alias</></>");
        assert_eq!(md("![[My pic.png|120]]"), "<p><img width=120 src=My pic.png alt=My pic.png></></>");
        assert_eq!(md("![[Note#A b]]"), "<p><x-embed alt=Note#A b src=Note#A b></></>");
        assert_eq!(md("![x|100x50](p.png) ![y](q.png =30x)"), "<p><img src=p.png width=100 height=50 alt=x></> <img src=q.png width=30 alt=y></></>");
        assert_eq!(md("H~2~O x^2^ ~~no~~"), "<p>H<sub>2</>O x<sup>2</> <del>no</></>");
        assert_eq!(md("a #tag b#c # d"), "<p>a <x-tag>#tag</> b#c # d</>");
        assert_eq!(md("text ^my-id"), "<p id=^my-id>text</>");
    }

    #[test]
    fn task_boxes_know_their_line() {
        fn boxes(nodes: &[Node], out: &mut Vec<(usize, bool)>) {
            for e in nodes.iter().filter_map(Node::el) {
                if let Some(l) = e.attr("x-line") {
                    out.push((l.parse().unwrap(), e.attr("checked").is_some()));
                }
                boxes(&e.kids, out);
            }
        }
        let text = "---\na: b\n---\n\n- [ ] one\n  - [x] two\n\n%% gone\nstill %%\n\\[\nx\n\\]\n\n:::note\n1. [X] three\n:::\n\n> - [ ] four ^[note]\n\n```\n- [ ] code\n```\n* [ ] five\r\n";
        let mut found = Vec::new();
        boxes(&parse(text), &mut found);
        assert_eq!(found.len(), 5);
        for ((line, on), word) in found.into_iter().zip(["one", "two", "three", "four", "five"]) {
            let l = text.split('\n').nth(line).unwrap();
            assert!(l.contains(word), "{l} / {word}");
            let mark = l.chars().nth(task_mark(l).unwrap()).unwrap();
            assert_eq!(on, mark != ' ');
        }
        assert_eq!(task_mark("text [ ] x"), None);
        for t in ["- [ ] pay\n\n<input type=\"checkbox\" x-line=\"0\"> cats", "a ^[- [ ] fake]\n\n- [ ] last", "- [ ] a\n\n<li x-line=0><input type=checkbox checked X-LINE='18446744073709551615'>"] {
            found = Vec::new();
            boxes(&parse(t), &mut found);
            assert_eq!(found.len(), 1, "{t}");
            assert!(task_mark(t.split('\n').nth(found[0].0).unwrap()).is_some());
        }
    }

    #[test]
    fn math() {
        assert_eq!(md("$a_b$ costs $5 and $6"), "<p><x-math>a_b</> costs $5 and $6</>");
        assert_eq!(md("\\(x^2\\) \\(see below\\)"), "<p><x-math>x^2</> (see below)</>");
        assert_eq!(md("\\[\na\\\\b\n\\]"), "<p><x-dmath> a\\\\b </></>");
        assert_eq!(md("```math\na*b*c\n```"), "<x-dmath>a*b*c </>");
        assert_eq!(md("`$x$` $a<b$"), "<p><code>$x$</> <x-math>a<b</></>");
    }

    #[test]
    fn callouts() {
        assert_eq!(md("> [!note]- My *title*\n> body"), "<x-callout type=note fold=-><x-title>My <em>title</></><p>body</></>");
        assert_eq!(md("> [!TIP]\n> body"), "<x-callout type=tip fold=><x-title></><p>body</></>");
        assert_eq!(md(":::warning Careful\nbody\n:::\nafter"), "<x-callout type=warning title=Careful><p>body</></><p>after</>");
        assert_eq!(md("> plain [!x]"), "<blockquote><p>plain [!x]</></>");
    }

    #[test]
    fn footnotes_and_contents() {
        let t = md("a[^n] b^[inline *x*]\n\n[^n]: note\n\nend");
        let (hr, end, n) = (t.find("<hr>").unwrap(), t.find("end").unwrap(), t.find("note").unwrap());
        assert!(end < hr && hr < n && t.contains("<em>x</>"), "{t}");
        assert_eq!(
            md("[TOC]\n\n# A b!\n\n## A b!\n"),
            "<x-toc><div x-indent=0><a href=#a-b>A b!</></><div x-indent=1><a href=#a-b-1>A b!</></></><h1 id=a-b>A b!</><h2 id=a-b-1>A b!</>"
        );
    }

    #[test]
    fn code_is_untouched() {
        assert_eq!(md("```\n==a== :rocket: %%x%% [[l]]\n```"), "<pre><code>==a== :rocket: %%x%% [[l]] </></>");
        assert_eq!(md("````md\n```\n==x==\n```\n````\n%%gone%% x"), "<pre><code>``` ==x== ``` </></><p>x</>");
    }

    #[test]
    fn nothing_is_lost() {
        // Whatever is written, its words are still there.
        for t in [
            "50%% of it, then more", "a %% b\n\nlast", "Use `for %%i in (*)` and `%%x%%` last", "%%\nnever closed\n\nlast",
            "---\nsome text\n---\nlast", "<table><td>one<td>two</table>last", "<table>loose<tr>stray<td>cell</table>last",
            "<ul>loose<li>item</ul>last", "<noscript>shown</noscript> last", "<table><tr><td>a</td></tr><p>para</p></table>last",
            "[TOC]\n\n[TOC]\n\n# last", "50%% and 60%% last", "<div <a x <b y last", "a^[n b last", "\\[ open last",
        ] {
            let shown = text_of(&parse(t));
            for w in t.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2 && !["table", "div", "noscript", "never", "closed"].contains(w)) {
                assert!(shown.contains(w), "{w:?} is missing from {t:?}: {shown:?}");
            }
        }
        assert!(!text_of(&parse("a %%gone%% b\n\n%%\ngone\n%%\n\n%% gone `x` %%")).contains("gone"));
        assert!(text_of(&parse("%%\nnever closed")).contains("never closed"));
    }

    #[test]
    fn sections() {
        let n = parse("# A\n\n## B c\n\nx\n\n### D\n\ny\n\n## E\n\nz");
        assert_eq!(show(&section(&n, "B c").unwrap()), "<h2 id=b-c>B c</> <p>x</> <h3 id=d>D</> <p>y</> ");
        assert!(section(&n, "nope").is_none());
    }

    #[test]
    fn hostile_input_is_quick() {
        let t0 = std::time::Instant::now();
        for s in ["<div>".repeat(50_000), "<b>x".repeat(50_000), "<a href=\"".repeat(20_000), "==a ".repeat(50_000), "> ".repeat(20_000), "[[".repeat(50_000), "$x ".repeat(50_000), "^[".repeat(20_000), "<!--".repeat(20_000), "&".repeat(100_000), "*a_ ".repeat(50_000), format!("http://a{}", ")".repeat(200_000)), format!("<div>{}", "<a x".repeat(100_000)), "[TOC]\n\n# a\n\n".repeat(3000), "x[^a]\n\n[^a]: b\n\n".repeat(20_000), "<a b=\"".repeat(50_001), "<table>".repeat(30_000), "%% ".repeat(50_000)] {
            let t = std::time::Instant::now();
            let n = parse(&s);
            eprintln!("{:?} {:?} {}", &s[..4], t.elapsed(), n.len());
        }
        assert!(t0.elapsed().as_secs() < 25, "{:?}", t0.elapsed());
    }
}
