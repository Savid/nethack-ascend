# More about ascend

## What you see

NetHack as it's played, its copies, and how far there is to go. Your terminal has to be at least 80 by 24, and a bigger one shows more.

| | |
| --- | --- |
| `./ascend --plain` | NetHack alone, without the copies on its map |
| `./ascend --theme NAME` | How it looks. `--theme random` picks one, `./ascend --themes` lists what there is, and [themes](themes.md) says how to make one |
| `./ascend --pick` | You choose the hero |
| `./ascend --help` | All options |

What stays in the terminal is a poster of the hero, or without colors (`NO_COLOR=1`) the time each part of the way took. A file or a pipe
gets three lines of text. Under it stands what NetHack's own log says.

Enter changes to the next theme at any moment, and Ctrl-C stops it. A win takes up to 1 GB of memory while it lasts, and longer than 20
seconds on fewer than 4 cores.

If the picture is torn, your terminal draws some signs two cells wide. `LC_ALL=C ./ascend` does without them.

## A game of your own

`./ascend nethack` starts your own NetHack 5.0 and wins it. `./ascend --attach` takes over one that already runs in another terminal. Once
it's won, the end is yours to read. If you press Ctrl-C, your game goes on from where it was taken over.

- It needs NetHack 5.0, one you built or Homebrew's. Many systems still have 3.6.
- Linux packages of 5.0 run as a group of their own, and only root may look into them. On Arch, start `nethack` by itself, and then
  `sudo ./ascend --attach` in another terminal. Those of Fedora and Alpine can't be taken over.
- It can't play with every option, `number_pad` and DECgraphics among them, and says so. It can't tell when your own `SYMBOLS` or `BIND`
  lines are in its way.
- A hero who is already in Gehennom is often not won.
- NetHack writes the win into its record like any other. It's `ascend`'s win, so please don't enter it anywhere.
- `--finish` ends the game for you once it's won.
- On a Mac, `--attach` only takes over a game that was started with `./ascend --open nethack`.
- It can't play on a public server, because the game runs on another machine there.

## Why the hero scribbles in the dust

NetHack takes its dice from one long row, and copies of one moment all stand at the same place in it. So each copy first uses up a few: it
writes in the dust, or it wishes for "5 wet wet wet blessed smoky potions". Speedrunners call that luck manipulation. No copy sees the dice,
only what comes of them. A hero that goes on from a save uses up more each time, so that its first copies don't try over again what those of the
life before did. It only counts the lives: nothing in the program reads the dice, or works out what they will be.

## Without weapons, armor or meat

NetHack keeps count of what its players do without, and calls that conducts. `ascend` can win under them too:

| | |
| --- | --- |
| `./ascend --rules unarmed-naked-vegan` | No weapon ever strikes a blow, no armor is ever put on, and the hero eats nothing that comes from an animal |
| `./ascend --conduct atheist,petless` | Any% without what you name there. It goes with the rules above too |
| `./ascend --conducts` | Lists all that you can name |

The hero wishes for magic in place of armor, and fights as a jabberwock. After every move NetHack itself is asked, by its `#conduct`, what is
still kept. A copy that broke something counts as dead and never goes on. At the end NetHack writes what was kept into its log, and `ascend`
prints that line.

For a game of your own, start it with `OPTIONS=nudist` if the hero is to wear nothing, and with `OPTIONS=pettype:none` for no pet.

## One life

`./ascend --rules one-life` plays without copies, saves or fishing for wishes. No hero has won that way yet. Most die within seconds, so
you see it slowed down, in about a minute, and Space shows it faster. The time on the screen is the real one.
With a game of your own it plays a copy: when the hero dies, your game still stands where it was.

## No wishscum

`./ascend --rules no-wishscum` has one rule beside those of any%: **no fishing for wishes.** Copies, saves and the luck of copies may be used for
everything else. NetHack stays unchanged, the hero knows only what a player could and what copies saw, and nothing reads or foresees the dice.

**A hero has only the wishes that the game hands over:** three at most from the wand in the Castle's chest, one from Vlad's throne, the one that the
Amulet grants whoever first picks it up, and one from a magic lamp, should he find such a lamp. Another wand of wishing that he comes across grants him
its wishes too. He asks no fountain and no other throne, and never wishes for more wishes. No copy makes a wish. Copies help with one of them alone, the
last wish left in the Castle's wand, which comes loose about once in 120 zaps. That wand alone is recharged, and once. The hero reads that scroll
himself, and NetHack puts one charge in, never more. So far no hero has used a lamp.

**With other things copies do choose by luck,** and both wins so far were played that way. The hero pays what it costs, and the game goes on as the copy
that did best:

- One zap of polymorph changes a pile of old scrolls into others. Up to 512 copies zap first, mostly for scrolls of charging, but also for maps,
  teleports, genocide, taming, and what lifts a curse. The same goes for a spare ring that becomes one of polymorph control, a tool that becomes a
  pick-axe or an instrument for the Castle's drawbridge, and old wands, armor or potions that become better ones.
- A ring of polymorph turns whoever wears it into something else about once in 100 turns, and a hero who also wears a ring of polymorph control says
  into what. So a ring of polymorph gives him one new body after the other, and no wand has to be charged for that. Copies make the ring out of a
  spare one if he has none, wear it for up to 24 turns when he needs a body, and the game goes on as one that changed. From the Castle's wand on he
  keeps it on. A win says so in its record: "in bodies by a ring of polymorph that copies wore", with the number of times.
- Copies read a scroll of charging first, up to 256 of them, so a wand is nearly always filled to the brim. They wrest the last charge from other empty
  wands too, find an officer with a bugle, and write scrolls of a kind the hero does not know yet, which seldom works.
- After a fight or a walk the game goes on as the best copy, and what it holds counts too, also where a monster happened to leave something.

A wand of wishing is not among these. No hero looks for one beside the Castle's or tries to make one, and no copy is chosen for holding one. But one
that a hero comes across, as in a shop or where a monster died, is used, from the version after 0.20.0 on. He zaps it himself once the Castle's wand is
used up, without copies and without a recharge. If a wand he doesn't know turns out to be one, he makes that wish at once. A win names it, with the
number of wishes: "by wishes of a wand that was not the Castle's".

On the way down no copy is the first on a new level: the hero goes there himself and gets the level that he gets. From the ritual on, which opens the
way to the Amulet, copies may go first in hell and on the Planes, and the game goes on from the one that fared best. In the Dungeon above hell the
hero stays the first, as a magic lamp may lie there. A win that used it says how many times: "from the best of copies that came first to a level".

A trick that NetHack allows, but may not have meant to, is named in the record of each win that used it, also from the version after 0.18.3 on.

Vlad's own throne grants one wish for certain, to whoever sits on it long enough. The hero sits there himself till it does, and no copy sits or
tells when it will. He asks no other throne and no fountain. After a death the game goes back to a save, and where the throne has not granted its wish
yet he may sit there again. No save is picked for that, and no hero holds more than one such wish.

On the way up with the Amulet the hero may become a tengu, and copies wait for its own teleport to the stairs of a level the hero already knows. That
only moves the hero, and the turns it waits pass in the game.

Nobody can teleport on the level where the Amulet lies, nor on the last one, the Astral Plane, but monsters that covet a relic, and an arch-lich is
one of those. So a hero in an arch-lich's body can: with a wand or a scroll of teleportation, or by a power of its own. This ruleset does so on both
levels, to the temple and to the altars, and makes the wand out of old ones if it has none. NetHack 5.0 allows it unchanged, but may not have meant
to. A win that used it says so in its record, with the number of times: "ascended, as an arch-lich that teleported on the Amulet's level" or "that
teleported on the Astral Plane".

The same holds for six levels on the way up: the three of the Wizard's Tower, the Valley, the Castle and Medusa's. A hero with the Amulet that has the
power itself becomes an arch-lich there and teleports towards the stairs up. One copy asks the game first whether it has that power. A hero without it
does so by a scroll or a charge of the wand, as long as it has more than one. A win tells of it: "that teleported on its way up, where the level bars
it".

Some heroes teleport now and then by themselves, as from something they ate. In an arch-lich's body that happens on barred levels too, and copies
then go on from where one came down well. A win tells of that apart: "that teleported by chance where the level bars it".

A lawful hero that holds a long sword and passes a fountain may get Excalibur, which NetHack gives once in a game to one that dips the sword there.
Copies dip, and the game goes on as one that got it. A demon out of the water may offer a wish as well: a copy that is asked for one ends there, and
is never the one that goes on. A win tells of the sword: "with Excalibur from the best of copies that dipped a sword".

A line that begins again from a save knows what the lines before it, and their copies, saw of the levels in that save. A win tells on how many of
them it knew stairs by that alone: "by stairs that only a line before it had found".

**Two heroes have won a whole game that way so far,** each in a little over three hours. Most get to the Castle and take its wand of wishing, and some come back with
the Candelabrum. Give it time with `--minutes 30`, for which it takes up to 2 GB of memory. A longer game needs more, some 2 MB for each save:
one had 600 MB after two hours, and one 2 GB after five. Both were played with fewer copies at once than you get, which takes less.

## When a game gets stuck

It gives up after 5 minutes, or sooner if the hero gets nowhere, and tells you where to find `not-won.txt`. That's a short file about where
the hero got stuck and what the copies tried. There's nothing about you in it. If you open an issue, please paste it there.

## Windows

Run `wsl --install -d Ubuntu-24.04` once, and then the two lines inside it.

## What it keeps

`get.sh` only downloads the file for your machine. You can also take it from
[the releases](https://github.com/Savid/nethack-ascend/releases) yourself. The checksums are in `SHA256SUMS` there.

NetHack 5.0.1 is inside the file. `ascend` keeps it in `~/.local/share/ascend`, apart from any other you have, and looks nothing up online.
To remove it all, delete `ascend` and that folder.

`cargo build --release` builds it from source. That one fetches and builds NetHack when it first starts, which takes `make`, a C compiler and
the headers of ncurses. `scripts/release` shows how to put a NetHack inside.
