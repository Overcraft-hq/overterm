import XCTest

@testable import Overterm
@testable import OvertermSettingsPage

/// Settings' Reset Section… (`SettingsPageModel.offersSectionReset`,
/// `resettable`, `keptOnReset`, `sectionResetQuestion`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): which sections offer it, and for
/// settings the file sets, what it takes back, what it leaves and what it asks.
@MainActor
final class SettingsSectionResetAnswerTests: XCTestCase {
    func testWhichSectionsOfferIt() {
        let cases = SettingsSection.allCases.map {
            SharedAnswers.Case(["section": $0.rawValue], SettingsPageModel.offersSectionReset($0))
        }
        SharedAnswers.check("settings", "section-reset-offered", cases)
    }

    /// Every section, with all its settings set, with every other one set, and
    /// with only its security settings set: the model's filters as it applies
    /// them, then the question over what they leave.
    func testWhatItTakesBackAndAsks() {
        var cases: [SharedAnswers.Case] = []
        for section in SettingsSection.allCases {
            let specs = SettingsSchema.specs(in: section)
            let patterns: [(String, [String])] = [
                ("all", specs.map(\.key)),
                ("every other", specs.enumerated().filter { $0.offset % 2 == 0 }.map(\.element.key)),
                ("security", specs.filter(\.heldWhenEditedOutside).map(\.key)),
                ("none", []),
            ]
            for (name, set) in patterns {
                let isSet = Set(set)
                let reset = specs.filter { !$0.heldWhenEditedOutside && isSet.contains($0.key) }
                let kept = specs.filter { $0.heldWhenEditedOutside && isSet.contains($0.key) }
                let question = SettingsPageModel.sectionResetQuestion(
                    section: section.title, settings: reset.map { ($0.title, $0.key) }, kept: kept.map { ($0.title, $0.key) })
                cases.append(
                    SharedAnswers.Case(
                        ["section": section.rawValue, "pattern": name, "set": set],
                        [
                            "reset": reset.map(\.key), "kept": kept.map(\.key),
                            "title": question.title, "detail": question.detail,
                        ]))
            }
        }
        SharedAnswers.check("settings", "section-reset", cases)
    }

    /// The question alone, with names of any kind.
    func testTheQuestion() {
        let lists: [(String, [(String, String)], [(String, String)])] = [
            ("General", [("Close asks", "general.confirmClose")], []),
            ("Editor", [("A", "editor.a"), ("B", "editor.b")], []),
            ("Database", [("Font size", "database.fontSize")], [("Agents' access", "database.agentAccess")]),
            ("Docker", [], [("Agents' access", "docker.agentAccess")]),
            ("Notes", [("“Quoted” — é", "notes.x")], []),
        ]
        let cases = lists.map { section, settings, kept in
            let question = SettingsPageModel.sectionResetQuestion(section: section, settings: settings, kept: kept)
            return SharedAnswers.Case(
                ["section": section, "settings": settings.map { [$0.0, $0.1] }, "kept": kept.map { [$0.0, $0.1] }],
                ["title": question.title, "detail": question.detail])
        }
        SharedAnswers.check("settings", "section-reset-question", cases)
    }
}
