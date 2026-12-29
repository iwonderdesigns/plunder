//! Rebuild a small, inert HTML vocabulary from the parsed tree. Never copy
//! source markup, URLs, arbitrary attribute names or CSS into the reader.
use scraper::{ElementRef, Html, Node};

pub const MAX_SOURCE: usize = 1024 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RemoteImage {
    pub url: String,
    pub tracker: bool,
}

pub struct Document {
    pub markup: String,
    pub images: Vec<RemoteImage>,
}

fn remote_image(el: ElementRef<'_>) -> Option<RemoteImage> {
    let raw = el.attr("src")?;
    if raw.len() > 4096 || raw.chars().any(char::is_control) || raw.contains('\\') {
        return None;
    }
    let mut url = url::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.domain().is_none()
    {
        return None;
    }
    url.set_fragment(None);
    let tiny = |s: &str| {
        s.trim()
            .trim_end_matches("px")
            .parse::<f32>()
            .is_ok_and(|n| n <= 2.)
    };
    let tracker = ["width", "height"]
        .iter()
        .any(|name| el.attr(name).is_some_and(tiny))
        || el
            .attr("style")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .split(';')
            .any(|decl| {
                decl.split_once(':').is_some_and(|(k, v)| match k.trim() {
                    "width" | "height" | "max-width" | "max-height" => tiny(v),
                    "visibility" => v.trim() == "hidden",
                    "opacity" => v.trim() == "0",
                    _ => false,
                })
            })
        || [
            "pixel", "/open/", "/open.", "/track/", "/track.", "beacon", "/1x1", "/spacer.",
        ]
        .iter()
        .any(|s| url.path().to_ascii_lowercase().contains(s));
    Some(RemoteImage {
        url: url.into(),
        tracker,
    })
}

#[derive(Default)]
struct Output {
    markup: String,
    images: Vec<RemoteImage>,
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
                    let alt = el.attr("alt").unwrap_or("");
                    if self.images.len() < 32
                        && let Some(image) = remote_image(el)
                    {
                        self.visible = true;
                        self.markup
                            .push_str(&format!("<!--image-{}-->", self.images.len()));
                        self.images.push(image);
                        self.text(alt);
                        self.markup.push_str("<!--/image-->");
                    } else {
                        self.text(alt);
                    }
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

pub fn sanitize(source: &str) -> Option<Document> {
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
    (out.visible && out.markup.len() <= 2 * MAX_SOURCE).then_some(Document {
        markup: out.markup,
        images: out.images,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_layout_without_active_content() {
        let source = r#"<base href="https://invalid"><meta http-equiv=refresh content="0;url=x"><script>alert(1)</script><form>private</form><div hidden>secret</div><p style="display: none">preview</p><svg><text>bad</text></svg><table background="file:x"><tr><td style="color:#abc;background:url(x);text-align:center;position:fixed" onclick="x"><a href="javascript:x"><b>A &amp; B</b></a><img src="cid:x" alt="&lt;img&gt;"></td></tr></table>"#;
        assert_eq!(
            sanitize(source).unwrap().markup,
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

#[test]
fn isolates_image_urls_and_flags_likely_pixels() {
    let doc=sanitize(r#"<img src="https://cdn.example.org/p.jpg" alt="A &amp; B"><img width=1 src="https://cdn.example.org/a"><img style="height:1px" src="https://cdn.example.org/b"><img src="https://cdn.example.org/open.gif"><img src="http://cdn.example.org/c"><img src="data:x"><img src="https://user@cdn.example.org/x"><!--image-99-->"#).unwrap();
    assert_eq!(doc.images.len(), 4);
    assert!(!doc.images[0].tracker);
    assert!(doc.images[1..].iter().all(|i| i.tracker));
    assert!(doc.markup.contains("A &amp; B"));
    assert!(!doc.markup.contains("example.org") && !doc.markup.contains("99"));
}
