import Foundation

/// What a pod's container is asked to list: one folder, through kubectl exec.
package struct KubePodFolderRequest: Equatable, Sendable {
    package var pod: String
    package var namespace: String
    package var container: String?
    package var folder: String
}

/// A pod's Files tab (K8S-G4): the folder shown, what it holds, which
/// container. Nothing is listed by itself: the page lists a folder when
/// the tab is shown (on production only when asked, each listing
/// confirmed — it is an exec into the pod), when a folder is opened, and
/// on Refresh (`KubernetesPageModel.listPodFolder`). Gone with the detail.
@MainActor
package final class KubePodFilesSession: ObservableObject {
    package enum State: Equatable {
        /// Not listed yet.
        case idle
        /// The process class check, or `kubectl auth can-i create pods/exec`, said no.
        case refused(String)
        /// Production: each listing is asked; the tab waits for the press (and while the question is up).
        case waiting
        case listing
        case listed
        case noFolder(String)
        case noShell
        case failed(String)
    }

    package let ref: KubeObjectRef
    /// The folder shown, or to be listed next.
    @Published package private(set) var folder: String?
    @Published package private(set) var entries: [DockerFiles.Entry] = []
    /// The listing was longer than what is read.
    @Published package private(set) var cut = false
    @Published package var state: State = .idle
    /// The container listed; nil before the pod is read, or for one without containers.
    @Published package var container: String?
    @Published package private(set) var containers: [String] = []
    /// Each container's `workingDir`: where its listing starts.
    package private(set) var directories: [String: String] = [:]
    /// Whether the pod was read, its containers known.
    package private(set) var podKnown = false
    /// The page's, once the pod is read: the tab was shown before it was.
    package var whenRead: (() -> Void)?
    /// How many listings were started, for the tests.
    package private(set) var listings = 0
    private var task: Task<Void, Never>?

    package init(ref: KubeObjectRef) {
        self.ref = ref
    }

    /// The pod's JSON, as the detail read it: its containers (the default first).
    package func podRead(_ pod: [String: Any]) {
        switch KubeContainerPick.of(pod, for: .shell) {
        case .one(let name): containers = [name]
        case .several(let names, _): containers = names
        case .none: containers = []
        }
        directories = KubePodCopy.workingDirectories(pod)
        if container == nil || !(containers.contains(container ?? "")) { container = containers.first }
        podKnown = true
        if let whenRead {
            self.whenRead = nil
            whenRead()
        }
    }

    /// Where a listing starts: the folder shown, else the container's working directory, else `/`.
    package var startFolder: String {
        folder ?? KubePodFolder.start(workingDirectory: container.flatMap { directories[$0] })
    }

    /// Production's: the folder to be asked about, nothing listed.
    package func wait(at folder: String) {
        self.folder = folder
        state = .waiting
    }

    /// A listing begins: `work` runs it; its answer is laid here unless another began since.
    package func list(_ folder: String, _ work: @escaping @MainActor () async -> KubePodFolder.Answer) {
        task?.cancel()
        listings += 1
        let number = listings
        self.folder = folder
        state = .listing
        task = Task { [weak self] in
            let answer = await work()
            guard let self, !Task.isCancelled, self.listings == number else { return }
            self.take(answer)
        }
    }

    package func take(_ answer: KubePodFolder.Answer) {
        switch answer {
        case .listed(let found, let cut):
            entries = found
            self.cut = cut
            state = .listed
        case .noFolder(let path):
            state = .noFolder(path)
        case .noShell:
            entries = []
            state = .noShell
        case .failed(let reason):
            state = .failed(reason)
        case .refused(let why):
            state = .refused(why)
        }
    }

    package func refuse(_ why: String) {
        task?.cancel()
        state = .refused(why)
    }

    package func cancel() {
        task?.cancel()
        task = nil
        whenRead = nil
    }
}
