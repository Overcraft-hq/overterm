import Foundation
import Security

/// A site's name and password, kept only when the person ticks Remember on
/// the password sheet (`BrowserAuthRequest`): a generic password item in
/// the login keychain, one per protocol, host, port and realm. Nothing else
/// of a password is kept: WebKit holds the one typed for this run only, and
/// no log, file or console line ever carries it. An isolated run or a unit
/// test keeps them in memory instead.
@MainActor
package protocol BrowserPasswordStore: AnyObject {
    func credential(for key: String) -> (user: String, password: String)?
    func save(user: String, password: String, for key: String)
    func remove(_ key: String)
}

@MainActor
package enum BrowserPasswords {
    /// The keychain, or memory in an isolated run.
    package static var store: BrowserPasswordStore = AppEnvironment.isIsolated ? BrowserMemoryPasswords() : BrowserKeychainPasswords()
}

@MainActor
package final class BrowserKeychainPasswords: BrowserPasswordStore {
    package static let service = "\(AppEnvironment.bundleIdentifier).browser-passwords"

    package init() {}

    private func match(_ key: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: Self.service, kSecAttrAccount as String: key]
    }

    package func credential(for key: String) -> (user: String, password: String)? {
        var query = match(key)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data,
            let saved = try? JSONDecoder().decode([String: String].self, from: data), let user = saved["user"], let password = saved["password"]
        else { return nil }
        return (user, password)
    }

    package func save(user: String, password: String, for key: String) {
        SecItemDelete(match(key) as CFDictionary)
        guard let data = try? JSONEncoder().encode(["user": user, "password": password]) else { return }
        var item = match(key)
        item[kSecValueData as String] = data
        item[kSecAttrLabel as String] = "Overterm browser: \(key)"
        SecItemAdd(item as CFDictionary, nil)
    }

    package func remove(_ key: String) { SecItemDelete(match(key) as CFDictionary) }
}

/// For isolated runs and tests: nothing reaches the user's keychain.
@MainActor
package final class BrowserMemoryPasswords: BrowserPasswordStore {
    package private(set) var saved: [String: (user: String, password: String)] = [:]

    package init() {}

    package func credential(for key: String) -> (user: String, password: String)? { saved[key] }
    package func save(user: String, password: String, for key: String) { saved[key] = (user, password) }
    package func remove(_ key: String) { saved[key] = nil }
}

/// The client certificates this run picked, by host and port: memory
/// only, the identity itself staying in the keychain.
@MainActor
package final class BrowserClientIdentities {
    package static let shared = BrowserClientIdentities()
    private var chosen: [BrowserTrust.Target: SecIdentity] = [:]

    package func identity(for target: BrowserTrust.Target) -> SecIdentity? { chosen[target] }
    package func choose(_ identity: SecIdentity, for target: BrowserTrust.Target) { chosen[target] = identity }
    /// Every choice forgotten (a scenario's own, between its checks).
    package func forgetAll() { chosen = [:] }

    /// What an isolated run offers in place of the keychain: a scenario's
    /// own identity, imported in memory. Never read outside one.
    package static var isolatedIdentities: [SecIdentity] = []

    /// The keychain's identities whose issuer the server names (all of
    /// them when it names none). In an isolated run only its stand-ins
    /// (`isolatedIdentities`): a scenario never reads the user's keychain.
    package static func available(issuers: [Data]?) -> [SecIdentity] {
        guard !AppEnvironment.isIsolated else { return isolatedIdentities }
        var query: [String: Any] = [
            kSecClass as String: kSecClassIdentity, kSecReturnRef as String: true, kSecMatchLimit as String: kSecMatchLimitAll,
        ]
        if let issuers, !issuers.isEmpty { query[kSecMatchIssuers as String] = issuers }
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let found = result as? [SecIdentity] else { return [] }
        return found
    }
}
