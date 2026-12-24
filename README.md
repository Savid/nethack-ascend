# ascend

**Wins a game of NetHack in your terminal, in about 15 seconds, while you watch.**

```sh
curl -fL https://github.com/Savid/nethack-ascend/releases/latest/download/ascend-$(uname -s)-$(uname -m) -o ascend
chmod +x ascend && ./ascend
```

You press nothing. A random hero starts on the first level, wishes for her gear, fetches the Amulet of Yendor and offers it on the Astral
Plane. Now and then a game gets stuck: press Ctrl-C and run it again. It then names a short text file that says what went wrong. Nothing
in it is about you, and of your machine only how many CPUs it has. If you open an issue, please paste it there.

The file holds everything, NetHack 5.0.1 too, and the release lists its checksum. Its one call home asks nethack.org whether a newer
NetHack is out.

It runs on Linux, on x86-64 and 64-bit ARM. On both it has won on Ubuntu 22.04 and 24.04, Debian 12, Fedora 43 and Alpine 3.23. It runs on
Macs too, and has won on macOS 15 and 27 with Apple silicon. Fetch it there with `curl` as above: macOS blocks what a browser downloads and
Apple has not checked. It needs a terminal of 80 by 24 or more. It keeps its game in `~/.local/share/ascend`.

On Windows it runs in WSL: `wsl --install -d Ubuntu-24.04` once, and then the two lines inside it.

| `nproc` says | Random heroes who won | Time, on average | Slowest |
| --- | --- | --- | --- |
| 4 | 20 of 20 | 17 s | 26 s |
| 8 | 20 of 20 | 15 s | 22 s |

That was on a cloud machine's 2.6 GHz Xeon with nothing else running. A virtual Mac with 6 cores of an M6 won 150 of 150, in 9.5 s on average.
Its slowest took 197 s.

## How it wins

It copies the game while it runs. Before anything risky it tries many ways at once, each in a copy of the game's process, and goes on as the
copy that came out best. One win takes thousands of copies. It is save-scumming, done very fast.

That is also how she gets her gear. She drinks and sits in copies until one of them is granted a wish, and does so some 65 times a game.

The hero knows only what a player could: what the screen showed her, and what her copies saw. Nothing reads the game's memory to learn from
it, nothing predicts its dice, and NetHack itself isn't changed. What to do is decided by plain rules. There is no AI model.

## What you see

NetHack, with the copies on its map: where they went, where they died, and the way of the one the game went on as. While the game waits for
copies that play on elsewhere, you see six of those. Nothing of it is made up, and the game never waits for the picture.

A bigger terminal shows more. At 80 by 24 a line in place of NetHack's messages says what is tried. From 120 columns a panel tells it in plain
words, from 33 rows the stages and the route stand below, and from 170 columns there is a wall of copies. `./ascend --plain` shows NetHack alone.

## More ways to run it

| | |
| --- | --- |
| `./ascend` | A random hero, from the first turn to the end |
| `./ascend --plain` | NetHack is all you see |
| `./ascend --pick` | You choose who she is |
| `./ascend nethack` | Your own NetHack 5.0, with your options, but for `number_pad` and drawn symbols such as DECgraphics. Many systems still have 3.6, which it cannot read |
| `./ascend --attach` | Takes over a game you just started in another terminal, and hands it back won. On a Mac start that one with `./ascend --open nethack` |
| `./ascend --rules one-life` | One life and no copies. She does not win |

Ctrl-C stops it. A game of your own then goes on from where it was taken over. It can't play on a public server: there the game runs on another machine.

## License

[NetHack's General Public License](LICENSE), because the rules hold maps and tables that come from NetHack.
