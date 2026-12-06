# The browser as a feature of its own, with developer tools: the analysis

## Summary

- **The question.** Treat the browser as a complete feature: an entry on
  the left of the window, and developer tools nearly at Chrome's level.
  What does that take, on which engine, and where does it sit?
- **Where it stands.** The browser is a WKWebView column in the window's
  right slot (⇧⌘B), one set of pages per terminal tab, with a console
  strip, find, zoom, a masked camera, per-checkout cookie stores and 13
  agent tools. WebKit's Web Inspector is already reachable (the toolbar's
  hammer) but as a guest: no key, no place of its own, nothing remembered.
- **What "Chrome-level" can mean.** Of 55 Chrome DevTools panels and
  tools compared (Section 2), Web Inspector in a WKWebView covers 19
  fully, 19 partly and 17 not at all, and it inspects WebKit, not Blink:
  a layout or performance problem that exists only in Chrome can't be
  seen in it. Literal Chrome DevTools needs Chromium, and there are only
  two ways to it: bundle it (CEF, about 106–141 MB compressed per
  architecture on top of today's 173 MB app, five helper apps, a C++
  layer, a new Chromium every two weeks) or drive a Chrome the person
  already has.
- **Recommendation: a hybrid (Option E).**
  1. WebKit stays the built-in engine, and Web Inspector becomes
     first-class: docked in Overterm's own layout, opened by a key,
     remembered. Tried on this Mac: it docks inside the app's view, its
     dock side and tabs can be driven, and Overterm can add a tab of its
     own to it.
  2. Overterm builds the few panels that only it can link to the rest of
     the app: a network log (WebKit's private resource-load delegate
     delivered every request and response of a test page here, a `fetch`
     and a 404 included), device mode, and the links to the editor, the
     API client and Ask Why.
  3. A **Chrome lane** for what WebKit can't give: "Open in Chrome with
     DevTools" starts the person's installed Chrome with a profile folder
     of Overterm's, driven over a pipe (never a port), in Chrome's own
     window; later the agents' tools can run against that page over the
     DevTools protocol (traces, heap snapshots, throttling, coverage).
  4. Chromium is not embedded now. The Chrome lane shows whether Blink
     in the window is worth its size and its release cadence.
- **Placement.** A Browser entry in the left rail whose panel lists the
  checkout's pages, servers, pinned addresses and recently closed pages;
  the page itself shows in today's right-slot column (beside the terminal
  and the agent) or wide (the column zoomed, which exists), where a
  docked inspector has room. One workspace, one web view per page, shown
  in one place at a time. A browser as a tab in the tab strip is the
  alternative; it is not recommended first (Section 4).
- **Other people's work.** The browser's UX list (#78, eleven items) was
  merged in PR #308 on 2026-12-06; the gaps list (#94) is open with eight
  items outstanding, three of which (page basics G1, network G6, device
  viewport G5) are prerequisites of this plan. Section 9 flags each
  stage that meets them; Decision 11 asks how to share the work.
- **Spikes run (Section 10):** the inspector's private API answers,
  docks into a view the app names, switches tabs and dock side, and
  accepts an inspector extension tab; service workers register in a
  WKWebView on macOS 27.2; the resource-load delegate works;
  `WKWebExtensionController` loads a folder extension, but its content
  script and its devtools page did not appear in a minimal host
  (unsettled). Nothing was downloaded or installed.
- **Decisions for the owner:** eleven, Section 11.

## 0. Scope and how this was checked

The owner's request (2026-12-06): treat the browser as a feature of its
own, add it as a new tab on the left, give it developer-tools capability
nearly at Chrome's level, and analyse that in detail. This document is
the analysis: no app code, no build.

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
is as that tool returned it. Nothing was downloaded or installed: no CEF,
no Chromium, no Chrome. What needs a download is a spike that waits for
the owner's yes (Section 10).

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
| Passkeys | `PublicKeyCredential` exists in the page **[run]**; whether a ceremony completes in an ad hoc signed app is **[unverified]** (Spike P4) | |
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

## 2. The capability matrix against Chrome DevTools

Chrome's side is from developer.chrome.com/docs/devtools; Web
Inspector's from webkit.org/web-inspector and Safari's release notes
through 27.2, all read on 2026-12-06. The WebKit reference has no page
for the Storage or Graphics tabs; Apple's Web Inspector overview is the
only primary description of those.

How to read it:

- **Web Inspector (A)** is what a person gets once the inspector is
  first-class. It is reachable today through the hammer, so the column
  is also "today, as a guest".
- **Overterm's own today** is what the browser's own chrome gives without
  opening the inspector.
- **Own panel (D)** is what Overterm could build on WKWebView itself.
- Options **B** (Chromium embedded) and **C** (the person's Chrome) give
  every row in full, since they are Chrome DevTools; in C they show in
  Chrome's window, not Overterm's. They have no column.

Levels: full, part, none.

| Chrome DevTools | Web Inspector (A) | Overterm's own today | Own panel (D) could add |
|---|---|---|---|
| Elements: DOM tree, Styles, Computed | full (Elements tab) | none | not worth building |
| Layout pane, grid and flex overlays | full | none | — |
| Event Listeners | full (Node panel, per-listener breakpoints) | none | — |
| DOM breakpoints | full | none | — |
| Properties | full (Node panel) | none | — |
| Accessibility pane and full tree | part (a node's accessibility data; no tree view documented) | none | a tree for agents, from script |
| Fonts | full (Font panel, variable axes) | none | — |
| Console | part (no live expressions documented) | part (log, levels, filter, Preserve Log; no prompt) | a prompt |
| Sources: debugger, stepping, scopes, async stacks | full | none | cannot be built |
| Breakpoint kinds | full (JS, DOM, event, URL, symbolic; no Trusted Type kind) | none | cannot |
| Local overrides | full, broader (response and request, Map to File) | none | part (`WKURLSchemeHandler` only for custom schemes) |
| Snippets | full (Console Snippets) | none | — |
| Workspaces, automatic workspace folders | none | none | **the editor is the workspace** (Section 5) |
| Source maps | full | none | part: a stack frame mapped to a file |
| Ignore list | full (script blackboxing) | none | — |
| Pretty print | full | none | — |
| Network: list, headers, bodies, timing, initiator | full (Network tab) | none | part: list, headers, status, timing; bodies **[unverified]** |
| Throttling, offline | none | none | none in WebKit; a local proxy **[unverified]** |
| Request blocking | part (a blocking override) | none | part (`WKContentRuleList`) |
| HAR export, import | full | none | export without bodies |
| WebSocket frames | part (frame view not documented) | none | part (a script wrapper) |
| Edit and resend | none | none | **to the API client** (Section 5) |
| Copy as cURL | part (not in the reference) | none | full, from the log |
| Performance: flame chart, live metrics, CPU throttling | part (Timelines; no CPU throttling, no field data) | none | cannot |
| Performance monitor | part (while recording) | none | — |
| Memory: heap snapshots, allocation timeline, sampling | part (snapshots, comparison, dominators; no sampling) | none | cannot |
| Application: storage | part (cookies, local and session storage, IndexedDB; no Cache Storage pane documented) | eraser only | cookies (`WKHTTPCookieStore`), storage by script |
| Service workers | part (a separate inspectable target) | none | none |
| Manifest, background services | none | none | manifest by fetch |
| Security: origins, certificates | part (per request) | none | the page's certificate |
| Privacy: third-party cookies | part (ITP debug mode) | none | — |
| Lighthouse | part (Audit tab: accessibility and custom audits; no performance or SEO score) | none | none |
| Recorder | none | none | an agent's action trail (BROW-N5) |
| Rendering: paint flashing, layer borders | full (Elements toolbar) | none | — |
| Emulate colour scheme, reduced motion, contrast | full for the three (Elements toolbar) | none | colour scheme **[run]**; the others **[unverified]** |
| Emulate vision deficiencies | none | none | a CSS filter, approximate |
| Sensors: location, orientation | none | none | location by script override, approximate |
| Device mode: viewport | none in a WKWebView's inspector (Responsive Design Mode is Safari's own) **[unverified]** | none | full by the view's size **[run]** |
| Device mode: pixel ratio | none | none | full by private API **[run]** |
| Device mode: user agent | part (Device Settings menu, present for a WKWebView target **[run]**) | none | full, `customUserAgent` **[run]** |
| Device mode: touch | none | none | none (`ontouchstart` stays absent **[run]**) |
| Coverage | part (JS only, "fade unexecuted code") | none | none |
| Issues | none | none | — |
| Animations | part (Graphics tab, Media & Animations timeline) | none | — |
| Layers | full | none | — |
| CSS overview | none | none | by script, approximate |
| WebAuthn virtual authenticators | none | none | none |
| Media | part | none | — |
| Autofill | none | none | — |
| AI assistance | none | the ✦ (page to an agent) | **an agent with the page, the code and the terminal** |
| Changes | part (CSS only) | none | — |
| Search across sources | full | none | the checkout's search exists |
| Network conditions | part (user agent only) | none | — |
| Developer resources | none | none | — |
| Protocol monitor | none | none | — |

Counted over the 55 rows: Web Inspector is full on 19, part on 19 and
none on 17. Of the seventeen, four matter little here (autofill, AI
assistance, developer resources, the protocol monitor); the thirteen
that matter are workspaces, throttling, edit-and-resend, manifest and
background services, the recorder, vision deficiencies, sensors, the
three device-mode rows (viewport, pixel ratio, touch), issues, CSS
overview and WebAuthn. Overterm's own panels can close viewport, pixel
ratio, and in its own way the workspace, resend, recorder and AI rows;
throttling, sensors, WebAuthn and touch stay missing on WebKit.

What Web Inspector has that Chrome lacks: user-written audits, canvas
recordings (`console.record()`), breakpoint actions (probe, sound,
ignore count), an inspector bootstrap script that runs before any page
script, request overrides and redirects, a type profiler. **[read]**
webkit.org/web-inspector

Three things the matrix cannot say:

1. **It is another engine.** Web Inspector shows what WebKit does. A
   developer whose users are on Chrome sees WebKit's layout, WebKit's
   JavaScript engine and timings, WebKit's set of web APIs (no Web
   Bluetooth, WebUSB or WebHID; `PushManager` absent in the spike
   **[run]**), and WebKit's bugs. The Elements, Console, Sources and
   Network work is mostly portable; performance, memory and rendering
   work is not.
2. **Which inspector features appear for a WKWebView target is not
   documented.** The frontend loaded all its tabs for the spike's page
   and the frontend's document held its Device Settings control **[run]**;
   no primary page
   gives a per-feature list **[unverified]** (Spike P2 walks the tabs by
   hand).
3. **Tooling beside the panels.** React, Vue and Redux DevTools are
   browser extensions for Chrome and Firefox; in WebKit they hang on
   Section 3.6.

## 3. Engine and tools options

### 3.1 Option A — WKWebView, with Web Inspector made first-class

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
| A frontend the app hosts with its own transport | `_WKRemoteWebInspectorViewController` | **[read]**; the class is present **[run]**. Meant for remote targets, not for the app's own web view |

What A gives: the 19 full and 19 part rows of Section 2, in the window,
at no bundle cost, updated with macOS.

What it costs and risks:

- **All of it is private API.** The app is signed ad hoc and not on the
  Mac App Store, so nothing forbids it; but a selector can go in any
  macOS release (two selectors the headers declare are absent on this
  one). Every call
  must be guarded by `responds(to:)`, as `showInspector` is, and must
  fall back to WebKit's own window. `inspectorWebView` and the dock-side
  call reach into the frontend's script: the most fragile part, to be
  used only where a fallback exists.
- **WebKit lays the docked inspector out by frames.** The attachment
  view must be a frame-based container the browser's own Auto Layout
  doesn't fight; the docked inspector took all but 200 pt of the height
  by default **[run]**, so Overterm must set the split itself or dock to
  the side, and needs the wide mode of Section 4 to have room.
- **A docked inspector and a viewport set by the view's size collide.**
  With the inspector docked, setting the web view to 390 pt wide left
  the page at 1100×100: WebKit owns the frame while docked **[run]**.
  Device mode must size a container the inspector is not attached to,
  or detach. (cmux says the same of its WKWebView browser. **[read]**)
- **What a web developer targeting Chrome loses**: Section 2's three
  points. No Chrome-only bug is visible; performance numbers are
  WebKit's; no Lighthouse; no network throttling.

Size: stage 1 of Section 9, about a week.

### 3.2 Option B — Chromium embedded (CEF)

- **What it is.** The Chromium Embedded Framework: Blink in an `NSView`
  the app owns, real Chrome DevTools, and the DevTools protocol in
  process without a port (`CefBrowserHost::SendDevToolsMessage`,
  `ExecuteDevToolsMethod`, `AddDevToolsMessageObserver`). **[read]** CEF,
  `include/cef_browser.h`
- **Size.** The arm64 minimal distribution is 105.6 MB (156.0.34,
  `.tar.xz`) to 140.9 MB (158.0.7, `.tar.bz2`) compressed; x64 117–149
  MB. **[read]** cef-builds index. The unpacked framework is roughly
  250–300 MB per architecture **[unverified]** (Spike D1, a download).
  Overterm.app is 173 MB today **[run]**; a universal build would more
  than triple.
- **App structure.** The framework under `Contents/Frameworks` and five
  helper apps (Helper, Alerts, GPU, Plugin, Renderer) beside it; the
  app's `NSApplication` subclass must implement `CefAppProtocol`; the
  library is loaded at run time, not linked. **[read]** CEF's
  `README.redistrib.txt`, `cef_application_mac.h`. Overterm's bundle is
  made by a script from a SwiftPM build; CEF's docs name CMake and Bazel
  only. Overterm's application class and its run loop would change for
  every window, not only the browser's.
- **Signing.** CEF's guide covers Developer ID with notarization: sign
  inside out, hardened runtime, `allow-jit` on the renderer and GPU
  helpers. How an ad hoc signed CEF app behaves is not documented
  **[unverified]** (Spike D1); `make install` re-signs with
  `$SIGN_IDENTITY`, which would have to sign the framework, its
  libraries and five helpers in order.
- **Language.** C++ over a C API. The only Swift binding found
  (lvsti/CEF.swift) stopped at Chrome 95 in 2021. **[read]** An
  Objective-C++ layer of Overterm's own is the realistic way.
- **DevTools in the window.** `ShowDevTools` opens DevTools as another
  browser whose placement is a `CefWindowInfo`, which on macOS takes a
  parent view **[read]**; whether it draws correctly parented in a view
  beside the page is **[unverified]** (Spike D1).
- **Cadence.** Chrome has shipped a stable release every two weeks since
  153 (2026-09-08), with security fixes between. **[read]**
  developer.chrome.com/blog/chrome-two-week-release. CEF marks every
  other milestone stable and updates by hand, "so there will likely be a
  delay". **[read]** CEF, branches page. This repository pins Ghostty,
  tree-sitter and the notes' scripts by hash and bumps them when a
  weekly check opens an issue; a browser engine two to four weeks behind
  is an unpatched browser. Embedding Chromium means a release of
  Overterm at Chromium's pace for as long as the feature exists.
- **Memory and start-up.** Chromium brings its own browser services, a
  GPU process and a renderer per site, where WKWebView uses processes
  the system already has. No number was measured **[unverified]**
  (Spike D1).
- **Licence.** CEF is BSD 3-clause **[read]**; Chromium's third-party
  notices (hundreds) would join `Resources/licenses` and
  `AcknowledgementsTests`; the official builds leave out proprietary
  codecs (H.264, AAC) **[unverified]**.
- **Two engines.** WKWebView would stay for the notes' reading view, the
  Excalidraw canvas and anything else that is the app's own UI; cookies
  and stores would not be shared between the engines.
- **Alternatives.** Electron is an application runtime, not a view for
  an AppKit app **[unverified]**; Ultralight is a WebKit fork for game
  UI **[read]**; Ladybird is in alpha without an embedding API **[read]**;
  Servo is not Chrome. None is Chrome DevTools.

What B gives: every row of Section 2, in the window, with agents on the
full protocol. It is the only option that meets "Chrome-level, inside
Overterm" literally. Size: six to ten weeks to a first version, then a
standing cost every two weeks.

### 3.3 Option C — a Chrome the person already has, over the DevTools protocol

- **How.** Start the installed Chrome (this Mac has Google Chrome and
  Brave **[run]**, seen by name only) with `--user-data-dir=<a folder of
  Overterm's>` and `--remote-debugging-pipe`: the protocol on file
  descriptors 3 and 4, JSON messages split by a NUL byte. **[read]**
  Chromium, `content_switches.cc`, `devtools_pipe_handler.cc`. No port
  is opened, so no other process on the Mac can attach.
- **Chrome's own rule helps.** Since Chrome 136 the debugging switches
  are ignored for the default profile folder; a separate
  `--user-data-dir` is required anyway. **[read]**
  developer.chrome.com/blog/remote-debugging-port. Chrome 144 added a
  way into the real profile after the person approves a dialog in
  Chrome; Overterm should never use it.
- **Shown as Chrome's own window (C1).** The page and its DevTools are
  Chrome's: every row of Section 2, no size, no cadence to follow
  (Chrome updates itself). The protocol's `Target.openDevTools` (marked
  experimental) opens DevTools for a target **[read]**. What breaks:
  it is another window of another app, outside the right slot, the tab
  it belongs to and Presentation Mode; Chrome's first-run and sign-in
  prompts must be switched off by flags; where Chrome isn't installed
  the feature isn't there.
- **Mirrored in Overterm (C2).** A headless Chrome draws no window; the
  protocol's `Page.startScreencast` sends frames as base64 images that
  must each be acknowledged, and `Input.dispatchMouseEvent`,
  `dispatchKeyEvent` and `insertText` send input back. **[read]**
  devtools-protocol. What breaks **[unverified]**: frame rate and
  latency (images over JSON), no audio, and the host must rebuild IME,
  drag and drop, file pickers, context menus, permission prompts and the
  cursor. A remote desktop for a local page: not worth building as the
  main view; acceptable as a thumbnail of what an agent's Chrome is
  doing.
- **Chrome's DevTools frontend inside Overterm.** The frontend is a web
  app (the npm package `chrome-devtools-frontend`, about 69 MB unpacked,
  published daily). Its documented hosted mode needs Chrome started with
  a debugging port and is opened "in a regular Chrome tab". **[read]**
  devtools-frontend, `docs/get_the_code.md`. Running it in a WKWebView
  is not something any primary source claims **[unverified]** (Spike D2);
  it would need a local WebSocket-to-pipe bridge and tracks Chromium's
  tip. Not recommended.
- **Chrome for Testing** is Google's build for automation: versioned, no
  auto-update, 200.4 MB zipped for arm64, and it keeps honouring the
  debugging switches. **[read]** googlechromelabs.github.io/chrome-for-testing.
  It would make the lane independent of what is installed, at the price
  of a download Overterm manages and a browser that does not patch
  itself.

What C gives: Chrome DevTools itself, and the full protocol for agents,
for the price of a small protocol client (a pipe and JSON) and a
launcher. It gives up "inside the window". Size: one to two weeks for
C1; the agents' tools on top, two to three more.

### 3.4 Option D — Overterm's own panels on WKWebView

What can be built:

- **A network log.** The private `_WKResourceLoadDelegate`
  (`WKWebView._setResourceLoadDelegate:`) delivered, for the spike's
  page, a send, a response and a completion for the document, the
  stylesheet, the service worker's script, a `fetch` and a `fetch` that
  got a 404, each with its request and response headers. **[run]** It
  needs no script in the page, so a page can't hide from it or break it.
  Response bodies were not seen through it, and request bodies only as
  the request's `HTTPBody` **[unverified]** (Spike P6). Fallbacks
  without private API: `PerformanceObserver` resource timing (addresses
  and timings; no headers, no status across origins) and wrapping
  `fetch` and `XMLHttpRequest` in the page (bodies, but visible to the
  page and blind to images, CSS and navigations).
- **Storage.** Cookies through `WKHTTPCookieStore` (HttpOnly included);
  local and session storage and IndexedDB names by script; clearing
  exists.
- **Device mode.** Viewport by the view's size **[run]**; pixel ratio by
  the private `_setOverrideDeviceScaleFactor:` (the page read 3 **[run]**);
  user agent by `customUserAgent` **[run]**; colour scheme by the view's
  `appearance` (light read false, dark true **[run]**); print media by
  `mediaType` **[run]**. Touch events and reduced motion have no known
  switch **[unverified]** (Spike P3).
- **Blocking** by `WKContentRuleList`; **a console prompt** by
  `evaluateJavaScript`.

What cannot be built on WKWebView's view API, public or private: a
debugger, a profiler, a heap snapshot, styles with their cascade, a
layers view. Those live in the inspector protocol, which an app can't
speak to its own web view (Section 6.2). D is a complement to A, never
a replacement: a rebuilt Elements panel would be years behind the one
WebKit ships.

### 3.5 Option E — the hybrid, recommended

A for the tools; D only where Overterm links the result to the rest of
the app (network, device mode, storage for agents); C1 as the Chrome
lane; B deferred with its spike named. Section 8.

### 3.6 Web extensions in WKWebView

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
  nothing: Spike P5 builds the minimal host properly.
- Safari itself supports `devtools_page` and `devtools.panels.create`
  from Safari 16, but not `devtools.network.getHAR`,
  `network.onRequestFinished`, `elements.createSidebarPane` or
  `elements.onSelectionChanged`. **[read]** MDN browser-compat-data.
  Whether React DevTools or Vue DevTools has a Safari build was not
  checked **[unverified]**; even if a WKWebView hosts devtools pages,
  panels that lean on the missing calls would need a port.
- So: extensions are a spike, not a promise. For React and Vue the
  Chrome lane is the honest answer today.

### 3.7 Service workers in WKWebView on macOS

No Apple or WebKit page states macOS support; on iOS they are limited to
app-bound domains or an entitlement, and WebKit bug 206741 ("WKWebView
support for Service Workers") is still open. **[read]** In the spike, on
macOS 27.2 in an ad hoc built program with a non-persistent store,
`navigator.serviceWorker.register` on `http://127.0.0.1` succeeded, the
worker's script was fetched, and Cache Storage took a write. **[run]**
Not checked: macOS 15 (the minimum), a persistent per-checkout store, and
the inspector's view of the worker. `PushManager` was absent. **[run]**

### 3.8 The options side by side

| | A: Web Inspector first-class | B: Chromium embedded | C1: the person's Chrome | D: own panels | E: A + D + C1 |
|---|---|---|---|---|---|
| Engine shown | WebKit | Blink | Blink, in Chrome's window | WebKit | WebKit in the window, Blink a click away |
| DevTools rows (55) | 19 full, 19 part | 55 | 55, outside the window | a handful | 38 inside, 55 outside |
| Bundle | 0 | +106–141 MB compressed per architecture | 0 | 0 | 0 |
| New processes | none | five helper apps | Chrome | none | Chrome, when asked |
| Upkeep | guard private selectors at each macOS | a Chromium bump every two weeks | follow the protocol | own code | A's and C's |
| Agents | today's tools, more by script | the full protocol, in process | the full protocol, over a pipe | network, storage | both lanes |
| First version | about a week | 6–10 weeks | 1–2 weeks | 1–2 weeks a panel | staged, Section 9 |
| Main risk | private API removed; another engine | size, signing, cadence, two engines | not in the window; Chrome must be installed | never reaches a debugger | two lanes to explain |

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

The Chrome lane has a profile folder per checkout under the support
folder (an isolated run's under the run's own). It shares nothing with
the WebKit stores and nothing with the person's Chrome.

### 4.5 Keys

- ⇧⌘B stays: the column, beside the terminal.
- The rail entry gets an ⌥⌘ key like its neighbours (⌥⌘G, ⌥⌘N, ⌥⌘B,
  ⌥⌘R, ⌥⌘P, ⌥⌘J, ⌥⌘E are taken); the product review already counts four
  shortcuts on B (CON-U9), so not another B. To be picked against
  `KeyCommands`.
- The inspector: ⌥⌘I while the browser has the keyboard, taken by the
  browser's own key handling as ⌘F is (Ghostty eats ⌥⌘I only in a
  terminal); ⌥⌘C for the console, ⇧⌘C to pick an element, as Safari and
  Chrome have them. Each a `KeyCommands` entry.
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
| Passkeys and WebAuthn | Unknown | The API is in the page **[run]**; a ceremony in a third-party web view may need an entitlement an ad hoc signed app can't have **[unverified]** (Spike P4). A virtual authenticator for tests exists only in Chrome's protocol | Chrome lane |
| Device mode: viewport, pixel ratio, user agent | Missing | Section 3.4: all three work **[run]**. Presets (phone, tablet, desktop, custom), rotate, and the camera at the preset's size | #94 G5 |
| Touch events | Missing | No switch found **[unverified]**; say "touch is not emulated" rather than pretend | Chrome lane |
| Dark mode | Missing | The view's `appearance` **[run]** | With device mode |
| Reduced motion, contrast | Missing | Web Inspector's Elements toolbar has them **[read]**; from the app **[unverified]** (Spike P3) | Inspector |
| Network throttling, offline | Missing | Not in WebKit's inspector **[read]**; a proxy through `WKWebsiteDataStore.proxyConfigurations` (macOS 14) is possible in principle **[unverified]** and heavy | Chrome lane |
| Extensions | Missing | Section 3.6: a spike | Decision 7 |
| Print, PDF | Missing | `printOperation(with:)`, `createPDF` (macOS 11), both public | Small; any stage |
| Picture, full-page picture, recording | Picture done, masked | Full page by `WKSnapshotConfiguration` over the document's height in strips, masked the same way; recording has no WebKit API (screen capture of the pane only) | Later |
| Service workers | Work on 27.2 **[run]** | Check macOS 15 and a persistent store (Spike P7) | — |

### 5.2 The links only Overterm can make

These are what a browser in this window has over Chrome beside it. Each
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
  inspector's Sources tab instead. This is Overterm's answer to Chrome's
  Workspaces: the editor already has the file, with its language server
  and its history.
- **An element → the agent, and the file.** Pick an element (the
  inspector's selection, or Overterm's own overlay) and hand its
  selector, its text, its box and a masked picture to the agent
  (BROW-N2); where React's or Vue's development build exposes a source
  location, open the component's file **[unverified]** per framework.
- **A request → the API client.** A row of the network log becomes a
  request in the API client: its method, address, headers and body
  through the same path `CurlParser` feeds, as an unsaved `.bru` in the
  editor. A header value `Secrets` finds is not written into a file that
  is committed with the code: it becomes a keychain-backed variable, or
  is left out and said. This is Chrome's "edit and resend", kept.
- **Cookies and storage, the Database client's way.** A table of the
  page's cookies and storage keys, values masked until Show (as
  `KubeSecretSession` does), in the bottom panel; clearing by site
  exists.
- **Review and tasks.** A review tab's "Open the App" row for the
  checkout that has the head, and New Task remembering the checkout's
  pinned page so a new worktree's browser opens on its own stack's port
  (FLOW-N5 in the review draft).

## 6. Agents

### 6.1 Today against the other tool sets

Read from the repositories on 2026-12-06: chrome-devtools-mcp 1.15.0
(`docs/tool-reference.md`) and Playwright MCP 0.0.86 (README).

| Capability | Overterm today | chrome-devtools-mcp | Playwright MCP | Overterm on WebKit (A + D) | Needs the Chrome lane |
|---|---|---|---|---|---|
| Navigate, tabs | yes (6 tools) | `navigate_page`, `new_page`, `list_pages`, `select_page`, `close_page` | `browser_navigate`, `browser_tabs` | has | — |
| Page as text with refs | `browser_snapshot` (top document, no states) | `take_snapshot` (accessibility tree) | `browser_snapshot` | better by script: shadow roots, same-origin frames, states (#94 G7) | a true accessibility tree |
| Click, type | yes (`el.click()`, value setter) | `click`, `fill`, `fill_form`, `type_text`, `drag`, `hover`, `press_key`, `upload_file` | the same set, plus `browser_select_option`, `browser_drop` | hover, keys, select by script events (not trusted events) | trusted input events |
| Wait | no | `wait_for` | `browser_wait_for` | by script | — |
| Dialogs | no (answered at once) | `handle_dialog` | `browser_handle_dialog` | the delegate | — |
| Console | `browser_console` | `list_console_messages`, `get_console_message` | `browser_console_messages` | has | — |
| Evaluate | `browser_evaluate` | `evaluate_script` | `browser_evaluate`, `browser_run_code_unsafe` | has | — |
| Screenshot | yes, masked | `take_screenshot` | `browser_take_screenshot` | has; full page later | — |
| Network: list, one request | no | `list_network_requests`, `get_network_request` (headers and bodies) | `browser_network_requests`, `browser_network_request` | list, status, headers, timing (Stage 2); bodies **[unverified]** | bodies for certain |
| Network: mock, block, offline | no | `mock_network` (opt-in) | `browser_route`, `browser_network_state_set` (opt-in) | block by rule list | mock, offline, throttle |
| Emulate | no | `emulate` (colour scheme, motion, contrast, network and CPU throttling, viewport, user agent, location), `resize_page` | `browser_resize`, `browser_emulate_media` | viewport, pixel ratio, user agent, colour scheme | throttling, touch, location, CPU |
| Storage | no (only through evaluate) | — | cookie, localStorage, sessionStorage tools, storage state (opt-in) | cookies and storage, asked (Section 6.3) | — |
| Styles | no | `get_css_styles` | — | computed style by script | matched rules with their cascade |
| Performance trace | no | `performance_start_trace`, `performance_stop_trace`, `performance_analyze_insight` | tracing (opt-in) | no | yes |
| Heap snapshot | no | `take_heapsnapshot` and 13 analysis tools (opt-in) | — | no | yes |
| Lighthouse | no | `lighthouse_audit` | — | no | yes, if Lighthouse is run; a download |
| Recording, video | no | `screencast_start`, `screencast_stop` | recording and video tools (opt-in) | no | yes |
| PDF | no | — | `browser_pdf_save` (opt-in) | `createPDF` | — |
| Logpoints | no | `set_logpoints` | — | no | yes |
| Extensions, WebAuthn, PWA | no | opt-in groups | — | no | yes |

How each connects, because it bears on Section 6.3: chrome-devtools-mcp
launches Chrome with a profile of its own under `~/.cache`, or attaches
to a running Chrome through a port or, since Chrome 144, to the person's
own profile after Chrome's dialog; it needs Node, sends usage statistics
unless told not to, and its README says it "exposes content of the
browser instance to the MCP clients". Playwright MCP keeps a persistent
profile under `~/Library/Caches/ms-playwright` or an isolated one, and
its README says it "is **not** a security boundary". **[read]**

### 6.2 What a Chrome-level surface for agents means on each option

- **A (WebKit).** There is no supported way for an app to speak the
  inspector's protocol to its own web view: the only public API is
  `isInspectable`; the private headers declare a frontend the app can
  open, not a channel to the backend. **[read]** The frontend's model is
  readable through `inspectorWebView` while the inspector is open
  **[run]**, but tools for agents must not depend on a window the person
  may close and on the internals of WebKit's frontend script. So on
  WebKit the agents' surface is what Section 6.1's fifth column lists:
  script, delegates, the resource-load delegate. No debugger, no trace,
  no heap. Safari 27 has an MCP server of its own (`safaridriver --mcp`),
  for Safari only. **[read]**
- **B (embedded Chromium).** The whole protocol in process, no port.
- **C (the Chrome lane).** The whole protocol over the pipe Overterm
  holds. The tools are Overterm's own, served by its bridge like every
  other group (a path and token per pane, `MCPAsker`, `MCPApprovals`,
  `MCPCallLog`, `Secrets`), not chrome-devtools-mcp started beside it:
  that would bring Node, a second server outside the approvals, a port
  or a second Chrome, and telemetry. Its tool names and shapes are worth
  copying where they fit; agents already know them.

### 6.3 What must never reach an agent unasked

Today's rules stay: hosts by `browser.agentHosts`, screenshots masked,
a production-pinned tab's screenshot asked, every write naming its tab
and agent. A Chrome-level surface adds reads that carry credentials:

| Data | Rule proposed |
|---|---|
| Request and response headers | Listed with the values of `Authorization`, `Cookie`, `Set-Cookie`, `Proxy-Authorization` and any header `Secrets.isSecret` names replaced by a mask; a URL's query values that `Secrets` finds masked the same way. Unmasked: never through a tool |
| Request and response bodies | Asked once a run per host through `MCPApprovals`, then passed through `Secrets`' token shapes; on a production-pinned tab asked every time |
| Cookies | Names, domains, flags and expiry freely on an allowed host; values never (an agent that needs to act signed in already is, in the page) |
| `localStorage`, `sessionStorage`, IndexedDB | Keys freely on an allowed host; values asked, then masked by `Secrets` |
| A HAR, a trace, a heap snapshot | Each holds everything the page held. Written to the run's folder only, asked every time, and the summary is what the agent reads, never the file's bytes by default |
| `browser_evaluate` | Unchanged on an allowed host, and said plainly in Settings: script in the page can read what the page can. On a production-pinned tab, asked |
| The Chrome lane's pages | The same host gate, held with the protocol's `Fetch` domain, which pauses sub-resource requests too: stricter than WebKit's main-frame hold |
| Screenshots in the Chrome lane | The same mask, its DOM read run through the protocol in an isolated world; until that exists, asked |

And never, on any option: a debugging port (a pipe only; nothing
another process can connect to), the person's own Chrome profile, or a
tool that turns masking or the host gate off.

## 7. Security and privacy, footprint, testing, and the others

### 7.1 Security and privacy

- **Developer extras are on for every page**, an agent's included. The
  inspector shows the person HttpOnly cookies and every request: that is
  its purpose, and the person is the one looking. `isInspectable` also
  lists Overterm's pages in Safari's Develop menu for the same user.
  No change proposed; said in Settings ▸ Browser.
- **An inspector tab of Overterm's own** would load a page inside the
  inspector. It must come from a scheme handler of the app's
  (`_WKInspectorConfiguration` takes one **[read]**), never from a
  local HTTP server, and must show only what the person may already see.
- **The network log holds credentials.** Memory only, capped per page,
  dropped with the page; never in the session file, never in a log.
  Shown to the person in full; to an agent by Section 6.3.
- **Downloads** ask where, are marked quarantined, never open
  themselves, and an agent's click that starts one is asked.
- **HTTP auth and client certificates**: a password typed into the sheet
  is kept for the page's life only; nothing on disk (as #94 G1 says).
- **The Chrome lane.** A pipe, not a port. A profile folder of
  Overterm's, 0700, per checkout, under `AppEnvironment`. First-run,
  default-browser and sign-in prompts off by flags. Chrome is started
  only by the person's action or, for agents, behind a setting that is
  off by default and held when edited outside. The process is a
  `ManagedProcess`, closed with its tab and at quit.
- **Per-checkout stores** keep two worktrees apart; they do not keep an
  agent from the person's session inside one checkout. The host gate
  does that.

### 7.2 Footprint

| | Bundle | Memory | Start-up |
|---|---|---|---|
| Today | 0 (system WebKit); the app is 173 MB **[run]** | A web content process per page; not measured **[unverified]** (Spike P8) | None until the column opens |
| A | 0 | Plus the inspector's own web process while open **[unverified]** (P8) | None |
| D | 0 | The network log, capped (say 1,000 requests a page) | None |
| C1 | 0 | Chrome's, while its window is open | Chrome's launch |
| Chrome for Testing | A 200 MB download, kept outside the bundle **[read]** | The same | The same |
| B | +106–141 MB compressed per architecture **[read]**, 250–300 MB unpacked **[unverified]** | Chromium's processes beside WebKit's **[unverified]** | A framework loaded at launch or at first use **[unverified]** |

### 7.3 Testing

- The `browser` and `browserHosts` scenarios load local pages only and
  go through `AppEnvironment` (stores in memory, the run's own
  clipboard). New state (pinned addresses, history, the inspector's
  remembered side, Chrome profile folders) must go through it too.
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
- **The Chrome lane**: unit tests and scenarios against a fake peer on a
  pipe that answers recorded protocol messages; no test starts a real
  Chrome unless `OVERTERM_CHROME_TESTS=1`, and then with a scratch
  profile folder, never the user's. An isolated run never looks for an
  installed Chrome unless a variable names one.
- Never a real site, never synthetic input, never the user's Chrome,
  Brave or Safari profile.
- Whether WebKit's inspector opens on CI's virtual Macs is
  **[unverified]**; E2E stays local, so it only matters if a unit test
  wants it.

### 7.4 How others place their browser and what tools they give

Read on 2026-12-06 from each product's own documentation or repository.

| Product | Where the browser is | Engine | Developer tools | For agents |
|---|---|---|---|---|
| cmux | A split pane beside the terminal, with its own tabs | WKWebView | Safari's Web Inspector (⌥⌘I, ⌥⌘C); the inspector's split can't be combined with viewport emulation | A CLI of about 60 verbs (navigate, wait, click, fill, snapshot, cookies, storage, console, errors); tracing, network interception and raw input return `not_supported` "because they need Chrome/CDP-only APIs" |
| Wave Terminal | A "web" block in the block layout | Electron `<webview>` (Chromium) | Full Chrome DevTools from the block's menu | Not confirmed from a primary page |
| Warp | None found: links open in the default browser | — | — | — |
| Zed | None: Markdown and SVG preview only | — | — | — |
| VS Code | An editor tab (or the side group, or a window); the old Simple Browser was an iframe | Not named (Chromium by inference) | "Fully-featured DevTools" from the browser's toolbar | Ten tools (open, navigate, read, screenshot, click, hover, drag, type, dialog, run Playwright code); Add Element to Chat, Add Console Logs to Chat; the agent sees the person's pages only after Share with Agent; its own pages are ephemeral |
| Cursor (docs now under another name) | A separate window or an inline pane | Not named | Not documented | Navigate, click, type, scroll, screenshot, console output, network traffic; origin allow-list described as best effort |
| Windsurf (docs now under another name) | A preview as an editor tab, or the system browser | Not named | Not documented | Send Element to the agent; console errors as pending context |
| Polypane | Its own app: several synced viewports per tab | Chromium | Its own cross-pane panels (Elements, Console, Network, Storage, Outline, Meta, Accessibility) and full Chrome DevTools one pane at a time, with devtools extensions | A built-in MCP server over stdio, 30 tools, off by default; running script asks |
| Responsively | Its own app: mirrored devices | Electron | An elements inspector across devices | An MCP server; tool list not confirmed |
| Claude Code's desktop app | A Browser pane (⌘⇧B) beside the session | Not named | Not documented | Screenshots, DOM reads, clicks, forms; a clean profile apart from the person's browser |

What this says:

- Every product with real Chrome DevTools is built on Chromium already
  (Electron). Overterm is not, by choice; that is the whole cost of B.
- The one peer with the same engine as Overterm, cmux, made the choice
  this document recommends for the built-in view (Web Inspector) and
  says plainly which agent features it can't have without Chrome.
- The pattern others have and Overterm lacks is the hand-off from the
  page to the agent: an element, the console's errors. Overterm has the
  ✦ for a whole page; the element and the failed request are Section
  5.2's.
- Nobody gives a network log that opens in an API client, a stack frame
  that opens in the same window's editor, or a server list drawn from
  Docker and Kubernetes. Those are Overterm's to make.

## 8. Recommendation

**Option E.** In order of what a person would notice:

1. **Web Inspector, first-class.** A key, a docked place (bottom in the
   column, right in wide mode), remembered per page; the hammer stays.
   This alone moves the browser from 0 to 38 of 55 DevTools rows inside
   the window.
2. **The Browser entry in the left rail** (R1) with wide mode, so the
   tools have room and the feature has a home.
3. **A network log of Overterm's own**, with its links: Ask Why, the API
   client, Copy as cURL, and the agents' `browser_network`.
4. **Device mode** of Overterm's own.
5. **The links** of Section 5.2: stack frame to editor first.
6. **The Chrome lane**: Open in Chrome with DevTools; then the agents'
   Chrome tools.
7. **Not now**: Chromium embedded, Chrome's frontend in a WKWebView, a
   mirrored headless Chrome, a browser as a tab kind. Each has a named
   condition for coming back (Section 9, later).

Said plainly, so nobody is surprised later: with E, the developer tools
inside Overterm's window are Safari's, on Safari's engine. "Nearly
Chrome's level" is true of the tools' breadth (38 of 55 rows, with
Elements, Sources and Network in full) and false of the engine. Chrome's own tools
are one click away in Chrome's window, on a profile kept apart. If that
click turns out to be where people spend their time, that is the
evidence for B.

## 9. Stages

Each is a PR-sized step. Sizes are rough. "Meets #94" marks a stage
that overlaps an unticked item of bahattincinic's list; Decision 11.

| Stage | What | Size | Meets |
|---|---|---|---|
| 0 | Spikes P1, P2, P6 (Section 10): the inspector inside Overterm's own layout, its tabs walked by hand, bodies in the network log | 2–3 days | — |
| 1 | **Inspector first-class**: a frame-based attachment container; ⌥⌘I, ⌥⌘C, ⇧⌘C and View menu items (`KeyCommands`); open, side and size remembered per page; closed when parked, opened again when shown; WebKit's own window as the fallback when a selector is missing; `browser` scenario checks | ~1 week | — |
| 2 | **Network log**: a pure `BrowserNetworkLog` fed by the resource-load delegate (script fallback); a Network tab beside the console; failed requests in the strip's count; Copy as cURL; `browser_network` with headers masked | 1–2 weeks | **#94 G6** |
| 3 | **Rail entry and panel**: `SidebarPanel.browser`; pages by tab for the checkout; servers from the models that hold them; pinned and recent addresses per checkout; data stores listed, a removed worktree's removable; a key for wide mode; the simulator's row | 1–2 weeks | #94 G9 in part |
| 4 | **Device mode**: presets, rotate, pixel ratio, user agent, colour scheme, in a container the inspector isn't attached to; the camera at the preset's size; `browser_emulate` | ~1 week | **#94 G5** |
| 5 | **Links**: (a) stack frame → editor through source maps; (b) request → API client; (c) error or failed request → tab attention and Ask Why; (d) element → agent. Four small PRs | 2–3 weeks in all | review draft's BROW-N2, N3 |
| 6 | **Agents' surface on WebKit**: wait, keys, hover, select, dialogs, upload; the snapshot through shadow roots and frames with states; storage and cookie tools by Section 6.3 | 1–2 weeks | **#94 G7** |
| 7 | **Chrome lane 1**: find an installed Chromium-family browser; start it with Overterm's profile folder and a pipe; "Open in Chrome with DevTools" on the toolbar and the panel; closed with its tab; a setting | 1–2 weeks | — |
| 8 | **Chrome lane 2**: the protocol client; agents' tools for trace, heap, throttling, coverage, network bodies, the accessibility tree, behind a setting off by default | 2–3 weeks | — |
| — | **Page basics** (file picker, downloads, `prompt()`, HTTP auth, certificates): needed before the browser can be called complete | — | **#94 G1**, theirs |

Later, each on a decision of its own:

- An "Overterm" tab inside Web Inspector (the network log's links, Ask
  Why): works in the spike; worth it only if people live in the docked
  inspector rather than in Overterm's bottom panel.
- Web extensions: after Spike P5.
- A browser as a tab of its own (R2): when the tab model can hold a
  non-terminal.
- Chromium embedded (B): if the Chrome lane is used enough to justify
  it; Spike D1 first.

Stages 1 to 6 are nine to fourteen weeks of one person; 7 and 8 three to
five more. Stages 1, 2 and 3 can be released one by one.

## 10. Spikes

### 10.1 Run for this document (2026-12-06, macOS 27.2.1)

A throwaway AppKit program (Objective-C, about 200 lines), its own
window shown without being made key, a page served from 127.0.0.1 by a
local file server, a non-persistent data store. Two runs of about twenty
seconds.

| # | Question | Result |
|---|---|---|
| R1 | Does `_inspector` answer, and to what? | `show`, `close`, `hide`, `attach`, `detach`, `connect`, `showConsole`, `showResources`, `toggleElementSelection`, `togglePageProfiling`, `inspectorWebView`, the extension-host methods: yes. `_attachRightForTesting`, `_attachLeftForTesting`, `isAttached`: no |
| R2 | Does the inspector dock in an app's own view? | Yes: by default a sibling of the web view, at the bottom, taking all but 160–200 pt; with `_setInspectorAttachmentView:` a sibling of the named container, which WebKit resizes. `detach` and `attach` move it between a window and the dock. Dock side set through the frontend's `requestSetDockSide` |
| R3 | Can Overterm add its own tab to the inspector? | Yes: `registerExtensionWithID`, `createTabWithName`, `showExtensionTabWithIdentifier` all succeeded; the tab appeared and loaded a local page |
| R4 | Does `_WKResourceLoadDelegate` give the page's requests? | Yes: document, stylesheet, worker script, a `fetch`, a 404; request and response headers. Bodies not seen |
| R5 | Service workers in a WKWebView on macOS? | Registered on `http://127.0.0.1`; Cache Storage wrote. `PushManager` absent |
| R6 | Emulation from the app? | Viewport by frame: yes (390 wide read 390), but not while the inspector is docked to the same view (read 1100×100). Pixel ratio 3 by `_setOverrideDeviceScaleFactor:`: yes. User agent: yes. Colour scheme by `appearance`: yes both ways. Print media by `mediaType`: yes. Touch: no |
| R7 | `WKWebExtensionController`? | The classes exist; a folder extension and its context loaded without error. Its content script did not run and its devtools panel did not appear, in a host that supplied no tabs, windows or delegate: unsettled (P5) |

### 10.2 To run, nothing downloaded

| # | Settles | How | Size |
|---|---|---|---|
| P1 | What the inspector does inside Overterm's real layout, and that a frame-based container tames it | In the E2E app (`OVERTERM_E2E`), a scratch branch | half a day |
| P2 | Which inspector tabs and features work for a WKWebView target: Timelines recording, heap snapshots, local overrides, the Audit tab, the Device Settings menu, a service worker's target | By hand in the spike's window, a checklist | half a day |
| P3 | Reduced motion, contrast and touch from the app: private preferences or page overrides | Read WebKit's `WKPreferencesPrivate.h` and `WKWebViewPrivate.h`, try what they name | half a day |
| P4 | Whether a passkey ceremony completes in an ad hoc signed app's web view | A local page calling `navigator.credentials.create` | 2 hours |
| P5 | Whether a web extension's content script and devtools page work with a proper host (tabs, windows, delegate, permissions) | Extend the spike | 1 day |
| P6 | Bodies: through the resource-load delegate, or the frontend's model while the inspector is open, or only the script wrapper | Extend the spike | half a day |
| P7 | Service workers on macOS 15 and with a per-checkout persistent store | The spike on a macOS 15 machine or VM | 2 hours, needs the machine |
| P8 | Memory per page and for the inspector | The spike with a few pages, `footprint` on the exact pids | 2 hours |

### 10.3 To run only with the owner's yes

| # | Settles | Why it needs a yes |
|---|---|---|
| D1 | CEF for real: unpacked size, ad hoc signing of the helpers, DevTools parented in a view, memory, a SwiftPM-built host | Downloads the CEF minimal distribution (106–141 MB) |
| D2 | Whether Chrome's DevTools frontend runs in a WKWebView at all | Downloads the `chrome-devtools-frontend` package (about 69 MB) |
| D3 | The Chrome lane end to end: the installed Chrome started with a scratch profile folder and `--remote-debugging-pipe`, a page and its DevTools opened, closed again | Downloads nothing, but starts the user's installed Chrome (never its profile) |
| D4 | Chrome for Testing as the lane's own browser | A 200 MB download |

## 11. Decisions for the owner

1. **Engine and tools.**
   - (a) A only: Web Inspector first-class, nothing of Chrome.
   - (b) E: A, the panels Overterm can link (D), and the Chrome lane
     (C1).
   - (c) B: embed Chromium.
   - **Recommended: (b).** It is the most that can be had without
     tripling the app and taking on Chromium's two-week cadence, and it
     is honest about the engine. (c) is the only literal "Chrome
     DevTools inside Overterm"; choose it only knowing Section 3.2.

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
     the dock side.
   - (b) Public API only: the hammer as today, a script-based network
     log, no pixel ratio.
   - **Recommended: (a).** Two private calls are in use already; the app
     is not on the App Store; every use degrades to today's behaviour.
     The frontend's script is the line not to cross further.

6. **Profiles.**
   - (a) Keep the default shared; per checkout by the setting.
   - (b) Make per checkout the default, with a CHANGELOG line, and add
     Private Page.
   - (c) (a) plus Private Page only.
   - **Recommended: (b).** Two worktrees of one app on one address is
     the case this window exists for; local sign-ins are cheap to redo.
     It moves where people are signed in once, so it is yours to call.

7. **Extensions.**
   - (a) Promise nothing; run Spike P5; decide then.
   - (b) Build `WKWebExtensionController` support now (macOS 15.4+).
   - (c) Never; the Chrome lane is the answer.
   - **Recommended: (a).** The spike's minimal host settled nothing, and
     the devtools extensions people want are written for Chrome.

8. **Device mode.**
   - (a) Overterm's own: viewport presets, rotate, pixel ratio, user
     agent, colour scheme; touch said to be missing.
   - (b) Leave it to the Chrome lane.
   - **Recommended: (a).** It all works on WebKit except touch, and it
     is #94's G5, wanted anyway.

9. **The agents' surface and its asks.**
   - (a) Section 6.3 as written: reads that carry credentials masked or
     asked; the Chrome tools a separate group behind a setting that is
     off by default and held when edited outside.
   - (b) The same, with the Chrome tools on by default once the lane
     exists.
   - (c) No new agent tools until the people's side is done.
   - **Recommended: (a).** A trace or a heap snapshot holds everything a
     page holds; off by default costs one switch.

10. **Chromium that isn't the system's.**
    - (a) The person's installed Chrome (or Brave, Edge, Chromium), only
      on their action, only with Overterm's profile folder and a pipe;
      no download of any kind.
    - (b) Also offer to download Chrome for Testing where none is
      installed.
    - (c) Embed (Decision 1c).
    - (d) Never start a Chromium at all.
    - **Recommended: (a).** No size, no cadence, no new dependency to
      acknowledge; (b) only if people without Chrome ask.

11. **Coordination with #94** (#78 is done).
    - (a) #94 stays as it is with bahattincinic; this plan's stages 2, 4
      and 6 wait for G6, G5 and G7.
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

WebKit and Apple:

- https://webkit.org/web-inspector/ and its pages: `elements-tab`,
  `console-object-api`, `sources-tab`, `javascript-breakpoints`,
  `url-breakpoints`, `event-breakpoints`, `local-overrides`,
  `script-blackboxing`, `network-tab`, `timelines-tab`, `layers-tab`,
  `audit-tab`, `device-settings`, `web-inspector-interface`,
  `web-inspector-settings`
- https://webkit.org/blog/13936/enabling-the-inspection-of-web-content-in-apps/
- https://developer.apple.com/documentation/safari-developer-tools/web-inspector,
  `…/responsive-design-mode`, `…/inspect-apps-and-devices`,
  `…/enabling-inspecting-content-in-your-apps`,
  `…/connecting-an-ai-agent-to-safari`
- https://developer.apple.com/documentation/safari-release-notes (26.0,
  26.2, 26.4, 27.0, 27.2)
- https://developer.apple.com/documentation/webkit/wkwebextensioncontroller,
  `…/wkwebextension`, `…/wkwebextensioncontext`, and the pages for
  `customUserAgent`, `pageZoom`, `mediaType`, `isInspectable`,
  `WKDownload`, `WKHTTPCookieStore`, `WKWebsiteDataStore/init(forIdentifier:)`,
  `proxyConfigurations`, `WKContentRuleList`, `WKURLSchemeHandler`
- https://github.com/WebKit/WebKit/tree/main/Source/WebKit/UIProcess/API/Cocoa:
  `_WKInspector.h`, `_WKInspectorIBActions.h`, `_WKInspectorPrivate.h`,
  `_WKInspectorPrivateForTesting.h`, `_WKInspectorDelegate.h`,
  `_WKInspectorConfiguration.h`, `_WKInspectorExtension.h`,
  `_WKInspectorExtensionHost.h`, `_WKInspectorExtensionDelegate.h`,
  `_WKRemoteWebInspectorViewController.h`, `WKWebViewPrivate.h`,
  `WKPreferencesPrivate.h`
- https://bugs.webkit.org/show_bug.cgi?id=206741 (service workers in
  WKWebView), https://developer.apple.com/forums/thread/773539
- https://github.com/mdn/browser-compat-data,
  `webextensions/api/devtools.json`

Chrome, Chromium, CEF:

- https://developer.chrome.com/docs/devtools/ and its panel pages
- https://developer.chrome.com/blog/chrome-two-week-release,
  https://developer.chrome.com/blog/remote-debugging-port,
  https://developer.chrome.com/blog/chrome-headless-shell
- https://github.com/chromium/chromium/blob/main/content/public/common/content_switches.cc,
  `content/browser/devtools/devtools_pipe_handler.cc`
- https://github.com/ChromeDevTools/devtools-protocol (`json/browser_protocol.json`)
- https://github.com/ChromeDevTools/devtools-frontend,
  https://chromium.googlesource.com/devtools/devtools-frontend/+/main/docs/get_the_code.md
- https://googlechromelabs.github.io/chrome-for-testing/
- https://cef-builds.spotifycdn.com/index.json,
  https://chromiumembedded.github.io/cef/branches_and_building,
  https://chromiumembedded.github.io/cef/general_usage
- https://github.com/chromiumembedded/cef: `include/cef_browser.h`,
  `include/cef_application_mac.h`, `include/cef_sandbox_mac.h`,
  `include/internal/cef_types_mac.h`, `docs/code_signing.md`,
  `tools/distrib/mac/README.redistrib.txt`, `LICENSE.txt`
- https://github.com/lvsti/CEF.swift, https://ultralig.ht/,
  https://ladybird.org/

Agents' tool sets:

- https://github.com/ChromeDevTools/chrome-devtools-mcp: `README.md`,
  `docs/tool-reference.md`, `docs/configuration.md`,
  `docs/advanced-usage.md` (1.15.0)
- https://github.com/microsoft/playwright-mcp (README, 0.0.86)

Other products:

- https://github.com/manaflow-ai/cmux, https://cmux.com/docs/browser-automation,
  its `skills/cmux-browser/SKILL.md`
- https://github.com/wavetermdev/waveterm (`frontend/app/view/webview/webview.tsx`),
  https://docs.waveterm.dev/customwidgets
- https://docs.warp.dev/ (terminal documentation, first two thirds)
- https://zed.dev/docs/
- https://code.visualstudio.com/updates/v1_109,
  https://code.visualstudio.com/docs/debugtest/integrated-browser,
  https://code.visualstudio.com/docs/agents/run/browser-tools
- https://cursor.com/changelog/2-0 and the browser tool's page its docs
  redirect to
- https://docs.windsurf.com/windsurf/previews (redirects)
- https://polypane.app/docs/, `…/developer-tools/`, `…/session-management/`,
  `…/automation/`
- https://github.com/responsively-org/responsively-app
- https://code.claude.com/docs/en/desktop

This Mac: macOS 27.2.1 (26B131), Xcode 27.2, WebKit 22625.2.8.11.9,
Safari 27.2; the spike of Section 10.1.
