# A command after the export (2026-12-25)

*2026-12-25*

An export preset can name a command, run on each file the export wrote.
It is the first step agreed in
[discussion 292](https://github.com/jessolmstead/greycard/discussions/292):
one hook any uploader can use, Immich's own command line tool or a
Flickr client (issue 265), before any service is built in. It knows
nothing of a service and holds no account.

- **In the preset.** The command and its timeout are two fields of the
  `Sheet`, so a preset, the last-used settings, and a queued batch carry
  them as they carry the watermark. Changing them edits the preset.
- **After the set, one file a run.** The window keeps the paths the
  worker says it wrote and starts when the set is done, so a slow upload
  never holds the export. A stopped export runs nothing: what it wrote
  is not what was asked for. Sets take turns on one thread, and each is
  a job with a Stop.
- **The files stay.** Nothing here writes or deletes. A file the program
  fails on is counted and the rest go on; a program that does not start
  ends the job, since no other file would change that.
- **No shell.** The line is split as an Edit in app's arguments are, so
  a file name is one argument whatever it holds.
- **One pass for the marks.** `{file}`, `{name}`, and `{folder}` are
  filled in from left to right, and what is put in is not read again: a
  folder called `{name}` stays itself. Chained replaces changed it twice.
- **The timeout is capped at a day.** `Duration::from_secs_f64` panics
  on a number it cannot hold, so `1e300` took the window down. A number
  past the cap is taken as the cap; text that is no number refuses the
  export before anything is written.
- **Out of the log.** The line may hold a key, and a program's errors
  may name a server or an account, while people attach the log to a bug
  report. The log has the program's name, the file's name, and the exit
  status. The last line of the error stream goes to the window alone.

`greycard export` and a batch run do not run the command, and say so in
the log: a script that calls them can run what it likes next.

Left out: closing the window does not wait for the runs. The program in
hand is on its own, and the files after it are not handed on.

Tests: `after_export::tests` for the marks, the cap, the log, the
timeout, and the stop, and `panel::after_export::tests` for the runs
after a set, a failure that leaves the files, and the preset.
