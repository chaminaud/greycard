# §1049. Filmstrip layouts and display options (2026-12-24)

*2026-12-24*

At the default height, the filmstrip and its bar take 183 px, with 91 px for the thumbnail image. Previously, thumbnails sat 12 px apart with a 124 px minimum cell width (§527, widened for the bottom row of [the thumbnail cell](988-the-thumbnail-cell.md)), so a portrait image occupied 61 px inside a 132 px pitch. Vertical height is tightly budgeted because the two 16 px text rows hold 9 px and 10 px glyphs and the bottom padding holds the scrollbar hit band. Reclaiming space means adjusting cell width and letting users hide the text rows when they do not need them.

## Layouts and toggles

The filmstrip offers three layouts, an optional divider line, and three thumbnail display controls. They are available from the filmstrip context menus, **View › Filmstrip**, and **Settings › Filmstrip**.

- **Flexible-width tiles** (default, `Tiling::Shaped`): Each tile is as wide as its image plus its selection ring, clamped to the 124 px minimum when any text row is visible. Adjacent tiles are separated by a 1 px border line with 8 px end padding. Tiles show the file name above the image and ratings/flags below ([the thumbnail cell](988-the-thumbnail-cell.md)). Hiding either text row returns 18 px to the viewport. Hiding both removes the 124 px minimum width so each tile shrinks to its image width.
- **Fixed-width tiles** (`Tiling::Even`): Every tile uses the same width (3:2 landscape width at the current row height, 141 px by default), centering narrower images and scaling wider panoramas down vertically to fit horizontally. Dividers and text rows behave like flexible-width tiles. Uniform width makes scanning steady and prevents late-arriving aspect ratios from shifting neighbors, at the cost of fitting slightly fewer frames (frames narrower than 4:3 take 141 px instead of 124 px).
- **Edge-to-edge** (`Tiling::Fitted`): Each cell matches its image's aspect ratio at the full row height with no tile chrome, no text rows, and no end or top padding. The strip background acts as a 1 px divider between frames. At the default image height, the strip is 106 px tall instead of 147 px for tiles with both rows.
- **Edit badges**: Toggles the status icons on the top-right corner of each thumbnail (edits, crops, denoising, and collections) in all layouts.
- **Divider lines**: Toggles the 1 px divider between adjacent thumbnails in all layouts. When off, the 1 px gap is removed so neighbors touch directly.

Code and `settings.json` use `even`, `shaped`, and `fitted`. The UI labels them **Fixed-width tiles**, **Flexible-width tiles**, and **Edge-to-edge**.

## Ratings, flags, and stack controls

**Ratings and flags** is a single three-way choice across all layouts: **Below the frame** (bottom tile row), **On the frame** (badge on the bottom-left corner of the image), or **Hidden**. Keyboard shortcuts, the frame context menu, and the filmstrip bar controls continue to set ratings and flags in all modes. Because Edge-to-edge has no bottom row, **Below the frame** is disabled there (with the note "Edge-to-edge has no space below the thumbnail." in Settings) and a saved value of `below` renders as **On the frame**. Switching back to tiles restores both **Below the frame** and **File names**. In `settings.json`, this is stored as `ratings`: `below`, `photo`, or `hidden`.

A single boolean toggle was considered first, but it would have been ambiguous: hiding the bottom row and moving ratings onto the image would require locking the toggle in Edge-to-edge mode, while hiding ratings everywhere would prevent tiles from showing ratings on the image. A three-way placement option keeps each value consistent across layouts and only disables the one option Edge-to-edge cannot display.

When shown on the frame, ratings and flags render in the bottom-left corner using `ThumbBadges` with glyphs sized by `MarkFit.glyph` (capped at 12 px) to match the top-right edit badges. Stars display as a count plus a single star (for example `4★`) so the badge fits inside the narrowest 46 px thumbnail.

Whenever the bottom text row is absent (Edge-to-edge, or tiles with ratings on the frame or hidden), the stack button moves to the bottom-right corner of every stack member so stacks remain clickable. If both the rating badge and stack button do not fit side by side on a narrow thumbnail, the rating badge hides.

Tiles with at least one text row tint the full tile background for color labels ([the thumbnail cell](988-the-thumbnail-cell.md)). Cells without text rows draw a 3 px colored band below the image instead, adding 3 px to the strip height.

Edge-to-edge thumbnails have no outer margin for a selection ring, so selection and hover borders draw over the image edge. Open stacks draw a 2 px top indicator line across their member images because there is no top padding for a background band.

## Menus and Settings

The context menu lists **Fixed-width tiles**, **Flexible-width tiles**, and **Edge-to-edge**, followed by **File names**, **Ratings and flags** (submenu with its three choices), **Edit badges**, **Divider lines**, and **Hide filmstrip**. It opens on right-click (or Control+click on macOS) on the filmstrip bar or empty strip space, and appears as a **Filmstrip** submenu in a filmstrip thumbnail's context menu. Under Edge-to-edge, **File names** and **Below the frame** stay visible but disabled so menu length stays constant.

All three context menus share `StripLookRows` (`widgets/strip-look-menu.slint`), which calls `StripLook.chosen()` and notifies its host menu via `done()`.

The menu bar exposes the same options under **View › Filmstrip**, starting with **Show filmstrip** (`F6`). Its items are native `MenuItem` entries whose checkmarks sync via `StripLook.state-key` and restore keyboard focus through `menu-done()` after closing. The submenu is disabled while modal sheets are open (`root.bar-free`).

Settings adds a dedicated **Filmstrip** category after **Library**, grouping Layout, Divider lines, File names, Ratings and flags, and Edit badges. **Layout** and **Ratings and flags** use a new `ChoiceRow` component (label + compact `DropdownButton` aligned to the toggle column) so three-option choices fit on one line and support disabled options. Preferences persist under `strip_look` in `settings.json` only when different from the default.

## Implementation

- `strip::Look` holds the layout (`strip::Tiling`), effective text-row booleans, and divider toggle (`gap()` returns `0.0` when dividers are off). `strip::cell` and `Layout::new` accept `Look`.
- `StripLook` in Slint holds user choices and derives ring inset, text-row heights, label band height, `layout` (bitmask for geometry-affecting changes), and `state-key` (bitmask for menu bar checkmark syncing). Changing `layout` triggers `strip-sized`, which rebuilds the row layout and preserves scroll position around the selected frame via `strip::held`.
- `cells::strip_layout` keys its cache by `(serial, photo_height, Look)`. `strip::RING` and `strip::DIVIDER` are synced from Rust constants at startup.
- Tile dividers use `strip::DIVIDER` (1 px) drawn in `Theme.border` after every tile except the last. Text rows are wrapped in `if` blocks so Edge-to-edge creates no text-row elements, and open-stack bands/lines are gated on `c.thumb.stack > 1 && c.thumb.stack-open` to avoid extra `strip-place` callbacks.

## Tests

- `strip::tests`: all three layouts, minimum width floor on short rows, letterboxed panoramas in fixed-width tiles, edge-to-edge offsets, visible range, reveal scrolling, scroll preservation across late aspect ratios and layout switches, and zero-gap dividers.
- `panel::strip_look::tests`: strip height per look, cell placement and text-row visibility, on-frame rating badge sizing and hiding, stack button placement, scroll preservation across look switches, bar context menu, macOS Control+click, and thumbnail **Filmstrip** submenu.
- `settings::tests`: lenient deserialization of `strip_look` and default omission on serialization.
- `window_fit::menu_bar::tests`: **View › Filmstrip** selection, persistence, focus return, external checkmark sync, and disabled state while a modal sheet is open.

## Measurements

At 1500 px width and default height on a folder of mixed-aspect paintings:
- Before: 10 full frames and part of an 11th.
- Flexible-width tiles (default): 10 full frames and most of an 11th (2 px shorter strip).
- Fixed-width tiles: 9 full frames and part of a 10th.
- Flexible-width tiles with both text rows hidden: 13 full frames and most of a 14th (35 px shorter strip).
- Edge-to-edge: 14 full frames and part of a 15th (43 px shorter strip).
