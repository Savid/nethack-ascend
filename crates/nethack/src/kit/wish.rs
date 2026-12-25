//! A wish, and its words.

use std::fmt;

use serde::Serialize;

use crate::data::{Class, Kind};
use crate::state::{Artifact, Bless};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Wish {
    pub count: u32,
    pub bless: Bless,
    pub kind: Kind,
    /// Asked for at +2 and proof against rust and fire: +3 is granted one time in five.
    pub armor: bool,
    pub artifact: Option<Artifact>,
    /// The monster a corpse is of.
    pub of: Option<&'static str>,
    /// Asked for by the look of its potions, which hold djinn, whatever kind they are.
    pub smoky: bool,
}

impl Wish {
    pub const fn stack(count: u32, bless: Bless, kind: Kind) -> Wish {
        Wish {
            count,
            bless,
            kind,
            armor: false,
            artifact: None,
            of: None,
            smoky: false,
        }
    }

    pub const fn blessed(kind: Kind) -> Wish {
        Wish::stack(1, Bless::Blessed, kind)
    }

    pub const fn plain(kind: Kind) -> Wish {
        Wish::stack(1, Bless::Uncursed, kind)
    }

    pub const fn armor(kind: Kind) -> Wish {
        Wish {
            armor: true,
            ..Wish::blessed(kind)
        }
    }

    pub const fn artifact(a: Artifact, kind: Kind) -> Wish {
        Wish {
            artifact: Some(a),
            ..Wish::armor(kind)
        }
    }

    pub const fn smoky(count: u32) -> Wish {
        Wish {
            smoky: true,
            ..Wish::stack(count, Bless::Blessed, Kind::POT_WATER)
        }
    }

    pub const fn of(self, monster: &'static str) -> Wish {
        Wish {
            of: Some(monster),
            ..self
        }
    }

    /// The most of it that one wish can bring. Five come when a die of six shows six, and seven candles always.
    pub fn most(self) -> u32 {
        match self.kind {
            Kind::WAX_CANDLE => 7,
            _ if self.count > 1 => 5,
            _ => 1,
        }
    }

    /// The words worth a copy each, the likeliest to bring most first: the same wish on other dice. The game draws one for
    /// each "wet", which is a towel's, whatever the wish is for. One copy's 5 is another's 1, and a throne that vanished for
    /// one outlasts the next, which is all that sets apart those for a single thing. Two counts with as many of them get the
    /// same roll, where a 4 comes on five and six and a 5 on six alone. The prompt takes 80 letters, which is eleven at the most.
    /// Asked for all of both, 40 heroes on the rig had their gear with 3.6 wishes fewer than when 14 copies asked, for 1% more
    /// copies. The 4 in every way and the 5 in two saved none: most stacks were then a 4.
    pub fn asks(self, throne: bool) -> Vec<String> {
        const WAYS: usize = 12;
        let words = |count: u32, wet: usize| {
            let wish = Wish { count, ..self }.to_string();
            let (n, rest) = match wish.split_once(' ') {
                Some((n, rest)) if count > 1 => (format!("{n} "), rest),
                _ => (String::new(), &*wish),
            };
            format!("{n}{}{rest}", "wet ".repeat(wet))
        };
        match self.most() {
            5 => [5, 4]
                .into_iter()
                .flat_map(|count| (0..WAYS).map(move |wet| words(count, wet)))
                .collect(),
            most => (0..if throne { 5 } else { 1 }).map(|wet| words(most, wet)).collect(),
        }
    }
}

/// The words to type at the prompt.
impl fmt::Display for Wish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.count > 1 {
            write!(f, "{} ", self.count)?;
        }
        match self.bless {
            Bless::Blessed => f.write_str("blessed ")?,
            Bless::Cursed => f.write_str("cursed ")?,
            Bless::Uncursed => f.write_str("uncursed ")?,
        }
        if self.armor {
            f.write_str("fixed +2 ")?;
        }
        if let Some(of) = self.of {
            write!(f, "{of} ")?;
        }
        if self.smoky {
            return f.write_str(if self.count > 1 {
                "smoky potions"
            } else {
                "smoky potion"
            });
        }
        let relic = match (self.artifact, self.kind) {
            (Some(Artifact::Quest), Kind::MIRROR) => Some("Magic Mirror of Merlin"),
            (Some(Artifact::Quest), Kind::CREDIT_CARD) => Some("Platinum Yendorian Express Card"),
            (Some(Artifact::Quest), Kind::CRYSTAL_BALL) => Some("Orb of Fate"),
            (Some(Artifact::Quest), Kind::SKELETON_KEY) => Some("Master Key of Thievery"),
            (artifact, _) => artifact.and_then(Artifact::name),
        };
        if let Some(name) = relic {
            return f.write_str(name);
        }
        let name = self.kind.to_string();
        match (self.count, name.split_once(" of ")) {
            (1, _) => f.write_str(&name),
            (_, Some((one, of))) if self.kind.class() != Class::Food => write!(f, "{one}s of {of}"),
            _ => write!(f, "{name}s"),
        }
    }
}
