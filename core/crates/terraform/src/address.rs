//! What an address says: `module.net["eu.1"].aws_subnet.a[0]`.
//!
//! Read byte by byte: what has a meaning in one is ASCII, and no other character
//! has such a byte in it. A key in brackets may hold anything, its quotes and
//! backslashes after a backslash.

/// The module a resource is in, as its address has it; `None` for the root's.
pub fn module(address: &str) -> Option<&str> {
    let mut dots = Vec::new();
    walk(address, |at, byte, depth| {
        if byte == b'.' && depth == 0 {
            dots.push(at);
        }
    });
    let (mut start, mut end) = (0, None);
    // The dot after `module`, and the one after the call's name and key.
    for &[keyword, after] in dots.as_chunks::<2>().0 {
        if &address[start..keyword] != "module" {
            break;
        }
        end = Some(after);
        start = after + 1;
    }
    end.map(|end| &address[..end])
}

/// The address without its keys, as the configuration has it.
pub(crate) fn without_keys(address: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    walk(address, |at, byte, depth| match (byte, depth) {
        (b'[', 1) => {
            out.push_str(&address[from..at]);
            from = address.len();
        }
        (b']', 0) => from = at + 1,
        _ => {}
    });
    out + &address[from..]
}

/// Every byte that stands in no quotes, with how many brackets are open after it.
fn walk(address: &str, mut each: impl FnMut(usize, u8, usize)) {
    let (mut depth, mut is_quoted, mut is_escaped) = (0_usize, false, false);
    for (at, byte) in address.bytes().enumerate() {
        if is_quoted {
            match byte {
                _ if is_escaped => is_escaped = false,
                b'\\' => is_escaped = true,
                b'"' => is_quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => is_quoted = true,
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        each(at, byte, depth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_ends_where_its_resource_begins() {
        for (address, is) in [
            ("module.a[\"x.y\"].module.b.aws_x.y[0]", Some("module.a[\"x.y\"].module.b")),
            ("module.net.aws_vpc.main", Some("module.net")),
            ("module.a[\"\u{301}x.y\"].aws_x.z", Some("module.a[\"\u{301}x.y\"]")),
            ("module.a[\"x\\\"].aws_y.z\"].aws_x.z", Some("module.a[\"x\\\"].aws_y.z\"]")),
            ("module.a.data.aws_ami.b", Some("module.a")),
            ("aws_vpc.main", None),
            ("module.x", None),
            ("action.local_command.acme", None),
            ("", None),
            ("module.", None),
        ] {
            assert_eq!(module(address), is, "{address}");
        }
    }

    #[test]
    fn keys_are_left_out_wherever_they_are() {
        for (address, is) in [
            ("module.a[\"x]y\"].module.b[1].aws_x.y[\"[\\\"\"]", "module.a.module.b.aws_x.y"),
            ("aws_x.y", "aws_x.y"),
            ("aws_x.y[0]", "aws_x.y"),
            ("aws_x.y[\"a", "aws_x.y"),
        ] {
            assert_eq!(without_keys(address), is, "{address}");
        }
    }
}
