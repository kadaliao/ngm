//! What ngm does with each CSS property Chromium knows (as of Remotion's
//! Chromium 158), so that one it can't draw stops the render instead of
//! being left out of the picture.
//!
//! A property is one of three kinds:
//!
//! - read: ngm does what it says (anything not listed here; `style.rs`
//!   turns shorthands and aliases into the longhands it reads);
//! - inert: it changes nothing in a rendered frame (`cursor`,
//!   `transition`), or only through another property that is checked
//!   (`list-style-type` draws only on list items, `shape-outside` only on
//!   floats);
//! - not done: ngm can't draw it yet. Set to one of the values that look
//!   the same as not setting it (`float: none`), it is let through;
//!   anything else is an error that names it.
//!
//! Properties Chromium doesn't know are let through: Chromium drops them
//! too.

/// No effect in a rendered frame.
const INERT: &[&str] = &[
    // Interaction, scrolling, focus and selection.
    "accentColor", "appRegion", "appearance", "caretAnimation", "caretColor", "caretShape", "cursor", "fieldSizing",
    "interactivity", "interestDelay", "interestDelayEnd", "interestDelayStart", "overscrollBehavior",
    "overscrollBehaviorBlock", "overscrollBehaviorInline", "overscrollBehaviorX", "overscrollBehaviorY", "pointerEvents",
    "readingFlow", "readingOrder", "resize", "scrollAxisLock", "scrollBehavior", "scrollInitialTarget",
    "scrollMarkerGroup", "scrollSnapAlign", "scrollSnapStop", "scrollSnapType", "scrollTargetGroup", "scrollbarColor",
    "scrollbarGutter", "scrollbarWidth", "touchAction", "userSelect", "windowDrag", "webkitTapHighlightColor",
    "webkitUserDrag", "webkitUserModify", "webkitUserSelect", "overflowAnchor", "overlay", "forcedColorAdjust",
    "printColorAdjust", "webkitPrintColorAdjust", "speak", "speakAs", "dynamicRangeLimit", "frameSizing",
    // Transitions run between changes on a clock; a frame is drawn as
    // they end. (Animations are checked below.)
    "transition", "transitionBehavior", "transitionDelay", "transitionDuration", "transitionProperty",
    "transitionTimingFunction", "animationComposition", "animationDelay", "animationDirection", "animationDuration",
    "animationFillMode", "animationIterationCount", "animationPlayState", "animationRange", "animationRangeEnd",
    "animationRangeStart", "animationTimeline", "animationTimingFunction", "animationTrigger", "timelineScope",
    "timelineTrigger", "timelineTriggerActivationRange", "timelineTriggerActivationRangeEnd",
    "timelineTriggerActivationRangeStart", "timelineTriggerActiveRange", "timelineTriggerActiveRangeEnd",
    "timelineTriggerActiveRangeStart", "timelineTriggerName", "timelineTriggerSource", "triggerScope", "scrollTimeline",
    "scrollTimelineAxis", "scrollTimelineName", "viewTimeline", "viewTimelineAxis", "viewTimelineInset",
    "viewTimelineName", "viewTransitionClass", "viewTransitionGroup", "viewTransitionName", "viewTransitionScope",
    "interpolateSize",
    // Pages and columns that aren't there; scroll offsets.
    "breakAfter", "breakBefore", "breakInside", "pageBreakAfter", "pageBreakBefore", "pageBreakInside", "orphans",
    "widows", "columnFill", "columnWrap", "columnHeight", "scrollMargin", "scrollMarginBlock", "scrollMarginBlockEnd",
    "scrollMarginBlockStart", "scrollMarginBottom", "scrollMarginInline", "scrollMarginInlineEnd",
    "scrollMarginInlineStart", "scrollMarginLeft", "scrollMarginRight", "scrollMarginTop", "scrollPadding",
    "scrollPaddingBlock", "scrollPaddingBlockEnd", "scrollPaddingBlockStart", "scrollPaddingBottom",
    "scrollPaddingInline", "scrollPaddingInlineEnd", "scrollPaddingInlineStart", "scrollPaddingLeft",
    "scrollPaddingRight", "scrollPaddingTop",
    // Only with something checked on its own: tables, floats, list
    // items, generated content, an offset path, a gap rule's style,
    // hyphens: auto, anchors, size containment, vertical text, ruby,
    // small capitals (font-variant-caps).
    "fontSynthesisSmallCaps", "borderCollapse", "borderSpacing", "captionSide", "emptyCells", "tableLayout", "webkitBorderHorizontalSpacing",
    "webkitBorderVerticalSpacing", "clear", "shapeImageThreshold", "shapeMargin", "shapeOutside", "listStyleImage",
    "listStylePosition", "listStyleType", "counterIncrement", "counterReset", "counterSet", "quotes", "offsetAnchor",
    "offsetDistance", "offsetPosition", "offsetRotate", "columnRuleBreak", "columnRuleColor", "columnRuleInset",
    "columnRuleInsetCap", "columnRuleInsetCapEnd", "columnRuleInsetCapStart", "columnRuleInsetEnd",
    "columnRuleInsetJunction", "columnRuleInsetJunctionEnd", "columnRuleInsetJunctionStart", "columnRuleInsetStart",
    "columnRuleVisibilityItems", "columnRuleWidth", "rowRuleBreak", "rowRuleColor", "rowRuleInset", "rowRuleInsetCap",
    "rowRuleInsetCapEnd", "rowRuleInsetCapStart", "rowRuleInsetEnd", "rowRuleInsetJunction", "rowRuleInsetJunctionEnd",
    "rowRuleInsetJunctionStart", "rowRuleInsetStart", "rowRuleVisibilityItems", "rowRuleWidth", "ruleBreak",
    "ruleColor", "ruleInset", "ruleInsetCap", "ruleInsetEnd", "ruleInsetJunction", "ruleInsetStart",
    "ruleVisibilityItems", "ruleWidth", "ruleOverlap", "hyphenateCharacter", "hyphenateLimitChars",
    "webkitHyphenateCharacter", "anchorName", "anchorScope", "positionAnchor", "positionTry", "positionTryFallbacks",
    "positionTryOrder", "positionVisibility", "containIntrinsicBlockSize", "containIntrinsicHeight",
    "containIntrinsicInlineSize", "containIntrinsicSize", "containIntrinsicWidth", "containerName", "textCombineUpright",
    "webkitTextCombine", "rubyAlign", "rubyOverhang", "rubyPosition",
    "webkitRubyPosition", "textEmphasisColor", "textEmphasisPosition", "borderImageOutset", "borderImageRepeat",
    "borderImageSlice", "borderImageWidth", "webkitMaskBoxImageOutset", "webkitMaskBoxImageRepeat",
    "webkitMaskBoxImageSlice", "webkitMaskBoxImageWidth", "perspectiveOrigin", "webkitPerspectiveOriginX",
    "webkitPerspectiveOriginY", "mathDepth", "mathShift", "mathStyle",
    // Text: what macOS's Chromium draws the same either way.
    "textRendering", "webkitFontSmoothing", "textSizeAdjust", "textJustify", "textAutospace",
    "textDecorationSkipInk", "webkitLineBreak", "webkitLocale", "webkitRtlOrdering", "webkitTextDecorationsInEffect",
    // Tab stops: only tabs in preserved white space use them, and
    // Tailwind's preflight sets tab-size on every page.
    "tabSize",
    // SVG's own properties: nothing on HTML elements (svg.rs reads them
    // inside an <svg>).
    "alignmentBaseline", "baselineShift", "bufferedRendering", "clipRule", "colorInterpolation",
    "colorInterpolationFilters", "colorRendering", "cx", "cy", "d", "dominantBaseline", "fill", "fillOpacity", "fillRule",
    "floodColor", "floodOpacity", "lightingColor", "marker", "markerEnd", "markerMid", "markerStart", "maskType", "r",
    "rx", "ry", "shapeRendering", "stopColor", "stopOpacity", "stroke", "strokeDasharray", "strokeDashoffset",
    "strokeLinecap", "strokeLinejoin", "strokeMiterlimit", "strokeOpacity", "strokeWidth", "textAnchor", "vectorEffect",
    "x", "y",
];

/// Not done yet: the values that look the same as leaving it out, and
/// what to do instead.
const NOT_DONE: &[(&str, &[&str], &str)] = &[
    ("animationName", &["none"], "CSS animations run on a clock, not the frame; animate with useCurrentFrame() and interpolate()"),
    ("backgroundBlendMode", &["normal"], ""),
    ("baselineSource", &["auto"], ""),
    ("borderImage", &["none"], ""),
    ("borderImageSource", &["none"], ""),
    ("borderShape", &["none"], ""),
    ("boxDecorationBreak", &["slice"], ""),
    ("webkitBoxDecorationBreak", &["slice"], ""),
    ("clip", &["auto"], "use clip-path"),
    ("columnCount", &["auto"], "use grid or flex"),
    ("columnWidth", &["auto"], "use grid or flex"),
    ("columns", &["auto", "auto auto"], "use grid or flex"),
    ("columnSpan", &["none"], ""),
    ("columnRuleStyle", &["none", "hidden"], ""),
    ("rowRuleStyle", &["none", "hidden"], ""),
    ("ruleStyle", &["none", "hidden"], ""),
    ("contentVisibility", &["visible", "auto"], ""),
    ("cornerShape", &["round", "superellipse(1)"], ""),
    ("cornerTopLeftShape", &["round", "superellipse(1)"], ""),
    ("cornerTopRightShape", &["round", "superellipse(1)"], ""),
    ("cornerBottomLeftShape", &["round", "superellipse(1)"], ""),
    ("cornerBottomRightShape", &["round", "superellipse(1)"], ""),
    ("cornerStartStartShape", &["round", "superellipse(1)"], ""),
    ("cornerStartEndShape", &["round", "superellipse(1)"], ""),
    ("cornerEndStartShape", &["round", "superellipse(1)"], ""),
    ("cornerEndEndShape", &["round", "superellipse(1)"], ""),
    ("cornerTopShape", &["round", "superellipse(1)"], ""),
    ("cornerRightShape", &["round", "superellipse(1)"], ""),
    ("cornerBottomShape", &["round", "superellipse(1)"], ""),
    ("cornerLeftShape", &["round", "superellipse(1)"], ""),
    ("cornerBlockStartShape", &["round", "superellipse(1)"], ""),
    ("cornerBlockEndShape", &["round", "superellipse(1)"], ""),
    ("cornerInlineStartShape", &["round", "superellipse(1)"], ""),
    ("cornerInlineEndShape", &["round", "superellipse(1)"], ""),
    ("direction", &["ltr"], ""),
    ("float", &["none"], "use flex or grid"),
    // What is left of a `font` shorthand ngm couldn't read: a system font.
    ("font", &[], "give the size and family: `font: 20px Inter`"),
    ("fontLanguageOverride", &["normal"], ""),
    ("fontOpticalSizing", &["auto"], ""),
    ("fontPalette", &["normal"], ""),
    ("fontSizeAdjust", &["none"], ""),
    ("fontVariantAlternates", &["normal"], ""),
    ("fontVariantEmoji", &["normal"], ""),
    ("grid", &["none"], "use grid-template-columns, grid-template-rows and grid-template-areas"),
    ("gridTemplate", &["none"], "use grid-template-columns, grid-template-rows and grid-template-areas"),
    ("hyphens", &["manual", "none"], ""),
    ("imageOrientation", &["from-image"], ""),
    ("initialLetter", &["normal"], ""),
    ("marginTrim", &["none"], ""),
    ("objectViewBox", &["none"], ""),
    ("offset", &["none", "auto"], ""),
    ("offsetPath", &["none"], ""),
    ("overflowClipMargin", &["0", "0px", "padding-box"], ""),
    ("positionArea", &["none"], ""),
    ("textAlignLast", &["auto"], ""),
    ("textBox", &["normal", "none"], ""),
    ("textBoxEdge", &["auto"], ""),
    ("textBoxTrim", &["none"], ""),
    ("textDecorationInset", &["0", "0px"], ""),
    ("textEmphasis", &["none"], ""),
    ("textEmphasisStyle", &["none"], ""),
    ("textFit", &["none"], ""),
    ("textUnderlinePosition", &["auto"], ""),
    ("transformBox", &["view-box", "border-box"], ""),
    ("webkitTransformOriginX", &["50%"], "use transform-origin"),
    ("webkitTransformOriginY", &["50%"], "use transform-origin"),
    ("webkitTransformOriginZ", &["0", "0px"], "use transform-origin"),
    ("unicodeBidi", &["normal", "isolate", "embed"], ""),
    ("webkitBoxAlign", &["stretch"], "use display: flex"),
    ("webkitBoxDirection", &["normal"], "use display: flex"),
    ("webkitBoxFlex", &["0"], "use display: flex"),
    ("webkitBoxOrdinalGroup", &["1"], "use display: flex"),
    ("webkitBoxPack", &["start"], "use display: flex"),
    ("webkitBoxReflect", &["none"], ""),
    ("webkitMaskBoxImage", &["none"], "use mask-image"),
    ("webkitMaskBoxImageSource", &["none"], "use mask-image"),
    ("webkitMaskPositionX", &["0%", "0", "0px", "left"], "use mask-position"),
    ("webkitMaskPositionY", &["0%", "0", "0px", "top"], "use mask-position"),
    ("webkitTextSecurity", &["none"], ""),
    ("wordBreak", &["normal", "break-all", "keep-all", "break-word"], ""),
    ("zoom", &["1", "normal", "100%"], "use transform: scale()"),
];

/// Values every property takes: the cascade's own. One that inherits an
/// unsupported value was given it by an element that is checked itself.
const WIDE: &[&str] = &["inherit", "initial", "unset", "revert", "revert-layer"];

/// The property as CSS writes it: `writingMode` is `writing-mode`,
/// `webkitBoxReflect` `-webkit-box-reflect`.
pub fn kebab(name: &str) -> String {
    let mut out = String::new();
    if name.starts_with("webkit") {
        out.push('-');
    }
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// What the check needs to know of where a declaration is.
pub struct Context<'a> {
    /// Whether a @keyframes rule gives the name.
    pub keyframes: &'a dyn Fn(&str) -> bool,
    /// The element is html or body, where color-scheme picks the page's
    /// own colors.
    pub page: bool,
    /// Its width and height don't come from what it holds: given as a
    /// length or percentage, or (the width) stretched across its
    /// container.
    pub fixed: (bool, bool),
}

const ANIMATION: &str = "CSS animations run on a clock, not the frame; animate with useCurrentFrame() and interpolate()";

/// Whether ngm can draw `name: value` as Chromium would; the error if
/// not. The value is one Chromium takes (`valid`): what it drops never
/// gets here.
/// `check`, remembering what passed: a frame checks the same
/// declarations as the frame before, element by element. Only those whose
/// verdict doesn't depend on `cx` are kept.
pub fn check_kept(name: &str, value: &str, cx: &Context) -> Result<(), String> {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    thread_local! {
        static PASSED: RefCell<(usize, HashMap<String, HashSet<String>>)> = RefCell::default();
    }
    let contextual = matches!(name, "animation" | "webkitAnimation" | "animationName" | "webkitAnimationName" | "colorScheme" | "contain" | "containerType" | "container");
    if contextual {
        return check(name, value, cx);
    }
    if PASSED.with(|p| p.borrow().1.get(name).is_some_and(|s| s.contains(value))) {
        return Ok(());
    }
    check(name, value, cx)?;
    PASSED.with(|p| {
        let (count, kept) = &mut *p.borrow_mut();
        // Values that move every frame would pile up.
        if *count > 100_000 {
            kept.clear();
            *count = 0;
        }
        *count += 1;
        kept.entry(name.to_string()).or_default().insert(value.to_string());
    });
    Ok(())
}

pub fn check(name: &str, value: &str, cx: &Context) -> Result<(), String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if WIDE.contains(&lower.as_str()) || (INERT.contains(&name) && !name.starts_with("counter")) {
        return Ok(());
    }
    let cant = |hint: &str| {
        let hint = if hint.is_empty() { String::new() } else { format!(" ({hint})") };
        Err(format!("ngm can't do `{}: {value}` yet{hint}", kebab(name)))
    };
    // In `content`, attr() is read where the text is made (`generated`).
    if lower.contains("attr(") && name != "content" {
        return cant("attr() isn't substituted");
    }
    if let Some(unit) = unit_not_done(&lower) {
        return cant(&format!("lengths in `{unit}` aren't worked out; use px, em or a viewport unit"));
    }
    let words: Vec<&str> = lower.split_whitespace().collect();
    // The list-item counter numbers list items' markers.
    if matches!(name, "counterReset" | "counterIncrement" | "counterSet") {
        let list_item = self::words(&lower).contains(&"list-item");
        return if list_item { cant("ngm numbers list items by their lists' `start` and `reversed` and their `value` only") } else { Ok(()) };
    }
    match name {
        // The UA's spelling and grammar marks.
        "textDecorationLine" => {
            if words.iter().any(|w| matches!(*w, "spelling-error" | "grammar-error")) {
                cant("")
            } else {
                Ok(())
            }
        }
        "display" => {
            const DONE: &[&str] = &[
                "block", "inline", "inline-block", "flex", "inline-flex", "grid", "inline-grid", "none", "contents",
                "flow-root", "-webkit-box", "-webkit-inline-box", "-webkit-flex", "-webkit-inline-flex", "list-item",
            ];
            if DONE.contains(&lower.as_str()) {
                Ok(())
            } else if lower.contains("table") {
                cant("use grid or flex")
            } else {
                cant("")
            }
        }
        // An animation with no @keyframes of its name does nothing.
        "animation" | "webkitAnimation" | "animationName" | "webkitAnimationName" => {
            let running = super::css::split(value, ',').iter().flat_map(|l| super::css::split(l, ' ')).any(|w| (cx.keyframes)(w.trim_matches(|c| c == '"' || c == '\'')));
            if running { cant(ANIMATION) } else { Ok(()) }
        }
        // On the page, dark (with no light to pick instead) changes the
        // text's and the page's own colors; elsewhere only form controls
        // and scroll bars, which aren't drawn.
        "colorScheme" => {
            if cx.page && words.contains(&"dark") && !words.contains(&"light") {
                cant("")
            } else {
                Ok(())
            }
        }
        // Size containment lays the box out as if it held nothing: only
        // a box sized by what it holds comes out different.
        "contain" | "containerType" | "container" => {
            let ty: Vec<&str> = if name == "container" {
                match lower.split_once('/') {
                    Some((_, t)) => t.split_whitespace().collect(),
                    None => return Ok(()),
                }
            } else {
                words.clone()
            };
            let both = ty.iter().any(|w| matches!(*w, "size" | "strict"));
            let inline = ty.contains(&"inline-size");
            if (both && !(cx.fixed.0 && cx.fixed.1)) || (inline && !cx.fixed.0) { cant("give the box a width and height") } else { Ok(()) }
        }
        // On an element, content replaces what it holds only with a
        // picture (what ::before and ::after hold is made in `generated`).
        "content" => {
            if lower.contains("url(") || lower.contains("image") || lower.contains("gradient(") {
                cant("")
            } else {
                Ok(())
            }
        }
        // Taffy's least and greatest sizes are lengths: not sized by
        // what the box holds.
        "minWidth" | "minHeight" | "maxWidth" | "maxHeight" | "minInlineSize" | "minBlockSize" | "maxInlineSize" | "maxBlockSize" => {
            if words.iter().any(|w| w.contains("content") || matches!(*w, "stretch" | "-webkit-fill-available")) {
                cant("give it as a length")
            } else {
                Ok(())
            }
        }
        // A percentage is of the space's own width.
        // Taffy reads grids; what it can't read (subgrid, masonry) stops.
        "gridTemplateColumns" | "gridTemplateRows" => {
            let u = super::css::Units { font_size: 16.0, root_font_size: 16.0, viewport: (1920.0, 1080.0) };
            if lower == "none" || super::paint::grid_tracks(value, &u).is_some() {
                Ok(())
            } else {
                cant("")
            }
        }
        "gridAutoColumns" | "gridAutoRows" => {
            let u = super::css::Units { font_size: 16.0, root_font_size: 16.0, viewport: (1920.0, 1080.0) };
            if super::paint::grid_tracks(value, &u).is_some_and(|t| t.line_names.iter().all(|n| n.is_empty())) {
                Ok(())
            } else {
                cant("")
            }
        }
        "gridRowStart" | "gridRowEnd" | "gridColumnStart" | "gridColumnEnd" => {
            if value.parse::<taffy::style::GridPlacement<String>>().is_ok() {
                Ok(())
            } else {
                cant("")
            }
        }
        "gridAutoFlow" => {
            if value.parse::<taffy::style::GridAutoFlow>().is_ok() {
                Ok(())
            } else {
                cant("")
            }
        }
        "wordSpacing" => {
            if lower.contains('%') && !matches!(lower.as_str(), "0%" | "-0%") {
                cant("give it in px or em")
            } else {
                Ok(())
            }
        }
        "backgroundAttachment" => {
            if lower.contains("fixed") {
                cant("")
            } else {
                Ok(())
            }
        }
        _ => match NOT_DONE.iter().find(|(n, ..)| *n == name) {
            Some((_, harmless, hint)) if !harmless.iter().any(|h| h.eq_ignore_ascii_case(value)) => cant(hint),
            _ => Ok(()),
        },
    }
}

// ---------------------------------------------------------------- validity

/// Whether Chromium takes `name: value`, for the properties whose
/// values ngm would stop the render for: Some(false) for a declaration
/// Chromium drops, which ngm drops too. None for the rest (ngm reads
/// their values itself). css.data, from Chromium, is the test.
pub fn valid(name: &str, value: &str) -> Option<bool> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    // Each style's declarations are read again every frame, most of them
    // as they were.
    thread_local! {
        static READ: RefCell<(usize, HashMap<String, HashMap<String, Option<bool>>>)> = RefCell::default();
    }
    if let Some(known) = READ.with(|r| r.borrow().1.get(name).and_then(|m| m.get(value).copied())) {
        return known;
    }
    let read = valid_read(name, value);
    READ.with(|r| {
        let (count, known) = &mut *r.borrow_mut();
        // Values that move every frame would pile up.
        if *count > 100_000 {
            known.clear();
            *count = 0;
        }
        *count += 1;
        known.entry(name.to_string()).or_default().insert(value.to_string(), read);
    });
    read
}

fn valid_read(name: &str, value: &str) -> Option<bool> {
    // Names Chromium doesn't know, though they look like ones it does.
    if matches!(name, "webkitHyphens" | "webkitTextDecoration") {
        return Some(false);
    }
    // Parentheses left open are closed where the value ends.
    let closed = format!("{}{}", value.trim(), ")".repeat(value.matches('(').count().saturating_sub(value.matches(')').count())));
    let v = closed.as_str();
    let lower = v.to_ascii_lowercase();
    if WIDE.contains(&lower.as_str()) || lower.contains("attr(") || lower.contains("var(") {
        return Some(true);
    }
    let w: Vec<&str> = words(&lower);
    let one = |set: &[&str]| w.len() == 1 && set.contains(&w[0]);
    let n = w.len();
    Some(match name {
        "display" => display_valid(&w),
        "position" => one(&["static", "relative", "absolute", "fixed", "sticky"]),
        "float" | "cssFloat" => one(&["none", "left", "right", "inline-start", "inline-end"]),
        "direction" => one(&["ltr", "rtl"]),
        "writingMode" => one(&["horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "lr", "lr-tb", "rl", "rl-tb", "tb", "tb-rl"]),
        "webkitWritingMode" => one(&["horizontal-tb", "vertical-rl", "vertical-lr"]),
        "unicodeBidi" => one(&["normal", "embed", "isolate", "bidi-override", "isolate-override", "plaintext", "-webkit-isolate", "-webkit-isolate-override", "-webkit-plaintext"]),
        "hyphens" => one(&["none", "manual", "auto"]),
        "lineBreak" => one(&["auto", "loose", "normal", "strict", "anywhere"]),
        "wordBreak" => one(&["normal", "break-all", "keep-all", "break-word", "auto-phrase"]),
        "overflowWrap" | "wordWrap" => one(&["normal", "break-word", "anywhere"]),
        "textAlignLast" => one(&["auto", "start", "end", "left", "right", "center", "justify"]),
        "textWrapStyle" => one(&["auto", "balance", "stable", "pretty"]),
        "textWrap" => {
            let modes = w.iter().filter(|x| matches!(**x, "wrap" | "nowrap")).count();
            let styles = w.iter().filter(|x| matches!(**x, "auto" | "balance" | "stable" | "pretty")).count();
            (1..=2).contains(&n) && modes <= 1 && styles <= 1 && modes + styles == n
        }
        "transformStyle" => one(&["flat", "preserve-3d"]),
        "transformBox" => one(&["content-box", "border-box", "fill-box", "stroke-box", "view-box"]),
        "contentVisibility" => one(&["visible", "auto", "hidden"]),
        "boxDecorationBreak" | "webkitBoxDecorationBreak" => one(&["slice", "clone"]),
        "imageRendering" => one(&["auto", "pixelated", "crisp-edges", "-webkit-optimize-contrast"]),
        "imageOrientation" => one(&["none", "from-image"]),
        "columnSpan" => one(&["none", "all"]),
        "columnRuleStyle" | "rowRuleStyle" | "ruleStyle" => one(&["none", "hidden", "solid", "double", "dotted", "dashed", "groove", "ridge", "inset", "outset"]),
        "textDecorationLine" => {
            matches!(w.as_slice(), ["none"] | ["spelling-error"] | ["grammar-error"])
                || (n > 0 && distinct(&w) && w.iter().all(|x| matches!(*x, "underline" | "overline" | "line-through" | "blink")))
        }
        "textDecorationStyle" => one(&["solid", "double", "dotted", "dashed", "wavy"]),
        "textDecorationColor" => n == 1 && is_color(w[0]),
        "textDecorationThickness" => n == 1 && (matches!(w[0], "auto" | "from-font") || is_lp(w[0], false)),
        "textUnderlineOffset" => n == 1 && (w[0] == "auto" || is_lp(w[0], false)),
        "textUnderlinePosition" => matches!(w.as_slice(), ["auto" | "left" | "right" | "from-font" | "under"] | ["under", "left" | "right"] | ["left" | "right", "under"]),
        "textDecorationInset" => (n == 1 && w[0] == "auto") || ((1..=2).contains(&n) && w.iter().all(|x| is_lp(x, false))),
        "textDecoration" => text_decoration_valid(&w),
        "textIndent" => {
            let lengths = w.iter().filter(|x| is_lp(x, false)).count();
            let hanging = w.iter().filter(|x| **x == "hanging").count();
            let each = w.iter().filter(|x| **x == "each-line").count();
            lengths == 1 && hanging <= 1 && each <= 1 && lengths + hanging + each == n
        }
        "wordSpacing" => n == 1 && (w[0] == "normal" || is_lp(w[0], false)),
        "fontStretch" => one(&["normal", "ultra-condensed", "extra-condensed", "condensed", "semi-condensed", "semi-expanded", "expanded", "extra-expanded", "ultra-expanded"]) || (n == 1 && is_percent(w[0], true)),
        "fontOpticalSizing" | "fontSynthesisWeight" | "fontSynthesisStyle" | "fontSynthesisSmallCaps" => one(&["auto", "none"]),
        "fontSynthesis" => (n == 1 && w[0] == "none") || (n >= 1 && distinct(&w) && w.iter().all(|x| matches!(*x, "weight" | "style" | "small-caps"))),
        "fontVariantEmoji" => one(&["normal", "text", "emoji", "unicode"]),
        "fontVariantAlternates" => one(&["normal"]) || (n >= 1 && w.iter().all(|x| *x == "historical-forms" || ["stylistic(", "styleset(", "character-variant(", "swash(", "ornaments(", "annotation("].iter().any(|f| x.starts_with(f)))),
        "fontVariationSettings" => {
            lower == "normal"
                || super::css::split(&lower, ',').iter().all(|pair| matches!(super::css::split(pair, ' ').as_slice(), [tag, num] if is_string(tag) && tag.len() == 6 && is_number(num, false)))
        }
        "fontPalette" => one(&["normal", "light", "dark"]) || (n == 1 && (w[0].starts_with("--") || w[0].starts_with("palette-mix("))),
        "fontSizeAdjust" => match w.as_slice() {
            [x] => *x == "none" || *x == "from-font" || is_number(x, true),
            [metric, x] => matches!(*metric, "ex-height" | "cap-height" | "ch-width" | "ic-width" | "ic-height") && (*x == "from-font" || is_number(x, true)),
            _ => false,
        },
        // An OpenType language tag: up to four letters.
        "fontLanguageOverride" => n == 1 && (w[0] == "normal" || (is_string(w[0]) && w[0].len() <= 6)),
        "zoom" => n == 1 && (w[0] == "normal" || is_number(w[0], true) || is_percent(w[0], true)),
        "order" | "webkitOrder" => n == 1 && is_integer(w[0], false),
        "columnCount" => n == 1 && (w[0] == "auto" || (is_integer(w[0], true) && w[0].parse::<f64>().map_or(true, |x| x >= 1.0))),
        "columnWidth" => n == 1 && (w[0] == "auto" || is_length(w[0], true)),
        // A count (an integer from 1) and a width, either or both, in
        // any order; auto for one left out.
        "columns" => {
            let count = |x: &str| is_integer(x, true) && x.parse::<f64>().map_or(true, |x| x >= 1.0);
            let autos = w.iter().filter(|x| **x == "auto").count();
            let counts = w.iter().filter(|x| count(x)).count();
            let widths = w.iter().filter(|x| !count(x) && is_length(x, true)).count();
            (1..=2).contains(&n) && autos + counts + widths == n && counts <= 1 && widths <= 1
        }
        "backgroundBlendMode" => {
            const MODES: &[&str] = &["normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity"];
            super::css::split(&lower, ',').iter().all(|m| MODES.contains(m))
        }
        "backgroundAttachment" => super::css::split(&lower, ',').iter().all(|m| matches!(*m, "scroll" | "fixed" | "local")),
        "baselineSource" => one(&["auto", "first", "last"]),
        "borderImageSource" | "webkitMaskBoxImageSource" => n == 1 && (w[0] == "none" || is_image(w[0])),
        "borderImage" | "webkitBorderImage" | "webkitMaskBoxImage" => border_image_valid(&w),
        "clip" => {
            n == 1 && (w[0] == "auto" || w[0].strip_prefix("rect(").and_then(|r| r.strip_suffix(')')).is_some_and(|r| {
                let parts: Vec<&str> = if r.contains(',') { super::css::split(r, ',') } else { super::css::split(r, ' ') };
                parts.len() == 4 && parts.iter().all(|p| *p == "auto" || is_length(p, false))
            }))
        }
        "marginTrim" => one(&["none", "block", "block-start", "block-end"]),
        "objectViewBox" => n == 1 && (w[0] == "none" || (["rect(", "inset(", "xywh("].iter().any(|f| w[0].starts_with(f)) && is_shape(w[0]))),
        "offsetPath" => (n == 1 && (w[0] == "none" || is_box(w[0]) || is_shape(w[0]) || w[0].starts_with("url(") || w[0].starts_with("ray(") || w[0].starts_with("path("))) || (n == 2 && is_shape(w[0]) && is_box(w[1])),
        // A visual box and a plain length (not 0, not calc()).
        "overflowClipMargin" => {
            let boxed = |x: &str| matches!(x, "content-box" | "padding-box" | "border-box");
            let length = |x: &str| !is_math(x) && is_length(x, false) && !split_unit(x).1.is_empty();
            match w.as_slice() {
                [x] => boxed(x) || length(x),
                [a, b] => (boxed(a) && length(b)) || (length(a) && boxed(b)),
                _ => false,
            }
        }
        "textBoxTrim" => one(&["none", "trim-start", "trim-end", "trim-both"]),
        "textBoxEdge" => {
            const OVER: &[&str] = &["text", "cap", "ex"];
            const UNDER: &[&str] = &["text", "alphabetic"];
            matches!(w.as_slice(), ["auto"]) || matches!(w.as_slice(), [a] if OVER.contains(a) && UNDER.contains(a)) || matches!(w.as_slice(), [a, b] if OVER.contains(a) && UNDER.contains(b))
        }
        "textEmphasisStyle" => {
            let fills = w.iter().filter(|x| matches!(**x, "filled" | "open")).count();
            let shapes = w.iter().filter(|x| matches!(**x, "dot" | "circle" | "double-circle" | "triangle" | "sesame")).count();
            (n == 1 && (w[0] == "none" || is_string(w[0]))) || ((1..=2).contains(&n) && fills <= 1 && shapes <= 1 && fills + shapes == n)
        }
        "webkitBoxAlign" => one(&["stretch", "start", "end", "center", "baseline"]),
        "webkitBoxDirection" => one(&["normal", "reverse"]),
        "webkitBoxFlex" => n == 1 && is_number(w[0], false),
        "webkitBoxOrdinalGroup" => n == 1 && is_integer(w[0], true) && w[0].parse::<f64>().map_or(true, |x| x >= 1.0),
        "webkitBoxPack" => one(&["start", "end", "center", "justify"]),
        "webkitBoxReflect" => {
            n >= 1 && matches!(w[0], "above" | "below" | "left" | "right") && match &w[1..] {
                [] => true,
                [l] => is_length(l, false) || is_image(l),
                [l, i, ..] => is_length(l, false) && is_image(i),
            }
        }
        "webkitTextSecurity" => one(&["none", "disc", "circle", "square"]),
        "cornerShape" | "cornerTopShape" | "cornerRightShape" | "cornerBottomShape" | "cornerLeftShape" | "cornerBlockStartShape" | "cornerBlockEndShape" | "cornerInlineStartShape" | "cornerInlineEndShape" => {
            (1..=4).contains(&n) && w.iter().all(|x| is_corner(x))
        }
        "cornerTopLeftShape" | "cornerTopRightShape" | "cornerBottomLeftShape" | "cornerBottomRightShape" | "cornerStartStartShape" | "cornerStartEndShape" | "cornerEndStartShape" | "cornerEndEndShape" => n == 1 && is_corner(w[0]),
        "animation" | "webkitAnimation" => super::css::split(&lower, ',').iter().all(|layer| animation_layer_valid(&words(layer))),
        "counterReset" | "counterIncrement" | "counterSet" => counters_valid(&w),
        "animationName" | "webkitAnimationName" => super::css::split(v, ',').iter().all(|x| x.eq_ignore_ascii_case("none") || is_string(x) || (is_ident(x) && !x.eq_ignore_ascii_case("default") && !WIDE.contains(&x.to_ascii_lowercase().as_str()))),
        "colorScheme" => (n == 1 && w[0] == "normal") || (n >= 1 && w.iter().filter(|x| **x == "only").count() <= 1 && w.iter().any(|x| *x != "only") && w.iter().all(|x| custom_ident(x) && *x != "normal")),
        "contain" => {
            one(&["none", "strict", "content"]) || (n >= 1 && distinct(&w) && w.iter().all(|x| matches!(*x, "size" | "inline-size" | "layout" | "style" | "paint")) && !(w.contains(&"size") && w.contains(&"inline-size")))
        }
        "containerType" => one(&["normal", "size", "inline-size", "scroll-state"]) || (n == 2 && w.contains(&"scroll-state") && (w.contains(&"size") || w.contains(&"inline-size"))),
        "container" => match lower.split_once('/') {
            None => n >= 1 && (lower == "none" || w.iter().all(|x| custom_ident(x) && !matches!(*x, "none" | "and" | "or" | "not"))),
            Some((names, ty)) => {
                let names = words(names);
                (names == ["none"] || (!names.is_empty() && names.iter().all(|x| custom_ident(x) && !matches!(*x, "none" | "and" | "or" | "not")))) && valid("containerType", ty) == Some(true)
            }
        },
        "content" => content_valid(v),
        "font" => matches!(lower.as_str(), "caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar") || font_valid(v),
        "initialLetter" => {
            let size = |x: &str| is_number(x, true) && x.parse::<f64>().map_or(true, |x| x >= 1.0);
            match w.as_slice() {
                [x] => *x == "normal" || size(x),
                [x, y] => size(x) && ((is_integer(y, true) && y.parse::<f64>().map_or(true, |y| y >= 1.0)) || matches!(*y, "drop" | "raise")),
                _ => false,
            }
        }
        "gridTemplateAreas" => lower == "none" || strings(v).is_some_and(|rows| areas_valid(&rows)),
        "transform" => lower == "none" || transform_valid(&lower),
        // Lengths: x and y may be percentages, z not.
        "translate" => (n == 1 && w[0] == "none") || ((1..=3).contains(&n) && w.iter().enumerate().all(|(i, x)| if i < 2 { is_lp(x, false) } else { is_length(x, false) })),
        // An angle (a bare 0 isn't one here), with an axis before or after.
        "rotate" => {
            let angle = |a: &str| is_angle(a) && !split_unit(a).1.is_empty();
            let axis = |x: &[&str]| matches!(x, ["x" | "y" | "z"]) || (x.len() == 3 && x.iter().all(|n| is_number(n, false)));
            match w.as_slice() {
                ["none"] => true,
                [a] => angle(a),
                [first, rest @ ..] if angle(first) => axis(rest),
                [rest @ .., last] => angle(last) && axis(rest),
                _ => false,
            }
        }
        "scale" => (n == 1 && w[0] == "none") || ((1..=3).contains(&n) && w.iter().all(|x| is_number(x, false) || is_percent(x, false))),
        _ => return None,
    })
}

/// A list of transform functions, as Chromium reads them.
fn transform_valid(v: &str) -> bool {
    let Some(list) = functions(v) else { return false };
    !list.is_empty()
        && list.iter().all(|(name, args)| {
            let Some(a) = arguments(args) else { return false };
            let all = |f: &dyn Fn(&str) -> bool| a.iter().all(|x| f(x));
            let k = |x: &str| is_number(x, false) || is_percent(x, false);
            let lp = |x: &str| is_lp(x, false);
            let len = |x: &str| is_length(x, false);
            match (*name, a.len()) {
                ("matrix", 6) | ("matrix3d", 16) => all(&|x| is_number(x, false)),
                ("translate", 1 | 2) | ("translatex" | "translatey", 1) => all(&lp),
                ("translatez", 1) => all(&len),
                ("translate3d", 3) => lp(a[0]) && lp(a[1]) && len(a[2]),
                ("scale", 1 | 2) | ("scalex" | "scaley" | "scalez", 1) | ("scale3d", 3) => all(&k),
                ("rotate" | "rotatex" | "rotatey" | "rotatez", 1) | ("skew", 1 | 2) | ("skewx" | "skewy", 1) => all(&is_angle),
                ("rotate3d", 4) => a[..3].iter().all(|x| is_number(x, false)) && is_angle(a[3]),
                ("perspective", 1) => a[0] == "none" || is_length(a[0], true),
                _ => false,
            }
        })
}

/// `rotate(1deg)scale(2)` as its functions' names and arguments; None
/// if anything else is there.
fn functions(v: &str) -> Option<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    let mut rest = v.trim_start();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let name = &rest[..open];
        if !is_ident(name) {
            return None;
        }
        let mut depth = 0;
        let close = rest.char_indices().skip(open).find(|(_, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        })?.0;
        out.push((name, &rest[open + 1..close]));
        rest = rest[close + 1..].trim_start();
    }
    Some(out)
}

/// A function's arguments, split at commas: each one word.
fn arguments(args: &str) -> Option<Vec<&str>> {
    let a: Vec<&str> = args.split(',').map(str::trim).collect();
    // Commas inside a nested function would split it: none of the
    // functions read here have them.
    a.iter().all(|x| !x.is_empty() && words(x).len() == 1 && x.matches('(').count() == x.matches(')').count()).then_some(a)
}

/// An angle, or 0.
fn is_angle(s: &str) -> bool {
    if is_math(s) {
        return math_kind(s) == Some('x') && ["deg", "rad", "turn"].iter().any(|u| s.contains(u));
    }
    let (num, unit) = split_unit(s);
    (matches!(unit, "deg" | "grad" | "rad" | "turn") && is_number(num, false)) || (unit.is_empty() && num.parse::<f64>() == Ok(0.0))
}

fn distinct(w: &[&str]) -> bool {
    w.iter().enumerate().all(|(i, x)| !w[..i].contains(x))
}

/// A number: `1`, `-2.5`, `+4`, `1e1`; or a math function of numbers.
fn is_number(s: &str, nonnegative: bool) -> bool {
    if is_math(s) {
        return math_kind(s) == Some('n');
    }
    let t = s.strip_prefix('+').unwrap_or(s);
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() && !t.contains("inf") && !t.contains("nan") && !t.ends_with('.') => !nonnegative || x >= 0.0,
        _ => false,
    }
}

fn is_integer(s: &str, nonnegative: bool) -> bool {
    is_number(s, nonnegative) && (is_math(s) || !s.contains(['.', 'e', 'E']))
}

fn is_math(s: &str) -> bool {
    const MATH: &[&str] = &[
        "calc(", "-webkit-calc(", "min(", "max(", "clamp(", "round(", "mod(", "rem(", "sin(", "cos(", "tan(", "asin(", "acos(",
        "atan(", "atan2(", "pow(", "sqrt(", "hypot(", "log(", "exp(", "abs(", "sign(", "calc-size(",
    ];
    MATH.iter().any(|f| s.starts_with(f)) && s.ends_with(')')
}

/// `10px`, `1.5em`, `3lh`: a number with one of CSS's length units, or 0.
fn is_length(s: &str, nonnegative: bool) -> bool {
    const UNITS: &[&str] = &[
        "px", "cm", "mm", "q", "in", "pt", "pc", "em", "rem", "ex", "rex", "ch", "rch", "cap", "rcap", "ic", "ric", "lh",
        "rlh", "vw", "vh", "vi", "vb", "vmin", "vmax", "svw", "svh", "svi", "svb", "svmin", "svmax", "lvw", "lvh", "lvi",
        "lvb", "lvmin", "lvmax", "dvw", "dvh", "dvi", "dvb", "dvmin", "dvmax", "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
    ];
    if is_math(s) {
        return math_kind(s) == Some('l');
    }
    if s == "0" || s == "+0" || s == "-0" {
        return true;
    }
    let (num, unit) = split_unit(s);
    UNITS.contains(&unit) && is_number(num, nonnegative)
}

fn is_percent(s: &str, nonnegative: bool) -> bool {
    if is_math(s) {
        return math_kind(s) == Some('%');
    }
    s.strip_suffix('%').is_some_and(|n| is_number(n, nonnegative))
}

/// A length or a percentage.
fn is_lp(s: &str, nonnegative: bool) -> bool {
    if is_math(s) {
        return matches!(math_kind(s), Some('l' | '%' | 'm'));
    }
    is_length(s, nonnegative) || is_percent(s, nonnegative)
}

/// What a math function's numbers are, roughly: a length ('l'), a
/// percentage ('%'), a bare number ('n'), a length and a percentage
/// ('m'), or something else ('x': angles, times, mixes of those).
fn math_kind(s: &str) -> Option<char> {
    let (mut length, mut percent, mut other) = (false, false, false);
    for t in s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '%')) {
        let Some(first) = t.chars().next() else { continue };
        if !first.is_ascii_digit() && first != '.' {
            continue;
        }
        let (_, unit) = split_unit(t);
        match unit {
            "" => {}
            "%" => percent = true,
            "deg" | "rad" | "grad" | "turn" | "s" | "ms" | "x" | "dpi" | "dppx" => other = true,
            _ => length = true,
        }
    }
    Some(match (length, percent, other) {
        (false, false, false) => 'n',
        (false, true, false) => '%',
        (true, false, false) => 'l',
        (true, true, false) => 'm',
        _ => 'x',
    })
}

/// `12.5px` as ("12.5", "px").
fn split_unit(s: &str) -> (&str, &str) {
    let mut end = 0;
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
        i += 1;
        end = i;
    }
    // An exponent, if digits follow it.
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            end = j;
        }
    }
    (&s[..end], &s[end..])
}

/// The length unit in a value that ngm doesn't work out, if it has one:
/// those of the line height, the root's font, the font's capitals and
/// ideographs, the writing direction and containers. The rest are read
/// (`css::length`; `ch` and `ex` in `style.rs`).
fn unit_not_done(lower: &str) -> Option<&'static str> {
    const NOT_DONE: &[&str] = &[
        "lh", "rlh", "rex", "rch", "cap", "rcap", "ic", "ric", "vi", "vb", "svi", "svb", "lvi", "lvb", "dvi", "dvb", "cqw",
        "cqh", "cqi", "cqb", "cqmin", "cqmax",
    ];
    // Not a digit before a letter anywhere: no length with a unit.
    if !lower.as_bytes().windows(2).any(|w| w[0].is_ascii_digit() && w[1].is_ascii_lowercase()) {
        return None;
    }
    let mut quote = None;
    let mut outside = |c: char| {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => return false,
            None if c == '"' || c == '\'' => quote = Some(c),
            None => return true,
        }
        false
    };
    let bare: String = lower.chars().map(|c| (c, outside(c))).map(|(c, out)| if out { c } else { ' ' }).collect();
    bare.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '/' | '*')).find_map(|token| {
        let (number, unit) = split_unit(token);
        NOT_DONE.iter().find(|u| !number.is_empty() && **u == unit).copied()
    })
}

/// One quoted string.
fn is_string(s: &str) -> bool {
    strings(s).is_some_and(|ss| ss.len() == 1)
}

/// The words of a value: split at spaces outside parentheses and quotes.
fn words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None, 0usize);
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match (quote, c) {
            // An escape: the character after it, or up to six hex digits
            // and one white space (which is part of the escape).
            (_, '\\') => {
                if let Some((_, n)) = chars.next()
                    && n.is_ascii_hexdigit()
                {
                    for _ in 0..5 {
                        if chars.next_if(|(_, c)| c.is_ascii_hexdigit()).is_none() {
                            break;
                        }
                    }
                    chars.next_if(|(_, c)| c.is_whitespace());
                }
            }
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, _) if depth == 0 && c.is_whitespace() => {
                if start < i {
                    out.push(&s[start..i]);
                }
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// `none`, or counter names each with an integer or not (Chromium 158
/// takes no `reversed()` in counter-reset).
fn counters_valid(w: &[&str]) -> bool {
    if w == ["none"] {
        return true;
    }
    let integer = |x: &str| {
        let digits = x.strip_prefix(['+', '-']).unwrap_or(x);
        (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())) || x.starts_with("calc(")
    };
    let mut i = 0;
    while i < w.len() {
        if !custom_ident(w[i]) || w[i] == "none" {
            return false;
        }
        i += 1;
        if i < w.len() && integer(w[i]) {
            i += 1;
        }
    }
    !w.is_empty()
}

/// A name of the author's: an identifier that isn't a CSS-wide keyword
/// or `default` (lowercase `x`).
fn custom_ident(x: &str) -> bool {
    is_ident(x) && x != "default" && !WIDE.contains(&x)
}

/// An identifier, escapes taken (a character, or up to six hex digits
/// and one white space after them).
fn is_ident(s: &str) -> bool {
    let body = s.strip_prefix("--").or_else(|| s.strip_prefix('-')).unwrap_or(s);
    let mut chars = body.chars().peekable();
    let mut first = true;
    while let Some(c) = chars.next() {
        let ok = if c == '\\' {
            match chars.next() {
                None | Some('\n') => false,
                Some(h) if h.is_ascii_hexdigit() => {
                    for _ in 0..5 {
                        if chars.next_if(char::is_ascii_hexdigit).is_none() {
                            break;
                        }
                    }
                    chars.next_if(|c| c.is_whitespace());
                    true
                }
                Some(_) => true,
            }
        } else if first {
            c.is_alphabetic() || c == '_' || !c.is_ascii()
        } else {
            c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()
        };
        if !ok {
            return false;
        }
        first = false;
    }
    !first
}

/// A color as Chromium reads one, by its form (a function's arguments
/// aren't looked at).
fn is_color(s: &str) -> bool {
    const SYSTEM: &[&str] = &[
        "canvas", "canvastext", "linktext", "visitedtext", "activetext", "buttonface", "buttontext", "buttonborder",
        "field", "fieldtext", "highlight", "highlighttext", "selecteditem", "selecteditemtext", "mark", "marktext",
        "graytext", "accentcolor", "accentcolortext", "activeborder", "activecaption", "appworkspace", "background",
        "buttonhighlight", "buttonshadow", "captiontext", "inactiveborder", "inactivecaption", "inactivecaptiontext",
        "infobackground", "infotext", "menu", "menutext", "scrollbar", "threeddarkshadow", "threedface",
        "threedhighlight", "threedlightshadow", "threedshadow", "window", "windowframe", "windowtext",
        "-webkit-link", "-webkit-activelink", "-webkit-focus-ring-color", "currentcolor", "transparent",
    ];
    const FUNCTIONS: &[&str] = &["rgb(", "rgba(", "hsl(", "hsla(", "hwb(", "lab(", "lch(", "oklab(", "oklch(", "color(", "color-mix(", "light-dark(", "contrast-color("];
    let s = s.to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    if let Some(f) = FUNCTIONS.iter().find(|f| s.starts_with(**f)) {
        let Some(args) = s[f.len()..].strip_suffix(')') else { return false };
        // rgb() and the like: three or four values, with commas, or
        // three and a `/ alpha` without.
        if matches!(*f, "rgb(" | "rgba(" | "hsl(" | "hsla(" | "hwb(" | "lab(" | "lch(" | "oklab(" | "oklch(") && !args.contains("from ") {
            let commas = super::css::split(args, ',');
            if commas.len() > 1 {
                return (3..=4).contains(&commas.len()) && commas.iter().all(|c| words(c).len() == 1);
            }
            let (main, alpha) = args.split_once('/').map_or((args, None), |(m, a)| (m, Some(a)));
            return words(main).len() == 3 && alpha.is_none_or(|a| words(a).len() == 1);
        }
        return !args.trim().is_empty();
    }
    SYSTEM.contains(&s.as_str()) || (is_ident(&s) && !s.starts_with('-') && super::css::color(&s).is_some())
}

fn is_image(s: &str) -> bool {
    const FUNCTIONS: &[&str] = &[
        "url(", "linear-gradient(", "radial-gradient(", "conic-gradient(", "repeating-linear-gradient(",
        "repeating-radial-gradient(", "repeating-conic-gradient(", "-webkit-linear-gradient(", "-webkit-radial-gradient(",
        "-webkit-repeating-linear-gradient(", "-webkit-repeating-radial-gradient(", "-webkit-gradient(", "image-set(",
        "-webkit-image-set(", "cross-fade(", "-webkit-cross-fade(", "image(", "paint(", "element(",
    ];
    FUNCTIONS.iter().any(|f| s.starts_with(f)) && s.ends_with(')')
}

fn is_box(s: &str) -> bool {
    matches!(s, "content-box" | "padding-box" | "border-box" | "fill-box" | "stroke-box" | "view-box")
}

fn is_shape(s: &str) -> bool {
    ["inset(", "circle(", "ellipse(", "polygon(", "rect(", "xywh(", "shape("].iter().any(|f| s.starts_with(f)) && s.ends_with(')') && !(s.starts_with("rect(") && s.contains(','))
}

fn is_corner(s: &str) -> bool {
    matches!(s, "round" | "scoop" | "bevel" | "notch" | "square" | "squircle") || (s.starts_with("superellipse(") && s.ends_with(')'))
}

fn display_valid(w: &[&str]) -> bool {
    const ONE: &[&str] = &[
        "none", "contents", "block", "inline", "flow", "flow-root", "flex", "inline-flex", "grid", "inline-grid",
        "inline-block", "list-item", "table", "inline-table", "table-row-group", "table-header-group",
        "table-footer-group", "table-row", "table-cell", "table-column-group", "table-column", "table-caption", "ruby",
        "ruby-text", "math", "-webkit-box", "-webkit-inline-box", "-webkit-flex", "-webkit-inline-flex", "grid-lanes",
        "inline-grid-lanes", "masonry", "inline-masonry",
    ];
    let outer = |x: &str| matches!(x, "block" | "inline");
    let inner = |x: &str| matches!(x, "flow" | "flow-root" | "flex" | "grid" | "ruby" | "table" | "math");
    match w {
        [x] => ONE.contains(x),
        [a, b] if *a == "list-item" || *b == "list-item" => {
            let other = if *a == "list-item" { *b } else { *a };
            outer(other) || matches!(other, "flow" | "flow-root")
        }
        [a, b] => (outer(a) && inner(b)) || (inner(a) && outer(b)),
        [a, b, c] => {
            let mut v = vec![*a, *b, *c];
            v.sort();
            v.dedup();
            v.len() == 3 && v.contains(&"list-item") && v.iter().any(|x| outer(x)) && v.iter().any(|x| matches!(*x, "flow" | "flow-root"))
        }
        _ => false,
    }
}

/// text-decoration: lines, style, color and thickness, each once.
fn text_decoration_valid(w: &[&str]) -> bool {
    let (mut lines, mut style, mut color, mut thickness) = (Vec::new(), 0, 0, 0);
    for x in w {
        match *x {
            "none" => lines.push(*x),
            "underline" | "overline" | "line-through" | "blink" | "spelling-error" | "grammar-error" => lines.push(*x),
            "solid" | "double" | "dotted" | "dashed" | "wavy" => style += 1,
            "auto" | "from-font" => thickness += 1,
            _ if is_lp(x, false) => thickness += 1,
            _ if is_color(x) => color += 1,
            _ => return false,
        }
    }
    let alone = |l: &str| lines.contains(&l) && lines.len() > 1;
    let lines_ok = lines.is_empty() || (lines == ["none"]) || (!lines.contains(&"none") && !alone("spelling-error") && !alone("grammar-error") && distinct(&lines));
    !w.is_empty() && lines_ok && style <= 1 && color <= 1 && thickness <= 1
}

/// border-image: source, slice (numbers and percentages, `fill`), then
/// `/ width` and `/ outset`, and repeat, roughly as Chromium reads it.
fn border_image_valid(w: &[&str]) -> bool {
    let (mut source, mut slice, mut repeat, mut after_slash, mut i) = (0, 0, 0, false, 0);
    while i < w.len() {
        let x = w[i];
        if x == "none" || is_image(x) {
            source += 1;
        } else if matches!(x, "stretch" | "repeat" | "round" | "space") {
            repeat += 1;
        } else if x == "/" || x.starts_with('/') {
            after_slash = true;
        } else if x == "fill" || is_number(x, true) || is_percent(x, true) {
            if after_slash {
                return false;
            }
            slice += 1;
        } else if after_slash && (is_length(x, true) || x == "auto") {
        } else {
            return false;
        }
        i += 1;
    }
    !w.is_empty() && source <= 1 && slice <= 5 && repeat <= 2 && (!after_slash || slice > 0)
}

/// One layer of `animation`: at most a duration and a delay, an easing,
/// a count, a direction, a fill mode, a play state and a name.
fn animation_layer_valid(w: &[&str]) -> bool {
    let (mut times, mut autos, mut nones, mut names) = (0, 0, 0, 0);
    let mut slots = [0usize; 5]; // easing, count, direction, fill, state
    for x in w {
        match *x {
            "auto" => autos += 1,
            "none" => nones += 1,
            "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out" | "step-start" | "step-end" => slots[0] += 1,
            _ if x.starts_with("cubic-bezier(") || x.starts_with("steps(") || x.starts_with("linear(") => slots[0] += 1,
            "infinite" => slots[1] += 1,
            _ if is_number(x, true) && !is_math(x) || (is_math(x) && math_kind(x) == Some('n')) => slots[1] += 1,
            "normal" | "reverse" | "alternate" | "alternate-reverse" => slots[2] += 1,
            "forwards" | "backwards" | "both" => slots[3] += 1,
            "running" | "paused" => slots[4] += 1,
            _ if is_time(x) => times += 1,
            _ if is_string(x) => names += 1,
            _ if is_ident(x) && !WIDE.contains(x) && *x != "default" => names += 1,
            _ => return false,
        }
    }
    if slots.iter().any(|s| *s > 1) || names > 1 || times > 2 {
        return false;
    }
    // Times go to the duration and the delay, auto to the duration or
    // the name, none to the name or the fill mode.
    for autos_named in 0..=autos.min(1) {
        let duration = autos - autos_named;
        for times_to_duration in 0..=times.min(1) {
            if duration + times_to_duration > 1 || times - times_to_duration > 1 {
                continue;
            }
            let name_free = 1 - names.min(1);
            if autos_named > name_free {
                continue;
            }
            let fill_free = 1 - slots[3];
            if nones <= (name_free - autos_named) + fill_free {
                return true;
            }
        }
    }
    false
}

fn is_time(s: &str) -> bool {
    if is_math(s) {
        return s.contains('s');
    }
    let (num, unit) = split_unit(s);
    matches!(unit, "s" | "ms") && is_number(num, false)
}

/// content: none, normal, or what to put in (strings, pictures,
/// counters, quotes, attr()), with `/ alt text` after.
fn content_valid(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    if lower == "none" || lower == "normal" {
        return true;
    }
    // The slash before the alt text, outside strings and functions.
    let slash = {
        let (mut depth, mut quote, mut at) = (0i32, None, None);
        for (i, c) in lower.char_indices() {
            match (quote, c) {
                (Some(q), _) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '(') => depth += 1,
                (None, ')') => depth -= 1,
                (None, '/') if depth == 0 => {
                    at = Some(i);
                    break;
                }
                _ => {}
            }
        }
        at
    };
    let (main, alt) = match slash {
        Some(i) => (lower[..i].trim(), Some(lower[i + 1..].trim())),
        None => (lower.trim(), None),
    };
    let item = |x: &str| {
        is_string(x)
            || is_image(x)
            || matches!(x, "open-quote" | "close-quote" | "no-open-quote" | "no-close-quote")
            || ["counter(", "counters(", "attr("].iter().any(|f| x.starts_with(f))
    };
    let items = words(main);
    !items.is_empty() && items.iter().all(|x| item(x)) && alt.is_none_or(|a| words(a).iter().all(|x| is_string(x) || x.starts_with("attr(")))
}

/// The strings a value holds, in order; None if anything else is there.
pub fn strings(v: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = v.trim();
    while !rest.is_empty() {
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            return None;
        }
        let end = rest[1..].find(q)? + 1;
        out.push(rest[1..end].to_string());
        rest = rest[end + 1..].trim_start();
    }
    Some(out)
}

/// Whether a grid-template-areas value (its strings) is one Chromium takes.
pub fn areas_valid_value(v: &str) -> bool {
    strings(v).is_some_and(|rows| areas_valid(&rows))
}

/// Whether grid-template-areas' rows are all as long, with names of
/// letters, digits, `-` and `_`, each covering a rectangle.
fn areas_valid(rows: &[String]) -> bool {
    let grid: Vec<Vec<String>> = rows.iter().map(|r| area_cells(r)).collect();
    if grid.is_empty() || grid.iter().any(|r| r.is_empty() || r.len() != grid[0].len()) {
        return false;
    }
    let mut names: Vec<&str> = grid.iter().flatten().map(|c| c.as_str()).filter(|c| *c != ".").collect();
    names.sort();
    names.dedup();
    names.iter().all(|name| {
        let ok = name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii());
        let cells: Vec<(usize, usize)> = grid.iter().enumerate().flat_map(|(y, r)| r.iter().enumerate().filter(|(_, c)| c == name).map(move |(x, _)| (y, x))).collect();
        let (y0, y1) = (cells.iter().map(|c| c.0).min().unwrap(), cells.iter().map(|c| c.0).max().unwrap());
        let (x0, x1) = (cells.iter().map(|c| c.1).min().unwrap(), cells.iter().map(|c| c.1).max().unwrap());
        ok && cells.len() == (y1 - y0 + 1) * (x1 - x0 + 1)
    })
}

/// The `font` shorthand: style, variant, weight and stretch, then the
/// size (and line height), then the families.
fn font_valid(v: &str) -> bool {
    let Some((before, size, lh, family)) = super::style::font_parts(v) else { return false };
    let size_ok = matches!(size, "xx-small" | "x-small" | "small" | "medium" | "large" | "x-large" | "xx-large" | "xxx-large" | "larger" | "smaller") || is_lp(size, true);
    let lh_ok = lh.is_none_or(|l| l == "normal" || is_number(l, true) || is_lp(l, true));
    let mut seen: Vec<&str> = Vec::new();
    let before_ok = before.iter().all(|(k, w)| {
        let fresh = !seen.contains(k);
        seen.push(k);
        fresh && (*k != "fontWeight" || !is_number(w, false) || w.parse::<f64>().map_or(true, |x| (1.0..=1000.0).contains(&x)))
    });
    let families = super::css::split(&family, ',');
    let commas = family.chars().filter(|c| *c == ',').count();
    let family_ok = !families.is_empty()
        && (family.contains(['"', '\'']) || families.len() == commas + 1)
        && families.iter().all(|f| {
            is_string(f) || {
                let w = words(f);
                !w.is_empty() && w.iter().all(|x| is_ident(x)) && !(w.len() == 1 && (WIDE.contains(&w[0].to_ascii_lowercase().as_str()) || w[0].eq_ignore_ascii_case("default")))
            }
        });
    size_ok && lh_ok && before_ok && family_ok
}

/// A row of grid-template-areas: names and `.`s (a run of dots is one).
pub fn area_cells(row: &str) -> Vec<String> {
    let mut cells = Vec::new();
    for word in row.split_whitespace() {
        if word.chars().all(|c| c == '.') {
            cells.push(".".to_string());
        } else {
            // Dots stuck to a name are cells of their own.
            let mut cur = String::new();
            for c in word.chars() {
                if c == '.' {
                    if !cur.is_empty() && cur != "." {
                        cells.push(std::mem::take(&mut cur));
                    }
                    cur = ".".into();
                } else {
                    if cur == "." {
                        cells.push(std::mem::take(&mut cur));
                    }
                    cur.push(c);
                }
            }
            if !cur.is_empty() {
                cells.push(cur);
            }
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Context<'static> {
        Context { keyframes: &|n| n == "spin", page: false, fixed: (false, false) }
    }

    #[test]
    fn lengths_in_units_not_worked_out_stop() {
        let cx = base();
        assert_eq!(check("height", "2lh", &cx).unwrap_err(), "ngm can't do `height: 2lh` yet (lengths in `lh` aren't worked out; use px, em or a viewport unit)");
        assert!(check("width", "calc(50cqw - 1px)", &cx).is_err());
        assert!(check("padding", "1px 2ic", &cx).is_err());
        assert!(check("width", "10ch", &cx).is_ok());
        assert!(check("width", "50vmin", &cx).is_ok());
        assert!(check("width", "100dvh", &cx).is_ok());
        // Not lengths: a string, a name, a time.
        assert!(check("content", "\"2lh 3ic\"", &cx).is_ok());
        assert!(check("gridArea", "a1lh", &cx).is_ok());
        assert!(check("lineHeight", "1.5", &cx).is_ok());
    }

    #[test]
    fn what_ngm_cant_draw_stops() {
        let cx = base();
        assert!(check("float", "none", &cx).is_ok());
        assert!(check("float", "inherit", &cx).is_ok());
        assert_eq!(check("float", "left", &cx).unwrap_err(), "ngm can't do `float: left` yet (use flex or grid)");
        assert!(check("cursor", "pointer", &cx).is_ok());
        assert!(check("display", "inline-flex", &cx).is_ok());
        assert!(check("display", "table-cell", &cx).is_err());
        // Read; what vertical text can't have yet the builder stops on.
        assert!(check("writingMode", "vertical-rl", &cx).is_ok());
        assert!(check("animation", "none", &cx).is_ok());
        assert!(check("animation", "0.3s ease-in 2 reverse", &cx).is_ok());
        assert!(check("animation", "spin 1s linear infinite", &cx).is_err());
        // No @keyframes of the name: nothing moves.
        assert!(check("animation", "fade 1s", &cx).is_ok());
        assert!(check("colorScheme", "dark", &cx).is_ok());
        let page = Context { page: true, ..cx };
        assert!(check("colorScheme", "light dark", &page).is_ok());
        assert!(check("colorScheme", "dark", &page).is_err());
        assert!(check("containerType", "inline-size", &Context { fixed: (true, false), ..base() }).is_ok());
        assert!(check("containerType", "inline-size", &base()).is_err());
        assert!(check("width", "attr(data-w px)", &base()).is_err());
        assert!(check("someMadeUpProperty", "x", &base()).is_ok());
        assert_eq!(kebab("webkitBoxReflect"), "-webkit-box-reflect");
        // A property in both lists would be ambiguous.
        for (n, ..) in NOT_DONE {
            assert!(!INERT.contains(n), "{n}");
        }
    }

    /// What Chromium drops ngm drops, and what it takes ngm judges: for
    /// every property and value in css.data.
    #[test]
    fn chromium_drops_what_ngm_drops() {
        let data = include_str!("css.data");
        let mut lines = data.lines().filter(|l| !l.starts_with('#'));
        let values: Vec<&str> = lines.next().unwrap().split('\t').collect();
        let mut wrong = Vec::new();
        for line in lines {
            let (property, taken) = line.split_once('\t').unwrap();
            let taken: Vec<usize> = taken.split_whitespace().map(|i| i.parse().unwrap()).collect();
            // -webkit-foo-bar as webkitFooBar.
            let mut name = String::new();
            let mut up = false;
            for c in property.trim_start_matches('-').chars() {
                if c == '-' {
                    up = true;
                } else if up {
                    name.push(c.to_ascii_uppercase());
                    up = false;
                } else {
                    name.push(c);
                }
            }
            for (i, v) in values.iter().enumerate() {
                let chromium = taken.contains(&i);
                let ngm = valid(&name, v);
                if ngm.is_some_and(|n| n != chromium) || (ngm.is_none() && !chromium) {
                    wrong.push(format!("{property}: {v} — Chromium {}, ngm {ngm:?}", if chromium { "takes it" } else { "drops it" }));
                }
            }
        }
        assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
    }
}
