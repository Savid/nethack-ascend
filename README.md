# ascend

**Wins a game of NetHack in your terminal while you watch.**

```sh
sudo apt-get update && sudo apt-get install -y build-essential libncurses-dev curl git &&
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y &&
. "$HOME/.cargo/env" &&
git clone https://github.com/Savid/nethack-ascend &&
cd nethack-ascend && cargo build --release && target/release/ascend
```

You press nothing. A random hero starts on the first level, gets her gear, fetches the Amulet of Yendor and offers it on the Astral Plane.

It runs on x86-64 Linux, in a terminal of at least 80 by 24, and needs root for nothing but the packages above. The first time, it fetches
NetHack 5.0.1 from nethack.org and builds it.

## How it wins

It copies the game while it runs. Before anything risky it tries many ways at once, each in a copy of the game's process, and goes on as the
copy that came out best. One win takes thousands of copies. It is save-scumming, done very fast.

The hero knows only what a player could: what the screen showed her, and what her copies saw. Nothing reads the game's memory to learn from it,
nothing predicts its dice, and NetHack itself isn't changed. What to do is decided by plain rules. There is no AI model.

## More ways to run it

| | |
| --- | --- |
| `ascend` | A random hero, from the first turn to the end |
| `ascend --pick` | You choose who she is |
| `ascend nethack` | Your own NetHack 5.0, with your options |
| `ascend --attach` | Takes over a game you just started in another terminal, and hands it back won |
| `ascend --rules one-life` | One life and no copies. She does not win |

Ctrl-C stops it and leaves the game to you. `ascend --help` has the rest. Its NetHack lives in `~/.local/share/ascend`, apart from any other you
have, and removing that folder removes it.

It can't play on a public server: there the game runs on another machine, and there is nothing here to copy.

## How it is built

| Crate | |
| --- | --- |
| [`screen`](crates/screen) | Reads a NetHack terminal, walks and types |
| [`nethack`](crates/nethack) | The rules: what a player knows, and what to do next |
| [`engine`](crates/engine) | Runs one attempt: its copies, its saves, and what came of them |
| [`ascend`](crates/ascend) | The command: builds NetHack, copies its process, and shows the game |

What she may do is a [ruleset](crates/nethack/src/ruleset.rs), a few lines long. `any%` allows copies and fishing for wishes, `one-life` allows
neither, and the core enforces it. `scripts/lint` and `scripts/test` are what CI runs, and `scripts/games 20` plays whole games.

## License

[NetHack's General Public License](LICENSE), because the rules hold maps and tables that come from NetHack.
