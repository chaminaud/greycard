# §1067. Forget missing frames, from Settings (2026-12-26)

A file a pass finds gone keeps its row, marked missing, so a move can be
followed and a file that returns is known (§160). Until now only the
command line's `--prune` let those rows go. Settings, Library, now has a
MISSING FRAMES group: how many, the day the oldest was found missing,
and **Forget missing frames**, which asks once, in place, as the
sidecars' move does (issue 871).

## Not `--prune`

`Library::prune_missing_but` looks at the disk as it goes, a folder at a
time, and the command line waits for it. The window must not wait, and
says how many there are before it asks, so it uses two calls of its own
(`greycard_library::missing`): `missing_files` lists the rows, and
`forget_missing` deletes the ones named, each only while its
`missing_since` is what was listed. A row found again between the look and
the delete stays. Neither asks the disk, so the write lock is never held
over a look. `--prune` is as it was.

## What is offered

The rule is a collection's Forget missing (§310), asked of rows. The look
runs on a thread of its own, when Settings opens and again at the press:

- Under a root that is offline, does not answer, or reads empty: kept. An
  empty root may be a mount point with nothing mounted on it.
- Under a network mount: kept, and never looked at.
- Under no root, its folder not there: kept. Nothing says whether the
  folder was deleted or its drive pulled.
- Its folder read and the file not found, or its folder gone from under
  a root that answers: gone, and offered. What says "not there" is
  `looked_not_there`, the pass's own rule and `--prune`'s.
- Any other error: kept. There again: neither offered nor counted.

The kept are said on a line of their own. A missing raw and its JPEG count
as one frame, unless JPEGs are frames of their own.

While the index is busy nothing is offered or forgotten, for §310's
reason: a moved file is missing until the pass reaches where it went. The
row asks again each second until that is done. The delete is the
indexer's, as every other write is.

## Tests

- `missing::tests::only_the_named_rows_still_missing_are_forgotten` and
  `a_raw_and_its_jpeg_are_one_missing_frame` (greycard-library).
- `panel::missing::tests::settings_forgets_the_gone_and_keeps_what_may_be_away`:
  headless, with an indexer: the count, the refusal during a pass, the
  question, and the forget, with frames on a pulled root, an empty root,
  and a folder gone from under no root all kept.
- `panel::missing::tests::the_look_believes_the_disk_over_the_index` and
  `a_folder_that_is_a_file_now_has_lost_its_frames`.

## Left open

- A missing frame on a network mount is never forgotten here, even with
  the share up and the file gone, as in §310.
- A drive mounted below a local root whose mount point goes with it reads
  as a folder deleted, so its frames that were already marked missing are
  offered.
- A move the watcher has not handed on yet leaves the indexer idle, so a
  forget in that moment takes the moved frame's old row; the frame is
  then read as new, with its sidecar.
