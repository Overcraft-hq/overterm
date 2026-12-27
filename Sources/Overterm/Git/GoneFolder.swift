import Foundation

/// Whether a folder was deleted, as against out of reach. What Overterm
/// keeps for a checkout goes with it — its task, its checkpoints, its
/// container —, and a checkout on a disk that isn't connected is not gone:
/// it is there again with the disk, however long that takes.
package enum GoneFolder {
    /// True only when the disk `path` was on is there and `path` isn't.
    /// `volumes`: where macOS has a folder for each other disk.
    package static func isGone(_ path: String, volumes: String = "/Volumes") -> Bool {
        var at = ""
        // From the top down: what isn't there first says why.
        for part in path.split(separator: "/") where part != "." {
            let above = at
            at += "/" + part
            var info = stat()
            guard lstat(at, &info) == 0 else {
                // Not allowed to look, a server that doesn't answer: not known to be gone.
                guard errno == ENOENT else { return false }
                return above != volumes
            }
            // A link that leads nowhere may lead to such a disk.
            if info.st_mode & S_IFMT == S_IFLNK, stat(at, &info) != 0 { return false }
        }
        return false
    }
}
