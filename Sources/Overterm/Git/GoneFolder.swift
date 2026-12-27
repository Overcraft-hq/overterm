import Foundation

/// Whether a folder was deleted, as against out of reach. What Overterm
/// keeps for a checkout goes with it — its task, its checkpoints, its
/// container —, and a checkout on a disk that isn't connected is not gone:
/// it is there again with the disk, however long that takes. A disk that
/// is there may be another one under the same name — every stick from the
/// shop is "Untitled" —, so only what was on this Mac's own is ever gone.
package enum GoneFolder {
    /// True only when the disk `path` was on is this Mac's own and there,
    /// and `path` isn't. `volumes`: where macOS has a folder for each
    /// other disk; `isOwn`: whether a folder that is there is on a disk
    /// that stays.
    package static func isGone(_ path: String, volumes: String = "/Volumes", isOwn: (String) -> Bool = { GoneFolder.isOnOwnDisk($0) }) -> Bool {
        var at = ""
        // From the top down: what isn't there first says why.
        for part in path.split(separator: "/") where part != "." {
            let above = at
            at += "/" + part
            var info = stat()
            guard lstat(at, &info) == 0 else {
                // Not allowed to look, a server that doesn't answer: not known to be gone.
                guard errno == ENOENT else { return false }
                return above != volumes && isOwn(above.isEmpty ? "/" : above)
            }
            // A link that leads nowhere may lead to such a disk.
            if info.st_mode & S_IFMT == S_IFLNK, stat(at, &info) != 0 { return false }
        }
        return false
    }

    /// The system's own disk, or one built in that nobody takes out: not a
    /// stick, a card, a disk image nor a server's folder, and not what
    /// macOS can't tell of.
    package static func isOnOwnDisk(_ folder: String) -> Bool {
        var info = statfs()
        guard statfs(folder, &info) == 0 else { return false }
        let mounted = withUnsafeBytes(of: info.f_mntonname) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        // Also when macOS itself was started from an external disk.
        if mounted == "/" || mounted == "/System/Volumes/Data" { return true }
        guard info.f_flags & UInt32(MNT_LOCAL) != 0,
            let disk = try? URL(fileURLWithPath: mounted, isDirectory: true)
                .resourceValues(forKeys: [.volumeIsInternalKey, .volumeIsRemovableKey, .volumeIsEjectableKey])
        else { return false }
        return disk.volumeIsInternal == true && disk.volumeIsRemovable == false && disk.volumeIsEjectable == false
    }
}
