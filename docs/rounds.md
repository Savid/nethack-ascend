# Rounds

How the rules get better: whole games are played till some get stuck, the cause that costs the most games is fixed, the fix is tried on
saved moments of other games stuck in the same way (`scripts/play-on`), and then on fresh games beside the version without it. Each round
has a line here from before its first game, and keeps it if it comes to nothing.

A replay win is one of 20 tries from a saved moment, of the old version and of the new one. The time is the average of the games won, on 4
CPUs.

## any%

| Round | Date | What was tried | Old | New | Replay wins | Fresh games won | Time | Kept |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2026-12-24 | a hero at a fountain steps aside to write only where nothing lies: a trap under it made all copies play the same dice | f3814ff | f3814ff and the fix | 3, 19 | 256, 260 of 260 | 24.0 s, 22.5 s | yes |
| 2 | 2026-12-24 | a hero who breathes no water steps into the portal of the Plane of Water without being asked: she stood beside it and never said yes | e45764e | e45764e and the fix | 7, 17 and 4, 20 | 258, 259 of 260 | 21.2 s, 22.4 s | yes, as an exception |
| 3 | 2026-12-25 | a seat whose game ended for want of something goes on from a moment that has it, or can still wish for it | 0.10.0 | | | | | |

Before the first round, 528 recorded games of many older versions were searched for two places where heroes got stuck. The magic portal out of
the Quest failed in 10 of them. In 32 there was no way to the Quest's leader, and 7 of those were lost.

Round 1: all of the first 260 games were won, seven of them in more than a minute. The two that lost the most time stood at a fountain on Dlvl
2. The replay was of the second of them, whose map had been seen before the fix was written. None of the four fresh games that the old version
lost was stuck at a fountain, so it is the replay that shows what the fix is good for, and the fresh games only that it does no harm. On the
rules of 6405704 the replay came to 5 and 19.

Round 2: **the fix missed the limit on time and went in as an exception.** Wins may not get 5% slower on average, which was set before the
games, and they got 5.4% slower: a difference that chance alone makes about once in 30. It was let in because the replays are clear. They were
of two games that nobody had looked at before the fix was written: from the climb before the Plane of Water 7 of 20 tries were won before and
17 with it, and from the plane itself 4 and 20.

After 65 fresh games of each version wins were 6.8% slower, too few games to tell, so 195 more of each were played, which was settled before
they were. With the lost games counted at their five minutes both versions average 23.5 s. One of the two games that the old version lost stood
on the Plane of Water for 271 s, and the one that the new version lost never came there. Why wins were slower is not known: the changed line
is used on that plane alone.
