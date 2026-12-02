import AppKit
import UniformTypeIdentifiers

/// Export List as CSV… (CON-G2): the list of the page on screen — Docker's,
/// Kubernetes' or Activity's — through the shared table's export
/// (`ResourceListExport`), and the one way any of them writes its file.
extension TerminalWindowController {
    /// The shown page's list export, if the page on screen has one.
    package var shownListExport: ResourceListExport? {
        switch store.showingOverlay {
        case .docker: dockerPage.section == .containers ? dockerPage.listExport : nil
        case .kubernetes: kubernetesPage.listExport
        case .activity: activityPage.listExport
        default: nil
        }
    }

    /// File ▸ Export List as CSV…: the page on screen's list.
    @objc package func exportShownList(_ sender: Any?) {
        shownListExport?.exportCSV()
    }

    package var canExportShownList: Bool { shownListExport.map { $0.unavailable() == nil } ?? false }

    /// A file a page made (a list as CSV), where the user says. An isolated
    /// run shows no panel: it writes into its own folder
    /// (`kubernetesExportFolder`, every page's), where the scenario reads
    /// it. A write that fails is said — an alert on the window, and
    /// `problem`, which a scenario checks — never a place picked and no
    /// file; a written one says nil.
    package func saveListFile(_ name: String, _ text: String, problem: @escaping (String?) -> Void) {
        if AppEnvironment.isIsolated {
            let folder = Self.kubernetesExportFolder
            writeListFile(text, to: folder.appendingPathComponent(name), alert: false, problem: problem) {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            }
            return
        }
        guard let window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = name
        panel.allowedContentTypes = [UTType(filenameExtension: (name as NSString).pathExtension) ?? .plainText]
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            self?.writeListFile(text, to: url, alert: true, problem: problem)
        }
    }

    private func writeListFile(_ text: String, to url: URL, alert: Bool, problem: (String?) -> Void, before: () throws -> Void = {}) {
        do {
            try before()
            try text.write(to: url, atomically: true, encoding: .utf8)
            problem(nil)
        } catch {
            problem(error.localizedDescription)
            if alert, let window { NSAlert(error: error).beginSheetModal(for: window) }
        }
    }
}
