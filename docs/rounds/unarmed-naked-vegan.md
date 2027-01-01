<!-- Written by scripts/rounds out of unarmed-naked-vegan.toml. -->
# Unarmed, naked, vegan

[All rulesets](../rounds.md)

**Where it stands: solved, by version 0.18.2.** It won 1,000 of 1,000 games in a row on 27 December 2026, each in less than two minutes. No version after that has played such a count yet. The newest release, 0.19.0, won all 100 of its games, half of them in 18 s and all but one in less than 45 s. That one took 109 s: water had blanked the hero's scrolls before it was saved, and it began again from that save 15 times before it took an earlier one.

Copies and wishes are allowed as in any%, but the hero never strikes a blow with a weapon, never puts on armor and eats nothing that comes from an animal. NetHack keeps count of all three itself, and a win counts only if its own log says that they were kept.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/unarmed-naked-vegan-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/unarmed-naked-vegan-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/unarmed-naked-vegan-dark.svg">
<img src="charts/unarmed-naked-vegan-light.svg" width="100%" alt="1000 of 1000 heroes now win. Version 1: 47 of 60. Version 2: 56 of 60. Version 3: 56 of 60. Version 4: 191 of 195. Version 5: 260 of 260. Version 6: 552 of 552. Version 7: 212 of 213. Version 8: 1000 of 1000.">
</picture>

## The versions

<details>
<summary><b>What was changed in each, and what stopped most heroes</b></summary>

|  | Version | What was changed | What stopped most heroes |
| --- | --- | --- | --- |
| 1 | [a2bcbb5](https://github.com/Savid/nethack-ascend/commit/a2bcbb5) | The first version. | Five never took the Amulet, and most others were killed again and again on the first floors of the way back up. |
| 2 | [85d56fa](https://github.com/Savid/nethack-ascend/commit/85d56fa) | A line whose copies all die goes back to an earlier moment. The program itself is faster too. | One hunted for a stolen Candelabrum till its time was up, one died again and again on the last plane, and two races ran out of memory. |
| 3 | [5314765](https://github.com/Savid/nethack-ascend/commit/5314765) | A line whose copies come nowhere goes back too. | Four ran out of time: one hunting for the Candelabrum, one in the Sanctum and two on the last planes, where a crowd is worst without armor. |
| 4 | v0.16.0 | What was made for any% since: among others, heroes who lost their supplies go back to where they had them. | All four ran out of time: one kept asking for an artifact that it couldn't have, one was in the Sanctum, and two were on the last planes. |
| 5 | [92af799](https://github.com/Savid/nethack-ascend/commit/92af799) | Some twenty places where slow heroes stood still, or lost what they live on, were found in recorded games and mended. The hero also sees the invisible, and carries tools for the last five levels. | Nothing stopped any of them. |
| 6 | v0.17.1 | A weak hero that somebody may shoot at gets out of sight first. | All won, but one took 237 seconds, and the 1,000 have to be won within two minutes each. Her pack was so full of empty wands that nothing came out of her bag any more. No other took more than 75 seconds. |
| 7 | v0.18.1 | A full pack gets room. A hero without its healing potions goes back to where it had them, and one that keeps failing for the same reason goes back further. | One was lost, which ended this count too. He had the Amulet, forgot that his 57 potions for the way up were cursed, as they have to be, and climbed on foot till his time was up. |
| 8 | v0.18.2 | A curse that is known stays known. A hero whose potions for the way up are gone, who gets no further for 20 seconds, or whom the Wizard of Yendor hunts again, goes back to before that. | Nothing stopped any of them, and each took less than two minutes. |

</details>

<details>
<summary><b>How many heroes of each got to each place</b></summary>

|  | Heroes | all supplies | the Bell | the Candelabrum | the Book | the Amulet | won |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 60 | 60 | 60 | 60 | 60 | 55 | 47 |
| 2 | 60 | 60 | 60 | 59 | 59 | 58 | 56 |
| 3 | 60 | 60 | 60 | 59 | 59 | 58 | 56 |
| 4 | 195 | 194 | 194 | 194 | 194 | 193 | 191 |
| 5 | 260 | 260 | 260 | 260 | 260 | 260 | 260 |
| 6 | 552 | 552 | 552 | 552 | 552 | 552 | 552 |
| 7 | 213 | 213 | 213 | 213 | 213 | 213 | 212 |
| 8 | 1000 | 1000 | 1000 | 1000 | 1000 | 1000 | 1000 |

</details>

## How a version is judged

Random heroes of all roles play whole games from the first turn, one after another on 4 CPUs, for up to 5 minutes each. How many games there will
be is set before the first, and every one of them counts. Times are those of the games won.

Versions 6 and 7 were each to play 1,000 games in a row, all won and all within two minutes, and stopped at the first that wasn't. So their numbers
end with the game that failed. Three more games of version 6 are left out because the computer stood still in the middle of them. They were won too.

## 1,000 games in a row

**Version 0.18.2 won 1,000 of 1,000 games on 27 December 2026, every one within two minutes.** A game that was lost or took longer would have ended
the run, as it did for 0.17.1 and 0.18.1. The heroes were random, 76 or 77 of each role, and were shared out over four computers with 4 CPUs each.
NetHack's own log says of every game that it ascended, and that no weapon, armor or animal product was used.

A win took 23.2 s on average, from the start of the program to its end. Eleven took more than a minute, and the slowest took 114.5 s. That is close to
the limit, so another 1,000 may well have a game that takes longer.

Three of the games were played again, as the computer had fallen asleep in the middle of each for about ten minutes. That was the rule from before the
first one. All three were won both times. One of them took a third start, as its second was stopped by mistake after 23 seconds.

Under a full moon NetHack gives every hero a little more luck. The moon was full from 23 to 26 December 2026. Versions 1 to 7 were played on those days,
and the 1,000 games on the day after, without that luck.

## How it wins without armor

Any% stands on armor: it brings the hero to the Amulet with an armor class of -28, and lower is better. Here it stays at 10. In its place come:

- **Another body.** The hero wishes for wands of polymorph and turns into a jabberwock, whose claws need no weapon. While it lasts, its health is
  lost first.
- **Health.** Some thirty potions of full healing.
- **Not being seen.** Two blows in three miss a hero who is invisible, if they come from something that can't see that.
- **Seeing what isn't seen.** The Wizard of Yendor is invisible at times, and steals the Amulet. A potion shows him.
- **Tools for the last five levels.** Boulders all around keep the crowd off on the first. Wands of teleportation free the hero from what has
  swallowed it on the second. A camera's flash blinds the worst of those on the fifth.
- **Artifacts of other roles' quests.** Depending on the hero's alignment, one halves what a blow does, or keeps magic off.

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
