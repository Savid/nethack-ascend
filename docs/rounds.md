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

## No wishscum

No hero has won this way yet, so each version is judged by how far heroes get. Whole games of random heroes are played from turn 1, on 2 of a
machine's 4 CPUs. What counts is what a hero reached in the first 30 minutes; a game ends sooner if it gets no further for 10. The next version
is made from what stopped the most heroes of the one before. All classes come up by chance, so versions of a dozen games differ by luck too.

| Version | Date | What changed | Games | Level 10 | Level 14 | Dlvl 20 | Past Medusa | At the Castle | Its wand | Bell |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 002aef9 | 2026-12-25 | the first version that played whole games | 23 | 17 | 7 | 3 | 0 | 0 | 0 | 0 |
| 58dcb46 | 2026-12-25 | fights on a walk or a dig are tried in copies too; heroes shoot and cast | 11 | 7 | 4 | 2 | 1 | 1 | 0 | 0 |
| 1265130 | 2026-12-25 | heroes are told what lies on the floor | 22 | 16 | 10 | 6 | 1 | 0 | 0 | 0 |
| fb39376 | 2026-12-25 | levels are explored without copies while nothing is near | 17 | 15 | 7 | 9 | 5 | 5 | 3 | 0 |
| 4351305 | 2026-12-25 | the Quest for its Bell, a way through the Valley and on to the ritual | playing | | | | | | | |
| 00e1d17 | 2026-12-25 | the level drawn as the game Rogue is read right; a full pack makes room | playing | | | | | | | |

58dcb46 was no clear step on from 002aef9, though in replays from saved moments heroes lasted twice as long. With 1265130 they wore much
better armor: the middle armor class at the furthest point went from 7 to 0, and lower is better. Hunger still ended lives in most games.

What stopped heroes, by version:

- 002aef9: they looked for hidden doors for thousands of turns, and starved.
- 58dcb46: nobody told them of the food, armor and weapons they walked past.
- 1265130: they stood on the level drawn as Rogue, whose stairs were taken for food, till the game ended.
- fb39376: the same level, a pack with no letter left for the wand of wishing, and nothing more to do once its wishes were spent.

Later stretches are tried first with heroes that were **set up by hand** near them, with level 14 and good gear. Those numbers say that a way
works, not how often a hero from turn 1 will get through.

| Stretch | Before | Now | In version |
| --- | --- | --- | --- |
| The Quest and back out with the Bell (Samurai, Valkyrie, Barbarian) | 0 of 3 | 6 of 9 | 4351305 |
| From Medusa's level to the Castle's wand | 1 of 23 | 16 of 24 | 00e1d17 |
| From the wand through the Valley | 1 of 8 | 7 of 8 | 4351305 |
| The Book of the Dead | 0 of 10 | 5 of 7 | 4351305 |
| The ritual | 0 of 10 | 9 of 9 | 4351305 |

Tried and dropped: asking for more HP and better armor before each depth. Heroes only fell behind, as they grow by what they meet.
