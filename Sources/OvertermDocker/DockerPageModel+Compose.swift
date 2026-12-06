import Foundation

/// What `b` rebuilds in one project; `services` empty: all of it.
package struct ComposeRebuild: Equatable {
    package var project: ComposeProject
    package var services: [String]
}

/// Up With Profiles…'s sheet: the profiles the files name, the ones ticked.
package struct ComposeProfileChoice: Equatable {
    package var project: ComposeProject
    package var profiles: [String]
    package var chosen: Set<String>

    /// The ones ticked, in the profiles' order.
    package var ticked: [String] { profiles.filter(chosen.contains) }

    /// `docker compose … --profile a --profile b up -d`, the project's files
    /// as the store says them (its override, if it has ports of its own).
    @MainActor package func command(_ ports: ComposePortStore, endpoint: DockerEndpoint?) -> String {
        ports.command(project, "up -d", profiles: ticked, endpoint: endpoint)
    }
}

/// A compose project's services and what its files say: a service rebuilt,
/// restarted, pulled, run once, its logs; the project watched, or brought up
/// with profiles. What only the files say (`ComposeFacts`) is asked of
/// Compose when something on screen draws a project's verbs, and kept until
/// its files change.
extension DockerPageModel {
    // MARK: What the files say

    /// What is known of the project's files, a stale answer included. When
    /// they changed since (or were never read), or a problem that wasn't
    /// theirs is due again (`retry`), a read starts — never an answer
    /// published at once: this is called from views' bodies.
    package func composeFacts(for project: ComposeProject) -> ComposeFacts? {
        guard let stamp = ComposeFacts.stamp(project) else { return nil }
        let known = composeFacts[project.name]
        let due = known?.stamp != stamp || known?.retry.map { $0 <= Date() } == true
        if due, composeFactReads[project.name] == nil, Self.mayAskCompose { startComposeFactsRead(project, stamp) }
        return known
    }

    /// The project's facts as its files are now: read if they aren't
    /// known, or a read on its way awaited. A problem that wasn't the
    /// files' is asked about again at once: this is a key or a menu item.
    /// Nil when Compose can't be asked about it here.
    @discardableResult
    package func loadComposeFacts(_ project: ComposeProject) async -> ComposeFacts? {
        guard let stamp = ComposeFacts.stamp(project), Self.mayAskCompose else { return nil }
        // A read on its way for older files is awaited, then asked again.
        for _ in 0..<3 {
            if let known = composeFacts[project.name], known.stamp == stamp, known.retry == nil { return known }
            if let reading = composeFactReads[project.name] {
                let facts = await reading.task.value
                if reading.stamp == stamp { return facts }
                continue
            }
            return await startComposeFactsRead(project, stamp).value
        }
        return composeFacts[project.name]
    }

    /// An isolated run asks only a scenario's stub `docker`.
    package nonisolated static var mayAskCompose: Bool { !AppEnvironment.isIsolated || DockerCLI.override != nil }

    /// One read a project at a time; its answer kept with the stamp it was
    /// asked for, a failure too — so a file fixed is read again, and one
    /// that wasn't the files' when it is due (`retry`).
    @discardableResult
    private func startComposeFactsRead(_ project: ComposeProject, _ stamp: ComposeFacts.Stamp) -> Task<ComposeFacts?, Never> {
        let name = project.name
        let endpoint = docker.endpoint
        let ports = self.ports
        let task = Task { [weak self] () -> ComposeFacts? in
            // Its override as its files are now; a forgotten one's path,
            // still in its labels, left out.
            await ports.refresh(for: project, endpoint: endpoint)
            let files = ports.files(for: project)
            let facts: ComposeFacts
            if let cli = DockerCLI(endpoint: endpoint) {
                facts = await ComposeFacts.read(project, files: files, stamp: stamp, cli: cli)
            } else {
                facts = ComposeFacts(stamp: stamp, problem: "docker isn't on this Mac.", retry: Date().addingTimeInterval(ComposeFacts.retryAfter))
            }
            guard let self else { return facts }
            self.composeFactReads[name] = nil
            if self.composeFacts[name] != facts { self.composeFacts[name] = facts }
            // What they build isn't the registry's: Check for Updates
            // leaves it be, from the Images section too.
            if let built = facts.built { self.updates.record(project, built: Set(built)) }
            return facts
        }
        composeFactReads[name] = (stamp, task)
        return task
    }

    // MARK: Watch

    /// Whether a service of it has a `develop.watch`, as far as is known:
    /// a project before it runs from its plan, another from what its files
    /// said (asked when it isn't known). What offers Watch asks this.
    package func watches(_ project: ComposeProject) -> Bool {
        project.planned ? project.services.contains { $0.spec?.watched == true } : composeFacts(for: project)?.watched.isEmpty == false
    }

    /// `docker compose watch` in a tab in the project's folder; nil when it
    /// went there, else why not. Compose watches only services with a
    /// `develop.watch`, and refuses a project with none: it is asked first.
    package func watch(_ project: ComposeProject) async -> String? {
        let watched: [String]
        if project.planned {
            // Its plan is Compose's own reading of the files.
            watched = project.services.filter { $0.spec?.watched == true }.map(\.name)
        } else {
            guard let facts = await loadComposeFacts(project) else {
                return "Compose can't be asked about “\(project.name)” here: no docker, or none of its compose files on this Mac."
            }
            if facts.watched.isEmpty, let problem = facts.problem { return "Compose couldn't read \(project.name)'s files: \(problem)" }
            watched = facts.watched
        }
        guard !watched.isEmpty else { return "No service of \(project.name) has develop.watch: Compose watches only those." }
        compose("watch", project)
        return nil
    }

    /// Watch, saying why not on the page.
    package func startWatch(_ project: ComposeProject) {
        if refusedReadOnly("Watch \(project.name)") { return }
        Task {
            if let why = await watch(project) { error = why }
        }
    }

    // MARK: Rebuild

    /// What `b` rebuilds: a project's row, all of it; a container, its
    /// service. One-offs are no service's, and a container in no project
    /// has none. In the projects' order, services sorted. Pure.
    package nonisolated static func rebuilds(of selection: Set<String>, in projects: [ComposeProject]) -> [ComposeRebuild] {
        projects.compactMap { project in
            if selection.contains(projectTag(project.name)) { return ComposeRebuild(project: project, services: []) }
            let services = project.services.filter { service in
                service.containers.contains { !$0.isOneOff && selection.contains($0.Id) }
            }
            return services.isEmpty ? nil : ComposeRebuild(project: project, services: services.map(\.name).sorted())
        }
    }

    /// `up -d --build`, one tab a project (four at most, like the other
    /// keys that open tabs): its images built again, what changed made again.
    /// An Up: its ports are looked at first (`startUp`).
    package func rebuild(_ rebuilds: [ComposeRebuild]) {
        guard !rebuilds.isEmpty else { return }
        let subject = rebuilds.count == 1 ? rebuilds[0].project.name : "\(rebuilds.count) projects"
        guardedChange("Rebuild \(subject)") { [weak self] in self?.rebuildNow(rebuilds) }
    }

    private func rebuildNow(_ rebuilds: [ComposeRebuild]) {
        for rebuild in rebuilds.prefix(4) { startUp(.project(rebuild.project), options: "-d --build", services: rebuild.services) }
    }

    // MARK: A service

    /// A compose verb for one service, in a tab in the project's folder:
    /// `pull`, `run --rm`, `logs -f --tail 100`.
    package func composeService(_ verb: String, _ service: ComposeService, _ project: ComposeProject) {
        let run = { [weak self] in
            guard let self else { return }
            self.runCompose(project, verb, services: [service.name], in: self.composeFolder(project))
        }
        if verb.hasPrefix("logs") { return run() }
        // A pull and a one-off: asked on production, as Run and Pull are.
        guardedChange(verb == "pull" ? "Pull \(service.name)" : "Run \(service.name)", run)
    }

    /// The project's Logs tab, narrowed to the service.
    package func showLogs(of service: ComposeService, in project: ComposeProject) {
        let tag = Self.projectTag(project.name)
        if selection != [tag] { selection = [tag] }
        showDetail = true
        projectTab = .logs
        projectSession(for: project.name).service = service.name
    }

    // MARK: Profiles

    /// Up With Profiles…'s sheet, on the page — brought up first from the
    /// panel. Ticked as last time in this run.
    package func chooseProfiles(_ project: ComposeProject, _ profiles: [String]) {
        if refusedReadOnly("Up With Profiles") { return }
        if !visible { actions?.openPage() }
        profileChoice = ComposeProfileChoice(project: project, profiles: profiles, chosen: (lastProfiles[project.name] ?? []).intersection(profiles))
    }

    /// The sheet's Up: those profiles' services with the rest, in a tab.
    package func upWithProfiles() {
        guard let choice = profileChoice, !choice.chosen.isEmpty else { return }
        profileChoice = nil
        lastProfiles[choice.project.name] = choice.chosen
        startUp(.project(choice.project), profiles: choice.ticked)
    }

    private func composeFolder(_ project: ComposeProject) -> URL? {
        project.workingDir.map { URL(fileURLWithPath: $0) }
    }
}
