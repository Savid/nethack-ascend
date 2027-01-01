<!-- Written by scripts/rounds out of any.toml. -->
# any%

[All rulesets](../rounds.md)

**Where it stands: solved, but for a rare slow or lost game.** Version 0.16.0 won 1,000 of 1,000 games in a row on 26 December 2026, each in less than a minute. The moon was full that day, which gives every hero in NetHack a little luck. A day later, without that luck, version 0.18.2 won 300 of 300, two of them in more than a minute. Versions since 0.16.0 have lost five games, which are [told of below](#slow-and-lost-games-since-then). The newest release, 0.19.0, won all 200 of its games, half of them in 12 s and the slowest in 52 s. No version after 0.16.0 has played 1,000 in a row under these rules.

The hero may try everything in thousands of copies of the game, and goes on as the copy that did best. Nearly every hero wins that way, so each round looks for a place where a few got stuck, and gets them out.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/any-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/any-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/any-dark.svg">
<img src="charts/any-light.svg" width="100%" alt="260 of 260 games won within one minute. Round 1, stuck at a fountain: 8 of 260 missed that before, and 4 of 260 after. Round 2, stuck at the last portal: 3 of 260 missed that before, and 2 of 260 after. Round 3, running out of supplies: 4 of 260 missed that before, and 3 of 260 after. Round 4, lost supplies, missed ways: 3 of 260 missed that before, and 0 of 260 after. Round 5, broken potions, a wrong turn: 3 of 83 missed that before, and 0 of 260 after.">
</picture>

## The rounds

|  | What was changed | Games won | Within two minutes | Within one minute | Average win | Won from a saved moment | Kept |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | When a hero stood on a trap beside a fountain, every copy of the game rolled the same dice, so trying again was no use. Now the hero steps to a bare spot first. | 256 of 260 → **260 of 260** | 254 of 260 → **260 of 260** | 252 of 260 → **256 of 260** | 24.0 s → 22.5 s | 3 of 20 → **19 of 20** | yes |
| 2 | The last level but one is under water, and the game asks heroes who can't breathe there whether to step into its portal. Some never said yes. Now they step in. | 258 of 260 → **259 of 260** | 258 of 260 → **259 of 260** | 257 of 260 → **258 of 260** | 21.2 s → 22.4 s | 7 of 20 → **17 of 20**<br>4 of 20 → **20 of 20** | yes, though wins got slower than allowed |
| 3 | Some heroes ran out of things they can't do without. They gave up on a fountain too soon, lost track of their own potions, or had too few scrolls to teleport with. All of that is fixed. | 258 of 260 → **259 of 260** | 256 of 260 → **259 of 260** | 256 of 260 → **257 of 260** | 21.4 s → 20.5 s | 1 of 20 → **20 of 20**<br>9 of 20 → **20 of 20**<br>0 of 20 → **20 of 20** | yes |
| 4 | Some heroes left their potions behind after a blow, or fell into water and spoiled them, and then went on without. Others overlooked a hole as a way down, or didn't recognise their own candles. All of that is fixed. | 259 of 260 → **260 of 260** | 259 of 260 → **260 of 260** | 257 of 260 → **260 of 260** | 20.5 s → 16.1 s | 0 of 10 → **10 of 10** | yes |
| 5 | A curse can make a hero's bag too heavy to carry. Heroes put their potions on the floor to lift it, and on hot ground half of them break. Another hero walked into a magic portal before he had all his supplies, and went on without them. Both are fixed. | 82 of 83 → **260 of 260** | 81 of 83 → **260 of 260** | 80 of 83 → **260 of 260** | 15.0 s → 15.6 s | 1 of 5 → **20 of 20** | yes |

**Games won** counts whole games with random heroes, played with the old version and with the new one. **Won from a saved moment** is another test: a game is saved where its hero was stuck, and played on from there 20 times with each version. It shows that the fix works, not how often it is needed.

<details>
<summary><b>More about round 1</b></summary>

2026-12-24. Old: [f3814ff](https://github.com/Savid/nethack-ascend/commit/f3814ff). New: [f3814ff](https://github.com/Savid/nethack-ascend/commit/f3814ff) and the fix.

All of the first 260 games were won, seven of them in more than a minute. The two that lost the most time stood at a fountain on the
dungeon's second level.

The replay was of the second of them, whose map had been seen before the fix was written. On the rules of [6405704](https://github.com/Savid/nethack-ascend/commit/6405704) it came to 5 and 19 of 20.

None of the four fresh games that the old version lost was stuck at a fountain. So it is the replay that shows what the fix is good for, and
the fresh games only show that it does no harm.

</details>

<details>
<summary><b>More about round 2</b></summary>

2026-12-24. Old: [e45764e](https://github.com/Savid/nethack-ascend/commit/e45764e). New: [e45764e](https://github.com/Savid/nethack-ascend/commit/e45764e) and the fix.

**The fix missed the limit on time and went in as an exception.** Wins may not get 5% slower on average, which was set before the games, and
they got 5.4% slower: a difference that chance alone makes about once in 30. It was let in because the replays are clear.

The replays were of two games that nobody had looked at before the fix was written. The first starts on the climb before the Plane of Water,
the second on the plane itself.

After 65 fresh games of each version wins were 6.8% slower, too few games to tell. So 195 more of each were played, which was settled before
they were. With the lost games counted at their five minutes both versions average 23.5 s.

One of the two games that the old version lost stood on the Plane of Water for 271 s. The one that the new version lost never came there. Why
wins were slower is not known: the changed line is used on that plane alone.

</details>

<details>
<summary><b>More about round 3</b></summary>

2026-12-25. Old: 0.10.0. New: 0.10.0 and the fixes.

Four things made heroes run out, and all four fixes were played together:

- **Fountains.** One walk that failed ruled a fountain out for the rest of the game. A Wizard stood three steps from one, knew two more, and had
  no wish in 300 s.
- **The names of potions.** A question for a potion's name came between two sits on a throne, and the next `#sit` became the name of all eight
  smoky potions. The Healer took them for gone.
- **Potions in the bag.** While a bag may be cursed, what leaves it is counted instead of looked up, and it was counted to the wrong stack.
  A Valkyrie with 58 potions to rise by was told that she held none.
- **Scrolls of teleportation.** Heroes wish for five more. Of the games that got to the vibrating square 29 of 253 had one or none left when that
  leg began, and 2 of 255 have now.

The replays are of the first and the third, from the very games in which the faults were found, so they show that the faults are gone and not how
often they came up. The first try at the bag won 16 of 20 from the second moment. It covered up the fault, and was taken out again.

The third moment is of the one fresh game that the new version lost: her potions were diluted, which the fix did not see yet. It does now. That,
and a smaller change to how fountains are counted, came after the fresh games. With them all of 39 more games were won, and all of 26 with a
build just before that. Of 24 games of 0.10.0, played while looking for causes, 23 were won.

Wins were no slower: the difference of 0.9 s is one that chance makes easily. The slowest win took 208 s with the old version, and 74 s with
the new one.

</details>

<details>
<summary><b>More about round 4</b></summary>

2026-12-25. Old: 0.10.0 and the fixes of round 3. New: 0.14.0 and the fixes.

This round went after every game that was lost or took more than two minutes, however rare its cause. **The old numbers are those of the round
before**, whose new version is this one's old. NetHack itself got faster in between, so the seconds don't show what the fixes did.

- **Holes.** A hole or a trap door is a way down too. One lay right behind the only door on, and a Healer looked for stairs on the first level
  for 300 s. The replays are of that moment.
- **Potions left behind.** Under a cursed bag a hero lays the potions she rises by on the floor. A blow threw two Knights and a Priestess off
  that square, and they went on without 56 to 60 potions. Now they go back for them.
- **Water.** A dragon threw a Barbarian into water, which spoiled what was in his bag, and he took 243 s. Fights beside water are now tried in
  copies first, and a hero who has lost those potions goes back to a save that has them.
- **Two stacks that look the same.** A Monk drank one potion, and it was counted off the wrong stack: he was told that none of his 57 were left.
- **Candles.** Those that a Knight had lost track of stayed unknown even when others joined them.
- **The wrong level.** A jump that landed short was taken for the last level but one, and a Valkyrie looked for a way down where there is none.

Not every fix is proven alone. From the Knight's saved moment nobody won, 0 of 10 with both versions, since his potions were gone by then. Nor did
the Priestess win from hers, 0 of 5 with both. What shows that these fixes hold is the whole games.

Versions on the way here lost one of 81 games, the Monk's, and won one of 283 too late, the Barbarian's. Each time the cause was fixed and the
count began again. The last but one won 520 of 520, all within two minutes. A review then found that it could send a hero back for having read her
last scroll, which was fixed too. The 260 games are of the version after that, and the slowest took 45 s.

</details>

<details>
<summary><b>More about round 5</b></summary>

2026-12-26. Old: 0.15.0. New: 0.15.0, newer master and the fixes.

The first 1,000 games were begun on 0.15.0, and **ended at the 22nd: a Priest won, but took 206 s**. A Barbarian then lost one of 60 games played
elsewhere. The old numbers are those of both runs, with a 23rd game that began before the first one was stopped. They were played on two computers,
and one was a little faster.

- **Potions on hot ground.** To lift a curse from his bag the Priest laid 58 potions to rise by beside it. In Gehennom half of all stacks that are
  put down break. He was blind, took them for lying there still, and walked about the Sanctum for three minutes. Now a hero who has holy water dips
  the bag into it, and one whose potions broke knows it.
- **The Quest too soon.** The Barbarian dug down for the next throne, and stepped on the Quest's portal, which nobody sees before. In the Quest his
  supplies counted as complete. He went on with no potions to rise by and no drum to wake the Wizard with. Now such a hero goes back out.
- **Blind heroes.** What lies underfoot was looked at after a step. A blind hero feels for it instead, which takes a move, and monsters strike
  meanwhile. She no longer does.

The replays are of the Barbarian's game, won within two minutes. The Priest's fight was played again too. 0.15.0 won 20 of 20, but three took 24 to
66 s. With the fixes it was 60 of 60, none over 17 s, in three goes as the fixes came in. Only Priests start with holy water, so 80 more were
played without it: 79 took less than 18 s, and one 87 s, for a reason that isn't known.

Before the newer master came in, the first and the third fix alone had won 260 of 260 games as well, the slowest in 58 s. With all of it the slowest
of the 260 took 54 s.

</details>

## 1,000 games in a row

The goal was that one version wins 1,000 of 1,000 games within two minutes each, and later within one. **Version 0.16.0 did both at once, on 26
December 2026.** Every game that was started counts, and a single one lost or too slow would have ended the run. That is how the first try went, on
0.15.0: its 22nd game was won, but took 206 s. After the fixes of round 5 the count began again from zero.

The heroes were random, 76 or 77 of each role. They played one after another on 4 CPUs, from the first turn on, with the file that was released.
NetHack's own log says of each that it ascended. A win took 15.1 s on average, and 99 of 100 took less than 28 s. The slowest took 57.9 s. That is close
to the minute, so another 1,000 may well have a game that takes longer.

## Slow and lost games since then

- **0.16.0** won all 480 of a further set of games, not of all roles. Two of them took more than a minute, 77.7 s and 274.3 s.
- **0.17.0** won all 104 games of a comparison. Two took 105 s and 121 s: both heroes had lost nearly all of their healing potions, and began again and
  again from a save where they were gone. 0.18.0 sends such a hero back to where it had them.
- **0.18.1** lost a game. A Knight put his 57 potions for the way up on hot ground, and they broke. He took the Amulet all the same, and fought on
  without a way up till his five minutes were over. 0.18.2 sends such a hero back too. In another set 0.18.1 won all 156 games, one of them in 61 s.
- **0.18.2** lost two of some 55 games on a Mac that had to translate the program for its own processor, and played three games at once. A Rogue
  stood at the ritual without candles, and a Samurai looked for the way out of the Plane of Air, till their five minutes were over. At least 15
  of the wins there took 60 to 89 s. On ordinary computers it won all 300 games told of below, two of them slowly.
- **0.18.3** won all of some 110 games, one of them in 273 s. There is no record of it, so what held it up isn't known.
- **Up to 0.18.3** a game that was won could still break in its very last step. With a new Linux kernel (seen on 7.3) NetHack could crash before it wrote
  the win to its log, as 2 of 10 games did on one computer. On a Mac the program could hang there. 0.18.5 mends both.
- **0.18.6** lost two of about 190 games. A Barbarian on her way up had a cursed sword stuck to one hand and a cursed shield to the other. Such hands open
  no bag, and her potions were in it. A Healer stood at the ritual with a cursed relic, and the water of her Quest had blanked all of her scrolls that
  could lift the curse. 0.18.7 sends both back to where that wasn't so.
- **A build on the way to 0.18.7** lost its first game, and 0.18.6 loses from the same save. A disenchanter had taken 8 points of a Monk's armor, and he
  died on the last planes in every life begun after that. 0.18.7 goes back to before such a loss.

## The full moon

NetHack looks at the calendar, and under a full moon every hero has a little more luck. By its reckoning the moon was full from 23 to 26 December
2026. **All games on this page up to 0.18.1 were played on those days**, the 1,000 in a row too. Only some 30 of the 156 games of 0.18.1 came
after midnight.

On 27 December, without that luck, 0.18.2 won all 300 of 300 games. How many was set before the first. They were random heroes of all roles, on
four computers with 4 CPUs each, and a win took 16.1 s on average. Two of them took more than a minute, 62 s and 236 s. In the slowest, a Rogue's
scrolls had turned blank in water during the Quest, and without them he looked for the way out of the Plane of Earth for more than three minutes.
Since 0.18.7 a hero whose scrolls all turn blank goes back to a save from before the water.

## How a round goes

1. Whole games are played till some get stuck. The cause that costs the most games is the one to fix.
2. The fix is tried on saved moments of games that got stuck that way, 20 times with the old version and 20 with the new one (`scripts/play-on`).
3. Both versions play fresh games with random heroes, to see that the fix does no harm. Wins may not get 5% slower on average.

A round has its line here from before its first game, and keeps it if it comes to nothing. Times are the average of the games won, on 4 CPUs,
from the start of the program to its end. Four seconds of that are the picture of the win, which stands so long before the program ends. Other
things change between two rounds too, so a round need not start from where the last one ended.
