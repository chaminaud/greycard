# The export sheet's sections fold

The export sheet has four sections under headings: Picture, File,
Name and path, and Watermark and border. Each heading now folds its
section: a chevron before its words, and a click on either puts the
rows away or shows them again (`FoldHeading`, the sheet's `Heading`
with the `Fold`'s chevron). A folded section's rows are not built
(`if`), so its controls leave the Tab order and the screen reader's
walk with it.

**One at a time, or free.** A switch at the top of the sheet, beside
its title, makes opening one section fold the others, as Settings >
Interface's One section open at a time does for the develop panel.
It is the sheet's own switch, not that one: the panel and the sheet
are read in different ways, and one may want the panel tidy and the
sheet whole. Turned on with several sections open, the first open
stays and the rest fold; a section's heading still folds the open
one, leaving none. Turned off, the sections stay as they are.

**Kept.** The sections folded, by name (`export_folded`), and the
switch (`export_one_section`) are written to the settings as they
change, and shown again at the next start. A new sheet opens with
every section open and the switch off, as before.
