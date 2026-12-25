<!-- Written by scripts/rounds out of no-wishscum.toml. -->
# No wishscum

[All rulesets](../rounds.md)

Copies again, but the hero may not fish for wishes, and has to live off what the dungeon holds. No hero has won this way yet, so what counts is how far they get.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/no-wishscum-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/no-wishscum-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/no-wishscum-dark.svg">
<img src="charts/no-wishscum-light.svg" width="100%" alt="Furthest yet: the Candelabrum. No hero has won yet. Version 002aef9, 23 heroes, and how many got how far: hero level 10 17, hero level 14 7, 20 floors down 3. Version 58dcb46, 11 heroes, and how many got how far: hero level 10 7, hero level 14 4, 20 floors down 2, past Medusa 1, at the Castle 1. Version 1265130, 22 heroes, and how many got how far: hero level 10 16, hero level 14 10, 20 floors down 6, past Medusa 1. Version fb39376, 17 heroes, and how many got how far: hero level 10 15, hero level 14 7, 20 floors down 9, past Medusa 5, at the Castle 5, wand of wishing 3. Version 4351305, 7 heroes, and how many got how far: hero level 10 7, hero level 14 3, 20 floors down 3, past Medusa 1, at the Castle 1, wand of wishing 1. Version 00e1d17, 7 heroes, and how many got how far: hero level 10 5, hero level 14 3, 20 floors down 4, past Medusa 3, at the Castle 2, wand of wishing 1, the Valley 1. Version e22b359, 22 heroes, and how many got how far: hero level 10 22, hero level 14 10, 20 floors down 19, past Medusa 6, at the Castle 6, wand of wishing 1, the Bell 1, the Valley 1. Version 7e81b22, 25 heroes, and how many got how far: hero level 10 22, hero level 14 17, 20 floors down 21, past Medusa 13, at the Castle 12, wand of wishing 4, the Bell 3, the Valley 1. Version e5e9618, 11 heroes, and how many got how far: hero level 10 11, hero level 14 3, 20 floors down 11, past Medusa 8, at the Castle 8, wand of wishing 1, the Valley 1. Version 699a4b5, 26 heroes, and how many got how far: hero level 10 25, hero level 14 16, 20 floors down 23, past Medusa 17, at the Castle 17, wand of wishing 7, the Bell 2, the Valley 6. Version e5399b8, 27 heroes, and how many got how far: hero level 10 25, hero level 14 14, 20 floors down 24, past Medusa 24, at the Castle 24, wand of wishing 13, the Bell 3, the Valley 9, the Candelabrum 1. Version 7c9f983, 18 heroes, and how many got how far: hero level 10 17, hero level 14 11, 20 floors down 17, past Medusa 14, at the Castle 14, wand of wishing 8, the Bell 2, the Valley 3. Version c535d38, 25 heroes, and how many got how far: hero level 10 25, hero level 14 16, 20 floors down 25, past Medusa 22, at the Castle 22, wand of wishing 15, the Bell 9, the Valley 7, the Candelabrum 2. Version 5489cba, 15 heroes, and how many got how far: hero level 10 15, hero level 14 9, 20 floors down 14, past Medusa 9, at the Castle 9, wand of wishing 7, the Bell 5, the Valley 3.">
</picture>

## The versions

| Version | What changed | What stopped most heroes |
| --- | --- | --- |
| [002aef9](https://github.com/Savid/nethack-ascend/commit/002aef9) | The first version that played whole games. | They looked for hidden doors for thousands of turns, and starved. |
| [58dcb46](https://github.com/Savid/nethack-ascend/commit/58dcb46) | Fights on a walk or a dig are tried in copies too. Heroes shoot and cast. | Nobody told them of the food, armor and weapons they walked past. |
| [1265130](https://github.com/Savid/nethack-ascend/commit/1265130) | Heroes are told what lies on the floor. | They stood on the level drawn as the game Rogue, whose stairs were taken for food, till the game ended. |
| [fb39376](https://github.com/Savid/nethack-ascend/commit/fb39376) | Levels are explored without copies while nothing is near. | The same level, a pack with no letter left for the wand of wishing, and nothing more to do once its wishes were spent. |
| [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) | The Quest for its Bell, a way through the Valley and on to the ritual. | The level drawn as Rogue still. Few games, as the next version came soon. |
| [00e1d17](https://github.com/Savid/nethack-ascend/commit/00e1d17) | The level drawn as the game Rogue is read right. A full pack makes room. | One was the first in the Valley. The rules sent it back for the Quest, which cannot be reached from there. |
| [e22b359](https://github.com/Savid/nethack-ascend/commit/e22b359) | A hero goes on past the Castle at any level, leaves a Quest without an errand in it, and prays when turning to stone. | Fights on the way from 15 to 20 floors down, at level 10 to 13. One had the first Bell of a whole game. |
| [7e81b22](https://github.com/Savid/nethack-ascend/commit/7e81b22) | After the wand a hero jumps back up for the Bell, with a ring of polymorph control made of a junk ring. Heroes go past Medusa from level 10, and run no more up and down one staircase. | Standing still, mostly at the Castle. A Knight took the wand, went back up and had the Bell, the first to do so. |
| [e5e9618](https://github.com/Savid/nethack-ascend/commit/e5e9618) | A hero with a pick-axe and something to open the Castle goes straight down from the 12th floor. A Wizard breaks the bridge by a spell. Ten more classes know their way through the Quest, and nobody stands still over a credit card. | The Castle. Who broke its bridge stood before the gate. |
| [699a4b5](https://github.com/Savid/nethack-ascend/commit/699a4b5) | A hero with a bag in its pack stays on the Castle's chest to open it, where it used to step off each time. One with a wand of polymorph makes an instrument for the drawbridge out of spare tools. After the ritual heroes know a way to the Amulet. | Hunger, above Medusa and at the Castle, and the mazes of Gehennom. |
| [e5399b8](https://github.com/Savid/nethack-ascend/commit/e5399b8) | Heroes search where people fell, whose corpses hide bugles, pick-axes and rations. Who has nothing to dig with goes to the end of the Mines. The first wish of the Castle's wand is for scrolls of charging, and Vlad is swallowed whole. In Gehennom an empty wand of digging is zapped on until its last hole comes. Heroes of 3dc6e7c are counted here too: they play the same up to the Valley. | With the wand few came back up for the Bell. The first Candelabrum was lost to an older save. |
| [7c9f983](https://github.com/Savid/nethack-ascend/commit/7c9f983) | A hero with the wand jumps up to the Quest's own level, keeps its last wish through hunger and stays above Medusa till it has the Bell. Any hero goes for the Bell once it can choose its body. A line goes on from what it won, hungry or not. | playing now |
| [c535d38](https://github.com/Savid/nethack-ascend/commit/c535d38) | The first wish is for a magic marker. With it a hero writes scrolls of charging, of genocide against the minotaurs, and the two for the jump up to its Quest. Every hero goes to the end of the Mines first, and straight down to the Castle with an instrument alone. From here on a machine makes 82% more copies a second, and a game may take 18 minutes where it took 30. | playing now |
| [2873a46](https://github.com/Savid/nethack-ascend/commit/2873a46) | A hero leaves the Castle as soon as it has its two wishes, and wrests the last one above Medusa. Blank scrolls become scrolls of charging. One that starves makes a new body of itself, and one with the Bell finds its way out of the Quest. | playing now |
| [5489cba](https://github.com/Savid/nethack-ascend/commit/5489cba) | A line that stands at a wall goes back to an early save for what the wall asks for, on other dice and through other levels. The minotaurs are written out of the world first, and candles that a flame lit are put out. | playing now |
| [9c86f67](https://github.com/Savid/nethack-ascend/commit/9c86f67) | A hero swallows its Quest's nemesis whole as a purple worm, comes out of the Quest through the walls, and is through the Castle within seconds on its way back down with the Bell. In the mazes below nobody stands still any more, and a line that begins again has dice of its own. | playing now |

<details>
<summary><b>All numbers</b></summary>

| Version | Date | Heroes | hero level 10 | hero level 14 | 20 floors down | past Medusa | at the Castle | wand of wishing | the Bell | the Valley | the Candelabrum | won |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [002aef9](https://github.com/Savid/nethack-ascend/commit/002aef9) | 2026-12-25 | 23 | 17 | 7 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| [58dcb46](https://github.com/Savid/nethack-ascend/commit/58dcb46) | 2026-12-25 | 11 | 7 | 4 | 2 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| [1265130](https://github.com/Savid/nethack-ascend/commit/1265130) | 2026-12-25 | 22 | 16 | 10 | 6 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| [fb39376](https://github.com/Savid/nethack-ascend/commit/fb39376) | 2026-12-25 | 17 | 15 | 7 | 9 | 5 | 5 | 3 | 0 | 0 | 0 | 0 |
| [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) | 2026-12-25 | 7 | 7 | 3 | 3 | 1 | 1 | 1 | 0 | 0 | 0 | 0 |
| [00e1d17](https://github.com/Savid/nethack-ascend/commit/00e1d17) | 2026-12-25 | 7 | 5 | 3 | 4 | 3 | 2 | 1 | 0 | 1 | 0 | 0 |
| [e22b359](https://github.com/Savid/nethack-ascend/commit/e22b359) | 2026-12-25 | 22 | 22 | 10 | 19 | 6 | 6 | 1 | 1 | 1 | 0 | 0 |
| [7e81b22](https://github.com/Savid/nethack-ascend/commit/7e81b22) | 2026-12-25 | 25 | 22 | 17 | 21 | 13 | 12 | 4 | 3 | 1 | 0 | 0 |
| [e5e9618](https://github.com/Savid/nethack-ascend/commit/e5e9618) | 2026-12-25 | 11 | 11 | 3 | 11 | 8 | 8 | 1 | 0 | 1 | 0 | 0 |
| [699a4b5](https://github.com/Savid/nethack-ascend/commit/699a4b5) | 2026-12-25 | 26 | 25 | 16 | 23 | 17 | 17 | 7 | 2 | 6 | 0 | 0 |
| [e5399b8](https://github.com/Savid/nethack-ascend/commit/e5399b8) | 2026-12-25 | 27 | 25 | 14 | 24 | 24 | 24 | 13 | 3 | 9 | 1 | 0 |
| [7c9f983](https://github.com/Savid/nethack-ascend/commit/7c9f983) | 2026-12-25 | 18 | 17 | 11 | 17 | 14 | 14 | 8 | 2 | 3 | 0 | 0 |
| [c535d38](https://github.com/Savid/nethack-ascend/commit/c535d38) | 2026-12-25 | 25 | 25 | 16 | 25 | 22 | 22 | 15 | 9 | 7 | 2 | 0 |
| [2873a46](https://github.com/Savid/nethack-ascend/commit/2873a46) | 2026-12-25 | playing now |  |  |  |  |  |  |  |  |  |  |
| [5489cba](https://github.com/Savid/nethack-ascend/commit/5489cba) | 2026-12-25 | 15 | 15 | 9 | 14 | 9 | 9 | 7 | 5 | 3 | 0 | 0 |
| [9c86f67](https://github.com/Savid/nethack-ascend/commit/9c86f67) | 2026-12-25 | playing now |  |  |  |  |  |  |  |  |  |  |

</details>

## Practice, from starts set up by hand

The later stretches are tried first with heroes that were put near them, at level 14 and with good gear. One that dies goes on from a save, as in the whole games. This says that a way works, not how often a hero from the first turn will get through.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/no-wishscum-by-hand-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/no-wishscum-by-hand-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/no-wishscum-by-hand-dark.svg">
<img src="charts/no-wishscum-by-hand-light.svg" width="100%" alt="Starts set up by hand. From Medusa&#x27;s level to the Castle&#x27;s wand: 1 of 24 before, 16 of 24 now. From the wand through the Valley: 2 of 8 before, 7 of 8 now. The Book of the Dead: 0 of 10 before, 5 of 7 now. The ritual: 0 of 10 before, 9 of 9 now.">
</picture>

| Stretch | Before | Now | In version |
| --- | --- | --- | --- |
| From Medusa's level to the Castle's wand | 1 of 24 | 16 of 24 | [00e1d17](https://github.com/Savid/nethack-ascend/commit/00e1d17) |
| From the wand through the Valley | 2 of 8 | 7 of 8 | [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) |
| The Book of the Dead | 0 of 10 | 5 of 7 | [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) |
| The ritual | 0 of 10 | 9 of 9 | [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) |

## How a version is judged

Random heroes play whole games from the first turn, on 2 of a machine's 4 CPUs. What counts is what a hero reached in the first 30 minutes; a
game ends sooner if it gets no further for 10. The next version is made from what stopped the most heroes of the one before.

**A dozen games is a small sample.** All kinds of heroes come up by chance, so versions differ by luck too.

[58dcb46](https://github.com/Savid/nethack-ascend/commit/58dcb46) was no clear step on from [002aef9](https://github.com/Savid/nethack-ascend/commit/002aef9), though in replays from saved moments heroes lasted twice as long. With [1265130](https://github.com/Savid/nethack-ascend/commit/1265130) they wore much better
armor: the middle armor class at the furthest point went from 7 to 0, and lower is better. Hunger still ended lives in most games.

In practice, from starts set up by hand, a Samurai, a Valkyrie or a Barbarian brought the Bell back in 9 of 14 tries with [5b1402b](https://github.com/Savid/nethack-ascend/commit/5b1402b), and the ten other classes in 17 of 30, with a wand of polymorph in the pack. One Valkyrie who has a horn got from the ritual to the Amulet in 4 of 8 tries with [699a4b5](https://github.com/Savid/nethack-ascend/commit/699a4b5).

Tried and dropped: asking for more health and better armor before each depth. Heroes only fell behind, as they grow by what they meet.
