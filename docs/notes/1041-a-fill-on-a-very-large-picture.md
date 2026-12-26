# §1041. A fill on a very large picture (2026-12-24)

*2026-12-24*


A fill's window is the box of its stroke. A stroke round a merged
panorama's edge, or along a wire across it, has the whole panorama for
its box, and we took some 430 bytes a pixel of it. The edit is saved
before its fill is made, so where the system ended the editor for its
memory, the next open of the frame made the fill again and ended it
again.

| Picture | Stroke | Before | After |
|---|---|---|---|
| 12 MP | round the edge | 5.1 GB | 2.5 GB |
| 24 MP | round the edge | 9.9 GB | 3.2 GB |
| 36 MP | round the edge | 14.5 GB | 4.2 GB |
| 54 MP | round the edge | killed at 16 GB | 5.8 GB |
| 24 MP | a wire across | 6.6 GB | 2.6 GB |

The peak over the picture itself, with LaMa on the CPU, on a synthetic
sky.

**Less memory.** Most of it was the evening, which kept its planes over
the whole box. It fits its one surface to the whole box still, and works
the rest over tiles of 2048, with a margin past what its local reads
reach, so the answer is the same. The passes round it hold two pictures
of the window rather than four. What is left is about 90 bytes a pixel.

**A fill nobody wants.** A reset, an undo, or leaving the editor ends a
fill in hand at its next tile, pass, or UNet call. It keeps nothing and
is no failure. A develop that still has the fill waits for it, as
before.

**A fill that will not fit.** Before anything is made we hold the
window's need against what the system says it could give: 100 bytes a
pixel, 200 more for one tile of the evening, and 1.1 GB for LaMa's
session where it is not loaded. Short, the shelf of frames left goes
first, oldest first, and the system is asked again. Short still, the
fill is refused as one that failed is, and pressing its row asks again.
An export asks for itself, whatever the window was told, and its frame
fails: a file with the object still in it is worse than none. A removal
with LaMa's fill of it from an older version, made under the same crop,
shows that one in the window. Where the system does not say what it
could give, the fill goes ahead.

**A fill the process died in.** The memory is one way to die in a fill,
and a graphics driver is another. So a mark goes on the disk before a
fill starts and off it when the fill ends, made or not. A mark found at
an open, with no process behind it, makes that fill wait for its row,
and the log says why.

- It lives in the cache beside the fills kept there, by the name of the
  fill's slot, never beside the photo.
- The mark is a locked file. The lock goes with the process, so another
  greycard still at the same fill is not taken for a crash.
- Pressing the row removes it, so it holds nothing back for good. A
  disk that cannot hold a mark, or let go of one, holds no fill back.
- An export or a headless run goes ahead over a mark it finds, as
  someone asked for that file, and removes it once that fill is on the
  disk. It sets none: an export goes on while the editor leaves, and
  its end there would read as a crash.
- Leaving with a fill still in hand clears it. A process ended from
  outside leaves it, as we cannot tell that from a crash.

The mark follows the fill, not the frame: another variation, or the
stroke changed, starts by itself.

**Limits.** We did not measure past 54 megapixels, nor on Windows or a
Mac, nor a whole develop in the editor, whose kept pictures come on top.
A refused or waiting fill says "the fill model failed", which is not
why. The reason is in the log.
