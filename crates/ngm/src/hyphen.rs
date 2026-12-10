//! Hyphenation as Chromium's on macOS (`hyphens: auto`): where a word may
//! break is CoreFoundation's (`CFStringGetHyphenationLocationBeforeIndex`,
//! Blink's `HyphenationCF`), within Blink's limits (`Hyphenation`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use objc2_core_foundation::{CFLocale, CFRange, CFRetained, CFString};

/// hyphenate-limit-chars: the least characters in a word, before a break
/// and after it; 0 is `auto`.
pub type Limits = [u16; 3];

/// The language hyphenated in where none is given: Chromium's default
/// locale in Remotion's render.
pub const DEFAULT_LANG: &str = "en-US";

struct Language {
    locale: CFRetained<CFLocale>,
    /// Blink hyphenates capitalized words except in English (a TODO of
    /// its own, crbug.com/1318385).
    capitalized: bool,
}

thread_local! {
    static LANGUAGES: RefCell<HashMap<String, Option<Rc<Language>>>> = RefCell::default();
    static WORDS: RefCell<HashMap<(String, Limits, String), Rc<[usize]>>> = RefCell::default();
}

fn language(lang: &str) -> Option<Rc<Language>> {
    LANGUAGES.with(|l| {
        l.borrow_mut()
            .entry(lang.to_string())
            .or_insert_with(|| {
                let id = CFString::from_str(lang);
                let locale = CFLocale::new(None, Some(&id))?;
                // Languages CoreFoundation has no patterns for aren't
                // hyphenated (Chinese, Japanese…).
                if !CFString::is_hyphenation_available_for_locale(Some(&locale)) {
                    return None;
                }
                Some(Rc::new(Language { locale, capitalized: !lang.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("en")) }))
            })
            .clone()
    })
}

/// Blink's limits (`Hyphenation::SetLimits`): before and after, the word
/// at least as long as both.
fn limits([word, before, after]: Limits) -> (usize, usize, usize) {
    let (before, after) = match (before, after) {
        (0, 0) => (2, 2),
        (0, a) => (2, a),
        (b, 0) => (b, b),
        (b, a) => (b, a),
    };
    let word = (if word == 0 { 5 } else { word }).max(before + after);
    (word as usize, before as usize, after as usize)
}

/// Where `word` may be broken with a hyphen in the language `lang`: byte
/// offsets in it, in order. Words shorter than the limit have none, and
/// in English nor do capitalized ones.
pub fn points(word: &str, lang: &str, given: Limits) -> Rc<[usize]> {
    let key = (lang.to_string(), given, word.to_string());
    if let Some(p) = WORDS.with(|w| w.borrow().get(&key).cloned()) {
        return p;
    }
    let found: Rc<[usize]> = find(word, lang, given).into();
    WORDS.with(|w| {
        let mut w = w.borrow_mut();
        if w.len() > 100_000 {
            w.clear();
        }
        w.insert(key, found.clone());
    });
    found
}

fn find(word: &str, lang: &str, given: Limits) -> Vec<usize> {
    let Some(language) = language(lang) else { return Vec::new() };
    let (least, before, after) = limits(given);
    // Lengths and places are UTF-16's, as Blink's and CoreFoundation's.
    let units: Vec<u16> = word.encode_utf16().collect();
    let len = units.len();
    if len < least || (!language.capitalized && word.chars().next().is_some_and(char::is_uppercase)) {
        return Vec::new();
    }
    let string = CFString::from_str(word);
    // From the end (`Hyphenation::HyphenLocations`): each the last before
    // the one found after it.
    let mut found = Vec::new();
    let mut below = len - after + 1;
    loop {
        let at = unsafe { string.hyphenation_location_before_index(below as isize, CFRange { location: 0, length: len as isize }, 0, Some(&language.locale), std::ptr::null_mut()) };
        if at < before as isize || at as usize >= below {
            break;
        }
        found.push(at as usize);
        below = at as usize;
    }
    // UTF-16 places as byte offsets.
    let mut bytes = Vec::with_capacity(found.len());
    let (mut unit, mut byte) = (0, 0);
    for &at in found.iter().rev() {
        for c in word[byte..].chars() {
            if unit >= at {
                break;
            }
            unit += c.len_utf16();
            byte += c.len_utf8();
        }
        if unit == at {
            bytes.push(byte);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(word: &str, lang: &str, limits: Limits) -> String {
        let mut out = String::new();
        let mut last = 0;
        for &p in points(word, lang, limits).iter() {
            out.push_str(&word[last..p]);
            out.push('-');
            last = p;
        }
        out.push_str(&word[last..]);
        out
    }

    /// As Remotion's Chromium hyphenates them (measured).
    #[test]
    fn words_are_hyphenated_as_chromium_does() {
        assert_eq!(split("hyphenation", "en", [0; 3]), "hy-phen-ation");
        assert_eq!(split("incomprehensibilities", "en-US", [0; 3]), "in-com-pre-hen-si-bil-i-ties");
        // Capitalized words are, other than in English.
        assert_eq!(split("Extraordinary", "en", [0; 3]), "Extraordinary");
        assert_ne!(split("Donaudampfschifffahrtsgesellschaft", "de", [0; 3]), "Donaudampfschifffahrtsgesellschaft");
        // Too short, and limits.
        assert_eq!(split("text", "en", [0; 3]), "text");
        assert_eq!(split("hyphenation", "en", [0, 3, 0]), "hyphen-ation");
        assert_eq!(split("hyphenation", "en", [20, 0, 0]), "hyphenation");
        // Languages without patterns aren't.
        assert_eq!(split("hyphenation", "zh", [0; 3]), "hyphenation");
    }
}
