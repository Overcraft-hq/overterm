//! Volumes, their claims and classes, and a ConfigMap.

use serde_json::Value;

use super::{Item, Overview, Tone, other, pairs};
use crate::object::{Link, map, said, text, texts};

impl Overview {
    /// Its keys and values, which are no secrets.
    pub(super) fn config_map(&mut self, object: &Value) {
        let mut items = pairs(&object["data"], 4_000);
        let mut binary: Vec<_> = map(&object["binaryData"]).collect();
        binary.sort_unstable_by_key(|it| it.0);
        items.extend(binary.into_iter().map(|(key, value)| {
            let text = value.as_str().unwrap_or("");
            let bytes = text.trim_end_matches('=').len() * 3 / 4;
            Item::new(key, format!("binary, {bytes} bytes")).tone(Tone::Dim)
        }));
        self.fact(Item::new("Keys", items.len().to_string()));
        if object["immutable"] == true {
            self.fact(Item::new("Immutable", "yes"));
        }
        self.section_of("Data", items);
    }

    fn amount(&mut self, label: &str, amount: &Value) {
        if !amount.is_null() {
            self.fact(Item::new(label, said(amount)).mono());
        }
    }

    fn access(&mut self, modes: &Value) {
        let modes = texts(modes);
        if !modes.is_empty() {
            self.fact(Item::new("Access", modes.join(", ")));
        }
    }

    pub(super) fn claim(&mut self, object: &Value) {
        let (spec, status) = (&object["spec"], &object["status"]);
        let phase = text(&status["phase"]).unwrap_or("Pending");
        self.fact(Item::new("Status", phase).tone(match phase {
            "Bound" => Tone::Good,
            "Lost" => Tone::Bad,
            _ => Tone::Waiting,
        }));
        if let Some(volume) = text(&spec["volumeName"]) {
            let link = Link::new("v1", "PersistentVolume", None, volume);
            self.fact(Item::new("Volume", volume).link(Some(link)));
        }
        self.fact_of("Storage class", &spec["storageClassName"]);
        self.amount("Requested", &spec["resources"]["requests"]["storage"]);
        self.amount("Capacity", &status["capacity"]["storage"]);
        let modes = &status["accessModes"];
        self.access(if modes.is_null() { &spec["accessModes"] } else { modes });
        self.fact_of("Volume mode", &spec["volumeMode"]);
    }

    pub(super) fn volume(&mut self, object: &Value) {
        let spec = &object["spec"];
        let phase = text(&object["status"]["phase"]).unwrap_or("Pending");
        self.fact(Item::new("Status", phase).tone(match phase {
            "Bound" | "Available" => Tone::Good,
            "Failed" => Tone::Bad,
            _ => Tone::Waiting,
        }));
        self.amount("Capacity", &spec["capacity"]["storage"]);
        self.access(&spec["accessModes"]);
        self.fact_of("Reclaim policy", &spec["persistentVolumeReclaimPolicy"]);
        self.fact_of("Storage class", &spec["storageClassName"]);
        let claim = &spec["claimRef"];
        if let Some(name) = text(&claim["name"]) {
            let namespace = text(&claim["namespace"]);
            let link = Link::new("v1", "PersistentVolumeClaim", namespace, name);
            let words = format!("{}/{name}", namespace.unwrap_or(""));
            self.fact(Item::new("Claim", words).link(Some(link)));
        }
        let sorts =
            ["hostPath", "nfs", "local", "awsElasticBlockStore", "gcePersistentDisk", "azureDisk"];
        if spec["csi"].is_object() {
            let driver = said(&spec["csi"]["driver"]);
            self.fact(Item::new("Source", format!("CSI · {driver}")).mono());
        } else if let Some(sort) = sorts.iter().find(|it| spec[**it].is_object()) {
            self.fact(Item::new("Source", *sort));
        }
    }

    pub(super) fn storage_class(&mut self, object: &Value) {
        let annotations = &object["metadata"]["annotations"];
        if annotations["storageclass.kubernetes.io/is-default-class"] == "true" {
            let words = "yes: a claim naming no class gets it";
            self.fact(Item::new("Default", words).tone(Tone::Good));
        }
        self.fact_of("Provisioner", &object["provisioner"]);
        self.fact_of("Reclaim policy", &object["reclaimPolicy"]);
        self.fact_of("Binds", &object["volumeBindingMode"]);
        let grows = object["allowVolumeExpansion"] == true;
        self.fact(Item::new("Grows", if grows { "yes" } else { "no" }));
        let options = texts(&object["mountOptions"]);
        if !options.is_empty() {
            self.fact(Item::new("Mount options", options.join(", ")).mono());
        }
        self.section_of("Parameters", other::rows(&object["parameters"], &[]));
    }
}
