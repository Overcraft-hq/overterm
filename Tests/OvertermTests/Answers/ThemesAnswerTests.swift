import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSettingsPage

/// Settings ▸ Themes for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// a theme file's colours read, the gallery's filter, a theme file edited in
/// place, a VS Code theme imported, a name chosen beside the files there, the
/// gallery's grid and words, Back, and what the editor starts from. Every
/// theme is made up.
final class ThemesAnswerTests: XCTestCase {
    private static func hex(_ colour: ThemeColor?) -> Any { colour.map(ThemeImport.hex) ?? NSNull() }

    private static func theme(_ theme: TerminalTheme?) -> Any {
        guard let theme else { return NSNull() }
        return [
            "name": theme.name, "background": hex(theme.background), "foreground": hex(theme.foreground), "cursor": hex(theme.cursor),
            "selection": hex(theme.selection), "palette": theme.palette.map(ThemeImport.hex), "dark": theme.isDark,
            "ansi": (0...15).map { ThemeImport.hex(theme.ansi($0)) },
        ] as [String: Any]
    }

    static let colours = [
        "#ffffff", "#FFFFFF", "282a36", "#F0A", "f0a", "rgb:ff/00/aa", "rgb:f/0/a", "rgb:fff/000/aaa", "rgb:ff/00", "rgb:ff//aa", "RGB:FF/00/AA",
        "  #282A36 ", "\t#282a36\t", "cornflowerblue", "#12345", "#1234567", "", "#", "+12345", "#+12345", "-12345", "#-00000", "#gg0000",
        "#ffé", "#7f7f7f", "#808080", "#000000", "#0000ff", "0x1234",
    ]

    static let files: [(String, String)] = [
        ("Dracula", "palette = 0=#21222c\npalette = 1=#ff5555\npalette = 2=#50fa7b\nbackground = #282a36\nforeground = #f8f8f2\ncursor-color = #f8f8f2\nselection-background = #44475a"),
        ("Light", "background = #f7f7f7\nforeground = #000000"),
        ("Grey", "background = #7f7f7f\nforeground = #ffffff"),
        ("Grey2", "background = #808080\nforeground = #000000"),
        ("Blue", "background = #0000ff\nforeground = #ffffff"),
        ("No foreground", "background = #282a36"),
        ("Palette only", "palette = 1=#ff5555"),
        ("Empty", ""),
        ("Comments", "# Someone's theme\n\nbackground = #000000\nforeground = #ffffff\ncursor-text = #000000\nfont-size = 12\n  # indented comment = #ffffff\n"),
        ("Case", "BACKGROUND = #000000\nForeground=#FFFFFF\n  Cursor-Color   =   #ff0000  "),
        ("Gap", "background = #000000\nforeground = #ffffff\npalette = 0=#000001\npalette = 1=#000002\npalette = 3=#000004"),
        ("Out of range", "background = #000000\nforeground = #ffffff\npalette = 16=#ff0000\npalette = -1=#ff0000\npalette = 0=#010101"),
        ("Odd palette", "background = #000000\nforeground = #ffffff\npalette = 0 = #010101\npalette = +1=#020202\npalette = x=#030303\npalette = 2\npalette = 3=red"),
        ("Twice", "background = #000000\nbackground = #ffffff\nforeground = #ff0000\nbackground = nope"),
        ("Bad then good", "background = black\nforeground = #ffffff\nbackground = #101010"),
        ("No equals", "background #000000\nforeground = #ffffff"),
        ("Windows", "background = #000000\r\nforeground = #ffffff\r\n"),
        ("Value with equals", "background = #000000 = x\nforeground = #ffffff"),
        ("Bright", "background = #ffffff\nforeground = #000000\ncursor-color = rgb:00/80/ff\nselection-background = abc"),
    ]

    func testColoursAndThemes() {
        SharedAnswers.check(
            "themes", "color",
            Self.colours.map { text in
                let colour = ThemeColor(text)
                return .init(text, ["hex": Self.hex(colour), "brightness": colour.map { Int(($0.brightness * 255).rounded()) } ?? NSNull()] as [String: Any])
            })
        SharedAnswers.check(
            "themes", "parse",
            Self.files.map { name, text in .init(["name": name, "text": text], Self.theme(TerminalTheme.parse(text, name: name))) })
    }

    func testTheGalleryFilters() {
        let grounds: [(String, String)] = [
            ("Dracula", "#282a36"), ("Alabaster", "#f7f7f7"), ("My Dark", "#101010"), ("Nord", "#2e3440"), ("Catppuccin Latte", "#eff1f5"),
            ("Catppuccin Mocha", "#1e1e2e"), ("dracula soft", "#303030"), ("Something Else", "#ffffff"), ("One Half Light", "#fafafa"),
            ("Claude Dark", "#1f1e1d"),
        ]
        let entries = grounds.map { name, ground in
            ThemeCatalog.Entry(theme: TerminalTheme.parse("background = \(ground)\nforeground = #888888", name: name)!, source: .builtIn)
        }
        var cases: [SharedAnswers.Case] = []
        for showing in ThemeCatalog.Showing.allCases {
            for search in ["", "dark", "  DRAC ", "dracula", "catppuccin", "zzz", "a", " "] {
                for reversed in [false, true] {
                    let given = reversed ? entries.reversed() : entries
                    cases.append(
                        .init(
                            ["showing": showing.rawValue, "search": search, "names": given.map(\.theme.name)],
                            ThemeCatalog.filter(given, search: search, showing: showing).map(\.theme.name)))
                }
            }
        }
        SharedAnswers.check("themes", "filter", cases)
        SharedAnswers.check(
            "themes", "showing",
            ThemeCatalog.Showing.allCases.map { .init($0.rawValue, ["title": $0.title, "popular": ThemeCatalog.popular] as [String: Any]) })
    }

    func testAFileIsEditedInPlace() {
        let originals = [
            "", "\n", "# Dracula, from Ghostty\npalette = 0=#21222c\npalette = 1=#ff5555\nbackground = #282a36\nforeground = #f8f8f2\ncursor-text = #282a36",
            "background = #282a36\n\n\nforeground = #f8f8f2\n\n", "  Background =  #282a36 # note\n#background = #ffffff\nbackground = #000000",
            "palette = 03=#030303\npalette =  1 =#010101\npalette = x\npalette = 15=#0f0f0f", "no equals here\nforeground",
            "background = #000000\r\nforeground = #ffffff\r\n",
        ]
        let changes: [[String: String]] = [
            [:], ["background": "#000000"], ["background": "#000000", "palette 1": "#ff0000", "selection-background": "#ffffff", "palette 2": "#00ff00"],
            ["palette 3": "#333333", "palette 10": "#aaaaaa", "palette 0": "#000000", "foreground": "#eeeeee", "cursor-color": "#123456"],
            ["palette 03": "#abcdef", "palette x": "#fedcba"],
        ]
        var cases: [SharedAnswers.Case] = []
        for text in originals {
            for change in changes {
                let colours = change.mapValues { ThemeColor($0)! }
                cases.append(.init(["text": text, "changes": change], ThemeFile.set(colours, in: text)))
            }
        }
        SharedAnswers.check("themes", "file-set", cases)
    }

    func testAVSCodeThemeIsImported() {
        let texts = [
            ##"{"name": "Night Owl", "colors": {"terminal.background": "#011627", "terminal.foreground": "#d6deeb", "terminal.ansiRed": "#ef5350", "terminal.ansiBrightWhite": "#ffffff", "terminalCursor.foreground": "#80a4c2", "terminal.selectionBackground": "#1b90dd4d"}}"##,
            ##"// a comment\n{ "colors": { "editor.background": "#1e1e1e", "editor.foreground": "#d4d4d4", "editorCursor.foreground": "#aeafad", "editor.selectionBackground": "#264f78", }, }"##,
            ##"{"colors": {"button.background": "#fff"}}"##, ##"{"name": "x"}"##, "not json", ##"{"colors": []}"##, ##"{"colors": {"terminal.background": "#000000"}}"##,
            ##"{"colors": {"terminal.foreground": "#FFF", "terminal.ansiBlack": "#000", "terminal.ansiBlue": "red", "terminalCursor.background": "#123456"}}"##,
            ##"{"name": 5, "colors": {"terminal.background": "#000000", "editor.background": "#ffffff", "terminal.foreground": 7, "editor.foreground": "#eeeeee"}}"##,
            "[]", "",
        ]
        SharedAnswers.check(
            "themes", "vscode",
            texts.map { text in
                do throws(ThemeImport.Failure) {
                    let (name, colours) = try ThemeImport.vscode(text)
                    let file: Any
                    do throws(ThemeImport.Failure) { file = try colours.file(source: "theme.json") } catch { file = ["error": "\(error)"] }
                    return .init(text, ["name": name ?? NSNull(), "file": file] as [String: Any])
                } catch {
                    return .init(text, ["error": "\(error)"])
                }
            })
    }

    /// An iTerm2 colour entry, as a property list's dictionary.
    private func itermEntry(_ key: String, _ red: String, _ green: String, _ blue: String, space: String? = "sRGB") -> String {
        let space = space.map { "<key>Color Space</key><string>\($0)</string>" } ?? ""
        return "<key>\(key)</key><dict>\(space)<key>Red Component</key>\(red)<key>Green Component</key>\(green)<key>Blue Component</key>\(blue)<key>Alpha Component</key><real>1</real></dict>"
    }

    private func plist(_ body: String) -> String {
        ##"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict>"##
            + body + "</dict></plist>"
    }

    func testAnITermThemeIsImported() {
        func real(_ value: Double) -> String { "<real>\(value)</real>" }
        var full = (0...15).map { itermEntry("Ansi \($0) Color", real(Double($0) / 15), real(0.5), real(1 - Double($0) / 15)) }.joined()
        full += itermEntry("Background Color", real(0.08), real(0.09), real(0.1))
        full += itermEntry("Foreground Color", real(0.9), real(0.91), real(0.92))
        full += itermEntry("Cursor Color", real(0.5), real(0.6), real(0.7))
        full += itermEntry("Cursor Text Color", real(0), real(0), real(0))
        full += itermEntry("Selection Color", real(0.25), real(0.3), real(0.35))
        full += itermEntry("Selected Text Color", real(1), real(1), real(1))
        let texts = [
            plist(full),
            // Older files: no colour space, the calibrated generic RGB.
            plist(itermEntry("Background Color", real(0.1), real(0.2), real(0.3), space: nil) + itermEntry("Foreground Color", real(0.8), real(0.8), real(0.8), space: nil)),
            plist(itermEntry("Background Color", real(0.1), real(0.2), real(0.3), space: "Calibrated") + itermEntry("Foreground Color", real(1), real(0), real(0), space: "Device")),
            plist(itermEntry("Background Color", real(0.1), real(0.2), real(0.3), space: "P3") + itermEntry("Foreground Color", real(0), real(1), real(0), space: "p3")),
            plist(itermEntry("Background Color", real(0.1), real(0.2), real(0.3), space: "SRGB") + itermEntry("Foreground Color", real(1), real(1), real(1), space: "Lab")),
            // Integers, a boolean, out of range, and what isn't a number.
            plist(itermEntry("Background Color", "<integer>0</integer>", "<integer>1</integer>", "<true/>") + itermEntry("Foreground Color", real(1.5), real(-0.5), real(0.5))),
            plist(itermEntry("Background Color", "<string>0.5</string>", real(0), real(0)) + itermEntry("Foreground Color", real(1), real(1), real(1))),
            plist(itermEntry("Background Color", real(0.2), real(0.2), real(0.2))),
            plist(itermEntry("Foreground Color", real(0.2), real(0.2), real(0.2)) + itermEntry("Ansi 3 Color", real(1), real(0.5), real(0))),
            plist(itermEntry("Ansi 0 Color", real(0), real(0), real(0)) + itermEntry("Ansi 16 Color", real(1), real(1), real(1))),
            plist(""),
            plist("<key>Background Color</key><string>#000000</string>" + itermEntry("Foreground Color", real(1), real(1), real(1))),
            // No blue.
            plist(
                "<key>Background Color</key><dict><key>Red Component</key><real>0</real><key>Green Component</key><real>0</real></dict>"
                    + itermEntry("Foreground Color", real(1), real(1), real(1))),
            ##"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><array><real>1</real></array></plist>"##,
            // OpenStep's old text form, which the property list reader also takes.
            ##"{ "Background Color" = { "Color Space" = sRGB; "Red Component" = 0.5; "Green Component" = 0.25; "Blue Component" = 0; }; }"##,
            "not a property list", "",
        ]
        SharedAnswers.check(
            "themes", "iterm",
            texts.map { (text: String) -> SharedAnswers.Case in
                do throws(ThemeImport.Failure) {
                    let colours = try ThemeImport.iterm(Data(text.utf8))
                    let file: Any
                    do throws(ThemeImport.Failure) { file = try colours.file(source: "theme.itermcolors") } catch { file = ["error": "\(error)"] }
                    return .init(text, ["file": file])
                } catch {
                    return .init(text, ["error": "\(error)"])
                }
            })
        // Each colour space, converted to sRGB's bytes.
        var colours: [SharedAnswers.Case] = []
        let steps = [0.0, 0.05, 0.2, 0.5, 0.75, 1.0]
        for space in ["sRGB", "P3", "Calibrated"] {
            for red in steps {
                for green in steps {
                    for blue in steps {
                        let text = plist(itermEntry("Background Color", real(red), real(green), real(blue), space: space) + itermEntry("Foreground Color", real(0), real(0), real(0)))
                        let hex = (try? ThemeImport.iterm(Data(text.utf8)))?.background.map(ThemeImport.hex)
                        colours.append(.init(["space": space, "red": red, "green": green, "blue": blue], hex ?? NSNull()))
                    }
                }
            }
        }
        SharedAnswers.check("themes", "iterm-colour", colours)
    }

    func testANameIsChosenBesideTheFilesThere() throws {
        var cases: [SharedAnswers.Case] = []
        let names = ["Night Owl", "Night/Owl", "  spaced  ", "", "   ", "a/b/c", "Dracula"]
        let present: [[String]] = [[], ["Night Owl"], ["Night Owl", "Night Owl 2"], ["Imported", " 2"], ["Dracula", "Dracula 2", "Dracula 4"]]
        for existing in present {
            for name in names {
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("theme-names-\(UUID().uuidString)")
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                defer { try? FileManager.default.removeItem(at: dir) }
                for file in existing { try "".write(to: dir.appendingPathComponent(file), atomically: true, encoding: .utf8) }
                cases.append(.init(["name": name, "existing": existing], try ThemeImport.save("x", named: name, in: dir)))
            }
        }
        SharedAnswers.check("themes", "save-name", cases)
    }

    func testTheGrid() {
        SharedAnswers.check(
            "themes", "columns",
            [-10.0, 0, 1, 100, 208, 221, 222, 429, 430, 431, 1176, 4000].map { .init($0, ThemeGallery.columns(width: CGFloat($0))) })
        var moves: [SharedAnswers.Case] = []
        let named: [(String, ThemeGallery.Move)] = [("left", .left), ("right", .right), ("up", .up), ("down", .down)]
        for (word, move) in named {
            for columns in [0, 1, 4] {
                for count in [0, 1, 10] {
                    for index in [nil, -1, 0, 1, 3, 4, 5, 6, 9, 10] as [Int?] {
                        let to = ThemeGallery.target(from: index, move, columns: columns, count: count)
                        moves.append(.init(["move": word, "columns": columns, "count": count, "from": index ?? NSNull()] as [String: Any], to ?? NSNull()))
                    }
                }
            }
        }
        SharedAnswers.check("themes", "target", moves)
        var spoken: [SharedAnswers.Case] = []
        for dark in [false, true] {
            for selected in [false, true] {
                for yours in [false, true] {
                    let input: [String: Any] = ["name": "Dracula", "dark": dark, "selected": selected, "yours": yours]
                    spoken.append(.init(input, ThemeGallery.spokenLabel(name: "Dracula", isDark: dark, isSelected: selected, isYours: yours)))
                }
            }
        }
        SharedAnswers.check("themes", "spoken", spoken)
    }

    func testBack() {
        let runs: [[[String]]] = [
            [], [["dark", "Dracula", ""]], [["dark", "Dracula", ""], ["dark", "Nord", "Dracula"]], [["dark", "Nord", "Nord"]],
            [["dark", "Dracula", ""], ["light", "Latte", "Alabaster"], ["dark", "Dracula", "Dracula"]],
            [["light", "Latte", ""], ["light", "", "Latte"]],
        ]
        SharedAnswers.check(
            "themes", "history",
            runs.map { picks in
                var history = ThemeHistory()
                for pick in picks { history.picked(pick[1], over: pick[2], in: ThemeSlot(rawValue: pick[0])!) }
                let back = ThemeSlot.allCases.map { slot -> Any in
                    guard let previous = history.previous(in: slot) else { return NSNull() }
                    return ["previous": previous, "title": ThemeHistory.backTitle(previous)]
                }
                return .init(picks, ["dark": back[0], "light": back[1]] as [String: Any])
            })
        SharedAnswers.check(
            "themes", "slot", ThemeSlot.allCases.map { .init($0.rawValue, ["key": $0.key, "title": $0.title]) })
    }
}
