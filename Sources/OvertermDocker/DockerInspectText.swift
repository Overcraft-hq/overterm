import AppKit
import SwiftUI

/// Inspect's lines in a read-only NSTextView (DOCK-U13): selectable, ⌘F
/// AppKit's find bar, unwrapped. A double-click on a line hands its text
/// line to `toggle` (a fold), after AppKit has selected its word; `scrollTo`
/// a shown line, each time `scrollToken` changes.
package struct DockerInspectText: NSViewRepresentable {
    package let lines: [DockerInspectOutline.Line]
    package let render: (DockerInspectOutline.Line) -> NSAttributedString
    /// Equal to the last one drawn, the text isn't set again.
    package let revision: Int
    package let scrollTo: Int?
    package let scrollToken: Int
    package let toggle: (Int) -> Void

    package func makeCoordinator() -> Coordinator { Coordinator() }

    package func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        if let text = scroll.documentView as? NSTextView {
            text.isEditable = false
            text.isSelectable = true
            text.isRichText = true
            text.drawsBackground = false
            text.usesFindBar = true
            text.isIncrementalSearchingEnabled = true
            text.textContainerInset = NSSize(width: 8, height: 6)
            // Unwrapped: a long value scrolls sideways.
            text.isHorizontallyResizable = true
            text.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
            text.textContainer?.widthTracksTextView = false
            text.textContainer?.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
            text.setAccessibilityIdentifier("docker.inspect.text")
            let doubleClick = NSClickGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.doubleClicked(_:)))
            doubleClick.numberOfClicksRequired = 2
            doubleClick.delaysPrimaryMouseButtonEvents = false
            text.addGestureRecognizer(doubleClick)
        }
        return scroll
    }

    package func updateNSView(_ scroll: NSScrollView, context: Context) {
        let coordinator = context.coordinator
        coordinator.toggle = toggle
        guard let text = scroll.documentView as? NSTextView else { return }
        if coordinator.revision != revision {
            coordinator.revision = revision
            let joined = NSMutableAttributedString()
            var starts: [Int] = []
            var sources: [Int] = []
            for (index, line) in lines.enumerated() {
                starts.append(joined.length)
                sources.append(line.source)
                joined.append(render(line))
                if index < lines.count - 1 { joined.append(NSAttributedString(string: "\n", attributes: [.font: LogStyle.font])) }
            }
            coordinator.starts = starts
            coordinator.sources = sources
            text.textStorage?.setAttributedString(joined)
        }
        if coordinator.scrollToken != scrollToken {
            coordinator.scrollToken = scrollToken
            if let scrollTo, coordinator.starts.indices.contains(scrollTo) {
                let start = coordinator.starts[scrollTo]
                let end = coordinator.starts.indices.contains(scrollTo + 1) ? coordinator.starts[scrollTo + 1] : (text.textStorage?.length ?? start)
                text.scrollRangeToVisible(NSRange(location: start, length: max(end - start - 1, 0)))
            }
        }
    }

    @MainActor
    package final class Coordinator: NSObject {
        package var revision: Int?
        package var scrollToken: Int?
        /// Each shown line's first character, and the text's line it is.
        package var starts: [Int] = []
        package var sources: [Int] = []
        package var toggle: (Int) -> Void = { _ in }

        /// The text line under a double-click: the last line starting at or
        /// before the character there.
        @objc package func doubleClicked(_ recognizer: NSClickGestureRecognizer) {
            guard let text = recognizer.view as? NSTextView, !starts.isEmpty else { return }
            let index = text.characterIndexForInsertion(at: recognizer.location(in: text))
            guard let line = Self.line(at: index, starts: starts), sources.indices.contains(line) else { return }
            toggle(sources[line])
        }

        /// Which line a character is on, by the lines' first characters. Pure.
        package nonisolated static func line(at character: Int, starts: [Int]) -> Int? {
            guard let first = starts.first, character >= first else { return starts.isEmpty ? nil : 0 }
            var low = 0
            var high = starts.count - 1
            while low < high {
                let middle = (low + high + 1) / 2
                if starts[middle] <= character { low = middle } else { high = middle - 1 }
            }
            return low
        }
    }
}
