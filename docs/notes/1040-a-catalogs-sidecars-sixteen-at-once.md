# §1040. A catalog's sidecars, sixteen at once (2026-12-24)

*2026-12-24*

A write of a 50,000-image Lightroom catalog took about 180 s, and 85% of
it was waiting. Each frame's sidecar is flushed to the disk before it
takes its name, and we wrote four at once, a number chosen for a share.
The filesystem flushes those that wait together in little more than the
time of one, so we now write sixteen where the folders are on this
machine's own disks.

| Write | Before | After | Written to disk |
|---|---|---|---|
| 10,000 images | 36.7 s | 8.9 s | 405 → 183 MB |
| 50,000 images | 178 s | 53 s | 1.9 → 0.9 GB |
| 2,000 real raws | 10 s | 2.8 to 5.1 s | 108 → 54 MB |

Measured on a busy machine, btrfs on NVMe, with catalogs from the
generator in `lightroom_catalog/bench.rs`. The first two rows are tiny
DNGs: the import's own cost, with next to no raw to read.

**What did not change.** Every file is still flushed and renamed as
before. We could have flushed once for many, and did not: the flush a
sidecar is what keeps a crash from leaving an edit empty. Raws are still
read one at a time, which is what a spinning disk wants.

**Why sixteen.** Thirty-two was quicker with tiny files (4 to 5 s of
sidecars at 10,000 images, against 8), but no better with real raws,
where the one reader is the limit, and each writer may hold a raw's
pieces: the peak was 768 MB at thirty-two, and is 423 at sixteen, where
it was 183 at four.

**Whose disks.** The write asks after it has found the catalog's
folders, not of those the dry run knew: a share mounted in between is
asked of too. Only what is known to be ours counts. A type of filesystem
we have not listed, a mount table that cannot be read, or a folder with
a share below it goes four at once. The collections and stacks follow
the library's own folder by the same rule. The command does not ask, and
stays at four: the mount table is read in `greycard-ui`.

**The rest.** The collections' and stacks' files were written one after
another, 20 s of the 180. Each collection scanned itself for every frame
added, and each stack was held against all before it, twice; both now
look up by the frame, and a catalog made to repeat one frame thousands
of times costs its length, not its square. The develop settings are
counted on up to eight threads, and held once, which took the peak at
200,000 images from 2.5 GB to 1.4.

An import with one writer and one with sixteen leave the same files and
the same index rows; a test holds them to it.

What is left is in the backlog. Sixteen at once has not been timed on a
spinning disk, a USB disk, or an SD card.
