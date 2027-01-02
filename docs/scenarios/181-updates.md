# Updates — the Swift scenarios' checks

Issue-tracker #181 (Bahattin). 1 scenarios, 53 checks. How to read and change this file: [README](README.md).

Sorted: kept 38 · kept (window) 0 · unit 11 · unit, to write 0 · dropped 4

## `updates` — 53 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `updatesScenario` (E2ERunner) | 3 | unit | a newer release, none, where it asks: `overterm-update tests/answers.rs::the_latest_release`, `overterm-update tests/answers.rs::versions_compare`, `overterm-update src/channel.rs::only_the_previews_published_pre_releases`, `overterm-update src/fetch.rs::addresses_read` (checks 1, 2, 6) |
| `updatesScenario` (E2ERunner) | 1 | unit | Download fetches its file: `overterm-update tests/download.rs::a_signed_release_is_downloaded_and_named_only_once_checked` |
| `updatesScenario` (E2ERunner) | 1 | dropped | a release with no SHA-256 "opens, said unchecked": the Rust app downloads nothing unsigned (`overterm-update tests/download.rs::an_unsigned_release_or_a_build_without_a_key_downloads_nothing`) |
| `updatesScenario` (E2ERunner) | 2 | dropped | a signed-out `gh` told apart, said beside the switch: the Rust app asks GitHub's releases over HTTP, not through `gh` (`overterm-update src/fetch.rs`) |
| `updatesScenario` (E2ERunner) | 1 | unit | the cask's upgrade line: `overterm-update tests/answers.rs::the_cask` |
| `updatesScenario` (E2ERunner) | 9 | kept | `updates::updates`: Settings ▸ About, Check for Updates asking the stand-in alone, a newer preview said there and as the strip's chip, nothing downloaded by itself, the chip opening About (written). Still to ask: the cask's Upgrade in a Tab typed and not run (its words are `overterm-update`'s `state` tests), the changelog carried and View Latest Changelog opening it (again once closed), the acknowledgements with Ghostty's licence and their page opening |
| `menusAndWhatsNewChecks` (E2ERunner+WhatsNew) | 11 | kept | `window::menus` (#161's menus; the Help menu, its commands and keys, View's submenus) — Help ▸ Overterm on GitHub and Keyboard Shortcuts opening Settings at them |
| `whatsNewChecks` (E2ERunner+WhatsNew) | 6 | unit | when the chip shows: `overterm-update tests/answers.rs::whats_new`, `overterm-update tests/answers.rs::the_version_an_update_came_from`, `overterm-update tests/answers.rs::the_changelog` (isolated run, fresh install, same version, switched off, an update, the versions skipped) |
| `whatsNewChecks` (E2ERunner+WhatsNew) | 18 | kept | `updates::whats_new`: the chip drawn in the strip, nothing opened or written before it is pressed, kept across a quit, its place beside an update's chip, pressed → Settings ▸ About at the changelog, its × and Help ▸ What's New |
| `type` (E2ERunner) | 1 | dropped | the scenarios' typing helper's own check (a character it can type); a Rust scenario types through the app's own input |

<details><summary>The checks</summary>

- `updatesScenario`: a newer release shows as available · asked for the release repository's latest · Check for Updates opens the Settings tab on About · Download fetches its DMG · a release with no SHA-256 opens, said unchecked · no release yet reads as up to date · a signed-out gh is told apart from a failure · About says it beside the update switch · a cask install's Upgrade in a Tab types brew upgrade, not run · the Settings page · a check that reaches GitHub forgets it · the app carries this version's changelog entry · View Latest Changelog opens it · and again once closed · the app carries its acknowledgements · Ghostty's licence among them · Acknowledgements opens
- `menusAndWhatsNewChecks`: the menu bar has a Help menu, the app's help menu · Help ▸ Keyboard Shortcuts opens Settings on them · Help ▸ Keyboard Shortcuts exists · Help ▸ Keyboard Shortcuts is a command · File ▸ Open Folder…, with no key · Help ▸ Overterm on GitHub · Help mirrors View Latest Changelog · View ▸ Kubernetes is a submenu with its commands · View keeps Changes at its top · a submenu's item keeps its key · View ▸ Panes ▸ Zoom Pane exists
- `whatsNewChecks`: an isolated run says nothing by itself · a fresh install: no chip · the same version again: no chip · updates.whatsNew off: no chip · an update: the chip, for this version · the strip shows “What’s new in \(current)” · no page opened by itself, the keyboard still in the terminal · nothing written before it is pressed · quit with the chip unpressed: the next launch shows it again · still drawn in the strip · an update found: its chip in the place, What's New out of it · What's New is kept for after it, not put away · the update gone, What's New is back in its place · pressed, Settings ▸ About opens at the changelog · About lists the versions skipped too · and the chip goes, the version remembered · and leaves the strip · not again for this version · an update from before the key: About lists this version's alone · its × puts it away for this version, without a window · Help ▸ \(title) is a command with no key · and opens Settings ▸ About at the changelog · Help ▸ \(title) exists · cleared: no chip
- `type`: typeable character

</details>
