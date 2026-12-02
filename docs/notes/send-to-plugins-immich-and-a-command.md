# Publish to: export plugins, Immich, and a command (2026-12-02)

The export sheet gains a **Publish to** row: once a set's files are
written, an account sends them on. Two plugins ship: **Immich**, into
an album picked from the server's list or made by name, and
**Command**, which runs a program of the user's choice once for each
file written, so any uploader takes them (`immich upload`, a Flickr
client, `rclone`, a script).

**This reverses part of §195.** §195 kept Immich at the folder: an
export into a folder Immich watches, or a post-export command such as
`immich upload`, and "never a provider's API", for three reasons: a
client to keep in step with a server that versions quickly,
credentials in greycard's settings, and one hook serving every
destination. The command is that hook, and it is built here. Immich
gets a client of its own as well, because the album is asked for in
the window: a command has no list of albums to pick from, and a
watched folder has no albums at all. What §195 refused outright,
Immich as the library's data, stays refused; this only sends files
out.

**Why a plugin interface for two.** `greycard-publish` holds a
`Plugin` trait: its fields (a server, a key, a command line), whether
it has places to list (`lists_targets`), `targets`, which lists them
or only checks the setup, and `send`, handed the written files, a
destination, a progress callback and a cancel flag. Immich and Command
are its two users, and they differ in what the window must show (an
album row and Connect, or neither and Check), so the trait carries
what the window needs to draw either, and nothing more. It is not a
layer for services not yet written: a service with a command-line
uploader, Flickr among them (#265), is a Command account, with no
code in greycard. A service gets a plugin of its own only when, like
Immich, the window has to ask it something. This is not the
out-of-process protocol the roadmap keeps for after 1.0 (an
executable over stdin and stdout); Command is the nearest thing to it
that needs no protocol. The crate knows nothing of an edit, the sheet
or a window.

**Accounts.** What a sheet sends to is an account: a plugin, a name
the user gives it, and that plugin's fields, so two Immich servers
(home and a family's) or two commands are two accounts. An account's
id is made as it is added and never changed; a sheet, a preset and a
queued set name the account and the album (`export_send`,
`export_send_album`, `export_send_album_name`), never the key or the
command line. The accounts are set up in a window over the export
sheet (its Config button), with + and - to add and remove them.

**Nothing leaves unless asked.** Nothing is sent but by a set whose
sheet names an account, which the user picked, to the server or the
program the user typed. The sheet, opened on an Immich account that is
set up, lists its albums once a run, so the album row reads right; it
sends no file. A batch run (`greycard export`) sends nothing.

**Where the key lives.** The accounts are kept in
`export-plugin/accounts.json` beside the settings, not in
`settings.json`, which people copy between machines and paste into
bug reports. On Unix the folder is made 0700 and the file written
0600, through a file renamed over it. The key is never logged, nor is
a command line, which may hold a key of its own; a command's log line
names its program and the file. The key field is a password field. No
sidecar, preset file, queue file or bug report holds either.

**When a set sends.** A set is noted with its account as it starts,
its files gathered as the worker reports each written, and sent on a
thread of its own once the worker says the set is done, so the next
export or the queue never waits on the network or a program. A set
that was stopped sends nothing, nor one that wrote nothing. A queued
set carries its account in its sheet and sends when it runs. A sheet
whose account is gone or not set up, or whose new album has no name,
is refused before anything is written, with the sheet left up. A set
sent and not kept (the toggle under the folder, off) is written to a
scratch folder, removed once the send is over, whatever came of it.

**What an Immich send does.** An album by name is looked up first, so
a second set under one name joins the first's album rather than make
another, and a wrong key or address fails before any file goes. The
files go one at a time, streamed from the disk (a 16-bit TIFF can be
hundreds of megabytes). A file Immich already has by its content comes
back as a duplicate with its id and is still filed, so a set sent
twice duplicates nothing. A file refused is counted and the rest go
on; a server that cannot be reached (15 s to connect, five minutes for
an answer) or a key refused (401, 403) stops the send, filing what
went. The files are filed into the album, or the album made with them,
at the end. The client uses four endpoints stable across Immich's 1.x
and 2.x (`GET /api/albums`, `POST /api/assets`, `POST /api/albums`,
`PUT /api/albums/{id}/assets`), each behind a `Transport` trait so the
tests answer for the server, request by request.

**What a command does.** The line is split into words by greycard,
never by a shell, so a file's name is one argument whatever it holds
and nothing in it runs. Single quotes keep a word as typed; in double
quotes `\"` is a quote and `\\` a backslash; elsewhere a backslash is
a backslash, so a Windows path reads as typed. `{file}`, `{name}` and
`{folder}` become the file's path, name and folder; a line with none
of them gets the path last. The program runs with no input and, on
Windows, no console. A run that fails counts its file, with its exit
status and the last line it wrote to its error stream, and the rest
go on; a program that cannot be started stops the send. Check finds
the program on the `PATH` (with `PATHEXT` on Windows) or at the path
typed. What a command does with a half-sent set or a duplicate is its
own: greycard reports each file's run.

**Not yet.** No stop for a send under way from the window (the
export's Stop ends at the files; the plugins honor a cancel flag,
tested); no stacking of the export over its raw in Immich; the command
line's `greycard export` sends nothing.
