//! Rebuild a small, inert HTML vocabulary from the parsed tree. Never copy
//! source markup, URLs, arbitrary attribute names or CSS into the reader.
use scraper::{ElementRef, Html, Node};

pub const MAX_SOURCE: usize = 1024 * 1024;

#[derive(Default)]
struct Output {
    markup: String,
    nodes: usize,
    visible: bool,
}

fn styles(source: &str) -> String {
    let mut css = String::new();
    for declaration in source.split(';').take(32) {
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        let safe = match name {
            "color" | "background-color" | "background" => {
                value.strip_prefix('#').is_some_and(|hex| {
                    matches!(hex.len(), 3 | 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
                })
            }
            "text-align" => matches!(value, "left" | "right" | "center" | "justify"),
            "font-weight" => matches!(value, "normal" | "bold" | "600" | "700"),
            "font-style" => value == "italic",
            "font-size" => value
                .strip_suffix("px")
                .is_some_and(|v| v.parse::<u8>().is_ok_and(|n| (11..=40).contains(&n))),
            "padding" => {
                (1..=4).contains(&value.split_ascii_whitespace().count())
                    && value.split_ascii_whitespace().all(|s| {
                        s == "0"
                            || s.strip_suffix("px")
                                .is_some_and(|v| v.parse::<u8>().is_ok_and(|n| n <= 32))
                    })
            }
            _ => false,
        };
        if safe {
            css.push_str(name);
            css.push(':');
            css.push_str(value);
            css.push(';');
        }
    }
    css
}

impl Output {
    fn text(&mut self, value: &str) {
        self.visible |= !value.trim().is_empty();
        self.markup.push_str(
            &value
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        );
    }

    fn visit(&mut self, parent: ElementRef<'_>, depth: usize) -> Option<()> {
        if depth > 48 {
            return None;
        }
        for child in parent.children() {
            self.nodes += 1;
            if self.nodes > 20000 || self.markup.len() > 2 * MAX_SOURCE {
                return None;
            }
            if let Node::Text(text) = child.value() {
                self.text(text);
                continue;
            }
            let Some(el) = ElementRef::wrap(child) else {
                continue;
            };
            // Preheaders often contain a second, hidden copy of the subject.
            if el.attr("hidden").is_some()
                || el.attr("style").is_some_and(|style| {
                    style.split(';').any(|decl| {
                        decl.split_once(':').is_some_and(|(key, value)| {
                            key.trim().eq_ignore_ascii_case("display")
                                && value.trim().eq_ignore_ascii_case("none")
                        })
                    })
                })
            {
                continue;
            }
            let name = el.value().name();
            match name {
                "script" | "style" | "form" | "template" | "iframe" | "object" | "embed"
                | "svg" | "math" | "video" | "audio" | "textarea" | "select" | "button"
                | "noscript" => continue,
                "img" => {
                    self.text(el.attr("alt").unwrap_or(""));
                    continue;
                }
                "br" | "hr" => {
                    self.markup
                        .push_str(if name == "br" { "<br>" } else { "<hr>" });
                    continue;
                }
                "p" | "div" | "span" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "strong" | "b"
                | "i" | "em" | "u" | "s" | "small" | "sup" | "sub" | "blockquote" | "pre"
                | "code" | "ul" | "ol" | "li" | "table" | "tbody" | "thead" | "tfoot" | "tr"
                | "td" | "th" | "center" => (),
                _ => {
                    self.visit(el, depth + 1)?;
                    continue;
                }
            }
            self.markup.push('<');
            self.markup.push_str(name);
            let css = styles(el.attr("style").unwrap_or(""));
            if !css.is_empty() {
                self.markup.push_str(" style=\"");
                self.markup.push_str(&css);
                self.markup.push('"');
            }
            self.markup.push('>');
            self.visit(el, depth + 1)?;
            self.markup.push_str("</");
            self.markup.push_str(name);
            self.markup.push('>');
        }
        Some(())
    }
}

pub fn sanitize(source: &str) -> Option<String> {
    if source.len() > MAX_SOURCE {
        return None;
    }
    let doc = Html::parse_document(source);
    let body = doc
        .root_element()
        .child_elements()
        .find(|e| e.value().name() == "body")?;
    let mut out = Output::default();
    out.visit(body, 0)?;
    (out.visible && out.markup.len() <= 2 * MAX_SOURCE).then_some(out.markup)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_layout_without_active_content() {
        let source = r#"<base href="https://invalid"><meta http-equiv=refresh content="0;url=x"><script>alert(1)</script><form>private</form><div hidden>secret</div><p style="display: none">preview</p><svg><text>bad</text></svg><table background="file:x"><tr><td style="color:#abc;background:url(x);text-align:center;position:fixed" onclick="x"><a href="javascript:x"><b>A &amp; B</b></a><img src="cid:x" alt="&lt;img&gt;"></td></tr></table>"#;
        assert_eq!(
            sanitize(source).unwrap(),
            r#"<table><tbody><tr><td style="color:#abc;text-align:center;"><b>A &amp; B</b>&lt;img&gt;</td></tr></tbody></table>"#
        );
    }
    #[test]
    fn falls_back_on_empty_or_excessive_content() {
        for s in [
            "<img src=x>".into(),
            "a".repeat(MAX_SOURCE + 1),
            "<div>".repeat(50) + "x",
            "<br>".repeat(20001),
        ] {
            assert!(sanitize(&s).is_none())
        }
    }
}
