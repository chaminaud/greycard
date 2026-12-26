# §1046. The default preset (2026-12-24)

*2026-12-24*

A photographer who wants AgX, or their own sharpening, on every raw had
to lay a preset on each one, and each raw then counted as edited. One
preset chosen in Settings (Editing, New edits) is now part of what an
unedited raw starts from.

## A start and not a step

The lens switch for new edits (§613) had already settled where such a
choice lives: in the start of a line nobody developed (§724), which is
in memory alone. The default preset is laid there too: the built-in
default, then the lens switch, then the preset's sections.

- Nothing is written when the setting changes, and no frame counts as
  edited for it.
- Every unedited raw follows the setting at once, a folder already open
  too.
- The first change records the whole start as the line's root, so an
  edited frame never moves with the setting.

We passed over laying the preset as a first step at the open. It would
write a sidecar for every frame looked at, light the edited mark on all
of them, and leave last month's default in frames nobody touched.

`Fresh` (`on_disk.rs`) holds the start made once, when the settings are
read; readers ask it by the frame's path (`Fresh::start`). A preset per
camera would be told apart there.

## What is left out

Masks and the crop belong to one picture and a camera profile to one
body. A white balance that is an offset names no light until a frame
says its As shot, which a start made once cannot ask. A lens picked by
hand would correct every raw as that one lens, so the Lens section is
laid without it. The learned denoiser is never a preset's, so its blend
still comes from the ISO. What is left out of a preset is said in the
log.

Pictures that are not raws keep their own start: a preset made for raws
is wrong for a file already rendered.

## Untouched, by the frame's own start

A frame was untouched when it sat at one of the built-in defaults. With
a default preset that rule is wrong both ways: every unedited raw would
read as edited, and an edit back to the built-in default as untouched.

A line nobody developed is its start, so it needs no rule. A recorded
line has to know its start after the setting has moved on, so the root
is noted when it is recorded: `start` in the sidecar, that state's id.
We keep an id and not a switch because a join can put another copy's
first state in place of ours, and the cap or a rename can touch the
root; an id no state of the line has says nothing. The start itself is
not written twice.

The noted state need not be the root. A line that knows no start (a
merge of edited frames, a raw tool's file) is given one afresh by Reset
to Original, by the setting of the day, and that state is noted. A
merge of unedited frames makes a file whose first state is noted.

It is written only when the start is none of those a frame has with no
default preset. Without the setting a sidecar is the same bytes as
before. With it, the file is at level 37, so an older build opens it
read-only: it would drop the note on its next save.

A raw whose preset comes to exactly a picture's start (sharpening and
the three lens corrections off, all else at the default) has no note,
since the line cannot tell a raw from a picture. Its first state says
it, and pictures are judged by their own defaults whatever a line says.

A version copied from an edit begins at that edit, which is no start; it
is judged by the start another line of the file noted, the file's own
first. One copied from the start notes it itself, so it can be made the
original and the other line deleted.

Imports from Lightroom and RawTherapee still begin at the built-in
default. Their develop is laid over a known base, and a preset under it
would change what was translated.

## The rest

- A build before 0.13 wrote a state for a frame it had only opened. Such
  a state is judged by the plain start, never the preset's: at the plain
  start the frame was not edited, and follows the setting; at the
  preset's own values it was, and stays. So a reader is given both
  (`Start`).
- An old edit with no display curve in it stays as it is.
- An import's preset is a step over the default preset's start. That
  import used to start from the built-in default, so it passed over the
  lens switch and the lift a file's head gives (a RAF's DR, a DNG's
  baseline). It reads both now.
- An export is recorded by the start it was rendered at. The setting can
  change while one runs, so the window keeps the starts it gave this
  session, and a record matching one of them is the untouched frame's.
  The record needs a state, so an exported frame keeps the start it was
  exported at, as it does with the lens switch, and still counts as
  unedited.
- `greycard export` reads the setting as the window does, and
  `--no-sidecars` too. `greycard develop` is the bare develop and reads
  no settings.
- A default preset whose file is missing stays chosen and is left out,
  with a line in the log, until the file is back: a folder not synced
  yet must not clear the setting. Removing it from the list clears it.
