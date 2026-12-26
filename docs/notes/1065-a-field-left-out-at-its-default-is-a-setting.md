# §1065. A field left out at its default is a setting (2026-12-26)

Compress history ([§996](996-compress-history.md)) leaves each setting
one step, and a section of several controls a step for each control it
moved. But whether a section's controls stayed apart depended on how one
of them is written. The Vignette's Feather and then its Amount, each
among Exposures, compressed to two Vignette steps. The same with the
center picked between them compressed to one. The Grain's Amount and
Size stayed two, but with its Roughness moved between them they became
one. Film went the same way once Halation and Grain became amounts.

## Why

[One setting a history step](967-one-setting-a-history-step.md)
stopped a setting's path at an object whose keys differ between the two
edits, or whose `kind` or `mode` does, on the grounds that "a tagged
enum's variant or a field left out at its default makes its fields mean
nothing apart". That holds for a variant. It does not hold for a field
written only off its default: the Vignette's center, left out in the
middle; its Style, left out at Natural; the Grain's Roughness; the
Film's Halation and Grain amounts, left out at 100%; a mask's Opacity,
left out at whole. Each is a control like the fields beside it, but
moving it off its default, or back, made the keys differ. That made the
whole section one setting, and `outermost` then took every other
control of that section in the run into it. The Grain's Type had the
same effect through its name: it is a field called `kind`, and changing
it read as a variant change.

## Since when

Nothing since changed this; it has been so from the start. §967 brought
the rule in, with a test that a mask's Opacity back at whole makes the
mask one setting, and `setting.rs` is as §996 left it. Most of the
fields left out at their defaults were there before §967: the Grain's
Type from the first engine, the mask's Opacity
([§659](659-a-masks-opacity.md)), the Vignette's Style
([§721](721-a-vignette-on-the-picture-as-shown.md)), the Grain's
Roughness (which came with Grain's 200%), and the Vignette's center
([§933](933-a-center-for-the-vignette.md)). So Vignette, Grain, and a
mask's controls have merged in a compress since §996 came in. The Film
joined them later, when its Halation and Grain became amounts left out
at 100% ([§1042](1042-film-halation-and-grain-amounts.md)). That did not
change the rule, but before it nothing in the Film was written only off
its default.

## The rule

`setting::diff` now treats an object as one setting only when it is a
variant change: its tag (`kind` or `mode`) differs and its keys differ
with it. Otherwise it looks into the object key by key over both edits'
keys. A key on one side only is a field left out at its default, a
setting of its own. A tag that changes with the keys unchanged (the
Grain's Type, or a mask's white balance turned off with its light kept)
is a setting like the rest.

The tag and the keys are checked together because of what the edit
holds. Every enum written as an object in a state is internally tagged
(`SHAPES` in the sparse tests lists them). The ones `diff` reaches are
the white balances, whose wire types are flat structs that leave out the
fields a mode does not use, so a mode change changes the keys. The rest
are inside the geometry, which is one setting whole, or a mask's shapes,
a list with no ids that is compared as one value.

`put_back` needed no change: a path whose last key is missing from the
base takes that key out, and the struct's `serde(default)` reads the
default back. The same rule also decides where a step ends when the
panel records it, since that uses `moved` too. A mask's Opacity set back
to 100% and then its Exposure are now two steps, as any two controls
are, where the Opacity made them one before.

## Tests

In `greycard-edit`:
- Each field left out at its default, moved alone, is found at its own
  path, and beside another control of its section it is two settings,
  neither holding the other. The Grain's Type is its own setting.
- The test that moves every leaf of a populated edit also takes each
  leaf out of its object, which reads back at its default, and checks
  that no move is found as an object around the leaf outside the
  geometry and the camera, but for a variant change. The populated edit
  now sets the fields left out at their defaults. Under the old rule
  this test fails on the mask's Opacity.
- Compress history keeps the Vignette's Feather, center, and Amount as
  three steps, and the Grain's and the Film's controls apart likewise.
