# More about ascend

## What you see

NetHack as it's played, its copies, and how far there is to go. Your terminal has to be at least 80 by 24, and a bigger one shows more.

| | |
| --- | --- |
| `./ascend --plain` | NetHack alone, without the copies on its map |
| `./ascend --theme NAME` | How it looks. `--theme random` picks one, `./ascend --themes` lists what there is, and [themes](themes.md) says how to make one |
| `./ascend --pick` | You choose the hero |
| `./ascend --help` | All options |

Enter changes to the next theme at any moment, and Ctrl-C stops it.

## A game of your own

`./ascend nethack` starts your own NetHack 5.0 and wins it. `./ascend --attach` takes over one that already runs in another terminal. Once
it's won, the end is yours to read. If you press Ctrl-C, your game goes on from where it was taken over.

- It needs NetHack 5.0. Many systems still have 3.6.
- It can't play with these options: `number_pad`, drawn symbols such as DECgraphics, `menustyle:traditional` or `partial`,
  `statuslines:3`, `force_invmenu` and `!sortpack`.
- `--finish` ends the game for you once it's won.
- On a Mac, `--attach` only takes over a game that was started with `./ascend --open nethack`.
- It can't play on a public server, because the game runs on another machine there.

## One life

`./ascend --rules one-life` plays without copies, saves or fishing for wishes. No hero has won that way yet. Most die within seconds, so
you see it slowed down, in a minute at most, and Space shows it faster. The time on the screen is the real one.

## No wishscum

`./ascend --rules no-wishscum` plays with copies and saves, but no copy may try for a wish or pick the best of many new levels. The hero has
to live off what the dungeon holds. No hero has won that way yet: the rules end at the Castle, with its wand of wishing in hand, and even
that takes most of half an hour. Give it time with `--minutes 30`.

## When a game gets stuck

It gives up after 5 minutes, or when you press Ctrl-C. Then it tells you where to find `not-won.txt`, a short file that says
where the hero got stuck and what the copies tried. There's nothing about you in it. If you open an issue, please paste it there.

## Windows

Run `wsl --install -d Ubuntu-24.04` once, and then the two lines inside it.

## What it keeps and what it asks

`get.sh` only downloads the file for your machine. You can also take it from
[the releases](https://github.com/Savid/nethack-ascend/releases) yourself. The checksums are in `SHA256SUMS` there.

NetHack 5.0.1 is inside the file. `ascend` keeps it in `~/.local/share/ascend`, apart from any other you have. The only thing it looks up
online is whether nethack.org has a newer NetHack.
