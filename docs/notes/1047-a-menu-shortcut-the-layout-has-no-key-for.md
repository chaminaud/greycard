# §1047. A menu shortcut the layout has no key for (2026-12-24)

*2026-12-24*

Greycard closed by itself on Windows as its window came back from
minimized (issue 930). The log ends in a panic in muda, which draws the
native menu: "insertion index (is 17) should be <= len (is 14)".

**Why.** The menu's shortcuts go when the window loses the keys and come
back with them (§993), and Slint builds each item whose shortcut changed
again: it takes the old one out and puts the new one in at its place.
muda looks the shortcut's key up in the active keyboard layout
(`VkKeyScanW`). Where the layout has no such character it returns an
error and leaves the item out. Slint's `update_menu_branch` drops that
error, so its tree has an item the menu does not, and a later item goes
in past the end.

The numbers fit a layout with no Latin letters and no apostrophe, such
as the Russian one. The Edit menu has 18 items. Undo, Redo, Select all,
and New version (`Ctrl+'`) are refused, which leaves 14, and Settings
(`Ctrl+,`) then goes in at 17. A small program that puts the same
shortcuts on 18 items of a muda menu, as Slint does, panics with the
log's own message at the log's own line under Wine with a Russian
keyboard, and keeps all 18 with the check below. greycard itself was not
run on Windows, and the report does not name its layout.

**What changes.** `keys::layout` asks Windows the same question first. A
shortcut it would refuse is left out of the menu, and the item stays
without one. The Windows key is refused on every layout, so a chord
rebound onto it is left out too. The keys themselves are as before: the
window's own handler has the chords the menu does not.

A layout changed while the window has the keys is noticed on the
window's next event, before Slint has it, and the shortcuts are asked
for again.

**What stays.** A rebuild from a timer, between the change of layout and
the window's next event, would still use the old shortcuts. The error
Slint drops is Slint's to mend: its master still does (2026-12-24). Once
it does not, a refused shortcut costs no item, and this is only for the
menu to show what works.
