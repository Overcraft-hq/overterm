//! What the egress lets through, asked of its own program without a network.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn it_goes_to_public_addresses_and_allowed_hosts_alone() {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Resources/agent-container/egress.py");
    let decide = |mode: &str, host: &str, port: &str, addresses: &[&str]| {
        let said = Command::new("python3")
            .arg("-I")
            .arg(&script)
            .args(["--decide", mode, host, port])
            .args(addresses)
            .env("OVERTERM_EGRESS_ALLOW", "api.anthropic.com,*.githubusercontent.com")
            .output()
            .expect("python3 is here");
        assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
        String::from_utf8(said.stdout).unwrap().trim().to_owned()
    };
    let public = ["93.184.215.14"];
    for port in ["443", "8443"] {
        assert!(decide("internet", "example.com", port, &public).starts_with("allowed"));
    }
    // Whatever the name.
    for local in [
        "127.0.0.1",
        "192.168.65.254",
        "10.0.0.5",
        "172.17.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "::1",
        "fd00::1",
        "::ffff:127.0.0.1",
    ] {
        let said = decide("internet", "rebind.example", "443", &[local]);
        assert!(said.starts_with("refused"), "{local}: {said}");
    }
    let mixed = decide("internet", "mixed.example", "443", &["127.0.0.1", "93.184.215.14"]);
    assert_eq!(mixed, "allowed 93.184.215.14");
    for (host, port, address, begins) in [
        ("api.anthropic.com", "443", public[0], "allowed"),
        ("API.Anthropic.com.", "443", public[0], "allowed"),
        ("objects.githubusercontent.com", "443", public[0], "allowed"),
        ("githubusercontent.com", "443", public[0], "refused"),
        ("example.com", "443", public[0], "refused not an allowed host"),
        ("api.anthropic.com", "22", public[0], "refused port"),
        ("api.anthropic.com", "443", "127.0.0.1", "refused"),
    ] {
        let said = decide("allowed", host, port, &[address]);
        assert!(said.starts_with(begins), "{host}:{port}: {said}");
    }
    assert!(decide("open", "example.com", "443", &public).starts_with("refused"));
}
