# Rounds

How the rules get better: whole games are played till some get stuck, the cause that costs the most games is fixed, the fix is tried on
saved moments of other games stuck in the same way (`scripts/play-on`), and then on fresh games beside the version without it. Each round
has a line here from before its first game, and keeps it if it comes to nothing.

A replay win is one of 20 tries from a saved moment, of the old version and of the new one. The time is the average of the games won, on 4
CPUs. The cost is what the models would have cost at their list price.

## any%

| Round | Date | What was tried | Old | New | Replay wins | Fresh games won | Time | Cost | Kept |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2026-12-24 | a hero at a fountain steps aside to write only where nothing lies: a trap under it made all copies play the same dice | f3814ff | f3814ff and the fix | 3, 19 | 256, 260 of 260 | 24.0 s, 22.5 s | | yes |
| 2 | 2026-12-24 | looking for what keeps heroes on the Plane of Water | e45764e | | | | | | |

Before the first round, 528 recorded games of many older versions were searched for two places where heroes got stuck. The magic portal out of
the Quest failed in 10 of them. In 32 there was no way to the Quest's leader, and 7 of those were lost.

Round 1: all of the first 260 games were won, seven of them in more than a minute. The two that lost the most time stood at a fountain on Dlvl
2. The replay was of the second of them, whose map had been seen before the fix was written. None of the four fresh games that the old version
lost was stuck at a fountain, so it is the replay that shows what the fix is good for, and the fresh games only that it does no harm. On the
rules of 6405704 the replay came to 5 and 19.
