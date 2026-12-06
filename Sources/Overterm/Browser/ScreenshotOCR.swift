import AppKit
import Vision

/// Screenshot masking, stage 2: a picture with no page behind it — the
/// simulator's screen — masked by what Vision reads in it. There is no DOM
/// to ask where the text is, so the picture's text is recognized on the
/// device (`VNRecognizeTextRequest`, accurate, no language correction:
/// tokens aren't words) and every recognized string holding a token shape
/// (`Secrets.tokenShapes`) or one of the tab's secret env values is boxed
/// with `ScreenshotMask`'s opaque boxes — the match's own rectangle where
/// Vision gives one for the range (`boundingBox(for:)`), else the line's.
///
/// Best effort, and said so: text Vision misreads or doesn't see passes,
/// and every picture says "read by OCR, may miss some". When recognition
/// fails, no picture leaves.
package enum ScreenshotOCR {
    /// One reading of a line of text Vision found: its string, and where a
    /// range of it is in the picture.
    package struct Candidate {
        package var text: String
        /// The line's rectangle, Vision's normalized coordinates (0…1,
        /// origin bottom-left).
        package var line: CGRect
        /// A range's rectangle, the same coordinates; nil where Vision
        /// can't say.
        package var box: (Range<String.Index>) -> CGRect?

        package init(text: String, line: CGRect, box: @escaping (Range<String.Index>) -> CGRect? = { _ in nil }) {
            self.text = text
            self.line = line
            self.box = box
        }
    }

    /// How many readings of a line are tried: a token's `_` or `0` read
    /// otherwise in the first may be right in the next.
    package static let candidates = 3

    // MARK: Matching (pure)

    /// The regions of one line — each match a region of one rectangle, in
    /// normalized coordinates — from the first of its readings that holds
    /// any (`ScreenshotMask.textRanges`: token shapes and the values).
    package static func regions(in readings: [Candidate], values: [String]) -> [CGRect] {
        for reading in readings {
            let ranges = ScreenshotMask.textRanges(reading.text, values: values)
            guard !ranges.isEmpty else { continue }
            return ranges.map { range in
                guard let swift = Range(range, in: reading.text), let box = reading.box(swift), !box.isNull, box.width > 0, box.height > 0
                else { return reading.line }
                return box
            }
        }
        return []
    }

    /// `rect` (normalized, origin bottom-left) in the picture's pixels,
    /// origin top-left, padded by a fifth of its height (Vision's boxes
    /// hug the glyphs) and clipped to the picture.
    package static func pixelRect(_ rect: CGRect, image: CGSize) -> CGRect? {
        let scaled = CGRect(
            x: rect.minX * image.width, y: (1 - rect.maxY) * image.height,
            width: rect.width * image.width, height: rect.height * image.height)
        let pad = max(2, scaled.height * 0.2)
        let out = scaled.insetBy(dx: -pad, dy: -pad).integral.intersection(CGRect(origin: .zero, size: image))
        return out.isNull || out.isEmpty ? nil : out
    }

    // MARK: Reading the picture

    package enum Failure: LocalizedError {
        case unreadable
        case recognition(String)
        case drawing

        package var errorDescription: String? {
            switch self {
            case .unreadable: "The screenshot could not be read as an image, so it was not masked."
            case .recognition(let why): "The screenshot's text could not be read to mask it: \(why)"
            case .drawing: "The boxes could not be drawn over the screenshot."
            }
        }
    }

    /// Every line of text Vision reads in `image`, each its readings, best
    /// first. On this Mac, never the network.
    package nonisolated static func recognize(_ image: CGImage) throws -> [[Candidate]] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        let handler = VNImageRequestHandler(cgImage: image, options: [:])
        do {
            try handler.perform([request])
        } catch {
            throw Failure.recognition(error.localizedDescription)
        }
        return (request.results ?? []).map { observation in
            observation.topCandidates(candidates).map { text in
                Candidate(text: text.string, line: observation.boundingBox) { range in
                    (try? text.boundingBox(for: range))?.boundingBox
                }
            }
        }
    }

    /// `png` with what looks secret boxed, read off the calling thread's
    /// back: recognition takes a moment on a phone's screen. `values` nil:
    /// the picture as it is, not masked.
    package static func masked(_ png: Data, values: [String]?) async throws -> PictureScreenshot {
        guard let values else { return PictureScreenshot(png: png, hidden: 0, masked: false) }
        return try await Task.detached(priority: .userInitiated) { try mask(png, values: values) }.value
    }

    /// The work of `masked`, synchronous.
    package nonisolated static func mask(_ png: Data, values: [String]) throws -> PictureScreenshot {
        guard let image = NSBitmapImageRep(data: png)?.cgImage else { throw Failure.unreadable }
        let size = CGSize(width: image.width, height: image.height)
        let regions = try recognize(image).map { regions(in: $0, values: values).compactMap { pixelRect($0, image: size) } }
        let kept = ScreenshotMask.distinct(regions)
        guard let drawn = ScreenshotMask.draw(kept.flatMap { $0 }, on: image), let out = ScreenshotMask.png(drawn) else { throw Failure.drawing }
        return PictureScreenshot(png: out, hidden: kept.count, masked: true)
    }

    /// The caption: how many, and that OCR read them.
    package static func caption(hidden: Int, masked: Bool) -> String {
        guard masked else { return "Not masked" }
        return (hidden == 1 ? "1 region hidden" : "\(hidden) regions hidden") + " · read by OCR, may miss some"
    }
}

/// A screenshot masked by what was read in its pixels (`ScreenshotOCR`).
package struct PictureScreenshot: Sendable {
    package var png: Data
    /// Regions boxed out.
    package var hidden: Int
    package var masked: Bool

    package var caption: String { ScreenshotOCR.caption(hidden: hidden, masked: masked) }
}
