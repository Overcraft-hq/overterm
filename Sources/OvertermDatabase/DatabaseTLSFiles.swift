import Foundation
import NIOSSL

/// A private CA's bundle for PostgreSQL, Redshift, MySQL and MariaDB's
/// Verify Full (DB-G10): the server's certificate checked against it rather
/// than the system's roots. The file is the user's and public; it is
/// named, never copied.
package enum DatabaseTLSFiles {
    package static let kinds: Set<DatabaseKind> = [.postgres, .redshift, .mysql, .mariadb]

    /// The bundle's path, `~` expanded; nil for none.
    package static func path(_ caFile: String) -> String? {
        let path = (caFile.trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
        return path.isEmpty ? nil : path
    }

    /// A configuration that verifies the certificate and the host's name —
    /// against `caFile` when one is named; throws when it can't be read.
    package static func verifying(caFile: String) throws -> TLSConfiguration {
        var configuration = TLSConfiguration.makeClientConfiguration()
        if let path = path(caFile) {
            guard FileManager.default.isReadableFile(atPath: path) else {
                throw DatabaseError.failed("The CA bundle \(caFile) can't be read — choose it again in Edit Connection….")
            }
            configuration.trustRoots = .file(path)
        }
        return configuration
    }
}
