//! This user's established connections: both ends of one where both are
//! here, or a program and what it reaches.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use crate::ports::reach::{Bound, Reach, written};
use crate::ports::{PortKind, PortRow, place_of};
use crate::process::Id;
use crate::row::{Row, is_connection};
use crate::sockets::{Families, Protocol, Socket};
use crate::text::file_name;

/// What makes a port of this computer reachable from outside, by the name of
/// the file.
const TUNNELS: [&str; 8] =
    ["ngrok", "cloudflared", "tailscale", "tailscaled", "bore", "frpc", "localtunnel", "lt"];

#[derive(Default)]
pub(super) struct Connections {
    pub rows: Vec<PortRow>,
    /// Lines that were too many.
    pub dropped: usize,
    /// How many there are to a holder's port.
    pub clients: HashMap<(Id, u16), usize>,
    /// The tunnel that is connected to it.
    pub tunnels: HashMap<(Id, u16), String>,
}

#[derive(Clone, Copy)]
struct End<'a> {
    row: &'a Row,
    socket: &'a Socket,
}

type Address = (Option<IpAddr>, u16);

/// One line of the list, by what it is about.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Line {
    /// A client, and the server's port.
    Pair(Id, Id, u16),
    /// A program, and what it reaches elsewhere.
    Reaches(Id, Option<IpAddr>, u16),
}

/// Those that are listed at most.
pub(super) const MOST: usize = 500;

/// `own`: the oldest first, so that a socket two processes have is the
/// older's.
pub(super) fn of(own: &[&Row], with_rows: bool) -> Connections {
    let mut found = Connections::default();
    let mut listening: HashSet<(Id, u16)> = HashSet::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut ends: Vec<End> = Vec::new();
    for &row in own {
        for socket in row.sockets() {
            if socket.is_listening() {
                listening.insert((row.id(), socket.local_port));
            }
            if is_connection(socket) && (socket.handle == 0 || seen.insert(socket.handle)) {
                ends.push(End { row, socket });
            }
        }
    }
    let here = |socket: &Socket| -> Address { (socket.local, socket.local_port) };
    let there = |socket: &Socket| -> Address { (socket.remote, socket.remote_port) };
    let by_ends: HashMap<(Address, Address), usize> = ends
        .iter()
        .enumerate()
        .map(|(at, end)| ((here(end.socket), there(end.socket)), at))
        .collect();
    let mut lines: HashMap<Line, usize> = HashMap::new();
    let mut dropped: HashSet<Line> = HashSet::new();
    let mut add = |rows: &mut Vec<PortRow>, line: Line, make: &dyn Fn(usize) -> PortRow| {
        if let Some(at) = lines.get(&line) {
            rows[*at].count += 1;
        } else if rows.len() < MOST {
            lines.insert(line, rows.len());
            rows.push(make(rows.len()));
        } else {
            dropped.insert(line);
        }
    };
    let mut used = vec![false; ends.len()];
    for (at, end) in ends.iter().enumerate() {
        if used[at] {
            continue;
        }
        let other = by_ends.get(&(there(end.socket), here(end.socket))).copied();
        if let Some(other) = other.filter(|other| *other != at && !used[*other]) {
            used[at] = true;
            used[other] = true;
            let other = ends[other];
            let serves = |end: &End| listening.contains(&(end.row.id(), end.socket.local_port));
            let (client, server) =
                if serves(end) && !serves(&other) { (other, *end) } else { (*end, other) };
            let port = server.socket.local_port;
            let served = (server.row.id(), port);
            *found.clients.entry(served).or_default() += 1;
            if let Some(tunnel) = tunnel(client.row, port) {
                found.tunnels.insert(served, tunnel);
            }
            if with_rows {
                let line = Line::Pair(client.row.id(), server.row.id(), port);
                add(&mut found.rows, line, &|_| pair(client, server));
            }
        } else if with_rows {
            let line = Line::Reaches(end.row.id(), end.socket.remote, end.socket.remote_port);
            add(&mut found.rows, line, &|number| reaches(*end, number));
        }
    }
    found.dropped = dropped.len();
    for row in found.rows.iter_mut().filter(|row| row.count > 1) {
        row.process += &format!(" ×{}", row.count);
    }
    found
}

fn row_of(id: String, holder: &Row, port: u16, families: Families) -> PortRow {
    PortRow {
        holder: Some(holder.id()),
        protocol: Some(Protocol::Tcp),
        port,
        families,
        ..PortRow::new(PortKind::Connection, id)
    }
}

fn pair(client: End, server: End) -> PortRow {
    let port = server.socket.local_port;
    let name = server.row.name();
    let id = format!("connection:{}>{}:{port}", client.row.id(), server.row.id());
    let from = if client.row.tab.is_some() { client.row } else { server.row };
    PortRow {
        address: Bound::of_sockets([server.socket]).address,
        reach: Reach::ThisComputer,
        process: format!("{} → {name} :{port}", client.row.name()),
        tab: from.tab,
        title: from.title.clone(),
        place: place_of(server.row),
        owner_text: match &server.row.title {
            Some(title) => format!("{name} in {}", title.quoted()),
            None => name.to_owned(),
        },
        ..row_of(id, client.row, port, server.socket.families)
    }
}

/// Its id is its number: where a program connects to is no part of a name
/// that may be written down.
fn reaches(end: End, number: usize) -> PortRow {
    let (row, socket) = (end.row, end.socket);
    let port = socket.remote_port;
    let is_here = socket.remote.is_some_and(|address| address.is_loopback());
    let address = socket.remote.map_or_else(|| "?".to_owned(), written);
    let id = format!("connection:{}>{number}", row.id());
    PortRow {
        reach: if is_here { Reach::ThisComputer } else { Reach::Address },
        process: format!("{} → {address}:{port}", row.name()),
        address,
        tab: row.tab,
        title: row.title.clone(),
        place: place_of(row),
        owner_text: if is_here { "on this computer" } else { "a remote end" }.to_owned(),
        ..row_of(id, row, port, socket.families)
    }
}

/// `cloudflared (pid 4242)`, where the client of `port` publishes it.
fn tunnel(client: &Row, port: u16) -> Option<String> {
    let file = client.path().map_or(client.name(), file_name);
    let file = file.strip_suffix(".exe").unwrap_or(file);
    let name = if file == "ssh" {
        client.facts.as_ref()?.command()?.published(port)?
    } else {
        TUNNELS.contains(&file).then_some(file)?
    };
    Some(format!("{name} (pid {})", client.id().pid))
}
