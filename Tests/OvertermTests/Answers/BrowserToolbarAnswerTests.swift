import XCTest

@testable import Overterm
@testable import OvertermCore

/// The browser's row of chrome, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): which tools show as buttons (`BrowserToolbar`),
/// how the pages are laid out (`BrowserTabRow`) and the domain the address
/// rests as; and how Foundation reads an address, which every browser rule
/// stands on. Every address here is made up.
final class BrowserToolbarAnswerTests: XCTestCase {
    /// A width to six places: Foundation writes a double in 15 digits.
    static func short(_ value: Double) -> Double { (value * 1e6).rounded() / 1e6 }

    static let addresses = [
        "https://example.test/a/b?q=1#frag", "http://localhost:3000", "http://localhost:3000/", "http://LOCALHOST:5173/App",
        "http://[::1]:8080/x", "http://user:pass@host.test:81/p", "file:///Users/me/site/index.html", "about:blank", "data:text/html,hi",
        "https://gist.github.com/x", "https://xn--bcher-kva.example/", "http://127.0.0.1", "https://a.b.c.example.co.uk/x", "mailto:me@example.test",
        "https://example.test/a%20b/c%2Fd", "http://example.test:0/", "https://example.test", "localhost:3000", "example.test/path", "/just/a/path",
        "", "http://", "https://example.test/?", "https://example.test/#", "http://[fe80::1%25en0]/", "javascript:alert(1)", "blob:https://x.test/id",
        "https://Example.TEST./", "http://192.168.1.20:8000/admin", "ws://localhost:9000/socket",
    ]

    func testAddressesReadAsFoundationReadsThem() {
        SharedAnswers.check(
            "browser", "url",
            Self.addresses.map { text in
                guard let url = URL(string: text) else { return SharedAnswers.Case(text, NSNull()) }
                return SharedAnswers.Case(
                    text,
                    [
                        "absolute": url.absoluteString, "scheme": url.scheme ?? NSNull(), "host": url.host ?? NSNull(), "port": url.port ?? NSNull(),
                        "path": url.path, "query": url.query ?? NSNull(), "fragment": url.fragment ?? NSNull(), "isFile": url.isFileURL,
                        "lastPathComponent": url.lastPathComponent,
                    ] as [String: Any])
            })
    }

    func testToolbarButtonsAndMenus() {
        let orders: [[String]] = [
            [], ["inspector", "askAgent"], ["nope", "extensions", "extensions", "siteData"], BrowserToolbar.Action.allCases.reversed().map(\.rawValue),
        ]
        let shownSets: [[String]?] = [nil, ["askAgent", "inspector", "extensions"], [], BrowserToolbar.Action.allCases.map(\.rawValue)]
        var cases: [SharedAnswers.Case] = []
        for order in orders {
            for shown in shownSets {
                let isShown: (BrowserToolbar.Action) -> Bool = { action in shown.map { $0.contains(action.rawValue) } ?? action.shownByDefault }
                cases.append(
                    SharedAnswers.Case(
                        ["order": order, "shown": shown ?? NSNull()] as [String: Any],
                        [
                            "visible": BrowserToolbar.visible(order: order, shown: isShown).map(\.rawValue),
                            "menuOnly": BrowserToolbar.menuOnly(order: order, shown: isShown).map(\.rawValue),
                        ]))
            }
        }
        SharedAnswers.check("browser", "toolbar", cases)
        SharedAnswers.check(
            "browser", "toolbar-actions",
            BrowserToolbar.Action.allCases.map {
                SharedAnswers.Case(
                    $0.rawValue,
                    ["title": $0.title, "toggleKey": $0.toggleKey, "shownByDefault": $0.shownByDefault, "menu": $0.menu.rawValue] as [String: Any])
            }
                + [BrowserToolbar.Menu.agent, .develop].map {
                    SharedAnswers.Case("menu:" + $0.rawValue, BrowserToolbar.actions(in: $0).map(\.rawValue))
                })
    }

    func testTabRowLayout() {
        var cases: [SharedAnswers.Case] = []
        for row in BrowserTabRow.Row.allCases {
            for fold in BrowserTabRow.Fold.allCases {
                for width in [320.0, 599, 600, 900, 1400] {
                    for pages in [1, 3, 8] {
                        let layout = BrowserTabRow.layout(row, fold: fold, width: width, pages: pages, active: 0, pinned: [], rowWidth: nil)
                        cases.append(
                            SharedAnswers.Case(
                                ["row": row.rawValue, "fold": fold.rawValue, "width": width, "pages": pages] as [String: Any], "\(layout)"))
                    }
                }
            }
        }
        cases.append(
            SharedAnswers.Case(
                ["row": "compact", "fold": "auto", "width": 1400, "pages": 12, "rowWidth": 300] as [String: Any],
                "\(BrowserTabRow.layout(.compact, fold: .auto, width: 1400, pages: 12, active: 2, pinned: [], rowWidth: 300))"))
        SharedAnswers.check("browser", "tab-row-layout", cases)

        let layouts: [BrowserTabRow.Layout] = [.separate, .inline, .folded, .compact, .compactFolded, .addressOnly]
        let pagesKinds: [(String, BrowserTabLayout.RowPages)] = [("asSet", .asSet), ("none", .none), ("folded", .folded)]
        var over: [SharedAnswers.Case] = []
        for layout in layouts {
            for (name, pages) in pagesKinds {
                let made = BrowserTabRow.layout(layout, pages: pages)
                over.append(SharedAnswers.Case(["layout": "\(layout)", "pages": name], ["layout": "\(made)", "restsAsDomain": made.restsAsDomain]))
            }
        }
        over += [0, 1, 12].map { SharedAnswers.Case(["foldTitle": $0], BrowserTabRow.foldTitle(pages: $0)) }
        over += [300.0, 600, 1000].map {
            SharedAnswers.Case(["roomForPages": $0], Self.short(BrowserTabRow.roomForPages(width: $0)))
        }
        over += [0, 1, 5].map { SharedAnswers.Case(["pagesNeed": $0], Self.short(BrowserTabRow.pagesNeed($0))) }
        over += BrowserTabRow.Row.allCases.map { SharedAnswers.Case(["rowLabel": $0.rawValue], $0.label) }
        over += BrowserTabRow.Fold.allCases.map { SharedAnswers.Case(["foldLabel": $0.rawValue], $0.label) }
        SharedAnswers.check("browser", "tab-row-over", over)
    }

    func testCompactTabs() {
        var cases: [SharedAnswers.Case] = []
        let pinnedSets: [[Bool]] = [[], [true], [false, true, true], [true, true, true, true, true, true]]
        for fold in BrowserTabRow.Fold.allCases {
            for width in [100.0, 210, 300, 520, 900, 2000] {
                for pages in [0, 1, 2, 4, 9] {
                    for active in [-1, 0, 3, 20] {
                        for pinned in pinnedSets {
                            let plan = BrowserTabRow.compact(width: width, pages: pages, active: active, pinned: pinned, fold: fold)
                            cases.append(
                                SharedAnswers.Case(
                                    ["fold": fold.rawValue, "width": width, "pages": pages, "active": active, "pinned": pinned] as [String: Any],
                                    [
                                        "widths": plan.widths.map(Self.short), "styles": plan.styles.map { "\($0)" }, "folded": plan.folded,
                                    ] as [String: Any]))
                        }
                    }
                }
            }
        }
        SharedAnswers.check("browser", "compact", cases)
    }

    func testDomainAtRest() {
        let more = [
            "https://www.bbc.co.uk/news", "https://me.github.io/site", "https://sub.domain.example.com:8443/", "http://myapp.localhost:3000",
            "http://printer.local/", "http://10.0.0.4", "https://xn--fsqu00a.xn--0zwm56d/", "https://xn--invalid-!!.test/", "https://foo.xn--p1ai",
            "https://xn--mnchen-3ya.de/", "http://intranet/", "https://example.com.", "https://a.example.vercel.app/x",
        ]
        let urls = (Self.addresses + more).filter { !$0.isEmpty }
        var cases = urls.map { text in SharedAnswers.Case(text, URL(string: text).map { BrowserTabRow.domain(of: $0) } ?? NSNull()) }
        cases += ["xn--bcher-kva", "xn--", "xn--zz", "plain", "xn--mnchen-3ya", "xn--ls8h", "xn--99999999999"].map {
            SharedAnswers.Case(["label": $0], BrowserTabRow.unicode($0))
        }
        SharedAnswers.check("browser", "domain", cases)
    }
}
