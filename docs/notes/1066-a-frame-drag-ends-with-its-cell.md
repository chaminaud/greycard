# §1066. A frame drag ends with its cell (2026-12-26)

2026-12-26, from the backlog. A frame dragged toward a folder is held by
the cell it was pressed in, and only that cell heard the release or the
cancel that ended the drag. When a pass brought new frames in, the list
was made afresh and the cell with it: the badge stayed up, Back and
Forward were refused, and a root's folders opened under the drag stayed
open, until Esc. A view scrolled past the dragged frame did the same,
since its cell went to another row.

The list now ends the drag where it takes the cell (`cells.rs`), as Esc
does: nothing moves. The drag says which view holds it, so the strip's
scroll leaves a drag in the grid alone. What follows an end, the folders
put back and the collection's drop line taken down, now hangs on the
drag's count of cancels, for Esc and for this alike.

The drag is not carried over to the new list. The cell under the pointer
may be another frame's by then, and the press belongs to a cell that is
gone.
