import Foundation

/// Disk's hooks into the shell under it (`FeatureHooks`): its keys for
/// Help ▸ Keys Here, Overterm's own folders as a Tools source, and its
/// agents' `disk_` reads, offered last (design 8.2).
package enum DiskFeature {
    package static func install() {
        KeySheet.pageKeysStorage.append(KeySheet.PageKeys(page: "Disk") { KeySheet.groups(of: DiskKey.self) })
        DiskSource.storage.append(overtermSource)
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { DiskMCP.handles($0) }, enabled: { $0.diskAgentAccess },
                unavailable: "Disk use isn't available to agents — Settings ▸ Disk.",
                tools: { DiskMCP.tools }, instructions: { _ in DiskMCP.instructions },
                call: { name, arguments, context in try await DiskMCP.call(name, arguments, pane: context.pane) },
                said: { DiskMCP.scrubbed($0.localizedDescription) }))
    }

    /// Overterm's own support folder, a row a folder in it: Reveal only —
    /// what is there is the app's state (sessions, layouts, scans), and
    /// stage 2 removes nothing stages 0–1 didn't.
    package static let overtermSource = DiskSource(
        id: "overterm", name: "Overterm", roots: { [AppEnvironment.supportDirectory.path] },
        isAvailable: { FileManager.default.fileExists(atPath: AppEnvironment.supportDirectory.path) },
        read: { rows(in: AppEnvironment.supportDirectory.path) })

    /// The support folder's folders, each sized by the census, largest first. Blocking.
    package static func rows(in support: String) -> [DiskSourceRow] {
        let fileManager = FileManager.default
        guard let names = try? fileManager.contentsOfDirectory(atPath: support) else { return [] }
        var rows: [DiskSourceRow] = []
        for name in names.sorted().prefix(64) where !name.hasPrefix(".") {
            let path = (support as NSString).appendingPathComponent(name)
            var isFolder: ObjCBool = false
            guard fileManager.fileExists(atPath: path, isDirectory: &isFolder), isFolder.boolValue else { continue }
            let size = DiskCensus.sized([path], key: "overterm:" + name, seconds: 30)
            rows.append(
                DiskSourceRow(
                    id: name, name: "Overterm: \(name)", bytes: size?.bytes, partial: size?.partial ?? false, note: "Overterm's own — the app's state", path: path,
                    why: "Nothing to do here: Overterm's own state — Reveal it in Finder"))
        }
        return rows.sorted { ($0.bytes ?? 0) > ($1.bytes ?? 0) }
    }
}
