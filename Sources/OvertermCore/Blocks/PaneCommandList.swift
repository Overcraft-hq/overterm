import Foundation

/// What a pane has run, as a list to pick from (TERM-N1): newest first,
/// failures only if asked, filtered by text; and each command's own output
/// out of the scrollback's text — not only the last one's. Pure.
package enum PaneCommandList {
    /// The ledger's blocks as the list shows them: newest first; the one
    /// running too (it can't be acted on yet); `failuresOnly` keeps those
    /// that exited non-zero; `filter` matches the command, case-insensitive.
    package static func rows(_ blocks: [CommandBlock], failuresOnly: Bool = false, filter: String = "") -> [CommandBlock] {
        let needle = filter.trimmingCharacters(in: .whitespaces)
        return distinct(blocks).reversed().filter { block in
            (!failuresOnly || block.failed) && (needle.isEmpty || block.command.localizedCaseInsensitiveContains(needle))
        }
    }

    /// A command as compared: `;` out, runs of whitespace one space. zsh
    /// titles a loop twice — `for i in 1 2; do echo $i; done` as typed and
    /// `for i in 1 2; do; echo $i; done` as it expanded it — and the ledger
    /// keeps both; one command, one row.
    package static func normalized(_ command: String) -> String {
        command.replacingOccurrences(of: ";", with: " ").split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    /// The blocks with each run of the same command (normalized, side by
    /// side) folded into its newest — the one that finished, with the exit.
    package static func distinct(_ blocks: [CommandBlock]) -> [CommandBlock] {
        var kept: [CommandBlock] = []
        for block in blocks {
            if let last = kept.last, normalized(last.command) == normalized(block.command) {
                // The newer of the two stands for both, the older's rows taken in.
                var merged = block
                merged.startRow = min(last.startRow, block.startRow)
                if merged.exit == nil, merged.seconds == nil { merged.exit = last.exit; merged.seconds = last.seconds }
                kept[kept.count - 1] = merged
            } else {
                kept.append(block)
            }
        }
        return kept
    }

    /// The most rows a command's line may wrap onto and still be found.
    package static let wrapRows = 4

    /// Each block's output, by its id, from `whole` — the scrollback's text
    /// (the screen's at its end), a row a line. Walked from the newest: a
    /// block's line is the last one before the next block's that ends with
    /// its command — joined with up to `wrapRows` rows above it, since a
    /// long command wraps — and its output is everything between that line
    /// and the next block's. Ends, not contains: a command that prints
    /// itself would cut its own output. A block whose line has scrolled out
    /// of what libghostty keeps has none; blocks folded by `distinct` share
    /// their output.
    package static func outputs(_ whole: String, blocks: [CommandBlock]) -> [Int: String] {
        let lines = whole.components(separatedBy: "\n")
        // Each row as compared: no whitespace, no `;` — a soft wrap at a
        // space leaves none to trim back, and zsh's titles differ in `;`.
        let squeezed = lines.map(squeeze)
        var found: [Int: String] = [:]
        var end = lines.count
        for block in distinct(blocks).reversed() {
            let command = squeeze(block.command)
            guard !command.isEmpty, end > 0 else { continue }
            // A finished command's line always has something after it, the
            // next prompt at least: a last line that ends with it and has
            // nothing after is the command typed again, not yet run (Rerun's).
            let newest = end == lines.count && !block.isRunning
            func find(below limit: Int) -> (start: Int, top: Int)? {
                for index in stride(from: limit - 1, through: 0, by: -1) where !squeezed[index].isEmpty {
                    if newest, !squeezed[(index + 1)..<end].contains(where: { !$0.isEmpty }) { continue }
                    var joined = ""
                    for row in stride(from: index, through: max(0, index - wrapRows + 1), by: -1) {
                        joined = squeezed[row] + joined
                        if joined.hasSuffix(command) { return (index, row) }
                        // Only the command's own tail so far: a row wrapped above it.
                        if !command.hasSuffix(joined) { break }
                    }
                }
                return nil
            }
            // A located command's line is where the ledger says it began — a
            // row a line — give or take a wrap: looked for there first, so
            // the same command typed again later (Rerun's, ⌃C'd) isn't taken
            // for it; anywhere above `end` when the rows don't line up.
            let near = block.isLocated ? min(end, Int(clamping: block.startRow) + wrapRows + 2) : end
            let hit = (near < end ? find(below: near) : nil) ?? find(below: end)
            let start = hit?.start
            let top = hit?.top ?? 0
            guard let start else { continue }
            // The newest finished command's output ends before the prompt the
            // shell printed after it — the last line with anything on it —
            // as an earlier one's ends before the next command's line.
            var stop = end
            if newest, let prompt = (start + 1..<end).last(where: { !squeezed[$0].isEmpty }) { stop = prompt }
            let output = lines[(start + 1)..<stop].joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            // Blocks `distinct` folded into this one share it.
            for other in blocks where squeeze(other.command) == command && other.startRow >= block.startRow && other.endRow <= block.endRow {
                found[other.id] = output
            }
            found[block.id] = output
            // The command before it ends where this one's line begins, wrapped or not.
            end = top
        }
        return found
    }

    private static func squeeze(_ text: String) -> String {
        String(text.unicodeScalars.filter { !CharacterSet.whitespaces.contains($0) && $0 != ";" })
    }

    /// What the header says once a command's output is copied (TERM-U6).
    package static func copied(_ text: String, of block: CommandBlock) -> String {
        let lines = text.isEmpty ? 0 : text.components(separatedBy: "\n").count
        return "Copied \(lines) line\(lines == 1 ? "" : "s") of \(short(block.command))"
    }

    /// A command as the header names it: its first 40 characters.
    package static func short(_ command: String) -> String {
        let line = command.split(separator: "\n").first.map(String.init) ?? command
        return line.count > 40 ? String(line.prefix(39)) + "…" : line
    }

    /// What an agent is handed of one command's output (FLOW-U4): its
    /// last `lines` lines, at most `characters` long — a failure's cause
    /// is at its end — and how much was left out said above it.
    package static func bounded(_ output: String, lines: Int = 200, characters: Int = 16_000) -> String {
        let all = output.split(separator: "\n", omittingEmptySubsequences: false)
        var kept = Array(all.suffix(max(lines, 1)))
        var length = kept.reduce(kept.count - 1) { $0 + $1.count }
        while length > characters, kept.count > 1 {
            length -= kept.removeFirst().count + 1
        }
        var text = kept.joined(separator: "\n")
        let cut = text.count > characters
        if cut { text = String(text.suffix(characters)) }
        let dropped = all.count - kept.count
        if dropped > 0 { return "(\(dropped) earlier line\(dropped == 1 ? "" : "s") left out)\n" + text }
        return cut ? "(its start left out)\n" + text : text
    }

    /// What an agent is handed in place of the output of a pane that
    /// printed Terraform's sensitive values: the command's exit code only.
    package static func withheld(_ block: CommandBlock) -> String {
        let exit = block.exit.map { "It exited \($0)." } ?? "Its exit code wasn't reported."
        return exit + " Its output isn't sent: this pane showed Terraform's sensitive values."
    }

    /// The question an agent is started with about `block`.
    package static func question(_ block: CommandBlock) -> String {
        if let exit = block.exit, exit != 0 { return "Why did `\(block.command)` fail (exit \(exit))?" }
        return "About `\(block.command)` and its output:"
    }
}
