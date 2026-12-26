# §1042. Amounts for the film's halation and grain (2026-12-24)

*2026-12-24*

The FILM section had Halation and Grain as two switches, all or
nothing. A tester asked for more say. Each is now an amount, 0 to 200
percent, where 100 is what the switch printed and 0 is what it left
out, both to the bit.

## The halation

The model already has the number: upstream's `halation_amount`, a
factor on the glow's strength, meant to go past 1. The amount is
multiplied into it. Off always dropped the scatter in the emulsion too,
since the whole pass goes, so the scatter follows the amount as well,
but only to 100: it is the share of the light that scatters, and there
is no more light than all of it. The glow is divided by one plus its
strength, so a flat field keeps its level at any amount and a lamp dims
as it spreads. A stock with a strong antihalation layer has little glow
to double, and at 200 still glows less than a stock without one does at
100. We left that as it is: it is what the layer is for.

## The grain

The amount means the grain's strength, its RMS in density, against the
print's at 100. One blend of the density with its grained self would be
the plain way, and past 100 it is wrong. The grain is drawn from the
density and then blurred, so the grained picture is softer than the one
before it. Carried past 1, the blend takes the sharp picture away from
the soft one, and the finest detail comes out reversed.

So there are two rules, which meet at 100:

- **Up to 100, the blend.** The noise and the softening ease in
  together from nothing, with no step just over 0.
- **Past 100, a wider swing.** Each draw's distance from its own mean is
  multiplied by the amount, before any blur. The mean density does not
  move, and the picture under the grain is as soft as at 100, no softer.

We first drew larger crystals past 100: a layer's variance goes as the
area of one, so an area times the amount squared gives the same
strength. But a larger crystal is another count in every pixel, and the
pattern was drawn anew at each step of the slider: at 105 it had only
about four fifths in common with the one at 100, so a drag would have
made the grain crawl. The swing keeps one pattern at every amount. What
it gives up is that a doubled swing is no count of real crystals: where
few fall on a pixel, a layer can dip below zero before the blur. The
printing and scanning tables hold such a value at their edge.

The density's mean holds at every amount. The print's need not: a steep
paper turns an even swing of density into an uneven one of light, and
brightens the darker midtones. It does so at 100 already, and the lift
goes about as the amount squared. On a made-up black and white paper
steeper than we would expect of a real one, the most is 0.06 stops at
100 and 0.22 at 200, about two stops under mid grey; black, mid grey,
and the lights move under 0.03. On a soft made-up color paper no tone
moves by 0.002, but that paper prints no blacks, so it says nothing of
them. Larger crystals lift the midtones as much.

The tests hold the RMS to the amount at the pitches of 12, 24, and 60 MP
frames, the mean density, the pattern's place, the sign of the finest
detail, and the printed tones on both papers.

The amount is of the grain our model makes, and that model gives every
stock the same crystal size; only the layers' curves are the stock's. So
the guide does not call 100 the stock's own grain. When the grain is
rebuilt, 100 can keep its meaning while the core under it changes.

The GPU needed no new kernel. The glow and the scatter read their shares
from the uniform already, and the blend is the scatter's kernel on the
density. It keeps the density one stage longer, within the nine planes a
print may hold.

## In the file

The booleans stay, and two numbers stand beside them,
`film.halation_amount` and `film.grain_amount`, left out at 1. Turning
the booleans into numbers would have made the state unreadable to an
older greycard. An amount has one written form: 0 is the switch off with
no number, 100 the switch on with no number, and anything else the
switch on with one. An amount written by hand that the panel would show
as 0% is none. So a file from before reads as it did, an edit at 0 or
100 is written as it was, its kept pictures keep their keys, and no
process step is needed. Each number takes a level of its own, so an
older greycard opens a file that holds one read-only instead of dropping
it. A preset has no levels, and there an older greycard applies 100.

Everything that asks whether the film has a halation or a grain asks for
the amount, not the switch. The Effects tab's Halation and Grain stand
down at any amount over 0, and come back at 0, as they did with the
switch.
