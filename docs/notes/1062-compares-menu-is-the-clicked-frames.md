# §1062. Compare's menu is the clicked frame's (2026-12-26)

2026-12-25. The backlog, from a review: a right-click on Compare's
pinned picture acted on the frame beside it. The view asked for the
frame menu with no row, which means the open frame, so Export, Edit in,
Reset, and a rating all went to a frame that was not clicked. It was
the same for any tile but the open one's, pinned or not.

The view now asks which tile the point is on (`compare-row-at`), by the
same lookup as a left click there, and hands its row to the menu. From
there the rule is the filmstrip's (`selection::right_click`):

- A frame outside the set opens first, as a click on it does. The tiles
  stay where they are.
- A frame in the set leaves the set and the open frame alone. A rating
  is the whole set's, and Copy, Reveal, and Edit in are the clicked
  frame's.

Between the tiles, and with one picture up, the menu is still the open
frame's.
