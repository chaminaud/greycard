# §1061. A stroke ends with its frame (2026-12-26)

2026-12-25. The backlog, from §1012's review: an arrow key pressed in
the middle of a Heal stroke opened the next frame with the stroke still
live, and its points went into that frame's repair.

A stroke in progress is kept by its patch's place in the edit
(`patch_stroke`), and nothing cleared it at an open. So the next move
of the pointer added its points to whatever repair the next frame had
at that place. The tests found two more of the kind:

- A repair dragged by its handle is kept as it was when grabbed
  (`patch_drag`), and each move writes it back at the chosen place: on
  the next frame, the last frame's repair took the place of that
  frame's own.
- A Fill's stroke grew the last one waiting on the next frame.

All three now end when another frame opens (`retouch::drags_dropped`),
in `open_frame` and in `pick_pending`, where the sidecar is still being
read, as a turn by a drag already did. A shape's handle goes with them,
though an open leaves no mask chosen for it to move.

We keep the stroke on the frame it was drawn on, as far as it got, as a
brush stroke on a mask is kept, rather than drop it as Esc does: the
user moved on and did not cancel. The arrow keys still step mid-stroke;
stopping them there is another choice, not made here.
