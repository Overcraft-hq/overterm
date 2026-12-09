import CryptoKit
import Foundation
import Security

/// Where the domains' certificate authority is kept: its key and its
/// certificate together, in the login keychain — never a file. An isolated
/// run and a unit test keep it in memory (`MemoryDockerDomainKeys`).
@MainActor
package protocol DockerDomainKeyStore: AnyObject {
    func load() throws -> DockerDomainCA?
    func save(_ ca: DockerDomainCA) throws
    func remove() throws
}

package struct DockerDomainKeyError: LocalizedError, Equatable {
    package let status: OSStatus
    package let doing: String

    package var errorDescription: String? {
        let message = SecCopyErrorMessageString(status, nil) as String? ?? "status \(status)"
        return "The keychain wouldn't let Overterm \(doing): \(message)"
    }
}

/// The login keychain: one generic password item, "Overterm Docker domains
/// CA", whose data is the key and the certificate.
@MainActor
package final class KeychainDockerDomainKeys: DockerDomainKeyStore {
    package static let service = "\(AppEnvironment.bundleIdentifier).docker-domains"

    private struct Stored: Codable {
        var key: Data
        var certificate: Data
    }

    package init() {}

    private var match: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: Self.service, kSecAttrAccount as String: "ca"]
    }

    package func load() throws -> DockerDomainCA? {
        var query = match
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else { throw DockerDomainKeyError(status: status, doing: "read its certificate authority") }
        guard let stored = try? JSONDecoder().decode(Stored.self, from: data),
            let key = try? P256.Signing.PrivateKey(rawRepresentation: stored.key)
        else { return nil }
        return DockerDomainCA(key: key, certificate: stored.certificate)
    }

    package func save(_ ca: DockerDomainCA) throws {
        let data = try JSONEncoder().encode(Stored(key: ca.key.rawRepresentation, certificate: ca.certificate))
        let update = SecItemUpdate(match as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if update == errSecSuccess { return }
        guard update == errSecItemNotFound else { throw DockerDomainKeyError(status: update, doing: "keep its certificate authority") }
        var add = match
        add[kSecValueData as String] = data
        add[kSecAttrLabel as String] = "Overterm Docker domains CA"
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else { throw DockerDomainKeyError(status: status, doing: "keep its certificate authority") }
    }

    package func remove() throws {
        let status = SecItemDelete(match as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw DockerDomainKeyError(status: status, doing: "remove its certificate authority")
        }
    }
}

/// An isolated run's and a test's: nothing outlives the process.
@MainActor
package final class MemoryDockerDomainKeys: DockerDomainKeyStore {
    package private(set) var stored: DockerDomainCA?
    package init() {}
    package func load() throws -> DockerDomainCA? { stored }
    package func save(_ ca: DockerDomainCA) throws { stored = ca }
    package func remove() throws { stored = nil }
}

/// Whether macOS trusts the authority, and the person's own steps to change
/// that. Trusting is `SecTrustSettingsSetTrustSettings` in the user's
/// domain, which macOS asks the person's password for; nothing here trusts
/// silently. An isolated run and a test record instead
/// (`RecordingDockerDomainTrust`) — never the system's trust settings.
package protocol DockerDomainTrust: Sendable {
    func isTrusted(_ certificate: Data) async -> Bool
    /// Adds the certificate to the login keychain and trusts it for TLS in
    /// the user's domain. Nil, done; else what macOS said.
    func trust(_ certificate: Data) async -> String?
    /// Takes the trust and the keychain's copy away again.
    func untrust(_ certificate: Data) async -> String?
}

package struct SystemDockerDomainTrust: DockerDomainTrust {
    package init() {}

    package func isTrusted(_ certificate: Data) async -> Bool {
        await Self.run { Self.readTrust(certificate) }
    }

    package func trust(_ certificate: Data) async -> String? {
        await Self.run { Self.setTrust(certificate) }
    }

    package func untrust(_ certificate: Data) async -> String? {
        await Self.run { Self.removeTrust(certificate) }
    }

    /// Off the main thread: macOS's password sheet blocks the caller until
    /// it is answered. Built here, nonisolated, so the queue's block is no
    /// main actor's.
    private nonisolated static func run<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { continuation.resume(returning: work()) }
        }
    }

    private nonisolated static func readTrust(_ certificate: Data) -> Bool {
        guard let cert = SecCertificateCreateWithData(nil, certificate as CFData) else { return false }
        var settings: CFArray?
        return SecTrustSettingsCopyTrustSettings(cert, .user, &settings) == errSecSuccess
    }

    private nonisolated static func message(_ status: OSStatus) -> String {
        SecCopyErrorMessageString(status, nil) as String? ?? "status \(status)"
    }

    private nonisolated static func setTrust(_ certificate: Data) -> String? {
        guard let cert = SecCertificateCreateWithData(nil, certificate as CFData) else { return "The certificate couldn't be read." }
        let add: [String: Any] = [kSecClass as String: kSecClassCertificate, kSecValueRef as String: cert, kSecAttrLabel as String: DockerDomainCA.commonName]
        let added = SecItemAdd(add as CFDictionary, nil)
        guard added == errSecSuccess || added == errSecDuplicateItem else { return message(added) }
        // Trusted as a root for TLS servers only.
        let policy = SecPolicyCreateSSL(true, nil)
        let settings: [[String: Any]] = [
            [kSecTrustSettingsPolicy as String: policy, kSecTrustSettingsResult as String: SecTrustSettingsResult.trustRoot.rawValue]
        ]
        let status = SecTrustSettingsSetTrustSettings(cert, .user, settings as CFArray)
        return status == errSecSuccess ? nil : message(status)
    }

    private nonisolated static func removeTrust(_ certificate: Data) -> String? {
        guard let cert = SecCertificateCreateWithData(nil, certificate as CFData) else { return nil }
        let removed = SecTrustSettingsRemoveTrustSettings(cert, .user)
        guard removed == errSecSuccess || removed == errSecItemNotFound || removed == errSecNoTrustSettings else { return message(removed) }
        let deleted = SecItemDelete([kSecClass as String: kSecClassCertificate, kSecValueRef as String: cert] as CFDictionary)
        guard deleted == errSecSuccess || deleted == errSecItemNotFound else { return message(deleted) }
        return nil
    }
}

/// A test's and an isolated run's trust: what was asked, in memory.
package final class RecordingDockerDomainTrust: DockerDomainTrust, @unchecked Sendable {
    private let lock = NSLock()
    private var trusted: Set<Data> = []
    private var calls: [String] = []

    package init() {}

    package var asked: [String] { lock.withLock { calls } }

    package func isTrusted(_ certificate: Data) async -> Bool { lock.withLock { trusted.contains(certificate) } }

    package func trust(_ certificate: Data) async -> String? {
        lock.withLock {
            calls.append("trust")
            trusted.insert(certificate)
        }
        return nil
    }

    package func untrust(_ certificate: Data) async -> String? {
        lock.withLock {
            calls.append("untrust")
            trusted.remove(certificate)
        }
        return nil
    }
}
