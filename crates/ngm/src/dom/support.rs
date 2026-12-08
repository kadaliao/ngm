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
    // hyphens: auto, anchors, size containment, vertical text, ruby.
    "borderCollapse", "borderSpacing", "captionSide", "emptyCells", "tableLayout", "webkitBorderHorizontalSpacing",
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
    "textOrientation", "webkitTextCombine", "webkitTextOrientation", "rubyAlign", "rubyOverhang", "rubyPosition",
    "webkitRubyPosition", "textEmphasisColor", "textEmphasisPosition", "borderImageOutset", "borderImageRepeat",
    "borderImageSlice", "borderImageWidth", "webkitMaskBoxImageOutset", "webkitMaskBoxImageRepeat",
    "webkitMaskBoxImageSlice", "webkitMaskBoxImageWidth", "perspectiveOrigin", "webkitPerspectiveOriginX",
    "webkitPerspectiveOriginY", "mathDepth", "mathShift", "mathStyle",
    // Text: what macOS's Chromium draws the same either way.
    "textRendering", "webkitFontSmoothing", "textSizeAdjust", "textJustify", "textAutospace", "textSpacingTrim",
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
    ("backfaceVisibility", &["visible"], ""),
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
    ("fontStretch", &["normal", "100%"], ""),
    ("fontSynthesisSmallCaps", &["auto"], ""),
    ("fontSynthesisStyle", &["auto"], ""),
    ("fontSynthesisWeight", &["auto"], ""),
    ("fontVariantAlternates", &["normal"], ""),
    ("fontVariantEmoji", &["normal"], ""),
    ("fontVariationSettings", &["normal"], ""),
    ("grid", &["none"], "use grid-template-columns and grid-template-rows"),
    ("gridTemplate", &["none"], "use grid-template-columns and grid-template-rows"),
    ("gridTemplateAreas", &["none"], "place items with grid-row and grid-column"),
    ("hyphens", &["manual", "none"], ""),
    ("imageOrientation", &["from-image"], ""),
    ("imageRendering", &["auto", "smooth", "high-quality"], ""),
    ("initialLetter", &["normal"], ""),
    ("lineBreak", &["auto", "loose", "normal", "strict"], ""),
    ("marginTrim", &["none"], ""),
    ("objectViewBox", &["none"], ""),
    ("offset", &["none", "auto"], ""),
    ("offsetPath", &["none"], ""),
    ("order", &["0"], "put the elements in the order they are to be shown"),
    ("webkitOrder", &["0"], "put the elements in the order they are to be shown"),
    ("overflowClipMargin", &["0", "0px", "padding-box"], ""),
    ("overflowWrap", &["normal"], ""),
    ("positionArea", &["none"], ""),
    ("textAlignLast", &["auto"], ""),
    ("textBox", &["normal", "none"], ""),
    ("textBoxEdge", &["auto"], ""),
    ("textBoxTrim", &["none"], ""),
    ("textDecorationColor", &["currentcolor", "currentColor"], ""),
    ("textDecorationInset", &["0", "0px"], ""),
    ("textDecorationStyle", &["solid"], ""),
    ("textDecorationThickness", &["auto"], ""),
    ("textEmphasis", &["none"], ""),
    ("textEmphasisStyle", &["none"], ""),
    ("textFit", &["none"], ""),
    ("textIndent", &["0", "0px"], "use padding or margin"),
    ("textUnderlineOffset", &["auto"], ""),
    ("textUnderlinePosition", &["auto"], ""),
    ("textWrapStyle", &["auto", "stable"], ""),
    ("transformBox", &["view-box", "border-box"], ""),
    ("transformStyle", &["flat"], ""),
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
    ("wordBreak", &["normal"], ""),
    ("wordSpacing", &["normal", "0", "0px"], ""),
    ("writingMode", &["horizontal-tb", "lr", "lr-tb", "rl", "rl-tb"], ""),
    ("webkitWritingMode", &["horizontal-tb"], ""),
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

/// Whether ngm can draw `name: value` as Chromium would; the error if not.
pub fn check(name: &str, value: &str) -> Result<(), String> {
    let value = value.trim();
    if WIDE.contains(&value) || INERT.contains(&name) {
        return Ok(());
    }
    let cant = |hint: &str| {
        let hint = if hint.is_empty() { String::new() } else { format!(" ({hint})") };
        Err(format!("ngm can't do `{}: {value}` yet{hint}", kebab(name)))
    };
    match name {
        "display" => {
            const DONE: &[&str] = &[
                "block", "inline", "inline-block", "flex", "inline-flex", "grid", "inline-grid", "none", "contents",
                "flow-root", "-webkit-box", "-webkit-inline-box", "-webkit-flex", "-webkit-inline-flex", "list-item",
            ];
            if DONE.contains(&value) {
                Ok(())
            } else if value.contains("table") {
                cant("use grid or flex")
            } else {
                cant("")
            }
        }
        "position" => match value {
            "static" | "relative" | "absolute" | "fixed" | "sticky" => Ok(()),
            _ => cant(""),
        },
        // CSS animations: any name but none.
        "animation" | "webkitAnimation" => {
            let named = super::css::split(value, ',').iter().any(|a| super::css::split(a, ' ').iter().any(|w| animation_name(w)));
            if named { cant("CSS animations run on a clock, not the frame; animate with useCurrentFrame() and interpolate()") } else { Ok(()) }
        }
        "webkitAnimationName" => check("animationName", value),
        // Chromium picks light from any list that has it.
        "colorScheme" => {
            if value == "normal" || value.split_whitespace().any(|w| w == "light") {
                Ok(())
            } else {
                cant("")
            }
        }
        // Size containment lays the box out as if it were empty.
        "contain" => {
            if value.split_whitespace().any(|w| matches!(w, "size" | "inline-size" | "strict")) {
                cant("")
            } else {
                Ok(())
            }
        }
        "containerType" | "container" => {
            let ty = value.rsplit('/').next().unwrap_or(value).trim();
            if name == "container" && !value.contains('/') {
                return Ok(());
            }
            if ty == "size" { cant("") } else { Ok(()) }
        }
        // On an element (not ::before or ::after), content replaces what
        // it holds only with a picture.
        "content" => {
            if value.contains("url(") || value.contains("image(") || value.contains("gradient(") {
                cant("")
            } else {
                Ok(())
            }
        }
        "fontSynthesis" => {
            if value.split_whitespace().any(|w| w == "weight") && value.split_whitespace().any(|w| w == "style") {
                Ok(())
            } else {
                cant("")
            }
        }
        "backgroundAttachment" => {
            if super::css::split(value, ',').iter().all(|v| matches!(*v, "scroll" | "local")) {
                Ok(())
            } else {
                cant("")
            }
        }
        _ => match NOT_DONE.iter().find(|(n, ..)| *n == name) {
            Some((_, harmless, hint)) if !harmless.iter().any(|h| h.eq_ignore_ascii_case(value)) => cant(hint),
            _ => Ok(()),
        },
    }
}

/// Whether a word of an `animation` shorthand is the animation's name.
fn animation_name(w: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "none", "infinite", "normal", "reverse", "alternate", "alternate-reverse", "forwards", "backwards", "both",
        "running", "paused", "linear", "ease", "ease-in", "ease-out", "ease-in-out", "step-start", "step-end", "auto",
        "replace", "add", "accumulate",
    ];
    !(KEYWORDS.contains(&w)
        || w.ends_with(')')
        || w.parse::<f64>().is_ok()
        || w.strip_suffix("ms").or_else(|| w.strip_suffix('s')).is_some_and(|n| n.parse::<f64>().is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ngm_cant_draw_stops() {
        assert!(check("float", "none").is_ok());
        assert!(check("float", "inherit").is_ok());
        assert_eq!(check("float", "left").unwrap_err(), "ngm can't do `float: left` yet (use flex or grid)");
        assert!(check("cursor", "pointer").is_ok());
        assert!(check("display", "inline-flex").is_ok());
        assert!(check("display", "table-cell").is_err());
        assert!(check("writingMode", "vertical-rl").is_err());
        assert!(check("animation", "none").is_ok());
        assert!(check("animation", "0.3s ease-in 2 reverse").is_ok());
        assert!(check("animation", "spin 1s linear infinite").is_err());
        assert!(check("colorScheme", "light dark").is_ok());
        assert!(check("colorScheme", "dark").is_err());
        assert!(check("someMadeUpProperty", "x").is_ok());
        assert_eq!(kebab("webkitBoxReflect"), "-webkit-box-reflect");
        // A property in both lists would be ambiguous.
        for (n, ..) in NOT_DONE {
            assert!(!INERT.contains(n), "{n}");
        }
    }
}
