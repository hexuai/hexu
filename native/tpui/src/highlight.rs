//! Syntax colours for code blocks and file previews: `syntect` finds the tokens, and the palette
//! is the GitHub one the Paseo app uses.

use crate::theme::Palette;
use egui::{Color32, TextFormat, text::LayoutJob};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::str::FromStr;
use std::sync::{Mutex, MutexGuard, OnceLock};
use syntect::highlighting::{
    Color, HighlightState, Highlighter, RangedHighlightIterator, ScopeSelectors, StyleModifier,
    Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// Longer lines, as in minified code, stay plain: matching them takes too long.
const MAX_LINE: usize = 2_000;
/// Lines a grammar is prepared with.
const SAMPLE_LINES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Plain,
    Comment,
    Keyword,
    Text,
    /// Numbers, literals, operators, attributes and properties.
    Constant,
    Function,
    Class,
    Tag,
    Added,
    Removed,
}

impl Token {
    const ALL: [Self; 10] = [
        Self::Plain,
        Self::Comment,
        Self::Keyword,
        Self::Text,
        Self::Constant,
        Self::Function,
        Self::Class,
        Self::Tag,
        Self::Added,
        Self::Removed,
    ];

    pub const fn color(self, p: &Palette) -> Color32 {
        let (dark, light) = match self {
            Self::Plain => return p.foreground,
            // The palette's own colours, which are readable on every theme's surfaces.
            Self::Comment => return p.foreground_extra_muted,
            Self::Added => return p.diff_add_text,
            Self::Removed => return p.diff_del_text,
            Self::Keyword => (0xFF_7B_72, 0xCF_22_2E),
            Self::Text => (0xA5_D6_FF, 0x0A_30_69),
            Self::Constant => (0x79_C0_FF, 0x05_50_AE),
            Self::Function => (0xD2_A8_FF, 0x82_50_DF),
            Self::Class => (0xFF_A6_57, 0x95_38_00),
            Self::Tag => (0x7E_E7_87, 0x11_63_29),
        };
        let color: u32 = if p.dark { dark } else { light };
        let [_, r, g, b] = color.to_be_bytes();
        Color32::from_rgb(r, g, b)
    }
}

/// The token of each scope. The most specific match wins, and scopes left out are plain.
const SCOPES: &[(&str, Token)] = &[
    ("comment, meta.annotation, meta.preprocessor, meta.diff.range", Token::Comment),
    (
        "keyword, storage, variable.language, support.type.primitive, support.type.builtin",
        Token::Keyword,
    ),
    ("string, markup.underline.link", Token::Text),
    (
        "constant, keyword.operator, keyword.other.unit, storage.type.numeric, \
         entity.other.attribute-name, entity.other.pseudo-class, support.type.property-name, \
         support.variable.property, variable.object.property, variable.other.object.property, \
         variable.other.member, variable.other.property, markup.heading, \
         meta.mapping.key.json string",
        Token::Constant,
    ),
    // Operators that are words read as keywords.
    (
        "keyword.operator.word, keyword.operator.expression, keyword.operator.new, \
         keyword.operator.logical.python",
        Token::Keyword,
    ),
    (
        "entity.name.function, support.function, variable.function, entity.name.macro, \
         support.macro",
        Token::Function,
    ),
    (
        "entity.name.class, entity.name.struct, entity.name.enum, entity.name.trait, \
         entity.name.type, entity.name.impl, entity.name.interface, entity.name.union, \
         entity.name.table, entity.other.inherited-class, support.class, support.type",
        Token::Class,
    ),
    ("entity.name.tag, entity.name.tag support.class", Token::Tag),
    ("markup.inserted", Token::Added),
    ("markup.deleted", Token::Removed),
    // Colons and question marks in types, and code inside a string.
    (
        "keyword.operator.type.annotation, keyword.operator.optional, meta.interpolation, \
         meta.template.expression",
        Token::Plain,
    ),
];

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

/// A highlighter whose "colours" are indices into [`Token::ALL`].
fn highlighter() -> &'static Highlighter<'static> {
    static THEME: OnceLock<Theme> = OnceLock::new();
    static HIGHLIGHTER: OnceLock<Highlighter<'static>> = OnceLock::new();
    let index = |token: Token| Color {
        r: token as u8,
        g: 0,
        b: 0,
        a: 0,
    };
    let theme = THEME.get_or_init(|| Theme {
        settings: ThemeSettings {
            foreground: Some(index(Token::Plain)),
            ..Default::default()
        },
        scopes: SCOPES
            .iter()
            .filter_map(|(scope, token)| {
                Some(ThemeItem {
                    scope: ScopeSelectors::from_str(scope).ok()?,
                    style: StyleModifier {
                        foreground: Some(index(*token)),
                        ..Default::default()
                    },
                })
            })
            .collect(),
        ..Default::default()
    });
    HIGHLIGHTER.get_or_init(|| Highlighter::new(theme))
}

/// The grammar for a language name or a file extension.
fn find_syntax(lang: &str) -> Option<&'static SyntaxReference> {
    let trimmed = lang.trim();
    if trimmed.is_empty() {
        return None;
    }
    thread_local! {
        static CACHE: RefCell<HashMap<String, Option<&'static SyntaxReference>>> =
            RefCell::new(HashMap::new());
    }
    CACHE.with(|cache| {
        if let Some(&cached) = cache.borrow().get(trimmed) {
            return cached;
        }
        let lower = trimmed.to_ascii_lowercase();
        let token = match lower.as_str() {
            // Covers plain JavaScript and its JSX as well, in the same colours.
            "js" | "jsx" | "mjs" | "cjs" | "javascript" => "tsx",
            "python3" => "py",
            "shell" | "console" => "sh",
            "containerfile" => "dockerfile",
            "jsonc" | "json5" => "json",
            "golang" => "go",
            "csharp" => "cs",
            other => other,
        };
        let found = syntax_set().find_syntax_by_token(token);
        let mut map = cache.borrow_mut();
        if map.len() >= 128 {
            map.clear();
        }
        map.insert(trimmed.to_owned(), found);
        found
    })
}

/// The grammars in use, and the window that waits for one.
struct Grammars {
    ready: BTreeMap<&'static str, bool>,
    waiting: Option<egui::Context>,
}

fn grammars() -> MutexGuard<'static, Grammars> {
    static GRAMMARS: Mutex<Grammars> = Mutex::new(Grammars {
        ready: BTreeMap::new(),
        waiting: None,
    });
    GRAMMARS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether code in `lang` can be coloured without a pause. If not, `ctx` repaints once it can.
pub fn is_ready(lang: &str, code: &str, ctx: &egui::Context) -> bool {
    prepare(lang, code, Some(ctx))
}

/// Loads the grammar for `lang` unless that was done before, and returns whether it is loaded. The
/// first use of a grammar compiles its patterns, for up to 0.3 s. A thread does that by colouring
/// `code`.
pub fn prepare(lang: &str, code: &str, waiting: Option<&egui::Context>) -> bool {
    let Some(name) = find_syntax(lang).map(|syntax| syntax.name.as_str()) else {
        return true;
    };
    thread_local! {
        static READY_LOCAL: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
    }
    if READY_LOCAL.with(|set| set.borrow().contains(name)) {
        return true;
    }
    let mut list = grammars();
    let known = list.ready.get(name).copied();
    if known == Some(true) {
        drop(list);
        READY_LOCAL.with(|set| set.borrow_mut().insert(name));
        return true;
    }
    if let Some(ctx) = waiting {
        list.waiting = Some(ctx.clone());
    }
    if known == Some(false) {
        return false;
    }
    list.ready.insert(name, false);
    drop(list);
    // Only clone the lines that the warmup thread actually highlights.
    let sample_end = code
        .match_indices('\n')
        .nth(SAMPLE_LINES.saturating_sub(1))
        .map_or(code.len(), |(at, _)| at + 1);
    let (lang, sample) = (lang.to_owned(), code[..sample_end].to_owned());
    let spawned = std::thread::Builder::new()
        .name("paseo-grammar".into())
        .spawn(move || {
            crate::perf::lower_worker_thread_priority();
            if let Some(mut highlighter) = LineHighlighter::new(&lang) {
                for line in sample.lines().take(SAMPLE_LINES) {
                    highlighter.next_line(line);
                }
            }
            let mut list = grammars();
            list.ready.insert(name, true);
            let waiting = list.waiting.clone();
            drop(list);
            if let Some(ctx) = waiting {
                ctx.request_repaint();
            }
        });
    if spawned.is_err() {
        grammars().ready.insert(name, true);
    }
    false
}

/// A token and the bytes of its line that it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub token: Token,
}

/// Finds the tokens of one file or code block, line by line from the start.
#[derive(Clone, Debug)]
pub struct LineHighlighter {
    parse: ParseState,
    highlight: HighlightState,
    /// The grammar leaves the names of types plain.
    finds_types: bool,
    line: String,
}

impl LineHighlighter {
    /// `lang` is a language name, as after a code fence, or a file extension.
    pub fn new(lang: &str) -> Option<Self> {
        let syntax = find_syntax(lang)?;
        Some(Self {
            parse: ParseState::new(syntax),
            highlight: HighlightState::new(highlighter(), ScopeStack::new()),
            finds_types: matches!(
                syntax.name.as_str(),
                "Rust" | "C" | "C++" | "Swift" | "Kotlin" | "Zig"
            ),
            line: String::new(),
        })
    }

    /// The tokens of the next line, given without its line break. Plain text gets no span.
    pub fn next_line(&mut self, line: &str) -> Vec<Span> {
        if line.len() > MAX_LINE {
            return Vec::new();
        }
        self.line.clear();
        self.line.push_str(line);
        self.line.push('\n');
        let Ok(changes) = self.parse.parse_line(&self.line, syntax_set()) else {
            return Vec::new();
        };
        let mut spans: Vec<Span> = Vec::new();
        let tokens =
            RangedHighlightIterator::new(&mut self.highlight, &changes, &self.line, highlighter());
        for (style, _, range) in tokens {
            let range = range.start..range.end.min(line.len());
            let token = Token::ALL
                .get(usize::from(style.foreground.r))
                .copied()
                .unwrap_or(Token::Plain);
            if range.is_empty() {
                continue;
            }
            if token == Token::Plain {
                if self.finds_types {
                    add_types(line, range, &mut spans);
                }
                continue;
            }
            match spans.last_mut() {
                Some(last) if last.token == token && last.range.end == range.start => {
                    last.range.end = range.end;
                }
                _ => spans.push(Span { range, token }),
            }
        }
        spans
    }
}

/// Adds the words of a plain `range` that are spelled like the name of a type.
fn add_types(line: &str, range: Range<usize>, spans: &mut Vec<Span>) {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = range.start;
    while let Some(offset) = line[rest..range.end].find(is_word) {
        let start = rest + offset;
        let end = line[start..range.end]
            .find(|c| !is_word(c))
            .map_or(range.end, |len| start + len);
        rest = end;
        let word = &line[start..end];
        if word.starts_with(char::is_uppercase) && word.contains(char::is_lowercase) {
            spans.push(Span {
                range: start..end,
                token: Token::Class,
            });
        }
    }
}

/// Appends `line` to `job`, each span in its colour and the rest plain.
pub fn append_line(
    job: &mut LayoutJob,
    line: &str,
    spans: &[Span],
    format: &TextFormat,
    p: &Palette,
) {
    let mut append = |text: &str, token: Token| {
        if !text.is_empty() {
            let color = token.color(p);
            job.append(text, 0.0, TextFormat { color, ..format.clone() });
        }
    };
    let mut end = 0;
    for span in spans {
        append(&line[end..span.range.start], Token::Plain);
        append(&line[span.range.clone()], span.token);
        end = span.range.end;
    }
    append(&line[end..], Token::Plain);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ThemeKind, contrast};

    fn tokens(lang: &str, code: &str) -> Vec<(String, Token)> {
        let mut highlighter = LineHighlighter::new(lang).expect("a grammar");
        code.lines()
            .flat_map(|line| {
                let spans = highlighter.next_line(line);
                spans
                    .into_iter()
                    .map(|s| (line[s.range].to_owned(), s.token))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn token_of(lang: &str, code: &str, word: &str) -> Token {
        tokens(lang, code)
            .into_iter()
            .find(|(text, _)| text.contains(word))
            .map_or(Token::Plain, |(_, token)| token)
    }

    #[test]
    fn every_scope_selector_parses() {
        for (scope, _) in SCOPES {
            assert!(ScopeSelectors::from_str(scope).is_ok(), "{scope}");
        }
        for (i, token) in Token::ALL.iter().enumerate() {
            assert_eq!(*token as usize, i);
        }
    }

    #[test]
    fn code_gets_its_tokens() {
        let rust = "pub fn next(cart: &Cart) -> bool { cart.is_empty(\"a\", 3) } // done";
        assert_eq!(token_of("rust", rust, "pub"), Token::Keyword);
        assert_eq!(token_of("rust", rust, "next"), Token::Function);
        assert_eq!(token_of("rs", rust, "Cart"), Token::Class);
        assert_eq!(token_of("rs", rust, "\"a\""), Token::Text);
        assert_eq!(token_of("rs", rust, "3"), Token::Constant);
        assert_eq!(token_of("rs", rust, "done"), Token::Comment);
        assert_eq!(token_of("toml", "[package]\nname = \"a\" # b", "\"a\""), Token::Text);
        assert_eq!(token_of("json", "{\"key\": \"value\"}", "key"), Token::Constant);
        assert_eq!(token_of("json", "{\"key\": \"value\"}", "value"), Token::Text);
        assert_eq!(token_of("diff", "+new\n-old", "new"), Token::Added);
    }

    #[test]
    fn typescript_keeps_its_tokens_after_a_type() {
        let code = "export async function total(cart: Cart): number {\n  const n = 3;\n}";
        for (word, token) in [
            ("async", Token::Keyword),
            ("total", Token::Function),
            ("Cart", Token::Class),
            ("number", Token::Keyword),
            ("const", Token::Keyword),
            ("3", Token::Constant),
        ] {
            assert_eq!(token_of("ts", code, word), token, "{word}");
        }
        assert_eq!(token_of("js", "const a = <Foo bar=\"x\" />;", "Foo"), Token::Tag);
    }

    #[test]
    fn a_grammar_is_prepared_once_and_away_from_the_caller() {
        let ctx = egui::Context::default();
        assert!(is_ready("no such language", "a", &ctx));
        assert!(!is_ready("lua", "local a = 1", &ctx));
        let start = std::time::Instant::now();
        while !is_ready("lua", "", &ctx) {
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_comment_can_span_lines() {
        let spans = tokens("rust", "/* one\ntwo\n*/ let x = 1;");
        assert_eq!(spans[1], ("two".to_owned(), Token::Comment));
        assert!(spans.contains(&("let".to_owned(), Token::Keyword)));
    }

    #[test]
    fn spans_stay_inside_their_line() {
        let line = "let é = \"ü\"; // ünïcode Ébène";
        let mut highlighter = LineHighlighter::new("rust").expect("a grammar");
        let spans = highlighter.next_line(line);
        let mut job = LayoutJob::default();
        let p = Palette::for_theme(ThemeKind::PaseoDark);
        append_line(&mut job, line, &spans, &TextFormat::default(), &p);
        assert_eq!(job.text, line);
        assert!(highlighter.next_line(&"x".repeat(MAX_LINE + 1)).is_empty());
    }

    #[test]
    fn tokens_are_readable_in_every_theme() {
        for kind in ThemeKind::ALL {
            let p = Palette::for_theme(kind);
            for token in Token::ALL {
                let ratio = contrast(token.color(&p), p.surface1);
                assert!(ratio >= 4.5, "{kind:?} {token:?}: {ratio}");
            }
        }
    }
}
