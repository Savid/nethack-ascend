# Themes

A theme is how a win looks. `./ascend` takes `swarm`, `./ascend --theme trip` that one, `./ascend --theme random` any of them, and `./ascend --themes` lists them. Enter changes to the next one while it runs.

## Try one without playing

A recorded win lies in the repository, so nobody has to wait for a new one:

```sh
cargo run -- --replay crates/ascend/win.jsonl --theme swarm
```

| | |
| --- | --- |
| `--speed 3` | As fast as it goes on a fast machine: this win then takes 5 seconds |
| `--at 9` | Prints how it stood after 9 seconds, and no more |
| `LANG=C` in front | With letters only, as some terminals have them |
| `NO_COLOR=1` in front | Without colors |

`./ascend --record DIR` keeps a win of your own as `DIR/watch.jsonl`.

## Add one, or take one away

1. Write `crates/ascend/src/watch/themes/NAME.rs`. It has `SAYS`, a line for `--themes`, and `Look`, which is a `Theme`.
2. Add `NAME` to the list in [`themes/mod.rs`](../crates/ascend/src/watch/themes/mod.rs).

To take one away, undo both. `swarm` has to stay, because a window that is made smaller than 80 by 24 is drawn by it whatever the theme.

```rust
use crate::watch::canvas::{Canvas, Shades};
use crate::watch::ink::GAME;
use crate::watch::story::Story;

pub const SAYS: &str = "the time, and nothing else";

#[derive(Default)]
pub struct Look;

impl super::Theme for Look {
    fn draw(&mut self, story: &Story, _: Shades, c: &mut Canvas) {
        c.bold(1, 1, &format!("{:.1} s", story.time()), GAME);
    }
}
```

The tests turn this one down, since it doesn't say what goes on.

A theme draws the [`Story`](../crates/ascend/src/watch/story.rs): the legs, the hero, the copies, the depth, what goes on in words, and the
win. Once it's won, `story.leg()` is one past
the last leg. If it needs a fact that isn't there, the fact goes there and not into the theme. What two themes draw alike goes to
[`parts.rs`](../crates/ascend/src/watch/parts.rs), and a picture for any of them to `watch/art`. No theme uses a file of another.

### A picture

All themes draw from one set, [`watch/art`](../crates/ascend/src/watch/art). A picture is made of blocks: a cell holds two dots, one over
the other, each of any color. To add one:

1. Write `NAME-ROWS.txt`: the colors, a letter for each, an empty line, and then the dots, two lines to a row, with `.` where there is
   nothing. After a color may stand which part it is of, as in `m a946d8 cloak`, for a theme that lights one part after another.
2. Add it to the list in [`art.rs`](../crates/ascend/src/watch/art.rs), and to its sizes there.

Draw each size anew instead of shrinking one: at 6 rows only the outline and three shades of a color are left to tell a bell from a book.
Light falls from the left above. Terminals without that many colors, or with letters only, get what comes closest by themselves.

## What holds for each of them

- **Nothing is made up.** A theme has no clock, no dice and no other source than the story, and every number it shows of a win is a fact.
- **It can begin at any moment.** Enter may bring it on in the middle, and 2 seconds later it shows what it would have shown had it been on from
  the start. What it needs of the past is in the story, and it keeps no more itself than where its eye was.
- **It draws whatever legs the ruleset has.** They stand in [`ruleset.rs`](../crates/nethack/src/ruleset.rs), each with a name, a sentence,
  what ends it and perhaps a picture. There may be two or eight of them, they may end in another order, and there may be no copies.
- **The game never waits for it.** Drawing takes less time than a picture stands.
- **It works at 80 by 24 and any larger size**, without colors and with letters only.
- **It can be followed in a win of 6 seconds.** On each leg it says in words what goes on.
- **A run that isn't won ends on a page of its own**, with the hero, what killed it and how far it came. The base draws that, and a theme may have
  its own, as `lost`.
- **A time that is written is `story.time()`**, or `story.clock(at)`. A game without copies is shown more slowly than it was played, and
  `story.now` is the time of the show.
- **The win is seen** for 2 to 12 seconds, or till a key is pressed. What then stays in the terminal is the same for all themes:
  [`card.rs`](../crates/ascend/src/watch/card.rs) draws it.

`scripts/test` tries all of that for every theme in the list. The terminal, its size, the keys and the end are not a theme's to handle.
