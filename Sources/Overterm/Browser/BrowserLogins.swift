import Foundation
import Security

/// One saved login, as the index keeps it: where, who, whose profile —
/// never its password, which is the keychain's alone.
package struct BrowserLogin: Codable, Hashable, Identifiable, Sendable {
    package let id: UUID
    package var profile: String
    package var origin: BrowserLoginOrigin
    package var username: String
    package var created: Date
    package var lastUsed: Date?

    package init(id: UUID = UUID(), profile: String, origin: BrowserLoginOrigin, username: String, created: Date = Date(), lastUsed: Date? = nil) {
        self.id = id
        self.profile = profile
        self.origin = origin
        self.username = username
        self.created = created
        self.lastUsed = lastUsed
    }
}

/// What the support folder's `browser-logins.json` holds: the logins'
/// sites and names, and the sites never to offer saving for — no password.
package struct BrowserLoginIndex: Codable, Equatable, Sendable {
    package var logins: [BrowserLogin] = []
    /// By profile, the origins' keys (`BrowserLoginOrigin.key`).
    package var neverSave: [String: [String]] = [:]

    package init() {}
}

/// Where the passwords themselves go: the keychain, or memory in an
/// isolated run or a unit test.
@MainActor
package protocol BrowserLoginSecrets: AnyObject {
    func password(id: UUID, profile: String) -> String?
    /// False when it couldn't be kept.
    func set(_ password: String, id: UUID, profile: String, label: String) -> Bool
    func remove(id: UUID, profile: String)
}

/// The browser's saved logins (R3): one keychain item each, the index
/// beside them. Overterm's own — no agent's tool reads, lists, fills or
/// triggers anything here.
@MainActor
package final class BrowserLogins: ObservableObject {
    package static let shared: BrowserLogins =
        AppEnvironment.isIsolated
        ? BrowserLogins(secrets: BrowserMemoryLoginSecrets(), file: nil) : BrowserLogins(secrets: BrowserKeychainLoginSecrets(), file: AppEnvironment.browserLoginsFile)

    @Published package private(set) var index: BrowserLoginIndex
    package let secrets: BrowserLoginSecrets
    private let file: URL?
    /// Where the key's menu's Passwords… goes: Settings ▸ Browser (the shell's).
    package var openSettings: @MainActor () -> Void = {}

    package init(secrets: BrowserLoginSecrets, file: URL?) {
        self.secrets = secrets
        self.file = file
        index = file.flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder.loginIndex.decode(BrowserLoginIndex.self, from: $0) } ?? BrowserLoginIndex()
    }

    /// A profile's logins, by site then name.
    package func logins(profile: String) -> [BrowserLogin] {
        index.logins.filter { $0.profile == profile }.sorted { ($0.origin.host, $0.username) < ($1.origin.host, $1.username) }
    }

    /// What a page at `url` is offered from `profile`: its own host's first,
    /// then its site's, each the most lately used first.
    package func offered(for url: URL?, profile: String) -> [(login: BrowserLogin, match: BrowserLoginSite.Match)] {
        offered(for: BrowserLoginOrigin(url: url), profile: profile)
    }

    /// What a page whose committed document is of `page`'s origin is offered.
    package func offered(for page: BrowserLoginOrigin?, profile: String) -> [(login: BrowserLogin, match: BrowserLoginSite.Match)] {
        guard let page else { return [] }
        return index.logins.compactMap { login in
            guard login.profile == profile, let match = BrowserLoginSite.match(login: login.origin, page: page) else { return nil }
            return (login, match)
        }
        .sorted { a, b in
            if a.match != b.match { return a.match < b.match }
            return (a.login.lastUsed ?? a.login.created) > (b.login.lastUsed ?? b.login.created)
        }
    }

    package func login(_ id: UUID) -> BrowserLogin? { index.logins.first { $0.id == id } }

    package func find(origin: BrowserLoginOrigin, username: String, profile: String) -> BrowserLogin? {
        index.logins.first { $0.profile == profile && $0.origin == origin && $0.username == username }
    }

    package func password(for login: BrowserLogin) -> String? { secrets.password(id: login.id, profile: login.profile) }

    /// Saved, or its password changed when the site and name are kept
    /// already. Nil when the keychain wouldn't keep it.
    @discardableResult
    package func save(origin: BrowserLoginOrigin, username: String, password: String, profile: String) -> BrowserLogin? {
        let login = find(origin: origin, username: username, profile: profile) ?? BrowserLogin(profile: profile, origin: origin, username: username)
        guard secrets.set(password, id: login.id, profile: profile, label: Self.label(login)) else { return nil }
        if !index.logins.contains(where: { $0.id == login.id }) { index.logins.append(login) }
        write()
        return login
    }

    /// Settings' Edit: a new name, and a new password when one is given.
    @discardableResult
    package func update(_ id: UUID, username: String, password: String?) -> Bool {
        guard let at = index.logins.firstIndex(where: { $0.id == id }) else { return false }
        var login = index.logins[at]
        login.username = username
        if let password, !secrets.set(password, id: id, profile: login.profile, label: Self.label(login)) { return false }
        index.logins[at] = login
        write()
        return true
    }

    package func delete(_ id: UUID) {
        guard let login = login(id) else { return }
        secrets.remove(id: id, profile: login.profile)
        index.logins.removeAll { $0.id == id }
        write()
    }

    /// A filled login: first among its site's next time.
    package func markUsed(_ id: UUID, at now: Date = Date()) {
        guard let at = index.logins.firstIndex(where: { $0.id == id }) else { return }
        index.logins[at].lastUsed = now
        write()
    }

    /// A deleted profile's logins and never-save list, gone with it.
    package func removeProfile(_ profile: String) {
        for login in index.logins where login.profile == profile { secrets.remove(id: login.id, profile: profile) }
        index.logins.removeAll { $0.profile == profile }
        index.neverSave[profile] = nil
        write()
    }

    // MARK: Never save

    package func isNeverSaved(_ origin: BrowserLoginOrigin, profile: String) -> Bool { index.neverSave[profile]?.contains(origin.key) == true }

    package func neverSave(_ origin: BrowserLoginOrigin, profile: String) {
        guard !isNeverSaved(origin, profile: profile) else { return }
        index.neverSave[profile, default: []].append(origin.key)
        write()
    }

    package func allowSaving(_ key: String, profile: String) {
        index.neverSave[profile]?.removeAll { $0 == key }
        if index.neverSave[profile]?.isEmpty == true { index.neverSave[profile] = nil }
        write()
    }

    // MARK: Import

    package struct Imported: Equatable, Sendable {
        package var added = 0
        package var updated = 0
        package var failed = 0
    }

    /// An export's rows into `profile`: a site and name kept already gets
    /// the file's password.
    package func importRows(_ rows: [BrowserLoginCSV.Row], profile: String) -> Imported {
        var said = Imported()
        for row in rows {
            let existed = find(origin: row.origin, username: row.username, profile: profile) != nil
            if save(origin: row.origin, username: row.username, password: row.password, profile: profile) == nil {
                said.failed += 1
            } else if existed {
                said.updated += 1
            } else {
                said.added += 1
            }
        }
        return said
    }

    // MARK: The index's file

    private static func label(_ login: BrowserLogin) -> String { "Overterm browser: \(login.origin.shown)" }

    /// 0600, written whole; no password is ever in it.
    private func write() {
        guard let file, let data = try? JSONEncoder.loginIndex.encode(index) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !FileManager.default.fileExists(atPath: file.path) {
            FileManager.default.createFile(atPath: file.path, contents: nil, attributes: [.posixPermissions: 0o600])
        }
        try? data.write(to: file, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

extension JSONEncoder {
    fileprivate static var loginIndex: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return encoder
    }
}

extension JSONDecoder {
    fileprivate static var loginIndex: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}

/// The keychain: a generic password per login, its service Overterm's
/// browser's and the profile's, its account the login's id — this device
/// only, readable while the Mac is unlocked. The data-protection keychain
/// where the build's signature allows it, else the login keychain (which
/// never syncs).
@MainActor
package final class BrowserKeychainLoginSecrets: BrowserLoginSecrets {
    package let servicePrefix: String

    package init(servicePrefix: String = "\(AppEnvironment.bundleIdentifier).browser-logins") { self.servicePrefix = servicePrefix }

    package func service(profile: String) -> String { "\(servicePrefix).\(profile)" }

    private func query(_ id: UUID, _ profile: String, dataProtection: Bool) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service(profile: profile), kSecAttrAccount as String: id.uuidString,
        ]
        if dataProtection { query[kSecUseDataProtectionKeychain as String] = true }
        return query
    }

    package func password(id: UUID, profile: String) -> String? {
        for dataProtection in [true, false] {
            var query = query(id, profile, dataProtection: dataProtection)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: CFTypeRef?
            if SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data { return String(data: data, encoding: .utf8) }
        }
        return nil
    }

    package func set(_ password: String, id: UUID, profile: String, label: String) -> Bool {
        // Kept already: changed in place, so a failed write never loses the old one.
        let changes: [String: Any] = [kSecValueData as String: Data(password.utf8), kSecAttrLabel as String: label]
        for dataProtection in [true, false] where SecItemUpdate(query(id, profile, dataProtection: dataProtection) as CFDictionary, changes as CFDictionary) == errSecSuccess {
            return true
        }
        for dataProtection in [true, false] {
            var item = query(id, profile, dataProtection: dataProtection)
            item[kSecValueData as String] = Data(password.utf8)
            item[kSecAttrLabel as String] = label
            item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            item[kSecAttrSynchronizable as String] = false
            let status = SecItemAdd(item as CFDictionary, nil)
            if status == errSecSuccess { return true }
            // An unsigned or ad-hoc build has no keychain group: the login keychain.
            if dataProtection, status == errSecMissingEntitlement || status == errSecNotAvailable { continue }
            return false
        }
        return false
    }

    package func remove(id: UUID, profile: String) {
        for dataProtection in [true, false] { SecItemDelete(query(id, profile, dataProtection: dataProtection) as CFDictionary) }
    }
}

/// For isolated runs and tests: nothing reaches the user's keychain.
@MainActor
package final class BrowserMemoryLoginSecrets: BrowserLoginSecrets {
    package private(set) var saved: [String: String] = [:]

    package init() {}

    private func key(_ id: UUID, _ profile: String) -> String { "\(profile)/\(id.uuidString)" }
    package func password(id: UUID, profile: String) -> String? { saved[key(id, profile)] }
    package func set(_ password: String, id: UUID, profile: String, label: String) -> Bool {
        saved[key(id, profile)] = password
        return true
    }
    package func remove(id: UUID, profile: String) { saved[key(id, profile)] = nil }
}
