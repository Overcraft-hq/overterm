import AppKit
import SwiftUI

/// A Dockerfile in the editor (DOCK-N5): a bar under it — Build in a Tab,
/// Check (BuildKit's Dockerfile checks, `buildx build --call=check`, its
/// warnings on the lines they name), and what is known here of each
/// `FROM`'s image, from the engine's list already in memory. Check reaches
/// the engine and may resolve base images over the network, so it runs on
/// the button, never on save. Which buildx versions answer `--call=check`
/// with JSON isn't verified: an answer that isn't read is said. Pure.
package enum DockerfileCheck {
    /// `Dockerfile`, `Containerfile`, `web.Dockerfile`, `Dockerfile.dev`.
    package static func isDockerfile(_ url: URL) -> Bool {
        let name = url.lastPathComponent.lowercased()
        return name == "dockerfile" || name == "containerfile" || name.hasSuffix(".dockerfile") || name.hasPrefix("dockerfile.")
    }

    /// One of BuildKit's warnings: its rule, what it says, the lines.
    package struct Finding: Equatable, Sendable {
        package var rule: String
        package var description: String
        package var detail: String?
        package var url: String?
        /// 1-based; nil for one about the whole file.
        package var line: Int?
        package var endLine: Int?

        package var message: String { rule + ": " + (detail.flatMap { $0.isEmpty ? nil : $0 } ?? description) }
    }

    package struct Result: Equatable, Sendable {
        package var findings: [Finding]
        /// The check's own error (the Dockerfile doesn't parse).
        package var error: String?
    }

    /// `--call=check,format=json`'s answer (lint.LintResults: `warnings`,
    /// `error`), read defensively; nil for what isn't one.
    package static func parse(_ output: String) -> Result? {
        guard let start = output.firstIndex(of: "{"),
            let json = try? JSONSerialization.jsonObject(with: Data(output[start...].utf8)) as? [String: Any]
        else { return nil }
        let warnings = (json["warnings"] as? [[String: Any]]) ?? (json["Warnings"] as? [[String: Any]])
        let error = (json["error"] as? [String: Any]) ?? (json["Error"] as? [String: Any])
        func text(_ object: [String: Any], _ key: String) -> String? {
            (object[key] ?? object[key.prefix(1).uppercased() + key.dropFirst()]) as? String
        }
        let findings = (warnings ?? []).map { warning -> Finding in
            let location = (warning["location"] ?? warning["Location"]) as? [String: Any]
            let ranges = (location?["ranges"] ?? location?["Ranges"]) as? [[String: Any]]
            func line(_ key: String) -> Int? {
                let point = (ranges?.first?[key] ?? ranges?.first?[key.capitalized]) as? [String: Any]
                return (point?["line"] ?? point?["Line"]) as? Int
            }
            return Finding(
                rule: text(warning, "ruleName") ?? "Check", description: text(warning, "description") ?? "", detail: text(warning, "detail"),
                url: text(warning, "url"), line: line("start"), endLine: line("end"))
        }
        let message = error.flatMap { text($0, "message") }
        return Result(findings: findings, error: message)
    }

    /// The check's arguments: the file, its folder as the context.
    package static func checkArguments(file: URL) -> [String] {
        ["buildx", "build", "--call=check,format=json", "-f", file.path, file.deletingLastPathComponent().path]
    }

    /// Build in a Tab's command, the file's folder as the context.
    /// What Check does on the engine connected now: BuildKit's check runs
    /// on it, so a read-only one refuses it and a production one asks a
    /// plain question first.
    package enum CheckStep: Equatable {
        case run
        case ask
        case refuse(String)
    }

    package static func checkStep(_ gate: DockerWriteGate?) -> CheckStep {
        switch gate ?? .none {
        case .none: .run
        case .plain, .typed: .ask
        case .refused(let why): .refuse(why)
        }
    }

    /// Whether a check's findings still fit the buffer: only when it
    /// wasn't edited since the check began — their lines would be off.
    package static func applies(checked revision: Int, now: Int) -> Bool { revision == now }

    package static func buildCommand(file: URL, endpoint: DockerEndpoint?) -> String {
        DockerCommands.prefix(for: endpoint) + "docker build -f \(DockerCommands.quote(file.path)) \(DockerCommands.quote(file.deletingLastPathComponent().path))"
    }

    /// A `FROM` line's image.
    package struct BaseImage: Equatable, Sendable {
        package var line: Int
        package var reference: String
        package var stage: String?
    }

    /// The `FROM`s of a Dockerfile, an earlier stage's name and `scratch`
    /// left out (they are no image to know of); `--platform` skipped.
    package static func baseImages(_ text: String) -> [BaseImage] {
        var stages: Set<String> = []
        var found: [BaseImage] = []
        for (index, raw) in text.components(separatedBy: "\n").enumerated() {
            let words = raw.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
            guard words.first?.uppercased() == "FROM" else { continue }
            let rest = words.dropFirst().filter { !$0.hasPrefix("--") }
            guard let reference = rest.first else { continue }
            let stage = rest.count >= 3 && rest[rest.startIndex + 1].uppercased() == "AS" ? rest[rest.startIndex + 2] : nil
            if reference.lowercased() != "scratch", !stages.contains(reference.lowercased()) {
                found.append(BaseImage(line: index + 1, reference: reference, stage: stage))
            }
            if let stage { stages.insert(stage.lowercased()) }
        }
        return found
    }

    /// What the engine's list in memory says of an image: here, its size
    /// and age; or not here.
    package static func known(_ reference: String, images: [ImageSummary], now: Date = Date()) -> String {
        let wanted = reference.contains(":") || reference.contains("@") ? reference : reference + ":latest"
        let short = wanted.hasPrefix("docker.io/library/") ? String(wanted.dropFirst("docker.io/library/".count)) : wanted
        guard let image = images.first(where: { $0.tags.contains(short) || $0.tags.contains(wanted) }) else { return "not pulled here" }
        let days = Int(now.timeIntervalSince1970 - Double(image.Created)) / 86_400
        let age = days <= 0 ? "today" : days == 1 ? "1 day old" : "\(days) days old"
        return "here · \(DockerBytes.string(image.Size)) · \(age)"
    }

    /// The findings as the editor marks them, on the lines they name.
    package static func diagnostics(_ findings: [Finding], in text: NSString) -> [EditorDiagnostic] {
        findings.compactMap { finding in
            guard let line = finding.line, line >= 1 else { return nil }
            var location = 0
            var current = 1
            while current < line, location < text.length {
                location = NSMaxRange(text.lineRange(for: NSRange(location: location, length: 0)))
                current += 1
            }
            guard location <= text.length else { return nil }
            var range = text.lineRange(for: NSRange(location: min(location, text.length), length: 0))
            while range.length > 0, let scalar = UnicodeScalar(text.character(at: NSMaxRange(range) - 1)), CharacterSet.newlines.contains(scalar) {
                range.length -= 1
            }
            return EditorDiagnostic(range: range, severity: .warning, message: finding.message, source: "dockerfile check")
        }
    }
}

/// A Dockerfile buffer's bar state: the last check, kept with the buffer.
@MainActor
package final class DockerfileSession: ObservableObject {
    package enum State: Equatable {
        case idle, checking
        case checked(Int)
        case failed(String)
    }

    @Published package private(set) var state = State.idle
    package let file: URL
    private var task: Task<Void, Never>?

    package init(file: URL) { self.file = file }

    /// Why Check wasn't run, said where its result would be.
    package func refuse(_ why: String) { state = .failed(why) }

    /// BuildKit's check of the file as saved; `apply` gets its findings.
    package func check(apply: @escaping @MainActor ([DockerfileCheck.Finding]) -> Void) {
        guard task == nil else { return }
        guard DockerPageModel.mayAskCompose, let cli = DockerCLI(endpoint: DockerModel.shared.endpoint) else {
            state = .failed("docker isn't on this Mac.")
            return
        }
        state = .checking
        let arguments = DockerfileCheck.checkArguments(file: file)
        let folder = file.deletingLastPathComponent()
        task = Task { [weak self] in
            let outcome: State
            var findings: [DockerfileCheck.Finding] = []
            do {
                let output = try await cli.run(arguments, in: folder, success: [0, 1], timeout: 120)
                if let result = DockerfileCheck.parse(output) {
                    findings = result.findings
                    outcome = result.error.map { State.failed($0) } ?? State.checked(result.findings.count)
                } else {
                    outcome = .failed("buildx didn't answer the check in JSON: it may be older than --call=check.")
                }
            } catch {
                outcome = .failed(error.localizedDescription.split(whereSeparator: \.isNewline).first.map(String.init) ?? "The check failed.")
            }
            guard let self else { return }
            self.task = nil
            self.state = outcome
            apply(findings)
        }
    }

    package func close() { task?.cancel() }
}

/// Docker's part in the editor, set once (`DockerFeature.install`).
package enum DockerfileEditor {
    /// A command run in a new tab in `folder`, by the window in front: set
    /// by the shell at its window's wiring.
    package nonisolated(unsafe) static var runInTab: (@MainActor (String, URL) -> Void)?
    /// Typed into a new tab in `folder`, not run: a production engine's.
    package nonisolated(unsafe) static var typeInTab: (@MainActor (String, URL) -> Void)?

    package static func install() {
        EditorViewController.hooksStorage.panel.append { editor, buffer in
            guard let url = buffer.url, DockerfileCheck.isDockerfile(url), buffer.document.unavailable == nil else { return false }
            editor.showDockerfileBar(buffer, file: url)
            return true
        }
        EditorViewController.hooksStorage.didChange.append { editor, buffer in
            guard !buffer.dockerfileDiagnostics.isEmpty else { return }
            buffer.dockerfileDiagnostics = []
            editor.refreshDiagnostics(buffer)
        }
        EditorViewController.hooksStorage.closed.append { _, buffer in (buffer.dockerfilePart as? DockerfileSession)?.close() }
    }
}

extension EditorViewController {
    package func showDockerfileBar(_ buffer: EditorBuffer, file: URL) {
        let session = (buffer.dockerfilePart as? DockerfileSession) ?? DockerfileSession(file: file)
        buffer.dockerfilePart = session
        consoleHost.rootView = AnyView(
            DockerfileEditorBar(
                session: session, docker: DockerModel.shared, theme: chrome, text: { [weak buffer] in buffer?.storage.string ?? "" },
                check: { [weak self, weak buffer] in
                    guard let self, let buffer else { return }
                    let run = { [weak self, weak buffer] in
                        guard let self, let buffer else { return }
                        // The check reads the file: what's on screen is saved first.
                        if buffer.document.isDirty { self.save(buffer, overwriting: false) }
                        // Findings for the text as it was: an edit since drops them.
                        let revision = buffer.version
                        session.check { [weak self, weak buffer] findings in
                            guard let self, let buffer, DockerfileCheck.applies(checked: revision, now: buffer.version) else { return }
                            buffer.dockerfileDiagnostics = DockerfileCheck.diagnostics(findings, in: buffer.storage.string as NSString)
                            self.refreshDiagnostics(buffer)
                        }
                    }
                    let engine = DockerModel.shared.engineGuard
                    switch DockerfileCheck.checkStep(engine?.gate(.change)) {
                    case .run: run()
                    case .refuse(let why): session.refuse(why)
                    case .ask:
                        guard let engine, let window = self.view.window else { return session.refuse("Check reaches the production engine: open the file in a window to be asked.") }
                        WriteConfirmation(
                            title: "Check \(file.lastPathComponent) on \(engine.name)?", scope: engine.questionScope, production: true,
                            detail: "BuildKit's check runs on the production engine \(engine.name), and may look base images up.", button: "Check"
                        )
                        .present(on: window) { _ in
                            // Asked about this engine: another connected meanwhile is asked again.
                            guard DockerModel.shared.engineGuard == engine else { return session.refuse("The engine changed while it was asked: nothing was checked.") }
                            run()
                        }
                    }
                },
                build: {
                    let endpoint = DockerModel.shared.endpoint
                    let command = DockerfileCheck.buildCommand(file: file, endpoint: endpoint)
                    let folder = file.deletingLastPathComponent()
                    // A production engine's build is typed for the person to run.
                    if DockerModel.shared.engineGuard.map({ $0.gate(.change) != .none }) == true {
                        DockerfileEditor.typeInTab?(command, folder)
                    } else {
                        DockerfileEditor.runInTab?(command, folder)
                    }
                }))
        consoleHeight.constant = DockerfileEditorBar.height
    }

    /// The buffer's marks drawn again, when it is the one showing.
    package func refreshDiagnostics(_ buffer: EditorBuffer) {
        guard buffer === active else { return }
        textView.diagnostics = buffer.diagnostics
        updateProblemLines()
        updateStatus()
    }
}

/// The bar under a Dockerfile.
package struct DockerfileEditorBar: View {
    package static let height: CGFloat = 58
    @ObservedObject package var session: DockerfileSession
    @ObservedObject package var docker: DockerModel
    @ObservedObject package var theme: ChromeTheme
    package let text: () -> String
    package let check: () -> Void
    package let build: () -> Void

    package var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Image(systemName: "shippingbox").foregroundStyle(theme.text2).accessibilityHidden(true)
                Text(verbatim: session.file.lastPathComponent).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                status
                Spacer(minLength: 8)
                Button("Check") { check() }
                    .disabled(session.state == .checking)
                    .help("BuildKit's Dockerfile checks, its warnings on their lines — reaches the engine, and may look base images up")
                    .accessibilityIdentifier("dockerfile.check")
                Button("Build in a Tab") { build() }
                    .help("docker build with this file, its folder as the context")
                    .accessibilityIdentifier("dockerfile.build")
            }
            let bases = DockerfileCheck.baseImages(text())
            if !bases.isEmpty {
                Text(verbatim: bases.prefix(3).map { "FROM \($0.reference) — " + DockerfileCheck.known($0.reference, images: docker.images) }.joined(separator: "   "))
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.tail)
                    .accessibilityIdentifier("dockerfile.bases")
            }
        }
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(theme.strip)
        .accessibilityIdentifier("dockerfile.bar")
    }

    @ViewBuilder private var status: some View {
        switch session.state {
        case .idle: EmptyView()
        case .checking:
            ProgressView().controlSize(.mini)
        case .checked(let count):
            Text(verbatim: count == 0 ? "No warnings" : count == 1 ? "1 warning" : "\(count) warnings")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(count == 0 ? theme.text3 : TabStatusStyle.waiting)
        case .failed(let why):
            Text(verbatim: why).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(TabStatusStyle.failed).lineLimit(1).truncationMode(.tail)
        }
    }
}
