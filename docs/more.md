# More about ascend

## What you see

NetHack, with the copies drawn on its map: where they went, where they died, and the path of the one that was kept. Your terminal has to be
at least 80 by 24, and a bigger one shows more. From 120 columns a panel explains what's going on, from 33 rows you see the stages and the
route, and from 170 columns a wall of copies.

| | |
| --- | --- |
| `./ascend --plain` | NetHack alone, without the copies on its map |
| `./ascend --theme NAME` | How it looks. `./ascend --themes` lists what there is, and [themes](themes.md) says how to make one |
| `./ascend --pick` | You choose the hero |
| `./ascend --help` | All options |

Ctrl-C stops it.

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

`./ascend --rules one-life` plays without copies, saves or fishing for wishes. No hero has won that way yet.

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
