import Foundation

/// What Overterm keeps of Terraform roots, in its own folder, never the
/// repository (analysis 2.1, 5.1): the states a mark of the person's made
/// production — names only (a backend's type, bucket and key, a local
/// state's path), each with its mark — so a marked state is production in
/// every worktree and under every folder name while that mark stands; the
/// var files the person chose for a root's
/// plans, per checkout and root (stage 1d, "Missing variables"), by name;
/// and whether they took the plugin cache (4.13). One for the app.
@MainActor
package final class TerraformRootStore {
    package static let shared = TerraformRootStore(url: AppEnvironment.terraformRootsFile)

    private struct File: Codable {
        /// Before 2.0.2 `productionIdentities` held states seen production,
        /// most by a guess from their names and none saying why: not read,
        /// gone at the next save. A marked root's is kept again once read.
        var markedIdentities: [TerraformMarkedIdentity]? = nil
        /// By `key(checkout:root:)`: the var files' paths, relative to the root.
        var varFiles: [String: [String]]? = nil
        /// The plugin cache's offer, answered (4.13): nil until it was.
        var pluginCache: Bool? = nil
    }

    package let url: URL
    private var file: File?

    package init(url: URL) {
        self.url = url
    }

    private func load() -> File {
        if let file { return file }
        let read = UnreadableFile.read(File.self, from: url) ?? File()
        file = read
        return read
    }

    /// The states production by a mark that still stands in `settings`.
    package func productionIdentities(under settings: TerraformClassSettings) -> Set<TerraformStateIdentity> {
        let marked = load().markedIdentities ?? []
        guard !marked.isEmpty else { return [] }
        let standing = Set(marked.map(\.mark)).filter { $0.stands(in: settings) }
        return Set(marked.filter { standing.contains($0.mark) }.map(\.identity))
    }

    package var productionIdentities: Set<TerraformStateIdentity> { productionIdentities(under: .current) }

    package static func key(checkout: URL, root: String) -> String { checkout.standardizedFileURL.path + "\u{0}" + root }

    /// The var files chosen for a root's plans in a checkout.
    package func varFiles(checkout: URL, root: String) -> [String] { load().varFiles?[Self.key(checkout: checkout, root: root)] ?? [] }

    /// The var files a root can be planned with (TF-U4): its folder's own
    /// `.tfvars` and `.tfvars.json` — not the ones every run loads anyway,
    /// nothing outside it — by name, sorted. A listing of one folder.
    package nonisolated static func choosable(in folder: URL) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return TerraformPlanRun.offered(
            names.filter { name in
                var isFolder: ObjCBool = false
                return FileManager.default.fileExists(atPath: folder.appendingPathComponent(name).path, isDirectory: &isFolder) && !isFolder.boolValue
            })
    }

    package func setVarFiles(_ files: [String], checkout: URL, root: String) {
        var current = load()
        var all = current.varFiles ?? [:]
        let key = Self.key(checkout: checkout, root: root)
        let kept = files.filter(TerraformCommands.isVarFile)
        guard all[key] ?? [] != kept else { return }
        all[key] = kept.isEmpty ? nil : kept
        // Bounded: the oldest choices aren't worth more than a few KB.
        if all.count > 500, let drop = all.keys.sorted().first { all[drop] = nil }
        current.varFiles = all
        save(current)
    }

    /// The plugin cache's offer, as answered; nil when it never was.
    package var pluginCache: Bool? { load().pluginCache }

    package func setPluginCache(_ taken: Bool) {
        var current = load()
        current.pluginCache = taken
        save(current)
    }

    private func save(_ current: File) {
        file = current
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(current) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }

    /// Remembers what marks made production; written at once when one is
    /// new. Never evicted while its mark stands: a bound that dropped the
    /// oldest would lower a marked state (5.1, 5.13 rule 12). One whose
    /// mark is gone is dropped when something new is written. An S3-like
    /// store's that says no store (2.0.6 and older) holds for each store
    /// with that bucket and key, until the same mark is read with one: that
    /// takes its place. 2.0.6 reads the file, but knows an own store's
    /// state again only once it has read the marked root itself.
    package func rememberProduction(_ identities: [TerraformMarkedIdentity], under settings: TerraformClassSettings) {
        var current = load()
        let kept = current.markedIdentities ?? []
        var known = Set(kept)
        var all = kept
        for new in identities where !known.contains(new) {
            let any = new.identity.ofAnyStore
            if new.identity.backend == "s3" {
                if new.identity.server == nil {
                    // A worktree without an init yet says less than what is known by this mark.
                    if all.contains(where: { $0.mark == new.mark && $0.identity.server != nil && $0.identity.ofAnyStore == any }) { continue }
                } else {
                    all.removeAll {
                        $0.mark == new.mark && $0.identity.server == nil && $0.identity.product == any.product && $0.identity.backend == any.backend
                            && ($0.identity.location == any.location || $0.identity.location == new.identity.location)
                    }
                }
            }
            all.append(new)
            known.insert(new)
        }
        guard all != kept else { return }
        // One not understood just now is no mark taken off.
        current.markedIdentities = all.filter { !settings.notRead.isEmpty || $0.mark.stands(in: settings) }
        save(current)
    }

    package func rememberProduction(_ identities: [TerraformMarkedIdentity]) { rememberProduction(identities, under: .current) }
}
