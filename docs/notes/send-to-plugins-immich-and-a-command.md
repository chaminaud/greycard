# Publish to: export plugins, Immich, Flickr, and a command (2026-12-02)

The export sheet gains a **Publish to** row: once a set's files are
written, an account sends them on. Three plugins ship: **Immich** and
**Flickr**, each into an album picked from the account's list or made
by name, and **Command**, which runs a program of the user's choice
once for each file written, so any uploader takes them (`immich
upload`, `rclone`, a script).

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
destination, a progress callback and a cancel flag; `connect`, which
lists the targets by default, also carries an authorization a step at
a time (what to keep in the account, and a page to visit). Immich,
Flickr and Command are its users, and they differ in what the window
must show (an album row and Connect, or neither and Check), so the
trait carries what the window needs to draw either, and nothing more.
It is not a layer for services not yet written: a service with a
command-line uploader is a Command account, with no code in greycard.
A service gets a plugin of its own only when, like Immich and Flickr
(#265), the window has to ask it something: here, its albums. This is not the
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
files go one at a time, streamed from the disk (a 16-bit TIFF can be
hundreds of megabytes). A file Immich already has by its content comes
back as a duplicate with its id and is still filed, so a set sent
twice duplicates nothing. A file refused is counted and the rest go
on; a server that cannot be reached (15 s to connect, five minutes for
an answer), a connection that stalls, or a key refused (401, 403)
stops the send, filing what went, rather than wait on the server once
a file. A file stopped in the middle is counted neither sent nor
failed: whether the server kept it is unknown. The files are filed into the album, or the album made with them,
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
go on; a program that cannot be started stops the send. A run that has
not ended after the account's timeout (ten minutes when the field is
empty, any number of minutes typed) is ended and its file failed,
"command timed out after 10 min", so one file that hangs holds up
none of the others; the timeout is per file, since a large one may
take its time. Stop ends the run going. Check finds
the program on the `PATH` (with `PATHEXT` on Windows) or at the path
typed. What a command does with a half-sent set or a duplicate is its
own: greycard reports each file's run.

**What a Flickr send does.** Flickr's API signs each request with
OAuth 1.0a (HMAC-SHA1, through `ring`, already in the tree for TLS;
tested against RFC 5849's own example). greycard ships no API key of
its own: a key in the source of a GPL program is anyone's, and Flickr
ties a key's use to its owner, so the user makes a non-commercial key
and its secret for themselves, typed into the account like Immich's.
Authorization is out of band (`oob`), since greycard has no page of
its own for Flickr to come back to: Connect asks for a request token,
keeps it in the account and opens Flickr's page in the browser
(`perms=write`); the page shows a code, typed into the account's Code
field; the next Connect trades both for an access token, kept in the
account beside the key and never logged, and lists the albums. The
code and the request token are taken out once used, or once refused,
so a mistyped code starts again. A token Flickr later refuses (98,
revoked) is dropped by the Connect that finds it. The sheet connects
by itself only once the account is authorized: opening the browser is
the user's to ask for. A send then mirrors Immich's: an album by name
looked up first, the files streamed one at a time to
`up.flickr.com/services/upload/` (its answer XML, a photo id or an
error code), a refusal of the authorization or a lost connection
stopping the send, and the photos filed at the end, `photosets.create`
around the first and `photosets.addPhoto` for the rest (code 3, in the
album already, no failure). Flickr keeps nothing by content, so a set
sent twice is two sets of photos; nothing in greycard pretends
otherwise.

**Not yet.** Files sent as each is written, rather than once the set
is; no stacking of the export over its raw in Immich; the command
line's `greycard export` sends nothing.
