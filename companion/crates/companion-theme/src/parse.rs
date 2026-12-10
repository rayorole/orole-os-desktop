use std::{borrow::Cow, collections::HashMap, ops::Range};

use crate::{
    Theme,
    color::{number, over, parse_color},
    contrast::unreadable,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A mistake in the text.
    Error,
    /// Fine as CSS, but probably not what was meant.
    Warning,
}

/// `text` is for people and does not repeat the line, which counts from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub text: String,
    pub kind: Kind,
}

/// Errors come first, each kind in the order of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub theme: Theme,
    pub problems: Vec<Problem>,
}

/// Reads the tokens in `:root` and `.dark`. What is missing or wrong keeps the value of the Companion theme.
pub fn parse(css: &str) -> Parsed {
    read(css, Theme::default())
}

pub(crate) fn read(css: &str, base: Theme) -> Parsed {
    let clean = Clean::new(css);
    let Scan { tokens, mut problems, .. } = scan(&clean);
    let backgrounds = [base.light.background, base.dark.background];
    let mut theme = base;
    let mut applied = HashMap::new();
    let mut brand_written = [false; 2];
    for Token { dark, line, name, value } in tokens {
        let (name, value) = (known_as(&clean.text[name]), &clean.text[value]);
        if is_shared(name) {
            if !dark && let Err(text) = set_shared(&mut theme, name, value) {
                problems.push(Problem { line, text, kind: Kind::Error });
            }
            continue;
        }
        let mode = if dark { &mut theme.dark } else { &mut theme.light };
        let Some(slot) = mode.get_mut(name) else {
            if !is_shadcn(name) {
                problems.push(unused(line, &format!("--{name}")));
            }
            continue;
        };
        brand_written[usize::from(dark)] |= name == "brand";
        if let Some(color) = parse_color(value) {
            *slot = color;
            applied.insert((dark, name), line);
        } else {
            let text = match value {
                "" => format!("--{name} has no value."),
                _ => format!("“{}” isn’t a colour.", quote(value)),
            };
            problems.push(Problem { line, text, kind: Kind::Error });
        }
    }

    for (dark, t) in [(false, &mut theme.light), (true, &mut theme.dark)] {
        if !brand_written[usize::from(dark)] && applied.contains_key(&(dark, "primary")) {
            t.brand = t.primary;
        }
        t.background = over(t.background, backgrounds[usize::from(dark)]);
        for surface in [&mut t.sidebar, &mut t.card, &mut t.popover, &mut t.accent, &mut t.primary] {
            *surface = over(*surface, t.background);
        }
    }

    for found in unreadable(&theme) {
        let line = [found.text, found.surface].iter().find_map(|name| applied.get(&(found.dark, *name)));
        let mode = if found.dark { "dark" } else { "light" };
        let text = format!(
            "In {mode}, {} is hard to read. Make --{} and --{} differ more.",
            found.what, found.text, found.surface
        );
        // A see-through surface can also suffer from the background's line.
        let line = line.or_else(|| applied.get(&(found.dark, "background"))).copied().unwrap_or(1);
        problems.push(Problem { line, text, kind: Kind::Warning });
    }
    problems.sort_by_key(|p| (p.kind, p.line));
    Parsed { theme, problems }
}

/// Changes one token (`name` without `--`) and leaves the rest of the text alone. Corners and fonts always go to
/// `:root`. Also works when the text has mistakes.
pub fn set_token(css: &str, dark: bool, name: &str, value: &str) -> String {
    let dark = dark && !is_shared(name);
    let clean = Clean::new(css);
    let Scan { tokens, blocks, open, unended, .. } = scan(&clean);

    let same = |t: &&Token| t.dark == dark && known_as(&clean.text[t.name.clone()]) == known_as(name);
    if let Some(token) = tokens.iter().rfind(same) {
        return [&css[..token.value.start], value, &css[token.value.end..]].concat();
    }

    let eol = if css.contains("\r\n") { "\r\n" } else { "\n" };
    let line = format!("{eol}  --{name}: {value};");
    // Ends whatever is still open at the end of the text, down to `keep` blocks.
    let finished = |keep: usize| {
        let comment = if clean.open_comment.is_some() { "*/" } else { "" };
        let item = if unended { ";" } else { "" };
        [css, comment, item, &"}".repeat(open - keep)].concat()
    };
    let Some(block) = blocks.iter().find(|b| b.dark == dark) else {
        let mut out = finished(0);
        if !out.is_empty() {
            out += eol;
        }
        let selector = if dark { ".dark" } else { ":root" };
        return out + selector + " {" + &line + eol + "}" + eol;
    };
    let Some(end) = block.end else {
        return finished(block.depth) + &line + eol;
    };
    let at = css[..end].trim_end().len();
    let (before, semicolon, after) = match block.unended {
        Some(item) => (&css[..item], ";", &css[item..at]),
        None => (&css[..at], "", ""),
    };
    let newline = if css[at..end].contains('\n') { "" } else { eol };
    [before, semicolon, after, &line, newline, &css[at..]].concat()
}

/// shadcn/ui once wrote `--sidebar` as `--sidebar-background`.
fn known_as(name: &str) -> &str {
    if name == "sidebar-background" { "sidebar" } else { name }
}

/// Tokens that are the same in light and dark.
fn is_shared(name: &str) -> bool {
    matches!(name, "radius" | "font-sans" | "font-mono")
}

/// Tokens of shadcn/ui themes that Companion has no use for.
fn is_shadcn(name: &str) -> bool {
    const PREFIXES: [&str; 4] = ["sidebar-", "chart-", "shadow-", "tracking-"];
    matches!(
        name,
        "card-foreground"
            | "popover-foreground"
            | "secondary"
            | "secondary-foreground"
            | "muted"
            | "accent-foreground"
            | "destructive-foreground"
            | "ring"
            | "font-serif"
            | "font-heading"
            | "shadow"
            | "spacing"
            | "letter-spacing"
    ) || PREFIXES.iter().any(|p| name.starts_with(p))
}

fn set_shared(theme: &mut Theme, name: &str, value: &str) -> Result<(), String> {
    if name == "radius" {
        let pixels = match number(&value.to_ascii_lowercase()) {
            Some((v, "px")) => v,
            Some((v, "rem")) => v * 16.0,
            Some((0.0, "")) => 0.0,
            _ => return Err("--radius needs a size, like 10px.".into()),
        };
        theme.radius = pixels.clamp(0.0, 20.0);
        return Ok(());
    }
    if value.is_empty() || value.contains(|c: char| c.is_control() || "<>{}()".contains(c)) {
        return Err(format!("--{name} needs the name of a font, like \"Segoe UI\"."));
    }
    let Some(family) = value.split(',').map(|f| f.trim().trim_matches(['"', '\''])).find(|f| !is_generic(f))
    else {
        return Ok(());
    };
    if family.chars().count() > 100 {
        return Err("That font name is too long.".into());
    }
    let slot = if name == "font-sans" { &mut theme.font_sans } else { &mut theme.font_mono };
    *slot = family.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(())
}

/// Families that mean "whatever the system has", and Apple's own.
fn is_generic(family: &str) -> bool {
    const GENERIC: [&str; 11] = [
        "",
        "sans-serif",
        "serif",
        "monospace",
        "system-ui",
        "ui-sans-serif",
        "ui-serif",
        "ui-monospace",
        "ui-rounded",
        "-apple-system",
        "BlinkMacSystemFont",
    ];
    GENERIC.iter().any(|g| g.eq_ignore_ascii_case(family))
}

fn unused(line: usize, name: &str) -> Problem {
    Problem { line, text: format!("Companion doesn’t use {}.", quote(name)), kind: Kind::Warning }
}

/// The start of `text` on one line, safe to show.
fn quote(text: &str) -> Cow<'_, str> {
    const MAX: usize = 30;
    if text.len() <= MAX && !text.contains(char::is_control) {
        return text.into();
    }
    let mut short: String =
        text.chars().take(MAX).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    if text.chars().nth(MAX).is_some() {
        short.push('…');
    }
    short.into()
}

/// The text with comments and unusual white space turned into plain spaces. Every byte keeps its place.
struct Clean {
    text: String,
    /// Line of a comment that never ends.
    open_comment: Option<usize>,
}

impl Clean {
    fn new(css: &str) -> Self {
        let bytes = css.as_bytes();
        let mut text = String::with_capacity(css.len());
        let mut open_comment = None;
        let mut copied = 0;
        let mut i = 0;
        if css.starts_with('\u{feff}') {
            text.push_str("   ");
            (copied, i) = (3, 3);
        }
        while let Some(c) = css[i..].chars().next() {
            let next = i + c.len_utf8();
            let end = if bytes[i..].starts_with(b"/*") {
                let end = css[i + 2..].find("*/").map(|n| i + 2 + n + 2);
                if end.is_none() {
                    open_comment = Some(line_at(css, i));
                }
                end.unwrap_or(css.len())
            } else if c.is_whitespace() && !c.is_ascii_whitespace() {
                next
            } else {
                i = skip(bytes, i).unwrap_or(next);
                continue;
            };
            text.push_str(&css[copied..i]);
            copied = end;
            text.extend(bytes[i..copied].iter().map(|b| if *b == b'\n' { '\n' } else { ' ' }));
            i = copied;
        }
        text.push_str(&css[copied..]);
        Self { text, open_comment }
    }
}

fn line_at(css: &str, at: usize) -> usize {
    1 + css[..at].bytes().filter(|b| *b == b'\n').count()
}

/// The end of an escaped quote, or of a string or unquoted `url()` that closes on the same line, that starts at `i`.
fn skip(bytes: &[u8], i: usize) -> Option<usize> {
    let rest = &bytes[i..];
    let (from, close, stops): (_, _, &[u8]) = match rest[0] {
        b'"' => (1, b'"', b"\n"),
        b'\'' => (1, b'\'', b"\n"),
        b'\\' if matches!(rest.get(1), Some(b'"' | b'\'' | b'\\')) => return Some(i + 2),
        b'u' | b'U' if rest.len() > 4 && rest[..4].eq_ignore_ascii_case(b"url(") => (4, b')', b"\n\"'("),
        _ => return None,
    };
    let mut at = from;
    loop {
        match *rest.get(at)? {
            b if b == close => return Some(i + at + 1),
            b if stops.contains(&b) => return None,
            b'\\' if rest.get(at + 1) != Some(&b'\n') => at += 2,
            _ => at += 1,
        }
    }
}

struct Token {
    dark: bool,
    line: usize,
    name: Range<usize>,
    value: Range<usize>,
}

/// A `:root` or `.dark` block.
struct Block {
    dark: bool,
    /// How many blocks are open where it starts, itself included.
    depth: usize,
    /// Where its `}` is.
    end: Option<usize>,
    /// Where its last item ends, if that has no `;`.
    unended: Option<usize>,
}

struct Scan {
    tokens: Vec<Token>,
    blocks: Vec<Block>,
    problems: Vec<Problem>,
    /// Blocks and item that are still open at the end of the text.
    open: usize,
    unended: bool,
}

#[derive(Clone, Copy)]
enum Place {
    /// Outside every block, or in `@layer`.
    Top,
    Tokens {
        dark: bool,
        block: usize,
    },
    Ignored,
}

struct Scanner<'a> {
    text: &'a str,
    stack: Vec<(Place, usize)>,
    /// Start and line of what is being read.
    item: Option<(usize, usize)>,
    out: Scan,
}

/// Goes through the text once, without recursion, so that no input is slow or too deep.
fn scan(clean: &Clean) -> Scan {
    let text = clean.text.as_str();
    let bytes = text.as_bytes();
    let out = Scan { tokens: vec![], blocks: vec![], problems: vec![], open: 0, unended: false };
    let mut s = Scanner { text, stack: vec![], item: None, out };
    let mut line = 1;
    let mut line_start = true;
    let mut i = 0;
    while i < bytes.len() {
        let next = bytes.get(i + 1);
        match bytes[i] {
            b'\n' => {
                line += 1;
                line_start = true;
            }
            b if b.is_ascii_whitespace() => {}
            b';' => {
                s.end_item(i);
            }
            b'{' => s.open(i, line),
            b'}' => s.close(i, line),
            b'*' if next == Some(&b'/') => {
                s.error(line, "This */ has no /* before it.");
                s.item = None;
                i += 1;
            }
            b => {
                if line_start && b == b'-' && next == Some(&b'-') {
                    s.end_line(i);
                }
                line_start = false;
                s.item.get_or_insert((i, line));
                i = skip(bytes, i).unwrap_or(i + 1);
                continue;
            }
        }
        i += 1;
    }
    s.out.unended = s.item.is_some();
    s.end_item(bytes.len());
    s.out.open = s.stack.len();
    if let Some(line) = clean.open_comment {
        s.error(line, "This comment has no */ at its end.");
    } else if let Some((_, line)) = s.stack.last() {
        s.error(*line, "The { on this line has no } after it.");
    }
    s.out
}

impl Scanner<'_> {
    fn error(&mut self, line: usize, text: impl Into<String>) {
        self.out.problems.push(Problem { line, text: text.into(), kind: Kind::Error });
    }

    fn place(&self) -> Place {
        self.stack.last().map_or(Place::Top, |(place, _)| *place)
    }

    /// Reads the item that stops before `at` and returns its own end.
    fn end_item(&mut self, at: usize) -> Option<usize> {
        let (start, line) = self.item.take()?;
        let item = self.text[start..at].trim_end();
        let end = start + item.len();
        let dark = match self.place() {
            Place::Ignored => return Some(end),
            _ if item.starts_with('@') => return Some(end),
            Place::Top => {
                self.error(line, format!("“{}” should be inside :root {{ }} or .dark {{ }}.", quote(item)));
                return Some(end);
            }
            Place::Tokens { dark, .. } => dark,
        };
        let is_name =
            |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
        let (name, value) = item.split_once(':').unwrap_or_default();
        let name = name.trim_end();
        if name.strip_prefix("--").is_some_and(is_name) {
            let value_start = end - value.trim_start().len();
            let name = start + 2..start + name.len();
            self.out.tokens.push(Token { dark, line, name, value: value_start..end });
        } else if is_name(name) && !is_ours(name.trim_start_matches('-')) {
            self.out.problems.push(unused(line, name));
        } else {
            self.error(line, format!("“{}” should look like --brand: #1f3fe0;", quote(item)));
        }
        Some(end)
    }

    /// A new `--name` at the start of a line ends an item that has no `;`, so that only one line is lost.
    fn end_line(&mut self, at: usize) {
        let (Some((start, line)), Place::Tokens { .. }) = (self.item, self.place()) else { return };
        if self.text[start..at].trim_end().ends_with(['(', ',']) {
            return;
        }
        let before = self.out.problems.len();
        self.end_item(at);
        if self.out.problems.len() == before {
            self.error(line, "A ; is missing at the end of this line.");
        }
    }

    fn open(&mut self, at: usize, line: usize) {
        let selector = self.item.map_or("", |(start, _)| self.text[start..at].trim_end());
        let dark = match selector {
            ":root" => Some(false),
            ".dark" => Some(true),
            _ => None,
        };
        let layer =
            selector.strip_prefix("@layer").is_some_and(|s| !s.starts_with(|c: char| !c.is_whitespace()));
        let place = match (self.place(), dark) {
            (Place::Ignored, _) => Place::Ignored,
            (_, Some(dark)) => {
                let depth = self.stack.len() + 1;
                self.out.blocks.push(Block { dark, depth, end: None, unended: None });
                Place::Tokens { dark, block: self.out.blocks.len() - 1 }
            }
            (Place::Top, None) if layer => Place::Top,
            (Place::Tokens { .. }, None) if selector.starts_with("--") => {
                self.end_item(at);
                Place::Ignored
            }
            _ => Place::Ignored,
        };
        self.item = None;
        self.stack.push((place, line));
    }

    fn close(&mut self, at: usize, line: usize) {
        let unended = self.end_item(at);
        match self.stack.pop() {
            Some((Place::Tokens { block, .. }, _)) => {
                self.out.blocks[block].end = Some(at);
                self.out.blocks[block].unended = unended;
            }
            Some(_) => {}
            None => self.error(line, "This } has no { before it."),
        }
    }
}

fn is_ours(name: &str) -> bool {
    is_shared(name) || crate::Tokens::default().get_mut(name).is_some()
}
