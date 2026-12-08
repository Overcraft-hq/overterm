import AppKit

/// Device ▸'s settings (BROW-N6): what Simulator.app's Features menu and
/// `simctl` change on the device itself — content size, Increase Contrast,
/// the status bar, a push, the location, privacy, Shut Down and Erase.
/// Each is one `simctl` line (`SimulatorSetting`, pure), run off the main
/// thread with a timeout; what it did, or `simctl`'s first line when it
/// refused, is said in the note line. A person's menu: agents get none of it.
extension SimulatorViewController {
    // MARK: The menu

    private func settingItem(_ title: String, _ action: Selector?, enabled: Bool, id: String, in menu: NSMenu) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = self
        item.isEnabled = enabled
        item.identifier = NSUserInterfaceItemIdentifier(id)
        menu.addItem(item)
        return item
    }

    /// Under Appearance: Content Size ▸ and Increase Contrast, the current
    /// value ticked where `simctl ui` said it.
    func addDisplaySettings(to menu: NSMenu, booted: Bool) {
        let sizes = NSMenu(title: "Content Size")
        sizes.autoenablesItems = false
        for size in SimulatorSetting.ContentSize.allCases {
            let item = settingItem(size.title, #selector(pickContentSize(_:)), enabled: booted, id: "simulatorMenuContentSize.\(size.rawValue)", in: sizes)
            item.representedObject = size.rawValue
            item.state = uiState.size == size ? .on : .off
        }
        settingItem("Content Size", nil, enabled: booted, id: "simulatorMenuContentSize", in: menu).submenu = sizes
        settingItem("Increase Contrast", #selector(toggleContrast), enabled: booted, id: "simulatorMenuContrast", in: menu).state =
            uiState.contrast == true ? .on : .off
        menu.addItem(.separator())
        settingItem("Override Status Bar — 9:41, Full Bars", #selector(overrideStatusBar), enabled: booted, id: "simulatorMenuStatusBarOverride", in: menu)
        settingItem("Clear Status Bar Overrides", #selector(clearStatusBar), enabled: booted, id: "simulatorMenuStatusBarClear", in: menu)
    }

    /// Under the apps: location, privacy, then what ends the device's run
    /// or its contents — both asked.
    func addDeviceSettings(to menu: NSMenu, booted: Bool) {
        menu.addItem(.separator())
        settingItem("Set Location…", #selector(askLocation), enabled: booted, id: "simulatorMenuLocation", in: menu)
        settingItem("Clear Location", #selector(clearLocation), enabled: booted, id: "simulatorMenuLocationClear", in: menu)
        settingItem("Privacy…", #selector(askPrivacy), enabled: booted, id: "simulatorMenuPrivacy", in: menu)
        menu.addItem(.separator())
        settingItem("Shut Down…", #selector(askShutdown), enabled: booted, id: "simulatorMenuShutdown", in: menu)
        let erase = settingItem(
            "Erase All Content and Settings…", #selector(askErase), enabled: selected != nil && !booted, id: "simulatorMenuErase", in: menu)
        if booted { erase.toolTip = "Shut it down first — simctl erases only a device that is shut down" }
    }

    /// The open menu's ticks, after a read landed while it was up.
    private func tickOpenMenu() {
        guard let menu = openDeviceMenu else { return }
        func item(_ id: String, in menu: NSMenu) -> NSMenuItem? { menu.items.first { $0.identifier?.rawValue == id } }
        item("simulatorMenuLight", in: menu)?.state = uiState.isDark == false ? .on : .off
        item("simulatorMenuDark", in: menu)?.state = uiState.isDark == true ? .on : .off
        item("simulatorMenuContrast", in: menu)?.state = uiState.contrast == true ? .on : .off
        for size in item("simulatorMenuContentSize", in: menu)?.submenu?.items ?? [] {
            size.state = (size.representedObject as? String) == uiState.contentSize ? .on : .off
        }
    }

    // MARK: Reading and changing

    /// What `simctl ui` prints for the shown device, for the ticks: read
    /// when a booted device comes up here, as the menu opens and after one
    /// of the three changed. Three short reads, off the main thread.
    func readUIState() {
        guard let device = selected, device.isBooted else { return }
        uiStateDevice = device.udid
        Task { [weak self] in
            var state = SimulatorSetting.UIState()
            for reading in SimulatorSetting.Reading.allCases {
                state.set(reading, await SimulatorControl.read(reading, on: device.udid))
            }
            guard let self, self.selected?.udid == device.udid else { return }
            self.uiState = state
            self.tickOpenMenu()
        }
    }

    /// Changes `setting` on the shown device — or on `device`, a
    /// scenario's, with `SimulatorControl.verbStandIn` hearing the line —
    /// and says what happened in the note line.
    package func apply(_ setting: SimulatorSetting, to device: SimulatorDevice? = nil) {
        let shown = device == nil
        guard let device = device ?? selected, !shown || device.isBooted == setting.needsBooted else { return }
        Task { [weak self] in
            let refusal = await SimulatorControl.apply(setting, on: device.udid)
            guard let self else { return }
            if let refusal {
                let said = SimulatorSetting.firstLine(refusal)
                self.say(nil)
                self.note("\(setting.failure): \(said.isEmpty ? "simctl gave no reason" : said)", action: nil)
                return
            }
            self.say(setting.done(on: device.name))
            if setting.changesUI { self.readUIState() }
            if setting.changesDevices, self.isActive { self.reloadDevices() }
        }
    }

    /// A setting's result in the note line for eight seconds, whatever the
    /// status does meanwhile; then the status's own note again.
    private func say(_ result: String?) {
        settingResultToken += 1
        settingResult = result
        guard let result else { return }
        note(result, action: nil)
        let token = settingResultToken
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) { [weak self] in
            guard let self, self.settingResultToken == token else { return }
            self.settingResult = nil
            self.showStatusAgain()
        }
    }

    // MARK: Display and status bar

    @objc private func pickContentSize(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let size = SimulatorSetting.ContentSize(rawValue: raw) else { return }
        apply(.contentSize(size))
    }

    @objc private func toggleContrast() { apply(.increaseContrast(uiState.contrast != true)) }
    @objc private func overrideStatusBar() { apply(.statusBarOverride) }
    @objc private func clearStatusBar() { apply(.statusBarClear) }

    // MARK: Location

    @objc private func askLocation() {
        ask(
            "Set \(selected?.name ?? "the device")'s location", detail: "Latitude, then longitude, in degrees.", placeholder: "41.0082, 28.9784",
            initial: "", button: "Set Location"
        ) { [weak self] typed in
            guard let place = SimulatorSetting.coordinate(typed) else {
                self?.note("Not a location: a latitude within ±90 and a longitude within ±180, as 41.0082, 28.9784", action: nil)
                return
            }
            self?.apply(.location(latitude: place.latitude, longitude: place.longitude))
        }
    }

    @objc private func clearLocation() { apply(.locationClear) }

    // MARK: Privacy

    @objc private func askPrivacy() {
        guard let window = view.window, let device = selected else { return }
        let alert = NSAlert()
        alert.messageText = "Privacy on \(device.name)"
        alert.informativeText = "Grant or revoke a service for an app without its prompt, or reset it so the app asks again. Reset with no app resets every app's."
        let action = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 300, height: 26))
        for choice in SimulatorSetting.PrivacyAction.allCases { action.addItem(withTitle: choice.title) }
        action.setAccessibilityLabel("Action")
        let service = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 300, height: 26))
        for choice in SimulatorSetting.PrivacyService.allCases { service.addItem(withTitle: choice.rawValue) }
        service.selectItem(withTitle: SimulatorSetting.PrivacyService.location.rawValue)
        service.setAccessibilityLabel("Service")
        let bundle = NSTextField(string: lastBundle ?? "")
        bundle.placeholderString = "com.example.app"
        bundle.setAccessibilityLabel("Bundle identifier")
        alert.accessoryView = Self.column([action, service, bundle])
        alert.addButton(withTitle: "Apply")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = bundle
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                let chosen = SimulatorSetting.PrivacyAction.allCases[max(0, action.indexOfSelectedItem)]
                let named = SimulatorSetting.PrivacyService.allCases[max(0, service.indexOfSelectedItem)]
                self?.privacy(chosen, named, bundleTyped: bundle.stringValue)
            }
        }
    }

    /// The sheet's answer as a setting: an app's identifier checked, and
    /// required but for a reset. Says why in the note line when it can't be.
    package func privacy(_ action: SimulatorSetting.PrivacyAction, _ service: SimulatorSetting.PrivacyService, bundleTyped: String, to device: SimulatorDevice? = nil) {
        let typed = bundleTyped.trimmingCharacters(in: .whitespacesAndNewlines)
        let bundle = SimulatorSetting.bundleIdentifier(typed)
        if !typed.isEmpty, bundle == nil { return note("Not a bundle identifier: \(String(typed.prefix(80)))", action: nil) }
        if action.needsBundle, bundle == nil { return note("\(action.title) needs the app's bundle identifier", action: nil) }
        apply(.privacy(action, service, bundle: bundle), to: device)
    }

    // MARK: Push

    /// Push…: the checkout's `.apns` files found off the main thread
    /// (`SimulatorPush.files`, bounded), then a sheet to pick one — and
    /// name the app, where the file doesn't.
    @objc func askPush() {
        guard let checkout = checkout() else { return note("Push needs a checkout: this tab has none to look for .apns files in", action: nil) }
        Task { [weak self] in
            let files = await Self.apnsFiles(in: checkout)
            guard let self else { return }
            guard !files.isEmpty else { return self.note("No .apns files in \(checkout.lastPathComponent)", action: nil) }
            self.showPushSheet(files, checkout: checkout)
        }
    }

    /// The bounded search on a GCD thread — never the main one, never a
    /// blocked concurrency thread.
    package nonisolated static func apnsFiles(in checkout: URL) async -> [URL] {
        await withCheckedContinuation { continuation in
            let work: @Sendable () -> Void = { continuation.resume(returning: SimulatorPush.files(in: checkout)) }
            DispatchQueue.global(qos: .userInitiated).async(execute: work)
        }
    }

    private func showPushSheet(_ files: [URL], checkout: URL) {
        guard let window = view.window, let device = selected, device.isBooted else { return }
        let alert = NSAlert()
        alert.messageText = "Push a notification to \(device.name)"
        alert.informativeText = "A .apns file from \(checkout.lastPathComponent). The app is the file's \"Simulator Target Bundle\"; a bundle identifier typed here is used instead."
        let picker = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 300, height: 26))
        let prefix = checkout.standardizedFileURL.path + "/"
        for file in files {
            let path = file.standardizedFileURL.path
            picker.addItem(withTitle: path.hasPrefix(prefix) ? String(path.dropFirst(prefix.count)) : path)
        }
        picker.setAccessibilityLabel("Payload file")
        let bundle = NSTextField(string: "")
        bundle.placeholderString = "com.example.app — only if the file names none"
        bundle.setAccessibilityLabel("Bundle identifier")
        alert.accessoryView = Self.column([picker, bundle])
        alert.addButton(withTitle: "Push")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                let index = picker.indexOfSelectedItem
                guard files.indices.contains(index) else { return }
                self?.push(files[index], bundleTyped: bundle.stringValue)
            }
        }
    }

    /// The sheet's answer as a setting: the file read first (an object
    /// with `aps`, 4096 bytes at most), the app the one typed, else the
    /// file's own — and asked for when there is neither.
    package func push(_ file: URL, bundleTyped: String, to device: SimulatorDevice? = nil) {
        let typed = bundleTyped.trimmingCharacters(in: .whitespacesAndNewlines)
        let bundle = SimulatorSetting.bundleIdentifier(typed)
        if !typed.isEmpty, bundle == nil { return note("Not a bundle identifier: \(String(typed.prefix(80)))", action: nil) }
        switch SimulatorPush.targetBundle(ofFile: file) {
        case .failure(let problem):
            note("Couldn't push \(file.lastPathComponent): it \(problem.said)", action: nil)
        case .success(let target):
            guard bundle != nil || target != nil else {
                return note("\(file.lastPathComponent) has no \"Simulator Target Bundle\": type the app's bundle identifier", action: nil)
            }
            apply(.push(file: file.path, bundle: bundle), to: device)
        }
    }

    private static func column(_ views: [NSView]) -> NSView {
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        for view in views {
            view.translatesAutoresizingMaskIntoConstraints = false
            view.widthAnchor.constraint(equalToConstant: 300).isActive = true
        }
        stack.frame = NSRect(origin: .zero, size: NSSize(width: 300, height: stack.fittingSize.height))
        return stack
    }

    // MARK: Shut Down and Erase

    /// Shut Down's question: asked, nothing typed — the device boots again.
    package static func shutdownQuestion(_ device: SimulatorDevice) -> WriteConfirmation {
        WriteConfirmation(
            title: "Shut down \(device.name)?", scope: device.label,
            detail: "xcrun simctl shutdown \(device.udid)\n\nThe apps running on it stop. Its contents are kept: boot it again from the picker.",
            button: "Shut Down")
    }

    /// Erase's question: the device's name typed, as every verb that
    /// destroys asks (docs/vocabulary.md, 7).
    package static func eraseQuestion(_ device: SimulatorDevice) -> WriteConfirmation {
        WriteConfirmation(
            title: "Erase \(device.name)?", scope: device.label,
            detail:
                "xcrun simctl erase \(device.udid)\n\nEvery app installed on it, their data and its settings go — it is as new, and nothing brings them back. Type the device's name to erase it.",
            button: "Erase", typedName: device.name, critical: true, destroys: true)
    }

    @objc private func askShutdown() {
        guard let window = view.window, let device = selected, device.isBooted else { return }
        Self.shutdownQuestion(device).present(on: window) { [weak self] _ in
            // Asked of the device the sheet named, if it is still the one shown.
            guard self?.selected?.udid == device.udid else { return }
            self?.apply(.shutdown)
        }
    }

    @objc private func askErase() {
        guard let window = view.window, let device = selected, !device.isBooted else { return }
        Self.eraseQuestion(device).present(on: window) { [weak self] typed in
            guard let self, self.selected?.udid == device.udid, self.selected?.isBooted == false else { return }
            self.erase(device, typed: typed)
        }
    }

    /// Erases `device` only when its name was typed; false, and nothing
    /// run, otherwise. The scenario's way in, with a recorder listening.
    @discardableResult
    package func erase(_ device: SimulatorDevice, typed: String) -> Bool {
        guard DestructiveKeys.arms(typed, name: device.name) else { return false }
        apply(.erase, to: device)
        return true
    }
}
