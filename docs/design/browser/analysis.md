# The browser as a feature of its own, with Safari's developer tools: the analysis

## Summary

- **The question.** Treat the browser as a complete feature: an entry on
  the left of the window, with developer tools of a real browser's
  level. What does that take, and where does it sit?
- **The scope, decided by the owner on 2026-12-06: Safari and WebKit
  only.** The engine is the system's WebKit, the tools are Safari's Web
  Inspector, and the yardstick is "what Safari gives a web developer".
- **The eleven decisions were answered on 2026-12-06** (Section 11), and
  this document is now the plan they make: everything within WebKit,
  web extensions included after a spike; a browser both as a page over
  the body and beside the terminal, opened from the left rail, a page
  movable between the two; the shared profile and a Private Page; a
  device mode of Overterm's own after all (decision 8, reversed by the
  owner once Spike P2 showed Safari's Responsive Design Mode can't take
  an Overterm page); agents at the level of Safari's own tools, without WebKit's
  automation session; nothing named "for testing".
- **Where it stands.** The browser is a WKWebView column in the window's
  right slot (⇧⌘B), one set of pages per terminal tab, with a console
  strip, find, zoom, a masked camera and 13 agent tools. Web Inspector
  is already reachable (the toolbar's hammer) but as a guest: no key,
  no place of its own, nothing remembered.
- **How close to Safari it gets.** Of 49 Safari developer features
  listed in Section 2, 33 live in Web Inspector itself and come with it
  into a WKWebView; 16 live in Safari.app. With the plan 25 are Safari's
  own in the window, 12 are built by Overterm, 2 come with web
  extensions, 5 are left to Safari (Responsive Design Mode's sizes and
  pixel ratio among them — since built after all as Device Mode,
  decision 8 reversed) and 5 are not built or not
  available (network throttling, a service worker's inspector, the
  switches that weaken a page, a tab of Overterm's inside the
  inspector).
- **The model (Section 4).**
  - Two kinds of browser workspace, one class: **a terminal tab's**
    (today's; in the right-slot column or wide; its agents act on it)
    and **the window's** (new; the Browser page over the body, as
    Docker's and Kubernetes' pages are; no agent reaches it).
  - **A rail entry** whose panel lists both, the checkout's servers,
    pinned addresses and recently closed pages, and opens any of them.
  - **Move**: a page is handed from a tab to the Browser page and back
    as the one object it is, one web view re-parented, with its
    history, console, network log and open inspector. Tried on this
    Mac: the docked inspector followed the web view into another
    window and stayed connected.
  - **The agents' rule**: an agent only ever sees its own tab's pages; a
    page moved to the Browser page leaves its reach, and the verb says
    so.
- **The plan, in order (Section 9):** spikes (the extension host among
  them); the inspector first-class; page basics; the Browser page; the
  rail entry; Move; a network log; a Develop menu with Open in Safari;
  the links to the editor, the API client and Ask Why; agents at
  Safari's level; web extensions if the spike works. Twelve to eighteen
  weeks for one person before extensions.
- **Other people's work.** The browser's UX list (#78) was merged in PR
  #308 on 2026-12-06. Of the open gaps list (#94) this plan builds G1
  (page basics), G6 (network) and G7 (agents), by decision 11; G5 (a
  device viewport) falls to decision 8. That issue is never edited,
  ticked or commented on by this work.
- **Spikes run (Section 10):** the inspector's private API answers,
  docks, switches tabs, and follows a moved web view; the resource-load
  delegate reports every request; service workers register in a
  WKWebView on macOS 27.2. Nothing was downloaded or installed.
- **Stage 0's spikes are run (Section 10.3, `spikes.md`):** with a
  proper host a folder extension's content script, background worker,
  action, popup and devtools page all run, so Stage 10 is on; the
  inspector docks in Overterm's real layout from 500 pt of width; its
  dock side and size are WebKit's own, one for the app, kept across
  launches; a docked inspector holds the column's width and is left
  behind by a parked page, which Stage 1 handles. A short list is left
  for a person to click through.
- **Still for the owner:** three small questions, Section 4.9, each
  with the answer that is built unless he says otherwise.

## 0. Scope and how this was checked

The owner's request (2026-12-06): treat the browser as a feature of its
own, add it as a new tab on the left, give it the developer tools of a
real browser, and analyse that in detail. This document is the analysis:
no app code, no build.

**Out of scope, decided by the owner on 2026-12-06:** Chromium is not
part of this feature, in any form. The analysis is of Safari and WebKit
only.

The owner answered this document's eleven decisions on 2026-12-06;
Section 11 records them, and Sections 4, 8 and 9 are the plan they
make. Sections 1 to 3 and 5 to 7 are the facts and options the answers
were given on, kept, with what a decision closed marked as decided.

"A new tab on the left" is an entry in the window's left rail, as
Docker's and Kubernetes' are, opening a browser that is both a page
over the body and a column beside the terminal (Section 4).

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
| Passkeys | `PublicKeyCredential` exists in the page, but every ceremony is refused at once in an ad hoc signed app (`NotAllowedError` in a few milliseconds, no sheet), and the entitlements that would change it kill an ad hoc signed app at launch **[run]** (Spike P3, `spikes.md` Section 6) | |
| Data stores | One shared persistent store, or one per checkout (`browser.isolation`, `WKWebsiteDataStore(forIdentifier:)`); the eraser clears a site or everything | **[read]** `BrowserDataStores.swift` |
| Links that open here | ⌘-click in the terminal, Tab Info's and a pane's ports, the pull request pane's links, by `browser.openLinks` (local addresses here by default); placement by `BrowserLinks.placement` | **[read]** `Sources/OvertermCore/Browser/BrowserLinks.swift` |
| Console | An injected script reports `console.*`, uncaught errors, rejections; a strip counts errors; the open panel has level chips, a text filter, times, Preserve Log, 500 lines. No prompt to type JavaScript | **[read]** `BrowserSession.consoleScript`, `BrowserConsoleFilter.swift` |
| Network | Nothing: a failed `fetch` is seen only if the page logs it | **[read]** issue-tracker#94, BROW-G6; no network code |
| Device mode | None: the page is as wide as the column (since built: Device Mode, Stage 11) | **[read]** #94, BROW-G5 |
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
  toolbar and the console, and WebKit moves frames by hand. In the E2E
  app the hammer docked the inspector below, inside the column (571 pt
  wide: inspector 500 pt high, the page left 216) and wide alike, with
  no layout conflict; under 500 pt of width WebKit opens its own window
  instead. Leaving the wide mode with it docked grew the window from
  1400 to 2140 pt, and selecting another tab left the inspector behind.
  **[run]** (Spike P1, `spikes.md` Section 2)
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
| Elements toolbar: colour scheme, reduced motion, increased contrast overrides | Inspector (while it is open) | behind the hammer | Safari's own | inspector |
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
| Docking: left, bottom, right, detached | Inspector | WebKit's choice | Overterm's place for it, in the column, wide and on the Browser page; the side by the inspector's own buttons | private API (`_setInspectorAttachmentView:`, `-attach`, `-detach`) **[run]** |
| Device Settings: user agent | Inspector; documented for remote targets, a control is present for a local one on 27.2 **[run]** | behind the hammer, if shown (Spike P2) | Overterm's own | public API (`customUserAgent`) **[run]** |
| Device Settings: disable images, styles, JavaScript | Inspector; as above | as above | JavaScript and images Overterm's own; styles the inspector's | public API (`allowsContentJavaScript`); private (`_setLoadsImagesAutomatically:`) **[unverified]** |
| Device Settings: disable site-specific hacks, cross-origin restrictions; ITP and click-measurement debug; WebRTC options | Inspector, remote | none | none: the switches that weaken a page are not built (decided, 5). Safari's inspector on the same page has them (Section 3.6) | — |
| Reload, Download Web Archive buttons | Inspector, remote | Overterm's own reload | Overterm's reload; Save as Web Archive | public API (`createWebArchiveData`) |
| A service worker's own inspector | Inspector (a target of its own); in Safari reached from Develop ▸ Service Workers | none | none at first | no API found that opens it from the app; by hand **[run]** the page's inspector shows no worker target (Spike P2) |
| An extension tab in the inspector | Inspector | none | not built (Section 3.3) | private API (`_WKInspectorExtension`) **[run]** |

### 2.2 What lives in Safari.app

| Safari feature | Lives in | Overterm today | With the plan | How |
|---|---|---|---|---|
| Responsive Design Mode: size presets, custom size by dragging, rotate | Safari.app | none | built: Device Mode (decision 8, reversed; Stage 11) — presets, a size typed, rotate, scaled to fit the column | public API: the web view's frame; private `_setViewScale:` for the fit **[run]** |
| Responsive Design Mode: pixel ratio | Safari.app | none | built: Device Mode's 1x/2x/3x | private API (`_setOverrideDeviceScaleFactor:`) **[run]** |
| Responsive Design Mode: Open with Simulator | Safari.app | the simulator is in the same column, apart from the page | built: open this address in the booted device | own code (`simctl openurl`) |
| Develop ▸ User Agent | Safari.app | none | built | public API **[run]** |
| Develop ▸ Show Web Inspector, JavaScript Console, Page Source, Page Resources | Safari.app | the hammer | built: menu items and keys | private API (`-show`, `-showConsole`, `-showResources`, `-showMainResourceForFrame:`) **[run]** for the first three |
| Develop ▸ Start Timeline Recording | Safari.app | none | built | private API (`-togglePageProfiling`), present **[run]**, not tried |
| Develop ▸ Start Element Selection | Safari.app | none | built | private API **[run]** |
| Develop ▸ Empty Caches | Safari.app | the eraser clears a site's data | built | public API (`removeData(ofTypes:)`) |
| Develop ▸ Open Page With (another browser, a simulator) | Safari.app | Open in Your Browser | built: Open in Safari, in Safari Technology Preview when installed, in the simulator | public API (`NSWorkspace`) |
| Develop ▸ Inspect Apps and Devices (devices, simulators, other apps) | Safari.app | none | not built: Safari does it, and lists Overterm's pages too | not possible in an app's inspector |
| Develop ▸ Service Workers, Web Extension Background Content | Safari.app | none | with web extensions (Stage 10), as far as the spike shows | **[unverified]** (Spike P4) |
| Settings ▸ Developer: disable local file and cross-origin restrictions, quirks; ITP debug | Safari.app | none | not built (decided, 5) | — |
| Settings ▸ Developer: allow unsigned extensions | Safari.app | none | with web extensions (Stage 10): load from a folder | public API (`WKWebExtensionController`, macOS 15.4) |
| Feature Flags | Safari.app | none | left to Safari | not possible: WebKit's feature switches are not an app's to list **[unverified]** |
| WebDriver ("Allow remote automation", `safaridriver`) | Safari.app | none | left to Safari: Overterm's agent tools are the app's automation | Section 3.5 |
| Safari's MCP server for agents (`safaridriver --mcp`, Safari 27) | Safari.app | 13 tools of Overterm's own | built to the same level, less the two emulation tools | Section 6 |

### 2.3 The count, and what it does not say

Counted over the 49 rows: 33 live in Web Inspector and 16 in
Safari.app.

- Of the inspector's 33: 25 are Safari's own, in the window; 4 are
  Overterm's (where it docks, user agent, disabling JavaScript and
  images, reload and web archive), because the inspector draws them
  only for a remote target or leaves them to the host; 4 are not built
  or not available (throttling, absent on this macOS; the remote-only
  switches that weaken a page; a service worker's inspector, unsettled;
  a tab of Overterm's inside the inspector).
- Of Safari.app's 16: 8 are built by Overterm; 2 come with web
  extensions (background content, loading an unsigned extension); 5 are
  left to Safari (Responsive Design Mode's sizes and its pixel ratio,
  inspecting other devices and apps, feature flags, WebDriver); 1 is
  not built (the Developer settings that weaken a page). Decision 8 was
  reversed later: the first two of the five are built after all, as
  Device Mode (Stage 11).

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
   the inspector closes. **[read]** What should outlive it (a user
   agent) is Overterm's own to hold.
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
  script, and `inspectorWebView` is declared in a "for testing" header:
  not used (decided, 5). The side is then the inspector's own dock
  buttons' to set. WebKit keeps it, and the docked size, in the app's
  own defaults domain: one value for the whole app, read once per
  launch, kept across launches. **[run]** (Spike P1.) No selector
  outside the "for testing" headers sets or reads either, and `attach`
  docks below and stores below, so the app never calls it to dock
  again.
- **WebKit lays the docked inspector out by frames.** The attachment
  view must be a frame-based container the browser's own Auto Layout
  doesn't fight; the docked inspector took all but 200 pt of the height
  by default **[run]**. Overterm cannot set the split (no selector
  that is not "for testing" does; the person drags it and WebKit keeps
  it), so it needs the wide mode or the Browser page of Section 4 to
  have room: under 500 pt of width WebKit does not dock at all, docked
  to a side the inspector keeps 500 pt and the page gets the rest, and a
  docked inspector holds the column's width. **[run]** (Spike P1; the
  rule Stage 1 builds is in `spikes.md`, Section 2.5.)
- **A docked inspector and a viewport set by the view's size collide.**
  With the inspector docked, setting the web view to 390 pt wide left
  the page at 1100×100: WebKit owns the frame while docked **[run]**.
  (cmux says the same of its own browser. **[read]**) With no device
  mode of Overterm's own (decided, 8) the collision does not arise.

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
- **A device mode of Overterm's own: built** (decision 8, reversed;
  Stage 11). Viewport by the web view's frame inside the page's
  container, pixel ratio by `_setOverrideDeviceScaleFactor:` (the page
  read 3), a device larger than the column scaled by `_setViewScale:`
  (the page still reads the device's width; the ratio override is the
  ratio over the scale), colour scheme by the view's `appearance`,
  print media by `mediaType` **[run]**. Touch is not emulated: the
  simulator is the way.
- **A small Develop menu**: user agent (`customUserAgent` **[run]**,
  held per page; kept because it is one public property and its own
  Develop item in Safari, not a device mode), disable JavaScript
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
app's (`_WKInspectorConfiguration` takes one **[read]**; not tried),
never from a local HTTP server. Not built: the bottom panel Overterm
already has does the same job without a second private API.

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
  gave the controller no tabs, windows or delegate, so that settled
  nothing.
- **Spike P4, with a proper host: it works.** Tabs, a window and a
  delegate supplied, permissions granted: the content script ran at
  `document_start`, the background service worker started, the action
  showed its label, icon, badge and popup, a command, `scripting`,
  `tabs`, `cookies`, `storage`, `declarativeNetRequest` and native
  messaging worked, and the `devtools_page` ran and created its panel
  when the inspector opened; the same with a persistent store. **[run]**
  `runtime.onInstalled` never fired, and `browser.devtools` is small
  (`inspectedWindow`, `panels`, `network.onNavigated`). **[run]**
  Every `WKWebExtension*` header is available from macOS 15.4 **[read]**;
  what 15.4's WebKit does behind them is **[unverified]**. Details and
  what Stage 10 needs: `spikes.md`, Section 1.
- Safari itself supports `devtools_page` and `devtools.panels.create`
  from Safari 16, but not `devtools.network.getHAR`,
  `network.onRequestFinished`, `elements.createSidebarPane` or
  `elements.onSelectionChanged`. **[read]** MDN browser-compat-data. A
  framework's devtools extension has to be one that runs in Safari;
  which do was not checked **[unverified]**.
- Decided (7): the spike first, with a proper host (P4, in Stage 0).
  If it works the code follows as Stage 10 without asking again; if
  not, the result goes back to the owner. It works: Stage 10 is on.

### 3.5 What WebKit itself offers agents

| Surface | What it is | State |
|---|---|---|
| Script in the page | `callAsyncJavaScript` in the page's world or a `WKContentWorld` of the app's own (public, macOS 11–12) | **[read]** in use: the snapshot, click, type, evaluate, the screenshot mask |
| Delegates | Navigation, dialogs, the resource-load delegate, `WKHTTPCookieStore`, `takeSnapshot`, `createPDF`, `createWebArchiveData` | **[read]**; partly in use |
| New in Safari 27's WebKit | `WKJSHandle` (a JavaScript object held across worlds), `WKContentWorldConfiguration` (a world that may read closed shadow roots, per-world inspectability), `WKSerializedNode` | **[read]** release notes; macOS 27 only, so behind availability checks |
| WebDriver, `safaridriver` | Apple's WebDriver server | **[read]** it automates Safari: each `safaridriver` "is capable of launching only the Safari version it's associated with", in isolated automation windows, one session at a time. No source says it can drive another app's web view **[unverified]** |
| Safari's MCP server | `safaridriver --mcp` (present in this Mac's `safaridriver --help` **[run]**), 17 tools, needs Safari's "Allow remote automation and external agents" | **[read]** Safari's own windows only. It is the yardstick for Section 6, not a component |
| WebKit's automation session | The private `_WKAutomationSession`: the engine side of WebDriver, which any app can host for its own web views. Its protocol (`Automation.json`) has commands for browsing contexts, navigation, script, mouse and keyboard interaction, screenshots, element layout, computed role and label, dialogs, file upload, cookies, permissions, virtual authenticators and web extensions | **[read]** headers and protocol; **[run]** below |
| The inspector's protocol | What Web Inspector speaks to the page: debugger, network with bodies, timelines, heap | No API hands an app a channel to its own web view's backend **[read]**. Two side doors: the frontend's script while the inspector is open **[run]**, and the automation protocol's `sendInspectorMessage` when a session permits inspector testing **[read]**, not tried. Neither is used (decided, 5 and 9) |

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
  person's (if the click lands; not settled) and virtual authenticators
  for passkey tests.
- The only way in from the app itself is through selectors named for
  testing. Without them a session's commands arrive from an outside
  driver over the system's remote-inspector service **[read]**, which
  would open Overterm's pages to whatever drives it; not wanted.
- A page under a session is marked: `navigator.webdriver` is true, and
  WebKit may relax or tighten other things for it. A person's own page
  should not be put under one silently.
- **Decided (9): not used.** The agents' tools stay on script and
  delegates, and nothing named "for testing" is called (5).

### 3.6 Open in Safari, the way out for what stays Safari's

- **What it is for**: feature flags, Safari's extensions, WebDriver, and
  Safari Technology Preview's newer WebKit.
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
  Overterm, signed in. Safari's Responsive Design Mode cannot be
  entered for another app's page from there **[run]** (Spike P2, by
  hand); the device settings of its inspector can. The documentation
  says so, and points at Overterm's own Device Mode (decision 8,
  reversed).
- Today's toolbar has Open in Your Browser (the default browser). The
  plan adds Safari by name, since the tools being matched are Safari's.

### 3.7 Service workers in WKWebView on macOS

No Apple or WebKit page states macOS support; on iOS they are limited to
app-bound domains or an entitlement, and WebKit bug 206741 ("WKWebView
support for Service Workers") is still open. **[read]** In the spike, on
macOS 27.2 in an ad hoc built program with a non-persistent store,
`navigator.serviceWorker.register` on `http://127.0.0.1` succeeded, the
worker's script was fetched, and Cache Storage took a write. **[run]**
Not checked: macOS 15 (the minimum), the shared persistent store, and
how the worker is inspected (Spikes P2, P5). `PushManager` was absent.
**[run]**

### 3.8 The options side by side

| | Inspector first-class (3.1) | Own panels and links (3.2) | Inspector tab (3.3) | Web extensions (3.4) | Automation session (3.5) | Open in Safari (3.6) |
|---|---|---|---|---|---|---|
| Gives | Section 2.1, in the window | The Develop menu, the network log and the links | Overterm's links inside the inspector | Safari's extensions in Overterm's pages | Input, authenticators, maybe the inspector's protocol, for agents | What stays Safari's |
| API | private, guarded | public, two private calls | private | public (macOS 15.4) | private, "for testing" | public |
| State | works in the spike | works in the spike | works in the spike | works with a proper host (P4) | answers; input unsettled | — |
| First version | about a week | 1–2 weeks a piece | a week | 2–3 weeks | — | a day |
| Main risk | a selector removed by a macOS update | the resource-load delegate removed | little value over the bottom panel | devtools extensions need Safari builds | test-only selectors; pages marked automated | signed out; the person leaves the window |
| In the plan | Stage 1 | Stages 6, 7, 8, 9 | not built | Stage 10 (P4 passed) | not used (decided, 9) | Stage 7 |

## 4. Placement and model

Decided (Section 11, 2 and 3): the browser exists **both** as a page
over the body, as Docker's and Kubernetes' pages are, **and** beside
the terminal as today; it opens from the left rail; and what was opened
in one place can be moved to the other. This section is the design
that gives all of that together.

### 4.1 Two kinds of workspace, one class

| | A tab's browser (today's) | The window's browser (new) |
|---|---|---|
| Belongs to | A terminal tab | The window; no tab |
| Shown in | The right-slot column, or wide (`ZoomedColumn.browser`) | The Browser page over the body (`WorkspaceOverlay.browser`, a `WorkspacePage`) |
| Beside the terminal | Yes | No: a page covers the body, as Docker's does |
| Room for the inspector | 420 pt and up; all of the window when wide | All of the window |
| Lives while | Its tab lives; parked when the tab isn't selected | The window lives; parked when the page isn't showing |
| Agents | The tab's agents act on it (`BrowserMCP`, a path and token per pane) | No agent reaches it |
| Session | Saved with its tab (today) | Saved with its window |
| Key | ⇧⌘B (kept) | `browser.page`, a new key |

Both are a `BrowserWorkspace` (its pages, which one shows) made of
`BrowserSession`s; nothing in those two classes knows which kind it is.
What is new is a second owner (the window) and a second place to show
one (the page). **[read]** for today's half:
`BrowserWorkspace.swift`, `TerminalWindowController+Browser.swift`

Why the window and not the app: a WKWebView is in one window at a time,
pages over the body are a window's (`WorkspacePages`), and a second
window showing "the app's" pages would need them torn away from the
first. What is the app's is what is not a live page: pinned addresses,
history, the shared profile. (Open question Q1.)

### 4.2 The Browser page

- Declared as a `WorkspacePage` (`declarePage`), like Docker's: its view
  made the first time it opens, `visibilityChanged` to park and unpark
  its pages, `windowClosing` to close them, `paletteItems` for ⌘K,
  `commandPress` for ⌘[ and ⌘]. A new `WorkspaceOverlay.browser` case.
  **[read]** `Sources/OvertermShell/Window/WorkspacePages.swift`
- Its view is a second `BrowserViewController` showing the window's
  workspace: the same toolbar, page strip, find bar, console and (Stage
  6) network list as the column's. One class, two instances, never the
  same workspace in both.
- There is room for the inspector docked to the side. Which side is
  the inspector's own dock buttons' to say, and WebKit keeps the
  choice; the app sets none by script (decided, 5; Section 3.1). The
  choice is one for the app, so the side picked here is the column's
  too **[run]**; where the column is too narrow for it, the column goes
  wide (`spikes.md`, Section 2.5).
- The page covers the terminal, so there is no agent to watch: it is
  the place for reading documentation, a dashboard, a pull request, and
  for long work in the inspector. Its toolbar's ✦ still hands the page
  to the selected tab's agent, as the person's own act.
- It is not a column: the right slot is untouched and
  `OvertermColumns` is not bumped. While the page shows, the column
  under it is covered like the rest of the body, and its pages stay as
  they are.
- Nothing asks at its ✕: no terminal is closing. Its pages stay open
  behind it until closed one by one or with the window.

### 4.3 The rail entry and its panel

`SidebarPanel.browser`: an icon in the left rail, in the user's order
like the others, with a panel that is the one list of everything this
window can show in a browser.

| Section | Rows | A click | Also offered |
|---|---|---|---|
| Browser Page | The window's pages | Opens the page on that one | Close; Move to This Tab |
| This Tab | The selected tab's pages | Opens the column on that one | Close; Move to the Browser Page |
| Other Tabs of This Checkout | Each tab's pages, by tab | Selects the tab, opens the column | — |
| Servers | The tab's ports; the checkout's containers' published ports; Kubernetes forwards | Opens beside the terminal (Q2) | Open in the Browser Page; Open in Safari |
| Pinned | Addresses pinned by the person | As Servers | Unpin |
| Recently Closed | The last pages closed in this window | Reopens where it was closed | — |

- Every row comes from a model the window already holds (the
  workspaces, the tab's ports, Docker's and Kubernetes' models); the
  panel asks git, `docker` or the cluster nothing, and builds nothing
  while it is not the panel on screen (`SidebarModel`). **[read]**
  CLAUDE.md's rule
- "New Page", "New Private Page" and the address field's key sit in the
  panel's header.
- The simulator has a row ("Simulator", the booted device's name) that
  opens the column on it.

### 4.4 Moving a page

"What was opened from the rail can later be moved to the full page",
and back.

- **What moves is the `BrowserSession` itself**: one object taken out of
  one workspace's list and put into the other's, its one WKWebView
  re-parented. Never a second web view for the same page: that would be
  a second load, a second session, two consoles.
- **What comes with it**, because it lives in the session or in its web
  view: the back-forward list, scroll position and the page's own
  state, the console's log, the network log, the zoom, a Private Page's
  store. In the spike a web view moved to another window's container
  kept a script variable and its history entry. **[run]**
- **The inspector comes too.** With the inspector open and docked, the
  web view was moved to another window and its attachment view named
  again: the inspector's view left the first window and docked in the
  second, still connected. **[run]**
- **Cookies are not a question**: one shared profile (decided, 6), so a
  moved page is signed in exactly as before.
- **The verbs**: "Move to the Browser Page" (a tab's page: the page's
  tab menu, the toolbar, the panel's row, ⌘K) and "Move to This Tab" (a
  window's page: to the selected tab, since the tab it once came from
  may be gone). The moved page becomes the one showing in its new
  place, and that place opens.
- **A page another page opened** (a popup) moves alone; its opener keeps
  its handle, since WebKit holds that, not the workspace.

**Agents, and the rule.** An agent's tools act on its own tab's
workspace, reached by its pane's path and token; that is the isolation
the bridge was built for. **[read]** docs/architecture.md, Browser. So:

- **An agent only ever sees its tab's pages.** The window's pages are in
  no pane's workspace, so no path or token of `BrowserBridge` leads to
  them and nothing in the bridge changes.
- **A page moved to the Browser Page leaves the agent's reach.**
  `browser_tabs` stops listing it; a call in flight on it ends as a
  tool result saying the person moved the page out of this tab; the
  host guard's hold on it is dropped.
- **It is said where it is done**: the verb reads "Move to the Browser
  Page — agents in this tab will no longer see it" when the tab has an
  agent.
- **A page moved into a tab enters that tab's agents' reach**, at the
  host gate's next check: if its host isn't one the agent may use, the
  agent's next read asks, as it does today for a page that navigated by
  itself. The verb says "agents in this tab will be able to see it".
- **An agent can't move a page**, in either direction, and can't open
  one on the Browser Page.

### 4.5 Links, and where a new page goes

- A link clicked in a terminal, a pane's port, the pull request pane's
  links: unchanged, the tab's column, by `BrowserLinks.Policy` and
  `BrowserLinks.placement`. They are about that tab.
- A link clicked while the Browser Page shows (in a page of it): a new
  page there.
- An address typed in the panel's header, a Servers or Pinned row: by
  default beside the terminal; "Open in the Browser Page" on the row.
  (Open question Q2.)
- ⌘K: "Open in Browser…" (the column, as today) and "Open in the
  Browser Page…".

### 4.6 Profiles

Decided (6): one shared profile, as today, and a **Private Page**: a
page whose store is `WKWebsiteDataStore.nonPersistent()`, marked in its
tab and in the panel, gone when it closes. A popup of a private page is
private (WebKit hands it the opener's configuration). No per-checkout
profiles are added. The opt-in setting that exists on main today
(`browser.isolation`, one store per checkout, built for #94's G8) is
left as it is by this plan (Open question Q3).

### 4.7 Keys

Each is a `KeyCommands` entry and a `MainMenu.command` under View ▸
Browser, mirroring Docker's `docker.page` and `docker.panel`.

| Command | Id | Key |
|---|---|---|
| Browser beside the terminal | `browser.toggle` | ⇧⌘B, kept |
| Focus the Browser's Address | `browser.focusAddress` | kept |
| Show the Browser Page | `browser.page` | a free ⌥⌘ key, picked against `KeyCommands` |
| Browser Panel | `browser.panel` | none by default, as most panels |
| Zoom Browser (wide) | `browser.zoom` | new entry, no default key |
| Move to the Browser Page / to This Tab | `browser.movePage` | new entry, no default key; in ⌘K |
| Web Inspector, Console, Element Selection | `browser.inspector`, `.console`, `.selectElement` | ⌥⌘I, ⌥⌘C, ⇧⌘C while a browser has the keyboard (Ghostty eats ⌥⌘I only in a terminal) |
| New Private Page | `browser.privatePage` | picked against `KeyCommands`; only while a browser has the keyboard |

### 4.8 The simulator

It stays the column's second mode. It is not offered on the Browser
Page: it is one device per window and belongs beside the code that runs
in it. Devices per tab (G11) and taps under Xcode 27 (G3) are #94's and
not part of this plan.

### 4.9 Open design questions

Decided on 2026-12-06 by the owner: all three as recommended. The
Browser Page's pages are the window's; an address opened from the rail
goes beside the terminal by default (`browser.opensIn`); the existing
`browser.isolation` setting is left alone.

- **Q1. The Browser Page's pages: the window's, or the app's?**
  Recommended: the window's (4.1). The app's would follow Docker's
  model, but a web view can't show in two windows, so a second window
  would either show nothing or take the pages away.
- **Q2. Where does an address opened from the rail go by default?**
  Recommended: beside the terminal (the column), with "Open in the
  Browser Page" on every row, and a setting (`browser.opensIn`: column
  or page) for people who want the other. The reason: the rail is most
  often used with a terminal in view.
- **Q3. The existing per-checkout store setting.** `browser.isolation`
  is on main, off by default, and in people's settings.json. "No
  per-checkout profiles" is read here as "build none"; recommended:
  leave the existing setting alone. Removing it would sign out whoever
  turned it on, and is a change to a shipped setting, so it is yours to
  ask for.

### 4.10 The readings that were weighed

| Reading | Outcome |
|---|---|
| A rail entry, the page in the right slot or wide | Built: 4.3, with today's column |
| A page over the body, as Docker's | Built: 4.2 |
| A browser as a tab in the tab strip | Not built. A `Tab` is a terminal throughout (`tab.terminal`, `tab.terminals`, sessions, suspension, close checks); the Browser Page gives the full-body browser without changing the tab model |
| A browser pane in a split | Not built: `SplitTree` holds terminals |

## 5. What "complete" means beyond the tools

### 5.1 A browser's basics

| Thing | State | What it takes on WKWebView | Whose |
|---|---|---|---|
| Pages, reopen closed, find, zoom | Done (#78) | Drag reorder is left | — |
| History, suggestions, pinned addresses | Missing | A store of visited and pinned addresses in the support folder (through `AppEnvironment`); the address field's completion | #94 G9; the rail panel (Stage 4) shows them |
| File picker, `prompt()`, HTTP auth, a local untrusted certificate, camera and microphone | Missing | Public delegate methods: `runOpenPanelWith`, `runJavaScriptTextInputPanel`, `didReceive challenge` (password, server trust, client certificate), `requestMediaCapturePermissionFor` | #94 G1; Stage 2 |
| Client certificates | Missing | The same challenge, with an identity picked from the keychain | Not listed anywhere; with Stage 2 |
| Downloads | Missing | `WKDownload` (macOS 11.3): ask where, show progress, never open by itself. Whether WebKit marks the file quarantined for an unsandboxed app is **[unverified]**; set `quarantineProperties` explicitly | #94 G1; Stage 2 |
| Passkeys and WebAuthn | Refused | The API is in the page, but WebKit refuses every ceremony in an ad hoc signed app, and the browser entitlement can't ride on an ad hoc signature **[run]** (Spike P3, `spikes.md` Section 6: a team signature and Apple's browser entitlement are the owner's call). Virtual authenticators for tests are in WebKit's automation protocol **[read]** (Section 3.5) | Later |
| Device mode: viewport, pixel ratio | Built: Device Mode (decision 8, reversed; Stage 11) | View ▸ Develop ▸ Device Mode and the toolbar's phone: presets, a size typed, rotate, 1x/2x/3x, the device's Safari user agent, colour scheme, print media; scaled to fit; the simulator for a real device's rendering | #94 G5 |
| Touch events | Missing | No switch in WebKit **[read]**; Safari's Responsive Design Mode doesn't emulate them either, nor does Device Mode. | The simulator |
| Reduced motion, contrast | Missing | The inspector's Elements toolbar, while it is open **[read]**; no switch for an app **[read]** | Inspector |
| Network throttling, offline | Missing | Not in the inspector on 27.2 **[run]**. macOS's Network Link Conditioner is the system-wide tool; a proxy through `WKWebsiteDataStore.proxyConfigurations` (macOS 14) is possible in principle **[unverified]** and heavy | Not planned |
| Extensions | Missing | Section 3.4: Spike P4, then Stage 10 | Decided, 7 |
| Print, PDF, web archive | Missing | `printOperation(with:)`, `createPDF`, `createWebArchiveData` (macOS 11), all public | Small; with the Develop menu |
| Picture, full-page picture, recording | Picture done, masked | Full page by `WKSnapshotConfiguration` over the document's height in strips, masked the same way; recording has no WebKit API (screen capture of the pane only) | Later |
| Service workers | Work on 27.2 **[run]** | Check macOS 15 and the shared persistent store (Spike P5) | — |

### 5.2 The links only Overterm can make

These are what a browser in this window has over Safari beside it. Each
is small once the panel it starts from exists.

- **A server → open here.** The tab's ports are offered today (the empty
  column, ⌘K). The same row for a container's published port (Docker's
  model has them), a Kubernetes port-forward (`KubeForwards`), a
  Compose stack on free ports (`ComposePorts`), and Activity's ports.
  The rail panel's "Servers"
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
| `page_interactions` | Click, type, scroll, hover, key press | click and type, by script | scroll, hover, keys, select, by script events. Input the page takes for the person's own: not offered (decided, 9) | script |
| `browser_dialogs` | Alerts, confirms, prompts | answered at once for a parked page | read and answered by the agent | delegate |
| `evaluate_javascript` | Run script | `browser_evaluate` | has | — |
| `screenshot` | A PNG | `browser_screenshot`, masked | has; full page later | — |
| `browser_console_messages` | The console | `browser_console` | has | — |
| `list_network_requests` | Requests | none | `browser_network`: address, method, status, type, timing | private API (resource-load delegate) |
| `get_network_request` | One request: headers, body, timing | none | headers masked; request body; response body where the page's wrapper saw it; asked (Section 6.3) | the delegate; script |
| `set_viewport_size` | Viewport | none | none: no agent tool. The agent is told the person can turn on Device Mode in the column | — |
| `set_emulated_media` | Colour scheme, reduced motion, print | none | none (decided, 8) | — |

What Overterm's tools have that Safari's don't: they act on the page the
person is looking at, signed in as the person is; a host gate
(`browser.agentHosts`); masked screenshots; and the page's checkout,
terminal and editor in the same server.

### 6.2 Beyond that list

- **The automation session** (Section 3.5) would add input events the
  page can't tell from a person's, file upload without a picker, virtual
  authenticators, and perhaps the inspector's protocol. It answers from
  inside the app only through test-named selectors, and it marks the
  page as automated. Not used (decided, 9).
- **Which pages.** An agent's tools reach its own tab's pages only. The
  window's Browser page is outside every agent's reach, and a page moved
  there leaves it (Section 4.4).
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
| A page of the window's Browser page | Never: no tool lists, reads or acts on one, and no tool moves a page |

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
- **Disable cross-origin restrictions** and the other switches that
  weaken a page's protection are not built (decided, 5).
- **Downloads** ask where, are marked quarantined, never open
  themselves, and an agent's click that starts one is asked.
- **HTTP auth and client certificates**: a password typed into the sheet
  is kept for the page's life only; nothing on disk (as #94 G1 says).
- **Web extensions**, if they come, run with what the person grants
  them, over the shared profile: an extension granted a site reads the
  person's signed-in pages there, as in Safari. An extension is code
  from outside, so loading one and granting it a site are the person's
  acts, never an agent's; none runs in a Private Page unless allowed.
- **Open in Safari** hands an address to another app. A local address
  is harmless; for any other the query is the person's to send, as with
  Open in Your Browser today.
- **One shared profile** (decided, 6): every page of every tab and of
  the Browser page is signed in alike, so what keeps an agent from a
  site is the host gate, and what keeps a page from every agent is the
  Browser page (Section 4.4). A Private Page shares nothing and leaves
  nothing.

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
  remembered state, the window's pages) must go through it too.
- **What the private API lets a test check** **[run]**:
  `_isBeingInspected`, the inspector's `isVisible`, and the frames of
  the attachment container and of the inspector's view. That is enough
  for "⌥⌘I opens it docked, it is still open after a tab switch and
  back, and it follows a page moved to the Browser page". The scenarios
  live in the app's binary, so they too call nothing named "for
  testing" (decided, 5): which tab the frontend shows is not checked.
- **The network log** needs HTTP, which a `file:` page doesn't give: a
  small server of the tests' own on 127.0.0.1 (as `FakeKubeAPI` and
  `FakeDockerEngine` are), serving a page that fetches, fails and posts.
  The log's model is pure and unit-tested apart from WebKit.
- **Move**: a scenario moves a page both ways and checks one web view
  (the same object), its history length, the workspaces' lists, and
  that the tab's `browser_tabs` no longer lists it.
- **User agent**: the page reports it to the test, as the spike's did.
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

## 8. The plan, as decided

In order of what a person would notice:

1. **Web Inspector, first-class.** A key, a docked place inside
   Overterm's own layout, open or closed remembered per page; the
   hammer stays. This alone puts 25 of Section 2's 49 features in the
   window as Safari's own.
2. **A browser that works as one**: file picker, downloads, `prompt()`,
   HTTP auth, certificates (#94's G1, built here).
3. **The Browser Page** over the body, and **the rail entry** whose
   panel opens the page, the column, a server or a pinned address; and
   **Move** between a tab and the page.
4. **A network log of Overterm's own**, for its links: Ask Why, the API
   client, Copy as cURL, the agents' network tools (G6).
5. **A Develop menu**: the inspector's commands, user agent, disable
   JavaScript and images, Empty Caches, web archive, and **Open in
   Safari** for the rest that stays Safari's; **Device Mode** (decision
   8, reversed; Stage 11).
6. **The links** of Section 5.2: stack frame to editor first.
7. **Agents at the level of Safari's own MCP tools**, less emulation, on
   script and delegates (G7).
8. **Web extensions**, if Spike P4 shows a host that works.

Not built, by decision: anything
on WebKit's automation session (9), per-checkout profiles (6), anything
named "for testing" (5). Not built, by this document's own judgement:
an Overterm tab inside the inspector (the bottom panel does the job),
a browser as a tab kind.

Said plainly: the tools inside Overterm's window are Safari's, on
Safari's engine, and that is the scope chosen. A phone-sized view and
a pixel ratio are Overterm's own Device Mode, on the page signed in;
touch is the simulator's; network throttling is in neither on this
macOS.

## 9. Stages

Each is a PR-sized step; sizes are rough. "#94" marks an item of
bahattincinic's list that this plan builds (decided, 11). Those lines
in #94 are never ticked, edited or commented on by this work: they stay
for him or the owner to tick.

| Stage | What | Size | #94 |
|---|---|---|---|
| 0 | **Spikes** P1 (the inspector in Overterm's real layout), P2 (its tabs walked by hand), P4 (a proper web-extension host; its answer decides Stage 10) | 2–3 days | — |
| 1 | **Inspector first-class**: a frame-based attachment container; ⌥⌘I, ⌥⌘C, ⇧⌘C and menu items; open remembered per page, the side and the size left to the inspector's own buttons and divider (WebKit keeps one of each for the app; Spike P1); the column goes wide when what is left of the page is under 320 pt wide or 160 pt high, and before a dock under 500 pt; closed when parked and before the column leaves wide, opened again when shown; never `attach`; WebKit's own window as the fallback when a selector is missing; `browser` scenario checks that send only `show` and `close` | ~1 week | — |
| 2 | **Page basics**: file picker; `prompt()`; HTTP auth and client certificates (nothing on disk); "Proceed this session" for a local untrusted certificate; downloads (ask where, quarantined, never opened); camera and microphone asked. A local test page and a check for each | 1–2 weeks | **G1** |
| 3 | **The Browser Page**: `WorkspaceOverlay.browser` declared as a `WorkspacePage`; the window's workspace and its second `BrowserViewController`; parked when hidden; saved with the window's session; `browser.page`, ⌘K rows; Private Page | 1–2 weeks | — |
| 4 | **Rail entry and panel**: `SidebarPanel.browser`; the sections of 4.3; pinned and recent addresses in the support folder; address suggestions from them | 1–2 weeks | G9 in part |
| 5 | **Move**: a session taken from one workspace and adopted by the other; the inspector re-attached; the agents' rule and its words; calls in flight ended; scenario checks both ways | ~1 week | — |
| 6 | **Network log**: a pure `BrowserNetworkLog` fed by the resource-load delegate (script fallback); failed requests in the strip's count and a list in the bottom panel; Copy as cURL; `browser_network` with headers masked | 1–2 weeks | **G6** |
| 7 | **Develop menu and Open in Safari**: Show Web Inspector, Console, Page Source; Start Element Selection, Start Timeline Recording; User Agent; disable JavaScript and images; Empty Caches; Save as Web Archive, PDF, Print; Open in Safari, in Safari Technology Preview when installed, in the simulator; the documentation's lines on Responsive Design Mode and on Safari's Develop menu | ~1 week | — |
| 8 | **Links**: (a) stack frame → editor through source maps; (b) request → API client; (c) error or failed request → tab attention and Ask Why; (d) element → agent. Four small PRs | 2–3 weeks in all | — |
| 9 | **Agents at Safari's level**: wait, scroll, hover, keys, select, dialogs; the snapshot through shadow roots and frames with states; one request's detail, storage and cookies by Section 6.3 | 1–2 weeks | **G7** |
| 11 | **Device Mode** (decision 8, reversed; issue-tracker#149): per page, never saved; View ▸ Develop ▸ Device Mode (`browser.deviceMode`, no key), the toolbar's phone, ⌘K. The web view at the device's size in the page's container (the inspector's attachment view, so a docked inspector shrinks the container and never the device), centred, scaled to fit with the scale said; a bar: preset, W × H, rotate, 1x/2x/3x (greyed with why without the private call), the device's Safari user agent, colour scheme, print media. Off gives back what was. Touch not emulated. Unit tests and the `browser` scenario reading `innerWidth`, `devicePixelRatio` and `matchMedia` from a local page, the inspector docked | ~1 week | **G5** |
| 10 | **Web extensions** (P4 passed; decided, 7: code follows without asking again): a host for `WKWebExtensionController` over both kinds of workspace; load from a folder; actions and popups in the toolbar; permissions asked; a list in Settings; macOS 15.4 and later; `spikes.md`, Section 1.5 | 2–3 weeks | — |

Stages 1 to 9 are twelve to eighteen weeks of one person; Stage 10 on
top. Each of 1 to 7 can be released on its own. The order
can bend: 6 needs nothing of 3 to 5, and 2 nothing of 1.

**Where to start:** Stage 0's three spikes at once (P4 first, since its
answer is owed to the owner either way), then Stage 1.

What of #94 this plan does not build: G3, G10 and G11 (the simulator,
reload on save) are untouched. G5 (a phone or tablet viewport) was at
first left to Safari (decided, 8) and is built after all as Stage 11.

## 10. Spikes

### 10.1 Run for this document (2026-12-06, macOS 27.2.1)

Throwaway AppKit programs (Objective-C), each with its own windows
shown without being made key, a page served from 127.0.0.1 by a local
file server, a non-persistent data store. Six runs of ten to twenty
seconds.

| # | Question | Result |
|---|---|---|
| R1 | Does `_inspector` answer, and to what? | `show`, `close`, `hide`, `attach`, `detach`, `connect`, `showConsole`, `showResources`, `toggleElementSelection`, `togglePageProfiling`, `showMainResourceForFrame:`, `inspectorWebView`, the extension-host methods: present. `_attachRightForTesting`, `_attachLeftForTesting`, `isAttached`: absent |
| R2 | Does the inspector dock in an app's own view? | Yes: by default a sibling of the web view, at the bottom, taking all but 160–200 pt; with `_setInspectorAttachmentView:` a sibling of the named container, which WebKit resizes. `detach` and `attach` move it between a window and the dock. Dock side set through the frontend's `requestSetDockSide` (reached through `inspectorWebView`, so not used by the app: decided, 5) |
| R3 | Which tabs and backend commands does a local WKWebView's inspector have? | All eleven tabs; `isRemote` false; the commands of Section 2.3; no throttling command |
| R4 | Can Overterm add its own tab to the inspector? | Yes: `registerExtensionWithID`, `createTabWithName`, `showExtensionTabWithIdentifier` all succeeded; the tab appeared and loaded a local page |
| R5 | Does `_WKResourceLoadDelegate` give the page's requests? | Yes: document, stylesheet, worker script, a `fetch`, a 404; request and response headers; a POST's body (24 bytes) in `HTTPBody`. No response bodies |
| R6 | Service workers in a WKWebView on macOS? | Registered on `http://127.0.0.1`; Cache Storage wrote. `PushManager` absent |
| R7 | Emulation from the app? | Viewport by frame: yes (390 wide read 390), but not while the inspector is docked to the same view (read 1100×100). Pixel ratio 3 by `_setOverrideDeviceScaleFactor:`: yes. User agent: yes. Colour scheme by `appearance`: yes both ways. Print media by `mediaType`: yes. Touch: no. (All but touch are used by Device Mode, decision 8 as reversed; the docked case is answered by the container: the attachment view is the page's container, so the web view inside keeps its frame — read 393 wide with the inspector docked below.) |
| R8 | `WKWebExtensionController`? | The classes exist; a folder extension and its context loaded without error. Its content script did not run and its devtools panel did not appear, in a host that supplied no tabs, windows or delegate: unsettled (P4) |
| R9 | Does WebKit's automation session answer from inside the app? | Yes, through three "for testing" selectors: contexts, script, screenshot, cookies answered; a mouse interaction returned success without reaching its target. Recorded for completeness: not used (decided, 9) |
| R10 | Safari and Safari Technology Preview here? | `com.apple.Safari` resolves; Technology Preview is not installed; `safaridriver --help` lists `--mcp` |
| R11 | Does a page survive a move to another window, with its inspector open? | Yes: the web view, re-parented into a second window's container and its attachment view named again, kept a script variable and its history entry; the docked inspector left the first window and docked in the second, still connected |

### 10.2 To run

P1, P2 and P4 were run on 2026-12-06 as Stage 0; their results are in
Section 10.3 and, in full, in `spikes.md`. P3 was run on 2026-12-07
(`spikes.md`, Section 6). P5 and P6 remain.

Nothing here needs a download or an install.

| # | Settles | How | Size | For |
|---|---|---|---|---|
| P1 | What the inspector does inside Overterm's real layout, and that a frame-based container tames it; the same on a page over the body | In the E2E app (`OVERTERM_E2E`), a scratch branch | half a day | Stage 1 |
| P2 | Which inspector features work for a WKWebView: Timelines recording, heap snapshots, local overrides, the Audit tab, what the Device Settings control shows for a local target, how a service worker is inspected; and, from Safari's Develop menu on the spike's inspectable page, what Safari offers for another app's page (its inspector's Device Settings; whether Responsive Design Mode can be entered) | By hand in the spike's window, a checklist; Safari opened by the person running it | half a day | Stage 1, 7 |
| P3 | Whether a passkey ceremony completes in an ad hoc signed app's web view | A local page calling `navigator.credentials.create` | 2 hours | Stage 2 |
| P4 | **Web extensions with a proper host**: tabs and windows supplied, the delegate, permissions granted; does a content script run, a toolbar action and popup show, a background page start, a `devtools_page` reach the inspector; with the shared persistent store; what macOS 15.4 has against 27.2 (from the headers' availability) | Extend the spike with a throwaway extension | 1–2 days | Stage 10; reported to the owner either way |
| P5 | Service workers on macOS 15 and with the shared persistent store | The spike on a macOS 15 machine or VM | 2 hours, needs the machine | — |
| P6 | Memory per page and for the inspector | The spike with a few pages, `footprint` on the exact pids | 2 hours | — |

### 10.3 Stage 0, run on 2026-12-06 (macOS 27.2.1)

In full, with the by-hand list: `docs/design/browser/spikes.md`.
Throwaway programs of their own windows and, for R12, the E2E app in a
scratch branch that was never pushed. No "for testing" selector, no
synthetic input, nothing downloaded.

| # | Question | Result |
|---|---|---|
| R12 | P1: the inspector in Overterm's real layout | **[run]** The hammer docks it below inside the column (571 pt: inspector 500 pt high, page 216) and wide, as the page is pinned today and in a frame-based container named with `_setInspectorAttachmentView:`; no layout conflict. Under 500 pt of width WebKit opens its own window. Leaving wide while docked grew the window from 1400 to 2140 pt; a parked page's inspector is left behind (plain) or stays over an empty container (container) |
| R13 | P1: does the dock choice survive a relaunch? | **[run]** Yes. WebKit keeps side, height, width and attached-or-window in the app's defaults (`__WebInspectorPageGroupLevel1__.WebKit2Inspector…`), one value for the app, read once per launch. Docked to a side the inspector keeps at least 500 pt: a 700 pt place leaves the page 200. `attach` docks below and stores below. The click on the inspector's own dock button is by hand |
| R14 | P2: which inspector features answer | **[run]** `show`, `close`, `showConsole`, `showResources`, element selection and a Timelines recording (`togglePageProfiling`, `isProfilingPage`) answer; the page is offered to Safari (`_allowsRemoteInspection`). By hand **[run]**: heap snapshots (Timelines ▸ Memory, JavaScript Allocations), local overrides (Sources ▸ + ▸ Local Override… opens its form), Audit (under », the Accessibility audit runs) work; Device Settings for a local target holds only Core Features (images, CSS, JavaScript) and Media; a service worker shows nowhere — no Cache Storage in Storage, no worker in the console's context picker. Safari's Responsive Design Mode cannot be entered for another app's page **[run]**; the checklist and the results are `spikes.md`, Section 4 |
| R15 | P4: a proper web-extension host | **[run]** Works: content script at `document_start`, background service worker, action with badge and popup, command, `scripting`, `tabs`, `cookies`, `storage` kept across launches, `declarativeNetRequest`, native messaging, options page, `devtools_page` and its panel; with a non-persistent and a persistent store. `runtime.onInstalled` did not fire. All headers `API_AVAILABLE(macos(15.4))` **[read]** |

## 11. Decided on 2026-12-06 by the owner

Each with what this document had recommended, and what follows where
the answer differs.

1. **How far, within WebKit: everything, web extensions included.**
   The inspector first-class, Safari.app's part rebuilt, the network
   log and the links, and web extensions now (through decision 7's
   spike). Recommended had been to leave extensions for later.
   *Follows:* Spike P4 moves into Stage 0 and Stage 10 is in the plan.
   The automation session stays out (9).

2. **Placement: both, and flexible.** The browser exists as a page over
   the body, like Docker's and Kubernetes', and opens from the left
   rail; what was opened from the rail can later be moved to the full
   page. Recommended had been the rail entry with the column only.
   *Follows:* Section 4: a `WorkspacePage` for the window's browser, the
   rail panel listing and opening both, and Move in both directions
   (Stages 3, 4, 5).

3. **Ownership: both.** A browser can belong to a terminal tab, as
   today, and there is a browser used as a page like Docker and
   Kubernetes, not tied to a tab. Recommended had been the tab only.
   *Follows:* two kinds of `BrowserWorkspace`; agents see only their
   tab's (4.4); the page's is taken to be the window's (Q1).

4. **The right-slot column and ⇧⌘B: kept; keys added.** As recommended.
   Section 4.7.

5. **Private API: guarded, each with a fallback; nothing named "for
   testing".** As recommended. In use: `_inspector` and its methods,
   `_setInspectorAttachmentView:`, `_WKResourceLoadDelegate`.
   *Follows:* `inspectorWebView` is declared in a "for testing" header,
   so neither the app nor its scenarios use it: the dock side is not
   set by script. The person picks it with the inspector's own dock
   buttons; WebKit keeps that choice across launches, for the whole
   app, and no setter outside the "for testing" headers exists
   **[run]** (Spike P1). The docked side is bottom unless the person
   changes it. `_setOverrideDeviceScaleFactor:` is no
   longer needed (8). The switches that weaken a page are not built.

6. **Profiles: the shared profile, as today, and a Private Page. No
   per-checkout profiles.** Recommended had been per checkout by
   default. *Follows:* Section 4.6; a moved page has no cookie question;
   the existing opt-in `browser.isolation` setting is left alone (Q3).

7. **Web extensions: spike first.** A proper extension host; if it
   works, code follows without asking again; if not, back to the owner
   with the result. As recommended, with the go-ahead given in advance.

8. **Device mode: built, Overterm's own** (reversed by the owner; first
   decided "not built, Safari's Responsive Design Mode is used").
   The first decision sent a phone-sized view to Safari, through Open in
   Safari and through Safari's Develop menu on Overterm's inspectable
   pages. Spike P2's by-hand check (#137) then showed Safari can't enter
   Responsive Design Mode for another app's page **[run]**, and Open in
   Safari loses the session (the address only, signed out), so neither
   route showed the page as it is in Overterm. The owner reversed it:
   **Device Mode** (Stage 11, issue-tracker#149), per page and never
   saved, from View ▸ Develop, the toolbar's phone and ⌘K: the page in
   Overterm's own web view, signed in, at a preset's or a typed size,
   rotated, scaled to fit the column (the scale said), at 1x/2x/3x
   (`_setOverrideDeviceScaleFactor:`, greyed with why where WebKit has
   none), with the device's Safari user agent if asked (off gives back
   User Agent's choice), a colour scheme and print media. A docked Web
   Inspector keeps the device's size: the inspector's attachment view
   is the page's container, which it shrinks, and the web view inside
   keeps its frame **[run]**. *Still not:* touch events (no switch in
   WebKit; the simulator is the way), no agent tool to set a device —
   an agent asking is told the person can turn Device Mode on. Kept as
   they were: Develop ▸ User Agent, Open in Safari and Open in
   Simulator; reduced motion stays the inspector's Elements toolbar.

9. **Agents: Safari's tool list as the level, on script and delegates,
   credentials masked or asked; no automation session.** As recommended
   for now, and the later option is closed. *Follows:* no input the page
   takes for the person's, no virtual authenticators; Safari's
   `set_viewport_size` and `set_emulated_media` have no counterpart (8):
   the person's Device Mode is the way.

10. **Open in Safari, and in Safari Technology Preview when installed:
    added.** The address only, saying it opens signed out; and the
    documentation's line about Safari's Develop menu. As recommended.

11. **#94: no coordination needed.** bahattincinic will not touch those
    items; this plan proceeds and builds the overlapping parts: G1 (page
    basics, as an early stage), G6 (network), G7 (agents). G5 falls to
    decision 8. Recommended had been to agree the shapes first.
    *Follows:* Stages 2, 6 and 9. His issue is still never edited,
    ticked or commented on by this work; those lines stay for him or
    the owner to tick.

Still open, and small: Q1, Q2 and Q3 of Section 4.9, each with the
answer that is built unless the owner says otherwise.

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
