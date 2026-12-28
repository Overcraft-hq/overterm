import Foundation
import XCTest

@testable import OvertermCore

/// `overterm://` links, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a link read or refused, a tab's link written, the
/// folder and text rules, and the repository a review's number is in. Every
/// link and remote is made up.
final class LinkAnswerTests: XCTestCase {
    private static let id = "6F9619FF-8B86-D011-B42D-00C04FC964FF"

    private static func json(_ link: OvertermLink) -> [String: Any] {
        switch link {
        case .tab(let id, let name): ["tab": ["id": id?.uuidString ?? NSNull(), "name": name ?? NSNull()] as [String: Any]]
        case .folder(let path): ["folder": path]
        case .setting(let key): ["setting": key ?? NSNull()]
        case .review(let repository, let number): ["review": ["repository": repository, "number": number] as [String: Any]]
        }
    }

    func testParse() {
        var texts = [
            "overterm://tab?id=\(Self.id)", "overterm://tab?id=\(Self.id.lowercased())", "overterm://tab?name=my%20api", "OVERTERM://Tab/?name=a&id=\(Self.id)",
            "overterm://open?path=/Users/me/src/my%20app/", "overterm://open?path=%2FUsers%2Fme%2Fgit%C3%BC", "overterm://settings", "overterm://settings/",
            "overterm://settings/appearance.paneHeaders", "overterm://review?repo=acme/shop.js&number=12", "overterm://review?repo=acme%2Fshop&number=12", "",
            "overterm", "overterm:", "overterm://", "overterm:///open?path=/a", "https://tab?name=a", "overterm:tab?name=a", "overterm://me@tab?name=a",
            "overterm://me:pw@tab?name=a", "overterm://tab:80?name=a", "overterm://tab?name=a#x", "overterm://tab/more?name=a", "overterm://open/x?path=/a",
            "overterm://tab?name=a b", "overterm://tab?name=a\n", "overterm://tab?name=ü", "overterm://settings?key=general.theme",
            "overterm://tab?name=" + String(repeating: "a", count: OvertermLink.longest), "overterm://run?command=ls", "overterm://type?text=a",
            "overterm://setting/x", "overterm://exec", "overterm://open?path=/a&command=ls", "overterm://open?path=/a&path=/b", "overterm://tab?name=a&run=1",
            "overterm://review?repo=a/b&number=1&number=2", "overterm://open?Path=/a", "overterm://open", "overterm://open?path", "overterm://open?path=",
            "overterm://tab", "overterm://tab?id=12", "overterm://review?repo=a/b", "overterm://tab?name=%FF%FE", "overterm://tab?name=%2",
            "overterm://tab?name=%20%20", "overterm://tab:?name=a", "overterm://tab:x?name=a", "overterm://@tab?name=a", "overterm://t%61b?name=a",
            "overterm://[::1]?name=a", "overterm://tab?", "overterm://tab?name=a&&id=\(Self.id)", "overterm://tab?name=a&", "overterm://tab?=a",
            "overterm://tab?name=a=b", "overterm://tab?name=a+b", "overterm://tab?name=a%2Bb", "overterm://tab?name=a%26b%3Dc", "overterm://tab?name=a{b}",
            "overterm://tab?name=a|b", "overterm://tab?name=a[0]", "overterm://tab?name=a\"b", "overterm://tab?name=a^b", "overterm://tab?name=a`b",
            "overterm://tab?name=a\\b", "overterm://tab?name=a<b>", "overterm://tab?name=a?b", "overterm://tab?name=a/b", "overterm://tab?name=a:b@c",
            "overterm://tab?name=a;b,c$d!e'f(g)h*i", "overterm://tab?n%61me=a", "overterm://settings/a%20b", "overterm://settings/a.b_c9",
            "overterm://settings/" + String(repeating: "a", count: 81), "overterm://settings//", "overterm://settings/a/b", "overterm://settings?",
            "overterm://open?path=/net/host/share", "overterm://open?path=/a//b", "overterm://open?path=/a/%2E%2E/b", "overterm://open?path=//",
            "overterm://open?path=/a%E2%80%AEb", "overterm://open?path=/a%C2%A0b", "overterm://review?repo=a_b/c&number=1",
            "overterm://review?repo=-a/b&number=1", "overterm://review?repo=a/..&number=1", "overterm://review?repo=a/b&number=0",
            "overterm://review?repo=a/b&number=%D9%A1", "overterm://review?repo=a/b&number=999999999", "overterm://review?repo=a/b&number=0012",
            "overterm://review?repo=" + String(repeating: "a", count: 39) + "/b&number=1", "overterm://review?repo=a/" + String(repeating: "b", count: 101) + "&number=1",
            "overterm://tab?id=6F9619FF8B86D011B42D00C04FC964FF", "overterm://tab?id={\(Self.id)}", "overterm://tab?id=\(Self.id)&name=",
            "overterm://tab?name=%E2%80%8B", "overterm://tab?name=%F0%9F%8F%A0", "overterm://tab?name=%E0%B8%80", "overterm://tab?name=%EE%80%80",
            "overterm:/tab?name=a", "overterm:////tab?name=a", "overterm://tab.?name=a", "overterm://TAB?NAME=a", "overterm://tab%3Fname=a",
        ]
        texts.append("overterm://tab?name=" + String(repeating: "a", count: OvertermLink.longest - 20))
        SharedAnswers.check(
            "links", "parse",
            texts.map { text in
                let answer: Any =
                    switch OvertermLink.parse(text) {
                    case .success(let link): Self.json(link)
                    case .failure(let problem): ["problem": problem.text]
                    }
                return SharedAnswers.Case(["text": text], answer)
            })
    }

    func testToTab() {
        let names = [
            "api", "a & b = c?", "ünïcode #1", "50% +1", "a\u{202E}b", "", " ", "a/b:c@d", "x;y,z$!'()*", "[brackets] {braces} |pipe|", "tab\tname", "\"quoted\" <tag>",
            "back\\slash ^ `tick`", "~tilde_-.", String(repeating: "n", count: 201), String(repeating: "é", count: 100), String(repeating: "é", count: 101), "🏠 home",
        ]
        SharedAnswers.check(
            "links", "to-tab",
            names.map { name in
                let text = OvertermLink.toTab(id: UUID(uuidString: Self.id)!, name: name)
                let back: Any =
                    switch OvertermLink.parse(text) {
                    case .success(let link): Self.json(link)
                    case .failure(let problem): ["problem": problem.text]
                    }
                return SharedAnswers.Case(["name": name], ["link": text, "back": back])
            })
    }

    func testFolderAndShowable() {
        let paths = [
            "src/app", "~/src", "/", "//", "/a//b", "/a/../b", "/a/./b", "/..", "/a/..", "/net/host/share", "/Network/Servers", "/NET/x", "file:///a",
            "/" + String(repeating: "a", count: 1100), "/Users/me/src/", "/Users/me/src///", "/a b/ç", "/a/.hidden", "/a/...", "/networks/x",
        ]
        SharedAnswers.check("links", "folder", paths.map { SharedAnswers.Case(["path": $0], OvertermLink.folder($0) ?? NSNull()) })
        let texts = [
            "plain", "", "  ", "\n", "a\u{0}b", "a\u{1B}b", "a\u{7F}b", "a\u{202E}b", "a\u{200B}b", "a\u{2028}b", "a\u{2066}b", "a\u{FEFF}b", "a\u{AD}b", "a\u{E000}b",
            "a\u{0378}b", "a\u{A0}b", "🏠", "e\u{301}", "\u{3000}", "a\tb",
        ]
        SharedAnswers.check("links", "showable", texts.map { SharedAnswers.Case(["text": $0], OvertermLink.isShowable($0)) })
    }

    func testReviewed() {
        let fork = "remote.origin.url git@github.com:me/shop.git\nremote.upstream.url https://token@github.com/acme/shop\n"
        let configs = [
            fork, fork + "remote.origin.gh-resolved base\n", fork + "remote.origin.gh-resolved other/shop\n", "remote.mine.fetch x\nremote.mine.url https://github.com/a/b\n",
            "", "remote.origin.url /some/local/path\n", "remote.github.url https://github.com/g/h\nremote.origin.url https://github.com/o/p\n",
            "remote.a.url https://github.com/a/a\nremote.a.url https://github.com/a/b\n", "remote.x.url\nremote.y.url https://gitlab.com/y/z\r\n",
            "branch.main.remote origin\nremote.origin.url https://github.com/o/p\n", "remote.up.gh-resolved base\nremote.up.url https://github.com/u/p\n",
            "remote.origin.url  https://github.com/o/p\n",
        ]
        SharedAnswers.check(
            "links", "reviewed",
            configs.map { config in
                SharedAnswers.Case(["config": config], OvertermLink.reviewed(remotes: config).map { ["host": $0.host, "path": $0.path] as [String: Any] } ?? NSNull())
            })
    }
}
