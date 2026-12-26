# §1058. A wheel's name closes the number typed (2026-12-26)

2026-12-25, issue 974. With a number open in Color Grading's Hue or
Strength, a click on another wheel's name put that wheel on the sliders
and left the field open on the last one's number. The field no longer
matched its slider, and Enter wrote the last wheel's number to the wheel
just chosen, an arrow the same number and a step.

The name takes no focus, so the field did not hear that it was left. It
now calls `Typing.close-all`, as the mixer's swatches, the tabs, and a
click in a wheel already do. What was typed and not entered is dropped,
as elsewhere, and what an arrow had set stays on its wheel. A slider
that holds the keys lets go of them too, as at a swatch.
