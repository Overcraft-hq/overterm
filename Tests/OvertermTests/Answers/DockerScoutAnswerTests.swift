import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What Overterm reads of Docker Scout, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): its SARIF, a package URL, the words of a report and
/// a failure, the list's filter and Scout's progress. Every input is made up.
final class DockerScoutAnswerTests: XCTestCase {
    private static func finding(_ finding: DockerScoutFinding) -> [String: Any] {
        [
            "vulnerability": finding.vulnerability, "severity": finding.severity.title, "score": orNull(finding.score.map(DockerScoutReport.score)),
            "package": package(finding.package), "affected": orNull(finding.affected), "fixedIn": orNull(finding.fixedIn),
            "advisory": orNull(finding.advisory?.absoluteString), "summary": orNull(finding.summary),
            "epss": orNull(finding.epss.map { String(format: "%.6f", $0) }), "id": finding.id, "fixable": finding.fixable,
        ]
    }

    private static func package(_ package: DockerScoutPackage) -> [String: Any] {
        [
            "purl": orNull(package.purl), "type": orNull(package.type), "namespace": orNull(package.namespace), "name": package.name,
            "version": orNull(package.version), "displayName": package.displayName, "reference": package.reference,
        ]
    }

    private static var fixture: String {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent(
            "Fixtures/scout-cves.sarif.json")
        return (try? String(contentsOf: url, encoding: .utf8)) ?? ""
    }

    private static func one(_ rule: String, _ result: String) -> String {
        #"{"runs":[{"tool":{"driver":{"rules":["# + rule + #"]}},"results":["# + result + #"]}]}"#
    }

    private static var reports: [String] {
        [
            fixture, fixture + "\nWhat's next:\n    View base image update recommendations → docker scout recommendations x\n",
            fixture + "\nWhat's next: {see docs}\n", "    ✓ SBOM of image already cached, 245 packages indexed\n" + fixture,
            #"""
            {"version":"2.1.0","runs":[{"tool":{"driver":{"fullName":"Docker Scout","name":"docker scout","version":"v0.6.0","rules":[
              {"id":"GMS-2023-418","name":"GolangPackageVulnerability","shortDescription":{"text":"Improper rendering of text nodes in golang.org/x/net/html"},
               "helpUri":"https://dso.docker.com/cve/GMS-2023-418","help":{"text":"Improper rendering of text nodes in golang.org/x/net/html\n  Package : net\n  Affected range : <0.7.0\n"},
               "properties":{"affected_version":"<0.7.0","cvssV3_severity":"UNSPECIFIED","fixed_version":"0.7.0","tags":["UNSPECIFIED"]}}]}},
              "results":[{"ruleId":"GMS-2023-418","ruleIndex":0,"kind":"fail","level":"none",
               "message":{"text":"  Vulnerability   : GMS-2023-418\n  Severity        : UNSPECIFIED\n  Package         : net 0.3.1-0.20221206200815-1e63c2f08a10\n  Affected range  : <0.7.0\n  Fixed version   : 0.7.0\n  EPSS Score      : 0.00045\n"}}]}]}
            """#,
            "", "{}", "<html>", #"{"runs":"x"}"#, #"{"version":"2.1.0","runs":[{"tool":"#,
            #"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"docker scout","rules":[]}},"results":[]}]}"#,
            one(#"{"id":"CVE-1","properties":{"security-severity":7.5,"cvssV3_severity":"HIGH"}}"#, #"{"ruleId":"CVE-1","ruleIndex":0}"#),
            one(#"{"id":"CVE-1","properties":{"security-severity":"n/a"}}"#, #"{"ruleId":"CVE-1"}"#),
            one(#"{"id":"CVE-1","properties":{"security-severity":42}}"#, #"{"ruleId":"CVE-1"}"#),
            one(#"{"id":"CVE-1","properties":{"security-severity":true}}"#, #"{"ruleId":"CVE-1"}"#),
            #"{"runs":[{"tool":{"driver":{"rules":[{"id":"CVE-1","properties":{"fixed_version":"1.1"}},{"id":"CVE-2","properties":{"fixed_version":"2.2"}}]}},"results":[{"ruleId":"CVE-2","ruleIndex":9},{"ruleId":"CVE-2","ruleIndex":0}]}]}"#,
            one(#"{"id":"CVE-1"}"#, #"{"level":"error"}"#), one(#"{"id":"CVE-1"}"#, #"{"ruleIndex":0,"level":"warning"}"#),
            one(#"{"id":"CVE-2024-1","helpUri":"javascript:alert(1)"}"#, #"{"ruleId":"CVE-2024-1"}"#),
            one(#"{"id":"X-1","helpUri":"file:///etc/passwd"}"#, #"{"ruleId":"X-1"}"#),
            one(#"{"id":"GHSA-ab cd"}"#, #"{"ruleId":"GHSA-ab cd","level":"note"}"#),
            #"{"runs":[{"tool":{"driver":{"rules":"x","version":3}},"results":[7,{"ruleId":5},{"ruleId":"CVE-9","message":"x"}]}]}"#,
            one(
                #"{"id":"CVE-3","properties":{"purls":["pkg:deb/debian/tar@1.34"],"affected_version":"<1.35","fixed_version":"1.35","cvssV3_severity":"LOW"}}"#,
                #"{"ruleId":"CVE-3","ruleIndex":0}"#),
            one(
                #"{"id":"CVE-4","shortDescription":{"text":"CVE-4"},"fullDescription":{"text":"  a   full\n description "},"help":{"text":"---\nx"},"properties":{"fixed_version":"Not Fixed","tags":["Moderate"]}}"#,
                #"{"ruleId":"CVE-4","message":{"text":"Package : pkg:npm/left-pad@1.0.0\nFixed version : -\nSeverity: negligible"}}"#),
            one(
                #"{"id":"CVE-5","help":{"text":"\#(String(repeating: "word ", count: 120))"}}"#,
                #"{"ruleId":"CVE-5","level":"odd","message":{"text":"Package : solo\nAffected range: >=1"}}"#),
        ]
    }

    func testReports() {
        SharedAnswers.check(
            "docker", "scout-report",
            Self.reports.map { output in
                guard let report = DockerScoutReport.parse(output) else { return SharedAnswers.Case(["output": output], NSNull()) }
                let ordered = DockerScoutFilter().groups(report.findings).flatMap(\.findings)
                return SharedAnswers.Case(
                    ["output": output],
                    [
                        "findings": report.findings.map(Self.finding), "dropped": report.dropped, "scoutVersion": orNull(report.scoutVersion),
                        "counts": DockerScoutSeverity.allCases.map { report.count($0) }, "fixable": report.fixable, "packages": report.packages,
                        "shortSummary": report.shortSummary, "sentence": report.sentence, "lines": report.lines(ordered),
                        "linesShort": report.lines(ordered, limit: 3), "linesBudget": report.lines(ordered, characters: 300),
                    ])
            })
    }

    func testPackages() {
        let purls = [
            "pkg:deb/debian/shadow@1%3A4.8.1-1?os_distro=bullseye&os_name=debian&os_version=11", "pkg:npm/%40babel/traverse@7.22.5",
            "pkg:golang/golang.org/x/net@v0.17.0", "pkg:maven/io.netty/netty-codec-http2@4.1.100.Final",
            "pkg:pypi/django@1.11.1?repository_url=https://x.example/simple#src/django", "pkg:npm/@babel/core", "not-a-purl", "pkg:", "PKG:Apk/alpine/x@",
            " pkg:rpm/fedora/curl@7.0 ", "pkg:/x", "pkg://deb//a//b@1", "pkg:deb/%zz/bad@%E9", "pkg:alpm/arch/pacman@6",
        ]
        SharedAnswers.check(
            "docker", "scout-purl", purls.map { SharedAnswers.Case(["purl": $0], orNull(DockerScoutPackage(purl: $0).map(Self.package))) })
        let messages: [String?] = ["net 0.3.1-0.2022", "pkg:apk/alpine/busybox@1.36.1-r2", "solo", "  ", nil, " a b  c ", " 1.0", "x "]
        SharedAnswers.check(
            "docker", "scout-package-message",
            messages.map { SharedAnswers.Case(["message": orNull($0)], orNull(DockerScoutPackage.from(message: $0).map(Self.package))) })
        let words: [String?] = ["CRITICAL", " high ", "Moderate", "negligible", "low", "weird", nil, "UNSPECIFIED"]
        SharedAnswers.check(
            "docker", "scout-severity",
            words.map { word in
                SharedAnswers.Case(
                    ["word": orNull(word)],
                    [
                        "word": DockerScoutSeverity(word: word).title, "letter": DockerScoutSeverity(word: word).letter,
                        "level": orNull(DockerScoutSeverity(level: word).map(\.title)),
                    ])
            })
    }

    func testFilters() {
        let report = DockerScoutReport.parse(Self.fixture)!
        let filters: [([String], Bool, String)] = [
            (["Critical", "High", "Medium", "Low", "Unspecified"], false, ""), (["Critical", "High", "Medium", "Low", "Unspecified"], true, ""),
            (["Low"], false, ""), (["Critical", "High", "Medium", "Low", "Unspecified"], false, "BABEL"),
            (["Critical", "High", "Medium", "Low", "Unspecified"], false, "cve-2021"), (["Critical", "High", "Medium", "Low", "Unspecified"], false, "deb nginx"),
            ([], false, ""), (["Critical", "High", "Medium", "Low", "Unspecified"], false, "   "),
        ]
        SharedAnswers.check(
            "docker", "scout-filter",
            filters.map { severities, fixable, text in
                let filter = DockerScoutFilter(
                    severities: Set(DockerScoutSeverity.allCases.filter { severities.contains($0.title) }), fixableOnly: fixable, text: text)
                return SharedAnswers.Case(
                    ["output": Self.fixture, "severities": severities, "fixableOnly": fixable, "text": text],
                    [
                        "isEmpty": filter.isEmpty,
                        "groups": filter.groups(report.findings).map { ["severity": $0.severity.title, "findings": $0.findings.map(\.id)] },
                    ])
            })
    }

    func testFailures() {
        let coloured = String(repeating: "\u{1B}[31mfailed to index\u{1B}[0m: layer \u{1B}]0;title\u{07}sha256:abc is broken in a long way\n", count: 30)
        let cases: [(Int32, String, String)] = [
            (1, "Log in with your Docker ID or email address to use docker scout.\nRun docker login.\n", ""), (1, "image not found in containerd store: x", ""),
            (1, "Error response from daemon: No such image: redis:7", ""), (-1, "docker timed out after 600 s", ""), (-1, "killed", ""),
            (1, "docker: 'scout' is not a docker command.\nSee 'docker --help'", ""), (0, "", "Log in with your Docker ID"), (2, coloured + "⠋\n✓\n", ""),
            (3, "", ""), (1, "unauthorized: x", ""), (4, "a\r\nb\rc\n\u{1B}7x\u{1B}8", ""),
        ]
        SharedAnswers.check(
            "docker", "scout-failure",
            cases.map { status, stderr, stdout in
                let failure = DockerScoutFailure.classify(status: status, stderr: stderr, stdout: stdout, image: "redis:7", timeoutMinutes: 10)
                return SharedAnswers.Case(["status": Int(status), "stderr": stderr, "stdout": stdout], failure.message)
            })
        let more: [DockerScoutFailure] = [.isolated, .noDocker, .notInstalled, .signedOut, .notFound("x"), .timedOut(minutes: 1), .timedOut(minutes: 3), .unreadable]
        SharedAnswers.check("docker", "scout-failure-words", more.map { SharedAnswers.Case(["failure": "\($0)"], $0.message) })
    }

    func testProgress() {
        var half = Data("    ✓ Indexed 3 packages\n    Analyzing →".utf8)
        half.removeLast()
        let texts = [
            "\u{1B}[2K\r ⠋ Indexing\r    ✓ SBOM of image already cached, 245 packages indexed\n", "    ✓ Indexed 3 packages.\n", "nothing", "⠋\r⠙\r⠹\r", "",
            String(decoding: half, as: UTF8.self), String(repeating: "x", count: 300), "1 packages indexed then Indexed 22 packages", "• · ⨯ ✗\n  ok  \n",
        ]
        SharedAnswers.check(
            "docker", "scout-progress",
            texts.map { text in
                SharedAnswers.Case(
                    ["text": text],
                    [
                        "progress": orNull(DockerScout.progress(in: text)), "indexed": orNull(DockerScout.indexedPackages(in: text)),
                        "lines": DockerScout.lines(of: DockerScout.clean(text)), "clean": DockerScout.clean(text),
                    ])
            })
        let output = DockerScoutOutput()
        let pieces = ["⠋ Indexing\r", "⠙ Indexing\r", "✓ Indexed 3 packages\n", "", "\u{1B}[31mred\u{1B}[0m\n"]
        SharedAnswers.check(
            "docker", "scout-output", [SharedAnswers.Case(["pieces": pieces], pieces.map { orNull(output.append(Data($0.utf8))) })])
        let arguments: [(String, String?)] = [("redis:7", nil), ("redis:7", "linux/amd64")]
        SharedAnswers.check(
            "docker", "scout-arguments",
            arguments.map { SharedAnswers.Case(["image": $0.0, "platform": orNull($0.1)], DockerScout.arguments(for: $0.0, platform: $0.1)) })
    }
}
