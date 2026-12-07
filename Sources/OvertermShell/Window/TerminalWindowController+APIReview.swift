import AppKit

// MARK: A review's API section (API-N9)

extension TerminalWindowController {
    package var apiReviewActions: APIReviewActions {
        APIReviewActions(
            run: { [weak self] review in self?.runAPIReview(review) },
            post: { [weak self] review in self?.postAPIReview(review) },
            open: { [weak self] review, path in self?.openInEditor(review.root.appendingPathComponent(path)) },
            pullRequest: { [weak self] review in self?.terraformReviewPullRequest(review) },
            hasRun: { [weak self] review in
                guard let self, let run = review.apiRun else { return false }
                let runner = self.apiWorkspace.runner
                return runner.runID == run && runner.hasRun && !runner.isRunning
            })
    }

    /// The requests the review changes that are still there, in the
    /// Runner: the review's checkout's files as they are now — asked first
    /// on production as any run is (API-G1).
    package func runAPIReview(_ review: ReviewModel) {
        guard Settings.shared.apiEnabled else { return NSSound.beep() }
        let urls = APIReview.requests(review.files).filter { $0.kind != .deleted }.map { review.root.appendingPathComponent($0.path) }
            .filter { FileManager.default.fileExists(atPath: $0.path) }
        for url in urls { apiWorkspace.ensureLoaded(for: url) }
        guard let first = urls.first, let collection = apiWorkspace.collection(containing: first) else {
            return alert("Nothing to run", "None of the requests this review changes is in a Bruno collection of this checkout.")
        }
        // One collection a run: the first's — a change touching two runs each in turn.
        let items = urls.compactMap { collection.item(at: $0) }
        guard !items.isEmpty else { return alert("Nothing to run", "The changed requests aren't in “\(collection.name)” as it was read.") }
        let title = "\(collection.name) — \(review.title)"
        Task { @MainActor [weak self, weak review] in
            // Which commit the run is of, read before it starts: Post
            // compares it with the pull request's head.
            let head = await Self.commit(of: "HEAD", in: collection.root)
            let status = try? await Git.run(["--no-optional-locks", "status", "--porcelain", "--", "."], in: collection.root)
            guard let self else { return }
            self.apiWorkspace.confirmRun(items, title: title, in: collection) { [weak self, weak review] environment in
                guard let self else { return }
                review?.apiRunSecrets = self.apiWorkspace.secretValues(of: collection)
                review?.apiRunHead = head
                review?.apiRunChanged = status.map { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
                let id = self.apiWorkspace.runner.run(items, title: title, in: collection, workspace: self.apiWorkspace, environment: environment)
                review?.apiRun = id
                self.hideReviewPage(focus: false)
                self.rightPane.mode = .runner
                if self.diffItem?.isCollapsed == true { self.toggleDiff(nil) }
                self.updateRightPaneVisibility()
            }
        }
    }

    /// The Runner's run of the review's requests, as a comment on its pull
    /// request: masked as agents are told it, shown first, posted by `gh`.
    package func postAPIReview(_ review: ReviewModel) {
        guard let pullRequest = reviewPullRequest(review) else { return NSSound.beep() }
        let number = pullRequest.number
        let runner = apiWorkspace.runner
        guard let run = review.apiRun, runner.runID == run, runner.hasRun, !runner.isRunning else {
            return alert("Nothing to post", "Run the changed requests first: the comment is the Runner's results of that run.")
        }
        let checkout = runner.collectionRoot.map { $0.lastPathComponent } ?? review.root.lastPathComponent
        if let refusal = APIReview.postRefusal(
            runHead: review.apiRunHead, changed: review.apiRunChanged, pullRequestHead: pullRequest.head, checkout: checkout)
        {
            return alert("Not the pull request's code", refusal)
        }
        // The run's own collection's secrets — as it started, and what its
        // scripts set since —, whichever checkout the workspace shows now.
        let collection = apiWorkspace.collections.first { $0.root == runner.collectionRoot }
        let secrets = Set(review.apiRunSecrets + (collection.map(apiWorkspace.secretValues(of:)) ?? []) + apiWorkspace.allSecretValues())
        let report = Secrets.maskTokens(in: APIRunReport.markdown(runner.report, secrets: Array(secrets))).text
        Task { @MainActor [weak self] in
            guard let self else { return }
            let text = APIReview.comment(report: report, checkout: checkout, head: review.apiRunHead)
            let confirmation = WriteConfirmation(
                title: "Post to pull request #\(number)?", scope: "GitHub · a comment everyone who can read the pull request sees", production: false,
                detail: "Posted as it reads here, masked as agents are told it:\n\n" + text, button: "Post")
            guard await confirmation.ask(on: self.window) != nil else { return }
            do {
                _ = try await GitHub.run(["pr", "comment", "\(number)", "--body", text], in: review.root, timeout: 60)
            } catch {
                self.alert("Not posted", error.localizedDescription)
            }
        }
    }
}
