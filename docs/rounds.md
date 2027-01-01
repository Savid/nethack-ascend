<!-- Written by scripts/rounds out of docs/rounds/*.toml. -->
# Can a program win NetHack?

NetHack is a dungeon game that few people ever win. The hero must go down some 50 floors, take the Amulet and carry it all the way back up. `ascend` is a program that plays it by itself.

**With retries and wishes it wins nearly every game. With one life, the way people play, it hasn't won yet.**

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="rounds/charts/now-dark-phone.svg">
<source media="(max-width: 600px)" srcset="rounds/charts/now-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="rounds/charts/now-dark.svg">
<img src="rounds/charts/now-light.svg" width="100%" alt="Anything goes: 1,000 of 1,000 games won. It may retry each move, keep the best try, and wish for any item it wants. That was version 0.16.0, each in less than a minute, with the luck of a full moon. Later versions lost five games. No weapons, armor or meat: 1,000 of 1,000 games won. The same retries and wishes, but the hero is bare-handed, naked and vegan. That was version 0.18.2, each in less than two minutes. No later version has played 1,000 yet. No fishing for wishes: 38 of 130 games won. It may retry moves, but not to pile up wishes. It lives off what it finds. Most games get down to the Amulet, and most are lost on the way back up. One life: No win yet. Every move counts, and death is the end. That&#x27;s how people play it. It can play this way, but how far it gets isn&#x27;t measured yet.">
</picture>

## Is it getting better?

**Yes.** These are the first games counted under each set of rules, from 24 December 2026 on, and the newest.

<picture>
<source media="(max-width: 600px) and (prefers-color-scheme:dark)" srcset="rounds/charts/better-dark-phone.svg">
<source media="(max-width: 600px)" srcset="rounds/charts/better-light-phone.svg">
<source media="(prefers-color-scheme: dark)" srcset="rounds/charts/better-dark.svg">
<img src="rounds/charts/better-light.svg" width="100%" alt="Anything goes, games won within a minute, first and by version 0.16.0: 505 of 520 at first, 1,000 of 1,000 now. No weapons, armor or meat, games won: 47 of 60 at first, 1,000 of 1,000 now. No fishing for wishes, games that got past halfway down: 0 of 56 at first, 128 of 130 now.">
</picture>

## The details

What was changed on the way, and all the numbers:

- [Anything goes](rounds/any.md) (any%)
- [No weapons, armor or meat](rounds/unarmed-naked-vegan.md) (unarmed, naked, vegan)
- [No fishing for wishes](rounds/no-wishscum.md) (no wishscum)
