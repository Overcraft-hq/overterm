import Foundation

/// The Public Suffix List (publicsuffix.org), ICANN's and the private
/// section alike, bundled by `Scripts/fetch-public-suffix.sh`: a host's
/// registrable domain — "eTLD+1" — as browsers find it, so the tenants of
/// one hosting service (`*.a.run.app`, `*.compute-1.amazonaws.com`,
/// `*.app.github.dev`…) are never one site. Pure but for `bundled`'s read.
package struct BrowserPublicSuffixes: Sendable {
    private var rules: Set<String> = []
    private var wildcards: Set<String> = []
    private var exceptions: Set<String> = []

    /// The list's text: a rule a line, `//` comments, `*.` and `!` rules.
    package init(text: String) {
        for raw in text.split(whereSeparator: \.isNewline) {
            let line = raw.split(whereSeparator: \.isWhitespace).first.map(String.init)?.lowercased() ?? ""
            if line.isEmpty || line.hasPrefix("//") { continue }
            if line.hasPrefix("!") {
                exceptions.insert(String(line.dropFirst()))
            } else if line.hasPrefix("*.") {
                wildcards.insert(String(line.dropFirst(2)))
            } else {
                rules.insert(line)
            }
        }
    }

    package var isEmpty: Bool { rules.isEmpty && wildcards.isEmpty }

    /// How many labels of `labels` are its public suffix, by the list's
    /// algorithm: an exception wins, else the longest rule, else `*`.
    private func suffixLength(_ labels: [String]) -> Int {
        var longest = 1
        for count in 1...labels.count {
            let name = labels.suffix(count).joined(separator: ".")
            if exceptions.contains(name) { return count - 1 }
            if rules.contains(name) { longest = max(longest, count) }
            if count < labels.count, wildcards.contains(name) { longest = max(longest, count + 1) }
        }
        return longest
    }

    /// `www.example.co.uk` → `example.co.uk`; nil for a public suffix itself.
    package func registrableDomain(_ host: String) -> String? {
        let labels = host.lowercased().split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        guard !labels.isEmpty, !labels.contains(where: \.isEmpty) else { return nil }
        let suffix = suffixLength(labels)
        guard labels.count > suffix else { return nil }
        return labels.suffix(suffix + 1).joined(separator: ".")
    }

    /// The app's copy, read once: the bundle's, or — run from the package
    /// (a test) — the checkout's. Empty when neither is there, and then
    /// only exact hosts match.
    package static let bundled: BrowserPublicSuffixes = {
        let name = "public-suffix/public_suffix_list.dat"
        var candidates: [URL] = []
        if let resources = Bundle.main.resourceURL { candidates.append(resources.appendingPathComponent(name)) }
        candidates.append(
            URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
                .deletingLastPathComponent().appendingPathComponent("Resources/\(name)"))
        for url in candidates {
            if let text = try? String(contentsOf: url, encoding: .utf8) { return BrowserPublicSuffixes(text: text + "\n" + missing) }
        }
        return BrowserPublicSuffixes(text: "")
    }()

    /// Hosting and tunnelling services that give each customer a name of
    /// their own but aren't on the list yet: each host there matches only
    /// itself. Rules in the list's own form.
    package static let missing = """
        *.gitpod.io
        gitpod.io
        *.devtunnels.ms
        devtunnels.ms
        app.github.dev
        github.dev
        *.webcontainer.io
        webcontainer.io
        stackblitz.io
        glitch.me
        railway.app
        loca.lt
        localtunnel.me
        serveo.net
        lhr.life
        loclx.io
        """
}
