import XCTest

@testable import Overterm

/// What a browser screenshot boxes out and how it says so
/// (`ScreenshotMask`'s pure parts), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserScreenshotMaskAnswerTests: XCTestCase {
    private static let values = ["s3cr3t-value", "hunter22"]

    func testSensitiveFields() {
        let fields: [[String: Any]] = [
            ["type": "password"], ["type": "PASSWORD"], ["type": "text", "ac": "username"], ["ac": "current-password"], ["ac": "section-a cc-number"],
            ["ac": "one-time-code"], ["name": "api_token"], ["id": "userPassword"], ["name": "email"], ["label": "API key"], ["label": "Your PIN"],
            ["label": "Pin the tab"], ["label": "Secret key (keep it)"], ["label": "Search"], ["value": "ghp_abcdefghijklmnopqrstuvwxyz0123456789"],
            ["value": "the s3cr3t-value here"], ["value": "plain"], ["value": ""], ["name": "db_pass"], ["label": "One-time code (OTP)"],
        ]
        SharedAnswers.check(
            "browser", "screenshot-sensitive",
            fields.map { it in
                let field = ScreenshotMask.Field(
                    r: [0, 0, 10, 10], type: it["type"] as? String ?? "", ac: it["ac"] as? String ?? "", name: it["name"] as? String ?? "",
                    id: it["id"] as? String ?? "", label: it["label"] as? String ?? "", value: it["value"] as? String)
                return SharedAnswers.Case(it, ScreenshotMask.isSensitive(field, values: Self.values))
            })
    }

    func testTextRanges() {
        let texts = [
            "nothing secret", "token ghp_abcdefghijklmnopqrstuvwxyz0123456789 there", "é s3cr3t-value é hunter22",
            "👍 hunter22hunter22", "AKIAIOSFODNN7EXAMPLE and s3cr3t-value",
        ]
        SharedAnswers.check(
            "browser", "screenshot-text-ranges",
            texts.map { text in
                SharedAnswers.Case(text, ScreenshotMask.textRanges(text, values: Self.values).map { [$0.location, NSMaxRange($0)] })
            })
    }

    func testRegions() {
        let given: [[[[Double]]]] = [
            [], [[[0, 0, 10, 10]]], [[[0, 0, 10, 10]], [[2, 2, 3, 3]]], [[[0, 0, 10, 10]], [[0, 0, 10, 10]]],
            [[[0, 0, 0, 5]], [[1, 1, 4, 4], [20, 20, 2, 2]], [[0, 0, 30, 30]]], [[[5, 5, 10, 10]], [[0, 0, 8, 8], [12, 12, 2, 2]]],
        ]
        SharedAnswers.check(
            "browser", "screenshot-regions",
            given.map { regions in
                let rects = regions.map { $0.map { CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]) } }
                let distinct = ScreenshotMask.distinct(rects)
                let pixels = ScreenshotMask.pixelRects(distinct, viewport: CGSize(width: 400, height: 300), image: CGSize(width: 800, height: 600))
                let odd = ScreenshotMask.pixelRects(distinct, viewport: CGSize(width: 333, height: 250), image: CGSize(width: 500, height: 375))
                func numbers(_ rect: CGRect) -> [Double] { [rect.minX, rect.minY, rect.width, rect.height] }
                return SharedAnswers.Case(
                    regions, ["distinct": distinct.map { $0.map(numbers) }, "pixels": pixels.map(numbers), "odd": odd.map(numbers)])
            })
    }

    func testWords() {
        var cases: [SharedAnswers.Case] = []
        for (hidden, masked, unread) in [(0, false, 0), (0, true, 0), (1, true, 0), (3, true, 1), (2, true, 4)] {
            cases.append(
                SharedAnswers.Case(
                    ["hidden": hidden, "masked": masked, "unread": unread],
                    [
                        "summary": ScreenshotMask.summary(hidden: hidden, masked: masked, unreadFrames: unread),
                        "caption": ScreenshotMask.caption(hidden: hidden, masked: masked),
                    ]))
        }
        SharedAnswers.check("browser", "screenshot-words", cases)
    }
}
