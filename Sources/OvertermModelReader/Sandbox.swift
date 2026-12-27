import Foundation
import OvertermModelKit

/// The kernel's sandbox around the reader from here on: no network, nothing
/// written, no other program started, and no file read but the system's own
/// and, for a format made of several files, the model's folder.
enum Sandbox {
    /// libsystem_sandbox's, whose header calls it deprecated in favour of the
    /// App Sandbox — an entitlement's, for a whole app, which can't be put on
    /// after the file is open. Chromium's and Firefox's processes use it.
    @_silgen_name("sandbox_init")
    private static func initialize(_ profile: UnsafePointer<CChar>, _ flags: UInt64, _ error: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>) -> Int32

    static func enter(readable folder: String?, usd: Bool = false) throws {
        var profile = """
            (version 1)
            (deny default)
            (allow file-read* (subpath "/System") (subpath "/usr/lib") (subpath "/usr/share") (literal "/dev/urandom") (literal "/dev/random"))
            (allow sysctl-read)
            (allow process-info* (target self))
            """
        if let folder {
            let quoted = folder.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal)
            profile += "\n(allow file-read* (subpath \"\(quoted)\"))\n(allow file-read-metadata)"
            // ModelIO reads USD in a service of its own, which macOS keeps to
            // the files it is handed.
            if usd {
                profile += "\n(allow file-issue-extension (subpath \"\(quoted)\"))\n(allow mach-lookup (xpc-service-name \"com.apple.ModelIO.AssetLoader\"))"
            }
        }
        var error: UnsafeMutablePointer<CChar>?
        guard initialize(profile, 0, &error) == 0 else { throw ModelError("The 3D reader couldn't be closed off from the rest of this Mac, so nothing was read.") }
    }
}
