import AppKit
import Combine
import UniformTypeIdentifiers

/// The simulator in the browser's column: the booted device's own screen,
/// read out of CoreSimulator (`SimulatorMirror`) so it is here whether
/// Simulator.app is showing it or not.
///
/// The simulator itself, not a picture of it: while the device takes input
/// (`takesInput`), clicks, drags, the wheel and keys in the pane go to it
/// (`SimulatorDisplayView`, `SimulatorInput`). When it can't — screenshots
/// only, or a guest that drops the input — the toolbar's ↗, or a
/// double-click on the picture, brings Simulator.app forward to tap in.
@MainActor
package final class SimulatorViewController: NSViewController {
    package var onClose: (() -> Void)?
    package var onToggleZoom: (() -> Void)?

    package let chrome: ChromeTheme
    package let theme: EditorTheme
    private let mirror = SimulatorMirror()
    /// The screen — the scenario reads what it tells VoiceOver.
    package let display = SimulatorDisplayView()
    /// Device: Lock, App Switcher, Appearance (BROW-U11).
    package private(set) var deviceMenuButton = NSButton()
    /// ↗: Simulator.app, its tip saying whether taps go there or here (BROW-U8).
    package private(set) var openButton = NSButton()
    private let deviceButton = NSButton()
    private let noteBar = NSView()
    private let noteLabel = NSTextField(labelWithString: "")
    private let noteAction = NSButton()
    private var noteHeight: NSLayoutConstraint!
    private let homeButton = NSButton()
    package private(set) var cameraButton = NSButton()
    private let empty = NSStackView()
    private let emptyLabel = NSTextField(labelWithString: "")
    private let emptyAction = NSButton()
    /// Turning while a boot runs (BROW-U10).
    private let emptySpinner = NSProgressIndicator()
    package private(set) var zoomButton = NSButton()

    package private(set) var devices: [SimulatorDevice] = []
    package private(set) var selected: SimulatorDevice?
    package private(set) var isActive = false
    /// Where the picture is coming from — the E2E scenario reads it.
    package var mirrorStatus: SimulatorMirror.Status { mirror.status }
    /// Whether the device is taking what is done to the picture: this
    /// Xcode builds the events (`SimulatorInput`) and its CoreSimulator
    /// still carries them to the guest. The Home button and the cursor
    /// follow this, and so does the note that says why there are no taps.
    package var takesInput: Bool { mirror.input?.hasButtons == true && SimulatorHost.acceptsInput }
    /// Where an agent's taps and keys go (`SimulatorMCP`), while live.
    package var mirrorInput: SimulatorInput? { mirror.input }
    /// The toolbar's ✦: the device and its screen to an agent (`askAboutSimulator`).
    package var onAskAgent: (() -> Void)?
    package private(set) var askButton = NSButton()
    private var observers: Set<AnyCancellable> = []
    private var poll: Timer?

    package init(chrome: ChromeTheme, background: NSColor) {
        self.chrome = chrome
        theme = EditorTheme(background: background)
        super.init(nibName: nil, bundle: nil)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func loadView() {
        let root = BrowserRootView(color: theme.background)
        let toolbar = BrowserBackground(color: chrome.stripNS)
        let text = theme.text

        func button(_ button: NSButton, _ symbol: String, _ tip: String, _ action: Selector, id: String) {
            EditorHeaderView.style(button, symbol, tip: tip, color: text, target: self, action: action, size: 12)
            button.identifier = NSUserInterfaceItemIdentifier(id)
        }
        button(homeButton, "house", "Home", #selector(pressHome), id: "simulatorHome")
        homeButton.isEnabled = false
        button(deviceMenuButton, "iphone", "Device — its buttons, appearance, status bar, location, privacy, Shut Down and Erase", #selector(showDeviceMenu(_:)), id: "simulatorDeviceMenu")
        deviceMenuButton.isEnabled = false
        button(
            cameraButton, "camera", "Take a Screenshot — text that looks secret boxed out, read by OCR; ⌥-click for it unmasked. Copied, and kept to drag out", #selector(takeScreenshot as () -> Void),
            id: "simulatorScreenshot")
        cameraButton.isEnabled = false
        button(askButton, "sparkles", "Ask an Agent About This Simulator — its device, OS and screen, masked", #selector(askAgent), id: "simulatorAskAgent")
        askButton.isEnabled = false
        let again = NSButton()
        button(again, "arrow.clockwise", "Look Again", #selector(lookAgain), id: "simulatorReconnect")
        button(openButton, "arrow.up.forward.app", Self.openTip(takesInput: false), #selector(openSimulator), id: "simulatorOpen")
        button(zoomButton, "arrow.up.left.and.arrow.down.right", "Zoom Simulator", #selector(toggleZoom), id: "simulatorZoom")
        let close = NSButton()
        button(close, "xmark", "Close", #selector(closeColumn), id: "simulatorClose")

        deviceButton.isBordered = false
        deviceButton.target = self
        deviceButton.action = #selector(pickDevice)
        deviceButton.identifier = NSUserInterfaceItemIdentifier("simulatorDevice")
        deviceButton.alignment = .left
        setDeviceTitle("No simulator")

        noteBar.wantsLayer = true
        noteBar.layer?.backgroundColor = chrome.stripNS.cgColor
        noteLabel.font = .systemFont(ofSize: 11)
        noteLabel.textColor = theme.lineNumber
        noteLabel.lineBreakMode = .byTruncatingTail
        noteAction.isBordered = false
        noteAction.target = self
        noteAction.action = #selector(openSimulator)
        noteAction.identifier = NSUserInterfaceItemIdentifier("simulatorNoteAction")

        emptyLabel.font = .systemFont(ofSize: 12)
        emptyLabel.textColor = theme.lineNumber
        emptyLabel.alignment = .center
        emptyLabel.maximumNumberOfLines = 3
        emptyAction.isBordered = false
        emptyAction.target = self
        emptyAction.action = #selector(bootSelected)
        emptyAction.identifier = NSUserInterfaceItemIdentifier("simulatorEmptyAction")
        empty.orientation = .vertical
        empty.alignment = .centerX
        empty.spacing = 10
        emptySpinner.style = .spinning
        emptySpinner.controlSize = .small
        emptySpinner.isDisplayedWhenStopped = false
        emptySpinner.setAccessibilityLabel("Booting")
        empty.setViews([emptySpinner, emptyLabel, emptyAction], in: .center)

        display.onOpenSimulator = { [weak self] in self?.openSimulator() }

        for view in [deviceButton, homeButton, deviceMenuButton, cameraButton, askButton, again, openButton, zoomButton, close] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            toolbar.addSubview(view)
        }
        for view in [noteLabel, noteAction] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            noteBar.addSubview(view)
        }
        for view in [toolbar, display, empty, noteBar] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(view)
        }
        noteHeight = noteBar.heightAnchor.constraint(equalToConstant: 0)
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: root.topAnchor),
            toolbar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            toolbar.heightAnchor.constraint(equalToConstant: 38),
            deviceButton.leadingAnchor.constraint(equalTo: toolbar.leadingAnchor, constant: 10),
            deviceButton.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor),
            deviceButton.trailingAnchor.constraint(lessThanOrEqualTo: homeButton.leadingAnchor, constant: -6),
            homeButton.trailingAnchor.constraint(equalTo: deviceMenuButton.leadingAnchor, constant: -2),
            deviceMenuButton.trailingAnchor.constraint(equalTo: cameraButton.leadingAnchor, constant: -2),
            cameraButton.trailingAnchor.constraint(equalTo: askButton.leadingAnchor, constant: -2),
            askButton.trailingAnchor.constraint(equalTo: again.leadingAnchor, constant: -2),
            again.trailingAnchor.constraint(equalTo: openButton.leadingAnchor, constant: -2),
            openButton.trailingAnchor.constraint(equalTo: zoomButton.leadingAnchor, constant: -2),
            zoomButton.trailingAnchor.constraint(equalTo: close.leadingAnchor, constant: -2),
            close.trailingAnchor.constraint(equalTo: toolbar.trailingAnchor, constant: -8),
            display.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            display.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            display.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            display.bottomAnchor.constraint(equalTo: noteBar.topAnchor),
            empty.centerXAnchor.constraint(equalTo: display.centerXAnchor),
            empty.centerYAnchor.constraint(equalTo: display.centerYAnchor),
            empty.widthAnchor.constraint(lessThanOrEqualTo: display.widthAnchor, constant: -40),
            noteBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            noteBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            noteBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            noteHeight,
            noteLabel.leadingAnchor.constraint(equalTo: noteBar.leadingAnchor, constant: 10),
            noteLabel.centerYAnchor.constraint(equalTo: noteBar.centerYAnchor),
            noteLabel.trailingAnchor.constraint(lessThanOrEqualTo: noteAction.leadingAnchor, constant: -8),
            noteAction.trailingAnchor.constraint(equalTo: noteBar.trailingAnchor, constant: -10),
            noteAction.centerYAnchor.constraint(equalTo: noteBar.centerYAnchor),
        ])
        for view in [homeButton, deviceMenuButton, cameraButton, askButton, again, openButton, zoomButton, close] {
            view.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor).isActive = true
            view.widthAnchor.constraint(equalToConstant: 24).isActive = true
        }
        view = root

        mirror.onFrame = { [weak self] contents, size in self?.display.show(contents, size: size) }
        mirror.onDamage = { [weak self] in self?.display.refresh() }
        display.maxPixels = { [weak self] pixels in self?.mirror.maxPixels = pixels }
        display.input = { [weak self] in self?.mirror.input }
        mirror.$status
            .receive(on: DispatchQueue.main)
            .sink { [weak self] status in self?.showStatus(status) }
            .store(in: &observers)
        showStatus(.stopped)
    }

    // MARK: Showing and hiding

    /// The column is showing the simulator: find the devices and read the
    /// booted one's screen. Nothing is read while it isn't showing — a
    /// frame is a `simctl` call, and they would go on for ever.
    package func activate() {
        guard !isActive else { return }
        isActive = true
        reloadDevices()
        // Devices are booted and shut down outside Overterm; the picker
        // notices, and a simulator that comes up is shown.
        poll = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.reloadDevices() }
        }
    }

    package func deactivate() {
        guard isActive else { return }
        isActive = false
        poll?.invalidate()
        poll = nil
        mirror.stop()
        display.clear()
    }

    package func setZoomed(_ zoomed: Bool) {
        EditorHeaderView.style(
            zoomButton, zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
            tip: zoomed ? "Unzoom Simulator" : "Zoom Simulator", color: theme.text, target: self, action: #selector(toggleZoom), size: 12)
    }

    // MARK: The devices

    func reloadDevices() {
        Task { [weak self] in
            let found = await SimulatorControl.devices()
            guard let self, self.isActive else { return }
            self.devices = found
            self.choose(SimulatorList.shown(in: found, picked: self.picked, booting: self.booting))
        }
    }

    /// The device last picked in the menu, by UDID — remembered across
    /// launches (`AppEnvironment.defaults`, BROW-U9).
    package private(set) var picked: String? = AppEnvironment.defaults.string(forKey: SimulatorViewController.pickedKey) {
        didSet { AppEnvironment.defaults.set(picked, forKey: Self.pickedKey) }
    }
    package nonisolated static let pickedKey = "simulator.pickedDevice"
    /// The device a boot was asked for, until it is up or the boot ends.
    package private(set) var booting: String?

    private func choose(_ device: SimulatorDevice?) {
        selected = device
        setDeviceTitle(device?.label ?? "No simulator")
        guard let device, device.isBooted else {
            mirror.stop()
            display.clear()
            // Erase takes a device that is shut down: the menu is there for it.
            deviceMenuButton.isEnabled = device != nil
            uiState = SimulatorSetting.UIState()
            uiStateDevice = nil
            describeScreen()
            return showEmpty(devices.isEmpty ? .noXcode : device?.udid == booting ? .booting : .nothingBooted)
        }
        bootRefusal = nil
        showEmpty(nil)
        mirror.start(device)
        deviceMenuButton.isEnabled = true
        if uiStateDevice != device.udid {
            // Another device's ticks say nothing of this one.
            uiState = SimulatorSetting.UIState()
            readUIState()
        }
        describeScreen()
    }

    /// ↗'s tip (BROW-U8): taps go to Simulator.app only when this pane
    /// can't send them itself. Pure.
    package static func openTip(takesInput: Bool) -> String {
        takesInput ? "Open in Simulator.app — clicks and keys here go to the device too" : "Open Simulator.app — taps go there"
    }

    /// What the screen tells VoiceOver (BROW-U11): the device, and whether
    /// it is live and takes clicks, or a picture.
    private func describeScreen() {
        display.setAccessibilityLabel(selected.map { "\($0.name) screen" } ?? "No simulator")
        let value: String
        switch mirror.status {
        case .live: value = takesInput ? "Live — clicks and keys go to the device" : "Live picture — the device ignores taps from other apps"
        case .polling: value = "Screenshots, a few a second — no taps"
        case .waiting: value = "Waiting for the screen"
        case .stopped: value = selected?.isBooted == true ? "Not showing" : "Not running"
        }
        display.setAccessibilityValue(value)
    }

    private func setDeviceTitle(_ title: String) {
        deviceButton.attributedTitle = NSAttributedString(
            string: "\(title)  ⌄",
            attributes: [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: theme.text])
    }

    @objc private func pickDevice() {
        let menu = NSMenu()
        if devices.isEmpty {
            menu.addItem(withTitle: "No simulators — Xcode isn't installed", action: nil, keyEquivalent: "")
        }
        for device in devices {
            let item = NSMenuItem(title: device.label, action: #selector(selectDevice(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = device.udid
            item.state = device.udid == selected?.udid ? .on : .off
            if device.isBooted { item.image = NSImage(systemSymbolName: "circle.fill", accessibilityDescription: "Booted") }
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: deviceButton.bounds.height + 4), in: deviceButton)
    }

    @objc private func selectDevice(_ sender: NSMenuItem) {
        guard let udid = sender.representedObject as? String else { return }
        pick(udid)
    }

    /// A device picked (the menu's, or a scenario's): shown, and kept at
    /// the next read even with another booted (BROW-U9).
    package func pick(_ udid: String) {
        guard let device = devices.first(where: { $0.udid == udid }) else { return }
        picked = udid
        choose(device)
        // A device that isn't up is booted — without Simulator.app, which
        // this pane doesn't need.
        guard !device.isBooted else { return }
        boot(device)
    }

    /// `simctl boot`, the pane saying so while it runs — the Boot button
    /// gone, a spinner — and what `simctl` said if it couldn't (BROW-U10).
    package func boot(_ device: SimulatorDevice) {
        booting = device.udid
        bootRefusal = nil
        note(nil, action: nil)
        if selected?.udid == device.udid || selected?.isBooted != true { showEmpty(.booting, name: device.name) }
        Task { [weak self] in
            let refusal = await SimulatorControl.boot(device.udid)
            guard let self else { return }
            if self.booting == device.udid { self.booting = nil }
            if let refusal {
                self.bootRefusal = Self.bootFailure(device.name, said: refusal)
                self.note(self.bootRefusal, action: nil)
                if self.emptyState == .booting { self.showEmpty(self.devices.isEmpty ? .noXcode : .nothingBooted) }
                // Nothing booted, nothing to list again — and the list's
                // pick of a device on screen would clear what was just said.
                return
            }
            self.reloadDevices()
        }
    }

    /// What the note line says when a boot failed, until a device shows or
    /// another boot starts — the scenario reads it.
    package private(set) var bootRefusal: String?
    /// Whether the pane shows a boot under way.
    package var isBootingShown: Bool { emptyState == .booting }

    /// "Couldn't boot iPhone 17 Pro: <what simctl said>", on one line and
    /// not too long for the note. Pure.
    package static func bootFailure(_ name: String, said: String) -> String {
        let lines = said.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let text = lines.joined(separator: " ")
        let short = text.count > 200 ? String(text.prefix(199)) + "…" : text
        return "Couldn't boot \(name): \(short.isEmpty ? "simctl gave no reason" : short)"
    }

    // MARK: What the pane says

    /// The middle of the pane, when there is no picture.
    private enum Empty {
        case noXcode, nothingBooted, booting
    }

    private var emptyState: Empty?

    private func showEmpty(_ state: Empty?, name: String? = nil) {
        emptyState = state
        empty.isHidden = state == nil
        if state == .booting { emptySpinner.startAnimation(nil) } else { emptySpinner.stopAnimation(nil) }
        switch state {
        case .noXcode:
            emptyLabel.stringValue = "No simulators on this Mac.\nThey come with Xcode."
            emptyAction.isHidden = true
        case .nothingBooted:
            emptyLabel.stringValue = "No simulator is running."
            emptyAction.isHidden = false
            emptyAction.isEnabled = true
            style(emptyAction, "Boot \(selected?.name ?? "one")")
        case .booting:
            emptyLabel.stringValue = "Booting \(name ?? selected?.name ?? "the simulator")…"
            emptyAction.isHidden = true
            emptyAction.isEnabled = false
        case nil:
            break
        }
    }

    private func showStatus(_ status: SimulatorMirror.Status) {
        switch status {
        case .stopped:
            // A failed boot stays said until a device shows or another starts.
            note(bootRefusal, action: nil)
        case .live:
            // Live, but a guest that drops the taps would leave you
            // clicking at a picture and wondering.
            // What still works is said with it (BROW-G3): the Device menu's simctl verbs.
            note(takesInput ? nil : Self.ignoresTapsNote, action: takesInput ? nil : "Open Simulator")
        case .polling:
            note("Xcode's simulator frameworks aren't here: a screenshot every half second, and no taps.", action: "Open Simulator")
        case .waiting:
            note("Waiting for the simulator's screen…", action: "Open Simulator")
        }
        // Home is the device's own button: there to press while the
        // simulator is taking input, grey while it is a picture.
        homeButton.isEnabled = takesInput
        // A picture to take only while there is one.
        cameraButton.isEnabled = status == .live || status == .polling
        askButton.isEnabled = cameraButton.isEnabled
        deviceMenuButton.isEnabled = selected != nil
        openButton.toolTip = Self.openTip(takesInput: takesInput)
        // What a setting just did stays said across the status it caused
        // (a shutdown stops the picture), for as long as `say` keeps it.
        if let settingResult { note(settingResult, action: nil) }
        describeScreen()
        view.window?.invalidateCursorRects(for: display)
    }

    func note(_ text: String?, action: String?) {
        noteLabel.stringValue = text ?? ""
        noteHeight.constant = text == nil ? 0 : 24
        noteAction.isHidden = action == nil
        if let action { style(noteAction, action) }
    }

    private func style(_ button: NSButton, _ title: String) {
        button.attributedTitle = NSAttributedString(
            string: title, attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: theme.info])
    }

    // MARK: Actions

    @objc private func bootSelected() {
        guard let device = selected ?? devices.first else { return }
        picked = device.udid
        boot(device)
    }

    /// Simulator.app, in front: the picture here is a picture, and taps
    /// belong to the simulator's own window.
    @objc private func openSimulator() {
        Task { [weak self] in
            await SimulatorControl.openSimulator(device: self?.selected, activate: true)
        }
    }

    /// The device's Home button — the one Simulator.app has in its Device
    /// menu, and older ones drew under the screen.
    @objc private func pressHome() {
        mirror.input?.press(.home)
    }

    /// Device ▸ (BROW-U11): Lock and App Switcher, the device's own buttons
    /// while it takes input; Appearance through `simctl ui`, any booted
    /// device. Rotate and Shake aren't here: how to send them isn't settled.
    package func deviceMenu() -> NSMenu {
        let menu = NSMenu(title: "Device")
        menu.autoenablesItems = false
        @discardableResult
        func item(_ title: String, _ action: Selector, enabled: Bool, id: String) -> NSMenuItem {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.isEnabled = enabled
            item.identifier = NSUserInterfaceItemIdentifier(id)
            menu.addItem(item)
            return item
        }
        let booted = selected?.isBooted == true
        let why = takesInput ? nil : "This simulator ignores taps from other apps"
        item("Home", #selector(pressHome), enabled: takesInput, id: "simulatorMenuHome").toolTip = why
        item("Lock", #selector(pressLock), enabled: takesInput, id: "simulatorMenuLock").toolTip = why
        item("App Switcher", #selector(showAppSwitcher), enabled: takesInput, id: "simulatorMenuAppSwitcher").toolTip = why
        menu.addItem(.separator())
        item("Light Appearance", #selector(lightAppearance), enabled: booted, id: "simulatorMenuLight").state = uiState.isDark == false ? .on : .off
        item("Dark Appearance", #selector(darkAppearance), enabled: booted, id: "simulatorMenuDark").state = uiState.isDark == true ? .on : .off
        addDisplaySettings(to: menu, booted: booted)
        // Apps, by simctl (BROW-G11): they work whether or not the device takes taps here.
        menu.addItem(.separator())
        item("Open URL…", #selector(askOpenURL), enabled: booted, id: "simulatorMenuOpenURL")
        item("Push Notification…", #selector(askPush), enabled: booted, id: "simulatorMenuPush")
        item("Install App…", #selector(askInstall), enabled: booted, id: "simulatorMenuInstall")
        item("Launch App…", #selector(askLaunch), enabled: booted, id: "simulatorMenuLaunch")
        let terminate = item(
            lastBundle.map { "Terminate \($0)" } ?? "Terminate App", #selector(terminateApp), enabled: booted && lastBundle != nil,
            id: "simulatorMenuTerminate")
        if lastBundle == nil { terminate.toolTip = "Launch or install an app here first" }
        addDeviceSettings(to: menu, booted: booted)
        return menu
    }

    /// What `simctl ui` last printed for the shown device: the menu's ticks.
    package internal(set) var uiState = SimulatorSetting.UIState()
    /// The device `uiState` was read from.
    var uiStateDevice: String?
    /// What a setting just did, kept in the note line for a few seconds.
    var settingResult: String?
    var settingResultToken = 0
    /// The Device menu while it is open: its ticks follow a read that lands.
    weak var openDeviceMenu: NSMenu?
    /// The selected tab's checkout, set by the window: where Push… looks
    /// for `.apns` files.
    package var checkout: () -> URL? = { nil }

    /// The status the mirror is in, said again — after a setting's result
    /// has had its time in the note line.
    func showStatusAgain() { showStatus(mirror.status) }

    /// The app Launch offered last — installed or launched here — which
    /// Terminate names. Memory only.
    package private(set) var lastBundle: String?

    /// The note while the device is live but drops taps sent from here
    /// (Xcode 27, `SimulatorHost.suppressesLegacyInput`): what doesn't work,
    /// and what does.
    package static let ignoresTapsNote = "This simulator ignores taps from other apps. Device ▸ still opens URLs and launches apps."

    /// What the note line says now — the scenario's.
    package var noteText: String { noteLabel.stringValue }

    /// Runs `verb` on the device showing; a refusal said in the note line.
    /// The scenario calls it with `SimulatorControl.verbStandIn` set.
    package func perform(_ verb: SimulatorControl.Verb, udid: String? = nil) {
        guard let udid = udid ?? (selected?.isBooted == true ? selected?.udid : nil) else { return }
        if case .launch(let bundle) = verb { lastBundle = bundle }
        Task { [weak self] in
            guard let refusal = await SimulatorControl.perform(verb, on: udid) else {
                if case .install(let app) = verb, let bundle = SimulatorControl.bundleIdentifier(of: app) { self?.lastBundle = bundle }
                return
            }
            self?.note("\(verb.failure): \(refusal)", action: nil)
        }
    }

    /// A line typed into a small sheet; nil when cancelled or the pane has no window.
    func ask(_ title: String, detail: String, placeholder: String, initial: String, button: String, done: @escaping (String) -> Void) {
        guard let window = view.window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        let field = NSTextField(string: initial)
        field.placeholderString = placeholder
        field.frame = NSRect(x: 0, y: 0, width: 300, height: 24)
        field.setAccessibilityLabel(title)
        alert.accessoryView = field
        alert.addButton(withTitle: button)
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated { done(field.stringValue) }
        }
    }

    @objc private func askOpenURL() {
        ask(
            "Open a URL on \(selected?.name ?? "the device")", detail: "In Safari, or in the app that takes its scheme.", placeholder: "localhost:3000 or myapp://path",
            initial: "", button: "Open"
        ) { [weak self] typed in
            guard let url = SimulatorControl.openableURL(typed) else { return }
            self?.perform(.openURL(url))
        }
    }

    @objc private func askInstall() {
        guard let window = view.window else { return }
        let panel = NSOpenPanel()
        panel.message = "An app built for the simulator (a .app)"
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.treatsFilePackagesAsDirectories = false
        panel.allowedContentTypes = [.applicationBundle]
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let app = panel.url else { return }
            MainActor.assumeIsolated { self?.perform(.install(app)) }
        }
    }

    @objc private func askLaunch() {
        ask(
            "Launch an app on \(selected?.name ?? "the device")", detail: "By its bundle identifier.", placeholder: "com.example.app",
            initial: lastBundle ?? "", button: "Launch"
        ) { [weak self] typed in
            let bundle = typed.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !bundle.isEmpty, !bundle.contains(" ") else { return }
            self?.perform(.launch(bundle))
        }
    }

    @objc private func terminateApp() {
        guard let bundle = lastBundle else { return }
        perform(.terminate(bundle))
    }

    @objc private func showDeviceMenu(_ sender: NSButton) {
        let menu = deviceMenu()
        openDeviceMenu = menu
        // Changed in Simulator.app or by a test run since: read again.
        readUIState()
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// The side button: the screen locks, or wakes.
    @objc private func pressLock() { mirror.input?.press(.lock) }

    /// Home twice.
    @objc private func showAppSwitcher() { mirror.input?.doublePress(.home) }

    @objc private func lightAppearance() { apply(.appearance(dark: false)) }
    @objc private func darkAppearance() { apply(.appearance(dark: true)) }

    /// The camera: the booted device's screen at its own resolution, masked
    /// by what OCR reads in it (`ScreenshotOCR`: token shapes and the
    /// selected tab's secret env values boxed) — ⌥-click for it unmasked —,
    /// to the clipboard and kept as a file to drag out (`PaneScreenshot`).
    /// When the text can't be read, nothing is kept: the reason is said.
    @objc package func takeScreenshot() {
        takeScreenshot(masked: !(NSApp.currentEvent?.modifierFlags.contains(.option) ?? false))
    }

    package func takeScreenshot(masked: Bool) {
        guard let device = selected, device.isBooted else { return }
        cameraButton.isEnabled = false
        let values = masked ? secretValues() : nil
        Task { [weak self] in
            let png = await SimulatorControl.screenshotPNG(device.udid)
            guard let self else { return }
            self.cameraButton.isEnabled = self.mirror.status == .live || self.mirror.status == .polling
            guard let png else { return NSSound.beep() }
            await self.keepScreenshot(png, source: device.name, masking: values)
        }
    }

    /// What the camera does with the device's picture: masked when
    /// `values` (the tab's secret env values) are given, then kept — or,
    /// when masking fails, nothing kept and why said. The scenario feeds
    /// it a rendered picture where no device is booted.
    package func keepScreenshot(_ png: Data, source: String, masking values: [String]?) async {
        do {
            let shot = try await ScreenshotOCR.masked(png, values: values)
            lastScreenshotError = nil
            lastShot = shot
            lastScreenshot = PaneScreenshot.keep(shot.png, source: source, showingIn: display, caption: shot.caption)
        } catch {
            NSSound.beep()
            lastScreenshotError = error.localizedDescription
            if let window = view.window, !AppEnvironment.isIsolated {
                let alert = NSAlert()
                alert.messageText = "No screenshot was taken"
                alert.informativeText = error.localizedDescription
                alert.beginSheetModal(for: window, completionHandler: nil)
            }
        }
    }

    /// The secret values of the tab the column is showing for: its
    /// environment's (`ScreenshotMask.secretValues(of:)`), set by the window.
    package var secretValues: () -> [String] = { [] }
    /// The last camera press's picture and what it hid.
    package private(set) var lastShot: PictureScreenshot?
    /// Why the last camera press kept nothing.
    package private(set) var lastScreenshotError: String?

    /// Where the last camera press's picture went.
    package private(set) var lastScreenshot: URL?

    @objc private func lookAgain() {
        mirror.reconnect()
        reloadDevices()
    }

    @objc private func askAgent() { onAskAgent?() }

    @objc private func toggleZoom() { onToggleZoom?() }
    @objc private func closeColumn() { onClose?() }
}

/// The picture: a layer holding the device's own surface (or a polled
/// frame), kept to the device's proportions in the middle of the pane —
/// and, when the simulator takes input, where clicks and keys go.
package final class SimulatorDisplayView: NSView {
    package var onOpenSimulator: (() -> Void)?
    /// The pane's longest side in pixels, as it changes — polled frames
    /// are cut down to it and no further.
    package var maxPixels: ((Int) -> Void)?
    /// Where a tap goes, while there is a live simulator to take it.
    package var input: (() -> SimulatorInput?)?
    private let content = CALayer()
    /// The device's body around the screen, as Simulator.app draws one.
    private let body = CALayer()
    private var natural: CGSize = .zero
    /// The frame a drag started in, so the whole gesture is measured
    /// against one geometry even if the pane is resized under it.
    private var dragging = false

    package override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        // Since macOS 14 a subview draws past its bounds unless it is told
        // not to; a phone's screen is taller than this pane.
        clipsToBounds = true
        content.contentsGravity = .resizeAspect
        content.masksToBounds = true
        body.backgroundColor = NSColor(white: 0.07, alpha: 1).cgColor
        body.borderColor = NSColor(white: 0.32, alpha: 1).cgColor
        body.borderWidth = 1
        body.shadowColor = NSColor.black.cgColor
        body.shadowOpacity = 0.35
        body.shadowRadius = 10
        body.shadowOffset = CGSize(width: 0, height: -2)
        body.isHidden = true
        layer?.addSublayer(body)
        layer?.addSublayer(content)
        // One element for VoiceOver: the device's screen, its name and
        // whether it is live said by the pane (`describeScreen`).
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityRoleDescription("simulator screen")
        setAccessibilityIdentifier("simulatorScreen")
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// A frame — the device's IOSurface, or a CGImage of a screenshot.
    package func show(_ contents: Any, size: CGSize) {
        let resized = size != natural
        natural = size
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        content.contents = contents
        body.isHidden = false
        CATransaction.commit()
        if resized { place() }
    }

    /// The device drew into the surface the layer already holds: show it
    /// again. `setContentsChanged` is how a layer is told that — the API
    /// CoreAnimation has had since surfaces were first put in layers — and
    /// where it is missing, putting the surface back does the same for the
    /// price of a little more work.
    package func refresh() {
        guard content.contents != nil else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if content.responds(to: Self.contentsChanged) {
            content.perform(Self.contentsChanged)
        } else {
            let contents = content.contents
            content.contents = nil
            content.contents = contents
        }
        CATransaction.commit()
    }

    private static let contentsChanged = Selector(("setContentsChanged"))

    package func clear() {
        content.contents = nil
        body.isHidden = true
        natural = .zero
    }

    package override func layout() {
        super.layout()
        place()
        // A tall pane deserves a tall frame: a polled screenshot is cut
        // down to what this can show, measured in pixels.
        let scale = window?.backingScaleFactor ?? 2
        maxPixels?(max(320, Int(max(bounds.width, bounds.height) * scale)))
    }

    // MARK: Touching it

    /// Where a point in the pane lands on the device: a ratio from the
    /// device's top left, or nil for a click beside the picture. Pure, so
    /// the mapping is a test and not a thing to find out by tapping.
    package static func ratio(of point: CGPoint, in picture: CGRect, flipped: Bool) -> CGPoint? {
        // Inclusive of the far edges, which `CGRect.contains` is not: the
        // right-hand and top rows of pixels are the device's too.
        guard picture.width > 0, picture.height > 0,
            point.x >= picture.minX, point.x <= picture.maxX, point.y >= picture.minY, point.y <= picture.maxY
        else { return nil }
        let x = (point.x - picture.minX) / picture.width
        let y = (point.y - picture.minY) / picture.height
        return CGPoint(x: x, y: flipped ? y : 1 - y)
    }

    private func ratio(for event: NSEvent) -> CGPoint? {
        Self.ratio(of: convert(event.locationInWindow, from: nil), in: content.frame, flipped: isFlipped)
    }

    package override var acceptsFirstResponder: Bool { input?() != nil }

    /// A click in the pane is a tap on the device, and takes the keyboard
    /// so what you type next goes there too.
    package override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 && input?() == nil {
            onOpenSimulator?()
            return
        }
        guard let input = input?(), let point = ratio(for: event) else { return }
        window?.makeFirstResponder(self)
        dragging = true
        input.touchDown(at: point)
    }

    package override func mouseDragged(with event: NSEvent) {
        guard dragging, let input = input?(), let point = ratio(for: event) else { return }
        input.touchMoved(to: point)
    }

    package override func mouseUp(with event: NSEvent) {
        guard dragging, let input = input?() else { return }
        dragging = false
        // A finger lifted outside the picture still lifted: the last point
        // inside it is where, so a swipe off the edge ends rather than
        // sticking.
        input.touchUp(at: ratio(for: event) ?? lastInside(event))
    }

    private func lastInside(_ event: NSEvent) -> CGPoint {
        let point = convert(event.locationInWindow, from: nil)
        let clamped = CGPoint(
            x: min(max(point.x, content.frame.minX), content.frame.maxX),
            y: min(max(point.y, content.frame.minY), content.frame.maxY))
        return Self.ratio(of: clamped, in: content.frame, flipped: isFlipped) ?? CGPoint(x: 0.5, y: 0.5)
    }

    /// The wheel as a finger: iOS has no scroll, so a scroll here is a
    /// swipe that begins, follows the wheel and ends when it stops.
    package override func scrollWheel(with event: NSEvent) {
        guard let input = input?(), let point = ratio(for: event) else { return }
        if !scrolling {
            scrolling = true
            scrollPoint = point
            input.touchDown(at: point)
        }
        // The wheel's units are points of the pane; the device's screen is
        // the picture's height.
        scrollPoint.y -= event.scrollingDeltaY / max(content.frame.height, 1)
        scrollPoint.x += event.scrollingDeltaX / max(content.frame.width, 1)
        scrollPoint.y = min(max(scrollPoint.y, 0), 1)
        scrollPoint.x = min(max(scrollPoint.x, 0), 1)
        input.touchMoved(to: scrollPoint)
        scrollEnd?.cancel()
        let end = DispatchWorkItem { [weak self] in
            guard let self, self.scrolling else { return }
            self.scrolling = false
            self.input?()?.touchUp(at: self.scrollPoint)
        }
        scrollEnd = end
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.09, execute: end)
    }

    private var scrolling = false
    private var scrollPoint = CGPoint(x: 0.5, y: 0.5)
    private var scrollEnd: DispatchWorkItem?

    // MARK: Typing into it

    package override func keyDown(with event: NSEvent) {
        guard let input = input?() else { return super.keyDown(with: event) }
        input.key(.down, code: event.keyCode)
    }

    package override func keyUp(with event: NSEvent) {
        guard let input = input?() else { return super.keyUp(with: event) }
        input.key(.up, code: event.keyCode)
    }

    /// Where the device sits in the pane: its screen, the body around it
    /// and how round the corners are. Pure, so the geometry is a test and
    /// not something to find out by looking.
    ///
    /// The corners are the device's own: a phone's are famously round
    /// (iPhone 17 Pro: 55 pt on a 402 pt screen), an iPad's barely, and
    /// the proportions say which this is without a table of models to keep
    /// up to date.
    package static func layout(natural: CGSize, in bounds: CGRect, thickness: CGFloat = 10) -> (screen: CGRect, body: CGRect, radius: CGFloat)? {
        guard natural.width > 0, natural.height > 0, bounds.width > thickness * 3, bounds.height > thickness * 3 else { return nil }
        let room = bounds.insetBy(dx: thickness + 2, dy: thickness + 2)
        let scale = min(room.width / natural.width, room.height / natural.height)
        let size = CGSize(width: (natural.width * scale).rounded(), height: (natural.height * scale).rounded())
        let screen = CGRect(
            x: (bounds.midX - size.width / 2).rounded(), y: (bounds.midY - size.height / 2).rounded(),
            width: size.width, height: size.height)
        let tall = natural.height / natural.width
        let fraction: CGFloat = tall > 1.8 || tall < 0.55 ? 0.135 : 0.045
        return (screen, screen.insetBy(dx: -thickness, dy: -thickness), (size.width * fraction).rounded())
    }

    private func place() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        content.contentsScale = window?.backingScaleFactor ?? 2
        guard let layout = Self.layout(natural: natural, in: bounds) else {
            content.frame = bounds
            body.isHidden = true
            return
        }
        content.frame = layout.screen
        content.cornerRadius = layout.radius
        body.frame = layout.body
        body.cornerRadius = layout.radius + 10
        body.isHidden = content.contents == nil
    }
}
