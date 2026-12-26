# The Map module

The Map module shows where your frames were taken, and gives a position
to the ones that have none. This chapter covers finding your way around
the map, reading a frame's GPS details, placing frames by hand or from a
GPX track, and what goes over the network.

- [Opening it](#opening-it)
- [Your first map, step by step](#your-first-map-step-by-step)
- [What is on the screen](#what-is-on-the-screen)
- [Moving around the map](#moving-around-the-map)
- [Marks and selecting](#marks-and-selecting)
- [Listing frames by position](#listing-frames-by-position)
- [A frame's GPS details](#a-frames-gps-details)
- [The online map](#the-online-map)
- [Finding a place](#finding-a-place)
- [Placing frames by hand](#placing-frames-by-hand)
- [Placing frames from a GPX track](#placing-frames-from-a-gpx-track)
- [The timeline](#the-timeline)
- [Keys and mouse](#keys-and-mouse)
- [When something looks wrong](#when-something-looks-wrong)
- [Limits](#limits)

## Opening it

Click **Map**, the folded map in the left module strip, or press
**Ctrl+3**. **Ctrl+1** goes back to Library, and **Ctrl+2** opens
Develop.

The map takes the place of Library's grid. Everything else is
Library's: the folder or collection you have open, its filter and sort,
the filmstrip, the panels, and the selection. What you select on the map
is still selected when you go back to the grid.

## Your first map, step by step

1. Open a folder and press **Ctrl+3**. Frames that already have a
   position appear, and the map zooms to fit them.
2. To see streets and mountains under them, choose **Turn on the online
   map** (see [what it sends](#the-online-map)).
3. Choose **Not placed** above the map. The filmstrip now lists only
   the frames without a position.
4. Have a GPX track of the day? Choose **GPX track...**, pick the file,
   check the orange rings, then **Geotag *n* frames...**.
5. No track? Select frames in the filmstrip and drag them to where they
   were taken.
6. Something in the wrong place? **Ctrl+Z**.

## What is on the screen

- **The bar over the map**: the search field, the choice of frames by
  position, **GPX track...**, and the **Online map** switch.
- **The map**, with its zoom buttons at the top left. The line at its
  foot counts the frames that have a position, such as "8 of 18 frames
  on the map".
- **The timeline**, under the map, once a frame's capture time or a
  track is known.
- **The filmstrip**, to choose frames and to drag them from.
- **METADATA**, at the right, with the selected frame's GPS details. It
  opens the first time you come to the map, unless you have already
  opened or closed Library's right panel yourself. **I** opens and
  closes it.

## Moving around the map

- **Drag** to move the map.
- **Turn the wheel** to zoom at the pointer, or use **+** and **−** at
  the top left. A double-click also zooms in, and leaves a pin there.
- The button under them, **Show every frame**, fits every mark in view.

When you open another folder, the map fits its frames until you move the
map yourself. After that it stays where you put it, and moves only to
bring a newly selected frame into view.

## Marks and selecting

| On the map | What it is |
|---|---|
| Dark dot, white ring | A frame that has a position |
| Dark mark with a number | Several frames close together; zoom in to part them |
| Blue mark | Selected, every frame of it |
| Light blue mark | Some of its frames are selected |
| Orange ring | Where the GPX track would put a frame that has no position |
| Red line | The GPX track |
| Red dot, white ring | Where the track was at the time under the pointer, on the timeline |
| Red pin | The place you clicked or searched for |

**Click** a mark to select its frames. **Ctrl+click** (or
**Shift+click**) adds them to the selection, or takes them out when they
are all in it already.

## Listing frames by position

The choice over the map says which frames are listed:

- **All**: every frame.
- **On the map**: only those that have a position.
- **Not placed**: only those that have none. A frame leaves this list as
  soon as you place it, so what is left is what is still to do.

It works along with the rest of [the filter](library.md#the-filter), and
it stays on when you leave the map. Library's **Attribute** section then
shows it with an **×**, which turns it off; clearing the filter does
too. A saved filter does not keep it.

## A frame's GPS details

With one frame selected, **METADATA** lists all that is known under
**GPS**, below Country. Only the lines the frame has are shown. It is
there in Library and Develop too.

| Line | What it says |
|---|---|
| Latitude, Longitude | In degrees, with N or S, and E or W |
| Altitude | In meters above the sea |
| Source | Where the position comes from: set in greycard, the frame's `.xmp`, or the camera |
| Camera's position | What the camera wrote, when another position stands over it |
| GPS time | The date and time of the fix, in UTC |
| Direction | The way the camera was pointing |
| Course, Speed | The way you were moving, and how fast |
| Accuracy | How far off the position may be |
| Dilution (DOP) | How good the satellites' spread was; the lower the better |
| Satellites | What the camera wrote of the satellites, usually how many |
| Fix | 2D, 3D with an altitude, or No fix |
| Differential | Whether a ground station corrected the fix |
| Method, Area, Datum | How the position was found, the area's name, and the reference the degrees are in |
| Destination, its bearing and distance | The place aimed at, when a device recorded one |

A frame's position is the one set in greycard, or else the one in its
`.xmp`, or else its camera's. After **Clear position** the section says
that the position is cleared, and left out of exports.

With several frames selected there is one line, **Position**: the
position they share, or **Mixed**.

To copy a position from one frame to others, or to clear it, use the
frame menu: right-click a frame in the filmstrip. See
[Geotag from a GPX track](culling.md#geotag-from-a-gpx-track).

## The online map

greycard uses no network for the map until you turn on **Online map**.
Your choice is kept for the next time.

| | Off | On |
|---|---|---|
| Marks, selecting, and the pin | Yes | Yes |
| Placing frames, GPX tracks, the timeline | Yes | Yes |
| Going to typed coordinates | Yes | Yes |
| Streets, paths, and relief under the marks | No | Yes |
| Searching for a place by name | No | Yes |
| Place names and altitudes for the pin | No | Yes |

**What is sent.** The map's pictures, the search, and the place names
come from openstreetmap.org, which gets the areas you look at, the words
you search for, and the pin's coordinates. Altitudes come from
opentopodata.org, which gets the pin's coordinates. As with any website,
both see your internet address, and greycard's name and version. Your
pictures, their file names, and their other metadata are never sent.

If where you take pictures is private, remember that looking at an area
tells the server which area it is. Leave the switch off to place frames
without telling anyone.

**What is kept.** The map's pictures are saved in greycard's cache folder
(`~/.cache/greycard/map` on Linux) and used again for a week before
they are asked for again. Without a connection, an area you have seen
before still shows from there.

## Finding a place

Type in the field over the map and press **Enter**.

- **Coordinates**, latitude first, such as `45.93, 6.87`. South and west
  are negative: `-33.86, 151.21`. This works with the online map off.
- **A name**, such as a town, a lake, or a street, with the online map
  on. Up to six places are listed: click one to go there.

Either way the map goes to the place and leaves a pin on it, ready to
place frames. **Esc** in the field clears it.

## Placing frames by hand

### With a pin

1. Click the map, or search for the place. A pin marks it, and a card
   shows its coordinates.
2. Select the frames in the filmstrip. **Ctrl+click** and
   **Shift+click** select several.
3. Choose **Place *n* frames here** on the card.

The pin stays, so you can select more frames and place them there too.
**Esc**, or the card's **×**, takes it off.

### By dragging

Drag a frame from the filmstrip onto the map. If it is part of the
selection, the whole selection goes with it. The label at the pointer
says how many frames will be placed. **Esc** during the drag cancels it.

### What is written

- **The position**, over whatever position the frame had. The camera's
  own stays in the original file, and shows as **Camera's position**.
- **The altitude** of the ground there, with the online map on.
- **The city, state, and country**, with the online map on and **Fill in
  the city and country** on. They replace what the frame's fields said.
  Turn it off on the pin's card to keep your own words.

If the place's name is still being looked up, the frames are placed as
soon as it arrives, or without it if it does not come. **Ctrl+Z** takes
back the position, the altitude, and the words in one step.

Your original files are not changed. The position is kept with the
frame's edits, goes into its `.xmp` with **Write XMP sidecars** on, and
into exports unless the export's **Metadata** is **None**.

## Placing frames from a GPX track

A GPX file is the route a GPS logger, a watch, or a phone recorded.
greycard compares the time of each frame with the time of each point.

1. Choose **GPX track...** and pick one file or several. The route is
   drawn in red, and the map goes to it.
2. Look at the orange rings. Each is a frame that has no position yet,
   where the track would put it. The card says how many would land on
   the track. **Nothing is written yet.**
3. Choose **Geotag *n* frames...**. The
   [Geotag from GPX](culling.md#geotag-from-a-gpx-track) menu opens over
   the frames without a position, with the track already chosen.
4. Check the camera's time zone and the clock correction, then confirm.
   Ctrl+Z takes the whole run back.

The rings assume the camera's clock was on this computer's time zone,
with no correction, and a point within five minutes. If your camera was
set to another zone, the rings are wrong or missing: set the right zone
in the menu, which shows what each frame will do before you confirm.

The card's **×** takes the track off the map. The frames placed from it
keep their positions.

## The timeline

The timeline, under the map, puts the track and the frames on one line of
time, on this computer's clock. It shows at a glance whether they match.

**Track** is red wherever the logger was recording, with the altitude
drawn above. A gap is a pause in the recording.

**Frames** has a mark for each frame at the time it was taken, or one
with a number for several taken close together:

| Mark | The frame |
|---|---|
| White ring | Is on the map |
| Orange ring | Has no position; the track would place it |
| Grey ring | Has no position, and no point of the track is near enough in time |
| Filled blue | Is selected |

What you can do there:

- **Rest the pointer** on it to read the time, the altitude, and the
  frame's name. A red dot shows on the map where the track was then.
- **Click a frame's mark** to select it, and **Ctrl+click** to add it to
  the selection.
- **Click elsewhere** along the track to center the map on where you
  were at that time.
- **Turn the wheel** to zoom in or out in time, around the pointer.
- **Drag** to move to an earlier or later time.
- **Show the whole timeline**, the button at the right, brings it all
  back.

If the frames were taken long before or after the track, the timeline
shows the track alone. Zoom out to find them.

### Spotting a camera clock that was off

If your frames all sit before or after the track, the camera's clock was
wrong or in another time zone. The distance between them is the
correction you need: whole hours usually mean a time zone, a few minutes
a clock that drifted. Enter it in the Geotag from GPX menu.

A small error is harder to see, because the frames still land on the
track, only at the wrong point. Check one frame whose place you
recognize before you confirm.

## Keys and mouse

| Key or gesture | Does |
|---|---|
| Ctrl+3 | Opens the Map module |
| G, or Ctrl+1 | Back to Library's grid |
| E | Opens the selected frame in the Loupe |
| I | Shows or hides METADATA |
| Left and right arrows | The frame before or after |
| Ctrl+Z | Takes back the last placing |
| Esc | Closes the search results, then takes off the pin |
| Click a mark | Selects its frames |
| Ctrl+click a mark | Adds them to the selection, or takes them out |
| Click the map | Drops a pin |
| Double-click the map | Zooms in, and drops a pin |
| Drag the map | Moves it |
| Wheel | Zooms the map, or the timeline under the pointer |

## When something looks wrong

**The map is an empty grid.** The online map is off, or there is no
connection and the area was not seen before. The marks and placing still
work.

**No frame is on the map.** None of the frames listed has a position.
Check that the choice over the map is **All**, that no filter hides
frames, and that your camera records GPS at all: many do so only when
paired with a phone.

**"Reading positions..." stays a while.** greycard is reading the
frames' `.xmp` files. On a network drive this takes longer; you can go on
working.

**A track shows no orange rings.** Every frame already has a position,
or none was taken near the track's time. The timeline shows which: white
rings are placed, and grey ones are out of reach.

**The frames are on the track, but at the wrong spots.** The time zone or
the clock is off. Undo with Ctrl+Z, and see
[Spotting a camera clock that was off](#spotting-a-camera-clock-that-was-off).

**A frame has no mark on the timeline.** greycard does not know when it
was taken.

**The search says the place search did not answer.** The connection or
the service failed. Type coordinates instead, or try again later.

**There is no city, or no altitude.** The service had nothing for that
place, or did not answer. The position is written all the same; click the
map again to ask again.

## Limits

- The track stays only until you close greycard. The positions you have
  written stay.
- The rings on the map always use the settings the Geotag menu opens
  with. A zone or correction you try in the menu shows in the menu, not on
  the map.
- The map has one look, OpenStreetMap's, and no satellite view.
- Areas cannot be downloaded ahead of a trip; only those you have looked
  at are kept.
- A mark cannot be dragged to a new place. Click it to select its
  frames, then drag them there from the filmstrip, or use a pin.
