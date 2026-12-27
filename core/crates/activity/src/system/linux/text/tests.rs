use super::*;

const STAT: &str = "4242 (a (b) c d) S 4100 4242 4100 34819 4242 4194304 1500 20 0 0 250 50 1 2 \
                    20 5 11 0 360050 123456789 2560 18446744073709551615 1 1 0 0 0 0 0 4096 17 0";

#[test]
fn a_stat_is_read_whatever_the_program_calls_itself() {
    let stat = Stat::read(STAT.as_bytes()).unwrap();
    assert_eq!((stat.pid, &*stat.name, stat.state), (4242, "a (b) c d", 'S'));
    assert_eq!((stat.parent, stat.group, stat.session), (4100, 4242, 4100));
    assert_eq!((stat.terminal, stat.terminal_group), (Some(34_819), Some(4242)));
    assert_eq!((stat.cpu, stat.priority, stat.nice, stat.threads), (300, 20, 5, 11));
    assert_eq!((stat.start, stat.resident), (360_050, 2_560));
    // A hundred to a second.
    assert_eq!(stat.id(100), Id::new(4242, 3_600_500_000));

    let none = "2 (kthreadd) S 0 0 0 0 -1 2129984 0 0 0 0 0 7 0 0 20 0 1 0 1 0 0 1 0 0 0 0 0 0 0";
    let kernel = Stat::read(none.as_bytes()).unwrap();
    assert_eq!((kernel.terminal, kernel.terminal_group, kernel.parent), (None, None, 0));
    for broken in ["", "12", "12 (a", "12 (a) S", "x (a) S 1 1 1 0 0", "(a) S 1 2 3"] {
        assert_eq!(Stat::read(broken.as_bytes()), None, "{broken}");
    }
    assert!(Stat::read(b"7 (\xff\xfe) R 1 7 7 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 5 0 9").is_some());
}

#[test]
fn a_state_and_a_user_are_told() {
    let process = |state: &str, about| {
        let stat = Stat::read(STAT.replace(" S ", &format!(" {state} ")).as_bytes()).unwrap();
        stat.process(100, User(1000), about)
    };
    let users = Users { effective: User(1000), real: User(1000), saved: User(1000) };
    let about = About { users, traced: false, ignores_hang_up: true };
    let sleeping = process("S", Some(about));
    assert!(sleeping.status == Status::Alive && sleeping.ignores_hang_up);
    assert!(sleeping.is_wholly_own(User(1000)) && !sleeping.session_leader);
    assert!(process("T", Some(about)).is_stopped() && !process("T", Some(about)).traced);
    assert!(process("t", Some(about)).traced);
    assert!(process("Z", None).is_zombie());
    // What wasn't told isn't taken for granted: it is never signalled.
    assert!(process("S", None).is_own(User(1000)));
    assert!(!process("S", None).is_wholly_own(User(1000)));
}

#[test]
fn a_status_says_who_who_watches_and_what_is_ignored() {
    let text = "Name:\tserver\nUmask:\t0022\nState:\tS (sleeping)\nTracerPid:\t0\n\
                Uid:\t1000\t0\t0\t0\nGid:\t1000\t0\t0\t0\nSigIgn:\t0000000000001001\n";
    let about = About::read(text.as_bytes()).unwrap();
    let users = Users { effective: User(0), real: User(1000), saved: User(0) };
    assert_eq!(about, About { users, traced: false, ignores_hang_up: true });
    let traced = text.replace("TracerPid:\t0", "TracerPid:\t77").replace("1001", "1000");
    let about = About::read(traced.as_bytes()).unwrap();
    assert!(about.traced && !about.ignores_hang_up);
    assert_eq!(About::read(b"Name:\tserver\n"), None);
    // A name can't pretend to be a line of its own: the system writes `\n`.
    assert_eq!(memory(b"5000 2560 1000 10 0 900 0\n"), Some((2_560, 1_000)));
    assert_eq!(memory(b"5000"), None);
    let io = b"rchar: 9\nwchar: 9\nread_bytes: 4096\nwrite_bytes: 8192\ncancelled_write_bytes: 0\n";
    assert_eq!(transfer(io), Some(Transfer { into: 4_096, out: 8_192 }));
}

#[test]
fn a_terminal_has_its_name() {
    for (number, name) in [
        (0x8803, Some("pts/3")),
        (0x8900, Some("pts/256")),
        (0x10_8801, Some("pts/257")),
        (0x0401, Some("tty1")),
        (0x0440, Some("ttyS0")),
        (0x0501, None),
    ] {
        assert_eq!(terminal_name(number).as_deref(), name, "{number:x}");
    }
}

#[test]
fn a_user_has_a_name() {
    let text = "root:x:0:0:root:/root:/bin/bash\n# broken\nann:x:1000:1000:Ann:/home/ann:/bin/sh\n";
    assert_eq!(user_name(text, User::ROOT).as_deref(), Some("root"));
    assert_eq!(user_name(text, User(1000)).as_deref(), Some("ann"));
    assert_eq!(user_name(text, User(100)), None);
}

const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000002 00:00000000 00000000  1000        0 91001 1 0000000000000000 100 0 0 10 0
   1: 00000000:0050 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 91002 1 0000000000000000 100 0 0 10 0
   2: 0100007F:1F90 0100007F:C001 01 00000000:00000000 00:00000000 00000000  1000        0 91003 1 0000000000000000 20 4 0 10 -1
broken line
";
const TCP6: &str = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000000000000:0050 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 91004 1 0000000000000000 100 0 0 10 0
   1: 00000000000000000000000000000000:1770 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 91005 1 0000000000000000 100 0 0 10 0
   2: 0000000000000000FFFF00000100007F:1770 0000000000000000FFFF00000100007F:C002 01 00000000:00000000 00:00000000 00000000  1000        0 91006 1 0000000000000000 20 4 0 10 -1
   3: 00000000000000000000000001000000:1771 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 91007 1 0000000000000000 100 0 0 10 0
";
const UDP: &str = "   sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops
  301: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000   107        0 91008 2 0000000000000000 0
";

/// The addresses in the files are in the processor's own order.
#[test]
#[cfg(target_endian = "little")]
fn sockets_are_read_with_who_made_them() {
    let mut all: HashMap<u64, (Socket, User)> = sockets(TCP, Protocol::Tcp)
        .chain(sockets(TCP6, Protocol::Tcp))
        .chain(sockets(UDP, Protocol::Udp))
        .map(|one| (one.0.handle, one))
        .collect();
    settle_families(&mut all);
    let of = |number: u64| &all[&number];
    let (server, user) = of(91_001);
    assert_eq!((server.to_string(), *user), ("TCP 127.0.0.1:8080, listening".into(), User(1000)));
    assert_eq!((server.waiting, server.is_listening()), (Some(2), true));
    let (near, _) = of(91_003);
    assert_eq!(near.to_string(), "TCP 127.0.0.1:8080 → 127.0.0.1:49153, established");
    // Port 80 has a listener on IPv4 of its own, 6000 has none.
    assert_eq!((of(91_002).0.families, of(91_004).0.families), (Families::V4, Families::V6));
    assert_eq!(of(91_005).0.families, Families::BOTH);
    let (mapped, _) = of(91_006);
    assert_eq!((mapped.remote, mapped.families), (Some(Ipv4Addr::LOCALHOST.into()), Families::V4));
    assert_eq!(of(91_007).0.local, Some(Ipv6Addr::LOCALHOST.into()));
    let (datagrams, user) = of(91_008);
    assert!(datagrams.is_bound_udp() && datagrams.local_port == 5_353 && *user == User(107));
    assert_eq!(all.len(), 8);
}

#[test]
fn unix_sockets_that_listen_have_a_path() {
    let text = "Num       RefCount Protocol Flags    Type St Inode Path\n\
                0000000000000000: 00000002 00000000 00010000 0001 01 91010 /run/user/1000/a b.sock\n\
                0000000000000000: 00000003 00000000 00000000 0001 03 91011 /run/user/1000/a b.sock\n\
                0000000000000000: 00000003 00000000 00000000 0001 03 91012\n\
                0000000000000000: 00000002 00000000 00010000 0001 01   913 @/tmp/.X11-unix/X0\n";
    let all: Vec<_> = unix_sockets(text).collect();
    let path = |path: &str| Some(path.to_owned());
    let expected = [
        (91_010, path("/run/user/1000/a b.sock")),
        (91_011, None),
        (91_012, None),
        (913, path("@/tmp/.X11-unix/X0")),
    ];
    assert_eq!(all, expected);
}

#[test]
fn a_descriptors_link_says_what_it_is() {
    assert_eq!(socket_number(b"socket:[91001]"), Some(91_001));
    assert_eq!(socket_number(b"pipe:[91001]"), None);
    assert_eq!(kind(b"pipe:[91001]"), "pipe");
    assert_eq!(kind(b"anon_inode:[eventfd]"), "eventfd");
    assert_eq!(kind(b"anon_inode:inotify"), "inotify");
    assert_eq!(path(b"/work/acme"), Some("/work/acme".to_owned()));
    assert_eq!(path(b"/work/acme (deleted)"), Some("/work/acme".to_owned()));
    assert_eq!(path(b"socket:[1]"), None);
}

#[test]
fn the_computers_files_add_up() {
    let computer = Computer {
        stat: "cpu  300 0 100 1500 100 0 0 0 0 0\n\
               cpu0 100 20 80 700 50 10 40 0 5 0\n\
               cpu1 200 0 0 800 0 0 0 0 0 0\nintr 5 1 2\nctxt 9\n"
            .to_owned(),
        memory: "MemTotal:       16000000 kB\nMemFree:         1000000 kB\n\
                 MemAvailable:    9000000 kB\nBuffers:          200000 kB\n\
                 Cached:          8000000 kB\nSwapCached:            0 kB\n\
                 Shmem:            300000 kB\nSReclaimable:     100000 kB\n\
                 SwapTotal:       2000000 kB\nSwapFree:        1500000 kB\n"
            .to_owned(),
        load: "0.52 0.58 0.59 1/597 12345\n".to_owned(),
        network: "Inter-|   Receive                                                |  Transmit\n \
                  face |bytes    packets errs drop fifo frame compressed multicast|bytes    \
                  packets errs drop fifo colls carrier compressed\n    \
                  lo: 5000 10 0 0 0 0 0 0 5000 10 0 0 0 0 0 0\n  \
                  eth0: 70000 100 0 0 0 0 0 0 30000 90 0 0 0 0 0 0\n"
            .to_owned(),
        disks: "   8       0 sda 100 0 2000 10 50 0 600 5 0 10 15\n   \
                8       1 sda1 90 0 1900 10 50 0 600 5 0 10 15\n 253       \
                0 dm-0 100 0 2000 10 50 0 600 5 0 10 15\n"
            .to_owned(),
    };
    let whole = |name: &str| name != "sda1" && is_disk(name);
    let counters = computer.counters(whole).unwrap();
    assert_eq!(counters.cores, [Core { busy: 250, all: 1_000 }, Core { busy: 200, all: 1_000 }]);
    let kb = |kilobytes: u64| kilobytes * 1_024;
    assert_eq!((counters.memory, counters.app), (kb(16_000_000), kb(7_000_000)));
    assert_eq!(counters.cached, kb(8_000_000));
    assert_eq!((counters.swap, counters.swap_used), (Some(kb(2_000_000)), Some(kb(500_000))));
    assert_eq!(counters.load, Some([0.52, 0.58, 0.59]));
    assert_eq!(counters.network, Some(Transfer { into: 70_000, out: 30_000 }));
    assert_eq!(counters.disk, Some(Transfer { into: 2_000 * 512, out: 600 * 512 }));
    assert_eq!((counters.wired, counters.pressure, counters.thermal), (None, None, None));
    assert_eq!(Computer::default().counters(whole), None);
}

#[test]
fn a_title_is_told_from_words() {
    for (bytes, file, expected) in [
        (&b"node\0server.js\0"[..], Some("node"), Words::Plain),
        (b"sh\0-c\0sleep 5\0", Some("sh"), Words::Plain),
        (b"nginx: master process nginx\0\0\0", Some("nginx"), Words::Title),
        (b"postgres: writer process", Some("postgres"), Words::Title),
        (b"/opt/chrome/chrome --type=gpu --a", Some("chrome"), Words::Joined),
        (b"/opt/chrome/chrome --type=gpu\0", None, Words::Joined),
        (b"one word\0", None, Words::Title),
        (b"server\0", Some("server"), Words::Plain),
        (b"", None, Words::Plain),
    ] {
        assert_eq!(words(bytes, file), expected, "{:?}", String::from_utf8_lossy(bytes));
    }
}
