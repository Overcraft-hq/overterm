import XCTest

@testable import Overterm
@testable import OvertermCore

/// Is there a newer Overterm, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): versions compared, the latest release's JSON read,
/// its SHA-256 found, a download's check said, a newer bundle under the
/// running app, the changelog's entries and the "What's new" chip, and the
/// Homebrew cask's app. gh's problems are not recorded: the Rust app asks
/// GitHub without gh. Every address and path here is made up.
final class UpdatesAnswerTests: XCTestCase {
    static let versions = [
        "1.9.3", "1.10.0", "1.14.0", "1.14.1", "2.0.0", "1.99.99", "1.2", "1.2.3.4", "v1.2.3", "", "abc", "1.2.x",
        "3.0.0-preview.1", "3.0.0-preview.2", "3.0.0", "0.0.0",
    ]

    func testNewer() {
        var cases: [SharedAnswers.Case] = []
        for candidate in Self.versions {
            for current in Self.versions {
                cases.append(.init(["candidate": candidate, "current": current], UpdateChecker.isNewer(candidate, than: current)))
            }
        }
        SharedAnswers.check("updates", "newer", cases)
    }

    static func release(_ release: UpdateChecker.Release) -> [String: Any] {
        [
            "version": release.version, "url": release.url?.absoluteString as Any? ?? NSNull(), "dmgName": release.dmgName as Any? ?? NSNull(),
            "dmgDigest": release.dmgDigest as Any? ?? NSNull(),
        ]
    }

    func testLatest() {
        let hex = String(repeating: "ab", count: 32)
        let other = String(repeating: "cd", count: 32)
        let bodies = [
            #"{"tag_name":"v1.15.0","html_url":"https://github.com/acme/app/releases/tag/v1.15.0","assets":[{"name":"notes.txt"},{"name":"Overterm-1.15.0.dmg"}]}"#,
            #"{"tag_name":"1.15.0"}"#,
            #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":"sha256:\#(hex.uppercased())"}],"body":"SHA-256 `Overterm-1.7.0.dmg`: `\#(other)`"}"#,
            #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":null}],"body":"Notes\nSHA-256 `Overterm-1.7.0.dmg`: `\#(other)`\n"}"#,
            #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":"md5:abc"}],"body":"SHA-256 `Other.dmg`: `\#(other)`"}"#,
            #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":"sha256:xyz"}]}"#,
            #"{"tag_name":"v1.7.0","assets":[{"name":"a.dmg"},{"name":"b.dmg","digest":"sha256:\#(hex)"}]}"#,
            #"{"tag_name":"v","assets":[]}"#,
            #"{"tag_name":"vv2.0.0","html_url":null,"assets":null,"body":null}"#,
            #"{"html_url":"https://github.com/acme/app"}"#,
            #"{"tag_name":7}"#,
            #"{"tag_name":"v1.0.0","assets":[{"digest":"sha256:\#(hex)"}]}"#,
            #"[]"#,
            #"not json"#,
            #""#,
        ]
        let cases = bodies.map { body -> SharedAnswers.Case in
            let answer: Any
            if let release = try? UpdateChecker.parse(latest: Data(body.utf8)) {
                answer = Self.release(release)
            } else {
                answer = ["error": true]
            }
            return .init(["json": body], answer)
        }
        SharedAnswers.check("updates", "latest", cases)
    }

    func testDigests() {
        let hex = String(repeating: "ab", count: 32)
        let texts = [hex, hex.uppercased(), "  \(hex)  ", "\t\(hex)", String(hex.dropLast()), hex + "a", "xyz", "", String(repeating: "g", count: 64)]
        SharedAnswers.check("updates", "sha256-hex", texts.map { .init(["text": $0], UpdateChecker.sha256Hex($0) as Any? ?? NSNull()) })
        let other = String(repeating: "cd", count: 32)
        let notes: [(String, String)] = [
            ("SHA-256 `Overterm-1.7.0.dmg`: `\(other)`", "Overterm-1.7.0.dmg"),
            ("Notes\n\nSHA-256 `Overterm-1.7.0.dmg`: `\(other)`\nmore", "Overterm-1.7.0.dmg"),
            ("SHA-256 `Other.dmg`: `\(other)`", "Overterm-1.7.0.dmg"),
            ("SHA-256 `Overterm-1.7.0.dmg`: `short`\nSHA-256 `Overterm-1.7.0.dmg`: `\(other)`", "Overterm-1.7.0.dmg"),
            ("SHA-256 `Overterm-1.7.0.dmg`: `\(other)", "Overterm-1.7.0.dmg"),
            ("- SHA-256 `Overterm-1.7.0.dmg`: `\(other.uppercased())` (checked)", "Overterm-1.7.0.dmg"),
            ("SHA-256 `a.dmg`: `\(other)`\r\n", "a.dmg"),
            ("", "a.dmg"),
        ]
        SharedAnswers.check(
            "updates", "notes-digest", notes.map { .init(["body": $0.0, "name": $0.1], UpdateChecker.notesDigest($0.0, name: $0.1) as Any? ?? NSNull()) })
    }

    static let checks: [(String, UpdateChecker.DownloadCheck?)] = [
        ("matched", .matched), ("unpublished", .unpublished), ("mismatched", .mismatched(found: String(repeating: "0", count: 64))),
        ("unreadable", .unreadable), ("none", nil),
    ]

    func testSaid() {
        var refusals: [SharedAnswers.Case] = []
        var downloaded: [SharedAnswers.Case] = []
        for (key, check) in Self.checks {
            for name in ["Overterm-1.7.0.dmg", "a b.dmg"] {
                if let check {
                    refusals.append(.init(["check": key, "name": name], UpdateChecker.refusal(check, name: name) as Any? ?? NSNull()))
                }
                downloaded.append(.init(["check": key, "name": name], UpdateChecker.downloadedText(name, check: check)))
            }
        }
        SharedAnswers.check("updates", "refusal", refusals)
        SharedAnswers.check("updates", "downloaded-text", downloaded)
    }

    func testInstalledWords() {
        let builds: [(String, String, String)] = [
            ("2.0.2", "900", "aaa"), ("2.0.3", "910", "bbb"), ("2.0.2", "901", "bbb"), ("2.0.2", "890", "bbb"), ("2.0.1", "950", "bbb"),
            ("2.0.2", "", "bbb"), ("2.0.2", "900", "aaa"), ("2.0.2", "x", "ccc"), ("2.0.2", "900", "ddd"),
        ]
        var cases: [SharedAnswers.Case] = []
        let running = UpdateChecker.Build(version: "2.0.2", number: "900", commit: "aaa")
        for (index, disk) in builds.enumerated() {
            let build = UpdateChecker.Build(version: disk.0, number: disk.1, commit: disk.2)
            cases.append(
                .init(
                    [
                        "case": index, "running": ["version": running.version, "number": running.number, "commit": running.commit],
                        "disk": ["version": build.version, "number": build.number, "commit": build.commit],
                    ],
                    UpdateChecker.installedWords(running: running, disk: build) as Any? ?? NSNull()))
        }
        SharedAnswers.check("updates", "installed-words", cases)
    }

    static let changelog = """
        # Changelog

        Preamble.

        ## 1.6.9 — 2026-11-28

        - this one
        - and more
          continued
        * not a line

        ## 1.6.8 — 2026-11-26

        - skipped

        ## 1.6.7 — 2026-11-20

        ## 1.6.6 — 2026-11-18

        - skipped too

        ## 1.6.5 — 2026-11-10

        - ran before
        ##1.6.4
        - not a heading's
        """

    func testChangelog() {
        let texts = ["main": Self.changelog, "empty": "", "heading only": "# Changelog\n", "crlf": "## 1.0.0\r\n- a\r\n- b\r\n"]
        var entry: [SharedAnswers.Case] = []
        var entries: [SharedAnswers.Case] = []
        for (key, text) in texts.sorted(by: { $0.key < $1.key }) {
            for version in ["1.6.9", "1.6.8", "1.6.7", "1.6.5", "9.9.9", "1.0.0", ""] {
                entry.append(.init(["text": key, "version": version], Changelog.entry(for: version, in: text)))
            }
            for last in [nil, "1.6.5", "1.6.4", "1.6.8", "1.6.9", "1.7.0", "1.0.0", ""] as [String?] {
                for current in ["1.6.9", "1.6.8", "2.0.0", "1.0.0"] {
                    let found = Changelog.entries(after: last, through: current, in: text).map { ["version": $0.version, "lines": $0.lines] as [String: Any] }
                    entries.append(.init(["text": key, "last": last as Any? ?? NSNull(), "current": current], found))
                }
            }
        }
        SharedAnswers.check("updates", "changelog-entry", entry)
        SharedAnswers.check("updates", "changelog-entries", entries)
    }

    func testWhatsNew() {
        var cases: [SharedAnswers.Case] = []
        for from in [nil, "", "1.6.5", "1.6.8", "1.6.9"] as [String?] {
            for seen in [nil, "1.6.9", "1.6.5"] as [String?] {
                for current in ["1.6.9", "1.6.8"] {
                    for enabled in [true, false] {
                        for text in [Self.changelog, nil] as [String?] {
                            cases.append(
                                .init(
                                    [
                                        "from": from as Any? ?? NSNull(), "seen": seen as Any? ?? NSNull(), "current": current, "enabled": enabled,
                                        "changelog": text != nil,
                                    ],
                                    UpdateChecker.whatsNew(from: from, seen: seen, changelog: text, current: current, enabled: enabled) as Any? ?? NSNull()))
                        }
                    }
                }
            }
        }
        SharedAnswers.check("updates", "whats-new", cases)
    }

    func testPendingFrom() {
        let launches: [FirstRun.Launch] = [.fresh, .same, .upgraded(from: nil), .upgraded(from: "1.6.5"), .upgraded(from: "1.6.8"), .upgraded(from: "1.6.9")]
        var cases: [SharedAnswers.Case] = []
        for launch in launches {
            for remembered in [nil, "", "1.6.1", "1.6.5", "1.6.8"] as [String?] {
                for seen in [nil, "1.6.5", "1.6.8"] as [String?] {
                    for current in [nil, "1.6.10", "1.6.8"] as [String?] {
                        cases.append(
                            .init(
                                [
                                    "launch": OnboardingAnswerTests.launch(launch), "remembered": remembered as Any? ?? NSNull(), "seen": seen as Any? ?? NSNull(),
                                    "current": current as Any? ?? NSNull(),
                                ],
                                UpdateChecker.pendingFrom(launch: launch, remembered: remembered, seen: seen, current: current) as Any? ?? NSNull()))
                    }
                }
            }
        }
        SharedAnswers.check("updates", "pending-from", cases)
    }

    func testCask() {
        let home = "/Users/person"
        let caskroom = "/opt/homebrew/Caskroom/overterm"
        let bundles = [
            "/Applications/Overterm.app", "/Users/person/Applications/Overterm.app", "/opt/homebrew/Caskroom/overterm/1.7.0/Overterm.app",
            "/opt/homebrew/Caskroom/overterm", "/opt/homebrew/Caskroom/overterm-dev/Overterm.app", "/Users/person/Downloads/Overterm.app",
            "/Applications/Overterm Dev.app", "/Applications/Overterm.app/",
        ]
        SharedAnswers.check(
            "updates", "cask-app",
            bundles.map { .init(["bundle": $0, "caskroom": caskroom, "home": home], UpdateChecker.isCaskApp($0, caskroom: caskroom, home: home)) })
        let present: [[String]] = [[], ["/opt/homebrew/Caskroom/overterm"], ["/usr/local/Caskroom/overterm"], ["/usr/local/Caskroom/overterm", "/opt/homebrew/Caskroom/overterm"]]
        SharedAnswers.check(
            "updates", "caskroom", present.map { paths in .init(["exists": paths], UpdateChecker.caskroom(exists: { paths.contains($0) }) as Any? ?? NSNull()) })
    }
}
