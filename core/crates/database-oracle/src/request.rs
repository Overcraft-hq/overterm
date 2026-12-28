//! What the client sends: the connect packet, then TTC messages — protocol
//! and data types, the two sign-in phases (or 23ai's fast sign-in, all
//! three in one), execute, fetch, a LOB's read, commit, rollback, logoff.
//! After OracleNIO's `OracleFrontendMessageEncoder` (Apache-2.0), itself
//! after python-oracledb's thin mode.

use crate::buf::Writer;
use crate::response::Column;

pub const VERSION_DESIRED: u16 = 319;
pub const VERSION_MINIMUM: u16 = 300;
/// 12.1: older listeners are refused (OracleNIO's floor too).
pub const VERSION_MIN_ACCEPTED: u16 = 315;
pub const VERSION_MIN_LARGE_SDU: u16 = 315;
pub const VERSION_MIN_OOB_CHECK: u16 = 318;
pub const VERSION_MIN_END_OF_RESPONSE: u16 = 319;

pub const SDU: u16 = 8192;
const MAX_CONNECT_DATA: usize = 230;

pub mod field {
    pub const V12_2: u8 = 8;
    pub const V12_2_EXT1: u8 = 9;
    pub const V19_1_EXT_1: u8 = 13;
    pub const V20_1: u8 = 14;
    pub const V23_1: u8 = 17;
    pub const V23_1_EXT_1: u8 = 18;
    pub const V23_1_EXT_3: u8 = 20;
    pub const V23_4: u8 = 24;
    pub const MAX: u8 = 24;
}

const CCAP_MAX: usize = 53;
const RCAP_MAX: usize = 11;
const CCAP_FIELD_VERSION: usize = 7;
const CCAP_TTC4: usize = 40;
const CCAP_END_OF_REQUEST: u8 = 0x20;
const RCAP_TTC: usize = 6;
const RCAP_TTC_32K: u8 = 0x04;
const ACCEPT_FLAG_FAST_AUTH: u32 = 0x1000_0000;
const ACCEPT_FLAG_HAS_END_OF_REQUEST: u32 = 0x0200_0000;

pub const CHARSET_UTF8: u16 = 873;
pub const CHARSET_UTF16: u16 = 2000;

/// What client and server can both do, as the connect settles it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps {
    pub protocol_version: u16,
    pub protocol_options: u16,
    pub charset: u16,
    pub ncharset: u16,
    pub compile: [u8; CCAP_MAX],
    pub runtime: [u8; RCAP_MAX],
    pub fast_auth: bool,
    pub end_of_request: bool,
    pub max_string_size: u32,
    pub sdu: u32,
    pub ttc_field_version: u8,
}

impl Default for Caps {
    fn default() -> Caps {
        let mut compile = [0u8; CCAP_MAX];
        compile[0] = 6; // SQL version
        compile[4] = 8 | 2 | 32 | 64 | 0x80; // O5LOGON, NP, O7LOGON, long identifiers and passwords
        compile[5] = 0x08 | 0x10; // implicit pool, OAuth message on error
        compile[CCAP_FIELD_VERSION] = field::MAX;
        compile[8] = 1; // server define conversion
        compile[15] = 0x20 | 0x01 | 0x08; // fast bit vectors, end of call status, indicator records
        compile[16] = 0x10 | 0x80; // fast session propagate, app context piggyback
        compile[17] = 3; // TDS version
        compile[18] = 7; // RPC version
        compile[19] = 3; // RPC signature
        compile[21] = 1; // DBF version
        compile[23] = 0x01 | 0x02 | 0x40 | 0x08 | 0x80 | 0x04; // LOBs: UB8 sizes, encodings, prefetch, temp size, 12c
        compile[27] = 1; // UB2 data types
        compile[42] = 0x01 | 0x04; // quasi LOBs, 2 GB prefetch
        compile[37] = 0x10 | 0x20 | 0x80; // implicit results, big chunk clear, keep out of order
        compile[26] = 0x04; // ZLNP
        compile[31] = 0x10; // DRCP
        compile[34] = 12; // client functions
        compile[CCAP_TTC4] = 0x04; // in-band notification
        compile[44] = 0x08; // vectors
        compile[52] = 0x01; // binary vectors
        let mut runtime = [0u8; RCAP_MAX];
        runtime[0] = 2; // compatible with 8.1
        runtime[RCAP_TTC] = 0x01 | RCAP_TTC_32K;
        Caps {
            protocol_version: 0,
            protocol_options: 0,
            charset: CHARSET_UTF8,
            ncharset: CHARSET_UTF16,
            compile,
            runtime,
            fast_auth: false,
            end_of_request: false,
            max_string_size: 0,
            sdu: u32::from(SDU),
            ttc_field_version: field::MAX,
        }
    }
}

impl Caps {
    /// Whether packets carry a four-byte length.
    pub fn large_sdu(&self) -> bool {
        self.protocol_version >= VERSION_MIN_LARGE_SDU
    }

    pub fn adjust_for_protocol(&mut self, version: u16, options: u16, flags: u32) {
        self.protocol_version = version;
        self.protocol_options = options;
        if flags & ACCEPT_FLAG_FAST_AUTH != 0 {
            self.fast_auth = true;
        }
        if version >= VERSION_MIN_END_OF_RESPONSE && flags & ACCEPT_FLAG_HAS_END_OF_REQUEST != 0 {
            self.compile[CCAP_TTC4] |= CCAP_END_OF_REQUEST;
            self.end_of_request = true;
        }
    }

    pub fn adjust_for_server_compile(&mut self, server: &[u8]) {
        if let Some(&version) = server.get(CCAP_FIELD_VERSION)
            && version < self.ttc_field_version
        {
            self.ttc_field_version = version;
            self.compile[CCAP_FIELD_VERSION] = version;
        }
        if self.ttc_field_version < field::V23_4 && self.end_of_request {
            self.compile[CCAP_TTC4] ^= CCAP_END_OF_REQUEST;
            self.end_of_request = false;
        }
    }

    pub fn adjust_for_server_runtime(&mut self, server: &[u8]) {
        self.max_string_size = if server.get(RCAP_TTC).is_some_and(|it| it & RCAP_TTC_32K != 0) {
            32767
        } else {
            4000
        };
    }
}

/// Where the listener is, and what is asked of it.
#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    /// A service name, else a SID.
    pub service: String,
    pub sid: bool,
    /// Whether TLS checks the server's name (Verify Full).
    pub dn_match: bool,
    pub program: String,
    pub machine: String,
    pub os_user: String,
    pub connection_id: String,
}

/// `(`, `)` and `=` would end the connect data's value.
pub fn sanitized(value: &str) -> String {
    value.chars().map(|c| if matches!(c, '(' | ')' | '=') { '?' } else { c }).collect()
}

/// The connect descriptor sent to the listener.
pub fn connect_data(target: &Target) -> String {
    let protocol = if target.tls { "tcps" } else { "tcp" };
    let mut out = format!(
        "(DESCRIPTION=(ADDRESS=(PROTOCOL={protocol})(HOST={})(PORT={}))(CONNECT_DATA=",
        target.host, target.port
    );
    if target.sid {
        out.push_str(&format!("(SID={})", target.service));
    } else {
        out.push_str(&format!("(SERVICE_NAME={})", target.service));
    }
    out.push_str(&format!(
        "(CID=(PROGRAM={})(HOST={})(USER={}))",
        sanitized(&target.program),
        sanitized(&target.machine),
        sanitized(&target.os_user)
    ));
    if !target.connection_id.is_empty() {
        out.push_str(&format!("(CONNECTION_ID={})", sanitized(&target.connection_id)));
    }
    out.push(')');
    if target.tls {
        out.push_str(if target.dn_match {
            "(SECURITY=(SSL_SERVER_DN_MATCH=ON))"
        } else {
            "(SECURITY=)"
        });
    }
    out.push(')');
    out
}

/// The connect packet — and, when the descriptor is too long to ride in it,
/// a data packet after with the descriptor.
pub fn connect_packets(data: &str) -> Vec<Vec<u8>> {
    const NSI: u8 = 0x80 | 0x04; // security renegotiation, no NA
    let mut w = Writer::new();
    w.u16(VERSION_DESIRED);
    w.u16(VERSION_MINIMUM);
    w.u16(0x0001); // service options: don't care
    w.u16(SDU);
    w.u16(SDU);
    w.u16(0x4f98); // protocol characteristics
    w.u16(0); // line turnaround
    w.u16(1); // value of 1
    w.u16(data.len() as u16);
    w.u16(74); // offset to the connect data
    w.u32(0); // max receivable data
    w.u8(NSI);
    w.u8(NSI);
    w.u64(0);
    w.u64(0);
    w.u64(0);
    w.u32(u32::from(SDU));
    w.u32(u32::from(SDU));
    w.u32(0); // connect flags 1
    w.u32(0); // connect flags 2
    if data.len() > MAX_CONNECT_DATA {
        let mut payload = vec![0, 0];
        payload.extend_from_slice(data.as_bytes());
        return vec![
            crate::packet::frame(crate::packet::CONNECT, 0, &w.out, false),
            crate::packet::frame(crate::packet::DATA, 0, &payload, false),
        ];
    }
    w.raw(data.as_bytes());
    vec![crate::packet::frame(crate::packet::CONNECT, 0, &w.out, false)]
}

/// The protocol's data types, each as itself (OracleNIO's `DataType.all`):
/// type, the type converted to, representation.
#[rustfmt::skip]
const DATA_TYPES: &[(u16, u16, u16)] = &[
    (1, 1, 1), (2, 2, 10), (8, 8, 1), (12, 12, 10), (23, 23, 1), (24, 24, 1), (25, 25, 1),
    (26, 26, 1), (27, 27, 10), (28, 28, 1), (29, 29, 1), (30, 30, 1), (31, 31, 1), (32, 32, 1),
    (33, 33, 1), (10, 10, 1), (11, 11, 1), (40, 40, 1), (41, 41, 1), (117, 117, 1),
    (120, 120, 1), (290, 290, 1), (291, 291, 1), (292, 292, 1), (293, 293, 1), (294, 294, 1),
    (298, 298, 1), (299, 299, 1), (300, 300, 1), (301, 301, 1), (302, 302, 1), (303, 303, 1),
    (304, 304, 1), (305, 305, 1), (306, 306, 1), (307, 307, 1), (308, 308, 1), (309, 309, 1),
    (310, 310, 1), (311, 311, 1), (312, 312, 1), (313, 313, 1), (315, 315, 1), (316, 316, 1),
    (317, 317, 1), (318, 318, 1), (319, 319, 1), (320, 320, 1), (321, 321, 1), (322, 322, 1),
    (323, 323, 1), (327, 327, 1), (328, 328, 1), (329, 329, 1), (331, 331, 1), (333, 333, 1),
    (334, 334, 1), (335, 335, 1), (336, 336, 1), (337, 337, 1), (338, 338, 1), (339, 339, 1),
    (340, 340, 1), (341, 341, 1), (342, 342, 1), (343, 343, 1), (344, 344, 1), (345, 345, 1),
    (346, 346, 1), (348, 348, 1), (349, 349, 1), (354, 354, 1), (355, 355, 1), (359, 359, 1),
    (363, 363, 1), (380, 380, 1), (381, 381, 1), (382, 382, 1), (383, 383, 1), (384, 384, 1),
    (385, 385, 1), (386, 386, 1), (387, 387, 1), (388, 388, 1), (389, 389, 1), (390, 390, 1),
    (391, 391, 1), (393, 393, 1), (394, 394, 1), (395, 395, 1), (396, 396, 1), (397, 397, 1),
    (398, 398, 1), (399, 399, 1), (400, 400, 1), (401, 401, 1), (404, 404, 1), (405, 405, 1),
    (406, 406, 1), (407, 407, 1), (413, 413, 1), (414, 414, 1), (415, 415, 1), (416, 416, 1),
    (417, 417, 1), (418, 418, 1), (419, 419, 1), (420, 420, 1), (421, 421, 1), (422, 422, 1),
    (423, 423, 1), (424, 424, 1), (425, 425, 1), (426, 426, 1), (427, 427, 1), (429, 429, 1),
    (430, 430, 1), (431, 431, 1), (432, 432, 1), (433, 433, 1), (449, 449, 1), (450, 450, 1),
    (454, 454, 1), (455, 455, 1), (456, 456, 1), (457, 457, 1), (458, 458, 1), (459, 459, 1),
    (460, 460, 1), (461, 461, 1), (462, 462, 1), (463, 463, 1), (466, 466, 1), (467, 467, 1),
    (468, 468, 1), (469, 469, 1), (470, 470, 1), (471, 471, 1), (472, 472, 1), (473, 473, 1),
    (474, 474, 1), (475, 475, 1), (476, 476, 1), (477, 477, 1), (478, 478, 1), (479, 479, 1),
    (480, 480, 1), (481, 481, 1), (482, 482, 1), (483, 483, 1), (484, 484, 1), (485, 485, 1),
    (486, 486, 1), (490, 490, 1), (491, 491, 1), (492, 492, 1), (493, 493, 1), (494, 494, 1),
    (495, 495, 1), (496, 496, 1), (498, 498, 1), (499, 499, 1), (500, 500, 1), (501, 501, 1),
    (502, 502, 1), (509, 509, 1), (510, 510, 1), (513, 513, 1), (514, 514, 1), (516, 516, 1),
    (517, 517, 1), (518, 518, 1), (519, 519, 1), (520, 520, 1), (521, 521, 1), (522, 522, 1),
    (523, 523, 1), (524, 524, 1), (525, 525, 1), (526, 526, 1), (527, 527, 1), (528, 528, 1),
    (529, 529, 1), (530, 530, 1), (531, 531, 1), (532, 532, 1), (533, 533, 1), (534, 534, 1),
    (535, 535, 1), (536, 536, 1), (537, 537, 1), (538, 538, 1), (539, 539, 1), (540, 540, 1),
    (541, 541, 1), (542, 542, 1), (543, 543, 1), (560, 560, 1), (565, 565, 1), (572, 572, 1),
    (573, 573, 1), (574, 574, 1), (575, 575, 1), (576, 576, 1), (578, 578, 1), (563, 563, 1),
    (564, 564, 1), (579, 579, 1), (580, 580, 1), (581, 581, 1), (582, 582, 1), (583, 583, 1),
    (584, 584, 1), (585, 585, 1), (3, 2, 10), (4, 2, 10), (5, 1, 1), (6, 2, 10), (7, 2, 10),
    (9, 1, 1), (15, 1, 1), (39, 39, 1), (68, 2, 10), (91, 2, 10), (94, 1, 1), (95, 23, 1),
    (96, 96, 1), (97, 96, 1), (100, 100, 1), (101, 101, 1), (102, 102, 1), (104, 11, 1),
    (106, 106, 1), (108, 109, 1), (109, 109, 1), (110, 111, 1), (111, 111, 1), (112, 112, 1),
    (113, 113, 1), (114, 114, 1), (115, 115, 1), (116, 102, 1), (119, 119, 1), (198, 198, 1),
    (146, 146, 1), (152, 2, 10), (153, 2, 10), (154, 2, 10), (155, 1, 1), (156, 12, 10),
    (172, 2, 10), (178, 178, 1), (179, 179, 1), (180, 180, 1), (181, 181, 1), (182, 182, 1),
    (183, 183, 1), (184, 12, 10), (185, 185, 1), (186, 186, 1), (187, 187, 1), (188, 188, 1),
    (189, 189, 1), (190, 190, 1), (195, 112, 1), (196, 113, 1), (197, 114, 1), (208, 208, 1),
    (231, 231, 1), (232, 231, 1), (233, 233, 1), (241, 109, 1), (252, 252, 1), (590, 590, 1),
    (591, 591, 1), (592, 592, 1), (613, 613, 1), (614, 614, 1), (615, 615, 1), (616, 616, 1),
    (611, 611, 1), (612, 612, 1), (593, 593, 1), (594, 594, 1), (595, 595, 1), (596, 596, 1),
    (597, 597, 1), (598, 598, 1), (599, 599, 1), (600, 600, 1), (601, 601, 1), (602, 602, 1),
    (603, 603, 1), (604, 604, 1), (605, 605, 1), (622, 622, 1), (623, 623, 1), (624, 624, 1),
    (625, 625, 1), (626, 626, 1), (627, 627, 1), (628, 628, 1), (629, 629, 1), (630, 630, 1),
    (631, 631, 1), (632, 632, 1), (637, 637, 1), (638, 638, 1), (636, 636, 1), (639, 639, 1),
    (663, 663, 1), (640, 640, 1), (652, 652, 1), (646, 646, 1), (127, 127, 1),
];

pub mod function {
    pub const AUTH_PHASE_ONE: u8 = 118;
    pub const AUTH_PHASE_TWO: u8 = 115;
    pub const CLOSE_CURSORS: u8 = 105;
    pub const COMMIT: u8 = 14;
    pub const EXECUTE: u8 = 94;
    pub const FETCH: u8 = 5;
    pub const LOB_OP: u8 = 96;
    pub const LOGOFF: u8 = 9;
    pub const ROLLBACK: u8 = 15;
}

const MESSAGE_PROTOCOL: u8 = 1;
const MESSAGE_DATA_TYPES: u8 = 2;
const MESSAGE_FUNCTION: u8 = 3;
const MESSAGE_PIGGYBACK: u8 = 17;
const MESSAGE_FAST_AUTH: u8 = 34;

pub const DRIVER_NAME: &str = "overterm";
const VERSION_CODE: u32 = 1 << 24;

/// Who is signing in, and from where.
pub struct SignIn<'a> {
    pub user: &'a str,
    pub program: &'a str,
    pub machine: &'a str,
    pub os_user: &'a str,
    pub pid: u32,
    /// `+03:00`: the session's time zone, as the client's.
    pub time_zone: String,
}

/// A statement's kind, by its first word (OracleNIO's `determineType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Query,
    PlSql,
    Dml,
    Ddl,
    Plain,
}

impl Kind {
    pub fn of(keyword: &str) -> Kind {
        match keyword {
            "DECLARE" | "BEGIN" | "CALL" => Kind::PlSql,
            "SELECT" | "WITH" => Kind::Query,
            "INSERT" | "UPDATE" | "DELETE" | "MERGE" => Kind::Dml,
            "CREATE" | "ALTER" | "DROP" | "GRANT" | "REVOKE" | "ANALYZE" | "AUDIT" | "COMMENT"
            | "TRUNCATE" => Kind::Ddl,
            _ => Kind::Plain,
        }
    }
}

pub mod exec {
    pub const PARSE: u32 = 0x01;
    pub const DEFINE: u32 = 0x10;
    pub const EXECUTE: u32 = 0x20;
    pub const FETCH: u32 = 0x40;
    pub const COMMIT: u32 = 0x100;
    pub const NOT_PLSQL: u32 = 0x8000;
    pub const IMPLICIT_RESULTSET: u32 = 0x8000;
}

const MAX_LONG_LENGTH: u32 = 0x7fff_ffff;
const MAX_UROWID_LENGTH: u32 = 5267;
const LOB_PREFETCH_FLAG: u32 = 0x0200_0000;
const JSON_MAX_LENGTH: u32 = 32 * 1024 * 1024;
const VECTOR_MAX_LENGTH: u32 = 1024 * 1024;
const LOB_READ: u32 = 0x0002;

/// One execute: a new statement's SQL, or a cursor's define.
pub struct Execute<'a> {
    /// Zero for a statement not parsed yet.
    pub cursor: u16,
    pub sql: &'a str,
    pub kind: Kind,
    pub prefetch: u32,
    pub auto_commit: bool,
    /// The described columns, to define (a cursor with LOBs).
    pub define: Option<&'a [Column]>,
}

/// The messages of a session, numbered as it goes.
#[derive(Debug, Clone)]
pub struct Requests {
    pub caps: Caps,
    sequence: u8,
    /// Cursors to close with the next call that piggybacks.
    pub cursors_to_close: Vec<u16>,
}

impl Requests {
    pub fn new(caps: Caps) -> Requests {
        Requests { caps, sequence: 0, cursors_to_close: Vec::new() }
    }

    fn function(&mut self, w: &mut Writer, message: u8, code: u8) {
        self.sequence = self.sequence.wrapping_add(1);
        if self.sequence == 0 {
            self.sequence = 1;
        }
        w.u8(message);
        w.u8(code);
        w.u8(self.sequence);
        if self.caps.ttc_field_version >= field::V23_1_EXT_1 {
            w.ub8(0); // token number
        }
    }

    pub fn protocol(&self) -> Vec<u8> {
        let mut w = Writer::new();
        protocol_into(&mut w);
        w.out
    }

    pub fn data_types(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.data_types_into(&mut w);
        w.out
    }

    fn data_types_into(&self, w: &mut Writer) {
        w.u8(MESSAGE_DATA_TYPES);
        w.u16_le(CHARSET_UTF8);
        w.u16_le(CHARSET_UTF8);
        w.u8(0x01 | 0x02); // multi-byte, conversion length
        w.u8(self.caps.compile.len() as u8);
        w.raw(&self.caps.compile);
        w.u8(self.caps.runtime.len() as u8);
        w.raw(&self.caps.runtime);
        for (kind, converted, representation) in DATA_TYPES {
            w.u16(*kind);
            w.u16(*converted);
            w.u16(*representation);
            w.u16(0);
        }
        w.u16(0);
    }

    /// 23ai's protocol, data types and first sign-in phase in one message.
    pub fn fast_auth(&mut self, who: &SignIn) -> Vec<u8> {
        let mut w = Writer::new();
        w.u8(MESSAGE_FAST_AUTH);
        w.u8(1); // version
        w.u8(0x01); // the server converts characters
        w.u8(0);
        protocol_into(&mut w);
        w.u16(0); // server charset (unused)
        w.u8(0); // its flag
        w.u16(0); // server ncharset (unused)
        self.caps.ttc_field_version = field::V19_1_EXT_1;
        w.u8(self.caps.ttc_field_version);
        self.data_types_into(&mut w);
        self.phase_one_into(&mut w, who);
        self.caps.ttc_field_version = field::MAX;
        w.out
    }

    pub fn auth_phase_one(&mut self, who: &SignIn) -> Vec<u8> {
        let mut w = Writer::new();
        self.phase_one_into(&mut w, who);
        w.out
    }

    fn phase_one_into(&mut self, w: &mut Writer, who: &SignIn) {
        self.auth_header(w, function::AUTH_PHASE_ONE, who.user, AUTH_MODE_LOGON, 5);
        pair(w, "AUTH_TERMINAL", "unknown", 0);
        pair(w, "AUTH_PROGRAM_NM", who.program, 0);
        pair(w, "AUTH_MACHINE", who.machine, 0);
        pair(w, "AUTH_PID", &who.pid.to_string(), 0);
        pair(w, "AUTH_SID", who.os_user, 0);
    }

    fn auth_header(&mut self, w: &mut Writer, phase: u8, user: &str, mode: u32, pairs: u32) {
        self.function(w, MESSAGE_FUNCTION, phase);
        let user = user.as_bytes();
        w.u8(u8::from(!user.is_empty())); // pointer (authuser)
        w.ub4(user.len() as u32);
        w.ub4(mode);
        w.u8(1); // pointer (authiv1)
        w.ub4(pairs);
        w.u8(1); // pointer (authovl)
        w.u8(1); // pointer (authovln)
        if !user.is_empty() {
            w.bytes(user);
        }
    }

    /// The second phase: the session key's half, the password, encrypted.
    /// Its bytes hold the encrypted password: they are zeroed by the caller.
    pub fn auth_phase_two(&mut self, who: &SignIn, answer: &crate::auth::Answer) -> Vec<u8> {
        let mut w = Writer::new();
        let pairs = if answer.speedy_key.is_some() { 7 } else { 6 };
        self.auth_header(
            &mut w,
            function::AUTH_PHASE_TWO,
            who.user,
            AUTH_MODE_LOGON | AUTH_MODE_WITH_PASSWORD,
            pairs,
        );
        pair(&mut w, "AUTH_SESSKEY", &answer.session_key, 1);
        pair(&mut w, "AUTH_PASSWORD", &answer.password, 0);
        if let Some(speedy) = &answer.speedy_key {
            pair(&mut w, "AUTH_PBKDF2_SPEEDY_KEY", speedy, 0);
        }
        pair(&mut w, "SESSION_CLIENT_CHARSET", "873", 0);
        pair(
            &mut w,
            "SESSION_CLIENT_DRIVER_NAME",
            &format!("{DRIVER_NAME} thn : {}", env!("CARGO_PKG_VERSION")),
            0,
        );
        pair(&mut w, "SESSION_CLIENT_VERSION", &VERSION_CODE.to_string(), 0);
        pair(
            &mut w,
            "AUTH_ALTER_SESSION",
            &format!("ALTER SESSION SET TIME_ZONE='{}'\0", who.time_zone),
            1,
        );
        w.out
    }

    fn piggybacks(&mut self, w: &mut Writer) {
        if self.cursors_to_close.is_empty() {
            return;
        }
        let cursors = std::mem::take(&mut self.cursors_to_close);
        self.function(w, MESSAGE_PIGGYBACK, function::CLOSE_CURSORS);
        w.u8(1); // pointer
        w.ub4(cursors.len() as u32);
        for cursor in cursors {
            w.ub4(u32::from(cursor));
        }
    }

    pub fn execute(&mut self, call: &Execute) -> Vec<u8> {
        let mut w = Writer::new();
        let define = call.define.is_some();
        let fresh = call.cursor == 0 || call.kind == Kind::Ddl;
        let mut options = 0u32;
        let mut dml_options = 0u32;
        let mut iterations = 1u32;
        if define {
            options |= exec::DEFINE;
        } else if !call.sql.is_empty() {
            dml_options = exec::IMPLICIT_RESULTSET;
            options |= exec::EXECUTE;
        }
        if fresh {
            options |= exec::PARSE;
        }
        if call.kind == Kind::Query {
            iterations = call.prefetch;
            if iterations > 0 && !define {
                options |= exec::FETCH;
            }
        }
        if call.kind != Kind::PlSql {
            options |= exec::NOT_PLSQL;
        }
        if call.auto_commit {
            options |= exec::COMMIT;
        }
        self.piggybacks(&mut w);
        self.function(&mut w, MESSAGE_FUNCTION, function::EXECUTE);
        w.ub4(options);
        w.ub4(u32::from(call.cursor));
        if fresh {
            w.u8(1); // pointer (cursor id)
            w.ub4(call.sql.len() as u32);
        } else {
            w.u8(0);
            w.ub4(0);
        }
        w.u8(1); // pointer (vector)
        w.ub4(13); // al8i4 array length
        w.u8(0); // pointer (al8o4)
        w.u8(0); // pointer (al8o4l)
        w.ub4(0); // prefetch buffer size
        w.ub4(iterations); // prefetch number of rows
        w.ub4(MAX_LONG_LENGTH); // maximum long size
        w.u8(0); // pointer (binds)
        w.ub4(0); // number of binds
        for _ in 0..5 {
            w.u8(0); // al8app, al8txn, al8txl, al8kv, al8kvl
        }
        match call.define {
            Some(columns) => {
                w.u8(1); // pointer (al8doac)
                w.ub4(columns.len() as u32);
            }
            None => {
                w.u8(0);
                w.ub4(0);
            }
        }
        w.ub4(0); // registration id
        w.u8(0); // pointer (al8objlist)
        w.u8(1); // pointer (al8objlen)
        w.u8(0); // pointer (al8blv)
        w.ub4(0); // al8blvl
        w.u8(0); // pointer (al8dnam)
        w.ub4(0); // al8dnaml
        w.ub4(0); // al8regid_msb
        w.u8(0); // pointer (al8pidmlrc)
        w.ub4(0); // al8pidmlrcbl
        w.u8(0); // pointer (al8pidmlrcl)
        if self.caps.ttc_field_version >= field::V12_2 {
            w.u8(0); // pointer (al8sqlsig)
            w.ub4(0); // SQL signature length
            w.u8(0); // pointer (SQL ID)
            w.ub4(0); // allocated size of SQL ID
            w.u8(0); // pointer (length of SQL ID)
            if self.caps.ttc_field_version >= field::V12_2_EXT1 {
                w.u8(0); // pointer (chunk ids)
                w.ub4(0); // number of chunk ids
            }
        }
        if fresh {
            w.bytes(call.sql.as_bytes());
            w.ub4(1); // al8i4[0] parse
        } else {
            w.ub4(0);
        }
        if call.kind == Kind::Query {
            w.ub4(if call.cursor == 0 { 0 } else { iterations }); // al8i4[1]
        } else {
            w.ub4(1); // al8i4[1] execution count
        }
        for _ in 2..7 {
            w.ub4(0); // al8i4[2..6]
        }
        w.ub4(u32::from(call.kind == Kind::Query)); // al8i4[7] is query
        w.ub4(0); // al8i4[8]
        w.ub4(dml_options); // al8i4[9]
        w.ub4(0); // al8i4[10] fetch orientation
        w.ub4(0); // al8i4[11] fetch position
        w.ub4(0); // al8i4[12]
        if let Some(columns) = call.define {
            self.column_metadata(&mut w, columns);
        }
        w.out
    }

    fn column_metadata(&self, w: &mut Writer, columns: &[Column]) {
        for column in columns {
            let mut kind = column.ora_type;
            let mut buffer_size = column.buffer_size;
            if matches!(kind, crate::types::ROWID | crate::types::UROWID) {
                kind = crate::types::VARCHAR;
                buffer_size = MAX_UROWID_LENGTH;
            }
            let mut cont_flag = 0u32;
            let mut lob_prefetch = 0u32;
            match kind {
                crate::types::BLOB | crate::types::CLOB => cont_flag = LOB_PREFETCH_FLAG,
                crate::types::JSON => {
                    cont_flag = LOB_PREFETCH_FLAG;
                    buffer_size = JSON_MAX_LENGTH;
                    lob_prefetch = JSON_MAX_LENGTH;
                }
                crate::types::VECTOR => {
                    cont_flag = LOB_PREFETCH_FLAG;
                    buffer_size = VECTOR_MAX_LENGTH;
                    lob_prefetch = VECTOR_MAX_LENGTH;
                }
                _ => {}
            }
            w.u8(kind);
            w.u8(0x01); // use indicators
            w.u8(0); // precision
            w.u8(0); // scale
            w.ub4(if buffer_size > self.caps.max_string_size {
                MAX_LONG_LENGTH
            } else {
                buffer_size
            });
            w.ub4(0); // max number of elements
            w.ub8(u64::from(cont_flag));
            w.ub4(0); // OID
            w.ub2(0); // version
            w.ub2(if column.csfrm != 0 { CHARSET_UTF8 } else { 0 });
            w.u8(column.csfrm);
            w.ub4(lob_prefetch);
            if self.caps.ttc_field_version >= field::V12_2 {
                w.ub4(0); // oaccolid
            }
        }
    }

    pub fn fetch(&mut self, cursor: u16, rows: u32) -> Vec<u8> {
        let mut w = Writer::new();
        self.function(&mut w, MESSAGE_FUNCTION, function::FETCH);
        w.ub4(u32::from(cursor));
        w.ub4(rows);
        w.out
    }

    /// A LOB's read: `amount` characters (bytes for a BLOB) from `offset`,
    /// counted from 1.
    pub fn lob_read(&mut self, locator: &[u8], offset: u64, amount: u64) -> Vec<u8> {
        let mut w = Writer::new();
        self.function(&mut w, MESSAGE_FUNCTION, function::LOB_OP);
        w.u8(1); // source pointer
        w.ub4(locator.len() as u32);
        w.u8(0); // destination pointer
        w.u8(0); // destination length
        w.ub4(0); // short source offset
        w.ub4(0); // short destination offset
        w.u8(0); // pointer (character set)
        w.u8(0); // pointer (short amount)
        w.u8(0); // pointer (NULL LOB)
        w.ub4(LOB_READ);
        w.u8(0); // pointer (SCN array)
        w.u8(0); // SCN array length
        w.ub8(offset);
        w.ub8(0); // destination offset
        w.u8(1); // pointer (amount)
        for _ in 0..3 {
            w.u16(0); // array LOB (not used)
        }
        w.raw(locator);
        w.ub8(amount);
        w.out
    }

    pub fn commit(&mut self) -> Vec<u8> {
        self.simple(function::COMMIT)
    }

    pub fn rollback(&mut self) -> Vec<u8> {
        self.simple(function::ROLLBACK)
    }

    pub fn logoff(&mut self) -> Vec<u8> {
        let mut w = Writer::new();
        self.piggybacks(&mut w);
        self.function(&mut w, MESSAGE_FUNCTION, function::LOGOFF);
        w.out
    }

    fn simple(&mut self, code: u8) -> Vec<u8> {
        let mut w = Writer::new();
        self.piggybacks(&mut w);
        self.function(&mut w, MESSAGE_FUNCTION, code);
        w.out
    }
}

const AUTH_MODE_LOGON: u32 = 0x0000_0001;
const AUTH_MODE_WITH_PASSWORD: u32 = 0x0000_0100;

fn protocol_into(w: &mut Writer) {
    w.u8(MESSAGE_PROTOCOL);
    w.u8(6); // protocol version (8.1 and later)
    w.u8(0); // array terminator
    w.raw(DRIVER_NAME.as_bytes());
    w.u8(0);
}

fn pair(w: &mut Writer, key: &str, value: &str, flags: u32) {
    w.ub4(key.len() as u32);
    w.bytes(key.as_bytes());
    w.ub4(value.len() as u32);
    if !value.is_empty() {
        w.bytes(value.as_bytes());
    }
    w.ub4(flags);
}

/// A marker packet's payload: reset, after the server's break.
pub fn reset_marker() -> [u8; 3] {
    [1, 0, crate::packet::MARKER_RESET]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connect_descriptor() {
        let target = Target {
            host: "db.example".into(),
            port: 1521,
            tls: false,
            service: "FREEPDB1".into(),
            sid: false,
            dn_match: false,
            program: "Overterm".into(),
            machine: "mac(1)".into(),
            os_user: "me".into(),
            connection_id: String::new(),
        };
        assert_eq!(
            connect_data(&target),
            "(DESCRIPTION=(ADDRESS=(PROTOCOL=tcp)(HOST=db.example)(PORT=1521))(CONNECT_DATA=(SERVICE_NAME=FREEPDB1)(CID=(PROGRAM=Overterm)(HOST=mac?1?)(USER=me))))"
        );
        let tls = Target { tls: true, sid: true, dn_match: true, service: "ORCL".into(), ..target };
        let data = connect_data(&tls);
        assert!(data.contains("(PROTOCOL=tcps)"));
        assert!(data.contains("(SID=ORCL)"));
        assert!(data.ends_with("(SECURITY=(SSL_SERVER_DN_MATCH=ON)))"));
    }

    #[test]
    fn a_long_descriptor_rides_in_a_data_packet() {
        let short = connect_packets("(DESCRIPTION=)");
        assert_eq!(short.len(), 1);
        assert_eq!(short[0].len(), 8 + 66 + 14);
        assert_eq!(&short[0][8 + 16..8 + 18], &14u16.to_be_bytes());
        let long = connect_packets(&"x".repeat(300));
        assert_eq!(long.len(), 2);
        assert_eq!(long[0].len(), 8 + 66);
        assert_eq!(long[1][4], crate::packet::DATA);
    }

    #[test]
    fn statements_by_their_first_word() {
        assert_eq!(Kind::of("WITH"), Kind::Query);
        assert_eq!(Kind::of("BEGIN"), Kind::PlSql);
        assert_eq!(Kind::of("TRUNCATE"), Kind::Ddl);
        assert_eq!(Kind::of("MERGE"), Kind::Dml);
        assert_eq!(Kind::of("SET"), Kind::Plain);
    }

    #[test]
    fn the_sequence_skips_zero_and_23ai_adds_a_token() {
        let mut requests = Requests::new(Caps { ttc_field_version: 12, ..Caps::default() });
        for _ in 0..255 {
            requests.commit();
        }
        assert_eq!(requests.commit(), [3, 14, 1]);
        requests.caps.ttc_field_version = field::MAX;
        assert_eq!(requests.commit(), [3, 14, 2, 0]);
        requests.cursors_to_close = vec![7];
        assert_eq!(requests.rollback(), [17, 105, 3, 0, 1, 1, 1, 1, 7, 3, 15, 4, 0]);
    }

    #[test]
    fn the_server_lowers_the_field_version_and_end_of_request_goes() {
        let mut caps = Caps::default();
        caps.adjust_for_protocol(319, 0, 0x1200_0000);
        assert!(caps.fast_auth && caps.end_of_request);
        let mut server = [0u8; 53];
        server[7] = 12;
        caps.adjust_for_server_compile(&server);
        assert_eq!(caps.ttc_field_version, 12);
        assert!(!caps.end_of_request);
        assert_eq!(caps.compile[CCAP_TTC4], 0x04);
        caps.adjust_for_server_runtime(&[0; 11]);
        assert_eq!(caps.max_string_size, 4000);
    }
}
