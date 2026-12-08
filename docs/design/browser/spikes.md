# The browser's Stage 0 spikes: what is true

The three spikes that `analysis.md` (Sections 9 and 10.2) asks for before
any code: P1 (the Web Inspector in Overterm's real layout), P2 (which of
its tabs work, and what Safari's Develop menu offers for an Overterm
page) and P4 (a proper web-extension host). No app code came of them;
the programs were thrown away. P3 (passkeys) was run a day later, after
Stage 2, and is Section 6.

## Summary

- **P4, web extensions: works. Stage 10 is on.** With a host that gives
  `WKWebExtensionController` its tabs, its window and a delegate, an
  unpacked folder extension (manifest version 3) ran its content script
  at `document_start`, started its background service worker, showed
  its toolbar action with a badge and its popup, answered a command, ran
  `scripting`, `tabs`, `cookies`, `storage`, `declarativeNetRequest`
  and native messaging, and its `devtools_page` ran when the inspector
  opened. **[run]** The earlier failure (analysis, R8) was the host's:
  it gave the controller no tab. Two things did not happen and are
  written down in Section 1.3; neither blocks the stage.
- **P1, the inspector in the layout: it docks, as the page is laid out
  today and in a frame-based container, in the column and wide (run in
  the E2E app). Three things change Stage 1.**
  1. Under 500 pt of width WebKit does not dock at all: the inspector
     opens in WebKit's own window. The column's minimum is 420 pt.
     Docked, it holds the column's width: leaving the wide mode with it
     open grew the window from 1400 to 2140 pt, and a parked page's
     inspector is left behind. **[run]**
  2. The dock side and the docked size are WebKit's own, kept in the
     app's defaults domain, one value for the whole app, read once per
     launch. They do survive a relaunch. Overterm can neither set nor
     read them by a call that is not "for testing", so "size remembered
     per page" (Stage 1's row) cannot be built; open-or-closed per page
     can. **[run]**
  3. Docked to a side, the inspector never goes under 500 pt and takes
     the page's width to do it: in a 700 pt column the page is left
     200 pt, at 500 pt it is left none. **[run]** Stage 1 needs a rule
     for a place that is too narrow for the side the person chose
     (Section 2.5).
- **P2, the inspector's tabs: what a program can ask was asked; the
  rest is a checklist for a person.** Opening, closing, the Console and
  Sources tabs, element selection and a Timelines recording all answer
  through the inspector's own object. **[run]** Heap snapshots, local
  overrides, the Audit tab, the Device Settings control, a service
  worker's inspector, and everything in Safari's Develop menu need a
  person's clicks and are listed in Section 4; nothing was driven by
  synthetic input.
- **By hand, for the owner:** Section 4, twelve short items, about
  twenty minutes.
- **P3, passkeys: not in an ad hoc signed app.** The page has the
  API, but WebKit refuses every ceremony in 2 to 6 ms, with no sheet
  and no authenticator asked: `navigator.credentials.get` and `create`
  both end in `NotAllowedError`, and
  `isUserVerifyingPlatformAuthenticatorAvailable()` says false. The two
  entitlements that could change that can't be given to an ad hoc
  signed app: signed with either, it is killed at launch. **[run]**
  What it would take is a decision for the owner (Section 6.4).

## 0. How this was run

- **When and where:** 2026-12-06, this Mac: macOS 27.2.1 (26B131), Xcode
  27.2, the system's WebKit, on `origin/main` at `b5039f00`.
- **[run]**: run here, in one of
  - a throwaway AppKit program (Swift, built with `swiftc`) with its own
    window, shown without being made key, an accessory app, a page on
    `127.0.0.1` from a local file server started and killed by its own
    pid, and a non-persistent data store unless said;
  - the E2E app (`make app TRAITS=E2E`, `OVERTERM_E2E`), in a local
    scratch branch that was never pushed, with one scratch scenario.
- **[read]**: read on the same day in the macOS 27.2 SDK's WebKit
  headers, or in Overterm's code.
- **[unverified]**: not confirmed; who can settle it is said.
- **Not used, anywhere:** a selector declared in a "for testing" header
  (`inspectorWebView`, `_attachRightForTesting`; decision 5), synthetic
  input (no `osascript`, System Events or CGEvent), a download, an
  install.
- **Not touched:** the user's Overterm (not opened; its settings and
  session untouched), Safari, any browser profile, cookies or history.
  The standalone programs wrote only their own defaults domains and
  their own folders under `~/Library/WebKit` and `~/Library/Caches`,
  removed afterwards. The E2E app shares the user's app's defaults
  domain for what WebKit itself stores (Section 2.4), so the scratch
  scenario sent the inspector only `show` and `close`, which store
  nothing; the domain held no inspector key before or after. **[run]**

## 1. P4: a web-extension host

### 1.1 The host and the extension

The extension was written for the spike (nothing downloaded): manifest
version 3; a background service worker; a content script on
`<all_urls>` at `document_start`; an action with a title, an icon and a
popup; an options page; a `devtools_page` that creates a panel; a
command; a `declarativeNetRequest` rule file blocking one image; the
permissions `storage`, `tabs`, `scripting`, `activeTab`,
`nativeMessaging`, `contextMenus`, `webNavigation`,
`declarativeNetRequest`, `alarms`, `cookies` and the host permission
`<all_urls>`.

The host, about 300 lines:

- a `WKWebExtensionController` made from a
  `WKWebExtensionController.Configuration`, with a delegate;
- the controller set on the pages' `WKWebViewConfiguration`
  (`webExtensionController`) **before** the web view is made;
- one object per page conforming to `WKWebExtensionTab` (its web view,
  title, address, window, index, whether it is selected and loaded) and
  one per window conforming to `WKWebExtensionWindow` (its tabs, the
  active one, type, state, frame);
- the controller told what happens: `didOpenWindow`, `didFocusWindow`,
  `didOpenTab`, `didActivateTab(_:previousActiveTab:)`,
  `didChangeTabProperties(_:for:)` when a load ends;
- a `WKWebExtension` made from the folder, a `WKWebExtensionContext`
  for it, every requested permission and match pattern set to
  `.grantedExplicitly`, then `controller.load(context)` and
  `context.loadBackgroundContent()`.

### 1.2 What ran

All **[run]**, the same with a non-persistent store and with a
persistent one of the spike's own (`WKWebsiteDataStore(forIdentifier:)`
and `Configuration(identifier:)`).

| Question | Result |
|---|---|
| Does the folder load? | Yes: no error on the extension or its context, `unsupportedAPIs` empty |
| Background service worker | Started; `self instanceof ServiceWorkerGlobalScope` true; `runtime.onStartup` fired |
| The API it sees | `action`, `alarms`, `commands`, `contextMenus`, `cookies`, `declarativeNetRequest`, `dom`, `extension`, `i18n`, `permissions`, `runtime`, `scripting`, `storage`, `tabs`, `webNavigation`, `windows` |
| Content script | Ran at `document_start` (the document still `loading`), in its own world (`browser` and `chrome` defined; the page's own variable not visible) |
| Content script ↔ background | `runtime.sendMessage` answered with the tab's id; `tabs.sendMessage` from the background reached the content script |
| Tabs and windows | `tabs.query` and `windows.getAll` returned the host's one window and its tab, with address and active state; `tabs.onUpdated`, `tabs.onActivated`, `webNavigation.onCompleted` fired |
| Toolbar action | `context.action(for: tab)` gave the label, the icon at 16 pt, `presentsPopup` true; `action.setBadgeText` reached the delegate's `didUpdate action` |
| Popup | `context.performAction(for: tab)` called the delegate's `presentActionPopup`; the action's `popupPopover`, shown from the host's own button, was shown at 236×117 and its page had run its script (it read the active tab and messaged the background) |
| Command | `context.commands` listed the manifest's command and `_execute_action`; `performCommand` reached `commands.onCommand` |
| `scripting` | `executeScript` in the isolated world and in `MAIN`, and `insertCSS`, all took effect in the page |
| `cookies` | `cookies.getAll` for the page's address returned the cookie the page had set |
| `declarativeNetRequest` | The ruleset was enabled; the blocked image did not load (natural width 0) and its neighbour did (8) |
| `tabs.create` | Reached the delegate's `openNewTab`, which made a second page; the extension got its id |
| Options page | `runtime.openOptionsPage` reached the delegate's `openOptionsPage` with the page's address |
| Native messaging | `runtime.sendNativeMessage` reached the delegate's `sendMessage(_:toApplicationWithIdentifier:…)` and got its reply |
| `storage.local` | Kept across two launches once the context had a fixed `uniqueIdentifier`: a counter read 1, then 2 |
| Context menu | An item made with `contextMenus.create` appeared in `action.menuItems` |
| `devtools_page` | Ran when the page's Web Inspector opened: `devtools.inspectedWindow.tabId` was the tab's, `inspectedWindow.eval` returned the page's title, `devtools.panels.create` returned a panel |
| Where its data goes | `~/Library/WebKit/<app>/WebExtensions/<controller identifier>/<context identifier>/` |

### 1.3 What did not happen, and the quirks

- **`runtime.onInstalled` never fired**, on a first load or a later one,
  with either store. **[run]** Why is **[unverified]** (WebKit's source
  was not read for it). An extension that sets itself up there would
  not; Stage 10 must look at this first. **Settled in Stage 10 [read,
  run]:** WebKit treats every context loaded within 5 s of the
  controller's creation as the browser starting
  (`WebExtensionController::freshlyCreatedTimeout`; the install reason is
  set only when `!isFreshlyCreated()`), so it fires `onStartup` and never
  `onInstalled` there; the spike loaded its extension at once. Loaded
  after that window, a new extension gets `onInstalled` with reason
  `install`. Overterm loads an extension the person adds after it.
- **The context-menu item was not in `context.menuItems(for: tab)`**
  (empty), only in the action's own menu. **[run]** Whether the page's
  right-click menu gets it by itself is by hand (Section 4, item 11).
- **`devtools.panels.create` refuses an empty icon path**, which Chrome
  and Firefox accept. **[run]** An extension's problem, not the host's,
  but it is the kind of difference that decides whether a given
  devtools extension works here.
- **`browser.devtools` is small**: `inspectedWindow`, `panels`
  (`create`, `themeName`, `onThemeChanged`) and `network` with
  `onNavigated` only. **[run]** No `getHAR`, no `onRequestFinished`, as
  the analysis read from MDN.
- **The extension's address changes every launch**
  (`webkit-extension://<a new UUID>/`) unless the host sets the
  context's `baseURL`; its storage is keyed by `uniqueIdentifier`,
  which the host must set too. **[run]**
- **A page can tell**: with the controller on the configuration and an
  extension loaded, the page's own world has a `browser` object (with an
  empty `runtime`); without the controller it has none. **[run]**
- **Seeing the panel** in the inspector's tab bar needs a click on it,
  so it is by hand (item 10). That the panel was created is run.

### 1.4 macOS 15.4 against 27.2

Every class, protocol and constant in the SDK's sixteen
`WKWebExtension*.h` headers, and `WKWebViewConfiguration`'s
`webExtensionController`, is `API_AVAILABLE(macos(15.4))`; none carries
a later version. **[read]** So the API a host calls is the same from
15.4. What the WebKit of macOS 15.4 does behind it (the `devtools`
namespace, `declarativeNetRequest`, service-worker backgrounds) is
**[unverified]**: it needs a machine on 15.4. Overterm's minimum is
macOS 15, so the feature sits behind `if #available(macOS 15.4, *)`.

### 1.5 What Stage 10 needs

- **One controller for the app**, persistent, with an identifier of
  Overterm's own, its `defaultWebsiteDataStore` the shared profile's.
  It must be on a page's configuration when the web view is made, so it
  comes before the first `BrowserSession` and cannot be added to a page
  that already exists.
- **`BrowserSession` as a `WKWebExtensionTab`**, and each
  `BrowserWorkspace` as a `WKWebExtensionWindow` (a tab's, and the
  window's Browser Page): both kinds of workspace are "windows" to an
  extension. Every change told to the controller: a page opened,
  closed, selected, loaded, moved between workspaces
  (`didMoveTab(_:from:in:)`).
- **A Private Page gets no controller**, or a window that answers
  `isPrivate` with the context's `hasAccessToPrivateData` off: decide
  which. Without the controller the page also has no `browser` object
  to be recognised by.
- **Parked pages stay tabs**: a background tab's pages still run, so
  they stay in `openTabs`, not selected.
- **Permissions asked, never granted in advance** as the spike did: the
  delegate's three `promptForPermission…` calls as sheets, the answers
  kept by WebKit (the context's granted and denied sets) with an expiry
  where the person chose "for now".
- **The action in the browser's toolbar**: icon, label, badge,
  enabled, from `action(for:)` and the delegate's `didUpdate`; the
  popup is WebKit's own `NSPopover`, shown from the button; its menu
  from `action.menuItems`.
- **`openNewTab` and `openNewWindow` go through the same rule as every
  other new page** (`BrowserLinks.placement`, the agents' host gate
  untouched: an extension is the person's, not an agent's).
- **Native messaging refused** unless a later decision says otherwise:
  the delegate's `sendMessage` and `connectUsingMessagePort` answer
  with an error.
- **Agents see nothing new**: no MCP tool lists, loads or drives an
  extension, and `browser_evaluate` stays in the page's own world.
- **A list in Settings**: load from a folder, enabled or not, the
  permissions held, Remove (which also removes the context's data
  through `removeData(ofTypes:from:)`). A fixed `uniqueIdentifier` and
  `baseURL` per loaded folder.
- **`inspectable` on the context** so an extension's own pages can be
  inspected, as Safari allows.
- **Tests**: a folder extension of the repository's own under
  `Tests/`, loaded in the `browser` scenario with a non-persistent
  controller; checks on the content script, the action's label and
  badge, the popup's popover, a permission asked and refused.
- **First of all**: why `onInstalled` does not fire.

## 2. P1: the inspector in Overterm's layout

### 2.1 In a layout shaped like the browser's (standalone)

A window with a column on its right whose width is a constraint; in it
a 38 pt toolbar and a 24 pt strip under Auto Layout and the page area
between them, 758 pt high. Two ways of putting the web view in:
**plain**, pinned to the page area by four constraints, as
`BrowserViewController.showActivePage` does today; and **container**,
the page area holding a frame-based view (autoresizing) that holds a
second frame-based view named with `_setInspectorAttachmentView:`,
with the web view inside it. All **[run]**.

| Question | Plain (today) | Container |
|---|---|---|
| `show` at 420, 440, 460, 480 pt wide | Not docked: a `_WKInspectorWindow`, 1000×650 | The same |
| `show` at 500 pt and wider, no side stored | Docked below, 500 pt high, the page left 258 | The same; the inspector is a sibling of the named view, which WebKit resizes; the web view follows by autoresizing |
| The column dragged narrower while docked (to 420) | Stays docked, follows the width | The same |
| A short window (the page area 326 pt) | The inspector 250 pt, the page 76 | The same |
| Side stored as right, at 500 / 700 / 900 / 1200 / 1500 pt | (as container, measured for left: 700 → page 200, 900 → page 320) | Inspector 500 / 500 / 580 / 750 / 750 wide; the page left 0 / 200 / 320 / 450 / 750 |
| Narrowed to 420 while docked right at 500 | | The page area stayed 500 pt wide: the docked view holds its width against the column's constraint; nothing was logged |
| After a squeeze, widened again | | The inspector stays at 500 pt; the page takes the rest |
| A stored height of 300, a stored width of 600 | | Both used at the next launch |
| `detach`, then `attach` | A window, then docked below | A window, then docked **below, with the stored side overwritten to bottom** |
| Auto Layout | No ambiguity, no conflict logged | The same |

So in a layout like the browser's WebKit's frame moves and the page's
constraints did not fight in either arrangement; the container's gain
is that Overterm, not WebKit, says which view is split.

### 2.2 In the E2E app

The E2E app's window is 1400×880; the browser column opens 571 pt
wide with a page area of 571×716, and wide (`ZoomedColumn.browser`) the
page area is 1160×716. One scratch scenario, run three times in fresh
launches: a control with no inspector, **plain** (the web view as
`showActivePage` pins it today) and **container** (the showing web view
moved into a frame-based container inside the page area and named with
`_setInspectorAttachmentView:`). No side was stored, so every dock is
below. All **[run]**.

| Step | Plain (today) | Container |
|---|---|---|
| The hammer in the column (571 pt) | Docked below inside the column: inspector 571×500, the page left 571×216 (the page's own `innerHeight` read 216) | The same frames; the inspector is the container's sibling, not the page area's child |
| The hammer when wide (1160 pt) | Docked below, 1160×500, the page left 216 | The same |
| The console panel opened under it (160 pt) | The page area shrinks to 556; the inspector goes to 417 and the page to 139 | The same |
| Wide left with the inspector docked | **The column stays 1160 pt and the window grows from 1400 to 2140 pt** | **The same** |
| Wide left with no inspector (control) | The column goes to 920 pt, the window stays 1400 | |
| Another tab selected (the page parked off screen) | The web view goes to the parking window; the inspector is in neither window's view and still says visible | The web view goes; **the inspector stays docked in the window**, over an empty container |
| Back on the tab | The web view comes back short (299 pt of 716) with nothing in the rest; the inspector does not come back until closed and opened | The web view is pinned over the whole page area, on top of the docked inspector; naming the attachment view again puts it right (inspector 417, page 299) |
| `close` | The page gets its whole area back | The same |
| Auto Layout | No ambiguity; no conflict logged in any run | The same |
| WebKit's stored values | None in the app's domain before or after (`show` and `close` only) | The same |

What this says:

- **The hammer already docks in the real layout**, in the column and
  wide, and Auto Layout does not fight it. The scenario comment that
  expects a window is wrong for a column of 500 pt or more.
- **The default split is the problem a person sees first**: 500 pt to
  the inspector leaves the page 216 pt in this window, 139 with the
  console open.
- **A docked inspector holds the column's width.** Leaving the wide
  mode with it docked widened the window by 740 pt in both
  arrangements. Why the docked view outweighs the split view was not
  isolated **[unverified]**; Stage 1 has to settle it first (a
  container that lays its children out itself and gives Auto Layout no
  size, or closing the inspector before the column changes width, are
  the two candidates).
- **Parking breaks an open inspector in both arrangements**, in
  different ways. The stage's own rule (closed when parked, opened
  again when shown) is the fix and is needed from the first PR; with
  the container, the web view must go back into the container, not be
  pinned to the page area, whenever it is shown again.
- The pictures taken of the app's own window show the docked area but
  not the inspector's drawing (the window is never key in a scenario),
  so how it looks is by hand (Section 4, item 2).

### 2.3 Does the dock choice survive a relaunch?

**Yes; it is WebKit's, and it is the whole app's.** **[run]**

- WebKit keeps four values in the app's own defaults domain:
  `__WebInspectorPageGroupLevel1__.WebKit2InspectorAttachmentSide`
  (0 below, 1 right, 2 left), `…WebKit2InspectorAttachedHeight`,
  `…WebKit2InspectorAttachedWidth` and
  `…WebKit2InspectorStartsAttached`.
- It writes them itself: after `detach` and `attach` the domain held
  `StartsAttached`; `attach` wrote the side as 0; and the analysis's
  own spike, which had asked the frontend for the right side, left
  `AttachmentSide = 1` in its domain.
- It reads them at the next launch: a program started with the side
  stored as right docked right at its first `show`, with the stored
  width; one started with a stored height of 300 docked below at 300.
- It reads them **once**: with the inspector already used in a launch,
  changing any of the four values changed nothing until the next
  launch.
- What was not run is the click itself: that the inspector's own dock
  buttons write the same value (item 1 of Section 4). The frontend's
  call behind those buttons is the one the analysis's spike made.

### 2.4 What that means for the app

- **There is one side and one size for every page in every window**,
  the column and the Browser Page alike. A person who docks right on
  the Browser Page gets right in the column too.
- **Overterm cannot set them.** No selector outside the "for testing"
  headers sets the side or the size (`_attachRightForTesting`,
  `_attachLeftForTesting`, `setAttachedWindowHeight:`,
  `setAttachedWindowWidth:`, `isAttached` and `attachmentSide` do not
  answer on 27.2 **[run]**), and writing WebKit's defaults keys works
  only before the first inspector of a launch.
- **Overterm can see what it got**, after the fact, from the named
  container's own frame: narrower means a side dock, shorter means
  below, unchanged with the inspector visible means WebKit's window.
- **`attach` is not "dock again"**: it docks below and stores below.
  Stage 1 must not call it to restore a parked page's inspector; `show`
  restores whatever is stored.
- **A scenario shares the user's defaults domain for these four
  values**: the E2E app has the app's bundle identifier, and
  `AppEnvironment`'s own isolated suite is not where WebKit writes.
  `show` and `close` stored nothing in these runs; `attach` and
  `detach` do. Stage 1's checks send only `show` and `close`.

### 2.5 What breaks at narrow widths, and the rule Stage 1 needs

- **Under 500 pt: no dock.** The column's minimum is 420 pt, so at its
  narrowest the hammer opens WebKit's window, as today.
- **500 pt and up, docked below:** works; the default takes 500 pt of
  height, which in a short window leaves the page a strip (76 pt of
  326). The person can drag it and WebKit keeps the size.
- **500 to about 820 pt, docked to a side:** the inspector keeps its
  500 pt and the page gets what is left, down to nothing. From about
  820 pt the page keeps 320.
- **A docked inspector holds the column open**: at 500 pt docked to a
  side in the standalone layout, and at the wide mode's width in the
  app (Section 2.2), where leaving wide grew the window instead.
- **A parked page's inspector is left behind** (Section 2.2).

The rule proposed for Stage 1, to be built unless the owner says
otherwise: **after `show`, look at what is left of the page. If it is
under 320 pt wide or 160 pt high, the place is too small for the dock
the person has chosen, and the column goes wide** (the existing
`ZoomedColumn.browser`), where there is room for either side. Nothing
of WebKit's is overwritten, and the person's side stays theirs. Under
500 pt the same: go wide first, then `show`, so the inspector docks
instead of opening a window. Leaving wide closes the inspector first
(it opens again in the column only if the column passes the same
test), and so does parking. WebKit's window stays the fallback when
`_setInspectorAttachmentView:` or `_inspector` does not answer.

## 3. P2: the inspector's tabs, and Safari's Develop menu

### 3.1 Asked from a program

Through `_WKInspector`, on a local `WKWebView`, with no "for testing"
selector. All **[run]**.

| Thing | Result |
|---|---|
| Open, close, visible | `show`, `close`, `isVisible`, `WKWebView._isBeingInspected` answer as expected, in the standalone program and in the E2E app |
| Console and Sources tabs | `showConsole`, `showResources` are accepted (which tab then shows is by hand, item 3) |
| Element selection | `toggleElementSelection`: `isElementSelectionActive` true, then false |
| Timelines recording | `togglePageProfiling`: `isProfilingPage` true after one call, false after the next |
| Window or dock | `detach` and `attach` (Section 2.1) |
| Offered to Safari | `isInspectable` true and `_allowsRemoteInspection` true on the page's web view |
| A devtools extension's view of it | From inside the inspector, an extension's `devtools.inspectedWindow.eval` reads the page (Section 1.2) |

### 3.2 Not asked, because only a person can

Whether a heap snapshot is taken, a local override is applied, an audit
runs, what the Device Settings control shows for a local page, how a
page's service worker is inspected: each lives in the inspector's
frontend, which a program reaches only through `inspectorWebView`, a
"for testing" selector. The analysis's R3 already read the frontend's
tab list once (all eleven tabs present). The by-hand list is Section 4.

Safari's Develop menu is Safari's: nothing of it can be read without
opening Safari and pressing its menu, which this work does not do.
Whether Responsive Design Mode can be entered for another app's page
was expected not to be: it is a mode of a Safari tab, entered from the
Develop menu for the tab in front. Item 8 settled it by hand
(2026-12-08): it cannot.

## 4. By hand, for the owner

Twelve items. Items 1 to 9 need only Overterm itself (the hammer in the
browser column's toolbar) and Safari; items 10 to 12 need the spike's
extension host, which is throwaway code in the session's scratch folder
and is rebuilt at the start of Stage 10 if it is gone. Use a local page
(any `http://localhost` server) so nothing private is on screen.

**The inspector (P1)**

1. Widen the browser column (the toolbar's Zoom), open the inspector,
   press its dock-to-right button, quit Overterm, open it again, open
   the inspector: is it on the right? (Expected yes.)
2. With it docked, does the inspector draw and work inside the column
   (it was measured, not seen)? Then leave the wide mode: does the
   window grow, and what is left of the page? (Expected: the window
   grows or the page is a sliver. This is what Section 2.5's rule is
   for.)

**The inspector's tabs (P2)**

3. Timelines: press record, reload the page, stop: does a recording
   with network, layout and JavaScript rows appear?
4. Timelines ▸ Memory or the Console's `takeHeapSnapshot()`: does a
   heap snapshot open?
5. Sources: right-click a script or a stylesheet ▸ Create Local
   Override, change a line, reload: does the page use the override?
6. Audit: run the default audits: do results appear?
7. Elements: is there a Device Settings control (the screen icon in the
   tab bar) for a local page, and what is in it? Also: with a page that
   registers a service worker, where does the inspector show it (the
   Sources tab's targets, or nowhere)?

**Results for items 3 to 7** (2026-12-08, Overterm 1.6.9 on macOS 27.2,
the inspector docked below the page in the browser column, on
`https://squoosh.app`, a page that registers a service worker):

- 3, Timelines: a recording starts and stops from the record button;
  Screenshots, Network Requests, Layout & Rendering, JavaScript & Events
  and CPU fill in.
- 4, heap: with Memory and JavaScript Allocations ticked in the
  timelines editor, a recording draws the memory graph (about 40 MB) and
  takes heap snapshots (the "S" marks).
- 5, local overrides: Sources' + offers Local Override…, Console
  Snippet…, Inspector Bootstrap Script and Inspector Style Sheet; Local
  Override… opens the request form (type, URL, redirect, method,
  headers) and a Local Overrides section. An override was not saved and
  reloaded.
- 6, Audit: under the tab bar's », with Storage, Graphics and Layers.
  The Accessibility audit runs and shows its results (21 passed, 1
  failed); Demo Audit is listed beside it.
- 7, Device Settings: the screen icon is there for a local target and
  holds Core Features (Disable Images, CSS, JavaScript) and Media (media
  capture on insecure sites, ICE candidate restrictions, mock capture
  devices) only: no user agent, no screen size. The service worker is
  nowhere: Storage lists Cookies, Indexed Databases, Local and Session
  Storage (no Cache Storage), and the console's context picker offers
  the page and Overterm's own `overterm-element` world, no worker.

**Safari's Develop menu**

8. In Safari, Develop ▸ (this Mac's name) ▸ Overterm: is the page
   listed? Open it: is there a Device Settings control, and what is in
   it? Is Enter Responsive Design Mode offered for that page anywhere
   (expected no)?
9. In that same Safari inspector: is a page's service worker listed
   under Develop ▸ Service Workers or in the inspector?

**Result for item 8** (2026-12-08, by the owner): Responsive Design
Mode cannot be entered for an Overterm page from Safari. A phone- or
tablet-sized view is Open in Safari, on the address, signed out.

**Web extensions (P4)**

10. In the spike's window, with the inspector open: is there a
    "Stage0" tab in its tab bar, and does it show "Stage0 panel" when
    pressed?
11. Right-click the page: is "Spike menu item" in the menu?
12. Press the "Stage0 action" button's popup: does it look right (its
    size, its text), and does it close on a click outside?

## 5. What changes in the analysis

`analysis.md` is edited with these results: Section 1.3 (what the
hammer does in the real layout), 3.1 and decision 5 (the dock choice
is kept by WebKit; what the app can and cannot do), 3.4 and 3.8 (the
extension host works), 4.2, Section 9's Stage 1 and Stage 10 rows,
Section 10 (the results as R12 to R14, P1, P2 and P4 marked done).

## 6. P3: passkeys in an ad hoc signed app

Run on 2026-12-07, this Mac (macOS 27.2.1, the system's WebKit), from
`origin/main` at `f5caece1` (Stage 2 merged). A throwaway program (Swift,
`swiftc`) put in a minimal app bundle of its own (`dev.overterm-spike.*`
identifiers), ad hoc signed as `Scripts/make-app.sh` signs Overterm
(`codesign --force --deep --sign -`, no entitlements); one window, a
non-persistent data store, a page from a local file server on
`127.0.0.1` reached as `http://localhost:8765`, the server stopped by its
own pid. No synthetic input; no account, real site or authenticator was
used, and nothing was asked of the person. Every ceremony carried an
`AbortController` set to 3 s, so a sheet, had one appeared, would have
been taken down unanswered. The program and its bundles were thrown
away.

### 6.1 What the page sees

| Probe | Answer |
|---|---|
| The origin | `http://localhost:8765`, `isSecureContext` true **[run]** |
| `PublicKeyCredential`, `navigator.credentials` | Present **[run]** |
| `PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()` | `false` **[run]** |
| `PublicKeyCredential.isConditionalMediationAvailable()` | `false` **[run]** |
| `PublicKeyCredential.getClientCapabilities()` | Every capability `true` (`passkeyPlatformAuthenticator`, `userVerifyingPlatformAuthenticator`, `hybridTransport`, `conditionalGet`…) **[run]**: WebKit's list, not this app's, since the two calls above say no |
| `document.featurePolicy` / `permissionsPolicy` | Not exposed, so `publickey-credentials-get` can't be read from script; the page is a top-level document, so no `allow` attribute is in play **[run]** |
| `navigator.credentials.get` (`rpId: localhost`, no authenticator attachment) with the window not key | `NotAllowedError`: "The document is not focused", in 1 ms **[run]** |
| The same, the window key and the web view first responder | `NotAllowedError` ("not allowed by the user agent or the platform in the current context"), in 6 ms **[run]** |
| `navigator.credentials.create` (platform attachment, resident key), focused | The same error, in 2 ms **[run]** |

WebKit refused before any authenticator was asked: 2 to 6 ms leaves no
time for a sheet, and the `get` named no attachment, so it is not only
the platform authenticator that is refused. A security key or a phone
(hybrid) would go the same way. **[run]** (No key was plugged in. That
none was looked for is inferred from the time.)

### 6.2 What the app sees

| Probe | Answer |
|---|---|
| `ASAuthorizationWebBrowserPublicKeyCredentialManager().authorizationStateForPlatformCredentials` | `notDetermined`. Read only; `requestAuthorizationForPublicKeyCredentials` was not called, because it asks the person **[run]** |
| `ASAuthorizationWebBrowserPublicKeyCredentialManager.isDeviceConfiguredForPasskeys` (macOS 26.2) | `true`: this Mac can hold passkeys; the refusal is the app's, not the Mac's **[run]** |
| Overterm's own signature | `Signature=adhoc`, `TeamIdentifier=not set`, no entitlements (`codesign -d` of the repository's `Overterm.app`; `Scripts/make-app.sh` line 269) **[run]** |
| WebKit's public headers | No setting, preference or delegate method for WebAuthn; a web view has nothing to turn on **[read]** |
| AuthenticationServices' headers | A browser's own path: `ASAuthorizationWebBrowserPublicKeyCredentialManager` (macOS 13.3), `ASAuthorizationWebBrowserPlatformPublicKeyCredentialProvider` (13.5: a registration or assertion request built from the page's client data), the `ASAuthorizationWebBrowser*SecurityKey*` requests. That these need the `com.apple.developer.web-browser.public-key-credential` entitlement is Apple's documentation, not read here **[unverified]** |

### 6.3 The entitlements, ad hoc

The same bundle, signed ad hoc with one entitlement each:

| Entitlement | Result |
|---|---|
| `com.apple.developer.associated-domains` = `webcredentials:localhost` | Killed at launch: exit 137 (SIGKILL), before `main` printed anything **[run]** |
| `com.apple.developer.web-browser.public-key-credential` = true | Killed at launch the same way **[run]** |

The system log said nothing readable about either. That the kill is
AMFI refusing a restricted entitlement with no provisioning profile is
the usual cause **[unverified]**. Either way, neither entitlement can
ride on an ad hoc signature. Associated domains would not be enough
anyway: they let an app use passkeys for its own domains, and a browser
column's sites are anybody's.

### 6.4 What that means

- **Today a site's passkey sign-in fails in Overterm's browser.** The
  site gets `NotAllowedError` at once and usually falls back to a
  password or says passkeys aren't supported. Nothing in Overterm
  breaks, and nothing is asked of the person. No trivial fix exists in
  the app: WebKit has no switch to flip, and the platform decides
  before Overterm hears of it. So nothing in the app was changed.
- **What would make it work:** a team signature (Developer ID, the
  Apple Developer Program), a provisioning profile carrying
  `com.apple.developer.web-browser.public-key-credential` (granted by
  Apple to browsers on request **[unverified]**), and notarisation. Then
  either WebKit allows the ceremony for the entitled app, or Overterm
  bridges the page's request to AuthenticationServices' browser API
  itself. Which of the two happens is **[unverified]**. Both are the
  owner's call, since signing changes how every build is made and
  distributed.
- **Meanwhile:** the analysis's "Later" stands. The closest useful
  thing is Open in Safari (or the default browser) for a page that
  needs a passkey, which exists today (View ▸ Develop, and ⌘K).
  Virtual authenticators for tests are still only in WebKit's
  automation protocol (analysis, Section 3.5), which is not used.

### 6.5 By hand, for the owner

1. Decide whether a passkey-capable browser column is worth a team
   signature, the browser entitlement request to Apple and notarisation
   (Section 6.4).
2. If yes, with a Developer ID build carrying the entitlement: open a
   local page that calls `navigator.credentials.create` and then a real
   test site (webauthn.io), and see whether the Touch ID sheet appears
   and the ceremony completes. Only a person with the Mac's passkeys
   can answer the sheet.
3. Either way: sign in with a passkey on a site you use, in Overterm's
   browser. Does the site fall back to a password, or does it say
   nothing useful? That decides whether the browser should say
   something itself, for example a console line or a "this page wanted
   a passkey: Open in Safari" note.

