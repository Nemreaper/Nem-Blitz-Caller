//! Chat prefix and the length-limited splitter.

/// Hard cap on one pasted WoW chat line, in bytes, prefix included.
pub const CHAT_LIMIT: usize = 255;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Prefix {
    #[default]
    Bg,
    Instance,
    Party,
    Raid,
    None,
}

impl Prefix {
    pub const ALL: [Prefix; 5] = [
        Prefix::Bg,
        Prefix::Instance,
        Prefix::Party,
        Prefix::Raid,
        Prefix::None,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Prefix::Bg => "/bg ",
            Prefix::Instance => "/i ",
            Prefix::Party => "/p ",
            Prefix::Raid => "/ra ",
            Prefix::None => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Prefix::Bg => "/bg",
            Prefix::Instance => "/i",
            Prefix::Party => "/p",
            Prefix::Raid => "/ra",
            Prefix::None => "none",
        }
    }

    pub fn next(self) -> Prefix {
        match self {
            Prefix::Bg => Prefix::Instance,
            Prefix::Instance => Prefix::Party,
            Prefix::Party => Prefix::Raid,
            Prefix::Raid => Prefix::None,
            Prefix::None => Prefix::Bg,
        }
    }
}

/// Forces text into WoW-safe ASCII: smart punctuation becomes plain ASCII,
/// `|` (WoW escape code) and any other non-ASCII or control character is dropped,
/// and runs of whitespace collapse to one space.
pub fn sanitize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = true;
    for c in text.chars() {
        let mapped: &str = match c {
            '\u{2014}' | '\u{2013}' | '\u{2212}' => "-",
            '\u{2018}' | '\u{2019}' | '\u{2032}' => "'",
            '\u{201C}' | '\u{201D}' => "\"",
            '\u{2026}' => "...",
            '\u{2192}' => "->",
            '\u{00D7}' => "x",
            '|' => "",
            c if c.is_whitespace() => " ",
            c if c.is_ascii() && !c.is_ascii_control() => {
                out.push(c);
                last_space = false;
                continue;
            }
            _ => "",
        };
        for m in mapped.chars() {
            if m == ' ' {
                if !last_space {
                    out.push(' ');
                }
                last_space = true;
            } else {
                out.push(m);
                last_space = false;
            }
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Splits text into sentences. A sentence ends at `.`, `!` or `?` followed by a space.
fn sentences(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..bytes.len() {
        let end_mark = matches!(bytes[i], b'.' | b'!' | b'?');
        if end_mark && bytes.get(i + 1) == Some(&b' ') {
            out.push(text[start..=i].trim());
            start = i + 1;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Turns one logical message into one or more chat lines, each starting with
/// the prefix and each at most `CHAT_LIMIT` bytes. Breaks at sentence boundaries
/// first, then at word boundaries. A single word longer than a whole line (never
/// produced by the app's own content) is hard-cut as a last resort so the limit
/// always holds.
pub fn split(text: &str, prefix: Prefix) -> Vec<String> {
    let clean = sanitize(text);
    let p = prefix.as_str();
    let budget = CHAT_LIMIT - p.len();
    if clean.is_empty() {
        return Vec::new();
    }
    if clean.len() <= budget {
        return vec![format!("{p}{clean}")];
    }

    // Units are whole sentences when they fit, otherwise the words of that sentence.
    let mut units: Vec<&str> = Vec::new();
    for s in sentences(&clean) {
        if s.len() <= budget {
            units.push(s);
        } else {
            for w in s.split(' ').filter(|w| !w.is_empty()) {
                if w.len() <= budget {
                    units.push(w);
                } else {
                    let mut rest = w;
                    while rest.len() > budget {
                        let (a, b) = rest.split_at(budget);
                        units.push(a);
                        rest = b;
                    }
                    if !rest.is_empty() {
                        units.push(rest);
                    }
                }
            }
        }
    }

    let mut lines = Vec::new();
    let mut cur = String::new();
    for u in units {
        if cur.is_empty() {
            cur.push_str(u);
        } else if cur.len() + 1 + u.len() <= budget {
            cur.push(' ');
            cur.push_str(u);
        } else {
            lines.push(format!("{p}{cur}"));
            cur.clear();
            cur.push_str(u);
        }
    }
    if !cur.is_empty() {
        lines.push(format!("{p}{cur}"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_one_line() {
        assert_eq!(split("Hello team.", Prefix::Bg), vec!["/bg Hello team."]);
        assert_eq!(split("Hello", Prefix::None), vec!["Hello"]);
    }

    #[test]
    fn empty_text_gives_no_lines() {
        assert!(split("   ", Prefix::Bg).is_empty());
        assert!(split("|", Prefix::Bg).is_empty());
    }

    #[test]
    fn sanitize_strips_pipes_and_smart_chars() {
        assert_eq!(
            sanitize("a \u{2014} b|c \u{201C}x\u{201D} it\u{2019}s"),
            "a - bc \"x\" it's"
        );
        assert_eq!(sanitize("caf\u{e9}  ok"), "caf ok");
    }

    #[test]
    fn splits_at_sentence_boundary() {
        let a = "A".repeat(120);
        let b = "B".repeat(120);
        let c = "C".repeat(40);
        let text = format!("{a} one. {b} two! {c} three?");
        let lines = split(&text, Prefix::Bg);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], format!("/bg {a} one. {b} two!"));
        assert_eq!(lines[1], format!("/bg {c} three?"));
        for l in &lines {
            assert!(l.len() <= CHAT_LIMIT);
        }
    }

    #[test]
    fn splits_long_sentence_at_word_boundary() {
        let words: Vec<String> = (0..80).map(|i| format!("word{i}")).collect();
        let text = words.join(" ");
        let lines = split(&text, Prefix::Raid);
        assert!(lines.len() >= 2);
        let mut rebuilt = Vec::new();
        for l in &lines {
            assert!(l.len() <= CHAT_LIMIT, "{} bytes", l.len());
            let body = l.strip_prefix("/ra ").unwrap();
            assert!(!body.starts_with(' ') && !body.ends_with(' '));
            rebuilt.extend(body.split(' ').map(str::to_string));
        }
        assert_eq!(rebuilt, words, "no word may be cut or lost");
    }

    #[test]
    fn exact_limit_fits() {
        let body = "x".repeat(CHAT_LIMIT - 4);
        let lines = split(&body, Prefix::Bg);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), CHAT_LIMIT);
    }

    #[test]
    fn giant_word_is_hard_cut_within_limit() {
        let body = "y".repeat(600);
        for l in split(&body, Prefix::Bg) {
            assert!(l.len() <= CHAT_LIMIT);
        }
    }

    #[test]
    fn every_prefix_respects_limit() {
        let text = "Go go go. ".repeat(60);
        for p in Prefix::ALL {
            for l in split(&text, p) {
                assert!(l.len() <= CHAT_LIMIT);
                assert!(l.starts_with(p.as_str()));
            }
        }
    }
}
