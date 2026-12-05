import Foundation

/// Which transcript each tab's Claude is writing (FLOW-G7): two Claude
/// tabs in one folder each show their own conversation, never both the
/// folder's newest one.
///
/// A Claude whose conversation is known — the id its pane's session file
/// names (`Tab.paneResumes`, read off `ClaudeProcessSession`), else the one
/// its `--resume` picked back up — reads that conversation's transcript.
/// One whose conversation isn't known reads the folder's newest transcript
/// no other Claude there claims, only when it is the folder's one such
/// Claude: with two unknown ones in a folder neither can be told from the
/// other, and each is left without a transcript rather than given the
/// other's.
package enum ClaudeTranscriptPairing {
    package struct Claude: Equatable, Sendable {
        package let tab: UUID
        package let folder: String
        /// Its conversation's id, when known.
        package let session: String?

        package init(tab: UUID, folder: String, session: String?) {
            self.tab = tab
            self.folder = folder
            self.session = session
        }
    }

    /// Each Claude's transcript. `transcripts`: a folder's, newest first
    /// (`ClaudeUsageReader.sessions(for:)`); `transcript`: a conversation's
    /// in a folder, when written (`ClaudeUsageReader.transcript(session:in:)`).
    /// Pure over those two.
    package static func pair(
        _ claudes: [Claude], transcripts: (String) -> [URL] = ClaudeUsageReader.sessions(for:),
        transcript: (String, String) -> URL? = { ClaudeUsageReader.transcript(session: $0, in: $1) }
    ) -> [UUID: URL] {
        var result: [UUID: URL] = [:]
        var byFolder: [String: [Claude]] = [:]
        var order: [String] = []
        for claude in claudes {
            let folder = URL(fileURLWithPath: claude.folder).standardizedFileURL.path
            if byFolder[folder] == nil { order.append(folder) }
            byFolder[folder, default: []].append(claude)
        }
        for folder in order {
            let here = byFolder[folder] ?? []
            var claimed = Set<String>()
            for claude in here {
                guard let session = claude.session else { continue }
                claimed.insert(session)
                if let file = transcript(session, folder) { result[claude.tab] = file }
            }
            let unknown = here.filter { $0.session == nil }
            guard unknown.count == 1, let claude = unknown.first else { continue }
            let newest = transcripts(folder).first { !claimed.contains($0.deletingPathExtension().lastPathComponent) }
            if let newest { result[claude.tab] = newest }
        }
        return result
    }
}
