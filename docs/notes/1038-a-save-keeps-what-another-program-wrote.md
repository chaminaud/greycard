# §1038. A save keeps what another program wrote (2026-12-23)

*2026-12-23*

With **Write XMP sidecars** on, our save used to write the whole XMP
from what we held: a rating, label, title, caption, keyword, or turn
that darktable or digiKam had written since our last read was gone, and
a field empty here was deleted there. A review of 0.15.0 found it.

We now keep, in the `.gcd`, a mark of what the XMP said when we last
read or wrote it. At a save, if the file no longer matches the mark, we
read it and merge field by field against the mark:

- A field only they changed takes their value, into our sidecar too.
- A field only we changed takes ours.
- A field both changed takes ours, and the log says so.
- Rating and reject are one field, since programs write them together.
- Keywords merge by word: an add or a removal on either side stands.
- A property they dropped, as opposed to emptied, is not a clear: we
  cannot tell it from a program that never writes that property.
- A turn of theirs is taken when ours is unchanged. It needs the
  camera's own orientation to compare against; where that cannot be
  read, the mark gains `unturned` and the turn is taken at the first
  read or save that can, after a restart too.

An XMP that is not UTF-8 is never written into: we cannot write its
encoding back, so it is left whole and owed. An XMP that could not be
written (held by another program, a share away) is owed as before, and
the save that finally writes it merges the same way, a slider's save
included.

The same review found two neighbors, fixed beside it. A sidecar that
could not follow its moved frame is recorded as owed and tried again at
later looks, where before the row took the new path and the edit stayed
behind for good; a command-line export fails such a photo while the edit
is still at the old place, and exports as before when it is not. And an
opened file's EXIF is now set together with its pixels, so a failed open
cannot leave one file's EXIF beside another's picture for an export.

What is left is in the backlog: the owed XMP is remembered only in
memory, a mirrored orientation is still written over, the open photo
turns only when next opened, and an owed edit whose old folder is gone
for good is never given up. Nothing here was tried by hand or on Windows
or macOS when it landed.
