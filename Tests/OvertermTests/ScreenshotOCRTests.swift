import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Screenshot masking, stage 2: the simulator's picture masked by what
/// Vision reads in it — the matching of recognized strings, the boxes'
/// geometry, and a picture rendered here, read by OCR and checked pixel by
/// pixel.
final class ScreenshotOCRTests: XCTestCase {
    private let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789"

    /// A reading whose ranges are boxed by their characters' share of the
    /// line, as a fixed-width font lays them.
    private func reading(_ text: String, line: CGRect = CGRect(x: 0.1, y: 0.5, width: 0.8, height: 0.05)) -> ScreenshotOCR.Candidate {
        let count = CGFloat(text.count)
        return ScreenshotOCR.Candidate(text: text, line: line) { range in
            let start = CGFloat(text.distance(from: text.startIndex, to: range.lowerBound))
            let length = CGFloat(text.distance(from: range.lowerBound, to: range.upperBound))
            return CGRect(x: line.minX + line.width * start / count, y: line.minY, width: line.width * length / count, height: line.height)
        }
    }

    func testMatchesTokensAndValuesInARecognizedString() {
        let line = "Token \(token) ok"
        let regions = ScreenshotOCR.regions(in: [reading(line)], values: [])
        XCTAssertEqual(regions.count, 1)
        // Only the token's part of the line: it starts after "Token ".
        let start = 0.1 + 0.8 * 6 / CGFloat(line.count)
        XCTAssertEqual(regions[0].minX, start, accuracy: 0.0001)
        XCTAssertLessThan(regions[0].maxX, 0.9)

        XCTAssertEqual(ScreenshotOCR.regions(in: [reading("Env shot-secret-value-1234 end")], values: ["shot-secret-value-1234"]).count, 1)
        XCTAssertEqual(ScreenshotOCR.regions(in: [reading("Nothing secret here at all")], values: ["shot-secret-value-1234"]), [])
        XCTAssertEqual(ScreenshotOCR.regions(in: [reading("\(token) and \(token)")], values: []).count, 2)
    }

    func testALaterReadingIsTriedWhenTheFirstMatchesNothing() {
        // Vision's best reading lost the `_`; its second kept it.
        let regions = ScreenshotOCR.regions(in: [reading("ghp abcdefghijklmnopqrstuvwxyz0123456789"), reading(token)], values: [])
        XCTAssertEqual(regions.count, 1)
    }

    func testTheLineIsBoxedWhereVisionGivesNoRangeBox() {
        let line = CGRect(x: 0.2, y: 0.3, width: 0.5, height: 0.04)
        let blind = ScreenshotOCR.Candidate(text: "key \(token)", line: line)
        XCTAssertEqual(ScreenshotOCR.regions(in: [blind], values: []), [line])
    }

    func testPixelRectsAreTopLeftPaddedAndClipped() {
        let size = CGSize(width: 1000, height: 2000)
        // Vision's origin is bottom-left: a box at the top of the picture.
        let rect = ScreenshotOCR.pixelRect(CGRect(x: 0.125, y: 0.875, width: 0.25, height: 0.0625), image: size)
        XCTAssertEqual(rect, CGRect(x: 100, y: 100, width: 300, height: 175))
        XCTAssertEqual(ScreenshotOCR.pixelRect(CGRect(x: 0.95, y: 0, width: 0.2, height: 0.05), image: size)?.maxX, 1000)
        XCTAssertNil(ScreenshotOCR.pixelRect(CGRect(x: 2, y: 2, width: 0.1, height: 0.1), image: size))
    }

    func testCaptionSaysOCRMayMissSome() {
        XCTAssertEqual(ScreenshotOCR.caption(hidden: 2, masked: true), "2 regions hidden · read by OCR, may miss some")
        XCTAssertEqual(ScreenshotOCR.caption(hidden: 1, masked: true), "1 region hidden · read by OCR, may miss some")
        XCTAssertEqual(ScreenshotOCR.caption(hidden: 0, masked: false), "Not masked")
    }

    func testAnUnreadablePictureNeverLeaves() async {
        do {
            _ = try await ScreenshotOCR.masked(Data("not a png".utf8), values: [])
            XCTFail("an unreadable picture was handed back")
        } catch {
            XCTAssertTrue(error is ScreenshotOCR.Failure)
        }
        let plain = try? await ScreenshotOCR.masked(Data("as it is".utf8), values: nil)
        XCTAssertEqual(plain?.masked, false, "unmasked: the picture as it is, unread")
    }

    // MARK: A picture rendered here, read by Vision

    /// Draws `lines` in black on white, each at its own row; says where
    /// each line's parts are (pixels, top-left origin).
    static func render(_ lines: [[String]], width: Int = 1400, rowHeight: Int = 120) -> (png: Data, parts: [[CGRect]]) {
        let height = rowHeight * (lines.count + 1)
        let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.setFillColor(.white)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let graphics = NSGraphicsContext(cgContext: context, flipped: false)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = graphics
        let font = NSFont.monospacedSystemFont(ofSize: 44, weight: .regular)
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.black]
        var parts: [[CGRect]] = []
        for (row, words) in lines.enumerated() {
            var x: CGFloat = 40
            let baseline = CGFloat(height - rowHeight * (row + 1))
            var rects: [CGRect] = []
            for word in words {
                let text = NSAttributedString(string: word, attributes: attributes)
                let size = text.size()
                text.draw(at: CGPoint(x: x, y: baseline))
                rects.append(CGRect(x: x, y: CGFloat(height) - baseline - size.height, width: size.width, height: size.height))
                x += size.width + NSAttributedString(string: " ", attributes: attributes).size().width
            }
            parts.append(rects)
        }
        NSGraphicsContext.restoreGraphicsState()
        let image = context.makeImage()!
        return (ScreenshotMask.png(image)!, parts)
    }

    func testARenderedPictureHasItsTokenAndValueBoxedAndNothingElse() async throws {
        let secret = "shot-secret-value-1234"
        let (png, parts) = Self.render([["Token", token], ["Env", secret], ["Nothing", "secret", "here"]])
        let shot: PictureScreenshot
        do {
            shot = try await ScreenshotOCR.masked(png, values: [secret])
        } catch ScreenshotOCR.Failure.recognition(let why) {
            // CI's virtual Macs have no text recognition (Vision answers a
            // bare error); refusing the picture there is the masking's own
            // rule. It runs on a real Mac.
            throw XCTSkip("Vision can't recognize text on this machine: \(why)")
        }
        XCTAssertTrue(shot.masked)
        XCTAssertEqual(shot.hidden, 2, shot.caption)
        let image = try XCTUnwrap(NSBitmapImageRep(data: shot.png)?.cgImage)
        let bytes = ScreenshotMask.rgba(image)
        func boxed(_ rect: CGRect) -> Bool { ScreenshotMask.isBox(bytes, width: image.width, x: Int(rect.midX), y: Int(rect.midY)) }
        XCTAssertTrue(boxed(parts[0][1]), "the token is boxed")
        XCTAssertTrue(boxed(parts[1][1]), "the env value is boxed")
        // Its own part of the line, not the line: the words beside stay.
        XCTAssertFalse(boxed(parts[0][0]), "the word before the token is not")
        XCTAssertFalse(boxed(parts[1][0]), "the word before the value is not")
        XCTAssertFalse(parts[2].contains(where: boxed), "the plain line is not")
        // The token's ends too, not only its middle.
        let token = parts[0][1]
        XCTAssertTrue(ScreenshotMask.isBox(bytes, width: image.width, x: Int(token.minX + 6), y: Int(token.midY)))
        XCTAssertTrue(ScreenshotMask.isBox(bytes, width: image.width, x: Int(token.maxX - 6), y: Int(token.midY)))
    }
}
