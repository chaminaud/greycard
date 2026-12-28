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
The files go once the set is written, not as each is: a stopped
export then never leaves half a set published.

**One at a time, on the status line.** Sends go one at a time, in the
order their sets ended, so two never share an uplink; a set ended while
another sends waits its turn. The one going is on the status line,
after its other words, in the Loupe's plate and the grid's header
alike: a bar over the whole set by bytes, the account, the file (2 of
5), its bytes read from the disk against its size, what waits behind
it, and Stop. A card over the picture was tried first, and covered it
for the whole of a long send; the status line is where the window's
other work in progress is said. The bytes read are the bytes
sent within ureq's buffer, since the body is read only as the socket
takes it. Stop ends the send between files or in the middle of one,
files what went into the album, and drops the sends waiting. A send
that failed, in whole or in part, leaves a warning at the top of the
window, in the warning's color, until it is closed: the status
line's words are small and the next message replaces them.

**A connection that stalls.** A fixed time for a file would either
fail a large TIFF on a slow uplink or wait an hour on a dead one, so a
file's call is watched instead: given up once no byte of its body has
moved for 60 s, however long it has run. The call runs on a thread of
its own and is left behind, its reads failing from then on, since a
blocked socket write cannot be interrupted from outside; the send goes
on without it. Once the body is read to its end, the server's answer
has its own five minutes. The same watch makes Stop take effect at
once, in the middle of a file.

**What the log says.** A send's account, plugin, file count, bytes
and album as it starts; one that waits its turn; each file's size,
time and rate (Immich), or its run's time and exit (Command); the
filing; a stall or a stop with how much of the file had gone; and how
the send ended, with its time and average rate. `greycard_publish`
is among the crates the log keeps at info: its lines were dropped
before. Never a key, a command line, or what a command printed, which
may name a server or a user; that goes to the report alone.

**Closing the window during a send.** The window stays up and asks:
Keep sending, or Stop and close. Stopped to close, the send files what
went, then the window closes; if it has not ended after 20 s (a server
that no longer answers the filing), it closes anyway.

**What an Immich send does.** An album by name is looked up first, so
a second set under one name joins the first's album rather than make
another, and a wrong key or address fails before any file goes. The
files are then hashed and the server asked which it has
(`POST /api/assets/bulk-upload-check`, SHA-1), so what it has is filed
without its bytes going again: before, the whole file went only to be
answered "duplicate". One it has in its trash is a failure that says
so, since no album would show it. A server that refuses the question
is sent every file, as before. The files go one at a time, streamed from the disk (a 16-bit TIFF can be
hundreds of megabytes). A file Immich already has by its content comes
back as a duplicate with its id and is still filed, so a set sent
twice duplicates nothing. A file refused is counted and the rest go
on; a server that cannot be reached (15 s to connect, five minutes for
an answer), a connection that stalls, or a key refused (401, 403)
stops the send, filing what went, rather than wait on the server once
a file. A file stopped in the middle is counted neither sent nor
failed: whether the server kept it is unknown. The files are filed
into the album, or the album made with them, at the end. Beside the
check, the client uses four endpoints stable across Immich's 1.x and
2.x (`GET /api/albums`, `POST /api/assets`, `POST /api/albums`,
`PUT /api/albums/{id}/assets`), and two only to replace, each behind a `Transport` trait so the
tests answer for the server, request by request.

**A new version in the old one's place.** What was sent is kept in
`sent.json` beside the accounts, as private as they are: the account,
the album, the raw, its version, the export's name, and the id and
SHA-1 of what went. A frame found there is asked about on Export,
before anything is written, in the overwrite question's own sheet;
Keep both is Enter's and Replace only a click's. Asked there and not
as the send begins, it never comes up over an edit; the queue, which
starts unattended, does not ask and keeps both.

The record is why nothing else is ever put up for replacing. A search
of the album by file name needs no record and would work across
machines, but finds another camera's `IMG_0001.jpg` too, and what is
replaced goes to the trash. The price is that a raw moved or renamed,
or sent from another machine, is a new photo.

Replacing is the new file sent and filed, then
`PUT /api/assets/copy` from the old (albums, shared links, stack,
favorite; not the sidecar, whose words are the old version's), then
`DELETE /api/assets` without `force`, which is Immich's trash. The old
one goes only after the copy is answered well, and only if the check
says its SHA-1 is still under the id we were given and not in the
trash. A copy or a deletion refused (a key without `asset.copy` or
`asset.delete`, an Immich without the copy) leaves both versions, and
says so in the warning. An export that comes out the same byte for
byte replaces nothing.

**The link.** An album filed into is a link on the status line,
`{server}/albums/{id}` under the address the user typed. It goes when
used, when the next send starts, or after two minutes, so the Loupe's
plate does not stay up for it.

**The title.** Immich has no title, so a title with no caption goes as
the description, unless the sheet's Metadata is None. It goes in a
small XMP sidecar in the upload's form: Immich reads that over the
file's own words. Writing it into the file would change the copy kept
in the folder, and `PUT /api/assets/{id}` after the upload would need
one more permission and race Immich's own reading of the file. A file
Immich has already keeps the description it has there.

None of this has met a live server yet: the tests answer for one, from
the sources and the API description of Immich 3.4.3.

**What Immich reads of the file.** But for that title, nothing beside
the file is sent: the upload's form has no rating, tag or description,
since Immich takes them from the XMP the export wrote. §195 left open which fields
land; Christian Heussy ran that check (discussion 292; Immich 3.4.3,
greycard 0.15.0) on raws with sidecars and on exported JPEGs, in an
external library and uploaded through `POST /assets`, all three alike.
`xmp:Rating` is the rating, `dc:subject` the tags, `dc:description`
the description; `dc:title` and `xmp:Label` have no field there.
Keyword levels (§973) nest: with `lr:hierarchicalSubject` in the file
Immich takes the tags from it, and no flat copy of a level appears
beside them. That second run was through an external library, by
sidecar and by embedded XMP; nesting after an upload was not run
separately. So the plugin needs no tag calls, and no `tag.*`
permission on the key.

**What comes back.** Nothing, from a file sent. Under an external
library Immich writes its edits into the sidecar: it changes
`xmp:Rating` and `dc:description`, adds `tiff:ImageDescription`, and
keeps `dc:title`, `xmp:Label`, `greycard:Flag` and `dc:subject`. A
rating so changed shows after `greycard library index`. A tag added in
Immich goes to `digiKam:TagsList` alone, and by §973's rule a path
whose leaf `dc:subject` lacks, from a writer other than Adobe's, was
removed; so the tag stays in Immich. That is left as it is here.

**What a command does.** The line is split into words by greycard,
never by a shell, so a file's name is one argument whatever it holds
and nothing in it runs. Single quotes keep a word as typed; in double
quotes `\"` is a quote and `\\` a backslash; elsewhere a backslash is
a backslash, so a Windows path reads as typed. `{file}`, `{name}` and
`{folder}` become the file's path, name and folder; a line with none
of them gets the path last. The program runs with no input and, on
Windows, no console. A run that fails counts its file, with its exit
status and the last line it wrote to its error stream, and the rest
go on; a program that cannot be started stops the send. A run that has
not ended after the account's timeout (ten minutes when the field is
empty, any number of minutes typed) is ended and its file failed,
"command timed out after 10 min", so one file that hangs holds up
none of the others; the timeout is per file, since a large one may
take its time. Stop ends the run going. Check finds
the program on the `PATH` (with `PATHEXT` on Windows) or at the path
typed. What a command does with a half-sent set or a duplicate is its
own: greycard reports each file's run.

**Not yet.** Files sent as each is written, rather than once the set
is; no stacking of the export over its raw in Immich; the command
line's `greycard export` sends nothing.
