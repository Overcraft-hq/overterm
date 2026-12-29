//! On Windows a folder takes over the rights of the one it is made in. Those of
//! the person's profile are theirs alone, but `%TEMP%` may be any folder, and in
//! `C:\Temp` every user may read. So ours has a list of its own that nothing is
//! added to from above, and what is made in it takes that one over.
//!
//! On it are the person, the system and its administrators, as in a profile.
//! The last two are what `root` is elsewhere: they get at everything anyhow.
//!
//! **One thing no list keeps off**: who may delete what is in the folder above
//! can put another folder in this one's place while nothing in it is open. So it
//! is looked at each time and not only when it is made.

#![allow(unsafe_code, reason = "a folder's rights have no safe wrapper")]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows::Win32::Foundation::{GENERIC_WRITE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT, SE_OBJECT_TYPE,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, GetAce, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_READ_ATTRIBUTES, FILE_SHARE_NONE,
    READ_CONTROL,
};
use windows::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE};
use windows::core::{HSTRING, PCWSTR};

use super::Found;
use crate::win32::{error, owned, person, raw, sid_text};

const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// Stand for whoever makes a thing, and for whoever owns it.
const ITS_OWNER: [&str; 2] = ["S-1-3-0", "S-1-3-4"];

pub(super) fn make(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    // Here and in what is made in it.
    make_with(path, &Descriptor::of_the_person("OICI")?)
}

pub(super) fn create_file(path: &Path, how: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<File> {
    has_no_zero(path)?;
    let rights = Descriptor::of_the_person("")?;
    let attributes = rights.attributes();
    // SAFETY: the path is ended by a zero, the attributes and what they point at are
    // there until the call returns, and the new handle is nobody else's.
    unsafe {
        let file = CreateFileW(
            &HSTRING::from(path),
            GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(&raw const attributes),
            CREATE_NEW,
            how,
            None,
        );
        Ok(owned(file.map_err(error)?).into())
    }
}

fn make_with(path: &Path, rights: &Descriptor) -> io::Result<()> {
    match create(path, rights) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let Some(above) = path.parent() else { return Err(error) };
            make_with(above, rights)?;
            create(path, rights).or_else(|error| if path.is_dir() { Ok(()) } else { Err(error) })
        }
        Err(_) if path.is_dir() => Ok(()),
        made => made,
    }
}

fn has_no_zero(path: &Path) -> io::Result<()> {
    match path.as_os_str().encode_wide().any(|unit| unit == 0) {
        true => Err(io::Error::new(io::ErrorKind::InvalidInput, "a path has a zero in it")),
        false => Ok(()),
    }
}

fn create(path: &Path, rights: &Descriptor) -> io::Result<()> {
    has_no_zero(path)?;
    let attributes = rights.attributes();
    // SAFETY: the path is ended by a zero, and the attributes and what they
    // point at are there until the call returns.
    unsafe { CreateDirectoryW(&HSTRING::from(path), Some(&raw const attributes)) }.map_err(error)
}

pub(super) fn look(path: &Path) -> io::Result<Found> {
    // The thing itself and not what a link there leads to; and all that is
    // asked is asked of the one that was opened. A socket opens in no other way.
    let file = File::options()
        .access_mode(READ_CONTROL.0 | FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let facts = file.metadata()?;
    let is_ours_alone = !facts.is_symlink() && nobody_else_may(&file, SE_FILE_OBJECT)?;
    Ok(Found { is_folder: facts.is_dir(), is_ours_alone })
}

/// Whether what is open here is this person's, the system's or its
/// administrators', and nobody besides them may do anything with it.
pub(crate) fn nobody_else_may(thing: &impl AsRawHandle, kind: SE_OBJECT_TYPE) -> io::Result<bool> {
    let (mut owner, mut list) = (PSID::default(), ptr::null_mut::<ACL>());
    let mut descriptor = Descriptor(PSECURITY_DESCRIPTOR::default());
    // SAFETY: all three are there to be written to, and the first two point
    // into the third, which lives until the end of this function.
    let asked = unsafe {
        GetSecurityInfo(
            raw(thing),
            kind,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            Some(&raw mut list),
            None,
            Some(&raw mut descriptor.0),
        )
    };
    asked.ok().map_err(error)?;
    let person = person()?;
    let ours = [person.as_str(), SYSTEM, ADMINISTRATORS];
    // Who owns a thing can give themselves every right to it. And without a
    // list everybody has them all, as on a disk that keeps none.
    // SAFETY: the owner is a whole one, in the descriptor.
    if owner.is_invalid() || list.is_null() || !ours.contains(&&*unsafe { sid_text(owner) }?) {
        return Ok(false);
    }
    // SAFETY: the list is a whole one, in the descriptor.
    let count = unsafe { (*list).AceCount };
    for index in 0..count {
        let mut entry = ptr::null_mut::<c_void>();
        // SAFETY: the entry is written to, and then points into the list. Each
        // begins with its kind, and one of the two kinds that are read further
        // has whom it is about at the end.
        let (kind, who) = unsafe {
            GetAce(list, index.into(), &raw mut entry).map_err(error)?;
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            let who = PSID((&raw mut (*entry).SidStart).cast());
            match u32::from((&raw const (*entry).Header.AceType).read()) {
                ACCESS_ALLOWED_ACE_TYPE => (ACCESS_ALLOWED_ACE_TYPE, sid_text(who)?),
                kind => (kind, String::new()),
            }
        };
        let is_ours = ours.contains(&&*who) || ITS_OWNER.contains(&&*who);
        // The other kinds are rights under conditions: nothing here gave them.
        if kind != ACCESS_DENIED_ACE_TYPE && !is_ours {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Who owns a thing and who may do what with it, as the system made it from a
/// text or read it off a file.
pub(crate) struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    /// Everything for the person, the system and its administrators, and nothing from
    /// above. `inherited` says whether what is made in it has the same.
    pub(crate) fn of_the_person(inherited: &str) -> io::Result<Self> {
        let entry = |who: &str| format!("(A;{inherited};FA;;;{who})");
        let person = person()?;
        let entries: String = [person.as_str(), SYSTEM, ADMINISTRATORS].map(entry).concat();
        // Its owner is said too: what an elevated program makes is the
        // administrators' otherwise. `P`: nothing from above.
        Self::new(&format!("O:{person}D:P{entries}"))
    }

    /// Good for as long as this is there.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }

    fn new(text: &str) -> io::Result<Self> {
        let text = HSTRING::from(text);
        let mut made = Self(PSECURITY_DESCRIPTOR::default());
        // SAFETY: the text is ended by a zero, and `made` there to write to.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(text.as_ptr()),
                SDDL_REVISION_1,
                &raw mut made.0,
                None,
            )
        }
        .map_err(error)?;
        Ok(made)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the system made it, for this call to free, or there is none.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn is_ours(path: &Path) -> io::Result<bool> {
        let found = look(path)?;
        Ok(found.is_folder && found.is_ours_alone)
    }

    /// The system's own program for rights. `*S-1-1-0` is everybody, whose
    /// name is another one in each language.
    #[track_caller]
    fn icacls(path: &Path, arguments: &[&str]) {
        let answer = Command::new("icacls").arg(path).args(arguments).output().unwrap();
        assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stdout));
    }

    /// What that one says of a folder's rights, in the system's short words.
    fn rights(path: &Path) -> String {
        let file = tempfile::NamedTempFile::new().unwrap();
        icacls(path, &["/save", file.path().to_str().unwrap()]);
        let saved = fs::read(file.path()).unwrap();
        // UTF-16, of which all that matters here is ASCII.
        saved.into_iter().filter(|byte| *byte != 0).map(char::from).collect()
    }

    const EVERYBODY: &str = ";WD)";

    #[test]
    fn a_folder_is_this_persons_alone_whatever_stands_above_it() {
        let open = tempfile::tempdir().unwrap();
        icacls(open.path(), &["/grant", "*S-1-1-0:(OI)(CI)F"]);
        let plain = open.path().join("plain");
        fs::create_dir(&plain).unwrap();
        assert!(rights(&plain).contains(EVERYBODY), "{}", rights(&plain));
        assert!(!is_ours(&plain).unwrap(), "it took over what stands above");

        let above = open.path().join("above");
        let folder = above.join("folder");
        make(&folder).unwrap();
        make(&folder).unwrap();
        for made in [&above, &folder] {
            let rights = rights(made);
            assert!(rights.contains("D:P") && !rights.contains(EVERYBODY), "{rights}");
            assert!(is_ours(made).unwrap(), "{rights}");
        }
        // What is made in it by whoever knows nothing of this.
        let (file, inner) = (folder.join("file"), folder.join("inner"));
        fs::write(&file, "secret").unwrap();
        fs::create_dir(&inner).unwrap();
        assert!(
            nobody_else_may(&File::open(&file).unwrap(), SE_FILE_OBJECT).unwrap(),
            "{}",
            rights(&file)
        );
        assert!(is_ours(&inner).unwrap(), "{}", rights(&inner));
    }

    #[test]
    fn a_file_is_this_persons_alone_in_a_folder_that_is_everybodys() {
        use std::io::Write as _;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
        let open = tempfile::tempdir().unwrap();
        icacls(open.path(), &["/grant", "*S-1-1-0:(OI)(CI)F"]);
        let path = open.path().join("plan");
        let mut file = create_file(&path, FILE_ATTRIBUTE_NORMAL).unwrap();
        file.write_all(b"secret").unwrap();
        assert!(File::open(&path).is_err(), "nobody reads it before it is whole");
        drop(file);
        let said = rights(&path);
        assert!(said.contains("D:P") && !said.contains(EVERYBODY), "{said}");
        assert!(look(&path).unwrap().is_ours_alone, "{said}");
        let again = create_file(&path, FILE_ATTRIBUTE_NORMAL).unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"secret");
    }

    #[test]
    fn one_that_others_get_into_is_refused_and_a_link_too() {
        let desk = tempfile::tempdir().unwrap();
        let folder = desk.path().join("folder");
        make(&folder).unwrap();
        let link = desk.path().join("link");
        let made = Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([&link, &folder])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(link.is_dir() && !is_ours(&link).unwrap(), "what it leads to is ours, it isn't");
        fs::remove_dir(&link).unwrap();
        assert!(is_ours(&folder).unwrap());

        // As little as may be given.
        icacls(&folder, &["/grant", "*S-1-1-0:(RA)"]);
        assert!(!is_ours(&folder).unwrap());
        icacls(&folder, &["/remove", "*S-1-1-0"]);
        assert!(is_ours(&folder).unwrap());
        icacls(&folder, &["/deny", "*S-1-5-32-546:(F)"]);
        assert!(is_ours(&folder).unwrap(), "what is kept from guests is given to nobody");

        let file = folder.join("file");
        fs::write(&file, "").unwrap();
        assert!(!is_ours(&file).unwrap());
        assert!(is_ours(&folder.join("missing")).is_err());
    }
}
