//! What the members of a board think of each other's posts, with one ballot for each member. From
//! this, clients work out how much a vote weighs.

use freechan_common::{contract_of, v2::*, Admin, Id};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ReputationParams {
    pub admin_pubkey: Id,
    pub board_tag: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ReputationState {
    /// The lines are about members.
    pub ballots: Ballots<Opinion>,
    pub moderation: Moderation,
}

contract_of!(ReputationContract, ReputationState);

impl Contents for ReputationState {
    type Settings = ReputationParams;

    fn from_change(change: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match change {
            DeltaPayload::Opinions(b) => drop(s.ballots.insert(b.voter, b)),
            DeltaPayload::Ban(b) => s.moderation = Moderation::from_ban(b),
            _ => return Err("this change is not for the reputation box".into()),
        }
        Ok(s)
    }

    fn retain(&mut self, wanted: Wanted) {
        retain(&mut self.ballots, wanted);
        self.moderation.retain(wanted);
    }

    fn check(&self, settings: &ReputationParams) -> Result<(), String> {
        let admin = Admin::new(&settings.admin_pubkey);
        for (voter, ballot) in &self.ballots {
            // Nobody has a say about themselves.
            filed(ballot.voter == *voter && !ballot.lines.contains_key(voter))?;
            ballot.verify(&admin, None)?;
        }
        self.moderation.check(&admin)
    }

    fn add(&mut self, new: Self) {
        self.moderation.add(new.moderation);
        self.moderation.add_ballots(&mut self.ballots, new.ballots);
    }

    fn settle(&mut self, _: &Self::Settings) {
        self.moderation.settle_ballots(&mut self.ballots);
    }
}
