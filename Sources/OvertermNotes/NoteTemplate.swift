import Foundation

/// Obsidian's core Templates: `{{title}}`, `{{date}}` and `{{time}}`, each
/// in the format the vault's templates settings name, or one given after a
/// colon — `{{date:dddd, MMMM Do}}`. Pure.
package enum NoteTemplate {
    private static let cache = RegexCache()

    package static func apply(_ text: String, title: String, date: Date, settings: ObsidianSettings, locale: Locale = .current) -> String {
        guard let regex = cache.regex(#"\{\{\s*(title|date|time)\s*(?::([^}]*))?\}\}"#, [.caseInsensitive]) else { return text }
        let ns = text as NSString
        var out = ""
        var last = 0
        for match in regex.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
            out += ns.substring(with: NSRange(location: last, length: match.range.location - last))
            let name = ns.substring(with: match.range(at: 1)).lowercased()
            let given = match.range(at: 2).location == NSNotFound ? nil : ns.substring(with: match.range(at: 2)).trimmingCharacters(in: .whitespaces)
            switch name {
            case "title": out += title
            case "date": out += MomentFormat.string(from: date, format: given ?? settings.templateDateFormat, locale: locale)
            default: out += MomentFormat.string(from: date, format: given ?? settings.templateTimeFormat, locale: locale)
            }
            last = NSMaxRange(match.range)
        }
        return out + ns.substring(from: last)
    }
}

/// The vault's daily notes by day (NOTE-G8): which path is the note of
/// which day, by Obsidian's Daily notes folder and format, read from the
/// paths the index already holds — nothing read from the disk. Pure.
package enum DailyNotes {
    /// The day `path` (vault-relative) is the daily note of; nil for any
    /// other note. Strict: the name must be the format's own for that day.
    package static func day(of path: String, settings: ObsidianSettings, calendar: Calendar = .current) -> Date? {
        guard path.lowercased().hasSuffix(".md") else { return nil }
        var name = String(path.dropLast(3))
        let folder = settings.dailyFolder.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        if !folder.isEmpty {
            guard name.lowercased().hasPrefix(folder.lowercased() + "/") else { return nil }
            name = String(name.dropFirst(folder.count + 1))
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.isLenient = false
        formatter.dateFormat = MomentFormat.pattern(settings.dailyFormat)
        guard let date = formatter.date(from: name) else { return nil }
        let day = calendar.startOfDay(for: date)
        // The format's own name for that day, or it isn't one (`2026-3-7` for `YYYY-MM-DD`).
        guard formatter.string(from: day) == name else { return nil }
        return day
    }

    /// Every daily note among `paths`, oldest first.
    package static func all(in paths: [String], settings: ObsidianSettings, calendar: Calendar = .current) -> [(day: Date, path: String)] {
        paths.compactMap { path in day(of: path, settings: settings, calendar: calendar).map { (day: $0, path: path) } }
            .sorted { $0.day < $1.day }
    }

    /// The daily note nearest before (or after, `forward`) `day`, among `notes`.
    package static func neighbour(of day: Date, forward: Bool, in notes: [(day: Date, path: String)]) -> String? {
        forward ? notes.first { $0.day > day }?.path : notes.last { $0.day < day }?.path
    }
}

extension NotesVault {
    /// Where the daily note for `date` is: the folder and format of Obsidian's
    /// Daily notes settings (a format may hold folders: `YYYY/MM/DD`).
    package func dailyNote(for date: Date) -> URL {
        let name = MomentFormat.string(from: date, format: settings.dailyFormat)
        var folder = root
        let trimmed = settings.dailyFolder.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        if !trimmed.isEmpty { folder = folder.appendingPathComponent(trimmed, isDirectory: true) }
        return folder.appendingPathComponent(name + ".md")
    }

    /// A template named as Obsidian's settings name them: vault-relative,
    /// `.md` optional.
    package func template(_ path: String) -> URL? {
        let trimmed = path.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard !trimmed.isEmpty else { return nil }
        let url = root.appendingPathComponent(trimmed.hasSuffix(".md") ? trimmed : trimmed + ".md")
        return contains(url) ? url : nil
    }

    /// The template `notes.branchTemplate` names, read (NOTE-G9); nil when
    /// the setting is empty or names no note of the vault — the branch note
    /// then starts as Overterm writes it. Reads a file: off the main thread.
    package func branchTemplate(_ setting: String) -> String? {
        guard let url = template(setting) else { return nil }
        return try? NoteFiles.read(url)
    }

    /// The templates in the templates folder, for Insert Template.
    package var templates: [URL] {
        let trimmed = settings.templatesFolder.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard !trimmed.isEmpty else { return [] }
        let folder = root.appendingPathComponent(trimmed, isDirectory: true)
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension.lowercased() == "md" }
            .sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }
    }

    /// `Untitled.md`, else `Untitled 1.md`… — a name nothing in `folder` has.
    package static func freeName(_ base: String, extension ext: String, in folder: URL) -> URL {
        let suffix = ext.isEmpty ? "" : "." + ext
        var candidate = folder.appendingPathComponent(base + suffix)
        var number = 1
        while FileManager.default.fileExists(atPath: candidate.path) || NoteFiles.isEvicted(candidate) {
            candidate = folder.appendingPathComponent("\(base) \(number)\(suffix)")
            number += 1
        }
        return candidate
    }
}

/// Files put into the vault from a note — a pasted image, a file dropped
/// in — where Obsidian puts them, named as it names them. Pure but for
/// the names already taken.
package enum NoteAttachments {
    /// Obsidian's name for a pasted image: `Pasted image 20261025101500.png`.
    package static func pastedName(at date: Date, extension ext: String = "png") -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMddHHmmss"
        return "Pasted image \(formatter.string(from: date)).\(ext)"
    }

    /// The embed for a file put at `path` (vault-relative), from the note at
    /// `source`: `![[name]]`, or `![](path)` when the vault uses Markdown links.
    package static func embed(_ path: String, from source: String, resolver: LinkResolver, settings: ObsidianSettings) -> String {
        if settings.useMarkdownLinks {
            let target =
                settings.newLinkFormat == "relative" ? LinkResolver.relative(path, from: LinkResolver.folder(of: source)) : path
            return "![](\(target.replacingOccurrences(of: "%", with: "%25").replacingOccurrences(of: " ", with: "%20")))"
        }
        return "![[\(resolver.linkText(for: path, from: source, format: settings.newLinkFormat))]]"
    }
}

/// Terminal text put into a note: under the time and the command it came
/// from, fenced so it reads as it printed. Pure.
package enum NoteAppend {
    package static func entry(_ text: String, command: String?, folder: String?, date: Date, settings: ObsidianSettings) -> String {
        var heading = "#### " + MomentFormat.string(from: date, format: settings.templateTimeFormat)
        if let command, !command.isEmpty { heading += " — `\(command.replacingOccurrences(of: "`", with: "'", options: .literal))`" }
        if let folder, !folder.isEmpty { heading += " in \((folder as NSString).abbreviatingWithTildeInPath)" }
        // A fence longer than any run of backticks in the text.
        var fence = "```"
        while text.contains(fence) { fence += "`" }
        return "\(heading)\n\(fence)\n\(text.trimmingCharacters(in: .newlines))\n\(fence)\n"
    }

    /// `entry` after `existing`, a blank line between.
    package static func append(_ entry: String, to existing: String) -> String {
        if existing.isEmpty { return entry }
        let trimmed = existing.hasSuffix("\n") ? existing : existing + "\n"
        return trimmed + (trimmed.hasSuffix("\n\n") ? "" : "\n") + entry
    }
}

/// A note kept for a branch of a repository — what the work on it is
/// about, decisions, links — found again from any tab on that branch.
package enum BranchNote {
    /// `Branches/<repo>/<branch>.md`, a branch's slashes as dashes.
    package static func path(repo: String, branch: String) -> String { BranchNotes.path(repo: repo, branch: branch) }

    /// The note's first text: `template` — the vault's note
    /// `notes.branchTemplate` names (NOTE-G9) — with `{{branch}}`,
    /// `{{repo}}` and `{{checkout}}` filled in, then Templates' own
    /// (`{{title}}` the branch); Overterm's own when there is none.
    package static func text(
        repo: String, branch: String, checkout: String, date: Date, template: String?, settings: ObsidianSettings, locale: Locale = .current
    ) -> String {
        guard let template else { return text(repo: repo, branch: branch, checkout: checkout, date: date) }
        let shown = (checkout as NSString).abbreviatingWithTildeInPath
        var filled = template
        if let regex = cache.regex(#"\{\{\s*(branch|repo|checkout)\s*\}\}"#, [.caseInsensitive]) {
            let ns = template as NSString
            var out = ""
            var last = 0
            for match in regex.matches(in: template, range: NSRange(location: 0, length: ns.length)) {
                out += ns.substring(with: NSRange(location: last, length: match.range.location - last))
                switch ns.substring(with: match.range(at: 1)).lowercased() {
                case "branch": out += branch
                case "repo": out += repo
                default: out += shown
                }
                last = NSMaxRange(match.range)
            }
            filled = out + ns.substring(from: last)
        }
        return NoteTemplate.apply(filled, title: branch, date: date, settings: settings, locale: locale)
    }

    private static let cache = RegexCache()

    package static func text(repo: String, branch: String, checkout: String, date: Date) -> String {
        """
        ---
        repo: \(repo)
        branch: \(branch)
        checkout: \((checkout as NSString).abbreviatingWithTildeInPath)
        created: \(MomentFormat.string(from: date, format: "YYYY-MM-DD"))
        tags: [branch]
        ---
        # \(branch)


        """
    }
}
