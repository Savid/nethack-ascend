# nethack-ascend

**A random hero wins NetHack in your terminal, in about 20 seconds, while you watch.**

## Run it

```sh
curl -fsSL https://raw.githubusercontent.com/Savid/nethack-ascend/master/get.sh | sh
./ascend
```

You press nothing. It runs on Linux, on x86-64 and ARM.

## How it works

NetHack gives you one life. `ascend` gives its hero thousands.

1. **Copy.** It copies the whole running game, up to 199 times at once.
2. **Try.** Each copy tries something different: a fight, a step, a sip from a fountain.
3. **Keep.** The game goes on as the copy that did best, and the others are thrown away.
4. **Repeat** until the hero has ascended. One win takes thousands of copies.

This isn't a fair way to play: it's save-scumming, done very fast. The game itself is plain, unchanged NetHack 5.0.1, and `ascend` only knows
what's on the screen, in the game and its copies.

It can also win [a game of your own](docs/more.md#a-game-of-your-own), or [play with a single life](docs/more.md#one-life), and lose. There's
[more here](docs/more.md): the options, Windows, and what to do when a game gets stuck.

<sub>[NetHack's General Public License](LICENSE), because the rules hold maps and tables that come from NetHack.</sub>
