# §995. The generated UI unoptimized in CI

Issue 359, after a pull request's tests were chosen from its diff.

With fewer tests to run, a pull request's CI run is mostly the Mac
leg's build, and that build is mostly greycard-slint. Any change to a
`.slint` file or a catalog misses sccache and compiles the crate again,
and greycard-ui waits on it. In one pull request's run it took 34.5
minutes on the Mac, 24.3 on Windows, and 10.3 on Linux.

CI raises the workspace's own crates to opt-level 1 for the tests'
sake. greycard-slint now stays at 0, by a line in its own profile in
`Cargo.toml`, which outranks CI's `CARGO_PROFILE_DEV_OPT_LEVEL`. A
build at a desk had it at 0 already, and a release build uses another
profile, so only CI changes.

## Tried before

The same line was tried in #537 and closed. greycard-slint compiled in
a third to half less time, but greycard-ui's test binary, which waits
on it, then shared the runner with the other crates, and the build was
2 minutes shorter on the Mac and no shorter to speak of elsewhere.
Since then sccache supplies the workspace's own libraries (#551), so
less compiles beside greycard-slint. At opt-level 1, after #718, it
finished a median of 19 minutes after the last unit outside
greycard-ui on the Mac, 7 on Windows, and 5 on Linux.

## Measured alone

On GitHub's runners, 2026-12-20, with everything else already built:
greycard-slint compiled again with the test binaries that need it, then
greycard-ui's tests. Minutes. The builds at 0 were timed twice and
agreed within 0.7; the builds at 1 were timed once; both times of the
tests are given.

| | Mac, at 1 | Mac, at 0 | Linux, at 1 | Linux, at 0 |
|---|---|---|---|---|
| greycard-slint | 20.3 | 11.3 | 6.8 | 3.5 |
| The whole build step | 24.1 | 14.7 | 9.4 | 6.2 |
| greycard-ui's tests | 4.9, 5.5 | 6.9, 8.0 | 3.6, 3.7 | 5.5, 5.5 |

That is 7 minutes saved on the Mac after the slower tests, and it is
the best case: in a real run the other crates' test binaries compile at
the same time.

## Measured in CI

The pull request runs that compiled greycard-slint again, from #718 to
the change and from the change to 2026-12-24. Median minutes, with the
number of runs:

| | Mac, at 1 | Mac, at 0 | Windows, at 1 | Windows, at 0 | Linux, at 1 | Linux, at 0 |
|---|---|---|---|---|---|---|
| Runs | 30 | 28 | 34 | 28 | 32 | 28 |
| greycard-slint | 35.0 | 28.9 | 22.7 | 15.9 | 11.8 | 8.6 |
| The whole build | 39.6 | 34.8 | 27.4 | 23.4 | 14.6 | 12.6 |

The build is shorter by 5 minutes on the Mac, 4 on Windows, and 2 on
Linux, less than greycard-slint's own saving, for #537's reason: on
Windows and Linux it now finishes within 2 minutes of the other crates.
The tree grew between the two periods, and the runs are of different
changes, so these are rough.

The tests pay for part of it. In the runs of the whole suite, the same
3,300 to 3,400 greycard-ui tests took 1.5 to 1.7 times as long, against the
other crates' tests in the same runs. Spread over a runner's threads
that is about 2 minutes on every leg.

So a run that compiles greycard-slint again comes out 2 to 3 minutes
ahead on the Mac and Windows and about even on Linux. A run that finds
it in the cache, 16 of the 44 pull request runs since the change, is
about 2 minutes behind. Over all of them the saving is small.

## The Mac's memory

The Mac runner has 7 GB, where Linux has 16. Sampled every ten seconds,
it was down to about 30 MB free and swapping in every build, at either
level, and Linux never had less than 1.5 GB available. Built beside the
rest of the workspace, greycard-slint at 1 took 25 and 31 minutes on
the Mac against 20 with little else compiling. So memory is still the
limit there. Fewer compiles at once on the Mac might help, and has not
been tried.
