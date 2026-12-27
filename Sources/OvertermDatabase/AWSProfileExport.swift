import Foundation

/// An AWS profile with no key in `~/.aws/credentials` — SSO, a
/// `credential_process`, a role — resolved by the user's own AWS CLI
/// (DB-G10): `aws configure export-credentials --profile <name>`, a bounded
/// child (`Git.run`, 30 s), its answer kept in memory only, until it
/// expires; never on disk, never in a log. An isolated run or a unit test
/// never runs it.
extension AWSProfile {
    private static let exported = ExportedAWSCredentials()

    /// The CLI's places: a GUI app's PATH has no Homebrew.
    package static func cliCandidates() -> [String] {
        ["/opt/homebrew/bin/aws", "/usr/local/bin/aws", "/usr/bin/aws", "/usr/local/aws-cli/aws"]
    }

    /// Credentials the CLI gave for `name`, while they hold.
    package static func cached(_ name: String, now: Date = Date()) -> Credentials? {
        exported.get(name.isEmpty ? "default" : name, now: now)
    }

    /// Makes sure `load(name)` answers: from the file, a cached export, or
    /// a new one; throws, in the user's words, when none can.
    package static func prepare(_ name: String, home: URL = FileManager.default.homeDirectoryForCurrentUser) async throws {
        guard !name.isEmpty, load(name, home: home) == nil else { return }
        guard !AppEnvironment.isIsolated, !AppEnvironment.isUnitTest else {
            throw DatabaseError.failed("No access key for the AWS profile “\(name)” in ~/.aws/credentials — a test run doesn't ask the AWS CLI.")
        }
        guard let cli = cliCandidates().first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
            throw DatabaseError.failed(
                "The AWS profile “\(name)” has no access key in ~/.aws/credentials, and the AWS CLI isn't installed to resolve it (SSO, credential_process).")
        }
        let output: String
        do {
            output = try await Git.run(
                URL(fileURLWithPath: cli), ["configure", "export-credentials", "--profile", name, "--format", "process"], in: home, timeout: 30)
        } catch let error as GitError {
            let said = error.stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            throw DatabaseError.failed(
                "The AWS CLI couldn't give credentials for “\(name)”" + (said.isEmpty ? "." : ": \(said)") + " An SSO profile signs in with aws sso login.")
        }
        let config = ini((try? String(contentsOf: home.appendingPathComponent(".aws/config"), encoding: .utf8)) ?? "")
        let region = (config[name == "default" ? "default" : "profile \(name)"] ?? config[name])?["region"]
        guard let parsed = parseExport(output, region: region) else {
            throw DatabaseError.failed("The AWS CLI's answer for “\(name)” had no access key.")
        }
        exported.set(name, parsed.0, expires: parsed.1)
    }

    /// `export-credentials --format process`'s JSON: the key, its secret,
    /// the session token and when it expires. Pure.
    package static func parseExport(_ text: String, region: String?) -> (Credentials, Date?)? {
        guard let data = text.data(using: .utf8), let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
            let key = object["AccessKeyId"] as? String, !key.isEmpty, let secret = object["SecretAccessKey"] as? String, !secret.isEmpty
        else { return nil }
        let expires = (object["Expiration"] as? String).flatMap { ISO8601DateFormatter().date(from: $0) }
        return (Credentials(accessKey: key, secretKey: secret, sessionToken: object["SessionToken"] as? String, region: region), expires)
    }

    /// The profiles `~/.aws/config` names (`[profile x]`, `[default]`):
    /// SSO ones are only there. Pure.
    package static func configProfiles(_ config: [String: [String: String]]) -> [String] {
        config.keys.compactMap { section in
            if section == "default" { return section }
            return section.hasPrefix("profile ") ? String(section.dropFirst("profile ".count)).trimmingCharacters(in: .whitespaces) : nil
        }
    }
}

/// Exported credentials by profile, in memory, a minute short of their expiry.
private final class ExportedAWSCredentials: @unchecked Sendable {
    private let lock = NSLock()
    private var held: [String: (AWSProfile.Credentials, Date?)] = [:]

    func get(_ name: String, now: Date) -> AWSProfile.Credentials? {
        lock.lock()
        defer { lock.unlock() }
        guard let entry = held[name] else { return nil }
        if let expires = entry.1, expires.addingTimeInterval(-60) <= now {
            held[name] = nil
            return nil
        }
        return entry.0
    }

    func set(_ name: String, _ credentials: AWSProfile.Credentials, expires: Date?) {
        lock.lock()
        defer { lock.unlock() }
        held[name] = (credentials, expires)
    }
}
