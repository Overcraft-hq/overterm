//! A log's lines from before what the kubelet keeps, asked of the Loki that a context's
//! settings name (`loki`), and the traces that lines tell of, for its Tempo (`tempo`).
//!
//! The query is made here and shown before it is run: nothing is asked of Loki by itself.
//! Its lines go in front of the log's, each marked as Loki's.

use overterm_database::connection::{Connection, Kind};
use overterm_database::observability::{self, LokiLine};
use overterm_logs::line::{LogLine, Stream};

/// How far back from the oldest line shown one press reads.
pub const WINDOW: i64 = 6 * 3_600 * NANOS;
/// As many lines at most come of one press.
pub const LIMIT: usize = 500;
/// Where a line of Loki's says it is from.
pub const SOURCE: &str = "loki";
/// So many traces are offered of the lines that are picked.
pub const TRACES: usize = 3;
const NANOS: i64 = 1_000_000_000;

/// What one press runs. Times are in nanoseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The saved connection, by its name.
    pub connection: String,
    pub query: String,
    pub start: i64,
    pub end: i64,
    /// As many lines at most.
    pub limit: usize,
}

impl Plan {
    /// What is said before it is run, the query on its own line.
    pub fn said(&self, now: i64) -> [String; 2] {
        let before = match now.saturating_sub(self.end) < 60 * NANOS {
            true => "now".to_owned(),
            false => format!("the oldest line shown ({})", stamp(self.end / NANOS * NANOS)),
        };
        let hours = (self.end - self.start) / (3_600 * NANOS);
        let what = format!(
            "Runs this LogQL on the Loki connection “{}”, over the {hours} hours before {before}, \
             {} lines at most:",
            self.connection, self.limit
        );
        [what, self.query.clone()]
    }
}

/// The lines before `oldest`, or before now where none shows. None of no pods.
pub fn plan(
    connection: &str,
    namespace: &str,
    pods: &[String],
    container: Option<&str>,
    oldest: Option<i64>,
    now: i64,
) -> Option<Plan> {
    let query = selector(namespace, pods, container)?;
    let end = oldest.unwrap_or(now).min(now);
    Some(Plan { connection: connection.into(), query, start: end - WINDOW, end, limit: LIMIT })
}

/// `{namespace="shop", pod="web-1", container="app"}`, by the labels that Promtail and
/// Grafana's chart give a pod's stream; of several pods one expression.
pub fn selector(namespace: &str, pods: &[String], container: Option<&str>) -> Option<String> {
    let mut names: Vec<&str> = pods.iter().map(String::as_str).collect();
    names.sort_unstable();
    names.dedup();
    let pods = match names.as_slice() {
        [] => return None,
        [one] => format!("pod={}", quoted(one)),
        many => {
            let many: Vec<_> = many.iter().map(|it| escaped(it)).collect();
            format!("pod=~{}", quoted(&format!("^({})$", many.join("|"))))
        }
    };
    let container = container.filter(|it| !it.is_empty());
    let container = container.map(|it| format!(", container={}", quoted(it))).unwrap_or_default();
    Some(format!("{{namespace={}, {pods}{container}}}", quoted(namespace)))
}

/// As LogQL writes a text.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What an expression means something by, as itself.
fn escaped(name: &str) -> String {
    let mut all = String::new();
    for it in name.chars() {
        if "\\.+*?()|[]{}^$".contains(it) {
            all.push('\\');
        }
        all.push(it);
    }
    all
}

fn stamp(nanos: i64) -> String {
    jiff::Timestamp::from_nanosecond(nanos.into()).map(|it| it.to_string()).unwrap_or_default()
}

/// When the first line was written that says when.
pub fn oldest(lines: &[LogLine]) -> Option<i64> {
    let time = |it: &LogLine| it.timestamp.as_deref()?.parse::<jiff::Timestamp>().ok();
    i64::try_from(lines.iter().find_map(time)?.as_nanosecond()).ok()
}

/// Loki's lines as a log's, oldest first. What isn't before `end` is there already. Of
/// several pods' each says whose it is.
pub fn lines(mut found: Vec<LokiLine>, end: i64, is_merged: bool) -> Vec<LogLine> {
    found.retain(|it| it.nanos < end);
    found.sort_by_key(|it| (it.nanos, it.index));
    let line = |it: LokiLine| {
        let source = match is_merged {
            true => {
                let pod = it.labels.get("pod").map_or("?", String::as_str);
                format!("{SOURCE} · {pod}")
            }
            false => SOURCE.to_owned(),
        };
        let line = LogLine::parse(&it.line, Stream::Stdout, false, Some(&source), None);
        LogLine { timestamp: Some(stamp(it.nanos)), ..line }
    };
    found.into_iter().map(line).collect()
}

/// The traces that lines tell of (`traceID=…`, `"trace_id":"…"`), the first one first.
pub fn traces<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut all = Vec::new();
    for line in lines.into_iter().flat_map(str::lines) {
        if let Some(id) = observability::trace_id(line, &Default::default())
            && !all.contains(&id)
        {
            all.push(id);
        }
    }
    all.truncate(TRACES);
    all
}

/// The saved connection that a setting names, where it is of the kind.
pub fn named<'a>(
    name: Option<&str>,
    kind: Kind,
    saved: &'a [Connection],
) -> Option<&'a Connection> {
    let name = name.map(str::trim).filter(|it| !it.is_empty())?;
    saved.iter().find(|it| it.kind == kind && it.name == name)
}

/// The Tempo that is named, else the only one there is.
pub fn tempo<'a>(name: Option<&str>, saved: &'a [Connection]) -> Option<&'a Connection> {
    named(name, Kind::Tempo, saved).or_else(|| {
        let mut all = saved.iter().filter(|it| it.kind == Kind::Tempo);
        all.next().filter(|_| all.next().is_none())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000 * NANOS;

    fn pods(names: &[&str]) -> Vec<String> {
        names.iter().map(|it| (*it).to_owned()).collect()
    }

    fn line(before: i64, pod: &str, line: &str) -> LokiLine {
        let labels = [("pod".to_owned(), pod.to_owned())].into();
        LokiLine { nanos: NOW - before * NANOS, labels, line: line.into(), index: 0 }
    }

    #[test]
    fn a_log_is_asked_for_by_its_labels() {
        let of = |names: &[&str], container| selector("shop", &pods(names), container);
        let one = r#"{namespace="shop", pod="billing-7f", container="app"}"#;
        assert_eq!(of(&["billing-7f"], Some("app")).unwrap(), one);
        assert_eq!(of(&["web-1"], None).unwrap(), r#"{namespace="shop", pod="web-1"}"#);
        let many = r#"{namespace="shop", pod=~"^(web-a|web-b)$"}"#;
        assert_eq!(of(&["web-b", "web-a", "web-a"], None).unwrap(), many);
        let escaped = r#"{namespace="shop", pod=~"^(a\\.b|c)$"}"#;
        assert_eq!(of(&["a.b", "c"], None).unwrap(), escaped);
        assert_eq!(quoted(r#"x"y\z"#), r#""x\"y\\z""#);
        assert_eq!(of(&[], Some("app")), None);
    }

    #[test]
    fn it_is_read_from_before_the_oldest_line() {
        let oldest = NOW - 600 * NANOS;
        let it = plan("Logs", "shop", &pods(&["p"]), Some("app"), Some(oldest), NOW).unwrap();
        assert_eq!((it.start, it.end), (oldest - WINDOW, oldest));
        let [what, query] = it.said(NOW);
        assert!(what.contains("connection “Logs”, over the 6 hours before the oldest"), "{what}");
        assert!(what.contains("(2027-01-15T07:50:00Z)"), "{what}");
        assert_eq!(query, r#"{namespace="shop", pod="p", container="app"}"#);
        let it = plan("L", "shop", &pods(&["p"]), None, None, NOW).unwrap();
        assert!(it.said(NOW)[0].contains("before now"));
        assert_eq!(plan("L", "shop", &[], None, None, NOW), None);
    }

    #[test]
    fn its_lines_are_marked_and_none_comes_twice() {
        let found = vec![
            line(1, "web-a", "second"),
            line(5, "web-b", "level=error msg=first"),
            line(0, "web-a", "already shown"),
        ];
        let all = lines(found.clone(), NOW, false);
        assert!(all[0].plain().contains("first") && all[1].message == "second");
        assert!(all.iter().all(|it| it.source.as_deref() == Some("loki")));
        assert_eq!(oldest(&all), Some(NOW - 5 * NANOS));
        let all = lines(found, NOW, true);
        let sources: Vec<_> = all.iter().filter_map(|it| it.source.as_deref()).collect();
        assert_eq!(sources, ["loki · web-b", "loki · web-a"]);
    }

    #[test]
    fn a_trace_is_found_once_and_three_at_most() {
        let text = "level=error msg=\"failed\" traceID=4bf92f3577b34da6a3ce929d0e0e4736\n\
            {\"trace_id\":\"0af7651916cd43dd8448eb211c80319c\",\"msg\":\"x\"}\n\
            no trace here\n\
            again traceID=4bf92f3577b34da6a3ce929d0e0e4736";
        let both = ["4bf92f3577b34da6a3ce929d0e0e4736", "0af7651916cd43dd8448eb211c80319c"];
        assert_eq!(traces([text]), both);
        assert!(traces(["trace=xyz"]).is_empty());
        let many: Vec<_> = (0..5).map(|it| format!("traceID=4bf92f3577b34da{it}")).collect();
        assert_eq!(traces(many.iter().map(String::as_str)).len(), TRACES);
    }

    #[test]
    fn a_connection_is_of_its_name_and_kind() {
        let made = |id: &str, name: &str, kind| Connection::new(id, name, kind);
        let all = [made("1", "Logs", Kind::Tempo), made("2", "Logs", Kind::Loki)];
        let id = |it: Option<&Connection>| it.map(|it| it.id.clone());
        assert_eq!(id(named(Some(" Logs "), Kind::Loki, &all)).unwrap(), "2");
        assert!(named(Some(" "), Kind::Loki, &all).is_none());
        assert!(named(Some("Other"), Kind::Loki, &all).is_none());
        assert!(named(None, Kind::Loki, &all).is_none());
        // The only Tempo needs no name; of two one is to be chosen.
        assert_eq!(id(tempo(None, &all)).unwrap(), "1");
        let two = [all[0].clone(), made("3", "Traces", Kind::Tempo)];
        assert!(tempo(None, &two).is_none());
        assert_eq!(id(tempo(Some("Traces"), &two)).unwrap(), "3");
    }
}
