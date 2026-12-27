//! A port that two programs have in a way that surprises: which one answers
//! depends on how it is asked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;

use crate::ports::{PortKind, PortOwner, PortRow};
use crate::sockets::{Families, Protocol};

/// The worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Collision {
    /// One address, two sockets: either may answer.
    SharedPort,
    /// One has it on IPv4 and one on IPv6: `localhost` may be either.
    Split,
    /// One has an address of its own beside another's every address.
    WildcardBesideSpecific,
    /// AirPlay Receiver has it too.
    KnownHolder,
}

/// Each row's collisions with what is said of them there, by the row's id.
pub(crate) fn find(rows: &[PortRow]) -> HashMap<String, Vec<(Collision, String)>> {
    let mut ports: BTreeMap<(Protocol, u16), Vec<&PortRow>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row.kind == PortKind::Listener) {
        if let Some(protocol) = row.protocol {
            ports.entry((protocol, row.port)).or_default().push(row);
        }
    }
    let mut found: HashMap<String, Vec<(Collision, String)>> = HashMap::new();
    for rows in ports.values() {
        for (at, one) in rows.iter().enumerate() {
            for two in rows[at + 1..].iter().filter(|two| differ(one, two)) {
                for (kind, of_one, of_two) in between(one, two) {
                    found.entry(one.id.clone()).or_default().push((kind, of_one));
                    found.entry(two.id.clone()).or_default().push((kind, of_two));
                }
            }
        }
    }
    for said in found.values_mut() {
        said.sort_by_key(|(kind, _)| *kind);
        // Of two alike there may be another between them.
        let mut seen = HashSet::new();
        said.retain(|one| seen.insert(one.clone()));
    }
    found
}

/// Two holders, and not one socket that both have.
fn differ(one: &PortRow, two: &PortRow) -> bool {
    let is_one_holder = one.holder.is_some() && one.holder == two.holder;
    !is_one_holder && !one.handles.iter().any(|handle| two.handles.contains(handle))
}

fn between(one: &PortRow, two: &PortRow) -> Vec<(Collision, String, String)> {
    let mut said = Vec::new();
    let port = one.port;
    // What the first and the second row say, whichever of them it is about.
    let turned = |is_turned: bool, kind: Collision, of_one: String, of_two: String| {
        if is_turned { (kind, of_two, of_one) } else { (kind, of_one, of_two) }
    };
    for (is_turned, air_play, other) in [(false, one, two), (true, two, one)] {
        if is_air_play(air_play) && !is_air_play(other) {
            said.push(turned(
                is_turned,
                Collision::KnownHolder,
                format!("{} holds :{port} too", who(other)),
                format!(
                    "AirPlay Receiver holds :{port} too — turned off in System Settings ▸ \
                     General ▸ AirDrop & Handoff"
                ),
            ));
        }
    }
    let same =
        |one: &PortRow, two: &PortRow| one.bound.iter().all(|address| two.bound.contains(address));
    if one.protocol == Some(Protocol::Tcp)
        && !one.bound.is_empty()
        && same(one, two)
        && same(two, one)
    {
        let sentence = format!(
            "two servers share :{port} — connections go to either: {} and {}",
            who(one),
            who(two)
        );
        said.push((Collision::SharedPort, sentence.clone(), sentence));
        return said;
    }
    let split = [(one, two), (two, one)]
        .into_iter()
        .find(|(v4, v6)| has_only(v4, Families::V4) && has_only(v6, Families::V6));
    if let Some((v4, v6)) = split {
        let sentence =
            format!("localhost may reach either: {} on IPv4, {} on IPv6", who(v4), who(v6));
        said.push((Collision::Split, sentence.clone(), sentence));
        return said;
    }
    for (is_turned, wild, specific) in [(false, one, two), (true, two, one)] {
        let Some(address) = specific_beside(wild, specific) else { continue };
        let (of_wild, of_specific) = if address.is_loopback() {
            (
                format!("local clients reach {}; the LAN reaches this one", who(specific)),
                format!("local clients reach this one; the LAN reaches {}", who(wild)),
            )
        } else {
            (
                format!("{address} reaches {}; other addresses this one", who(specific)),
                format!("{address} reaches this one; other addresses reach {}", who(wild)),
            )
        };
        said.push(turned(is_turned, Collision::WildcardBesideSpecific, of_wild, of_specific));
        break;
    }
    said
}

/// It serves this family alone, on loopback or on every address.
fn has_only(row: &PortRow, families: Families) -> bool {
    row.families == families
        && !row.bound.is_empty()
        && row.bound.iter().all(|address| {
            address.is_some_and(|address| {
                address.is_ipv4() == families.v4
                    && (address.is_loopback() || address.is_unspecified())
            })
        })
}

/// The address of `specific` where `wild` has every address of its family.
fn specific_beside(wild: &PortRow, specific: &PortRow) -> Option<IpAddr> {
    let is_wild =
        |row: &PortRow| row.bound.iter().flatten().any(|address| address.is_unspecified());
    if !is_wild(wild) || is_wild(specific) {
        return None;
    }
    let address = specific.bound.iter().flatten().next()?;
    let is_met = if address.is_ipv4() { wild.families.v4 } else { wild.families.v6 };
    is_met.then_some(*address)
}

fn is_air_play(row: &PortRow) -> bool {
    matches!(&row.owner, PortOwner::Known(holder) if holder.is_air_play())
}

/// `vite (feature-x)`: with its checkout, or else its tab.
pub(crate) fn who(row: &PortRow) -> String {
    match &row.owner {
        PortOwner::Known(holder) if holder.is_air_play() => holder.name.clone(),
        PortOwner::Container { name, .. } => format!("container {name}"),
        _ => {
            let name = row.said_name();
            match (&row.checkout, &row.title) {
                (Some(checkout), _) => format!("{name} ({checkout})"),
                (None, Some(title)) => format!("{name} ({})", title.quoted()),
                (None, None) => name.to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::known::known;
    use crate::process::{Id, Os};

    const V4: Families = Families::V4;
    const V6: Families = Families::V6;

    fn row(
        pid: u32,
        name: &str,
        port: u16,
        bound: &str,
        families: Families,
        handle: u64,
        checkout: Option<&str>,
    ) -> PortRow {
        PortRow {
            process: name.to_owned(),
            holder: Some(Id { start: u64::from(pid) * 1_000, pid }),
            protocol: Some(Protocol::Tcp),
            port,
            families,
            bound: vec![Some(bound.parse().unwrap())],
            handles: vec![handle],
            checkout: checkout.map(Into::into),
            ..PortRow::new(PortKind::Listener, format!("{pid}:{port}"))
        }
    }

    fn said(rows: &[&PortRow]) -> Vec<Vec<(Collision, String)>> {
        let rows: Vec<PortRow> = rows.iter().map(|row| (*row).clone()).collect();
        let mut found = find(&rows);
        rows.iter().map(|row| found.remove(&row.id).unwrap_or_default()).collect()
    }

    #[test]
    fn a_port_may_be_split_between_the_families() {
        let v4 = row(10, "vite", 3000, "127.0.0.1", V4, 1, Some("feature-x"));
        let v6 = row(11, "vite", 3000, "::1", V6, 2, Some("main"));
        let sentence =
            "localhost may reach either: vite (feature-x) on IPv4, vite (main) on IPv6".to_owned();
        let one = vec![(Collision::Split, sentence)];
        assert_eq!(said(&[&v4, &v6]), [one.clone(), one]);
    }

    #[test]
    fn an_address_of_its_own_is_beside_every_address() {
        let wild = row(20, "acme-lan", 3000, "0.0.0.0", V4, 3, Some("main"));
        let local = row(21, "acme-dev", 3000, "127.0.0.1", V4, 4, Some("feature-x"));
        let found = said(&[&wild, &local]);
        assert_eq!(
            found[1],
            [(
                Collision::WildcardBesideSpecific,
                "local clients reach this one; the LAN reaches acme-lan (main)".to_owned()
            )]
        );
        assert_eq!(
            found[0][0].1,
            "local clients reach acme-dev (feature-x); the LAN reaches this one"
        );
        // `::` for both families is every address of IPv4 too.
        let dual = row(22, "acme-dual", 3000, "::", Families::BOTH, 5, None);
        assert_eq!(said(&[&dual, &local])[1][0].0, Collision::WildcardBesideSpecific);
        let v6 = row(23, "acme-v6", 3000, "::", V6, 6, None);
        let lan = row(24, "acme-lan2", 3000, "192.0.2.4", V4, 7, None);
        assert_eq!(said(&[&v6, &lan]), [vec![], vec![]]);
    }

    #[test]
    fn two_sockets_may_share_an_address() {
        let one = row(30, "acme-api", 3000, "127.0.0.1", V4, 8, Some("feature-x"));
        let two = row(31, "acme-api", 3000, "127.0.0.1", V4, 9, Some("main"));
        let sentence = "two servers share :3000 — connections go to either: acme-api (feature-x) \
                        and acme-api (main)";
        let expected = vec![(Collision::SharedPort, sentence.to_owned())];
        assert_eq!(said(&[&one, &two]), [expected.clone(), expected]);
    }

    #[test]
    fn a_sentence_is_said_once_whatever_is_between() {
        let wild = row(32, "acme-lan", 3000, "0.0.0.0", V4, 20, None);
        let one = row(33, "acme-api", 3000, "127.0.0.1", V4, 21, None);
        let between = row(34, "acme-web", 3000, "127.0.0.2", V4, 22, None);
        let alike = row(35, "acme-api", 3000, "127.0.0.3", V4, 23, None);
        let found = said(&[&wild, &one, &between, &alike]);
        let said: Vec<&str> = found[0].iter().map(|it| it.1.as_str()).collect();
        assert_eq!(
            said,
            [
                "local clients reach acme-api; the LAN reaches this one",
                "local clients reach acme-web; the LAN reaches this one",
            ]
        );
    }

    #[test]
    fn airplay_beside_a_server_says_where_it_is_turned_off() {
        let mut air_play = row(40, "ControlCenter", 5000, "0.0.0.0", V4, 10, None);
        air_play.owner = PortOwner::Known(known("ControlCenter", 5000, Os::Mac).unwrap());
        let server = row(41, "acme-flask", 5000, "127.0.0.1", V4, 11, Some("feature-x"));
        let found = said(&[&air_play, &server]);
        let [beside, known] = &found[1][..] else { panic!("{found:?}") };
        assert_eq!(beside.1, "local clients reach this one; the LAN reaches AirPlay Receiver");
        assert_eq!(known.0, Collision::KnownHolder);
        assert!(known.1.contains("AirDrop & Handoff"));
        assert_eq!(found[0][1].1, "acme-flask (feature-x) holds :5000 too");
    }

    #[test]
    fn one_holder_or_one_socket_is_no_collision() {
        let parent = row(50, "acme-master", 3000, "0.0.0.0", V4, 12, None);
        let worker = row(51, "acme-worker", 3000, "0.0.0.0", V4, 12, None);
        let own = PortRow { id: "other".into(), handles: vec![13], ..parent.clone() };
        let datagram = PortRow { protocol: Some(Protocol::Udp), ..worker.clone() };
        let elsewhere = row(52, "acme-other", 3001, "0.0.0.0", V4, 14, None);
        let mut connection = row(53, "acme-client", 3000, "127.0.0.1", V4, 15, None);
        connection.kind = PortKind::Connection;
        for other in [worker, own, datagram, elsewhere, connection] {
            assert_eq!(said(&[&parent, &other]), [vec![], vec![]], "{other:?}");
        }
    }
}
