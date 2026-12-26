# §1056. An icon's tip clear of the pointer (2026-12-26)

2026-12-25. Issue 923: the word over an icon came up 2 px under it, at
its left edge, which is where the pointer's arrow hangs when it rests
on the icon, so the arrow covered the first letters.

A `TipArea`'s tip now goes 22 px under the pointer, or 2 px under the
control where that is lower (`Tips.pointer-hangs`, `Tips.show-or-over`).
The arrow is some 20 px tall at the usual size on the three systems,
and nothing tells us the size a user has set, so a pointer made larger
can still reach the tip.

We kept it below rather than beside the icon, which the report asked
for: beside it, the word would cover the next icon in a row.

The top bar's names come up on a card of their own (`StripCard`), 8 px
under the icon: clear with the pointer at the icon's middle, but not
near its lower edge. The card takes the same 22 px, from where the
pointer came to rest. The side strips' cards, beside their icons, are
as they were.

At the window's foot the window pushes a tip up to keep it whole, back
under the pointer. An icon's tip with no room below goes over the icon
instead, where the arrow never hangs.

The tips on names cut short (`NameTip`) are as they were: they lie
along a whole row, and the pointer covers little of them.
