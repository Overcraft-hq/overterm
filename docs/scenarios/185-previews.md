# File previews — the Swift scenarios' checks

Issue-tracker #185 (Ali). 2 scenarios, 87 checks. How to read and change this file: [README](README.md).

Sorted: kept 53 · kept (window) 0 · unit 31 · unit, to write 0 · dropped 3

## `filePreview` — 37 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `filePreviewScenario` (E2ERunner+FilePreview) | 19 | kept | checks 1–19 (a PNG, a PDF and a CSV opened from the editor as previews, the grid's eye to its text and back): `previews::file_preview` |
| `filePreviewScenario` (E2ERunner+FilePreview) | 1 | unit | rewritten on disk, it is read again: `overterm-preview src/tests/moving.rs::a_table_stays_at_its_row_and_follows_its_file`, `overterm-preview src/tests/tables.rs::a_file_that_grows_is_followed_where_one_looks` |
| `officeDocumentChecks` (E2ERunner+FilePreview) | 10 | kept | the .docx opened from the editor as a preview, read only, no Save, no eye, ⌘S nothing, rewritten, back to it: `previews::file_preview` |
| `officeDocumentChecks` (E2ERunner+FilePreview) | 1 | unit | Quick Look draws it: `overterm-preview src/tests/office.rs::the_page_of_a_document_and_the_way_to_its_app` |
| `officeDocumentChecks` (E2ERunner+FilePreview) | 1 | unit | a Word 97 .doc too: `overterm-preview src/kind.rs::an_office_document_is_known_by_its_name_and_its_bytes` |
| `officeDocumentChecks` (E2ERunner+FilePreview) | 2 | unit | one Quick Look can't read, with Open and Reveal under it: `overterm-preview src/tests/office.rs::without_a_page_there_is_still_its_app` |
| `officeDocumentChecks` (E2ERunner+FilePreview) | 3 | dropped | in Quick Look's view · refreshed in place, not built again · closed, Quick Look's view goes: the Swift app's live QLPreviewView; the Rust app draws the system's first page as a picture |

<details><summary>The checks</summary>

- `filePreviewScenario`: the editor exists · the PNG opens in the editor · as its image, read off the main thread · the preview shows, not \"Binary file.\" · its size said under it · the preview fills the editor's body · a preview offers no Save · and no eye: an image has no text · the PDF opens · as its pages · in PDFKit's view · the CSV opens · as rows in the results' grid · the grid is there · the eye offered · the rows counted under the grid · the eye shows its text · which is the file's buffer, saveable · and back to the rows · rewritten on disk, it is read again
- `officeDocumentChecks`: the .docx opens in the editor · as a preview, not \"Binary file.\" · Quick Look draws it · in Quick Look's view · in the editor's body · which fills it · read only: no Save · and no eye: there is no text to switch to · ⌘S changes nothing · its line says it is read only · rewritten, it is still Quick Look's · refreshed in place, not built again · a Word 97 .doc too · one Quick Look can't read is said as a binary file · with Open and Reveal under it · back to the .docx, Quick Look's again · closed, Quick Look's view goes with it

</details>

## `model3D` — 50 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `model3DScenario` (E2ERunner+Model3D) | 7 | kept | the files made, opened from the editor, shown not "Binary file.", Open as Text, drawn: `previews::model_3d` |
| `model3DScenario` (E2ERunner+Model3D) | 1 | unit | its size, triangles and bodies said: `overterm-preview src/model/tests.rs::the_line_says_what_is_shown` |
| `model3DScenario` (E2ERunner+Model3D) | 1 | unit | the part fills the middle of the view: `overterm-preview src/model/tests.rs::a_fitted_model_shows_whole_from_everywhere` |
| `modelControls` (E2ERunner+Model3D) | 7 | kept | the 3MF and the STEP open, still it draws nothing, the base in the picture, VoiceOver hears what it is, the eye to its text and back: `previews::model_3d` |
| `modelControls` (E2ERunner+Model3D) | 13 | unit | it takes the keys, 1 2 3 0, + nearer, an arrow, ⇧, F, O, W, E: `overterm-preview src/tests/hands.rs::the_keys_of_a_model` |
| `modelControls` (E2ERunner+Model3D) | 1 | unit | three parts, their list beside it: `overterm-preview src/tests/pictures.rs::a_model_with_its_tools_and_parts_in_dark_and_light` |
| `modelControls` (E2ERunner+Model3D) | 2 | unit | a part hidden out of the count and the picture: `overterm-preview src/model/tests.rs::a_hidden_part_is_not_drawn_nor_met`, `overterm-preview src/model/tests.rs::one_part_alone_and_all_of_them_again` |
| `modelControls` (E2ERunner+Model3D) | 1 | unit | a STEP file's parts have their names: `overterm-model3d tests/models/formats.rs::a_steps_solids_are_named_coloured_and_in_their_unit` |
| `modelDark` (E2ERunner+Model3D) | 3 | unit | a dark theme, opened and read on the dark ground: `overterm-preview src/tests/pictures.rs::a_model_with_its_tools_and_parts_in_dark_and_light` |
| `modelDark` (E2ERunner+Model3D) | 1 | kept | made narrower, a fitted part is fitted again: `previews::model_3d` |
| `modelLarge` (E2ERunner+Model3D) | 3 | kept | a million triangles open in seconds and turn smoothly, timed in the app: `previews::model_3d` |
| `modelLetGo` (E2ERunner+Model3D) | 2 | kept | the scene held while its tab is open and nothing kept once closed: `previews::model_3d` |
| `modelRewrites` (E2ERunner+Model3D) | 4 | kept | the STL open, half written the last one stays and is said, no offer to compare lines, whole again it follows: `previews::model_3d` |
| `modelRewrites` (E2ERunner+Model3D) | 2 | unit | written again, read again, the same view: `overterm-preview src/model/tests.rs::written_again_it_is_seen_from_where_somebody_looked` |
| `modelRewrites` (E2ERunner+Model3D) | 1 | unit | binary now, no text to open: `overterm-preview src/kind.rs::a_model_is_known_by_its_name_and_is_text_by_its_bytes` |
| `modelRewrites` (E2ERunner+Model3D) | 1 | unit | a damaged file is a sentence: `overterm-model3d tests/models/hostile.rs::a_damaged_stl_says_so` |

<details><summary>The checks</summary>

- `model3DScenario`: the files are made · a light theme · the editor exists · \(file.name) is read · \(file.name): its size, triangles and bodies said · \(file.name): shown, not \"Binary file.\" · \(file.name): Open as Text \(file.isText ?  · \(file.name): drawn · \(file.name): the part fills the middle of the view
- `modelControls`: the 3MF is open · it takes the keys · three parts, their list beside it · still, it draws nothing · 1 looks from the front · which draws it again · 2 from the top · 3 from the right · 0 from the corner again · + comes nearer · an arrow turns it · ⇧ with one moves it · F fits it again · O makes it orthographic · W shows its triangles' lines · E takes its edges away · the base is in the picture · a part hidden is out of the count · and out of the picture · VoiceOver hears what it is · the STEP is open · a STEP file's parts have their names · the eye shows its text · and the part again
- `modelDark`: a dark theme · \(name) opens in the dark · \(name) reads on the dark ground · made narrower, a fitted part is fitted again
- `modelLarge`: a million triangles open · a million triangles open in seconds · and turn smoothly
- `modelLetGo`: a scene is held while its tab is open · closed, nothing of it is kept
- `modelRewrites`: the STL is open · written again, it is read again · the same view of it · half written, the last one stays, said · no offer to compare its lines over the picture · whole again, it follows · binary now: no text to open · a damaged file is a sentence

</details>
