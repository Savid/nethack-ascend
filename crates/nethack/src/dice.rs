//! Other dice. The game deals its dice from one stream, and what is done at one place in it comes out the same however the
//! hero came there, so copies differ by how much of the stream each uses up first. A turn's wait uses a few dice and takes a
//! turn. A letter written in the dust uses one, a line of them takes a turn or a few, and 100 letters a third of the time of
//! 100 waits.

use crate::geom::{Branch, Square};
use crate::legs::planes::gate;
use crate::machine::Step;
use crate::map::{Door, Level, Terrain, TrapKind};
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::state::{Form, State};
use crate::text::{Conditions, Load};

/// The most letters of a line: the game takes no more than 80 characters.
pub const LINE: usize = 77;
/// The most dice a request passes before its keys, of which it holds 256. The lines and the steps beside them take 22, and four sits 20.
pub const MOST: usize = 226;

/// Gives a copy `n` other dice in a body that cannot write, past the guard, which knows no names. What a ring of polymorph asks meanwhile no Escape
/// among them answers: a Knight who walked through the rock as a xorn became a giant eel by one, and left her helm and her shoes there.
pub async fn fidget(c: &mut Game, n: usize) -> Result<(), Halt> {
    let mut keys = Request::keys(c.state.fidget(n) + r"\e");
    if let Some(asks) = c.state.may_ask() {
        keys.stops_before(asks);
    }
    let request = keys.json();
    c.replay(vec![Step { request, expect: None }]).await.map(|_| ())
}

/// The lines that tell `n` where turns are dear: of ten letters at the most, which are a turn each, so that three do for a thousand. A line uses its
/// dice as it is given (`engrave.c` `doengrave`), and beside a foe the hand stops after a turn (`monster_nearby`), so there the first one is longer:
/// in some fights nothing after it made a difference, and 50 copies of each 512 played the same.
fn quick(n: usize, struck: bool) -> impl Iterator<Item = usize> {
    const TURN: usize = 10;
    const LONGER: usize = 7;
    let mut left = n;
    let mut more = if struck { n / TURN % LONGER * TURN } else { 0 };
    std::iter::from_fn(move || {
        let letters = left.checked_sub(1)? % TURN + 1;
        left = (left - letters) / TURN;
        Some(letters + std::mem::take(&mut more))
    })
}

/// A search, or what passes a turn. Beside a monster it has found the game searches only when the prefix tells it to, and a plain one took no
/// turn.
const SEARCH: &str = "ms";

impl State {
    /// The keys that write `n` letters in the dust and leave the hero where it stands, `None` where it cannot write. On a throne
    /// it writes on the floor beside.
    pub fn scrawl(&self, n: usize) -> Option<String> {
        // It answers whether to add to what is written there, and is taken for a letter where nothing is. The blank passes a
        // screen that waits. An Escape ends whatever a line or a step brought: a question takes the next line for its answer. A
        // potion broke on a hero as it wrote, was named "E-n ::::", and five seats of its race stood before a bag it never came
        // out of again.
        let line = |letters: usize| format!(r"E-n {}\r\e", ":".repeat(letters));
        let struck = self.pressed(1);
        // Copies of a life that begins again pass up to 800 dice more, which in long lines are more keys than a request holds.
        let short = struck || self.invoked() || self.course.dice > 0;
        let lines: String = if self.ruleset.finds_gear && short {
            quick(n, struck).map(line).collect()
        } else {
            (0..n).step_by(LINE).map(|from| line(LINE.min(n - from))).collect()
        };
        self.written(&lines)
    }

    /// The keys of one line of `n` letters, as many as fit on it, which takes one turn beside a foe: the hand stops after that, and the letters
    /// have used their dice by then.
    pub fn strewn(&self, n: usize) -> Option<String> {
        self.written(&format!(r"E-n {}\r\e", ":".repeat(n.min(LINE))))
    }

    /// Those that write some lines and leave the hero where it stands.
    fn written(&self, lines: &str) -> Option<String> {
        if !self.engraves() {
            return None;
        }
        if self.writes_here() {
            return Some(lines.to_owned());
        }
        let boulders = self.boulders();
        let free = |at: Square| self.bare(at) && self.monster_at(at).is_none() && !boulders.contains(&at);
        // A trap that has gone off hides under what lies on it, and the game then asks whether to step there. The Escape says no: a
        // Knight beside one wrote nothing at his fountain, and his copies made 77,000 tries on the same few dice.
        let clear = |at: Square| free(at) && !self.view.items.iter().any(|i| i.at == at);
        let beside = |fits: &dyn Fn(Square) -> bool| self.hero.at.around().find(|(_, at)| fits(*at));
        let (off, at) = beside(&clear).or_else(|| beside(&free))?;
        let pit = |l: &Level| {
            l.trap(self.hero.at)
                .is_some_and(|t| matches!(t.kind, TrapKind::Pit | TrapKind::SpikedPit))
        };
        // Out of a pit it stays out: a Rogue two squares from where a blast reaches the Wizard climbed out of hers, wrote, and stepped back in.
        if self.ruleset.finds_gear && self.level().is_some_and(pit) {
            return Some(format!(r"{}\e{lines}", off.key()));
        }
        let back = at.toward(self.hero.at)?;
        Some(format!(r"{}\e{lines}{}\e", off.key(), back.key()))
    }

    /// Whether it writes where it stands, and need not step aside for that, away from what it laid down there.
    pub fn writes_here(&self) -> bool {
        // Over what is burned into the floor no dust takes a letter: every copy made on the Castle's chest had the same dice, and so did
        // those of a Samurai that stood on some words in Gehennom for a minute.
        let burned = self.here("burned into") || self.found.scorched == Some((self.hero.place, self.hero.at));
        self.engraves() && self.bare(self.hero.at) && !burned
    }

    /// Whether a square is plain floor, which takes writing.
    pub fn bare(&self, at: Square) -> bool {
        let plain = |l: &Level| l.terrain(at) == Terrain::Floor && l.trap(at).is_none() && !l.veiled(at);
        self.level().is_some_and(plain)
    }

    /// `keys` after `n` dice more than the game has used, or after as many waits where the hero cannot write.
    pub fn shifted(&self, n: usize, keys: &str) -> Request {
        match self.scrawl(n).filter(|_| n > 0) {
            Some(lines) => Request::keys(lines + keys),
            None => Request::after(n as u16, keys),
        }
    }

    /// Whether it does so for want of a floor to write on.
    pub fn fidgets(&self) -> bool {
        self.ruleset.finds_gear && (self.hero.form.is_some() || self.kept_off()) && self.view.prompt.is_none()
    }

    /// Whether it has a hand for that, and the floor within its reach.
    pub fn engraves(&self) -> bool {
        let hands = self.hero.form.is_none_or(Form::hands);
        // On wings she reaches the floor. A Healer in another body with a ring of levitation on was taken for one, wrote nothing, and
        // made 60,000 tries on the same dice.
        let floats = self.hero.is(Conditions::LEVITATING);
        // Nor does it under so great a load (`engrave.c` `u_can_engrave`): a Valkyrie as a tengu played one life six times.
        let laden = self.hero.load >= Load::Overtaxed;
        // Nor on the bottom of the water, and out of a wall of it no step goes where it is to (`mkmaze.c` `water_friction`): the copies of a Rogue that were to
        // write on the floor beside one had the same dice in all of 38 lives.
        let wet = match self.underfoot() {
            Terrain::WaterWall => true,
            Terrain::Water | Terrain::Raised => !self.hero.floats(),
            _ => false,
        };
        let barred = self.ruleset.finds_gear && (laden || wet);
        hands && !barred && self.pack.free_hand() && !floats && !self.view.engulfed && !self.kept_off()
    }

    /// Whether somebody holds it, and with that its arms, or it is in lava: it cannot write there (`engrave.c` `can_reach_floor`,
    /// `u_can_engrave`). All copies of one in an owlbear's hug had the same dice, and in 14 of 30 games without armor somebody hugged her.
    fn kept_off(&self) -> bool {
        /// Whoever has a hug for an attack (`monsters.h` `AT_HUGS`).
        const HUGGERS: [&str; 9] = [
            "couatl",
            "guardian naga",
            "python",
            "owlbear",
            "carnivorous ape",
            "rope golem",
            "pit fiend",
            "kraken",
            "salamander",
        ];
        let hugs = |m: &Monster| m.species.is_some_and(|s| HUGGERS.contains(&s.info().names[0]));
        let held = self.hero.is(Conditions(Conditions::HELD.0 | Conditions::GRABBED.0));
        // A hero that finds its gear has dice of other kinds, and takes whoever holds it for one of these.
        let arms = held
            && (self.ruleset.finds_gear
                || self
                    .hero
                    .at
                    .around()
                    .any(|(_, at)| self.monster_at(at).is_some_and(hugs)));
        arms || self.hero.is(Conditions::IN_LAVA)
    }

    /// The steps and blows open to a body that cannot write, and none that the game takes no turn and no dice for: an Escape follows each.
    pub fn steps(&self) -> Vec<String> {
        let mut steps = Vec::new();
        // Under too much it strikes at nobody (`uhitm.c` `do_attack`), and under more it takes no step either but over Air (`hack.c`
        // `carrying_too_much`), for no dice and no turn: then it searches.
        let finds = self.ruleset.finds_gear;
        let strikes = !finds || self.hero.load < Load::Overtaxed;
        let walks = !finds || self.hero.load < Load::Overloaded || self.in_branch(Branch::Planes);
        let ground = |at: Square| self.level().map_or(Terrain::Unseen, |l| l.terrain(at));
        let door = |at: Square| matches!(ground(at), Terrain::Door(_));
        // The game asks before one onto a trap that it knows, and the Escape says no. After the ritual fire traps lie all about the new stairs: each third
        // life of a Knight on those was the same.
        let trapped = |at: Square| finds && self.level().is_some_and(|l| l.trap(at).is_some());
        // A step for other dice is none to the next plane: copies that were to wait beside Earth's portal for the Wizard died on Air.
        let portal = gate(self).filter(|_| finds);
        for (dir, at) in self.hero.at.around().filter(|(_, at)| Some(*at) != portal) {
            let slant = dir.diagonal() && (door(at) || door(self.hero.at));
            // Over the Planes of Air and Water there is no floor, and a copy that found none waited up to 89 turns there.
            let open = match ground(at) {
                Terrain::Floor | Terrain::Air | Terrain::Cloud | Terrain::Stairs | Terrain::Throne => true,
                Terrain::Door(d) => matches!(d, Door::None | Door::Broken | Door::Open),
                _ => false,
            };
            if self.monster_at(at).is_some() {
                if strikes {
                    steps.push(format!("F{}", dir.key()));
                }
            } else if open && !slant && walks && !trapped(at) {
                steps.push(dir.key().to_string());
            }
        }
        steps
    }

    /// Other dice for a body that cannot write and has no turn to lose: slips of the tongue as it names a thing after the artifact of
    /// its kind, which take no time, and where those are too many or there is no such thing, a step or a blow this way or that.
    pub fn fidget(&self, n: usize) -> String {
        const KEYS: usize = 180;
        let slip = self.slips_on().map(|(letter, name)| format!(r"Ci{letter}{name}\r\e\e"));
        let slips = slip.as_ref().map_or(1, |s| KEYS / s.len() + 1);
        let mut keys = slip.unwrap_or_default().repeat(n % slips);
        let mut left = n / slips;
        if left == 0 {
            return keys;
        }
        let steps = self.steps();
        // The reader takes 256 keys at the most. Beside a foe that rock does not keep off there are no turns to lose: lives that began with four more each
        // were over before their first move.
        if steps.is_empty() {
            let hurries = self.ruleset.finds_gear && self.pressed(3) && !self.burrows();
            let most = if hurries { 5 } else { 120 };
            return keys + &SEARCH.repeat((left - 1) % most + 1);
        }
        // One that rests next plays on alike however long it searched, but not once it has moved: a worm in a maze died the same death twenty
        // times. A screen that waits takes the moves after it, and an Escape ends that.
        const WAITS: usize = 3;
        keys += &format!(r"{SEARCH}\e").repeat(left % WAITS);
        left = left / WAITS + 1;
        while left > 0 {
            left -= 1;
            keys += &steps[left % steps.len()];
            keys += r"\e";
            left /= steps.len();
        }
        keys
    }
}
