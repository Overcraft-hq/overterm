# Design system

The few sizes, colours and parts Overterm's pages are built from, so two
pages built apart still look alike. `docs/vocabulary.md` says what a key or a
word means; this file says how things look. The code is
`Sources/Overterm/Design/`.

## Values

| What | Values | In code |
|---|---|---|
| Text | page title 20, section title 15, emphasis 13, body 12, supporting 11, label 10 | `ChromeText.body.font(.semibold)` |
| Corners | badge 4, control 6, box 8, panel 12 | `ChromeRadius.control` |
| Gaps and padding | 2, 4, 6, 8, 12, 16, 20 | `ChromeSpace.regular` |

- Text follows Settings ▸ Appearance ▸ Interface through `ChromeText`
  (`ChromeMetrics.text(12)`, the same size, is still fine where it stands).
  Never `.system(size: 12)`: it ignores the setting.
- A window's columns keep the person's own corner (`ChromeMetrics.cardRadius`).
- A corner of 2 or less is a mark, such as a legend's square; a gap of 1 is a
  hairline.

## Colours

Text, grounds and fills are `ChromeTheme`'s, made from the terminal's theme.
A colour with a meaning has one name:

| Meaning | Name |
|---|---|
| Fine, finished, added | `TabStatusStyle.done` |
| Failed, removed, destructive | `TabStatusStyle.failed` |
| Waits for somebody | `TabStatusStyle.waiting` |
| In progress | `TabStatusStyle.working` |
| Production | `ProductionColor.color` |
| A banner's warning | `ProductionColor.warning` |

- A state is always said in words too, never by colour alone.
- In a list only what is wrong or waiting has coloured words. A healthy row
  has a green dot and grey words, so the failing one stands out.
- A chart's series and its request and limit lines are `TimeChartPalette`'s.

## Parts

| Part | Use |
|---|---|
| `FilterField` | A list page's filter |
| `.quietGround(theme)` | The ground of another field, a chip or a note |
| `ChromeButtonFace` | A page's button, its destructive one too (`ResourceActionBar` draws a detail's) |
| `PanelHeader`, `PanelHeaderButton` | A sidebar panel's title and its icon buttons |
| `ResourceCardCaption` | A caption in capitals |
| `ResourcePill` | A state in a word or two |
| `ResourceBanner` | A line over a page: what failed, or was done |
| `ResourceStateView`, `ResourceLoadingView` | A page with nothing to list, or still reading |
| `ResourceTable` | A list with columns; `header:` gives it the quiet header, `ResourceColumn.numeric` right-aligns a title |
| `KubeStatusCell` | A status in a Kubernetes list: its dot, its words, coloured only when it fails or waits |

## Lists and charts

What the pages are being brought to, one part of the app at a time —
Kubernetes, Docker, Activity, Disk and the charts are there:

- A row is 28 pt, one with a second line 40 pt, a table's header 32 pt, each
  through `ChromeMetrics.row` (`ResourceListMetrics`).
- Numbers are right-aligned with digits of one width, their headers over
  them; no rules between header cells. A number that isn't there is a dash (`ResourceListMetrics.missing`).
  A numeric title too wide for its column reaches over the empty end of the
  one before it.
- A chart says its name, its value now, then its series on the right. Lines
  are 1.5 pt, and only the first is filled; a request or limit line has its name on it. A chart with
  nothing to draw says why.

## Holding it

`DesignScaleTests` counts each module's literals that are off the scale, and
colours written outside a palette. A module's count may only go down: lower
its number in the test when a page is brought over.
