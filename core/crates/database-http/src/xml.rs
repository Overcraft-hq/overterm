//! Just enough XML for S3's answers (Swift's `XMLTree`): elements, their
//! text, the five entities and numeric references. No attributes are
//! kept, no namespaces read; a declaration, a comment or a CDATA's markers
//! are skipped. Pure.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|it| it.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |it| it.name == name)
    }

    pub fn value(&self, name: &str) -> Option<String> {
        self.child(name).map(|it| it.text.clone())
    }
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|it| *it <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let char = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|it| u32::from_str_radix(it, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|it| it.parse().ok()))
                .and_then(char::from_u32),
        };
        match char {
            Some(char) => {
                out.push(char);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The document's root element; `None` where there is none, or the tags
/// don't close in order.
pub fn parse(data: &[u8]) -> Option<Node> {
    let text = std::str::from_utf8(data).ok()?;
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut rest = text;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            stack.last_mut()?.text.push_str(&unescaped(rest));
            break;
        };
        stack.last_mut()?.text.push_str(&unescaped(&rest[..at]));
        rest = &rest[at..];
        if let Some(inner) = rest.strip_prefix("<![CDATA[") {
            let end = inner.find("]]>")?;
            stack.last_mut()?.text.push_str(&inner[..end]);
            rest = &inner[end + 3..];
            continue;
        }
        if rest.starts_with("<!--") {
            rest = &rest[rest.find("-->")? + 3..];
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = &rest[rest.find('>')? + 1..];
            continue;
        }
        let end = rest.find('>')?;
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let done = stack.pop()?;
            if done.name != name.trim() || stack.is_empty() {
                return None;
            }
            stack.last_mut()?.children.push(done);
            continue;
        }
        let closed = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name = tag.split_whitespace().next().unwrap_or_default().to_owned();
        let node = Node { name, ..Node::default() };
        if closed {
            stack.last_mut()?.children.push(node);
        } else {
            stack.push(node);
        }
    }
    if stack.len() != 1 {
        return None;
    }
    stack.pop()?.children.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_s3_answer_reads() {
        let data = br#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>b</Name><!-- a note -->
<Contents><Key>a&amp;b &lt;c&gt; &#233;</Key><Size>3</Size></Contents><Contents><Key>x</Key><Empty/></Contents>
<IsTruncated>false</IsTruncated></ListBucketResult>"#;
        let tree = parse(data).unwrap();
        assert_eq!(tree.name, "ListBucketResult");
        assert_eq!(tree.value("Name").as_deref(), Some("b"));
        let keys: Vec<String> = tree.all("Contents").filter_map(|it| it.value("Key")).collect();
        assert_eq!(keys, ["a&b <c> é", "x"]);
        assert!(parse(b"<a><b></a>").is_none(), "tags out of order");
        assert!(parse(b"not xml").is_none());
    }
}
