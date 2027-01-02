//! Kafka's protocol as bytes, both ways — no client library: requests and
//! answers of the APIs the panel uses, the classic versions and the
//! flexible ones (KIP-482: compact strings, arrays and bytes, tagged
//! fields), the version both sides speak picked from ApiVersions; record
//! batches (magic 2) read and written. Swift's `KafkaWire`.

use std::collections::BTreeMap;

/// Why an answer can't be read, or what the broker refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    /// The broker's error code, where one was the answer.
    pub code: Option<i16>,
}

impl Failure {
    pub fn new(message: impl Into<String>) -> Failure {
        Failure { message: message.into(), code: None }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

type Answer<T> = Result<T, Failure>;

fn early() -> Failure {
    Failure::new("Kafka's answer ended early.")
}

/// The APIs, their keys, and the versions this reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Api {
    Produce,
    Fetch,
    ListOffsets,
    Metadata,
    OffsetFetch,
    FindCoordinator,
    DescribeGroups,
    ListGroups,
    SaslHandshake,
    ApiVersions,
    SaslAuthenticate,
    CreateTopics,
    DeleteTopics,
    DescribeConfigs,
    IncrementalAlterConfigs,
    OffsetCommit,
}

impl Api {
    pub const ALL: [Api; 16] = [
        Api::Produce,
        Api::Fetch,
        Api::ListOffsets,
        Api::Metadata,
        Api::OffsetFetch,
        Api::FindCoordinator,
        Api::DescribeGroups,
        Api::ListGroups,
        Api::SaslHandshake,
        Api::ApiVersions,
        Api::SaslAuthenticate,
        Api::CreateTopics,
        Api::DeleteTopics,
        Api::DescribeConfigs,
        Api::IncrementalAlterConfigs,
        Api::OffsetCommit,
    ];

    pub fn key(self) -> i16 {
        match self {
            Api::Produce => 0,
            Api::Fetch => 1,
            Api::ListOffsets => 2,
            Api::Metadata => 3,
            Api::OffsetFetch => 9,
            Api::FindCoordinator => 10,
            Api::DescribeGroups => 15,
            Api::ListGroups => 16,
            Api::SaslHandshake => 17,
            Api::ApiVersions => 18,
            Api::SaslAuthenticate => 36,
            Api::CreateTopics => 19,
            Api::DeleteTopics => 20,
            Api::DescribeConfigs => 32,
            Api::IncrementalAlterConfigs => 44,
            Api::OffsetCommit => 8,
        }
    }

    /// The oldest a Kafka 4 broker still takes, to the newest whose fields
    /// this knows.
    pub fn range(self) -> (i16, i16) {
        match self {
            Api::Produce => (3, 13),
            Api::Fetch => (4, 18),
            Api::ListOffsets => (1, 11),
            Api::Metadata => (1, 13),
            Api::OffsetFetch => (2, 9),
            Api::FindCoordinator => (0, 6),
            Api::DescribeGroups => (0, 6),
            Api::ListGroups => (0, 5),
            Api::SaslHandshake => (1, 1),
            Api::ApiVersions => (0, 0),
            Api::SaslAuthenticate => (0, 2),
            Api::CreateTopics => (2, 7),
            Api::DeleteTopics => (1, 6),
            Api::DescribeConfigs => (1, 4),
            Api::IncrementalAlterConfigs => (0, 1),
            Api::OffsetCommit => (2, 9),
        }
    }

    /// The first flexible version; `None`: none is.
    pub fn flexible_from(self) -> Option<i16> {
        match self {
            Api::Produce => Some(9),
            Api::Fetch => Some(12),
            Api::ListOffsets => Some(6),
            Api::Metadata => Some(9),
            Api::OffsetFetch => Some(6),
            Api::FindCoordinator => Some(3),
            Api::DescribeGroups => Some(5),
            Api::ListGroups => Some(3),
            Api::SaslHandshake => None,
            Api::ApiVersions => Some(3),
            Api::SaslAuthenticate => Some(2),
            Api::CreateTopics => Some(5),
            Api::DeleteTopics => Some(4),
            Api::DescribeConfigs => Some(4),
            Api::IncrementalAlterConfigs => Some(1),
            Api::OffsetCommit => Some(8),
        }
    }

    pub fn is_flexible(self, version: i16) -> bool {
        self.flexible_from().is_some_and(|it| version >= it)
    }

    pub fn name(self) -> &'static str {
        match self {
            Api::Produce => "Produce",
            Api::Fetch => "Fetch",
            Api::ListOffsets => "ListOffsets",
            Api::Metadata => "Metadata",
            Api::OffsetFetch => "OffsetFetch",
            Api::FindCoordinator => "FindCoordinator",
            Api::DescribeGroups => "DescribeGroups",
            Api::ListGroups => "ListGroups",
            Api::SaslHandshake => "SaslHandshake",
            Api::ApiVersions => "ApiVersions",
            Api::SaslAuthenticate => "SaslAuthenticate",
            Api::CreateTopics => "CreateTopics",
            Api::DeleteTopics => "DeleteTopics",
            Api::DescribeConfigs => "DescribeConfigs",
            Api::IncrementalAlterConfigs => "IncrementalAlterConfigs",
            Api::OffsetCommit => "OffsetCommit",
        }
    }
}

/// The version to speak: the newest both say — at most `up_to` — or why
/// there is none.
pub fn version(api: Api, broker: &BTreeMap<i16, (i16, i16)>, up_to: Option<i16>) -> Answer<i16> {
    let Some(&(their_low, their_high)) = broker.get(&api.key()) else {
        return Err(Failure::new(format!("The broker doesn't speak {}.", api.name())));
    };
    let (low, high) = api.range();
    let mine_high = high.min(low.max(up_to.unwrap_or(high)));
    if !(their_low <= mine_high && low <= their_high) {
        let when = if their_low > mine_high {
            format!("only from version {their_low}")
        } else {
            format!("only up to version {their_high}")
        };
        return Err(Failure::new(format!(
            "The broker speaks {} {when}; Overterm speaks {low}–{mine_high}.",
            api.name()
        )));
    }
    Ok(mine_high.min(their_high))
}

// MARK: Bytes

/// A request's body; `flexible`: compact lengths and tagged fields.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    pub bytes: Vec<u8>,
    pub flexible: bool,
}

impl Writer {
    pub fn new(flexible: bool) -> Writer {
        Writer { bytes: Vec::new(), flexible }
    }

    pub fn int8(&mut self, v: i8) {
        self.bytes.push(v as u8);
    }

    pub fn bool(&mut self, v: bool) {
        self.bytes.push(u8::from(v));
    }

    pub fn int16(&mut self, v: i16) {
        self.bytes.extend_from_slice(&v.to_be_bytes());
    }

    pub fn int32(&mut self, v: i32) {
        self.bytes.extend_from_slice(&v.to_be_bytes());
    }

    pub fn uint32(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_be_bytes());
    }

    pub fn int64(&mut self, v: i64) {
        self.bytes.extend_from_slice(&v.to_be_bytes());
    }

    fn length(&mut self, count: Option<usize>) {
        self.uvarint(count.map_or(0, |it| it as u64 + 1));
    }

    pub fn string(&mut self, s: Option<&str>) {
        let Some(s) = s else {
            if self.flexible {
                self.length(None)
            } else {
                self.int16(-1)
            }
            return;
        };
        let utf8 = &s.as_bytes()[..s.len().min(i16::MAX as usize)];
        if self.flexible {
            self.length(Some(utf8.len()))
        } else {
            self.int16(utf8.len() as i16)
        }
        self.bytes.extend_from_slice(utf8);
    }

    pub fn data(&mut self, b: Option<&[u8]>) {
        let Some(b) = b else {
            if self.flexible {
                self.length(None)
            } else {
                self.int32(-1)
            }
            return;
        };
        if self.flexible {
            self.length(Some(b.len()))
        } else {
            self.int32(b.len() as i32)
        }
        self.bytes.extend_from_slice(b);
    }

    pub fn array<T>(&mut self, items: Option<&[T]>, mut each: impl FnMut(&mut Writer, &T)) {
        let Some(items) = items else {
            if self.flexible {
                self.length(None)
            } else {
                self.int32(-1)
            }
            return;
        };
        if self.flexible {
            self.length(Some(items.len()))
        } else {
            self.int32(items.len() as i32)
        }
        for item in items {
            each(self, item);
        }
    }

    /// A structure's tagged fields: none sent.
    pub fn tags(&mut self) {
        if self.flexible {
            self.uvarint(0);
        }
    }

    /// A UUID's 16 bytes; anything else as the zero UUID.
    pub fn uuid(&mut self, id: Option<&[u8]>) {
        match id.filter(|it| it.len() == 16) {
            Some(id) => self.bytes.extend_from_slice(id),
            None => self.bytes.extend_from_slice(&[0; 16]),
        }
    }

    pub fn uvarint(&mut self, v: u64) {
        let mut u = v;
        while u >= 0x80 {
            self.bytes.push((u & 0x7F) as u8 | 0x80);
            u >>= 7;
        }
        self.bytes.push(u as u8);
    }

    pub fn varint(&mut self, v: i64) {
        self.uvarint(((v << 1) ^ (v >> 63)) as u64);
    }

    pub fn var_data(&mut self, b: Option<&[u8]>) {
        let Some(b) = b else { return self.varint(-1) };
        self.varint(b.len() as i64);
        self.bytes.extend_from_slice(b);
    }

    pub fn raw(&mut self, b: &[u8]) {
        self.bytes.extend_from_slice(b);
    }
}

/// An answer's body; every length checked against what is left.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
    end: usize,
    pub flexible: bool,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], flexible: bool) -> Reader<'a> {
        Reader { bytes, at: 0, end: bytes.len(), flexible }
    }

    pub fn span(bytes: &'a [u8], from: usize, to: usize) -> Reader<'a> {
        Reader { bytes, at: from, end: to.min(bytes.len()), flexible: false }
    }

    pub fn remaining(&self) -> usize {
        self.end.saturating_sub(self.at)
    }

    pub fn take(&mut self, count: usize) -> Answer<&'a [u8]> {
        if count > self.remaining() {
            return Err(early());
        }
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(slice)
    }

    fn fixed<const N: usize>(&mut self) -> Answer<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| early())
    }

    pub fn int8(&mut self) -> Answer<i8> {
        Ok(self.fixed::<1>()?[0] as i8)
    }

    pub fn bool(&mut self) -> Answer<bool> {
        Ok(self.int8()? != 0)
    }

    pub fn int16(&mut self) -> Answer<i16> {
        Ok(i16::from_be_bytes(self.fixed()?))
    }

    pub fn int32(&mut self) -> Answer<i32> {
        Ok(i32::from_be_bytes(self.fixed()?))
    }

    pub fn uint32(&mut self) -> Answer<u32> {
        Ok(u32::from_be_bytes(self.fixed()?))
    }

    pub fn int64(&mut self) -> Answer<i64> {
        Ok(i64::from_be_bytes(self.fixed()?))
    }

    /// A compact length: `None` for null, never more than is left.
    fn length(&mut self) -> Answer<Option<usize>> {
        let raw = self.uvarint()?;
        if raw == 0 {
            return Ok(None);
        }
        if raw - 1 > self.remaining() as u64 {
            return Err(early());
        }
        Ok(Some((raw - 1) as usize))
    }

    pub fn string(&mut self) -> Answer<Option<String>> {
        let length = if self.flexible {
            self.length()?
        } else {
            let n = self.int16()?;
            (n >= 0).then_some(n as usize)
        };
        match length {
            Some(length) => Ok(Some(String::from_utf8_lossy(self.take(length)?).into_owned())),
            None => Ok(None),
        }
    }

    pub fn data(&mut self) -> Answer<Option<Vec<u8>>> {
        let length = if self.flexible {
            self.length()?
        } else {
            let n = self.int32()?;
            (n >= 0).then_some(n as usize)
        };
        match length {
            Some(length) => Ok(Some(self.take(length)?.to_vec())),
            None => Ok(None),
        }
    }

    pub fn array<T>(
        &mut self,
        mut each: impl FnMut(&mut Reader<'a>) -> Answer<T>,
    ) -> Answer<Vec<T>> {
        let count: i64 = if self.flexible {
            self.length()?.map_or(0, |it| it as i64)
        } else {
            i64::from(self.int32()?)
        };
        if count <= 0 {
            return Ok(Vec::new());
        }
        // Each element is at least a byte.
        if count as u64 > self.remaining() as u64 {
            return Err(early());
        }
        let mut items = Vec::with_capacity(count as usize);
        for _ in 0..count {
            items.push(each(self)?);
        }
        Ok(items)
    }

    /// A structure's tagged fields, passed over.
    pub fn skip_tags(&mut self) -> Answer<()> {
        if !self.flexible {
            return Ok(());
        }
        let count = self.uvarint()?;
        if count > (self.remaining() / 2) as u64 {
            return Err(Failure::new("Kafka's answer has a broken count of tagged fields."));
        }
        for _ in 0..count {
            self.uvarint()?;
            let size = self.uvarint()?;
            if size > self.remaining() as u64 {
                return Err(early());
            }
            self.take(size as usize)?;
        }
        Ok(())
    }

    /// A UUID's 16 bytes; `None` for the zero UUID.
    pub fn uuid(&mut self) -> Answer<Option<Vec<u8>>> {
        let id = self.take(16)?;
        Ok(if id.iter().all(|it| *it == 0) { None } else { Some(id.to_vec()) })
    }

    pub fn uvarint(&mut self) -> Answer<u64> {
        let mut u: u64 = 0;
        let mut shift: u64 = 0;
        loop {
            if shift >= 64 {
                return Err(Failure::new("A varint in Kafka's answer runs past 64 bits."));
            }
            let byte = self.take(1)?[0];
            u |= u64::from(byte & 0x7F).wrapping_shl(shift as u32);
            if byte < 0x80 {
                break;
            }
            shift += 7;
        }
        Ok(u)
    }

    pub fn varint(&mut self) -> Answer<i64> {
        let u = self.uvarint()?;
        Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
    }

    pub fn var_data(&mut self) -> Answer<Option<Vec<u8>>> {
        let length = self.varint()?;
        if length < 0 {
            return Ok(None);
        }
        Ok(Some(self.take(usize::try_from(length).map_err(|_| early())?)?.to_vec()))
    }
}

// MARK: Frames

pub const CLIENT_ID: &str = "overterm";

/// A request as it goes on the wire: its size, the header, the body.
pub fn request(api: Api, version: i16, correlation: i32, body: &[u8]) -> Vec<u8> {
    let mut header = Writer::new(false);
    header.int16(api.key());
    header.int16(version);
    header.int32(correlation);
    header.string(Some(CLIENT_ID));
    if api.is_flexible(version) {
        header.uvarint(0);
    }
    let mut frame = Writer::new(false);
    frame.int32((header.bytes.len() + body.len()) as i32);
    frame.raw(&header.bytes);
    frame.raw(body);
    frame.bytes
}

/// One whole answer at the start of `bytes`: its correlation id, its body
/// and the bytes it took; `None` until all of it has come.
pub fn answer(bytes: &[u8]) -> Answer<Option<(i32, Vec<u8>, usize)>> {
    if bytes.len() < 4 {
        return Ok(None);
    }
    let mut reader = Reader::new(bytes, false);
    let size = reader.int32()?;
    if !(4..=256 << 20).contains(&size) {
        return Err(Failure::new(format!("Kafka's answer said it was {size} bytes long.")));
    }
    let size = size as usize;
    if bytes.len() < 4 + size {
        return Ok(None);
    }
    let correlation = reader.int32()?;
    Ok(Some((correlation, bytes[8..4 + size].to_vec(), 4 + size)))
}

/// An answer's body without the rest of its header.
pub fn body(answer: &[u8], api: Api, version: i16) -> Answer<Vec<u8>> {
    if !api.is_flexible(version) || api == Api::ApiVersions {
        return Ok(answer.to_vec());
    }
    let mut r = Reader::new(answer, true);
    r.skip_tags()?;
    Ok(answer[r.at..].to_vec())
}

// MARK: Errors

/// A Kafka error code in words.
pub fn error(code: i16) -> String {
    let name = match code {
        -1 => "an error the broker didn't name",
        1 => "OFFSET_OUT_OF_RANGE",
        2 => "CORRUPT_MESSAGE",
        3 => "UNKNOWN_TOPIC_OR_PARTITION — no such topic",
        5 => "LEADER_NOT_AVAILABLE",
        6 => "NOT_LEADER_OR_FOLLOWER",
        7 => "REQUEST_TIMED_OUT",
        10 => "MESSAGE_TOO_LARGE",
        14 => "COORDINATOR_LOAD_IN_PROGRESS",
        15 => "COORDINATOR_NOT_AVAILABLE",
        16 => "NOT_COORDINATOR",
        17 => "INVALID_TOPIC_EXCEPTION",
        19 => "NOT_ENOUGH_REPLICAS",
        29 => "TOPIC_AUTHORIZATION_FAILED — this user may not read or write the topic",
        30 => "GROUP_AUTHORIZATION_FAILED — this user may not describe the group",
        31 => "CLUSTER_AUTHORIZATION_FAILED",
        33 => "UNSUPPORTED_SASL_MECHANISM",
        34 => "ILLEGAL_SASL_STATE",
        35 => "UNSUPPORTED_VERSION",
        58 => "SASL_AUTHENTICATION_FAILED",
        69 => "GROUP_ID_NOT_FOUND",
        87 => "INVALID_RECORD",
        36 => "TOPIC_ALREADY_EXISTS — a topic of that name is there",
        37 => "INVALID_PARTITIONS",
        38 => "INVALID_REPLICATION_FACTOR — more replicas than brokers?",
        40 => "INVALID_CONFIG",
        41 => "NOT_CONTROLLER",
        42 => "INVALID_REQUEST",
        44 => "POLICY_VIOLATION — the cluster's create-topic policy refused it",
        73 => "TOPIC_DELETION_DISABLED — the cluster has delete.topic.enable off",
        12 => "OFFSET_METADATA_TOO_LARGE",
        22 => "ILLEGAL_GENERATION",
        25 => "UNKNOWN_MEMBER_ID",
        27 => "REBALANCE_IN_PROGRESS — a consumer is joining the group",
        28 => "INVALID_COMMIT_OFFSET_SIZE",
        68 => "NON_EMPTY_GROUP — a consumer is in the group",
        100 => "UNKNOWN_TOPIC_ID — the topic's id changed (deleted and made again?)",
        _ => return format!("error {code}"),
    };
    name.into()
}

// MARK: ApiVersions

pub fn api_versions(body: &[u8]) -> Answer<BTreeMap<i16, (i16, i16)>> {
    let mut r = Reader::new(body, false);
    let code = r.int16()?;
    let keys = r.array(|r| Ok((r.int16()?, r.int16()?, r.int16()?)))?;
    if code != 0 && keys.is_empty() {
        return Err(Failure::new(format!("The broker refused ApiVersions: {}.", error(code))));
    }
    Ok(keys
        .into_iter()
        .filter(|it| it.1 <= it.2)
        .map(|(key, low, high)| (key, (low, high)))
        .collect())
}

// MARK: Metadata

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broker {
    pub id: i32,
    pub host: String,
    pub port: i32,
    pub rack: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    pub index: i32,
    pub error: i16,
    pub leader: i32,
    pub replicas: Vec<i32>,
    pub in_sync: Vec<i32>,
    pub offline: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Topic {
    pub name: String,
    pub error: i16,
    pub is_internal: bool,
    pub partitions: Vec<Partition>,
    pub id: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub brokers: Vec<Broker>,
    pub cluster_id: Option<String>,
    pub controller: i32,
    pub topics: Vec<Topic>,
}

pub fn metadata_request(version: i16, topics: Option<&[String]>, create: bool) -> Vec<u8> {
    let mut w = Writer::new(Api::Metadata.is_flexible(version));
    w.array(topics, |w, name| {
        if version >= 10 {
            w.uuid(None);
        }
        w.string(Some(name));
        w.tags();
    });
    if version >= 4 {
        w.bool(create);
    }
    if (8..=10).contains(&version) {
        w.bool(false);
    }
    if version >= 8 {
        w.bool(false);
    }
    w.tags();
    w.bytes
}

pub fn metadata(body: &[u8], version: i16) -> Answer<Metadata> {
    let mut r = Reader::new(body, Api::Metadata.is_flexible(version));
    if version >= 3 {
        r.int32()?;
    }
    let brokers = r.array(|r| {
        let broker = Broker {
            id: r.int32()?,
            host: r.string()?.unwrap_or_default(),
            port: r.int32()?,
            rack: if version >= 1 { r.string()? } else { None },
        };
        r.skip_tags()?;
        Ok(broker)
    })?;
    let cluster_id = if version >= 2 { r.string()? } else { None };
    let controller = if version >= 1 { r.int32()? } else { -1 };
    let topics = r.array(|r| {
        let error = r.int16()?;
        let name = r.string()?.unwrap_or_default();
        let id = if version >= 10 { r.uuid()? } else { None };
        let is_internal = if version >= 1 { r.bool()? } else { false };
        let mut partitions = r.array(|r| {
            let error = r.int16()?;
            let index = r.int32()?;
            let leader = r.int32()?;
            if version >= 7 {
                r.int32()?;
            }
            let replicas = r.array(|r| r.int32())?;
            let in_sync = r.array(|r| r.int32())?;
            let offline = if version >= 5 { r.array(|r| r.int32())? } else { Vec::new() };
            r.skip_tags()?;
            Ok(Partition { index, error, leader, replicas, in_sync, offline })
        })?;
        if version >= 8 {
            r.int32()?;
        }
        r.skip_tags()?;
        partitions.sort_by_key(|it| it.index);
        Ok(Topic { name, error, is_internal, partitions, id })
    })?;
    if (8..=10).contains(&version) {
        r.int32()?;
    }
    if version >= 13 {
        let code = r.int16()?;
        if code != 0 {
            return Err(Failure::new(format!("Metadata refused: {}.", error(code))));
        }
    }
    r.skip_tags()?;
    Ok(Metadata { brokers, cluster_id, controller, topics })
}

// MARK: ListOffsets

pub const LATEST: i64 = -1;
pub const EARLIEST: i64 = -2;

pub fn list_offsets_request(version: i16, asks: &BTreeMap<String, Vec<(i32, i64)>>) -> Vec<u8> {
    let mut w = Writer::new(Api::ListOffsets.is_flexible(version));
    w.int32(-1);
    if version >= 2 {
        w.int8(0);
    }
    let topics: Vec<&String> = asks.keys().collect();
    w.array(Some(&topics), |w, topic| {
        w.string(Some(topic));
        w.array(asks.get(*topic).map(Vec::as_slice), |w, (partition, timestamp)| {
            w.int32(*partition);
            if version >= 4 {
                w.int32(-1);
            }
            w.int64(*timestamp);
            w.tags();
        });
        w.tags();
    });
    if version >= 10 {
        w.int32(30_000);
    }
    w.tags();
    w.bytes
}

pub type Offsets = BTreeMap<String, BTreeMap<i32, Result<i64, Failure>>>;

/// Each topic's partitions' offsets; a partition that failed, its error.
pub fn list_offsets(body: &[u8], version: i16) -> Answer<Offsets> {
    let mut r = Reader::new(body, Api::ListOffsets.is_flexible(version));
    if version >= 2 {
        r.int32()?;
    }
    let topics = r.array(|r| {
        let name = r.string()?.unwrap_or_default();
        let partitions = r.array(|r| {
            let index = r.int32()?;
            let error = r.int16()?;
            r.int64()?;
            let offset = r.int64()?;
            if version >= 4 {
                r.int32()?;
            }
            r.skip_tags()?;
            Ok((index, error, offset))
        })?;
        r.skip_tags()?;
        Ok((name, partitions))
    })?;
    let mut out: Offsets = BTreeMap::new();
    for (topic, partitions) in topics {
        for (index, code, offset) in partitions {
            out.entry(topic.clone())
                .or_default()
                .insert(index, if code == 0 { Ok(offset) } else { Err(Failure::new(error(code))) });
        }
    }
    r.skip_tags()?;
    Ok(out)
}

// MARK: Fetch

pub const LAST_FETCH_BY_NAME: i16 = 12;

pub fn fetch_request(
    version: i16,
    topic: &str,
    topic_id: Option<&[u8]>,
    partitions: &[(i32, i64)],
    max_bytes: i32,
    max_wait: i32,
) -> Vec<u8> {
    let mut w = Writer::new(Api::Fetch.is_flexible(version));
    if version <= 14 {
        w.int32(-1);
    }
    w.int32(max_wait);
    w.int32(1);
    w.int32(max_bytes);
    w.int8(0);
    if version >= 7 {
        w.int32(0);
        w.int32(-1);
    }
    w.array(Some(&[topic]), |w, topic| {
        if version >= 13 {
            w.uuid(topic_id);
        } else {
            w.string(Some(topic));
        }
        w.array(Some(partitions), |w, (partition, offset)| {
            w.int32(*partition);
            if version >= 9 {
                w.int32(-1);
            }
            w.int64(*offset);
            if version >= 12 {
                w.int32(-1);
            }
            if version >= 5 {
                w.int64(-1);
            }
            w.int32(max_bytes);
            w.tags();
        });
        w.tags();
    });
    if version >= 7 {
        w.array::<u8>(Some(&[]), |_, _| {});
    }
    if version >= 11 {
        w.string(Some(""));
    }
    w.tags();
    w.bytes
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedPartition {
    pub partition: i32,
    pub error: i16,
    pub high_watermark: i64,
    pub records: Vec<u8>,
}

pub fn fetch(body: &[u8], version: i16) -> Answer<Vec<FetchedPartition>> {
    let mut r = Reader::new(body, Api::Fetch.is_flexible(version));
    r.int32()?;
    if version >= 7 {
        let code = r.int16()?;
        r.int32()?;
        if code != 0 {
            return Err(Failure::new(format!("Fetch refused: {}.", error(code))));
        }
    }
    let topics = r.array(|r| {
        if version >= 13 {
            r.uuid()?;
        } else {
            r.string()?;
        }
        let partitions = r.array(|r| {
            let partition = r.int32()?;
            let error = r.int16()?;
            let high_watermark = r.int64()?;
            r.int64()?;
            if version >= 5 {
                r.int64()?;
            }
            r.array(|r| {
                let aborted = (r.int64()?, r.int64()?);
                r.skip_tags()?;
                Ok(aborted)
            })?;
            if version >= 11 {
                r.int32()?;
            }
            let fetched = FetchedPartition {
                partition,
                error,
                high_watermark,
                records: r.data()?.unwrap_or_default(),
            };
            r.skip_tags()?;
            Ok(fetched)
        })?;
        r.skip_tags()?;
        Ok(partitions)
    })?;
    r.skip_tags()?;
    Ok(topics.into_iter().flatten().collect())
}

// MARK: Record batches

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub key: String,
    pub value: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub partition: i32,
    pub offset: i64,
    pub timestamp: i64,
    pub key: Option<Vec<u8>>,
    pub value: Option<Vec<u8>>,
    pub headers: Vec<Header>,
    /// The value's whole size, when `value` keeps only its start.
    pub value_size: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    None,
    Gzip,
    Snappy,
    Lz4,
    Zstd,
}

impl Codec {
    pub fn from_raw(raw: i16) -> Option<Codec> {
        Some(match raw {
            0 => Codec::None,
            1 => Codec::Gzip,
            2 => Codec::Snappy,
            3 => Codec::Lz4,
            4 => Codec::Zstd,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Codec::None => "none",
            Codec::Gzip => "gzip",
            Codec::Snappy => "snappy",
            Codec::Lz4 => "lz4",
            Codec::Zstd => "zstd",
        }
    }
}

/// What a fetch may decode in all.
pub const DECODE_BUDGET: usize = 128 << 20;
/// What of a key or a value is kept.
pub const KEPT: usize = 64 << 10;

/// What opens a compressed batch: its codec and bytes, the plain bytes.
pub type Inflate<'a> = dyn FnMut(Codec, &[u8]) -> Answer<Vec<u8>> + 'a;

/// The messages of a fetch's records, and the offset the next fetch starts
/// at (`None`: no batch was whole).
pub fn messages(
    records: &[u8],
    from: i64,
    wanted: usize,
    inflate: &mut Inflate<'_>,
) -> Answer<(Vec<Message>, Option<i64>)> {
    let mut messages: Vec<Message> = Vec::new();
    let mut next: Option<i64> = None;
    let mut decoded = 0usize;
    let mut at = 0usize;
    while records.len() - at >= 12 {
        let mut head = Reader::span(records, at, records.len());
        let base_offset = head.int64()?;
        let length = head.int32()?;
        if length <= 0 || at + 12 + length as usize > records.len() {
            break;
        }
        let end = at + 12 + length as usize;
        let mut r = Reader::span(records, at + 12, end);
        r.int32()?;
        let magic = r.int8()?;
        if magic != 2 {
            return Err(Failure::new(format!(
                "A batch in the old message format (magic {magic}) — written before Kafka 0.11 — isn't read here."
            )));
        }
        let crc = r.uint32()?;
        let checked = records.get(at + 21..end).ok_or_else(early)?;
        if crc32c(checked) != crc {
            return Err(Failure::new(format!(
                "A batch at offset {base_offset} fails its CRC: the bytes are damaged."
            )));
        }
        let attributes = r.int16()?;
        let last_offset_delta = r.int32()?;
        let batch_next = base_offset.wrapping_add(i64::from(last_offset_delta)).wrapping_add(1);
        let base_timestamp = r.int64()?;
        let max_timestamp = r.int64()?;
        r.int64()?;
        r.int16()?;
        r.int32()?;
        let count = r.int32()?;
        if count < 0 {
            return Err(Failure::new(format!(
                "A batch at offset {base_offset} says it holds {count} records."
            )));
        }
        let append_time = attributes & 0x08 != 0;
        at = end;
        if decoded >= DECODE_BUDGET || messages.len() >= wanted {
            break;
        }
        next = Some(batch_next);
        if attributes & 0x20 != 0 {
            continue;
        }
        let Some(codec) = Codec::from_raw(attributes & 0x07) else {
            return Err(Failure::new(format!(
                "A batch at offset {base_offset} is compressed in a way Kafka doesn't name ({}).",
                attributes & 0x07
            )));
        };
        let payload = &records[r.at..end];
        let plain = if codec == Codec::None { payload.to_vec() } else { inflate(codec, payload)? };
        decoded += plain.len();
        let mut m = Reader::new(&plain, false);
        for _ in 0..count {
            let size = m.varint()?;
            if size < 0 || size > m.remaining() as i64 {
                return Err(Failure::new(format!(
                    "A record at offset {base_offset} runs past its batch."
                )));
            }
            let start = m.at;
            m.take(size as usize)?;
            let mut one = Reader::span(&plain, start, start + size as usize);
            one.int8()?;
            let timestamp_delta = one.varint()?;
            let offset_delta = one.varint()?;
            let key = one.var_data()?;
            let value = one.var_data()?;
            let header_count = one.varint()?;
            if header_count < 0 || header_count > one.remaining() as i64 {
                return Err(Failure::new(format!(
                    "A record at offset {base_offset} has a broken header count."
                )));
            }
            let mut headers = Vec::new();
            for _ in 0..header_count {
                let name = one
                    .var_data()?
                    .map(|it| String::from_utf8_lossy(&it).into_owned())
                    .unwrap_or_default();
                headers.push(Header { key: name, value: one.var_data()? });
            }
            let offset = base_offset.wrapping_add(offset_delta);
            if offset < from {
                continue;
            }
            let value_size = value.as_ref().map_or(0, Vec::len);
            messages.push(Message {
                partition: 0,
                offset,
                timestamp: if append_time {
                    max_timestamp
                } else {
                    base_timestamp.wrapping_add(timestamp_delta)
                },
                key: key.map(|it| it[..it.len().min(KEPT)].to_vec()),
                value: value.map(|it| it[..it.len().min(KEPT)].to_vec()),
                headers,
                value_size,
            });
            if messages.len() >= wanted {
                next = Some(offset + 1);
                break;
            }
        }
    }
    Ok((messages, next))
}

/// One message as a batch of its own, uncompressed, for Produce.
pub fn batch(
    key: Option<&[u8]>,
    value: Option<&[u8]>,
    headers: &[Header],
    timestamp: i64,
) -> Vec<u8> {
    let mut record = Writer::new(false);
    record.int8(0);
    record.varint(0);
    record.varint(0);
    record.var_data(key);
    record.var_data(value);
    record.varint(headers.len() as i64);
    for header in headers {
        record.var_data(Some(header.key.as_bytes()));
        record.var_data(header.value.as_deref());
    }
    let mut records = Writer::new(false);
    records.varint(record.bytes.len() as i64);
    records.raw(&record.bytes);
    let mut checked = Writer::new(false);
    checked.int16(0);
    checked.int32(0);
    checked.int64(timestamp);
    checked.int64(timestamp);
    checked.int64(-1);
    checked.int16(-1);
    checked.int32(-1);
    checked.int32(1);
    checked.raw(&records.bytes);
    let mut batch = Writer::new(false);
    batch.int64(0);
    batch.int32((4 + 1 + 4 + checked.bytes.len()) as i32);
    batch.int32(-1);
    batch.int8(2);
    batch.uint32(crc32c(&checked.bytes));
    batch.raw(&checked.bytes);
    batch.bytes
}

// MARK: Produce

pub const LAST_PRODUCE_BY_NAME: i16 = 12;

pub fn produce_request(
    version: i16,
    topic: &str,
    topic_id: Option<&[u8]>,
    partition: i32,
    batch: &[u8],
) -> Vec<u8> {
    let mut w = Writer::new(Api::Produce.is_flexible(version));
    w.string(None);
    w.int16(-1);
    w.int32(15_000);
    w.array(Some(&[topic]), |w, topic| {
        if version >= 13 {
            w.uuid(topic_id);
        } else {
            w.string(Some(topic));
        }
        w.array(Some(&[partition]), |w, partition| {
            w.int32(*partition);
            w.data(Some(batch));
            w.tags();
        });
        w.tags();
    });
    w.tags();
    w.bytes
}

/// The offset the message was written at, or why it wasn't.
pub fn produce(body: &[u8], version: i16) -> Answer<i64> {
    let mut r = Reader::new(body, Api::Produce.is_flexible(version));
    let mut result: Answer<i64> = Err(Failure::new("The broker's answer named no partition."));
    r.array(|r| {
        if version >= 13 {
            r.uuid()?;
        } else {
            r.string()?;
        }
        r.array(|r| {
            r.int32()?;
            let code = r.int16()?;
            let offset = r.int64()?;
            r.int64()?;
            if version >= 5 {
                r.int64()?;
            }
            let mut said: Option<String> = None;
            if version >= 8 {
                r.array(|r| {
                    let one = (r.int32()?, r.string()?);
                    r.skip_tags()?;
                    Ok(one)
                })?;
                said = r.string()?;
            }
            r.skip_tags()?;
            result = if code == 0 {
                Ok(offset)
            } else {
                Err(Failure {
                    message: format!(
                        "The broker refused the message: {}{}.",
                        error(code),
                        said.map(|it| format!(" — {it}")).unwrap_or_default()
                    ),
                    code: Some(code),
                })
            };
            Ok(())
        })?;
        r.skip_tags()
    })?;
    result
}

// MARK: Groups

pub fn find_coordinator_request(version: i16, group: &str) -> Vec<u8> {
    let mut w = Writer::new(Api::FindCoordinator.is_flexible(version));
    if version >= 4 {
        w.int8(0);
        w.array(Some(&[group]), |w, key| w.string(Some(key)));
    } else {
        w.string(Some(group));
        if version >= 1 {
            w.int8(0);
        }
    }
    w.tags();
    w.bytes
}

fn refused_coordinator(code: i16, said: Option<String>) -> Failure {
    Failure::new(format!(
        "No coordinator for the group: {}{}.",
        error(code),
        said.map(|it| format!(" — {it}")).unwrap_or_default()
    ))
}

pub fn find_coordinator(body: &[u8], version: i16) -> Answer<Broker> {
    let mut r = Reader::new(body, Api::FindCoordinator.is_flexible(version));
    if version >= 1 {
        r.int32()?;
    }
    if version >= 4 {
        let found = r.array(|r| {
            r.string()?;
            let broker = Broker {
                id: r.int32()?,
                host: r.string()?.unwrap_or_default(),
                port: r.int32()?,
                rack: None,
            };
            let code = r.int16()?;
            let said = r.string()?;
            r.skip_tags()?;
            Ok((broker, code, said))
        })?;
        let Some((broker, code, said)) = found.into_iter().next() else {
            return Err(Failure::new("The broker named no coordinator for the group."));
        };
        if code != 0 {
            return Err(refused_coordinator(code, said));
        }
        return Ok(broker);
    }
    let code = r.int16()?;
    let said = if version >= 1 { r.string()? } else { None };
    let broker = Broker {
        id: r.int32()?,
        host: r.string()?.unwrap_or_default(),
        port: r.int32()?,
        rack: None,
    };
    if code != 0 {
        return Err(refused_coordinator(code, said));
    }
    Ok(broker)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupListing {
    pub id: String,
    pub protocol_type: String,
    pub state: Option<String>,
    pub kind: Option<String>,
}

pub fn list_groups_request(version: i16) -> Vec<u8> {
    let mut w = Writer::new(Api::ListGroups.is_flexible(version));
    if version >= 4 {
        w.array::<String>(Some(&[]), |_, _| {});
    }
    if version >= 5 {
        w.array::<String>(Some(&[]), |_, _| {});
    }
    w.tags();
    w.bytes
}

pub fn list_groups(body: &[u8], version: i16) -> Answer<Vec<GroupListing>> {
    let mut r = Reader::new(body, Api::ListGroups.is_flexible(version));
    if version >= 1 {
        r.int32()?;
    }
    let code = r.int16()?;
    if code != 0 {
        return Err(Failure::new(format!("ListGroups refused: {}.", error(code))));
    }
    let groups = r.array(|r| {
        let mut group = GroupListing {
            id: r.string()?.unwrap_or_default(),
            protocol_type: r.string()?.unwrap_or_default(),
            state: None,
            kind: None,
        };
        if version >= 4 {
            group.state = r.string()?;
        }
        if version >= 5 {
            group.kind = r.string()?;
        }
        r.skip_tags()?;
        Ok(group)
    })?;
    r.skip_tags()?;
    Ok(groups)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub client: String,
    pub host: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub error: i16,
    pub state: String,
    pub protocol_type: String,
    pub assignor: String,
    pub members: Vec<Member>,
}

pub fn describe_groups_request(version: i16, groups: &[String]) -> Vec<u8> {
    let mut w = Writer::new(Api::DescribeGroups.is_flexible(version));
    w.array(Some(groups), |w, group| w.string(Some(group)));
    if version >= 3 {
        w.bool(false);
    }
    w.tags();
    w.bytes
}

pub fn describe_groups(body: &[u8], version: i16) -> Answer<Vec<Group>> {
    let mut r = Reader::new(body, Api::DescribeGroups.is_flexible(version));
    if version >= 1 {
        r.int32()?;
    }
    let groups = r.array(|r| {
        let code = r.int16()?;
        if version >= 6 {
            r.string()?;
        }
        let id = r.string()?.unwrap_or_default();
        let state = r.string()?.unwrap_or_default();
        let protocol_type = r.string()?.unwrap_or_default();
        let assignor = r.string()?.unwrap_or_default();
        let members = r.array(|r| {
            let id = r.string()?.unwrap_or_default();
            if version >= 4 {
                r.string()?;
            }
            let client = r.string()?.unwrap_or_default();
            let host = r.string()?.unwrap_or_default();
            r.data()?;
            r.data()?;
            r.skip_tags()?;
            Ok(Member { id, client, host })
        })?;
        if version >= 3 {
            r.int32()?;
        }
        r.skip_tags()?;
        Ok(Group { id, error: code, state, protocol_type, assignor, members })
    })?;
    r.skip_tags()?;
    Ok(groups)
}

pub fn offset_fetch_request(version: i16, group: &str) -> Vec<u8> {
    let mut w = Writer::new(Api::OffsetFetch.is_flexible(version));
    if version >= 8 {
        w.array(Some(&[group]), |w, group| {
            w.string(Some(group));
            if version >= 9 {
                w.string(None);
                w.int32(-1);
            }
            w.array::<String>(None, |_, _| {});
            w.tags();
        });
    } else {
        w.string(Some(group));
        w.array::<String>(None, |_, _| {});
    }
    if version >= 7 {
        w.bool(false);
    }
    w.tags();
    w.bytes
}

/// A group's committed offsets, by topic and partition.
pub fn offset_fetch(body: &[u8], version: i16) -> Answer<BTreeMap<String, BTreeMap<i32, i64>>> {
    let mut r = Reader::new(body, Api::OffsetFetch.is_flexible(version));
    if version >= 3 {
        r.int32()?;
    }
    let mut out: BTreeMap<String, BTreeMap<i32, i64>> = BTreeMap::new();
    let topics = |r: &mut Reader, out: &mut BTreeMap<String, BTreeMap<i32, i64>>| -> Answer<()> {
        let read = r.array(|r| {
            let name = r.string()?.unwrap_or_default();
            let partitions = r.array(|r| {
                let index = r.int32()?;
                let offset = r.int64()?;
                if version >= 5 {
                    r.int32()?;
                }
                r.string()?;
                r.int16()?;
                r.skip_tags()?;
                Ok((index, offset))
            })?;
            r.skip_tags()?;
            Ok((name, partitions))
        })?;
        for (topic, partitions) in read {
            for (index, offset) in partitions {
                if offset >= 0 {
                    out.entry(topic.clone()).or_default().insert(index, offset);
                }
            }
        }
        Ok(())
    };
    if version >= 8 {
        let mut refused: i16 = 0;
        r.array(|r| {
            r.string()?;
            topics(r, &mut out)?;
            let code = r.int16()?;
            if code != 0 {
                refused = code;
            }
            r.skip_tags()
        })?;
        if refused != 0 {
            return Err(Failure::new(format!("OffsetFetch refused: {}.", error(refused))));
        }
    } else {
        topics(&mut r, &mut out)?;
        if version >= 2 {
            let code = r.int16()?;
            if code != 0 {
                return Err(Failure::new(format!("OffsetFetch refused: {}.", error(code))));
            }
        }
    }
    r.skip_tags()?;
    Ok(out)
}

// MARK: Topics' admin (Swift's KafkaAdmin)

/// What a topic's create, delete or config change answered: `None` when it
/// was done, else the broker's reason in words.
pub fn refusal(code: i16, said: Option<&str>) -> Option<String> {
    if code == 0 {
        return None;
    }
    let words = error(code);
    match said {
        Some(said) if !said.is_empty() && said != words => Some(format!("{words} — {said}")),
        _ => Some(words),
    }
}

/// One change of a topic's config: set to a value, or reset to what it inherits.
pub use crate::console::kafka::ConfigChange;
/// The topic CreateTopics makes, as CREATE TOPIC says it: -1, the broker's
/// `num.partitions` and `default.replication.factor` (CreateTopics 4+).
pub use crate::console::kafka::NewTopic;

pub fn create_topics_request(version: i16, topic: &NewTopic, validate_only: bool) -> Vec<u8> {
    let mut w = Writer::new(Api::CreateTopics.is_flexible(version));
    w.array(Some(std::slice::from_ref(topic)), |w, topic| {
        w.string(Some(&topic.name));
        // Before 4 the broker's defaults can't be asked for by -1: 1 and 1 then.
        w.int32(if version < 4 && topic.partitions < 0 { 1 } else { topic.partitions });
        w.int16(if version < 4 && topic.replication < 0 { 1 } else { topic.replication });
        // No assignment of our own: the broker places the replicas.
        w.array::<i32>(Some(&[]), |_, _| {});
        w.array(Some(&topic.configs), |w, (name, value)| {
            w.string(Some(name));
            w.string(Some(value));
            w.tags();
        });
        w.tags();
    });
    w.int32(30_000);
    w.bool(validate_only);
    w.tags();
    w.bytes
}

/// The topic made — its partitions and replication as the broker set them,
/// when it says (5+) — or why not.
pub fn create_topics(body: &[u8], version: i16) -> Answer<(Option<i32>, Option<i16>)> {
    let mut r = Reader::new(body, Api::CreateTopics.is_flexible(version));
    r.int32()?;
    let results = r.array(|r| {
        r.string()?;
        if version >= 7 {
            r.uuid()?;
        }
        let code = r.int16()?;
        let said = r.string()?;
        let (mut partitions, mut replication) = (None, None);
        if version >= 5 {
            partitions = Some(r.int32()?);
            replication = Some(r.int16()?);
            r.array(|r| {
                r.string()?;
                r.string()?;
                r.bool()?;
                r.int8()?;
                r.bool()?;
                r.skip_tags()
            })?;
        }
        r.skip_tags()?;
        Ok((code, said, partitions, replication))
    })?;
    r.skip_tags()?;
    let Some((code, said, partitions, replication)) = results.into_iter().next() else {
        return Err(Failure::new("The broker's answer named no topic."));
    };
    if let Some(why) = refusal(code, said.as_deref()) {
        return Err(Failure::new(format!("The topic wasn't created: {why}.")));
    }
    Ok((partitions.filter(|it| *it >= 0), replication.filter(|it| *it >= 0)))
}

pub fn delete_topics_request(version: i16, name: &str) -> Vec<u8> {
    let mut w = Writer::new(Api::DeleteTopics.is_flexible(version));
    if version >= 6 {
        w.array(Some(&[name]), |w, name| {
            w.string(Some(name));
            w.uuid(None); // by name
            w.tags();
        });
    } else {
        w.array(Some(&[name]), |w, name| w.string(Some(name)));
    }
    w.int32(30_000);
    w.tags();
    w.bytes
}

pub fn delete_topics(body: &[u8], version: i16) -> Answer<()> {
    let mut r = Reader::new(body, Api::DeleteTopics.is_flexible(version));
    r.int32()?;
    let results = r.array(|r| {
        r.string()?;
        if version >= 6 {
            r.uuid()?;
        }
        let code = r.int16()?;
        let said = if version >= 5 { r.string()? } else { None };
        r.skip_tags()?;
        Ok((code, said))
    })?;
    r.skip_tags()?;
    let Some((code, said)) = results.into_iter().next() else {
        return Err(Failure::new("The broker's answer named no topic."));
    };
    if let Some(why) = refusal(code, said.as_deref()) {
        return Err(Failure::new(format!("The topic wasn't deleted: {why}.")));
    }
    Ok(())
}

/// A config's resource type: a topic's.
pub const TOPIC_RESOURCE: i8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub name: String,
    /// `None`: none set, or sensitive (never sent on).
    pub value: Option<String>,
    pub read_only: bool,
    pub sensitive: bool,
    /// Where its value comes from (DescribeConfigs' ConfigSource).
    pub source: i8,
}

impl Config {
    /// The source in words.
    pub fn origin(&self) -> &'static str {
        match self.source {
            1 => "set on the topic",
            2 => "the broker's (dynamic)",
            3 => "the cluster's default (dynamic)",
            4 => "the broker's file",
            5 => "Kafka's default",
            6 => "the broker's logger",
            7 => "the client metrics'",
            8 => "the group's",
            _ => "unknown",
        }
    }

    /// Set on the topic itself, not inherited.
    pub fn is_own(&self) -> bool {
        self.source == 1
    }
}

pub fn describe_configs_request(version: i16, topic: &str) -> Vec<u8> {
    let mut w = Writer::new(Api::DescribeConfigs.is_flexible(version));
    w.array(Some(&[topic]), |w, topic| {
        w.int8(TOPIC_RESOURCE);
        w.string(Some(topic));
        w.array::<String>(None, |_, _| {}); // every key
        w.tags();
    });
    w.bool(false); // no synonyms
    if version >= 3 {
        w.bool(false); // nor documentation
    }
    w.tags();
    w.bytes
}

/// A topic's configs by name; a sensitive one's value never kept.
pub fn describe_configs(body: &[u8], version: i16) -> Answer<Vec<Config>> {
    let mut r = Reader::new(body, Api::DescribeConfigs.is_flexible(version));
    r.int32()?;
    let results = r.array(|r| {
        let code = r.int16()?;
        let said = r.string()?;
        r.int8()?;
        r.string()?;
        let configs = r.array(|r| {
            let name = r.string()?.unwrap_or_default();
            let value = r.string()?;
            let read_only = r.bool()?;
            let source = if version >= 1 { r.int8()? } else { -1 };
            let sensitive = r.bool()?;
            if version >= 1 {
                r.array(|r| {
                    r.string()?;
                    r.string()?;
                    r.int8()?;
                    r.skip_tags()
                })?;
            }
            if version >= 3 {
                r.int8()?;
                r.string()?;
            }
            r.skip_tags()?;
            Ok(Config {
                name,
                value: if sensitive { None } else { value },
                read_only,
                sensitive,
                source,
            })
        })?;
        r.skip_tags()?;
        Ok((code, said, configs))
    })?;
    r.skip_tags()?;
    let Some((code, said, mut configs)) = results.into_iter().next() else {
        return Err(Failure::new("The broker's answer named no topic."));
    };
    if let Some(why) = refusal(code, said.as_deref()) {
        return Err(Failure::new(format!("The topic's configs couldn't be read: {why}.")));
    }
    configs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(configs)
}

pub fn incremental_alter_configs_request(
    version: i16,
    topic: &str,
    changes: &[ConfigChange],
    validate_only: bool,
) -> Vec<u8> {
    let mut w = Writer::new(Api::IncrementalAlterConfigs.is_flexible(version));
    w.array(Some(&[topic]), |w, topic| {
        w.int8(TOPIC_RESOURCE);
        w.string(Some(topic));
        w.array(Some(changes), |w, change| {
            match change {
                ConfigChange::Set(name, value) => {
                    w.string(Some(name));
                    w.int8(0); // SET
                    w.string(Some(value));
                }
                ConfigChange::Reset(name) => {
                    w.string(Some(name));
                    w.int8(1); // DELETE: back to what it inherits
                    w.string(None);
                }
            }
            w.tags();
        });
        w.tags();
    });
    w.bool(validate_only);
    w.tags();
    w.bytes
}

pub fn incremental_alter_configs(body: &[u8], version: i16) -> Answer<()> {
    let mut r = Reader::new(body, Api::IncrementalAlterConfigs.is_flexible(version));
    r.int32()?;
    let results = r.array(|r| {
        let code = r.int16()?;
        let said = r.string()?;
        r.int8()?;
        r.string()?;
        r.skip_tags()?;
        Ok((code, said))
    })?;
    r.skip_tags()?;
    let Some((code, said)) = results.into_iter().next() else {
        return Err(Failure::new("The broker's answer named no topic."));
    };
    if let Some(why) = refusal(code, said.as_deref()) {
        return Err(Failure::new(format!("The topic's configs weren't changed: {why}.")));
    }
    Ok(())
}

// MARK: A group's offsets moved (Swift's KafkaOffsets)

/// OffsetCommit as an admin's — no member, generation -1 — which a
/// coordinator takes only while the group is empty.
pub fn offset_commit_request(
    version: i16,
    group: &str,
    offsets: &BTreeMap<String, BTreeMap<i32, i64>>,
) -> Vec<u8> {
    let mut w = Writer::new(Api::OffsetCommit.is_flexible(version));
    w.string(Some(group));
    w.int32(-1); // no generation: an admin's commit, which only an empty group takes
    w.string(Some(""));
    if version >= 7 {
        w.string(None);
    }
    if version <= 4 {
        w.int64(-1); // the broker's retention
    }
    let topics: Vec<(&String, &BTreeMap<i32, i64>)> = offsets.iter().collect();
    w.array(Some(&topics), |w, (topic, partitions)| {
        w.string(Some(topic));
        let entries: Vec<(&i32, &i64)> = partitions.iter().collect();
        w.array(Some(&entries), |w, (index, offset)| {
            w.int32(**index);
            w.int64(**offset);
            if version >= 6 {
                w.int32(-1);
            }
            w.string(Some(""));
            w.tags();
        });
        w.tags();
    });
    w.tags();
    w.bytes
}

/// Each partition that wasn't committed — topic, partition, error —; empty
/// when all were.
pub fn offset_commit(body: &[u8], version: i16) -> Answer<Vec<(String, i32, i16)>> {
    let mut r = Reader::new(body, Api::OffsetCommit.is_flexible(version));
    if version >= 3 {
        r.int32()?;
    }
    let mut refused = Vec::new();
    r.array(|r| {
        let topic = r.string()?.unwrap_or_default();
        r.array(|r| {
            let index = r.int32()?;
            let code = r.int16()?;
            r.skip_tags()?;
            if code != 0 {
                refused.push((topic.clone(), index, code));
            }
            Ok(())
        })?;
        r.skip_tags()
    })?;
    r.skip_tags()?;
    Ok(refused)
}

/// Where a reset moves a group's offsets to.
pub use crate::console::kafka::ResetTarget;

/// One partition's move: where the group is (`None`, never committed) and
/// where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffsetMove {
    pub topic: String,
    pub partition: i32,
    pub current: Option<i64>,
    pub new: i64,
}

type ByPartition = BTreeMap<String, BTreeMap<i32, i64>>;

/// Each partition's new offset, worked out before anything is sent.
/// `partitions`, the ones moved; `earliest` and `latest`, what each holds;
/// `found`, a timestamp's answers (-1: nothing at or after it — the end). A
/// partition whose bounds weren't read is left out, never guessed.
pub fn reset_plan(
    partitions: &BTreeMap<String, Vec<i32>>,
    current: &ByPartition,
    earliest: &ByPartition,
    latest: &ByPartition,
    found: &ByPartition,
    to: &ResetTarget,
) -> Vec<OffsetMove> {
    let at = |map: &ByPartition, topic: &str, partition: i32| {
        map.get(topic).and_then(|it| it.get(&partition)).copied()
    };
    let mut moves = Vec::new();
    for (topic, list) in partitions {
        let mut list = list.clone();
        list.sort_unstable();
        for partition in list {
            let (Some(first), Some(end)) =
                (at(earliest, topic, partition), at(latest, topic, partition))
            else {
                continue;
            };
            let new = match to {
                ResetTarget::Earliest => first,
                ResetTarget::Latest => end,
                ResetTarget::Timestamp(_) => match at(found, topic, partition) {
                    None => continue,
                    Some(found) if found < 0 => end,
                    Some(found) => found.max(first).min(end),
                },
                ResetTarget::Offset(offset) => (*offset).max(first).min(end),
            };
            moves.push(OffsetMove {
                topic: topic.clone(),
                partition,
                current: at(current, topic, partition),
                new,
            });
        }
    }
    moves
}

/// Why a group's offsets can't be moved now; `None` when it is empty. The
/// coordinator refuses an admin's commit to a group with members too — this
/// says so in words before anything is sent.
pub fn reset_refusal(group: &str, state: Option<&str>, members: usize) -> Option<String> {
    let Some(state) = state.filter(|it| !it.is_empty()) else {
        return Some(format!(
            "“{group}”'s state can't be read here, so its offsets aren't reset — they are only while it is empty."
        ));
    };
    if state.eq_ignore_ascii_case("Empty") && members == 0 {
        return None;
    }
    let who = match members {
        0 => String::new(),
        1 => ", 1 member".into(),
        n => format!(", {n} members"),
    };
    Some(format!(
        "“{group}” is {state}{who} — its offsets are reset only while it is empty. Stop its consumers, then reset."
    ))
}

// MARK: SASL

pub fn sasl_handshake_request(mechanism: &str) -> Vec<u8> {
    let mut w = Writer::new(false);
    w.string(Some(mechanism));
    w.bytes
}

pub fn sasl_handshake(body: &[u8]) -> Answer<(i16, Vec<String>)> {
    let mut r = Reader::new(body, false);
    let code = r.int16()?;
    Ok((code, r.array(|r| Ok(r.string()?.unwrap_or_default()))?))
}

pub fn sasl_authenticate_request(token: &[u8], version: i16) -> Vec<u8> {
    let mut w = Writer::new(Api::SaslAuthenticate.is_flexible(version));
    w.data(Some(token));
    w.tags();
    w.bytes
}

pub fn sasl_authenticate(body: &[u8], version: i16) -> Answer<Vec<u8>> {
    Ok(sasl_session(body, version)?.0)
}

/// SaslAuthenticate's answer with, from v1, how long its session lasts.
pub fn sasl_session(body: &[u8], version: i16) -> Answer<(Vec<u8>, i64)> {
    let mut r = Reader::new(body, Api::SaslAuthenticate.is_flexible(version));
    let code = r.int16()?;
    let said = r.string()?;
    let token = r.data()?.unwrap_or_default();
    if code != 0 {
        return Err(Failure::new(match said {
            Some(said) if !said.is_empty() => said,
            _ => error(code),
        }));
    }
    Ok((token, if version >= 1 { r.int64()? } else { 0 }))
}

// MARK: Checksums and partitions

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// CRC-32C (Castagnoli), as record batches carry it.
pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for byte in bytes {
        c = CRC_TABLE[((c ^ u32::from(*byte)) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// The Java client's murmur2.
pub fn murmur2(data: &[u8]) -> i32 {
    let m: u32 = 0x5BD1_E995;
    let mut h: u32 = 0x9747_B28C ^ data.len() as u32;
    let mut i = 0;
    while i + 4 <= data.len() {
        let mut k = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        k = k.wrapping_mul(m);
        k ^= k >> 24;
        k = k.wrapping_mul(m);
        h = h.wrapping_mul(m);
        h ^= k;
        i += 4;
    }
    let rest = data.len() - i;
    if rest >= 3 {
        h ^= u32::from(data[i + 2]) << 16;
    }
    if rest >= 2 {
        h ^= u32::from(data[i + 1]) << 8;
    }
    if rest >= 1 {
        h ^= u32::from(data[i]);
        h = h.wrapping_mul(m);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(m);
    h ^= h >> 15;
    h as i32
}

/// The partition the default partitioner gives a key.
pub fn partition(key: &[u8], count: usize) -> i32 {
    ((i64::from(murmur2(key)) & 0x7FFF_FFFF) % count.max(1) as i64) as i32
}
