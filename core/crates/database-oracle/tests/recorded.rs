//! The decoders over a real Oracle 23ai's bytes, as OracleNIO's mock server
//! replays them (tests/recorded, Apache-2.0): the ACCEPT, the fast sign-in's
//! answer, the session's parameters, a query's describe, rows and end.

use std::path::Path;

use overterm_database_oracle::request::Caps;
use overterm_database_oracle::response::{self, Context, Message, Reading, Value};
use overterm_database_oracle::types;

/// A recording's packets, each whole with its header.
fn packets(name: &str) -> Vec<Vec<u8>> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/recorded").join(format!("{name}.hex"));
    let text = std::fs::read_to_string(path).expect("the recording");
    let lines: Vec<&str> = text.lines().filter(|it| !it.starts_with('#')).collect();
    lines
        .join("\n")
        .split("\n\n")
        .map(|paragraph| {
            paragraph
                .split_whitespace()
                .map(|it| u8::from_str_radix(it, 16).expect("hex"))
                .collect::<Vec<u8>>()
        })
        .filter(|it| !it.is_empty())
        .collect()
}

/// The capabilities after the recorded ACCEPT.
fn accepted() -> Caps {
    let accept = &packets("accept")[0];
    assert_eq!(accept[4], 2, "an ACCEPT");
    let read = response::accept(&accept[8..]).expect("whole");
    let mut caps = Caps::default();
    caps.adjust_for_protocol(read.version, read.options, read.flags);
    caps.sdu = read.sdu;
    caps
}

/// A response's messages, its packets fed in `cuts` pieces each.
fn read(name: &str, context: Context, cuts: usize) -> (Vec<Message>, Context) {
    let mut reading = Reading::new(context);
    reading.start();
    let mut ended = false;
    for packet in packets(name) {
        assert_eq!(packet[4], 6, "a data packet");
        let data = &packet[10..];
        let size = data.len().div_ceil(cuts).max(1);
        for piece in data.chunks(size) {
            assert!(!ended, "nothing after the end");
            ended = reading.feed(piece).expect("readable");
        }
    }
    assert!(ended, "{name} ends");
    let messages = reading.take();
    (messages, reading.context)
}

fn signed_in_context() -> Context {
    let (messages, context) =
        read("fast-auth", Context { caps: accepted(), ..Context::default() }, 1);
    assert!(matches!(messages[0], Message::Protocol(_)));
    context
}

#[test]
fn the_accept_offers_23ais_fast_sign_in() {
    let accept = &packets("accept")[0];
    let read = response::accept(&accept[8..]).expect("whole");
    assert_eq!(read.version, 319);
    assert_eq!(read.sdu, 8192);
    let caps = accepted();
    assert!(caps.fast_auth);
    assert!(caps.end_of_request);
    assert!(caps.large_sdu());
}

#[test]
fn the_fast_sign_in_answers_with_protocol_types_and_the_challenge() {
    let (messages, context) =
        read("fast-auth", Context { caps: accepted(), ..Context::default() }, 1);
    let kinds: Vec<&str> = messages
        .iter()
        .map(|it| match it {
            Message::Protocol(_) => "protocol",
            Message::DataTypes => "data types",
            Message::Parameters(_) => "parameters",
            Message::Error(error) if error.number == 0 => "the call's end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["protocol", "data types", "parameters", "the call's end"]);
    let Message::Parameters(pairs) = &messages[2] else { unreachable!() };
    let (data, flags) = &pairs["AUTH_VFR_DATA"];
    assert_eq!(*flags, overterm_database_oracle::auth::VERIFIER_12C);
    assert_eq!(data.len(), 32);
    assert_eq!(pairs["AUTH_SESSKEY"].0.len(), 64);
    assert!(pairs["AUTH_PBKDF2_VGEN_COUNT"].0.parse::<u32>().is_ok());
    assert!(pairs["AUTH_PBKDF2_SDER_COUNT"].0.parse::<u32>().is_ok());
    assert!(pairs.contains_key("AUTH_PBKDF2_CSK_SALT"));
    // The server's capabilities: UTF-8, AL16UTF16, 32K strings.
    assert_eq!(context.caps.charset, 873);
    assert_eq!(context.caps.ncharset, 2000);
    assert_eq!(context.caps.max_string_size, 32767);
    assert!(context.caps.end_of_request, "a 23.4 server keeps the end of request");
}

#[test]
fn the_signed_in_answer_names_the_session() {
    let (messages, _) = read("signed-in", signed_in_context(), 1);
    let pairs = messages
        .iter()
        .find_map(|it| match it {
            Message::Parameters(pairs) => Some(pairs),
            _ => None,
        })
        .expect("parameters");
    for key in ["AUTH_SVR_RESPONSE", "AUTH_SESSION_ID", "AUTH_SERIAL_NUM", "AUTH_VERSION_NO"] {
        assert!(pairs.contains_key(key), "{key}");
    }
}

fn statement_context() -> Context {
    Context { in_statement: true, ..signed_in_context() }
}

#[test]
fn a_query_describes_its_column_and_sends_its_row_and_end() {
    for cuts in [1, 2, 7, 50] {
        let (messages, context) = read("select-one", statement_context(), cuts);
        let columns = messages
            .iter()
            .find_map(|it| match it {
                Message::Describe(columns) => Some(columns.clone()),
                _ => None,
            })
            .expect("a describe");
        assert_eq!(columns.len(), 1);
        assert_eq!(columns[0].name, "'HELLO'");
        assert_eq!(types::type_name(&columns[0]), "CHAR");
        assert_eq!(context.columns, columns);
        let rows: Vec<Vec<Value>> = messages
            .iter()
            .filter_map(|it| match it {
                Message::Row(cells) => Some(cells.iter().flatten().cloned().collect()),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(types::text(&columns[0], &rows[0][0]).as_deref(), Some("hello"));
        let Some(Message::Error(end)) = messages.last() else { panic!("ends with its end") };
        assert_eq!(end.number, 1403);
        assert_eq!(end.message, "ORA-01403: no data found");
        assert_ne!(end.cursor, 0);
    }
}

#[test]
fn a_longer_query_sends_its_first_rows_and_asks_to_be_fetched() {
    let (messages, _) = read("select-many", statement_context(), 3);
    let Some(Message::Describe(columns)) = messages.first() else { panic!("a describe first") };
    assert_eq!(columns[0].name, "ID");
    assert_eq!(types::type_name(&columns[0]), "NUMBER");
    let values: Vec<String> = messages
        .iter()
        .filter_map(|it| match it {
            Message::Row(cells) => types::text(&columns[0], cells[0].as_ref()?),
            _ => None,
        })
        .collect();
    assert_eq!(values, ["1", "2"]);
    let Some(Message::Error(end)) = messages.last() else { panic!("ends with its end") };
    assert_eq!(end.number, 0, "more rows to fetch");
    assert_ne!(end.cursor, 0);
}

#[test]
fn logoff_is_answered_with_a_status() {
    let (messages, _) = read("logoff", signed_in_context(), 1);
    assert_eq!(messages, [Message::Status]);
}
