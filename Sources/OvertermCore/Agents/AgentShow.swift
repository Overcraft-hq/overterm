import Foundation

/// Something an agent shows the person (MCP-G13, `ui_open_file` and
/// `ui_open_review`): a file of its pane's checkout at a line, or a review
/// tab of that checkout. Pure: the path's check, where it goes, the card's
/// words and the rate.
///
/// **Never the keyboard.** Whatever an agent opens never takes the keyboard
/// from what the person is typing in, nor the selected tab
/// (`placement`): with the pane's window in front, its tab the one shown
/// and nothing over the body, a file opens in the editor beside the
/// terminal and a review joins the strip as a tab, unshown — the keyboard
/// stays where it was. Anywhere else (another app in front, another tab,
/// a page over the body, the person typing in the editor), it is offered:
/// an Inbox card in Overterm's words with the pane's tab marked, whose
/// Open does it then. One offer a pane — a newer one takes its place.
package struct AgentShow: Equatable, Sendable {
    package enum Target: Equatable, Sendable {
        /// A file, resolved inside the checkout; `relative` as the card says it.
        case file(path: String, relative: String, line: Int?)
        case review(ReviewSource)
    }

    package let target: Target
    /// The pane's checkout, resolved, when the call was made: opened in it
    /// alone, never in another the pane moved to while a card waited.
    package let checkout: String

    package init(target: Target, checkout: String) {
        self.target = target
        self.checkout = checkout
    }

    // MARK: The card's words — Overterm's, from the checked arguments

    package var title: String {
        switch target {
        case .file: "An agent wants to show you a file"
        case .review: "An agent wants to show you a review"
        }
    }

    package var detail: String {
        let folder = (checkout as NSString).lastPathComponent
        switch target {
        case .file(_, let relative, let line): return "\(relative)\(line.map { ", line \($0)" } ?? "") in \(folder)"
        case .review(let source): return "\(source.title) — \(source.subtitle), in \(folder)"
        }
    }

    package var button: String {
        switch target {
        case .file: "Open File"
        case .review: "Open Review"
        }
    }

    package static let notNow = "Not Now"

    /// What the agent reads back.
    package var opened: String {
        switch target {
        case .file(_, let relative, let line): "Opened \(relative)\(line.map { " at line \($0)" } ?? "") in the editor beside your terminal."
        case .review(let source): "Opened a review tab of \(source.title) beside your terminal's tab."
        }
    }

    package var offered: String {
        "The person isn't looking at your tab now: Overterm offered it as a card in their Inbox, with your tab marked. Nothing else to do — they open it when they choose."
    }

    // MARK: Where it goes

    package enum Placement: Equatable, Sendable {
        /// Opened beside the terminal, the keyboard left where it is.
        case beside
        /// Offered: the Inbox's card, the tab marked.
        case offer
    }

    /// What the window looks like when an agent asks.
    package struct Scene: Equatable, Sendable {
        /// The app active and the pane's window key.
        package var windowInFront: Bool
        /// The pane's tab is the selected one.
        package var tabShown: Bool
        /// A page (Settings, Docker…), a review, the Agents overview or Peek over the body.
        package var pageOver: Bool
        /// The editor's text has the keyboard: a file opened there would
        /// change what is under the person's typing.
        package var typingInEditor: Bool

        package init(windowInFront: Bool, tabShown: Bool, pageOver: Bool, typingInEditor: Bool) {
            self.windowInFront = windowInFront
            self.tabShown = tabShown
            self.pageOver = pageOver
            self.typingInEditor = typingInEditor
        }
    }

    /// Beside only where the person is already looking at the pane's tab
    /// and nothing of theirs would move; everywhere else an offer.
    package static func placement(_ target: Target, in scene: Scene) -> Placement {
        guard scene.windowInFront, scene.tabShown, !scene.pageOver else { return .offer }
        if case .file = target, scene.typingInEditor { return .offer }
        return .beside
    }

    // MARK: The path

    package struct Refusal: Error, Equatable {
        package let message: String
        package init(_ message: String) { self.message = message }
    }

    /// The longest path taken.
    package static let maxPath = 1024
    /// The highest line taken.
    package static let maxLine = 10_000_000

    /// `path` — relative to the checkout, or absolute inside it — resolved
    /// with `realpath`, a regular file inside the resolved checkout: never
    /// `~`, a NUL, a `.git` folder's file, or a symlink that leads out.
    /// `realpath` and `isFile` are the disk's; a test's stand-ins.
    package static func resolve(
        _ path: String, checkout: String, realpath: (String) -> String?, isFile: (String) -> Bool
    ) -> Result<(path: String, relative: String), Refusal> {
        let trimmed = path.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return .failure(Refusal("ui_open_file needs “path”: a file of your checkout.")) }
        guard trimmed.count <= maxPath, !trimmed.contains("\u{0}"), !trimmed.hasPrefix("~"),
            !trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
        else { return .failure(Refusal("“\(printable(trimmed))” isn't a path Overterm opens.")) }
        guard let top = realpath(checkout) else { return .failure(Refusal("Your checkout can't be read.")) }
        let joined = trimmed.hasPrefix("/") ? trimmed : (checkout as NSString).appendingPathComponent(trimmed)
        guard let resolved = realpath(joined) else { return .failure(Refusal("No such file in your checkout: \(printable(trimmed)).")) }
        guard resolved.hasPrefix(top + "/") else { return .failure(Refusal("“\(printable(trimmed))” is outside your checkout: only its own files are opened.")) }
        let relative = String(resolved.dropFirst(top.count + 1))
        guard !relative.split(separator: "/").contains(".git") else {
            return .failure(Refusal("“\(printable(trimmed))” is git's own, not a file of your checkout."))
        }
        guard isFile(resolved) else { return .failure(Refusal("“\(printable(trimmed))” isn't a file.")) }
        return .success((resolved, relative))
    }

    /// A line from a call: nil when not given; refused below 1 or past `maxLine`.
    package static func line(_ value: Any?) -> Result<Int?, Refusal> {
        guard let value, !(value is NSNull) else { return .success(nil) }
        guard let number = value as? Int, (1...maxLine).contains(number) else {
            return .failure(Refusal("ui_open_file's line is a number from 1."))
        }
        return .success(number)
    }

    // MARK: The review

    /// What `ui_open_review` asks for, checked — refs still to be verified by git.
    package enum ReviewAsk: Equatable, Sendable {
        /// The checkout's branch against its base, uncommitted changes and all.
        case branch
        case uncommitted
        case range(base: String, head: String)
        case pullRequest(Int)
    }

    package static let reviewKinds = ["branch", "uncommitted", "range", "pull_request"]

    package static func reviewAsk(_ arguments: [String: Any]) -> Result<ReviewAsk, Refusal> {
        let kind = arguments["kind"] as? String ?? "branch"
        switch kind {
        case "branch": return .success(.branch)
        case "uncommitted": return .success(.uncommitted)
        case "range":
            let head = (arguments["head"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "HEAD"
            guard let base = arguments["base"] as? String, isRef(base), isRef(head) else {
                return .failure(Refusal("A range review needs “base” (and “head”, HEAD by default): branch names, tags or commits."))
            }
            return .success(.range(base: base, head: head))
        case "pull_request":
            guard let number = arguments["number"] as? Int, (1...100_000_000).contains(number) else {
                return .failure(Refusal("A pull request review needs its “number”."))
            }
            return .success(.pullRequest(number))
        default:
            return .failure(Refusal("ui_open_review's kind is one of: " + reviewKinds.joined(separator: ", ") + "."))
        }
    }

    /// A ref as git takes one on a command line and nothing else: a branch,
    /// a tag, a commit, `HEAD~2` — never an option, a pathspec or a range.
    package static func isRef(_ ref: String) -> Bool {
        guard (1...200).contains(ref.count), !ref.hasPrefix("-"), !ref.contains(".."), !ref.hasSuffix(".lock"), !ref.hasSuffix("/") else {
            return false
        }
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._/-~^@+")
        return ref.unicodeScalars.allSatisfy(allowed.contains)
    }

    // MARK: The rate

    /// At most `limit` a pane in any `window` seconds; older times dropped.
    package struct Rate: Equatable, Sendable {
        package static let limit = 6
        package static let window: TimeInterval = 60

        private var times: [String: [Date]] = [:]

        package init() {}

        /// Whether `pane` may show one more now — counted when it may.
        package mutating func take(pane: String, now: Date) -> Bool {
            var recent = (times[pane] ?? []).filter { now.timeIntervalSince($0) < Self.window }
            guard recent.count < Self.limit else {
                times[pane] = recent
                return false
            }
            recent.append(now)
            times[pane] = recent
            return true
        }

        package static var refused: String {
            "Too many things shown: at most \(limit) a minute from one pane. Say it in your answer instead, or wait a moment."
        }
    }

    /// Every character visible, at most 200 of them.
    private static func printable(_ text: String) -> String {
        String(String(text.unicodeScalars.map { CharacterSet.controlCharacters.contains($0) ? "?" : Character($0) }).prefix(200))
    }
}
