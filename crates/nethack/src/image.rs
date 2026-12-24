//! Who a game is played as.

use crate::data::role::Role;

/// The hero every game of a run plays: NetHack draws a facet left out at random, and the route is one hero's.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Character {
    pub role: String,
    pub race: String,
    pub gender: String,
    pub align: String,
}

impl Character {
    /// An error unless the rules play such a hero. NetHack draws a facet that does not go with the others anew, and says nothing.
    pub fn check(&self) -> Result<(), String> {
        let Character {
            role,
            race,
            gender,
            align,
        } = self;
        let info = Role::named(role)
            .ok_or_else(|| format!("no rules play a {role}"))?
            .info();
        let born = info.born.contains(&(race, align)) && info.genders.contains(&&**gender);
        born.then_some(())
            .ok_or_else(|| format!("NetHack has no {gender} {align} {race} {role}"))
    }
}
