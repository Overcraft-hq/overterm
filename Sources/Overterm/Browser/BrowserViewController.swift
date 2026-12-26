import AppKit
import Combine
import GhosttyKit
import WebKit

/// The browser column beside the terminal: the selected terminal tab's
/// browser — toolbar, its pages' tab strip, the page, and its console
/// underneath. Each terminal tab has its own BrowserWorkspace; this shows
/// whichever tab is selected.
@MainActor
package final class BrowserViewController: NSViewController, NSSearchFieldDelegate, NSTextViewDelegate {
    package var onClose: (() -> Void)?
    package var onToggleZoom: (() -> Void)?
    /// ⋯ ▸ Browser Opens: `browser.opensIn` set, this browser moved to it (`BrowserOpening.choose`).
    package var onChooseSize: ((BrowserOpening.Size) -> Void)?
    /// A new-page view's button opened its address in this page: the size
    /// asked for — its menu's Open Full Size or Open Beside —, or nil for
    /// `browser.opensIn`'s; `true`, ⌥ held — the other size (`BrowserOpening`).
    package var onStartItemOpened: ((BrowserOpening.Size?, Bool) -> Void)?
    /// The column wide (`ZoomedColumn.browser`), for an inspector that has
    /// no room in it (`BrowserInspectorPlace`).
    package var onWiden: (() -> Void)?
    /// "Ask an Agent About This Page".
    package var onAskAgent: ((BrowserSession) -> Void)?
    package var onOpenExternally: ((URL) -> Void)?
    /// A console stack frame's link (Stage 8 (a)): the window follows it
    /// to the checkout's file, or the Web Inspector.
    package var onOpenFrame: ((BrowserSession, BrowserSourceLink.Frame) -> Void)?
    /// Ask Why (Stage 8 (c)): the page's errors and failed requests, one
    /// of them first, to the tab's agent.
    package var onAskWhy: ((BrowserSession, BrowserAgentBrief.Focus?) -> Void)?
    /// Device Mode's Capture All Sizes for the page showing (BROW-N4).
    package var onCaptureSizes: ((BrowserSession) -> Void)?
    /// Open in API Client (Stage 8 (b)): a request, with its credentials or not.
    package var onOpenRequestInAPI: ((BrowserSession, BrowserNetworkLog.Request, Bool) -> Void)?
    /// "Clear All Browser Data…": the window asks first, then clears.
    package var onClearAllData: (() -> Void)?
    /// The site menu's Site Settings…: Settings ▸ Browser, at Site Permissions.
    package var onOpenSiteSettings: (() -> Void)?
    /// Browser Stage 5: the verb that moves a page to the other place —
    /// the column's to the Browser Page, the Browser Page's into the tab —
    /// in words that say what it means for the tab's agents; nil when the
    /// page can't move. The window decides; this only offers it.
    package var moveVerb: ((BrowserSession) -> String?)?
    package var onMovePage: ((BrowserSession) -> Void)?
    /// BROW-N8, Keep While Switching Tabs: whether `page` is kept, nil where
    /// it can't be (the Browser Page's pages are the window's already).
    package var keepState: ((BrowserSession) -> Bool?)?
    package var onToggleKeep: ((BrowserSession) -> Void)?
    /// Move to Tab ▸: the window's other terminal tabs, each by its title;
    /// nil where a page can't go to one.
    package var moveTargets: ((BrowserSession) -> [(id: UUID, title: String)]?)?
    package var onMoveToTab: ((BrowserSession, UUID) -> Void)?
    /// The selected tab's browser, made if it has none (the empty state's
    /// buttons, the address bar, ⌘T).
    package var makeWorkspace: (() -> BrowserWorkspace?)?
    /// Whether a tab's agents can reach `page` (its ✦): the Agent tab and
    /// its count show only then. Nil: every page but a kept one.
    package var agentsReach: ((BrowserSession) -> Bool)?

    /// Shown full size (browser UX): a page made here starts as
    /// `browser.newPageAccess` says of one opened full size.
    package var opensFullSize = false {
        didSet {
            zoomButton.toolTip = Self.zoomHelp(full: opensFullSize)
            if opensFullSize != oldValue { applyTabRow() }
        }
    }
    /// The rail's Browser panel is on screen (daily driver): with
    /// `browser.tabLayout` on the sidebar its vertical tabs have the pages,
    /// and full size the row shows only the address.
    package var tabsPanelOnScreen = false {
        didSet { if tabsPanelOnScreen != oldValue { applyTabRow() } }
    }

    /// Whether agents can reach the page showing.
    package var pageAgentsReach: Bool {
        guard let session else { return false }
        return agentsReach?(session) ?? !session.isKept
    }

    package let chrome: ChromeTheme
    package let theme: EditorTheme
    package private(set) var workspace: BrowserWorkspace?
    /// The page showing: the workspace's active one.
    package private(set) var session: BrowserSession?
    private var observers: Set<AnyCancellable> = []
    private var workspaceObserver: AnyCancellable?
    private var ports: [ListeningPort] = []
    package private(set) lazy var strip = BrowserTabStrip(theme: theme, chrome: chrome)
    /// The newest download, under the page (`BrowserDownloads`).
    package private(set) lazy var downloadBar = BrowserDownloadBar(theme: theme, chrome: chrome)

    private let back = NSButton()
    private let forward = NSButton()
    private let reload = NSButton()
    package private(set) var cameraButton = NSButton()
    /// The toolbar's buttons the person may show or leave in a menu
    /// (`BrowserToolbar`, `browser.toolbarOrder`).
    private let askButton = NSButton()
    private let inspectButton = NSButton()
    private let siteDataButton = NSButton()
    private let externalButton = NSButton()
    private let closeButton = NSButton()
    /// ✦▾: what an agent is handed — the page, an element, its errors.
    package private(set) var agentMenuButton = NSButton()
    /// ⋯: Develop — View ▸ Develop's items, Site Data, Open in Your Browser.
    package private(set) var developMenuButton = NSButton()
    /// Whether the row ends with ×: the full size has none — its chip in the
    /// window's strip, and its key, close it.
    package var showsClose = true {
        didSet { closeButton.isHidden = !showsClose }
    }
    /// The row's end: the buttons shown, in the person's order, then the menus.
    private let trailing = NSStackView()
    private var settingsWatch: AnyCancellable?
    /// View ▸ Develop's items, made fresh for ⋯ (the window's; nil in a unit test).
    package var developMenu: (() -> NSMenu?)?
    package private(set) var address = NSTextField()
    /// The site's icon at the field's start (daily driver): its menu —
    /// connection, permissions, Shields, zoom, site data (`siteMenu`).
    package private(set) var siteButton = NSButton()
    private let progress = NSView()
    private var progressWidth: NSLayoutConstraint!
    /// Browser UX stage 3: the band over (or under) the page while an agent
    /// drives it, with Take Over / Give Back and Stop.
    package private(set) lazy var drivingBand = BrowserBackground(color: chrome.stripNS.blended(withFraction: 0.18, of: theme.info) ?? chrome.stripNS)
    private let drivingLabel = NSTextField(labelWithString: "")
    package private(set) var takeOverButton = NSButton(title: "Take Over", target: nil, action: nil)
    package private(set) var stopAgentButton = NSButton(title: "Stop", target: nil, action: nil)
    private var drivingHeight: NSLayoutConstraint!
    private var bandAbove: [NSLayoutConstraint] = []
    private var bandBelow: [NSLayoutConstraint] = []
    /// Browser UX stage 4: the pages folded into one button (`N ▾`).
    package private(set) var pagesButton = NSButton()
    /// How the pages' tabs are laid out now (`BrowserTabRow`).
    package private(set) var tabLayout: BrowserTabRow.Layout = .separate
    private var tabSeparate: [NSLayoutConstraint] = []
    private var tabInline: [NSLayoutConstraint] = []
    private var tabFolded: [NSLayoutConstraint] = []
    /// The status line under the page and its parts' stack.
    private var statusBar: BrowserBackground?
    private let statusParts = NSStackView()
    private var statusHeight: NSLayoutConstraint!
    /// The status line's own button: the drawer open on its default tab, or shut.
    package private(set) var drawerButton = NSButton()
    /// What the page has to say, as the status line reads it.
    package private(set) var statusFacts = BrowserStatusLine.Facts()
    /// The address field's end: at the row's buttons.
    private var fieldTrailing: NSLayoutConstraint!
    /// The address's well — the address, ↻, the zoom level, the progress —
    /// in the toolbar, or compact the page showing's tab in the strip.
    private lazy var addressBox = BrowserBackground(color: EditorPicker.surface(theme), radius: 6)
    private lazy var toolbarRow = BrowserBackground(color: chrome.stripNS)
    /// Compact (browser UX): the address at rest — its site's mark and
    /// domain, centred; a click (or ⌘L) makes it the address to edit.
    package private(set) lazy var addressRest = BrowserAddressRest(theme: theme)
    /// Compact: the page showing's ✦ / 🔒 at the address's start.
    package private(set) var activeAccess = NSButton()
    /// Compact: the page showing's profile colour along the address's foot.
    private let activeProfileMark = NSView()
    private var fieldInRow: [NSLayoutConstraint] = []
    private var tabCompact: [NSLayoutConstraint] = []
    private var tabAddressOnly: [NSLayoutConstraint] = []
    private var addressAfterEdge: NSLayoutConstraint!
    private var addressAfterAccess: NSLayoutConstraint!
    /// The site button in the field: after its edge or the ✦ / 🔒, the address after it.
    private var siteAfterEdge: NSLayoutConstraint!
    private var siteAfterAccess: NSLayoutConstraint!
    private var addressAfterSite: NSLayoutConstraint!
    private var siteCentred: NSLayoutConstraint!
    /// The tabs in the sidebar: the address this wide at most.
    package static let addressOnlyWidth: CGFloat = 640
    /// The one row of chrome's height (browser UX: 34 pt, was 38).
    package static let toolbarHeight: CGFloat = 34
    private let page = NSView()
    /// A line said over the page's foot for a while: why a link went to
    /// the Web Inspector rather than the editor.
    private let noteBox = BrowserBackground(color: .clear, radius: 6)
    private let noteLabel = NSTextField(wrappingLabelWithString: "")
    /// The page's web view sits in this frame-based view, named to WebKit as
    /// the inspector's attachment view: a docked inspector is put beside it
    /// in `page` and it is resized — the browser's Auto Layout never sees
    /// either (Spike P1).
    package let pageContainer = BrowserPageContainer()
    /// Device Mode's bar over the page, while the page has it on.
    package private(set) lazy var deviceBar = BrowserDeviceBar(text: theme.text, background: chrome.stripNS)
    private var deviceHeight: NSLayoutConstraint!
    /// The toolbar's Device Mode, lit while the page has it on.
    package private(set) var deviceButton = NSButton()
    /// The toolbar's element picker, lit while the page is in pick mode.
    package private(set) var pickButton = NSButton()
    /// Wide: the column fills the window (`setZoomed`).
    package private(set) var isZoomed = false
    /// What WebKit did at the last `show`, read from the container's frame.
    package private(set) var inspectorDocked: BrowserInspectorPlace.Docked?
    /// What the inspector's keys do once it is open: a key pressed with it
    /// shut opens it first, the column widened first when it must.
    private var pendingInspectorAction: ((BrowserInspector) -> Void)?
    private var inspectorSettle: Task<Void, Never>?
    private let empty = NSStackView()
    private let consoleButton = NSButton()
    /// The console strip's Ask Why, while the page has an error or a failed request.
    package private(set) var askWhyButton = NSButton()
    /// The console area's Network tab (Stage 6): its button beside the
    /// console's, the failed requests counted on it.
    private let networkButton = NSButton()
    package private(set) lazy var networkPanel = BrowserNetworkPanel(theme: theme)
    /// Whether the console area shows the Network tab rather than the console.
    package private(set) var showsNetwork = false
    /// The console area's Storage tab (BROW-N7): the showing page's
    /// cookies and storage, read only while it is the tab shown.
    private let storageButton = NSButton()
    package private(set) lazy var siteDataPanel = BrowserSiteDataPanel(theme: theme)
    package private(set) var showsStorage = false
    /// How many times the page's cookies and storage were read — the scenario's.
    package private(set) var siteDataReads = 0
    private var siteDataRead = 0
    private var siteDataObserver: AnyCancellable?
    private let consoleClear = NSButton()
    /// The console area's Agent tab (BROW-N5): what agents did on the
    /// showing page, `BrowserSession.agentActions`.
    private let agentButton = NSButton()
    package private(set) lazy var agentActionsPanel = BrowserAgentActionsPanel(theme: theme)
    package private(set) var showsAgent = false
    private let consolePanel = NSScrollView()
    private let consoleText = NSTextView()
    private var consoleHeight: NSLayoutConstraint!
    /// The console's chips and filter (BROW-U6), and what of the page's
    /// log is in its text: each line's entry id and length, in order.
    package private(set) var consoleFilter = BrowserConsoleFilter()
    private var shownConsole: [(id: Int, length: Int)] = []
    private var consoleSession: ObjectIdentifier?
    private let consoleControls = NSStackView()
    private var levelChips: [BrowserConsoleFilter.Level: NSButton] = [:]
    private let consoleFilterField = NSSearchField()
    private let preserveLog = NSButton(checkboxWithTitle: "Preserve Log", target: nil, action: nil)
    private let consoleHandle = BrowserConsoleHandle()
    private var dragStartHeight: CGFloat = 0
    /// How tall the console opens: as it was last dragged.
    package private(set) var openConsoleHeight: CGFloat = {
        let kept = AppEnvironment.defaults.double(forKey: BrowserViewController.consoleHeightKey)
        return kept >= 60 ? CGFloat(kept) : 160
    }()
    package nonisolated static let consoleHeightKey = "browser.consoleHeight"
    package private(set) var isConsoleOpen = false
    package private(set) var zoomButton = NSButton()
    /// The toolbar's Move (browser Stage 5), shown while the page can move.
    package private(set) var moveButton = NSButton()
    /// Find in the page (BROW-U12): ⌘F shows it, ⌘G ⇧⌘G go on, Esc hides.
    private let findBar = BrowserBackground(color: .clear)
    package private(set) var findField = NSSearchField()
    private let findStatus = NSTextField(labelWithString: "")
    private var findHeight: NSLayoutConstraint!
    package var isFindShown: Bool { (findHeight?.constant ?? 0) > 0 }
    /// Whether the last search found the text — the scenario's.
    package private(set) var lastFindMatched: Bool?
    /// The page's zoom when it isn't 100% (BROW-U12): pressed, back to 100%.
    private let zoomLevel = NSButton()
    /// The web extensions' buttons, between the address and the camera (Stage 10).
    package private(set) lazy var extensionBar = BrowserExtensionBar(tint: theme.text)
    /// Saved passwords: the address field's key and the save bar (R3).
    package private(set) lazy var loginControls = BrowserLoginControls(
        text: theme.text, background: chrome.stripNS.blended(withFraction: 0.12, of: theme.info) ?? chrome.stripNS)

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
        root.onKeyEquivalent = { [weak self] event in self?.handleKey(event) ?? false }
        strip.onSelect = { [weak self] in self?.workspace?.select($0) }
        strip.onClose = { [weak self] in self?.closePage($0) }
        strip.onNew = { [weak self] in self?.newPage() }
        strip.onMenu = { [weak self] in self?.tabMenu(for: $0) }
        // The page's ✦ / 🔒 (browser UX): its lock switched.
        strip.onToggleAccess = { [weak self] index in
            guard let self, let workspace = self.workspace, workspace.pages.indices.contains(index), self.keepState?(workspace.pages[index]) != nil else {
                return NSSound.beep()
            }
            self.onToggleKeep?(workspace.pages[index])
        }
        strip.onRename = { [weak self] index in
            guard let self, let workspace = self.workspace, workspace.pages.indices.contains(index) else { return }
            self.rename(workspace.pages[index])
        }
        let toolbar = toolbarRow
        let text = theme.text

        func button(_ button: NSButton, _ symbol: String, _ tip: String, _ action: Selector, id: String) {
            EditorHeaderView.style(button, symbol, tip: tip, color: text, target: self, action: action, size: 12)
            button.identifier = NSUserInterfaceItemIdentifier(id)
        }
        button(back, "chevron.left", "Back", #selector(goBack), id: "browserBack")
        button(forward, "chevron.right", "Forward", #selector(goForward), id: "browserForward")
        button(reload, "arrow.clockwise", "Reload", #selector(reloadOrStop), id: "browserReload")
        button(
            cameraButton, "camera", "Take a Screenshot — secrets boxed out; ⌥-click for the page unmasked. Copied, and kept to drag out", #selector(takeScreenshot as () -> Void),
            id: "browserScreenshot")
        let ask = askButton
        button(ask, "sparkles", "Ask an Agent About This Page", #selector(askAgent), id: "browserAskAgent")
        button(
            pickButton, "scope", KeyHints.help("Pick an Element — click one on the page to ask an agent about it; Esc cancels", command: "browser.pickElement"),
            #selector(toggleElementPick), id: "browserPickElement")
        let inspect = inspectButton
        button(inspect, "hammer", KeyHints.help("Web Inspector", command: "browser.inspector"), #selector(toggleInspector), id: "browserInspector")
        button(
            deviceButton, "iphone", KeyHints.help("Device Mode — the page at a phone's or tablet's size", command: "browser.deviceMode"),
            #selector(toggleDeviceMode), id: "browserDeviceMode")
        let siteData = siteDataButton
        button(siteData, "eraser", "Site Data", #selector(showSiteDataMenu(_:)), id: "browserSiteData")
        let external = externalButton
        button(external, "safari", "Open in Your Browser", #selector(openExternally), id: "browserExternal")
        button(moveButton, "rectangle.2.swap", "Move Page", #selector(movePagePressed), id: "browserMovePage")
        moveButton.isHidden = true
        button(zoomButton, "arrow.up.left.and.arrow.down.right", Self.zoomHelp(full: false), #selector(toggleZoom), id: "browserZoom")
        let close = closeButton
        button(close, "xmark", "Close Browser", #selector(closeBrowser), id: "closeBrowser")
        button(agentMenuButton, "sparkles", "Ask an Agent — about this page, an element you pick, its errors", #selector(showAgentMenu(_:)), id: "browserAgentMenu")
        agentMenuButton.setAccessibilityLabel("Agent menu")
        pagesButton.isBordered = false
        pagesButton.target = self
        pagesButton.action = #selector(showPagesMenu(_:))
        pagesButton.font = .monospacedDigitSystemFont(ofSize: 11, weight: .medium)
        pagesButton.contentTintColor = text
        pagesButton.identifier = NSUserInterfaceItemIdentifier("browserPagesMenu")
        pagesButton.toolTip = "The pages — this tab's and the window's"
        pagesButton.setContentHuggingPriority(.required, for: .horizontal)
        pagesButton.isHidden = true
        button(developMenuButton, "ellipsis.circle", "Develop — Web Inspector, Device Mode, site data and more", #selector(showDevelopMenu(_:)), id: "browserDevelopMenu")
        developMenuButton.setAccessibilityLabel("Develop menu")
        zoomLevel.isBordered = false
        zoomLevel.target = self
        zoomLevel.action = #selector(resetZoom)
        zoomLevel.identifier = NSUserInterfaceItemIdentifier("browserZoomLevel")
        zoomLevel.toolTip = "Actual Size — ⌘0"
        zoomLevel.isHidden = true
        zoomLevel.setContentHuggingPriority(.required, for: .horizontal)

        address.placeholderAttributedString = NSAttributedString(
            string: "Address — localhost:3000, a URL, or a search",
            attributes: [.foregroundColor: text.withAlphaComponent(0.4), .font: NSFont.systemFont(ofSize: 12)])
        address.font = .systemFont(ofSize: 12)
        address.textColor = text
        address.isBordered = false
        address.drawsBackground = false
        address.focusRingType = .none
        address.lineBreakMode = .byTruncatingTail
        address.cell?.isScrollable = true
        // A long address scrolls inside the field, never widening it (compact's tab least of all).
        address.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        address.delegate = self
        address.identifier = NSUserInterfaceItemIdentifier("browserAddress")
        let field = addressBox
        progress.wantsLayer = true
        progress.layer?.backgroundColor = theme.info.cgColor
        addressRest.onClick = { [weak self] in self?.focusAddress() }
        activeAccess.isBordered = false
        activeAccess.target = self
        activeAccess.action = #selector(activeAccessPressed)
        activeAccess.identifier = NSUserInterfaceItemIdentifier("browserActiveAccess")
        activeAccess.isHidden = true
        activeProfileMark.wantsLayer = true
        activeProfileMark.layer?.cornerRadius = 1
        activeProfileMark.isHidden = true
        activeProfileMark.setAccessibilityElement(false)
        // The site menu's button: at the field's start while editing, the
        // site's mark beside the domain at rest (`placeSiteButton`).
        siteButton.isBordered = false
        siteButton.imagePosition = .imageOnly
        siteButton.target = self
        siteButton.action = #selector(showSiteMenu(_:))
        siteButton.identifier = NSUserInterfaceItemIdentifier("browserSiteButton")
        siteButton.contentTintColor = text.withAlphaComponent(0.6)
        siteButton.translatesAutoresizingMaskIntoConstraints = false
        updateSiteButton(url: nil)
        // ↻ inside the field, as Safari has it.
        for view in [siteButton, address, addressRest, activeAccess, activeProfileMark, progress, zoomLevel, reload] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            field.addSubview(view)
        }

        trailing.orientation = .horizontal
        trailing.alignment = .centerY
        trailing.spacing = 2
        trailing.setHuggingPriority(.required, for: .horizontal)
        let views: [NSView] = [back, forward, field, trailing]
        for view in views {
            view.translatesAutoresizingMaskIntoConstraints = false
            toolbar.addSubview(view)
        }

        empty.orientation = .vertical
        empty.alignment = .centerX
        empty.spacing = 10

        consoleButton.isBordered = false
        consoleButton.target = self
        consoleButton.action = #selector(toggleConsole)
        consoleButton.identifier = NSUserInterfaceItemIdentifier("browserConsoleButton")
        networkButton.isBordered = false
        networkButton.target = self
        networkButton.action = #selector(toggleNetwork)
        networkButton.identifier = NSUserInterfaceItemIdentifier("browserNetworkButton")
        networkPanel.isHidden = true
        storageButton.isBordered = false
        storageButton.target = self
        storageButton.action = #selector(toggleStorage)
        storageButton.identifier = NSUserInterfaceItemIdentifier("browserStorageButton")
        storageButton.toolTip = "The page's cookies, localStorage and sessionStorage — values masked until shown"
        siteDataPanel.isHidden = true
        agentButton.isBordered = false
        agentButton.target = self
        agentButton.action = #selector(toggleAgentActions)
        agentButton.identifier = NSUserInterfaceItemIdentifier("browserAgentButton")
        agentButton.toolTip = "What agents did on this page: navigate, click, type, evaluate… — who asked, and whether it was done"
        agentActionsPanel.isHidden = true
        siteDataPanel.onRefresh = { [weak self] in self?.readSiteData() }
        siteDataPanel.onDelete = { [weak self] row in Task { await self?.deleteSiteData(row) } }
        siteDataPanel.onClear = { [weak self] in Task { await self?.clearShownSiteData() } }
        networkPanel.onClear = { [weak self] in self?.session?.network.clear() }
        networkPanel.onOpenInAPI = { [weak self] request, credentials in
            guard let self, let session = self.session, let open = self.onOpenRequestInAPI else { return }
            open(session, request, credentials)
        }
        networkPanel.onAskWhy = { [weak self] request in self?.askWhy(.request(request.id)) }
        askWhyButton.isBordered = false
        askWhyButton.target = self
        askWhyButton.action = #selector(askWhyPressed)
        askWhyButton.identifier = NSUserInterfaceItemIdentifier("browserAskWhy")
        askWhyButton.attributedTitle = NSAttributedString(
            string: "✦ Ask Why", attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: theme.text.withAlphaComponent(0.7)])
        askWhyButton.toolTip = "Ask Why: the page's errors and failed requests to the tab's agent, secrets masked"
        askWhyButton.setAccessibilityLabel("Ask Why")
        askWhyButton.isHidden = true
        let clear = consoleClear
        EditorHeaderView.style(clear, "trash", tip: "Clear the Console", color: text, target: self, action: #selector(clearConsole), size: 10)
        let strip = BrowserBackground(color: chrome.stripNS)
        statusBar = strip
        strip.identifier = NSUserInterfaceItemIdentifier("browserStatusLine")
        EditorHeaderView.style(drawerButton, "chevron.up", tip: "Show the drawer", color: text, target: self, action: #selector(toggleDrawer), size: 10)
        drawerButton.identifier = NSUserInterfaceItemIdentifier("browserDrawerButton")
        statusParts.orientation = .horizontal
        statusParts.alignment = .centerY
        statusParts.spacing = 14
        for level in BrowserConsoleFilter.Level.allCases {
            let chip = NSButton(title: level.rawValue, target: self, action: #selector(toggleLevel(_:)))
            chip.setButtonType(.pushOnPushOff)
            chip.bezelStyle = .recessed
            chip.controlSize = .mini
            chip.font = .systemFont(ofSize: 10)
            chip.state = .on
            chip.identifier = NSUserInterfaceItemIdentifier("browserConsoleLevel-\(level.rawValue)")
            chip.toolTip = "Show \(level.rawValue.lowercased())"
            levelChips[level] = chip
            consoleControls.addArrangedSubview(chip)
        }
        consoleFilterField.placeholderString = "Filter"
        consoleFilterField.controlSize = .mini
        consoleFilterField.font = .systemFont(ofSize: 10)
        consoleFilterField.delegate = self
        consoleFilterField.identifier = NSUserInterfaceItemIdentifier("browserConsoleFilter")
        consoleFilterField.setAccessibilityLabel("Filter the console")
        consoleFilterField.widthAnchor.constraint(equalToConstant: 120).isActive = true
        consoleControls.addArrangedSubview(consoleFilterField)
        preserveLog.target = self
        preserveLog.action = #selector(togglePreserveLog)
        preserveLog.controlSize = .mini
        preserveLog.font = .systemFont(ofSize: 10)
        preserveLog.state = BrowserSession.preservesLog ? .on : .off
        preserveLog.identifier = NSUserInterfaceItemIdentifier("browserConsolePreserve")
        preserveLog.toolTip = "Keep the log when the page goes somewhere else, a line between pages"
        consoleControls.addArrangedSubview(preserveLog)
        consoleControls.orientation = .horizontal
        consoleControls.spacing = 4
        consoleControls.isHidden = true
        consoleHandle.onStart = { [weak self] in
            guard let self else { return }
            self.dragStartHeight = self.consoleHeight.constant
        }
        consoleHandle.onDrag = { [weak self] dragged in self?.setConsoleHeight((self?.dragStartHeight ?? 0) + dragged) }
        consoleHandle.onEnd = { [weak self] in
            guard let self else { return }
            AppEnvironment.defaults.set(Double(self.openConsoleHeight), forKey: Self.consoleHeightKey)
        }
        consoleHandle.isHidden = true
        consoleHandle.setAccessibilityElement(false)
        // Titled from the start: untitled, AppKit's button said "Button".
        updateStorageButton()
        consoleClear.isHidden = true
        for view in [consoleButton, networkButton, storageButton, agentButton] { statusParts.addArrangedSubview(view) }
        for view in [statusParts, consoleControls, askWhyButton, clear, drawerButton] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            strip.addSubview(view)
        }
        consoleText.isEditable = false
        consoleText.delegate = self
        consoleText.linkTextAttributes = [.underlineStyle: NSUnderlineStyle.single.rawValue, .cursor: NSCursor.pointingHand]
        consoleText.drawsBackground = true
        consoleText.backgroundColor = theme.background
        consoleText.textContainerInset = NSSize(width: 8, height: 6)
        consoleText.isVerticallyResizable = true
        consoleText.autoresizingMask = [.width]
        consoleText.textContainer?.widthTracksTextView = true
        consolePanel.documentView = consoleText
        consolePanel.hasVerticalScroller = true
        consolePanel.autohidesScrollers = true
        consolePanel.drawsBackground = true
        consolePanel.backgroundColor = theme.background

        findField.placeholderString = "Find in Page"
        findField.font = .systemFont(ofSize: 12)
        findField.controlSize = .small
        findField.delegate = self
        findField.identifier = NSUserInterfaceItemIdentifier("browserFindField")
        findField.setAccessibilityLabel("Find in Page")
        findStatus.font = .systemFont(ofSize: 11)
        findStatus.textColor = text.withAlphaComponent(0.55)
        let previous = NSButton()
        EditorHeaderView.style(previous, "chevron.up", tip: "Previous — ⇧⌘G", color: text, target: self, action: #selector(findPrevious), size: 11)
        let next = NSButton()
        EditorHeaderView.style(next, "chevron.down", tip: "Next — ⌘G", color: text, target: self, action: #selector(findNext), size: 11)
        let done = NSButton(title: "Done", target: self, action: #selector(hideFind))
        done.controlSize = .small
        done.bezelStyle = .rounded
        done.identifier = NSUserInterfaceItemIdentifier("browserFindDone")
        findBar.wantsLayer = true
        findBar.layer?.backgroundColor = chrome.stripNS.cgColor
        for view in [findField, findStatus, previous, next, done] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            findBar.addSubview(view)
        }

        noteLabel.font = .systemFont(ofSize: 11)
        noteLabel.textColor = theme.text.withAlphaComponent(0.85)
        noteLabel.translatesAutoresizingMaskIntoConstraints = false
        noteLabel.setAccessibilityIdentifier("browserLinkNote")
        noteBox.wantsLayer = true
        noteBox.layer?.backgroundColor = EditorPicker.surface(theme).cgColor
        noteBox.layer?.cornerRadius = 6
        noteBox.addSubview(noteLabel)
        noteBox.isHidden = true
        deviceBar.onChange = { [weak self] mode in self?.session?.setDeviceMode(mode) }
        deviceBar.onClose = { [weak self] in self?.session?.setDeviceMode(nil) }
        deviceBar.onCapture = { [weak self] in
            guard let self, let session = self.session, let capture = self.onCaptureSizes else { return NSSound.beep() }
            capture(session)
        }
        deviceBar.isHidden = true
        drivingLabel.font = .systemFont(ofSize: 11.5)
        drivingLabel.textColor = theme.text.withAlphaComponent(0.9)
        drivingLabel.lineBreakMode = .byTruncatingTail
        drivingLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        drivingLabel.setAccessibilityIdentifier("browserDrivingWords")
        for (button, action, id) in [
            (takeOverButton, #selector(takeOverPressed), "browserTakeOver"), (stopAgentButton, #selector(stopAgentPressed), "browserStopAgent"),
        ] {
            button.target = self
            button.action = action
            button.bezelStyle = .rounded
            button.controlSize = .small
            button.font = .systemFont(ofSize: 11)
            button.identifier = NSUserInterfaceItemIdentifier(id)
            button.setContentHuggingPriority(.required, for: .horizontal)
        }
        takeOverButton.toolTip = "Hold the agent's next calls until you give the page back"
        stopAgentButton.toolTip = KeyHints.help("Stop the agent's calls on this page", command: "browser.stop")
        drivingBand.identifier = NSUserInterfaceItemIdentifier("browserDrivingBand")
        drivingBand.isHidden = true
        for view in [drivingLabel, takeOverButton, stopAgentButton] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            drivingBand.addSubview(view)
        }
        pageContainer.backdrop = chrome.stripNS.blended(withFraction: 0.35, of: .black) ?? chrome.stripNS
        pageContainer.onLayout = { [weak self] scale in self?.deviceBar.showScale(scale) }
        for view in [toolbar, self.strip, findBar, deviceBar, drivingBand, page, empty, consolePanel, networkPanel, siteDataPanel, agentActionsPanel, strip, consoleHandle, noteBox] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(view)
        }
        downloadBar.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(downloadBar)
        NSLayoutConstraint.activate(loginControls.install(in: field, before: zoomLevel, over: page, root: root))
        NSLayoutConstraint.activate([
            downloadBar.leadingAnchor.constraint(equalTo: page.leadingAnchor),
            downloadBar.trailingAnchor.constraint(equalTo: page.trailingAnchor),
            downloadBar.bottomAnchor.constraint(equalTo: page.bottomAnchor),
        ])
        progressWidth = progress.widthAnchor.constraint(equalToConstant: 0)
        consoleHeight = consolePanel.heightAnchor.constraint(equalToConstant: 0)
        findHeight = findBar.heightAnchor.constraint(equalToConstant: 0)
        deviceHeight = deviceBar.heightAnchor.constraint(equalToConstant: 0)
        drivingHeight = drivingBand.heightAnchor.constraint(equalToConstant: 0)
        bandAbove = [
            drivingBand.topAnchor.constraint(equalTo: deviceBar.bottomAnchor), page.topAnchor.constraint(equalTo: drivingBand.bottomAnchor),
            page.bottomAnchor.constraint(equalTo: consolePanel.topAnchor),
        ]
        bandBelow = [
            page.topAnchor.constraint(equalTo: deviceBar.bottomAnchor), drivingBand.topAnchor.constraint(equalTo: page.bottomAnchor),
            drivingBand.bottomAnchor.constraint(equalTo: consolePanel.topAnchor),
        ]
        findBar.isHidden = true
        fieldTrailing = field.trailingAnchor.constraint(equalTo: trailing.leadingAnchor, constant: -6)
        fieldInRow = [field.leadingAnchor.constraint(equalTo: forward.trailingAnchor, constant: 6), field.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor)]
        addressAfterEdge = address.leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: 8)
        addressAfterAccess = address.leadingAnchor.constraint(equalTo: activeAccess.trailingAnchor, constant: 4)
        siteAfterEdge = siteButton.leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: 3)
        siteAfterAccess = siteButton.leadingAnchor.constraint(equalTo: activeAccess.trailingAnchor, constant: 2)
        addressAfterSite = address.leadingAnchor.constraint(equalTo: siteButton.trailingAnchor, constant: 2)
        siteCentred = siteButton.centerYAnchor.constraint(equalTo: field.centerYAnchor)
        NSLayoutConstraint.activate([siteAfterEdge, addressAfterSite, siteCentred])
        // Compact: the pages fill the row between ‹ › and the buttons, the address one of them.
        tabCompact = [
            self.strip.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor),
            self.strip.leadingAnchor.constraint(equalTo: forward.trailingAnchor, constant: 4),
            self.strip.trailingAnchor.constraint(equalTo: trailing.leadingAnchor, constant: -4), findBar.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
        ]
        // The tabs in the sidebar: the address alone, centred, 640 pt at most.
        let centred = field.centerXAnchor.constraint(equalTo: toolbar.centerXAnchor)
        centred.priority = .defaultHigh
        let wide = field.widthAnchor.constraint(equalToConstant: Self.addressOnlyWidth)
        wide.priority = .defaultLow
        tabAddressOnly = [
            field.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor), centred, wide,
            field.widthAnchor.constraint(lessThanOrEqualToConstant: Self.addressOnlyWidth),
            field.leadingAnchor.constraint(greaterThanOrEqualTo: forward.trailingAnchor, constant: 6),
            field.trailingAnchor.constraint(lessThanOrEqualTo: trailing.leadingAnchor, constant: -6),
            self.strip.topAnchor.constraint(equalTo: toolbar.bottomAnchor), self.strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            self.strip.trailingAnchor.constraint(equalTo: root.trailingAnchor), findBar.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
        ]
        tabSeparate = [
            self.strip.topAnchor.constraint(equalTo: toolbar.bottomAnchor), self.strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            self.strip.trailingAnchor.constraint(equalTo: root.trailingAnchor), findBar.topAnchor.constraint(equalTo: self.strip.bottomAnchor),
        ]
        tabInline = [
            self.strip.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor),
            self.strip.leadingAnchor.constraint(equalTo: field.trailingAnchor, constant: 4),
            self.strip.trailingAnchor.constraint(equalTo: trailing.leadingAnchor, constant: -4),
            field.widthAnchor.constraint(equalTo: toolbar.widthAnchor, multiplier: 0.42), findBar.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
        ]
        // Folded, the strip keeps a place — hidden, its tabs still laid out.
        tabFolded = [
            self.strip.topAnchor.constraint(equalTo: toolbar.bottomAnchor), self.strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            self.strip.trailingAnchor.constraint(equalTo: root.trailingAnchor), findBar.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
        ]
        statusHeight = strip.heightAnchor.constraint(equalToConstant: 24)
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: root.topAnchor),
            toolbar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            toolbar.heightAnchor.constraint(equalToConstant: Self.toolbarHeight),
            back.leadingAnchor.constraint(equalTo: toolbar.leadingAnchor, constant: 8),
            forward.leadingAnchor.constraint(equalTo: back.trailingAnchor, constant: 2),
            trailing.trailingAnchor.constraint(equalTo: toolbar.trailingAnchor, constant: -8),
            trailing.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor),
            field.heightAnchor.constraint(equalToConstant: 24),
            activeAccess.leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: 6),
            activeAccess.centerYAnchor.constraint(equalTo: field.centerYAnchor),
            activeAccess.widthAnchor.constraint(equalToConstant: 14),
            addressRest.leadingAnchor.constraint(equalTo: address.leadingAnchor),
            addressRest.trailingAnchor.constraint(equalTo: address.trailingAnchor),
            addressRest.topAnchor.constraint(equalTo: field.topAnchor),
            addressRest.bottomAnchor.constraint(equalTo: field.bottomAnchor),
            activeProfileMark.leadingAnchor.constraint(equalTo: field.leadingAnchor, constant: 6),
            activeProfileMark.trailingAnchor.constraint(equalTo: field.trailingAnchor, constant: -6),
            activeProfileMark.bottomAnchor.constraint(equalTo: field.bottomAnchor),
            activeProfileMark.heightAnchor.constraint(equalToConstant: 2),
            siteButton.widthAnchor.constraint(equalToConstant: 20),
            siteButton.heightAnchor.constraint(equalToConstant: 20),
            address.trailingAnchor.constraint(equalTo: loginControls.keyButton.leadingAnchor, constant: -4),
            zoomLevel.trailingAnchor.constraint(equalTo: reload.leadingAnchor, constant: -2),
            zoomLevel.centerYAnchor.constraint(equalTo: field.centerYAnchor),
            reload.trailingAnchor.constraint(equalTo: field.trailingAnchor, constant: -2),
            reload.centerYAnchor.constraint(equalTo: field.centerYAnchor),
            reload.widthAnchor.constraint(equalToConstant: 22),
            address.centerYAnchor.constraint(equalTo: field.centerYAnchor),
            progress.leadingAnchor.constraint(equalTo: field.leadingAnchor),
            progress.bottomAnchor.constraint(equalTo: field.bottomAnchor),
            progress.heightAnchor.constraint(equalToConstant: 2),
            progressWidth,
            self.strip.heightAnchor.constraint(equalToConstant: 30),
            findBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            findBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            findHeight,
            findField.leadingAnchor.constraint(equalTo: findBar.leadingAnchor, constant: 8),
            findField.centerYAnchor.constraint(equalTo: findBar.centerYAnchor),
            findField.widthAnchor.constraint(equalToConstant: 200),
            findStatus.leadingAnchor.constraint(equalTo: findField.trailingAnchor, constant: 8),
            findStatus.centerYAnchor.constraint(equalTo: findBar.centerYAnchor),
            previous.leadingAnchor.constraint(greaterThanOrEqualTo: findStatus.trailingAnchor, constant: 6),
            previous.centerYAnchor.constraint(equalTo: findBar.centerYAnchor),
            previous.widthAnchor.constraint(equalToConstant: 22),
            next.leadingAnchor.constraint(equalTo: previous.trailingAnchor, constant: 2),
            next.centerYAnchor.constraint(equalTo: findBar.centerYAnchor),
            next.widthAnchor.constraint(equalToConstant: 22),
            done.leadingAnchor.constraint(equalTo: next.trailingAnchor, constant: 6),
            done.trailingAnchor.constraint(equalTo: findBar.trailingAnchor, constant: -8),
            done.centerYAnchor.constraint(equalTo: findBar.centerYAnchor),
            deviceBar.topAnchor.constraint(equalTo: findBar.bottomAnchor),
            deviceBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            deviceBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            deviceHeight,
            page.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            drivingBand.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            drivingBand.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            drivingHeight,
            drivingLabel.leadingAnchor.constraint(equalTo: drivingBand.leadingAnchor, constant: 10),
            drivingLabel.centerYAnchor.constraint(equalTo: drivingBand.centerYAnchor),
            takeOverButton.leadingAnchor.constraint(greaterThanOrEqualTo: drivingLabel.trailingAnchor, constant: 8),
            takeOverButton.centerYAnchor.constraint(equalTo: drivingBand.centerYAnchor),
            stopAgentButton.leadingAnchor.constraint(equalTo: takeOverButton.trailingAnchor, constant: 6),
            stopAgentButton.trailingAnchor.constraint(equalTo: drivingBand.trailingAnchor, constant: -10),
            stopAgentButton.centerYAnchor.constraint(equalTo: drivingBand.centerYAnchor),
            empty.centerXAnchor.constraint(equalTo: page.centerXAnchor),
            empty.centerYAnchor.constraint(equalTo: page.centerYAnchor),
            empty.widthAnchor.constraint(lessThanOrEqualTo: page.widthAnchor, constant: -40),
            consolePanel.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            consolePanel.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            consolePanel.bottomAnchor.constraint(equalTo: strip.topAnchor),
            consoleHeight,
            strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            strip.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            strip.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            statusHeight,
            statusParts.leadingAnchor.constraint(equalTo: strip.leadingAnchor, constant: 10),
            statusParts.centerYAnchor.constraint(equalTo: strip.centerYAnchor),
            drawerButton.trailingAnchor.constraint(equalTo: strip.trailingAnchor, constant: -8),
            drawerButton.centerYAnchor.constraint(equalTo: strip.centerYAnchor),
            drawerButton.widthAnchor.constraint(equalToConstant: 20),
            clear.trailingAnchor.constraint(equalTo: drawerButton.leadingAnchor, constant: -6),
            clear.centerYAnchor.constraint(equalTo: strip.centerYAnchor),
            networkPanel.topAnchor.constraint(equalTo: consolePanel.topAnchor),
            networkPanel.bottomAnchor.constraint(equalTo: consolePanel.bottomAnchor),
            networkPanel.leadingAnchor.constraint(equalTo: consolePanel.leadingAnchor),
            networkPanel.trailingAnchor.constraint(equalTo: consolePanel.trailingAnchor),
            siteDataPanel.topAnchor.constraint(equalTo: consolePanel.topAnchor),
            siteDataPanel.bottomAnchor.constraint(equalTo: consolePanel.bottomAnchor),
            siteDataPanel.leadingAnchor.constraint(equalTo: consolePanel.leadingAnchor),
            siteDataPanel.trailingAnchor.constraint(equalTo: consolePanel.trailingAnchor),
            agentActionsPanel.topAnchor.constraint(equalTo: consolePanel.topAnchor),
            agentActionsPanel.bottomAnchor.constraint(equalTo: consolePanel.bottomAnchor),
            agentActionsPanel.leadingAnchor.constraint(equalTo: consolePanel.leadingAnchor),
            agentActionsPanel.trailingAnchor.constraint(equalTo: consolePanel.trailingAnchor),
            consoleControls.leadingAnchor.constraint(equalTo: statusParts.trailingAnchor, constant: 12),
            consoleControls.trailingAnchor.constraint(lessThanOrEqualTo: askWhyButton.leadingAnchor, constant: -8),
            askWhyButton.trailingAnchor.constraint(equalTo: clear.leadingAnchor, constant: -10),
            askWhyButton.centerYAnchor.constraint(equalTo: strip.centerYAnchor),
            consoleControls.centerYAnchor.constraint(equalTo: strip.centerYAnchor),
            consoleHandle.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            consoleHandle.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            consoleHandle.centerYAnchor.constraint(equalTo: consolePanel.topAnchor),
            consoleHandle.heightAnchor.constraint(equalToConstant: 6),
            noteBox.leadingAnchor.constraint(equalTo: page.leadingAnchor, constant: 10),
            noteBox.trailingAnchor.constraint(lessThanOrEqualTo: page.trailingAnchor, constant: -10),
            noteBox.bottomAnchor.constraint(equalTo: page.bottomAnchor, constant: -10),
            noteLabel.leadingAnchor.constraint(equalTo: noteBox.leadingAnchor, constant: 10),
            noteLabel.trailingAnchor.constraint(equalTo: noteBox.trailingAnchor, constant: -10),
            noteLabel.topAnchor.constraint(equalTo: noteBox.topAnchor, constant: 6),
            noteLabel.bottomAnchor.constraint(equalTo: noteBox.bottomAnchor, constant: -6),
            noteLabel.widthAnchor.constraint(lessThanOrEqualToConstant: 420),
        ])
        for view in [back, forward] {
            view.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor).isActive = true
            view.widthAnchor.constraint(equalToConstant: 24).isActive = true
        }
        for view in [cameraButton, ask, pickButton, inspect, deviceButton, siteData, external, moveButton, agentMenuButton, developMenuButton, zoomButton, close] {
            view.widthAnchor.constraint(equalToConstant: 24).isActive = true
            view.heightAnchor.constraint(equalToConstant: 24).isActive = true
        }
        applyToolbar()
        placeDrivingBand()
        applyTabRow()
        settingsWatch = Settings.shared.changes
            .receive(on: DispatchQueue.main)
            .sink { [weak self] keys in
                guard keys.contains(where: { $0.hasPrefix("browser.") }) else { return }
                self?.browserSettingsChanged()
            }
        pageContainer.translatesAutoresizingMaskIntoConstraints = true
        pageContainer.autoresizingMask = [.width, .height]
        pageContainer.identifier = NSUserInterfaceItemIdentifier("browserPageContainer")
        page.addSubview(pageContainer, positioned: .below, relativeTo: nil)
        view = root
        show(nil, ports: [])
    }

    // MARK: The tab's browser

    /// Shows `workspace` (the selected tab's browser), or the empty state
    /// with what that tab's servers listen on.
    package func show(_ workspace: BrowserWorkspace?, ports: [ListeningPort]) {
        _ = view
        self.ports = ports
        if workspace !== self.workspace {
            self.workspace = workspace
            workspaceObserver = workspace?.changed
                .receive(on: DispatchQueue.main)
                .sink { [weak self] in self?.showActivePage() }
        }
        showActivePage()
    }

    /// The selected tab's ports changed (BROW-U4): the empty state's list
    /// follows while it shows; a page showing keeps them for when it goes.
    package func updatePorts(_ ports: [ListeningPort]) {
        _ = view
        guard ports != self.ports else { return }
        self.ports = ports
        if !empty.isHidden { fillEmpty(ports: ports) }
    }

    /// The ports the empty state offers now, as buttons — the scenario's.
    package private(set) var offeredPorts: [Int] = []

    /// The workspace's page that shows, in the page area; the strip redrawn.
    private func showActivePage() {
        strip.update(workspace)
        let session = workspace?.active
        if let current = self.session, current !== session {
            // Parked: its inspector closed first, remembered for its return.
            // A closed one is let go: parked, it stayed until the app quit.
            leaveInspector(of: current)
            if !current.isClosed { BrowserParking.shared.park(current.webView) }
        }
        let changed = self.session !== session
        // Pick mode is the page on screen's: another page showing ends it.
        if changed { self.session?.stopElementPick() }
        self.session = session
        observers = []
        showPicking(session?.isPickingElement ?? false)
        pageContainer.subviews.forEach { if $0 is WKWebView, $0 !== session?.webView { $0.removeFromSuperview() } }
        // The page's Device Mode before its web view comes in, so it is laid
        // out once, at its own size.
        pageContainer.device = session?.device
        showDevice(session?.device)
        if let session {
            let web = session.webView
            if web.superview !== pageContainer {
                // The whole page again, unless an inspector is docked beside it.
                if !BrowserInspector(web).isOpen { pageContainer.frame = page.bounds }
                web.removeFromSuperview()
                web.translatesAutoresizingMaskIntoConstraints = true
                web.frame = pageContainer.bounds
                web.autoresizingMask = [.width, .height]
                pageContainer.addSubview(web)
            }
            // Its own right-click Inspect Element docks here too.
            BrowserInspector(web).attach(to: pageContainer)
            if changed { scheduleInspectorReturn() }
            session.$url.combineLatest(session.$isLoading, session.$canGoBack, session.$canGoForward)
                .receive(on: DispatchQueue.main)
                .sink { [weak self] url, loading, canBack, canForward in self?.updateToolbar(url: url, loading: loading, back: canBack, forward: canForward) }
                .store(in: &observers)
            session.$device.dropFirst().receive(on: DispatchQueue.main)
                .sink { [weak self] mode in
                    self?.pageContainer.device = mode
                    self?.showDevice(mode)
                }
                .store(in: &observers)
            session.$isPickingElement.dropFirst().receive(on: DispatchQueue.main)
                .sink { [weak self] picking in self?.showPicking(picking) }
                .store(in: &observers)
            session.$progress.receive(on: DispatchQueue.main)
                .sink { [weak self] value in self?.updateProgress(value) }
                .store(in: &observers)
            // Another page's log: its own ids, so the text starts again.
            if consoleSession != ObjectIdentifier(session) { resetConsoleText() }
            consoleSession = ObjectIdentifier(session)
            session.$console.receive(on: DispatchQueue.main)
                .sink { [weak self] entries in self?.updateConsole(entries) }
                .store(in: &observers)
            let available = session.network.isAvailable
            session.network.$log.receive(on: DispatchQueue.main)
                .sink { [weak self] log in self?.updateNetwork(log, available: available) }
                .store(in: &observers)
            session.$agentActions.receive(on: DispatchQueue.main)
                .sink { [weak self] actions in self?.updateAgentActions(actions) }
                .store(in: &observers)
            session.$driving.combineLatest(session.$isTakenOver).dropFirst().receive(on: DispatchQueue.main)
                .sink { [weak self] _, _ in self?.updateDrivingBand() }
                .store(in: &observers)
            session.$permissionRefusal.dropFirst().receive(on: DispatchQueue.main)
                .sink { [weak self] _ in self?.updateDrivingBand() }
                .store(in: &observers)
        } else {
            updateToolbar(url: nil, loading: false, back: false, forward: false)
            consoleSession = nil
            resetConsoleText()
            updateConsole([])
            updateNetwork(BrowserNetworkLog(), available: true)
            updateAgentActions(BrowserAgentActions())
        }
        if changed {
            // The Storage tab follows the page: read again when a load ends.
            // Kept apart from `observers`, which every change of the
            // workspace makes again — a load's end fell between two of them.
            siteDataObserver = session?.$isLoading.removeDuplicates().dropFirst().filter { !$0 }.receive(on: DispatchQueue.main)
                .sink { [weak self] _ in self?.readSiteData() }
            readSiteData()
        }
        extensionBar.show(session, in: workspace)
        loginControls.show(session)
        updateMoveButton()
        updateDrivingBand()
        updateAddressRest()
        // A page more or fewer may no longer fit beside the address.
        if wantedTabLayout != tabLayout { applyTabRow() } else { updatePagesButton() }
        updateStatusLine()
        let showsEmpty = session?.url == nil
        empty.isHidden = !showsEmpty
        if showsEmpty { fillEmpty(ports: ports) }
    }

    // MARK: Device Mode

    /// The bar shown with the page's mode, the toolbar's button lit.
    private func showDevice(_ mode: BrowserDeviceMode?) {
        deviceBar.show(mode, webView: session?.webView)
        deviceBar.isHidden = mode == nil
        deviceHeight.constant = mode == nil ? 0 : BrowserDeviceBar.height
        deviceButton.contentTintColor = mode == nil ? theme.text : theme.info
        deviceButton.setAccessibilityValue(mode == nil ? "off" : "on")
        deviceBar.showScale(pageContainer.deviceScale)
    }

    /// The toolbar's phone: Device Mode on or off for the page showing.
    @objc package func toggleDeviceMode() {
        guard let session, session.url != nil else { return NSSound.beep() }
        session.toggleDeviceMode()
    }

    // MARK: The element picker

    /// The toolbar's button lit while the page waits for a pick.
    private func showPicking(_ picking: Bool) {
        pickButton.contentTintColor = picking ? theme.info : theme.text
        pickButton.setAccessibilityValue(picking ? "on" : "off")
    }

    /// The toolbar's picker, and the window's command: pick mode on for
    /// the page showing — the keyboard to the page, so Esc reaches it — or
    /// off again.
    @objc package func toggleElementPick() {
        guard let session, session.url != nil else { return NSSound.beep() }
        if session.isPickingElement { return session.stopElementPick() }
        Task { @MainActor [weak self] in
            guard await session.startElementPick() else {
                self?.say("This page can't be picked from.")
                return NSSound.beep()
            }
            guard let self, self.session === session else { return session.stopElementPick() }
            self.view.window?.makeFirstResponder(session.webView)
            self.say("Click an element to ask an agent about it — Esc cancels.")
        }
    }

    // MARK: Pages

    package func newPage(_ url: URL? = nil) {
        guard let workspace = workspace ?? makeWorkspace?() else { return }
        if workspace !== self.workspace { show(workspace, ports: ports) }
        workspace.newPage(url, origin: opensFullSize ? .full : .tab)
        if url == nil { focusAddress() }
    }

    /// New Private Page: one in this browser's workspace, the address to type.
    package func newPrivatePage(_ url: URL? = nil) {
        guard let workspace = workspace ?? makeWorkspace?() else { return }
        if workspace !== self.workspace { show(workspace, ports: ports) }
        workspace.newPrivatePage(url)
        if url == nil { focusAddress() }
    }

    /// Closes the page — refused for a pinned one (⌘W, its menu, a
    /// middle-click), said in the page's foot: unpinned, it closes.
    package func closePage(_ index: Int) {
        if let workspace, workspace.pages.indices.contains(index), workspace.pages[index].isPinned {
            return say(BrowserWorkspace.pinnedStays)
        }
        workspace?.close(index)
        if workspace?.pages.isEmpty == true { focusAddress() }
    }

    /// The browser's own keys, while it has the keyboard — Safari's: ⌘T
    /// ⌘W ⌘L ⌘R ⌘[ ⌘] ⌃⇥ ⌃⇧⇥ ⌘1…9, ⌘F ⌘G ⇧⌘G, ⌘+ ⌘− ⌘0. Elsewhere they are
    /// the app's.
    private func handleKey(_ event: NSEvent) -> Bool {
        guard let window = view.window, let responder = window.firstResponder as? NSView,
            responder === view || responder.isDescendant(of: view) || (responder as? NSTextView)?.delegate === address
                || (responder as? NSTextView)?.delegate === findField
        else { return false }
        return handlePageKey(event)
    }

    /// The full size the strip's selected chip (daily driver): its keys win
    /// wherever the keyboard is in the window — the rail, a panel's field —
    /// as Safari's do in its window. The window asks (`browserChipKey`).
    package func handleChipKey(_ event: NSEvent) -> Bool { handlePageKey(event, chip: true) }

    /// ⌘W on the last page while the keys follow the chip: the chip closes.
    package var onCloseLastPage: (() -> Void)?
    /// ⌘P: the window's Print Page (`printBrowserPage`).
    package var onPrint: (() -> Void)?

    private func handlePageKey(_ event: NSEvent, chip: Bool = false) -> Bool {
        // The browser-scoped commands (`KeyCommand.browser`), as bound now.
        if let combo = KeyCombo(event: event), let command = KeyCommands.all.first(where: { $0.browser && Keybindings.shared.key(for: $0) == combo }) {
            if chip, command.id == "browser.closePage", (workspace?.pages.count ?? 0) <= 1 {
                if let workspace, let page = workspace.pages.first, page.isPinned { return performBrowserCommand(command.id) }
                if let workspace, !workspace.pages.isEmpty { closePage(workspace.activeIndex) }
                onCloseLastPage?()
                return true
            }
            return performBrowserCommand(command.id)
        }
        // An extension's command bound to this key (Stage 10).
        if BrowserExtensions.shared.performCommand(for: event) { return true }
        let flags = event.modifierFlags.intersection([.command, .control, .shift, .option])
        let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
        switch (flags, key, event.keyCode) {
        case ([.control], _, 48): cyclePage(1)
        case ([.control, .shift], _, 48): cyclePage(-1)
        case ([.command], "g", _): findAgain(backwards: false)
        case ([.command, .shift], "g", _): findAgain(backwards: true)
        case ([.command], "=", _), ([.command], "+", _), ([.command, .shift], "=", _), ([.command, .shift], "+", _): zoomPage(1)
        case ([.command], "-", _): zoomPage(-1)
        case ([.command], "0", _): zoomPage(0)
        case ([.command], _, _) where Int(key).map({ (1...9).contains($0) }) == true:
            guard let workspace, let n = Int(key) else { return false }
            workspace.select(n == 9 ? workspace.pages.count - 1 : n - 1)
        default: return false
        }
        return true
    }

    /// A browser-scoped command by its id — its key, or its menu item.
    @discardableResult
    package func performBrowserCommand(_ id: String) -> Bool {
        switch id {
        case "browser.inspector": toggleInspector()
        case "browser.console": showInspectorConsole()
        case "browser.selectElement": startElementSelection()
        case "browser.pageSource": showPageSource()
        case "browser.timeline": toggleTimelineRecording()
        case "browser.privatePage": newPrivatePage()
        case "browser.stop": stopPressed()
        case "browser.newPage": newPage()
        case "browser.closePage":
            guard let workspace, !workspace.pages.isEmpty else { return false }
            closePage(workspace.activeIndex)
        case "browser.reopenPage": reopenClosedPage()
        case "browser.openLocation": focusAddress()
        case "browser.reload": session?.reload()
        case "browser.reloadFromOrigin": session?.webView.reloadFromOrigin()
        case "browser.back": session?.goBack()
        case "browser.forward": session?.goForward()
        case "browser.find": showFind()
        case "browser.printKey":
            guard session?.url != nil, let onPrint else { return false }
            onPrint()
        case "browser.saveAddress":
            guard let page = session, !page.isPrivate, let url = page.url else { return false }
            BrowserAddressStore.shared.pin(url, title: page.title, profile: page.profile)
        default: return false
        }
        return true
    }

    // MARK: A page's tab (BROW-U7)

    /// A page's tab, right-clicked: what Safari's menu has that this
    /// browser does.
    package func tabMenu(for index: Int) -> NSMenu? {
        guard let workspace, workspace.pages.indices.contains(index) else { return nil }
        let page = workspace.pages[index]
        let menu = NSMenu(title: "Tab")
        menu.autoenablesItems = false
        func item(_ title: String, _ action: Selector, enabled: Bool = true, id: String) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = index
            item.isEnabled = enabled
            item.identifier = NSUserInterfaceItemIdentifier(id)
            menu.addItem(item)
        }
        let hasAddress = page.url != nil
        item("Reload", #selector(reloadTab(_:)), enabled: hasAddress, id: "browserTabReload")
        // This page's own reload on save (BROW-G10), over Settings ▸ Browser's.
        item("Reload When Files Are Saved", #selector(toggleReloadOnSave(_:)), id: "browserTabReloadOnSave")
        menu.items.last?.state = BrowserReload.reloads(page: page.reloadsOnSave, setting: Settings.shared.browserReloadOnSave) ? .on : .off
        item("Rename Tab…", #selector(renameTab(_:)), id: "browserTabRename")
        if page.customTitle != nil {
            item("Use the Page's Title", #selector(useThePagesTitle(_:)), id: "browserTabUsePageTitle")
        }
        item("Duplicate", #selector(duplicateTab(_:)), enabled: hasAddress, id: "browserTabDuplicate")
        item("Copy Address", #selector(copyTabAddress(_:)), enabled: hasAddress, id: "browserTabCopy")
        item("Open in Your Browser", #selector(openTabExternally(_:)), enabled: page.url.map { $0.scheme == "http" || $0.scheme == "https" } ?? false, id: "browserTabExternal")
        let keep = keepState?(page)
        let targets = moveTargets?(page)
        // A tab's page is locked by its own item below; Move is a retired
        // Browser Page's page's alone.
        if keep == nil, let move = moveVerb?(page) {
            menu.addItem(.separator())
            item(move, #selector(moveTab(_:)), id: "browserTabMove")
        } else if keep != nil || targets != nil {
            menu.addItem(.separator())
        }
        // BROW-N8: kept across tabs, or sent to another tab's browser.
        if let keep {
            item(BrowserKeptPage.keepTitle, #selector(toggleKeep(_:)), id: "browserTabKeep")
            menu.items.last?.state = keep ? .on : .off
            menu.items.last?.toolTip = BrowserKeptPage.keepTip(kept: keep)
        }
        if let targets {
            let submenu = NSMenu(title: BrowserKeptPage.moveToTabTitle)
            submenu.autoenablesItems = false
            for target in targets {
                let row = NSMenuItem(title: target.title, action: #selector(moveToTab(_:)), keyEquivalent: "")
                row.target = self
                row.tag = index
                row.representedObject = target.id
                row.toolTip = BrowserKeptPage.moveToTabTip
                row.identifier = NSUserInterfaceItemIdentifier("browserTabMoveTo-\(target.id.uuidString)")
                submenu.addItem(row)
            }
            let parent = NSMenuItem(title: BrowserKeptPage.moveToTabTitle, action: nil, keyEquivalent: "")
            parent.identifier = NSUserInterfaceItemIdentifier("browserTabMoveToTab")
            parent.isEnabled = !targets.isEmpty
            if targets.isEmpty { parent.toolTip = BrowserKeptPage.noOtherTab }
            parent.submenu = submenu
            menu.addItem(parent)
        }
        menu.addItem(.separator())
        if page.isPinned {
            item("Unpin Tab", #selector(unpinTab(_:)), id: "browserTabUnpin")
        } else {
            item("Pin Tab", #selector(pinTab(_:)), id: "browserTabPin")
        }
        // Suspend: greyed with why when it can't (a Private Page, the page
        // showing, an agent's call on it…).
        let refusal = workspace.suspensionRefusal(index)
        item("Suspend Tab", #selector(suspendTab(_:)), enabled: refusal == nil, id: "browserTabSuspend")
        menu.items.last?.toolTip = refusal
        let others = workspace.pages.indices.contains { $0 != index && workspace.suspensionRefusal($0) == nil }
        item("Suspend Other Tabs", #selector(suspendOtherTabs(_:)), enabled: others, id: "browserTabSuspendOthers")
        menu.items.last?.toolTip = others ? nil : "No other tab can be suspended now."
        menu.addItem(.separator())
        // A pinned page stays open: greyed, the item saying why.
        item("Close Tab", #selector(closeTab(_:)), enabled: !page.isPinned, id: "browserTabClose")
        if page.isPinned { menu.items.last?.toolTip = BrowserWorkspace.pinnedStays }
        let closable = workspace.pages.contains { $0 !== page && !$0.isPinned }
        item("Close Other Tabs", #selector(closeOtherTabs(_:)), enabled: closable, id: "browserTabCloseOthers")
        menu.items.last?.toolTip = "Pinned tabs stay open."
        menu.addItem(.separator())
        item("Reopen Closed Tab", #selector(reopenClosedPage), enabled: !workspace.closedPages.isEmpty, id: "browserTabReopen")
        return menu
    }

    private func page(_ sender: NSMenuItem) -> BrowserSession? {
        guard let workspace, workspace.pages.indices.contains(sender.tag) else { return nil }
        return workspace.pages[sender.tag]
    }

    @objc private func reloadTab(_ sender: NSMenuItem) { page(sender)?.reload() }
    @objc private func renameTab(_ sender: NSMenuItem) { page(sender).map(rename) }
    @objc private func useThePagesTitle(_ sender: NSMenuItem) { page(sender)?.customTitle = nil }
    @objc private func suspendTab(_ sender: NSMenuItem) { page(sender).map { suspend([$0]) } }
    @objc private func suspendOtherTabs(_ sender: NSMenuItem) {
        guard let workspace, let kept = page(sender) else { return }
        suspend(workspace.pages.filter { $0 !== kept })
    }

    /// Suspends each of `pages` that may be, once its page says nothing
    /// typed would be lost — a page that can't say is kept, and so said
    /// unless `quietly` (`browser.suspendAfter`'s, which nobody asked for).
    /// What it did is `suspending`'s, for the scenario.
    package func suspend(_ pages: [BrowserSession], quietly: Bool = false) {
        guard let workspace else { return }
        suspending = Task { @MainActor [weak self, weak workspace] in
            var kept = 0
            for page in pages {
                guard let workspace, let index = workspace.pages.firstIndex(where: { $0 === page }), workspace.suspensionRefusal(index) == nil
                else { continue }
                if await page.mayLoseInput() {
                    kept += 1
                } else {
                    workspace.suspend(page)
                }
            }
            if kept > 0, !quietly { self?.say(BrowserPageSuspension.keptSaying(kept)) }
        }
    }

    /// The last Suspend Tab's work, while it asks the pages.
    package private(set) var suspending: Task<Void, Never>?

    @objc private func pinTab(_ sender: NSMenuItem) { workspace?.setPinned(sender.tag, true) }
    @objc private func unpinTab(_ sender: NSMenuItem) { workspace?.setPinned(sender.tag, false) }

    /// The rename sheet's field while it is up — the scenario's.
    package private(set) var renameField: NSTextField?

    /// Rename Tab… (or a double-click on the tab): a name shown instead of
    /// the page's title, asked on the browser's window; empty, the page's
    /// title again. A Private Page's name is kept only while it is open.
    package func rename(_ page: BrowserSession) {
        guard let window = view.window, window.attachedSheet == nil else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "Rename Tab"
        alert.informativeText = "The tab shows this name instead of the page's title. Leave it empty to use the page's title."
        let field = NSTextField(string: page.shownTitle)
        field.frame = NSRect(x: 0, y: 0, width: 280, height: 24)
        field.setAccessibilityIdentifier("browserTabRenameField")
        alert.accessoryView = field
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        renameField = field
        alert.beginSheetModal(for: window) { [weak self, weak page] response in
            MainActor.assumeIsolated {
                self?.renameField = nil
                guard response == .alertFirstButtonReturn, let page else { return }
                page.customTitle = BrowserTabStrip.customTitle(field.stringValue, pageTitle: page.title)
            }
        }
    }
    @objc private func moveTab(_ sender: NSMenuItem) { page(sender).map { onMovePage?($0) } }
    @objc private func toggleKeep(_ sender: NSMenuItem) { page(sender).map { onToggleKeep?($0) } }
    @objc private func moveToTab(_ sender: NSMenuItem) {
        guard let page = page(sender), let id = sender.representedObject as? UUID else { return }
        onMoveToTab?(page, id)
    }

    /// The toolbar's Move: the page showing, to the other place.
    @objc private func movePagePressed() { session.map { onMovePage?($0) } }

    /// The toolbar's Move shown, with the verb's words, while the page
    /// showing can move — asked again at each show and when the window says.
    package func updateMoveButton() {
        guard isViewLoaded else { return }
        let verb = session.flatMap { moveVerb?($0) }
        // A tab's page: its ✦ / 🔒 is on its tab — here only while the
        // tabs are folded into `N ▾`. A retired Browser Page's: Move.
        let locked = session.flatMap { keepState?($0) }
        moveButton.isHidden = verb == nil || (locked != nil && tabLayout != .folded && tabLayout != .addressOnly)
        let symbol = locked.map { $0 ? "lock.fill" : "sparkles" } ?? "rectangle.2.swap"
        moveButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
        moveButton.toolTip = verb
        moveButton.setAccessibilityLabel(verb ?? "Move Page")
    }

    /// The page's reload on save turned the other way from what it does now.
    @objc private func toggleReloadOnSave(_ sender: NSMenuItem) {
        guard let page = page(sender) else { return }
        page.reloadsOnSave = !BrowserReload.reloads(page: page.reloadsOnSave, setting: Settings.shared.browserReloadOnSave)
    }
    @objc private func duplicateTab(_ sender: NSMenuItem) { workspace?.duplicate(sender.tag) }
    @objc private func closeTab(_ sender: NSMenuItem) { closePage(sender.tag) }
    @objc private func closeOtherTabs(_ sender: NSMenuItem) { workspace?.closeOthers(sender.tag) }

    /// The address, on the clipboard — an isolated run's own one.
    @objc private func copyTabAddress(_ sender: NSMenuItem) {
        guard let url = page(sender)?.url else { return }
        let board = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) ?? .general
        board.clearContents()
        board.setString(url.absoluteString, forType: .string)
    }

    @objc private func openTabExternally(_ sender: NSMenuItem) {
        guard let url = page(sender)?.url else { return }
        onOpenExternally?(url)
    }

    /// ⇧⌘T while the browser has the keyboard: the page closed last, back.
    @objc package func reopenClosedPage() {
        guard workspace?.reopenClosed() != nil else { return NSSound.beep() }
    }

    private func cyclePage(_ step: Int) {
        guard let workspace, !workspace.pages.isEmpty else { return }
        workspace.select((workspace.activeIndex + step + workspace.pages.count) % workspace.pages.count)
    }

    /// The new-page view (browser UX, stage 4): this tab's servers, the
    /// saved addresses and the pages closed lately, in the order and with
    /// the sections `browser.startSections` says; with none, a line saying
    /// what to do.
    private func fillEmpty(ports: [ListeningPort]) {
        empty.arrangedSubviews.forEach { $0.removeFromSuperview() }
        var inputs = BrowserStartView.Inputs()
        inputs.servers = ports.compactMap(BrowserServers.server(of:))
        inputs.book = BrowserAddressStore.shared.book
        inputs.showAgentServers = Settings.shared.browserServersShowAgents
        let wanted = Settings.shared.browserStartSections
        inputs.order = wanted.order
        inputs.enabled = wanted.enabled
        let sections = BrowserStartView.sections(inputs)
        startSections = sections
        startItems = sections.flatMap(\.items)
        offeredPorts = sections.first { $0.id == .servers }?.items.compactMap(\.port) ?? []
        let icon = NSImageView(image: NSImage(systemSymbolName: "globe", accessibilityDescription: nil) ?? NSImage())
        icon.symbolConfiguration = .init(pointSize: 28, weight: .light)
        icon.contentTintColor = theme.text.withAlphaComponent(0.35)
        empty.addArrangedSubview(icon)
        guard !sections.isEmpty else {
            let title = NSTextField(labelWithString: "Type an address above")
            title.font = .systemFont(ofSize: 13, weight: .medium)
            title.textColor = theme.text.withAlphaComponent(0.7)
            empty.addArrangedSubview(title)
            let hint = NSTextField(labelWithString: "Start a dev server in a tab and it is offered here; links to localhost clicked in the terminal open here too.")
            hint.font = .systemFont(ofSize: 11)
            hint.textColor = theme.text.withAlphaComponent(0.45)
            hint.alignment = .center
            hint.lineBreakMode = .byWordWrapping
            hint.maximumNumberOfLines = 3
            hint.preferredMaxLayoutWidth = 280
            empty.addArrangedSubview(hint)
            return
        }
        var index = 0
        for section in sections {
            let header = NSTextField(labelWithString: section.id.title.uppercased())
            header.font = .systemFont(ofSize: 10, weight: .semibold)
            header.textColor = theme.text.withAlphaComponent(0.5)
            header.setAccessibilityRole(.staticText)
            header.setAccessibilityIdentifier("browserStart-\(section.id.rawValue)")
            empty.addArrangedSubview(header)
            empty.setCustomSpacing(4, after: header)
            for item in section.items {
                let words = item.subtitle.isEmpty ? item.title : "\(item.title)  ·  \(item.subtitle)"
                let open = NSButton(title: words, target: self, action: #selector(openStartItem(_:)))
                open.bezelStyle = .rounded
                open.lineBreakMode = .byTruncatingMiddle
                open.identifier = NSUserInterfaceItemIdentifier(item.port.map { "browserPort-\($0)" } ?? "browserStart-\(section.id.rawValue)-\(index)")
                open.toolTip = startItemHelp(item)
                open.tag = index
                open.menu = startItemMenu(index)
                empty.addArrangedSubview(open)
                index += 1
            }
            if let last = empty.arrangedSubviews.last { empty.setCustomSpacing(14, after: last) }
        }
    }

    /// The new-page view's sections now — the scenario's.
    package private(set) var startSections: [BrowserStartView.Section] = []
    private var startItems: [BrowserStartView.Item] = []

    /// A new-page view's button: its address in this page.
    @objc private func openStartItem(_ sender: NSButton) {
        guard startItems.indices.contains(sender.tag) else { return }
        let item = startItems[sender.tag]
        openStartItem(item, size: nil, other: NSApp.currentEvent?.modifierFlags.contains(.option) == true)
    }

    /// A new-page view's button's menu: Open Full Size, Open Beside.
    @objc private func openStartItemSized(_ sender: NSMenuItem) {
        guard startItems.indices.contains(sender.tag), let raw = sender.representedObject as? String,
            let size = BrowserOpening.Size(rawValue: raw)
        else { return }
        openStartItem(startItems[sender.tag], size: size, other: false)
    }

    private func openStartItem(_ item: BrowserStartView.Item, size: BrowserOpening.Size?, other: Bool) {
        // A page closed lately leaves Recently Closed, as the panel's row does.
        if let closed = item.closed { BrowserAddressStore.shared.reopened(closed) }
        open(item.url)
        onStartItemOpened?(size, other)
    }

    private func startItemMenu(_ index: Int) -> NSMenu {
        let menu = NSMenu()
        for size in BrowserOpening.Size.allCases {
            let entry = NSMenuItem(title: size.openTitle, action: #selector(openStartItemSized(_:)), keyEquivalent: "")
            entry.target = self
            entry.tag = index
            entry.representedObject = size.rawValue
            entry.identifier = NSUserInterfaceItemIdentifier("browserStartOpen-\(size.rawValue)")
            menu.addItem(entry)
        }
        return menu
    }

    /// Its address, and what ⌥-click does — the key as `KeyHints` says it.
    private func startItemHelp(_ item: BrowserStartView.Item) -> String {
        let here: BrowserOpening.Size = opensFullSize ? .full : .beside
        let other = Settings.shared.browserOpenSize(for: .newPageView, fullOpen: here == .full, other: true)
        return "\(item.url.absoluteString)\n\(KeyHints.click(option: true)): \(other == .full ? "open full size" : "open beside the terminal")"
    }

    private func updateToolbar(url: URL?, loading: Bool, back canBack: Bool, forward canForward: Bool) {
        if address.currentEditor() == nil { address.stringValue = url?.absoluteString ?? "" }
        updateAddressRest()
        back.isEnabled = canBack
        forward.isEnabled = canForward
        reload.image = NSImage(systemSymbolName: loading ? "xmark" : "arrow.clockwise", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
        reload.toolTip = loading ? "Stop" : "Reload"
        empty.isHidden = url != nil
        cameraButton.isEnabled = url != nil
        showZoomLevel()
        updateSiteButton(url: url)
    }

    // MARK: Find and zoom (BROW-U12)

    /// ⌘F: the find bar, its text selected to type over.
    package func showFind() {
        _ = view
        findHeight.constant = 30
        findBar.isHidden = false
        view.window?.makeFirstResponder(findField)
        findField.currentEditor()?.selectAll(nil)
        if !findField.stringValue.isEmpty { find(backwards: false) }
    }

    /// Esc or Done: the bar goes, the keyboard back to the page.
    @objc package func hideFind() {
        findHeight.constant = 0
        findBar.isHidden = true
        findStatus.stringValue = ""
        lastFindMatched = nil
        view.window?.makeFirstResponder(session?.webView)
    }

    /// ⌘G ⇧⌘G: the next match, or the one before — the bar opened when it
    /// is shut.
    package func findAgain(backwards: Bool) {
        guard isFindShown, !findField.stringValue.isEmpty else { return showFind() }
        find(backwards: backwards)
    }

    @objc private func findNext() { findAgain(backwards: false) }
    @objc private func findPrevious() { findAgain(backwards: true) }

    /// The field's text in the page: WebKit's own find, wrapping, case aside.
    package func find(backwards: Bool) {
        let text = findField.stringValue
        guard let web = session?.webView, !text.isEmpty else {
            findStatus.stringValue = ""
            lastFindMatched = nil
            return
        }
        let configuration = WKFindConfiguration()
        configuration.backwards = backwards
        configuration.wraps = true
        configuration.caseSensitive = false
        Task { [weak self] in
            let found = (try? await web.find(text, configuration: configuration))?.matchFound ?? false
            guard let self, self.findField.stringValue == text else { return }
            self.lastFindMatched = found
            self.findStatus.stringValue = found ? "" : "Not found"
        }
    }

    package func controlTextDidChange(_ notification: Notification) {
        let field = notification.object as? NSSearchField
        if field === consoleFilterField {
            var filter = consoleFilter
            filter.text = consoleFilterField.stringValue
            return setConsoleFilter(filter)
        }
        if notification.object as? NSTextField === address {
            addressChanged()
            return
        }
        guard field === findField else { return }
        find(backwards: false)
    }

    package func controlTextDidEndEditing(_ notification: Notification) {
        guard notification.object as? NSTextField === address else { return }
        omnibox?.hide()
        // Compact: the domain again, once the field has let go of the editor.
        DispatchQueue.main.async { [weak self] in self?.updateAddressRest() }
        // The window's field editor is shared: the system's selection back for the next field.
        (notification.userInfo?["NSFieldEditor"] as? NSTextView)?.selectedTextAttributes = [
            .backgroundColor: NSColor.selectedTextBackgroundColor, .foregroundColor: NSColor.selectedTextColor,
        ]
        typedAddress = ""
        deleting = false
    }

    // MARK: The address field's suggestions (daily driver)

    private var omnibox: BrowserOmniboxPanel?
    /// What the person typed, without the inline completion after it.
    package private(set) var typedAddress = ""
    /// The last change took text away: no completion until more is typed.
    private var deleting = false
    private var omniboxQuery = 0

    /// The suggestions showing now — the scenario's.
    package var omniboxRows: [BrowserOmnibox.Row] { omnibox?.isShown == true ? omnibox?.rows ?? [] : [] }

    /// The profile the field's history is read from: the page's, else the one new pages open in.
    private var addressProfile: String { session?.profile ?? BrowserProfileState.shared.currentNewPageProfile }

    private func addressChanged() {
        guard let editor = address.currentEditor() as? NSTextView else { return }
        let now = editor.string
        // A selection at the end is the completion still offered: what was typed is before it.
        let typed =
            editor.selectedRange().length > 0 && NSMaxRange(editor.selectedRange()) == (now as NSString).length
            ? (now as NSString).substring(to: editor.selectedRange().location) : now
        if typed.count > typedAddress.count { deleting = false } else if typed.count < typedAddress.count { deleting = true }
        typedAddress = typed
        suggest(for: typed)
    }

    private func suggest(for typed: String) {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, Settings.shared.browserEnabled else {
            omnibox?.hide()
            return
        }
        omniboxQuery += 1
        let query = omniboxQuery
        let filter = BrowserProfileState.shared.currentFilter ?? addressProfile
        BrowserHistoryService.shared.suggestions(for: text, profile: filter, limit: 12) { [weak self] history in
            guard let self, query == self.omniboxQuery, self.address.currentEditor() != nil else { return }
            self.showSuggestions(typed: typed, history: history)
        }
    }

    private func showSuggestions(typed: String, history: [BrowserHistory.Entry]) {
        let pages = (workspace?.pages ?? []).map { BrowserOmnibox.Page(title: $0.shownTitle, url: $0.url) }
        let engine = Settings.shared.browserSearchEngine
        let book = BrowserAddressStore.shared.book.filtered(BrowserProfileState.shared.currentFilter)
        let rows = BrowserOmnibox.rows(
            typed: typed, pages: pages, servers: ports.compactMap(BrowserServers.server(of:)), saved: book.pinned, history: history,
            search: engine.url(for: typed.trimmingCharacters(in: .whitespaces)), engine: engine.label)
        if omnibox == nil {
            omnibox = BrowserOmniboxPanel(chrome: chrome)
            omnibox?.onPick = { [weak self] row in self?.openSuggestion(row) }
        }
        omnibox?.show(rows, under: address)
        // Inline: the best address that starts with what was typed, the rest selected.
        guard !deleting, let editor = address.currentEditor() as? NSTextView, editor.string == typed || editor.string.hasPrefix(typed),
            let completed = BrowserHistory.inlineCompletion(for: typed, among: history)
        else { return }
        editor.string = completed
        // The completion's selection in the panel's picked colour, readable in either theme.
        if let colors = omnibox?.colors { editor.selectedTextAttributes = [.backgroundColor: colors.highlight, .foregroundColor: colors.text] }
        editor.setSelectedRange(NSRange(location: (typed as NSString).length, length: (completed as NSString).length - (typed as NSString).length))
    }

    /// A suggestion opened: its page shown, or its address loaded here.
    private func openSuggestion(_ row: BrowserOmnibox.Row) {
        omnibox?.hide()
        if case .page(let index) = row.kind, let workspace, workspace.pages.indices.contains(index) {
            workspace.select(index)
        } else {
            open(row.url)
        }
        view.window?.makeFirstResponder(session?.webView)
    }

    /// ⌘+ ⌘− (a step of Safari's), ⌘0 (100%): the page showing and every
    /// page of its site here, remembered for the site.
    package func zoomPage(_ direction: Int) {
        guard let session, let site = BrowserZoom.site(of: session.url) else { return NSSound.beep() }
        let zoom = BrowserZoom.step(Double(session.webView.pageZoom), by: direction)
        BrowserZoom.remember(zoom, for: site)
        for page in workspace?.pages ?? [session] where BrowserZoom.site(of: page.url) == site {
            page.webView.pageZoom = CGFloat(zoom)
        }
        showZoomLevel()
    }

    @objc private func resetZoom() { zoomPage(0) }

    /// The zoom level in the field, said again (the site menu's zoom).
    func updateToolbarZoom() { showZoomLevel() }

    /// "125%" in the address field while the page isn't at 100%.
    private func showZoomLevel() {
        let zoom = session.flatMap { BrowserZoom.site(of: $0.url) }.map { BrowserZoom.zoom(for: $0) } ?? 1
        zoomLevel.isHidden = abs(zoom - 1) < 0.001
        zoomLevel.attributedTitle = NSAttributedString(
            string: BrowserZoom.percent(zoom),
            attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular), .foregroundColor: theme.text.withAlphaComponent(0.6)])
        zoomLevel.setAccessibilityLabel("Zoom \(BrowserZoom.percent(zoom)), press for actual size")
    }

    private func updateProgress(_ value: Double) {
        guard let field = progress.superview else { return }
        let done = value >= 1 || session?.isLoading != true
        progressWidth.constant = done ? 0 : field.bounds.width * CGFloat(value)
    }

    private func updateConsole(_ entries: [BrowserSession.ConsoleEntry]) {
        let errors = entries.filter { $0.level == "error" }.count
        let warnings = entries.filter { $0.level == "warn" }.count
        let title = NSMutableAttributedString()
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        func add(_ text: String, _ color: NSColor) { title.append(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])) }
        // Open, the drawer's tab; shut, the status line's part in words.
        if isConsoleOpen { add(!showsNetwork && !showsStorage && !showsAgent ? "▾ Console   " : "Console   ", theme.text.withAlphaComponent(0.6)) }
        if errors > 0 { add("✕ \(errors)", theme.error) }
        if warnings > 0 { add(errors > 0 ? "  ⚠ \(warnings)" : "⚠ \(warnings)", theme.warning) }
        if errors == 0, warnings == 0 { add(entries.count == 1 ? "1 logged" : "\(entries.count) logged", theme.text.withAlphaComponent(0.45)) }
        consoleButton.attributedTitle = title
        statusFacts.errors = errors
        statusFacts.warnings = warnings
        statusFacts.logged = entries.count
        updateStatusLine()
        consoleButton.setAccessibilityLabel("Console: \(errors) errors, \(warnings) warnings")
        updateAskWhy(console: entries, log: nil)
        guard isConsoleOpen, let storage = consoleText.textStorage else { return }
        // New lines at the end, lines the log let go off the top; the text
        // is built again only when the page or the filter changed.
        let shownIDs = shownConsole.map { $0.id }
        switch consoleFilter.update(shown: shownIDs, entries: entries) {
        case .rebuild(let all):
            resetConsoleText()
            appendConsole(all)
        case .edit(let drop, let added):
            if drop > 0 {
                let length = shownConsole.prefix(drop).reduce(0) { $0 + $1.length }
                storage.deleteCharacters(in: NSRange(location: 0, length: min(length, storage.length)))
                shownConsole.removeFirst(drop)
            }
            appendConsole(added)
        }
    }

    private func resetConsoleText() {
        shownConsole = []
        consoleText.textStorage?.setAttributedString(NSAttributedString())
    }

    private func appendConsole(_ entries: [BrowserSession.ConsoleEntry]) {
        guard !entries.isEmpty, let storage = consoleText.textStorage else { return }
        let text = NSMutableAttributedString()
        for entry in entries {
            let line = consoleLine(entry)
            shownConsole.append((entry.id, line.length))
            text.append(line)
        }
        storage.append(text)
        consoleText.scrollToEndOfDocument(nil)
    }

    private static let consoleTime: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "HH:mm:ss.SSS"
        return formatter
    }()

    /// One line: its time, its level and what it said — or, between two
    /// pages' logs, the line naming the new one.
    private func consoleLine(_ entry: BrowserSession.ConsoleEntry) -> NSAttributedString {
        let mono = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        if entry.level == BrowserSession.navigationLevel {
            return NSAttributedString(string: "──── \(entry.message) ────\n", attributes: [.font: mono, .foregroundColor: theme.info])
        }
        let color = entry.level == "error" ? theme.error : entry.level == "warn" ? theme.warning : theme.text.withAlphaComponent(0.8)
        let line = NSMutableAttributedString(
            string: Self.consoleTime.string(from: entry.time) + " ", attributes: [.font: mono, .foregroundColor: theme.text.withAlphaComponent(0.4)])
        let head = "\(entry.level.uppercased().padding(toLength: 5, withPad: " ", startingAt: 0)) "
        let body = NSMutableAttributedString(string: "\(head)\(entry.message)\n", attributes: [.font: mono, .foregroundColor: color])
        // Each stack frame a link (Stage 8 (a)): the file at its line.
        if onOpenFrame != nil {
            let offset = (head as NSString).length
            for (index, found) in BrowserSourceLink.frameRanges(in: entry.message).enumerated() {
                guard let link = URL(string: "\(Self.frameScheme):\(entry.id)/\(index)") else { continue }
                body.addAttribute(.link, value: link, range: NSRange(location: offset + found.range.location, length: found.range.length))
            }
        }
        line.append(body)
        return line
    }

    // MARK: Links (Stage 8)

    package static let frameScheme = "overterm-frame"

    /// The console's frame links, as drawn — the scenario's.
    package var consoleLinks: [URL] {
        guard let storage = consoleText.textStorage else { return [] }
        var links: [URL] = []
        storage.enumerateAttribute(.link, in: NSRange(location: 0, length: storage.length)) { value, _, _ in
            if let url = value as? URL { links.append(url) }
        }
        return links
    }

    /// A frame link's entry and frame, while that entry is still in the log.
    package func frame(forLink link: URL) -> (entry: BrowserSession.ConsoleEntry, frame: BrowserSourceLink.Frame)? {
        guard link.scheme == Self.frameScheme else { return nil }
        let parts = link.absoluteString.dropFirst(Self.frameScheme.count + 1).split(separator: "/")
        guard parts.count == 2, let id = Int(parts[0]), let index = Int(parts[1]),
            let entry = session?.console.first(where: { $0.id == id })
        else { return nil }
        let frames = BrowserSourceLink.frameRanges(in: entry.message)
        return frames.indices.contains(index) ? (entry, frames[index].frame) : nil
    }

    /// A frame link followed: true when it was one.
    @discardableResult
    package func openConsoleLink(_ link: URL) -> Bool {
        guard let session, let found = frame(forLink: link) else { return false }
        onOpenFrame?(session, found.frame)
        return true
    }

    package func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        guard textView === consoleText, let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)) else { return false }
        return openConsoleLink(url)
    }

    /// The console line under a right-click: Open in Editor for its
    /// frames, Ask Why for an error.
    package func textView(_ view: NSTextView, menu: NSMenu, for event: NSEvent, at charIndex: Int) -> NSMenu? {
        guard view === consoleText, let entry = consoleEntry(at: charIndex) else { return menu }
        var items: [NSMenuItem] = []
        if onOpenFrame != nil {
            for (index, found) in BrowserSourceLink.frameRanges(in: entry.message).prefix(5).enumerated() {
                guard let link = URL(string: "\(Self.frameScheme):\(entry.id)/\(index)") else { continue }
                let item = NSMenuItem(title: "Open \(found.frame.label) in Editor", action: #selector(openFrameItem(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = link
                items.append(item)
            }
        }
        if entry.level == "error", onAskWhy != nil {
            let item = NSMenuItem(title: "Ask Why", action: #selector(askWhyItem(_:)), keyEquivalent: "")
            item.target = self
            item.tag = entry.id
            item.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
            item.identifier = NSUserInterfaceItemIdentifier("browserConsoleAskWhy")
            items.append(item)
        }
        guard !items.isEmpty else { return menu }
        let out = NSMenu()
        items.forEach(out.addItem)
        out.addItem(.separator())
        for item in menu.items { out.addItem(item.copy() as? NSMenuItem ?? item) }
        return out
    }

    /// The entry drawn at `charIndex` of the console's text.
    private func consoleEntry(at charIndex: Int) -> BrowserSession.ConsoleEntry? {
        var start = 0
        for shown in shownConsole {
            if charIndex < start + shown.length { return session?.console.first { $0.id == shown.id } }
            start += shown.length
        }
        return nil
    }

    @objc private func openFrameItem(_ sender: NSMenuItem) {
        guard let link = sender.representedObject as? URL else { return }
        openConsoleLink(link)
    }

    @objc private func askWhyItem(_ sender: NSMenuItem) { askWhy(.error(sender.tag)) }
    @objc private func askWhyPressed() { askWhy(nil) }

    /// Ask Why on the page showing: its errors and failed requests, `focus` first.
    package func askWhy(_ focus: BrowserAgentBrief.Focus?) {
        guard let session, let ask = onAskWhy else { return }
        ask(session, focus)
    }

    /// Ask Why shows while the page has something to ask about.
    private func updateAskWhy(console: [BrowserSession.ConsoleEntry]?, log: BrowserNetworkLog?) {
        guard let session, onAskWhy != nil else {
            askWhyButton.isHidden = true
            return
        }
        // In the drawer's Console and Network headers (and in ✦ always).
        let onTab = isConsoleOpen && !showsStorage && !showsAgent
        askWhyButton.isHidden = !onTab || !BrowserAgentBrief.hasProblems(console: console ?? session.console, log: log ?? session.network.log)
    }

    /// `text` over the page's foot for eight seconds.
    package func say(_ text: String) {
        _ = view
        noteLabel.stringValue = text
        noteBox.isHidden = false
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) { [weak self] in
            guard let self, self.noteLabel.stringValue == text else { return }
            self.noteBox.isHidden = true
        }
    }

    /// What the page's foot says now — the scenario's.
    package var saying: String { noteBox.isHidden ? "" : noteLabel.stringValue }

    /// What the console's text holds now — the scenario's.
    package var consoleShownText: String { consoleText.string }

    /// The chips and the filter: the text built again under them.
    package func setConsoleFilter(_ filter: BrowserConsoleFilter) {
        consoleFilter = filter
        for (level, chip) in levelChips { chip.state = filter.levels.contains(level) ? .on : .off }
        if consoleFilterField.stringValue != filter.text { consoleFilterField.stringValue = filter.text }
        resetConsoleText()
        updateConsole(session?.console ?? [])
    }

    @objc private func toggleLevel(_ sender: NSButton) {
        guard let level = levelChips.first(where: { $0.value === sender })?.key else { return }
        var filter = consoleFilter
        if sender.state == .on { filter.levels.insert(level) } else { filter.levels.remove(level) }
        setConsoleFilter(filter)
    }

    @objc private func togglePreserveLog() { BrowserSession.preservesLog = preserveLog.state == .on }

    /// The console as tall as `height`, within what leaves the page room;
    /// remembered as the height it opens at.
    package func setConsoleHeight(_ height: CGFloat) {
        guard isConsoleOpen else { return }
        let room = max(60, view.bounds.height - Self.toolbarHeight - 30 - 24 - 80)
        consoleHeight.constant = min(max(60, height), room)
        openConsoleHeight = consoleHeight.constant
    }

    /// ⤢'s tooltip: it switches this browser only — where pages open is ⋯ ▸ Browser Opens.
    package static func zoomHelp(full: Bool) -> String {
        "\(full ? "Beside the Terminal" : "Full Size") — this browser only; where pages open is ⋯ ▸ Browser Opens"
    }

    package func setZoomed(_ zoomed: Bool) {
        isZoomed = zoomed
        let symbol = zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right"
        zoomButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: 12, weight: .medium))
        zoomButton.toolTip = Self.zoomHelp(full: opensFullSize)
    }

    package func focusAddress() {
        _ = view
        // A fresh start for the suggestions: nothing typed yet.
        typedAddress = ""
        deleting = false
        // Compact: the domain at rest becomes the whole address to edit.
        addressRest.isHidden = true
        address.isHidden = false
        if address.currentEditor() == nil { address.stringValue = session?.url?.absoluteString ?? "" }
        view.window?.makeFirstResponder(address)
        // The site button back at the field's start while it is edited.
        updateAddressRest()
        address.currentEditor()?.selectAll(nil)
    }

    // MARK: The toolbar's buttons and menus (browser UX, stage 2)

    /// The buttons the person shows beside the address, in their order
    /// (`browser.toolbarOrder`); the rest wait in ✦ and ⋯. Then the
    /// menus, Move while the page can move, ⤢ and ×.
    package func applyToolbar() {
        let shown = Set(Settings.shared.browserToolbarVisible)
        let order = BrowserToolbar.visible(order: Settings.shared.value("browser.toolbarOrder")?.list ?? []) { _ in true }
        let views: [BrowserToolbar.Action: NSView] = [
            .askAgent: askButton, .pickElement: pickButton, .screenshot: cameraButton, .inspector: inspectButton, .deviceMode: deviceButton,
            .siteData: siteDataButton, .openExternally: externalButton, .extensions: extensionBar,
        ]
        for view in trailing.arrangedSubviews { trailing.removeArrangedSubview(view) }
        trailing.addArrangedSubview(pagesButton)
        for action in order {
            guard let view = views[action] else { continue }
            trailing.addArrangedSubview(view)
            if action == .extensions { extensionBar.allowed = shown.contains(.extensions) } else { view.isHidden = !shown.contains(action) }
        }
        for view in [moveButton, agentMenuButton, developMenuButton, zoomButton, closeButton] as [NSView] { trailing.addArrangedSubview(view) }
        updateMoveButton()
    }

    /// The buttons shown now, by action — the scenario's.
    package var toolbarShown: [BrowserToolbar.Action] {
        let views: [(BrowserToolbar.Action, NSView)] = [
            (.askAgent, askButton), (.pickElement, pickButton), (.screenshot, cameraButton), (.inspector, inspectButton), (.deviceMode, deviceButton),
            (.siteData, siteDataButton), (.openExternally, externalButton),
        ]
        return views.filter { !$0.1.isHidden && $0.1.superview != nil }.map(\.0)
    }

    /// A Settings ▸ Browser change: the toolbar laid out again.
    private func browserSettingsChanged() {
        applyToolbar()
        placeDrivingBand()
        updateDrivingBand()
        applyTabRow()
        updateStatusLine()
        if !empty.isHidden { fillEmpty(ports: ports) }
    }

    // MARK: The pages in the row (browser UX, stage 4)

    package override func viewDidLayout() {
        super.viewDidLayout()
        if wantedTabLayout != tabLayout { applyTabRow() }
    }

    /// The layout the settings and the browser's width ask for now.
    private var wantedTabLayout: BrowserTabRow.Layout {
        let width = Double(viewIfLoaded?.bounds.width ?? 0)
        let pages = workspace?.pages ?? []
        let set = BrowserTabRow.layout(
            Settings.shared.browserTabRow, fold: Settings.shared.browserTabFold, width: width, pages: pages.count, active: workspace?.activeIndex ?? 0,
            pinned: pages.map(\.isPinned), rowWidth: compactRowWidth)
        return BrowserTabRow.layout(set, pages: Settings.shared.browserTabLayout.rowPages(fullSize: opensFullSize, panelOnScreen: tabsPanelOnScreen))
    }

    /// What compact's tabs have: the row less ‹ ›, the buttons (but `N ▾`) and the margins.
    private var compactRowWidth: Double {
        let buttons = trailing.fittingSize.width - (pagesButton.isHidden ? 0 : pagesButton.fittingSize.width + trailing.spacing)
        return Double((viewIfLoaded?.bounds.width ?? 0) - 62 - buttons - 8 - 4 - 8)
    }

    /// The pages compact — filling the row, the one showing the address —,
    /// under the toolbar, beside the address, folded into `N ▾`, or in the sidebar.
    package func applyTabRow() {
        guard let fieldTrailing else { return }
        let layout = wantedTabLayout
        tabLayout = layout
        let field = addressBox
        NSLayoutConstraint.deactivate(tabSeparate + tabInline + tabFolded + tabCompact + tabAddressOnly + fieldInRow + [fieldTrailing])
        let compact = layout == .compact || layout == .compactFolded
        if compact {
            strip.host(field)
        } else {
            strip.host(nil)
            if field.superview !== toolbarRow { toolbarRow.addSubview(field) }
        }
        switch layout {
        case .separate: NSLayoutConstraint.activate(tabSeparate + fieldInRow + [fieldTrailing])
        case .inline: NSLayoutConstraint.activate(tabInline + fieldInRow)
        case .folded: NSLayoutConstraint.activate(tabFolded + fieldInRow + [fieldTrailing])
        case .compact, .compactFolded: NSLayoutConstraint.activate(tabCompact)
        case .addressOnly: NSLayoutConstraint.activate(tabAddressOnly)
        }
        strip.compactFolded = layout == .compactFolded
        strip.isHidden = layout == .folded || layout == .addressOnly
        pagesButton.isHidden = layout != .folded && layout != .compactFolded
        strip.update(workspace)
        updateAddressRest()
        updatePagesButton()
        updateMoveButton()
    }

    /// Compact: the address at rest — its site's mark and domain — unless
    /// it is being edited or there is no page; the page showing's ✦ / 🔒
    /// and profile colour at its start and foot.
    package func updateAddressRest() {
        let compact = tabLayout.restsAsDomain
        let editing = address.currentEditor() != nil
        let url = session?.url
        let resting = compact && !editing && url != nil
        addressRest.show(url: url, title: session.map { BrowserTabStrip.title(of: $0) } ?? "", narrow: addressBox.bounds.width < BrowserTabRow.activeMinimum)
        addressRest.isHidden = !resting
        address.isHidden = resting
        let access = compact && session != nil
        activeAccess.isHidden = !access
        placeSiteButton(resting: resting, afterAccess: access)
        if let session, access {
            let locked = session.isKept
            activeAccess.image = NSImage(
                systemSymbolName: locked ? "lock.fill" : "sparkles", accessibilityDescription: locked ? "Locked: no agent can see it" : "This tab's agents can see it")?
                .withSymbolConfiguration(.init(pointSize: 9, weight: .medium))
            activeAccess.contentTintColor = session.driving != nil ? theme.info : theme.text.withAlphaComponent(locked ? 0.7 : 0.4)
            activeAccess.toolTip = BrowserAccess.chipTip(locked: locked)
        }
        let profiles = Settings.shared.browserProfiles
        if compact, let session, BrowserProfiles.showsProfiles(profiles) {
            let (red, green, blue) = BrowserProfiles.profile(session.profile, in: profiles).color.rgb
            activeProfileMark.layer?.backgroundColor = NSColor(srgbRed: red, green: green, blue: blue, alpha: 0.9).cgColor
            activeProfileMark.isHidden = false
        } else {
            activeProfileMark.isHidden = true
        }
    }

    /// The site menu's button is the address's one mark: beside the domain
    /// at rest (the rest view's mark), at the field's start — after the ✦ /
    /// 🔒 in compact — while the address is edited or shown whole.
    private func placeSiteButton(resting: Bool, afterAccess: Bool) {
        if resting {
            NSLayoutConstraint.deactivate([siteAfterEdge, siteAfterAccess, addressAfterSite, siteCentred])
            addressRest.hostMark(siteButton)
            addressAfterEdge.isActive = !afterAccess
            addressAfterAccess.isActive = afterAccess
        } else {
            addressRest.hostMark(nil)
            if siteButton.superview !== addressBox { addressBox.addSubview(siteButton) }
            NSLayoutConstraint.deactivate([addressAfterEdge, addressAfterAccess])
            siteAfterEdge.isActive = !afterAccess
            siteAfterAccess.isActive = afterAccess
            NSLayoutConstraint.activate([addressAfterSite, siteCentred])
        }
    }

    /// The page showing's ✦ / 🔒 in the compact address: its lock switched, as its tab's would.
    @objc private func activeAccessPressed() {
        guard let index = workspace?.activeIndex else { return NSSound.beep() }
        strip.onToggleAccess?(index)
    }

    /// `N ▾`'s count.
    private func updatePagesButton() {
        let count = workspace?.pages.count ?? 0
        pagesButton.title = BrowserTabRow.foldTitle(pages: count)
        pagesButton.setAccessibilityLabel(count == 1 ? "1 page" : "\(count) pages")
    }

    /// `N ▾` pressed: the pages, this tab's and the window's apart, and New Page.
    @objc package func showPagesMenu(_ sender: NSButton) {
        pagesMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// The pages' menu: the window's (kept, 🔒) first, then this tab's, each
    /// ticked while it shows.
    package func pagesMenu() -> NSMenu {
        let menu = NSMenu(title: "Pages")
        menu.autoenablesItems = false
        let pages = workspace?.pages ?? []
        let active = workspace?.activeIndex ?? -1
        func header(_ title: String) {
            let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            item.isEnabled = false
            menu.addItem(item)
        }
        let groups: [(String, [Int])] = [
            ("Window", pages.indices.filter { pages[$0].isKept }), ("This Tab", pages.indices.filter { !pages[$0].isKept }),
        ]
        for (title, indices) in groups where !indices.isEmpty {
            if menu.items.count > 0 { menu.addItem(.separator()) }
            header(title)
            for index in indices {
                let page = pages[index]
                let item = NSMenuItem(title: BrowserTabStrip.title(of: page), action: #selector(selectPageItem(_:)), keyEquivalent: "")
                item.target = self
                item.tag = index
                item.state = index == active ? .on : .off
                item.indentationLevel = 1
                item.image = NSImage(systemSymbolName: page.isKept ? "lock" : "sparkles", accessibilityDescription: page.isKept ? "No agent" : "Agents can see it")
                item.identifier = NSUserInterfaceItemIdentifier("browserPagesMenu-\(index)")
                menu.addItem(item)
            }
        }
        if menu.items.count > 0 { menu.addItem(.separator()) }
        let new = NSMenuItem(title: "New Page", action: #selector(newPageItem), keyEquivalent: "")
        new.target = self
        menu.addItem(new)
        return menu
    }

    @objc private func selectPageItem(_ sender: NSMenuItem) { workspace?.select(sender.tag) }
    @objc private func newPageItem() { newPage() }

    // MARK: The status line and the drawer (browser UX, stage 4)

    /// The status line: shown as `browser.statusLine` says — only the parts
    /// with news while the drawer is shut, every tab while it is open.
    package func updateStatusLine() {
        guard isViewLoaded, let statusBar else { return }
        // A page no agent reaches has no Agent tab: an open one goes to Console.
        if isConsoleOpen, showsAgent, !pageAgentsReach { return showConsoleArea(.console) }
        statusFacts.agentsReach = pageAgentsReach
        let mode = Settings.shared.browserStatusLine
        let shows = BrowserStatusLine.shows(mode, facts: statusFacts, drawerOpen: isConsoleOpen)
        statusBar.isHidden = !shows
        statusHeight.constant = shows ? 24 : 0
        let all = isConsoleOpen || mode == .always
        let parts = Set(BrowserStatusLine.parts(statusFacts).map(\.tab))
        consoleButton.isHidden = !(all || parts.contains(.console))
        networkButton.isHidden = !(all || parts.contains(.network))
        storageButton.isHidden = !isConsoleOpen
        agentButton.isHidden = !pageAgentsReach || !(all || parts.contains(.agent))
        drawerButton.image = NSImage(systemSymbolName: isConsoleOpen ? "chevron.down" : "chevron.up", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .medium))
        drawerButton.toolTip = isConsoleOpen ? "Hide the drawer" : "Show the drawer"
        statusBar.setAccessibilityLabel(BrowserStatusLine.text(statusFacts))
    }

    /// The status line's words now — the scenario's.
    package var statusLineText: String { statusBar?.isHidden == false ? BrowserStatusLine.text(statusFacts) : "" }

    /// Whether the status line shows now — the scenario's.
    package var isStatusLineShown: Bool { statusBar?.isHidden == false }

    /// The status line's own button: the drawer on `browser.drawerTab`, or shut.
    @objc package func toggleDrawer() {
        guard !isConsoleOpen else { return showConsoleArea(nil) }
        var tab = Settings.shared.browserDrawerTab
        if tab == .agent, !pageAgentsReach { tab = .console }
        showConsoleArea(Self.consoleTab(tab))
    }

    // MARK: The agent driving (browser UX, stage 3)

    /// The band above or below the page, as `browser.drivingBandPosition` says.
    private func placeDrivingBand() {
        let below = Settings.shared.browserDrivingBandPosition == .bottom
        NSLayoutConstraint.deactivate(below ? bandAbove : bandBelow)
        NSLayoutConstraint.activate(below ? bandBelow : bandAbove)
    }

    /// Whether the band shows now — the scenario's.
    package var isDrivingBandShown: Bool { !drivingBand.isHidden }

    /// The band's words now — the scenario's.
    package var drivingWords: String { drivingBand.isHidden ? "" : drivingLabel.stringValue }

    /// The band shown while the page's agent drives it or the person holds
    /// it, and the page's edge tinted (`browser.drivingBandTint`).
    package func updateDrivingBand() {
        guard isViewLoaded else { return }
        let state = session?.driving
        let takenOver = session?.isTakenOver ?? false
        let shows = pageAgentsReach && BrowserDriving.shows(state, takenOver: takenOver)
        drivingBand.isHidden = !shows
        drivingHeight.constant = shows ? 30 : 0
        // A permission refused because the agent drives the page is the band's news (daily driver).
        let words =
            session?.permissionRefusal ?? state.map { BrowserDriving.words($0, takenOver: takenOver) } ?? (takenOver ? "You have taken over this page." : "")
        drivingLabel.stringValue = words
        drivingBand.setAccessibilityLabel(words)
        takeOverButton.title = takenOver ? "Give Back" : "Take Over"
        takeOverButton.toolTip = takenOver ? "Let the agent's calls run again" : "Hold the agent's next calls until you give the page back"
        stopAgentButton.isEnabled = state?.running == true
        page.wantsLayer = true
        let tint = shows && Settings.shared.browserDrivingBandTint
        page.layer?.borderWidth = tint ? 2 : 0
        page.layer?.borderColor = theme.info.cgColor
    }

    @objc package func takeOverPressed() {
        guard let session else { return }
        if session.isTakenOver { session.giveBack() } else { session.takeOver() }
    }

    @objc package func stopAgentPressed() { session?.stopAgent() }

    /// ⌘. in the browser: the agent's calls stopped while the band shows,
    /// else the page's load, as Safari's.
    package func stopPressed() {
        guard let session else { return NSSound.beep() }
        if session.driving?.running == true { session.stopAgent() } else { session.stop() }
    }

    /// ✦▾: what an agent is handed about the page showing.
    @objc package func showAgentMenu(_ sender: NSButton) {
        agentMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// ⋯: Develop for the page showing.
    @objc package func showDevelopMenu(_ sender: NSButton) {
        developToolbarMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// An item of the toolbar's menus: this controller's action, greyed
    /// (no action) where it can't act now.
    private func menuItem(_ title: String, _ action: Selector, enabled: Bool = true, id: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: enabled ? action : nil, keyEquivalent: "")
        item.target = self
        item.identifier = NSUserInterfaceItemIdentifier(id)
        return item
    }

    /// ✦▾'s items: Ask an Agent About This Page…, Pick an Element, Ask Why
    /// (greyed while the page has no error nor failed request), Capture
    /// All Sizes. On a page no agent reaches they say so by refusing, as
    /// the buttons did.
    package func agentMenu() -> NSMenu {
        let menu = NSMenu(title: "Agent")
        let hasPage = session?.url != nil
        menu.addItem(menuItem("Ask an Agent About This Page…", #selector(askAgent), enabled: hasPage, id: "browserAgentMenu.ask"))
        let pick = menuItem("Pick an Element for an Agent", #selector(toggleElementPick), enabled: hasPage, id: "browserAgentMenu.pick")
        pick.state = session?.isPickingElement == true ? .on : .off
        menu.addItem(pick)
        let problems = session.map { BrowserAgentBrief.hasProblems(console: $0.console, log: $0.network.log) } ?? false
        let why = menuItem("Ask Why", #selector(askWhyPressed), enabled: problems && onAskWhy != nil, id: "browserAgentMenu.askWhy")
        why.toolTip = problems ? "The page's errors and failed requests to the tab's agent, secrets masked" : "The page has no error nor failed request."
        menu.addItem(why)
        menu.addItem(.separator())
        menu.addItem(menuItem("Capture All Sizes for an Agent", #selector(captureSizesPressed), enabled: hasPage && onCaptureSizes != nil, id: "browserAgentMenu.sizes"))
        return menu
    }

    /// ⋯ ▸ Profile for New Pages: new pages open in it; pages open keep theirs.
    @objc private func chooseSize(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let size = BrowserOpening.Size(rawValue: raw) else { return }
        onChooseSize?(size)
    }

    @objc private func chooseProfile(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        BrowserProfileState.shared.choose(id)
    }

    @objc private func captureSizesPressed() {
        guard let session, let capture = onCaptureSizes else { return NSSound.beep() }
        capture(session)
    }

    /// ⋯'s items: View ▸ Develop's (the window validates them), then the
    /// page's screenshot, its site data, Open in Your Browser, Move, the
    /// drawer's tabs, and the extensions whose buttons aren't shown.
    package func developToolbarMenu() -> NSMenu {
        let menu = developMenu?() ?? NSMenu(title: "Develop")
        let hasPage = session?.url != nil
        if !menu.items.isEmpty { menu.addItem(.separator()) }
        menu.addItem(menuItem("Take a Screenshot", #selector(takeScreenshot as () -> Void), enabled: hasPage, id: "browserDevelopMenu.screenshot"))
        let site = NSMenuItem(title: "Site Data", action: nil, keyEquivalent: "")
        site.identifier = NSUserInterfaceItemIdentifier("browserDevelopMenu.siteData")
        site.submenu = siteDataMenu()
        menu.addItem(site)
        let canOpen = session?.url.map { $0.scheme == "http" || $0.scheme == "https" } ?? false
        menu.addItem(menuItem("Open in Your Browser", #selector(openExternally), enabled: canOpen, id: "browserDevelopMenu.external"))
        if let verb = session.flatMap({ moveVerb?($0) }) {
            menu.addItem(menuItem(verb, #selector(movePagePressed), id: "browserDevelopMenu.move"))
        }
        // With two or more profiles: which one new pages open in.
        let profiles = Settings.shared.browserProfiles
        if BrowserProfiles.showsProfiles(profiles) {
            let chosen = BrowserProfileState.shared.currentNewPageProfile
            let list = NSMenu(title: "Profile")
            for profile in profiles {
                let item = NSMenuItem(title: profile.name, action: #selector(chooseProfile(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = profile.id
                item.state = profile.id == chosen ? .on : .off
                item.identifier = NSUserInterfaceItemIdentifier("browserDevelopMenu.profile.\(profile.name)")
                list.addItem(item)
            }
            let item = NSMenuItem(title: "Profile for New Pages", action: nil, keyEquivalent: "")
            item.identifier = NSUserInterfaceItemIdentifier("browserDevelopMenu.profile")
            item.submenu = list
            menu.addItem(item)
        }
        // Where pages open, ticked — and this browser moved there with it.
        menu.addItem(.separator())
        let heading = NSMenuItem(title: "Browser Opens", action: nil, keyEquivalent: "")
        heading.isEnabled = false
        menu.addItem(heading)
        let opens = BrowserOpening.Size(Settings.shared.browserOpensIn)
        for size in BrowserOpening.Size.allCases {
            let item = menuItem(size.choiceTitle, #selector(chooseSize(_:)), id: "browserDevelopMenu.opens.\(size.rawValue)")
            item.representedObject = size.rawValue
            item.state = size == opens ? .on : .off
            item.indentationLevel = 1
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let drawer = NSMenu(title: "Show in the Drawer")
        drawer.autoenablesItems = false
        for tab in BrowserStatusLine.tabs(agentsReach: pageAgentsReach) {
            let item = NSMenuItem(title: tab.title, action: #selector(showDrawerTab(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = tab.rawValue
            item.identifier = NSUserInterfaceItemIdentifier("browserDevelopMenu.drawer.\(tab.rawValue)")
            drawer.addItem(item)
        }
        let drawerItem = NSMenuItem(title: "Show in the Drawer", action: nil, keyEquivalent: "")
        drawerItem.submenu = drawer
        menu.addItem(drawerItem)
        if !extensionBar.allowed, !extensionBar.shown.isEmpty {
            let extensions = NSMenu(title: "Extensions")
            for action in extensionBar.shown {
                let item = NSMenuItem(title: action.label, action: action.enabled ? #selector(pressExtension(_:)) : nil, keyEquivalent: "")
                item.target = self
                item.representedObject = action.id
                item.image = action.icon
                extensions.addItem(item)
            }
            let item = NSMenuItem(title: "Extensions", action: nil, keyEquivalent: "")
            item.identifier = NSUserInterfaceItemIdentifier("browserDevelopMenu.extensions")
            item.submenu = extensions
            menu.addItem(item)
        }
        return menu
    }

    @objc private func pressExtension(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        // Its button is hidden: the popup points at ⋯, which is on screen.
        extensionBar.press(id, anchor: developMenuButton)
    }

    /// ⋯ ▸ Show in the Drawer ▸ a tab: the drawer open on it.
    @objc private func showDrawerTab(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let tab = BrowserStatusLine.Tab(rawValue: raw) else { return }
        showConsoleArea(Self.consoleTab(tab))
    }

    /// A status line's tab as the console area names it.
    package static func consoleTab(_ tab: BrowserStatusLine.Tab) -> ConsoleTab {
        switch tab {
        case .console: .console
        case .network: .network
        case .storage: .storage
        case .agent: .agent
        }
    }

    // MARK: Actions

    /// Opens `url` in the selected tab's browser (making it).
    package func open(_ url: URL) {
        guard let workspace = workspace ?? makeWorkspace?() else { return }
        if workspace !== self.workspace { show(workspace, ports: ports) }
        if let page = workspace.active { page.load(url) } else { workspace.newPage(url, origin: opensFullSize ? .full : .tab) }
    }

    package func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if control === findField {
            if selector == #selector(NSResponder.insertNewline(_:)) {
                find(backwards: NSApp.currentEvent?.modifierFlags.contains(.shift) == true)
                return true
            }
            if selector == #selector(NSResponder.cancelOperation(_:)) {
                hideFind()
                return true
            }
            return false
        }
        guard control === address else { return false }
        if let omnibox, omnibox.isShown {
            switch selector {
            case #selector(NSResponder.moveDown(_:)):
                omnibox.move(1)
                return true
            case #selector(NSResponder.moveUp(_:)):
                omnibox.move(-1)
                return true
            case #selector(NSResponder.insertNewline(_:)):
                if let row = omnibox.pickedRow {
                    openSuggestion(row)
                    return true
                }
            case #selector(NSResponder.deleteBackward(_:)) where NSApp.currentEvent?.modifierFlags.contains(.shift) == true:
                // ⇧⌫ on a history row: that entry forgotten.
                if let row = omnibox.pickedRow, case .history(let id) = row.kind {
                    BrowserHistoryService.shared.delete(id)
                    omnibox.remove(at: omnibox.selected)
                    return true
                }
            case #selector(NSResponder.cancelOperation(_:)):
                omnibox.hide()
                return true
            default:
                break
            }
        }
        // ⌫ takes the completion away and offers none until more is typed.
        if selector == #selector(NSResponder.deleteBackward(_:)) || selector == #selector(NSResponder.deleteForward(_:)) { deleting = true }
        // Tab or → on the inline completion: accepted, the caret after it.
        if selector == #selector(NSResponder.insertTab(_:)), textView.selectedRange().length > 0,
            NSMaxRange(textView.selectedRange()) == (textView.string as NSString).length
        {
            textView.setSelectedRange(NSRange(location: (textView.string as NSString).length, length: 0))
            typedAddress = textView.string
            suggest(for: typedAddress)
            return true
        }
        if selector == #selector(NSResponder.insertNewline(_:)) {
            omnibox?.hide()
            if let url = typedURL(address.stringValue) {
                open(url)
                view.window?.makeFirstResponder(session?.webView)
            }
            return true
        }
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            address.stringValue = session?.url?.absoluteString ?? ""
            view.window?.makeFirstResponder(session?.webView)
            return true
        }
        return false
    }

    /// What was typed into the address: a bare port (`:51`) the tab's server
    /// on it, else a URL, else a search with `browser.searchEngine`.
    package func typedURL(_ typed: String) -> URL? {
        let servers = ports.compactMap(BrowserServers.server(of:))
        if let port = BrowserStartView.server(forTyped: typed, ports: servers.map(\.port)), let server = servers.first(where: { $0.port == port }) {
            return server.url
        }
        return BrowserLinks.url(fromTyped: typed, engine: Settings.shared.browserSearchEngine)
    }

    @objc private func goBack() { session?.goBack() }
    @objc private func goForward() { session?.goForward() }
    @objc private func reloadOrStop() { session?.isLoading == true ? session?.stop() : session?.reload() }
    @objc private func askAgent() { session.map { onAskAgent?($0) } }

    /// The camera: the page, masked (`ScreenshotMask`, the agents'
    /// `browser_screenshot` the same picture) — ⌥-click for it unmasked —,
    /// to the clipboard and kept as a file to drag out (`PaneScreenshot`),
    /// its thumbnail saying how many regions were hidden. When masking
    /// fails, nothing is kept: the reason is said.
    @objc package func takeScreenshot() {
        takeScreenshot(masked: !(NSApp.currentEvent?.modifierFlags.contains(.option) ?? false))
    }

    package func takeScreenshot(masked: Bool) {
        guard let session, session.url != nil else { return }
        let source = session.url?.host() ?? "Browser"
        let values = masked ? (workspace?.secretValues() ?? []) : nil
        Task { [weak self] in
            do {
                let shot = try await session.screenshot(masking: values)
                guard let self else { return }
                self.lastScreenshotError = nil
                self.lastShot = shot
                self.lastScreenshot = PaneScreenshot.keep(shot.png, source: source, showingIn: self.page, caption: shot.caption)
            } catch {
                NSSound.beep()
                guard let self else { return }
                self.lastScreenshotError = error.localizedDescription
                if let window = self.view.window, !AppEnvironment.isIsolated {
                    let alert = NSAlert()
                    alert.messageText = "No screenshot was taken"
                    alert.informativeText = error.localizedDescription
                    alert.beginSheetModal(for: window, completionHandler: nil)
                }
            }
        }
    }

    /// The last camera press's picture and what it hid.
    package private(set) var lastShot: PageScreenshot?
    /// Why the last camera press kept nothing.
    package private(set) var lastScreenshotError: String?

    /// Where the last camera press's picture went.
    package private(set) var lastScreenshot: URL?
    @objc private func toggleZoom() { onToggleZoom?() }
    @objc private func closeBrowser() { onClose?() }

    @objc private func openExternally() {
        guard let url = session?.url else { return }
        onOpenExternally?(url)
    }

    // MARK: Web Inspector (browser Stage 1)

    /// The hammer, ⌥⌘I: Safari's Web Inspector for the page, open or shut.
    /// Through WebKit's own `_inspector`; without it, the right-click's
    /// Inspect Element is the way in.
    @objc package func toggleInspector() {
        guard let session else { return NSSound.beep() }
        let inspector = BrowserInspector(session.webView)
        guard inspector.isAvailable else { return NSSound.beep() }
        if inspector.isOpen {
            session.inspectorWanted = BrowserInspectorMemory.toggled(isOpen: true)
            session.inspectorHeld = false
            rememberInspectorSize(of: session)
            inspector.close()
        } else {
            openInspector(mayWiden: true)
        }
    }

    /// Opens it (the hammer's way), shut or not.
    @objc package func showInspector() { openInspector(mayWiden: true) }

    /// ⌥⌘C: the inspector open on its Console.
    @objc package func showInspectorConsole() { openInspector(mayWiden: true) { $0.showConsole() } }
    /// The inspector open at its Sources: a stack frame not placed in the
    /// checkout (Stage 8 (a)).
    package func showInspectorSources() { openInspector(mayWiden: true) { _ = $0.showResources() } }

    /// ⇧⌘C: the inspector open, picking an element in the page.
    @objc package func startElementSelection() {
        openInspector(mayWiden: true) { inspector in
            if !inspector.isSelectingElement { inspector.toggleElementSelection() }
        }
    }

    /// Develop ▸ Show Page Source, Safari's way: the inspector open at its
    /// Sources, where the page's main resource is.
    @objc package func showPageSource() { showInspectorSources() }

    /// Develop ▸ Start (Stop) Timeline Recording: the inspector open, its
    /// Timelines tab recording the page — or the recording stopped.
    @objc package func toggleTimelineRecording() { openInspector(mayWiden: true) { $0.togglePageProfiling() } }

    /// Whether a timeline recording of the page showing runs.
    package var isRecordingTimeline: Bool { session.map { BrowserInspector($0.webView).isProfilingPage } ?? false }

    /// Whether the page showing has its inspector open.
    package var isInspectorOpen: Bool { session.map { BrowserInspector($0.webView).isOpen } ?? false }

    /// The rule of `BrowserInspectorPlace`: under 500 pt the column goes
    /// wide first (`mayWiden`, the person's press) or it waits; after
    /// `show`, a page left under 320×160 widens the column, or closes it
    /// again when it may not.
    private func openInspector(mayWiden: Bool, then action: ((BrowserInspector) -> Void)? = nil) {
        guard let session else { return NSSound.beep() }
        let inspector = BrowserInspector(session.webView)
        guard inspector.isAvailable else { return NSSound.beep() }
        session.inspectorWanted = true
        if inspector.isOpen {
            session.inspectorHeld = false
            action?(inspector)
            return
        }
        if let action { pendingInspectorAction = action }
        view.layoutSubtreeIfNeeded()
        switch BrowserInspectorPlace.before(width: page.bounds.width, isWide: isZoomed, mayWiden: mayWiden) {
        case .wait:
            session.inspectorHeld = true
            return
        case .widenFirst:
            // The window widens the column and tells `inspectorPlaceDidChange`.
            session.inspectorHeld = true
            guard let onWiden else { break }
            return onWiden()
        case .show:
            break
        }
        pageContainer.frame = page.bounds
        inspector.attach(to: pageContainer)
        inspector.show()
        session.inspectorHeld = false
        if let pending = pendingInspectorAction {
            pendingInspectorAction = nil
            pending(inspector)
        }
        settleInspector(of: session, mayWiden: mayWiden)
    }

    /// WebKit docks a moment after `show`: once the container's frame has
    /// moved (or a second has gone, WebKit's window), what it did is read
    /// and the rule applied.
    private func settleInspector(of session: BrowserSession, mayWiden: Bool) {
        inspectorSettle?.cancel()
        let place = page.bounds.size
        inspectorSettle = Task { @MainActor [weak self] in
            for _ in 0..<20 {
                try? await Task.sleep(nanoseconds: 50_000_000)
                guard let self, !Task.isCancelled else { return }
                if BrowserInspector(session.webView).isOpen, self.pageContainer.frame.size != place { break }
            }
            guard let self, !Task.isCancelled, self.session === session else { return }
            let inspector = BrowserInspector(session.webView)
            guard inspector.isOpen else { return }
            let docked = BrowserInspectorPlace.docked(place: self.page.bounds.size, page: self.pageContainer.frame.size)
            self.inspectorDocked = docked
            switch BrowserInspectorPlace.after(docked, isWide: self.isZoomed, mayWiden: mayWiden) {
            case .keep:
                // Docked the way it was: the page's own size again.
                if let size = session.inspectorSize { self.resizeDockedInspector(to: size) }
            case .widen: self.onWiden?()
            case .close:
                // Shown again, not pressed: smaller where that fits.
                if let size = BrowserInspectorPlace.fitting(docked, place: self.page.bounds.size, own: session.inspectorSize),
                    self.resizeDockedInspector(to: size)
                {
                    return
                }
                session.inspectorHeld = true
                inspector.close()
            }
        }
    }

    /// The page leaves the screen: its inspector closed, and remembered.
    private func leaveInspector(of session: BrowserSession) {
        let inspector = BrowserInspector(session.webView)
        let (wanted, close) = BrowserInspectorMemory.leaving(isOpen: inspector.isOpen, held: session.inspectorHeld)
        session.inspectorWanted = wanted
        session.inspectorHeld = wanted
        if session === self.session { inspectorSettle?.cancel() }
        if close {
            rememberInspectorSize(of: session)
            inspector.close()
        }
    }

    /// The view WebKit docked beside the page's container, in the page area.
    private var dockedInspectorView: NSView? { page.subviews.first { $0 !== pageContainer && $0 is WKWebView } }

    /// The showing page's docked inspector's size now, read off the frames;
    /// nil when it isn't docked here.
    package var dockedInspectorSize: BrowserInspectorSize? {
        guard let session, BrowserInspector(session.webView).isOpen, dockedInspectorView != nil else { return nil }
        let place = page.bounds.size
        return BrowserInspectorSize(BrowserInspectorPlace.docked(place: place, page: pageContainer.frame.size), place: place)
    }

    /// The size its docked inspector has, kept for the page: before
    /// Overterm closes it, while it still shows.
    private func rememberInspectorSize(of session: BrowserSession) {
        guard session === self.session, let size = dockedInspectorSize else { return }
        session.inspectorSize = size
    }

    /// The showing page's docked inspector given `size` — what the person's
    /// drag of its divider does, and the page's own size given back. Both
    /// frames set as WebKit lays them out, the inspector's first: WebKit
    /// reads it when the container moves. False when it isn't docked that
    /// way here (or is that size already).
    @discardableResult
    package func resizeDockedInspector(to size: BrowserInspectorSize) -> Bool {
        guard let inspectorView = dockedInspectorView,
            let frames = size.frames(place: page.bounds, page: pageContainer.frame, inspector: inspectorView.frame)
        else { return false }
        inspectorView.frame = frames.inspector
        pageContainer.frame = frames.page
        inspectorDocked = BrowserInspectorPlace.docked(place: page.bounds.size, page: pageContainer.frame.size)
        return true
    }

    /// The column is about to narrow, shut or show the simulator: the
    /// showing page's inspector closed first, remembered for its return —
    /// left docked in a column that narrows or hides, it would be left
    /// behind over an empty place (Spike P1).
    package func inspectorPlaceWillChange() {
        guard isViewLoaded, let session else { return }
        pendingInspectorAction = nil
        leaveInspector(of: session)
    }

    /// The column has its new width, or is back: a page whose inspector was
    /// open has it again, if it fits without widening.
    package func inspectorPlaceDidChange() {
        guard isViewLoaded else { return }
        scheduleInspectorReturn()
    }

    private func scheduleInspectorReturn() {
        guard let session, session.inspectorWanted else { return }
        // After the layout (a column uncollapsing animates): once on screen.
        Task { @MainActor [weak self] in
            for _ in 0..<40 {
                guard let self, self.session === session, session.inspectorWanted else { return }
                if self.isOnScreen, BrowserInspectorMemory.returning(wanted: session.inspectorWanted, isOpen: BrowserInspector(session.webView).isOpen) {
                    let width = self.page.bounds.width
                    try? await Task.sleep(nanoseconds: 50_000_000)
                    guard self.session === session, self.page.bounds.width == width else { continue }
                    // A column still opening (it animates) has no room yet:
                    // waited for, not given up on.
                    let mayWiden = self.pendingInspectorAction != nil
                    if BrowserInspectorPlace.before(width: width, isWide: self.isZoomed, mayWiden: mayWiden) == .wait { continue }
                    return self.openInspector(mayWiden: mayWiden)
                }
                if BrowserInspector(session.webView).isOpen { return }
                try? await Task.sleep(nanoseconds: 50_000_000)
            }
        }
    }

    /// The page area is in a window, shown, with room.
    private var isOnScreen: Bool {
        view.window != nil && !view.isHiddenOrHasHiddenAncestor && page.bounds.width > 0 && page.bounds.height > 0
    }

    /// The console: opened on its tab, closed when it already shows.
    @objc package func toggleConsole() {
        showConsoleArea(isConsoleOpen && !showsNetwork && !showsStorage && !showsAgent ? nil : .console)
    }

    /// The Agent tab: opened on it, closed when it already shows.
    @objc package func toggleAgentActions() {
        showConsoleArea(isConsoleOpen && showsAgent ? nil : .agent)
    }

    /// The Storage tab: opened on it, closed when it already shows.
    @objc package func toggleStorage() {
        showConsoleArea(isConsoleOpen && showsStorage ? nil : .storage)
    }

    /// The Network tab: opened on it, closed when it already shows.
    @objc package func toggleNetwork() {
        showConsoleArea(isConsoleOpen && showsNetwork ? nil : .network)
    }

    package enum ConsoleTab { case console, network, storage, agent }

    /// The console area open on `tab`, or closed for nil.
    package func showConsoleArea(_ tab: ConsoleTab?) {
        isConsoleOpen = tab != nil
        showsNetwork = tab == .network
        consoleHeight.constant = isConsoleOpen ? openConsoleHeight : 0
        showsStorage = tab == .storage
        showsAgent = tab == .agent
        consoleControls.isHidden = !isConsoleOpen || showsNetwork || showsStorage || showsAgent
        consoleHandle.isHidden = !isConsoleOpen
        consolePanel.isHidden = showsNetwork || showsStorage || showsAgent
        agentActionsPanel.isHidden = !(isConsoleOpen && showsAgent)
        siteDataPanel.isHidden = !showsStorage
        // Clear acts on the tab shown: nothing to act on while none is.
        consoleClear.isHidden = !isConsoleOpen || showsStorage
        updateStorageButton()
        // Read only while it is the tab shown; nothing kept once it isn't.
        if showsStorage { readSiteData() } else { forgetSiteData() }
        networkPanel.isHidden = !(isConsoleOpen && showsNetwork)
        preserveLog.state = BrowserSession.preservesLog ? .on : .off
        resetConsoleText()
        updateConsole(session?.console ?? [])
        updateNetwork(session?.network.log ?? BrowserNetworkLog(), available: session?.network.isAvailable ?? true)
        updateAgentActions(session?.agentActions ?? BrowserAgentActions())
        updateStatusLine()
    }

    /// The Agent button's title — the page's actions counted, refusals and
    /// failures apart — and, while it shows, the tab's list.
    private func updateAgentActions(_ actions: BrowserAgentActions) {
        let title = NSMutableAttributedString()
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        func add(_ text: String, _ color: NSColor) { title.append(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])) }
        let refused = actions.rows.count { if case .refused = $0.outcome { true } else { false } }
        let failed = actions.rows.count { if case .failed = $0.outcome { true } else { false } }
        let count = actions.rows.count + actions.dropped
        if isConsoleOpen {
            add(showsAgent ? "▾ Agent" : "Agent", theme.text.withAlphaComponent(0.6))
            if refused > 0 { add("   ⊘ \(refused)", theme.warning) }
            if failed > 0 { add("   ✕ \(failed)", theme.error) }
            if refused == 0, failed == 0 { add(count == 1 ? "   1 action" : "   \(count) actions", theme.text.withAlphaComponent(0.45)) }
        } else {
            // Shut: the run's summary, "✦ 6 actions · 1 refused".
            add(BrowserDriving.summary(actions: count, refused: refused, failed: failed), failed > 0 ? theme.error : theme.text.withAlphaComponent(0.6))
        }
        statusFacts.actions = count
        statusFacts.refused = refused
        statusFacts.actionsFailed = failed
        agentButton.attributedTitle = title
        agentButton.setAccessibilityLabel("Agent: \(count) actions, \(refused) refused, \(failed) failed")
        // No agent reaches the page: no Agent tab, no "Agent 0" (`updateStatusLine`).
        updateStatusLine()
        if isConsoleOpen && showsAgent { agentActionsPanel.show(actions) }
    }

    /// The Agent button's words now — the scenario's.
    package var agentButtonTitle: String { agentButton.attributedTitle.string }

    /// The Network button's title — its failed requests counted, as the
    /// console's errors are — and the tab's table.
    private func updateNetwork(_ log: BrowserNetworkLog, available: Bool) {
        let title = NSMutableAttributedString()
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        func add(_ text: String, _ color: NSColor) { title.append(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])) }
        if isConsoleOpen { add(showsNetwork ? "▾ Network   " : "Network   ", theme.text.withAlphaComponent(0.6)) }
        let failed = log.failedCount
        // In words: "127 requests, 3 failed", never a bare number.
        add(BrowserStatusLine.requests(total: log.requests.count, failed: failed, available: available), failed > 0 ? theme.error : theme.text.withAlphaComponent(0.45))
        statusFacts.requests = log.requests.count
        statusFacts.failed = failed
        statusFacts.networkAvailable = available
        networkButton.attributedTitle = title
        networkButton.setAccessibilityLabel(available ? "Network: \(log.requests.count) requests, \(failed) failed" : "Network: unavailable")
        networkButton.toolTip = available ? "The page's requests — failed ones counted" : BrowserNetworkRecorder.unavailableText
        updateAskWhy(console: nil, log: log)
        updateStatusLine()
        if isConsoleOpen && showsNetwork {
            networkPanel.byScript = session?.network.source == .script
            networkPanel.update(log, available: available)
        }
    }

    /// The Network button's words now — the scenario's.
    package var networkButtonTitle: String { networkButton.attributedTitle.string }

    @objc private func clearConsole() {
        if showsStorage { return }
        if showsAgent { return session?.clearAgentActions() ?? () }
        if showsNetwork { session?.network.clear() } else { session?.clearConsole() }
    }

    // MARK: The Storage tab (BROW-N7)

    private func updateStorageButton() {
        storageButton.attributedTitle = NSAttributedString(
            string: showsStorage ? "▾ Storage" : "Storage",
            attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular), .foregroundColor: theme.text.withAlphaComponent(0.6)])
        storageButton.setAccessibilityLabel("Storage: the page's cookies and stored values")
    }

    /// How Delete and Clear are asked: `WriteConfirmation`'s sheet on the
    /// browser's window; a scenario's stand-in.
    package static var confirmSiteData: @MainActor (WriteConfirmation, NSWindow?) async -> Bool = { question, window in
        await question.ask(on: window) != nil
    }

    private func forgetSiteData() {
        siteDataRead += 1
        siteDataPanel.forget()
    }

    /// Reads the showing page's cookies and storage into the Storage tab —
    /// only while that tab shows; a newer read, or the tab closing, drops
    /// an older one's answer.
    package func readSiteData() {
        guard isConsoleOpen, showsStorage else { return }
        siteDataRead += 1
        let read = siteDataRead
        guard let session else { return siteDataPanel.show(nil, hasPage: false) }
        siteDataReads += 1
        Task { [weak self] in
            let snapshot = await session.siteData()
            guard let self, self.siteDataRead == read, self.session === session, self.showsStorage else { return }
            self.siteDataPanel.show(snapshot)
        }
    }

    /// A row's Delete: asked first, then removed and the tab read again.
    package func deleteSiteData(_ row: BrowserSiteData.Row) async {
        guard let session, let origin = siteDataPanel.snapshot?.origin, session.siteOrigin?.origin == origin else { return }
        guard await Self.confirmSiteData(BrowserSiteData.deleteQuestion(row, origin: origin), view.window) else { return }
        // The page left for another site while the question was open.
        guard self.session === session, session.siteOrigin?.origin == origin else { return }
        do { try await session.deleteSiteData(row) } catch { say("\(row.name) couldn't be deleted.") }
        readSiteData()
    }

    /// Clear: asked first, then the origin's cookies and both storages.
    package func clearShownSiteData() async {
        guard let session, let snapshot = siteDataPanel.snapshot, session.siteOrigin?.origin == snapshot.origin else { return }
        guard await Self.confirmSiteData(BrowserSiteData.clearQuestion(snapshot), view.window) else { return }
        guard self.session === session, session.siteOrigin?.origin == snapshot.origin else { return }
        do { try await session.clearSiteData(origin: snapshot.origin) } catch { say("This site's storage couldn't be cleared.") }
        readSiteData()
    }

    // MARK: Site data (BROW-G8)

    /// The eraser's menu: this site's data, cleared at once; all of it,
    /// asked first.
    package func siteDataMenu() -> NSMenu {
        let menu = NSMenu()
        let host = session?.url.flatMap { $0.scheme == "http" || $0.scheme == "https" ? $0.host : nil }
        // Shields for this site: on, off by the person, or never here (a local server, an agents' host).
        if Settings.shared.browserShields, let url = session?.url, let shieldSite = BrowserShields.site(of: url) {
            let settings = Settings.shared
            let off = AgentHosts.allows(shieldSite, in: settings.browserShieldsOff)
            let possible = BrowserShields.applies(to: url, enabled: true, siteOff: [], agentHosts: settings.browserAgentHosts)
            let shields = NSMenuItem(title: "Shields for \(shieldSite)", action: #selector(toggleShields(_:)), keyEquivalent: "")
            shields.target = self
            shields.state = possible && !off ? .on : .off
            shields.isEnabled = possible
            shields.representedObject = shieldSite
            shields.identifier = NSUserInterfaceItemIdentifier("browserShields")
            if !possible { shields.toolTip = "Never on this Mac's servers, a tab's servers or the agents' hosts." }
            menu.addItem(shields)
            menu.addItem(.separator())
        }
        let site = NSMenuItem(
            title: host.map { "Clear This Site's Data (\($0))" } ?? "Clear This Site's Data", action: #selector(clearSiteData), keyEquivalent: "")
        site.target = self
        site.isEnabled = host != nil
        menu.autoenablesItems = false
        menu.addItem(site)
        let all = NSMenuItem(title: "Clear All Browser Data…", action: #selector(clearAllData), keyEquivalent: "")
        all.target = self
        all.isEnabled = workspace != nil
        menu.addItem(all)
        return menu
    }

    @objc private func showSiteDataMenu(_ sender: NSButton) {
        siteDataMenu().popUp(positioning: nil, at: NSPoint(x: 0, y: sender.bounds.height + 4), in: sender)
    }

    /// Shields off for the site, or on again; the page loads again.
    @objc private func toggleShields(_ sender: NSMenuItem) {
        guard let site = sender.representedObject as? String else { return }
        let settings = Settings.shared
        let off = !AgentHosts.allows(site, in: settings.browserShieldsOff)
        settings.set("browser.shieldsOff", .list(BrowserShields.toggling(site, in: settings.browserShieldsOff, off: off)))
        session?.reload()
    }

    @objc package func clearSiteData() {
        guard let workspace else { return }
        Task { await workspace.clearSiteData() }
    }

    @objc package func clearAllData() { onClearAllData?() }
}

/// A plain filled view (the toolbar, the address field's well).
package final class BrowserBackground: NSView {
    private let color: NSColor
    private let radius: CGFloat

    package init(color: NSColor, radius: CGFloat = 0) {
        self.color = color
        self.radius = radius
        super.init(frame: .zero)
        clipsToBounds = true
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        if radius > 0 {
            NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius).fill()
        } else {
            dirtyRect.intersection(bounds).fill()
        }
    }
}

/// The browser's root: its own keys, before the menu (BrowserViewController.handleKey).
package final class BrowserRootView: NSView {
    package var onKeyEquivalent: ((NSEvent) -> Bool)?
    private let color: NSColor

    package init(color: NSColor) {
        self.color = color
        super.init(frame: .zero)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        dirtyRect.intersection(bounds).fill()
    }

    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.type == .keyDown, onKeyEquivalent?(event) == true { return true }
        return super.performKeyEquivalent(with: event)
    }
}

/// The browser's pages, as Safari's tabs: title (or address), a spinner
/// while loading, ✕ on hover; + makes one.
@MainActor
package final class BrowserTabStrip: NSView {
    package var onSelect: ((Int) -> Void)?
    package var onClose: ((Int) -> Void)?
    package var onNew: (() -> Void)?
    /// A tab right-clicked: its menu (BROW-U7).
    package var onMenu: ((Int) -> NSMenu?)?
    /// A tab double-clicked: Rename Tab….
    package var onRename: ((Int) -> Void)?
    /// A tab's ✦ / 🔒 pressed: its lock switched (browser UX).
    package var onToggleAccess: ((Int) -> Void)?
    private let stack = NSStackView()
    private let plus = NSButton()
    private let theme: EditorTheme
    private let chrome: ChromeTheme
    package private(set) var titles: [String] = []
    /// Compact (browser UX): the address's well, the page showing's tab;
    /// nil, every page its own tab.
    package private(set) var compactField: NSView?
    /// Compact with the other pages in `N ▾`.
    package var compactFolded = false {
        didSet { if compactFolded != oldValue { needsLayout = true } }
    }
    /// Compact: each page's style as last laid out — the scenario's.
    package private(set) var compactStyles: [BrowserTabRow.TabStyle] = []
    private var compactWidths: [Int: NSLayoutConstraint] = [:]
    private var fieldWidth: NSLayoutConstraint?
    private var stackLeading: NSLayoutConstraint!
    private weak var shown: BrowserWorkspace?
    private var relayoutQueued = false

    package init(theme: EditorTheme, chrome: ChromeTheme) {
        self.theme = theme
        self.chrome = chrome
        super.init(frame: .zero)
        identifier = NSUserInterfaceItemIdentifier("browserTabStrip")
        clipsToBounds = true
        stack.orientation = .horizontal
        stack.spacing = 2
        // Equal widths are the unpinned tabs' own constraints (`update`).
        stack.distribution = .fill
        // Clipped rather than widening the strip: compact's widths come from
        // the strip's own width, so tabs wider than their plan — the address
        // well holds the site button, ✦ / 🔒, ↻ — would widen the strip,
        // then the plan, then the window, without end (AppKit's "more Update
        // Constraints in Window passes than there are views").
        stack.setClippingResistancePriority(.defaultLow, for: .horizontal)
        EditorHeaderView.style(plus, "plus", tip: KeyHints.help("New Tab", command: "browser.newPage"), color: theme.text, target: self, action: #selector(newTab), size: 11)
        plus.identifier = NSUserInterfaceItemIdentifier("browserNewTab")
        for view in [stack, plus] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        stackLeading = stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6)
        NSLayoutConstraint.activate([
            stackLeading,
            stack.topAnchor.constraint(equalTo: topAnchor, constant: 3),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -3),
            plus.leadingAnchor.constraint(equalTo: stack.trailingAnchor, constant: 4),
            plus.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -6),
            plus.centerYAnchor.constraint(equalTo: centerYAnchor),
            plus.widthAnchor.constraint(equalToConstant: 22),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -34),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func draw(_ dirtyRect: NSRect) {
        chrome.stripNS.setFill()
        dirtyRect.intersection(bounds).fill()
        // In the toolbar's row, compact: no rule under it.
        guard compactField == nil else { return }
        theme.text.withAlphaComponent(0.08).setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
    }

    /// Compact: `field` taken in as the page showing's tab (nil: given back,
    /// out of the row). Never moved while it is in the row — the address
    /// may be being typed into.
    package func host(_ field: NSView?) {
        guard field !== compactField else { return }
        if let old = compactField {
            fieldWidth?.isActive = false
            fieldWidth = nil
            stack.removeArrangedSubview(old)
            old.removeFromSuperview()
            old.setAccessibilityElement(false)
            old.identifier = nil
        }
        compactField = field
        stackLeading.constant = field == nil ? 6 : 0
        needsDisplay = true
    }

    /// Compact's widths for the strip as wide as it is now (`BrowserTabRow.compact`).
    private func compactPlan(pages: [BrowserSession], active: Int) -> BrowserTabRow.CompactPlan {
        BrowserTabRow.compact(
            width: Double(bounds.width) - 8, pages: max(pages.count, 1), active: max(active, 0), pinned: pages.map(\.isPinned),
            fold: compactFolded ? .always : .never)
    }

    package override func layout() {
        super.layout()
        guard compactField != nil else { return }
        let pages = shown?.pages ?? []
        let plan = compactPlan(pages: pages, active: shown?.activeIndex ?? 0)
        // Another style (titled ↔ its mark) is other views: made again, after this pass.
        if !pages.isEmpty, plan.styles != compactStyles, !relayoutQueued {
            relayoutQueued = true
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.relayoutQueued = false
                if self.compactField != nil { self.update(self.shown) }
            }
        }
        setCompactWidths(plan, active: shown?.activeIndex ?? 0)
    }

    private func setCompactWidths(_ plan: BrowserTabRow.CompactPlan, active: Int) {
        let index = max(active, 0)
        if let fieldWidth, plan.widths.indices.contains(index), abs(fieldWidth.constant - plan.widths[index]) > 0.5 {
            fieldWidth.constant = max(0, plan.widths[index])
        }
        for (page, width) in compactWidths where plan.widths.indices.contains(page) && abs(width.constant - plan.widths[page]) > 0.5 {
            width.constant = plan.widths[page]
        }
    }

    package func update(_ workspace: BrowserWorkspace?) {
        shown = workspace
        let pages = workspace?.pages ?? []
        let active = workspace?.activeIndex ?? -1
        titles = pages.map { Self.title(of: $0) }
        pinned = pages.map(\.isPinned)
        kept = pages.map(\.isKept)
        suspended = pages.map(\.isSuspended)
        // With two or more profiles, each tab its profile's colour.
        let profiles = Settings.shared.browserProfiles
        let showsProfiles = BrowserProfiles.showsProfiles(profiles)
        profileMarks = showsProfiles ? pages.map { BrowserProfiles.profile($0.profile, in: profiles).id } : []
        if let field = compactField { return updateCompact(pages, active: active, field: field, profiles: showsProfiles ? profiles : nil) }
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        // The unpinned tabs share the width equally; a pinned one is its mark alone.
        var firstWide: NSView?
        for (index, page) in pages.enumerated() {
            let tip = Self.tip(of: page, title: titles[index])
            let tab = BrowserTabView(
                title: titles[index], tip: tip, loading: page.isLoading, isActive: index == active, pinned: page.isPinned, suspended: page.isSuspended,
                kept: page.isKept, driven: page.driving != nil, theme: theme, select: { [weak self] in self?.onSelect?(index) }, close: { [weak self] in self?.onClose?(index) },
                menu: { [weak self] in self?.onMenu?(index) }, rename: { [weak self] in self?.onRename?(index) },
                toggleAccess: { [weak self] in self?.onToggleAccess?(index) })
            tab.identifier = NSUserInterfaceItemIdentifier("browserTab-\(index)")
            if showsProfiles { tab.markProfile(BrowserProfiles.profile(page.profile, in: profiles)) }
            stack.addArrangedSubview(tab)
            tab.heightAnchor.constraint(equalTo: stack.heightAnchor).isActive = true
            if page.isPinned {
                tab.widthAnchor.constraint(equalToConstant: Self.pinnedWidth).isActive = true
            } else {
                tab.widthAnchor.constraint(lessThanOrEqualToConstant: 220).isActive = true
                if let firstWide { tab.widthAnchor.constraint(equalTo: firstWide.widthAnchor).isActive = true } else { firstWide = tab }
            }
        }
    }

    /// Compact: the field the page showing's tab, the others as the plan
    /// says — titled, their marks alone, or in `N ▾`. The field stays where
    /// it is; the others are made again around it.
    private func updateCompact(_ pages: [BrowserSession], active: Int, field: NSView, profiles: [BrowserProfile]?) {
        for view in stack.arrangedSubviews where view !== field { view.removeFromSuperview() }
        compactWidths = [:]
        if field.superview !== stack { stack.addArrangedSubview(field) }
        if fieldWidth == nil {
            fieldWidth = field.widthAnchor.constraint(equalToConstant: 200)
            fieldWidth?.priority = BrowserTabView.compactPriority
            fieldWidth?.isActive = true
        }
        let plan = compactPlan(pages: pages, active: active)
        compactStyles = pages.isEmpty ? [] : plan.styles
        // The page showing's tab, to VoiceOver: its title, the address inside it.
        field.setAccessibilityElement(true)
        field.setAccessibilityRole(.group)
        field.setAccessibilityLabel("Page showing")
        field.setAccessibilityValue(pages.indices.contains(active) ? titles[active] : "New Tab")
        field.identifier = NSUserInterfaceItemIdentifier("browserTab-\(max(active, 0))")
        var before = 0
        for (index, page) in pages.enumerated() where index != active && plan.styles.indices.contains(index) && plan.styles[index] != .folded {
            let tab = BrowserTabView(
                title: titles[index], tip: Self.tip(of: page, title: titles[index]), loading: page.isLoading, isActive: false,
                pinned: page.isPinned, suspended: page.isSuspended, kept: page.isKept, driven: page.driving != nil, theme: theme,
                select: { [weak self] in self?.onSelect?(index) }, close: { [weak self] in self?.onClose?(index) }, menu: { [weak self] in self?.onMenu?(index) },
                rename: { [weak self] in self?.onRename?(index) }, toggleAccess: { [weak self] in self?.onToggleAccess?(index) },
                markOnly: plan.styles[index] == .icon, host: page.isPrivate ? "" : page.url?.host ?? "")
            tab.identifier = NSUserInterfaceItemIdentifier("browserTab-\(index)")
            if let profiles { tab.markProfile(BrowserProfiles.profile(page.profile, in: profiles)) }
            if index < active {
                stack.insertArrangedSubview(tab, at: before)
                before += 1
            } else {
                stack.addArrangedSubview(tab)
            }
            tab.heightAnchor.constraint(equalTo: stack.heightAnchor).isActive = true
            // Below a titled tab's own minimum for the moment its narrower self is being made.
            let width = tab.widthAnchor.constraint(equalToConstant: plan.widths[index])
            width.priority = BrowserTabView.compactPriority
            width.isActive = true
            compactWidths[index] = width
        }
        setCompactWidths(plan, active: active)
    }

    /// Each tab pinned or not, in order — the scenario's.
    package private(set) var pinned: [Bool] = []
    /// Each tab kept across tabs or not, in order — the scenario's (BROW-N8).
    package private(set) var kept: [Bool] = []
    /// Each tab suspended or not, in order — the scenario's.
    package private(set) var suspended: [Bool] = []
    /// Each tab's profile while its colour is drawn — the scenario's; empty with one profile.
    package private(set) var profileMarks: [String] = []
    /// A pinned tab's width: its mark alone.
    package static let pinnedWidth: CGFloat = 34

    /// A tab's tooltip: a pinned one's whole title first (its tab shows
    /// only its mark), a Private Page said so, then its address.
    private static func tip(of page: BrowserSession, title: String) -> String {
        var tip = page.isPrivate ? "Private Page — nothing of it is kept. " : ""
        if page.isKept { tip += BrowserKeptPage.stripTip }
        if page.isPinned { tip += "\(title) — pinned. " }
        if page.isSuspended { tip += "Suspended — it loads again when it shows. " }
        return tip + (page.url?.absoluteString ?? "")
    }

    /// What a pinned tab shows: its title's first letter or digit, as
    /// Safari does for a site without an icon — a globe when it has none.
    package nonisolated static func monogram(_ title: String) -> String? {
        let words = title.hasPrefix(privateMark) ? String(title.dropFirst(privateMark.count)) : title
        return words.first { $0.isLetter || $0.isNumber }.map { String($0).uppercased() }
    }

    package static func title(of page: BrowserSession) -> String { title(page.shownTitle, url: page.url, isPrivate: page.isPrivate) }

    /// A name typed in Rename Tab…, as the page keeps it: nil — the
    /// page's own title again — when it is empty or is that title.
    package nonisolated static func customTitle(_ typed: String, pageTitle: String) -> String? {
        let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty || name == pageTitle ? nil : name
    }

    /// A tab's words: its title, else its address, else New Tab — a
    /// Private Page's said plainly in front of them.
    package nonisolated static func title(_ title: String, url: URL?, isPrivate: Bool) -> String {
        let words: String
        if !title.isEmpty {
            words = title
        } else if let url {
            words = url.host.map { host in url.port.map { "\(host):\($0)" } ?? host } ?? url.lastPathComponent
        } else {
            words = "New Tab"
        }
        return isPrivate ? "\(privateMark) \(words)" : words
    }

    /// What a Private Page's tab begins with.
    package nonisolated static let privateMark = "Private ·"

    @objc private func newTab() { onNew?() }
}

/// One page's tab in the strip.
@MainActor
private final class BrowserTabView: NSView {
    private let select: () -> Void
    private let close: () -> Void
    private let tabMenu: () -> NSMenu?
    private let rename: () -> Void
    private let toggleAccess: () -> Void
    private let isActive: Bool
    private let isPinned: Bool
    private let isSuspended: Bool
    private let theme: EditorTheme
    private let closeButton = NSButton()
    private var hovering = false {
        // A pinned tab has no ✕: it stays open until unpinned.
        didSet {
            closeButton.isHidden = isPinned || !(hovering || isActive)
            window?.invalidateCursorRects(for: self)
        }
    }

    /// The ✕ takes the pointing hand while it shows, as a link would: it
    /// is a button on a tab that is itself pressed, and the arrow left it
    /// looking like part of the title.
    override func resetCursorRects() {
        super.resetCursorRects()
        guard !closeButton.isHidden, closeButton.superview === self else { return }
        addCursorRect(closeButton.frame, cursor: .pointingHand)
    }

    override func layout() {
        super.layout()
        window?.invalidateCursorRects(for: self)
    }

    init(
        title: String, tip: String, loading: Bool, isActive: Bool, pinned: Bool, suspended: Bool, kept: Bool = false, driven: Bool = false, theme: EditorTheme,
        select: @escaping () -> Void, close: @escaping () -> Void, menu: @escaping () -> NSMenu?, rename: @escaping () -> Void,
        toggleAccess: @escaping () -> Void = {}, markOnly: Bool = false, host: String? = nil
    ) {
        self.toggleAccess = toggleAccess
        self.select = select
        self.close = close
        self.tabMenu = menu
        self.rename = rename
        self.isActive = isActive
        self.isPinned = pinned
        self.isSuspended = suspended
        self.theme = theme
        super.init(frame: .zero)
        toolTip = tip
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(
            title + (kept ? ", locked" : "") + (pinned ? ", pinned" : "") + (suspended ? ", suspended" : "") + (driven ? ", an agent is using it" : ""))
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
        if pinned || markOnly {
            // Compact and narrow: its mark alone, as a pinned page's — the ✦ / 🔒 still said.
            layOutPinned(title: title, host: host, lock: markOnly && !pinned ? (kept, driven) : nil)
            return
        }
        let label = NSTextField(labelWithString: title)
        label.font = .systemFont(ofSize: 11.5, weight: isActive ? .medium : .regular)
        label.textColor = theme.text.withAlphaComponent(textAlpha)
        label.lineBreakMode = .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        // In front of the title: the spinner while loading, a moon while
        // suspended, the kept mark while kept (BROW-N8).
        let lead: NSView
        if suspended {
            lead = moonView()
        } else if !loading {
            // The page's ✦ / 🔒: who can see it, switched by a click.
            lead = accessChip(locked: kept, driven: driven)
        } else {
            let spinner = NSProgressIndicator()
            spinner.style = .spinning
            spinner.controlSize = .mini
            spinner.isHidden = !loading
            if loading { spinner.startAnimation(nil) }
            lead = spinner
        }
        let leads = true
        EditorHeaderView.style(closeButton, "xmark", tip: KeyHints.help("Close Tab", command: "browser.closePage"), color: theme.text, target: self, action: #selector(closeTab), size: 8)
        closeButton.isHidden = !isActive
        // Compact: the site's icon before its title, once it is known.
        let icon = NSImageView()
        icon.imageScaling = .scaleProportionallyDown
        if let host, !host.isEmpty {
            BrowserFavicons.image(host: host.lowercased()) { [weak icon] image in if let image { icon?.image = image } }
        }
        for view in [lead, icon, label, closeButton] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        let iconWidth: CGFloat = host?.isEmpty == false ? 12 : 0
        // Compact (a host given), the row's plan decides: never a width that pushes the window wider.
        let minimumWidth = widthAnchor.constraint(greaterThanOrEqualToConstant: 90)
        if host != nil { minimumWidth.priority = Self.compactPriority }
        NSLayoutConstraint.activate([
            lead.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            lead.centerYAnchor.constraint(equalTo: centerYAnchor),
            lead.widthAnchor.constraint(equalToConstant: leads ? 12 : 0),
            icon.leadingAnchor.constraint(equalTo: lead.trailingAnchor, constant: iconWidth > 0 ? 5 : 0),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: iconWidth), icon.heightAnchor.constraint(equalToConstant: 12),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: leads ? 5 : 0),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeButton.leadingAnchor.constraint(greaterThanOrEqualTo: label.trailingAnchor, constant: 4),
            closeButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            closeButton.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeButton.widthAnchor.constraint(equalToConstant: 16),
            minimumWidth,
        ])
    }

    /// Compact's widths: below what holds the window's size, so the row
    /// gives way when the browser narrows — never the window to the row.
    static let compactPriority = NSLayoutConstraint.Priority(480)

    /// Its profile's colour, a thin mark along its foot.
    func markProfile(_ profile: BrowserProfile) {
        let mark = NSView()
        mark.wantsLayer = true
        let (red, green, blue) = profile.color.rgb
        mark.layer?.backgroundColor = NSColor(srgbRed: red, green: green, blue: blue, alpha: 0.9).cgColor
        mark.layer?.cornerRadius = 1
        mark.translatesAutoresizingMaskIntoConstraints = false
        mark.setAccessibilityElement(false)
        addSubview(mark)
        NSLayoutConstraint.activate([
            mark.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6),
            mark.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            mark.bottomAnchor.constraint(equalTo: bottomAnchor),
            mark.heightAnchor.constraint(equalToConstant: 2),
        ])
        setAccessibilityLabel((accessibilityLabel() ?? "") + ", \(profile.name) profile")
        toolTip = "\(profile.name) profile — " + (toolTip ?? "")
    }

    /// How strongly its words show: the page showing, the rest, a
    /// suspended one dimmed.
    private var textAlpha: CGFloat { isSuspended ? 0.35 : isActive ? 0.95 : 0.6 }

    /// The access chip: 🔒 locked, ✦ open to the tab's agents (lit while one drives it).
    private func accessChip(locked: Bool, driven: Bool) -> NSButton {
        let chip = NSButton()
        chip.isBordered = false
        chip.image = NSImage(
            systemSymbolName: locked ? "lock.fill" : "sparkles", accessibilityDescription: locked ? "Locked: no agent can see it" : "This tab's agents can see it")?
            .withSymbolConfiguration(.init(pointSize: 9, weight: .medium))
        chip.contentTintColor = driven ? theme.info : theme.text.withAlphaComponent(locked ? 0.7 : 0.4)
        chip.toolTip = BrowserAccess.chipTip(locked: locked)
        chip.target = self
        chip.action = #selector(accessPressed)
        chip.identifier = NSUserInterfaceItemIdentifier("browserTabAccess")
        return chip
    }

    @objc private func accessPressed() { toggleAccess() }

    /// A suspended page's moon.
    private func moonView() -> NSImageView {
        let moon = NSImageView(image: NSImage(systemSymbolName: "moon.zzz", accessibilityDescription: "Suspended") ?? NSImage())
        moon.symbolConfiguration = .init(pointSize: 10, weight: .regular)
        moon.contentTintColor = theme.text.withAlphaComponent(0.5)
        return moon
    }

    /// A pinned tab: its mark alone, centred — no title, no ✕ (the
    /// title is its tooltip); a suspended one's mark dimmed, its moon in a corner.
    private func layOutPinned(title: String, host: String? = nil, lock: (kept: Bool, driven: Bool)? = nil) {
        let mark: NSView
        if let host, !host.isEmpty {
            // The site's icon, the monogram's globe until it comes.
            let image = NSImageView(image: NSImage(systemSymbolName: "globe", accessibilityDescription: nil) ?? NSImage())
            image.contentTintColor = theme.text.withAlphaComponent(textAlpha)
            image.imageScaling = .scaleProportionallyDown
            image.widthAnchor.constraint(equalToConstant: 14).isActive = true
            image.heightAnchor.constraint(equalToConstant: 14).isActive = true
            BrowserFavicons.image(host: host.lowercased()) { [weak image] icon in if let icon { image?.image = icon } }
            mark = image
        } else if let letter = BrowserTabStrip.monogram(title) {
            let label = NSTextField(labelWithString: letter)
            label.font = .systemFont(ofSize: 11.5, weight: .semibold)
            label.textColor = theme.text.withAlphaComponent(textAlpha)
            mark = label
        } else {
            let image = NSImageView(image: NSImage(systemSymbolName: "globe", accessibilityDescription: nil) ?? NSImage())
            image.contentTintColor = theme.text.withAlphaComponent(textAlpha)
            mark = image
        }
        mark.translatesAutoresizingMaskIntoConstraints = false
        addSubview(mark)
        NSLayoutConstraint.activate([
            mark.centerXAnchor.constraint(equalTo: centerXAnchor),
            mark.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        if let lock, !isSuspended, lock.kept || lock.driven {
            // Locked, or an agent using it: its mark in the corner, small.
            let badge = NSImageView(
                image: NSImage(systemSymbolName: lock.kept ? "lock.fill" : "sparkles", accessibilityDescription: nil) ?? NSImage())
            badge.symbolConfiguration = .init(pointSize: 7, weight: .medium)
            badge.contentTintColor = lock.driven ? theme.info : theme.text.withAlphaComponent(0.7)
            badge.translatesAutoresizingMaskIntoConstraints = false
            addSubview(badge)
            NSLayoutConstraint.activate([
                badge.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -3),
                badge.topAnchor.constraint(equalTo: topAnchor, constant: 3),
            ])
        }
        guard isSuspended else { return }
        let moon = moonView()
        moon.symbolConfiguration = .init(pointSize: 7, weight: .regular)
        moon.translatesAutoresizingMaskIntoConstraints = false
        addSubview(moon)
        NSLayoutConstraint.activate([
            moon.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -3),
            moon.topAnchor.constraint(equalTo: topAnchor, constant: 3),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    override func draw(_ dirtyRect: NSRect) {
        let box = bounds.insetBy(dx: 0, dy: 1)
        (isActive ? EditorPicker.surface(theme) : hovering ? theme.text.withAlphaComponent(0.04) : .clear).setFill()
        NSBezierPath(roundedRect: box, xRadius: 6, yRadius: 6).fill()
    }

    override func mouseEntered(with event: NSEvent) {
        hovering = true
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        hovering = false
        needsDisplay = true
    }

    /// A click selects; the second of a double-click renames (the first
    /// has selected it already). The strip drags nothing, so no press is taken.
    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 { rename() } else { select() }
    }
    /// Right-click (or ⌃-click): the page's menu.
    override func menu(for event: NSEvent) -> NSMenu? { tabMenu() }
    override func otherMouseUp(with event: NSEvent) { if event.buttonNumber == 2 { close() } }
    @objc private func closeTab() { close() }
}
