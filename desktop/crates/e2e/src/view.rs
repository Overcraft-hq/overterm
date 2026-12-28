//! The window read as text: what a scenario looks at, instead of pixels or the
//! app's objects.
//!
//! A tree of what is drawn, each node its role, the id the code gave it if
//! any, and the words it shows; its text form a line a node, two spaces a
//! level:
//!
//! ```text
//! window "Overterm"
//!   strip
//!     tab #tab.1 [selected] "zsh"
//!     tab #tab.2 "build"
//!   pane #pane.1 [focused] "~/acme"
//! ```
//!
//! A role is one word; an id starts with `#`; states are `[a,b]`; the words
//! are quoted, `"` and `\` escaped, a line break as `\n`. The window writes this
//! form (the diagnostic mode can write it to a file too), and [`View::parse`]
//! reads it back.

use std::fmt::{self, Write as _};

/// One thing drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// What it is: `window`, `strip`, `tab`, `pane`, `button`, `field`, `row`…
    pub role: String,
    /// The id the code gave it, stable across runs; empty when none.
    pub id: String,
    /// What it is, as a flag: `selected`, `focused`, `disabled`, `hovered`…
    pub states: Vec<String>,
    /// The words it shows; empty when none. A secret's are never here.
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(role: &str) -> Self {
        Node { role: role.to_owned(), ..Node::default() }
    }

    pub fn id(mut self, id: &str) -> Self {
        id.clone_into(&mut self.id);
        self
    }

    pub fn text(mut self, text: &str) -> Self {
        text.clone_into(&mut self.text);
        self
    }

    pub fn state(mut self, state: &str) -> Self {
        self.states.push(state.to_owned());
        self
    }

    pub fn child(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }

    pub fn is(&self, state: &str) -> bool {
        self.states.iter().any(|it| it == state)
    }

    /// It and everything under it, depth first.
    pub fn walk(&self) -> Vec<&Node> {
        let mut all = vec![self];
        for child in &self.children {
            all.extend(child.walk());
        }
        all
    }
}

/// A whole window, read once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub roots: Vec<Node>,
}

impl View {
    /// Every node, depth first.
    pub fn nodes(&self) -> Vec<&Node> {
        self.roots.iter().flat_map(Node::walk).collect()
    }

    /// The node with this id.
    pub fn find(&self, id: &str) -> Option<&Node> {
        self.nodes().into_iter().find(|node| node.id == id)
    }

    /// Every node of this role.
    pub fn all(&self, role: &str) -> Vec<&Node> {
        self.nodes().into_iter().filter(|node| node.role == role).collect()
    }

    /// Whether any node shows these words, in part.
    pub fn shows(&self, words: &str) -> bool {
        self.nodes().iter().any(|node| node.text.contains(words))
    }

    /// Reads the text form back. An error names the line.
    pub fn parse(text: &str) -> Result<View, String> {
        let mut view = View::default();
        // The path of open nodes, as indexes from the roots.
        let mut path: Vec<usize> = Vec::new();
        for (number, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let indent = line.len() - line.trim_start_matches(' ').len();
            if indent % 2 != 0 || indent / 2 > path.len() {
                return Err(format!("line {}: indented {indent}", number + 1));
            }
            let node = parse_line(line.trim_start_matches(' '))
                .map_err(|why| format!("line {}: {why}", number + 1))?;
            path.truncate(indent / 2);
            let siblings = match path.split_first() {
                None => &mut view.roots,
                Some((first, rest)) => {
                    let mut at = &mut view.roots[*first];
                    for index in rest {
                        at = &mut at.children[*index];
                    }
                    &mut at.children
                }
            };
            siblings.push(node);
            path.push(siblings.len() - 1);
        }
        Ok(view)
    }
}

impl fmt::Display for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn line(node: &Node, depth: usize, out: &mut String) {
            for _ in 0..depth {
                out.push_str("  ");
            }
            out.push_str(&node.role);
            if !node.id.is_empty() {
                let _ = write!(out, " #{}", node.id);
            }
            if !node.states.is_empty() {
                let _ = write!(out, " [{}]", node.states.join(","));
            }
            if !node.text.is_empty() {
                out.push_str(" \"");
                for c in node.text.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            out.push('\n');
            for child in &node.children {
                line(child, depth + 1, out);
            }
        }
        let mut out = String::new();
        for root in &self.roots {
            line(root, 0, &mut out);
        }
        f.write_str(&out)
    }
}

fn parse_line(line: &str) -> Result<Node, String> {
    let (role, mut rest) = line.split_once(' ').unwrap_or((line, ""));
    if role.is_empty() || !role.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("a role is one word: {role:?}"));
    }
    let mut node = Node::new(role);
    if let Some(after) = rest.strip_prefix('#') {
        let (id, after) = after.split_once(' ').unwrap_or((after, ""));
        id.clone_into(&mut node.id);
        rest = after;
    }
    if let Some(after) = rest.strip_prefix('[') {
        let (states, after) = after.split_once(']').ok_or("a state list isn't closed")?;
        node.states = states.split(',').map(str::to_owned).collect();
        rest = after.strip_prefix(' ').unwrap_or(after);
    }
    if let Some(quoted) = rest.strip_prefix('"') {
        let body = quoted.strip_suffix('"').ok_or("words aren't closed")?;
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            node.text.push(match c {
                '\\' => match chars.next() {
                    Some('n') => '\n',
                    Some(c @ ('"' | '\\')) => c,
                    other => return Err(format!("\\{} isn't said here", other.unwrap_or(' '))),
                },
                c => c,
            });
        }
    } else if !rest.is_empty() {
        return Err(format!("after the role, unread: {rest:?}"));
    }
    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> View {
        View {
            roots: vec![
                Node::new("window").text("Overterm").child(
                    Node::new("strip")
                        .child(Node::new("tab").id("tab.1").state("selected").text("zsh"))
                        .child(Node::new("tab").id("tab.2").text("say \"hi\"\\\nnext")),
                ),
            ],
        }
    }

    #[test]
    fn read_back_as_it_was_written() {
        let view = window();
        let text = view.to_string();
        assert_eq!(View::parse(&text), Ok(view));
        assert!(text.contains("    tab #tab.1 [selected] \"zsh\"\n"));
    }

    #[test]
    fn looked_up_by_id_role_and_words() {
        let view = window();
        assert!(view.find("tab.1").is_some_and(|tab| tab.is("selected")));
        assert_eq!(view.all("tab").len(), 2);
        assert!(view.shows("hi"));
        assert!(!view.shows("bash"));
    }

    #[test]
    fn a_wrong_line_is_named() {
        assert_eq!(View::parse("window\n   tab"), Err("line 2: indented 3".to_owned()));
        assert_eq!(View::parse("window\n    tab"), Err("line 2: indented 4".to_owned()));
        assert!(View::parse("tab \"open").is_err_and(|why| why.contains("line 1")));
    }
}
