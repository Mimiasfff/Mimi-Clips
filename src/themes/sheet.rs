use std::ops::Range;

pub const LARGEST: usize = 512 * 1024;
const MOST_RULES: usize = 5000;
const MOST_NOTES: usize = 300;
const DEEPEST: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub author: String,
    pub text: String,
    pub version: String,
    pub link: String,
    pub post: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub name: String,
    pub value: String,
    pub strong: bool,
    pub line: usize,
    pub whole: Range<usize>,
    pub at: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub who: Vec<String>,
    pub sets: Vec<Set>,
    pub line: usize,
    pub head: Range<usize>,
    pub body: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub about: About,
    pub rules: Vec<Rule>,
    pub faces: Vec<Rule>,
    pub quiet: Vec<Range<usize>>,
    pub notes: Vec<Note>,
}

fn string_end(b: &[u8], start: usize) -> usize {
    let quote = b[start];
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'\n' => return i,
            c if c == quote => return i + 1,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

fn bare_url(b: &[u8], i: usize) -> Option<usize> {
    let open = b.get(i..i + 4).filter(|w| w.eq_ignore_ascii_case(b"url("))?.len() + i;
    let first = b[open..].iter().position(|c| !c.is_ascii_whitespace())? + open;
    if matches!(b[first], b'"' | b'\'') {
        return None;
    }
    b[first..].iter().position(|c| matches!(c, b')' | b'\n')).map(|n| first + n)
}

fn without_remarks(text: &str) -> (String, Vec<Range<usize>>, bool) {
    let mut b = text.as_bytes().to_vec();
    let mut quiet = Vec::new();
    let (mut i, mut open) = (0, false);
    while i < b.len() {
        let end = match (b[i], b.get(i + 1)) {
            (b'"' | b'\'', _) => {
                i = string_end(&b, i);
                continue;
            }
            (b'/', Some(b'*')) => {
                let close = b[i + 2..].windows(2).position(|w| w == b"*/");
                open |= close.is_none();
                close.map_or(b.len(), |n| i + n + 4)
            }
            (b'/', Some(b'/')) => b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n),
            (b'u' | b'U', _) => {
                i = bare_url(&b, i).unwrap_or(i + 1);
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        for c in &mut b[i..end] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
        quiet.push(i..end);
        i = end;
    }
    (String::from_utf8(b).unwrap_or_default(), quiet, open)
}

fn tidy(words: &str, most: usize) -> String {
    let flat = words.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}'))
        .take(most)
        .collect()
}

#[derive(Default)]
struct Head {
    at: Range<usize>,
    free: Vec<String>,
    fields: Vec<(String, String)>,
}

fn head(text: &str, quiet: &[Range<usize>]) -> Option<Head> {
    quiet.iter().take(40).filter(|r| text[(*r).clone()].starts_with("/*")).find_map(|at| {
        let mut head = Head { at: at.clone(), ..Default::default() };
        for line in text[at.clone()].trim_start_matches('/').trim_end_matches('/').lines().take(200) {
            let line = line.trim().trim_start_matches('*').trim_end_matches('*').trim();
            if let Some(field) = line.strip_prefix('@') {
                let (name, value) = field.split_once(char::is_whitespace).unwrap_or((field, ""));
                head.fields.push((name.to_ascii_lowercase(), value.trim().replace("\\@", "@")));
            } else if line.is_empty() {
                continue;
            } else if let Some((_, value)) = head.fields.last_mut() {
                value.push(' ');
                value.push_str(&line.replace("\\@", "@"));
            } else {
                head.free.push(line.into());
            }
        }
        head.fields.iter().any(|(n, _)| n == "name").then_some(head)
    })
}

fn about(text: &str, quiet: &[Range<usize>]) -> About {
    let found = head(text, quiet).unwrap_or_default().fields;
    let get = |names: &[&str], most| {
        let hit = names.iter().find_map(|n| found.iter().find(|(f, v)| f == n && !v.trim().is_empty()));
        hit.map_or(String::new(), |(_, v)| tidy(v, most))
    };
    let link = get(&["website", "source", "authorlink", "link"], 300);
    About {
        name: get(&["name"], 60),
        author: get(&["author"], 60),
        text: get(&["description"], 300),
        version: get(&["version"], 20),
        link: if link.starts_with("https://") { link } else { String::new() },
        post: get(&["post"], 40),
    }
}

fn short(words: &str) -> String {
    let flat = tidy(words, 41);
    if flat.chars().count() > 40 { format!("{}…", flat.chars().take(39).collect::<String>()) } else { flat }
}

fn is_name(words: &str) -> bool {
    !words.is_empty() && words.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn next_set(value: &str) -> Option<usize> {
    let b = value.as_bytes();
    let (mut i, mut deep) = (0, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                i = string_end(b, i);
                continue;
            }
            b'(' => deep += 1,
            b')' => deep = deep.saturating_sub(1),
            b'\n' if deep == 0 => {
                let rest = value[i + 1..].trim_start();
                if rest.split_once(':').is_some_and(|(name, _)| is_name(name.trim_end())) {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub fn parts(value: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let b = value.as_bytes();
    let (mut out, mut from, mut i, mut deep) = (Vec::new(), 0, 0, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => {
                i = string_end(b, i);
                continue;
            }
            b'(' => deep += 1,
            b')' => deep = deep.saturating_sub(1),
            c if deep == 0 && c.is_ascii() && at(c as char) => {
                out.push(value[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(value[from..].trim());
    out.retain(|p| !p.is_empty());
    out
}

pub fn is_everything(who: &str) -> bool {
    matches!(
        who,
        ":root"
            | "html"
            | "*"
            | ".theme-dark"
            | ".theme-darker"
            | ".theme-midnight"
            | ".visual-refresh"
            | ".visual-refresh.theme-dark"
            | ".visual-refresh .theme-dark"
            | ":root.theme-dark"
            | "html.theme-dark"
    )
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    lines: Vec<usize>,
    out: Sheet,
}

impl Reader<'_> {
    fn line(&self, at: usize) -> usize {
        self.lines.partition_point(|start| *start <= at)
    }

    fn note(&mut self, at: usize, text: impl Into<String>) {
        if self.out.notes.len() < MOST_NOTES {
            let line = self.line(at);
            self.out.notes.push(Note { line, text: text.into() });
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip(&mut self, also: &[u8]) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace() || also.contains(&c)) {
            self.at += 1;
        }
    }

    fn upto(&self, stops: &[u8]) -> usize {
        let b = self.text.as_bytes();
        let (mut i, mut deep) = (self.at, 0usize);
        while i < b.len() {
            match b[i] {
                b'"' | b'\'' => {
                    i = string_end(b, i);
                    continue;
                }
                b'\\' => i += 1,
                c @ (b'{' | b'}') if stops.contains(&c) => return i,
                b'(' | b'[' => deep += 1,
                b')' | b']' => deep = deep.saturating_sub(1),
                c if deep == 0 && stops.contains(&c) => return i,
                _ => {}
            }
            i += 1;
        }
        b.len()
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    fn leave_out(&mut self) {
        let mut deep = 1;
        while deep > 0 {
            let stop = self.upto(b"{}");
            self.at = (stop + 1).min(self.text.len());
            match self.byte(stop) {
                Some(b'{') => deep += 1,
                Some(_) => deep -= 1,
                None => return,
            }
        }
    }

    fn rules(&mut self, deep: usize) {
        loop {
            self.skip(b";");
            let from = self.at;
            match self.peek() {
                None => return,
                Some(b'}') => {
                    self.at += 1;
                    if deep > 0 {
                        return;
                    }
                    self.note(from, "There's a } too many here.");
                    continue;
                }
                Some(b'@') => {
                    self.at_rule(deep);
                    continue;
                }
                _ => {}
            }
            let stop = self.upto(b"{};");
            if self.byte(stop) != Some(b'{') {
                let words = short(&self.text[from..stop]);
                self.note(from, format!("“{words}” isn't inside of {{ }} braces, so it does nothing."));
                self.at = if self.byte(stop) == Some(b'}') { stop } else { (stop + 1).min(self.text.len()) };
                continue;
            }
            let who = names(&self.text[from..stop]);
            self.at = stop + 1;
            self.body(who, from..stop, deep, false);
        }
    }

    fn at_rule(&mut self, deep: usize) {
        let from = self.at;
        let stop = self.upto(b"{};");
        let head = self.text[from..stop].trim().to_ascii_lowercase();
        let block = self.byte(stop) == Some(b'{');
        self.at = if self.byte(stop) == Some(b'}') { stop } else { (stop + 1).min(self.text.len()) };
        let word = head.split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or_default();
        match (word, block) {
            ("@font-face", true) => self.body(vec![word.into()], from..stop, deep, true),
            ("@layer" | "@supports" | "@container", true) if deep < DEEPEST => self.rules(deep + 1),
            ("@media", true) if deep < DEEPEST && !head.contains(['(', ':']) && !head.contains("print") => self.rules(deep + 1),
            ("@charset" | "@layer", false) => {}
            ("@import", _) => {
                self.note(from, "Themes can't load other files with @import. Add the link under Online instead.");
                if block {
                    self.leave_out();
                }
            }
            _ => {
                self.note(from, format!("MimiClip leaves out {}.", short(word)));
                if block {
                    self.leave_out();
                }
            }
        }
    }

    fn body(&mut self, who: Vec<String>, head: Range<usize>, deep: usize, face: bool) {
        let start = self.at;
        let (mut sets, mut inner, mut end) = (Vec::new(), Vec::new(), None);
        while end.is_none() {
            self.skip(b";");
            let from = self.at;
            match self.peek() {
                None => {
                    self.note(head.start, "The { here is never closed with a }.");
                    end = Some(self.at);
                }
                Some(b'}') => {
                    end = Some(self.at);
                    self.at += 1;
                }
                _ => {
                    let stop = self.upto(b"{};");
                    if self.byte(stop) == Some(b'{') {
                        self.at = stop + 1;
                        let words = self.text[from..stop].trim();
                        if face || deep >= DEEPEST || words.starts_with('@') || self.out.rules.len() + inner.len() >= MOST_RULES {
                            self.note(from, format!("MimiClip leaves out “{}”.", short(words)));
                            self.leave_out();
                        } else {
                            let before = self.out.rules.len();
                            self.body(inside(&who, words), from..stop, deep + 1, false);
                            inner.extend(self.out.rules.drain(before..));
                        }
                    } else {
                        self.at = stop;
                        self.sets(from, stop, &mut sets);
                    }
                }
            }
        }
        let rule = Rule { who, sets, line: self.line(head.start), head, body: start..end.unwrap_or(start) };
        if face {
            self.out.faces.push(rule);
        } else if self.out.rules.len() < MOST_RULES {
            self.out.rules.push(rule);
            self.out.rules.extend(inner);
        }
    }

    fn sets(&mut self, from: usize, stop: usize, out: &mut Vec<Set>) {
        let text = self.text;
        let mut from = from;
        while from < stop {
            let whole = &text[from..stop];
            let Some(colon) = whole.find(':').filter(|n| is_name(whole[..*n].trim())) else {
                self.note(from, format!("“{}” isn't “name: value”.", short(whole)));
                return;
            };
            let after = from + colon + 1;
            let cut = next_set(&text[after..stop]).map(|n| after + n);
            let end = cut.unwrap_or(stop);
            if cut.is_some() {
                self.note(from, "A ; is missing at the end of this line.");
            }
            let raw = &text[after..end];
            let start = after + raw.len() - raw.trim_start().len();
            let value = raw.trim();
            let plain = value.rsplit_once('!').filter(|(_, w)| w.trim().eq_ignore_ascii_case("important")).map(|(v, _)| v.trim_end());
            let name = whole[..colon].trim().to_ascii_lowercase();
            let (strong, value) = (plain.is_some(), plain.unwrap_or(value));
            if value.is_empty() {
                self.note(from, format!("“{}” has no value.", short(&name)));
            } else {
                let at = start..start + value.len();
                out.push(Set { name, value: value.into(), strong, line: self.line(from), whole: from..start + raw.trim().len(), at });
            }
            from = end + text[end..stop].len() - text[end..stop].trim_start().len();
        }
    }
}

fn names(head: &str) -> Vec<String> {
    parts(head, |c| c == ',').into_iter().map(|w| w.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase()).collect()
}

fn inside(parents: &[String], words: &str) -> Vec<String> {
    let inner = names(words);
    let joined = parents.iter().take(20).flat_map(|p| {
        inner.iter().take(20).map(move |w| if w.contains('&') { w.replace('&', p) } else { format!("{p} {w}") }).collect::<Vec<_>>()
    });
    joined.map(|w| w.chars().take(200).collect()).collect()
}

pub fn read(text: &str) -> Sheet {
    if text.len() > LARGEST {
        return Sheet { notes: vec![Note { line: 1, text: "This file is too big for a theme.".into() }], ..Default::default() };
    }
    let (plain, quiet, open) = without_remarks(text);
    let lines = std::iter::once(0).chain(plain.bytes().enumerate().filter(|(_, c)| *c == b'\n').map(|(i, _)| i + 1)).collect();
    let mut r = Reader { text: &plain, at: 0, lines, out: Sheet { about: about(text, &quiet), ..Default::default() } };
    if open {
        let at = quiet.last().map_or(0, |q| q.start);
        r.note(at, "The /* here is never closed with a */.");
    }
    r.rules(0);
    let mut out = r.out;
    out.quiet = quiet;
    out
}

impl Sheet {
    pub fn vars(&self) -> impl Iterator<Item = &Set> {
        let all = self.rules.iter().filter(|r| r.who.iter().any(|w| is_everything(w)));
        all.flat_map(|r| &r.sets).filter(|s| s.name.starts_with("--"))
    }

    fn last(&self, who: &str, name: &str) -> Option<&Set> {
        self.rules.iter().rev().filter(|r| r.who.iter().any(|w| w == who)).find_map(|r| r.sets.iter().rev().find(|s| s.name == name))
    }

    pub fn value(&self, who: &str, name: &str) -> Option<&str> {
        self.last(who, name).map(|s| s.value.as_str())
    }
}

pub fn with(text: &str, who: &str, name: &str, value: &str) -> String {
    let sheet = read(text);
    if let Some(set) = sheet.last(who, name) {
        return format!("{}{value}{}", &text[..set.at.start], &text[set.at.end..]);
    }
    let line = format!("  {name}: {value};\n");
    let Some(rule) = sheet.rules.iter().rev().find(|r| r.who.iter().any(|w| w == who)) else {
        let gap = if text.is_empty() || text.ends_with("\n\n") {
            ""
        } else if text.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        return format!("{text}{gap}{who} {{\n{line}}}\n");
    };
    let (plain, ..) = without_remarks(text);
    let body = &plain[rule.body.clone()];
    let used = rule.body.start + body.trim_end().len();
    let stop = if body.trim_end().is_empty() || body.trim_end().ends_with([';', '}']) { "" } else { ";" };
    let rest = &text[used..rule.body.end];
    let (kept, gap) = match rest.rfind('\n') {
        Some(n) => (&rest[..n], "\n"),
        None => (rest.trim_end(), "\n"),
    };
    format!("{}{stop}{kept}{gap}{line}{}", &text[..used], &text[rule.body.end..])
}

pub fn with_about(text: &str, field: &str, value: &str) -> String {
    let value = tidy(value, 300).replace("*/", "* /");
    let quiet = without_remarks(text).1;
    let known = head(text, &quiet);
    let new = known.is_none();
    let mut head = known.unwrap_or_default();
    if new && field != "name" {
        head.fields.push(("name".into(), "My theme".into()));
    }
    match head.fields.iter_mut().find(|(n, _)| n == field) {
        Some((_, old)) if *old == value => return text.to_string(),
        Some((_, old)) => *old = value,
        None if value.is_empty() => return text.to_string(),
        None => head.fields.push((field.into(), value)),
    }
    head.fields.retain(|(n, v)| n == "name" || !v.is_empty());
    let free = head.free.iter().map(|l| format!(" * {l}\n"));
    let lines: String = free.chain(head.fields.iter().map(|(n, v)| format!(" * @{n} {v}\n"))).collect();
    let gap = if new && !text.is_empty() { "\n\n" } else { "" };
    let end = if new && text.is_empty() { "\n" } else { gap };
    format!("{}/**\n{lines} */{end}{}", &text[..head.at.start], &text[head.at.end..])
}

pub fn without(text: &str, who: &str, name: &str) -> String {
    let mut text = text.to_string();
    while let Some(set) = read(&text).last(who, name).cloned() {
        let mut end = set.whole.end;
        let rest = &text[end..];
        let gap = rest.len() - rest.trim_start().len();
        if rest[gap..].starts_with(';') {
            end += gap + 1;
        }
        let start = text[..set.whole.start].rfind('\n').filter(|n| text[*n + 1..set.whole.start].trim().is_empty());
        let after = text[end..].find('\n').filter(|n| text[end..end + n].trim().is_empty());
        let (from, to) = match (start, after) {
            (Some(s), Some(n)) => (s + 1, end + n + 1),
            _ => (set.whole.start, end),
        };
        text.replace_range(from..to, "");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEON: &str = "/**\n * @name Neon Night\n * @author mimi\n * @description Bright pink\n *   on black\n * @version 1.2\n \
                        * @website https://example.com/neon\n */\n:root {\n  --background: #0b0b12;\n  --accent: #ff7ab6 !important;\n}\n\
                        button.main:hover, .card { border-radius: 4px; color : RED }\n";

    #[test]
    fn a_theme_file_comes_apart() {
        let s = read(NEON);
        assert_eq!(s.notes, vec![]);
        assert_eq!((s.about.name.as_str(), s.about.author.as_str(), s.about.version.as_str()), ("Neon Night", "mimi", "1.2"));
        assert_eq!((s.about.text.as_str(), s.about.link.as_str()), ("Bright pink on black", "https://example.com/neon"));
        let vars: Vec<(&str, &str, bool, usize)> = s.vars().map(|v| (v.name.as_str(), v.value.as_str(), v.strong, v.line)).collect();
        assert_eq!(vars, [("--background", "#0b0b12", false, 10), ("--accent", "#ff7ab6", true, 11)]);
        assert_eq!(s.rules[1].who, ["button.main:hover", ".card"]);
        assert_eq!(
            s.rules[1].sets.iter().map(|x| (x.name.as_str(), x.value.as_str())).collect::<Vec<_>>(),
            [("border-radius", "4px"), ("color", "RED")]
        );
        for set in s.rules.iter().flat_map(|r| &r.sets) {
            assert_eq!(&NEON[set.at.clone()], set.value);
        }
    }

    #[test]
    fn mistakes_are_named_and_the_rest_still_works() {
        let lines = |text: &str| read(text).notes.into_iter().map(|n| (n.line, n.text)).collect::<Vec<_>>();
        let missing = ":root {\n  --a: #fff\n  --b: #000;\n}";
        assert_eq!(read(missing).vars().map(|v| v.value.clone()).collect::<Vec<_>>(), ["#fff", "#000"]);
        assert_eq!(lines(missing), [(2, "A ; is missing at the end of this line.".to_string())]);
        assert_eq!(lines(":root {\n --a: 1;")[0].0, 1);
        assert!(lines(":root { --a: 1; } }")[0].1.contains("too many"));
        assert!(lines("--a: #fff;")[0].1.contains("isn't inside of"));
        assert!(lines(":root { hello }")[0].1.contains("name: value"));
        assert!(lines(":root { --a: ; }")[0].1.contains("no value"));
        assert!(lines(":root { --a: 1 } /* never")[0].1.contains("never closed"));
        assert!(lines("@import url(\"https://a.b/c.css\");\n:root{--a:1}")[0].1.contains("Online"));
        let odd = read("@keyframes x { from { a: b } to { c: d } } :root { --a: 1 }");
        assert_eq!((odd.vars().count(), odd.notes.len()), (1, 1));
    }

    #[test]
    fn remarks_and_strings_dont_confuse_it() {
        let s = read(":root{--a:url(https://x.y/a.png);/* --b: 2; } */--c:\"/* no */ ; }\";// --d: 4;\n--e:5}");
        let vars: Vec<(&str, &str)> = s.vars().map(|v| (v.name.as_str(), v.value.as_str())).collect();
        assert_eq!(vars, [("--a", "url(https://x.y/a.png)"), ("--c", "\"/* no */ ; }\""), ("--e", "5")]);
        assert_eq!(s.quiet.len(), 2);
        assert_eq!(read("/* ä ö 漢 */:root{--ä:1;--b:2}").vars().count(), 1);
    }

    #[test]
    fn rules_can_be_inside_of_rules() {
        let s = read("button { color: red; &:hover { color: blue } &.main, .x { color: pink } }\n@layer a { .card { color: tan } }");
        let who: Vec<Vec<String>> = s.rules.iter().map(|r| r.who.clone()).collect();
        assert_eq!(who, [vec!["button"], vec!["button:hover"], vec!["button.main", "button .x"], vec![".card"]]);
        let deep = "a{".repeat(4000);
        assert!(!read(&deep).notes.is_empty(), "it doesn't get lost in a deep file");
        assert!(read(&"&:hover{".repeat(500)).rules.len() < 20);
    }

    #[test]
    fn values_can_be_changed_added_and_taken_out() {
        let done = with(NEON, ":root", "--accent", "#00ff00");
        assert!(done.contains("--accent: #00ff00 !important;") && done.len() == NEON.len());
        let more = with(NEON, ":root", "--text", "#fff");
        assert!(more.contains("  --accent: #ff7ab6 !important;\n  --text: #fff;\n}\n"), "{more}");
        assert_eq!(read(&more).value(":root", "--text"), Some("#fff"));
        assert_eq!(without(&more, ":root", "--text"), NEON);
        let new = with("", ":root", "--accent", "red");
        assert_eq!(new, ":root {\n  --accent: red;\n}\n");
        assert_eq!(with(&new, "body", "color", "red"), format!("{new}\nbody {{\n  color: red;\n}}\n"));
        for tight in [":root{--a:1}", ":root{ --a:1 /* } */ }", ":root{}", ":root{\n}", ":root {\n  --a: 1\n}\n", ":root{--a:1;}"] {
            let more = with(tight, ":root", "--b", "2");
            let s = read(&more);
            assert_eq!((s.value(":root", "--b"), s.notes.len()), (Some("2"), 0), "{tight:?} -> {more:?}");
            assert_eq!(s.value(":root", "--a"), read(tight).value(":root", "--a"), "{more:?}");
            assert_eq!(read(&without(&more, ":root", "--b")).value(":root", "--b"), None);
        }
        let twice = ":root{--a:1;--a:2}\n:root{--a:3}";
        assert_eq!(read(&with(twice, ":root", "--a", "9")).value(":root", "--a"), Some("9"));
        assert_eq!(read(&without(twice, ":root", "--a")).vars().count(), 0);
    }

    #[test]
    fn the_name_and_author_can_be_changed() {
        let done = with_about(NEON, "name", "Neon */ Day");
        assert!(done.starts_with("/**\n * @name Neon * / Day\n * @author mimi\n * @description Bright pink on black\n"), "{done}");
        assert_eq!(done[done.find(":root").unwrap()..], NEON[NEON.find(":root").unwrap()..]);
        assert_eq!(with_about(NEON, "author", "mimi"), NEON);
        assert_eq!(read(&with_about(NEON, "author", "")).about.author, "");
        assert_eq!(with_about("a { b: c }", "name", "X"), "/**\n * @name X\n */\n\na { b: c }");
        assert_eq!(with_about("", "author", "me"), "/**\n * @name My theme\n * @author me\n */\n");
        assert_eq!(with_about("/* hi */ /** @name A */b{}", "version", "2"), "/* hi */ /**\n * @name A\n * @version 2\n */b{}");
        assert_eq!(with_about("/* thanks\n * @name A\n */", "name", "B"), "/**\n * thanks\n * @name B\n */");
        let at = with_about("", "name", "@me");
        assert_eq!((read(&at).about.name.as_str(), with_about(&at, "name", "@me") == at), ("@me", true));
    }

    #[test]
    fn odd_files_never_break_it() {
        let bits = [
            "{",
            "}",
            "(",
            ")",
            "\"",
            "'",
            "/*",
            "*/",
            "//",
            ";",
            ":",
            "@",
            "@font-face",
            "url(",
            "&",
            "\\",
            "\n",
            "é",
            "--a",
            "!",
            " ",
            ",",
            ":root",
        ];
        let mut seed = 7u32;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..(seed % 24) {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                text.push_str(bits[(seed >> 16) as usize % bits.len()]);
            }
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let s = read(&text);
            for set in s.rules.iter().chain(&s.faces).flat_map(|r| &r.sets) {
                assert_eq!(text.get(set.at.clone()).map(str::len), Some(set.value.len()), "{text:?}");
            }
            let more = with(&text, ":root", "--zz", "1");
            let _ = without(&more, ":root", "--zz");
            let named = with_about(&text, "name", "Zz");
            assert_eq!(read(&named).about.name, "Zz", "{text:?}");
        }
        assert!(read(&"x".repeat(LARGEST + 1)).notes[0].text.contains("too big"));
    }

    #[test]
    fn a_big_file_is_read_quickly() {
        let text = format!("/* @name x */\n{}", ".card { background: linear-gradient(#fff, #000) } /* a */\n".repeat(8000));
        let start = std::time::Instant::now();
        assert_eq!(read(&text).rules.len(), MOST_RULES);
        assert!(start.elapsed().as_millis() < 1500, "{:?}", start.elapsed());
    }
}
