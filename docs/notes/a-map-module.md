# A Map module

A prototype to judge the use of, not a settled feature: what a map in
the grid's place does for placing frames, and whether it earns a third module.

**It is Library, with a map.** The map covers the grid and nothing
else changes: the same list, filter, filmstrip, panels, and keys. The first
try had the grid beside it, as taggpx does; the thumbnails took half the
map and said what the filmstrip says already.
So the window's `workspace` stays `library`, and a second property,
`module`, says what the strip lights and what Back and Forward record. A
workspace of its own would have needed its own folds, its own strip, and
an answer at each of the thirty places that ask which workspace is up, for
the same behavior.

**One idea of a position.** The map draws what `panel::position::shown`
says, and writes through `set_meta_each`, as the Geotag from GPX menu does.
Frames placed wait for the pin's address while it is being asked for, so
that the position, the altitude, and the place's words are one step to
undo.

**Off the network until asked.** The README says greycard asks first, and
tiles tell a server where the user is looking. The switch is on the map,
off by default, beside a sentence that names both services. Without it the
marks, the pin, the track, and typed coordinates all work. OpenStreetMap's
usage policy sets the rest: a User-Agent that names the program, two
requests at a time, no tile fetched ahead of being looked at, a cache of a
week, and the credit on the map. Nominatim allows a request a second and
no search as one types, so a search goes out on Enter. The volunteers'
tile server is meant for modest use; a release with many users should ask
whether it is still the right one.

**A track proposes, the menu disposes.** The rings show the plan the
Geotag menu opens with. Writing from the map would have needed the zone,
the correction, and the tolerance there too, a second copy of that menu.

**A timeline under the map.** A track places frames by time, so a wrong
clock shows as time and not as place: the rings on the map are missing,
and nothing says why. On one axis with the track, the frames stand beside
it by just the correction they need. It shows both whole, but the track
alone when frames of another month would squeeze it to nothing.

**The arithmetic is apart.** `map.rs` holds the projection, the view, and
the gathering of marks, and `timeline.rs` the axis, with no window in them; `map_tiles.rs` and
`places.rs` hold the requests. The marks are gathered by zoom and not by
what is in sight, so a drag never regathers them.

The pin and the services follow taggpx (Hervé Chaminaud,
LGPL-3.0-or-later).

**All of the GPS in METADATA.** The index keeps a position alone, so the
rest of a camera's GPS directory is read from the head of the one frame
chosen, off the window's thread, once the selection rests.

Not decided: whether the filter by position belongs in a saved filter,
which leaves it out now; and whether the city and country should be
written over words a frame already has.
