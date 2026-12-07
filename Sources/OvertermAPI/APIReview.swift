import SwiftUI

/// What a review changes of the API (API-N9): the Bruno requests it adds,
/// changes or removes, and the files that look like the API's routes. Pure.
package enum APIReview {
    package struct Request: Equatable, Identifiable {
        /// Its path in the checkout.
        package let path: String
        package let kind: ChangedFile.Kind
        package var id: String { path }

        package var said: String {
            switch kind {
            case .added, .untracked: "added"
            case .deleted: "removed"
            case .renamed: "moved"
            default: "changed"
            }
        }
    }

    /// The requests a review changes: `.bru` files that are requests —
    /// not an environment, a folder's or the collection's own settings.
    package static func requests(_ files: [ChangedFile]) -> [Request] {
        files.compactMap { file in
            let path = file.path
            let name = (path as NSString).lastPathComponent
            guard path.hasSuffix(".bru"), !["folder.bru", "collection.bru"].contains(name), !path.contains("/environments/"),
                !path.hasPrefix("environments/")
            else { return nil }
            return Request(path: path, kind: file.kind)
        }
    }

    /// Source files that look like an API's routes, handlers or schema:
    /// by their folder or name, never read.
    package static func routes(_ files: [ChangedFile]) -> [String] {
        let words = ["route", "router", "controller", "handler", "endpoint", "openapi", "swagger", "/api/", "graphql", ".proto"]
        let code: Set<String> = ["swift", "go", "py", "rb", "ts", "js", "java", "kt", "cs", "php", "rs", "ex", "yaml", "yml", "json", "graphql", "proto"]
        return files.map(\.path).filter { path in
            let lower = "/" + path.lowercased()
            guard code.contains((path as NSString).pathExtension.lowercased()) else { return false }
            return words.contains { lower.contains($0) }
        }
    }

    /// Why a run can't be posted as a pull request's results, nil when it
    /// can: only a run of the pull request's head commit, its collection's
    /// files as committed there, is that pull request's.
    /// - Parameters:
    ///   - runHead: the checkout's HEAD as the run started.
    ///   - changed: whether the collection's files differed from it then
    ///     (nil: git couldn't say).
    ///   - pullRequestHead: the head commit gh says the pull request has.
    package static func postRefusal(runHead: String?, changed: Bool?, pullRequestHead: String?, checkout: String) -> String? {
        guard let pullRequestHead, !pullRequestHead.isEmpty else {
            return "gh didn't say which commit the pull request is at, so the run can't be said to be of its code: Reload the review, then run again."
        }
        guard let runHead else {
            return "git couldn't say which commit \(checkout) was at when the run started: nothing was posted."
        }
        guard sameCommit(runHead, pullRequestHead) else {
            return "The run was of \(checkout) at \(runHead.prefix(7)), not the pull request's head \(pullRequestHead.prefix(7)): check that commit out there, run again, then post."
        }
        switch changed {
        case .some(false): return nil
        case .some(true):
            return "\(checkout)'s requests weren't all committed when the run started, so the run isn't of the pull request's code: commit or put them back, run again, then post."
        case .none: return "git couldn't say whether \(checkout)'s requests were committed when the run started: nothing was posted."
        }
    }

    /// Two commits the same — one may be abbreviated, never under 7.
    package static func sameCommit(_ a: String, _ b: String) -> Bool {
        let a = a.lowercased()
        let b = b.lowercased()
        guard min(a.count, b.count) >= 7 else { return false }
        return a.hasPrefix(b) || b.hasPrefix(a)
    }

    /// The comment a run's report is posted as (Post Results to the Pull
    /// Request): said whose code it ran, masked as agents are told it.
    package static func comment(report markdown: String, checkout: String, head: String?) -> String {
        let at = head.map { " at `\(String($0.prefix(12)))`" } ?? ""
        return "#### API requests run by Overterm\n\nIn the checkout `\(checkout)`\(at), the collection's requests this change touches:\n\n" + markdown
    }
}

/// What the review's API section asks the window to do.
package struct APIReviewActions {
    /// The changed requests that are still there, run in the review's
    /// checkout's Runner.
    package var run: (ReviewModel) -> Void = { _ in }
    /// The Runner's last run of the review's requests, as a comment on the
    /// pull request — shown first.
    package var post: (ReviewModel) -> Void = { _ in }
    /// A request, in the editor.
    package var open: (ReviewModel, String) -> Void = { _, _ in }
    /// The pull request the review is of, if any.
    package var pullRequest: (ReviewModel) -> Int? = { _ in nil }
    /// Whether the Runner's last run is of this review's requests.
    package var hasRun: (ReviewModel) -> Bool = { _ in false }

    package init(
        run: @escaping (ReviewModel) -> Void = { _ in }, post: @escaping (ReviewModel) -> Void = { _ in },
        open: @escaping (ReviewModel, String) -> Void = { _, _ in }, pullRequest: @escaping (ReviewModel) -> Int? = { _ in nil },
        hasRun: @escaping (ReviewModel) -> Bool = { _ in false }
    ) {
        self.run = run
        self.post = post
        self.open = open
        self.pullRequest = pullRequest
        self.hasRun = hasRun
    }
}

/// The review's API section (API-N9), above its diff: the requests the
/// change touches, Run in the review's checkout, and the results posted
/// to the pull request. Nothing when it touches none.
package struct APIReviewSectionView: View {
    @ObservedObject package var review: ReviewModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: APIReviewActions
    @State private var expanded = true

    package init(review: ReviewModel, theme: ChromeTheme, actions: APIReviewActions) {
        self._review = ObservedObject(wrappedValue: review)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
    }

    package var body: some View {
        let requests = APIReview.requests(review.files)
        if Settings.shared.apiEnabled, !requests.isEmpty {
            let routes = APIReview.routes(review.files)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Button {
                        expanded.toggle()
                    } label: {
                        Image(systemName: expanded ? "chevron.down" : "chevron.right").font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text3)
                    Label("API", systemImage: "arrow.left.arrow.right").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                    Text(verbatim: requests.count == 1 ? "1 request changed" : "\(requests.count) requests changed")
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.text2)
                    if !routes.isEmpty {
                        Text(verbatim: routes.count == 1 ? "· 1 file of its routes" : "· \(routes.count) files of its routes")
                            .font(.system(size: ChromeMetrics.text(11.5)))
                            .foregroundStyle(theme.text3)
                            .help(routes.prefix(20).joined(separator: "\n"))
                    }
                    Spacer()
                    Button("Run in This Checkout") { actions.run(review) }
                        .disabled(!requests.contains { $0.kind != .deleted })
                        .help("The changed requests, in the Runner, as they are in this checkout — its files now")
                        .accessibilityIdentifier("review.api.run")
                    if actions.pullRequest(review) != nil {
                        Button("Post Results to the Pull Request…") { actions.post(review) }
                            .disabled(!actions.hasRun(review))
                            .help("The Runner's results, masked, as a comment — shown to you first")
                            .accessibilityIdentifier("review.api.post")
                    }
                }
                if expanded {
                    ForEach(requests.prefix(30)) { request in
                        HStack(spacing: 6) {
                            Text(verbatim: request.said)
                                .font(.system(size: ChromeMetrics.text(10.5), weight: .medium))
                                .foregroundStyle(request.kind == .deleted ? DiffColors.removed : theme.text3)
                                .frame(width: 56, alignment: .leading)
                            Button {
                                actions.open(review, request.path)
                            } label: {
                                Text(verbatim: request.path).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).lineLimit(1).truncationMode(.middle)
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(theme.text)
                            .disabled(request.kind == .deleted)
                        }
                    }
                    if requests.count > 30 {
                        Text(verbatim: "… and \(requests.count - 30) more").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    }
                }
            }
            .font(.system(size: ChromeMetrics.text(11.5)))
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .accessibilityIdentifier("review.api")
            Rectangle().fill(theme.border).frame(height: 1)
        }
    }
}
