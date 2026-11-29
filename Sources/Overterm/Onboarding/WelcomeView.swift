import SwiftUI

/// What a press on the welcome sheet asks of the window
/// (`TerminalWindowController.performWelcomeAction`).
package enum WelcomeAction: Equatable {
    /// A panel's tile: its own switch.
    case setPanel(SidebarPanel, Bool)
    case theme(Welcome.ThemeChoice)
    /// The sheet put away, then Settings ▸ Themes.
    case moreThemes
    /// The sheet put away, then the Setup page.
    case checkSetup
    /// Continue, Return or Esc: put away.
    case done
}

/// The welcome sheet (`Welcome`): the panels to keep, ticked as each
/// panel's setting says — a fresh install's look at this Mac already
/// unticks a tool that isn't here, and says so on its tile — and three
/// looks drawn in their own colours. Every press writes its setting at
/// once; the window behind changes with it. Its colours are the window's
/// theme's, so a look picked here dresses the sheet too.
package struct WelcomeView: View {
    @ObservedObject private var start: Start
    @ObservedObject private var theme: ChromeTheme
    private let perform: (WelcomeAction) -> Void
    @State private var previews: [String: TerminalTheme] = [:]

    package init(start: Start, theme: ChromeTheme, perform: @escaping (WelcomeAction) -> Void) {
        self._start = ObservedObject(wrappedValue: start)
        self._theme = ObservedObject(wrappedValue: theme)
        self.perform = perform
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: Welcome.title)
                    .font(.system(size: ChromeMetrics.text(20), weight: .semibold))
                    .foregroundStyle(theme.text)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("welcome.title")
                Text(verbatim: StartText.pitch).font(.system(size: ChromeMetrics.text(12.5))).foregroundStyle(theme.text2)
                Text(verbatim: StartText.privacy).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
            }
            panelsSection
            themeSection
            HStack(spacing: 14) {
                Button(Welcome.checkSetup) { perform(.checkSetup) }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.accentText)
                    .accessibilityIdentifier("welcome.checkSetup")
                Spacer()
                // Esc puts it away as Continue does: every choice is already written.
                Button("") { perform(.done) }
                    .keyboardShortcut(.cancelAction)
                    .frame(width: 0, height: 0)
                    .opacity(0)
                    .accessibilityHidden(true)
                Button(Welcome.done) { perform(.done) }
                    .keyboardShortcut(.defaultAction)
                    .controlSize(.large)
                    .accessibilityIdentifier("welcome.continue")
            }
            .font(.system(size: ChromeMetrics.text(12)))
        }
        .padding(24)
        .frame(width: 600)
        .background(theme.card)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Welcome.title)
        .accessibilityIdentifier("welcome")
        .onAppear(perform: readPreviews)
    }

    // MARK: Panels

    private var panelsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle(Welcome.panelsTitle, line: Welcome.panelsLine)
            if !start.panelsDecided, start.active {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(verbatim: Welcome.looking).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("welcome.looking")
            }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)], spacing: 8) {
                ForEach(Welcome.panels) { panel in panelTile(panel) }
            }
        }
    }

    private func panelTile(_ panel: SidebarPanel) -> some View {
        let on = start.panels[panel] ?? true
        let missing = start.hiddenAtInstall.contains(panel)
        return Button {
            perform(.setPanel(panel, !on))
        } label: {
            HStack(alignment: .top, spacing: 10) {
                panel.icon(selected: on)
                    .foregroundStyle(on ? theme.accentText : theme.text3)
                    .frame(width: 22, height: 22)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: panel.title).font(.system(size: ChromeMetrics.text(12.5), weight: .medium)).foregroundStyle(theme.text)
                    Text(verbatim: Welcome.line(of: panel))
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.text2)
                        .fixedSize(horizontal: false, vertical: true)
                    if missing {
                        Text(verbatim: Welcome.notFound).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                    }
                }
                Spacer(minLength: 4)
                Image(systemName: on ? "checkmark.circle.fill" : "circle")
                    .font(.system(size: ChromeMetrics.text(15)))
                    .foregroundStyle(on ? theme.accentText : theme.text3)
            }
            .padding(10)
            .frame(maxWidth: .infinity, minHeight: 64, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 8).fill(on ? theme.rowSel : Color.clear))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(on ? theme.accent.opacity(0.6) : theme.border))
            .contentShape(RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(panel.title)
        .accessibilityValue(on ? "on" : "off")
        .accessibilityHint(missing ? "\(Welcome.line(of: panel)). \(Welcome.notFound)" : Welcome.line(of: panel))
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier("welcome.panel.\(panel.rawValue)")
    }

    // MARK: Theme

    private var themeSection: some View {
        let current = Welcome.ThemeChoice.current(dark: start.theme.dark, light: start.theme.light, follows: start.theme.follows)
        return VStack(alignment: .leading, spacing: 8) {
            sectionTitle(Welcome.themeTitle, line: nil)
            HStack(spacing: 10) {
                ForEach(Welcome.ThemeChoice.allCases, id: \.self) { choice in
                    themeTile(choice, selected: choice == current)
                }
            }
            HStack(spacing: 8) {
                if let note = Welcome.themeNote(start.theme) {
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                        .accessibilityIdentifier("welcome.themeNote")
                }
                Spacer()
                Button(Welcome.moreThemes) { perform(.moreThemes) }
                    .buttonStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.accentText)
                    .accessibilityIdentifier("welcome.moreThemes")
            }
        }
    }

    private func themeTile(_ choice: Welcome.ThemeChoice, selected: Bool) -> some View {
        Button {
            perform(.theme(choice))
        } label: {
            VStack(spacing: 6) {
                HStack(spacing: 0) {
                    ForEach(choice.themes, id: \.self) { name in preview(name) }
                }
                .frame(height: 70)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .overlay(
                    RoundedRectangle(cornerRadius: 6).strokeBorder(selected ? theme.accent : theme.border, lineWidth: selected ? 2 : 1))
                Text(verbatim: choice.title)
                    .font(.system(size: ChromeMetrics.text(11.5), weight: selected ? .semibold : .regular))
                    .foregroundStyle(selected ? theme.text : theme.text2)
            }
            .frame(maxWidth: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(choice.title)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier("welcome.theme.\(choice.rawValue)")
    }

    /// A theme as a little terminal: its background, a prompt and a few
    /// lines in its own colours. A theme that can't be read is grey.
    private func preview(_ name: String) -> some View {
        let file = previews[name]
        let background = file?.background.color ?? Color.gray.opacity(0.3)
        func ansi(_ index: Int) -> Color { file?.ansi(index).color ?? Color.gray }
        let lines: [(Int, CGFloat)] = [(2, 0.55), (4, 0.75), (5, 0.4), (3, 0.6)]
        return ZStack(alignment: .topLeading) {
            background
            VStack(alignment: .leading, spacing: 5) {
                ForEach(lines.indices, id: \.self) { index in
                    HStack(spacing: 4) {
                        Capsule().fill(ansi(lines[index].0)).frame(width: 10, height: 4)
                        GeometryReader { geometry in
                            Capsule().fill((file?.foreground.color ?? Color.gray).opacity(0.75))
                                .frame(width: geometry.size.width * lines[index].1, height: 4)
                        }
                        .frame(height: 4)
                    }
                }
            }
            .padding(10)
        }
        .frame(maxWidth: .infinity)
    }

    private func readPreviews() {
        guard previews.isEmpty else { return }
        var read: [String: TerminalTheme] = [:]
        for name in [FreshInstall.darkTheme, FreshInstall.lightTheme] {
            if let file = ThemeCatalog.read(name) { read[name] = file }
        }
        previews = read
    }

    private func sectionTitle(_ title: String, line: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: title)
                .font(.system(size: ChromeMetrics.text(13.5), weight: .semibold))
                .foregroundStyle(theme.text)
                .accessibilityAddTraits(.isHeader)
            if let line { Text(verbatim: line).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3) }
        }
    }
}
