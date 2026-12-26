# §1054. Filling the corners past the picture's edge (2026-12-25)

*2026-12-25*

A crop let past the picture's edge (§844) leaves corners the picture
does not cover, and exports them black. **Fill the corners**, a switch
under **Past the edge**, fills them with LaMa. It is off by default,
kept for each frame, and shown only while Past the edge is on.

## What is filled

The geometry samples the developed picture, so we fill beside that
picture, before the geometry: four strips, left, right, top, and bottom,
as deep as the frame reaches, in steps of 64 pixels. The geometry then
samples picture and strips as one, and there is no seam in the turned
frame to blend.

A strip is a Fill whose region is the strip, on a canvas of the picture
with its strips round it. So it has what a Fill has: the margin, the
level matched along the edge, the grain, the borrowed detail, the version
its values are kept under, and the disk cache. The four are made one
after another, each with those before it as picture and those after it as
unknown.

What the crop hides of the picture is given to the model as it is,
unlike for a Fill. It is what lies beside the corner, and hiding it would
make the corners again at every move of the crop.

## When it is made again

The strips are kept by the picture, the file, and the reach. A turn, a
perspective, or a crop that reaches further asks for another reach, so it
is another fill; one that comes back finds the old one on the disk. The
step of 64 pixels keeps small moves at the same reach, where the strips
already cover the frame.

The window shows strips only for the develop and the reach they were made
for. Until they land, and while cropping, it mirrors the picture past its
edge. It asks once the picture is whole and the geometry is let go. An
export and a frame's kept pictures wait for the fill, and are not made
from the mirror.

## When it cannot be made

The Fill's own checks apply: its memory check (§1041), its mark of a run
cut short, and its model not downloaded. We also check for the canvas and
the strips, and for the copy of the picture they are made of, before
either is allocated: 4.7 GB on a panorama of 79 MP turned 8 degrees, beside
what each strip's run asks for. After a refusal the corners are
black, as with the switch off, and the log says why; an export lists it
with what it left out. A frame that reaches past the horizon of a strong
perspective, or whose canvas would be more than twice the picture and
over 200 MP, is refused the same way.

A deep wedge is not refused. At 2 degrees the corners were good on the six
frames we looked at; at 5, buildings and close foliage were soft; at 10,
they and grass were murky, and wires went on with a joint.

## In the sidecar

`geometry.fill_edge`, written only when on, at file level 38. An older
greycard refuses to write over such a file, as at any newer level.
With it off every path is the code it was, so the process version stays.

## On the GPU

The strips are one texture beside the picture's, sampled by the viewport's
shader in a variant of its own, so a view without them runs the shader it
ran. The CPU's `edges.rs` is the reference and the shader is tested
against it, mirrored and filled. Where the card has no room for the
strips, the view shows black while an export still fills.
