# The iOS simulator — the Swift scenarios' checks

Issue-tracker #191 (Bahattin). 2 scenarios, 95 checks. How to read and change this file: [README](README.md).

Sorted: kept 85 · kept (window) 0 · unit 10 · unit, to write 0 · dropped 0

## `simulator` — 75 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `simulatorScenario` (E2ERunner) | 23 | kept | the phone and the globe sharing the browser's column, the device picked and its screen live, nothing read while it is off: `simulator::simulator`. `simulator::simulator` asks the column's part against a stand-in `xcrun` (an isolated run never opens Xcode's frameworks, so the live screen is tried by hand); `simulator::absent` that Linux and Windows have no phone. |
| `simulatorAppVerbChecks` (E2ERunner+SimulatorUX): the menu's items, Terminate naming the app launched last, the refusal in the note line | 3 | kept | Device ▸ Open URL, Install, Launch, Terminate, a refusal in simctl's words: `simulator::simulator` |
| `simulatorAppVerbChecks` (E2ERunner+SimulatorUX): an address typed bare, the simctl lines | 2 | unit | `overterm-simulator tests/answers.rs::the_verbs` (`openable-url`, `verbs`) |
| `simulatorBootChecks` (E2ERunner+SimulatorUX) | 3 | kept | a boot under way and a refused boot said in the pane: `simulator::simulator` |
| `simulatorCameraChecks` (E2ERunner+PaneScreenshots) | 1 | kept | the camera lit while the screen shows: `simulator::simulator` |
| `simulatorDeviceMenuChecks` (E2ERunner+SimulatorUX) | 6 | kept | the screen named to VoiceOver, Device ▸'s items following whether it takes input: `simulator::simulator` |
| `simulatorMaskChecks` (E2ERunner+PaneScreenshots) | 9 | kept | the picture's secrets boxed where OCR read them, ⌥-click unmasked, no picture kept where OCR can't read: `simulator::simulator` |
| `simulatorPickChecks` (E2ERunner+SimulatorUX) | 3 | kept | a booted device picked, remembered, still shown after the list is read again: `simulator::simulator` |
| `simulatorPresentationChecks` (E2ERunner+SimulatorUX) | 5 | kept | presenting shuts the column with the simulator and brings the simulator back after: `simulator::simulator` |
| `simulatorSettingChecks` (E2ERunner+SimulatorUX): the menu, what it says, Erase's typed name, Shut Down asked, the ticks | 12 | kept | Device ▸'s settings, Erase's typed name, Shut Down asked: `simulator::simulator` |
| `simulatorSettingChecks` (E2ERunner+SimulatorUX): the twelve sizes, each setting one simctl line, the checkout's .apns files, a push's line | 4 | unit | `overterm-simulator tests/answers.rs::the_settings` (`settings`, `words`), `tests/push.rs::the_search_is_bounded_and_never_the_home_folder` |
| `shotChecks` (E2ERunner+PaneScreenshots) | 4 | kept | the camera's picture as a PNG in the run's folder, on the clipboard, small in the pane's corner: `simulator::simulator` |

<details><summary>The checks</summary>

- `simulatorScenario`: the window has a browser column · the globe opens the column on the browser · …and the phone beside it is unlit · …with nothing read · the phone shows the simulator in the same column · …and lights in the title bar · …and it looks for the devices · the picker is on the booted device · …and its screen arrives · …live, over Xcode's own frameworks · the pane's Home button is live exactly when the device takes input · the pane has a Home button · nothing booted: the camera is grey · nothing booted: nothing is read · ↗'s tip says where taps go · the globe gives the column back to the browser · the phone again shuts the column, and the reading with it · the simulator off, its phone goes from the title bar · the globe stays · and the column it was showing shuts · the phone does nothing while it's off · the browser off and the simulator on: the phone without the globe · and the simulator still opens
- `simulatorAppVerbChecks`: Device ▸ has Open URL, Install, Launch and Terminate · an address typed bare opens as http · they are simctl lines on the device · Terminate names the app launched last · a refusal is said in the note line, in simctl's words
- `simulatorBootChecks`: while a boot runs the pane says so, no Boot button · a boot simctl refuses is said, in its words · …and the pane no longer says it is booting
- `simulatorCameraChecks`: the simulator's camera is lit while its screen shows
- `simulatorDeviceMenuChecks`: the screen names its device to VoiceOver · …and says whether it is live · Device ▸ Lock and App Switcher follow whether the device takes input · …and Appearance is there for a booted device · the toolbar's Device button is live · a device that ignores taps says what still works
- `simulatorMaskChecks`: the simulator's camera reads the selected tab's secret env values · …and its help says it reads by OCR and ⌥-click takes it unmasked · where this Mac's OCR can't read, no picture is kept and why is said · the rendered picture is kept, masked · the token and the env value are boxed by what OCR read — the words beside them and the plain line not · …counted · …its thumbnail says how many and that OCR may miss some · ⌥-click: the screen as it shows, nothing boxed · a picture OCR can't read never leaves, and why is said
- `simulatorPickChecks`: a booted device picked is shown · …and remembered · …and still shown after the list is read again
- `simulatorPresentationChecks`: the simulator is up to present over · presenting shuts the column, the simulator with it · …and the simulator comes back after, not the browser · with the browser off, presenting still shuts the simulator · …and brings it back
- `simulatorSettingChecks`: Device ▸ has the device's settings · …Content Size with simctl's twelve sizes · Erase is offered only for a device that is shut down, and says why otherwise · each setting is one simctl line on the device · …and what it did is said in the note line · Push… finds the checkout's .apns files, not its dependencies' · a payload naming no app asks for the bundle identifier, and nothing is pushed · a push is one simctl line, the app named only where the file doesn't · Erase asks for the device's name typed, and Return is Cancel's · Shut Down is asked, nothing typed · a wrong name erases nothing · …no line at all · the name typed erases · …with one simctl line · a refusal is said in the note line, simctl's first line · what simctl ui prints is what the menu ticks
- `shotChecks`: the \(name)'s camera takes a picture · the \(name)'s picture is a PNG file in this run's screenshots folder · …on the run's clipboard, as the image and as the file · …and shown small in the pane's corner, to drag out

</details>

## `simulatorAgent` — 20 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `simulatorAgentScenario` (E2ERunner+SimulatorAgent): the tools offered, the screenshot, tap and type reaching a live simulator, the setting, Ask Agent's sheet | 16 | kept | the sim_ tools offered as the column's simulator allows, Ask Agent's sheet with its device and screenshot: `simulator::simulator_agent`, against a stand-in `xcrun` (headless, the app's default list on a Mac). An isolated run never opens Xcode's frameworks, so no simulator takes its input there: sim_tap and sim_type listed and reaching it are tried by hand, as the live screen is; Ask Agent is shown only while a device is booted rather than grey |
| `simulatorAgentScenario` (E2ERunner+SimulatorAgent): sim_launch's line, a file: address refused, a device not booted said, sim_tap refused while not live | 4 | unit | `overterm-simulator tests/answers.rs::the_calls` (`calls`) |

<details><summary>The checks</summary>

- `simulatorAgentScenario`: a tab to ask from · agents are offered the simulator's tools · …but not tap and type while no simulator takes input · sim_devices lists the Mac's simulators, the booted one marked · where this Mac's OCR can't read, sim_screenshot gives no picture and says why · sim_screenshot is a picture of the booted device · sim_launch is simctl's line on the booted device · a file: address is refused before simctl · a device that isn't booted is said so, never booted · sim_tap is refused while the column's simulator isn't live · with a simulator taking input, sim_tap and sim_type are listed · …and reach it · off in Settings, no sim_ tool is listed · the window has a simulator · the simulator's toolbar has Ask Agent · …grey with no device's screen showing · Ask Agent opens the sheet · it names the device and its OS · …with its screenshot kept, or why not · no simctl ran but the fake's lines

</details>
