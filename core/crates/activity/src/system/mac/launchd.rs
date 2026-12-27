//! The property lists that tell launchd what to run.

#![allow(unsafe_code, reason = "a property list is read by CoreFoundation")]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::SystemTime;

use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFPropertyListCreateWithData, CFRetained,
    CFString, CFType,
};
use serde_json::{Map, Value};

use crate::files;
use crate::ports::Launchd;
use crate::ports::{Domain, HeldSocket, JobFile, Services, read_job};

/// Folders of property lists, each read again only when it changed.
pub struct JobFiles {
    folders: Vec<(PathBuf, Domain)>,
    services: Option<Services>,
    read: HashMap<PathBuf, (SystemTime, Launchd)>,
}

impl JobFiles {
    /// No more files of a folder, and none that is longer.
    const MOST: usize = 2_000;
    const LONGEST: u64 = 1 << 20;

    pub fn new(folders: Vec<(PathBuf, Domain)>) -> Self {
        Self { folders, services: None, read: HashMap::new() }
    }

    /// The computer's, and the user's own.
    pub fn of_this_computer(home: &Path) -> Self {
        Self::new(vec![
            ("/System/Library/LaunchDaemons".into(), Domain::MacOs),
            ("/Library/LaunchDaemons".into(), Domain::System),
            ("/Library/LaunchAgents".into(), Domain::EveryUser),
            Self::own(home),
        ])
    }

    pub fn own(home: &Path) -> (PathBuf, Domain) {
        (home.join("Library/LaunchAgents"), Domain::Mine)
    }

    pub fn read(&mut self) -> Launchd {
        let services = self.services.get_or_insert_with(|| {
            let text = files::read_anyones(Path::new("/etc/services"), 4 << 20).ok().flatten();
            Services::read(&String::from_utf8_lossy(&text.unwrap_or_default()))
        });
        let mut all = Launchd::default();
        for (folder, domain) in &self.folders {
            let Ok(changed) = fs::metadata(folder).and_then(|folder| folder.modified()) else {
                continue;
            };
            let is_read = self.read.get(folder).is_some_and(|(at, _)| *at == changed);
            if !is_read {
                let read = read_folder(folder, *domain, services);
                self.read.insert(folder.to_path_buf(), (changed, read));
            }
            if let Some((_, read)) = self.read.get(folder) {
                all.jobs.extend_from_slice(&read.jobs);
                all.sockets.extend_from_slice(&read.sockets);
            }
        }
        all
    }
}

fn read_folder(folder: &Path, domain: Domain, services: &Services) -> Launchd {
    let mut found = Launchd::default();
    let Ok(entries) = fs::read_dir(folder) else { return found };
    let is_list = |path: &PathBuf| path.extension().is_some_and(|end| end == "plist");
    let mut paths: Vec<_> =
        entries.flatten().map(|entry| entry.path()).filter(is_list).take(JobFiles::MOST).collect();
    paths.sort();
    for path in paths {
        let Ok(Some(bytes)) = files::read_anyones(&path, JobFiles::LONGEST) else { continue };
        let Some(list) = property_list(&bytes) else { continue };
        let (job, sockets): (Option<JobFile>, Vec<HeldSocket>) = read_job(&list, domain, services);
        found.sockets.extend(sockets);
        // Another's jobs aren't this user's to name.
        if let Some(job) = job.filter(|_| domain == Domain::Mine) {
            // As the kernel names it: without links.
            let program = fs::canonicalize(&job.program).ok();
            let program = program.and_then(|program| program.into_os_string().into_string().ok());
            found.jobs.push(JobFile { program: program.unwrap_or(job.program), ..job });
        }
    }
    found
}

/// Texts, whole numbers, lists and maps of a property list, of either kind;
/// whatever else is in it as nothing.
fn property_list(bytes: &[u8]) -> Option<Value> {
    let data = CFData::from_bytes(bytes);
    // SAFETY: data that is held, no wish for how it is made, and nobody who
    // wants to know its kind or what is wrong with it.
    let list = unsafe {
        CFPropertyListCreateWithData(None, Some(&data), 0, ptr::null_mut(), ptr::null_mut())
    };
    Some(json(list?, 0))
}

fn json(value: CFRetained<CFType>, depth: usize) -> Value {
    /// Nothing that is looked for lies deeper.
    const DEEPEST: usize = 8;
    if depth > DEEPEST {
        return Value::Null;
    }
    let value = match value.downcast::<CFString>() {
        Ok(text) => return Value::String(text.to_string()),
        Err(value) => value,
    };
    let value = match value.downcast::<CFNumber>() {
        Ok(number) => return number.as_i64().map_or(Value::Null, Value::from),
        Err(value) => value,
    };
    let value = match value.downcast::<CFBoolean>() {
        Ok(is) => return Value::Bool(is.as_bool()),
        Err(value) => value,
    };
    let value = match value.downcast::<CFArray>() {
        Ok(list) => {
            // SAFETY: whatever is in a property list is an object.
            let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(list) };
            return Value::Array(list.iter().map(|one| json(one, depth + 1)).collect());
        }
        Err(value) => value,
    };
    let Ok(map) = value.downcast::<CFDictionary>() else { return Value::Null };
    // SAFETY: as above.
    let map = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFType, CFType>>(map) };
    let (names, values) = map.to_vecs();
    let entry = |(name, value): (CFRetained<CFType>, CFRetained<CFType>)| {
        Some((name.downcast::<CFString>().ok()?.to_string(), json(value, depth + 1)))
    };
    Value::Object(names.into_iter().zip(values).filter_map(entry).collect::<Map<_, _>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sockets::Protocol;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.example.server</string>
  <key>ProgramArguments</key><array><string>PROGRAM</string><string>--quiet</string></array>
  <key>KeepAlive</key><true/>
  <key>Sockets</key><dict>
    <key>Listeners</key><array>
      <dict><key>SockServiceName</key><string>4180</string></dict>
      <dict><key>SockServiceName</key><integer>4181</integer>
            <key>SockType</key><string>dgram</string></dict>
      <dict><key>SockPathName</key><string>/tmp/example</string></dict>
    </array>
    <key>One</key><dict><key>SockServiceName</key><string>ssh</string></dict>
  </dict>
</dict></plist>"#;

    #[test]
    fn a_folder_of_lists_is_read_and_again_when_it_changed() {
        let folder = tempfile::tempdir().unwrap();
        let real = folder.path().join("server");
        fs::write(&real, "").unwrap();
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let lists = folder.path().join("lists");
        fs::create_dir(&lists).unwrap();
        let list = LIST.replace("PROGRAM", link.to_str().unwrap());
        fs::write(lists.join("com.example.server.plist"), &list).unwrap();
        fs::write(lists.join("broken.plist"), "no list").unwrap();
        fs::write(lists.join("other.txt"), &list).unwrap();
        // A link isn't followed.
        std::os::unix::fs::symlink(lists.join("other.txt"), lists.join("link.plist")).unwrap();

        let mut mine = JobFiles::new(vec![(lists.clone(), Domain::Mine)]);
        let read = mine.read();
        let program = real.canonicalize().unwrap().to_str().unwrap().to_owned();
        assert_eq!(read.jobs, [JobFile { label: "com.example.server".to_owned(), program }]);
        let ports: Vec<_> = read.sockets.iter().map(|one| (one.port, one.protocol)).collect();
        assert_eq!(ports, [(4180, Protocol::Tcp), (4181, Protocol::Udp), (22, Protocol::Tcp)]);
        assert_eq!(mine.read(), read);
        fs::remove_file(lists.join("com.example.server.plist")).unwrap();
        assert_eq!(mine.read(), Launchd::default());

        fs::write(lists.join("a.plist"), &list).unwrap();
        let read = JobFiles::new(vec![(lists, Domain::System)]).read();
        assert!(read.jobs.is_empty() && read.sockets.len() == 3);
    }

    /// The computer's own say that SSH and others wait for a connection.
    #[test]
    fn this_computers_lists_are_read() {
        let folder = PathBuf::from("/System/Library/LaunchDaemons");
        let read = JobFiles::new(vec![(folder, Domain::MacOs)]).read();
        assert!(read.sockets.iter().any(|one| one.port == 22));
    }
}
