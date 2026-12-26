# §1052. An export beside its raw, named as the raw (2026-12-25)

*2026-12-25*

An export written into its raw's own folder was `IMG_1.greycard.jpg`, so
that it could never take the camera JPEG's name (issues 116, 343, and
468). It is now `IMG_1.jpg`, with no switch.

**The rule.** In the frame's own folder we write over, or pass over, a
file only when the frame's own export record proves we wrote those very
bytes. Any other file there keeps its name and its bytes, and the export
takes a number. This holds for every "If it exists" choice, in the
window, the queue, presets, Edit in, and `greycard export`. The mark
inside the file no longer decides an overwrite.

**The record** is the one a sidecar has held since 0.14 for "Overwrite
if changed": each export's name, size, and BLAKE3, on the frame's or the
version's line. So there is no new sidecar level, the record survives a
rebuilt library, and it goes with the frame when it moves. It is matched
by file name, size, and hash, never by folder: a recorded path is
compared as words and never looked up. A frame nobody developed keeps
the last export to each file, so a JPEG and then a PNG are one of each
however often a script runs them.

**When it is checked.** Names are planned from the record and the
file's size, with no file read on the window's thread. The worker hashes
the file before it decides and again just before the rename. A free name
is taken by a rename that refuses to replace.

**Which number.** First a numbered file the record proves; otherwise the
lowest number that is free and is not another raw's or version's plain
name, nor a name recorded for another raw or version.

**What stays.** A JPEG under Metadata: None keeps `.greycard` where it
would have the raw's very name, since the library tells our JPEG from
the camera's by its mark. Older `.greycard` exports are left alone: the
first export into such a folder writes every photo again under its plain
name, under Skip too. An export never recorded (`--no-sidecars`, or a
command-line edit such as `--exposure`) adds a numbered file at each
run. In any other folder Overwrite replaces whatever has the name, as
before.
