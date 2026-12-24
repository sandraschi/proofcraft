//! Just enough of Lean's spelling rules to colour a file: comments, strings, numbers,
//! keywords, the common tactics and `sorry`. Lean itself says what the text means;
//! this only helps the eye, one line at a time.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    Plain,
    Keyword,
    Tactic,
    Type,
    Comment,
    String,
    Number,
    Operator,
    /// `#eval`, `#check` and the like.
    Command,
    /// `sorry` and `admit`: a hole in the proof.
    Sorry,
}

/// A piece of a line: its bytes and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub bytes: Range<usize>,
    pub kind: Tok,
}

/// Splits one line. `depth` says how many `/-` comments are open where the line
/// starts; the second result is the same for the next line. The tokens cover the
/// whole line, in order, without gaps.
pub fn tokenize_line(line: &str, depth: u32) -> (Vec<Token>, u32) {
    let mut out = Out {
        tokens: Vec::new(),
        plain_from: 0,
    };
    let mut depth = depth;
    let mut at = 0;
    if depth > 0 {
        at = comment_end(line, 0, &mut depth);
        out.mark(0, at, Tok::Comment);
    }
    while at < line.len() {
        let rest = &line[at..];
        let Some(c) = rest.chars().next() else { break };
        let end = if rest.starts_with("--") {
            out.mark(at, line.len(), Tok::Comment);
            line.len()
        } else if rest.starts_with("/-") {
            depth = 1;
            let end = comment_end(line, at + 2, &mut depth);
            out.mark(at, end, Tok::Comment);
            end
        } else if c == '"' {
            let end = string_end(line, at);
            out.mark(at, end, Tok::String);
            end
        } else if c.is_ascii_digit() {
            let end = number_end(line, at);
            out.mark(at, end, Tok::Number);
            end
        } else if c == '#' && rest[1..].starts_with(char::is_alphabetic) {
            let end = word_end(line, at + 1);
            out.mark(at, end, Tok::Command);
            end
        } else if is_word_char(c) {
            let end = word_end(line, at);
            let kind = word_kind(&line[at..end]);
            if kind != Tok::Plain {
                out.mark(at, end, kind);
            }
            end
        } else if is_operator_char(c) {
            let end = operator_end(line, at);
            out.mark(at, end, Tok::Operator);
            end
        } else {
            at + c.len_utf8()
        };
        at = end;
    }
    out.plain_until(line.len());
    (out.tokens, depth)
}

const KEYWORDS: &[&str] = &[
    "theorem",
    "lemma",
    "def",
    "example",
    "abbrev",
    "instance",
    "structure",
    "class",
    "inductive",
    "where",
    "deriving",
    "namespace",
    "section",
    "end",
    "open",
    "import",
    "variable",
    "universe",
    "axiom",
    "opaque",
    "noncomputable",
    "private",
    "protected",
    "partial",
    "unsafe",
    "mutual",
    "macro",
    "syntax",
    "notation",
    "infix",
    "infixl",
    "infixr",
    "prefix",
    "postfix",
    "attribute",
    "set_option",
    "by",
    "fun",
    "λ",
    "have",
    "show",
    "from",
    "at",
    "with",
    "match",
    "do",
    "let",
    "in",
    "if",
    "then",
    "else",
    "for",
    "return",
    "calc",
    "suffices",
    "obtain",
    "using",
    "generalizing",
    "extends",
    "local",
    "scoped",
    "export",
    "termination_by",
    "decreasing_by",
    "omit",
    "include",
];

const TACTICS: &[&str] = &[
    "exact",
    "apply",
    "intro",
    "intros",
    "rintro",
    "rcases",
    "cases",
    "induction",
    "rw",
    "rwa",
    "simp",
    "simp_all",
    "simpa",
    "norm_num",
    "linarith",
    "nlinarith",
    "positivity",
    "ring",
    "ring_nf",
    "field_simp",
    "omega",
    "decide",
    "constructor",
    "refine",
    "use",
    "exists",
    "unfold",
    "specialize",
    "contradiction",
    "exfalso",
    "rfl",
    "trivial",
    "assumption",
    "aesop",
    "tauto",
    "gcongr",
    "push_cast",
    "norm_cast",
    "exact_mod_cast",
    "ext",
    "funext",
    "congr",
    "subst",
    "left",
    "right",
    "by_contra",
    "by_cases",
    "push_neg",
    "nth_rewrite",
    "conv",
    "change",
    "replace",
    "set",
    "choose",
    "split",
    "split_ifs",
    "interval_cases",
    "fin_cases",
    "bound",
    "grind",
    "polyrith",
    "abel",
    "group",
    "symm",
    "trans",
    "calc_step",
    "apply_fun",
    "native_decide",
    "infer_instance",
    "exact?",
    "apply?",
    "rw?",
    "simp?",
    "nlinarith!",
    "linarith!",
    "simp!",
    "field_simp!",
];

const TYPES: &[&str] = &[
    "Prop", "Type", "Sort", "Nat", "Int", "Real", "Rat", "Complex", "Bool", "True", "False",
    "String", "List", "Set", "Finset", "Fin", "ℕ", "ℤ", "ℝ", "ℚ", "ℂ",
];

struct Out {
    tokens: Vec<Token>,
    /// Everything from here up to the next marked piece is plain.
    plain_from: usize,
}

impl Out {
    fn plain_until(&mut self, end: usize) {
        if self.plain_from < end {
            self.tokens.push(Token {
                bytes: self.plain_from..end,
                kind: Tok::Plain,
            });
        }
        self.plain_from = self.plain_from.max(end);
    }

    fn mark(&mut self, start: usize, end: usize, kind: Tok) {
        if end <= start {
            return;
        }
        self.plain_until(start);
        self.tokens.push(Token {
            bytes: start..end,
            kind,
        });
        self.plain_from = end;
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_operator_char(c: char) -> bool {
    !c.is_whitespace()
        && !is_word_char(c)
        && !matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '⟨' | '⟩' | '"' | '\\'
        )
}

/// Where the comment that is open at `from` ends: after the `-/` that closes the last
/// open level, or at the end of the line.
fn comment_end(line: &str, from: usize, depth: &mut u32) -> usize {
    let mut at = from;
    while at < line.len() {
        let rest = &line[at..];
        if rest.starts_with("-/") {
            at += 2;
            *depth -= 1;
            if *depth == 0 {
                return at;
            }
        } else if rest.starts_with("/-") {
            at += 2;
            *depth += 1;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    line.len()
}

/// `from` is at the opening quote.
fn string_end(line: &str, from: usize) -> usize {
    let mut escaped = false;
    for (i, c) in line[from + 1..].char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return from + 1 + i + 1;
        }
    }
    line.len()
}

fn number_end(line: &str, from: usize) -> usize {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    let mut end = from + digits(&line[from..]);
    let rest = &line[end..];
    if rest.starts_with('.') && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
        end += 1 + digits(&rest[1..]);
    }
    end
}

/// A name: letters, digits, `_`, `'`, a `!` or `?` at its end, and dots between parts.
fn word_end(line: &str, from: usize) -> usize {
    let mut end = from;
    let mut chars = line[from..].chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let inside = is_word_char(c)
            || c == '\''
            || (c == '.' && next.is_some_and(is_word_char) && end > from);
        if !inside {
            if matches!(c, '!' | '?') && end > from {
                end += 1;
            }
            break;
        }
        end += c.len_utf8();
    }
    end
}

fn word_kind(word: &str) -> Tok {
    if word == "sorry" || word == "admit" {
        Tok::Sorry
    } else if KEYWORDS.contains(&word) {
        Tok::Keyword
    } else if TACTICS.contains(&word) {
        Tok::Tactic
    } else if TYPES.contains(&word) {
        Tok::Type
    } else {
        Tok::Plain
    }
}

/// Signs that stand together count as one piece, up to the start of a comment.
fn operator_end(line: &str, from: usize) -> usize {
    let mut end = from;
    for c in line[from..].chars() {
        let rest = &line[end..];
        if !is_operator_char(c)
            || (end > from && (rest.starts_with("--") || rest.starts_with("/-")))
        {
            break;
        }
        end += c.len_utf8();
    }
    end
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The pieces that are not plain, as text.
    fn marked(line: &str, depth: u32) -> (Vec<(&str, Tok)>, u32) {
        let (tokens, out) = tokenize_line(line, depth);
        let list = tokens
            .iter()
            .filter(|t| t.kind != Tok::Plain)
            .map(|t| (&line[t.bytes.clone()], t.kind))
            .collect();
        (list, out)
    }

    #[test]
    fn keywords_and_the_defining_sign_are_found() {
        let (m, depth) = marked("theorem t : True := by", 0);
        assert_eq!(
            m,
            vec![
                ("theorem", Tok::Keyword),
                (":", Tok::Operator),
                ("True", Tok::Type),
                (":=", Tok::Operator),
                ("by", Tok::Keyword),
            ]
        );
        assert_eq!(depth, 0);
    }

    #[test]
    fn a_word_that_only_contains_a_keyword_is_not_one() {
        let (m, _) = marked("theorems by_cases h.by' defs", 0);
        assert!(
            !m.iter().any(|(_, k)| *k == Tok::Keyword),
            "found a keyword in {m:?}"
        );
    }

    #[test]
    fn a_line_comment_runs_to_the_end_of_the_line() {
        let (m, depth) = marked("  exact h -- by the lemma", 0);
        assert_eq!(
            m,
            vec![("exact", Tok::Tactic), ("-- by the lemma", Tok::Comment)]
        );
        assert_eq!(depth, 0);
    }

    #[test]
    fn a_block_comment_runs_over_lines() {
        let (m1, d1) = marked("def a := 1 /- start", 0);
        assert_eq!(m1.last(), Some(&("/- start", Tok::Comment)));
        assert_eq!(d1, 1);
        let (m2, d2) = marked("theorem inside the comment", d1);
        assert_eq!(m2, vec![("theorem inside the comment", Tok::Comment)]);
        assert_eq!(d2, 1);
        let (m3, d3) = marked("end -/ def b := 2", d2);
        assert_eq!(m3[0], ("end -/", Tok::Comment));
        assert_eq!(m3[1], ("def", Tok::Keyword));
        assert_eq!(d3, 0);
    }

    #[test]
    fn block_comments_nest() {
        let (m, depth) = marked("/- a /- b -/ still -/ def", 0);
        assert_eq!(m[0], ("/- a /- b -/ still -/", Tok::Comment));
        assert_eq!(m[1], ("def", Tok::Keyword));
        assert_eq!(depth, 0);
        assert_eq!(marked("/- a /- b -/ still", 0).1, 1);
    }

    #[test]
    fn a_comment_sign_inside_a_string_is_text() {
        let (m, depth) = marked(r#"def s := "a -- b /- c" -- real"#, 0);
        assert!(m.contains(&(r#""a -- b /- c""#, Tok::String)));
        assert_eq!(m.last(), Some(&("-- real", Tok::Comment)));
        assert_eq!(depth, 0);
    }

    #[test]
    fn an_escaped_quote_does_not_end_the_string() {
        let (m, _) = marked(r#"def s := "a\"b" def"#, 0);
        assert!(m.contains(&(r#""a\"b""#, Tok::String)));
        assert_eq!(m.last(), Some(&("def", Tok::Keyword)));
    }

    #[test]
    fn sorry_and_admit_stand_out() {
        let (m, _) = marked("  sorry", 0);
        assert_eq!(m, vec![("sorry", Tok::Sorry)]);
        let (m, _) = marked("  admit", 0);
        assert_eq!(m, vec![("admit", Tok::Sorry)]);
        let (m, _) = marked("  sorry_free", 0);
        assert!(m.is_empty());
    }

    #[test]
    fn commands_that_start_with_a_hash_are_marked() {
        let (m, _) = marked("#eval 1 + 20", 0);
        assert_eq!(
            m,
            vec![
                ("#eval", Tok::Command),
                ("1", Tok::Number),
                ("+", Tok::Operator),
                ("20", Tok::Number),
            ]
        );
    }

    #[test]
    fn digits_inside_a_name_are_not_numbers() {
        let (m, _) = marked("h1 x₂ a2b 3.5", 0);
        assert_eq!(m, vec![("3.5", Tok::Number)]);
    }

    #[test]
    fn number_systems_and_symbols_are_marked() {
        let (m, _) = marked("∀ x : ℝ, x ≤ x", 0);
        assert_eq!(
            m,
            vec![
                ("∀", Tok::Operator),
                (":", Tok::Operator),
                ("ℝ", Tok::Type),
                (",", Tok::Operator),
                ("≤", Tok::Operator),
            ]
        );
    }

    #[test]
    fn the_tokens_cover_the_line_without_gaps() {
        let lines = [
            "theorem nesbitt (a b c : ℝ) (ha : 0 < a) : 3 / 2 ≤ a / (b + c) := by",
            "  rw [div_le_div_iff₀ (by positivity) (by positivity)] -- ok",
            "/- open",
            "\"unfinished string",
            "",
            "   ",
            "λ x ↦ ⟨x, rfl⟩ /- c -/ sorry",
        ];
        for line in lines {
            for depth in [0, 1] {
                let (tokens, _) = tokenize_line(line, depth);
                let mut at = 0;
                for t in &tokens {
                    assert_eq!(t.bytes.start, at, "gap or overlap in `{line}`");
                    assert!(t.bytes.end > t.bytes.start, "empty token in `{line}`");
                    assert!(line.is_char_boundary(t.bytes.end));
                    at = t.bytes.end;
                }
                assert_eq!(at, line.len(), "`{line}` is not covered to its end");
            }
        }
    }
}
