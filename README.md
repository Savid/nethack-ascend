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
3. **Keep.** The game goes on as the copy that did best. The others are thrown away.
4. **Repeat** until she has ascended. One win takes thousands of copies.

**This is not a fair way to play.** It is save-scumming, done very fast, and even her gear is wished for that way. The game is a plain,
unchanged NetHack 5.0.1, though. She knows only what the screen shows her and her copies, nothing reads or predicts the dice, and plain
rules decide what to try. There is no AI model.

It can also win [a game of your own](docs/more.md#a-game-of-your-own), or [play fair and lose](docs/more.md#one-life).

**[More: options, Windows, and what to do when a game gets stuck](docs/more.md)**

<sub>[NetHack's General Public License](LICENSE), because the rules hold maps and tables that come from NetHack.</sub>
