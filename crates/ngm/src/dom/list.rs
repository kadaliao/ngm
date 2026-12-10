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
/// `none`. A string is itself; the numbered styles end in their suffix.
/// A name no style has is decimal, as in Chromium, unless `custom` (the
/// page's `@counter-style` rules) defines it.
pub fn mark(ty: &str, n: i64, custom: &[String]) -> Result<Option<Mark>, String> {
    let ty = ty.trim();
    if let Some(t) = super::generated::only_strings(ty) {
        return Ok(Some(Mark::Text(t)));
    }
    match ty.to_ascii_lowercase().as_str() {
        "none" => Ok(None),
        "disc" => Ok(Some(Mark::Shape(Shape::Disc))),
        "circle" => Ok(Some(Mark::Shape(Shape::Circle))),
        "square" => Ok(Some(Mark::Shape(Shape::Square))),
        "disclosure-open" | "disclosure-closed" => Err(format!("ngm can't draw `list-style-type: {ty}` markers yet")),
        other => match numbered(other, n) {
            Some(s) => Ok(Some(Mark::Text(format!("{s}{}", suffix(other))))),
            None => {
                undefined(ty, custom)?;
                Ok(Some(Mark::Text(format!("{n}. "))))
            }
        },
    }
}

/// `n` in counter style `ty`, as `counter()` writes it (no suffix; the
/// bullets as characters).
pub fn represent(ty: &str, n: i64, custom: &[String]) -> Result<String, String> {
    let name = ty.trim();
    let ty = name.to_ascii_lowercase();
    match ty.as_str() {
        "none" => Ok(String::new()),
        "disc" => Ok("\u{2022}".into()),
        "circle" => Ok("\u{25e6}".into()),
        "square" => Ok("\u{25a0}".into()),
        "disclosure-open" => Ok("\u{25be}".into()),
        "disclosure-closed" => Ok("\u{25b8}".into()),
        other => match numbered(other, n) {
            Some(s) => Ok(s),
            None => {
                undefined(name, custom)?;
                Ok(n.to_string())
            }
        },
    }
}

/// A counter style that isn't predefined: one the page defines
/// (`@counter-style`, which ngm doesn't draw) is an error; any other name
/// is decimal, as Chromium has it.
fn undefined(name: &str, custom: &[String]) -> Result<(), String> {
    match custom.iter().any(|c| c == name) {
        true => Err(format!("ngm can't draw counter styles from `@counter-style` yet (`{name}`)")),
        false => Ok(()),
    }
}

/// What a numbered style's markers end in: CSS Counter Styles' `suffix`.
fn suffix(ty: &str) -> &'static str {
    match ty {
        "cjk-decimal" | "cjk-earthly-branch" | "cjk-heavenly-stem" | "hiragana" | "hiragana-iroha" | "katakana" | "katakana-iroha" | "japanese-informal" | "japanese-formal"
        | "simp-chinese-informal" | "simp-chinese-formal" | "trad-chinese-informal" | "trad-chinese-formal" | "cjk-ideographic" => "\u{3001}",
        "korean-hangul-formal" | "korean-hanja-informal" | "korean-hanja-formal" => ", ",
        "ethiopic-numeric" => "/ ",
        "ethiopic-halehame" | "ethiopic-halehame-am" | "ethiopic-halehame-ti-er" => "\u{1366} ",
        _ => ". ",
    }
}

/// `n` in a numbered style (CSS Counter Styles' predefined ones, as
/// Chromium defines them); None for a style ngm doesn't have. Out of a
/// style's range, its fallback: cjk-decimal for the CJK ones, else decimal.
fn numbered(ty: &str, n: i64) -> Option<String> {
    let cjk_decimal = || numeric(n, &digits("〇一二三四五六七八九")).filter(|_| n >= 0).unwrap_or_else(|| n.to_string());
    Some(match ty {
        "arabic-indic" => numeric(n, &digits("٠١٢٣٤٥٦٧٨٩"))?,
        "bengali" => numeric(n, &digits("০১২৩৪৫৬৭৮৯"))?,
        "cambodian" | "khmer" => numeric(n, &digits("០១២៣៤៥៦៧៨៩"))?,
        "cjk-decimal" => cjk_decimal(),
        "devanagari" => numeric(n, &digits("०१२३४५६७८९"))?,
        "gujarati" => numeric(n, &digits("૦૧૨૩૪૫૬૭૮૯"))?,
        "gurmukhi" => numeric(n, &digits("੦੧੨੩੪੫੬੭੮੯"))?,
        "kannada" => numeric(n, &digits("೦೧೨೩೪೫೬೭೮೯"))?,
        "lao" => numeric(n, &digits("໐໑໒໓໔໕໖໗໘໙"))?,
        "malayalam" => numeric(n, &digits("൦൧൨൩൪൫൬൭൮൯"))?,
        "mongolian" => numeric(n, &digits("᠐᠑᠒᠓᠔᠕᠖᠗᠘᠙"))?,
        "myanmar" => numeric(n, &digits("၀၁၂၃၄၅၆၇၈၉"))?,
        "oriya" => numeric(n, &digits("୦୧୨୩୪୫୬୭୮୯"))?,
        "persian" => numeric(n, &digits("۰۱۲۳۴۵۶۷۸۹"))?,
        "tamil" => numeric(n, &digits("௦௧௨௩௪௫௬௭௮௯"))?,
        "telugu" => numeric(n, &digits("౦౧౨౩౪౫౬౭౮౯"))?,
        "thai" => numeric(n, &digits("๐๑๒๓๔๕๖๗๘๙"))?,
        "tibetan" => numeric(n, &digits("༠༡༢༣༤༥༦༧༨༩"))?,
        "hiragana" => alphabetic(n, &digits("あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをん")).unwrap_or_else(|| n.to_string()),
        "hiragana-iroha" => alphabetic(n, &digits("いろはにほへとちりぬるをわかよたれそつねならむうゐのおくやまけふこえてあさきゆめみしゑひもせす")).unwrap_or_else(|| n.to_string()),
        "katakana" => alphabetic(n, &digits("アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヰヱヲン")).unwrap_or_else(|| n.to_string()),
        "katakana-iroha" => alphabetic(n, &digits("イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス")).unwrap_or_else(|| n.to_string()),
        "cjk-earthly-branch" => digits("子丑寅卯辰巳午未申酉戌亥").get((n - 1) as usize).filter(|_| n >= 1).map_or_else(cjk_decimal, |c| c.to_string()),
        "cjk-heavenly-stem" => digits("甲乙丙丁戊己庚辛壬癸").get((n - 1) as usize).filter(|_| n >= 1).map_or_else(cjk_decimal, |c| c.to_string()),
        "georgian" => additive(n, 19999, &GEORGIAN).unwrap_or_else(|| n.to_string()),
        "armenian" | "upper-armenian" => armenian(n, 0x531).unwrap_or_else(|| n.to_string()),
        "lower-armenian" => armenian(n, 0x561).unwrap_or_else(|| n.to_string()),
        "hebrew" => hebrew(n).unwrap_or_else(|| n.to_string()),
        "ethiopic-numeric" => ethiopic(n).unwrap_or_else(|| n.to_string()),
        "ethiopic-halehame" => alphabetic(n, &digits("ሀለሐመሠረሰቀበተኀነአከወዐዘየደገጠጰጸፀፈፐ")).unwrap_or_else(|| n.to_string()),
        "ethiopic-halehame-am" => alphabetic(n, &digits("ሀለሐመሠረሰሸቀበተቸኀነኘአከኸወዐዘዠየደጀገጠጨጰጸፀፈፐ")).unwrap_or_else(|| n.to_string()),
        "ethiopic-halehame-ti-er" => alphabetic(n, &digits("ሀለሐመረሰሸቀቐበተቸነኘአከኸወዐዘዠየደጀገጠጨጰጸፈፐ")).unwrap_or_else(|| n.to_string()),
        "japanese-informal" => japanese(n, &JAPANESE_INFORMAL).unwrap_or_else(cjk_decimal),
        "japanese-formal" => japanese(n, &JAPANESE_FORMAL).unwrap_or_else(cjk_decimal),
        "simp-chinese-informal" => cjk(n, &SIMP_INFORMAL).unwrap_or_else(cjk_decimal),
        "simp-chinese-formal" => cjk(n, &SIMP_FORMAL).unwrap_or_else(cjk_decimal),
        "trad-chinese-informal" | "cjk-ideographic" => cjk(n, &TRAD_INFORMAL).unwrap_or_else(cjk_decimal),
        "trad-chinese-formal" => cjk(n, &TRAD_FORMAL).unwrap_or_else(cjk_decimal),
        "korean-hangul-formal" => cjk(n, &HANGUL_FORMAL).unwrap_or_else(cjk_decimal),
        "korean-hanja-informal" => cjk(n, &HANJA_INFORMAL).unwrap_or_else(cjk_decimal),
        "korean-hanja-formal" => cjk(n, &HANJA_FORMAL).unwrap_or_else(cjk_decimal),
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

fn digits(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// `n` in the numeric system with `symbols` as its digits; a negative
/// number after a hyphen-minus.
fn numeric(n: i64, symbols: &[char]) -> Option<String> {
    let k = symbols.len() as u64;
    let mut v = n.unsigned_abs();
    let mut out = Vec::new();
    loop {
        out.push(symbols[(v % k) as usize]);
        v /= k;
        if v == 0 {
            break;
        }
    }
    if n < 0 {
        out.push('-');
    }
    Some(out.into_iter().rev().collect())
}

/// `n` in an additive system (from 1 to `max`): the largest weights that
/// fit, as many times as they fit, in order.
fn additive(n: i64, max: i64, weights: &[(i64, &str)]) -> Option<String> {
    if !(1..=max).contains(&n) {
        return None;
    }
    let mut v = n;
    let mut out = String::new();
    for &(w, s) in weights {
        while v >= w {
            out.push_str(s);
            v -= w;
        }
    }
    (v == 0).then_some(out)
}

const GEORGIAN: [(i64, &str); 37] = [
    (10000, "ჵ"), (9000, "ჰ"), (8000, "ჯ"), (7000, "ჴ"), (6000, "ხ"), (5000, "ჭ"), (4000, "წ"), (3000, "ძ"), (2000, "ც"), (1000, "ჩ"),
    (900, "შ"), (800, "ყ"), (700, "ღ"), (600, "ქ"), (500, "ფ"), (400, "ჳ"), (300, "ტ"), (200, "ს"), (100, "რ"),
    (90, "ჟ"), (80, "პ"), (70, "ო"), (60, "ჲ"), (50, "ნ"), (40, "მ"), (30, "ლ"), (20, "კ"), (10, "ი"),
    (9, "თ"), (8, "ჱ"), (7, "ზ"), (6, "ვ"), (5, "ე"), (4, "დ"), (3, "გ"), (2, "ბ"), (1, "ა"),
];

/// Armenian numerals, 1 to 99999999 as Chromium goes: a letter for
/// each digit but 0, the letters for 1–9, 10–90, 100–900 and 1000–9000
/// in a row from `first` (Ա, or ա); the ten-thousands, written the same
/// way, before them with a circumflex (U+0302) on each letter.
fn armenian(n: i64, first: u32) -> Option<String> {
    if !(1..=99_999_999).contains(&n) {
        return None;
    }
    let mut out = String::new();
    for (part, high) in [(n / 10000, true), (n % 10000, false)] {
        for (place, unit) in [(3u32, 1000), (2, 100), (1, 10), (0, 1)] {
            let d = (part / unit % 10) as u32;
            if d > 0 {
                out.push(char::from_u32(first + place * 9 + d - 1)?);
                if high {
                    out.push('\u{302}');
                }
            }
        }
    }
    Some(out)
}

/// Hebrew numerals from 0 to 999999, as Chromium writes them: below a
/// thousand, ת for each 400, then ק, ר or ש, the tens' letter and the
/// ones' (15 and 16 as ט and ו or ז); a thousand and up, the thousands
/// so, a geresh (U+05F3), then the rest. 0 is אפס.
fn hebrew(n: i64) -> Option<String> {
    fn under_1000(n: i64, out: &mut String) {
        const TENS: [char; 9] = ['י', 'כ', 'ל', 'מ', 'נ', 'ס', 'ע', 'פ', 'צ'];
        const ONES: [char; 9] = ['א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט'];
        for _ in 0..n / 400 {
            out.push('ת');
        }
        let h = n % 400 / 100;
        if h > 0 {
            out.push(['ק', 'ר', 'ש'][h as usize - 1]);
        }
        match n % 100 {
            r @ (15 | 16) => {
                out.push('ט');
                out.push(ONES[(r - 10) as usize]);
            }
            r => {
                if r >= 10 {
                    out.push(TENS[(r / 10) as usize - 1]);
                }
                if r % 10 > 0 {
                    out.push(ONES[(r % 10) as usize - 1]);
                }
            }
        }
    }
    if !(0..=999_999).contains(&n) {
        return None;
    }
    if n == 0 {
        return Some("אפס".into());
    }
    let mut out = String::new();
    if n >= 1000 {
        under_1000(n / 1000, &mut out);
        out.push('\u{5f3}');
    }
    under_1000(n % 1000, &mut out);
    Some(out)
}

/// Ethiopic numerals (CSS Counter Styles' algorithm), from 1: the number
/// in groups of two digits, each written with the tens' and the ones'
/// characters (none for a group of 0, or of 1 where it is an odd one or
/// the first of several), an odd group followed by ፻ (unless 0), an even one but
/// the last by ፼.
fn ethiopic(n: i64) -> Option<String> {
    const ONES: [char; 9] = ['፩', '፪', '፫', '፬', '፭', '፮', '፯', '፰', '፱'];
    const TENS: [char; 9] = ['፲', '፳', '፴', '፵', '፶', '፷', '፸', '፹', '፺'];
    if n < 1 {
        return None;
    }
    let mut groups = Vec::new();
    let mut rest = n;
    while rest > 0 {
        groups.push(rest % 100);
        rest /= 100;
    }
    let mut out = String::new();
    for (g, &v) in groups.iter().enumerate().rev() {
        let odd = g % 2 == 1;
        if !(v == 0 || v == 1 && (g > 0 && g + 1 == groups.len() || odd)) {
            if v >= 10 {
                out.push(TENS[(v / 10) as usize - 1]);
            }
            if v % 10 > 0 {
                out.push(ONES[(v % 10) as usize - 1]);
            }
        }
        if odd && v != 0 {
            out.push('፻');
        } else if !odd && g > 0 {
            out.push('፼');
        }
    }
    Some(out)
}

/// Japanese numbers from -9999 to 9999, additive as Chromium defines
/// them: the thousands, hundreds and tens each one character with its
/// digit before it, which a 1 doesn't have in the informal style.
fn japanese(n: i64, t: &Japanese) -> Option<String> {
    if n == 0 {
        return Some(t.zero.to_string());
    }
    if n.abs() > 9999 {
        return None;
    }
    let mut out = String::new();
    if n < 0 {
        out.push_str("マイナス");
    }
    let v = n.abs();
    for (place, unit) in [(2usize, 1000), (1, 100), (0, 10)] {
        let d = (v / unit % 10) as usize;
        if d > 0 {
            if d > 1 || t.one_before_markers {
                out.push(t.digits[d]);
            }
            out.push(t.markers[place]);
        }
    }
    if v % 10 > 0 {
        out.push(t.digits[(v % 10) as usize]);
    }
    Some(out)
}

struct Japanese {
    zero: char,
    digits: [char; 10],
    markers: [char; 3],
    one_before_markers: bool,
}

const JAPANESE_INFORMAL: Japanese = Japanese { zero: '〇', digits: ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'], markers: ['十', '百', '千'], one_before_markers: false };
const JAPANESE_FORMAL: Japanese = Japanese { zero: '零', digits: ['零', '壱', '弐', '参', '四', '伍', '六', '七', '八', '九'], markers: ['拾', '百', '阡'], one_before_markers: true };

#[derive(PartialEq)]
enum Lang {
    Chinese,
    Korean,
}

/// The characters of a Chinese or Korean longhand style.
struct Cjk {
    lang: Lang,
    informal: bool,
    digits: [char; 10],
    /// Tens, hundreds, thousands.
    markers: [char; 3],
    /// 10^4, 10^8, 10^12.
    groups: [&'static str; 3],
    negative: &'static str,
}

const SIMP_INFORMAL: Cjk = Cjk { lang: Lang::Chinese, informal: true, digits: ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'], markers: ['十', '百', '千'], groups: ["万", "亿", "万亿"], negative: "负" };
const SIMP_FORMAL: Cjk = Cjk { lang: Lang::Chinese, informal: false, digits: ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'], markers: ['拾', '佰', '仟'], groups: ["万", "亿", "万亿"], negative: "负" };
const TRAD_INFORMAL: Cjk = Cjk { lang: Lang::Chinese, informal: true, digits: ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'], markers: ['十', '百', '千'], groups: ["萬", "億", "兆"], negative: "負" };
const TRAD_FORMAL: Cjk = Cjk { lang: Lang::Chinese, informal: false, digits: ['零', '壹', '貳', '參', '肆', '伍', '陸', '柒', '捌', '玖'], markers: ['拾', '佰', '仟'], groups: ["萬", "億", "兆"], negative: "負" };
const HANGUL_FORMAL: Cjk = Cjk { lang: Lang::Korean, informal: false, digits: ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'], markers: ['십', '백', '천'], groups: ["만", "억", "조"], negative: "마이너스 " };
const HANJA_INFORMAL: Cjk = Cjk { lang: Lang::Korean, informal: true, digits: ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'], markers: ['十', '百', '千'], groups: ["萬", "億", "兆"], negative: "마이너스 " };
const HANJA_FORMAL: Cjk = Cjk { lang: Lang::Korean, informal: false, digits: ['零', '壹', '貳', '參', '四', '五', '六', '七', '八', '九'], markers: ['拾', '百', '仟'], groups: ["萬", "億", "兆"], negative: "마이너스 " };

/// A Chinese or Korean longhand number, as CSS Counter Styles' extended
/// algorithm writes it (Chromium's range: all of an int): groups of four
/// digits, each digit but the group's ones followed by its marker, each
/// group but the ones by its marker. Chinese informal styles drop the 1
/// of a group from 10 to 19 (十一, not 一十一); Chinese styles drop a
/// group's trailing zeros and write each run of zeros as one 零; Korean
/// ones drop zeros, informal ones the 1 before a marker, and put a space
/// between groups.
fn cjk(n: i64, t: &Cjk) -> Option<String> {
    #[derive(Clone, Copy, PartialEq)]
    enum Part {
        Digit(usize),
        Marker(usize),
        Group(usize),
    }
    if n == 0 {
        return Some(t.digits[0].to_string());
    }
    let v = n.unsigned_abs();
    if v > i32::MAX as u64 + 1 {
        return None;
    }
    let mut groups = Vec::new();
    let mut rest = v;
    while rest > 0 {
        groups.push((rest % 10000) as usize);
        rest /= 10000;
    }
    let mut parts: Vec<Vec<Part>> = Vec::new();
    for (g, &value) in groups.iter().enumerate().rev() {
        let top = g + 1 == groups.len();
        let mut p = Vec::new();
        for place in (0..4).rev() {
            let unit = 10usize.pow(place as u32);
            if top && value < unit {
                continue;
            }
            let d = value / unit % 10;
            p.push(Part::Digit(d));
            if d != 0 && place > 0 {
                p.push(Part::Marker(place - 1));
            }
        }
        if t.informal && t.lang == Lang::Chinese && (10..=19).contains(&value) {
            if let Some(k) = p.iter().position(|x| *x == Part::Marker(0)) {
                p.remove(k - 1);
            }
        }
        if value != 0 && g > 0 {
            p.push(Part::Group(g - 1));
        }
        // Chromium drops every 1 before a marker, the group's first too
        // (百十一; the spec keeps that one), and before a group's marker.
        if t.informal && t.lang == Lang::Korean {
            let mut k = 1;
            while k < p.len() {
                if matches!(p[k], Part::Marker(_) | Part::Group(_)) && p[k - 1] == Part::Digit(1) {
                    p.remove(k - 1);
                } else {
                    k += 1;
                }
            }
        }
        match t.lang {
            Lang::Korean => p.retain(|x| *x != Part::Digit(0)),
            Lang::Chinese if value != 0 => {
                // A group's trailing zeros go.
                let end = p.iter().rposition(|x| !matches!(x, Part::Digit(0) | Part::Group(_))).map_or(0, |k| k + 1);
                let tail: Vec<Part> = p.drain(end..).filter(|x| matches!(x, Part::Group(_))).collect();
                p.extend(tail);
                // Chromium writes a zero after the marker of a group of
                // whole thousands (一千万零三千), though the spec doesn't.
                if g > 0 && value % 1000 == 0 {
                    p.push(Part::Digit(0));
                }
            }
            Lang::Chinese => {}
        }
        parts.push(p);
    }
    let mut out = String::new();
    if n < 0 {
        out.push_str(t.negative);
    }
    let mut zero = false;
    for (k, p) in parts.iter().enumerate() {
        if t.lang == Lang::Korean && k > 0 && !p.is_empty() && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        for &x in p {
            match x {
                // Runs of zeros, across groups too, are one.
                Part::Digit(0) => zero = true,
                Part::Digit(d) => {
                    if zero {
                        out.push(t.digits[0]);
                        zero = false;
                    }
                    out.push(t.digits[d]);
                }
                // A marker whose 1 was dropped (十万零十).
                Part::Marker(m) => {
                    if zero {
                        out.push(t.digits[0]);
                        zero = false;
                    }
                    out.push(t.markers[m]);
                }
                Part::Group(g) => out.push_str(t.groups[g]),
            }
        }
    }
    Some(out)
}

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
        match mark(ty, n, &[]).unwrap() {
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
        assert_eq!(mark("disc", 1, &[]).unwrap(), Some(Mark::Shape(Shape::Disc)));
        assert_eq!(mark("none", 1, &[]).unwrap(), None);
        assert_eq!(text("armenian", 1994), "ՌՋՂԴ. ");
        assert_eq!(text("lower-armenian", 12), "ժբ. ");
        assert_eq!(text("georgian", 2026), "ცკვ. ");
        assert_eq!(represent("armenian", 12345, &[]).unwrap(), "Ա\u{302}ՍՅԽԵ");
        assert_eq!(represent("hebrew", 15, &[]).unwrap(), "טו");
        assert_eq!(represent("hebrew", 1999, &[]).unwrap(), "א\u{5f3}תתקצט");
        assert_eq!(represent("hebrew", 0, &[]).unwrap(), "אפס");
        assert_eq!(text("ethiopic-numeric", 1), "፩/ ");
        for (n, s) in [(10, "፲"), (100, "፻"), (101, "፻፩"), (1000, "፲፻"), (10000, "፼"), (12345, "፼፳፫፻፵፭"), (1000000, "፻፼"), (100010000, "፼፩፼")] {
            assert_eq!(represent("ethiopic-numeric", n, &[]).unwrap(), s, "{n}");
        }
        assert!(mark("disclosure-open", 1, &[]).is_err());
        // A name no style has is decimal; one @counter-style defines stops.
        assert_eq!(text("no-such-style", 4), "4. ");
        assert_eq!(represent("no-such-style", 4, &[]).unwrap(), "4");
        assert!(mark("thumbs", 1, &["thumbs".into()]).is_err());
        assert!(represent("thumbs", 1, &["thumbs".into()]).is_err());
        // CJK, with their suffix.
        let cn = |n: i64| represent("simp-chinese-informal", n, &[]).unwrap();
        let expected = [
            (1, "一"), (10, "十"), (11, "十一"), (19, "十九"), (20, "二十"), (101, "一百零一"), (110, "一百一十"), (111, "一百一十一"),
            (1001, "一千零一"), (1010, "一千零一十"), (2026, "二千零二十六"), (10000, "一万"), (10001, "一万零一"), (100000, "十万"),
            (100010, "十万零十"), (110000, "十一万"), (1000000, "一百万"), (100000000, "一亿"), (100000001, "一亿零一"), (-3, "负三"),
            (10003189, "一千万零三千一百八十九"), (12003189, "一千二百万三千一百八十九"),
        ];
        for (n, s) in expected {
            assert_eq!(cn(n), s, "{n}");
        }
        assert_eq!(text("simp-chinese-informal", 3), "三、");
        assert_eq!(represent("simp-chinese-formal", 1234, &[]).unwrap(), "壹仟贰佰叁拾肆");
        assert_eq!(represent("trad-chinese-informal", 20000, &[]).unwrap(), "二萬");
        assert_eq!(text("cjk-decimal", 2026), "二〇二六、");
        assert_eq!(text("cjk-earthly-branch", 13), "一三、");
        assert_eq!(text("cjk-heavenly-stem", 3), "丙、");
        assert_eq!(text("hiragana", 3), "う、");
        assert_eq!(represent("japanese-informal", 1111, &[]).unwrap(), "千百十一");
        assert_eq!(represent("japanese-formal", 1111, &[]).unwrap(), "壱阡壱百壱拾壱");
        assert_eq!(represent("japanese-informal", 10000, &[]).unwrap(), "一〇〇〇〇");
        assert_eq!(text("korean-hangul-formal", 11), "일십일, ");
        assert_eq!(represent("korean-hanja-informal", 111, &[]).unwrap(), "百十一");
        assert_eq!(represent("korean-hangul-formal", 10101, &[]).unwrap(), "일만 일백일");
        assert_eq!(text("thai", 12), "๑๒. ");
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
