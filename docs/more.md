# More about ascend

## What you see

NetHack, with the copies on its map: where they went, where they died, and the way of the one the game went on as. A bigger terminal shows
more: a panel in plain words from 120 columns, the stages and the route from 33 rows, and a wall of copies from 170 columns. It needs 80 by
24.

| | |
| --- | --- |
| `./ascend --plain` | NetHack alone, without the copies on its map |
| `./ascend --pick` | You choose who she is |
| `./ascend --help` | All options |

Ctrl-C stops it.

## A game of your own

`./ascend nethack` starts your own NetHack 5.0 and wins it. `./ascend --attach` takes over one that already runs in another terminal. When
it is won you read its end by yourself, and after Ctrl-C it goes on from where it was taken over.

- Many systems still have NetHack 3.6, which it cannot read.
- It cannot play with `number_pad` or with drawn symbols such as DECgraphics.
- Do not use `--finish` with a game you care about: in v0.3.0 the game is lost if it is not won.
- It cannot play on a public server, for there the game runs on another machine.

## One life

`./ascend --rules one-life` plays without copies, saves or fishing for wishes. She has not won that way yet.

## When a game gets stuck

It gives up after 5 minutes, or when you press Ctrl-C. Then it names a short text file, `not-won.txt`, that says where she got stuck and
what the copies tried. It holds no name, folder or machine of yours. If you open an issue, please paste it there.

## Windows

Run `wsl --install -d Ubuntu-24.04` once, and then the two lines inside it.

## What it keeps and what it asks

`get.sh` downloads one file for your machine and starts nothing. You can also take it from
[the releases](https://github.com/Savid/nethack-ascend/releases) yourself. The file holds NetHack 5.0.1 too. It keeps its game in `~/.local/share/ascend`, apart from any other you have. Its one call home asks
nethack.org whether a newer NetHack is out. Each release lists the checksums of its files in `SHA256SUMS`.
