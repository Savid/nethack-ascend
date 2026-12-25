# nethack-ascend

**A random hero wins NetHack in your terminal, in about 20 seconds, while you watch.**

NetHack is a dungeon game from 1987 that few of its players ever win. Winning it is called ascending.

<p align="center"><picture>
<source media="(prefers-reduced-motion: reduce)" srcset="docs/win-still.svg">
<img src="docs/win.svg" width="100%" alt="NetHack gives its hero one life. To win, the hero fetches an Amulet from 49 levels down and takes it up to the gods. ascend copies the running game, each copy tries its luck, and the best one goes on. This game was won in 20.6 seconds with 5,818 copies, of which 179 died.">
</picture></p>

## Run it

```sh
curl -fsSL https://raw.githubusercontent.com/Savid/nethack-ascend/master/get.sh | sh
./ascend
```

You press nothing, but Enter changes how it looks, and a large window shows more. It runs on Linux and on Macs.

## How it works

NetHack gives you one life. `ascend` gives its hero thousands.

1. **Copy.** It copies the whole running game, hundreds of times at once.
2. **Try.** Each copy tries its luck: at a fight, a step, a sip from a fountain.
3. **Keep.** The game goes on as the copy that did best, and the others are thrown away.
4. **Repeat** until the hero has ascended.

This isn't a fair way to play: it's save-scumming, done very fast. The game itself is plain, unchanged NetHack 5.0.1, and `ascend` only knows
what's on the screen, in the game and its copies.

[Round by round](docs/rounds.md), its rules get better at it.

Have a NetHack 5.0 of your own? `./ascend nethack` wins that one.

<sub>[NetHack's General Public License](LICENSE), because the rules hold maps and tables that come from NetHack.</sub>
