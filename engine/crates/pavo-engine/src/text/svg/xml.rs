//! Đọc XML vừa đủ cho tài liệu SVG trong font: phần tử, thuộc tính, `id`. Chữ giữa các thẻ bị bỏ qua; thực thể
//! (`&amp;`) giữ nguyên dạng viết. Tài liệu tự khai thực thể (`<!DOCTYPE ... [`) bị từ chối.

use std::collections::HashMap;
use std::ops::Range;

/// Trần số phần tử của một tài liệu.
const MAX_NODES: usize = 1 << 16;

struct Node<'a> {
    name: &'a str,
    parent: Option<usize>,
    first_child: Option<usize>,
    next: Option<usize>,
    attributes: Range<usize>,
    /// Số byte của thẻ mở: tên và mọi thuộc tính.
    size: usize,
    /// Phần sau thẻ mở; rỗng khi thẻ tự đóng.
    content: &'a str,
}

/// Cây phần tử; phần tử là chỉ số, gốc là 0.
pub(in crate::text) struct Document<'a> {
    nodes: Vec<Node<'a>>,
    attributes: Vec<(&'a str, &'a str)>,
    ids: HashMap<&'a str, usize>,
}

/// Phần của `text` trước `end` và phần sau nó.
fn until<'a>(text: &'a str, end: &str) -> Option<(&'a str, &'a str)> {
    text.split_once(end)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

impl<'a> Document<'a> {
    /// `None` khi XML hỏng, có nhiều gốc, hoặc quá nhiều phần tử.
    pub(in crate::text) fn parse(text: &'a str) -> Option<Self> {
        let mut document = Self {
            nodes: Vec::new(),
            attributes: Vec::new(),
            ids: HashMap::new(),
        };
        // Phần tử đang mở, và con mới nhất của phần tử vừa đóng.
        let mut open: Option<usize> = None;
        let mut last_child: Vec<Option<usize>> = Vec::new();
        let mut rest = text;
        while let Some((_, tag)) = until(rest, "<") {
            rest = if let Some(comment) = tag.strip_prefix("!--") {
                until(comment, "-->")?.1
            } else if let Some(data) = tag.strip_prefix("![CDATA[") {
                until(data, "]]>")?.1
            } else if let Some(instruction) = tag.strip_prefix('?') {
                until(instruction, "?>")?.1
            } else if let Some(doctype) = tag.strip_prefix('!') {
                let (body, rest) = until(doctype, ">")?;
                if body.contains('[') {
                    return None;
                }
                rest
            } else if let Some(end) = tag.strip_prefix('/') {
                let (name, rest) = until(end, ">")?;
                let node = &document.nodes[open?];
                if node.name != name.trim_end_matches(is_space) {
                    return None;
                }
                open = node.parent;
                rest
            } else {
                let node = document.nodes.len();
                if node >= MAX_NODES || (open.is_none() && node > 0) {
                    return None;
                }
                let (name, attributes, closed, rest) = document.start_tag(tag)?;
                document.nodes.push(Node {
                    name,
                    parent: open,
                    first_child: None,
                    next: None,
                    attributes,
                    size: tag.len() - rest.len(),
                    content: if closed { "" } else { rest },
                });
                last_child.push(None);
                if let Some(parent) = open {
                    match last_child[parent].replace(node) {
                        Some(previous) => document.nodes[previous].next = Some(node),
                        None => document.nodes[parent].first_child = Some(node),
                    }
                }
                if let Some(id) = document.attribute(node, "id") {
                    document.ids.entry(id).or_insert(node);
                }
                if !closed {
                    open = Some(node);
                }
                rest
            };
        }
        (open.is_none() && !document.nodes.is_empty()).then_some(document)
    }

    /// Đọc thẻ mở, sau dấu `<`: tên, thuộc tính, có tự đóng không, và phần còn lại.
    fn start_tag(&mut self, tag: &'a str) -> Option<(&'a str, Range<usize>, bool, &'a str)> {
        let end = tag.find(|c| is_space(c) || matches!(c, '/' | '>'))?;
        let (name, mut rest) = tag.split_at(end);
        if name.is_empty() {
            return None;
        }
        let first = self.attributes.len();
        loop {
            rest = rest.trim_start_matches(is_space);
            if let Some(after) = rest.strip_prefix("/>") {
                return Some((name, first..self.attributes.len(), true, after));
            }
            if let Some(after) = rest.strip_prefix('>') {
                return Some((name, first..self.attributes.len(), false, after));
            }
            let (key, after) = until(rest, "=")?;
            let key = key.trim_end_matches(is_space);
            if key.is_empty()
                || key.contains(|c| is_space(c) || matches!(c, '<' | '>' | '"' | '\''))
            {
                return None;
            }
            let after = after.trim_start_matches(is_space);
            let quote = if after.starts_with('"') { "\"" } else { "'" };
            let (value, after) = until(after.strip_prefix(quote)?, quote)?;
            self.attributes.push((key, value));
            rest = after;
        }
    }

    /// Tên phần tử, bỏ tiền tố `svg:`. Phần tử của ngôn ngữ khác giữ tiền tố của nó.
    pub(in crate::text) fn name(&self, node: usize) -> &'a str {
        let name = self.nodes[node].name;
        name.strip_prefix("svg:").unwrap_or(name)
    }

    /// Chữ ngay sau thẻ mở, tới thẻ hay chú thích kế tiếp; thực thể giữ nguyên dạng viết.
    pub(in crate::text) fn text(&self, node: usize) -> &'a str {
        let content = self.nodes[node].content;
        content.split('<').next().unwrap_or_default()
    }

    /// Số byte phải đọc để biết hết về phần tử (không kể con).
    pub(super) fn size(&self, node: usize) -> usize {
        self.nodes[node].size
    }

    pub(super) fn attributes(&self, node: usize) -> &[(&'a str, &'a str)] {
        &self.attributes[self.nodes[node].attributes.clone()]
    }

    pub(in crate::text) fn attribute(&self, node: usize, name: &str) -> Option<&'a str> {
        let found = self.attributes(node).iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| *value)
    }

    pub(in crate::text) fn children(
        &self,
        node: usize,
    ) -> impl Iterator<Item = usize> + use<'_, 'a> {
        std::iter::successors(self.nodes[node].first_child, |child| {
            self.nodes[*child].next
        })
    }

    /// Phần tử đầu tiên có `id` này.
    pub(super) fn by_id(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    /// Đường từ gốc tới `node`, gồm cả hai.
    pub(super) fn path_to(&self, node: usize) -> Vec<usize> {
        let mut path: Vec<usize> =
            std::iter::successors(Some(node), |node| self.nodes[*node].parent).collect();
        path.reverse();
        path
    }

    /// Có phần tử tên `name` ở bất kỳ đâu.
    pub(super) fn contains(&self, name: &str) -> bool {
        (0..self.nodes.len()).any(|node| self.name(node) == name)
    }
}
