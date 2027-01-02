//! What stands between a container and the network where that isn't open: a second
//! container, from the same image, on both the agent's network — which has no way out —
//! and Docker's own. It looks each name up itself and goes only to public addresses, so
//! that a name which leads to this computer leads nowhere (`egress.py`). It hands on to
//! Overterm's server for agents, and has the task's ports, since a container without a
//! way out can publish none.

use std::collections::BTreeMap;
use std::path::Path;

use overterm_platform::kept;
use serde_json::{Value, json};

use crate::network::{BRIDGE_PORT, EGRESS, HOST, Network, PROXY_PORT, hosts};
use crate::spec::{OWNER, Spec, USER, is_name, is_plain, network_of, published};
use crate::{Error, NAME};

/// On it: the name of the agent's container that it is for.
pub const LABEL: &str = "overterm-preview.agent-egress";
/// Where its settings are, inside.
const SETTINGS: &str = "/etc/overterm-egress";
const SCRIPT: &str = "/usr/local/lib/overterm/egress.py";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Egress {
    /// The agent's container.
    pub agent: String,
    pub image: String,
    pub network: Network,
    pub ports: Vec<u16>,
    /// The folder here with its settings, which it reads again once they change.
    pub folder: String,
    pub owner: String,
}

/// The name of the egress in front of a container.
pub fn name_of(agent: &str) -> String {
    format!("{agent}-egress")
}

impl Egress {
    /// The one in front of `spec`'s container. None: its network is open.
    pub fn of(spec: &Spec, folder: String) -> Option<Self> {
        spec.network.is_held().then(|| Self {
            agent: spec.name.clone(),
            image: spec.image.clone(),
            network: spec.network,
            ports: spec.ports.clone(),
            folder,
            owner: spec.owner.clone(),
        })
    }

    pub fn name(&self) -> String {
        name_of(&self.agent)
    }

    pub fn refusal(&self) -> Option<String> {
        if !is_name(&self.name()) {
            return Some(format!("“{}” is no name for a container.", self.name()));
        }
        if !self.network.is_held() {
            return Some("An open network has nothing in front of it.".into());
        }
        if let Some(port) = self.ports.iter().find(|it| [0, PROXY_PORT, BRIDGE_PORT].contains(it)) {
            return Some(format!("Port {port} is the egress’ own."));
        }
        (!is_plain(&self.folder)).then(|| format!("“{}” is no plain path.", self.folder))
    }

    fn checked(&self) -> Result<(), Error> {
        self.refusal().map_or(Ok(()), |why| Err(Error(why)))
    }

    fn labels(&self) -> BTreeMap<&'static str, &str> {
        BTreeMap::from([(LABEL, self.agent.as_str()), (OWNER, self.owner.as_str())])
    }

    /// The agent's network: none of its containers has a way out, nor a name from outside.
    pub fn network_body(&self) -> Result<Value, Error> {
        self.checked()?;
        Ok(json!({
            "Name": network_of(&self.agent), "Driver": "bridge", "Internal": true,
            "CheckDuplicate": true, "Labels": self.labels(),
        }))
    }

    pub fn body(&self) -> Result<Value, Error> {
        self.checked()?;
        let (exposed, bound) = published(&self.ports);
        let settings =
            json!({"Type": "bind", "Source": self.folder, "Target": SETTINGS, "ReadOnly": true});
        Ok(json!({
            "Image": self.image,
            "Cmd": ["python3", "-I", SCRIPT, format!("{SETTINGS}/config.json")],
            "User": USER,
            "Env": ["PYTHONDONTWRITEBYTECODE=1"],
            "Labels": self.labels(),
            "ExposedPorts": exposed,
            "Tty": false,
            "HostConfig": {
                "Init": true,
                "ReadonlyRootfs": true,
                "Mounts": [settings],
                "Memory": 128 << 20,
                "MemorySwap": 128 << 20,
                "NanoCpus": 500_000_000,
                "PidsLimit": 64,
                "CapDrop": ["ALL"],
                "SecurityOpt": ["no-new-privileges"],
                "PortBindings": bound,
                "NetworkMode": "bridge",
                "RestartPolicy": {"Name": "no"},
            },
        }))
    }

    /// What joins the one that was made to the agent's network, by the name that it has
    /// there.
    pub fn joins(container: &str) -> Value {
        json!({"Container": container, "EndpointConfig": {"Aliases": [EGRESS]}})
    }

    /// What it goes by: `allowed` only where that is the rule, and `bridge`, the port that
    /// Overterm's server for agents has in this run.
    pub fn settings(&self, allowed: &[String], bridge: Option<u16>) -> Value {
        let allowed = if self.network == Network::Allowed { hosts(allowed) } else { Vec::new() };
        let mut ports = self.ports.clone();
        ports.sort_unstable();
        let mut settings = json!({
            "mode": self.network.key(), "allow": allowed, "proxyPort": PROXY_PORT,
            "bridgeListen": BRIDGE_PORT, "bridgeHost": HOST, "target": self.agent, "ports": ports,
        });
        if let Some(port) = bridge {
            settings["bridgePort"] = port.into();
        }
        settings
    }

    /// Writes them where they are others than it has.
    pub fn write(&self, allowed: &[String], bridge: Option<u16>) -> Result<(), Error> {
        self.checked()?;
        let file = Path::new(&self.folder).join("config.json");
        let text = serde_json::to_vec_pretty(&self.settings(allowed, bridge));
        let text = text.map_err(|why| Error(why.to_string()))?;
        if kept::read(&file, 1 << 20).ok().flatten().as_ref() != Some(&text) {
            kept::write(&file, &text)?;
        }
        Ok(())
    }
}

/// Of this app's own, by its beginning.
pub(crate) fn is_ours(name: &str) -> bool {
    name.strip_prefix(NAME).is_some_and(|rest| rest.starts_with('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn egress(network: Network) -> Egress {
        Egress {
            agent: "overterm-preview-shop-feat-x".into(),
            image: crate::IMAGE.into(),
            network,
            ports: vec![3001, 3000],
            folder: "/Users/me/Library/Application Support/x/egress".into(),
            owner: "0123456789ab".into(),
        }
    }

    #[test]
    fn it_is_on_both_networks_and_holds_little() {
        let egress = egress(Network::Allowed);
        let network = egress.network_body().unwrap();
        assert_eq!(network["Name"], "overterm-preview-shop-feat-x-net");
        assert_eq!(network["Internal"], true);
        assert_eq!(network["Labels"][OWNER], "0123456789ab");
        let body = egress.body().unwrap();
        let host = &body["HostConfig"];
        assert_eq!(egress.name(), "overterm-preview-shop-feat-x-egress");
        assert_eq!(body["Labels"][LABEL], "overterm-preview-shop-feat-x");
        assert_eq!(body["User"], "1000:1000");
        assert_eq!(host["NetworkMode"], "bridge");
        assert_eq!(host["ReadonlyRootfs"], true);
        assert_eq!(host["CapDrop"], json!(["ALL"]));
        assert_eq!(host["SecurityOpt"], json!(["no-new-privileges"]));
        assert_eq!(host["PortBindings"]["3000/tcp"][0]["HostIp"], "127.0.0.1");
        let mounts = host["Mounts"].as_array().unwrap();
        assert_eq!(mounts.len(), 1);
        assert_eq!(
            (&mounts[0]["Target"], &mounts[0]["ReadOnly"]),
            (&json!(SETTINGS), &json!(true))
        );
        assert_eq!(Egress::joins("abc")["EndpointConfig"]["Aliases"], json!(["egress"]));
    }

    #[test]
    fn its_settings_have_the_hosts_only_where_they_are_the_rule() {
        let allowed = ["A.com.".to_owned(), "a.com".to_owned(), "*.b.org".to_owned()];
        let settings = egress(Network::Allowed).settings(&allowed, Some(51234));
        assert_eq!(settings["mode"], "allowed");
        assert_eq!(settings["allow"], json!(["a.com", "*.b.org"]));
        assert_eq!(settings["bridgePort"], 51234);
        assert_eq!(settings["ports"], json!([3000, 3001]));
        assert_eq!(settings["target"], "overterm-preview-shop-feat-x");
        let settings = egress(Network::Internet).settings(&allowed, None);
        assert_eq!(settings["allow"], json!([]));
        assert!(settings["bridgePort"].is_null());
    }

    #[test]
    fn what_it_is_never_made_with() {
        assert!(egress(Network::Open).body().is_err());
        for ports in [vec![3128], vec![8765], vec![0]] {
            assert!(Egress { ports, ..egress(Network::Allowed) }.body().is_err());
        }
        for folder in ["/x/../y", "relative", ""] {
            let egress = Egress { folder: folder.into(), ..egress(Network::Allowed) };
            assert!(egress.body().is_err() && egress.network_body().is_err(), "{folder}");
            assert!(egress.write(&[], None).is_err());
        }
    }
}
