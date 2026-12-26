# §1051. The file's author and copyright in METADATA (2026-12-24)

*2026-12-24*

Exports carry the artist and the copyright the camera wrote, unless
Settings has its own, but nothing in the window said what they are
(issue 892, discussion 147). METADATA now has two read-only lines under
Position: **Author**, EXIF `Artist`, and **Copyright**, in Settings'
words for the same tags. A line is there only where there is something to
say, and reads Mixed over frames that differ, one with none included, as
Position does.

**From the index.** A selection can be large and on a slow share, so no
file is read for the lines. The index reads both tags with the rest of
the EXIF, off the window's thread, into two new columns (schema 42), and
a folder is indexed as it is opened. The window asks a row once, for
these and for the camera's position together, and keeps the answer until
the index reads files again.

**What it costs.** Rows from before have neither, so the step marks every
row's EXIF unread, and the next pass over each folder reads each file's
head once more, as the GPS columns' step did. Until then the lines are
missing.

**A limit.** The index keeps 1000 characters of each: past any real
notice, and short of what a file made to be slow could put on the window.

**Left out.**
- That Settings' Author or Copyright goes into the exports instead.
- An XMP's `dc:creator` and `dc:rights`, beside the file or inside it.
- Editing them a frame (issue 106).
