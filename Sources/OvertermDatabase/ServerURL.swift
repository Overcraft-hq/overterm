import Foundation

/// A server's connection string pasted into the form (DB-U5):
/// `postgres://` and `postgresql://`, `redshift://`, `mysql://`,
/// `mariadb://`, `clickhouse://`, each also as a JDBC URL (`jdbc:…`), its
/// user and password in the URL or in `?user=…&password=…`, its TLS from
/// `sslmode`, `ssl`, `useSSL`, `sslMode` or `secure`. Pure. The password is
/// the form's password field's alone — never part of the connection saved.
package struct ServerURL: Equatable {
    package var kind: DatabaseKind
    package var host: String
    package var port: Int?
    package var user: String
    package var password: String?
    package var database: String
    /// nil: the URL says nothing of TLS — the form's choice stays.
    package var sslMode: DatabaseSSLMode?
    /// Something about the URL the form says beside it.
    package var note: String?

    package init?(_ text: String) {
        var text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.lowercased().hasPrefix("jdbc:") { text = String(text.dropFirst(5)) }
        guard let components = URLComponents(string: text), let scheme = components.scheme?.lowercased() else { return nil }
        switch scheme {
        case "postgres", "postgresql": kind = .postgres
        case "redshift": kind = .redshift
        case "mysql": kind = .mysql
        case "mariadb": kind = .mariadb
        case "clickhouse", "ch": kind = .clickhouse
        default: return nil
        }
        guard let host = components.host?.trimmingCharacters(in: CharacterSet(charactersIn: "[]")), !host.isEmpty else { return nil }
        self.host = host
        port = components.port
        let items = Dictionary((components.queryItems ?? []).map { ($0.name.lowercased(), $0.value ?? "") }, uniquingKeysWith: { _, last in last })
        // URLComponents decodes them already: `p%40ss` is `p@ss`.
        user = components.user ?? items["user"] ?? ""
        password = components.password ?? items["password"]
        database = components.path.split(separator: "/").first.map(String.init) ?? items["database"] ?? ""
        sslMode = Self.ssl(items)
        // Overterm speaks ClickHouse over HTTP: the native protocol's ports are HTTP's.
        if kind == .clickhouse, let native = port, let http = [9000: 8123, 9440: 8443][native] {
            port = http
            note = "Port \(native) is ClickHouse's native protocol; Overterm speaks HTTP, so \(http)."
        }
    }

    /// TLS as the URL's own words say it: libpq's `sslmode`, JDBC's `ssl`
    /// and `useSSL`, MySQL's `sslMode`, ClickHouse's `secure`.
    private static func ssl(_ items: [String: String]) -> DatabaseSSLMode? {
        if let mode = items["sslmode"]?.lowercased() {
            switch mode {
            case "disable", "disabled": return .disable
            case "allow", "prefer", "preferred": return .prefer
            case "require", "required": return .require
            // verify-ca checks the certificate: the stricter of what Overterm has.
            case "verify-ca", "verify_ca", "verify-full", "verify_identity": return .verifyFull
            default: return nil
            }
        }
        for key in ["ssl", "usessl", "secure"] {
            guard let value = items[key]?.lowercased() else { continue }
            if ["true", "1", "yes"].contains(value) { return key == "secure" ? .verifyFull : .require }
            if ["false", "0", "no"].contains(value) { return .disable }
        }
        return nil
    }
}
