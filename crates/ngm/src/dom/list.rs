//! List items' markers: what each `list-style-type` draws for a number,
//! as Chromium has it (CSS Counter Styles' predefined styles).

/// What a list item's marker is: text, or a shape drawn as one.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Text(String),
    Shape(Shape),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Disc,
    Circle,
    Square,
}

/// The marker `ty` (a `list-style-type`) gives item number `n`; None for
/// `none`. A string is itself; the numbered styles end in ". ".
pub fn mark(ty: &str, n: i64) -> Result<Option<Mark>, String> {
    let ty = ty.trim();
    if let Some(t) = super::generated::only_strings(ty) {
        return Ok(Some(Mark::Text(t)));
    }
    match ty.to_ascii_lowercase().as_str() {
        "none" => Ok(None),
        "disc" => Ok(Some(Mark::Shape(Shape::Disc))),
        "circle" => Ok(Some(Mark::Shape(Shape::Circle))),
        "square" => Ok(Some(Mark::Shape(Shape::Square))),
        other => match numbered(other, n) {
            Some(s) => Ok(Some(Mark::Text(format!("{s}. ")))),
            None => Err(format!("ngm can't draw `list-style-type: {other}` markers yet; it draws disc, circle, square, decimal, decimal-leading-zero, roman, alpha, latin, lower-greek and strings")),
        },
    }
}

/// `n` in counter style `ty`, as `counter()` writes it (no suffix; the
/// bullets as characters).
pub fn represent(ty: &str, n: i64) -> Result<String, String> {
    let ty = ty.trim().to_ascii_lowercase();
    match ty.as_str() {
        "none" => Ok(String::new()),
        "disc" => Ok("\u{2022}".into()),
        "circle" => Ok("\u{25e6}".into()),
        "square" => Ok("\u{25aa}".into()),
        "disclosure-open" => Ok("\u{25be}".into()),
        "disclosure-closed" => Ok("\u{25b8}".into()),
        other => numbered(other, n).ok_or_else(|| {
            format!("ngm can't write counters in the `{other}` style yet; it writes decimal, decimal-leading-zero, roman, alpha, latin, lower-greek, disc, circle, square and none")
        }),
    }
}

/// `n` in a numbered style; None for a style ngm doesn't have.
fn numbered(ty: &str, n: i64) -> Option<String> {
    Some(match ty {
        "decimal" => n.to_string(),
        "decimal-leading-zero" => {
            if (-9..=9).contains(&n) {
                format!("{}0{}", if n < 0 { "-" } else { "" }, n.abs())
            } else {
                n.to_string()
            }
        }
        "lower-roman" => roman(n).map_or_else(|| n.to_string(), |r| r.to_lowercase()),
        "upper-roman" => roman(n).unwrap_or_else(|| n.to_string()),
        "lower-alpha" | "lower-latin" => alphabetic(n, &LATIN).map_or_else(|| n.to_string(), |a| a.to_lowercase()),
        "upper-alpha" | "upper-latin" => alphabetic(n, &LATIN).unwrap_or_else(|| n.to_string()),
        "lower-greek" => alphabetic(n, &GREEK).unwrap_or_else(|| n.to_string()),
        _ => return None,
    })
}

const LATIN: [char; 26] = [
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z',
];
const GREEK: [char; 24] = ['α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ', 'τ', 'υ', 'φ', 'χ', 'ψ', 'ω'];

/// `n` in Roman numerals, for 1 to 3999 (the styles' range).
fn roman(n: i64) -> Option<String> {
    if !(1..=3999).contains(&n) {
        return None;
    }
    const VALUES: [(i64, &str); 13] =
        [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut n = n;
    let mut out = String::new();
    for (v, s) in VALUES {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    Some(out)
}

/// `n` counted in `letters` as the alphabetic system does (a, …, z, aa,
/// ab…), from 1.
fn alphabetic(n: i64, letters: &[char]) -> Option<String> {
    if n < 1 {
        return None;
    }
    let k = letters.len() as i64;
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(letters[(n % k) as usize]);
        n /= k;
    }
    Some(out.into_iter().rev().collect())
}

/// A shape marker's geometry, from the rounded ascent `a` of its font
/// (measured in Chromium): the bullet's side, and its top from the top of
/// the marker's box (the baseline less the ascent).
pub fn bullet(a: i64) -> (i64, i64) {
    let two_thirds = a * 2 / 3;
    ((two_thirds + 1) / 2, 3 * (a - two_thirds) / 2)
}

/// How far an outside shape marker's box starts before the list item's
/// border box; the bullet is 1px into it.
pub fn outside_offset(a: i64) -> i64 {
    a * 2 / 3 + 8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(ty: &str, n: i64) -> String {
        match mark(ty, n).unwrap() {
            Some(Mark::Text(t)) => t,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn counter_styles() {
        assert_eq!(text("decimal", 7), "7. ");
        assert_eq!(text("decimal", -2), "-2. ");
        assert_eq!(text("decimal-leading-zero", 3), "03. ");
        assert_eq!(text("decimal-leading-zero", -3), "-03. ");
        assert_eq!(text("decimal-leading-zero", 12), "12. ");
        assert_eq!(text("lower-roman", 1994), "mcmxciv. ");
        assert_eq!(text("upper-roman", 4), "IV. ");
        assert_eq!(text("upper-roman", 4000), "4000. ");
        assert_eq!(text("lower-alpha", 1), "a. ");
        assert_eq!(text("lower-alpha", 27), "aa. ");
        assert_eq!(text("upper-latin", 52), "AZ. ");
        assert_eq!(text("lower-alpha", 0), "0. ");
        assert_eq!(text("lower-greek", 3), "γ. ");
        assert_eq!(text("\"→ \"", 3), "→ ");
        assert_eq!(mark("disc", 1).unwrap(), Some(Mark::Shape(Shape::Disc)));
        assert_eq!(mark("none", 1).unwrap(), None);
        assert!(mark("armenian", 1).is_err());
    }

    #[test]
    fn bullets_as_chromium_draws_them() {
        // Arial at 16, 20, 13 and 32px: ascents 14, 18, 12, 29.
        assert_eq!(bullet(14), (5, 7));
        assert_eq!(bullet(18), (6, 9));
        assert_eq!(bullet(12), (4, 6));
        assert_eq!(bullet(29), (10, 15));
        assert_eq!(outside_offset(14), 17);
    }
}
