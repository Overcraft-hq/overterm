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
    func secret(id: UUID, profile: String) -> BrowserLoginSecret?
    /// False when it couldn't be kept. `origin`: the login's origin key,
    /// kept in the item itself (nil only for a test's item from before).
    func set(_ password: String, origin: String?, id: UUID, profile: String, label: String) -> Bool
    func remove(id: UUID, profile: String)
    /// Many at once — an import's — off the main thread where it is the
    /// keychain. Answers the ids kept.
    func setAll(_ writes: [BrowserLoginWrite]) async -> Set<UUID>
    func removeAll(_ items: [(id: UUID, profile: String)]) async
}

/// One keychain write of a batch.
package struct BrowserLoginWrite: Sendable {
    package let id: UUID
    package let profile: String
    package let origin: String
    package let password: String
    package let label: String
}

/// A keychain item's password and the origin it was saved for — the
/// item's own word, not the index's, which nothing authenticates.
package struct BrowserLoginSecret: Equatable, Sendable {
    package let password: String
    /// `BrowserLoginOrigin.key`; nil in an item made before it was kept.
    package let origin: String?

    package init(password: String, origin: String?) {
        self.password = password
        self.origin = origin
    }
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
        // Without it no password in the keychain is found again: set aside when it can't be read.
        index = file.flatMap { UnreadableFile.read(BrowserLoginIndex.self, from: $0, decoder: .loginIndex) } ?? BrowserLoginIndex()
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

    /// Its password and the origin its keychain item names — nil when the
    /// item is gone or names another origin than the index (an index
    /// edited by something else never sends a password elsewhere). An item
    /// from before origins were kept is given the index's, once.
    package func verified(_ login: BrowserLogin) -> (password: String, origin: BrowserLoginOrigin)? {
        guard let secret = secrets.secret(id: login.id, profile: login.profile) else { return nil }
        guard let key = secret.origin else {
            _ = secrets.set(secret.password, origin: login.origin.key, id: login.id, profile: login.profile, label: Self.label(login))
            known[login.id] = secret.password
            return (secret.password, login.origin)
        }
        guard key == login.origin.key, let origin = BrowserLoginOrigin(key: key) else { return nil }
        known[login.id] = secret.password
        return (secret.password, origin)
    }

    package func password(for login: BrowserLogin) -> String? { verified(login)?.password }

    /// The passwords this run saved or read, by login — memory only, so a
    /// submitted login is judged without reading the keychain.
    private var known: [UUID: String] = [:]

    /// Whether `password` is the one this run saved or filled for `id`.
    package func isKnown(_ id: UUID, password: String) -> Bool { known[id] == password }

    /// Saved, or its password changed when the site and name are kept
    /// already. Nil when it couldn't be kept — the keychain refused, or the
    /// index couldn't be written, and then the new item is taken back.
    @discardableResult
    package func save(origin: BrowserLoginOrigin, username: String, password: String, profile: String) -> BrowserLogin? {
        let existing = find(origin: origin, username: username, profile: profile)
        let login = existing ?? BrowserLogin(profile: profile, origin: origin, username: username)
        guard secrets.set(password, origin: origin.key, id: login.id, profile: profile, label: Self.label(login)) else { return nil }
        known[login.id] = password
        // A password changed: the index has nothing new to say.
        if existing != nil { return login }
        index.logins.append(login)
        guard write() else {
            index.logins.removeAll { $0.id == login.id }
            secrets.remove(id: login.id, profile: profile)
            known[login.id] = nil
            return nil
        }
        return login
    }

    /// Settings' Edit: a new name, and a new password when one is given.
    /// False, and nothing changed, when the index or the keychain refused.
    @discardableResult
    package func update(_ id: UUID, username: String, password: String?) -> Bool {
        guard let at = index.logins.firstIndex(where: { $0.id == id }) else { return false }
        let before = index.logins[at]
        var login = before
        login.username = username
        if login != before {
            index.logins[at] = login
            guard write() else {
                index.logins[at] = before
                return false
            }
        }
        if let password {
            guard secrets.set(password, origin: login.origin.key, id: id, profile: login.profile, label: Self.label(login)) else {
                if login != before {
                    index.logins[at] = before
                    _ = write()
                }
                return false
            }
            known[id] = password
        }
        return true
    }

    /// False when the index couldn't be written: the keychain item is gone,
    /// the list still names it until the next write.
    @discardableResult
    package func delete(_ id: UUID) -> Bool {
        guard let login = login(id) else { return true }
        secrets.remove(id: id, profile: login.profile)
        known[id] = nil
        index.logins.removeAll { $0.id == id }
        return write()
    }

    /// A filled login: first among its site's next time.
    package func markUsed(_ id: UUID, at now: Date = Date()) {
        guard let at = index.logins.firstIndex(where: { $0.id == id }) else { return }
        index.logins[at].lastUsed = now
        _ = write()
    }

    /// A deleted profile's logins and never-save list, gone with it.
    @discardableResult
    package func removeProfile(_ profile: String) -> Bool {
        for login in index.logins where login.profile == profile {
            secrets.remove(id: login.id, profile: profile)
            known[login.id] = nil
        }
        index.logins.removeAll { $0.profile == profile }
        index.neverSave[profile] = nil
        return write()
    }

    // MARK: Never save

    package func isNeverSaved(_ origin: BrowserLoginOrigin, profile: String) -> Bool { index.neverSave[profile]?.contains(origin.key) == true }

    /// False, and the site not kept, when the index couldn't be written.
    @discardableResult
    package func neverSave(_ origin: BrowserLoginOrigin, profile: String) -> Bool {
        guard !isNeverSaved(origin, profile: profile) else { return true }
        let before = index.neverSave
        index.neverSave[profile, default: []].append(origin.key)
        guard write() else {
            index.neverSave = before
            return false
        }
        return true
    }

    @discardableResult
    package func allowSaving(_ key: String, profile: String) -> Bool {
        let before = index.neverSave
        index.neverSave[profile]?.removeAll { $0 == key }
        if index.neverSave[profile]?.isEmpty == true { index.neverSave[profile] = nil }
        guard write() else {
            index.neverSave = before
            return false
        }
        return true
    }

    // MARK: Import

    package struct Imported: Equatable, Sendable {
        package var added = 0
        package var updated = 0
        package var failed = 0
        /// The index couldn't be written: no new login was kept.
        package var indexFailed = false

        package init(added: Int = 0, updated: Int = 0, failed: Int = 0, indexFailed: Bool = false) {
            self.added = added
            self.updated = updated
            self.failed = failed
            self.indexFailed = indexFailed
        }
    }

    /// An export's rows into `profile`: a site and name kept already gets
    /// the file's password. The keychain's writes off the main thread, the
    /// index written once; if it can't be, the new items are taken back.
    package func importRows(_ rows: [BrowserLoginCSV.Row], profile: String) async -> Imported {
        func key(_ origin: BrowserLoginOrigin, _ username: String) -> String { "\(origin.key)\n\(username)" }
        var existing: [String: BrowserLogin] = [:]
        for login in index.logins where login.profile == profile { existing[key(login.origin, login.username)] = login }
        var plan: [String: (login: BrowserLogin, password: String, isNew: Bool)] = [:]
        for row in rows {
            let found = existing[key(row.origin, row.username)]
            let login = found ?? plan[key(row.origin, row.username)]?.login ?? BrowserLogin(profile: profile, origin: row.origin, username: row.username)
            plan[key(row.origin, row.username)] = (login, row.password, found == nil)
        }
        let writes = plan.values.map {
            BrowserLoginWrite(id: $0.login.id, profile: profile, origin: $0.login.origin.key, password: $0.password, label: Self.label($0.login))
        }
        let kept = await secrets.setAll(writes)
        var said = Imported()
        var added: [BrowserLogin] = []
        for entry in plan.values {
            guard kept.contains(entry.login.id) else {
                said.failed += 1
                continue
            }
            known[entry.login.id] = entry.password
            if entry.isNew {
                added.append(entry.login)
            } else {
                said.updated += 1
            }
        }
        guard !added.isEmpty else { return said }
        index.logins += added
        guard write() else {
            let ids = Set(added.map(\.id))
            index.logins.removeAll { ids.contains($0.id) }
            for id in ids { known[id] = nil }
            await secrets.removeAll(added.map { ($0.id, profile) })
            said.failed += added.count
            said.indexFailed = true
            return said
        }
        said.added = added.count
        return said
    }

    // MARK: The index's file

    private static func label(_ login: BrowserLogin) -> String { "Overterm browser: \(login.origin.shown)" }

    /// 0600 from the start — a file of its own, renamed over the old —
    /// written whole; no password is ever in it. False when it couldn't be.
    private func write() -> Bool {
        guard let file else { return true }
        guard let data = try? JSONEncoder.loginIndex.encode(index) else { return false }
        let folder = file.deletingLastPathComponent()
        let temporary = folder.appendingPathComponent(".\(file.lastPathComponent).\(UUID().uuidString)")
        guard (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil,
            FileManager.default.createFile(atPath: temporary.path, contents: data, attributes: [.posixPermissions: 0o600])
        else { return false }
        guard rename(temporary.path, file.path) == 0 else {
            try? FileManager.default.removeItem(at: temporary)
            return false
        }
        return true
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
/// browser's and the profile's, its account the login's id.
///
/// Where it lands depends on the build's signature. Signed with a real
/// identity and a keychain group, an item goes to the data-protection
/// keychain, this device only, behind user presence
/// (`kSecAttrAccessControl`: `.userPresence`, when unlocked). Overterm's
/// release builds are ad-hoc signed with no entitlements, so today every
/// item goes to the login keychain, as Safari's older items did: there the
/// accessibility class isn't enforced, the items are backed up with the
/// keychain (Time Machine), and any program can ask macOS for one — the
/// person is asked to Allow it. A `SecAccess` naming Overterm alone would
/// narrow that, but its API (`SecAccessCreate`,
/// `SecTrustedApplicationCreateFromPath`) is deprecated and an ad-hoc
/// signature changes with every build, so it isn't used.
@MainActor
package final class BrowserKeychainLoginSecrets: BrowserLoginSecrets {
    package let servicePrefix: String

    package init(servicePrefix: String = "\(AppEnvironment.bundleIdentifier).browser-logins") { self.servicePrefix = servicePrefix }

    package func service(profile: String) -> String { "\(servicePrefix).\(profile)" }

    nonisolated private static func query(_ prefix: String, _ id: UUID, _ profile: String, dataProtection: Bool) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "\(prefix).\(profile)", kSecAttrAccount as String: id.uuidString,
        ]
        if dataProtection { query[kSecUseDataProtectionKeychain as String] = true }
        return query
    }

    package func secret(id: UUID, profile: String) -> BrowserLoginSecret? {
        for dataProtection in [true, false] {
            var query = Self.query(servicePrefix, id, profile, dataProtection: dataProtection)
            query[kSecReturnData as String] = true
            query[kSecReturnAttributes as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: CFTypeRef?
            guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let item = result as? [String: Any],
                let data = item[kSecValueData as String] as? Data, let password = String(data: data, encoding: .utf8)
            else { continue }
            let origin = (item[kSecAttrGeneric as String] as? Data).flatMap { String(data: $0, encoding: .utf8) }
            return BrowserLoginSecret(password: password, origin: origin)
        }
        return nil
    }

    package func set(_ password: String, origin: String?, id: UUID, profile: String, label: String) -> Bool {
        Self.write(servicePrefix, password, origin: origin, id: id, profile: profile, label: label)
    }

    nonisolated private static func write(_ prefix: String, _ password: String, origin: String?, id: UUID, profile: String, label: String) -> Bool {
        // Kept already: changed in place, so a failed write never loses the old one.
        var changes: [String: Any] = [kSecValueData as String: Data(password.utf8), kSecAttrLabel as String: label]
        if let origin { changes[kSecAttrGeneric as String] = Data(origin.utf8) }
        for dataProtection in [true, false] where SecItemUpdate(query(prefix, id, profile, dataProtection: dataProtection) as CFDictionary, changes as CFDictionary) == errSecSuccess {
            return true
        }
        for dataProtection in [true, false] {
            var item = query(prefix, id, profile, dataProtection: dataProtection)
            item[kSecValueData as String] = Data(password.utf8)
            item[kSecAttrLabel as String] = label
            item[kSecAttrSynchronizable as String] = false
            if let origin { item[kSecAttrGeneric as String] = Data(origin.utf8) }
            if dataProtection, let presence = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, .userPresence, nil) {
                item[kSecAttrAccessControl as String] = presence
            } else {
                // The login keychain doesn't enforce it; said for the record.
                item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            }
            let status = SecItemAdd(item as CFDictionary, nil)
            if status == errSecSuccess { return true }
            // An unsigned or ad-hoc build has no keychain group: the login keychain.
            if dataProtection, status == errSecMissingEntitlement || status == errSecNotAvailable { continue }
            return false
        }
        return false
    }

    package func remove(id: UUID, profile: String) { Self.delete(servicePrefix, id: id, profile: profile) }

    nonisolated private static func delete(_ prefix: String, id: UUID, profile: String) {
        for dataProtection in [true, false] { SecItemDelete(query(prefix, id, profile, dataProtection: dataProtection) as CFDictionary) }
    }

    package func setAll(_ writes: [BrowserLoginWrite]) async -> Set<UUID> {
        let prefix = servicePrefix
        return await Task.detached(priority: .userInitiated) {
            var kept = Set<UUID>()
            for item in writes
            where Self.write(prefix, item.password, origin: item.origin, id: item.id, profile: item.profile, label: item.label) {
                kept.insert(item.id)
            }
            return kept
        }.value
    }

    package func removeAll(_ items: [(id: UUID, profile: String)]) async {
        let prefix = servicePrefix
        let list = items.map { ($0.id, $0.profile) }
        await Task.detached(priority: .userInitiated) {
            for (id, profile) in list { Self.delete(prefix, id: id, profile: profile) }
        }.value
    }
}

/// For isolated runs and tests: nothing reaches the user's keychain.
@MainActor
package final class BrowserMemoryLoginSecrets: BrowserLoginSecrets {
    package private(set) var saved: [String: BrowserLoginSecret] = [:]

    package init() {}

    private func key(_ id: UUID, _ profile: String) -> String { "\(profile)/\(id.uuidString)" }
    package func secret(id: UUID, profile: String) -> BrowserLoginSecret? { saved[key(id, profile)] }
    package func set(_ password: String, origin: String?, id: UUID, profile: String, label: String) -> Bool {
        saved[key(id, profile)] = BrowserLoginSecret(password: password, origin: origin)
        return true
    }
    package func remove(id: UUID, profile: String) { saved[key(id, profile)] = nil }
    package func setAll(_ writes: [BrowserLoginWrite]) async -> Set<UUID> {
        Set(writes.filter { set($0.password, origin: $0.origin, id: $0.id, profile: $0.profile, label: $0.label) }.map(\.id))
    }
    package func removeAll(_ items: [(id: UUID, profile: String)]) async { for item in items { remove(id: item.id, profile: item.profile) } }
}
