# §1045. A title naming token (2026-12-24)

*2026-12-24*

Asked for in [discussion 147](https://github.com/jessolmstead/greycard/discussions/147#discussioncomment-19978631):
an export named like `{date}_{title}`. The open question was what the
token is for a frame with no title. This is a proposal.

## The token

`{title}` is the frame's title from its sidecar, as METADATA shows it,
in an export's Name alone. An import has no sidecar to read one from,
so there it stays an unknown token. A title is text: a `/` in it is
written `_`, not made a folder, and it is made safe as any name is. The
window uses the sidecar the export's words come from, so the name and
the title written into the file agree; `greycard export` uses the one
it read for the edit.

A name is cut at 200 bytes, which a title can fill by itself. The title
is cut first, between characters, to leave room for the rest of the
pattern: cutting the name at its end would lose the `{seq}` or `{name}`
that tells frames apart.

## No title

The original file name takes a missing title's place, as `{name}` would
write it: `{title}` is `IMG_0001` and `{date}_{title}` is
`2026-10-31_IMG_0001`. A title that is blank, or only dots, counts as
none. The pattern is not refused for it, so the line under Name is not
in yellow.

Leaving the token empty was considered, with `_ARW`, from the file's
extension, where nothing else named the file. Every untitled frame then
asks for the same name. The queue numbers them within a set, but the
numbering starts again with the next set, so a second export into the
same folder under Overwrite would replace the first one's files. The
file's own name tells untitled frames apart across exports.

## What to weigh

A pattern with both tokens has the name twice for an untitled frame:
`{title}-{name}` is `IMG_0001-IMG_0001`. Dropping the title there would
avoid it, at the cost of a second rule for the same token.

Frames that share a title still share a name. They are numbered within
a set, `Dusk.jpg`, `Dusk-1.jpg`, and across sets the policy for files
already there decides, as for any pattern without `{name}`.
