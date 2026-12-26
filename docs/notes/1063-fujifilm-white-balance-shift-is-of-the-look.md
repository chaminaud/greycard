# §1063. A Fujifilm white balance shift is of the look (2026-12-26)

§879 left `WhiteBalanceFineTune` (`0x100a`) unread, as "already baked
into `WB_GRBLevels`". That was measured on an X-H2, and it holds for
the X-H2. It does not hold for a GFX 50R (issue 944).

On 3,160 `.RAF` frames from one GFX 50R, firmware 3.11, the as-shot
gains are the same whatever the shift:

- 722 frames in Auto white balance with a shift set (five shifts, R+5
  B-5 the largest) carry `WB_GRBLevels` equal to `WB_GRBLevelsAuto`,
  as the 277 unshifted Auto frames do.
- At 5600K, frames at R-1 B-2 (161), R-5 B-5 (136), and no shift (10)
  all store `302 538 451`.

The camera's JPEG has the shift. So on that body the default develop
starts from the unshifted balance, and the shift is part of what the
fit has to learn. Read as nothing, it mixed looks: seven of that
library's nine DR100 recipe groups held two to five different shifts
(one held 53 frames at R+3 B0 and 44 at R-1 B-2), and a frame with a
shift and nothing else moved counted as fixed and went into the plain
simulation's sample.

Gains users posted for an X-T1 and an X-T20 show the same (pixls
17137). Which other bodies do is not known.

## The rule

A shift counts on every Fujifilm body, unless the body is on a short
list measured to carry it in the raw's gains: `FUJI_SHIFT_IN_RAW`, the
X-H2 and the GFX100RF. A body nobody has measured then gets at most a
few groups more than it needs, and never two looks in one.

- The body is the name in the RAF's header (bytes 28 to 60), matched
  whole: an X-H2S is not the X-H2.
- Where the shift counts, each side moved off 0 is a setting of the
  look, as a Ricoh GR's shift is: `Adaptive::set("White Balance Shift
  Red", …)` and `… Blue`, in steps of the camera's menu (the file
  keeps the step times 20). The frame is not fixed and stays in its
  simulation's group.
- `CameraStyle::recipe` says the shift after the other settings, in
  the words Info has for it (`fujifilm_shift_label`): `Color +3,
  Chrome Strong, Highlight -2, Shadow -1, WB R+3`. A shift alone is a
  recipe (`WB R+5 B-2`), so `camera_match::split_recipes` gives 20 or
  more frames at one shift a group of their own.
- An unshifted recipe's name is unchanged, so no fitted look is
  orphaned. A group fitted before from mixed shifts keeps its name
  and holds only its unshifted frames at the next fit.
- A value that is not whole steps, or past the menu's nine, is not
  known: the frame is in no group, as with any setting that cannot be
  read.
- On a listed body the tag is not read, and nothing changes.

`CameraStyle::settings`, the line Info shows, says the shift on every
body either way.

## The library

A library indexed before holds the old answer: a shifted frame as
fixed, and a recipe named without its shift. The step from schema 42
(`FUJI_WB_SHIFT_FROM`) zeroes `style_read` on every `.raf` row, fixed
or not, and the next pass over a folder reads its maker notes again.
Nothing else of a file is read.

## The fit version is 5

A new fit from fewer frames than the look it would replace leaves that
look alone, and a group split by its shifts has fewer frames than the
mixed one had. Raising `FIT_VERSION` lets the next fit replace a look
from before this whatever its frames, as §890 did for lifted frames. It
does so for every maker's looks. `STALE_FIT` stays 2, so no look is
flagged for a refit.

## Adding a body to the list

A body goes on when its gains are seen to move with the shift: two
frames at one fixed Kelvin, one unshifted and one shifted, with
different `WB_GRBLevels`. A RAF also carries the unshifted gains (tag
`0xc000`), so one shifted frame can be enough: `WB_GRBLevels` equal to
them means the shift is not in the raw, and different means it is.

The tag holds a table of gain triples, the presets and then the Kelvin
steps, and apart from it the gains of the frame's own setting. On a
GFX 50R a Kelvin the menu offers is a step of the table (31 of them).
On a GFX100RF it need not be (37 steps, and 5100K falls between two),
so the frame's own entry is the one to compare with.

## Checked

The gains, with ExifTool 13.58 on the library above and on the eight
GFX 50R pairs of issue 944. The reader, by its unit test and on copies
of GFX 50R frames.

The table in `0xc000`, on the eight pairs: 41 gain triples, the
presets and then 31 Kelvin steps. Four frames at 4300K (unshifted, R0
B+1, R+3 B0, and R+3 B+1) hold the same Kelvin steps, and each one's
as-shot gains are the 4300K entry. Three Daylight frames at three
shifts have as-shot gains equal to the table's Daylight entry. The
table itself is not one per body: those three carry a second set, 1 to
2% off the first at every entry, so a frame is compared with its own
table.

The other way, on 249 frames from one GFX100RF. Every one of the 118
shifted frames holds `WB_GRBLevels` off the tag's unshifted gains:

| White balance | Shift | Frames | Unshifted, in `0xc000` | `WB_GRBLevels` |
|---|---|---|---|---|
| 5100K | R+2 B-2 | 43 | 302 541 513 | 302 575 477 |
| 5800K | R+2 B-2 | 43 | 302 594 462 | 302 631 430 |
| 5500K | R-1 B-2 | 29 | 302 571 484 | 302 545 450 |
| Daylight | R+3 B+1 | 3 | 302 537 537 | 302 589 545 or 546 |

The Daylight frames' unshifted gains are the table's Daylight entry.
The 131 unshifted Auto frames hold the same gains in both places. So
the GFX100RF carries the shift, and is listed.

What the develop starts from, with 0.15.0's `greycard info`: on the
GFX 50R pairs the as-shot gains are the same at every shift (seven
frames, six shifts), and on ten GFX100RF frames they are the shifted
`WB_GRBLevels`.

The groups, on copies of 44 GFX 50R pairs from one recipe (Classic
Chrome, Color +3, Chrome Strong, Highlight -2, Shadow -1), 22 at R+3
and 22 at R-1 B-2. 0.15.0 indexes them as one recipe of 44. This
change indexes them as two of 22, `… WB R+3` and `… WB R-1 B-2`, and
brings 0.15.0's library to the same two by the step above. Each group
fits by `the_samples_run` (ΔE 0.0139 fitted and 0.0146 held out, and
0.0032 and 0.0039).

Not checked: the fit from the window's menu, the two groups' looks
against the one a mixed group gave, and any body but the GFX 50R and
the GFX100RF. The X-H2 is listed on §879's measurement, not on a new
one.
