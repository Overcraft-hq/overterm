import Foundation

/// "Which version runs where" (K8S-N11): a workload's running images — the
/// tag, or the commit a tag is shaped like (`KubeDeployedCommit`) — and
/// how long ago they rolled out, in the context its detail shows and in
/// every pinned one, side by side. A production context is read only on a
/// press. Pure.
///
/// Of each object only the images and a time are taken (`running`): the
/// containers' and init containers' `image`, and when the version last
/// changed — a Deployment's `Progressing` condition once its new
/// ReplicaSet is available, else the newest time its managers wrote it.
/// Nothing else of the object is kept.
package enum KubeVersionMap {
    /// What runs, read from one object.
    package struct Running: Equatable, Sendable {
        /// Each container's image, in the template's order (init containers first).
        package var images: [String]
        /// When the version last changed, as near as the object says.
        package var since: Date?

        package init(images: [String], since: Date?) {
            self.images = images
            self.since = since
        }

        /// The commit a tag is shaped like, the first image's that has one.
        package var commit: String? { KubeDeployedCommit.candidates(images: images).first.map { String($0.sha.prefix(7)) } }

        /// The version as the cell says it: each image's tag (or digest),
        /// `web:1.4.2`, `api@sha256:1a2b3c4d5e6f`; several joined.
        package var said: String {
            images.map(KubeVersionMap.short).joined(separator: ", ")
        }
    }

    package enum State: Equatable, Sendable {
        case waiting
        case read(Running)
        /// That context has no object of this kind and name.
        case absent
        /// Production: read only on a press.
        case held
        case notRead(String)
    }

    /// One context's cell.
    package struct Cell: Equatable, Sendable, Identifiable {
        package var context: String
        package var displayName: String
        package var production: Bool
        /// The context the detail shows.
        package var isHere: Bool
        package var state: State

        package var id: String { context }

        package init(context: String, displayName: String, production: Bool, isHere: Bool, state: State) {
            self.context = context
            self.displayName = displayName
            self.production = production
            self.isHere = isHere
            self.state = state
        }

        package var running: Running? { if case .read(let running) = state { running } else { nil } }
    }

    /// How a cell stands against the detail's own object.
    package enum Match: Equatable, Sendable {
        case same, differs, unknown
    }

    /// The kinds the map is offered on: a template's images and a rollout's time.
    package static func offered(_ ref: KubeObjectRef) -> Bool {
        guard ref.namespace != nil else { return false }
        if ref.kind.group == "apps" { return ["deployments", "statefulsets", "daemonsets"].contains(ref.kind.resource) }
        return ref.kind.group == "argoproj.io" && ref.kind.resource == "rollouts"
    }

    /// The images and the time, read from the object; nothing else taken.
    package static func running(_ object: [String: Any]) -> Running {
        let spec = object["spec"] as? [String: Any] ?? [:]
        let template = (spec["template"] as? [String: Any])?["spec"] as? [String: Any] ?? [:]
        var images: [String] = []
        for field in ["initContainers", "containers"] {
            for container in template[field] as? [[String: Any]] ?? [] {
                if let image = container["image"] as? String, !image.isEmpty { images.append(image) }
            }
        }
        return Running(images: images, since: since(object))
    }

    /// When the version last changed: a Deployment's `Progressing`
    /// condition saying its new ReplicaSet is available, else the newest
    /// time a manager wrote the object (`managedFields`), else when it was made.
    package static func since(_ object: [String: Any]) -> Date? {
        let status = object["status"] as? [String: Any] ?? [:]
        for condition in status["conditions"] as? [[String: Any]] ?? [] where condition["type"] as? String == "Progressing" {
            if condition["reason"] as? String == "NewReplicaSetAvailable", let time = condition["lastUpdateTime"] as? String, let date = KubeTime.date(time) {
                return date
            }
        }
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let written = (metadata["managedFields"] as? [[String: Any]] ?? []).compactMap { ($0["time"] as? String).flatMap(KubeTime.date) }.max()
        return written ?? (metadata["creationTimestamp"] as? String).flatMap(KubeTime.date)
    }

    /// An image as a cell says it: its last path part and tag
    /// (`ghcr.io/acme/web:1.4.2` → `web:1.4.2`), a digest's first 12 hex.
    package static func short(_ image: String) -> String {
        var rest = image
        var digest: String?
        if let at = rest.range(of: "@") {
            digest = String(rest[at.upperBound...])
            rest = String(rest[..<at.lowerBound])
        }
        let last = rest.split(separator: "/").last.map(String.init) ?? rest
        if let digest {
            let hex = digest.split(separator: ":").last.map { String($0.prefix(12)) } ?? digest
            return "\(last.split(separator: ":").first.map(String.init) ?? last)@\(hex)"
        }
        return last
    }

    /// A cell against the detail's own: the same images, or not.
    package static func match(_ cell: Cell, against here: Running?) -> Match {
        guard let here, let running = cell.running else { return .unknown }
        return running.images == here.images ? .same : .differs
    }

    /// "rolled out 3h ago", "changed 2d ago": how long ago, as the Age column says it.
    package static func age(_ since: Date?, now: Date) -> String? {
        guard let since else { return nil }
        return "\(KubeAge.format(max(0, now.timeIntervalSince(since)))) ago"
    }

    /// The map's cells: the detail's context first, then each pinned one
    /// once; a production context other than the detail's held until pressed.
    package static func cells(here: String, pinned: [String], contexts: KubeContextList) -> [Cell] {
        var seen = Set<String>()
        return ([here] + pinned).compactMap { name in
            guard seen.insert(name).inserted else { return nil }
            guard let context = contexts.context(named: name) else {
                return Cell(context: name, displayName: name, production: false, isHere: false, state: .notRead("not in the kubeconfig"))
            }
            let isHere = name == here
            return Cell(
                context: name, displayName: context.displayName, production: context.isProduction, isHere: isHere,
                state: context.isProduction && !isHere ? .held : .waiting)
        }
    }

    /// The map's words for an agent or a copy: a line a context.
    package static func text(_ cells: [Cell], name: String, now: Date) -> String {
        let here = cells.first(where: \.isHere)?.running
        return cells.map { cell in
            let head = "\(cell.context)\(cell.production ? " (production)" : "")"
            switch cell.state {
            case .waiting: return "\(head): reading"
            case .held: return "\(head): not read — production, read on a press"
            case .absent: return "\(head): no \(name)"
            case .notRead(let why): return "\(head): not read — \(why)"
            case .read(let running):
                var line = "\(head): \(running.said)"
                if let commit = running.commit { line += " (commit \(commit))" }
                if let age = age(running.since, now: now) { line += ", \(age)" }
                if !cell.isHere, match(cell, against: here) == .differs { line += " — differs" }
                return line
            }
        }
        .joined(separator: "\n")
    }
}

/// The map's reads, a page's: while a workload's detail shows its
/// Overview, the same kind, namespace and name in each pinned context —
/// one GET each, through a spare slot (`KubernetesModel.spareClient`) —
/// once — the Overview shown again reads nothing again — and again on Refresh. A production context is read only when its
/// cell is pressed (`read(_:)`). The detail's own context is the detail's
/// object, never read again. The detail closed or the page hidden, nothing is kept.
@MainActor
package final class KubeVersionMapSession: ObservableObject {
    @Published package private(set) var cells: [KubeVersionMap.Cell] = []
    @Published package private(set) var ref: KubeObjectRef?
    /// When the cells were last read.
    @Published package private(set) var readAt: Date?

    private var tasks: [String: Task<Void, Never>] = [:]
    private var key: [String] = []
    private var target: (@MainActor (KubeContext) -> KubeClient?)?
    private var discovery: (@MainActor (String) -> KubeDiscovery?)?
    private var contexts = KubeContextList(contexts: [], current: nil)

    package var isReading: Bool { !tasks.isEmpty }

    /// Shown for `ref` (its own object, `here`, already read by the detail):
    /// the pinned contexts' cells, each but production's read now.
    package func show(
        ref: KubeObjectRef, here: [String: Any]?, pinned: [String], contexts: KubeContextList, discovery: @escaping @MainActor (String) -> KubeDiscovery?,
        target: @escaping @MainActor (KubeContext) -> KubeClient?
    ) {
        let key = [ref.description, ref.context] + pinned.map { name in "\(name)\u{0}\(contexts.context(named: name)?.server ?? "-")" }
        if key == self.key, ref == self.ref {
            // The detail's object read again: its cell follows.
            if let here { setHere(here) }
            return
        }
        hide()
        self.key = key
        self.ref = ref
        self.contexts = contexts
        self.target = target
        self.discovery = discovery
        cells = KubeVersionMap.cells(here: ref.context, pinned: pinned, contexts: contexts)
        if let here { setHere(here) }
        refresh()
    }

    /// Every cell read again but production's held ones and the detail's own.
    package func refresh() {
        for cell in cells where !cell.isHere && cell.state != .held {
            if case .notRead(let why) = cell.state, why == "not in the kubeconfig" { continue }
            read(cell.context)
        }
    }

    /// One cell read — a held production one on its press.
    package func read(_ name: String) {
        guard let ref, let index = cells.firstIndex(where: { $0.context == name }), !cells[index].isHere,
            let context = contexts.context(named: name)
        else { return }
        guard let client = target?(context) else {
            cells[index].state = .notRead("Kubernetes is off")
            return
        }
        let kind = KubeAllPinned.kind(ref.kind, in: discovery?(name))
        cells[index].state = .waiting
        tasks[name]?.cancel()
        tasks[name] = Task { [weak self] in
            let state: KubeVersionMap.State
            do {
                let object = try await client.object(kind, namespace: ref.namespace, name: ref.name)
                state = .read(KubeVersionMap.running(object.json))
            } catch is CancellationError {
                return
            } catch let error as KubeAPIError where error.status == 404 {
                state = .absent
            } catch KubeProxyProblem.noSlot {
                state = .notRead(KubeAllPinnedSession.noSlot)
            } catch {
                state = .notRead(KubernetesModel.said(error))
            }
            guard !Task.isCancelled, let self, self.ref == ref else { return }
            self.tasks[name] = nil
            if let index = self.cells.firstIndex(where: { $0.context == name }) { self.cells[index].state = state }
            self.readAt = Date()
        }
    }

    /// `ref`'s map off screen — another detail's already shown is kept.
    package func hide(_ ref: KubeObjectRef) {
        if self.ref == ref { hide() }
    }

    /// Off screen: nothing read, nothing kept.
    package func hide() {
        for task in tasks.values { task.cancel() }
        tasks = [:]
        key = []
        ref = nil
        target = nil
        discovery = nil
        readAt = nil
        if !cells.isEmpty { cells = [] }
    }

    private func setHere(_ object: [String: Any]) {
        guard let index = cells.firstIndex(where: \.isHere) else { return }
        let state = KubeVersionMap.State.read(KubeVersionMap.running(object))
        if cells[index].state != state { cells[index].state = state }
    }
}
