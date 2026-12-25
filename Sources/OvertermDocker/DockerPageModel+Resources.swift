import Foundation

/// An image on its way down: each layer's progress, summed. Pure.
package struct DockerPull: Equatable, Sendable {
    package var image: String
    package var layers: [String: DockerEngine.PullProgress] = [:]
    /// What the engine said last (`Pulling from library/redis`, `Digest: …`).
    package var status = "Waiting"
    package var done = false
    package var error: String?

    package mutating func add(_ progress: DockerEngine.PullProgress) {
        if let id = progress.id, progress.total != nil || layers[id] != nil || progress.status.hasPrefix("Pull") || progress.status.hasPrefix("Waiting") {
            layers[id] = progress
        }
        status = progress.status
    }

    /// Bytes downloaded of the layers that said how many there are.
    package var downloaded: (current: Int, total: Int) {
        layers.values.filter { $0.status.hasPrefix("Downloading") || $0.status.hasPrefix("Download complete") || $0.status.hasPrefix("Pull complete") || $0.status.hasPrefix("Extracting") }
            .reduce((0, 0)) { sum, layer in
                guard let total = layer.total else { return sum }
                let current = layer.status.hasPrefix("Downloading") ? (layer.current ?? 0) : total
                return (sum.0 + current, sum.1 + total)
            }
    }

    /// `3 of 5 layers — 41 MB of 120 MB`.
    package var summary: String {
        if let error { return error }
        if done { return status.isEmpty ? "Pulled" : status }
        let finished = layers.values.filter { $0.status == "Pull complete" || $0.status == "Already exists" }.count
        let bytes = downloaded
        var parts: [String] = []
        if !layers.isEmpty { parts.append("\(finished) of \(layers.count) layers") }
        if bytes.total > 0 {
            parts.append(
                "\(DockerBytes.string(bytes.current)) of \(DockerBytes.string(bytes.total))"
            )
        }
        return parts.isEmpty ? status : parts.joined(separator: " — ")
    }
}

extension DockerPageModel {
    // MARK: Database

    static let databaseOff = "The Database client is off: Settings ▸ Database turns it on."

    /// Its connection, guessed from its image, env and published port,
    /// in the Database panel's form — nothing saved until the form is — or
    /// the one saved for that server already. Why there is none is always
    /// said, with the next step (`DockerDatabaseGuess.Refusal`): on the page
    /// while it is on screen, else in an alert over the window the verb was
    /// pressed in (the panel's menu, the right-hand pane). `act`: who starts
    /// it then (the panel has its own). `then`: what is done with the
    /// connection in place of the form (the Database panel's Connect
    /// Without Saving).
    package func openInDatabase(
        _ container: ContainerSummary, act: ((DockerEngine.ContainerAction) -> Void)? = nil, then: ((DockerDatabaseGuess.Guess) -> Void)? = nil
    ) {
        guard Settings.shared.databaseEnabled else { return sayNoDatabase(container, Self.databaseOff) }
        let reference = imageReference(of: container)
        guard DockerDatabaseGuess.kind(of: container, reference: reference) != nil || needsInspectForDatabase(container) else {
            return refuseDatabase(container, .notADatabase(clientKind(of: container)), act: act)
        }
        guard let engine = docker.engine else {
            return sayNoDatabase(container, "Docker isn't answering, so \(container.name) can't be read: start it, then open it again.")
        }
        Task {
            let detail: ContainerDetail
            do {
                detail = try await engine.container(container.Id)
            } catch {
                return sayNoDatabase(container, "Couldn't read \(container.name): \(error.localizedDescription)")
            }
            // As it is now: the list's row may be from before it stopped.
            let now = docker.container(container.Id) ?? container
            switch DockerDatabaseGuess.find(now, env: detail.env, endpoint: docker.endpoint, reference: detail.Config.Image, detail: detail) {
            case .success(let guess): (then ?? { [weak self] in self?.actions?.openDatabase($0) })(guess)
            case .failure(let refusal): refuseDatabase(now, refusal, detail: detail, act: act)
            }
        }
    }

    /// Whether only its inspect can say what it is: an image listed by its
    /// ID, or one Compose built under a name that says no kind.
    package func needsInspectForDatabase(_ container: ContainerSummary) -> Bool {
        Settings.shared.databaseEnabled
            && (DockerClient.listsImageByID(container) || DockerClient.isBuiltUnnamed(container, reference: imageReference(of: container)))
    }

    private func refuseDatabase(
        _ container: ContainerSummary, _ refusal: DockerDatabaseGuess.Refusal, detail: ContainerDetail? = nil, act: ((DockerEngine.ContainerAction) -> Void)?
    ) {
        let client = container.state == .running ? DockerClient.kind(of: container, reference: detail?.Config.Image, detail: detail) : nil
        // The panel's own act asks nothing by itself: the engine's guard first.
        let act: (DockerEngine.ContainerAction) -> Void = { [weak self] action in
            guard let act else { return self?.act(action, on: [container]) ?? () }
            self?.guardedAct(action, on: [container]) { act($0) }
        }
        let steps = refusal.steps(for: container, client: client).map { step in
            ResourceStateAction(step.title) { [weak self] in
                guard let self else { return }
                if case .copyPorts = step {} else { self.error = nil }
                switch step {
                case .start: act(.start)
                case .unpause: act(.unpause)
                case .client(let kind): self.guardedExec(container, "Open \(kind.program)") { self.openClient(container) }
                case .copyPorts(let line): self.actions?.copy(line)
                }
            }
        }
        sayNoDatabase(container, refusal.said(of: container, client: client, place: docker.endpoint?.remoteHost ?? "this Mac"), steps)
    }

    private func sayNoDatabase(_ container: ContainerSummary, _ why: String, _ steps: [ResourceStateAction] = []) {
        let title = "Open \(container.name) in Database"
        if visible {
            errorSteps = (why, steps)
            error = why
        } else if steps.isEmpty {
            actions?.alert(title, why)
        } else {
            actions?.choose(title, why, steps.map(\.title)) { steps[$0].perform() }
        }
    }

    /// Its own client in a terminal tab (`DockerClient`): who to sign in as
    /// is read from its env by name — inspect, only when asked — and
    /// expanded by its own shell, so the tab's command line holds no secret.
    /// An image listed by its ID is known once inspect names it. A failure
    /// is said on the page, and in an alert when the page isn't on screen
    /// (the panel's menu, the right-hand pane).
    package func openClient(_ container: ContainerSummary) {
        let known = clientKind(of: container)
        guard container.state == .running, known != nil || DockerClient.listsImageByID(container), let engine = docker.engine else { return }
        let endpoint = docker.endpoint
        Task {
            do {
                let detail = try await engine.container(container.Id)
                guard let kind = DockerClient.kind(of: container, reference: detail.Config.Image, detail: detail) else { return }
                actions?.run(DockerClient.command(kind, in: container, env: DockerClient.names(in: detail.env), endpoint: endpoint), nil)
            } catch {
                let what = known.map { "\($0.program) in \(container.name)" } ?? "\(container.name)'s client"
                self.error = "\(what): \(error.localizedDescription)"
                if !visible { actions?.alert(what, error.localizedDescription) }
            }
        }
    }

    /// Its own client's kind, as far as what is read says
    /// (`DockerClient.kind`).
    package func clientKind(of container: ContainerSummary, detail: ContainerDetail? = nil) -> DockerClient.Kind? {
        DockerClient.kind(of: container, reference: imageReference(of: container, detail: detail), detail: readDetail(of: container, detail))
    }

    /// The name a container's image was made from, when the list says only
    /// its ID: inspect's, as read already for its detail — the page's, or
    /// `detail` (the panel's). Never read for this.
    package func imageReference(of container: ContainerSummary, detail: ContainerDetail? = nil) -> String? {
        guard DockerClient.listsImageByID(container) else { return nil }
        return readDetail(of: container, detail)?.Config.Image
    }

    /// Its inspect, when `detail` or the page's own detail has read it.
    func readDetail(of container: ContainerSummary, _ detail: ContainerDetail?) -> ContainerDetail? {
        [detail, session?.detail].compactMap { $0 }.first { $0.Id == container.Id }
    }

    // MARK: Models

    package var selectedModels: [RunnerModel] { models?.models.filter { modelSelection.contains($0.id) } ?? [] }

    /// Model Runner's models, read when the section shows — from the
    /// runner's own API, never `docker model` (which installs a runner
    /// on an engine that has none).
    package func loadModels() {
        guard let engine = docker.engine else { return }
        let place = ModelRunner.place(runtime: docker.runtime, remote: docker.publishedHost != nil, containers: docker.containers)
        modelsPlace = place
        Task {
            do {
                let contents = try await ModelRunner.read(place, engine: engine)
                if contents != models { models = contents }
                modelsError = nil
            } catch {
                models = nil
                modelsError = "Model Runner: \(error.localizedDescription)"
            }
        }
    }

    /// A chat with it, in a terminal tab.
    package func runModel(_ model: RunnerModel) {
        if refusedReadOnly("Chat with \(model.reference)") { return }
        actions?.run(DockerCommands.prefix(for: docker.endpoint) + "docker model run " + DockerCommands.quote(model.reference), nil)
    }

    /// A model by name, pulled in a terminal tab where its layers show.
    package func pullModel() {
        if refusedReadOnly("Pull a Model") { return }
        actions?.askName("Pull a Model", "From Docker Hub (ai/…) or Hugging Face (hf.co/…):", "ai/smollm2") { [weak self] name in
            guard let self, !name.isEmpty else { return }
            self.guardedChange("Pull \(name)") {
                self.actions?.run(DockerCommands.prefix(for: self.docker.endpoint) + "docker model pull " + DockerCommands.quote(name), nil)
            }
        }
    }

    /// What starts the runner where it isn't answering: Docker Desktop's
    /// setting, the engine's container, or its install — in a terminal
    /// tab, but for a container that is only stopped.
    package func startModelRunner() {
        switch modelsPlace {
        case .desktop: actions?.run("docker desktop enable model-runner", nil)
        case .stopped(let id, _):
            Task {
                try? await docker.perform(.start, on: id)
                loadModels()
            }
        case .absent(let command?): actions?.run(DockerCommands.prefix(for: docker.endpoint) + command, nil)
        default: break
        }
    }

    package func confirmRemove(models: [RunnerModel]) {
        guard !models.isEmpty, let engine = docker.engine, let place = modelsPlace else { return }
        let names = models.map(\.name)
        askDestroying(
            .remove,
            models.count == 1 ? "Remove “\(names[0])”?" : "Remove \(models.count) models?",
            "Its files leave Model Runner's store; pulling it again downloads it all.", "Remove"
        ) { [weak self] in
            Task {
                for model in models {
                    do {
                        try await ModelRunner.remove(model, place: place, engine: engine)
                        self?.modelSelection.remove(model.id)
                    } catch {
                        self?.error = "Remove \(model.name): \(error.localizedDescription)"
                    }
                }
                self?.loadModels()
            }
        }
    }

    // MARK: Scout

    /// Docker Scout on an image, in a terminal tab: it signs in, sends the
    /// image's packages to Docker's service and prints as it goes.
    package func scout(_ verb: String, _ image: String) {
        actions?.run(DockerCommands.scout(verb, image: image, endpoint: docker.endpoint), nil)
    }

    /// Scan for Vulnerabilities, Scan: the image's Vulnerabilities tab, and
    /// Scout asked of it by its name — pressed, never by itself.
    package func scanVulnerabilities(_ image: ImageSummary, as given: String? = nil) {
        guard let name = given ?? image.tags.first else { return }
        imageSelection = [image.Id]
        showDetail = true
        imageTab = .vulnerabilities
        scans.scan(imageID: image.Id, name: name, endpoint: docker.endpoint, engine: docker.engine, platform: docker.platforms[image.Id])
    }

    package func cancelScan(_ image: ImageSummary) { scans.cancel(image.Id) }

    /// The image this engine has by `name` — any of its tags, as the CLI
    /// reads a name (`nginx:1.27` is `docker.io/library/nginx:1.27`) — or,
    /// pinned by `digest` (what the kubelet ran, or the name's own), only
    /// the one whose repository recorded that digest: a tag of the same
    /// name built or pulled at another time is another image. Pure.
    package nonisolated static func localImage(named name: String, digest: String?, in images: [ImageSummary]) -> ImageSummary? {
        let wanted = DockerImageReference(name)
        if let digest = digest ?? wanted?.digest {
            guard let repository = wanted?.repository else { return nil }
            return images.first { image in
                (image.RepoDigests ?? []).contains { DockerImageReference.digested($0).map { $0 == (repository, digest) } ?? false }
            }
        }
        guard let key = wanted?.key else { return nil }
        return images.first { $0.tags.contains { DockerImageReference($0)?.key == key } }
    }

    /// What Scan asks for and pulls: `repository@digest` when the digest
    /// is known — the image itself, not what its tag names now — else the
    /// name as given. Pure.
    package nonisolated static func pinnedName(_ name: String, digest: String?) -> String {
        guard var reference = DockerImageReference(name), let digest = digest ?? reference.digest else { return name }
        reference.tag = nil
        reference.digest = digest
        return reference.familiar
    }

    /// Scan, from elsewhere (a pod's image, 3.12): its Vulnerabilities tab
    /// on the Images section, scanned — only now, when asked. An image the
    /// engine hasn't is asked first, then pulled (the engine's platform)
    /// and scanned once it is here: Scout scans the engine's own copy.
    package func scanImage(named name: String, digest: String? = nil, from origin: String) {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        error = nil
        filter = ""
        section = .images
        Task { [weak self] in
            // The page may have just opened: its engine reached, its images read now.
            for _ in 0..<20 where self?.docker.engine == nil { try? await Task.sleep(for: .milliseconds(250)) }
            guard let self else { return }
            guard let engine = self.docker.engine else {
                self.error = "Docker isn't running: \(name) can't be pulled or scanned."
                return
            }
            let images = (try? await engine.images()) ?? self.docker.images
            self.docker.load(.images)
            self.scanOrAsk(name, digest: digest, from: origin, images: images)
        }
    }

    private func scanOrAsk(_ name: String, digest: String?, from origin: String, images: [ImageSummary]) {
        let pinned = Self.pinnedName(name, digest: digest)
        if let image = Self.localImage(named: name, digest: digest, in: images) {
            // Pinned, it is scanned by its digest: its tag may name another image.
            let byDigest = (digest ?? DockerImageReference(name)?.digest) != nil
            scanVulnerabilities(image, as: byDigest ? pinned : image.tags.first ?? name)
            return
        }
        let stale = pinned != name && Self.localImage(named: name, digest: nil, in: images) != nil
        actions?.confirm(
            "Pull \(pinned) to scan it?",
            "\(origin) runs it, and this engine hasn't got it"
                + (stale ? " — its \(name) here is another image, built or pulled at another time" : "")
                + ". Scout scans the engine's own copy: it is pulled first, for this engine's platform, "
                + "then scanned — Scout sends its packages to Docker's service, signed in as you.",
            "Pull and Scan"
        ) { [weak self] in self?.pullThenScan(name, digest: digest) }
    }

    /// `name` pulled — by its digest when known — then scanned once the
    /// engine lists it.
    package func pullThenScan(_ name: String, digest: String?) {
        let pinned = Self.pinnedName(name, digest: digest)
        pull(pinned)
        guard pulls[pinned] != nil else {
            error = docker.engine == nil ? "Docker isn't running: \(pinned) can't be pulled." : "\(pinned) couldn't be pulled."
            return
        }
        Task { [weak self] in
            // A pull takes as long as it takes; the page's own row says how it goes.
            while self?.pulls[pinned]?.done == false {
                try? await Task.sleep(for: .milliseconds(250))
                if Task.isCancelled { return }
            }
            guard self?.pulls[pinned]?.error == nil else { return }
            for _ in 0..<40 {
                guard let page = self else { return }
                if let image = Self.localImage(named: pinned, digest: digest, in: page.docker.images) {
                    if page.section == .images { page.scanVulnerabilities(image, as: pinned) }
                    return
                }
                try? await Task.sleep(for: .milliseconds(250))
            }
            self?.error = "\(pinned) was pulled, but the engine doesn't list it: scan it from Images."
        }
    }

    /// `docker login` in a tab: the credentials are the CLI's, in its
    /// config.json, whichever engine.
    package func signInToDocker() { actions?.run("docker login", nil) }

    // MARK: MCP Toolkit

    package func loadMCPToolkit() {
        Task {
            let clients = await DockerMCPToolkit.read(endpoint: docker.endpoint)
            if clients != mcpClients { mcpClients = clients }
        }
    }

    /// Connects an agent to the Toolkit's gateway, or disconnects it — in
    /// a terminal tab: it rewrites that agent's own config.
    package func toggleMCP(_ client: MCPToolkitClient) {
        actions?.run(DockerMCPToolkit.command(client, connect: !client.connected), nil)
    }

    // MARK: Builds

    /// The builds `buildx history` keeps, read again now.
    package func loadBuilds() {
        Task { await readBuilds() }
    }

    /// `docker` for builds: a test's stub; in a test process or an
    /// isolated run only a scenario's stub (`DockerCLI.override`), never the
    /// user's Docker; else the CLI, told this page's engine.
    package var buildsCLI: DockerCLI? {
        if let buildsCLIOverride { return buildsCLIOverride }
        if AppEnvironment.isIsolated || NSClassFromString("XCTestCase") != nil {
            return DockerCLI.override.map { DockerCLI(executable: $0, endpoint: docker.endpoint) }
        }
        return DockerCLI(endpoint: docker.endpoint)
    }

    /// How often the list is read while the section shows: each read
    /// spawns the CLI, its plugin and a connection to BuildKit — over ssh,
    /// a connection of its own.
    package var buildInterval: TimeInterval {
        if let buildPoll { return buildPoll }
        if case .ssh = docker.endpoint?.address { return 10 }
        return 3
    }

    /// The list read every `buildInterval` while the section shows (`on`),
    /// so a build started anywhere — a tab, an agent, compose — is there
    /// while it runs. A read that fails stops it until the section shows
    /// again, or a read that doesn't (Read Again, a build's end): an old
    /// buildx says so once, not every few seconds.
    package func watchBuilds(_ on: Bool) {
        buildsWatched = on
        guard on != (buildWatch != nil) else { return }
        buildWatch?.cancel()
        buildWatch = nil
        guard on else { return }
        buildWatch = Task { [weak self] in
            while !Task.isCancelled {
                guard let interval = await self?.pollBuilds() else { break }
                try? await Task.sleep(for: .seconds(interval))
            }
            // Stopped by a failed read, not by `watchBuilds(false)`: the
            // next read that works starts it again.
            if !Task.isCancelled { self?.buildWatch = nil }
        }
    }

    /// One read: the interval to the next, nil to stop.
    private func pollBuilds() async -> TimeInterval? {
        await readBuilds() ? buildInterval : nil
    }

    /// Reads the list; false when it couldn't. The list changes only when
    /// it did; a running build is selected when nothing is, once.
    @discardableResult
    package func readBuilds() async -> Bool {
        guard !readingBuilds else { return true }
        guard let cli = buildsCLI else {
            buildsError =
                AppEnvironment.isIsolated || NSClassFromString("XCTestCase") != nil
                ? "This run reads builds only from a scenario's stub." : "docker isn't on this Mac: builds are read with docker buildx."
            return false
        }
        readingBuilds = true
        defer { readingBuilds = false }
        do {
            let read = DockerBuildRecord.parse(try await cli.run(["buildx", "history", "ls", "--format", "json"], timeout: 30))
            if read != builds { builds = read }
            if buildsError != nil { buildsError = nil }
            // The detail's build: whether its record still runs.
            if let session = buildSession, let record = read.first(where: { $0.shortRef == session.ref }) { session.record(running: record.running) }
            if buildSelection.isEmpty, let running = read.first(where: \.running), !autoSelected.contains(running.id) {
                autoSelected.insert(running.id)
                buildSelection = [running.id]
            }
            if buildsWatched, buildWatch == nil { watchBuilds(true) }
            return true
        } catch is CancellationError {
            return false
        } catch {
            let said = error.localizedDescription
            buildsError =
                said.contains("unknown command") || said.contains("is not a docker command")
                ? "docker buildx history isn't there: a build's history needs buildx 0.20 or later." : "docker buildx history: \(said)"
            return false
        }
    }

    /// Asked first, as every removal is: a record is BuildKit's only account
    /// of how a build went. A running one's is BuildKit's until it ends.
    package func confirmRemove(builds: [DockerBuildRecord]) {
        let removable = builds.filter { !$0.running }
        guard !removable.isEmpty else { return }
        askDestroying(
            .remove,
            removable.count == 1 ? "Remove the record of “\(removable[0].name)”?" : "Remove \(removable.count) build records?",
            removable.count == 1
                ? "Its steps, their output and how it went leave buildx's history. What it built stays."
                : "Their steps, their output and how they went leave buildx's history. What they built stays.", "Remove"
        ) { [weak self] in
            for build in removable { self?.removeBuild(build) }
        }
    }

    package func removeBuild(_ build: DockerBuildRecord) {
        if refusedReadOnly("Remove the build") { return }
        guard let cli = buildsCLI else { return }
        Task {
            do {
                _ = try await cli.run(["buildx", "history", "rm", build.shortRef], timeout: 30)
                buildSelection.remove(build.id)
                loadBuilds()
            } catch {
                self.error = "Remove the build: \(error.localizedDescription)"
            }
        }
    }

    // MARK: Export and import

    /// An image to make a helper from: it never runs, so any will do —
    /// a small one if there is one.
    package func helperImage() async -> String? { await docker.engine?.anyImage() }

    /// Long work on the page — an export, an import, a commit: `what` said
    /// while it runs, its answer once it is done, or why it failed.
    package func transfer(_ what: String, _ work: @escaping () async throws -> String) {
        transferring = what
        Task {
            do {
                cleaned = try await work()
            } catch {
                self.error = "\(what): \(error.localizedDescription)"
            }
            transferring = nil
        }
    }

    package func exportContainer(_ container: ContainerSummary, to file: URL) {
        transfer("Exporting \(container.name)") { [docker] in
            guard let engine = docker.engine else { throw DockerError.unreachable("Docker isn't running.") }
            let bytes = try await engine.export(container: container.Id, to: file)
            return "\(container.name)'s filesystem: \(DockerBytes.string(bytes)) in \(file.lastPathComponent)."
        }
    }

    package func saveImage(_ image: ImageSummary, to file: URL) {
        let name = image.tags.first ?? image.Id
        transfer("Saving \(name)") { [docker] in
            guard let engine = docker.engine else { throw DockerError.unreachable("Docker isn't running.") }
            let bytes = try await engine.save(image: name, to: file)
            return "\(name): \(DockerBytes.string(bytes)) in \(file.lastPathComponent) — docker load takes it back."
        }
    }

    package func exportVolume(_ volume: VolumeSummary, to file: URL) {
        transfer("Exporting \(volume.shortName)") { [weak self, docker] in
            guard let engine = docker.engine, let image = await self?.helperImage() else { throw DockerError.noHelperImage }
            let bytes = try await engine.export(volume: volume.Name, to: file, using: image)
            return "\(volume.shortName): \(DockerBytes.string(bytes)) in \(file.lastPathComponent)."
        }
    }

    package func importVolume(_ name: String, from file: URL) {
        if refusedReadOnly("Import into \(name)") { return }
        transfer("Importing into \(name)") { [weak self, docker] in
            guard let engine = docker.engine, let image = await self?.helperImage() else { throw DockerError.noHelperImage }
            try await engine.import(volume: name, from: file, using: image)
            docker.load(.volumes)
            return "\(file.lastPathComponent) is in the volume \(name)."
        }
    }

    /// A copy under another name: exported, then imported.
    package func cloneVolume(_ volume: VolumeSummary, as name: String) {
        if refusedReadOnly("Clone \(volume.shortName)") { return }
        transfer("Cloning \(volume.shortName)") { [weak self, docker] in
            guard let engine = docker.engine, let image = await self?.helperImage() else { throw DockerError.noHelperImage }
            let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-clone-\(UUID().uuidString).tar")
            defer { try? FileManager.default.removeItem(at: file) }
            try await engine.export(volume: volume.Name, to: file, using: image)
            try await engine.import(volume: name, from: file, using: image)
            docker.load(.volumes)
            return "\(volume.shortName) copied into \(name)."
        }
    }

    // MARK: Files on the Mac

    /// The project's compose file in the editor.
    package func editComposeFile(_ project: ComposeProject) {
        if project.planned, let folder = project.workingDir {
            guard let file = ComposeProjects.composeFile(in: URL(fileURLWithPath: folder)) else {
                error = "\(project.name)'s compose file isn't in \((folder as NSString).abbreviatingWithTildeInPath) any more."
                return
            }
            actions?.edit(file)
            return
        }
        guard let file = project.configFiles.first(where: { !ports.isOurs($0) && FileManager.default.fileExists(atPath: $0) }) else {
            error = "\(project.name)'s compose file isn't on this Mac\(project.configFiles.first.map { " (\($0))" } ?? "")."
            return
        }
        actions?.edit(URL(fileURLWithPath: file))
    }

    /// What Compose makes of the project's files — variables filled in,
    /// overrides merged — as `docker compose config` writes it, in the
    /// editor: a copy, so editing it changes nothing, and it goes when its
    /// tab closes. A copy is a file, and a secret never lands on disk: env
    /// files' contents aren't asked for, and what Compose filled in from
    /// the variables is masked (`ComposeConfig.masked`).
    package func showResolvedConfig(_ project: ComposeProject) {
        guard let cli = DockerCLI(endpoint: docker.endpoint) else {
            error = "docker isn't on this Mac, so Compose can't be asked."
            return
        }
        let folder = project.workingDir.map { URL(fileURLWithPath: $0) }
        let endpoint = docker.endpoint
        Task {
            // Its override as its files are now, if it has one.
            await ports.refresh(for: project, endpoint: endpoint)
            // One before it runs is its folder's files, as `up` reads them:
            // no `-p` (a name read earlier may be stale), no `-f` — unless
            // its checkout has ports of its own: then as its Up has them.
            let kept = ports.override(of: project)
            let arguments: [String]
            if project.planned, let kept {
                arguments = ["compose", "-p", kept.project] + ports.files(for: project).flatMap { ["-f", $0] } + ["config"]
            } else {
                arguments = (project.planned ? ["compose"] : ComposeFacts.arguments(project, files: ports.files(for: project))) + ["config"]
            }
            let place = (project.planned && kept == nil ? folder : nil) ?? FileManager.default.homeDirectoryForCurrentUser
            do {
                let yaml = try await cli.composeConfig(arguments, in: place, timeout: 30)
                let masked = ComposeConfig.masked(yaml, secrets: folder.map(ComposeConfig.dotEnvSecrets(in:)) ?? [])
                let copy = AppEnvironment.supportDirectory.appendingPathComponent("Compose", isDirectory: true)
                    .appendingPathComponent("\(project.name).resolved.yaml")
                try FileManager.default.createDirectory(at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
                let header = "# docker compose config — \(project.name)\(folder.map { ", from \($0.path)" } ?? ""). A copy, secrets masked: editing it changes nothing.\n"
                try (header + masked).write(to: copy, atomically: true, encoding: .utf8)
                actions?.showCopy(copy)
            } catch {
                self.error = "Compose config: \(ComposeConfig.message(error))"
            }
        }
    }

    /// The engine's own settings in the editor: made `{}` when Docker
    /// Desktop has none yet; applied when it restarts.
    package func editEngineConfig() {
        guard let file = docker.runtime.configFile(context: docker.endpoint?.context) else {
            error = "\(docker.runtime.name) keeps its settings elsewhere."
            return
        }
        if !FileManager.default.fileExists(atPath: file.path), docker.runtime == .dockerDesktop {
            try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? Data("{}\n".utf8).write(to: file)
        }
        guard FileManager.default.fileExists(atPath: file.path) else {
            error = "\(file.path) isn't there."
            return
        }
        actions?.edit(file)
    }

    // MARK: Run

    /// The Run window's command, in a terminal tab where it pulls and starts.
    package func run(_ spec: DockerRunSpec) {
        runSpec = nil
        guard !spec.image.isEmpty else { return }
        let line = spec.line(prefix: DockerCommands.prefix(for: docker.endpoint))
        guardedChange("Run \(spec.image)") { [weak self] in self?.actions?.run(line, nil) }
    }

    /// What would make `container` again, as a `docker run` (its image's
    /// own env and command left out).
    package func runSpec(like container: ContainerSummary) async -> DockerRunSpec? {
        guard let engine = docker.engine, let detail = try? await engine.container(container.Id) else { return nil }
        let image = (try? await engine.imageConfig(container.ImageID ?? container.Image)) ?? (env: [], command: [])
        return DockerRunSpec.from(container, detail, imageEnv: image.env, imageCommand: image.command)
    }

    package func copyRunCommand(_ container: ContainerSummary) {
        Task {
            guard let spec = await runSpec(like: container) else { return }
            actions?.copy(spec.line(prefix: DockerCommands.prefix(for: docker.endpoint)))
        }
    }

    /// The Run window, filled in as `container` was made — a new name.
    package func runAnother(like container: ContainerSummary) {
        if refusedReadOnly("Run Another Like It") { return }
        Task {
            guard var spec = await runSpec(like: container) else { return }
            spec.name = ""
            runSpec = spec
        }
    }

    // MARK: Images

    /// A public image down, its progress shown as it comes. One the engine
    /// may not pull alone (a private registry) says so; a terminal tab,
    /// where the credential helper signs in, can. `platform`: that variant
    /// of it (an emulated image's native one), shown as `image (platform)`;
    /// an image without one says so.
    package func pull(_ name: String, platform: DockerPlatform? = nil) {
        let image = name.trimmingCharacters(in: .whitespaces)
        guard !image.isEmpty else { return }
        guardedChange("Pull \(image)") { [weak self] in self?.pullNow(image, platform: platform) }
    }

    /// A pull already asked about (one, or Pull Updates' all at once).
    private func pullNow(_ name: String, platform: DockerPlatform? = nil) {
        let image = name.trimmingCharacters(in: .whitespaces)
        let key = platform.map { "\(image) (\($0.description))" } ?? image
        guard !image.isEmpty, let engine = docker.engine, pulls[key]?.done != false else { return }
        pulls[key] = DockerPull(image: key)
        Task {
            do {
                for try await progress in engine.pull(image, platform: platform?.description) { pulls[key]?.add(progress) }
                pulls[key]?.done = true
                docker.load(.images)
            } catch {
                pulls[key]?.error = Self.pullError(error.localizedDescription, image: image, platform: platform)
                pulls[key]?.done = true
            }
        }
    }

    /// What a pull's failure says: where credentials are, or that no such
    /// variant exists (the classic store's words, then containerd's).
    package nonisolated static func pullError(_ message: String, image: String, platform: DockerPlatform?) -> String {
        if let platform, message.contains("no matching manifest") || message.contains("no match for platform") {
            return "\(image) has no \(platform.description) variant — build one for it, or use another image."
        }
        let auth = message.contains("unauthorized") || message.contains("denied") || message.contains("authentication")
        let command = platform.map { "docker pull --platform \($0.description) \(image)" } ?? "docker pull \(image)"
        return auth ? "\(message) — pull it in a terminal tab (\(command)), where your credentials are." : message
    }

    package func dismissPull(_ image: String) { pulls[image] = nil }

    // MARK: Updates

    /// Check for Updates on images: each of their tags' registries asked
    /// once (`DockerImageUpdates.check`). `report`: where what it says
    /// goes — the page's banners when nil, the panel's own line else.
    package func checkUpdates(images: [ImageSummary], report: ((String) -> Void)? = nil) {
        guard !updates.running else { return }
        Task { await checkUpdates(references: images.flatMap(\.tags), report: report) }
    }

    /// On a project: its services' images, as its containers name them —
    /// kept for when they no longer do. What its files build isn't the
    /// registry's: they are read first (a plan's say it themselves).
    package func checkUpdates(_ project: ComposeProject, report: ((String) -> Void)? = nil) {
        guard !updates.running else { return }
        Task {
            let built = project.planned ? nil : await loadComposeFacts(project)?.built.map(Set.init)
            await checkUpdates(references: Array(updates.record(project, built: built).values), report: report)
        }
    }

    private func checkUpdates(references: [String], report: ((String) -> Void)?) async {
        guard let outcome = await updates.check(references), !outcome.cancelled else { return }
        if let failure = outcome.failure {
            let said = "Check for Updates: " + failure
            if let report { report(said) } else { error = said }
        } else if outcome.asked == 0 {
            let said = "Nothing to ask a registry about: built or tagged here, or not pulled yet."
            if let report { report(said) } else { cleaned = said }
        }
    }

    /// Pull Updates: each tag whose registry names another image now. The
    /// engine pulls without credentials: Docker Hub's through it, with its
    /// progress (`pull`); another registry's in a terminal tab, where the
    /// CLI signs in as it did for the check.
    package func pullUpdates(images: [ImageSummary]) {
        var seen = Set<String>()
        var hub: [String] = []
        var elsewhere: [String] = []
        for tag in images.flatMap(\.tags) where updates.state(of: tag) == .available {
            guard let reference = DockerImageReference(tag), let key = reference.key, seen.insert(key).inserted else { continue }
            if reference.domain == "docker.io" { hub.append(tag) } else { elsewhere.append(tag) }
        }
        guard !hub.isEmpty || !elsewhere.isEmpty else { return }
        let all = hub + elsewhere
        guardedChange(all.count == 1 ? "Pull \(all[0])" : "Pull \(all.count) images") { [weak self] in
            guard let self else { return }
            for tag in hub { self.pullNow(tag) }
            if !elsewhere.isEmpty { self.actions?.run(DockerCommands.pull(elsewhere, endpoint: self.docker.endpoint), nil) }
        }
    }

    /// A project's: `docker compose pull <services>` in a tab in its
    /// folder, its files as the store says them. Up then recreates them.
    package func pullUpdates(_ project: ComposeProject) {
        let services = updates.summary(of: project).available.map(\.service)
        guard !services.isEmpty else { return }
        guardedChange("Pull \(project.name)'s updates") { [weak self] in
            self?.runCompose(project, "pull", services: services, in: project.workingDir.map { URL(fileURLWithPath: $0) })
        }
    }

    /// Docker Hub's images for a term, through the engine — only when
    /// asked, and only a name Hub could have (`hubTerm`); none when it
    /// can't reach Hub.
    package func searchHub(_ typed: String) async -> [DockerEngine.SearchResult] {
        guard let term = Self.hubTerm(typed) else { return [] }
        return (try? await docker.engine?.search(term)) ?? []
    }

    /// What of a name typed to pull may be asked of Docker Hub: nothing
    /// with a registry in it (`ghcr.io/…`, `localhost:5000/…`, an ECR
    /// account's host) — the engine sends that to the registry, and half
    /// typed (`123456789012.dkr`) it would go to Hub as a word — and
    /// nothing with a tag or digest, already chosen. Pure.
    package nonisolated static func hubTerm(_ typed: String) -> String? {
        let term = typed.trimmingCharacters(in: .whitespaces).lowercased()
        guard term.count >= 2, !term.contains(":"), !term.contains("@"), !term.contains(" ") else { return nil }
        let first = String(term.split(separator: "/", maxSplits: 1, omittingEmptySubsequences: false).first ?? "")
        guard !first.isEmpty, !first.contains("."), first != "localhost", !first.allSatisfy(\.isNumber) else { return nil }
        return term
    }

    package func tag(_ image: ImageSummary, as name: String) {
        let (repository, tag) = DockerEngine.split(name.trimmingCharacters(in: .whitespaces))
        guardedChange("Tag \(image.tags.first ?? image.shortID) as \(repository):\(tag)") { [weak self] in
            Task {
                guard let self else { return }
                do {
                    try await self.docker.engine?.tag(image: image.Id, repository: repository, tag: tag)
                    self.docker.load(.images)
                } catch {
                    self.error = "Tag \(image.shortID): \(error.localizedDescription)"
                }
            }
        }
    }

    /// Images, asked first. One a stopped container was made from is
    /// removed with force (the container stays, by its id); one a running
    /// container uses isn't offered.
    package func confirmRemove(images: [ImageSummary]) {
        let removable = images.filter { image in !docker.containers(using: image).contains { $0.state.isUp } }
        guard !removable.isEmpty else { return }
        let names = removable.map { $0.tags.first ?? $0.shortID }
        askDestroying(
            .remove,
            removable.count == 1 ? "Remove “\(names[0])”?" : "Remove \(removable.count) images?",
            "Their layers go unless another image shares them. An image is pulled or built again when it is next needed.", "Remove"
        ) { [weak self] in
            guard let self else { return }
            Task {
                for image in removable {
                    do {
                        try await self.docker.engine?.remove(image: image.Id, force: !self.docker.containers(using: image).isEmpty)
                        self.imageSelection.remove(image.Id)
                    } catch {
                        self.error = "Remove \(image.tags.first ?? image.shortID): \(error.localizedDescription)"
                    }
                }
                // After they went, not as they go.
                self.docker.load(.images)
            }
        }
    }

    // MARK: Volumes and networks

    /// Volumes no container mounts, asked first: their data goes with them.
    package func confirmRemove(volumes: [VolumeSummary]) {
        let removable = volumes.filter { docker.containers(mounting: $0).isEmpty }
        guard !removable.isEmpty else { return }
        askDestroying(
            .remove,
            removable.count == 1 ? "Remove the volume “\(removable[0].shortName)”?" : "Remove \(removable.count) volumes?",
            "Their data is deleted, and can't be brought back.", "Remove"
        ) { [weak self] in
            guard let self else { return }
            Task {
                for volume in removable {
                    // Its Files tab's helper holds it, and every other helper
                    // on it: the engine would refuse. Each waited for till it
                    // is gone, and none made again meanwhile.
                    self.removingVolumes.insert(volume.Name)
                    if self.volumeFiles?.volume == volume.Name { await self.closeVolumeFiles()?.value }
                    await DockerHelpers.remove(mounting: volume.Name, on: self.docker.engine)
                    do {
                        try await self.docker.engine?.remove(volume: volume.Name)
                        self.volumeSelection.remove(volume.Name)
                    } catch {
                        self.error = "Remove \(volume.shortName): \(error.localizedDescription)"
                    }
                    self.removingVolumes.remove(volume.Name)
                }
                // One that stayed shows its Files again.
                self.updateVolumeFiles()
                self.docker.load(.volumes)
            }
        }
    }

    package func confirmRemove(networks: [NetworkSummary]) {
        let removable = networks.filter { !$0.isBuiltIn && docker.containers(on: $0).isEmpty }
        guard !removable.isEmpty else { return }
        askDestroying(
            .remove,
            removable.count == 1 ? "Remove the network “\(removable[0].Name)”?" : "Remove \(removable.count) networks?",
            "Nothing is on them. Compose makes its own again at the next up.", "Remove"
        ) { [weak self] in
            guard let self else { return }
            Task {
                for network in removable {
                    do {
                        try await self.docker.engine?.remove(network: network.Id)
                        self.networkSelection.remove(network.Id)
                    } catch {
                        self.error = "Remove \(network.Name): \(error.localizedDescription)"
                    }
                }
                self.docker.load(.networks)
            }
        }
    }

    // MARK: Clean Up

    /// What Clean Up would remove with the choices made.
    package var cleanPlan: DockerPrunePlan {
        DockerPrunePlan.make(
            cleanChoice, containers: docker.containers, images: docker.images, volumes: docker.volumes, networks: docker.networks,
            buildCache: docker.diskUsage?.BuildCache ?? [])
    }

    /// Everything Clean Up lists needs reading first.
    package func prepareCleanUp() {
        for resource in [DockerModel.Resource.images, .volumes, .networks] { docker.load(resource) }
    }

    /// The engine's prunes, in the order that frees most: containers first,
    /// so their images and volumes are unused by the time those go.
    package func cleanUp() {
        cleaning = false
        let name = engineGuard?.name ?? ""
        guarded(.prune, "Clean Up \(name)?", "What nothing uses on the production engine \(name) is removed, as listed.", "Clean Up") { [weak self] in
            self?.cleanUpNow()
        }
    }

    private func cleanUpNow() {
        guard let engine = docker.engine else { return }
        let choice = cleanChoice
        // A volume a helper holds is in use, and a prune leaves it.
        let volumes = choice.volumes ? cleanPlan.volumes.map(\.Name) : []
        cleaning = false
        Task {
            var freed = 0
            var removed = 0
            removingVolumes.formUnion(volumes)
            if let shown = volumeFiles?.volume, volumes.contains(shown) { await closeVolumeFiles()?.value }
            for volume in volumes { await DockerHelpers.remove(mounting: volume, on: engine) }
            do {
                if choice.containers { removed += try await engine.prune(.containers).ContainersDeleted?.count ?? 0 }
                if choice.images {
                    let report = try await engine.prune(.images, everythingUnused: choice.allImages)
                    freed += report.SpaceReclaimed ?? 0
                    removed += report.ImagesDeleted?.filter { $0.Deleted != nil }.count ?? 0
                }
                if choice.volumes {
                    let report = try await engine.prune(.volumes, everythingUnused: choice.namedVolumes)
                    freed += report.SpaceReclaimed ?? 0
                    removed += report.VolumesDeleted?.count ?? 0
                    volumeSelection.subtract(report.VolumesDeleted ?? [])
                }
                if choice.networks { removed += try await engine.prune(.networks).NetworksDeleted?.count ?? 0 }
                if choice.buildCache { freed += try await engine.prune(.buildCache).SpaceReclaimed ?? 0 }
                cleaned = "Removed \(removed), freed \(DockerBytes.string(freed))."
            } catch {
                self.error = "Clean Up: \(error.localizedDescription)"
            }
            removingVolumes.subtract(volumes)
            // One the prune left shows its Files again.
            updateVolumeFiles()
            await docker.reload()
            prepareCleanUp()
        }
    }
}
