# ascend

**Wins a game of NetHack in your terminal while you watch.**

```sh
cargo install --locked --git https://github.com/Savid/nethack-ascend
ascend
```

A random hero wakes up in the Dungeons of Doom, fetches everything she needs, and offers the Amulet of Yendor on the Astral Plane. You press
nothing. There is no language model in it, no server and no network once the game is built: just rules, and your own machine's cores.

## How it can win every time

It copies the running game. A copy of a NetHack process takes half a millisecond, so when something is risky she tries it in a few dozen
copies at once, and the copy that came out best becomes the game. That happens some thousands of times in one win.

She knows only what a player could: what the screen showed her, and what her copies saw when they went to look. Nothing reads the game's
memory to learn from it, and nothing reads or predicts its dice. NetHack itself is not changed at all.

So this is save-scumming, done very fast. It says nothing about how hard NetHack is for somebody with one life.

## What it needs

x86-64 Linux, [Rust](https://rustup.rs), a terminal of 80 columns by 24 rows or more, and what NetHack is built with: a C compiler, `make`
and the headers of ncurses (`sudo apt install build-essential libncurses-dev` on Debian and Ubuntu). It never needs root.

The first time, `ascend` fetches the source of NetHack 5.0.1 from nethack.org, checks its sum and builds it, which takes some ten seconds.
All of it is in `~/.local/share/ascend`, apart from any other NetHack you have. `rm -r ~/.local/share/ascend` removes it.

## Other ways to use it

| | |
| --- | --- |
| `ascend` | A random hero, from the first turn to the end |
| `ascend --pick` | You choose who she is, then it plays |
| `ascend nethack` | The same with a NetHack 5.0 of your own, and your own options |
| `ascend --open nethack` | A game for you to play, which `ascend --attach` in another terminal may take over later |
| `ascend --attach` | Takes over a game that already runs in another terminal, wins it, and hands it back |
| `ascend --rules one-life` | A hero with one life and no copies. She does not win |

Ctrl-C stops it and leaves the game to you where it stands. `ascend --help` lists the rest.

`--attach` works where Linux lets one process look into another (`kernel.yama.ptrace_scope` is 0). Elsewhere it tells you what to type
instead. It needs a game that began a moment ago: she plays from the first turn.

It cannot play on a public server. A game over ssh or telnet runs on the other machine, where there is nothing here to copy, and copying a
game is cheating there anyway. Please don't run bots where they are not welcome.

## Rulesets

A ruleset says what she may do, and what she does next. The limits are kept by the core, whatever a rule asks for.

| | Copies and saves | Fishing for wishes |
| --- | --- | --- |
| `any%` | yes | yes |
| `one-life` | no | no |

`any%` buys all of its gear with wishes: copies drink from a fountain until one of them meets a wish. `one-life` is a small start: she
explores, fights, eats and prays.

## How it is built

| Crate | |
| --- | --- |
| [`screen`](crates/screen) | Reads a NetHack terminal, walks, and types |
| [`nethack`](crates/nethack) | What a player knows, and what to do next: the rules |
| [`engine`](crates/engine) | One attempt at a game: its copies, its saves, and what came of them |
| [`ascend`](crates/ascend) | The command: builds NetHack, copies its process, and shows the game |

`nethack` and `engine` know nothing of processes or terminals, so games can run elsewhere: implement `engine::vms::Vms`.

```sh
scripts/lint       # what a push must pass, beside
scripts/test       # the tests: a few seconds
scripts/games 20   # whole games, and how many were won
```

## License

NetHack's own [General Public License](LICENSE): the rules hold tables and maps that come from NetHack, which is copyright 1985 to 2026 by
Stichting Mathematisch Centrum and M. Stephenson.
