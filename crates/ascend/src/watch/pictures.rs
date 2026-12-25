//! The picture of each leg, there from the first moment on and lit by what this run has done.

use nethack::ruleset::Art;

use super::art::{self, Dot, Piece, Sizes, bare};
use super::canvas::{Area, Canvas, Colours, Rgb, Shades};
use super::ink::{GAME, SOFT};
use super::parts::eased;
use super::story::{Slot, Story};

fn sizes(art: Art) -> &'static Sizes {
    match art {
        Art::Hero => art::HERO,
        Art::Relics => art::RELICS,
        Art::Amulet => art::AMULET,
        Art::Climb => art::CLIMB,
        Art::Gods => art::GODS,
    }
}

/// Which thing that is worn a part of the picture of the hero is.
pub fn slot(part: &str) -> Option<Slot> {
    Some(match part {
        "head" => Slot::Head,
        "neck" => Slot::Neck,
        "cloak" => Slot::Cloak,
        "body" => Slot::Body,
        "hands" => Slot::Hands,
        "shield" => Slot::Shield,
        "feet" => Slot::Feet,
        "weapon" => Slot::Weapon,
        _ => return None,
    })
}

/// The picture of a leg as large as fits in an area, and where that is: in its middle, and on its last row.
pub fn of(area: Area, leg: usize, story: &Story) -> Option<(Art, &'static Piece, (usize, usize))> {
    let art = story.legs().get(leg)?.art?;
    let piece = art::fits(sizes(art), area.w, area.h)?;
    let at = (area.x + (area.w - piece.w) / 2, area.y + area.h - piece.h);
    Some((art, piece, at))
}

/// Draws the picture of a leg in an area. It says whether there is one.
pub fn draw(c: &mut Canvas, area: Area, leg: usize, story: &Story, shades: Shades) -> bool {
    const DARK: Rgb = Rgb(52, 60, 86);
    /// The lightest that is still the darkest of sixteen.
    const FEW: Rgb = Rgb(88, 96, 118);
    const WHITE: Rgb = Rgb(255, 255, 255);
    let Some((art, piece, (x, y))) = of(area, leg, story) else {
        return false;
    };
    let few = !matches!(shades.colours, Colours::All | Colours::Many);
    // It comes forward as its leg begins, and has its last colours once that ended.
    let ended = story.ended(leg);
    let begun = match ended {
        Some(_) => 1.0,
        None if story.leg() == leg => eased(story.now, story.began(), 0.4),
        None => 0.0,
    };
    let dark = if few { FEW } else { DARK.toward(SOFT, 0.45 * begun) };
    // Something gets its colour with a gleam, once that is `part` of the way.
    let gets = |ink: Rgb, part: f64| match part {
        ..=0.0 => bare(ink, dark),
        _ if few => ink,
        _ => bare(ink, dark)
            .toward(ink, part)
            .toward(WHITE, 2.4 * part * (1.0 - part)),
    };
    let high = 2 * piece.h;
    // A thing that is won lights up from its foot to its head.
    let lit = |ink: Rgb, since: Option<f64>, row: usize| {
        let gone = since.map_or(0.0, |since| eased(story.now, since, 0.6));
        let up = 1.0 - row as f64 / high as f64;
        gets(ink, ((gone * 1.4 - up) / 0.4).clamp(0.0, 1.0))
    };
    // Something of the picture that comes so long after the leg ended.
    let after = |after: f64| ended.map_or(0.0, |ended| eased(story.now, ended + after, 0.5));
    let shows = |row: usize, Dot { ink, of }: Dot| match (art, of) {
        (Art::Hero, "skin") => ink,
        (Art::Hero, part) => {
            let since = slot(part).and_then(|slot| story.dressed(slot));
            gets(ink, since.map_or(0.0, |since| eased(story.now, since, 0.5)))
        }
        (Art::Relics, relic) => lit(ink, story.when(relic), row),
        (Art::Amulet, _) => lit(ink, story.when("amulet"), row),
        // As high as the copy is that came furthest, and gold once the game is there.
        (Art::Climb, "arrow") => {
            let part = (high as f64 * story.climbed - (high - 1 - row) as f64).clamp(0.0, 1.0);
            gets(ink.toward(GAME, 0.85 * after(0.0)), if part < 0.5 { 0.0 } else { 1.0 })
        }
        (Art::Gods, "sun") => gets(ink, after(0.0)),
        (Art::Gods, "rays") => gets(ink, after(0.25)),
        // The place itself is seen from when the leg begins.
        _ => gets(ink, begun),
    };
    piece.draw(c, x, y, |_, row, dot| Some(shows(row, dot)));
    true
}
