# §1043. The Light sliders' guide at an edge (2026-12-24)

*2026-12-24*


Highlights, Midtones, and Shadows take their gain from the guide plane
(§85): the picture's log luminance in cells, 1024 at most on the long
edge, smoothed by a guided filter. On a tester's Nikon raw, Highlights
down left the last few pixels of sky along a dark ridge lighter than the
sky above them, by up to 0.32 stops. Shadows up did the same.

## Two causes

- **The read.** The shader and the finish read the plane between cells.
  A cell is 6 pixels across at 24 MP, and one the ridge cuts averages
  rock and sky, so the sky beside it read as part rock. This was the
  band one sees.
- **The filter.** A window half over a five-stop edge kept a quarter of
  the other side, and windows nearly all rock pulled the sky's reading
  down with them: a skirt of 0.05 stops, some 60 pixels wide.

## What we changed

**A pixel is placed by its own luminance.** Over the three by three
cells about it we fit a line from the cells' own values to the plane's
and read the line at the pixel's, as He and Sun's fast guided filter
(2015) brings a small plane up to size. The slope is held to 0..1: the
region never moves faster than the pixel, so the shifts cannot turn an
edge back. Where the cells are one level it is their mean, which is
what the plane was for.

**In fine structure the line lets go.** Twigs against a sky are an edge
at every pixel, and our first cut gave twig and gap a gain each. At
Highlights −1 and Shadows +1.4 it brought two-pixel twigs up to a stop
closer to the sky behind them, where the plane before had brought them
0.2, and leaves came out flat and milky. What tells a thicket from a
ridge is whether anything near is even. Each cell carries the variance
of the 30 pixels about it, and the harmonic mean of that over the cells
within four follows the least of them: small beside a ridge, whose sky a
little way up is plain, and large in a thicket. It raises the line's
regularizer, so twig and gap are read as one region again.

**The filter's knee is steeper.** A window's slope is `v² / (v² + eps²)`
where it was `v / (v + eps)`, with epsilon 1.4 for 2, and a window counts
by how well its line fits. A half-covered window keeps a twentieth of
the other side, and rock and water keep their texture's contrast within
4%. The learned masks' filter is as it was.

**A film's print brings its own cells.** The regions stay the scene's
(§85's reason holds), but the finish is handed the print, so a pixel is
placed among the print's cells.

A bilateral plane and joint-bilateral reads did as well on the ridge. We
kept neither: across an edge out of focus they pick a side, and draw a
line of up to a stop down its middle.

## Measured

The sky's change under the sliders on that raw, in stops, by distance
from the ridge. It should be one number.

| | 1 px | 2 px | 4 px | 10 px | 80 px |
|---|---|---|---|---|---|
| Highlights −2, before | −0.81 | −0.91 | −1.02 | −1.07 | −1.13 |
| after | −1.13 | −1.13 | −1.13 | −1.13 | −1.13 |
| Highlights −1.03, Shadows +1.38, before | −0.18 | −0.24 | −0.28 | −0.30 | −0.32 |
| after | −0.35 | −0.32 | −0.32 | −0.32 | −0.32 |
| Highlights −2 on a film, before | −0.55 | −0.65 | −0.76 | −0.80 | −0.83 |
| after | −0.80 | −0.82 | −0.83 | −0.84 | −0.83 |
| Highlights −2 with Dehaze +50, before | −0.86 | −0.96 | −1.08 | −1.13 | −1.18 |
| after | −1.12 | −1.14 | −1.16 | −1.19 | −1.18 |

A mask's Highlights reads the same plane and moves the same way. A
merge's sky three stops over white, on a drawn ridge, takes one gain to
within 0.03 stops, where it took 0.12.

Contrast inside foliage against a sky, on three of our own frames at
Highlights −1 and Shadows +1.4: the spread of the log luminance about
its mean over 21 pixels, against the plane before.

| | leaves | spruce | bamboo |
|---|---|---|---|
| the line alone | −16 to −17% | −18 to −22% | −18 to −24% |
| after | −4 to −11% | −8 to −9% | −5 to −7% |

At Highlights −2 alone it is within 4%. The two-pixel twigs come 0.21 to
0.25 stops closer where a third to a half of the sky is covered, against
0.17 and 0.19 before. Branches well out of focus change by nothing.

The gain at the edge no longer depends on the picture's size. On a
drawn 24 MP ridge the first pixel of sky takes −0.42 stops at full size
and reduced by 2, 3, and 4, and −0.40 by 6; it took from −0.02 to −0.29.
The shader at fit and at one to one shows the same.

## What stays

- Along a strong edge, for about 9 pixels each side, a pixel's own noise
  now moves its gain a little. Rock at Shadows +2 keeps two thirds of its
  noise there, at −2 it has up to 1.4 times as much, and sky at
  Highlights −2 has 1.25 times.
- Where a cell is one pixel, in pictures up to 1024 on the long edge,
  nothing averages the noise before the plane. Noise of half a stop comes
  out within 3% of what went in; before, the sliders moved it by 10%.
- The outermost 12 pixels or so of a tree against open sky are still
  read as a ridge's, the sky beside them being even. Drawn two-pixel
  twigs over half the sky come 0.94 stops closer to it in the first 6
  pixels and 0.46 in the next 6, against 0.25 inside; the plane before
  took 0.13 to 0.20. The outer twigs look a little lighter.
- Real foliage loses 4 to 11% of its contrast against the plane before.
  Drawn branches, bars, and railings 10 to 40 pixels wide lose 10 to 14%
  of theirs: a fence with a bar every 48 pixels comes 1.49 stops closer
  to its sky, where it came 0.80.
- When the sky's own noise passes about 35% a pixel, at a very high ISO,
  nothing beside the ridge reads as even and part of the light band
  returns, never worse than before.
- Dehaze runs after the plane is made, so a pixel no longer quite
  matches its cells: 0.05 stops at the edge, 0.02 at 4 pixels.
- On a print the slope would have to pass one where the paper
  compresses the edge: 0.05 stops are left at the first pixel.
- A sky whose levels sit on the steepest part of Highlights' ramp still
  darkens by about 0.2 stops toward a ridge, over some hundreds of
  pixels. The plane before did too.

## Cost

The shader loads ten texels where it loaded four, and none when the
three sliders are at zero. On a software rasterizer a frame of a drag at
2560x1600 takes 63 ms for 60 at fit, and 40 for 36 at one to one. A CPU
export's finish takes up to 20 ms more in 300 at 24 MP. The plane takes
3 ms more to make, and a film's print under 15 ms for its cells.

## The process

Every edit with one of the three sliders set renders differently, and
one with Whites a little, whose range comes from the plane. It shares
process 18 with the CA fit (§1039), unreleased when this landed; the
finish is past the masks' tap, so the edited pictures' recipes go to
0x801d and 0x801e and a learned mask's raster keeps its key.
