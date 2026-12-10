//! HTML given as a string (`dangerouslySetInnerHTML`, `innerHTML`): what
//! KaTeX, shiki, markdown and highlighters make. Parsed as Chromium parses
//! it (html5ever, the HTML standard's tree builder, in the element's own
//! context) into the elements React would have made, before anything else
//! reads the page.

use super::{DomNode, Element};
use html5ever::tendril::TendrilSink;
use html5ever::{LocalName, QualName, ns};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The page with every element's HTML string made its children; None if
/// no element has one.
pub fn expand(dom: &[DomNode]) -> Option<Vec<DomNode>> {
    if !dom.iter().any(has_html) {
        return None;
    }
    Some(dom.iter().map(|n| expanded(n, false)).collect())
}

fn has_html(node: &DomNode) -> bool {
    match node {
        DomNode::Text(_) => false,
        DomNode::Element(el) => (el.t != "style" && el.a.contains_key("dangerouslySetInnerHTML")) || el.c.iter().any(has_html),
    }
}

fn expanded(node: &DomNode, in_svg: bool) -> DomNode {
    let DomNode::Element(el) = node else { return node.clone() };
    if !has_html(node) {
        return node.clone();
    }
    let in_svg = in_svg || el.t == "svg";
    let mut out = Element { c: Vec::new(), ..el.clone() };
    match (el.t.as_str(), el.a.get("dangerouslySetInnerHTML")) {
        ("style", _) | (_, None) => out.c = el.c.iter().map(|c| expanded(c, in_svg && el.t != "foreignObject")).collect(),
        (_, Some(html)) => {
            out.a.remove("dangerouslySetInnerHTML");
            let html = html.as_str().unwrap_or_default();
            out.c = fragment(html, &el.t, in_svg && el.t != "foreignObject").as_ref().clone();
        }
    }
    DomNode::Element(out)
}

thread_local! {
    /// What each string was parsed to, in the element it was given to: a
    /// formula or a block of code is the same in every frame.
    static PARSED: RefCell<HashMap<(String, bool, String), Rc<Vec<DomNode>>>> = RefCell::default();
}

/// `html` parsed as the children of a `context` element.
pub fn fragment(html: &str, context: &str, svg: bool) -> Rc<Vec<DomNode>> {
    let key = (context.to_string(), svg, html.to_string());
    if let Some(done) = PARSED.with(|p| p.borrow().get(&key).cloned()) {
        return done;
    }
    let name = if svg { QualName::new(None, ns!(svg), LocalName::from(context)) } else { QualName::new(None, ns!(html), LocalName::from(context)) };
    let dom = html5ever::parse_fragment(RcDom::default(), Default::default(), name, Vec::new(), true).one(html);
    // The document holds an <html> that holds what was parsed.
    let root = dom.document.children.borrow().first().cloned();
    let mut out = Vec::new();
    if let Some(root) = root {
        for child in root.children.borrow().iter() {
            node(child, &mut out);
        }
    }
    let out = Rc::new(out);
    PARSED.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 256 {
            p.clear();
        }
        p.insert(key, out.clone());
    });
    out
}

fn node(handle: &Handle, out: &mut Vec<DomNode>) {
    match &handle.data {
        NodeData::Text { contents } => {
            let text = contents.borrow().to_string();
            match out.last_mut() {
                Some(DomNode::Text(t)) => t.push_str(&text),
                _ => out.push(DomNode::Text(text)),
            }
        }
        NodeData::Element { name, attrs, .. } => {
            let html = name.ns == ns!(html);
            let t = name.local.to_string();
            // Neither runs nor is drawn: a script inserted as HTML doesn't
            // run, and scripting is on, so <noscript> is hidden.
            if html && matches!(t.as_str(), "script" | "noscript" | "template") {
                return;
            }
            let mut a = Map::new();
            let mut s = Map::new();
            for at in attrs.borrow().iter() {
                let (ns, local, value) = (&at.name.ns, at.name.local.as_ref(), at.value.to_string());
                let key = if *ns == ns!(xlink) {
                    format!("xlink{}", capitalized(local))
                } else if *ns == ns!(xml) {
                    format!("xml{}", capitalized(local))
                } else if local == "style" {
                    for d in super::css::split(&value, ';') {
                        if let Some((k, v)) = d.split_once(':') {
                            let k = k.trim();
                            let key = super::sheet::property_name(k);
                            s.insert(key, Value::String(v.trim().to_string()));
                        }
                    }
                    continue;
                } else {
                    react_name(local, html)
                };
                // Boolean attributes as React gives them.
                let value = if html && BOOLEAN.contains(&local) { Value::Bool(true) } else { Value::String(value) };
                a.insert(key, value);
            }
            let mut c = Vec::new();
            for child in handle.children.borrow().iter() {
                node(child, &mut c);
            }
            out.push(DomNode::Element(Element { t, s, a, c, v: None, k: None, i: None, pseudo: None }));
        }
        _ => {}
    }
}

const BOOLEAN: &[&str] = &["hidden", "reversed", "disabled", "checked", "open", "selected", "multiple", "readonly", "required", "autoplay", "loop", "muted", "controls", "playsinline", "default", "inert"];

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
}

/// An attribute as React names its prop: `class` is `className`, an SVG
/// element's `stroke-width` `strokeWidth`.
fn react_name(name: &str, html: bool) -> String {
    if name.starts_with("data-") || name.starts_with("aria-") {
        return name.to_string();
    }
    match name {
        "class" => return "className".into(),
        "for" => return "htmlFor".into(),
        _ => {}
    }
    if !html {
        return super::svg::camel(name);
    }
    match name {
        "tabindex" => "tabIndex",
        "colspan" => "colSpan",
        "rowspan" => "rowSpan",
        "readonly" => "readOnly",
        "crossorigin" => "crossOrigin",
        "srcset" => "srcSet",
        "datetime" => "dateTime",
        "maxlength" => "maxLength",
        "accesskey" => "accessKey",
        "contenteditable" => "contentEditable",
        "playsinline" => "playsInline",
        "referrerpolicy" => "referrerPolicy",
        "cellpadding" => "cellPadding",
        "cellspacing" => "cellSpacing",
        n => n,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(nodes: &[DomNode]) -> String {
        serde_json::to_string(nodes).unwrap()
    }

    #[test]
    fn parses_as_the_page_does() {
        // Attributes as React names them, style as declarations, an
        // unclosed <p> closed by the next, entities, a void element.
        let out = fragment(r#"<p class="a" style="color: red; -webkit-text-stroke: 1px">x &amp; y&nbsp;<br>z<p data-k="1">w"#, "div", false);
        assert_eq!(
            json(&out),
            r#"[{"t":"p","s":{"color":"red","webkitTextStroke":"1px"},"a":{"className":"a"},"c":["x & y ",{"t":"br"},"z"]},{"t":"p","a":{"data-k":"1"},"c":["w"]}]"#
        );
        // SVG keeps its case and its attributes are React's.
        let out = fragment(r##"<svg viewBox="0 0 2 2"><linearGradient id="g"/><path stroke-width="2" xlink:href="#g"/></svg>"##, "span", false);
        assert_eq!(json(&out), r##"[{"t":"svg","a":{"viewBox":"0 0 2 2"},"c":[{"t":"linearGradient","a":{"id":"g"}},{"t":"path","a":{"strokeWidth":"2","xlinkHref":"#g"}}]}]"##);
        // Scripts don't run; in an <svg>'s element, it is SVG.
        assert_eq!(json(&fragment("<script>x()</script><b hidden>a</b>", "div", false)), r#"[{"t":"b","a":{"hidden":true},"c":["a"]}]"#);
        assert_eq!(json(&fragment(r#"<circle r="2"/>"#, "g", true)), r#"[{"t":"circle","a":{"r":"2"}}]"#);
    }

    #[test]
    fn expands_the_page() {
        let dom: Vec<DomNode> = serde_json::from_str(r#"[{"t":"div","c":[{"t":"span","a":{"dangerouslySetInnerHTML":"<i>a</i>b","id":"x"}},{"t":"style","a":{"dangerouslySetInnerHTML":"p{}"}}]}]"#).unwrap();
        let out = expand(&dom).unwrap();
        assert_eq!(json(&out), r#"[{"t":"div","c":[{"t":"span","a":{"id":"x"},"c":[{"t":"i","c":["a"]},"b"]},{"t":"style","a":{"dangerouslySetInnerHTML":"p{}"}}]}]"#);
        assert!(expand(&serde_json::from_str::<Vec<DomNode>>(r#"[{"t":"div","c":["a"]}]"#).unwrap()).is_none());
    }
}
