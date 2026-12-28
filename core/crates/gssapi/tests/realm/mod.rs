//! A throwaway Kerberos realm for the tests: MIT krb5's KDC (`krb5kdc`,
//! `kdb5_util`, `kadmin.local` — Homebrew's `krb5` on macOS, the
//! `krb5-kdc`/`krb5-admin-server` packages on Linux) in a temporary folder,
//! on a free port of 127.0.0.1. Its config, keytabs and ticket cache are
//! files there, handed to a child test process by `KRB5_CONFIG`,
//! `KRB5_KTNAME` and `KRB5CCNAME` — never the person's own Kerberos
//! configuration or tickets. `None` when the tools aren't here: the test
//! says so and passes. `OVERTERM_KRB5_SBIN` names their folder elsewhere.
//!
//! Shared by `overterm-gssapi`'s tests and the Kafka driver's (`#[path]`).

#![allow(dead_code)]

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const REALM: &str = "OVERTERM.TEST";

/// Set in the child process a test runs itself again as.
pub const INNER: &str = "OVERTERM_KDC_INNER";

pub struct Realm {
    pub dir: PathBuf,
    kdc: Child,
    kinit: PathBuf,
    client: String,
}

impl Realm {
    /// A realm with `client` (`ot`) and the services (`kafka/localhost`),
    /// each with its keys in a keytab; the KDC answering. `None`, said, when
    /// the KDC's tools aren't here.
    pub fn start(client: &str, services: &[&str]) -> Option<Realm> {
        let Some(sbin) = tools() else {
            eprintln!(
                "No MIT Kerberos KDC tools (krb5kdc, kdb5_util, kadmin.local): the real-KDC test is skipped."
            );
            return None;
        };
        let kinit = [sbin.parent().map(|it| it.join("bin/kinit")), Some("/usr/bin/kinit".into())]
            .into_iter()
            .flatten()
            .find(|it| it.is_file())?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("overterm-kdc-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the realm's folder");
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let d = dir.display();
        std::fs::write(
            dir.join("krb5.conf"),
            format!(
                "[libdefaults]\n  default_realm = {REALM}\n  dns_lookup_kdc = false\n  dns_lookup_realm = false\n  rdns = false\n  dns_canonicalize_hostname = false\n  udp_preference_limit = 1\n[realms]\n  {REALM} = {{\n    kdc = 127.0.0.1:{port}\n  }}\n[domain_realm]\n  localhost = {REALM}\n  127.0.0.1 = {REALM}\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("kdc.conf"),
            format!(
                "[kdcdefaults]\n  kdc_listen = 127.0.0.1:{port}\n  kdc_tcp_listen = 127.0.0.1:{port}\n[realms]\n  {REALM} = {{\n    database_name = {d}/principal\n    key_stash_file = {d}/stash\n    acl_file = {d}/kadm5.acl\n    kdc_listen = 127.0.0.1:{port}\n    kdc_tcp_listen = 127.0.0.1:{port}\n  }}\n[logging]\n  kdc = FILE:{d}/kdc.log\n"
            ),
        )
        .unwrap();
        let admin = |args: &[&str]| -> bool {
            Command::new(sbin.join(args[0]))
                .args(&args[1..])
                .env("KRB5_CONFIG", dir.join("krb5.conf"))
                .env("KRB5_KDC_PROFILE", dir.join("kdc.conf"))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|it| it.success())
        };
        // The master key of a realm that lives for one test.
        let master = format!("{stamp:x}{:x}", std::process::id());
        let mut made = admin(&["kdb5_util", "create", "-s", "-r", REALM, "-P", &master]);
        for (principal, keytab) in std::iter::once((client, "client.keytab"))
            .chain(services.iter().map(|it| (*it, "service.keytab")))
        {
            let keytab = dir.join(keytab);
            made =
                made && admin(&[
                    "kadmin.local",
                    "-q",
                    &format!("addprinc -randkey {principal}@{REALM}"),
                ]) && admin(&[
                    "kadmin.local",
                    "-q",
                    &format!("ktadd -k {} {principal}@{REALM}", keytab.display()),
                ]);
        }
        assert!(made, "the realm's database and keytabs weren't made (in {d})");
        let kdc = Command::new(sbin.join("krb5kdc"))
            .arg("-n")
            .env("KRB5_CONFIG", dir.join("krb5.conf"))
            .env("KRB5_KDC_PROFILE", dir.join("kdc.conf"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("krb5kdc started");
        let realm = Realm { dir, kdc, kinit, client: client.to_string() };
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let deadline = Instant::now() + Duration::from_secs(10);
        while TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_err() {
            assert!(Instant::now() < deadline, "the KDC didn't listen on {address}");
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(realm)
    }

    /// The environment a child test process runs with: this realm's config,
    /// the service's keytab and a ticket cache of its own (`cache`: a file
    /// in the realm's folder, perhaps one never written).
    pub fn environment(&self, cache: &str) -> Vec<(&'static str, String)> {
        vec![
            ("KRB5_CONFIG", self.dir.join("krb5.conf").display().to_string()),
            ("KRB5_KTNAME", format!("FILE:{}", self.dir.join("service.keytab").display())),
            ("KRB5CCNAME", format!("FILE:{}", self.dir.join(cache).display())),
            (INNER, "1".into()),
        ]
    }

    /// The client's ticket, in `cache`, by kinit with its keytab.
    pub fn kinit(&self, cache: &str) {
        let status = Command::new(&self.kinit)
            .args(["-k", "-t"])
            .arg(self.dir.join("client.keytab"))
            .arg(format!("{}@{REALM}", self.client))
            .envs(self.environment(cache))
            .stdout(Stdio::null())
            .status()
            .expect("kinit ran");
        assert!(status.success(), "kinit with the client's keytab");
    }

    /// This test binary again, only `test`, in the realm's environment.
    pub fn run_inner(&self, test: &str, cache: &str, mode: &str) {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .envs(self.environment(cache))
            .env("OVERTERM_KDC_MODE", mode)
            .status()
            .expect("the test ran again");
        assert!(status.success(), "{test} in the realm ({mode})");
    }
}

impl Drop for Realm {
    fn drop(&mut self) {
        // The KDC this test started, by its own handle; then its files.
        let _ = self.kdc.kill();
        let _ = self.kdc.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The folder with krb5kdc, kdb5_util and kadmin.local.
fn tools() -> Option<PathBuf> {
    let named = std::env::var_os("OVERTERM_KRB5_SBIN").map(PathBuf::from);
    named
        .into_iter()
        .chain(
            [
                "/opt/homebrew/opt/krb5/sbin",
                "/usr/local/opt/krb5/sbin",
                "/usr/sbin",
                "/usr/local/sbin",
            ]
            .map(PathBuf::from),
        )
        .find(|dir| has_tools(dir))
}

fn has_tools(dir: &Path) -> bool {
    ["krb5kdc", "kdb5_util", "kadmin.local"].iter().all(|it| dir.join(it).is_file())
}
