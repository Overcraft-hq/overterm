import AppKit
import Combine

/// The menu bar item (Settings ▸ General ▸ Menu Bar): the app's, whichever
/// windows are open. By default it is what it always was — the Inbox's tray
/// and the count while any tab needs you, gone otherwise — and the menu
/// behind it says what needs you, this Mac's CPU, memory and disk, the
/// agents' work and quota, and the clipboard history's state.
///
/// What it reads (CLAUDE.md, One census per tick): nothing of its own. Its
/// figures come from models already loaded — the census's latest snapshot,
/// `DiskSpaceGuard`'s last statfs, every window's `UsageModel`, the tabs.
/// Only while the button shows CPU or memory does it want the census's
/// meters (`ActivityLevel.meters`, a few counters a tick, every
/// `meterInterval`), and only while it shows disk does it count as one of
/// the disk guard's readers (one statfs a minute); both are dropped the
/// moment it hides or stops showing them. An open menu wants the meters
/// for as long as it is open, and asks the guard for one read. Never in an
/// isolated run.
@MainActor
package final class MenuBarItem: NSObject, NSMenuDelegate {
    package static let shared = MenuBarItem()

    /// How often the button's CPU and memory come: a glance, not a meter.
    package static let meterInterval: Duration = .seconds(5)
    /// …and an open menu's, which is being looked at.
    package static let openMenuInterval: Duration = .seconds(2)

    private var item: NSStatusItem?
    private let menu = NSMenu()
    private var started = false
    private var pending = false
    private var cancellables: Set<AnyCancellable> = []
    /// The latest meters any tick read: a light tick in between carries none.
    private var meters: SystemMeters?
    /// What the item asked for, so a want is said only when it changes.
    private var wantsMeters = false
    private var readsDisk = false
    /// The open menu's own want, a reader of its own.
    private final class MenuReader {}
    private var menuReader: MenuReader?
    private var ageTimer: Timer?
    /// The button as last drawn: drawn again only when it changes.
    private var drawn: (icon: String, segments: [MenuBarStatus.Segment])?
    /// The open menu: its model's shape, its items by row, their actions.
    private var shape: [String] = []
    private var items: [String: NSMenuItem] = [:]
    private var actions: [String: MenuBarMenu.Action] = [:]

    override private init() {
        super.init()
        menu.delegate = self
        menu.autoenablesItems = false
    }

    // MARK: The button

    /// Something it shows may have changed: the item looks again once this
    /// turn of the run loop is done — every terminal event calls this.
    package func setNeedsUpdate() {
        guard !AppEnvironment.isIsolated, !pending else { return }
        pending = true
        Task { @MainActor in
            self.pending = false
            self.update()
        }
    }

    private func startOnce() {
        guard !started else { return }
        started = true
        Settings.shared.changes
            .filter { keys in keys.contains { $0.hasPrefix(MenuBarOptions.keyPrefix) } }
            .sink { [weak self] _ in self?.setNeedsUpdate() }
            .store(in: &cancellables)
        // `@Published` emits before it changes: the emitted snapshot is used.
        ActivityMonitor.shared.$snapshot
            .compactMap { $0?.meters }
            .sink { [weak self] meters in self?.metersCame(meters) }
            .store(in: &cancellables)
        DiskSpaceGuard.shared.$space
            .dropFirst()
            .sink { [weak self] _ in self?.diskCame() }
            .store(in: &cancellables)
    }

    private func metersCame(_ meters: SystemMeters) {
        self.meters = meters
        if menuReader != nil { refreshOpenMenu() }
        if wantsMeters { setNeedsUpdate() }
    }

    /// `@Published` emits before it changes: the guard is read once it has.
    private func diskCame() {
        if menuReader != nil { Task { @MainActor in self.refreshOpenMenu() } }
        if readsDisk { setNeedsUpdate() }
    }

    private var options: MenuBarOptions {
        let settings = Settings.shared
        return MenuBarOptions.from(string: { settings.string($0) }, bool: { settings.bool($0) })
    }

    private func update() {
        guard !AppEnvironment.isIsolated else { return }
        startOnce()
        let options = self.options
        let needsYou = TerminalWindowController.attentionCount
        let shown = MenuBarStatus.isShown(options, needsYou: needsYou)
        reading(meters: shown && options.readsMeters, disk: shown && options.disk, ages: shown && options.usage)
        guard shown else {
            item.map { NSStatusBar.system.removeStatusItem($0) }
            item = nil
            drawn = nil
            return
        }
        let item = self.item ?? NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if self.item == nil {
            item.menu = menu
            self.item = item
        }
        let segments = MenuBarStatus.segments(facts(needsYou: needsYou, options: options), options: options)
        let icon = MenuBarStatus.icon(needsYou: needsYou)
        guard drawn.map({ $0.icon != icon || $0.segments != segments }) ?? true, let button = item.button else { return }
        drawn = (icon, segments)
        button.image = MenuBarButtonImage.make(icon: icon, segments: segments)
        button.title = ""
        button.imagePosition = .imageOnly
        button.setAccessibilityLabel(MenuBarStatus.accessibilityLabel(segments))
        button.toolTip = MenuBarStatus.tooltip(segments)
    }

    /// The wants follow what the button shows: on while shown, dropped
    /// otherwise.
    private func reading(meters: Bool, disk: Bool, ages: Bool) {
        if meters != wantsMeters {
            wantsMeters = meters
            if meters {
                ActivityMonitor.shared.want(self, .meters, every: Self.meterInterval)
            } else {
                ActivityMonitor.shared.unwant(self)
            }
        }
        if disk != readsDisk {
            readsDisk = disk
            DiskSpaceGuard.shared.window(self, visible: disk)
        }
        // A quota figure's age moves on its own; the usage models refresh
        // every two minutes while the app is in front.
        if ages, ageTimer == nil {
            let timer = Timer(timeInterval: 60, repeats: true) { _ in
                Task { @MainActor in MenuBarItem.shared.setNeedsUpdate() }
            }
            timer.tolerance = 10
            RunLoop.main.add(timer, forMode: .common)
            ageTimer = timer
        } else if !ages {
            ageTimer?.invalidate()
            ageTimer = nil
        }
    }

    private func facts(needsYou: Int, options: MenuBarOptions) -> MenuBarFacts {
        let meters = self.meters
        let tabs = WindowList.tabs()
        let summary = needsYou > 0 ? AttentionSummary(marks: tabs.map(\.activity.mark)).text : nil
        return MenuBarFacts(
            needsYou: needsYou, summary: summary, cpu: meters?.cpu, memoryUsed: meters?.used, diskFree: DiskSpaceGuard.shared.space?.free,
            gauge: options.usage ? Self.gauge() : nil, working: options.working ? tabs.count(where: { Self.isWorkingAgent($0) }) : 0)
    }

    private static func isWorkingAgent(_ tab: Tab) -> Bool { tab.activity.isWorking && tab.askableAgent != nil }

    /// The usage model with figures: the front window's first.
    private static var usageModel: UsageModel? {
        let front = WindowList.front
        return ([front].compactMap { $0 } + WindowList.controllers).first { $0.usage.isAvailable }?.usage
    }

    /// The strip's gauge's figure, with its age; a rolled-over one when the
    /// agents' figures all predate the windows running now.
    private static func gauge(_ now: Date = Date()) -> MenuBarUsage? {
        guard let model = usageModel else { return nil }
        if let shown = model.chipMeter(now) {
            return MenuBarUsage(
                provider: shown.snapshot.provider.name, meter: shown.meter.name, usedPercent: shown.meter.usedPercent,
                asOf: shown.snapshot.metersAsOf, resets: shown.meter.resets(now))
        }
        return model.providers.first { $0.isStale(now) }.map {
            MenuBarUsage(provider: $0.provider.name, meter: nil, usedPercent: nil, asOf: $0.metersAsOf)
        }
    }

    // MARK: The menu

    package func menuNeedsUpdate(_ menu: NSMenu) { rebuild(MenuBarMenu.make(input())) }

    package func menuWillOpen(_ menu: NSMenu) {
        let reader = MenuReader()
        menuReader = reader
        // Read while it is looked at: the meters from the census, the
        // volume from the guard's one statfs.
        ActivityMonitor.shared.want(reader, .meters, every: Self.openMenuInterval)
        DiskSpaceGuard.shared.read()
    }

    package func menuDidClose(_ menu: NSMenu) {
        if let menuReader { ActivityMonitor.shared.unwant(menuReader) }
        menuReader = nil
    }

    /// The open menu, from what has come since it opened: in place while
    /// its rows are the same ones.
    private func refreshOpenMenu() {
        guard menuReader != nil else { return }
        let model = MenuBarMenu.make(input())
        guard model.shape == shape else { return rebuild(model) }
        for section in model.sections {
            for row in section.rows { if let item = items[row.id] { fill(item, with: row) } }
        }
    }

    private func rebuild(_ model: MenuBarMenu) {
        menu.removeAllItems()
        items = [:]
        actions = [:]
        shape = model.shape
        for (index, section) in model.sections.enumerated() {
            if index > 0 { menu.addItem(.separator()) }
            if let title = section.title { menu.addItem(NSMenuItem.sectionHeader(title: title)) }
            for row in section.rows {
                let item = NSMenuItem(title: row.title, action: nil, keyEquivalent: "")
                fill(item, with: row)
                items[row.id] = item
                if let action = row.action {
                    actions[row.id] = action
                    item.target = self
                    item.action = #selector(pick(_:))
                    item.representedObject = row.id
                }
                menu.addItem(item)
            }
        }
    }

    /// An action is a plain item; a line that only says something is a
    /// view of its own (`MenuBarRowView`) — a disabled item would do
    /// nothing too, but macOS draws it in a grey the menu all but hides.
    private func fill(_ item: NSMenuItem, with row: MenuBarMenu.Row) {
        if item.title != row.title { item.title = row.title }
        item.isEnabled = true
        guard row.action != nil else {
            let view = item.view as? MenuBarRowView ?? MenuBarRowView()
            view.show(row)
            if item.view !== view { item.view = view }
            return
        }
        if item.subtitle != row.detail { item.subtitle = row.detail }
        item.image = row.symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }
        if item.badge?.itemCount != row.badge ?? 0 || (item.badge == nil) != (row.badge == nil) {
            item.badge = row.badge.map { NSMenuItemBadge(count: $0) }
        }
    }

    /// What the menu says now, from the models as they stand.
    private func input(_ now: Date = Date()) -> MenuBarMenu.Input {
        var input = MenuBarMenu.Input()
        let controllers = WindowList.controllers
        let tabs = WindowList.tabs(first: WindowList.front)
        let waiting = AttentionWatch.waiting(in: tabs)
        input.summary = AttentionSummary(marks: waiting.map(\.activity.mark)).text
        input.waiting = waiting.compactMap { tab in
            let mark: MenuBarMenu.WaitingTab.Mark
            switch tab.activity.mark {
            case .waiting: mark = .waiting
            case .failed: mark = .failed
            case .done: mark = .done
            case .none: return nil
            }
            let window =
                controllers.count > 1
                ? WindowList.owner(ofTab: tab.id).map { String(format: "Window %d", $0.slot) } : nil
            return MenuBarMenu.WaitingTab(
                id: tab.id, title: tab.title, mark: mark, agent: tab.askableAgent?.agent.name, window: window, note: tab.activity.note,
                waitingSince: tab.activity.waitingSince)
        }
        let meters = self.meters ?? ActivityMonitor.shared.lastFull?.meters
        input.cpu = meters?.cpu
        input.memoryUsed = meters?.used
        input.memoryTotal = meters?.memory
        if let pressure = meters?.pressure, pressure == .warning || pressure == .critical { input.pressure = pressure.rawValue }
        let guarded = DiskSpaceGuard.shared
        input.volumes = guarded.readings.map { reading in
            MenuBarMenu.Volume(
                name: reading.name ?? (reading.key == "home" ? "Your disk" : "Another volume"), free: reading.space.free,
                isHome: reading.key == "home", low: guarded.level(of: reading) != .ok, total: reading.space.total)
        }
        input.working = tabs.count(where: { Self.isWorkingAgent($0) })
        input.waitingAgents = tabs.count(where: { $0.activity.mark == .waiting && $0.askableAgent != nil })
        if let model = Self.usageModel {
            input.usage = model.providers.compactMap { snapshot in
                guard !snapshot.meters.isEmpty else { return nil }
                let spent = model.scope == .today ? snapshot.spend.dollars.flatMap { $0 > 0 ? $0 : nil } : nil
                guard let meter = snapshot.chipMeter(now) else {
                    return MenuBarUsage(provider: snapshot.provider.name, meter: nil, usedPercent: nil, asOf: snapshot.metersAsOf, spentToday: spent)
                }
                return MenuBarUsage(
                    provider: snapshot.provider.name, meter: meter.name, usedPercent: meter.usedPercent, asOf: snapshot.metersAsOf,
                    resets: meter.resets(now), spentToday: spent)
            }
        }
        input.clipboardOn = ClipboardHistory.shared.active
        // What is already known, never read for this: the tabs' ports from
        // the census, Docker's containers while it is connected, the forwards.
        input.listening = Set(tabs.flatMap { $0.panePorts.values.flatMap { $0.map(\.port) } }).count
        let docker = DockerModel.shared
        input.containers = docker.connection.isRunning ? docker.containers.count(where: { $0.State == "running" }) : nil
        input.forwards = KubeForwards.shared.forwards.count(where: \.isForwarding)
        return input
    }

    @objc private func pick(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String, let action = actions[id] else { return }
        Self.perform(action)
    }

    private static func perform(_ action: MenuBarMenu.Action) {
        if case .tab(let id) = action {
            WindowList.owner(ofTab: id)?.reveal(tabID: id)
            return
        }
        if case .newWindow = action {
            NSApp.activate(ignoringOtherApps: true)
            TerminalWindowController.openWindow(beside: WindowList.front)
            return
        }
        guard let front = WindowList.front else { return }
        NSApp.activate(ignoringOtherApps: true)
        front.window?.makeKeyAndOrderFront(nil)
        switch action {
        case .inbox: front.showFromMenuBar()
        case .activity: front.showActivityPage()
        case .disk: front.showDiskPage()
        case .usage: front.showUsagePane()
        case .clipboardHistory: front.showClipboardHistory(nil)
        case .clipboardSettings: front.openSettings(.clipboard, focus: "clipboard.history")
        case .settings: front.openSettings()
        case .tab, .newWindow: break
        }
    }
}

/// The button's picture: the icon, then each figure beside its symbol, in
/// the menu bar's text with monospaced digits — one template image, so the
/// menu bar tints it for light, dark and a pressed button alike.
/// Nonisolated: AppKit may draw an image off the main thread, and a
/// closure written in a main-actor type traps there (CLAUDE.md).
enum MenuBarButtonImage {
    nonisolated static func make(icon: String, segments: [MenuBarStatus.Segment]) -> NSImage {
        let height: CGFloat = 18
        let font = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.black]
        let iconImage = NSImage(systemSymbolName: icon, accessibilityDescription: nil)?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 14, weight: .regular))
        let small = NSImage.SymbolConfiguration(pointSize: 11, weight: .regular)
        // Each piece: the gap before it, then a symbol, a text or both.
        var pieces: [(gap: CGFloat, image: NSImage?, text: String?)] = [(0, iconImage, nil)]
        for segment in segments {
            if segment.kind == .needsYou {
                pieces.append((3, nil, segment.text))
            } else {
                let symbol = segment.symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil)?.withSymbolConfiguration(small) }
                pieces.append((8, symbol, nil))
                pieces.append((symbol == nil ? 0 : 2, nil, segment.text))
            }
        }
        let width = pieces.reduce(CGFloat(0)) { total, piece in
            total + piece.gap + (piece.image?.size.width ?? 0) + (piece.text.map { ($0 as NSString).size(withAttributes: attributes).width } ?? 0)
        }
        let image = NSImage(size: NSSize(width: max(ceil(width), height), height: height), flipped: false) { _ in
            var x: CGFloat = 0
            for piece in pieces {
                x += piece.gap
                if let symbol = piece.image {
                    let size = symbol.size
                    symbol.draw(in: NSRect(x: x, y: (height - size.height) / 2, width: size.width, height: size.height))
                    x += size.width
                }
                if let text = piece.text {
                    let size = (text as NSString).size(withAttributes: attributes)
                    (text as NSString).draw(at: NSPoint(x: x, y: (height - size.height) / 2), withAttributes: attributes)
                    x += size.width
                }
            }
            return true
        }
        image.isTemplate = true
        return image
    }
}
