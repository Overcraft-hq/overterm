import Foundation

/// What a credential looks like on its own, with no name beside it to say
/// so: the shapes vendors give their tokens. One list, read wherever text
/// is shown that may carry one and no env says which values are secret —
/// a screenshot's page text today (`ScreenshotMask`); a selection handed to
/// an agent, a terminal's screen later. Pure.
///
/// Every shape is found where it starts a word (no letter, digit, `_` or
/// `-` before it) and matched whole: what is hidden is the token, not the
/// line around it. A shape is a heuristic — a token of a shape not listed
/// here passes.
extension Secrets {
    package struct TokenShape: Sendable {
        /// What it is, said where a match is counted.
        package let name: String
        /// An ICU regular expression (`NSRegularExpression`).
        package let pattern: String
    }

    package static let tokenShapes: [TokenShape] = [
        // header.payload.signature, each base64url; the header's `{"` is `eyJ`.
        TokenShape(name: "JWT", pattern: #"(?<![A-Za-z0-9_-])eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]+"#),
        TokenShape(name: "GitHub token", pattern: #"(?<![A-Za-z0-9_-])gh[pousr]_[A-Za-z0-9]{20,}"#),
        TokenShape(name: "GitHub fine-grained token", pattern: #"(?<![A-Za-z0-9_-])github_pat_[A-Za-z0-9_]{20,}"#),
        // OpenAI's (`sk-`, `sk-proj-`, `sk-svcacct-`), Anthropic's (`sk-ant-`),
        // OpenRouter's (`sk-or-`), Stripe's secret keys (`sk_live_`, `sk_test_`)
        // by their prefix; a bare `sk-` only with an upper- and a lowercase
        // letter and a digit in it, as a key's random part has — a
        // kebab-case name (`sk-payments-worker-deployment`) is no key.
        TokenShape(
            name: "API secret key",
            pattern:
                #"(?<![A-Za-z0-9_-])(?:sk-(?:proj|ant|svcacct|admin|or)-|sk_(?:live|test)_)[A-Za-z0-9_-]{20,}|(?<![A-Za-z0-9_-])sk-(?=[A-Za-z0-9_-]*[0-9])(?=[A-Za-z0-9_-]*[A-Z])(?=[A-Za-z0-9_-]*[a-z])[A-Za-z0-9_-]{20,}"#
        ),
        TokenShape(name: "AWS access key", pattern: #"(?<![A-Za-z0-9])(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[A-Z0-9]{16}(?![A-Za-z0-9])"#),
        TokenShape(name: "Slack token", pattern: #"(?<![A-Za-z0-9_-])xox[abeprs]-[A-Za-z0-9-]{10,}"#),
        TokenShape(name: "GitLab token", pattern: #"(?<![A-Za-z0-9_-])glpat-[A-Za-z0-9_-]{20,}"#),
        // A private key's block whole, armour included; one whose end isn't
        // in the same text runs to the text's end.
        TokenShape(
            name: "private key",
            pattern: #"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----|[\s\S]*)"#),
    ]

    private static let tokenShapeRegexes: [NSRegularExpression] = tokenShapes.compactMap { try? NSRegularExpression(pattern: $0.pattern) }

    /// Every token-shaped stretch of `text`, in UTF-16 offsets (the DOM's),
    /// in order and apart: overlapping matches are joined.
    package static func tokenRanges(in text: String) -> [NSRange] {
        let whole = NSRange(location: 0, length: (text as NSString).length)
        var found: [NSRange] = []
        for (index, regex) in tokenShapeRegexes.enumerated() where mayHoldShape(index, text) {
            found += regex.matches(in: text, range: whole).map(\.range)
        }
        return joined(found)
    }

    /// What each of `tokenShapes` can't match without, case and all: a
    /// pane's whole scrollback is read for them at every save, and most of
    /// it holds none of these.
    private static let tokenShapeNeedles: [[[UInt8]]] = [
        ["eyJ"], ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"], ["github_pat_"], ["sk-", "sk_"],
        ["AKIA", "ASIA", "AGPA", "AIDA", "AROA", "ANPA"], ["xox"], ["glpat-"], ["-----BEGIN "],
    ].map { $0.map { Array($0.utf8) } }

    /// Whether shape `index` could match `text`; a shape past the needles' list always runs.
    private static func mayHoldShape(_ index: Int, _ text: String) -> Bool {
        guard tokenShapeNeedles.count == tokenShapeRegexes.count, index < tokenShapeNeedles.count else { return true }
        return tokenShapeNeedles[index].contains { hasBytes(text, $0) }
    }

    /// Every place one of `values` stands in `text` (an env's secret
    /// values: `Secrets.values(in:)`), in UTF-16 offsets, joined as above.
    package static func valueRanges(_ values: [String], in text: String) -> [NSRange] {
        let string = text as NSString
        var found: [NSRange] = []
        for value in Set(values) where !value.isEmpty {
            var search = NSRange(location: 0, length: string.length)
            while search.length > 0 {
                let range = string.range(of: value, options: .literal, range: search)
                guard range.location != NSNotFound else { break }
                found.append(range)
                let next = range.location + max(range.length, 1)
                search = NSRange(location: next, length: string.length - next)
            }
        }
        return joined(found)
    }

    /// `ranges` sorted, the ones that touch or overlap made one.
    package static func joined(_ ranges: [NSRange]) -> [NSRange] {
        var out: [NSRange] = []
        for range in ranges.filter({ $0.length > 0 }).sorted(by: { $0.location < $1.location }) {
            if let last = out.last, range.location <= NSMaxRange(last) {
                out[out.count - 1] = NSRange(location: last.location, length: max(NSMaxRange(last), NSMaxRange(range)) - last.location)
            } else {
                out.append(range)
            }
        }
        return out
    }
}
