//! What whoever watches a game sees beside it: a line that tells what is played, and a copy's game while the game itself stands still.
//! All of it goes to the terminal alone. The game knows nothing of it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

type Draw = Box<dyn Fn(&[u8]) + Send + Sync>;

pub struct Show {
    draw: Draw,
    /// Where its line is: under the game where the terminal has room, else over the game's messages.
    row: u16,
    began: Instant,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// What the hero is after.
    goal: String,
    /// How many copies were made.
    copies: u64,
    /// Whether the picture is a copy's.
    copy: bool,
    over: bool,
}

/// How often the line is drawn anew, which counts tenths of a second.
const TICK: Duration = Duration::from_millis(100);
/// The columns it may take.
const WIDE: usize = 79;

impl Show {
    /// Draws by `draw` on a terminal of so many `rows`.
    pub fn new(rows: u16, draw: impl Fn(&[u8]) + Send + Sync + 'static) -> Arc<Show> {
        let show = Arc::new(Show {
            draw: Box::new(draw),
            row: if rows > 24 { 25 } else { 1 },
            began: Instant::now(),
            now: Mutex::default(),
        });
        let ticks = Arc::downgrade(&show);
        std::thread::spawn(move || {
            while let Some(show) = ticks.upgrade() {
                let now = show.now();
                if now.over {
                    break;
                }
                (show.draw)(&show.line(&now));
                drop(now);
                drop(show);
                std::thread::sleep(TICK);
            }
        });
        show
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows the bytes that draw a whole screen, the game's or a copy's.
    pub fn picture(&self, picture: &[u8], copy: bool) {
        let mut now = self.now();
        if !now.over {
            now.copy = copy;
            (self.draw)(&[picture, &self.line(&now)].concat());
        }
    }

    /// Takes in what the engine tells of the attempt.
    pub fn hears(&self, kind: &str, event: &Value) {
        let mut now = self.now();
        match kind {
            "progress" => {
                let facts = &event["facts"];
                let goals = facts["goals"].as_array();
                let goal = goals.and_then(|g| g.iter().find(|g| g["key"] == facts["goal"]));
                if let Some(name) = goal.and_then(|g| g["name"].as_str()) {
                    now.goal = name.to_owned();
                }
            }
            "copies" => now.copies += event["made"].as_u64().unwrap_or_default(),
            _ => {}
        }
    }

    /// Ends the line, and leaves the game's last picture as it is.
    pub fn over(&self, last: Option<&[u8]>) {
        self.now().over = true;
        let clear = format!("\x1b7\x1b[{};1H\x1b[K\x1b8", self.row);
        (self.draw)(&[clear.as_bytes(), last.unwrap_or_default()].concat());
    }

    fn line(&self, now: &Now) -> Vec<u8> {
        let what = match (&*now.goal, now.copy) {
            ("ascension", true) => "climbing with the Amulet in copies first, here is one",
            ("ascension", false) => "climbs with the Amulet",
            (_, true) => "playing ahead in copies, here is one",
            ("", false) => "looks at the game",
            (goal, false) => &format!("goal: {goal}"),
        };
        let took = self.began.elapsed().as_secs_f64();
        let mut line = format!(" ascend {took:.1} s | {} copies | {what} ", now.copies);
        line.truncate(line.floor_char_boundary(WIDE));
        // Saves where the cursor is and in what colors, and brings both back.
        format!("\x1b7\x1b[{};1H\x1b[0;7m{line}\x1b[0m\x1b[K\x1b8", self.row).into_bytes()
    }
}

/// Does `work`, and counts the seconds it takes behind `what`, for whoever would take it for stuck.
pub fn busy<T>(what: &str, work: impl FnOnce() -> T + Send) -> T
where
    T: Send,
{
    use std::io::{IsTerminal, Write};
    let began = Instant::now();
    if !std::io::stdout().is_terminal() {
        println!("{what}");
        return work();
    }
    std::thread::scope(|scope| {
        let work = scope.spawn(work);
        loop {
            print!("\r{what}: {:.1} s", began.elapsed().as_secs_f64());
            let _ = std::io::stdout().flush();
            if work.is_finished() {
                println!();
                break work.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            }
            std::thread::sleep(TICK);
        }
    })
}
