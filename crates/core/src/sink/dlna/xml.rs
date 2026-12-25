// SPDX-License-Identifier: Apache-2.0

//! Just enough XML for UPnP device descriptions and SOAP replies: elements,
//! attributes and text, with namespace prefixes dropped from names.
//! Comments, processing instructions, `<!DOCTYPE>` and CDATA are handled;
//! DTDs and external entities are not (and never fetched).

use thiserror::Error;

/// Largest document read.
pub const MAX_LEN: usize = 512 * 1024;
const MAX_DEPTH: usize = 64;

#[derive(Debug, Error, PartialEq)]
#[error("bad XML at byte {at}: {what}")]
pub struct XmlError {
    pub at: usize,
    pub what: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    /// The local name (no namespace prefix).
    pub name: String,
    /// Attributes by local name.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    /// The first child element named `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    /// The child elements.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The text directly inside, trimmed.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            if let Node::Text(t) = n {
                s.push_str(t);
            }
        }
        s.trim().to_string()
    }

    /// The trimmed text of the child `name`, if present and not empty.
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name)
            .map(Element::text)
            .filter(|t| !t.is_empty())
    }

    /// The first element named `name` at any depth, this one included.
    pub fn find(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.elements().find_map(|e| e.find(name))
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Escape text for an element or a double-quoted attribute.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str, at: usize) -> Result<String, XmlError> {
    if !s.contains('&') {
        return Ok(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').ok_or(XmlError {
            at,
            what: "unterminated entity",
        })?;
        let ent = &rest[..end];
        let c = match ent {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = ent.strip_prefix("#x").or(ent.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(dec) = ent.strip_prefix('#') {
                    dec.parse().ok()
                } else {
                    None
                };
                code.and_then(char::from_u32).ok_or(XmlError {
                    at,
                    what: "unknown entity",
                })?
            }
        };
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Parse a document and return its root element.
pub fn parse(doc: &str) -> Result<Element, XmlError> {
    if doc.len() > MAX_LEN {
        return Err(XmlError {
            at: MAX_LEN,
            what: "document too large",
        });
    }
    let b = doc.as_bytes();
    let mut i = 0;
    // Open elements; the bottom is a holder for the root.
    let mut stack: Vec<Element> = vec![Element::default()];
    let err = |at, what| XmlError { at, what };
    while i < b.len() {
        if b[i] != b'<' {
            let end = doc[i..].find('<').map_or(b.len(), |j| i + j);
            let text = &doc[i..end];
            if stack.len() > 1 {
                stack
                    .last_mut()
                    .expect("open element")
                    .children
                    .push(Node::Text(unescape(text, i)?));
            } else if !text.trim().is_empty() {
                return Err(err(i, "text outside the root element"));
            }
            i = end;
            continue;
        }
        let rest = &doc[i..];
        if rest.starts_with("<?") {
            i += rest.find("?>").ok_or(err(i, "unterminated <?"))? + 2;
        } else if rest.starts_with("<!--") {
            i += rest.find("-->").ok_or(err(i, "unterminated comment"))? + 3;
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").ok_or(err(i, "unterminated CDATA"))?;
            if stack.len() > 1 {
                stack
                    .last_mut()
                    .expect("open element")
                    .children
                    .push(Node::Text(rest[9..end].to_string()));
            }
            i += end + 3;
        } else if rest.starts_with("<!") {
            if rest.starts_with("<!DOCTYPE") && rest[..rest.find('>').unwrap_or(0)].contains('[') {
                return Err(err(i, "inline DTDs are not read"));
            }
            i += rest.find('>').ok_or(err(i, "unterminated <!"))? + 1;
        } else if rest.starts_with("</") {
            let end = rest.find('>').ok_or(err(i, "unterminated end tag"))?;
            let name = local(rest[2..end].trim());
            if stack.len() < 2 {
                return Err(err(i, "end tag without a start"));
            }
            let el = stack.pop().expect("open element");
            if el.name != name {
                return Err(err(i, "mismatched end tag"));
            }
            let parent = stack.last_mut().expect("holder");
            parent.children.push(Node::Element(el));
            i += end + 1;
            if stack.len() == 1 {
                // The root is closed; anything after is ignored but comments/space.
                break;
            }
        } else {
            let (el, len, empty) = start_tag(&doc[i..], i)?;
            i += len;
            if stack.len() == 1 && !stack[0].children.is_empty() {
                return Err(err(i, "more than one root element"));
            }
            if empty {
                stack
                    .last_mut()
                    .expect("open element")
                    .children
                    .push(Node::Element(el));
                if stack.len() == 1 {
                    break;
                }
            } else {
                if stack.len() > MAX_DEPTH {
                    return Err(err(i, "nested too deep"));
                }
                stack.push(el);
            }
        }
    }
    if stack.len() != 1 {
        return Err(err(b.len(), "unclosed element"));
    }
    match stack.pop().expect("holder").children.pop() {
        Some(Node::Element(root)) => Ok(root),
        _ => Err(err(0, "no root element")),
    }
}

/// Parse `<name attr="v" ...>` or `<name .../>` at the start of `s`.
fn start_tag(s: &str, at: usize) -> Result<(Element, usize, bool), XmlError> {
    let err = |what| XmlError { at, what };
    let b = s.as_bytes();
    let mut i = 1;
    let name_end = s[i..]
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .map(|j| i + j)
        .ok_or(err("unterminated start tag"))?;
    let name = &s[i..name_end];
    if name.is_empty() {
        return Err(err("empty tag name"));
    }
    let mut el = Element {
        name: local(name).to_string(),
        ..Default::default()
    };
    i = name_end;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i) {
            None => return Err(err("unterminated start tag")),
            Some(b'>') => return Ok((el, i + 1, false)),
            Some(b'/') if b.get(i + 1) == Some(&b'>') => return Ok((el, i + 2, true)),
            Some(_) => {}
        }
        let eq = s[i..]
            .find('=')
            .map(|j| i + j)
            .ok_or(err("bad attribute"))?;
        let key = s[i..eq].trim();
        i = eq + 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *b.get(i).ok_or(err("bad attribute"))?;
        if quote != b'"' && quote != b'\'' {
            return Err(err("unquoted attribute"));
        }
        let end = s[i + 1..]
            .find(quote as char)
            .map(|j| i + 1 + j)
            .ok_or(err("unterminated attribute"))?;
        let value = unescape(&s[i + 1..end], at)?;
        if key.is_empty() || key.contains(char::is_whitespace) {
            return Err(err("bad attribute"));
        }
        if !key.starts_with("xmlns") {
            el.attrs.push((local(key).to_string(), value));
        }
        i = end + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parses_elements_text_and_prefixes() {
        let doc = r#"<?xml version="1.0"?>
<!-- a comment -->
<s:Envelope xmlns:s="urn:x" s:encodingStyle="e">
  <s:Body><u:R xmlns:u="urn:y"><A>1 &amp; 2</A><B/><C><![CDATA[<raw>]]></C></u:R></s:Body>
</s:Envelope>"#;
        let root = parse(doc).unwrap();
        assert_eq!(root.name, "Envelope");
        assert_eq!(root.attr("encodingStyle"), Some("e"));
        let r = root.find("R").unwrap();
        assert_eq!(r.child_text("A").as_deref(), Some("1 & 2"));
        assert!(r.child("B").is_some());
        assert_eq!(r.child_text("B"), None);
        assert_eq!(r.child_text("C").as_deref(), Some("<raw>"));
    }

    #[test]
    fn test_entities_and_escape() {
        let root = parse("<a t='x&quot;y'>&lt;&#65;&#x42;&gt;</a>").unwrap();
        assert_eq!(root.attr("t"), Some("x\"y"));
        assert_eq!(root.text(), "<AB>");
        assert_eq!(
            escape("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&apos;"
        );
    }

    #[test]
    fn test_rejects_bad_documents() {
        for doc in [
            "",
            "<a>",
            "<a></b>",
            "<a x=1/>",
            "text",
            "<a>&bogus;</a>",
            "<!DOCTYPE a [<!ENTITY e 'x'>]><a>&e;</a>",
        ] {
            assert!(parse(doc).is_err(), "{doc:?}");
        }
        let deep = "<a>".repeat(100) + &"</a>".repeat(100);
        assert!(parse(&deep).is_err());
    }
}
