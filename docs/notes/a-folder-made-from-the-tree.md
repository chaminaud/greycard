# A folder made from the tree

A folder's row in FOLDERS has a menu on a right-click (Cmd+click
too, with that setting on), the one that offers Make local
previews.... Its entry **New folder...**, after that one, asks a
name on the collection sheet's card and makes the folder inside the
row's folder. Under an offline root the entry is greyed, and asked
all the same it puts up no sheet: nothing is made on a drive that is
not there. Under an archive root it is greyed too: frames cannot be
moved into an archive, so the folder would stay empty.

**What is made.** One folder, with `create_dir`, never
`create_dir_all`: a parent gone since the tree was built is an
error, not a path rebuilt. The name is trimmed and refused when it
is empty, `.` or `..`, holds a slash, a backslash, or a colon (on
Windows `D:new` joined to a path is one on another drive), or names
anything already there, link included. The sheet checks it as it is
typed, and its Create button stays grey while the name will not do.
A refusal from the disk (permissions, a read-only share) is shown on
the sheet, which stays up.

**Why it stays in the tree.** The tree is the index's (its
rows, `tree::build` over `folder_counts_under_canonical`), so it
holds only folders with frames in or under them. A new folder is
empty, and would not show until a frame was moved into it, which is
what it was made for: a drag onto its row. So the folders made from
the tree are kept apart, `Tree::made`, and handed to each build of
their root's tree with a count of 0, where `build` makes their node
as it makes any folder's. They are written to the settings
(`made_folders`), so a folder left empty is still there after a
restart.

**When it is let go.** After each build of a root's tree, a made
folder under that root is dropped from the list when its node counts
a frame (the index shows it of its own accord now), or when it has
no node (the build found it gone from the disk). The disk is asked
only on the build's own thread: whether the root answers, and then one
`is_dir` a made folder. Under a root that does not answer, all of them
stay in the tree and none is forgotten.
