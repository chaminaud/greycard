# §1044. The wait for a locked library, by the clock (2026-12-24)

*2026-12-24*

A pass that finds the library's lock held waits for it in 10 ms sleeps, up
to 5 s, and then says the library is busy (§215). It counted the sleeps,
500 of them, and not the time. A sleep may run to several times what it
was asked for, on a loaded machine or where the system puts timers
together, and the 5 s ran on with it.

`lane_busy` now notes when a wait begins, which SQLite says by asking with
a count of 0, and gives up once the time has gone by. It still beats
before each sleep, so a pass waiting on the lock is not taken for one on a
share that went quiet.

`a_locked_library_is_an_error_in_the_pass_not_an_empty_folder` timed out
after 30 s on a macOS runner on 2026-12-24, where on Linux it takes 5 to
10 s. Counted sleeps would explain that; it was not measured on a Mac.

`library::tests::the_wait_for_a_locked_library_is_by_the_clock` lets the
time go by in one sleep between two tries.
