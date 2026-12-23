//! What belongs to lines and moves along with them: folded parts and
//! bookmarks. And which lines are not as they were saved.

use ropey::Rope;

/// How an edit changed the lines: `removed` line breaks from line `line` on
/// gave way to `added` new ones. `head`: it began at the start of the line.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub line: usize,
    pub head: bool,
    pub removed: usize,
    pub added: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Folds {
    /// The line that stays and the last one hidden, sorted, some inside others.
    all: Vec<(usize, usize)>,
    /// Only the outermost ones.
    outer: Vec<(usize, usize)>,
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    fn settle(&mut self) {
        self.all.sort_unstable();
        self.all.dedup_by_key(|f| f.0);
        self.outer.clear();
        for &f in &self.all {
            if self.outer.last().is_none_or(|o| f.0 > o.1) {
                self.outer.push(f);
            }
        }
    }

    /// The outermost fold that hides a line.
    pub fn hiding(&self, line: usize) -> Option<(usize, usize)> {
        let i = self.outer.partition_point(|f| f.0 < line);
        i.checked_sub(1).map(|i| self.outer[i]).filter(|f| line <= f.1)
    }

    /// The last hidden line of what is folded at a line.
    pub fn at(&self, line: usize) -> Option<usize> {
        self.all.binary_search_by_key(&line, |f| f.0).ok().map(|i| self.all[i].1)
    }

    /// The next line that is shown.
    pub fn down(&self, line: usize) -> usize {
        self.at(line).unwrap_or(line) + 1
    }

    /// The line shown above one that is not the first.
    pub fn up(&self, line: usize) -> usize {
        self.hiding(line - 1).map_or(line - 1, |f| f.0)
    }

    pub fn shown(&self, line: usize) -> usize {
        self.hiding(line).map_or(line, |f| f.0)
    }

    pub fn fold(&mut self, parts: impl IntoIterator<Item = (usize, usize)>) {
        self.all.extend(parts.into_iter().filter(|f| f.1 > f.0));
        self.settle();
    }

    pub fn unfold(&mut self, line: usize) {
        self.all.retain(|f| f.0 != line);
        self.settle();
    }

    /// Unfold everything a line is hidden by.
    pub fn show(&mut self, line: usize) {
        self.all.retain(|f| line <= f.0 || line > f.1);
        self.settle();
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.outer.clear();
    }

    /// Take the folds along when the text changes. One that is broken up goes.
    pub fn shift(&mut self, moves: &Moves) {
        if self.all.is_empty() || moves.all.is_empty() {
            return;
        }
        self.all = std::mem::take(&mut self.all).into_iter().filter_map(|(a, b)| moves.fold(a, b)).collect();
        self.settle();
    }
}

/// What several changes, from top to bottom, do to the numbers of the lines.
pub struct Moves {
    /// With the sum of the lines that all before it add.
    all: Vec<(Shift, isize)>,
    /// Up to each: how many add or remove lines.
    uneven: Vec<usize>,
}

impl Moves {
    pub fn new(shifts: impl Iterator<Item = Shift>) -> Self {
        let (mut by, mut n) = (0, 0);
        let mut m = Moves { all: Vec::new(), uneven: vec![0] };
        for s in shifts.filter(|s| s.removed > 0 || s.added > 0) {
            m.all.push((s, by));
            by += s.added as isize - s.removed as isize;
            n += (s.added != s.removed) as usize;
            m.uneven.push(n);
        }
        m
    }

    fn by(&self, i: usize) -> isize {
        self.all.get(i).map_or_else(|| self.all.last().map_or(0, |(s, by)| by + s.added as isize - s.removed as isize), |m| m.1)
    }

    fn fold(&self, a: usize, b: usize) -> Option<(usize, usize)> {
        let mut i = self.all.partition_point(|m| m.0.line < a);
        if i.checked_sub(1).is_some_and(|i| self.all[i].0.line + self.all[i].0.removed >= a) {
            return None;
        }
        // Lines put in front of it.
        if self.all.get(i).is_some_and(|(s, _)| s.line == a && s.head && s.removed == 0) {
            i += 1;
        }
        if self.all.get(i).is_some_and(|m| m.0.line == a) {
            return None;
        }
        // Changed inside, such as by “replace all”: it stays if no line is more or less.
        let end = self.all.partition_point(|m| m.0.line <= b);
        let to = |l: usize| l.saturating_add_signed(self.by(i));
        (self.uneven[i] == self.uneven[end.max(i)]).then(|| (to(a), to(b)))
    }

    /// Where a line goes. `head`: with what is put in front of its text.
    pub fn line(&self, l: usize, head: bool) -> usize {
        let i = self.all.partition_point(|m| m.0.line < l);
        if let Some((s, by)) = i.checked_sub(1).map(|i| self.all[i])
            && l <= s.line + s.removed
        {
            let to = if l == s.line + s.removed { s.line + s.added } else { l.min(s.line + s.added) };
            return to.saturating_add_signed(by);
        }
        let front = head && self.all.get(i).is_some_and(|(s, _)| s.line == l && s.head && s.removed == 0);
        l.saturating_add_signed(self.by(i + front as usize))
    }
}

pub fn shift_lines(lines: &mut Vec<usize>, moves: &Moves) {
    if !moves.all.is_empty() {
        lines.iter_mut().for_each(|l| *l = moves.line(*l, true));
        lines.dedup();
    }
}

/// Columns of white space at the start of a line; `None` for an empty one.
fn depth(text: &Rope, line: usize, tab: usize) -> Option<usize> {
    let mut n = 0;
    for c in text.line(line).chars().take(1000) {
        match c {
            ' ' => n += 1,
            '\t' => n += tab - n % tab,
            '\n' => return None,
            _ => return Some(n),
        }
    }
    None
}

/// The code block that is open after a line, given the one before it.
pub fn fence_after(text: &Rope, line: usize, open: Option<(char, usize)>) -> Option<(char, usize)> {
    let s: String = text.line(line).chars().take(200).collect();
    crate::mdwrite::fence(&s, open).unwrap_or(open)
}

pub fn heading(text: &Rope, line: usize) -> Option<usize> {
    let s: String = text.line(line).chars().take(8).collect();
    let n = s.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&n) && s[n..].starts_with([' ', '\t'])).then_some(n)
}

/// Whether something belongs to this line that can be folded. `markdown`: a
/// line that looks like a heading is one, and not in a code block.
pub fn can_fold(text: &Rope, line: usize, tab: usize, markdown: bool) -> bool {
    let n = text.len_lines();
    let Some(d) = depth(text, line, tab) else { return false };
    let next = (line + 1..n.min(line + 50)).find(|&l| depth(text, l, tab).is_some());
    if markdown && heading(text, line).is_some() {
        return next.is_some_and(|l| heading(text, l).is_none_or(|h| h > heading(text, line).unwrap()));
    }
    next.and_then(|l| depth(text, l, tab)).is_some_and(|x| x > d)
}

/// The last line that belongs to this one: deeper ones, or in Markdown all
/// below a heading.
pub fn fold_end(text: &Rope, line: usize, tab: usize, markdown: bool) -> Option<usize> {
    if !can_fold(text, line, tab, markdown) {
        return None;
    }
    let level = if markdown { heading(text, line) } else { None };
    let d = depth(text, line, tab)?;
    let (mut last, mut code) = (line, None);
    for l in line + 1..text.len_lines() {
        let Some(x) = depth(text, l, tab) else { continue };
        if let Some(level) = level {
            code = fence_after(text, l, code);
            if code.is_none() && heading(text, l).is_some_and(|h| h <= level) {
                break;
            }
        } else if x <= d {
            break;
        }
        last = l;
    }
    (last > line).then_some(last)
}

/// Everything that can be folded and is not inside something else.
pub fn outermost(text: &Rope, tab: usize, markdown: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut l = 0;
    let mut code = None;
    while l < text.len_lines() {
        let end = fold_end(text, l, tab, markdown && code.is_none());
        out.extend(end.map(|e| (l, e)));
        let next = end.unwrap_or(l) + 1;
        if markdown {
            code = (l..next).fold(code, |c, l| fence_after(text, l, c));
        }
        l = next;
    }
    out
}

/// Lines that are not as in another text: (line, whether lines are missing
/// before it rather than it being different).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    /// Ranges of new or different lines, sorted: first and one past the last.
    pub changed: Vec<(usize, usize)>,
    /// Lines were removed above these.
    pub removed: Vec<usize>,
}

impl Changes {
    pub fn has(&self, line: usize) -> bool {
        let i = self.changed.partition_point(|c| c.1 <= line);
        self.changed.get(i).is_some_and(|c| c.0 <= line)
    }
}

/// How many bytes are the same at the start.
fn same_start<'a>(a: impl Iterator<Item = &'a str>, b: impl Iterator<Item = &'a str>, rev: bool) -> usize {
    let (mut a, mut b) = (a.map(str::as_bytes), b.map(str::as_bytes));
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut n = 0;
    loop {
        if x.is_empty() {
            x = match a.next() { Some(s) => s, None => return n };
            continue;
        }
        if y.is_empty() {
            y = match b.next() { Some(s) => s, None => return n };
            continue;
        }
        let k = x.len().min(y.len());
        let (p, q) = if rev { (&x[x.len() - k..], &y[y.len() - k..]) } else { (&x[..k], &y[..k]) };
        if p != q {
            return n + if rev { p.iter().rev().zip(q.iter().rev()).take_while(|(a, b)| a == b).count() } else { p.iter().zip(q).take_while(|(a, b)| a == b).count() };
        }
        n += k;
        (x, y) = if rev { (&x[..x.len() - k], &y[..y.len() - k]) } else { (&x[k..], &y[k..]) };
    }
}

fn from_end(r: &Rope) -> impl Iterator<Item = &str> {
    let mut c = r.chunks_at_byte(r.len_bytes()).0;
    std::iter::from_fn(move || c.prev())
}

pub fn changes(old: &Rope, new: &Rope) -> Changes {
    let mut out = Changes::default();
    let start = same_start(old.chunks(), new.chunks(), false);
    if start == old.len_bytes() && start == new.len_bytes() {
        return out;
    }
    let (n, m) = (old.len_lines(), new.len_lines());
    // Whole lines only, so that a line that begins alike counts as changed.
    let first = new.byte_to_line(start);
    let most = old.len_bytes().min(new.len_bytes()) - start;
    let tail = same_start(from_end(old), from_end(new), true).min(most);
    let at = |r: &Rope| {
        let p = r.len_bytes() - tail;
        let l = r.byte_to_line(p);
        if r.line_to_byte(l) == p { l } else { l + 1 }
    };
    let (mut a_end, mut b_end) = (at(old), at(new));
    // The same number of lines is left behind both.
    let left = (n - a_end).min(m - b_end);
    (a_end, b_end) = (n - left, m - left);
    let (a, b) = (first..a_end.max(first), first..b_end.max(first));
    let push = |out: &mut Changes, l: usize| match out.changed.last_mut() {
        Some(c) if c.1 == l => c.1 += 1,
        _ => out.changed.push((l, l + 1)),
    };
    if a.len() * b.len() > 4_000_000 || a.len() + b.len() > 20_000 || a.is_empty() || b.is_empty() {
        if b.is_empty() {
            out.removed.push(first);
        } else {
            out.changed.push((b.start, b.end));
        }
        return out;
    }
    // Which lines in between are still there.
    let lines = |r: &Rope, range: &std::ops::Range<usize>| -> Vec<String> { r.lines_at(range.start).take(range.len()).map(|l| l.to_string().trim_end_matches('\n').to_string()).collect() };
    let (x, y) = (lines(old, &a), lines(new, &b));
    let w = y.len() + 1;
    let mut len = vec![0u32; (x.len() + 1) * w];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            len[i * w + j] = if x[i] == y[j] { len[(i + 1) * w + j + 1] + 1 } else { len[(i + 1) * w + j].max(len[i * w + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    // Lines gone, and lines new, since the last one that stayed.
    let (mut gone, mut fresh) = (0, 0);
    while i < x.len() || j < y.len() {
        if i < x.len() && j < y.len() && x[i] == y[j] {
            if gone > 0 && fresh == 0 {
                out.removed.push(b.start + j);
            }
            (gone, fresh) = (0, 0);
            (i, j) = (i + 1, j + 1);
        } else if j < y.len() && (i == x.len() || len[i * w + j + 1] >= len[(i + 1) * w + j]) {
            push(&mut out, b.start + j);
            fresh += 1;
            j += 1;
        } else {
            gone += 1;
            i += 1;
        }
    }
    if gone > 0 && fresh == 0 {
        out.removed.push((b.start + j).min(m - 1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Rope {
        Rope::from_str(s)
    }

    #[test]
    fn what_changed() {
        let c = |a: &str, b: &str| {
            let c = changes(&r(a), &r(b));
            (c.changed, c.removed)
        };
        let t = "a\nb\nc\nd\ne\n";
        assert_eq!(c(t, t), (vec![], vec![]));
        assert_eq!(c(t, "a\nb\nX\nd\ne\n"), (vec![(2, 3)], vec![]));
        assert_eq!(c(t, "a\nb\nc\nnew\nd\ne\n"), (vec![(3, 4)], vec![]));
        assert_eq!(c(t, "a\nb\nd\ne\n"), (vec![], vec![2]));
        assert_eq!(c(t, "a\nbb\nc\nd\nee\n"), (vec![(1, 2), (4, 5)], vec![]));
        assert_eq!(c("", "a"), (vec![(0, 1)], vec![]));
        assert_eq!(c("a\na\na\n", "a\na\na\na\n").0.len(), 1);
        assert_eq!(c("a", "ab"), (vec![(0, 1)], vec![]));
        assert_eq!(c("äö\nü", "äo\nü"), (vec![(0, 1)], vec![]));
        assert_eq!(c("x\ny", ""), (vec![(0, 1)], vec![]));
    }

    /// Whatever is not marked is the same text, in the same order.
    #[test]
    fn unmarked_lines_were_there() {
        let mut s = 7u64;
        let mut rnd = |n: u64| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) % n
        };
        for _ in 0..3000 {
            let mut text = |k: u64| -> String { (0..rnd(k)).map(|_| ["a", "b", "\n", "c\n", "é", "\n\n"][rnd(6) as usize]).collect() };
            let (a, b) = (text(14), text(14));
            let c = changes(&r(&a), &r(&b));
            let old: Vec<&str> = a.split('\n').collect();
            let mut at = 0;
            for (l, t) in b.split('\n').enumerate() {
                if !c.has(l) {
                    let i = old[at..].iter().position(|o| *o == t);
                    assert!(i.is_some(), "{a:?} -> {b:?}: line {l} is not marked: {c:?}");
                    at += i.unwrap() + 1;
                }
            }
            if a != b {
                assert!(!c.changed.is_empty() || !c.removed.is_empty(), "{a:?} -> {b:?}");
            }
        }
    }

    #[test]
    fn folding() {
        let t = r("fn a() {\n    b {\n        c\n\n    }\n}\n\nx\n  y\n");
        assert_eq!(fold_end(&t, 0, 4, false), Some(4));
        assert_eq!(fold_end(&t, 1, 4, false), Some(2));
        assert_eq!((fold_end(&t, 2, 4, false), fold_end(&t, 3, 4, false)), (None, None));
        assert_eq!(outermost(&t, 4, false), [(0, 4), (7, 8)]);
        let m = r("# A\n\ntext\n## B\n```\n# no\n```\n# C\nend\n");
        assert_eq!((fold_end(&m, 0, 4, true), fold_end(&m, 3, 4, true), fold_end(&m, 7, 4, true)), (Some(6), Some(6), Some(8)));
        let mut f = Folds::default();
        f.fold([(1, 2), (0, 4), (7, 8)]);
        assert_eq!((f.down(0), f.up(5), f.hiding(2), f.shown(3), f.down(5)), (5, 0, Some((0, 4)), 0, 6));
        // Lines above: everything moves. Inside: it unfolds.
        f.shift(&Moves::new([Shift { line: 5, head: true, removed: 0, added: 2 }].into_iter()));
        assert_eq!(f.all, [(0, 4), (1, 2), (9, 10)]);
        f.shift(&Moves::new([Shift { line: 3, head: false, removed: 0, added: 1 }].into_iter()));
        assert_eq!(f.all, [(1, 2), (10, 11)]);
        f.show(2);
        assert_eq!(f.all, [(10, 11)]);
        let mut b = vec![2, 5, 9];
        shift_lines(&mut b, &Moves::new([Shift { line: 2, head: true, removed: 0, added: 1 }].into_iter()));
        assert_eq!(b, [3, 6, 10]);
        shift_lines(&mut b, &Moves::new([Shift { line: 5, head: false, removed: 3, added: 0 }].into_iter()));
        assert_eq!(b, [3, 5, 7]);
    }
}
