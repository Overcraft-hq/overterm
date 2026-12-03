import Foundation

/// Docs on a resource or data source type (TF-N7): its provider's own
/// schema, read only when asked — `terraform providers schema -json` in the
/// type's root, through `TerraformEditorModel.run` with validate's
/// environment (no credential, a scratch HOME) — and only where the root's
/// providers may start (`TerraformMCP.providersRefusal`: a committed,
/// unchanged lock file, every provider installed; never an init). Kept in
/// memory, never on disk: `maxRoots` roots, `maxBytes` in all, the least
/// recently used dropped first, each read again when the lock file
/// changes; a failure kept a minute, so a second press doesn't start the
/// providers again at once. The registry's page is a link the person
/// opens, never fetched here.
@MainActor
package final class TerraformSchemaDocs {
    package static let shared = TerraformSchemaDocs()

    package nonisolated static let maxRoots = 3
    /// The schema's JSON is read up to this: a large provider's (AWS's)
    /// runs to tens of megabytes.
    package nonisolated static let outputLimit = 256 << 20
    package nonisolated static let timeout: TimeInterval = 120
    package nonisolated static let failureAge: TimeInterval = 60
    /// Failures kept at most, the oldest dropped first.
    package nonisolated static let maxFailures = 16

    /// What a press is answered with.
    package struct Answer: Equatable, Sendable {
        package var doc: TerraformSchemaDoc
        /// The provider's version the lock file pins, if it says.
        package var version: String?
        package var registryURL: URL? { doc.registryURL(version: version) }
    }

    package enum Failure: Error, Equatable, CustomStringConvertible {
        /// The providers may not start here: why.
        case refused(String)
        /// No provider of the root's describes the type.
        case unknown(String)
        case failed(String)

        package var description: String {
            switch self {
            case .refused(let why): "Docs need the root's providers, which don't start here: \(why). Run terraform init yourself."
            case .unknown(let type): "No provider of this root describes \(type)."
            case .failed(let why): why
            }
        }
    }

    private struct Entry {
        var lock: String
        var schemas: TerraformProviderSchemas
        var versions: [String: String]
        var bytes: Int
        var used: Date
    }

    private var entries: [String: Entry] = [:]
    private var failures: [String: (at: Date, lock: String, failure: Failure)] = [:]
    private var reading: [String: Task<Result<Entry, Failure>, Never>] = [:]
    package var now: () -> Date = Date.init
    /// What is kept in all, the schemas' sizes as counted; a test's smaller.
    package var maxBytes = 48 << 20
    /// The schema's reader: the providers' run; a test's stand-in.
    package var read: @Sendable (_ root: URL) async -> Result<Data, Failure> = TerraformSchemaDocs.runSchema
    /// Why the root's providers may not start, or nil; a test's stand-in.
    package var refusal: @Sendable (_ root: URL, _ checkout: URL) async -> String? = { root, checkout in
        await TerraformMCP.providersRefusal(root: root, checkout: checkout)
    }

    package init() {}

    /// The roots read, for the tests: their paths.
    package var cachedRoots: [String] { entries.keys.sorted() }
    /// The failures kept, for the tests.
    package var keptFailures: Int { failures.count }

    /// The type's docs in `root` (a folder of `checkout`).
    package func doc(_ kind: TerraformSchemaDoc.Kind, _ type: String, root: URL, checkout: URL) async -> Result<Answer, Failure> {
        let key = root.standardizedFileURL.path
        let lock = Self.lockText(root)
        // A read joins only one of the same lock file: another's versions aren't this one's.
        let readKey = key + "\u{0}" + lock
        failures = failures.filter { now().timeIntervalSince($0.value.at) < Self.failureAge }
        let entry: Entry
        if let kept = entries[key], kept.lock == lock {
            entry = kept
        } else if let failed = failures[key], failed.lock == lock, now().timeIntervalSince(failed.at) < Self.failureAge {
            return .failure(failed.failure)
        } else {
            let task: Task<Result<Entry, Failure>, Never>
            if let going = reading[readKey] {
                task = going
            } else {
                let read = read
                let refusal = refusal
                task = Task { await Self.load(root: root, checkout: checkout, lock: lock, read: read, refusal: refusal) }
                reading[readKey] = task
            }
            let result = await task.value
            if reading[readKey] == task { reading[readKey] = nil }
            switch result {
            case .failure(let failure):
                failures[key] = (now(), lock, failure)
                while failures.count > Self.maxFailures, let oldest = failures.min(by: { $0.value.at < $1.value.at })?.key { failures[oldest] = nil }
                return .failure(failure)
            case .success(let read):
                failures[key] = nil
                entry = read
                // One larger than the whole bound answers this press and is not kept.
                if read.bytes <= maxBytes {
                    entries[key] = read
                    trim(keeping: key)
                } else {
                    entries[key] = nil
                }
            }
        }
        entries[key]?.used = now()
        guard let doc = entry.schemas.doc(kind, type) else { return .failure(.unknown(type)) }
        return .success(Answer(doc: doc, version: entry.versions[doc.provider.lowercased()]))
    }

    /// Drops what was read: a test's start.
    package func forget() {
        entries = [:]
        failures = [:]
    }

    private func trim(keeping key: String) {
        while entries.count > Self.maxRoots || (entries.count > 1 && entries.values.reduce(0, { $0 + $1.bytes }) > maxBytes) {
            guard let oldest = entries.filter({ $0.key != key }).min(by: { $0.value.used < $1.value.used })?.key else { break }
            entries[oldest] = nil
        }
    }

    private nonisolated static func lockText(_ root: URL) -> String {
        (try? String(contentsOf: root.appendingPathComponent(".terraform.lock.hcl"), encoding: .utf8)) ?? ""
    }

    private nonisolated static func load(
        root: URL, checkout: URL, lock: String, read: @Sendable (URL) async -> Result<Data, Failure>,
        refusal: @Sendable (URL, URL) async -> String?
    ) async -> Result<Entry, Failure> {
        if let why = await refusal(root, checkout) { return .failure(.refused(why)) }
        switch await read(root) {
        case .failure(let failure): return .failure(failure)
        case .success(let data):
            let decoded: Result<TerraformProviderSchemas, Failure> = await TerraformPanelModel.blocking {
                do { return .success(try TerraformProviderSchemas.decode(data)) } catch { return .failure(.failed("\(error)")) }
            }
            switch decoded {
            case .failure(let failure): return .failure(failure)
            case .success(let schemas):
                let versions = Dictionary(
                    TerraformLockFile.versions(in: lock).map { ($0.address.lowercased(), $0.version) }, uniquingKeysWith: { first, _ in first })
                return .success(Entry(lock: lock, schemas: schemas, versions: versions, bytes: schemas.approximateBytes, used: Date()))
            }
        }
    }

    /// `providers schema -json` in the root, validate's environment.
    package nonisolated static func runSchema(_ root: URL) async -> Result<Data, Failure> {
        switch await TerraformEditorModel.run(TerraformCommands.providersSchema, purpose: .validate, in: root, limit: outputLimit, timeout: timeout) {
        case .failure(let failure): return .failure(.failed(failure.description))
        case .success(let run):
            if run.timedOut { return .failure(.failed("terraform providers schema took longer than \(Int(timeout)) s")) }
            if run.truncated { return .failure(.failed("the providers' schema is larger than \(outputLimit >> 20) MB")) }
            guard run.status == 0 else {
                return .failure(.failed("terraform providers schema failed: \(TerraformEditorModel.firstError(run.stderr) ?? "exit \(run.status)")"))
            }
            return .success(run.stdout)
        }
    }

    /// The block the caret is in, when it is a `resource` or `data` block
    /// with a type: what Docs is about. Pure.
    package nonisolated static func target(at index: Int, in text: String) -> (kind: TerraformSchemaDoc.Kind, type: String)? {
        for block in TerraformBlocks.scan(text).blocks where NSLocationInRange(index, block.range) || index == NSMaxRange(block.range) {
            guard let type = block.labels.first, !type.isEmpty else { return nil }
            switch block.type {
            case "resource": return (.resource, type)
            case "data": return (.dataSource, type)
            default: return nil
            }
        }
        return nil
    }
}
