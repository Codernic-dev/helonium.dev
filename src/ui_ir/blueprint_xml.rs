// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use super::blueprint::{UiBlueprint, UiBlueprintNode, UiBlueprintProp};

#[derive(Clone, Debug)]
struct XmlElem {
    tag: String,
    attrs: BTreeMap<String, String>,
    children: Vec<XmlElem>,
}

struct XmlCursor<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> XmlCursor<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            if self.src[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            } else if self.src[self.pos..].starts_with(b"<!--") {
                if let Some(end) = find_bytes(&self.src[self.pos + 4..], b"-->") {
                    self.pos += 4 + end + 3;
                } else {
                    self.pos = self.src.len();
                }
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn take_ident(&mut self) -> Result<String, String> {
        let start = self.pos;
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("XML expected identifier at byte {}", self.pos));
        }
        Ok(String::from_utf8_lossy(&self.src[start..self.pos]).into_owned())
    }

    fn take_quoted(&mut self) -> Result<String, String> {
        let q = self.peek().ok_or("XML unexpected EOF before quote")?;
        if q != b'"' && q != b'\'' {
            return Err(format!("XML expected quote at byte {}", self.pos));
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.src.len() && self.src[self.pos] != q {
            self.pos += 1;
        }
        if self.pos >= self.src.len() {
            return Err("XML unterminated string attribute".to_string());
        }
        let val = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
        self.pos += 1;
        Ok(val.replace("&gt;", ">").replace("&lt;", "<").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
    }

    fn parse_attrs(&mut self) -> Result<(BTreeMap<String, String>, bool), String> {
        let mut attrs = BTreeMap::new();
        while self.pos < self.src.len() {
            self.skip_ws();
            if self.src[self.pos..].starts_with(b"/>") {
                self.pos += 2;
                return Ok((attrs, true));
            }
            if self.peek() == Some(b'>') {
                self.pos += 1;
                return Ok((attrs, false));
            }
            let k = self.take_ident()?;
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return Err(format!("XML expected `=` after `{k}`"));
            }
            self.pos += 1;
            self.skip_ws();
            attrs.insert(k, self.take_quoted()?);
        }
        Err("XML unterminated tag attributes".to_string())
    }

    fn parse_elem(&mut self) -> Result<XmlElem, String> {
        self.skip_ws();
        if self.peek() != Some(b'<') {
            return Err(format!("XML expected `<` at byte {}", self.pos));
        }
        self.pos += 1;
        let tag = self.take_ident()?;
        let (attrs, self_closed) = self.parse_attrs()?;
        if self_closed {
            return Ok(XmlElem { tag, attrs, children: Vec::new() });
        }
        let mut children = Vec::new();
        while self.pos < self.src.len() {
            self.skip_ws();
            if self.src[self.pos..].starts_with(b"</") {
                self.pos += 2;
                let close = self.take_ident()?;
                self.skip_ws();
                if self.peek() != Some(b'>') {
                    return Err(format!("XML expected `>` closing `{close}`"));
                }
                self.pos += 1;
                if close != tag {
                    return Err(format!("XML mismatched closing tag `</{close}>` for `<{tag}>`"));
                }
                return Ok(XmlElem { tag, attrs, children });
            }
            children.push(self.parse_elem()?);
        }
        Err(format!("XML unclosed tag `<{tag}>`"))
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn parse_xml_blueprint(raw: &str) -> Result<UiBlueprint, String> {
    let mut cur = XmlCursor { src: raw.as_bytes(), pos: 0 };
    let root = cur.parse_elem()?;
    if root.tag != "component" {
        return Err(format!("XML blueprint root must be `<component>`, got `<{}>`", root.tag));
    }
    let name = root.attrs.get("name").cloned().ok_or("XML `<component>` requires `name`")?;
    let level = root.attrs.get("level").cloned().unwrap_or_else(|| "organism".into());
    let layer = root.attrs.get("layer").cloned().unwrap_or_else(|| "widgets".into());
    let slice = root.attrs.get("slice").cloned().unwrap_or_default();
    let requires = root.attrs.get("requires").cloned();
    let mut props = Vec::new();
    let mut tree = None;
    for ch in &root.children {
        if ch.tag == "props" {
            for p in ch.children.iter().filter(|n| n.tag == "prop") {
                let pn = p.attrs.get("name").cloned().ok_or("`<prop>` requires `name`")?;
                let pt = p.attrs.get("type").cloned().unwrap_or_else(|| "str".into());
                props.push(UiBlueprintProp { name: pn, ty: pt });
            }
        } else if ch.tag == "tree" {
            let first = ch.children.first().ok_or("`<tree>` must contain a root UI node")?;
            tree = Some(xml_to_node(first));
        }
    }
    let tree = tree.ok_or("XML `<component>` requires a `<tree>` child")?;
    Ok(UiBlueprint { name, level, layer, slice, props, requires, tree })
}

fn xml_to_node(el: &XmlElem) -> UiBlueprintNode {
    UiBlueprintNode {
        kind: el.tag.clone(),
        attrs: el.attrs.clone(),
        children: el.children.iter().map(xml_to_node).collect(),
    }
}
