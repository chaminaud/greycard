# §1055. The curve's dropper put down on leaving Curves (2026-12-26)

2026-12-25. Issue 938: the curve's Pick taken up, a tone clicked, then
Detail or Color used, and the next click on the picture still added a
point. A tab without the button put the dropper down (issue 363), but
Detail and Color are on the same tab.

The other droppers go down with their pick. The curve's stays in hand,
as a curve takes several points, so it needs its own way out. It now
goes down as the grading wheels do (§546): the panel's edit is kept as
the dropper is taken up, with the curves left out, the global look's
and every mask's (`without_curves`), and compared at each
`schedule_save`. Folding CURVES puts it down as well, since its button
goes too, and so does the header's reset of another section, which
puts an edit on the panel and never comes to `schedule_save`.

One thing differs from the wheels. An edit put on the panel
(`show_edit`: an undo, another frame) puts a wheel down, but leaves the
dropper, as before: a point picked wrong is undone and picked again.
The edit kept is taken anew there, so what the undo moved does not
count as another section's.
