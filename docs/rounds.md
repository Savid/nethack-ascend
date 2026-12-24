# Rounds

How the rules get better: whole games are played till some get stuck, the cause that costs the most games is fixed, the fix is tried on
saved moments of other games stuck in the same way (`scripts/play-on`), and then on fresh games beside the version without it. Each round
has a line here from before its first game, and keeps it if it comes to nothing.

A replay win is one of 20 tries from a saved moment, of the old version and of the new one. The time is the average of the games won, on 4
CPUs. The cost is what the models would have cost at their list price.

| Round | Date | What was tried | Old | New | Replay wins | Fresh games won | Time | Cost | Kept |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2026-12-24 | playing 260 games to find the cause | f3814ff | | | | | | |

Before the first round, 528 recorded games of many older versions were searched for two places where heroes got stuck. The magic portal out of
the Quest failed in 10 of them. In 32 there was no way to the Quest's leader, and 7 of those were lost.
