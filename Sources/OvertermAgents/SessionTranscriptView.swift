import SwiftUI

/// The session shown in the right slot (AGT-N5): its transcript, read only,
/// read when it is opened and again on Reload — never while nothing shows it.
@MainActor
package final class SessionTranscriptModel: ObservableObject {
    package init() {}

    @Published package private(set) var session: AgentSession?
    @Published package private(set) var transcript: AgentTranscript?
    @Published package private(set) var loading = false
    /// Why there is no transcript to show, in a sentence.
    @Published package private(set) var unavailable: String?
    private var reading: Task<Void, Never>?

    /// Shows `session`, its file read off the main thread.
    package func open(_ session: AgentSession) {
        self.session = session
        transcript = nil
        unavailable = nil
        reload()
    }

    package func reload() {
        guard let session else { return }
        reading?.cancel()
        loading = true
        reading = Task { [weak self] in
            let read = await Task.detached(priority: .userInitiated) { Self.read(session) }.value
            guard !Task.isCancelled, let self, self.session == session else { return }
            self.loading = false
            switch read {
            case .success(let transcript): self.transcript = transcript
            case .failure(let reason): self.unavailable = reason.text
            }
        }
    }

    package struct Unavailable: Error, Sendable {
        package let text: String
    }

    /// What `session`'s file says, or why nothing does. Blocking.
    package nonisolated static func read(_ session: AgentSession) -> Result<AgentTranscript, Unavailable> {
        switch session.agent {
        case .claude, .codex:
            guard let file = session.file, let transcript = AgentTranscript.read(file, agent: session.agent) else {
                return .failure(Unavailable(text: "Its file can't be read."))
            }
            return .success(transcript)
        case .opencode, .pi, .gemini:
            return .failure(Unavailable(text: "\(session.agent.name)'s conversations aren't read here: only its title and last prompt."))
        }
    }
}

/// The transcript in the right slot: who said what, newest at the bottom,
/// with Resume and Resume in New Tab.
package struct SessionTranscriptView: View {
    @ObservedObject package var model: SessionTranscriptModel
    @ObservedObject package var theme: ChromeTheme
    package let resume: (AgentSession) -> Void
    package let resumeInNewTab: (AgentSession) -> Void

    package init(
        model: SessionTranscriptModel, theme: ChromeTheme, resume: @escaping (AgentSession) -> Void,
        resumeInNewTab: @escaping (AgentSession) -> Void
    ) {
        self.model = model
        self.theme = theme
        self.resume = resume
        self.resumeInNewTab = resumeInNewTab
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let session = model.session {
                header(session)
                Divider()
                content(session)
            } else {
                Text("Pick a session in the Sessions panel.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .padding(12)
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func header(_ session: AgentSession) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: session.agent.symbol).foregroundStyle(theme.dimText)
                Text(verbatim: (session.title ?? session.lastPrompt ?? session.id).replacingOccurrences(of: "\n", with: " "))
                    .font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text).lineLimit(2)
            }
            HStack(spacing: 4) {
                Text(verbatim: "\(session.agent.name) · \((session.directory as NSString).abbreviatingWithTildeInPath)")
                    .lineLimit(1).truncationMode(.middle)
                Text("·")
                Text(session.updated, format: .relative(presentation: .named))
            }
            .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            HStack(spacing: 8) {
                Button("Resume") { resume(session) }.accessibilityIdentifier("sessions.transcript.resume")
                Button("Resume in New Tab") { resumeInNewTab(session) }.accessibilityIdentifier("sessions.transcript.resumeNew")
                Spacer()
                if model.loading { ProgressView().controlSize(.mini) }
                Button {
                    model.reload()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }.buttonStyle(.borderless).help("Read it again")
            }
            .controlSize(.small)
        }
        .padding(12)
    }

    @ViewBuilder private func content(_ session: AgentSession) -> some View {
        if let unavailable = model.unavailable {
            Text(verbatim: unavailable).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                .accessibilityIdentifier("sessions.transcript.unavailable")
            Spacer()
        } else if let transcript = model.transcript {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        if transcript.truncated {
                            Text("Earlier turns left out: only the end of the conversation is read.")
                                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                        }
                        ForEach(transcript.entries) { entry in
                            row(entry, agent: session.agent).id(entry.id)
                        }
                    }
                    .padding(12)
                    .textSelection(.enabled)
                }
                .onAppear { transcript.entries.last.map { proxy.scrollTo($0.id, anchor: .bottom) } }
                .onChange(of: transcript.entries.count) { _, _ in transcript.entries.last.map { proxy.scrollTo($0.id, anchor: .bottom) } }
            }
        } else {
            Spacer()
        }
    }

    private func row(_ entry: TranscriptEntry, agent: Agent) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            switch entry.role {
            case .you:
                Text("You").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.dimText)
                Text(verbatim: entry.text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text)
                    .padding(8).frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.hover))
            case .agent:
                Text(verbatim: agent.name).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.dimText)
                Text(verbatim: entry.text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text)
            case .tool:
                Label {
                    Text(verbatim: entry.text).lineLimit(1).truncationMode(.tail)
                } icon: {
                    Image(systemName: "wrench.and.screwdriver")
                }
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
            }
        }
    }
}
