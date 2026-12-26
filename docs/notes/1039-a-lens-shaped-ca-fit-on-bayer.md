# §1039. A lens-shaped CA fit on Bayer (2026-12-24)

*2026-12-24*

RawTherapee's lateral CA correction, which ours is a port of, asks each
112-pixel tile for the shift that best lines red and blue up with green,
then fits a polynomial of sixteen terms to the answers, each color and
direction on its own. Nothing holds that to what a lens can do.

A smooth, colored sky breaks it. Its tiles have little gradient to
measure, and what they have is the sky's own color changing, so they
vote shifts of pixels that no lens made. On a frame half of such sky the
polynomial followed them to the 3.99 px limit and drew green and red
fringes along the ridge. Defringe takes the color off such an edge, but
the displaced channel stays as an outline.

## The fit

A lens's shift has one form: a translation, and a magnification that
grows toward the corners. X-Trans has fitted that since process 9
(§925): four coefficients a color, the tiles that miss it weighted away.
§925 left Bayer for when there were frames to measure it on. We now fit
Bayer the same way. RawTherapee's gate still decides whether there is a
shift to correct.

Tiles are weighted by their gradient, so a few can carry the fit. On an
unaberrated test frame whose edges are one pixel sharp, which the color
pattern misreads by a quarter of a pixel, two tiles of twelve give the
lens a false 0.27 px of red. Softened by a pixel, as a lens leaves an
edge, the same frame gives 0.05. We tried two cures and kept neither:

- Reading each tile's 3x3 median brings the sharp frame to 0.08 px, but
  on the raws below the mean offset goes from 0.278 to 0.281 px, one
  frame ends 0.05 px worse than before process 18, and none gains.
- Capping the weights moves the raws' shifts by up to 1.4 px and makes
  six frames from one camera agree less.

## Where no lens fits

We correct nothing. X-Trans falls back to the polynomial there, but the
votes that refuse a lens are the ones the polynomial follows furthest.
Aberration left alone is a fault of the lens; a wrong shift is a fault
of ours. When the first pass fits and the second is refused, the first
pass's correction stays, and so does its color guard, which was skipped
before.

## Measured

How far red's and blue's edges sit from green's, on average, over 29
Bayer raws of our own:

| | mean offset |
|---|---|
| no correction | 0.341 px |
| the polynomial | 0.290 px |
| the lens | 0.278 px |

Seven frames improve by over 0.02 px and none worsens by as much. On the
frame that showed the fault, red's median offset goes from 0.73 to
0.17 px, where no correction also leaves 0.17: there was little to
correct, and the damage was ours. The bench loses 0.05 dB on Kodak and
0.02 on McMaster, whose small pictures give the fit a few dozen tiles.
The fit adds about 3.5 ms to a 45 MP develop.

An aberration that is strong and not a cubic can lose the extreme
corners: with clean votes the reweighting drops their tiles, and the
shift is held short of them. In the harshest synthetic case, 6 px at the
corner and past the correction's limit, this fit leaves
red's corner error at half of the uncorrected one, where the polynomial
leaves a quarter.

## The process

Every Bayer edit with measured aberration renders differently, so this is
process 18, with the edited pictures' recipes at 0x801b and 0x801c, as at
9: the CA is before the masks' tap, so a learned mask's raster keeps its
key. As always before 1.0, no older rendering is kept.

The GPU takes the same fit from the same function, so its shader is
unchanged.
