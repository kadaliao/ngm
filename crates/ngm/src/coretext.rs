//! Fonts as Chromium on macOS has CoreText give them (Blink's
//! `font_cache_mac.mm`): the font for a character no font of the family
//! list has, asked of CoreText from the list's first font, and which faces
//! are emboldened or slanted (synthesized) for want of a bold or italic
//! one. parley asks through `parley::Platform` (`FONTS`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use objc2_core_foundation::{CFArray, CFData, CFDictionary, CFNumber, CFRange, CFRetained, CFString, CFType, CFURL, kCFAllocatorNull};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorsFromData, CTFontSymbolicTraits, kCTFontCascadeListAttribute, kCTFontFamilyNameAttribute, kCTFontNameAttribute,
    kCTFontSymbolicTrait, kCTFontTraitsAttribute, kCTFontURLAttribute, kCTFontVariationAttribute, kCTFontWeightTrait,
};
use parley::fontique::{Attributes, Blob, FontStyle, Synthesis};
use parley::{FontData, FontFeature, FontInstance, Platform};
use skrifa::MetadataProvider;

/// The platform parley asks, and vello for outlines.
pub struct Fonts;
pub static FONTS: Fonts = Fonts;

impl vello::OutlineSource for Fonts {
    fn outline(&self, font: &FontData, glyph: u32, coords: &[skrifa::raw::types::F2Dot14], size: f32, path: &mut vello::kurbo::BezPath) -> bool {
        CT.with(|ct| ct.borrow_mut().outline(font, glyph, coords, size, path))
    }
}

/// The values of a variable font's axes at normalized `coords` (each found
/// by halving, as `avar` may bend the mapping).
fn user_values(data: &[u8], index: u32, coords: &[skrifa::raw::types::F2Dot14]) -> Vec<([u8; 4], f32)> {
    let Ok(font) = skrifa::FontRef::from_index(data, index) else { return Vec::new() };
    let axes = font.axes();
    let mut out = Vec::new();
    for (i, axis) in axes.iter().enumerate() {
        let target = coords.get(i).map_or(0.0, |c| c.to_f32());
        let tag = axis.tag();
        let at = |v: f32| axes.location([(tag, v)]).coords().get(i).map_or(0.0, |c| c.to_f32());
        let (mut lo, mut hi) = (axis.min_value(), axis.max_value());
        if target == 0.0 {
            out.push((tag.to_be_bytes(), axis.default_value()));
            continue;
        }
        for _ in 0..32 {
            let mid = (lo + hi) / 2.0;
            if at(mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        out.push((tag.to_be_bytes(), (lo + hi) / 2.0));
    }
    out
}

unsafe extern "C-unwind" fn add_element(info: *mut std::ffi::c_void, element: std::ptr::NonNull<objc2_core_graphics::CGPathElement>) {
    use objc2_core_graphics::CGPathElementType as T;
    let path = unsafe { &mut *(info as *mut vello::kurbo::BezPath) };
    let e = unsafe { element.as_ref() };
    let p = |i: usize| {
        let q = unsafe { *e.points.as_ptr().add(i) };
        vello::kurbo::Point::new(q.x, q.y)
    };
    match e.r#type {
        T::MoveToPoint => path.move_to(p(0)),
        T::AddLineToPoint => path.line_to(p(0)),
        T::AddQuadCurveToPoint => path.quad_to(p(0), p(1)),
        T::AddCurveToPoint => path.curve_to(p(0), p(1), p(2)),
        T::CloseSubpath => path.close_path(),
        _ => {}
    }
}

/// What `@font-face` rules declare a web font to be, which Chromium
/// synthesizes from (`CSSSegmentedFontFace`): its greatest weight and
/// slant (14 for italic).
#[derive(Clone, Copy, Debug)]
pub struct Declared {
    pub weight: f32,
    pub slope: f32,
}

fn declared() -> &'static Mutex<HashMap<u64, Declared>> {
    static WEB: OnceLock<Mutex<HashMap<u64, Declared>>> = OnceLock::new();
    WEB.get_or_init(Default::default)
}

/// Says the font in `blob` is a web font, declared so.
pub fn declare(blob: u64, d: Declared) {
    declared().lock().unwrap().insert(blob, d);
}

/// The weight and slant `@font-face` descriptors declare at most:
/// `normal` where none is given (Chromium's), the top of a range.
pub fn declared_of(weight: &str, style: &str) -> Declared {
    let weight = weight
        .split_whitespace()
        .filter_map(|w| match w {
            "normal" => Some(400.0),
            "bold" => Some(700.0),
            w => w.parse::<f32>().ok(),
        })
        .fold(None, |m: Option<f32>, w| Some(m.map_or(w, |m| m.max(w))))
        .unwrap_or(400.0);
    let mut words = style.split_whitespace();
    let slope = match words.next() {
        Some("italic") => 14.0,
        Some("oblique") => words.filter_map(|w| w.strip_suffix("deg").and_then(|v| v.parse::<f32>().ok())).fold(14.0_f32, |m, a| if m == 14.0 { a } else { m.max(a) }),
        _ => 0.0,
    };
    Declared { weight, slope }
}

/// ngm's marks among a run's font features: `font-synthesis` without
/// weight (`ngmB`) or style (`ngmI`).
pub const NO_BOLD: [u8; 4] = *b"ngmB";
pub const NO_ITALIC: [u8; 4] = *b"ngmI";

fn marked(features: &[FontFeature], tag: [u8; 4]) -> bool {
    features.iter().any(|f| f.tag.to_bytes() == tag && f.value != 0)
}

/// Chromium's `ToCTFontWeight`.
fn ct_weight(css: f32) -> f64 {
    let w = css.round() as i32;
    if w <= 50 || w >= 950 {
        return 0.0;
    }
    [-0.8, -0.6, -0.4, 0.0, 0.23, 0.30, 0.40, 0.56, 0.62][((w - 50) / 100) as usize]
}

const BOLD: u32 = CTFontSymbolicTraits::TraitBold.0;
const ITALIC: u32 = CTFontSymbolicTraits::TraitItalic.0;
const MASK: u32 = BOLD | ITALIC | CTFontSymbolicTraits::TraitCondensed.0 | CTFontSymbolicTraits::TraitExpanded.0;

fn slope(style: FontStyle) -> f32 {
    match style {
        FontStyle::Normal => 0.0,
        FontStyle::Italic => 14.0,
        FontStyle::Oblique(a) => a.unwrap_or(14.0),
    }
}

impl Platform for Fonts {
    fn synthesis(&self, font: &FontData, attrs: Attributes, features: &[FontFeature], given: Synthesis) -> Synthesis {
        let (bold, italic) = synthetic(font, attrs, features, given);
        given.with_embolden(bold).with_skew(if italic { 14 } else { 0 })
    }

    fn standard(&self, attrs: Attributes, features: &[FontFeature], size: f32) -> Option<FontInstance> {
        let (ct, traits) = Ct::standard(attrs, features, f64::from(size));
        let font = file_font(&ct)?;
        let own = traits_of(&ct).0;
        let synthesis = Synthesis::default().with_embolden(traits & BOLD != 0 && own & BOLD == 0).with_skew(if traits & ITALIC != 0 && own & ITALIC == 0 { 14 } else { 0 });
        Some(FontInstance { font, synthesis })
    }

    fn fallback(&self, primary: Option<(&FontData, Synthesis)>, attrs: Attributes, features: &[FontFeature], size: f32, ch: char) -> Option<FontInstance> {
        let ideograph = u32::from(ch) >= 0x3006 && icu_properties::CodePointSetData::new::<icu_properties::props::Ideographic>().contains(ch);
        let key = Key {
            primary: primary.map(|(f, s)| (f.data.id(), f.index, s.embolden(), s.skew().is_some(), s.variation_settings().map(|(t, v)| (t.to_bytes(), v.to_bits())).collect())),
            weight: attrs.weight.value().to_bits(),
            slope: slope(attrs.style).to_bits(),
            synthesis: (marked(features, NO_BOLD), marked(features, NO_ITALIC)),
            size: size.to_bits(),
            // Chromium keeps one entry for all ideographs, checked for the
            // character.
            ch: if ideograph { '\0' } else { ch },
        };
        if let Some(found) = cache().lock().unwrap().get(&key)
            && (!ideograph || found.as_ref().is_some_and(|f| has(&f.font, ch)))
        {
            return found.clone();
        }
        let found = CT.with(|ct| ct.borrow_mut().fallback(primary, attrs, features, size, ch));
        let mut cache = cache().lock().unwrap();
        if cache.len() > 4096 {
            cache.clear();
        }
        cache.insert(key, found.clone());
        found
    }
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    primary: Option<(u64, u32, bool, bool, Vec<([u8; 4], u32)>)>,
    weight: u32,
    slope: u32,
    synthesis: (bool, bool),
    size: u32,
    ch: char,
}

fn cache() -> &'static Mutex<HashMap<Key, Option<FontInstance>>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Option<FontInstance>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn has(font: &FontData, ch: char) -> bool {
    skrifa::FontRef::from_index(font.data.as_ref(), font.index).is_ok_and(|f| f.charmap().map(ch).is_some_and(|g| g.to_u32() != 0))
}

/// Whether Chromium would embolden and slant `font`, chosen for `attrs`
/// from the family list (`FontCache::CreateFontPlatformData`, or for a web
/// font `CSSSegmentedFontFace::CreateFontData`).
fn synthetic(font: &FontData, attrs: Attributes, features: &[FontFeature], given: Synthesis) -> (bool, bool) {
    let (bold_ok, italic_ok) = (!marked(features, NO_BOLD), !marked(features, NO_ITALIC));
    let web = declared().lock().unwrap().get(&font.data.id()).copied();
    if let Some(d) = web {
        let bold = bold_ok && d.weight < 600.0 && attrs.weight.value() >= 600.0;
        let italic = italic_ok && d.slope < 14.0 && slope(attrs.style) >= 14.0;
        return (bold, italic);
    }
    // A variable font is set to the weight or slant asked for.
    let axes: Vec<[u8; 4]> = given.variation_settings().map(|(t, _)| t.to_bytes()).collect();
    let traits = CT.with(|ct| ct.borrow_mut().traits(font));
    let bold = bold_ok && attrs.weight.value() > 500.0 && traits & BOLD == 0 && !axes.contains(b"wght");
    let italic = italic_ok && attrs.style != FontStyle::Normal && traits & ITALIC == 0 && !axes.iter().any(|a| a == b"ital" || a == b"slnt");
    (bold, italic)
}

thread_local! {
    static CT: RefCell<Ct> = RefCell::new(Ct::default());
}

/// CoreText's objects, which stay on the thread that made them.
#[derive(Default)]
struct Ct {
    /// Each font's descriptor, made from its data (kept alive with it).
    descriptors: HashMap<(u64, u32), Option<(CFRetained<CTFontDescriptor>, Blob<u8>)>>,
    traits: HashMap<(u64, u32), u32>,
}

/// A font's PostScript name, from its `name` table.
fn postscript_name(data: &[u8], index: u32) -> Option<String> {
    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let name = font.localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME).english_or_first()?;
    Some(name.chars().collect())
}

fn number(n: &CFType) -> Option<f64> {
    n.downcast_ref::<CFNumber>().and_then(|n| n.as_f64())
}

fn traits_of(font: &CTFont) -> (u32, f64) {
    let symbolic = unsafe { font.symbolic_traits() }.0;
    let traits = unsafe { font.traits() };
    let traits: &CFDictionary<CFString, CFType> = unsafe { traits.cast_unchecked() };
    let weight = traits.get(unsafe { kCTFontWeightTrait }).and_then(|w| number(&w)).unwrap_or(0.0);
    (symbolic, weight)
}

impl Ct {
    fn descriptor(&mut self, font: &FontData) -> Option<CFRetained<CTFontDescriptor>> {
        let key = (font.data.id(), font.index);
        if let Some(d) = self.descriptors.get(&key) {
            return d.as_ref().map(|(d, _)| d.clone());
        }
        let made = (|| {
            let bytes: &[u8] = font.data.as_ref();
            let names = names(bytes, font.index);
            // A system font from its file (CoreText makes none of PingFang
            // UI's from its data); a web font from its data, which outlives
            // the descriptor (the blob is kept with it).
            let path = paths().lock().unwrap().get(&font.data.id()).cloned();
            let all = match path {
                Some(path) => {
                    let url = CFURL::from_file_path(path)?;
                    unsafe { objc2_core_text::CTFontManagerCreateFontDescriptorsFromURL(&url) }?
                }
                None => {
                    let data = unsafe { CFData::with_bytes_no_copy(None, bytes.as_ptr(), bytes.len() as isize, kCFAllocatorNull) }?;
                    unsafe { CTFontManagerCreateFontDescriptorsFromData(&data) }
                }
            };
            let all: &CFArray<CTFontDescriptor> = unsafe { all.cast_unchecked::<CTFontDescriptor>() };
            let named = |d: &CTFontDescriptor| -> Option<String> {
                let n = unsafe { d.attribute(kCTFontNameAttribute) }?;
                Some(n.downcast_ref::<CFString>()?.to_string())
            };
            let found = (0..all.len()).filter_map(|i| all.get(i)).find(|d| named(d).is_some_and(|n| names.contains(&n)));
            let found = found.or_else(|| all.get(font.index as usize))?;
            Some((found, font.data.clone()))
        })();
        let out = made.as_ref().map(|(d, _)| d.clone());
        self.descriptors.insert(key, made);
        out
    }

    /// CoreText's symbolic traits of a font.
    fn traits(&mut self, font: &FontData) -> u32 {
        let key = (font.data.id(), font.index);
        if let Some(t) = self.traits.get(&key) {
            return *t;
        }
        let t = self.descriptor(font).map_or(0, |d| traits_of(&*unsafe { CTFont::with_font_descriptor(&d, 16.0, std::ptr::null()) }).0);
        self.traits.insert(key, t);
        t
    }

    /// A glyph's outline, from CoreText.
    fn outline(&mut self, font: &FontData, glyph: u32, coords: &[skrifa::raw::types::F2Dot14], size: f32, path: &mut vello::kurbo::BezPath) -> bool {
        let Some(d) = self.descriptor(font) else { return false };
        let size = f64::from(size);
        let mut ct = unsafe { CTFont::with_font_descriptor(&d, size, std::ptr::null()) };
        if coords.iter().any(|c| c.to_f32() != 0.0) {
            let axes = user_values(font.data.as_ref(), font.index, coords);
            ct = with_variations(&ct, &axes, size);
        }
        let Ok(glyph) = u16::try_from(glyph) else { return false };
        let Some(cg) = (unsafe { ct.path_for_glyph(glyph, std::ptr::null()) }) else {
            // A glyph with nothing to draw (a space).
            return true;
        };
        unsafe { objc2_core_graphics::CGPath::apply(Some(&cg), path as *mut vello::kurbo::BezPath as *mut std::ffi::c_void, Some(add_element)) };
        true
    }

    /// A CTFont of `font` at `size`, its variations set.
    fn font(&mut self, font: &FontData, synthesis: Synthesis, size: f64) -> Option<CFRetained<CTFont>> {
        let d = self.descriptor(font)?;
        let ct = unsafe { CTFont::with_font_descriptor(&d, size, std::ptr::null()) };
        let axes: Vec<([u8; 4], f32)> = synthesis.variation_settings().map(|(t, v)| (t.to_bytes(), v)).collect();
        if axes.is_empty() {
            return Some(ct);
        }
        Some(with_variations(&ct, &axes, size))
    }

    /// The standard font (Times New Roman, in Remotion's Chromium) for
    /// `attrs`, and the traits it is drawn with (its own, and those
    /// synthesized).
    fn standard(attrs: Attributes, features: &[FontFeature], size: f64) -> (CFRetained<CTFont>, u32) {
        let italic = attrs.style != FontStyle::Normal;
        let ct = described("Times New Roman", if italic { ITALIC } else { 0 }, ct_weight(attrs.weight.value()), size);
        let mut traits = traits_of(&ct).0;
        if attrs.weight.value() > 500.0 && !marked(features, NO_BOLD) {
            traits |= BOLD;
        }
        if italic && !marked(features, NO_ITALIC) {
            traits |= ITALIC;
        }
        (ct, traits)
    }

    /// Chromium's `GetAlternateFontPlatformData`.
    fn fallback(&mut self, primary: Option<(&FontData, Synthesis)>, attrs: Attributes, features: &[FontFeature], size: f32, ch: char) -> Option<FontInstance> {
        let size = f64::from(size);
        let weight = ct_weight(attrs.weight.value());
        // The list's first font, or the standard font when it has none
        // (Times New Roman, in Remotion's Chromium).
        let (ct, traits) = match primary {
            Some((font, synthesis)) => {
                // The system's UI font as Chromium makes it: made from its
                // data it lacks its fallbacks (PingFang UI).
                let ui = postscript_name(font.data.as_ref(), font.index).is_some_and(|n| n.starts_with(".SFNS"));
                let ct = if ui { system_ui(attrs, size)? } else { self.font(font, synthesis, size)? };
                let mut traits = traits_of(&ct).0;
                if synthesis.embolden() {
                    traits |= BOLD;
                }
                if synthesis.skew().is_some() {
                    traits |= ITALIC;
                }
                (ct, traits)
            }
            None => Self::standard(attrs, features, size),
        };
        let text = CFString::from_str(ch.encode_utf8(&mut [0; 4]));
        let range = CFRange { location: 0, length: text.length() };
        let mut sub = unsafe { ct.for_string(&text, range) };
        if unsafe { sub.post_script_name() }.to_string() == "LastResort" {
            return None;
        }
        // A character that is an emoji, drawn as text: Apple Symbols, with
        // the color font's cascade list.
        if icu_properties::CodePointSetData::new::<icu_properties::props::Emoji>().contains(ch) && unsafe { sub.family_name() }.to_string().contains("Apple Color Emoji") {
            let languages = CFArray::<CFString>::from_retained_objects(&[CFString::from_static_str("en")]);
            let cascade = unsafe { sub.default_cascade_list_for_languages(Some(languages.as_opaque())) };
            if let Some(cascade) = cascade {
                let name = CFString::from_static_str("Apple Symbols");
                let attributes = CFDictionary::<CFString, CFType>::from_slices(&[unsafe { kCTFontNameAttribute }, unsafe { kCTFontCascadeListAttribute }], &[name.as_ref(), cascade.as_ref()]);
                let d = unsafe { CTFontDescriptor::with_attributes(attributes.as_opaque()) };
                let mono = unsafe { CTFont::with_font_descriptor(&d, size, std::ptr::null()) };
                sub = unsafe { mono.for_string(&text, range) };
            }
        }
        let (mut sub_traits, sub_weight) = traits_of(&sub);
        // A face of its family closer to the weight and style asked for,
        // if it has the character.
        if traits & MASK != sub_traits & MASK || weight != sub_weight {
            let family = unsafe { sub.family_name() };
            let best = described(&family.to_string(), traits, weight, size);
            let (best_traits, best_weight) = traits_of(&best);
            if (best_traits != sub_traits || best_weight != sub_weight) && unsafe { best.character_set() }.is_long_character_member(u32::from(ch)) {
                sub = best;
                sub_traits = best_traits;
            }
        }
        let bold = traits & BOLD != 0 && sub_traits & BOLD == 0;
        let italic = traits & ITALIC != 0 && sub_traits & ITALIC == 0;
        let font = file_font(&sub)?;
        let mut synthesis = Synthesis::default().with_embolden(bold).with_skew(if italic { 14 } else { 0 });
        // A variable font as CoreText has set it.
        if let Some(v) = unsafe { sub.variation() } {
            let v: &CFDictionary<CFNumber, CFNumber> = unsafe { v.cast_unchecked() };
            for (tag, set) in [(*b"wght", 0), (*b"wdth", 1)] {
                let key = CFNumber::new_i64(i64::from(u32::from_be_bytes(tag)));
                if let Some(value) = v.get(&key).and_then(|n| n.as_f64()) {
                    synthesis = if set == 0 { synthesis.with_weight(value as f32) } else { synthesis.with_width(value as f32) };
                }
            }
        }
        Some(FontInstance { font, synthesis })
    }
}

/// Chromium's `MatchSystemUIFont`: the UI font, bold and italic as
/// asked, its variations set to the weight and width.
fn system_ui(attrs: Attributes, size: f64) -> Option<CFRetained<CTFont>> {
    let mut ct = unsafe { CTFont::new_ui_font_for_language(objc2_core_text::CTFontUIFontType::System, size, None) }?;
    let weight = attrs.weight.value();
    let mut traits = 0;
    if attrs.style != FontStyle::Normal {
        traits |= ITALIC;
    }
    if weight >= 600.0 {
        traits |= BOLD;
    }
    if traits != 0 {
        let t = CTFontSymbolicTraits(traits);
        ct = unsafe { ct.copy_with_symbolic_traits(size, std::ptr::null(), t, t) }.unwrap_or(ct);
    }
    let width = attrs.width.ratio() * 100.0;
    let mut axes = Vec::new();
    if weight != 400.0 {
        axes.push((*b"wght", weight));
    }
    if width != 100.0 {
        axes.push((*b"wdth", width));
    }
    if axes.is_empty() {
        return Some(ct);
    }
    Some(with_variations(&ct, &axes, size))
}

/// A copy of `ct` with these variations.
fn with_variations(ct: &CTFont, axes: &[([u8; 4], f32)], size: f64) -> CFRetained<CTFont> {
    let keys: Vec<CFRetained<CFNumber>> = axes.iter().map(|(t, _)| CFNumber::new_i64(i64::from(u32::from_be_bytes(*t)))).collect();
    let values: Vec<CFRetained<CFNumber>> = axes.iter().map(|(_, v)| CFNumber::new_f64(f64::from(*v))).collect();
    let variation = CFDictionary::<CFNumber, CFNumber>::from_slices(&keys.iter().map(|k| &**k).collect::<Vec<_>>(), &values.iter().map(|v| &**v).collect::<Vec<_>>());
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&[unsafe { kCTFontVariationAttribute }], &[variation.as_ref()]);
    let with = unsafe { CTFontDescriptor::with_attributes(attributes.as_opaque()) };
    unsafe { ct.copy_with_attributes(size, std::ptr::null(), Some(&with)) }
}

/// CoreText's face of `family` nearest these traits and weight.
fn described(family: &str, traits: u32, weight: f64, size: f64) -> CFRetained<CTFont> {
    let symbolic = CFNumber::new_i64(i64::from(traits));
    let weight = CFNumber::new_f64(weight);
    let trait_dict = CFDictionary::<CFString, CFNumber>::from_slices(&[unsafe { kCTFontSymbolicTrait }, unsafe { kCTFontWeightTrait }], &[&symbolic, &weight]);
    let family = CFString::from_str(family);
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&[unsafe { kCTFontFamilyNameAttribute }, unsafe { kCTFontTraitsAttribute }], &[family.as_ref(), trait_dict.as_ref()]);
    let d = unsafe { CTFontDescriptor::with_attributes(attributes.as_opaque()) };
    unsafe { CTFont::with_font_descriptor(&d, size, std::ptr::null()) }
}

/// The face CoreText chose, from its file: Times, Helvetica and Courier
/// from ngm's copies marked for Blink's extra ascent.
fn file_font(ct: &CTFont) -> Option<FontData> {
    let url = unsafe { ct.attribute(kCTFontURLAttribute) }?;
    let path = url.downcast_ref::<CFURL>()?.to_file_path()?;
    let name = unsafe { ct.post_script_name() }.to_string();
    let file = file(&path)?;
    // A variable font's instance is named in its `fvar`; CoreText has set
    // its axes (read back by the caller).
    let index = file.names.iter().position(|n| n.contains(&name))?;
    Some(FontData::new(file.blob.clone(), index as u32))
}

struct File {
    blob: Blob<u8>,
    /// Each face's PostScript names: its own and its named instances'.
    names: Vec<Vec<String>>,
}

fn names(data: &[u8], index: u32) -> Vec<String> {
    let Ok(font) = skrifa::FontRef::from_index(data, index) else { return Vec::new() };
    let name = |id| font.localized_strings(id).english_or_first().map(|n| n.chars().collect::<String>());
    let mut out: Vec<String> = name(skrifa::string::StringId::POSTSCRIPT_NAME).into_iter().collect();
    out.extend(font.named_instances().iter().filter_map(|i| i.postscript_name_id()).filter_map(name));
    out
}

/// The files system fonts were read from, by blob.
fn paths() -> &'static Mutex<HashMap<u64, PathBuf>> {
    static PATHS: OnceLock<Mutex<HashMap<u64, PathBuf>>> = OnceLock::new();
    PATHS.get_or_init(Default::default)
}

fn file(path: &Path) -> Option<Arc<File>> {
    static FILES: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<File>>>>> = OnceLock::new();
    let files = FILES.get_or_init(Default::default);
    if let Some(f) = files.lock().unwrap().get(path) {
        return f.clone();
    }
    let read = || -> Option<Arc<File>> {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = match crate::text::marked_copy(path) {
            Some(copy) => copy,
            None => {
                let f = std::fs::File::open(path).ok()?;
                Arc::new(unsafe { memmap2::Mmap::map(&f) }.ok()?)
            }
        };
        let bytes: &[u8] = (*data).as_ref();
        let count = match skrifa::raw::FileRef::new(bytes).ok()? {
            skrifa::raw::FileRef::Font(_) => 1,
            skrifa::raw::FileRef::Collection(c) => c.len(),
        };
        let names = (0..count).map(|i| names(bytes, i)).collect();
        let blob = Blob::new(data);
        paths().lock().unwrap().insert(blob.id(), path.to_path_buf());
        Some(Arc::new(File { blob, names }))
    };
    let f = read();
    files.lock().unwrap().insert(path.to_path_buf(), f.clone());
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_and_declared_faces() {
        assert_eq!([50.0, 100.0, 300.0, 400.0, 500.0, 600.0, 700.0, 900.0, 950.0].map(ct_weight), [0.0, -0.8, -0.4, 0.0, 0.23, 0.30, 0.40, 0.62, 0.0]);
        let d = |w, s| {
            let d = declared_of(w, s);
            (d.weight, d.slope)
        };
        assert_eq!(d("normal", "normal"), (400.0, 0.0));
        assert_eq!(d("", ""), (400.0, 0.0));
        assert_eq!(d("100 900", "italic"), (900.0, 14.0));
        assert_eq!(d("bold", "oblique 10deg"), (700.0, 10.0));
        assert_eq!(d("300", "oblique"), (300.0, 14.0));
    }
}
