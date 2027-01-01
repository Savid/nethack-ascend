<!-- Written by scripts/rounds out of no-wishscum.toml. -->
# No wishscum

[All rulesets](../rounds.md)

**Where it stands: more than half of the games are still not won.** Of 26 heroes of the newest version, 59, 14 failed to win within ten minutes. The version before it played the same 26 heroes, and failed with 18. In all its games version 58 failed with 78 of 104. Twelve heroes of version 59 won, each from the first turn on. The quickest took 2 minutes and 33 seconds, and the next 4 minutes and 12 seconds. Version 58 won one in 3 minutes and 1 second. Up to version 56 it was 3 wins in about 930 whole games, and none of them in less than two and a half hours.

**What stops them now** is spread over the whole way. Three of the 14 never had the Amulet. Two had it and never got past the town of the demon Orcus, deep in hell, three were stopped between that town and the way out of hell, and one on the last stretch to the top of the dungeon. Five were lost on the last five levels: one on the Plane of Air, two on the next two, and two on the last of all.

There is one rule: no fishing for wishes. A hero has only the wishes that the game hands over: the Castle's wand with its one recharge, Vlad's throne, a magic lamp that it finds, and the Amulet. It may still use copies of the game, and their luck, for everything else. For example, up to 512 copies zap a pile of old scrolls, and the game goes on as the one that made the best new ones. [The rules](../more.md#no-wishscum) say it in full.

The way to win leads down past Medusa to the Castle, and on through hell. On the way the hero collects three things, the Bell, the Candelabrum and the Book. A ritual with them opens the floor of the Amulet. Then it's all the way back up, and through five last levels.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="charts/no-wishscum-dark-phone.svg">
<source media="(max-width: 600px)" srcset="charts/no-wishscum-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="charts/no-wishscum-dark.svg">
<img src="charts/no-wishscum-light.svg" width="100%" alt="25 of 26 heroes now get the Book in time. Version 1: 0 of 23. Version 2: 0 of 11. Version 3: 0 of 22. Version 4: 0 of 17. Version 5: 0 of 7. Version 6: 0 of 7. Version 7: 0 of 22. Version 8: 0 of 25. Version 9: 0 of 11. Version 10: 0 of 26. Version 11: 0 of 27. Version 12: 0 of 18. Version 13: 0 of 25. Version 15: 0 of 36. Version 16: 0 of 17. Version 17: 0 of 13. Version 18: 0 of 32. Version 19: 1 of 17. Version 20: 0 of 6. Version 21: 0 of 30. Version 22: 0 of 30. Version 23: 0 of 16. Version 24: 0 of 10. Version 25: 0 of 9. Version 26: 1 of 34. Version 27: 8 of 30. Version 28: 7 of 28. Version 29: 11 of 29. Version 30: 2 of 13. Version 31: 1 of 25. Version 32: 3 of 15. Version 33: 0 of 5. Version 34: 2 of 4. Version 35: 2 of 9. Version 37: 1 of 3. Version 41: 13 of 29. Version 42: 6 of 17. Version 46: 24 of 38. Version 48: 8 of 9. Version 49: 12 of 29. Version 51: 35 of 48. Version 52: 7 of 11. Version 53: 10 of 17. Version 56: 25 of 48. Version 57: 22 of 26. Version 58: 95 of 104. Version 59: 25 of 26.">
</picture>

## The versions

<details>
<summary><b>What was changed in each, and what stopped most heroes</b></summary>

|  | Version | What was changed | What stopped most heroes |
| --- | --- | --- | --- |
| 1 | [002aef9](https://github.com/Savid/nethack-ascend/commit/002aef9) | The first version that played whole games. | They looked for hidden doors for thousands of turns, and starved. |
| 2 | [58dcb46](https://github.com/Savid/nethack-ascend/commit/58dcb46) | Fights on a walk or a dig are tried in copies too. Heroes shoot and cast. | Nobody told them of the food, armor and weapons they walked past. |
| 3 | [1265130](https://github.com/Savid/nethack-ascend/commit/1265130) | Heroes are told what lies on the floor. | They stood on the level drawn as the game Rogue, whose stairs were taken for food, till the game ended. |
| 4 | [fb39376](https://github.com/Savid/nethack-ascend/commit/fb39376) | Levels are explored without copies while nothing is near. | The same level, a pack with no letter left for the wand of wishing, and nothing more to do once its wishes were spent. |
| 5 | [4351305](https://github.com/Savid/nethack-ascend/commit/4351305) | The Quest for its Bell, a way through the Valley and on to the ritual. | The level drawn as Rogue still. Few games, as the next version came soon. |
| 6 | [00e1d17](https://github.com/Savid/nethack-ascend/commit/00e1d17) | The level drawn as the game Rogue is read right. A full pack makes room. | One was the first in the Valley. The rules sent it back for the Quest, which cannot be reached from there. |
| 7 | [e22b359](https://github.com/Savid/nethack-ascend/commit/e22b359) | A hero goes on past the Castle at any level, leaves a Quest without an errand in it, and prays when turning to stone. | Fights on the way from 15 to 20 floors down, at level 10 to 13. One had the first Bell of a whole game. |
| 8 | [7e81b22](https://github.com/Savid/nethack-ascend/commit/7e81b22) | After the wand a hero jumps back up for the Bell, with a ring of polymorph control made of a junk ring. Heroes go past Medusa from level 10, and run no more up and down one staircase. | Standing still, mostly at the Castle. A Knight took the wand, went back up and had the Bell, the first to do so. |
| 9 | [e5e9618](https://github.com/Savid/nethack-ascend/commit/e5e9618) | A hero with a pick-axe and something to open the Castle goes straight down from the 12th floor. A Wizard breaks the bridge by a spell. Ten more classes know their way through the Quest, and nobody stands still over a credit card. | The Castle. Who broke its bridge stood before the gate. |
| 10 | [699a4b5](https://github.com/Savid/nethack-ascend/commit/699a4b5) | A hero with a bag in its pack stays on the Castle's chest to open it, where it used to step off each time. One with a wand of polymorph makes an instrument for the drawbridge out of spare tools. After the ritual heroes know a way to the Amulet. | Hunger, above Medusa and at the Castle, and the mazes of Gehennom. |
| 11 | [e5399b8](https://github.com/Savid/nethack-ascend/commit/e5399b8) | Heroes search where people fell, whose corpses hide bugles, pick-axes and rations. Who has nothing to dig with goes to the end of the Mines. The first wish of the Castle's wand is for scrolls of charging, and Vlad is swallowed whole. In Gehennom an empty wand of digging is zapped on until its last hole comes. Heroes of 3dc6e7c are counted here too: they play the same up to the Valley. | With the wand few came back up for the Bell. The first Candelabrum was lost to an older save. |
| 12 | [7c9f983](https://github.com/Savid/nethack-ascend/commit/7c9f983) | A hero with the wand jumps up to the Quest's own level, keeps its last wish through hunger and stays above Medusa till it has the Bell. Any hero goes for the Bell once it can choose its body. A line goes on from what it won, hungry or not. | The Castle's drawbridge. Of 14 heroes who came there, 8 had an instrument to play on, which lowers it, and 7 of those took the wand. Of the 6 without one, 1 did. |
| 13 | [c535d38](https://github.com/Savid/nethack-ascend/commit/c535d38) | The first wish is for a magic marker. With it a hero writes scrolls of charging, of genocide against the minotaurs, and the two for the jump up to its Quest. Every hero goes to the end of the Mines first, and straight down to the Castle with an instrument alone. | Not counted. In trials that began at the Castle, heroes stayed among its soldiers for the wand's last wish, which takes some 120 tries, and died there. |
| 14 | [2873a46](https://github.com/Savid/nethack-ascend/commit/2873a46) | A hero leaves the Castle as soon as it has its two wishes, and wrests the last one above Medusa. Blank scrolls become scrolls of charging. One that starves makes a new body of itself, and one with the Bell finds its way out of the Quest. | Dropped after one game, for a fault: it wrote the scrolls for the way up first, and had no ink left for the one that rids the mazes of minotaurs. |
| 15 | [5489cba](https://github.com/Savid/nethack-ascend/commit/5489cba) | A line that stands at a wall goes back to an early save for what the wall asks for, on other dice and through other levels. The minotaurs are written out of the world first, and candles that a flame lit are put out. | The Quest's portal. Copies had put it on the wrong level, and of 21 heroes with the wand 9 looked for it for more than 4 minutes. |
| 16 | [9c86f67](https://github.com/Savid/nethack-ascend/commit/9c86f67) | A hero swallows its Quest's nemesis whole as a purple worm, comes out of the Quest through the walls, and is through the Castle within seconds on its way back down with the Bell. In the mazes below fewer stand still, and a line that begins again has dice of its own. | The mazes below the Valley, and for some heroes a way to the wand that led to the wrong part of the Castle. |
| 17 | [567a7b0](https://github.com/Savid/nethack-ascend/commit/567a7b0) | A tengu says where a scroll of teleportation takes it: a hero in that body leaps past the mazes, from Vlad's Tower to the Wizard's. A copy that falls to another level plays no more, as what it saw there was written on the map of the level above. Whoever holds the Candelabrum makes no trip back. | The way from the Candelabrum to the Book. The three who had the one in time spent the rest of their game in the mazes below. |
| 18 | [2916626](https://github.com/Savid/nethack-ascend/commit/2916626) | The ritual is tried by copies first, which tell what is cursed, and the hero lifts it. The Wizard is swallowed, and what he stole is taken up again. Candles that burn are put out on the way, and the level of the Quest's portal is read in the game's own overview. | The Wizard. All four heroes with the Candelabrum ended before him, the two that were looked at with no charge left to change into what wakes and swallows him. |
| 19 | [d75a676](https://github.com/Savid/nethack-ascend/commit/d75a676) | Heroes write maps for the mazes of Gehennom, and copies read one on every level. With the Bell they are back in the Valley within a minute, and copies swallow the Quest's nemesis wherever they meet him. | Eight of 17 never came to the Valley. |
| 20 | [3b12325](https://github.com/Savid/nethack-ascend/commit/3b12325) | The priests of the Sanctum are tamed: a scroll of taming, read in confusion, comes out of a pile of old scrolls and wands that one zap changes. A save on which line after line dies at once is left alone. | It had only six games, as the next version came soon. |
| 21 | [16dcf9b](https://github.com/Savid/nethack-ascend/commit/16dcf9b) | Heroes fly over the middle of the Quest where they can, and leave its relic lying. The Castle's tower is searched to its end, and a level drawn in letters no longer holds anyone. | Of 14 heroes in the Valley 3 got the Candelabrum in time. |
| 22 | [b9aadd7](https://github.com/Savid/nethack-ascend/commit/b9aadd7) | The hero follows the Quest's enemy upstairs, and finds the Bell where he fell: 20 of 22 came out with it, 16 before. | Ten of 30 never came to the Castle. |
| 23 | [2f064f4](https://github.com/Savid/nethack-ascend/commit/2f064f4) | Blank and old scrolls become scrolls of charging right after the Castle, and copies read a scroll of genocide before the hero does. | Nine of 16 never came to the Valley. |
| 24 | [d46bf20](https://github.com/Savid/nethack-ascend/commit/d46bf20) | A line that stands 20 floors down without an instrument goes back at once. Heroes pay Asmodeus what he asks. | It had only ten games, as the next version came soon. |
| 25 | [a7f222d](https://github.com/Savid/nethack-ascend/commit/a7f222d) | Heroes keep a save on each plane they come to, and five standstills in the Quest are gone. | It had only nine games, as the next version came soon. |
| 26 | [41da165](https://github.com/Savid/nethack-ascend/commit/41da165) | A hero in the Valley leaps straight to the levels that may have Vlad's Tower. | Of 20 heroes in the Valley 10 got the Candelabrum in time. |
| 27 | [bfbf6ca](https://github.com/Savid/nethack-ascend/commit/bfbf6ca) | Vlad's Tower and the Wizard cost fewer charges, and heroes cross the Plane of Water by leaps from bubble to bubble. | Eight of 30 heroes got the Book in time, and none did the ritual: at least three stood where it is done without the candles for it. |
| 28 | [5aaccba](https://github.com/Savid/nethack-ascend/commit/5aaccba) | A hero with the Castle's wand fights soldiers there in a lich's body, and keeps each wish it was granted. | Seven of 28 heroes got the Book in time. Three did the ritual, one of them in under four minutes, and none got the Amulet. |
| 29 | [f2c8f3a](https://github.com/Savid/nethack-ascend/commit/f2c8f3a) | A hero without the ritual's candles goes back to Vlad's Tower for them, and copies tell which relic is cursed, so that the hero can free it. | Eleven of 29 heroes got the Book in time. Two did the ritual, both later, and neither got the Amulet. |
| 30 | [bb3a9ff](https://github.com/Savid/nethack-ascend/commit/bb3a9ff) | A hero who has done the ritual goes for the Amulet at once in a lich's body, and eats on the way up. | It was closed early, after 13 finished games, as version 31 can go on from the ritual to the Amulet. |
| 31 | [d790521](https://github.com/Savid/nethack-ascend/commit/d790521) | In tries from saves, a hero who had done the ritual got the Amulet 4 times out of 5. It climbs on past Orcus as a black dragon. Games of a1fa582, which only changes the way up with the Amulet, count here too. | Too few charges of polymorph for hell: 19 heroes came into the Valley, and 7 of them had the Candelabrum in time. A Priest did the ritual, and found no way to the Amulet in three hours. |
| 32 | [16f5ba1](https://github.com/Savid/nethack-ascend/commit/16f5ba1) | The way from the Valley to Vlad's Tower takes fewer charges, and a hero whom Juiblex made ill gets off his level before the cure. Games of 9de08fb, which lifts the curse from a relic sooner, count here too. | Too few charges still: 11 heroes came into the Valley, and 5 of them had the Candelabrum in time. |
| 33 | [bc3d939](https://github.com/Savid/nethack-ascend/commit/bc3d939) | A hero digs down from Juiblex's level at once, and one that is a vampire keeps its pick-axe. | Four of its five heroes had the Bell, and two the Candelabrum in time. A Valkyrie did the ritual after 43 minutes and found no way to the Amulet in four and a half hours, when we ended her game. |
| 34 | [de55ec6](https://github.com/Savid/nethack-ascend/commit/de55ec6) | Copies wrest the last wish of the Castle's wand, and a hero who was refused something with nobody near waits before it asks again. | Two had the Book of the Dead in time. A Samurai took the Amulet later, and we ended his game without a win. |
| 35 | [211fce7](https://github.com/Savid/nethack-ascend/commit/211fce7) | Heroes go further for scrolls, buy them and look behind each door for them, wear armor whose name they don't know, and are fast sooner. | The way from the Valley to the Book. Its Knight was the first to take the Amulet in a whole game, and to come out of the dungeon with it. |
| 36 | [e6dc698](https://github.com/Savid/nethack-ascend/commit/e6dc698) | Copies count the charges of the wand of polymorph, which heroes often took for one more than there were, and a hero with charges left asks the Amulet for potions that lift it up through the levels. | One finished game, as version 37 came soon. Its Barbarian had the Book of the Dead after two and a half minutes, and never did the ritual. |
| 37 | [d46f3c4](https://github.com/Savid/nethack-ascend/commit/d46f3c4) | All spare paper becomes scrolls of charging where there's no ink, and a hero takes off boots that make it float. Games of c152b85, which only changes what a dragon does and the way up with the Amulet, count here too. | Only three finished games, as version 38 came soon. |
| 38 | [f10f140](https://github.com/Savid/nethack-ascend/commit/f10f140) | A hero who owes a shop nothing digs its way out through the floor. Games of f9c6af5 are of this version too, in which a game always goes on as the copy that was chosen. | Not counted. Heroes put their pick-axe down before a shop and didn't come back for it, so one in six had nothing to dig with 20 floors down. One of its Healers is the first hero to win a whole game. |
| 39 | [99a72f1](https://github.com/Savid/nethack-ascend/commit/99a72f1) | Heroes keep their pick-axe near shops, and know a scroll that lifts curses among those they made. Games of 82ba911, in which a hero notices the vibrating square as it steps on it, count here too. | One finished game, as version 40 came soon. Its Ranger came into the Valley. |
| 40 | [a699baa](https://github.com/Savid/nethack-ascend/commit/a699baa) | A hero with charges to spare climbs out of hell as a tengu, which teleports by itself, and gives up a bad visit to the Amulet's floor sooner, to begin it again. | One finished game, as version 41 came soon. Its Healer had the Candelabrum in time. |
| 41 | [13e4095](https://github.com/Savid/nethack-ascend/commit/13e4095) | A hero shut in a part of a maze digs its way out, a stretch at a time, and uses a cursed pick-axe or a mattock when it has nothing better. 71c6221, which only mends lives lost on the way up with the Amulet, is of this version too. | The way from the Book to the ritual. Given more time 18 had the Book, 4 did the ritual, and 3 of those took the Amulet. None won. |
| 42 | [b54747f](https://github.com/Savid/nethack-ascend/commit/b54747f) | In hell a hero goes back to the save that holds the most for the way: its charges, its scrolls, its body and its health. Before, only what it had reached counted. It played side by side with version 41, which is the same without this. | The same as version 41. Given more time 12 had the Book, 6 did the ritual, and 5 of those took the Amulet. None won. |
| 43 | [1771988](https://github.com/Savid/nethack-ascend/commit/1771988) | A hero with the Amulet climbs as a tengu that teleports at will, and lives no life twice with the same dice. On the Plane of Air it becomes an air elemental, with three times the health. Three small changes to it count here too. | Two games, played beside versions 41 and 42 for the way up. Not counted. |
| 44 | [1a7864f](https://github.com/Savid/nethack-ascend/commit/1a7864f) | A hero with the Book reads two scrolls for the vibrating square, where the ritual is done: one that shows it, and one that takes the hero there. One that comes past Orcus goes on as the copy that did. Games of 28d64da, in which a long game takes far less memory, count here too. | Not counted, as we ended most of its games within the hour for newer versions. Seven had the Book by then. |
| 45 | [87f590d](https://github.com/Savid/nethack-ascend/commit/87f590d) | A hero asks a wish for as many of a thing as it wants. With the Amulet it climbs by cursed maps, and by potions that lift it through the ceiling. | Not counted, as version 46 came minutes later. |
| 46 | [07e7b89](https://github.com/Savid/nethack-ascend/commit/07e7b89) | All of versions 42 to 45 together. | The way from the ritual to the Amulet. Given more time 32 had the Book, 23 did the ritual, and 10 of those took the Amulet. None won. |
| 47 | [fb6223c](https://github.com/Savid/nethack-ascend/commit/fb6223c) | A hero takes the relic of its Quest along and uses what it can do: Valkyries, Rogues and Wizards travel by theirs, a Tourist charges wands, and a Caveman sets crowds at each other. One that is shut in for good gives that up sooner. | One finished game, as version 48 came soon. |
| 48 | [9595847](https://github.com/Savid/nethack-ascend/commit/9595847) | A hero opens the hidden doors of the Amulet's floor by a wand of striking or the Bell, and keeps a charge for that. | Nine games, as version 49 came soon. Only one of them did the ritual within an hour. |
| 49 | [7914562](https://github.com/Savid/nethack-ascend/commit/7914562) | The rules of version 0.18.0. A hero keeps its candles together so that one turn puts them all out, and doesn't take the imitation a thief leaves for the Amulet. | One of its Archeologists is the second hero to win a whole game, later than the 18 minutes counted here. |
| 50 | [c17c34d](https://github.com/Savid/nethack-ascend/commit/c17c34d) | A hero learns from a scroll gone wrong that its paper is cursed, and frees its relics however often that failed before. | Seven games, as version 51 came soon. Four of its heroes had the Book in time. |
| 51 | [4dbd16d](https://github.com/Savid/nethack-ascend/commit/4dbd16d) | A fight is tried in 32 copies in place of 64, which leaves more time for the rest. A hero that is shut in on its first level starts again from its first save there, and one with a full pack drops what is of no more use. | The way from the ritual to the Amulet. Within an hour 26 of its 48 heroes did the ritual, and 10 had the Amulet. None won: 15 of the 39 that had their four hours came to the Amulet in that time. |
| 52 | [fe23ddc](https://github.com/Savid/nethack-ascend/commit/fe23ddc) | A hero that is weak with hunger eats in the middle of a fight. One with nothing to dig with turns a tool it can spare into a pick-axe, and one that flies lays its paper on the floor and turns it into scrolls there. | Eleven games, as version 53 came soon. |
| 53 | [ee4368d](https://github.com/Savid/nethack-ascend/commit/ee4368d) | On the Astral Plane a hero teleports to the altars as an arch-lich. Copies of a hero that is held or stands in lava get dice of their own, where one try was played 32 times before. Games of bed308d, in which a hero without a charge left tries an empty wand of teleportation there, count here too. | Seventeen games, as version 54 came soon. Six heroes were still playing with the Amulet when their machines were switched off, so how they would have ended isn't known. |
| 54 | [d713c3b](https://github.com/Savid/nethack-ascend/commit/d713c3b) | A hero that lacks what the ritual takes, such as candles, goes back to a save that has it. It lightens its pack before a leap, and the ordinary stairs are no longer taken for those to Vlad's Tower. Games of 739dda3, in which only the Castle's own wand may be used for wishes, count here too. | One game, as the machines were switched off. |
| 55 | [1e7d512](https://github.com/Savid/nethack-ascend/commit/1e7d512) | After the ritual copies go to the Amulet's floor first, each to one of its own, and the hero follows the one that took the Amulet. An arch-lich teleports to the temple there at will, which a win tells of. A hero that runs dry on the way to the Book goes back to a richer save, and one with the Amulet saves on each new height. Heroes that don't breathe walk through walls of water to where the ritual is done. A life that plays 500 times on one turn ends. | No whole games, as version 56 came soon. |
| 56 | [f911040](https://github.com/Savid/nethack-ascend/commit/f911040) | A hero no longer plays a way again that just failed from the same spot, and doesn't stand on one turn for minutes where every move looks deadly. In a new life, on other dice, it does try that way again. | The climb back up with the Amulet. Some weak heroes, such as Healers, didn't grow strong enough on the first levels in time. |
| 57 | [2bea511](https://github.com/Savid/nethack-ascend/commit/2bea511) | A hero wears a ring of polymorph, which gives it one new body after the other for no charge. On the last five levels it wears the Amulet, which is warm near the way on, and its copies tell each other where they have looked. It dips a long sword for Excalibur, keeps its scrolls dry and uncursed, and when a life is given up is told by the copies it made, not by the clock. About two hundred small changes in all. | Orcus' town in hell, on the way back up: ten of the 25 that didn't win were lost there. Nine didn't get as far as the ritual. |
| 58 | [d88c1c3](https://github.com/Savid/nethack-ascend/commit/d88c1c3) | A hero wishes for speed boots, keeps a cursed potion of gain level to rise over Orcus' town with, and teleports out of crowds on its Quest. In a new life it knows the stairs that its earlier lives had seen, and it begins no life again from a save that only led to the same end. Some 270 small changes in all. | Orcus' town in hell, on the way back up: 18 of the 78 that didn't win were lost there. The Plane of Air stopped 13, and 20 didn't get as far as the ritual. |
| 59 | [dbbe433](https://github.com/Savid/nethack-ascend/commit/dbbe433) | A hero that was robbed of what the ritual takes goes back to the newest save that has it, and gives up the hunt for the thief after 300 turns. With the Amulet it saves its last potion for Orcus' town, never goes back into hell once it is out, and begins no life weak on the last five levels while a better save is there. Shut in by a crowd on the Plane of Air it breaks out as a dragon. Some 90 small changes in all. | No one place: five of the 14 that didn't win were lost on the last five levels, five on the way out of hell with the Amulet, and three before they had it. |

</details>

<details>
<summary><b>How many heroes of each got to each place</b></summary>

|  | Heroes | hero level 10 | hero level 14 | 20 floors down | past Medusa | at the Castle | wand of wishing | the Bell | the Valley | the Candelabrum | the Book | the Amulet | won |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 23 | 17 | 7 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 2 | 11 | 7 | 4 | 2 | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 3 | 22 | 16 | 10 | 6 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| 4 | 17 | 15 | 7 | 9 | 5 | 5 | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| 5 | 7 | 7 | 3 | 3 | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| 6 | 7 | 5 | 3 | 4 | 3 | 2 | 1 | 0 | 1 | 0 | 0 | 0 | 0 |
| 7 | 22 | 22 | 10 | 19 | 6 | 6 | 1 | 1 | 1 | 0 | 0 | 0 | 0 |
| 8 | 25 | 22 | 17 | 21 | 13 | 12 | 4 | 3 | 1 | 0 | 0 | 0 | 0 |
| 9 | 11 | 11 | 3 | 11 | 8 | 8 | 1 | 0 | 1 | 0 | 0 | 0 | 0 |
| 10 | 26 | 25 | 16 | 23 | 17 | 17 | 7 | 2 | 6 | 0 | 0 | 0 | 0 |
| 11 | 27 | 25 | 14 | 24 | 24 | 24 | 13 | 3 | 9 | 1 | 0 | 0 | 0 |
| 12 | 18 | 17 | 11 | 17 | 14 | 14 | 8 | 2 | 3 | 0 | 0 | 0 | 0 |
| 13 | 25 | 25 | 16 | 25 | 22 | 22 | 15 | 9 | 7 | 2 | 0 | 0 | 0 |
| 15 | 36 | 36 | 29 | 33 | 27 | 26 | 23 | 19 | 13 | 3 | 0 | 0 | 0 |
| 16 | 17 | 17 | 13 | 16 | 11 | 11 | 8 | 5 | 4 | 0 | 0 | 0 | 0 |
| 17 | 13 | 12 | 10 | 12 | 10 | 10 | 8 | 7 | 6 | 4 | 0 | 0 | 0 |
| 18 | 32 | 32 | 21 | 28 | 21 | 21 | 18 | 13 | 10 | 3 | 0 | 0 | 0 |
| 19 | 17 | 17 | 14 | 16 | 14 | 14 | 12 | 9 | 9 | 2 | 1 | 0 | 0 |
| 20 | 6 | 6 | 6 | 6 | 5 | 5 | 4 | 4 | 4 | 0 | 0 | 0 | 0 |
| 21 | 30 | 29 | 24 | 30 | 25 | 25 | 22 | 17 | 14 | 3 | 0 | 0 | 0 |
| 22 | 30 | 30 | 20 | 27 | 20 | 20 | 19 | 18 | 15 | 2 | 0 | 0 | 0 |
| 23 | 16 | 16 | 12 | 15 | 14 | 13 | 12 | 10 | 7 | 2 | 0 | 0 | 0 |
| 24 | 10 | 10 | 10 | 10 | 10 | 10 | 9 | 9 | 8 | 3 | 0 | 0 | 0 |
| 25 | 9 | 9 | 7 | 9 | 9 | 9 | 7 | 7 | 7 | 2 | 0 | 0 | 0 |
| 26 | 34 | 34 | 31 | 34 | 30 | 29 | 27 | 23 | 20 | 10 | 1 | 0 | 0 |
| 27 | 30 | 29 | 26 | 29 | 28 | 28 | 27 | 23 | 21 | 15 | 8 | 0 | 0 |
| 28 | 28 | 28 | 27 | 28 | 25 | 25 | 25 | 25 | 25 | 17 | 7 | 0 | 0 |
| 29 | 29 | 29 | 26 | 29 | 27 | 27 | 24 | 25 | 21 | 16 | 11 | 0 | 0 |
| 30 | 13 | 13 | 13 | 13 | 13 | 13 | 12 | 11 | 10 | 6 | 2 | 0 | 0 |
| 31 | 25 | 25 | 23 | 25 | 22 | 22 | 21 | 20 | 19 | 7 | 1 | 0 | 0 |
| 32 | 15 | 15 | 13 | 15 | 14 | 14 | 13 | 13 | 11 | 5 | 3 | 0 | 0 |
| 33 | 5 | 5 | 4 | 5 | 5 | 5 | 4 | 4 | 3 | 2 | 0 | 0 | 0 |
| 34 | 4 | 4 | 4 | 4 | 4 | 4 | 4 | 4 | 4 | 3 | 2 | 0 | 0 |
| 35 | 9 | 8 | 8 | 8 | 7 | 7 | 7 | 7 | 7 | 5 | 2 | 0 | 0 |
| 37 | 3 | 3 | 3 | 3 | 2 | 2 | 2 | 2 | 2 | 2 | 1 | 0 | 0 |
| 41 | 29 | 29 | 26 | 29 | 28 | 28 | 24 | 24 | 25 | 17 | 13 | 2 | 0 |
| 42 | 17 | 17 | 17 | 17 | 17 | 17 | 17 | 17 | 17 | 12 | 6 | 1 | 0 |
| 46 | 38 | 37 | 36 | 37 | 35 | 35 | 34 | 33 | 32 | 26 | 24 | 4 | 0 |
| 48 | 9 | 9 | 9 | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 0 | 0 |
| 49 | 29 | 29 | 26 | 29 | 28 | 28 | 24 | 24 | 22 | 15 | 12 | 1 | 0 |
| 51 | 48 | 48 | 48 | 48 | 47 | 47 | 46 | 46 | 46 | 38 | 35 | 4 | 0 |
| 52 | 11 | 11 | 11 | 11 | 11 | 11 | 10 | 10 | 10 | 8 | 7 | 1 | 0 |
| 53 | 17 | 17 | 16 | 17 | 17 | 17 | 15 | 14 | 13 | 13 | 10 | 2 | 0 |
| 56 | 48 | 48 | 37 | 48 | 39 | 39 | 36 | 33 | 32 | 29 | 25 | 3 | 0 |
| 57 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 25 | 22 | 16 | 1 |
| 58 | 104 | 104 | 103 | 104 | 104 | 103 | 103 | 103 | 102 | 97 | 95 | 75 | 26 |
| 59 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 26 | 25 | 23 | 12 |

</details>

## Trials from saves

**These are not whole games.** Few heroes get far, so the later parts are also played on from saves. Unless it says otherwise, those heroes were put there by hand, strong and with good gear. This shows that a way works, not how often a hero from the first turn gets through.

| Part | Before | After | In version |
| --- | --- | --- | --- |
| From the ritual to the Amulet within 8 minutes, by 40 heroes saved in whole games | 10 of 40 | 22 of 40 | 55 ([1e7d512](https://github.com/Savid/nethack-ascend/commit/1e7d512)), of which only the first change was tried |
| From Medusa's level to the Castle's wand | 1 of 24 | 16 of 24 | 6 ([00e1d17](https://github.com/Savid/nethack-ascend/commit/00e1d17)) |
| From the wand through the Valley | 2 of 8 | 7 of 8 | 5 ([4351305](https://github.com/Savid/nethack-ascend/commit/4351305)) |
| The Book of the Dead | 0 of 10 | 5 of 7 | 5 ([4351305](https://github.com/Savid/nethack-ascend/commit/4351305)) |
| The ritual | 0 of 10 | 9 of 9 | 5 ([4351305](https://github.com/Savid/nethack-ascend/commit/4351305)) |

## The twelve wins of version 59

| | Time | Turns | Had the Amulet after | Lives lost on the way |
| --- | --- | --- | --- | --- |
| An orc Barbarian | 2:33 | 15,783 | 1:27 | 16 |
| A human Caveman | 4:12 | 16,818 | 2:06 | 19 |
| A dwarf Archeologist | 4:52 | 17,850 | 1:12 | 22 |
| An orc Wizard | 5:12 | 17,780 | 1:33 | 12 |
| A human Samurai | 5:45 | 12,838 | 2:08 | 27 |
| A human Knight | 6:10 | 19,209 | 1:56 | 41 |
| A human Monk | 6:10 | 13,341 | 2:09 | 40 |
| A human Tourist | 6:14 | 11,481 | 2:15 | 31 |
| A human Rogue | 6:32 | 14,468 | 4:39 | 39 |
| An orc Barbarian | 7:12 | 18,371 | 4:20 | 136 |
| A gnome Healer | 7:35 | 19,309 | 3:06 | 12 |
| A gnome Caveman | 9:58 | 16,284 | 5:37 | 53 |

Times are in minutes and seconds. Each was one game from its first turn to the win, and went back only to saves that it had made itself. They had four or five wishes each: two or three from the Castle's wand, one from the Amulet, and all but two heroes one from Vlad's throne.

These wins used more of what copies and lives can do than the first three did, and the record of each win says so:

- **A hero uses stairs that its earlier lives had seen.** When it goes back to a save, it knows what the lives before it saw of the levels in that save. Eleven of the twelve did, on two to sixteen levels. The quickest did not.
- Copies wore a ring of polymorph till it gave them the body they wanted, and the game went on as one of those, some 80 to 180 times in each game.
- From the ritual on copies went first onto new levels, and the hero followed the best of them, 8 to 20 times.
- Eleven teleported as an arch-lich on the Amulet's floor, where only certain monsters can, and ten on the last level of all.
- Ten had a teleport that happened by chance, in an arch-lich's body, on a level that bars it, and the game went on from where one came down well.
- The Knight got Excalibur: copies dipped the sword, and the game went on as one that had it.

The Knight had also picked up a second wand of wishing by chance, before it was known for one. It was never zapped, and its charge was still in it in every save.

The two quickest wins of all are the Barbarian's and one of version 58, a human Monk's in 3:01. The Monk had the Amulet after 1:43 and lost six lives. It used no stairs of earlier lives either. Copies changed its body by the ring 89 times and the Barbarian's 93 times, and both teleported as an arch-lich on the Amulet's floor and on the last level.

## The first three wins

| | A gnome Healer | A dwarf Archeologist | A human Tourist |
| --- | --- | --- | --- |
| Version | 38 | 49 | 56 |
| Time | 3 hours 7 minutes | 3 hours 15 minutes | 2 hours 30 minutes |
| Turns | 24,695 | 20,914 | 23,375 |
| Had the Amulet after | 24 minutes | 41 minutes | 76 minutes |
| Wishes | three from the Castle's wand, one from the Amulet | the same | the same, and one from Vlad's throne |

One version played each of them from the first turn to the last. Two tricks helped that NetHack may not have meant to allow. On the Amulet's floor only
certain monsters can teleport. All three heroes had taken the body of one, an arch-lich. The first two very likely came to the temple by a teleport that happened by
chance, and copies kept it because it landed well. The Tourist teleported on that floor at will, and once more on the last level of all. After the ritual copies had also
gone first onto six levels, and he followed the best of them. On the way up the Archeologist also teleported three times as a tengu, a monster that does so by itself now and then, and
copies waited for that. The Tourist had copies wait for it four times.

A dwarf Valkyrie ascended before all of them, but several versions had played her on from save to save. So she doesn't count.

## Versions 57 to 59 side by side

In each round two versions played the same 26 heroes, two of each class, for ten minutes. The games went on at the same time, on the same computers.

| Version | Heroes | the Book | the ritual | the Amulet | past Orcus' town | out of hell | past the Plane of Air | won | not won |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 57 | 26 | 22 | 17 | 16 | 6 | 5 | 1 | 1 | **25** |
| 58, the same heroes | 26 | 24 | 21 | 18 | 15 | 13 | 6 | 6 | **20** |
| 58 | 26 | 23 | 18 | 18 | 15 | 13 | 8 | 8 | **18** |
| 59, the same heroes | 26 | 25 | 24 | 23 | 21 | 18 | 16 | 12 | **14** |
| 58, all its games | 104 | 95 | 84 | 75 | 57 | 49 | 28 | 26 | **78** |

**Twelve wins against eight of the same heroes may be luck.** Version 58 played two more rounds, which it won 5 and 7 of 26 in. Of all its heroes who got past the Plane of Air 26 of 28 won, and of those of version 59 it was 12 of 16. In all its games, those of other rounds too, version 57 won 11 of 211 within ten minutes. How many they win with more time isn't measured.

More than a dozen versions between 56 and 59 played whole games too, and some of those won. They aren't in the tables, as they were tried and left, or went into the next one.

## After the first hour

The table of all versions ends after 18 minutes, when few have done the ritual yet. This is how far heroes got in their first hour, in the versions from 41 to 56
that had 25 games or more. Games that we ended sooner ourselves are left out.

| Version | Heroes | the Book | the ritual | the Amulet |
| --- | --- | --- | --- | --- |
| 41 | 26 | 16 | 3 | 3 |
| 46 | 38 | 32 | 23 | 7 |
| 49 | 25 | 16 | 8 | 5 |
| 51 | 48 | 42 | 26 | 10 |
| 56 | 43 | 28 | 20 | 14 |

**What stopped the most was the climb out of hell,** and after it the first of the last five levels. In version 51 the way from the ritual to the Amulet, one floor further
down, took more time than anything else. Since version 55 copies find that way first. Of version 51, 39 heroes had four hours or came to an end before. 15 of them had the Amulet by
then, and none won. Of version 56 it was 15 of 34, and one won.

Fewer heroes of version 56 got through the first levels. In replays from the same first turns it did as well as the version before. The games of version 51 were played
under NetHack's full moon, which gives a little luck, and on less busy computers. That may be why, but we don't know.

## How a version is judged

Random heroes play whole games from the first turn, on 2 of a computer's 4 CPUs. A game ends if it gets no further for some time, and what counts is what the hero
reached in the first 18 minutes. Up to version 12 it was 30 minutes, as the program was slower then. A hero that is far along may play on for
hours, but the charts and the table of all versions don't count what it reaches later.

From version 57 on it is ten minutes, and each game has one CPU. The heroes are two of each class, drawn before the round, and each game begins before their first move.

**A dozen games is a small sample.** All kinds of heroes come up by chance, so versions differ by luck too.

The newest release, 0.20.0, plays by the rules of version 59.
