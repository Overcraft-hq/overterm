import SwiftUI

/// A pod's Files tab (K8S-G4): the container's folders, listed through
/// kubectl exec — the path's parts, a path to open, the container picked,
/// each folder opened by a press and each file copied out by Copy Out…
/// (`kubectl cp` in a tab, as the pod's verb does). On production the tab
/// lists nothing until asked.
package struct KubePodFilesView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var files: KubePodFilesSession
    @ObservedObject package var theme: ChromeTheme
    @State private var typed = ""

    private var shown: String { files.folder ?? files.startFolder }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            bar
            Rectangle().fill(theme.border).frame(height: 1)
            content.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .accessibilityIdentifier("kubernetes.files")
    }

    private var bar: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 2) {
                if files.containers.count > 1 {
                    Picker(
                        selection: Binding(
                            get: { files.container ?? "" },
                            set: { name in
                                files.container = name
                                page.listPodFolder(files.folder)
                            })
                    ) {
                        ForEach(files.containers, id: \.self) { Text(verbatim: $0).tag($0) }
                    } label: {
                        EmptyView()
                    }
                    .labelsHidden().fixedSize().padding(.trailing, 8)
                    .accessibilityIdentifier("kubernetes.files.container")
                }
                ForEach(DockerFiles.crumbs(shown), id: \.path) { crumb in
                    Button(crumb.name == "/" ? "/" : crumb.name + " ›") { page.listPodFolder(crumb.path) }
                        .buttonStyle(.plain).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text2)
                }
                Spacer(minLength: 6)
                if files.state == .listing { ProgressView().controlSize(.mini) }
                Button {
                    page.copyFiles(.copyIn, on: files.ref, container: files.container, folder: shown)
                } label: {
                    Image(systemName: "square.and.arrow.down.on.square").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.borderless)
                .help("Copy a file or folder from this Mac into \(shown) — kubectl cp in a tab, asked first" as String)
                .accessibilityIdentifier("kubernetes.files.copyIn")
                Button {
                    page.listPodFolder(shown)
                } label: {
                    Image(systemName: "arrow.clockwise").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.borderless)
                .help("List \(shown) again" as String)
                .accessibilityIdentifier("kubernetes.files.refresh")
            }
            HStack(spacing: 6) {
                TextField("Open a path — /etc/nginx", text: $typed)
                    .textFieldStyle(.roundedBorder).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .onSubmit(openTyped)
                Button("Open", action: openTyped).disabled(KubePodFolder.path(typed, from: shown) == nil)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 8)
    }

    private func openTyped() {
        guard let path = KubePodFolder.path(typed, from: shown) else { return }
        typed = ""
        page.listPodFolder(path)
    }

    @ViewBuilder private var content: some View {
        switch files.state {
        case .idle,
            .listing where files.entries.isEmpty:
            ProgressView().controlSize(.small).frame(maxWidth: .infinity).padding(20)
        case .refused(let why): sentence(why, tone: TabStatusStyle.failed)
        case .waiting:
            VStack(alignment: .leading, spacing: 10) {
                sentence("On production, each listing runs a command in the container (kubectl exec), so it is asked first — and nothing is read until then.", tone: theme.text2)
                Button("List \(shown)…" as String) { page.listPodFolder(shown) }
                    .accessibilityIdentifier("kubernetes.files.list")
                    .padding(.horizontal, 14)
            }
        case .noShell:
            VStack(alignment: .leading, spacing: 10) {
                sentence("This image has no shell (sh), so its folders can't be listed. A file can still be copied out by its path.", tone: theme.text2)
                Button(KubePodCopy.title(.copyOut)) { page.copyFiles(.copyOut, on: files.ref, container: files.container) }
                    .padding(.horizontal, 14)
            }
        case .noFolder(let path): sentence("No folder \(path) in the container.", tone: TabStatusStyle.failed)
        case .failed(let reason): sentence(reason, tone: TabStatusStyle.failed)
        case .listed, .listing:
            if files.entries.isEmpty {
                sentence("Empty.", tone: theme.text3)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(files.entries) { entry in row(entry) }
                        if files.cut { sentence("The listing went on past what is read: open a path to go further.", tone: theme.text3) }
                    }
                    .padding(.vertical, 4)
                }
            }
        }
    }

    private func row(_ entry: DockerFiles.Entry) -> some View {
        let path = DockerFiles.join(shown, entry.name)
        let opens = entry.kind == .folder || entry.kind == .link
        return HStack(spacing: 8) {
            Image(systemName: entry.kind == .folder ? "folder" : entry.kind == .link ? "arrowshape.turn.up.right" : "doc")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).frame(width: 16)
            if opens {
                Button {
                    page.listPodFolder(path)
                } label: {
                    Text(verbatim: entry.name).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.accentText)
                }
                .buttonStyle(.plain)
            } else {
                Text(verbatim: entry.name).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text).textSelection(.enabled)
            }
            Spacer(minLength: 8)
            if let size = entry.size {
                Text(verbatim: ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            if entry.kind != .folder {
                Button("Copy Out…") { page.copyFiles(.copyOut, on: files.ref, container: files.container, remote: path) }
                    .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11)))
                    .help("Copy \(path) to this Mac — kubectl cp in a tab, asked first" as String)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 3)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("kubernetes.files.row.\(entry.name)")
    }

    private func sentence(_ text: String, tone: Color) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(tone).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 14).padding(.vertical, 10)
    }
}
