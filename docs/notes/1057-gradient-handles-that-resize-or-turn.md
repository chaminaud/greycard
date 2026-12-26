# §1057. Gradient handles that resize or turn (2026-12-26)

A radial's square handles, at the ends of its axes, both resized the ellipse and turned it to face the pointer ([mask handles](029-mask-handles.md)). Resizing by hand almost always tilted it a little too. Since then the ellipse has had round turn handles of its own, so the square ones now only resize. The pointer is projected onto the handle's own axis to set that radius, and only the round handles turn the ellipse.

The turn handles, four on a radial and one on a linear, sit 24 logical pixels past their axis ends at any size or zoom. They were placed in mask units (a multiple of the radius on a radial, a clamped share of the length on a linear), which put them on top of the square handles of a small ellipse and far out on a large one. A turn uses only the pointer's direction from the center, so where the handle sits along that direction does not change what it does. They are placed directly in view pixels along the axis's direction on the view, so a strong keystone cannot stretch the gap or throw a handle past the horizon.

The outline and handles also show while a Linear or Radial is dragged out, not only after the release. Esc before the release takes the shape back, as a press with no drag does.
