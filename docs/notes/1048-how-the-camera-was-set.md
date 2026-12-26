# §1048. How the camera was set, on the Info card (2026-12-24)

*2026-12-24*

## The settings on top of the style

Info's card names a frame's picture style or film simulation (issue 616).
On a Fujifilm raw the simulation is only the start of the camera's look:
the card now has a line under it for what was set on top, "DR400, Color
+2, Chrome Strong, Highlight -2, WB R+2 B-5".

The camera match already reads most of these, for the name of a recipe's
group (`CameraStyle::recipe`), but a recipe is there only at DR100, since
a higher range bends the tone, and is none at all when one value is not
known. A line to read has neither limit, so it is a value of its own,
`CameraStyle::settings`: at any dynamic range, neutral settings left out,
and a value we do not know left out with the rest still said. The words
and their order are the recipe's. It adds three things a recipe does not
have:

- The dynamic range above 100%, chosen by hand or by the camera's Auto.
  D-Range Priority is in the style's name already.
- The grain, its roughness and size.
- The white balance shift, red then blue. The file keeps the menu's steps
  times 20, so R+2 B-5 is 40 and -100; a value that is not whole steps
  within the menu's nine is left out.

Checked against a separate read of the tags in about 1,900 X-T5 raws:
every frame's dynamic range agreed, and the recipes their owner had set
read back as they were set.

On the card a setting is kept whole where the line wraps. Sharpness,
noise reduction, Clarity, and other makers' settings are left out.

## The rest of the EXIF

The Info card said a frame's focal length, aperture, shutter, and ISO,
and not the rest of what other editors show from EXIF. It now says:

- **The exposure mode, the metering, and the white balance**, on a line
  of their own: "Aperture priority · Pattern metering · -0.7 EV ·
  Daylight white balance". A white balance set by hand is named by
  EXIF's `LightSource` where the camera wrote one, else "Manual".
- **The exposure compensation**, on that line after the metering it
  corrects, in tenths as a camera shows it. Zero is left out. It was
  first at the end of the exposure line; that line, and the tooltip over
  a picture that repeats it (§842), keep to the focal length, aperture,
  shutter, and ISO.
- **A flash that fired**, on the same line. One that did not is not said:
  it would be on nearly every frame.

A value the file leaves out, or one the EXIF tables do not name, says
nothing. The 35 mm equivalent, the focus distance, and the firmware are
left out, and none of this is in the tooltip.

Checked on 58 sample raws from raw.pixls.us as well, of 14 makers, from
the Olympus E-10 to the Sony ILCE-7M5: each value is the one exiv2's
listing of the file has.
The white balance shift is in the same steps on every Fujifilm body there
that has one (GFX 50R, X-M5, X20, XQ1).

## In the index

The library index holds all of it, so the grid and the Loupe have it
without opening a file: the Fujifilm line as it reads
(`files.style_settings`), the compensation in stops, and the tags' own
numbers (`raw::Taking`), which the window puts in words so they are
translated as the rest of it is. Schema 41 adds the columns and reads
every file's EXIF and every RAF's maker note again, once.
