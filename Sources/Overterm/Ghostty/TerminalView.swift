import AppKit
import GhosttyKit

/// One terminal: an NSView that owns a libghostty surface (a pty + its
/// renderer) and feeds it keyboard, IME, mouse, focus and size.
///
/// Input handling is ported from Ghostty's SurfaceView_AppKit.swift — the
/// AppKit key path (performKeyEquivalent → keyDown → interpretKeyEvents →
/// NSTextInputClient) has enough traps that we follow the reference closely
/// rather than simplify it.
@MainActor
package final class TerminalView: NSView {
    package private(set) var surface: ghostty_surface_t?

    /// What the shell was started with besides the app's own environment
    /// (and the tag below): a Terminal in this context's `KUBECONFIG`.
    package let environment: [String: String]
    /// The Kubernetes context this pane's `KUBECONFIG` pins, if any — what
    /// a plain kubectl there reaches now: followed when the pin's file
    /// changes (a `use-context` typed in the pane; `KubeTerminalFollow`).
    package var kubePinStorage: Any?
    /// A pin that couldn't be restored: the pane's `KUBECONFIG` reaches no
    /// cluster, and its header says so (`KubeTerminalLost`).
    package let kubePinLostStorage: Any?
    /// Terminal in this root (Terraform, analysis 4.9): the root it was
    /// opened at, said by its header and its tab's icon. Not a pin: no
    /// `TF_WORKSPACE`, the root's own `.terraform/environment` selects.
    package var terraformRoot: String?
    /// It ran what prints a Terraform secret in clear — `terraform output`,
    /// `show`, `console`, `state show|pull` — or Terraform asked it for a
    /// value (5.6 rule 6): saved at quit without its text, and ⌘L over it
    /// scrubbed. Never cleared while the pane lives.
    package var terraformSensitive = false
    /// Locked by hand against typing into it (TERM-N3, `PaneInputLock`):
    /// keys, pastes, drops and whatever Overterm would type for something
    /// else are refused while its output keeps coming. Memory only.
    package var inputLocked = false
    /// A name given by hand (Rename Pane): its header says it instead of
    /// what runs, and the session keeps it.
    package var givenName: String?
    /// What a locked pane says when it refused something (the window's:
    /// its header's notice).
    package var onLockedInput: ((PaneInputLock.Attempt) -> Void)?
    /// A bound command passing a locked pane on its way to `keyDown`.
    private var lockPassing = false

    /// Copy mode over this pane, while it is on (`CopyModeView`).
    package internal(set) var copyMode: CopyModeView?
    /// Copy mode came on or went (the window's: the pane's header).
    package var onCopyMode: (() -> Void)?
    /// How many rows there are and which is at the top, as Ghostty last
    /// said, and when: there is no asking for it.
    package private(set) var scrollbar = (total: 0, offset: 0, at: 0.0)

    package func scrolled(total: Int, offset: Int) {
        scrollbar = (total, offset, ProcessInfo.processInfo.systemUptime)
        copyMode?.paneScrolled()
    }

    /// What the input method is composing.
    package var composing: String { markedText.string }

    /// One of Mirror Keys' panes (TERM-N8, `KeyMirrorModel`): framed, and
    /// what is typed here goes to the others. Memory only.
    package var isMirrored = false
    /// Every key event this pane hands its surface, but those with ⌘ (a
    /// binding or a menu's): Mirror Keys gives it to the other panes.
    package var onKeySent: ((ghostty_input_key_s) -> Void)?
    /// Text typed outside a key — the IME's candidate window, the emoji
    /// picker, dictation: mirrored as text.
    package var onTextSent: ((String) -> Void)?

    /// Refuses `attempt` when the pane is locked — said, with a beep.
    @discardableResult
    package func refusesInput(_ attempt: PaneInputLock.Attempt) -> Bool {
        guard inputLocked else { return false }
        NSSound.beep()
        onLockedInput?(attempt)
        return true
    }
    /// An agent started here and how Terraform's writes were guarded at
    /// its launch (`TerraformAgentGuard`, 3.4): its header says when not.
    package var terraformAgentGuardStorage: Any?
    /// How mass process kills were guarded at its agent's launch
    /// (`AgentKillGuard`, ACT-N3): its header says when not.
    package var killGuard: AgentKillGuard.Launch = .none
    /// The policy profiles its agent was started with (`AgentPolicy`,
    /// ERA-N6): its header says when they couldn't be applied.
    package var policyGuard: AgentPolicy.Launch = .none
    /// Whether its agent was started in its own sandbox (`AgentSandbox`):
    /// its header's chip, and what the session keeps for a restore.
    package var sandbox: AgentSandbox.Launch = .none
    /// Its task was another agent's proposal (`task_start`): the agent here
    /// is given no `task_start` itself. Kept by the session.
    package var startedByAgent = false
    /// A container pane's line (`AgentContainerSpec.execLine`): what its
    /// shell was given to run, or — an isolated run, which never reaches a
    /// `docker` — would have been.
    package var containerCommand: String?
    /// A pod's tab (`e`, `A`, `t`): the pod's plain env values, which ⌘L
    /// on its output scrubs as the page's Logs tab does. In memory only.
    package var kubePodEnv: [(key: String, value: String)] = []

    /// Find-in-terminal (⌘F) for this terminal.
    package private(set) lazy var search = TerminalSearch(terminal: self)

    /// Put in the shell's environment as OVERTERM_TAB_ID; every process
    /// started from this terminal inherits it, which is how Tab Info finds
    /// them (ProcessInspector).
    package let processTag = UUID().uuidString

    /// What every pane's environment carries first: its tag
    /// (`OVERTERM_TAB_ID`) and this run's marker (`OVERTERM_RUN`) — never
    /// `OVERTERM_HELPER`: a pane is no helper.
    package nonisolated static func paneMarkers(tag: String, run: OvertermRun = .current) -> [(key: String, value: String)] {
        [(ProcessInspector.tagVariable, tag), (OvertermRun.variable, run.marker)]
    }

    /// What Suspend Tab stopped in this pane, parents first, each by the
    /// identity it was listed with (TabSuspension); nil while it runs.
    package var suspended: [ActivitySignalTarget]?

    /// Its pty's device (`st_rdev` of `ghostty_surface_tty_name`'s path),
    /// which the census compares with every process's controlling terminal
    /// (docs/design/activity/analysis.md, 7.10): read once, on the main
    /// thread, once its `login` is paired (`readTerminalDeviceOncePaired`).
    /// Nil until then, or when the name couldn't be read.
    package private(set) var terminalDevice: dev_t?
    /// How often it was asked with no device to show for it: asked again
    /// at each context build until `terminalDeviceAttempts`.
    private var terminalDeviceAsks = 0
    /// Enough for a pty its IO thread opens late; not a read at every
    /// build for a pane whose name never comes.
    package static let terminalDeviceAttempts = 20

    /// Last directory the shell reported (OSC 7 via shell integration);
    /// the starting directory until it reports one.
    package var workingDirectory: String? {
        didSet {
            if let workingDirectory, workingDirectory != oldValue { onWorkingDirectoryChange?(workingDirectory) }
        }
    }
    /// The shell has reported a directory at least once: its integration is
    /// loaded and it drew a prompt. Keys typed before that can be lost.
    package private(set) var shellReported = false
    /// When it first did.
    package private(set) var shellReportedAt: Date?
    package func markShellReported() {
        if !shellReported { shellReportedAt = Date() }
        shellReported = true
    }

    /// The line the pane was opened with, until it is typed (`FirstLine`).
    package internal(set) var untyped: Untyped?
    var promptWatch: Task<Void, Never>?
    /// `untyped` was typed, given up or taken up again (the window's: the pane's header).
    package var onFirstLine: (() -> Void)?

    package var onTitleChange: ((String) -> Void)?
    /// What the shell last set as the title (OSC 0/2).
    package var title: String?
    /// It took the keyboard: in a split, it is now the focused pane.
    package var onFocus: (() -> Void)?
    package var onWorkingDirectoryChange: ((String) -> Void)?
    /// ⌘F (Ghostty's start_search), with any needle it carries. The window
    /// answers with its search overlay; unset, the compact bar opens.
    package var onSearchRequest: ((String?) -> Void)?
    /// A ⌘-clicked link, as libghostty matched it; true when handled (a
    /// file opened in the editor), else it goes to the system opener.
    package var onOpenLink: ((String) -> Bool)?
    /// Bell, desktop notification, progress, long command finished.
    package var onEvent: ((TerminalEvent) -> Void)?
    /// The terminal is asking for a password (libghostty's `SECURE_INPUT`):
    /// typing here is protected while it does (`SecureKeyboardEntry`).
    package var passwordPrompt = false
    /// Called when the surface asks to close — the process exited, or the user
    /// pressed a close binding. The argument is whether the process is alive.
    package var onClose: ((Bool) -> Void)?
    /// Its shell was started by the launcher that prints a pane's saved text.
    package private(set) var runsLauncher = false

    private var focused = false
    private var markedText = NSMutableAttributedString()
    /// Non-nil only while inside keyDown: text produced by interpretKeyEvents
    /// is collected here and sent as that key's text, not as a paste.
    private var keyTextAccumulator: [String]?
    /// See performKeyEquivalent: identifies a command/control event we let
    /// AppKit look at first and must route back to keyDown if nobody took it.
    private var lastPerformKeyEvent: TimeInterval?
    private var cursorShape: NSCursor = .iBeam

    /// Over the pane while something is dragged onto it.
    package private(set) var dropHighlight: DropHighlightView?
    /// What the drag hovering over the pane carries.
    private var dropPayload: TerminalDrop.Payload?
    /// What runs in the pane, as last looked at: the highlight's label
    /// follows it. A drop looks again.
    package private(set) var dropProgram: TerminalDrop.Program = .other
    /// Drops not typed in yet, in the order they came. Each waits for a
    /// look at the pane, or for its promised files: none may overtake one
    /// before it.
    private var pendingDrops: [(id: Int, text: String?)] = []
    private var lastDropID = 0
    /// A drop is still to be typed in.
    package var hasPendingDrops: Bool { !pendingDrops.isEmpty }
    /// The modifier keys, read when a drag moves and at the drop (⌥: plain
    /// paths). An E2E run stands in for the keyboard.
    package static var dropModifierFlags: () -> NSEvent.ModifierFlags = { NSEvent.modifierFlags }

    /// - Parameters:
    ///   - workingDirectory: where the shell starts; home when nil.
    ///   - initialInput: typed once the shell waits for a line (e.g.
    ///     `claude\n`; `FirstLine`) — never libghostty's own
    ///     `initial_input`, which is written as the shell starts. The shell
    ///     stays when that program exits, unlike running it as the
    ///     surface's command.
    ///   - fontSize: carry a tab's zoom level over to its sibling; config
    ///     default when nil.
    ///   - restoring: a pane's saved text (Scrollback) to print before the
    ///     shell starts; ignored for a shell the launcher can't front.
    ///   - environment: put in the shell's environment over the app's own
    ///     (a Terminal in this context's `KUBECONFIG`); a split of this
    ///     pane gets the same.
    ///   - kubePin: the context the pane is pinned to, for its tab and its
    ///     header to say (`KubeTerminalPin`).
    ///   - kubePinLost: a saved pin that couldn't be restored (then
    ///     `environment` is `KubeTerminalLost.environment`).
    package init(
        workingDirectory: String? = nil, initialInput: String? = nil, fontSize: Float? = nil, restoring: URL? = nil,
        environment: [String: String] = [:], kubePin: Any? = nil, kubePinLost: Any? = nil
    ) {
        self.environment = environment
        self.kubePinStorage = kubePin
        self.kubePinLostStorage = kubePinLost
        // A non-zero initial frame so the renderer's layer has real bounds
        // before the first layout pass.
        super.init(frame: NSRect(x: 0, y: 0, width: 800, height: 600))
        registerForDraggedTypes(TerminalDrop.draggedTypes)
        // Tab peek's three fingers. Trackpad touches are routed like mouse
        // events, so the pane under the pointer is where a swipe begins.
        allowedTouchTypes = [.indirect]

        let cwd = workingDirectory ?? FileManager.default.homeDirectoryForCurrentUser.path
        self.workingDirectory = cwd
        guard let app = GhosttyRuntime.shared.app else { return }
        var config = ghostty_surface_config_new()
        config.platform_tag = GHOSTTY_PLATFORM_MACOS
        config.platform = ghostty_platform_u(macos: ghostty_platform_macos_s(nsview: Unmanaged.passUnretained(self).toOpaque()))
        config.userdata = Unmanaged.passUnretained(self).toOpaque()
        config.scale_factor = Double(NSScreen.main?.backingScaleFactor ?? 2)
        config.context = GHOSTTY_SURFACE_CONTEXT_TAB
        if let fontSize { config.font_size = fontSize }

        // The C strings only need to outlive ghostty_surface_new, which
        // copies them.
        let cwdC = strdup(cwd)
        defer { free(cwdC) }
        config.working_directory = UnsafePointer(cwdC)
        // The pane's tag, and beside it the run that made the pane
        // (`OVERTERM_RUN`, D-15): what outlives the pane says whose it was.
        let markers = Self.paneMarkers(tag: processTag).map { (strdup($0.key), strdup($0.value)) }
        defer {
            for (key, value) in markers {
                free(key)
                free(value)
            }
        }
        var env = markers.map { ghostty_env_var_s(key: $0.0, value: $0.1) }
        // The bridge's MCP config and this pane's token, for an agent
        // started here (BrowserBridge): the token in this environment only.
        let mcp = (BrowserBridge.shared.environment(forPane: processTag) ?? [:]).sorted { $0.key < $1.key }.map { (strdup($0.key), strdup($0.value)) }
        defer {
            for (key, value) in mcp {
                free(key)
                free(value)
            }
        }
        for (key, value) in mcp { env.append(ghostty_env_var_s(key: key, value: value)) }
        // The checkout's port block, when New Task reserved one for it
        // (ACT-N1): PORT and the variables named — the caller's over it.
        let ports = TaskPortReservations.shared.environment(forDirectory: cwd).filter { environment[$0.key] == nil }
        // The caller's, sorted so the order is the same each time — and the
        // `overterm` command on this pane's PATH (`OvertermCLIPath`).
        let extra = OvertermCLIPath.adding(to: environment.merging(ports) { mine, _ in mine }).sorted { $0.key < $1.key }.map { (strdup($0.key), strdup($0.value)) }
        defer {
            for (key, value) in extra {
                free(key)
                free(value)
            }
        }
        for (key, value) in extra { env.append(ghostty_env_var_s(key: key, value: value)) }
        // A restored pane runs the launcher (named after the shell) instead.
        let launcher = restoring.flatMap { _ in Scrollback.launcher() }
        runsLauncher = launcher != nil
        let commandC = launcher.map { strdup($0) }
        let restoreKey = strdup(Scrollback.fileVariable)
        let restoreValue = restoring.map { strdup($0.path) }
        defer {
            commandC.map { free($0) }
            free(restoreKey)
            restoreValue.map { free($0) }
        }
        if let commandC, let restoreValue {
            config.command = UnsafePointer(commandC)
            env.append(ghostty_env_var_s(key: restoreKey, value: restoreValue))
        }
        surface = env.withUnsafeMutableBufferPointer { buffer in
            config.env_vars = buffer.baseAddress
            config.env_var_count = buffer.count
            return ghostty_surface_new(app, &config)
        }
        if surface == nil {
            GhosttyRuntime.logger.error("ghostty_surface_new failed")
        } else {
            SurfaceProcesses.shared.register(self)
            applyColorScheme()
            // Given a theme before its surface existed: now it can take it.
            if themeName != nil { applyConfig() }
            NotificationCenter.default.addObserver(
                self, selector: #selector(applyColorScheme), name: GhosttyRuntime.colorSchemeChanged, object: nil)
            NotificationCenter.default.addObserver(
                self, selector: #selector(applyConfig), name: GhosttyRuntime.configReloaded, object: nil)
            if let initialInput { typeOnceReady(initialInput) }
        }
        updateTrackingAreas()
    }

    /// How many times a reloaded config has reached this surface. The E2E
    /// run asserts a theme picked in Settings got here, which nothing on
    /// the screen can be asked about.
    package private(set) var appliedConfigs = 0

    /// The font, the colours, the padding as they are now: a surface keeps
    /// the config it was made with until it is given another.
    @objc private func applyConfig() {
        guard let surface else { return }
        GhosttyRuntime.shared.updateConfig(of: surface, theme: themeName)
        appliedConfigs += 1
    }

    /// A theme of this pane's own, over the app's: its tab's group's, or a
    /// folder rule's (TerminalWindowController.applyTabThemes). Nil: the
    /// app's, as every pane had.
    package var themeName: String? {
        didSet {
            guard themeName != oldValue else { return }
            applyConfig()
        }
    }

    /// Which half of a `light:…,dark:…` theme this surface shows. A
    /// surface keeps its own colour scheme, so it is told even though the
    /// app has been (`GhosttyRuntime.setColorScheme`).
    @objc private func applyColorScheme() {
        guard let surface else { return }
        ghostty_surface_set_color_scheme(surface, GhosttyRuntime.shared.colorScheme)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// Frees the surface, which also ends its pty. Call before dropping the
    /// view; libghostty holds a raw pointer to it until then.
    package func close() {
        promptWatch?.cancel()
        // A stopped process would sit on the hangup until continued.
        resume()
        copyMode?.removeFromSuperview()
        copyMode = nil
        BrowserBridge.shared.removeConfig(forPane: processTag)
        AgentContainerPanes.shared.closed(processTag)
        guard let surface else { return }
        self.surface = nil
        ghostty_surface_free(surface)
        SurfaceProcesses.shared.closed(self)
    }

    /// What a new tab opened from this one should start with: the shell's
    /// current directory and this tab's font size.
    package func inheritedSettings() -> (workingDirectory: String?, fontSize: Float?) {
        guard let surface else { return (workingDirectory, nil) }
        let config = ghostty_surface_inherited_config(surface, GHOSTTY_SURFACE_CONTEXT_TAB)
        let cwd = config.working_directory.map { String(cString: $0) } ?? workingDirectory
        return (cwd, config.font_size > 0 ? config.font_size : nil)
    }

    /// Types `text` into the terminal as if pasted (bracketed-paste aware),
    /// without pressing return.
    @discardableResult
    package func insertText(_ text: String) -> Bool {
        guard !refusesInput(.typed), let surface else { return false }
        untyped?.typed = true
        text.withCString { ptr in
            ghostty_surface_text(surface, ptr, UInt(text.utf8.count))
        }
        return true
    }

    /// Presses Return. Needed to run something typed with insertText: with
    /// bracketed paste on, a newline inside the pasted text is literal.
    package func pressReturn() {
        guard !refusesInput(.typed), let surface else { return }
        if untyped?.gaveUp == true { untyped?.noteKey(0x24) }
        Self.press(surface, keycode: 0x24, mods: GHOSTTY_MODS_NONE, codepoint: 0x0D)  // kVK_Return
    }

    /// A key without a text of its own, pressed and let go.
    static func press(_ surface: ghostty_surface_t, keycode: UInt32, mods: ghostty_input_mods_e, codepoint: UInt32) {
        var ev = ghostty_input_key_s()
        ev.keycode = keycode
        ev.mods = mods
        ev.consumed_mods = GHOSTTY_MODS_NONE
        ev.unshifted_codepoint = codepoint
        ev.action = GHOSTTY_ACTION_PRESS
        _ = ghostty_surface_key(surface, ev)
        ev.action = GHOSTTY_ACTION_RELEASE
        _ = ghostty_surface_key(surface, ev)
    }

    /// A digit's key, as a person presses it — what answers an agent's
    /// numbered question (`AgentPrompt.press`). Not `insertText`: that is a
    /// paste, which a list of choices drops. False when nothing was pressed.
    @discardableResult
    package func pressDigit(_ digit: Int) -> Bool {
        // kVK_ANSI_0 … kVK_ANSI_9
        let keys: [UInt32] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19]
        guard keys.indices.contains(digit), !refusesInput(.typed), let surface else { return false }
        var ev = ghostty_input_key_s()
        ev.keycode = keys[digit]
        ev.mods = GHOSTTY_MODS_NONE
        ev.consumed_mods = GHOSTTY_MODS_NONE
        ev.unshifted_codepoint = 0x30 + UInt32(digit)
        ev.action = GHOSTTY_ACTION_PRESS
        String(digit).withCString { text in
            ev.text = text
            _ = ghostty_surface_key(surface, ev)
        }
        ev.text = nil
        ev.action = GHOSTTY_ACTION_RELEASE
        _ = ghostty_surface_key(surface, ev)
        return true
    }

    /// ⌃C as a key event to the surface, as a person presses it — what an
    /// Interrupt sends (docs/design/activity/analysis.md, 6.10): the
    /// terminal makes it SIGINT for the foreground job, and a full-screen
    /// program that reads ⌃C as a byte gets the byte. Never a SIGINT to
    /// the group from here.
    package func pressControlC() {
        guard !refusesInput(.typed), let surface else { return }
        Self.press(surface, keycode: 0x08, mods: GHOSTTY_MODS_CTRL, codepoint: 0x63)  // kVK_ANSI_C
    }

    /// The pane's foreground process group (`tcgetpgrp` of its pty, through
    /// libghostty); nil when it has none or no surface.
    package var foregroundGroup: pid_t? { surface.flatMap { ImagePaste.foregroundGroup(of: $0) } }

    /// Hidden tabs stop rendering; libghostty keeps the pty running.
    /// Becoming visible draws a frame at once, so nothing stale is shown.
    package func setVisible(_ visible: Bool) {
        isHidden = !visible
        if let surface { ghostty_surface_set_occlusion(surface, visible) }
    }

    /// Shown, but still occluded: the renderer thread stays asleep and
    /// whoever asked for this draws the pane itself (`drawNow`). Tab peek
    /// uses it past its live limit, so twenty previews don't all run at
    /// full rate.
    package func setPreviewing(_ previewing: Bool) {
        isHidden = !previewing
    }

    /// One frame, now, on this thread — the only way to refresh an occluded
    /// surface (libghostty's renderer skips the draw while it is hidden).
    package func drawNow() {
        guard let surface, !frame.isEmpty else { return }
        ghostty_surface_draw(surface)
    }

    /// Whether the shell/command has exited (as opposed to a close being
    /// requested while it runs).
    package var processExited: Bool {
        guard let surface else { return true }
        return ghostty_surface_process_exited(surface)
    }

    /// Whether closing now would kill a running process (per the user's
    /// confirm-close-surface config).
    package var needsConfirmClose: Bool {
        guard let surface else { return false }
        return ghostty_surface_needs_confirm_quit(surface)
    }

    package static func from(userdata: UnsafeMutableRawPointer?) -> TerminalView? {
        guard let userdata else { return nil }
        return Unmanaged<TerminalView>.fromOpaque(userdata).takeUnretainedValue()
    }

    package static func from(surface: ghostty_surface_t?) -> TerminalView? {
        guard let surface else { return nil }
        return from(userdata: ghostty_surface_userdata(surface))
    }

    // MARK: Focus and size

    package override var acceptsFirstResponder: Bool { true }

    /// The window is full-size-content; a click in the terminal must never
    /// start a window drag.
    package override var mouseDownCanMoveWindow: Bool { false }

    package override func becomeFirstResponder() -> Bool {
        let result = super.becomeFirstResponder()
        if result {
            setFocused(true)
            onFocus?()
        }
        DispatchQueue.main.async { SecureKeyboardEntry.shared.update() }
        return result
    }

    package override func resignFirstResponder() -> Bool {
        let result = super.resignFirstResponder()
        if result { setFocused(false) }
        DispatchQueue.main.async { SecureKeyboardEntry.shared.update() }
        return result
    }

    private func setFocused(_ value: Bool) {
        guard focused != value, let surface else { return }
        focused = value
        ghostty_surface_set_focus(surface, value)
    }

    package override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        updateSurfaceSize()
        dropHighlight?.frame = frame
    }

    package override func setFrameOrigin(_ newOrigin: NSPoint) {
        super.setFrameOrigin(newOrigin)
        dropHighlight?.frame = frame
    }

    package override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        if let window {
            // We scale the framebuffer ourselves; stop the compositor from also
            // scaling (and animating) the layer contents.
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            layer?.contentsScale = window.backingScaleFactor
            CATransaction.commit()
        }
        guard let surface, frame.width > 0, frame.height > 0 else { return }
        let backing = convertToBacking(frame)
        ghostty_surface_set_content_scale(surface, backing.width / frame.width, backing.height / frame.height)
        updateSurfaceSize()
    }

    private func updateSurfaceSize() {
        guard let surface else { return }
        let backing = convertToBacking(bounds.size)
        guard backing.width > 0, backing.height > 0 else { return }
        ghostty_surface_set_size(surface, UInt32(backing.width), UInt32(backing.height))
    }

    // MARK: Mouse

    package override func updateTrackingAreas() {
        trackingAreas.forEach { removeTrackingArea($0) }
        addTrackingArea(
            NSTrackingArea(
                rect: frame,
                options: [.mouseEnteredAndExited, .mouseMoved, .inVisibleRect, .activeAlways],
                owner: self,
                userInfo: nil))
        super.updateTrackingAreas()
    }

    package override func resetCursorRects() {
        addCursorRect(bounds, cursor: cursorShape)
    }

    package func setMouseShape(_ shape: ghostty_action_mouse_shape_e) {
        switch shape {
        case GHOSTTY_MOUSE_SHAPE_POINTER: cursorShape = .pointingHand
        case GHOSTTY_MOUSE_SHAPE_TEXT: cursorShape = .iBeam
        default: cursorShape = .arrow
        }
        window?.invalidateCursorRects(for: self)
    }

    package override func mouseDown(with event: NSEvent) {
        if !focused { window?.makeFirstResponder(self) }
        sendMouseButton(GHOSTTY_MOUSE_PRESS, GHOSTTY_MOUSE_LEFT, event)
    }

    package override func mouseUp(with event: NSEvent) {
        sendMouseButton(GHOSTTY_MOUSE_RELEASE, GHOSTTY_MOUSE_LEFT, event)
        if let surface { ghostty_surface_mouse_pressure(surface, 0, 0) }
        // After libghostty has seen the release, so the selection it
        // reports is the finished one.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.onSelectionChanged?()
            // VoiceOver reads the new selection (A11Y-G1).
            NSAccessibility.post(element: self, notification: .selectedTextChanged)
        }
    }

    package override func rightMouseDown(with event: NSEvent) {
        if !sendMouseButton(GHOSTTY_MOUSE_PRESS, GHOSTTY_MOUSE_RIGHT, event) { super.rightMouseDown(with: event) }
    }

    /// The pane's right-click menu (TERM-U1), the window's to make. AppKit
    /// asks for it on a right press libghostty didn't take — a program
    /// that reads the mouse keeps its right click — and on every ⌃-click.
    package static var contextMenu: @MainActor (TerminalView) -> NSMenu? = { _ in nil }

    package override func menu(for event: NSEvent) -> NSMenu? {
        switch event.type {
        case .rightMouseDown: break
        case .leftMouseDown where event.modifierFlags.contains(.control): break
        default: return nil
        }
        return Self.contextMenu(self)
    }

    package override func rightMouseUp(with event: NSEvent) {
        if !sendMouseButton(GHOSTTY_MOUSE_RELEASE, GHOSTTY_MOUSE_RIGHT, event) { super.rightMouseUp(with: event) }
    }

    package override func otherMouseDown(with event: NSEvent) {
        // The middle button pastes the selection.
        if event.buttonNumber == 2, refusesInput(.paste) { return }
        sendMouseButton(GHOSTTY_MOUSE_PRESS, GhosttyInput.mouseButton(event.buttonNumber), event)
    }

    package override func otherMouseUp(with event: NSEvent) {
        sendMouseButton(GHOSTTY_MOUSE_RELEASE, GhosttyInput.mouseButton(event.buttonNumber), event)
    }

    @discardableResult
    private func sendMouseButton(_ state: ghostty_input_mouse_state_e, _ button: ghostty_input_mouse_button_e, _ event: NSEvent) -> Bool {
        guard let surface else { return false }
        return ghostty_surface_mouse_button(surface, state, button, GhosttyInput.mods(event.modifierFlags))
    }

    package override func mouseMoved(with event: NSEvent) {
        guard let surface else { return }
        // AppKit is bottom-left origin; libghostty is top-left.
        let pos = convert(event.locationInWindow, from: nil)
        ghostty_surface_mouse_pos(surface, pos.x, frame.height - pos.y, GhosttyInput.mods(event.modifierFlags))
    }

    package override func mouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    package override func rightMouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    package override func otherMouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    package override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }

    package override func mouseExited(with event: NSEvent) {
        // Keep reporting while a drag leaves the view (selection).
        guard let surface, NSEvent.pressedMouseButtons == 0 else { return }
        ghostty_surface_mouse_pos(surface, -1, -1, GhosttyInput.mods(event.modifierFlags))
    }

    // MARK: The trackpad

    /// Tab peek watches the trackpad through here: `(fingers, averageY,
    /// ended)`. It answers whether the swipe was its own, which is only ever
    /// true for the configured finger count — two-finger scrolling is a
    /// scroll event and never reaches this at all.
    package var onTouches: ((Int, CGFloat, Bool) -> Bool)?

    package override func touchesBegan(with event: NSEvent) {
        if !report(event, ended: false) { super.touchesBegan(with: event) }
    }
    package override func touchesMoved(with event: NSEvent) {
        if !report(event, ended: false) { super.touchesMoved(with: event) }
    }
    package override func touchesEnded(with event: NSEvent) {
        if !report(event, ended: true) { super.touchesEnded(with: event) }
    }
    package override func touchesCancelled(with event: NSEvent) {
        if !report(event, ended: true) { super.touchesCancelled(with: event) }
    }

    private func report(_ event: NSEvent, ended: Bool) -> Bool {
        guard let onTouches else { return false }
        let touches = event.touches(matching: .touching, in: self)
        return onTouches(touches.count, TabPeekTouches.averageY(touches), ended)
    }

    package override func scrollWheel(with event: NSEvent) {
        guard let surface else { return }
        var x = event.scrollingDeltaX
        var y = event.scrollingDeltaY
        if event.hasPreciseScrollingDeltas {
            // Ghostty's own 2x for trackpads; 1x feels sluggish.
            x *= 2
            y *= 2
        }
        ghostty_surface_mouse_scroll(surface, x, y, GhosttyInput.scrollMods(event))
    }

    // MARK: Keyboard

    package override func keyDown(with event: NSEvent) {
        // Nobody would read it until Resume — then all at once.
        if isSuspended { return NSSound.beep() }
        if !lockPassing, let copyMode { return copyMode.key(event) }
        if !lockPassing, refusesInput(.key) { return }
        guard let surface else {
            interpretKeyEvents([event])
            return
        }

        // Apply the surface's translation mods (e.g. macos-option-as-alt) to
        // the event we hand to the input method. The original event must be
        // reused when nothing changed — Korean IME depends on identity.
        let translated = GhosttyInput.modifierFlags(ghostty_surface_key_translation_mods(surface, GhosttyInput.mods(event.modifierFlags)))
        var translationMods = event.modifierFlags
        for flag in [NSEvent.ModifierFlags.shift, .control, .option, .command] {
            if translated.contains(flag) { translationMods.insert(flag) } else { translationMods.remove(flag) }
        }
        let translationEvent: NSEvent
        if translationMods == event.modifierFlags {
            translationEvent = event
        } else {
            translationEvent =
                NSEvent.keyEvent(
                    with: event.type,
                    location: event.locationInWindow,
                    modifierFlags: translationMods,
                    timestamp: event.timestamp,
                    windowNumber: event.windowNumber,
                    context: nil,
                    characters: event.characters(byApplyingModifiers: translationMods) ?? "",
                    charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "",
                    isARepeat: event.isARepeat,
                    keyCode: event.keyCode
                ) ?? event
        }

        let action = event.isARepeat ? GHOSTTY_ACTION_REPEAT : GHOSTTY_ACTION_PRESS
        keyTextAccumulator = []
        defer { keyTextAccumulator = nil }
        let markedTextBefore = markedText.length > 0
        lastPerformKeyEvent = nil

        interpretKeyEvents([translationEvent])
        syncPreedit(clearIfNeeded: markedTextBefore)

        if let texts = keyTextAccumulator, !texts.isEmpty {
            for text in texts {
                sendKey(action, event: event, translationEvent: translationEvent, text: text)
            }
        } else {
            sendKey(
                action, event: event, translationEvent: translationEvent,
                text: translationEvent.ghosttyCharacters,
                // Also composing when preedit was just cleared (e.g. backspace
                // cancelling a Japanese composition must not delete a char).
                composing: markedText.length > 0 || markedTextBefore)
        }
    }

    /// What a key types while copy mode's needle is typed, through the
    /// input method: nil when the key only composed, or ended composing.
    package func typedForCopyMode(_ event: NSEvent) -> String? {
        let composedBefore = markedText.length > 0
        keyTextAccumulator = []
        defer { keyTextAccumulator = nil }
        lastPerformKeyEvent = nil
        interpretKeyEvents([event])
        let typed = keyTextAccumulator?.joined() ?? ""
        return typed.isEmpty && (composedBefore || markedText.length > 0) ? nil : typed
    }

    package override func keyUp(with event: NSEvent) {
        if copyMode != nil { return }
        sendKey(GHOSTTY_ACTION_RELEASE, event: event)
    }

    package override func flagsChanged(with event: NSEvent) {
        if copyMode != nil { return }
        let mod: UInt32
        switch event.keyCode {
        case 0x39: mod = GHOSTTY_MODS_CAPS.rawValue
        case 0x38, 0x3C: mod = GHOSTTY_MODS_SHIFT.rawValue
        case 0x3B, 0x3E: mod = GHOSTTY_MODS_CTRL.rawValue
        case 0x3A, 0x3D: mod = GHOSTTY_MODS_ALT.rawValue
        case 0x37, 0x36: mod = GHOSTTY_MODS_SUPER.rawValue
        default: return
        }
        if hasMarkedText() { return }

        var action = GHOSTTY_ACTION_RELEASE
        if GhosttyInput.mods(event.modifierFlags).rawValue & mod != 0 {
            // A press only if the side that changed is the one now held.
            let raw = event.modifierFlags.rawValue
            let sidePressed: Bool =
                switch event.keyCode {
                case 0x3C: raw & UInt(NX_DEVICERSHIFTKEYMASK) != 0
                case 0x3E: raw & UInt(NX_DEVICERCTLKEYMASK) != 0
                case 0x3D: raw & UInt(NX_DEVICERALTKEYMASK) != 0
                case 0x36: raw & UInt(NX_DEVICERCMDKEYMASK) != 0
                default: true
                }
            if sidePressed { action = GHOSTTY_ACTION_PRESS }
        }
        sendKey(action, event: event)
    }

    /// Command/control keys reach us here before the menu and before keyDown.
    /// A Ghostty binding (copy, paste, font size, ...) is handled right away.
    /// Anything else goes to the menu first; if nothing takes it, AppKit
    /// comes back via doCommand and we route it to keyDown by timestamp.
    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard event.type == .keyDown, focused, let surface else { return false }
        if let copyMode, copyMode.equivalent(event) { return true }
        if inputLocked || copyMode != nil { return lockedKeyEquivalent(event, surface: surface) }

        // The paste key with only a picture to paste, into an agent: ⌃V,
        // which is how Claude Code, Codex, pi and Gemini CLI take an image (ImagePaste).
        if isPasteKey(event), ImagePaste.clipboardHasOnlyImage(),
            ImagePaste.agentHasKeyboard(foreground: ImagePaste.foregroundGroup(of: surface)),
            let down = ImagePaste.controlV(like: event, .keyDown), let up = ImagePaste.controlV(like: event, .keyUp)
        {
            keyDown(with: down)
            keyUp(with: up)
            return true
        }

        var isBinding = false
        var ghosttyEvent = event.ghosttyKeyEvent(GHOSTTY_ACTION_PRESS)
        (event.characters ?? "").withCString { ptr in
            ghosttyEvent.text = ptr
            var flags = ghostty_binding_flags_e(0)
            isBinding = ghostty_surface_key_is_binding(surface, ghosttyEvent, &flags)
        }
        if isBinding {
            keyDown(with: event)
            return true
        }

        let equivalent: String
        switch event.charactersIgnoringModifiers {
        case "\r":
            // ctrl+return goes to the terminal verbatim, not to a menu default.
            guard event.modifierFlags.contains(.control) else { return false }
            equivalent = "\r"
        case "/":
            // ctrl+/ is ctrl+_ (and would otherwise beep).
            guard event.modifierFlags.contains(.control),
                event.modifierFlags.isDisjoint(with: [.shift, .command, .option])
            else { return false }
            equivalent = "_"
        default:
            // Synthetic events (zero timestamp) come from AppKit itself.
            if event.timestamp == 0 { return false }
            if !event.modifierFlags.contains(.command) && !event.modifierFlags.contains(.control) {
                lastPerformKeyEvent = nil
                return false
            }
            if let last = lastPerformKeyEvent {
                lastPerformKeyEvent = nil
                if last == event.timestamp {
                    equivalent = event.characters ?? ""
                    break
                }
            }
            lastPerformKeyEvent = event.timestamp
            return false
        }

        guard
            let final = NSEvent.keyEvent(
                with: .keyDown,
                location: event.locationInWindow,
                modifierFlags: event.modifierFlags,
                timestamp: event.timestamp,
                windowNumber: event.windowNumber,
                context: nil,
                characters: equivalent,
                charactersIgnoringModifiers: equivalent,
                isARepeat: event.isARepeat,
                keyCode: event.keyCode)
        else { return false }
        keyDown(with: final)
        return true
    }

    private func sendKey(
        _ action: ghostty_input_action_e, event: NSEvent, translationEvent: NSEvent? = nil,
        text: String? = nil, composing: Bool = false
    ) {
        guard surface != nil else { return }
        var ev = event.ghosttyKeyEvent(action, translationMods: translationEvent?.modifierFlags)
        ev.composing = composing
        deliver(ev, text: text)
    }

    /// `ev` to this pane's surface, with `text` — and to Mirror Keys' other
    /// panes (`onKeySent`), but a key with ⌘: that is a binding or a menu's.
    func deliver(_ ev: ghostty_input_key_s, text: String?) {
        guard let surface else { return }
        if untyped?.state.holdsKeys == true, untyped?.gaveUp == false {
            untyped?.held.append((ev, text))
            return
        }
        noteTyped(ev)
        var ev = ev
        let mirrors = onKeySent != nil && ev.mods.rawValue & GHOSTTY_MODS_SUPER.rawValue == 0
        // Control characters are encoded by libghostty, never sent as text —
        // otherwise ctrl+enter and friends come out wrong.
        if let text, let first = text.utf8.first, first >= 0x20 {
            text.withCString { ptr in
                ev.text = ptr
                _ = ghostty_surface_key(surface, ev)
                if mirrors { onKeySent?(ev) }
            }
        } else {
            _ = ghostty_surface_key(surface, ev)
            if mirrors { onKeySent?(ev) }
        }
    }

    /// A key went in before the pane's first line did, a modifier's own aside.
    private func noteTyped(_ ev: ghostty_input_key_s) {
        guard untyped != nil, ev.action != GHOSTTY_ACTION_RELEASE, !(0x36...0x3F).contains(ev.keycode) else { return }
        untyped?.noteKey(ev.keycode)
    }

    /// A key another pane was given, under Mirror Keys: refused while
    /// suspended or locked, and when it is a binding here — a mirrored key
    /// is only ever typing. True when it went in.
    @discardableResult
    package func receiveMirroredKey(_ ev: ghostty_input_key_s) -> Bool {
        guard !isSuspended, copyMode == nil, !inputLocked, let surface else { return false }
        var flags = ghostty_binding_flags_e(0)
        if ghostty_surface_key_is_binding(surface, ev, &flags) { return false }
        noteTyped(ev)
        _ = ghostty_surface_key(surface, ev)
        return true
    }

    /// Text another pane was typed outside a key, under Mirror Keys.
    @discardableResult
    package func receiveMirroredText(_ text: String) -> Bool {
        guard !isSuspended, copyMode == nil, !inputLocked, let surface else { return false }
        untyped?.typed = true
        text.withCString { ptr in ghostty_surface_text(surface, ptr, UInt(text.utf8.count)) }
        return true
    }

    /// Types `text` as key presses — each character a key with its text,
    /// `\r` Return — through the path a pressed key takes, Mirror Keys
    /// included: the E2E scenario's typing, which `insertText` (a paste)
    /// isn't.
    package func typeAsKeys(_ text: String) {
        guard !refusesInput(.typed), !isSuspended, surface != nil else { return }
        for character in text {
            var ev = ghostty_input_key_s()
            ev.mods = GHOSTTY_MODS_NONE
            ev.consumed_mods = GHOSTTY_MODS_NONE
            if character == "\r" {
                ev.keycode = 0x24  // kVK_Return
                ev.unshifted_codepoint = 0x0D
                ev.action = GHOSTTY_ACTION_PRESS
                deliver(ev, text: nil)
                ev.action = GHOSTTY_ACTION_RELEASE
                deliver(ev, text: nil)
                continue
            }
            ev.keycode = 0xFFFF  // no physical key: the text alone says it
            ev.unshifted_codepoint = character.unicodeScalars.first?.value ?? 0
            ev.action = GHOSTTY_ACTION_PRESS
            deliver(ev, text: String(character))
            ev.action = GHOSTTY_ACTION_RELEASE
            deliver(ev, text: nil)
        }
    }

    private func syncPreedit(clearIfNeeded: Bool = true) {
        guard copyMode == nil, let surface else { return }
        if markedText.length > 0 {
            let string = markedText.string
            string.withCString { ptr in
                ghostty_surface_preedit(surface, ptr, UInt(string.utf8.count))
            }
        } else if clearIfNeeded {
            ghostty_surface_preedit(surface, nil, 0)
        }
    }

    // MARK: Edit menu

    @objc package func copy(_ sender: Any?) {
        if let copyMode { return copyMode.press(.copy) }
        performBinding("copy_to_clipboard")
    }
    @objc package func paste(_ sender: Any?) {
        if let copyMode { return copyMode.refuse("Nothing pasted: the pane is in copy mode") }
        if refusesInput(.paste) { return }
        untyped?.typed = true
        performBinding("paste_from_clipboard")
    }

    /// A locked pane's ⌘/⌃ keys: a Ghostty binding passes only when it is
    /// one of Overterm's commands that writes nothing (`PaneInputLock`);
    /// any other goes to the menu, whose items guard themselves.
    private func lockedKeyEquivalent(_ event: NSEvent, surface: ghostty_surface_t) -> Bool {
        var isBinding = false
        var ghosttyEvent = event.ghosttyKeyEvent(GHOSTTY_ACTION_PRESS)
        (event.characters ?? "").withCString { ptr in
            ghosttyEvent.text = ptr
            var flags = ghostty_binding_flags_e(0)
            isBinding = ghostty_surface_key_is_binding(surface, ghosttyEvent, &flags)
        }
        guard isBinding else { return false }
        let keys = Keybindings.shared
        let bound = KeyCommands.all.map { (id: $0.id, key: keys.key(for: $0)) }
        // Ghostty's own selection and scrolling aren't copy mode's.
        if let copyMode, let pressed = KeyCombo(event: event), let id = bound.first(where: { $0.key == pressed })?.id,
            CopyModeView.answeredCommands.contains(id)
        {
            if id == "edit.copy" { copyMode.press(.copy) } else { copyMode.refuse(nil) }
            return true
        }
        guard PaneInputLock.passes(KeyCombo(event: event), bound: bound) else {
            if let copyMode {
                copyMode.refuse(isPasteKey(event) ? "Nothing pasted: the pane is in copy mode" : nil)
                return true
            }
            refusesInput(isPasteKey(event) ? .paste : .key)
            return true
        }
        lockPassing = true
        defer { lockPassing = false }
        keyDown(with: event)
        return true
    }

    /// Whether `event` is the key Paste is on (⌘V, unless rebound).
    private func isPasteKey(_ event: NSEvent) -> Bool {
        guard let command = KeyCommands.all.first(where: { $0.id == "edit.paste" }), let key = Keybindings.shared.key(for: command) else {
            return false
        }
        return KeyCombo(event: event) == key
    }
    @objc package override func selectAll(_ sender: Any?) {
        if let copyMode { return copyMode.refuse(nil) }
        performBinding("select_all")
    }

    /// Runs a Ghostty binding action by name (`copy_to_clipboard`,
    /// `search:foo`, `navigate_search:next`, …).
    package func perform(binding action: String) {
        guard let surface else { return }
        _ = ghostty_surface_binding_action(surface, action, UInt(action.utf8.count))
    }

    private func performBinding(_ action: String) { perform(binding: action) }

    /// The text on screen now (the viewport), one line per row.
    package var visibleText: String? { text(of: GHOSTTY_POINT_VIEWPORT) }

    // MARK: VoiceOver (A11Y-G1)

    /// The window's: what a pane's text becomes before VoiceOver reads it
    /// — scrubbed where ⌘L's selection would be. Unset, nothing is read.
    package static var accessibilityText: @MainActor (TerminalView, String) -> String? = { _, _ in nil }
    /// The window's: the name of the pane — its tab's.
    package static var accessibilityTitle: @MainActor (TerminalView) -> String? = { _ in nil }

    /// The screen's text as VoiceOver reads it, scrubbed; nil without a window.
    package var spokenText: String? {
        guard let screen = visibleText, let text = Self.accessibilityText(self, screen) else { return nil }
        return TerminalAccessibility.value(text)
    }

    /// The selection as VoiceOver reads it, scrubbed the same way.
    package var spokenSelection: String? {
        guard let selected = selectionText, let text = Self.accessibilityText(self, selected) else { return nil }
        return text
    }

    package override func isAccessibilityElement() -> Bool { true }
    package override func accessibilityRole() -> NSAccessibility.Role? { .textArea }
    package override func accessibilityRoleDescription() -> String? { "terminal" }
    package override func accessibilityLabel() -> String? { TerminalAccessibility.label(title: Self.accessibilityTitle(self)) }
    package override func accessibilityValue() -> Any? { spokenText ?? "" }
    package override func accessibilityNumberOfCharacters() -> Int { ((spokenText ?? "") as NSString).length }
    package override func accessibilitySelectedText() -> String? { spokenSelection ?? "" }
    package override func accessibilitySelectedTextRange() -> NSRange {
        TerminalAccessibility.selectedRange(spokenSelection, in: spokenText ?? "")
    }
    package override func accessibilityVisibleCharacterRange() -> NSRange {
        NSRange(location: 0, length: accessibilityNumberOfCharacters())
    }
    package override func accessibilityString(for range: NSRange) -> String? {
        let text = (spokenText ?? "") as NSString
        guard range.location >= 0, NSMaxRange(range) <= text.length else { return nil }
        return text.substring(with: range)
    }
    package override func accessibilityLine(for index: Int) -> Int {
        let text = (spokenText ?? "") as NSString
        let upTo = min(max(index, 0), text.length)
        return text.substring(to: upTo).filter { $0 == "\n" }.count
    }
    package override func accessibilityRange(forLine line: Int) -> NSRange {
        let text = (spokenText ?? "") as NSString
        var location = 0
        var row = 0
        while row < line, location < text.length {
            let found = text.range(of: "\n", range: NSRange(location: location, length: text.length - location))
            guard found.location != NSNotFound else { return NSRange(location: text.length, length: 0) }
            location = NSMaxRange(found)
            row += 1
        }
        return text.lineRange(for: NSRange(location: min(location, text.length), length: 0))
    }

    /// Everything the pane holds: scrollback and screen.
    package var scrollbackText: String? { text(of: GHOSTTY_POINT_SCREEN) }

    /// Set only inside `styledScrollbackText`: the file Ghostty asks to
    /// open is caught here instead (GhosttyRuntime, OPEN_URL).
    package var catchesScreenFile = false
    package var caughtScreenFile: String?

    /// Everything the pane holds, with its colours: SGR and hyperlinks as
    /// Ghostty's own formatter writes them (`write_screen_file:open,vt` —
    /// libghostty 1.4 reads no styled text any other way). Ghostty writes
    /// a 0600 file in a folder of its own under the temporary directory and
    /// asks to open it, synchronously inside the call: the request is
    /// caught, the file read and deleted with its folder. Nil when nothing
    /// came (an empty screen) — the plain text is the fallback.
    package var styledScrollbackText: String? {
        guard surface != nil else { return nil }
        catchesScreenFile = true
        caughtScreenFile = nil
        perform(binding: "write_screen_file:open,vt")
        catchesScreenFile = false
        guard let path = caughtScreenFile else { return nil }
        caughtScreenFile = nil
        let file = URL(fileURLWithPath: path)
        defer { Self.removeScreenFile(file) }
        guard let data = try? Data(contentsOf: file) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    /// Deletes Ghostty's dump and the folder it made for it — only that
    /// shape (`<temporary>/<folder>/screen.txt`), and the folder only if
    /// nothing else is in it.
    private static func removeScreenFile(_ file: URL) {
        guard file.lastPathComponent == "screen.txt" else { return }
        try? FileManager.default.removeItem(at: file)
        let folder = file.deletingLastPathComponent()
        guard folder.pathComponents.count > 2 else { return }
        _ = folder.withUnsafeFileSystemRepresentation { $0.map { rmdir($0) } }
    }

    private func text(of region: ghostty_point_tag_e) -> String? {
        guard let surface else { return nil }
        let selection = ghostty_selection_s(
            top_left: ghostty_point_s(tag: region, coord: GHOSTTY_POINT_COORD_TOP_LEFT, x: 0, y: 0),
            bottom_right: ghostty_point_s(tag: region, coord: GHOSTTY_POINT_COORD_BOTTOM_RIGHT, x: 0, y: 0),
            rectangle: false)
        var text = ghostty_text_s()
        guard ghostty_surface_read_text(surface, selection, &text) else { return nil }
        defer { ghostty_surface_free_text(surface, &text) }
        guard let bytes = text.text else { return "" }
        return String(decoding: UnsafeRawBufferPointer(start: bytes, count: Int(text.text_len)), as: UTF8.self)
    }

    // There is no reading an arbitrary row range: `ghostty_selection_s`
    // takes exact points, and libghostty clamps their y to the *active*
    // screen's height before resolving them (`embedded.zig`,
    // `Point.pin`) — so a scrollback row simply cannot be addressed, and
    // asking for rows 27…130 of a 27-row screen reads one row twice.
    // Whole regions are still readable (`scrollbackText`), which is how a
    // command's output is found: by its own prompt line.

    /// What is selected right now, or nil if nothing is. The selection
    /// lives in libghostty — Overterm never had a reason to read it before
    /// (copy goes through Ghostty's own binding).
    package var selectionText: String? { selection?.text }

    /// What is selected, and where its top-left corner is in this view.
    ///
    /// The position is the one thing libghostty does give a rectangle for
    /// (`ghostty_text_s.tl_px_x/y`), and only while the selection is on
    /// screen — scrolled out of view it reports (-1, -1), and then there
    /// is nowhere to put a toolbar.
    package var selection: (text: String, origin: CGPoint)? {
        if let copyMode { return copyMode.selection }
        guard let surface, ghostty_surface_has_selection(surface) else { return nil }
        var text = ghostty_text_s()
        guard ghostty_surface_read_selection(surface, &text) else { return nil }
        defer { ghostty_surface_free_text(surface, &text) }
        guard let bytes = text.text, text.text_len > 0 else { return nil }
        let string = String(decoding: UnsafeRawBufferPointer(start: bytes, count: Int(text.text_len)), as: UTF8.self)
        guard text.tl_px_x >= 0, text.tl_px_y >= 0 else { return (string, .zero) }
        let scale = window?.backingScaleFactor ?? 2
        return (string, CGPoint(x: text.tl_px_x / scale, y: text.tl_px_y / scale))
    }

    /// Called when a drag or a click may have changed the selection.
    package var onSelectionChanged: (() -> Void)?

    package var hasSelection: Bool {
        if let copyMode { return copyMode.selection != nil }
        guard let surface else { return false }
        return ghostty_surface_has_selection(surface)
    }

    /// One cell, in points. Everything that draws *over* the grid — a block's
    /// frame, the scroll map's marks — turns a row number into a y with it.
    package var cellSize: CGSize {
        guard let surface else { return .zero }
        let size = ghostty_surface_size(surface)
        let scale = window?.backingScaleFactor ?? 2
        return CGSize(width: CGFloat(size.cell_width_px) / scale, height: CGFloat(size.cell_height_px) / scale)
    }

    /// How many rows fit on screen, which is what the viewport's height is
    /// measured in.
    package var rowCount: Int {
        guard let surface else { return 0 }
        return Int(ghostty_surface_size(surface).rows)
    }

    // MARK: Clipboard

    /// Files paste as their paths, which is what an agent prompt wants when
    /// you paste a screenshot in — quoted as a drop's are: a file named
    /// `x;$(…)` must not become a command once Return is pressed.
    package nonisolated static func pastedPaths(_ urls: [URL]) -> String {
        urls.map { ShellPaths.shellQuoted($0.path) }.joined(separator: " ")
    }

    /// A read libghostty asks for: the text (`text/plain` — files as their
    /// paths), when it asked for that; a listing of what there is, when it
    /// asked for one. Overterm serves text alone.
    package func readClipboard(_ location: ghostty_clipboard_e, state: UnsafeMutableRawPointer?, mimes: [String], list: Bool) -> ghostty_clipboard_read_result_e {
        guard let surface, let pasteboard = GhosttyRuntime.pasteboard(location) else { return GHOSTTY_CLIPBOARD_READ_UNSUPPORTED }
        var string: String?
        if let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty {
            string = Self.pastedPaths(urls)
        } else {
            string = pasteboard.string(forType: .string)
        }
        let served = mimes.contains("text/plain") ? string : nil
        guard served != nil || list else { return GHOSTTY_CLIPBOARD_READ_UNAVAILABLE }
        GhosttyRuntime.complete(surface, text: served, state: state, confirmed: false, list: list && string != nil)
        return GHOSTTY_CLIPBOARD_READ_STARTED
    }
}

// MARK: - NSTextInputClient

extension TerminalView: @preconcurrency NSTextInputClient {
    package func hasMarkedText() -> Bool { markedText.length > 0 }

    package func markedRange() -> NSRange {
        markedText.length > 0 ? NSRange(location: 0, length: markedText.length) : NSRange()
    }

    package func selectedRange() -> NSRange { NSRange() }

    package func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        switch string {
        case let v as NSAttributedString: markedText = NSMutableAttributedString(attributedString: v)
        case let v as String: markedText = NSMutableAttributedString(string: v)
        default: return
        }
        // Outside keyDown (e.g. a layout switch mid-composition), push now.
        if keyTextAccumulator == nil { syncPreedit() }
    }

    package func unmarkText() {
        guard markedText.length > 0 else { return }
        markedText.mutableString.setString("")
        syncPreedit()
    }

    package func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }

    package func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? { nil }

    package func characterIndex(for point: NSPoint) -> Int { 0 }

    /// Where the IME candidate window goes: at the terminal cursor.
    package func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        guard let surface else { return .zero }
        var x = 0.0, y = 0.0, width = 0.0, height = 0.0
        ghostty_surface_ime_point(surface, &x, &y, &width, &height)
        let viewRect = NSRect(x: x, y: frame.height - y, width: width, height: height)
        let windowRect = convert(viewRect, to: nil)
        return window?.convertToScreen(windowRect) ?? windowRect
    }

    package func insertText(_ string: Any, replacementRange: NSRange) {
        guard NSApp.currentEvent != nil, let surface else { return }
        let chars: String
        switch string {
        case let v as NSAttributedString: chars = v.string
        case let v as String: chars = v
        default: return
        }
        if keyTextAccumulator == nil, let copyMode { return copyMode.typed(chars) }
        // Dictation, the emoji picker: typing all the same.
        if !lockPassing, keyTextAccumulator == nil, refusesInput(.key) { return }
        unmarkText()
        if keyTextAccumulator != nil {
            keyTextAccumulator?.append(chars)
            return
        }
        untyped?.typed = true
        chars.withCString { ptr in
            ghostty_surface_text(surface, ptr, UInt(chars.utf8.count))
        }
        onTextSent?(chars)
    }

    /// Swallows AppKit's default selectors (no beep). If the event was a
    /// command/control key AppKit bounced back from performKeyEquivalent,
    /// re-dispatch it so keyDown encodes it for the terminal.
    package override func doCommand(by selector: Selector) {
        if let last = lastPerformKeyEvent, let current = NSApp.currentEvent, last == current.timestamp {
            NSApp.sendEvent(current)
        }
    }
}

// MARK: - Dropping files and text (NSDraggingDestination)

extension TerminalView {
    /// A drag comes over the pane: highlight it, saying what a drop does —
    /// and look at what runs here, which decides that.
    package override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        // Said as it hovers, so the drop isn't let go of for nothing.
        if inputLocked {
            onLockedInput?(.drop)
            return []
        }
        guard let payload = TerminalDrop.payload(from: sender.draggingPasteboard) else { return [] }
        dropPayload = payload
        showDropHighlight()
        lookAtProgram { [weak self] program in
            guard let self, self.dropPayload != nil else { return }
            self.dropProgram = program
            self.updateDropHighlight()
        }
        return Self.dropOperation(sender)
    }

    /// ⌥ may have been pressed or let go.
    package override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard dropPayload != nil else { return [] }
        updateDropHighlight()
        return Self.dropOperation(sender)
    }

    /// A drop only reads the drag: a copy, where the source allows one.
    private static func dropOperation(_ sender: NSDraggingInfo) -> NSDragOperation {
        let allowed = sender.draggingSourceOperationMask
        return [NSDragOperation.copy, .generic, .link].first { allowed.contains($0) } ?? .copy
    }

    package override func draggingExited(_ sender: NSDraggingInfo?) {
        endDropHover()
    }

    package override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        dropPayload != nil
    }

    /// Types the drop's references in, with the keyboard in this pane.
    /// Promised files are written into a drops folder first.
    package override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let plain = Self.dropModifierFlags().contains(.option)
        endDropHover()
        if refusesInput(.drop) { return false }
        guard surface != nil, let payload = TerminalDrop.payload(from: sender.draggingPasteboard) else { return false }
        leaveCopyMode()
        window?.makeFirstResponder(self)
        switch payload {
        case .items(let items):
            insertDrop(items, plainPaths: plain, at: reserveDrop())
        case .promises(let promises):
            guard let folder = try? TerminalDrop.newDropFolder() else { return false }
            let place = reserveDrop()
            TerminalDrop.receive(promises, into: folder) { [weak self] files in
                self?.insertDrop(files.map { .file($0, isDirectory: false) }, plainPaths: plain, at: place)
            }
        }
        return true
    }

    package override func concludeDragOperation(_ sender: NSDraggingInfo?) {
        endDropHover()
    }

    package override func draggingEnded(_ sender: NSDraggingInfo) {
        endDropHover()
    }

    /// What runs in the pane now: its terminal's foreground group read
    /// here, from the surface; its processes looked up in the census off
    /// the main thread (`TerminalDrop.program`), the answer back on it.
    package func lookAtProgram(_ done: @escaping @MainActor (TerminalDrop.Program) -> Void) {
        let pane = processTag
        let foreground = surface.flatMap { ImagePaste.foregroundGroup(of: $0) }
        // A pane just made is in the context the lookup reads, and one not
        // paired yet is paired from the lookup's snapshot and looked at
        // again (`PaneAgent.pairing`).
        Task { @MainActor in
            done(
                await PaneAgent.pairing(census: .app) {
                    TerminalDrop.programAndSnapshot(pane: pane, foreground: foreground)
                })
        }
    }

    /// Files are written for what runs here, looked at afresh; text and ⌥
    /// need no look.
    private func insertDrop(_ items: [TerminalDrop.Item], plainPaths: Bool, at place: Int) {
        let files = items.contains { if case .file = $0 { true } else { false } }
        guard files, !plainPaths else { return fillDrop(place, TerminalDrop.insertion(items, for: .other, plainPaths: plainPaths)) }
        lookAtProgram { [weak self] program in
            guard let self else { return }
            // Where Claude works, else where the shell last said it is.
            let seen = program == .claude(directory: nil) ? .claude(directory: self.workingDirectory) : program
            self.fillDrop(place, TerminalDrop.insertion(items, for: seen))
        }
    }

    /// Holds a drop's place in the order drops came.
    private func reserveDrop() -> Int {
        lastDropID += 1
        pendingDrops.append((lastDropID, nil))
        return lastDropID
    }

    /// A drop's text is ready: types in every ready one at the front.
    private func fillDrop(_ place: Int, _ text: String) {
        guard let index = pendingDrops.firstIndex(where: { $0.id == place }) else { return }
        pendingDrops[index].text = text
        while let first = pendingDrops.first, let text = first.text {
            pendingDrops.removeFirst()
            if !text.isEmpty { insertText(text) }
        }
    }

    private func showDropHighlight() {
        guard let superview else { return }
        let highlight = dropHighlight ?? DropHighlightView()
        highlight.frame = frame
        // Above the dims of a split's other panes too.
        superview.addSubview(highlight, positioned: .above, relativeTo: nil)
        dropHighlight = highlight
        updateDropHighlight()
    }

    private func updateDropHighlight() {
        guard let dropPayload, let dropHighlight else { return }
        dropHighlight.text = TerminalDrop.label(
            TerminalDrop.labelItems(dropPayload), for: dropProgram, plainPaths: Self.dropModifierFlags().contains(.option))
    }

    private func endDropHover() {
        dropPayload = nil
        dropHighlight?.removeFromSuperview()
        dropHighlight = nil
    }
}

// MARK: The pane's pty (docs/design/activity/analysis.md, 7.10)

extension TerminalView {
    /// `ghostty_surface_tty_name` into `terminalDevice`, once its `login`
    /// is paired. Not sooner: libghostty opens the pty on the surface's IO
    /// thread, which it starts as the surface is made, and right after
    /// `ghostty_surface_new` the name wasn't there yet (none of the
    /// `splits` scenario's panes had one) — a read racing that thread's
    /// write. The `login` is forked after the pty is open, and a pty's name
    /// doesn't change while it lives — but a pairing is by order, so two
    /// surfaces made together (a restored split) may pair one with the
    /// other's `login` before its own pty is open: an empty name is asked
    /// again at the next build, bounded, never given up at once — the tty
    /// is what shows such a pairing wrong.
    package func readTerminalDeviceOncePaired() {
        guard terminalDevice == nil, terminalDeviceAsks < Self.terminalDeviceAttempts, let surface else { return }
        terminalDeviceAsks += 1
        terminalDevice = Self.name(ofTerminalOf: surface).flatMap(Self.device)
    }

    /// Its pty's path; nil until its IO thread has opened it.
    package var terminalName: String? { surface.flatMap(Self.name) }

    private static func name(ofTerminalOf surface: ghostty_surface_t) -> String? {
        let name = ghostty_surface_tty_name(surface)
        // Allocated by libghostty, freed by it; an empty one holds nothing.
        defer { ghostty_string_free(name) }
        guard let pointer = name.ptr, name.len > 0 else { return nil }
        return String(decoding: UnsafeRawBufferPointer(start: pointer, count: Int(name.len)), as: UTF8.self)
    }

    /// A terminal's device from its path: `st_rdev` of a character device
    /// under `/dev`, what `KERN_PROC_ALL` says as `e_tdev`; nil for
    /// anything else.
    package nonisolated static func device(ofTerminal path: String) -> dev_t? {
        guard path.hasPrefix("/dev/"), !path.split(separator: "/").contains("..") else { return nil }
        var info = stat()
        guard stat(path, &info) == 0, info.st_mode & S_IFMT == S_IFCHR else { return nil }
        return info.st_rdev
    }
}
