import AppKit

/// A root's Lint in the editor (TF-N2): its last scan's findings marked on
/// the lines they name, each under its scanner's name, beside validate's
/// and the test run's marks; over the text as saved (an edited buffer keeps
/// none, as validate's), and never from a scan older than the file.
extension EditorViewController {
    package static let terraformLintSources: Set<String> = Set(TerraformScanner.allCases.map(\.rawValue))

    package func observeTerraformLintDiagnostics() {
        // Delivered on the main queue: the editor is reached there only.
        nonisolated(unsafe) weak var editor = self
        NotificationCenter.default.addObserver(forName: .terraformScanDiagnostics, object: nil, queue: .main) { note in
            let files = Set(note.userInfo?["files"] as? [String] ?? [])
            MainActor.assumeIsolated {
                guard let self = editor else { return }
                for buffer in self.buffers {
                    guard let url = buffer.url, files.contains(url.standardizedFileURL.path) else { continue }
                    self.applyTerraformLintDiagnostics(buffer)
                }
            }
        }
    }

    /// Lays the last scans' findings of `buffer`'s file over it, in place of
    /// the ones before.
    package func applyTerraformLintDiagnostics(_ buffer: EditorBuffer) {
        guard let url = buffer.url, buffer.terraform != nil || TerraformEditorModel.isTerraform(url) else { return }
        var kept = buffer.terraformDiagnostics.filter { !Self.terraformLintSources.contains($0.source ?? "") }
        // Over the text the scan read: not while the file changed on disk and isn't reloaded yet.
        if !buffer.document.isDirty, !buffer.document.changedOnDisk {
            let text = buffer.storage.string as NSString
            kept += TerraformScanResults.shared.findings(for: url).compactMap { finding in
                guard let line = finding.line else { return nil }
                return EditorDiagnostic(
                    range: Self.lintRange(finding, line: line, in: text), severity: Self.lintSeverity(finding.severity),
                    message: "\(finding.rule): \(finding.message)", source: finding.tool.rawValue)
            }
        }
        guard kept != buffer.terraformDiagnostics else { return }
        buffer.terraformDiagnostics = kept
        if buffer === active {
            textView.diagnostics = buffer.diagnostics
            updateProblemLines()
            updateStatus()
        }
    }

    /// The finding's columns where its scanner gave them (tflint's), else its first line.
    package static func lintRange(_ finding: TerraformFinding, line: Int, in text: NSString) -> NSRange {
        let start = TerraformDiagnostic.Position(line: line, column: finding.column ?? 1, byte: 0)
        let end =
            finding.column != nil && finding.endLine == line
            ? finding.endColumn.map { TerraformDiagnostic.Position(line: line, column: $0, byte: 0) }
            : TerraformDiagnostic.Position(line: line, column: 100_000, byte: 0)
        return TerraformValidation.range(from: start, to: end, in: text)
    }

    package static func lintSeverity(_ severity: TerraformFinding.Severity) -> EditorDiagnostic.Severity {
        switch severity {
        case .error: .error
        case .warning: .warning
        case .info: .info
        }
    }
}
