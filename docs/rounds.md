<!-- Written by scripts/rounds out of docs/rounds/*.toml. -->
# Rounds

**How good can a hero get at NetHack? Change one thing in the rules, play many games, keep the change if it helps, and go again.** That is called
hill climbing: each round tries a step, and takes it only if it leads up. Rounds that came to nothing stay in the log.

There are three hills, because there are three rulesets: ways to play that allow the hero less and less.

## any%

The hero may try anything, in thousands of copies of the game, and wishes for the best gear there is. Nearly every hero wins, so each round looks for a rare place where some get stuck, and frees them.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="rounds/charts/any-dark-phone.svg">
<source media="(max-width: 600px)" srcset="rounds/charts/any-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="rounds/charts/any-dark.svg">
<img src="rounds/charts/any-light.svg" width="100%" alt="259 of 260 games won. Now for the few who get stuck. Round 1, write where nothing lies: tries won from a saved moment went from 3 of 20 to 19 of 20, fresh games won from 256 of 260 to 260 of 260, kept. Round 2, step into the water&#x27;s portal: tries won from a saved moment went from 7 of 20 to 17 of 20 and 4 of 20 to 20 of 20, fresh games won from 258 of 260 to 259 of 260, kept, as an exception. Round 3, supplies that run out: tries won from a saved moment went from 1 of 20 to 20 of 20 and 9 of 20 to 20 of 20 and 0 of 20 to 20 of 20, fresh games won from 258 of 260 to 259 of 260, kept.">
</picture>

[The numbers, and what was tried](rounds/any.md)

## No wishscum

Copies again, but the hero may not fish for wishes, and has to live off what the dungeon holds. No hero has won this way yet, so what counts is how far they get.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="rounds/charts/no-wishscum-dark-phone.svg">
<source media="(max-width: 600px)" srcset="rounds/charts/no-wishscum-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="rounds/charts/no-wishscum-dark.svg">
<img src="rounds/charts/no-wishscum-light.svg" width="100%" alt="Furthest yet: the Candelabrum. No hero has won yet. Version 002aef9, 23 heroes, and how many got how far: hero level 10 17, hero level 14 7, 20 floors down 3. Version 58dcb46, 11 heroes, and how many got how far: hero level 10 7, hero level 14 4, 20 floors down 2, past Medusa 1, at the Castle 1. Version 1265130, 22 heroes, and how many got how far: hero level 10 16, hero level 14 10, 20 floors down 6, past Medusa 1. Version fb39376, 17 heroes, and how many got how far: hero level 10 15, hero level 14 7, 20 floors down 9, past Medusa 5, at the Castle 5, wand of wishing 3. Version 4351305, 7 heroes, and how many got how far: hero level 10 7, hero level 14 3, 20 floors down 3, past Medusa 1, at the Castle 1, wand of wishing 1. Version 00e1d17, 7 heroes, and how many got how far: hero level 10 5, hero level 14 3, 20 floors down 4, past Medusa 3, at the Castle 2, wand of wishing 1, the Valley 1. Version e22b359, 22 heroes, and how many got how far: hero level 10 22, hero level 14 10, 20 floors down 19, past Medusa 6, at the Castle 6, wand of wishing 1, the Bell 1, the Valley 1. Version 7e81b22, 25 heroes, and how many got how far: hero level 10 22, hero level 14 17, 20 floors down 21, past Medusa 13, at the Castle 12, wand of wishing 4, the Bell 3, the Valley 1. Version e5e9618, 11 heroes, and how many got how far: hero level 10 11, hero level 14 3, 20 floors down 11, past Medusa 8, at the Castle 8, wand of wishing 1, the Valley 1. Version 699a4b5, 26 heroes, and how many got how far: hero level 10 25, hero level 14 16, 20 floors down 23, past Medusa 17, at the Castle 17, wand of wishing 7, the Bell 2, the Valley 6. Version e5399b8, 27 heroes, and how many got how far: hero level 10 25, hero level 14 14, 20 floors down 24, past Medusa 24, at the Castle 24, wand of wishing 13, the Bell 3, the Valley 9, the Candelabrum 1. Version 7c9f983, 18 heroes, and how many got how far: hero level 10 17, hero level 14 11, 20 floors down 17, past Medusa 14, at the Castle 14, wand of wishing 8, the Bell 2, the Valley 3. Version c535d38, 25 heroes, and how many got how far: hero level 10 25, hero level 14 16, 20 floors down 25, past Medusa 22, at the Castle 22, wand of wishing 15, the Bell 9, the Valley 7, the Candelabrum 2. Version 5489cba, 15 heroes, and how many got how far: hero level 10 15, hero level 14 9, 20 floors down 14, past Medusa 9, at the Castle 9, wand of wishing 7, the Bell 5, the Valley 3.">
</picture>

[The numbers, and what was tried](rounds/no-wishscum.md)

## One life

No copies, no saves and no second chance, as people play it. No hero has won this way yet, and no round has been played for it here.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="rounds/charts/one-life-dark-phone.svg">
<source media="(max-width: 600px)" srcset="rounds/charts/one-life-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="rounds/charts/one-life-dark.svg">
<img src="rounds/charts/one-life-light.svg" width="100%" alt="No round played yet. This hill is still ahead.">
</picture>
