//! What the server sends back, a TTC message at a time: each read whole or
//! not at all (`Short::More` when it runs past what has arrived), so a
//! response cut across packets is read again from its message's start once
//! the next packet is in. After OracleNIO's `OracleBackendMessage` decoders
//! (Apache-2.0).

use std::collections::HashMap;

use crate::buf::{LONG_LENGTH_INDICATOR, NULL_LENGTH_INDICATOR, Read, Reader, Short};
use crate::request::{Caps, field};
use crate::types;

pub mod id {
    pub const PROTOCOL: u8 = 1;
    pub const DATA_TYPES: u8 = 2;
    pub const ERROR: u8 = 4;
    pub const ROW_HEADER: u8 = 6;
    pub const ROW_DATA: u8 = 7;
    pub const PARAMETER: u8 = 8;
    pub const STATUS: u8 = 9;
    pub const IO_VECTOR: u8 = 11;
    pub const LOB_DATA: u8 = 14;
    pub const WARNING: u8 = 15;
    pub const DESCRIBE_INFO: u8 = 16;
    pub const FLUSH_OUT_BINDS: u8 = 19;
    pub const BIT_VECTOR: u8 = 21;
    pub const SERVER_SIDE_PIGGYBACK: u8 = 23;
    pub const END_OF_REQUEST: u8 = 29;
}

/// A column as the server describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub ora_type: u8,
    /// The character set form: 2 for the national one (NVARCHAR2, NCLOB).
    pub csfrm: u8,
    pub precision: i8,
    pub scale: i8,
    pub buffer_size: u32,
    pub size: u32,
    pub nullable: bool,
}

/// A cell as it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Null,
    Bytes(Vec<u8>),
    /// A ROWID, already in its base-64 text.
    Text(String),
    /// A LOB's locator and size (characters for a CLOB, bytes for a BLOB).
    Lob {
        size: u64,
        locator: Vec<u8>,
    },
    /// What is shown by a sentence, not its bytes (a cursor, JSON, a vector,
    /// an object): its bytes were skipped.
    Skipped,
}

/// An ORA- error or a call's end, as the server reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerError {
    pub number: u32,
    pub message: String,
    pub cursor: u16,
    pub position: u16,
    pub row_count: u64,
}

/// One message read.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// The server's capabilities, already folded into `caps`.
    Protocol(Box<Caps>),
    DataTypes,
    /// A sign-in's key/value pairs: value and flags.
    Parameters(HashMap<String, (String, u32)>),
    /// A statement's parameters (its schema, edition), not kept.
    QueryParameter,
    /// A LOB call's answer: the locator again, and the amount.
    LobParameter {
        locator: Vec<u8>,
        amount: Option<i64>,
    },
    LobData(Vec<u8>),
    Error(ServerError),
    Warning(ServerError),
    Status,
    Describe(Vec<Column>),
    /// A row's header, with the bit vector for its row when it has one.
    RowHeader(Option<Vec<u8>>),
    /// A row: `None` for a column that repeats the row before's.
    Row(Vec<Option<Value>>),
    BitVector(Vec<u8>),
    IoVector,
    Piggyback,
    FlushOutBinds,
    EndOfRequest,
}

/// What reading a message needs to know: the capabilities, the statement's
/// columns, the bit vector for the next row, and what a parameter means.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub caps: Caps,
    pub columns: Vec<Column>,
    pub bit_vector: Option<Vec<u8>>,
    /// While a statement runs, a parameter message is its own kind.
    pub in_statement: bool,
    /// While a LOB call runs: its locator's length.
    pub lob_locator: Option<usize>,
}

/// The next message, the context unchanged: the caller applies what it says.
pub fn message(r: &mut Reader, context: &Context) -> Read<Message> {
    let kind = r.u8()?;
    Ok(match kind {
        id::PROTOCOL => Message::Protocol(Box::new(protocol(r, &context.caps)?)),
        id::DATA_TYPES => {
            data_types(r)?;
            Message::DataTypes
        }
        id::ERROR => Message::Error(error(r, &context.caps)?),
        id::WARNING => Message::Warning(warning(r)?),
        id::PARAMETER if context.lob_locator.is_some() => {
            let locator = r.take(context.lob_locator.unwrap_or(0))?.to_vec();
            let amount = Some(r.sb8()?);
            Message::LobParameter { locator, amount }
        }
        id::PARAMETER if context.in_statement => {
            query_parameter(r)?;
            Message::QueryParameter
        }
        id::PARAMETER => Message::Parameters(parameters(r)?),
        id::STATUS => {
            r.ub4()?; // call status
            r.ub2()?; // end-to-end sequence number
            Message::Status
        }
        id::IO_VECTOR => {
            io_vector(r)?;
            Message::IoVector
        }
        id::DESCRIBE_INFO => {
            r.skip_bytes()?;
            Message::Describe(describe(r, &context.caps)?)
        }
        id::ROW_HEADER => Message::RowHeader(row_header(r)?),
        id::ROW_DATA => Message::Row(row(r, context)?),
        id::BIT_VECTOR => {
            r.ub2()?; // columns sent
            let length = context.columns.len().div_ceil(8);
            Message::BitVector(r.take(length)?.to_vec())
        }
        id::SERVER_SIDE_PIGGYBACK => {
            piggyback(r)?;
            Message::Piggyback
        }
        id::LOB_DATA => Message::LobData(r.bytes_or_empty()?),
        id::FLUSH_OUT_BINDS => Message::FlushOutBinds,
        id::END_OF_REQUEST => Message::EndOfRequest,
        _ => return Err(Short::Malformed("a message of a kind Oracle doesn't send")),
    })
}

fn protocol(r: &mut Reader, caps: &Caps) -> Read<Caps> {
    r.skip(2)?; // protocol array
    r.nul_terminated()?; // the server's banner
    let mut caps = caps.clone();
    caps.charset = r.u16_le()?;
    r.skip(1)?; // server flags
    let elements = r.u16_le()?;
    r.skip(usize::from(elements) * 5)?;
    let fdo_length = r.u16()?;
    let fdo = r.take(usize::from(fdo_length))?;
    let ncharset = (|| {
        let at = 6 + usize::from(*fdo.get(5)?) + usize::from(*fdo.get(6)?);
        Some(u16::from(*fdo.get(at + 3)?) << 8 | u16::from(*fdo.get(at + 4)?))
    })();
    if let Some(ncharset) = ncharset {
        caps.ncharset = ncharset;
    }
    let compile = r.bytes_or_empty()?;
    caps.adjust_for_server_compile(&compile);
    let runtime = r.bytes_or_empty()?;
    caps.adjust_for_server_runtime(&runtime);
    Ok(caps)
}

fn data_types(r: &mut Reader) -> Read<()> {
    loop {
        if r.u16()? == 0 {
            return Ok(());
        }
        if r.u16()? != 0 {
            r.skip(4)?;
        }
    }
}

fn parameters(r: &mut Reader) -> Read<HashMap<String, (String, u32)>> {
    let count = r.ub2()?;
    let mut out = HashMap::new();
    for _ in 0..count {
        r.ub4()?; // key length
        let key = r.string()?;
        let length = r.ub4()?;
        let value = if length > 0 { r.string()? } else { String::new() };
        let flags = r.ub4()?;
        out.insert(key, (value, flags));
    }
    Ok(out)
}

fn query_parameter(r: &mut Reader) -> Read<()> {
    let count = r.ub2()?; // al8o4l
    for _ in 0..count {
        r.ub4()?;
    }
    let bytes = r.ub2()?; // al8txl
    r.skip(usize::from(bytes))?;
    let pairs = r.ub2()?;
    for _ in 0..pairs {
        if r.ub2()? > 0 {
            r.skip_bytes()?; // key
        }
        if r.ub2()? > 0 {
            r.skip_bytes()?; // value
        }
        r.ub2()?; // keyword number
    }
    let bytes = r.ub2()?;
    r.skip(usize::from(bytes))?;
    Ok(())
}

fn rowid(r: &mut Reader) -> Read<Option<String>> {
    let rba = r.ub4()?;
    let partition = r.ub2()?;
    r.skip(1)?;
    let block = r.ub4()?;
    let slot = r.ub2()?;
    Ok(types::rowid_text(rba, partition, block, slot))
}

pub fn error(r: &mut Reader, caps: &Caps) -> Read<ServerError> {
    r.ub4()?; // end of call status
    r.ub2()?; // end-to-end sequence number
    r.ub4()?; // current row number
    r.ub2()?; // error number
    r.ub2()?; // array element errors
    r.ub2()?;
    let cursor = r.ub2()?;
    let position = r.ub2()?;
    r.skip(6)?; // SQL type, fatal, flags, user cursor options, UDI parameter, warning
    rowid(r)?;
    r.ub4()?; // OS error
    r.skip(2)?; // statement number, call number
    r.ub2()?; // padding
    r.ub4()?; // success iterations
    if r.ub4()? > 0 {
        r.skip_bytes()?; // logical rowid
    }
    let codes = r.ub2()?;
    if codes > 0 {
        let first = r.u8()?;
        for _ in 0..codes {
            if first == LONG_LENGTH_INDICATOR {
                r.ub4()?;
            }
            r.ub2()?;
        }
        if first == LONG_LENGTH_INDICATOR {
            r.skip(1)?;
        }
    }
    let offsets = r.ub2()?;
    if offsets > 0 {
        let first = r.u8()?;
        for _ in 0..offsets {
            if first == LONG_LENGTH_INDICATOR {
                r.ub4()?;
            }
            r.ub4()?;
        }
        if first == LONG_LENGTH_INDICATOR {
            r.skip(1)?;
        }
    }
    let messages = r.ub2()?;
    if messages > 0 {
        r.skip(1)?; // packet size
        for _ in 0..messages {
            r.ub2()?; // chunk length
            r.string()?;
            r.skip(2)?; // end marker
        }
    }
    let number = r.ub4()?;
    let row_count = r.ub8()?;
    if caps.ttc_field_version >= field::V20_1 {
        r.ub4()?; // SQL type
        r.ub4()?; // server checksum
    }
    let message = if number != 0 { r.string()?.trim().to_string() } else { String::new() };
    Ok(ServerError { number, message, cursor, position, row_count })
}

fn warning(r: &mut Reader) -> Read<ServerError> {
    let number = r.u16()?;
    let length = r.u16()?;
    r.skip(2)?; // flags
    let message = if number != 0 && length > 0 {
        String::from_utf8_lossy(r.take(usize::from(length))?).trim().to_string()
    } else {
        String::new()
    };
    Ok(ServerError { number: u32::from(number), message, ..ServerError::default() })
}

fn io_vector(r: &mut Reader) -> Read<()> {
    r.skip(1)?; // flag
    let requests = r.ub2()?;
    let iterations = r.ub4()?;
    let binds = u64::from(iterations) * 256 + u64::from(requests);
    r.ub4()?; // iterations this time
    r.ub2()?; // uac buffer length
    let bit_vector = r.ub2()?;
    r.skip(usize::from(bit_vector))?;
    let rowid = r.ub2()?;
    r.skip(usize::from(rowid))?;
    r.skip(binds as usize)?; // each bind's direction
    Ok(())
}

pub fn describe(r: &mut Reader, caps: &Caps) -> Read<Vec<Column>> {
    r.ub4()?; // max row size
    let count = r.ub4()?;
    if count > 0 {
        r.skip(1)?;
    }
    let mut columns = Vec::with_capacity(count.min(1000) as usize);
    for _ in 0..count {
        columns.push(column(r, caps)?);
    }
    if r.ub4()? > 0 {
        r.skip_bytes()?; // current date
    }
    r.ub4()?; // dcbflag
    r.ub4()?; // dcbmdbz
    r.ub4()?; // dcbmnpr
    r.ub4()?; // dcbmxpr
    if r.ub4()? > 0 {
        r.skip_bytes()?; // dcbqcky
    }
    Ok(columns)
}

fn column(r: &mut Reader, caps: &Caps) -> Read<Column> {
    let ora_type = r.u8()?;
    r.skip(1)?; // flags
    let precision = r.u8()? as i8;
    let scale = r.u8()? as i8;
    let buffer_size = r.ub4()?;
    r.ub4()?; // max number of array elements
    r.ub8()?; // cont flags
    if r.ub4()? > 0 {
        r.skip_bytes()?; // OID
    }
    r.ub2()?; // version
    r.ub2()?; // character set id
    let csfrm = r.u8()?;
    let mut size = r.ub4()?;
    if ora_type == types::RAW {
        size = buffer_size;
    }
    if caps.ttc_field_version >= field::V12_2 {
        r.ub4()?; // oaccolid
    }
    let nullable = r.u8()? != 0;
    r.skip(1)?; // v7 length of name
    if r.ub4()? == 0 {
        return Err(Short::Malformed("a column without a name"));
    }
    let name = r.string()?;
    if r.ub4()? > 0 {
        r.string()?; // type's schema
    }
    if r.ub4()? > 0 {
        r.string()?; // type's name
    }
    r.ub2()?; // column position
    r.ub4()?; // uds flag
    if caps.ttc_field_version >= field::V23_1 {
        if r.ub4()? > 0 {
            r.string()?; // domain's schema
        }
        if r.ub4()? > 0 {
            r.string()?; // domain's name
        }
    }
    if caps.ttc_field_version >= field::V23_1_EXT_3 && r.ub4()? > 0 {
        r.skip(1)?;
        let annotations = r.ub4()?;
        r.skip(1)?;
        for _ in 0..annotations {
            r.ub4()?;
            r.string()?; // key
            if r.ub4()? > 0 {
                r.string()?; // value
            }
            r.ub4()?; // flags
        }
        r.ub4()?; // flags
    }
    if caps.ttc_field_version >= field::V23_4 {
        r.ub4()?; // vector dimensions
        r.skip(2)?; // vector format, flags
    }
    Ok(Column { name, ora_type, csfrm, precision, scale, buffer_size, size, nullable })
}

fn row_header(r: &mut Reader) -> Read<Option<Vec<u8>>> {
    r.skip(1)?; // flags
    r.ub2()?; // number of requests
    r.ub4()?; // iteration number
    r.ub4()?; // number of iterations
    r.ub2()?; // buffer length
    let mut bit_vector = None;
    let bytes = r.ub4()?;
    if bytes > 0 {
        r.skip(1)?; // repeated length
        bit_vector = Some(r.take(bytes as usize)?.to_vec());
    }
    if r.ub4()? > 0 {
        r.skip_bytes()?; // rxhrid
    }
    Ok(bit_vector)
}

fn row(r: &mut Reader, context: &Context) -> Read<Vec<Option<Value>>> {
    let mut out = Vec::with_capacity(context.columns.len());
    for (index, column) in context.columns.iter().enumerate() {
        let repeated = context
            .bit_vector
            .as_ref()
            .is_some_and(|bits| bits.get(index / 8).is_some_and(|b| b & (1 << (index % 8)) == 0));
        if repeated {
            out.push(None);
        } else {
            out.push(Some(cell(r, column, &context.caps)?));
        }
    }
    Ok(out)
}

/// A slice that may be NULL (length 0 or 255) or chunked.
fn value_bytes(r: &mut Reader) -> Read<Value> {
    Ok(match r.bytes()? {
        Some(bytes) => Value::Bytes(bytes),
        None => Value::Null,
    })
}

fn cell(r: &mut Reader, column: &Column, caps: &Caps) -> Read<Value> {
    let kind = column.ora_type;
    if column.buffer_size == 0 && !matches!(kind, types::LONG | types::LONG_RAW | types::UROWID) {
        return Ok(Value::Null);
    }
    let value = match kind {
        types::VARCHAR
        | types::CHAR
        | types::LONG
        | types::RAW
        | types::LONG_RAW
        | types::NUMBER
        | types::BINARY_INTEGER
        | types::DATE
        | types::TIMESTAMP
        | types::TIMESTAMP_LTZ
        | types::TIMESTAMP_TZ
        | types::BINARY_DOUBLE
        | types::BINARY_FLOAT
        | types::BOOLEAN
        | types::INTERVAL_DS
        | types::INTERVAL_YM
        | types::UROWID => value_bytes(r)?,
        types::ROWID => {
            let length = r.u8()?;
            if length == 0 || length == NULL_LENGTH_INDICATOR {
                Value::Null
            } else {
                rowid(r)?.map_or(Value::Null, Value::Text)
            }
        }
        types::CURSOR => {
            r.skip(1)?; // length (fixed)
            describe(r, caps)?;
            r.ub2()?; // cursor id
            Value::Skipped
        }
        types::CLOB | types::BLOB | types::BFILE => {
            if r.ub4()? > 0 {
                let size = if kind == types::BFILE {
                    0
                } else {
                    let size = r.ub8()?;
                    r.ub4()?; // chunk size
                    size
                };
                Value::Lob { size, locator: r.bytes_or_empty()? }
            } else {
                Value::Null
            }
        }
        types::JSON | types::VECTOR => {
            if r.ub4()? > 0 {
                r.ub8()?; // size
                r.ub4()?; // chunk size
                let data = r.bytes()?;
                r.skip_bytes()?; // locator
                if data.is_some() { Value::Skipped } else { Value::Null }
            } else {
                Value::Null
            }
        }
        types::INT_NAMED => {
            let mut empty = true;
            for _ in 0..3 {
                if r.ub4()? > 0 {
                    r.skip_bytes()?; // type OID, OID, snapshot
                }
            }
            r.ub2()?; // version
            let length = r.ub4()?;
            r.ub2()?; // flags
            if length > 0 {
                empty = false;
                r.skip_bytes()?;
            }
            if empty { Value::Null } else { Value::Skipped }
        }
        _ => return Err(Short::Malformed("a column of a type this client doesn't read")),
    };
    if matches!(kind, types::LONG | types::LONG_RAW) {
        r.sb4()?; // null indicator
        r.ub4()?; // return code
    }
    Ok(value)
}

fn piggyback(r: &mut Reader) -> Read<()> {
    let code = r.u8()?;
    match code {
        // OS pid (MTS)
        2 => {
            r.ub2()?;
            r.skip_bytes()?;
        }
        // sync
        5 => {
            r.ub2()?;
            r.skip(1)?;
            let elements = r.ub2()?;
            r.skip(1)?;
            for _ in 0..elements {
                if r.ub2()? > 0 {
                    r.skip_bytes()?;
                }
                if r.ub2()? > 0 {
                    r.skip_bytes()?;
                }
                r.ub2()?;
            }
            r.ub4()?;
        }
        // LTXID
        7 => {
            let length = r.ub4()?;
            r.skip(length as usize)?;
        }
        // AC replay context
        8 => {
            r.ub2()?;
            r.skip(1)?;
            r.ub4()?;
            r.ub4()?;
            r.skip(1)?;
            let length = r.ub4()?;
            r.skip(length as usize)?;
        }
        // ext sync
        9 => {
            r.ub2()?;
            r.skip(1)?;
        }
        // session return
        4 => {
            r.ub2()?;
            r.skip(1)?;
            let elements = r.ub2()?;
            if elements > 0 {
                r.skip(1)?;
                for _ in 0..elements {
                    if r.ub2()? > 0 {
                        r.skip_bytes()?;
                    }
                    if r.ub2()? > 0 {
                        r.skip_bytes()?;
                    }
                    r.ub2()?;
                }
            }
            r.ub4()?; // session flags
            r.ub4()?; // session id
            r.ub2()?; // serial number
        }
        _ => {}
    }
    Ok(())
}

/// A response as its packets arrive: their payloads joined, each message
/// read once whole, the context following it — the columns, the next row's
/// bit vector, the server's capabilities — and each row made whole from
/// the row before.
#[derive(Debug, Default)]
pub struct Reading {
    pub context: Context,
    previous: Vec<Value>,
    buffer: Vec<u8>,
    consumed: usize,
    out: Vec<Message>,
}

impl Reading {
    pub fn new(context: Context) -> Reading {
        Reading { context, ..Reading::default() }
    }

    /// A response begins (or begins again, after the server's break).
    pub fn start(&mut self) {
        self.buffer.clear();
        self.consumed = 0;
        self.out.clear();
    }

    /// A data packet's messages (its payload past the data flags); whether
    /// the response has ended.
    pub fn feed(&mut self, data: &[u8]) -> Result<bool, &'static str> {
        self.buffer.extend_from_slice(data);
        loop {
            let mut reader = Reader::new(&self.buffer[self.consumed..]);
            if reader.is_empty() {
                return Ok(false);
            }
            let message = match message(&mut reader, &self.context) {
                Ok(message) => message,
                Err(Short::More) => return Ok(false),
                Err(Short::Malformed(what)) => return Err(what),
            };
            self.consumed += reader.position();
            let end = self.follow(&message);
            match message {
                Message::Row(cells) => {
                    let row = self.whole_row(cells);
                    self.out.push(Message::Row(row.into_iter().map(Some).collect()));
                }
                Message::EndOfRequest => {}
                message => self.out.push(message),
            }
            if end {
                return Ok(true);
            }
        }
    }

    /// The response's messages, its rows whole.
    pub fn take(&mut self) -> Vec<Message> {
        self.buffer.clear();
        self.consumed = 0;
        std::mem::take(&mut self.out)
    }

    /// The context as a message leaves it, and whether it ends the response:
    /// the end-of-request message where the server sends one, else the
    /// message that closes each kind of call.
    fn follow(&mut self, message: &Message) -> bool {
        let eor = self.context.caps.end_of_request;
        match message {
            Message::Protocol(caps) => {
                self.context.caps = (**caps).clone();
                !eor
            }
            Message::DataTypes | Message::Parameters(_) | Message::Status | Message::Error(_) => {
                !eor
            }
            Message::Describe(columns) => {
                self.context.columns = columns.clone();
                self.context.bit_vector = None;
                self.previous.clear();
                false
            }
            Message::RowHeader(bits) => {
                if bits.is_some() {
                    self.context.bit_vector = bits.clone();
                }
                false
            }
            Message::BitVector(bits) => {
                self.context.bit_vector = Some(bits.clone());
                false
            }
            Message::EndOfRequest => eor,
            _ => false,
        }
    }

    /// A row with its repeated columns filled from the row before.
    fn whole_row(&mut self, cells: Vec<Option<Value>>) -> Vec<Value> {
        self.context.bit_vector = None;
        let row: Vec<Value> = cells
            .into_iter()
            .enumerate()
            .map(|(at, cell)| {
                cell.unwrap_or_else(|| self.previous.get(at).cloned().unwrap_or(Value::Null))
            })
            .collect();
        self.previous = row.clone();
        row
    }
}

/// What an ACCEPT says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accept {
    pub version: u16,
    pub options: u16,
    pub sdu: u32,
    pub flags: u32,
}

pub fn accept(payload: &[u8]) -> Read<Accept> {
    let mut r = Reader::new(payload);
    let version = r.u16()?;
    let options = r.u16()?;
    r.skip(20)?;
    let sdu = r.u32()?;
    let flags = if version >= crate::request::VERSION_MIN_OOB_CHECK {
        r.skip(5)?;
        r.u32()?
    } else {
        0
    };
    Ok(Accept { version, options, sdu, flags })
}

/// A REFUSE's or REDIRECT's text: what the listener wrote.
pub fn listener_text(payload: &[u8], refuse: bool) -> String {
    let mut r = Reader::new(payload);
    let text = (|| {
        if refuse {
            r.skip(2)?; // user and system reasons
        }
        let length = r.u16()?;
        let data = r.take(usize::from(length).min(r.remaining()))?;
        Ok::<_, Short>(String::from_utf8_lossy(data).into_owned())
    })();
    text.unwrap_or_default()
}

/// The ORA- number in a listener's `(ERR=12514)`.
pub fn listener_error(text: &str) -> Option<u32> {
    let at = text.find("(ERR=")? + 5;
    let digits: String = text[at..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listeners_refusal_is_read() {
        let data =
            b"(DESCRIPTION=(TMP=)(VSNNUM=0)(ERR=12514)(ERROR_STACK=(ERROR=(CODE=12514)(EMFI=4))))";
        let mut payload = vec![1, 4];
        payload.extend_from_slice(&(data.len() as u16).to_be_bytes());
        payload.extend_from_slice(data);
        let text = listener_text(&payload, true);
        assert_eq!(listener_error(&text), Some(12514));
        assert_eq!(listener_error("(ERR=)"), None);
    }
}
