use std::fmt;
use std::time::Duration;

use oo7::dbus::{Collection, Error, Item, Service, ServiceError};
use oo7::zbus;

use super::{Secret, SecretError, SecretName, SecretStore};

/// The Secret Service on the session bus: GNOME Keyring, KWallet, KeePassXC.
/// Spoken to over D-Bus alone: the crate's other half keeps secrets in a file
/// of the app's, which this app never does.
///
/// A connection a call: secrets are read now and then, a keyring may start or
/// go in between, and none of its threads stays behind.
pub(crate) struct SecretService {
    /// `None`: the session's. A test has a bus of its own.
    bus: Option<String>,
}

/// How long the bus may take to answer. Not a person: their question is
/// waited for without an end.
const ANSWER: Duration = Duration::from_secs(30);

impl SecretService {
    pub(crate) fn of_the_session() -> Self {
        Self { bus: None }
    }

    async fn service(&self) -> Result<Service, SecretError> {
        let bus = match &self.bus {
            Some(address) => zbus::connection::Builder::address(address.as_str()),
            None => zbus::connection::Builder::session(),
        };
        let bus = bus.method_timeout(ANSWER).build().await;
        // No bus at all: no desktop, or a login over SSH.
        let bus = bus.map_err(|error| SecretError::NoStore(error.to_string()))?;
        // Encrypted, or not at all: the plain way puts the secret itself on
        // the bus, for any program that watches it.
        Service::encrypted_with_connection(&bus).await.map_err(said)
    }

    /// The collection that is meant when nobody says which, open. `None` when
    /// there is none yet.
    async fn collection(service: &Service) -> Result<Option<Collection>, SecretError> {
        let Some(collection) =
            service.with_alias(Service::DEFAULT_COLLECTION).await.map_err(said)?
        else {
            return Ok(None);
        };
        Self::open(&collection).await?;
        Ok(Some(collection))
    }

    /// Asks the person for the keyring's password if it is locked: the
    /// keyring's own question, not ours.
    async fn open(collection: &Collection) -> Result<(), SecretError> {
        if collection.is_locked().await.map_err(said)? {
            collection.unlock(None).await.map_err(said)?;
            if collection.is_locked().await.map_err(said)? {
                return Err(SecretError::Refused);
            }
        }
        Ok(())
    }

    async fn items(service: &Service, name: &SecretName) -> Result<Vec<Item>, SecretError> {
        match Self::collection(service).await? {
            Some(collection) => collection.search_items(&attributes(name)).await.map_err(said),
            None => Ok(Vec::new()),
        }
    }
}

fn attributes(name: &SecretName) -> [(&str, &str); 2] {
    [("service", &name.service), ("account", &name.account)]
}

fn said(error: Error) -> SecretError {
    let bus = match error {
        Error::Dismissed => return SecretError::Refused,
        Error::Service(ServiceError::IsLocked(_)) => return SecretError::Locked,
        Error::ZBus(bus) | Error::Service(ServiceError::ZBus(bus)) => bus,
        other => return SecretError::Failed(other.to_string()),
    };
    match &bus {
        zbus::Error::FDO(fault)
            if matches!(
                **fault,
                zbus::fdo::Error::ServiceUnknown(_)
                    | zbus::fdo::Error::NameHasNoOwner(_)
                    | zbus::fdo::Error::SpawnServiceNotFound(_)
                    | zbus::fdo::Error::SpawnExecFailed(_)
                    | zbus::fdo::Error::SpawnChildExited(_)
                    | zbus::fdo::Error::NoReply(_)
                    | zbus::fdo::Error::Timeout(_)
            ) =>
        {
            SecretError::NoStore(bus.to_string())
        }
        zbus::Error::MethodError(name, _, _)
            if name.starts_with("org.freedesktop.DBus.Error.Spawn")
                || name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" =>
        {
            SecretError::NoStore(bus.to_string())
        }
        _ => SecretError::Failed(bus.to_string()),
    }
}

impl SecretStore for SecretService {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>, SecretError> {
        zbus::block_on(async {
            let service = self.service().await?;
            let Some(item) = Self::items(&service, name).await?.into_iter().next() else {
                return Ok(None);
            };
            let secret = item.secret().await.map_err(said)?;
            Ok(Some(Secret::from(secret.as_bytes().to_vec())))
        })
    }

    fn write(&self, name: &SecretName, label: &str, secret: &Secret) -> Result<(), SecretError> {
        zbus::block_on(async {
            let service = self.service().await?;
            let collection = match Self::collection(&service).await? {
                Some(collection) => collection,
                // The keyring asks the person for a password for a new one.
                None => service.default_collection().await.map_err(said)?,
            };
            Self::open(&collection).await?;
            let secret = oo7::Secret::blob(secret.expose());
            collection
                .create_item(label, &attributes(name), secret, true, None)
                .await
                .map_err(said)?;
            Ok(())
        })
    }

    fn remove(&self, name: &SecretName) -> Result<(), SecretError> {
        zbus::block_on(async {
            let service = self.service().await?;
            for item in Self::items(&service, name).await? {
                item.delete(None).await.map_err(said)?;
            }
            Ok(())
        })
    }
}

impl fmt::Debug for SecretService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretService")
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    use super::*;

    /// A session bus and a keyring of the test's own, everything of theirs in
    /// a temporary folder. The runtime folder above all: a keyring started
    /// with the person's talks to the one that runs there.
    struct Desk {
        folder: tempfile::TempDir,
        bus: Child,
        address: String,
        keyring: Option<Child>,
    }

    fn is_there(program: &str) -> bool {
        Path::new("/usr/bin").join(program).exists()
    }

    impl Desk {
        /// `None`, said, where there is no `dbus-daemon`. With `OVERTERM_KEYRING=1`
        /// that is a failure: a machine that should test it does.
        fn open(with_keyring: bool) -> Option<Self> {
            if !is_there("dbus-daemon") || (with_keyring && !is_there("gnome-keyring-daemon")) {
                assert!(
                    std::env::var_os("OVERTERM_KEYRING").is_none(),
                    "no dbus-daemon or gnome-keyring-daemon"
                );
                eprintln!("not tested: no dbus-daemon or gnome-keyring-daemon here");
                return None;
            }
            let folder = tempfile::tempdir().unwrap();
            let at = |command: &mut Command| {
                for name in ["home", "run"] {
                    std::fs::create_dir_all(folder.path().join(name)).unwrap();
                }
                let run = folder.path().join("run");
                std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o700))
                    .unwrap();
                command
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .env("HOME", folder.path().join("home"))
                    .env("XDG_RUNTIME_DIR", run)
                    .current_dir(folder.path());
            };
            // A configuration without service folders: the keyring that runs
            // is the one started here, or none.
            let config = folder.path().join("bus.conf");
            std::fs::write(
                &config,
                format!(
                    "<busconfig><type>session</type><listen>unix:path={}/bus</listen>\
                     <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
                     <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>",
                    folder.path().display()
                ),
            )
            .unwrap();
            let mut bus = Command::new("/usr/bin/dbus-daemon");
            at(&mut bus);
            let mut bus = bus
                .arg(format!("--config-file={}", config.display()))
                .args(["--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut address = String::new();
            BufReader::new(bus.stdout.take().unwrap()).read_line(&mut address).unwrap();
            let address = address.trim().to_owned();
            assert!(address.contains(&*folder.path().to_string_lossy()), "its own bus: {address}");
            let keyring = with_keyring.then(|| {
                let mut keyring = Command::new("/usr/bin/gnome-keyring-daemon");
                at(&mut keyring);
                let mut keyring = keyring
                    .env("DBUS_SESSION_BUS_ADDRESS", &address)
                    .args(["--foreground", "--unlock", "--components=secrets"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                keyring.stdin.take().unwrap().write_all(b"of the test").unwrap();
                keyring
            });
            Some(Self { folder, bus, address, keyring })
        }

        fn store(&self) -> SecretService {
            SecretService { bus: Some(self.address.clone()) }
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            for child in self.keyring.iter_mut().chain([&mut self.bus]) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    #[test]
    fn a_keyring_of_its_own_keeps_what_every_store_keeps() {
        let Some(desk) = Desk::open(true) else { return };
        let store = desk.store();
        let name = SecretName::new("io.github.overcraft-hq.overterm.test", "plain");
        // It takes its name on the bus a moment after it starts.
        let mut ready = store.read(&name);
        for _ in 0..100 {
            if ready.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            ready = store.read(&name);
        }
        assert!(ready.unwrap().is_none());
        super::super::check_a_store(&store);

        store.write(&name, "Overterm test", &Secret::from("find-me-in-a-file".to_owned())).unwrap();
        let mut folders = vec![desk.folder.path().to_owned()];
        let mut files = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    folders.push(entry.path());
                } else if kind.is_file() {
                    files += 1;
                    let bytes = std::fs::read(entry.path()).unwrap();
                    assert!(
                        !bytes.windows(17).any(|part| part == b"find-me-in-a-file"),
                        "{:?}",
                        entry.path()
                    );
                }
            }
        }
        assert!(files > 1, "the keyring's file was looked at");
    }

    #[test]
    fn without_a_keyring_or_a_bus_there_is_no_store() {
        let nowhere = SecretService { bus: Some("unix:path=/nonexistent/bus".to_owned()) };
        let name = SecretName::new("s", "a");
        assert!(matches!(nowhere.read(&name), Err(SecretError::NoStore(_))));
        let Some(desk) = Desk::open(false) else { return };
        for answer in [
            desk.store().read(&name).map(drop),
            desk.store().write(&name, "l", &Secret::from("x".to_owned())),
            desk.store().remove(&name),
        ] {
            assert!(matches!(answer, Err(SecretError::NoStore(_))), "{answer:?}");
        }
    }
}
