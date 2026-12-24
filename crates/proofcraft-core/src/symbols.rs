//! Typing mathematical symbols: `\and` followed by a space becomes `∧`.
//!
//! The names are the ones Lean users know from other editors. The table is our own
//! and holds the symbols that Lean proofs actually use, not every Unicode sign.

/// Name after the backslash, and the symbol it stands for.
pub const TABLE: &[(&str, &str)] = &[
    // logic
    ("and", "∧"),
    ("or", "∨"),
    ("not", "¬"),
    ("neg", "¬"),
    ("n", "¬"),
    ("to", "→"),
    ("r", "→"),
    ("->", "→"),
    ("imp", "→"),
    ("l", "←"),
    ("<-", "←"),
    ("gets", "←"),
    ("iff", "↔"),
    ("lr", "↔"),
    ("<->", "↔"),
    ("forall", "∀"),
    ("all", "∀"),
    ("fa", "∀"),
    ("exists", "∃"),
    ("ex", "∃"),
    ("top", "⊤"),
    ("bot", "⊥"),
    ("|-", "⊢"),
    ("vdash", "⊢"),
    ("goal", "⊢"),
    // comparing
    ("ne", "≠"),
    ("neq", "≠"),
    ("le", "≤"),
    ("leq", "≤"),
    ("<=", "≤"),
    ("ge", "≥"),
    ("geq", "≥"),
    (">=", "≥"),
    ("ll", "≪"),
    ("gg", "≫"),
    ("equiv", "≡"),
    ("approx", "≈"),
    ("sim", "∼"),
    ("simeq", "≃"),
    ("cong", "≅"),
    // sets
    ("in", "∈"),
    ("mem", "∈"),
    ("notin", "∉"),
    ("nin", "∉"),
    ("sub", "⊆"),
    ("subseteq", "⊆"),
    ("ssub", "⊂"),
    ("subset", "⊂"),
    ("supseteq", "⊇"),
    ("supset", "⊃"),
    ("cap", "∩"),
    ("inter", "∩"),
    ("cup", "∪"),
    ("union", "∪"),
    ("bigcap", "⋂"),
    ("bigcup", "⋃"),
    ("empty", "∅"),
    ("emptyset", "∅"),
    ("sqcap", "⊓"),
    ("inf", "⊓"),
    ("sqcup", "⊔"),
    ("sup", "⊔"),
    // number systems
    ("N", "ℕ"),
    ("nat", "ℕ"),
    ("Z", "ℤ"),
    ("int", "ℤ"),
    ("Q", "ℚ"),
    ("rat", "ℚ"),
    ("R", "ℝ"),
    ("real", "ℝ"),
    ("C", "ℂ"),
    ("complex", "ℂ"),
    // operations
    ("x", "×"),
    ("times", "×"),
    (".", "·"),
    ("cdot", "·"),
    ("o", "∘"),
    ("circ", "∘"),
    ("comp", "∘"),
    ("bu", "•"),
    ("smul", "•"),
    ("oplus", "⊕"),
    ("otimes", "⊗"),
    ("pm", "±"),
    ("sqrt", "√"),
    ("sum", "∑"),
    ("prod", "∏"),
    ("integral", "∫"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("infty", "∞"),
    ("oo", "∞"),
    ("|", "∣"),
    ("dvd", "∣"),
    ("mid", "∣"),
    ("||", "‖"),
    ("norm", "‖"),
    ("inv", "⁻¹"),
    ("-1", "⁻¹"),
    // functions and structure
    ("lam", "λ"),
    ("fun", "λ"),
    ("mapsto", "↦"),
    ("|->", "↦"),
    ("<", "⟨"),
    ("langle", "⟨"),
    (">", "⟩"),
    ("rangle", "⟩"),
    ("<<", "«"),
    (">>", "»"),
    ("lf", "⌊"),
    ("rf", "⌋"),
    ("lc", "⌈"),
    ("rc", "⌉"),
    ("t", "▸"),
    ("tr", "▸"),
    ("u", "↑"),
    ("up", "↑"),
    ("d", "↓"),
    ("down", "↓"),
    ("qed", "∎"),
    // Greek
    ("a", "α"),
    ("alpha", "α"),
    ("b", "β"),
    ("beta", "β"),
    ("g", "γ"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("e", "ε"),
    ("eps", "ε"),
    ("epsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("phi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
    ("ell", "ℓ"),
    // small digits and letters below and above the line
    ("0", "₀"),
    ("1", "₁"),
    ("2", "₂"),
    ("3", "₃"),
    ("4", "₄"),
    ("5", "₅"),
    ("6", "₆"),
    ("7", "₇"),
    ("8", "₈"),
    ("9", "₉"),
    ("_i", "ᵢ"),
    ("_j", "ⱼ"),
    ("_n", "ₙ"),
    ("^0", "⁰"),
    ("^1", "¹"),
    ("^2", "²"),
    ("^3", "³"),
    ("^n", "ⁿ"),
];

/// The symbol for a name, without the backslash.
pub fn lookup(name: &str) -> Option<&'static str> {
    TABLE.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// What to replace in a line. Columns count characters from 0, `end` excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expansion {
    /// Where the backslash stands.
    pub start: usize,
    /// Just after the name. The character that ended the name stays.
    pub end: usize,
    pub text: &'static str,
}

/// `before`: the line up to the cursor, right after a character was typed. If that
/// character ends a known `\name`, says what to put in its place.
pub fn expansion(before: &str) -> Option<Expansion> {
    let mut chars = before.chars();
    let last = chars.next_back()?;
    if !(last.is_whitespace() || matches!(last, ')' | ']' | '}' | ',')) {
        return None;
    }
    let head = chars.as_str();
    let slash = head.rfind('\\')?;
    let name = &head[slash + 1..];
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let text = lookup(name)?;
    let start = head[..slash].chars().count();
    Some(Expansion {
        start,
        end: start + 1 + name.chars().count(),
        text,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn got(before: &str) -> Option<(usize, usize, &'static str)> {
        expansion(before).map(|e| (e.start, e.end, e.text))
    }

    #[test]
    fn a_known_name_followed_by_a_space_is_replaced() {
        assert_eq!(got("a \\and "), Some((2, 6, "∧")));
    }

    #[test]
    fn a_closing_bracket_or_comma_also_ends_a_name() {
        assert_eq!(got("(x : \\R)"), Some((5, 7, "ℝ")));
        assert_eq!(got("[\\a]"), Some((1, 3, "α")));
        assert_eq!(got("{\\N}"), Some((1, 3, "ℕ")));
        assert_eq!(got("\\a,"), Some((0, 2, "α")));
    }

    #[test]
    fn nothing_happens_while_the_name_is_still_being_typed() {
        assert_eq!(got("a \\and"), None);
        assert_eq!(got("a \\an"), None);
    }

    #[test]
    fn an_unknown_name_is_left_alone() {
        assert_eq!(got("\\nosuchname "), None);
    }

    #[test]
    fn names_made_of_signs_work() {
        assert_eq!(got("a \\<= "), Some((2, 5, "≤")));
        assert_eq!(got("\\|- "), Some((0, 3, "⊢")));
        assert_eq!(got("p \\-> "), Some((2, 5, "→")));
        assert_eq!(got("\\< "), Some((0, 2, "⟨")));
    }

    #[test]
    fn a_digit_gives_a_subscript() {
        assert_eq!(got("div_le_iff\\0 "), Some((10, 12, "₀")));
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        assert_eq!(got("α ∧ \\R "), Some((4, 6, "ℝ")));
    }

    #[test]
    fn only_the_last_backslash_counts() {
        assert_eq!(got("\\and\\or "), Some((4, 7, "∨")));
    }

    #[test]
    fn a_name_cannot_contain_a_blank() {
        assert_eq!(got("\\and or "), None);
    }

    #[test]
    fn a_backslash_alone_is_left_alone() {
        assert_eq!(got("\\ "), None);
        assert_eq!(got("\\)"), None);
    }

    #[test]
    fn text_without_a_backslash_is_left_alone() {
        assert_eq!(got("and "), None);
        assert_eq!(got(""), None);
    }

    #[test]
    fn names_are_case_sensitive() {
        assert_eq!(lookup("pi"), Some("π"));
        assert_eq!(lookup("Pi"), Some("Π"));
        assert_eq!(lookup("PI"), None);
    }

    #[test]
    fn the_table_has_no_name_twice_and_no_blanks() {
        let mut seen = std::collections::HashSet::new();
        for (name, symbol) in TABLE {
            assert!(seen.insert(*name), "`{name}` is in the table twice");
            assert!(!name.is_empty() && !symbol.is_empty());
            assert!(
                !name.contains(char::is_whitespace) && !name.contains('\\'),
                "`{name}` could never be typed"
            );
            assert!(
                !name.ends_with([')', ']', '}', ',']),
                "`{name}` ends with a character that ends names"
            );
        }
    }

    #[test]
    fn the_symbols_lean_proofs_need_are_there() {
        let wanted = [
            ("and", "∧"),
            ("or", "∨"),
            ("not", "¬"),
            ("to", "→"),
            ("iff", "↔"),
            ("forall", "∀"),
            ("exists", "∃"),
            ("ne", "≠"),
            ("le", "≤"),
            ("ge", "≥"),
            ("in", "∈"),
            ("R", "ℝ"),
            ("N", "ℕ"),
            ("Z", "ℤ"),
            ("Q", "ℚ"),
            ("lam", "λ"),
            ("<", "⟨"),
            (">", "⟩"),
            ("|-", "⊢"),
            ("x", "×"),
            ("sum", "∑"),
            ("a", "α"),
        ];
        for (name, symbol) in wanted {
            assert_eq!(lookup(name), Some(symbol), "\\{name}");
        }
    }
}
