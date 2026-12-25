//! The colours, and what each stands for. A sign goes with each, so it reads the same without them.

use super::canvas::Rgb;
use super::story::Fate;

pub const GROUND: Rgb = Rgb(11, 13, 20);
pub const TEXT: Rgb = Rgb(214, 220, 234);
pub const SOFT: Rgb = Rgb(132, 141, 168);
pub const FAINT: Rgb = Rgb(104, 114, 144);
pub const LINE: Rgb = Rgb(48, 55, 76);
/// The game itself, and any copy it went on as.
pub const GAME: Rgb = Rgb(255, 196, 77);
pub const LIVE: Rgb = Rgb(70, 214, 200);
pub const DEAD: Rgb = Rgb(255, 88, 104);
pub const SKY: Rgb = Rgb(150, 170, 255);
pub const GRASS: Rgb = Rgb(120, 176, 112);

/// NetHack's inks: the terminal's own and the sixteen.
pub const INKS: [Rgb; 17] = [
    Rgb(196, 202, 216),
    Rgb(92, 108, 150),
    Rgb(224, 82, 92),
    Rgb(92, 184, 106),
    Rgb(196, 148, 82),
    Rgb(92, 128, 232),
    Rgb(192, 108, 214),
    Rgb(78, 184, 196),
    Rgb(196, 202, 216),
    Rgb(112, 121, 146),
    Rgb(255, 132, 92),
    Rgb(128, 232, 128),
    Rgb(250, 224, 110),
    Rgb(128, 164, 255),
    Rgb(240, 150, 250),
    Rgb(128, 232, 240),
    Rgb(246, 248, 255),
];

pub fn sign(fate: Fate) -> (char, Rgb) {
    match fate {
        Fate::Waiting => ('·', FAINT),
        Fate::Playing => ('●', LIVE),
        Fate::Back => ('○', LIVE.toward(GROUND, 0.35)),
        Fate::Died => ('✕', DEAD),
        Fate::Dropped => ('·', SOFT),
        Fate::Kept => ('★', GAME),
    }
}
