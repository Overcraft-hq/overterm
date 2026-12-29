//! What a Redis key's edits send (Swift's `RedisKeyModel`'s editing): a
//! string's or a JSON's text saved, a collection's value changed, added or
//! removed, its expiry set, a new key made. Each is the commands, in order;
//! the page runs them in one pipeline and the first error is the edit's.
//! Pure.

/// The types a new key may be.
pub const CREATABLE: [&str; 7] = ["string", "hash", "list", "set", "zset", "stream", "ReJSON-RL"];

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|it| (*it).to_owned()).collect()
}

/// Swift's `Double(text) != nil`: no blank around it.
fn is_number(text: &str) -> bool {
    text.parse::<f64>().is_ok()
}

/// A string's text — keeping its expiry — or a JSON's document, which must
/// be JSON.
pub fn save_text(kind: &str, key: &str, text: &str) -> Result<Vec<String>, String> {
    if kind == "ReJSON-RL" {
        if serde_json::from_str::<serde_json::Value>(text).is_err() {
            return Err("That isn't JSON.".into());
        }
        return Ok(words(&["JSON.SET", key, "$", text]));
    }
    // KEEPTTL: an edit doesn't take a key's expiry away.
    Ok(words(&["SET", key, text, "KEEPTTL"]))
}

/// A row's value changed: a hash field's value, a list element, a member's
/// score — or, for a set, the member itself. `first`: the row's first cell.
pub fn update(kind: &str, key: &str, first: &str, value: &str) -> Result<Vec<Vec<String>>, String> {
    Ok(match kind {
        "hash" => vec![words(&["HSET", key, first, value])],
        "list" => vec![words(&["LSET", key, first, value])],
        "zset" => {
            if !is_number(value) {
                return Err("A score is a number.".into());
            }
            vec![words(&["ZADD", key, value, first])]
        }
        "set" => vec![words(&["SREM", key, first]), words(&["SADD", key, value])],
        _ => return Err("Its values aren't changed here.".into()),
    })
}

/// A new field, element, member or entry, `values` as the type takes them:
/// field and value, an element, a member, member and score, or a stream's
/// fields and values.
pub fn add(kind: &str, key: &str, values: &[String], at_head: bool) -> Result<Vec<String>, String> {
    let mut command = match kind {
        "hash" => words(&["HSET", key]),
        "list" => words(&[if at_head { "LPUSH" } else { "RPUSH" }, key]),
        "set" => words(&["SADD", key]),
        "zset" => {
            let [member, score] = values else { return Err("A score is a number.".into()) };
            if !is_number(score) {
                return Err("A score is a number.".into());
            }
            return Ok(vec!["ZADD".into(), key.into(), score.clone(), member.clone()]);
        }
        "stream" => words(&["XADD", key, "*"]),
        _ => return Err("Nothing is added to it here.".into()),
    };
    command.extend(values.iter().cloned());
    Ok(command)
}

/// A row removed. A list has no "remove at": its element is first set to
/// `mark`, then the mark removed.
pub fn remove(kind: &str, key: &str, first: &str, mark: &str) -> Option<Vec<Vec<String>>> {
    Some(match kind {
        "hash" => vec![words(&["HDEL", key, first])],
        "set" => vec![words(&["SREM", key, first])],
        "zset" => vec![words(&["ZREM", key, first])],
        "stream" => vec![words(&["XDEL", key, first])],
        "list" => vec![words(&["LSET", key, first, mark]), words(&["LREM", key, "1", mark])],
        _ => return None,
    })
}

/// Its expiry: in `seconds`, or none (-1).
pub fn ttl(key: &str, seconds: i64) -> Vec<String> {
    if seconds < 0 {
        words(&["PERSIST", key])
    } else {
        vec!["EXPIRE".into(), key.into(), seconds.to_string()]
    }
}

/// A stream entry's fields as written, `field value` a line; a line with
/// no space left out.
pub fn stream_values(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let (field, value) = line.split_once(' ')?;
            (!field.is_empty() && !value.is_empty()).then(|| [field.to_owned(), value.to_owned()])
        })
        .flatten()
        .collect()
}

/// What a row's removal asks, named as Swift's sheet names it.
pub fn removal_title(kind: &str, first: &str) -> String {
    if kind == "stream" {
        format!("Delete entry {first}?")
    } else {
        format!("Delete “{first}”?")
    }
}

/// A new key's commands, `values` as [`add`] takes them (a string's or a
/// JSON's whole text first), then its expiry where one is given. Whether a
/// key of that name is there is asked first, by the caller (`EXISTS`).
pub fn create(
    key: &str,
    kind: &str,
    values: &[String],
    ttl: Option<i64>,
) -> Result<Vec<Vec<String>>, String> {
    if key.is_empty() {
        return Err("A key needs a name.".into());
    }
    let first = values.first().cloned();
    let mut command = match kind {
        "string" => vec!["SET".into(), key.into(), first.unwrap_or_default()],
        "ReJSON-RL" => {
            vec!["JSON.SET".into(), key.into(), "$".into(), first.unwrap_or_else(|| "{}".into())]
        }
        "hash" => words(&["HSET", key]),
        "list" => words(&["RPUSH", key]),
        "set" => words(&["SADD", key]),
        "zset" => {
            let ([member, score], true) = (values, values.get(1).is_some_and(|it| is_number(it)))
            else {
                return Err("A sorted set's first member needs a numeric score.".into());
            };
            vec!["ZADD".into(), key.into(), score.clone(), member.clone()]
        }
        "stream" => words(&["XADD", key, "*"]),
        _ => return Err(format!("Overterm doesn't make a {kind}.")),
    };
    if matches!(kind, "hash" | "list" | "set" | "stream") {
        command.extend(values.iter().cloned());
    }
    if command.len() < 3 {
        let label = crate::redis_keys::type_label(kind).to_lowercase();
        return Err(format!("A {label} needs a first value."));
    }
    let mut commands = vec![command];
    if let Some(seconds) = ttl.filter(|it| *it > 0) {
        commands.push(vec!["EXPIRE".into(), key.into(), seconds.to_string()]);
    }
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(commands: &[Vec<String>]) -> Vec<String> {
        commands.iter().map(|it| it.join(" ")).collect()
    }

    #[test]
    fn a_value_is_saved_as_its_type_takes_it() {
        assert_eq!(save_text("string", "k", "v").unwrap().join(" "), "SET k v KEEPTTL");
        assert_eq!(save_text("ReJSON-RL", "k", "{\"a\":1}").unwrap()[0], "JSON.SET");
        assert_eq!(save_text("ReJSON-RL", "k", "{a").unwrap_err(), "That isn't JSON.");
        assert_eq!(joined(&update("set", "k", "a", "b").unwrap()), ["SREM k a", "SADD k b"]);
        assert_eq!(update("zset", "k", "m", "x").unwrap_err(), "A score is a number.");
        assert_eq!(joined(&update("zset", "k", "m", "2.5").unwrap()), ["ZADD k 2.5 m"]);
        let pair = vec!["f".to_owned(), "v".to_owned()];
        assert_eq!(add("hash", "k", &pair, false).unwrap().join(" "), "HSET k f v");
        assert_eq!(add("list", "k", &pair[..1], true).unwrap().join(" "), "LPUSH k f");
        assert_eq!(add("zset", "k", &pair, false).unwrap_err(), "A score is a number.");
        let list = remove("list", "k", "3", "__m__").unwrap();
        assert_eq!(joined(&list), ["LSET k 3 __m__", "LREM k 1 __m__"]);
        assert_eq!(ttl("k", -1), ["PERSIST", "k"]);
        assert_eq!(ttl("k", 60).join(" "), "EXPIRE k 60");
        assert_eq!(stream_values("a 1\nnospace\nb two words"), ["a", "1", "b", "two words"]);
        assert_eq!(removal_title("stream", "1-0"), "Delete entry 1-0?");
    }

    #[test]
    fn a_new_key_needs_a_name_and_a_first_value() {
        assert_eq!(create("", "string", &[], None).unwrap_err(), "A key needs a name.");
        let made = create("k", "string", &["v".into()], Some(30)).unwrap();
        assert_eq!(joined(&made), ["SET k v", "EXPIRE k 30"]);
        assert_eq!(create("k", "list", &[], None).unwrap_err(), "A list needs a first value.");
        assert!(create("k", "zset", &["m".into(), "x".into()], None).is_err());
        assert_eq!(
            joined(&create("k", "zset", &["m".into(), "1".into()], Some(0)).unwrap()),
            ["ZADD k 1 m"]
        );
        assert_eq!(joined(&create("k", "ReJSON-RL", &[], None).unwrap()), ["JSON.SET k $ {}"]);
        assert!(create("k", "vectorset", &["x".into()], None).is_err());
    }
}
