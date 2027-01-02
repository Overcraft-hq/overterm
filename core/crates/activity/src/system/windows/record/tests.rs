use super::*;
use crate::origin::Markers;

const BASE: u64 = 0x7ff0_0000_1000;

/// A process as the system lays it out, with its name behind its threads.
/// `states`: each thread's, and what it waits for.
fn made(entry: &Entry, created: u64, states: &[(u32, u32)], at: usize, is_last: bool) -> Vec<u8> {
    let name: Vec<u8> = entry.name.encode_utf16().flat_map(u16::to_ne_bytes).collect();
    let name_at = 0x100 + states.len() * 0x50;
    let length = (name_at + name.len()).next_multiple_of(8);
    let mut bytes = vec![0; length];
    let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
    let next = if is_last { 0 } else { length as u32 };
    put(0, &next.to_ne_bytes());
    put(0x04, &(states.len() as u32).to_ne_bytes());
    put(0x08, &entry.memory.to_ne_bytes());
    put(0x20, &created.to_ne_bytes());
    put(0x28, &(entry.cpu / 100).to_ne_bytes());
    put(0x38, &(name.len() as u16).to_ne_bytes());
    put(0x40, &(BASE + (at + name_at) as u64).to_ne_bytes());
    put(0x48, &entry.priority.to_ne_bytes());
    put(0x50, &u64::from(entry.id.pid).to_ne_bytes());
    put(0x58, &u64::from(entry.parent).to_ne_bytes());
    put(0x90, &entry.resident.to_ne_bytes());
    put(name_at, &name);
    for (number, (state, reason)) in states.iter().enumerate() {
        put(0x100 + number * 0x50 + 0x44, &state.to_ne_bytes());
        put(0x100 + number * 0x50 + 0x48, &reason.to_ne_bytes());
    }
    bytes
}

fn entry(pid: u32, parent: u32, name: &str) -> Entry {
    Entry {
        id: Id::new(pid, 1_700_000_000_000_000),
        parent,
        name: name.to_owned(),
        threads: 2,
        running_threads: 1,
        is_suspended: false,
        priority: 8,
        cpu: 5_000_000_000,
        memory: 40 << 20,
        resident: 90 << 20,
    }
}

/// 2023-11-14, as Windows counts.
const CREATED: u64 = (1_700_000_000_000_000 + 11_644_473_600_000_000) * 10;

#[test]
fn the_list_is_walked_from_one_to_the_next() {
    let idle = Entry { id: Id::new(0, 0), ..entry(0, 0, "") };
    let node = entry(4_242, 900, "node.exe");
    let app = Entry { is_suspended: true, running_threads: 0, ..entry(77, 4, "Ünlü.exe") };
    let secure = Entry { threads: 0, running_threads: 0, ..entry(108, 4, "Secure System") };
    let ended = Entry { threads: 0, running_threads: 0, ..entry(80, 900, "cl.exe") };
    let mut bytes = made(&idle, 0, &[(2, 0)], 0, false);
    bytes.extend(made(&node, CREATED, &[(2, 0), (5, 13)], bytes.len(), false));
    bytes.extend(made(&app, CREATED, &[(5, 5), (5, 5)], bytes.len(), false));
    bytes.extend(made(&secure, CREATED, &[], bytes.len(), false));
    bytes.extend(made(&ended, CREATED, &[], bytes.len(), true));
    let all = processes(Block { bytes: &bytes, base: BASE });
    let expected = [node, app, secure, ended];
    assert_eq!(all, expected);
    let status = expected.map(|entry| entry.process(User::ME).status);
    assert_eq!(status, [Status::Alive, Status::Stopped, Status::Alive, Status::Zombie]);

    // Cut anywhere, it is read as far as it goes.
    for length in 0..bytes.len() {
        let _ = processes(Block { bytes: &bytes[..length], base: BASE });
    }
    // A text that isn't in the block isn't read.
    assert_eq!(processes(Block { bytes: &bytes, base: BASE + (1 << 30) })[0].name, "");
    assert_eq!(processes(Block { bytes: &bytes, base: 0 })[0].name, "");
}

#[test]
fn a_users_identifier_is_as_long_as_it_says() {
    let sid = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0];
    let mut bytes = (BASE + 16).to_ne_bytes().to_vec();
    bytes.extend([0; 8]);
    bytes.extend(sid);
    bytes.extend([9; 12]);
    assert_eq!(Block { bytes: &bytes, base: BASE }.user().unwrap(), sid);
    assert_eq!(Block { bytes: &bytes[..24], base: BASE }.user(), None);
    assert_eq!(Block { bytes: &[], base: BASE }.user(), None);
}

#[test]
fn a_table_tells_each_sockets_process() {
    let row = |parts: &[&[u8]]| parts.concat();
    let number = |number: u32| number.to_ne_bytes();
    // A port is the first two of four bytes, and the other two mean nothing.
    let port = |port: u16| [port.to_be_bytes(), [7, 7]].concat();
    let table =
        |rows: &[Vec<u8>]| [&number(rows.len() as u32)[..], &rows.concat(), &[1; 9]].concat();

    let tcp = Table::ALL[0].read(&table(&[
        row(&[&number(2), &[127, 0, 0, 1], &port(3_000), &[0; 4], &port(999), &number(42)]),
        row(&[&number(5), &[10, 0, 0, 2], &port(50_000), &[1, 1, 1, 1], &port(443), &number(43)]),
    ]));
    assert_eq!(tcp.len(), 2);
    assert_eq!((tcp[0].0, tcp[0].1.to_string()), (42, "TCP 127.0.0.1:3000, listening".into()));
    assert_eq!((tcp[0].1.remote, tcp[0].1.families), (None, Families::V4));
    assert_eq!(tcp[1].1.to_string(), "TCP 10.0.0.2:50000 → 1.1.1.1:443, established");

    let any = [0; 16];
    let tcp6 = Table::ALL[1].read(&table(&[row(&[
        &any,
        &number(0),
        &port(3_000),
        &any,
        &number(0),
        &port(0),
        &number(2),
        &number(42),
    ])]));
    assert!(tcp6[0].0 == 42 && tcp6[0].1.is_listening() && tcp6[0].1.families == Families::V6);
    let udp = Table::ALL[2].read(&table(&[row(&[&[0; 4], &port(5_353), &number(9)])]));
    assert!(udp[0].0 == 9 && udp[0].1.is_bound_udp() && udp[0].1.local_port == 5_353);
    let udp6 = Table::ALL[3].read(&table(&[row(&[&any, &number(0), &port(53), &number(9)])]));
    assert!(udp6[0].0 == 9 && udp6[0].1.is_bound_udp() && udp6[0].1.local_port == 53);
    // More rows are said than there are.
    assert!(Table::ALL[0].read(&number(100)).is_empty() && Table::ALL[0].read(&[]).is_empty());
}

#[test]
fn a_command_line_is_cut_as_programs_cut_it() {
    let words = |line: &str| words(&line.encode_utf16().collect::<Vec<_>>());
    for (line, expected) in [
        ("", &[][..]),
        ("node", &["node"]),
        ("node  server.js\t--port 3000 ", &["node", "server.js", "--port", "3000"]),
        (r#""C:\Program Files\a b.exe" -x"#, &[r"C:\Program Files\a b.exe", "-x"]),
        (r#"a "b c" d"#, &["a", "b c", "d"]),
        (r#"a "b\"c" d\\ "e\\" f"#, &["a", "b\"c", r"d\\", r"e\", "f"]),
        (r#"a "b""c" "" d"#, &["a", "b\"c", "", "d"]),
        (r#"a b"c d"e"#, &["a", "bc de"]),
        (r#"a "never closed"#, &["a", "never closed"]),
        (r#"a C:\x\y\ "\\server\share""#, &["a", r"C:\x\y\", r"\\server\share"]),
    ] {
        assert_eq!(words(line), expected, "{line}");
    }
}

#[test]
fn cores_and_page_files_add_up() {
    let core = |times: [u64; 3]| {
        let mut bytes: Vec<u8> = times.iter().flat_map(|time| time.to_ne_bytes()).collect();
        bytes.resize(48, 0);
        bytes
    };
    let bytes = [core([700, 800, 200]), core([0, 50, 50])].concat();
    assert_eq!(cores(&bytes), [Core { busy: 300, all: 1_000 }, Core { busy: 100, all: 100 }]);
    let file = |next: u32, all: u32, used: u32| {
        let mut bytes = [next, all, used, used].map(u32::to_ne_bytes).concat();
        bytes.resize(32, 0);
        bytes
    };
    assert_eq!(page_files(&[file(32, 100, 10), file(0, 50, 5)].concat()), (15, 150));
    assert_eq!(page_files(&[]), (0, 0));
}

#[test]
fn only_the_marks_are_taken_from_an_environment() {
    let block = "=C:=C:\\work\0AWS_SECRET=s3cret\0OVERTERM_MCP_TOKEN=s3cret\0OVERTERM_TAB_ID=pane-7\0\
                 OVERTERM_TAB_IDS=no\0Path=C:\\\0\0OVERTERM_RUN=beyond the end\0";
    let read = |block: &str| Markers::read_wide(&block.encode_utf16().collect::<Vec<_>>());
    let markers = Markers { tab: Some("pane-7".into()), ..Markers::default() };
    assert_eq!(read(block), Some(markers.clone()));
    // Windows' names are the same in capitals and without.
    assert_eq!(read("Overterm_Tab_Id=pane-7\0\0"), Some(markers));
    assert_eq!(read("Path=C:\\\0TEMP=C:\\\0\0"), Some(Markers::default()));
}

/// Not that it has none: nobody can tell.
#[test]
fn what_one_of_gits_programs_starts_of_its_own_kind_doesnt_say() {
    let block = "MSYSTEM=MINGW64\0PATH=C:\\Program Files\\Git\0SYSTEMDRIVE=C:\0\
                 SYSTEMROOT=C:\\Windows\0WINDIR=C:\\Windows\0\0";
    let units: Vec<u16> = block.encode_utf16().collect();
    assert_eq!(Markers::read_wide(&units), None);
    assert_eq!(Markers::read_wide(&[0, 0]), None);
    assert_eq!(Markers::read_wide(&[]), None);
}

#[test]
fn what_is_open_is_a_number_and_a_kind() {
    let mut bytes = vec![0; 16 + 3 * 40];
    let mut put = |at: usize, value: u64| bytes[at..at + 8].copy_from_slice(&value.to_ne_bytes());
    put(0, 2);
    for (at, (number, kind)) in [(0x54, 37), (0x1_0004, 5), (0x58, 1)].into_iter().enumerate() {
        put(16 + at * 40, number);
        put(16 + at * 40 + 24, kind << 32 | 0x12_0089);
    }
    let held = |number, kind| Held { number, kind };
    assert_eq!(handles(&bytes), [held(0x54, 37), held(0x1_0004, 5)]);
    // It says there are more than there are.
    assert_eq!(handles(&bytes[..16 + 40]).len(), 1);
    assert!(handles(&[]).is_empty());
}
