<!-- Written by scripts/rounds out of unarmed-naked-vegan.toml. -->
# Unarmed, naked, vegan

[All rulesets](../rounds.md)

Copies and wishes as in any%, but the hero never strikes a blow with a weapon, never puts on armor and eats nothing that comes from an animal. NetHack keeps count of all three itself, and a win counts only if its own log says that they were kept.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/unarmed-naked-vegan-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/unarmed-naked-vegan-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/unarmed-naked-vegan-dark.svg">
<img src="charts/unarmed-naked-vegan-light.svg" width="100%" alt="56 of 60 heroes now win. Version 1: 47 of 60. Version 2: 56 of 60. Version 3: 56 of 60.">
</picture>

## The versions

|  | Version | What was changed | What stopped most heroes |
| --- | --- | --- | --- |
| 1 | [a2bcbb5](https://github.com/Savid/nethack-ascend/commit/a2bcbb5) | The first version. | Five never took the Amulet, and most others were killed again and again on the first floors of the way back up. |
| 2 | [85d56fa](https://github.com/Savid/nethack-ascend/commit/85d56fa) | A line whose copies all die goes back to an earlier moment. The program itself is faster too. | One hunted for a stolen Candelabrum till its time was up, one died again and again on the last plane, and two races ran out of memory. |
| 3 | [5314765](https://github.com/Savid/nethack-ascend/commit/5314765) | A line whose copies come nowhere goes back too. | Four ran out of time: one hunting for the Candelabrum, one in the Sanctum and two on the last planes, where a crowd is worst without armor. |

## How far they got

How many heroes got to each place, from the first to the last.

|  | Heroes | all supplies | the Bell | the Candelabrum | the Book | the Amulet | won |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 60 | 60 | 60 | 60 | 60 | 55 | 47 |
| 2 | 60 | 60 | 60 | 59 | 59 | 58 | 56 |
| 3 | 60 | 60 | 60 | 59 | 59 | 58 | 56 |

## How a version is judged

Random heroes of all roles play whole games from the first turn, one after another on 4 CPUs, for up to 5 minutes each. How many games there will
be is set before the first, and every one of them counts. Times are those of the games won.

Any% stands on armor: it brings the hero to the Amulet with an armor class of -28, and lower is better. Here it stays at 10. In its place come:

- **Another body.** The hero wishes for wands of polymorph and turns into a jabberwock, whose claws need no weapon. While it lasts, its health is
  lost first.
- **Health.** Some thirty potions of full healing. The last of them cross the Plane of Water in an oilskin sack, where they would be spoiled.
- **Not being seen.** Two blows in three miss a hero who is invisible, if they come from something that can't see that.
- **Artifacts of other roles' quests.** Depending on the hero's alignment, one halves what a blow does, or keeps magic off.
- **Time.** The Quest lets nobody in before turn 2000. In any% the hero waits at its gate, and here on the dungeon's second level, where less bites.

## Without other things

Ten heroes each, for up to 5 minutes. First any% without one thing:

| Without | Won | A usual win |
| --- | --- | --- |
| another body, or a changed thing (`polyselfless`, `polyless`) | 20 of 20 | 9 s |
| prayer (`atheist`) | 10 of 10 | 11 s |
| animal products (`vegan`) | 10 of 10 | 13 s |
| a pet (`petless`) | 10 of 10 | 14 s |
| wishes for artifacts (`artiwishless`) | 10 of 10 | 15 s |
| genocide (`genocideless`) | 10 of 10 | 15 s |
| food (`foodless`) | 9 of 10 | 18 s |
| a weapon (`weaponless`) | 10 of 10 | 20 s |
| armor (`nudist`) | 10 of 10 | 25 s |

Then unarmed, naked, vegan and one thing more:

| Without | Won | A usual win |
| --- | --- | --- |
| wishes for artifacts | 10 of 10 | 33 s |
| prayer and a pet | 9 of 10 | 30 s |
| food | 8 of 10 | 30 s |
