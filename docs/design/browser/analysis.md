# The browser as a feature of its own, with Safari's developer tools: the analysis

## Summary

- **The question.** Treat the browser as a complete feature: an entry on
  the left of the window, with developer tools of a real browser's
  level. What does that take, and where does it sit?
- **The scope, decided by the owner on 2026-12-06: Safari and WebKit
  only.** The engine is the system's WebKit, the tools are Safari's Web
  Inspector, and the yardstick is "what Safari gives a web developer".
  A page in Overterm is seen as Safari would render it, and debugged
  with Safari's tools; that is the chosen scope, not a limitation found
  later.
- **Where it stands.** The browser is a WKWebView column in the window's
  right slot (⇧⌘B), one set of pages per terminal tab, with a console
  strip, find, zoom, a masked camera, per-checkout cookie stores and 13
  agent tools. Web Inspector is already reachable (the toolbar's hammer)
  but as a guest: no key, no place of its own, nothing remembered.
- **How close to Safari it can get.** Of 49 Safari developer features
  listed in Section 2, 33 live in Web Inspector itself and come with it
  into a WKWebView; 16 live in Safari.app (Responsive Design Mode, the
  Develop menu, Developer settings, WebDriver, the Safari MCP server)
  and are not in WebKit. With the plan 25 are Safari's own in the
  window, 16 are built by Overterm, 3 wait on later decisions, 2 are
  not available (network throttling, a service worker's inspector) and
  3 are left to Safari, a click away.
- **Recommendation.**
  1. **Web Inspector, first-class**: docked in Overterm's own layout,
     opened by a key, remembered per page. Tried on this Mac: it docks
     into a view the app names, its tabs and dock side can be driven,
     and all eleven tabs load for a WKWebView.
  2. **What Safari.app adds, built by Overterm**: a Responsive Design
     Mode (viewport, pixel ratio, user agent, colour scheme: all four
     work on WKWebView here), and a small Develop menu (user agent,
     disable JavaScript and images, empty caches, page source).
  3. **What only Overterm can link**: a network log of its own (WebKit's
     private resource-load delegate reported every request of a test
     page, a POST's body included) that opens a request in the API
     client, a stack frame that opens the file in the editor, an error
     that goes to Ask Why.
  4. **Agents**: bring the tools to the level of Safari 27's own MCP
     server (17 tools: network, emulation, waits, dialogs, key presses),
     on script and delegates, with credentials masked or asked.
  5. **Open in Safari** for what stays Safari's: Responsive Design
     Mode's "Open with Simulator", feature flags, WebDriver. Only the
     address goes; cookies don't.
- **Placement.** A Browser entry in the left rail whose panel lists the
  checkout's pages, servers, pinned addresses and recently closed pages;
  the page itself shows in today's right-slot column (beside the terminal
  and the agent) or wide (the column zoomed, which exists), where a
  docked inspector has room. One workspace, one web view per page, shown
  in one place at a time.
- **Other people's work.** The browser's UX list (#78, eleven items) was
  merged in PR #308 on 2026-12-06; the gaps list (#94) is open with eight
  items outstanding, three of which (page basics G1, network G6, device
  viewport G5) are prerequisites of this plan. Section 9 flags each
  stage that meets them; Decision 11 asks how to share the work.
- **Spikes run (Section 10):** the inspector's private API answers,
  docks, switches tabs and dock side, and accepts a tab of the app's
  own; the resource-load delegate works; service workers register in a
  WKWebView on macOS 27.2; WebKit's automation session answers protocol
  commands sent from inside the app (contexts, script, screenshot,
  cookies), through selectors named "for testing";
  `WKWebExtensionController` loads a folder extension, but its content
  script and devtools page did not appear in a minimal host (unsettled).
  Nothing was downloaded or installed.
- **Decisions for the owner:** eleven, Section 11.

## 0. Scope and how this was checked

The owner's request (2026-12-06): treat the browser as a feature of its
own, add it as a new tab on the left, give it the developer tools of a
real browser, and analyse that in detail. This document is the analysis:
no app code, no build.

**Out of scope, decided by the owner on 2026-12-06:** Chromium is not
part of this feature, in any form. The analysis is of Safari and WebKit
only.

"A new tab on the left" is read here as an entry in the window's left
rail, as Docker's and Kubernetes' are. Section 4 covers the other
readings.

Each fact carries where it comes from:

- **[read]**: the code on `origin/main` at `355b154b`, or a primary
  source read on 2026-12-06 (the file or the URL is named; URLs are
  listed in Section 12).
- **[run]**: run on this Mac (macOS 27.2.1, Xcode 27.2, system WebKit
  22625.2.8, Safari 27.2) in a throwaway AppKit program with its own
  window, a local page on 127.0.0.1 and a non-persistent data store. The
  user's Overterm, browsers, profiles, cookies and history were not
  touched.
- **[unverified]**: not confirmed; the spike that would settle it is
  named.

Web pages were read through a fetcher that summarises; a quoted phrase
is as that tool returned it. WebKit's source was read on its `main`
branch, which is ahead of the WebKit in macOS 27.2; where the two may
differ it is said. Nothing was downloaded or installed.

## 1. Today, from the code

### 1.1 Where it is and what it belongs to

- The browser is a column in the window's right slot (`RightSlot.browser`),
  toggled by ⇧⌘B (`browser.toggle`); it shares the slot with the pane for
  changes, the pull request and usage, one at a time. **[read]**
  `Sources/OvertermShell/Window/TerminalWindowController+Browser.swift`
- The column holds the browser or the iOS simulator, one at a time
  (`BrowserColumnController.Mode`); its minimum width is 420 pt. It can
  be zoomed to fill the window beside the sidebar (`ZoomedColumn.browser`,
  the toolbar's Zoom Browser). **[read]**
  `Sources/OvertermShell/Browser/BrowserColumnController.swift`,
  `TerminalWindowController.swift:992`
- Each terminal tab has a `BrowserWorkspace`: its pages (the browser's
  own tabs) and which one shows. A page is a `BrowserSession`: one
  WKWebView. A background tab's pages sit in an off-screen window
  (`BrowserParking`), so they keep running and an agent can still use
  them. **[read]** `Sources/Overterm/Browser/BrowserWorkspace.swift`,
  `BrowserSession.swift`
- The columns' autosave key is `OvertermColumns.v5` in the code;
  CLAUDE.md still says `v4`. **[read]**
  `Sources/OvertermShell/Window/WindowList.swift:75`

### 1.2 What a person can do

| Thing | Today | Source |
|---|---|---|
| Pages (tabs) | New, close, select, duplicate, reopen the last ten closed (memory only); no drag reorder | **[read]** `BrowserWorkspace.swift`, docs/architecture.md, Browser |
| Session | Every page's address restored with the terminal tab (not `file:`) | **[read]** docs/architecture.md |
| History, bookmarks, suggestions | Back and forward only; no history list, no bookmarks, no address suggestions | **[read]** no such code under `Sources/Overterm/Browser` |
| Find, zoom | ⌘F/⌘G through `WKFindConfiguration`; ⌘+ ⌘− ⌘0 through `pageZoom`, kept per site | **[read]** `BrowserViewController.swift:606,633`, `BrowserZoom.swift` |
| Downloads | None: no `WKDownload` code; a link that only downloads does nothing | **[read]** grep of the browser's sources |
| File inputs | None: no `runOpenPanel` handler, so `<input type=file>` opens nothing | **[read]** same |
| `alert`, `confirm`, `prompt` | `alert` and `confirm` as sheets (answered at once for a parked page); `prompt` not handled | **[read]** `BrowserSession.swift:264-292` |
| HTTP auth, client certificates, untrusted certificates | No authentication-challenge handler: WebKit's default, which refuses | **[read]** same grep |
| Camera, microphone, location | No permission handler | **[read]** same |
| Passkeys | `PublicKeyCredential` exists in the page **[run]**; whether a ceremony completes in an ad hoc signed app is **[unverified]** (Spike P3) | |
| Data stores | One shared persistent store, or one per checkout (`browser.isolation`, `WKWebsiteDataStore(forIdentifier:)`); the eraser clears a site or everything | **[read]** `BrowserDataStores.swift` |
| Links that open here | ⌘-click in the terminal, Tab Info's and a pane's ports, the pull request pane's links, by `browser.openLinks` (local addresses here by default); placement by `BrowserLinks.placement` | **[read]** `Sources/OvertermCore/Browser/BrowserLinks.swift` |
| Console | An injected script reports `console.*`, uncaught errors, rejections; a strip counts errors; the open panel has level chips, a text filter, times, Preserve Log, 500 lines. No prompt to type JavaScript | **[read]** `BrowserSession.consoleScript`, `BrowserConsoleFilter.swift` |
| Network | Nothing: a failed `fetch` is seen only if the page logs it | **[read]** issue-tracker#94, BROW-G6; no network code |
| Device mode | None: the page is as wide as the column | **[read]** #94, BROW-G5 |
| Print, PDF | None | **[read]** no `printOperation`/`createPDF` |
| Camera (picture) | The toolbar's camera: the page as a PNG, secrets boxed out (`ScreenshotMask`), ⌥-click unmasked; no recording, no full-page capture | **[read]** `PaneScreenshot.swift`, `ScreenshotMask.swift` |
| Ask an agent | The toolbar's ✦ sends address, title, errors and a masked screenshot | **[read]** `TerminalWindowController+Browser.swift:400` |
| Reload on save | Off by default; a local page only | **[read]** `browser.reloadOnSave` |
| Simulator | Shares the column; one device per window; its own camera, masked by OCR | **[read]** `BrowserColumnController.swift`, docs/architecture.md, Simulator |

### 1.3 The Web Inspector today

- `BrowserSession` sets the private preference `developerExtrasEnabled`
  and the public `isInspectable`. The toolbar's hammer calls
  `BrowserViewController.showInspector()`, which reaches the web view's
  private `_inspector` and sends it `show`. A right-click's Inspect
  Element is the other way in. There is no menu item and no key.
  **[read]** `BrowserSession.swift:63-83`, `BrowserViewController.swift:109,870-880`
- ⌥⌘I, the usual key, is taken: Ghostty's own inspector binding eats it
  before the menu. **[read]** `Sources/Overterm/Settings/Keybindings.swift:294`
- The `browser` scenario checks one thing: after `showInspector()`, the
  web view's private `_isBeingInspected` becomes true within five
  seconds; then it sends `close`. **[read]**
  `Sources/OvertermE2E/E2ERunner.swift:1218-1233`
- Docked or a window? In the spike `show` docked the inspector at the
  bottom of the web view's superview, in a 1100×700 view and in a
  520×640 one alike, taking all but 160–200 pt of the height; `detach`
  moved it to a `_WKInspectorWindow`, `attach` brought it back.
  **[run]** In Overterm the page sits under Auto Layout between the
  toolbar and the console, and WebKit moves frames by hand; what the
  person gets there (a squeezed page, or a window, as the scenario's
  comment suggests) was not looked at, since the user's app is not to be
  opened. **[unverified]** (Spike P1, in the E2E app)
- Nothing about the inspector is remembered by Overterm: not that it was
  open for a page, not its side, not its size.

### 1.4 The agents' tools today

One MCP server on 127.0.0.1, a path and a bearer token per pane; the
browser's group has 13 tools. **[read]** `Sources/Overterm/Browser/BrowserMCP.swift:261-490`

| Tool | Returns |
|---|---|
| `browser_navigate` | The page's snapshot after loading a URL |
| `browser_snapshot` | Title, address, up to 8,000 characters of visible text, up to 300 controls each with a ref; a secret field says only that it is filled |
| `browser_click` | The snapshot after a click by ref (`el.click()`) |
| `browser_type` | The snapshot after setting a field's value, optionally submitting |
| `browser_screenshot` | A PNG of the viewport, masked unless `browser.agentScreenshotMasking` is off; asked first on a production-pinned tab |
| `browser_console` | The console's lines, optionally errors only |
| `browser_evaluate` | The value of JavaScript run in the page's own world |
| `browser_back`, `browser_reload` | The snapshot after |
| `browser_tabs`, `browser_tab_new`, `browser_tab_select`, `browser_tab_close` | The pages' list, or the snapshot of the one picked |

- Hosts: an agent keeps to `browser.agentHosts` (this Mac's own by
  default); any other host is asked through `MCPApprovals`, and a
  main-frame navigation to one is stopped before its request leaves
  (`AgentHosts`, `AgentHostGate`). A frame's, a `fetch`'s or an image's
  request is not held. **[read]** docs/architecture.md, Browser
- Not there: waiting for something, key presses, hover, select, file
  upload, dialogs, network, emulation, storage, performance, shadow
  roots and frames in the snapshot. **[read]** #94, BROW-G7 and G6
- A gap that stays whatever is built: `browser_evaluate` on an allowed
  host can read `localStorage` and non-HttpOnly cookies without a
  question. **[read]** `BrowserSession.evaluate`

### 1.5 What others have done or are doing here

- **#78, the browser's UX list (bahattincinic): done.** All eleven items
  were merged in PR #308 on 2026-12-06 14:13 UTC and the issue is
  closed: the address key from anywhere and ⌘K's rows (U3), live ports
  in the empty column (U4), link placement (U5), find and zoom (U12),
  the console's filters (U6), the page tab's menu and Reopen Closed Tab
  (U7), and the simulator's items (U2, U8–U11). **[read]** `gh pr view
  308`, `gh issue view 78`
- **#94, the gaps list (bahattincinic): open.** Ticked: site data and
  per-checkout stores (G8). The camera (G4) is on main (PR #300) though
  its line is unticked. Unticked: page basics — file picker, downloads,
  `prompt()`, HTTP auth, local untrusted certificates, camera and
  microphone (G1); network requests for people and agents (G6); the
  simulator's taps under Xcode 27 (G3); a phone or tablet viewport (G5);
  a better agent snapshot with waits and keys (G7); address history,
  suggestions, bookmarks (G9); reload on save's reach (G10); the
  simulator per tab (G11). **[read]** `gh issue view 94`
- **The owner's product review draft** (untracked, read only) lists,
  beyond those: an element picker that hands an element to an agent
  (BROW-N2), console errors and failed requests as tab attention with
  Ask Why (BROW-N3), an action trail of what an agent did (BROW-N5),
  device presets with side-by-side capture (BROW-N4), a storage and
  cookies panel (BROW-N7), simulator tools for agents (BROW-N1), and a
  checkout's working set of pages (FLOW-N5). **[read]**
  `docs/design/product-review/analysis.md`, Section 4.6
- **#61 and #62** (competitor lists) name the browser only for the
  screenshot button, which is done. **[read]**
- Merged and relied on below: screenshot masking (#309, #313), terminal
  text masking (#314), the camera (#300), the agents' sandbox (#305,
  #312).

## 2. Safari's developer tools as the target

What Safari gives a web developer, feature by feature; where each
lives; what a WKWebView in Overterm has of it today; what the plan would
give, and how. Web Inspector's side is from webkit.org/web-inspector and
WebKit's source; Safari's from Apple's Safari developer documentation
and release notes through 27.2; all read on 2026-12-06.

**Lives in** says who owns the feature:

- **Inspector**: in Web Inspector itself, WebKit's frontend. It comes
  with the inspector into any WKWebView.
- **Inspector, remote**: drawn by Web Inspector only when it inspects a
  target in another process. The inspector an app opens on its own web
  view is local: the frontend's `InspectorFrontendHost.isRemote` read
  false in the spike. **[run]**
- **Safari.app**: a Develop-menu command, a Safari setting or Safari's
  own UI, acting on Safari's tabs. Not in WebKit; an app has to build
  its own.

**Today**: "behind the hammer" means it is there once the inspector is
opened from the toolbar, with no key and no place of its own.

**How**: *inspector* (WebKit's own, opened through the private
`_WKInspector`), *public API*, *private API*, *own code*, *not possible*.

### 2.1 Web Inspector

On macOS 27.2 the frontend showed, for a local WKWebView, the tabs
Elements, Console, Sources, Network, Timelines, Storage, Graphics,
Layers, Audit, Search and Settings. **[run]**

| Safari feature | Lives in | Overterm today | With the plan | How |
|---|---|---|---|---|
| Elements: DOM tree, Styles, Computed | Inspector | behind the hammer | Safari's own, docked | inspector |
| Elements: Layout sidebar, grid and flex overlays | Inspector | behind the hammer | Safari's own | inspector |
| Elements: Font, Changes, Node (attributes, event listeners, accessibility) sidebars | Inspector | behind the hammer | Safari's own | inspector |
| Elements toolbar: colour scheme, reduced motion, increased contrast overrides | Inspector (while it is open) | behind the hammer | Safari's own; colour scheme also in Overterm's device mode | inspector; `appearance` for colour scheme **[run]** |
| Elements toolbar: print media, rulers, paint flashing, compositing borders | Inspector | behind the hammer | Safari's own | inspector |
| Element selection (crosshair) | Inspector | behind the hammer | Safari's own, with a key (⇧⌘C) | inspector; `-toggleElementSelection` **[run]** |
| Console: prompt, command-line API, `console.screenshot`, `record`, `takeHeapSnapshot` | Inspector | behind the hammer; Overterm's own strip logs without a prompt | Safari's own, with a key (⌥⌘C); the strip stays | inspector; `-showConsole` **[run]** |
| Console Snippets | Inspector | behind the hammer | Safari's own | inspector |
| Sources: debugger, stepping, scope chain, call stack | Inspector | behind the hammer | Safari's own | inspector |
| Breakpoints: JavaScript, symbolic, event, DOM, URL; exceptions, assertions, microtasks | Inspector | behind the hammer | Safari's own | inspector |
| Breakpoint options: condition, ignore count, log, evaluate, sound, probe | Inspector | behind the hammer | Safari's own | inspector |
| Local Overrides: request, response, Map to File, blocking | Inspector (while it is open) | behind the hammer | Safari's own | inspector |
| Inspector Bootstrap Script | Inspector | behind the hammer | Safari's own | inspector |
| Script blackboxing, pretty print, type information, code coverage | Inspector | behind the hammer | Safari's own | inspector |
| Source maps | Inspector | behind the hammer | Safari's own; and a stack frame opens the file in Overterm's editor | inspector; own code |
| Network: table, Preview, Headers, Cookies, Sizes, Timing, Security | Inspector (records while it is open) | behind the hammer | Safari's own; and Overterm's log, which records without the inspector | inspector; private API (`_WKResourceLoadDelegate`) |
| Network: HAR export and import, Preserve Log, Ignore Cache | Inspector | behind the hammer | Safari's own | inspector |
| Network throttling | Inspector, experimental: off in the frontend's settings and its backend command absent on 27.2 **[run]** | none | none | not possible on 27.2 |
| Timelines: Screenshots, Network, Layout & Rendering, Media & Animations, JavaScript & Events, CPU, Memory, JavaScript Allocations | Inspector | behind the hammer | Safari's own | inspector |
| Heap snapshots and comparison | Inspector | behind the hammer | Safari's own | inspector |
| Storage: cookies, local and session storage, IndexedDB | Inspector | behind the hammer; Overterm's eraser clears | Safari's own; a masked table for agents | inspector; public API (`WKHTTPCookieStore`) and script |
| Graphics: canvases, recordings, animations | Inspector | behind the hammer | Safari's own | inspector |
| Layers | Inspector | behind the hammer | Safari's own | inspector |
| Audit: accessibility and custom audits | Inspector | behind the hammer | Safari's own | inspector |
| Search across resources | Inspector | behind the hammer | Safari's own | inspector |
| Settings: General, Elements, Sources, Console, Blackbox, Experimental | Inspector | behind the hammer | Safari's own | inspector |
| Docking: left, bottom, right, detached | Inspector | WebKit's choice | Overterm's: bottom in the column, right when wide, remembered | private API (`_setInspectorAttachmentView:`, `-attach`, `-detach`) **[run]** |
| Device Settings: user agent | Inspector; documented for remote targets, a control is present for a local one on 27.2 **[run]** | behind the hammer, if shown (Spike P2) | Overterm's own | public API (`customUserAgent`) **[run]** |
| Device Settings: disable images, styles, JavaScript | Inspector; as above | as above | JavaScript and images Overterm's own; styles the inspector's | public API (`allowsContentJavaScript`); private (`_setLoadsImagesAutomatically:`) **[unverified]** |
| Device Settings: disable site-specific hacks, cross-origin restrictions; ITP and click-measurement debug; WebRTC options | Inspector, remote | none | cross-origin restrictions for local pages only, if wanted (Decision 5); the rest none | private API (`_setWebSecurityEnabled:`) **[unverified]** |
| Reload, Download Web Archive buttons | Inspector, remote | Overterm's own reload | Overterm's reload; Save as Web Archive | public API (`createWebArchiveData`) |
| A service worker's own inspector | Inspector (a target of its own); in Safari reached from Develop ▸ Service Workers | none | none at first | **[unverified]**: no API found that opens it from the app (Spike P2) |
| An extension tab in the inspector | Inspector | none | an "Overterm" tab, later | private API (`_WKInspectorExtension`) **[run]** |

### 2.2 What lives in Safari.app

| Safari feature | Lives in | Overterm today | With the plan | How |
|---|---|---|---|---|
| Responsive Design Mode: size presets, custom size by dragging, rotate | Safari.app | none | built | own code: the view's size **[run]** |
| Responsive Design Mode: pixel ratio | Safari.app | none | built | private API (`_setOverrideDeviceScaleFactor:`) **[run]** |
| Responsive Design Mode: Open with Simulator | Safari.app | the simulator is in the same column, apart from the page | built: open this address in the booted device | own code (`simctl openurl`) |
| Develop ▸ User Agent | Safari.app | none | built | public API **[run]** |
| Develop ▸ Show Web Inspector, JavaScript Console, Page Source, Page Resources | Safari.app | the hammer | built: menu items and keys | private API (`-show`, `-showConsole`, `-showResources`, `-showMainResourceForFrame:`) **[run]** for the first three |
| Develop ▸ Start Timeline Recording | Safari.app | none | built | private API (`-togglePageProfiling`), present **[run]**, not tried |
| Develop ▸ Start Element Selection | Safari.app | none | built | private API **[run]** |
| Develop ▸ Empty Caches | Safari.app | the eraser clears a site's data | built | public API (`removeData(ofTypes:)`) |
| Develop ▸ Open Page With (another browser, a simulator) | Safari.app | Open in Your Browser | built: Open in Safari, in Safari Technology Preview when installed, in the simulator | public API (`NSWorkspace`) |
| Develop ▸ Inspect Apps and Devices (devices, simulators, other apps) | Safari.app | none | not built: Safari does it, and lists Overterm's pages too | not possible in an app's inspector |
| Develop ▸ Service Workers, Web Extension Background Content | Safari.app | none | partly: with web extensions, if they come (Decision 7) | **[unverified]** |
| Settings ▸ Developer: disable local file and cross-origin restrictions, quirks; ITP debug | Safari.app | none | partly: see Device Settings above | private API |
| Settings ▸ Developer: allow unsigned extensions | Safari.app | none | with web extensions, if they come | public API (`WKWebExtensionController`, macOS 15.4) |
| Feature Flags | Safari.app | none | not built | not possible: WebKit's feature switches are not an app's to list **[unverified]** |
| WebDriver ("Allow remote automation", `safaridriver`) | Safari.app | none | not built: Overterm's agent tools are the app's automation | Section 3.5 |
| Safari's MCP server for agents (`safaridriver --mcp`, Safari 27) | Safari.app | 13 tools of Overterm's own | built to the same level | Section 6 |

### 2.3 The count, and what it does not say

Counted over the 49 rows: 33 live in Web Inspector and 16 in
Safari.app.

- Of the inspector's 33: 25 are Safari's own, in the window; 6 are
  Overterm's (docking, user agent, disabling JavaScript and images, the
  cross-origin switch if wanted, reload and web archive, the extension
  tab), because the inspector draws them only for a remote target or
  leaves them to the host; 1 is not available on this macOS
  (throttling); 1 is unsettled (a service worker's inspector).
- Of Safari.app's 16: 10 are built by Overterm; 3 wait on later
  decisions (extension background content, extension settings, the
  Developer settings that weaken a page); 3 are left to Safari
  (inspecting other devices and apps, feature flags, WebDriver).

What the table cannot say:

1. **Which inspector features work for a WKWebView is nowhere
   documented.** Apple names an in-app browser as the reason to make a
   web view inspectable, and lists no limits. **[read]** The tabs load
   and the backend answers for the commands probed (below) **[run]**; a
   walk through every tab by hand is Spike P2.
2. **What the local inspector's backend offers on 27.2** **[run]**
   (asked of the frontend's `InspectorBackend.hasCommand`): present are
   `Page.overrideUserAgent`, `Page.overrideSetting`,
   `Page.overrideUserPreference`, `Page.setEmulatedMedia`,
   `Network.getResponseBody`, `Network.addInterception`,
   `Network.setResourceCachingDisabled`, `Page.archive`,
   `Page.setBootstrapScript`, `Timeline.start`, `Heap.snapshot`,
   `Audit.run`, `Canvas.startRecording`, `LayerTree.layersForNode`,
   `Animation.startTracking`, the CPU, memory and script profilers, the
   breakpoint commands, `DOMStorage`, `IndexedDB`, `Page.getCookies`.
   Absent: `Network.setEmulatedConditions` (throttling),
   `Page.setScreenSizeOverride`.
3. **The inspector's overrides last while it is open.** Colour scheme,
   reduced motion, local overrides and the bootstrap script stop when
   the inspector closes. **[read]** What should outlive it (a device
   preset, a user agent) is Overterm's own to hold.
4. **Reduced motion, contrast and touch have no switch an app can
   reach.** WebKit's private headers declare none; a dark-appearance
   setter exists only among the "for testing" ones. **[read]** So those
   two overrides are the inspector's alone, and touch events are not
   emulated anywhere in Safari's desktop tools either.

## 3. Options, all on WebKit

### 3.1 Web Inspector made first-class

What the private API allows, from WebKit's headers **[read]**
(github.com/WebKit/WebKit, `Source/WebKit/UIProcess/API/Cocoa`) and from
the spike **[run]**:

| Need | API | Result here |
|---|---|---|
| Open, close, hide | `_WKInspector` `-show`, `-close`, `-hide`; `isVisible`, `isConnected`, `isFront`; `WKWebView._isBeingInspected` | **[run]** all answer; the states read true and false as expected |
| Dock or window | `-attach`, `-detach` | **[run]** `detach` makes a `_WKInspectorWindow` (1000×650), `attach` docks again |
| Dock where the app says | `WKWebView._setInspectorAttachmentView:` | **[run]** with a container named, WebKit put the inspector's view beside the container in the container's superview and resized the container (1100×700 to 1100×200), leaving the web view inside it alone |
| Dock side | `_attachRightForTesting`, `_attachLeftForTesting` (in the headers **[read]**, absent on macOS 27.2 **[run]**); the frontend's own `InspectorFrontendHost.requestSetDockSide('right')` | **[run]** evaluated in `inspectorWebView`, it was accepted and the frontend then reported `right` |
| Show a given tab | `-showConsole`, `-showResources` | **[run]** the frontend's selected tab became Console, then Sources |
| Element selection | `-toggleElementSelection`, `isElementSelectionActive` | **[run]** true after one call, false after the next |
| Reach the frontend | `-inspectorWebView` (a "for testing" header, present on 27.2) | **[run]** a WKWebView at `inspector-resource:///Main.html`; script evaluated in it reads the frontend's model (after a reload with the inspector open: three resources with status, method and header counts) |
| A tab of Overterm's own | `_WKInspectorExtensionHost` `-registerExtensionWithID:…`, `_WKInspectorExtension` `-createTabWithName:tabIconURL:sourceURL:…`, `-showExtensionTabWithIdentifier:…` | **[run]** registered; a tab named "Overterm" appeared in the tab bar, loading a page from the local server, and was shown; no error |
| Hear the inspector | `_WKInspectorDelegate` `-inspector:openURLExternally:`, `-inspectorFrontendLoaded:` | **[read]** not tried |

What it gives: Section 2.1, in the window, at no bundle cost, updated
with macOS.

What it costs and risks:

- **All of it is private API.** The app is signed ad hoc and not on the
  Mac App Store, so nothing forbids it; but a selector can go in any
  macOS release (two selectors the headers declare are absent on this
  one). Every call must be guarded by `responds(to:)`, as
  `showInspector` is, and must fall back to WebKit's own window.
  `inspectorWebView` and the dock-side call reach into the frontend's
  script: the most fragile part, to be used only where a fallback
  exists.
- **WebKit lays the docked inspector out by frames.** The attachment
  view must be a frame-based container the browser's own Auto Layout
  doesn't fight; the docked inspector took all but 200 pt of the height
  by default **[run]**, so Overterm must set the split itself or dock to
  the side, and needs the wide mode of Section 4 to have room.
- **A docked inspector and a viewport set by the view's size collide.**
  With the inspector docked, setting the web view to 390 pt wide left
  the page at 1100×100: WebKit owns the frame while docked **[run]**.
  Device mode must size a container the inspector is not attached to,
  or detach. (cmux says the same of its own browser. **[read]**)

Size: Stage 1 of Section 9, about a week.

### 3.2 Overterm's own panels and links on top

- **A network log.** The private `_WKResourceLoadDelegate`
  (`WKWebView._setResourceLoadDelegate:`) delivered, for the spike's
  page, a send, a response and a completion for the document, the
  stylesheet, the service worker's script, a `fetch`, a `fetch` that got
  a 404, each with its request and response headers; a POST arrived
  with its 24-byte JSON body in the request's `HTTPBody`. **[run]** It
  needs no script in the page, and it records whether or not the
  inspector is open, which the inspector's Network tab does not.
  - Its limits: no callback carries a response's body, and its header
    has a note that it "should be removed or replaced". **[read]** A
    response's body, where wanted, comes from a `fetch`/`XMLHttpRequest`
    wrapper in the page (visible to the page; blind to images, CSS and
    navigations) or, while the inspector is open, from the inspector
    itself. If the delegate goes, the fallback is the wrapper plus
    `PerformanceObserver` resource timing (addresses and timings, no
    headers).
  - What it is for: the strip's count of failed requests, Ask Why, a
    request opened in the API client, Copy as cURL, and the agents'
    network tools. Not a second Network tab: the inspector's is better
    for reading.
- **Device mode**, Overterm's Responsive Design Mode: viewport by the
  view's size **[run]**; pixel ratio by `_setOverrideDeviceScaleFactor:`
  (the page read 3 **[run]**); user agent by `customUserAgent` **[run]**;
  colour scheme by the view's `appearance` (light read false, dark true
  **[run]**); print media by `mediaType` **[run]**. Held per page and
  kept when the inspector closes.
- **A small Develop menu**: user agent, disable JavaScript
  (`WKWebpagePreferences.allowsContentJavaScript`, public), disable
  images, empty caches, page source, Save as Web Archive, Open in
  Safari.
- **Storage for agents**: cookies through `WKHTTPCookieStore`, storage
  keys by script, values masked (Section 6.3).
- **The links** of Section 5.2.

What cannot be built by an app on WKWebView: a debugger, a profiler, a
heap snapshot, styles with their cascade, a layers view. Those are the
inspector's, and stay there. Overterm's panels complement it; none
replaces a tab of it.

### 3.3 A tab of Overterm's own inside the inspector

The inspector accepts an extension and a tab from the host app
(`_WKInspectorExtension`, macOS 12 **[read]**); the spike's tab appeared
and loaded. **[run]** It could carry what Overterm adds (the request's
links, Ask Why) beside WebKit's own tabs, for people who live in the
docked inspector. Its page should be served by a scheme handler of the
app's (`_WKInspectorConfiguration` takes one **[read]**; not tried:
Spike P8), never from a local HTTP server. Later, and only if wanted:
the bottom panel Overterm already has does the same job without a
second private API.

### 3.4 Web extensions through `WKWebExtensionController`

- `WKWebExtensionController`, `WKWebExtension` and `WKWebExtensionContext`
  are public from macOS 15.4 **[read]** (Apple's WebKit documentation);
  the classes exist on this Mac **[run]**. Overterm's minimum is macOS
  15, so the feature would sit behind an availability check.
- They load an extension from a folder or an app-extension bundle,
  manifest version 2 or 3, with background content, content scripts,
  actions, popups and native messaging; the app supplies tabs and
  windows through protocols and a delegate. **[read]**
- In the spike a folder extension (manifest version 3, a content script,
  a `devtools_page`) loaded with no error and no unsupported API
  reported **[run]**; but its content script did not run in the page and
  its devtools panel did not appear in the inspector **[run]**. The host
  gave the controller no tabs, windows or delegate, so this settles
  nothing: Spike P4 builds the minimal host properly.
- Safari itself supports `devtools_page` and `devtools.panels.create`
  from Safari 16, but not `devtools.network.getHAR`,
  `network.onRequestFinished`, `elements.createSidebarPane` or
  `elements.onSelectionChanged`. **[read]** MDN browser-compat-data. A
  framework's devtools extension has to be one that runs in Safari;
  which do was not checked **[unverified]**.
- So: extensions are a spike, not a promise (Decision 7).

### 3.5 What WebKit itself offers agents

| Surface | What it is | State |
|---|---|---|
| Script in the page | `callAsyncJavaScript` in the page's world or a `WKContentWorld` of the app's own (public, macOS 11–12) | **[read]** in use: the snapshot, click, type, evaluate, the screenshot mask |
| Delegates | Navigation, dialogs, the resource-load delegate, `WKHTTPCookieStore`, `takeSnapshot`, `createPDF`, `createWebArchiveData` | **[read]**; partly in use |
| New in Safari 27's WebKit | `WKJSHandle` (a JavaScript object held across worlds), `WKContentWorldConfiguration` (a world that may read closed shadow roots, per-world inspectability), `WKSerializedNode` | **[read]** release notes; macOS 27 only, so behind availability checks |
| WebDriver, `safaridriver` | Apple's WebDriver server | **[read]** it automates Safari: each `safaridriver` "is capable of launching only the Safari version it's associated with", in isolated automation windows, one session at a time. No source says it can drive another app's web view **[unverified]** |
| Safari's MCP server | `safaridriver --mcp` (present in this Mac's `safaridriver --help` **[run]**), 17 tools, needs Safari's "Allow remote automation and external agents" | **[read]** Safari's own windows only. It is the yardstick for Section 6, not a component |
| WebKit's automation session | The private `_WKAutomationSession`: the engine side of WebDriver, which any app can host for its own web views. Its protocol (`Automation.json`) has commands for browsing contexts, navigation, script, mouse and keyboard interaction, screenshots, element layout, computed role and label, dialogs, file upload, cookies, permissions, virtual authenticators and web extensions | **[read]** headers and protocol; **[run]** below |
| The inspector's protocol | What Web Inspector speaks to the page: debugger, network with bodies, timelines, heap | No API hands an app a channel to its own web view's backend **[read]**. Two side doors: the frontend's script while the inspector is open **[run]**, and the automation protocol's `sendInspectorMessage` when a session permits inspector testing **[read]**, not tried (Spike P7) |

**The automation session, tried.** With the configuration marked
controlled by automation, a session made in the app and set on the
process pool, and the three selectors WebKit names "for testing"
(`_registerWebViewForTesting:`, `_dispatchMessageFromRemoteForTesting:`,
`_setMessageToFrontendHandlerForTesting:`), protocol messages sent from
inside the app were answered: `getBrowsingContexts` (the page's handle
and address), `evaluateJavaScriptFunction` (the title; and
`navigator.webdriver` read true), `takeScreenshot` (a PNG),
`getAllCookies`. `performMouseInteraction` returned success, but its
click did not reach the button it aimed at, in a window that was not
key; whether it produces a trusted event where it lands is not settled.
**[run]**

What that means:

- WebKit has, inside it, most of what a browser-automation tool needs,
  including the two things script can't do: input the page sees as the
  person's (if the click lands: Spike P7) and virtual authenticators for
  passkey tests.
- The only way in from the app itself is through selectors named for
  testing. Without them a session's commands arrive from an outside
  driver over the system's remote-inspector service **[read]**, which
  would open Overterm's pages to whatever drives it; not wanted.
- A page under a session is marked: `navigator.webdriver` is true, and
  WebKit may relax or tighten other things for it. A person's own page
  should not be put under one silently.
- So it is a candidate for the agents' second step, after a spike and a
  decision (Decision 9), not what the first tools are built on.

### 3.6 Open in Safari, the way out for what stays Safari's

- **What it is for**: Responsive Design Mode's own presets and Open with
  Simulator, feature flags, Safari's extensions, WebDriver, and Safari
  Technology Preview's newer WebKit.
- **How**: `NSWorkspace.open(_:withApplicationAt:…)` with the
  application found by bundle identifier (`com.apple.Safari`,
  `com.apple.SafariTechnologyPreview`, both named in WebKit's source
  **[read]**). Safari resolves on this Mac; Technology Preview is not
  installed here, so its row would be absent **[run]**.
- **What goes over**: the address, and nothing else. No public API
  writes Safari's cookies or session **[unverified]**: the page opens
  signed out, in the person's own Safari profile. The menu item should
  say so ("Open in Safari — signed out there").
- **The other direction needs nothing built**: since the pages are
  `isInspectable`, Safari's Develop menu lists them under this Mac
  **[read]**, and Safari's inspector on an Overterm page is a remote
  one, with the controls Section 2 marks "remote" (the whole Device
  Settings menu, Download Web Archive), on the page as it is in
  Overterm, signed in. Worth one line in the documentation.
- Today's toolbar has Open in Your Browser (the default browser). The
  plan adds Safari by name, since the tools being matched are Safari's.

### 3.7 Service workers in WKWebView on macOS

No Apple or WebKit page states macOS support; on iOS they are limited to
app-bound domains or an entitlement, and WebKit bug 206741 ("WKWebView
support for Service Workers") is still open. **[read]** In the spike, on
macOS 27.2 in an ad hoc built program with a non-persistent store,
`navigator.serviceWorker.register` on `http://127.0.0.1` succeeded, the
worker's script was fetched, and Cache Storage took a write. **[run]**
Not checked: macOS 15 (the minimum), a persistent per-checkout store, and
how the worker is inspected (Spikes P2, P5). `PushManager` was absent.
**[run]**

### 3.8 The options side by side

| | Inspector first-class (3.1) | Own panels and links (3.2) | Inspector tab (3.3) | Web extensions (3.4) | Automation session (3.5) | Open in Safari (3.6) |
|---|---|---|---|---|---|---|
| Gives | Section 2.1, in the window | Safari.app's part of Section 2.2, and the links | Overterm's links inside the inspector | Safari's extensions in Overterm's pages | Input, authenticators, maybe the inspector's protocol, for agents | What stays Safari's |
| API | private, guarded | public, two private calls | private | public (macOS 15.4) | private, "for testing" | public |
| State | works in the spike | works in the spike | works in the spike | loads; unsettled | answers; input unsettled | — |
| First version | about a week | 1–2 weeks a piece | a week | unknown until the spike | unknown until the spike | a day |
| Main risk | a selector removed by a macOS update | the resource-load delegate removed | little value over the bottom panel | devtools extensions need Safari builds | test-only selectors; pages marked automated | signed out; the person leaves the window |
| In the plan | Stage 1 | Stages 2, 4, 5, 6 | later | after Spike P4 | after Spike P7 | Stage 5 |

## 4. Placement and model

### 4.1 The readings of "a new tab on the left"

| Reading | What it is | Beside a terminal and an agent | Room for the inspector | Rules it meets |
|---|---|---|---|---|
| **R1. A rail entry** | `SidebarPanel.browser`: an icon in the left rail with a panel (pages, servers, pinned, recent), as Docker, Kubernetes and Terraform have. The page shows in the right slot, or wide | Yes: the column is beside the terminal as today | Wide mode: the whole window beside the sidebar | "A sidebar panel reads nothing while not on screen": the panel lists what models already hold. The right slot stays one slot. No new column, so no `OvertermColumns` bump |
| **R1b. A rail entry opening a page over the body** | A `WorkspaceOverlay.browser` declared as a `WorkspacePage`, as Docker's and Kubernetes' pages | No: a page covers the terminal | The most | A page is a declaration; but the same web view must leave the column for the page and come back, and "you watch what the agent does" is lost while covered |
| **R2. A tab kind** | A browser as a tab in the tab strip (and in the vertical tab list, which is also on the left), in its checkout's island | Only by switching tabs, or by a split (R3) | The whole body | A new tab goes through `addTab` and `NewTabGroup.placement`. But a `Tab` is a terminal throughout: `tab.terminal`, `tab.terminals`, sessions, suspension, close checks, the agents' bridge path per pane. A tab with no terminal touches all of them |
| **R3. A pane in a split** | A browser pane inside a terminal tab's `SplitTree`, as cmux does | Yes, arranged freely | As large as the split | `SplitTree` and `SplitHostView` hold terminals; `PaneHeaderView`, pane tags and tokens assume one. Large |
| **R4. The column only** | Today | Yes | 420 pt and up; cramped | — |

**Recommended: R1**, with wide mode as the room for the tools.

- It is what "as Docker's and Kubernetes'" means in this window: an icon
  in the rail, a panel that belongs to the checkout, a key.
- It keeps what makes a browser in a terminal worth having: the page
  beside the agent that changes it. R1b and R2 both hide the terminal.
- Wide mode exists (`ZoomedColumn.browser`); it needs a key, a row in
  the panel and the inspector's dock side chosen for it.
- R2 is the fuller "complete browser", and can come later as "Move to a
  Tab of Its Own" once a tab can hold something other than a terminal.
  That change is the tab model's, not the browser's, and is the largest
  single item in this document. R3 is the same size and gives less.

### 4.2 What a browser workspace belongs to

| Owner | For | Against |
|---|---|---|
| The terminal tab (today) | The agents' model rests on it: a path and a token per pane, "its own tab's browser"; two agents never share a current page | Pages go out of sight when the tab isn't selected; the same app open in three tabs of one checkout |
| The checkout (island) | Matches the data store (`browserCheckout(of:)`), the dev server, pinned addresses | Two agents in one checkout would act on one current page; a current page per pane would be needed anyway |
| The window | Simple | Mixes checkouts; the per-checkout store stops making sense |
| The app | One browser | Same, more so |

**Recommended: owned by the tab, seen by the checkout.** The workspace
stays the terminal tab's, so nothing in the bridge changes. The rail's
panel lists the pages of every tab of the selected tab's checkout,
grouped by tab; picking one selects its tab and shows it. What is per
checkout is what is not a live page: pinned addresses, history, the data
store, device presets. They live in Overterm's support folder through
`AppEnvironment`, never in the repository.

### 4.3 One page, two places, one web view

A WKWebView is in one view hierarchy at a time. That already holds: a
page is in the column or in `BrowserParking`, moved by
`BrowserViewController`. Wide mode moves nothing: it is the same column,
zoomed. So R1 needs no second host. If R1b or R2 is ever built the rule
is the same: one `BrowserViewController` per place, the session's web
view reparented when the place changes, never two web views for one page
(a second view is a second load, a second session and two consoles).

The inspector follows the page: its attachment view is a container in
the page's place, set when the page shows; a parked page's inspector is
closed and "was open" remembered, to open again when the page shows.

### 4.4 Profiles and data stores

Today: shared, or per checkout by a setting; the default is shared. For
a developer's browser the per-checkout store is the better default (two
worktrees of one app signed in apart), and a third kind is useful: a
throwaway store for one page ("Private Page", `nonPersistent()`).
Changing the default changes where people are signed in; it is the
owner's call (Decision 6). A removed worktree's store is never deleted
today (docs/architecture.md says so); the panel is the place to list
and remove them (`WKWebsiteDataStore.remove(forIdentifier:)`).

### 4.5 Keys

- ⇧⌘B stays: the column, beside the terminal.
- The rail entry gets an ⌥⌘ key like its neighbours (⌥⌘G, ⌥⌘N, ⌥⌘B,
  ⌥⌘R, ⌥⌘P, ⌥⌘J, ⌥⌘E are taken); the product review already counts four
  shortcuts on B (CON-U9), so not another B. To be picked against
  `KeyCommands`.
- The inspector: ⌥⌘I while the browser has the keyboard, taken by the
  browser's own key handling as ⌘F is (Ghostty eats ⌥⌘I only in a
  terminal); ⌥⌘C for the console, ⇧⌘C to pick an element, ⌃⌘R for
  Responsive Design Mode, as Safari has them. Each a `KeyCommands` entry.
- Wide mode: a `KeyCommands` entry for Zoom Browser, which has none.

### 4.6 The simulator

It stays the column's second mode and gains a row in the Browser panel
("Simulator", with the booted device's name), since the panel is where
"what can I look at for this checkout" is answered. Devices per tab
(G11) and taps under Xcode 27 (G3) are #94's and not part of this plan.

## 5. What "complete" means beyond the tools

### 5.1 A browser's basics

| Thing | State | What it takes on WKWebView | Whose |
|---|---|---|---|
| Pages, reopen closed, find, zoom | Done (#78) | Drag reorder is left | — |
| History, suggestions, pinned addresses | Missing | A per-checkout store of visited and pinned addresses in the support folder; the address field's completion | #94 G9; the rail panel (Stage 3) shows them |
| File picker, `prompt()`, HTTP auth, a local untrusted certificate, camera and microphone | Missing | Public delegate methods: `runOpenPanelWith`, `runJavaScriptTextInputPanel`, `didReceive challenge` (password, server trust, client certificate), `requestMediaCapturePermissionFor` | #94 G1 |
| Client certificates | Missing | The same challenge, with an identity picked from the keychain | Not listed anywhere; belongs with G1 |
| Downloads | Missing | `WKDownload` (macOS 11.3): ask where, show progress, never open by itself. Whether WebKit marks the file quarantined for an unsandboxed app is **[unverified]**; set `quarantineProperties` explicitly | #94 G1 |
| Passkeys and WebAuthn | Unknown | The API is in the page **[run]**; a ceremony in a third-party web view may need an entitlement an ad hoc signed app can't have **[unverified]** (Spike P3). Virtual authenticators for tests are in WebKit's automation protocol **[read]** (Section 3.5) | Later |
| Device mode: viewport, pixel ratio, user agent, colour scheme | Missing | Section 3.2: all four work **[run]**. Presets (phone, tablet, desktop, custom), rotate, and the camera at the preset's size | #94 G5 |
| Touch events | Missing | No switch in WebKit **[read]**; Safari's Responsive Design Mode doesn't emulate them either. Said in the device bar: "touch is not emulated; open in the simulator" | The simulator |
| Reduced motion, contrast | Missing | The inspector's Elements toolbar, while it is open **[read]**; no switch for an app **[read]** | Inspector |
| Network throttling, offline | Missing | Not in the inspector on 27.2 **[run]**. macOS's Network Link Conditioner is the system-wide tool; a proxy through `WKWebsiteDataStore.proxyConfigurations` (macOS 14) is possible in principle **[unverified]** and heavy | Not planned |
| Extensions | Missing | Section 3.4: a spike | Decision 7 |
| Print, PDF, web archive | Missing | `printOperation(with:)`, `createPDF`, `createWebArchiveData` (macOS 11), all public | Small; with the Develop menu |
| Picture, full-page picture, recording | Picture done, masked | Full page by `WKSnapshotConfiguration` over the document's height in strips, masked the same way; recording has no WebKit API (screen capture of the pane only) | Later |
| Service workers | Work on 27.2 **[run]** | Check macOS 15 and a persistent store (Spike P5) | — |

### 5.2 The links only Overterm can make

These are what a browser in this window has over Safari beside it. Each
is small once the panel it starts from exists.

- **A server → open here.** The tab's ports are offered today (the empty
  column, ⌘K). The same row for a container's published port (Docker's
  model has them), a Kubernetes port-forward (`KubeForwards`), a
  Compose stack on free ports (`ComposePorts`), and Activity's ports,
  each with its checkout's data store. The rail panel's "Servers"
  section is where they meet; every model already holds its list, so
  the panel reads nothing new.
- **A console error or a failed request → Ask Why.** The strip's error
  count becomes the tab's attention (BROW-N3 in the review draft), and
  one key hands the error, its stack, the request and the page's address
  to the tab's agent the ⌘L way, through `Secrets`.
- **A stack frame → the file at its line.** A console line or a stack
  frame carries a script URL, a line and a column. For a local page:
  fetch the script's source map (the `sourceMappingURL` comment or the
  `SourceMap` header), map to the original source, resolve that against
  the tab's checkout, and open it in Overterm's editor. Where there is
  no map, or the source isn't under the checkout, the link opens the
  inspector's Sources tab instead (`-showMainResourceForFrame:` or
  `-showResources`). Safari's inspector shows the source; only Overterm
  has the file itself beside it, with its language server and history.
- **An element → the agent, and the file.** Pick an element (the
  inspector's selection, or Overterm's own overlay) and hand its
  selector, its text, its box and a masked picture to the agent
  (BROW-N2); where a framework's development build exposes a source
  location, open the component's file **[unverified]** per framework.
- **A request → the API client.** A row of the network log becomes a
  request in the API client: its method, address, headers and body
  through the same path `CurlParser` feeds, as an unsaved `.bru` in the
  editor. A header value `Secrets` finds is not written into a file that
  is committed with the code: it becomes a keychain-backed variable, or
  is left out and said.
- **Cookies and storage, the Database client's way.** A table of the
  page's cookies and storage keys, values masked until Show (as
  `KubeSecretSession` does), in the bottom panel; clearing by site
  exists.
- **The page → the simulator.** "Open in Simulator" sends the address to
  the booted device in the same column (`simctl openurl`): Safari's Open
  with Simulator, one click nearer.
- **Review and tasks.** A review tab's "Open the App" row for the
  checkout that has the head, and New Task remembering the checkout's
  pinned page so a new worktree's browser opens on its own stack's port
  (FLOW-N5 in the review draft).

## 6. Agents

### 6.1 Today against Safari's own tools for agents

Safari 27 ships an MCP server (`safaridriver --mcp`) with 17 tools;
Apple's page lists them. **[read]** It drives Safari's own automation
windows, not an app's web view, so it is the measure here, not a part.

| Safari's tool | What it does | Overterm today | With the plan | How |
|---|---|---|---|---|
| `list_tabs`, `create_tab`, `switch_tab`, `close_tab` | Tabs | `browser_tabs`, `browser_tab_new`, `browser_tab_select`, `browser_tab_close` | has | — |
| `navigate_to_url` | Navigate | `browser_navigate`, `browser_back`, `browser_reload` | has | — |
| `wait_for_navigation` | Wait for a load | navigate waits; no tool to wait for anything else | `browser_wait` (a load, a selector, text) | script, delegate |
| `page_info` | Title, address, state | in the snapshot | has | — |
| `get_page_content` | The page as Markdown, HTML or JSON | `browser_snapshot`: text and controls of the top document | the snapshot through open shadow roots and same-origin frames, with states (checked, disabled, expanded); closed shadow roots on macOS 27 | script; `WKContentWorldConfiguration` **[read]** |
| `page_interactions` | Click, type, scroll, hover, key press | click and type, by script | scroll, hover, keys, select, by script events; input the page sees as the person's only through the automation session (Spike P7) | script |
| `browser_dialogs` | Alerts, confirms, prompts | answered at once for a parked page | read and answered by the agent | delegate |
| `evaluate_javascript` | Run script | `browser_evaluate` | has | — |
| `screenshot` | A PNG | `browser_screenshot`, masked | has; full page later | — |
| `browser_console_messages` | The console | `browser_console` | has | — |
| `list_network_requests` | Requests | none | `browser_network`: address, method, status, type, timing | private API (resource-load delegate) |
| `get_network_request` | One request: headers, body, timing | none | headers masked; request body; response body where the page's wrapper saw it; asked (Section 6.3) | the delegate; script |
| `set_viewport_size` | Viewport | none | `browser_emulate`: viewport, pixel ratio, user agent | own code; private API for the ratio |
| `set_emulated_media` | Colour scheme, reduced motion, print | none | colour scheme and print; reduced motion not possible from an app | public API |

What Overterm's tools have that Safari's don't: they act on the page the
person is looking at, signed in as the person is; a host gate
(`browser.agentHosts`); masked screenshots; and the page's checkout,
terminal and editor in the same server.

### 6.2 Beyond that list

- **The automation session** (Section 3.5) would add input events the
  page can't tell from a person's, file upload without a picker, virtual
  authenticators, and perhaps the inspector's protocol. It answers from
  inside the app only through test-named selectors, and it marks the
  page as automated. Spike P7, then Decision 9.
- **The inspector's protocol for agents** (a debugger, a timeline, a
  heap snapshot as tools): no supported channel. Not planned. An agent
  that needs a profile asks the person to record one in the Timelines
  tab; Overterm can hand the exported recording's summary over, later.
- **The simulator** has no agent tools (BROW-N1 in the review draft);
  outside this document.

### 6.3 What must never reach an agent unasked

Today's rules stay: hosts by `browser.agentHosts`, screenshots masked,
a production-pinned tab's screenshot asked, every write naming its tab
and agent. Network and storage tools add reads that carry credentials:

| Data | Rule proposed |
|---|---|
| Request and response headers | Listed with the values of `Authorization`, `Cookie`, `Set-Cookie`, `Proxy-Authorization` and any header `Secrets.isSecret` names replaced by a mask; a URL's query values that `Secrets` finds masked the same way. Unmasked: never through a tool |
| Request and response bodies | Asked once a run per host through `MCPApprovals`, then passed through `Secrets`' token shapes; on a production-pinned tab asked every time |
| Cookies | Names, domains, flags and expiry freely on an allowed host; values never (an agent that needs to act signed in already is, in the page) |
| `localStorage`, `sessionStorage`, IndexedDB | Keys freely on an allowed host; values asked, then masked by `Secrets` |
| A HAR, a web archive, a timeline recording | Each holds everything the page held. Written to the run's folder only, asked every time; the agent reads a summary, not the file |
| `browser_evaluate` | Unchanged on an allowed host, and said plainly in Settings: script in the page can read what the page can. On a production-pinned tab, asked |
| A page under an automation session | Only a page the agent opened, never the person's own without their yes: the page can see it is automated |

And never: a listening port for any of it beyond the bridge's own
token-guarded one, remote automation switched on for outside drivers,
or a tool that turns masking or the host gate off.

## 7. Security and privacy, footprint, testing, and the others

### 7.1 Security and privacy

- **Developer extras are on for every page**, an agent's included. The
  inspector shows the person HttpOnly cookies and every request: that is
  its purpose, and the person is the one looking. `isInspectable` also
  lists Overterm's pages in Safari's Develop menu for the same user.
  No change proposed; said in Settings ▸ Browser.
- **An inspector tab of Overterm's own** would load a page inside the
  inspector. It must come from a scheme handler of the app's, never
  from a local HTTP server, and must show only what the person may
  already see.
- **The network log holds credentials.** Memory only, capped per page,
  dropped with the page; never in the session file, never in a log.
  Shown to the person in full; to an agent by Section 6.3.
- **Disable cross-origin restrictions** is the one Develop setting that
  weakens a page's protection. If offered at all: per page, for local
  hosts only, shown in the address bar while on, never on by an agent.
- **Downloads** ask where, are marked quarantined, never open
  themselves, and an agent's click that starts one is asked.
- **HTTP auth and client certificates**: a password typed into the sheet
  is kept for the page's life only; nothing on disk (as #94 G1 says).
- **Web extensions**, if they come, run with what the person grants
  them, per checkout store; an extension is code from outside, so
  loading one is the person's act, never an agent's.
- **Open in Safari** hands an address to another app. A local address
  is harmless; for any other the query is the person's to send, as with
  Open in Your Browser today.
- **Per-checkout stores** keep two worktrees apart; they do not keep an
  agent from the person's session inside one checkout. The host gate
  does that.

### 7.2 Footprint

Nothing is bundled: the engine, the inspector and its frontend are the
system's. The app stays 173 MB **[run]**.

| | Memory | Start-up |
|---|---|---|
| Today | A web content process per page; not measured **[unverified]** (Spike P6) | None until the column opens |
| Inspector open | Its own web process, per inspected page **[unverified]** (P6) | Opens in about a second in the spike **[run]** |
| Network log | Capped (say 1,000 requests a page, bodies not kept by default) | None |
| Web extensions | A background page per extension **[unverified]** | — |

### 7.3 Testing

- The `browser` and `browserHosts` scenarios load local pages only and
  go through `AppEnvironment` (stores in memory, the run's own
  clipboard). New state (pinned addresses, history, the inspector's
  remembered side, device presets) must go through it too.
- **What the private API lets a test check** **[run]**:
  `_isBeingInspected`, the inspector's `isVisible`, the frames of the
  attachment container and of the inspector's view, and, through
  `inspectorWebView`, which tab the frontend shows. That is enough for
  "⌥⌘I opens it docked on the right in wide mode, and it is still open
  after a tab switch and back". A check that reads the frontend's script
  is a test's privilege, not the app's.
- **The network log** needs HTTP, which a `file:` page doesn't give: a
  small server of the tests' own on 127.0.0.1 (as `FakeKubeAPI` and
  `FakeDockerEngine` are), serving a page that fetches, fails and posts.
  The log's model is pure and unit-tested apart from WebKit.
- **Device mode**: the page reports `innerWidth`, `devicePixelRatio`,
  the user agent and the colour scheme to the test, as the spike's did.
- **Open in Safari** is recorded, not done, in an isolated run: no test
  opens the user's Safari.
- Never a real site, never synthetic input, never the user's Safari
  profile, history or cookies.
- Whether WebKit's inspector opens on CI's virtual Macs is
  **[unverified]**; E2E stays local, so it only matters if a unit test
  wants it.

### 7.4 How others place their browser and what tools they show

Read on 2026-12-06 from each product's own documentation or repository.

| Product | Where the browser is | Tools shown to the person | For agents |
|---|---|---|---|
| cmux | A split pane beside the terminal, with its own tabs | Safari's Web Inspector (⌥⌘I, ⌥⌘C); its inspector's split can't be combined with viewport emulation | A CLI: navigate, wait, click, fill, snapshot, cookies, storage, console, errors |
| Wave Terminal | A "web" block in the block layout | Developer tools from the block's menu; a mobile user-agent choice | Not confirmed |
| Warp | None found: links open in the default browser | — | — |
| Zed | None: Markdown and SVG preview only | — | — |
| VS Code | An editor tab (or the side group, or a window) | Developer tools from the browser's toolbar; Add Element to Chat, Add Console Logs to Chat | Ten tools; the agent sees the person's pages only after Share with Agent; its own pages are ephemeral |
| Cursor | A separate window or an inline pane | Element selection that forwards DOM information | Navigate, click, type, scroll, screenshot, console, network |
| Windsurf | A preview as an editor tab | Send Element; console errors as pending context | — |
| Polypane | Its own app: several synced viewports per tab | Its own cross-pane panels (Elements, Console, Network, Storage, Outline, Meta, Accessibility) beside the engine's tools | An MCP server over stdio, 30 tools, off by default; running script asks |
| Responsively | Its own app: mirrored devices | An elements inspector across devices | An MCP server |
| Claude Code's desktop app | A Browser pane beside the session | Element selection | Screenshots, DOM reads, clicks, forms; a clean profile apart from the person's browser |

What this says:

- Among terminals, a browser is a pane beside the terminal (cmux) or a
  block; nobody has it as a rail entry with a panel of the checkout's
  servers.
- cmux, the nearest peer, shows Safari's Web Inspector as this plan
  does, and has the same collision between the docked inspector and a
  set viewport.
- The pattern others have and Overterm lacks is the hand-off from the
  page to the agent: an element, the console's errors. Overterm has the
  ✦ for a whole page; the element and the failed request are Section
  5.2's.
- Nobody gives a network log that opens in an API client, a stack frame
  that opens in the same window's editor, or a server list drawn from
  Docker and Kubernetes. Those are Overterm's to make.

## 8. Recommendation

In order of what a person would notice:

1. **Web Inspector, first-class.** A key, a docked place (bottom in the
   column, right in wide mode), remembered per page; the hammer stays.
   This alone puts 25 of Section 2's 49 features in the window as
   Safari's own.
2. **The Browser entry in the left rail** (R1) with wide mode, so the
   tools have room and the feature has a home.
3. **A network log of Overterm's own**, for its links: Ask Why, the API
   client, Copy as cURL, the agents' network tools.
4. **Responsive Design Mode and a Develop menu of Overterm's own**: what
   Safari.app adds to the inspector, rebuilt on WKWebView.
5. **The links** of Section 5.2: stack frame to editor first.
6. **Agents at the level of Safari's own MCP tools**, on script and
   delegates.
7. **Open in Safari** (and Safari Technology Preview when installed)
   for what stays Safari's.
8. **Later, each on its own decision**: web extensions, the automation
   session for agents, an Overterm tab inside the inspector, a browser
   as a tab of its own.

Said plainly: the tools inside Overterm's window are Safari's, on
Safari's engine, and that is the scope chosen. A page is seen as Safari
and every WebKit browser would show it. What Safari.app has beyond the
inspector, Overterm rebuilds in its own way or hands to Safari; network
throttling is the one common tool neither gives on this macOS.

## 9. Stages

Each is a PR-sized step. Sizes are rough. "Meets #94" marks a stage
that overlaps an unticked item of bahattincinic's list; Decision 11.

| Stage | What | Size | Meets |
|---|---|---|---|
| 0 | Spikes P1 and P2 (Section 10): the inspector inside Overterm's own layout; its tabs walked by hand | 1–2 days | — |
| 1 | **Inspector first-class**: a frame-based attachment container; ⌥⌘I, ⌥⌘C, ⇧⌘C and View menu items (`KeyCommands`); open, side and size remembered per page; closed when parked, opened again when shown; WebKit's own window as the fallback when a selector is missing; `browser` scenario checks | ~1 week | — |
| 2 | **Network log**: a pure `BrowserNetworkLog` fed by the resource-load delegate (script fallback); failed requests in the strip's count and a list in the bottom panel; Copy as cURL; `browser_network` with headers masked | 1–2 weeks | **#94 G6** |
| 3 | **Rail entry and panel**: `SidebarPanel.browser`; pages by tab for the checkout; servers from the models that hold them; pinned and recent addresses per checkout; data stores listed, a removed worktree's removable; a key for wide mode; the simulator's row | 1–2 weeks | #94 G9 in part |
| 4 | **Responsive Design Mode**: presets, custom size, rotate, pixel ratio, user agent, colour scheme, in a container the inspector isn't attached to; the camera at the preset's size; `browser_emulate` | ~1 week | **#94 G5** |
| 5 | **Develop menu**: Show Web Inspector, Console, Page Source; Start Element Selection, Start Timeline Recording; user agent; disable JavaScript and images; Empty Caches; Save as Web Archive, PDF, Print; Open in Safari, in Safari Technology Preview, in the simulator | ~1 week | — |
| 6 | **Links**: (a) stack frame → editor through source maps; (b) request → API client; (c) error or failed request → tab attention and Ask Why; (d) element → agent. Four small PRs | 2–3 weeks in all | review draft's BROW-N2, N3 |
| 7 | **Agents at Safari's level**: wait, scroll, hover, keys, select, dialogs; the snapshot through shadow roots and frames with states; one request's detail, storage and cookies by Section 6.3 | 1–2 weeks | **#94 G7** |
| — | **Page basics** (file picker, downloads, `prompt()`, HTTP auth, certificates): needed before the browser can be called complete | — | **#94 G1**, theirs |

Later, each on a decision of its own:

- Web extensions: after Spike P4 (Decision 7).
- The automation session for agents: after Spike P7 (Decision 9).
- An "Overterm" tab inside Web Inspector: after Spike P8, if people live
  in the docked inspector.
- A browser as a tab of its own (R2): when the tab model can hold a
  non-terminal.

Stages 1 to 7 are nine to thirteen weeks of one person. Stages 1, 2 and
3 can be released one by one.

## 10. Spikes

### 10.1 Run for this document (2026-12-06, macOS 27.2.1)

Throwaway AppKit programs (Objective-C), each with its own window shown
without being made key, a page served from 127.0.0.1 by a local file
server, a non-persistent data store. Five runs of ten to twenty seconds.

| # | Question | Result |
|---|---|---|
| R1 | Does `_inspector` answer, and to what? | `show`, `close`, `hide`, `attach`, `detach`, `connect`, `showConsole`, `showResources`, `toggleElementSelection`, `togglePageProfiling`, `showMainResourceForFrame:`, `inspectorWebView`, the extension-host methods: present. `_attachRightForTesting`, `_attachLeftForTesting`, `isAttached`: absent |
| R2 | Does the inspector dock in an app's own view? | Yes: by default a sibling of the web view, at the bottom, taking all but 160–200 pt; with `_setInspectorAttachmentView:` a sibling of the named container, which WebKit resizes. `detach` and `attach` move it between a window and the dock. Dock side set through the frontend's `requestSetDockSide` |
| R3 | Which tabs and backend commands does a local WKWebView's inspector have? | All eleven tabs; `isRemote` false; the commands of Section 2.3; no throttling command |
| R4 | Can Overterm add its own tab to the inspector? | Yes: `registerExtensionWithID`, `createTabWithName`, `showExtensionTabWithIdentifier` all succeeded; the tab appeared and loaded a local page |
| R5 | Does `_WKResourceLoadDelegate` give the page's requests? | Yes: document, stylesheet, worker script, a `fetch`, a 404; request and response headers; a POST's body (24 bytes) in `HTTPBody`. No response bodies |
| R6 | Service workers in a WKWebView on macOS? | Registered on `http://127.0.0.1`; Cache Storage wrote. `PushManager` absent |
| R7 | Emulation from the app? | Viewport by frame: yes (390 wide read 390), but not while the inspector is docked to the same view (read 1100×100). Pixel ratio 3 by `_setOverrideDeviceScaleFactor:`: yes. User agent: yes. Colour scheme by `appearance`: yes both ways. Print media by `mediaType`: yes. Touch: no |
| R8 | `WKWebExtensionController`? | The classes exist; a folder extension and its context loaded without error. Its content script did not run and its devtools panel did not appear, in a host that supplied no tabs, windows or delegate: unsettled (P4) |
| R9 | Does WebKit's automation session answer from inside the app? | Yes, through the three "for testing" selectors: `getBrowsingContexts`, `evaluateJavaScriptFunction` (`navigator.webdriver` true), `takeScreenshot`, `getAllCookies` answered. `performMouseInteraction` returned success but its click did not reach the button, in a window that was not key: unsettled (P7) |
| R10 | Safari and Safari Technology Preview here? | `com.apple.Safari` resolves; Technology Preview is not installed; `safaridriver --help` lists `--mcp` |

### 10.2 To run

Nothing here needs a download or an install.

| # | Settles | How | Size |
|---|---|---|---|
| P1 | What the inspector does inside Overterm's real layout, and that a frame-based container tames it | In the E2E app (`OVERTERM_E2E`), a scratch branch | half a day |
| P2 | Which inspector features work for a WKWebView: Timelines recording, heap snapshots, local overrides, the Audit tab, what the Device Settings control shows for a local target, how a service worker is inspected | By hand in the spike's window, a checklist | half a day |
| P3 | Whether a passkey ceremony completes in an ad hoc signed app's web view | A local page calling `navigator.credentials.create` | 2 hours |
| P4 | Whether a web extension's content script and devtools page work with a proper host (tabs, windows, delegate, permissions) | Extend the spike | 1 day |
| P5 | Service workers on macOS 15 and with a per-checkout persistent store | The spike on a macOS 15 machine or VM | 2 hours, needs the machine |
| P6 | Memory per page and for the inspector | The spike with a few pages, `footprint` on the exact pids | 2 hours |
| P7 | The automation session: does its mouse and keyboard input land, and as trusted events; what else changes for a page under it; does `sendInspectorMessage` reach the inspector's backend; do virtual authenticators work | Extend the spike, in a key window the person clicks into themselves | 1 day |
| P8 | The inspector extension tab served from a scheme handler through `_WKInspectorConfiguration`, and talking back to the app | Extend the spike | half a day |

## 11. Decisions for the owner

1. **How far, within WebKit.**
   - (a) The inspector first-class, and nothing else.
   - (b) That, plus what Safari.app adds rebuilt by Overterm (Responsive
     Design Mode, a Develop menu) and the network log with its links.
   - (c) (b), plus web extensions and the automation session now.
   - **Recommended: (b).** (a) leaves out everything that is Safari's
     and not WebKit's; (c) rests on two things the spikes have not
     settled.

2. **Placement.**
   - (a) R1: a rail entry and panel; the page in the right slot or wide.
   - (b) R1b: a page over the body, as Docker's.
   - (c) R2: a browser as a tab in the strip.
   - (d) R3: a pane in a split.
   - **Recommended: (a).** It keeps the page beside the agent, needs no
     new column or tab kind, and wide mode already exists. (c) later, as
     a change to the tab model.

3. **What a browser belongs to.**
   - (a) The terminal tab, as today, and the panel shows a checkout's
     pages across its tabs.
   - (b) The checkout.
   - (c) The window.
   - **Recommended: (a).** The agents' isolation (a path and token per
     pane, one current page per tab) rests on it; the checkout owns only
     what isn't a live page.

4. **The right-slot column and ⇧⌘B.**
   - (a) Keep both; add a key for wide mode and one for the rail entry.
   - (b) Replace the column with a page or a tab.
   - **Recommended: (a).** ⇧⌘B is known, and the column is the
     beside-the-terminal view the rest depends on.

5. **Private API.**
   - (a) Use it, guarded, each with a fallback: `_inspector` and its
     methods, `_setInspectorAttachmentView:`, `_WKResourceLoadDelegate`,
     `_setOverrideDeviceScaleFactor:`; the frontend's script only for
     the dock side; nothing named "for testing" in the app.
   - (b) (a), and also the Develop switches that weaken a page
     (`_setWebSecurityEnabled:` for local hosts).
   - (c) Public API only: the hammer as today, a script-based network
     log, no pixel ratio.
   - **Recommended: (a).** Two private calls are in use already; the app
     is not on the App Store; every use degrades to today's behaviour.
     The frontend's script and the test-named selectors are the line.

6. **Profiles.**
   - (a) Keep the default shared; per checkout by the setting.
   - (b) Make per checkout the default, with a CHANGELOG line, and add
     Private Page.
   - (c) (a) plus Private Page only.
   - **Recommended: (b).** Two worktrees of one app on one address is
     the case this window exists for; local sign-ins are cheap to redo.
     It moves where people are signed in once, so it is yours to call.

7. **Web extensions.**
   - (a) Promise nothing; run Spike P4; decide then.
   - (b) Build `WKWebExtensionController` support now (macOS 15.4+).
   - (c) Never; Safari has them, and Open in Safari is the answer.
   - **Recommended: (a).** The spike's minimal host settled nothing, and
     an extension must be one that runs in Safari.

8. **Device mode.**
   - (a) Overterm's own Responsive Design Mode: presets, custom size,
     rotate, pixel ratio, user agent, colour scheme; touch and reduced
     motion said to be missing; Open in Simulator beside it.
   - (b) None; Open in Safari and its Responsive Design Mode.
   - **Recommended: (a).** Responsive Design Mode lives in Safari.app,
     not in WebKit, so nothing comes for free; all of (a) works on
     WKWebView, and it is #94's G5, wanted anyway.

9. **The agents' surface and its asks.**
   - (a) Safari's own tool list as the level (Section 6.1), on script
     and delegates, with Section 6.3's masks and asks.
   - (b) (a), and the automation session for an agent's own pages once
     Spike P7 has settled it, behind a setting that is off by default
     and held when edited outside.
   - (c) No new agent tools until the people's side is done.
   - **Recommended: (a) now; (b) is a second decision after the spike.**
     The session's way in is test-named, and it marks pages as
     automated.

10. **Safari as the way out.**
    - (a) "Open in Safari" by name (and in Safari Technology Preview
      when installed), the address only, saying it opens signed out; a
      line in the documentation on inspecting Overterm's pages from
      Safari's Develop menu.
    - (b) Only today's Open in Your Browser.
    - **Recommended: (a).** A day's work, and it is the honest answer
      for the four features left to Safari.

11. **Coordination with #94** (#78 is done).
    - (a) #94 stays as it is with bahattincinic; this plan's stages 2, 4
      and 7 wait for G6, G5 and G7.
    - (b) Those three move into this plan; G1, G3, G9, G10 and G11 stay.
    - (c) The shapes are agreed first (the network log's model and its
      source, device mode's container), then whoever is free builds
      each; G1 is asked to come early, since "complete" waits on it.
    - **Recommended: (c).** G6 and G5 decide how stages 2 and 4 are
      built, so they should not be built twice or apart; the issue is
      his, so the question is yours to ask. Nothing in #94 was edited
      for this analysis.

## 12. Sources

Read on 2026-12-06 unless a date is given.

Overterm, `origin/main` at `355b154b`:

- `Sources/Overterm/Browser/` (`BrowserSession.swift`,
  `BrowserViewController.swift`, `BrowserWorkspace.swift`,
  `BrowserMCP.swift`, `BrowserDataStores.swift`, `BrowserZoom.swift`,
  `ScreenshotMask.swift`, `PaneScreenshot.swift`)
- `Sources/OvertermShell/Browser/BrowserColumnController.swift`,
  `Sources/OvertermShell/Window/TerminalWindowController+Browser.swift`,
  `WorkspacePages.swift`, `WindowList.swift`
- `Sources/OvertermCore/Browser/BrowserLinks.swift`,
  `Sources/OvertermCore/Tabs/WorkspaceOverlay.swift`,
  `Sources/Overterm/Sidebar/SidebarParts.swift`,
  `Sources/Overterm/Settings/SettingsSchema.swift`, `Keybindings.swift`
- `Sources/OvertermE2E/E2ERunner.swift:1205-1240`
- docs/architecture.md, Browser and Simulator
- Overcraft-hq/issue-tracker #94, #78, #61, #62; Overcraft-hq/overterm
  PR #308; the owner's untracked `docs/design/product-review/analysis.md`

Web Inspector:

- https://webkit.org/web-inspector/ and its pages: `elements-tab`,
  `console-object-api`, `console-command-line-api`, `console-snippets`,
  `sources-tab`, `javascript-breakpoints`, `url-breakpoints`,
  `event-breakpoints`, `local-overrides`, `inspector-bootstrap-script`,
  `script-blackboxing`, `network-tab`, `timelines-tab`, `layers-tab`,
  `audit-tab`, `device-settings`, `web-inspector-interface`,
  `web-inspector-settings`
- https://github.com/WebKit/WebKit/tree/main/Source/WebInspectorUI/UserInterface:
  `Base/Main.js`, `Base/Setting.js`, `Views/NetworkTableContentView.js`,
  `Views/StorageTabContentView.js`, `Views/OverrideDeviceSettingsPopover.js`

Safari:

- https://developer.apple.com/documentation/safari-developer-tools/ and
  its pages: `web-inspector`, `develop-menu`, `responsive-design-mode`,
  `developer-settings`, `feature-flag-settings`,
  `inspect-apps-and-devices`, `enabling-inspecting-content-in-your-apps`,
  `webdriver`, `connecting-an-ai-agent-to-safari`
- https://developer.apple.com/documentation/safari-release-notes (26.0,
  26.2, 26.4, 27.0, 27.2)
- https://webkit.org/blog/13936/enabling-the-inspection-of-web-content-in-apps/
- https://developer.apple.com/documentation/webkit/testing-with-webdriver-in-safari,
  https://developer.apple.com/documentation/webkit/about-webdriver-for-safari
- https://developer.apple.com/safari/technology-preview/

WebKit's API:

- https://developer.apple.com/documentation/webkit/wkwebextensioncontroller,
  `…/wkwebextension`, `…/wkwebextensioncontext`, and the pages for
  `callAsyncJavaScript`, `WKContentWorld`, `takeSnapshot`, `createPDF`,
  `createWebArchiveData`, `customUserAgent`, `pageZoom`, `mediaType`,
  `isInspectable`, `WKDownload`, `WKHTTPCookieStore`,
  `WKWebsiteDataStore/init(forIdentifier:)`, `proxyConfigurations`,
  `WKContentRuleList`, `WKURLSchemeHandler`
- https://developer.apple.com/documentation/appkit/nsworkspace/open(_:withapplicationat:configuration:completionhandler:)
- https://github.com/WebKit/WebKit/tree/main/Source/WebKit/UIProcess/API/Cocoa:
  `_WKInspector.h`, `_WKInspectorIBActions.h`, `_WKInspectorPrivate.h`,
  `_WKInspectorPrivateForTesting.h`, `_WKInspectorDelegate.h`,
  `_WKInspectorConfiguration.h`, `_WKInspectorExtension.h`,
  `_WKInspectorExtensionHost.h`, `_WKInspectorExtensionDelegate.h`,
  `_WKRemoteWebInspectorViewController.h`, `_WKResourceLoadDelegate.h`,
  `_WKResourceLoadInfo.h`, `_WKAutomationSession.h`,
  `_WKAutomationSessionConfiguration.h`, `_WKAutomationSessionDelegate.h`,
  `_WKAutomationDelegate.h`, `WKProcessPoolPrivate.h`,
  `WKWebViewPrivate.h`, `WKWebViewConfigurationPrivate.h`,
  `WKPreferencesPrivate.h`
- https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/Automation/Automation.json,
  `WebAutomationSession.h`;
  `Source/JavaScriptCore/inspector/remote/RemoteAutomationTarget.h`,
  `remote/cocoa/RemoteInspectorCocoa.mm`;
  `Source/WTF/wtf/cocoa/RuntimeApplicationChecksCocoa.mm`
- https://bugs.webkit.org/show_bug.cgi?id=206741 (service workers in
  WKWebView), https://developer.apple.com/forums/thread/773539
- https://github.com/mdn/browser-compat-data,
  `webextensions/api/devtools.json`

Other products:

- https://github.com/manaflow-ai/cmux, https://cmux.com/docs/browser-automation,
  its `skills/cmux-browser/SKILL.md`
- https://github.com/wavetermdev/waveterm, https://docs.waveterm.dev/customwidgets
- https://docs.warp.dev/ (terminal documentation, first two thirds)
- https://zed.dev/docs/
- https://code.visualstudio.com/docs/debugtest/integrated-browser,
  https://code.visualstudio.com/docs/agents/run/browser-tools
- https://cursor.com/changelog/2-0 and the browser tool's page its docs
  redirect to
- https://docs.windsurf.com/windsurf/previews (redirects)
- https://polypane.app/docs/, `…/developer-tools/`, `…/automation/`
- https://github.com/responsively-org/responsively-app
- https://code.claude.com/docs/en/desktop

This Mac: macOS 27.2.1 (26B131), Xcode 27.2, WebKit 22625.2.8.11.9,
Safari 27.2; the spikes of Section 10.1.
