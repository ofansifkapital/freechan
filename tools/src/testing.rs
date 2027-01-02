//! What the tests of the contracts share. The keys are public, so never use them for a board.
//!
//! With FREECHAN_COPIES set to a folder, the copies that must agree are also written there,
//! for `fdev verify-merge`.

use crate::{admit, approve, public};
use ed25519_dalek::SigningKey;
use freechan_client::{Board, Contracts, Member};
use freechan_common::{v2::*, Id, Issuer};
use serde::Serialize;

pub fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

pub fn admin() -> SigningKey {
    key(1)
}

pub fn issuer() -> SigningKey {
    key(2)
}

/// Approved since the first day of 1970.
pub fn approved(issuer: &SigningKey) -> Issuer {
    approve(&admin(), public(issuer), 0)
}

/// Its boxes have no real programs.
pub fn board() -> Board {
    let code = "11111111111111111111111111111111".to_string();
    Board {
        name: String::new(),
        motto: String::new(),
        tag: "test".into(),
        admin: public(&admin()),
        issuers: vec![approved(&issuer())],
        room: None,
        contracts: Contracts {
            index: code.clone(),
            thread: code.clone(),
            reputation: Some(code.clone()),
            profile: Some(code),
        },
        earlier: vec![],
    }
}

pub fn member(seed: u8) -> Member {
    member_of(&issuer(), seed)
}

/// The same key can have more than one issuer.
pub fn member_of(issuer: &SigningKey, seed: u8) -> Member {
    let approval = approved(issuer).approval;
    admit(public(&admin()), issuer, &approval, key(seed), 0)
}

/// With another certificate for the same key, from another day.
pub fn admitted_again(member: &Member) -> Member {
    let approval = &member.credential.approval;
    admit(member.board, &issuer(), approval, member.key.clone(), 86400)
}

/// All who never got a key: each with something that is not genuine.
pub fn cheats() -> Vec<(&'static str, Member)> {
    let (honest, own) = (member(66), key(66));
    let mut borrowed = honest.clone();
    borrowed.credential.certificate = member(10).credential.certificate;
    let mut renamed = member_of(&own, 66);
    renamed.issuer = honest.issuer;
    let mut unapproved = member_of(&own, 66);
    unapproved.credential.approval = honest.credential.approval.clone();
    let mut own_approval = unapproved.clone();
    own_approval.credential.approval = approve(&own, public(&own), 0).approval;
    let mut other_day = honest.clone();
    other_day.credential.certificate.since = 86400;
    let mut other_approval = honest.clone();
    other_approval.credential.approval.since = 86400;
    let mut other_board = honest;
    other_board.board = Id::new([9; 32]);
    vec![
        ("the certificate of another member", borrowed),
        ("a certificate by themselves", renamed),
        ("an issuer that nobody approved", unapproved),
        ("an issuer that approved themselves", own_approval),
        ("another day in the certificate", other_day),
        ("another day in the approval", other_approval),
        ("a signature for another board", other_board),
    ]
}

pub fn text(content: &str, timestamp: i64) -> SigningBodyV2 {
    SigningBodyV2 {
        thread_id: None,
        issuer: Id::default(),
        author: Id::default(),
        timestamp,
        content: content.into(),
        title: None,
        tags: vec![],
        nickname: None,
        attachment: None,
        post_refs: vec![],
    }
}

pub fn first_post(by: &Member, content: &str, timestamp: i64, tags: &[&str]) -> PostV2 {
    let body = SigningBodyV2 {
        title: Some("title".into()),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..text(content, timestamp)
    };
    by.write(body)
}

pub fn reply(by: &Member, thread: Id, content: &str, timestamp: i64) -> PostV2 {
    let body = SigningBodyV2 {
        thread_id: Some(thread),
        ..text(content, timestamp)
    };
    by.write(body)
}

/// A box with these settings.
pub struct TestBox<S>(pub S);

impl<S: Serialize> TestBox<S> {
    pub fn accepts<C: Contents<Settings = S>>(&self, held: &C) -> bool {
        is_valid::<C>(&pack(&self.0), &pack(held)).is_ok()
    }

    pub fn receive<C: Contents<Settings = S>>(
        &self,
        held: &C,
        data: &[&[u8]],
    ) -> Result<C, String> {
        let new = updated::<C>(&pack(&self.0), &pack(held), data.iter().copied())?;
        let new = freechan_client::read(&new).expect("it packed this itself");
        assert!(
            self.accepts(&new),
            "an update left contents that are not valid"
        );
        Ok(new)
    }

    pub fn try_send<C: Contents<Settings = S>>(
        &self,
        held: &C,
        payload: DeltaPayload,
    ) -> Result<C, String> {
        self.receive(held, &[&DeltaEnvelope { payload }.encode()])
    }

    pub fn send<C: Contents<Settings = S>>(&self, held: &C, payload: DeltaPayload) -> C {
        self.try_send(held, payload).unwrap()
    }

    pub fn send_all<C: Contents<Settings = S>>(
        &self,
        held: &C,
        changes: impl IntoIterator<Item = DeltaPayload>,
    ) -> C {
        let changes = changes.into_iter();
        changes.fold(held.clone(), |held, payload| self.send(&held, payload))
    }

    pub fn try_merge<C: Contents<Settings = S>>(&self, ours: &C, theirs: &C) -> Result<C, String> {
        self.receive(ours, &[&pack(theirs)])
    }

    pub fn merge<C: Contents<Settings = S>>(&self, ours: &C, theirs: &C) -> C {
        let new = self.try_merge(ours, theirs);
        new.expect("one copy refuses the other")
    }

    /// Refused alone, in a copy of a known box, and in a new box.
    pub fn refuses<C: Contents<Settings = S>>(&self, held: &C, what: &str, payload: DeltaPayload) {
        let cheat = slip_in(held, payload.clone());
        self.refuses_copy(held, what, &cheat);
        let result = self.try_send(held, payload);
        assert!(result.is_err(), "accepted alone: {what}");
    }

    pub fn refuses_copy<C: Contents<Settings = S>>(&self, held: &C, what: &str, cheat: &C) {
        assert!(cheat != held, "nothing was slipped in: {what}");
        assert!(!self.accepts(cheat), "accepted in a new box: {what}");
        let result = self.try_merge(held, cheat);
        assert!(result.is_err(), "accepted in a copy: {what}");
    }

    /// Receives what is missing in the way Freenet does it: only after comparing summaries.
    pub fn catch_up<C: Contents<Settings = S>>(&self, ours: &C, theirs: &C) -> C {
        let [known, new] = [ours, theirs].map(|s| summary::<C>(&pack(s)).unwrap());
        if known == new {
            return ours.clone();
        }
        let missing = difference::<C>(&pack(theirs), &known).unwrap();
        self.receive(ours, &[&missing]).unwrap()
    }

    /// The copies receive each other, and must end up the same. Repeating it changes nothing.
    pub fn exchange<C: Contents<Settings = S>>(&self, a: &C, b: &C) -> C {
        self.save(&[a, b]);
        let both = self.merge(a, b);
        assert!(both == self.merge(b, a), "the copies stay different");
        for (ours, theirs) in [(a, b), (b, a)] {
            let same = both == self.catch_up(ours, theirs);
            assert!(same, "the summary hides a difference");
        }
        for s in [a, b, &both] {
            assert!(both == self.merge(&both, s), "merging again changes it");
        }
        both
    }

    /// Receives all the copies. After that, none of them may change anything.
    pub fn settled<C: Contents<Settings = S>>(&self, held: C, copies: &[C]) -> C {
        let end = copies.iter().fold(held, |held, x| self.merge(&held, x));
        for x in copies {
            assert!(self.merge(&end, x) == end, "an old copy changes it again");
        }
        end
    }

    /// Copies that each saw a random part of the same events. However they are grouped, they
    /// end up the same after one more exchange, and then stay that way.
    pub fn agrees_however_copies_meet<C: Contents<Settings = S>>(
        &self,
        base: &C,
        events: &[DeltaPayload],
        seed: u64,
    ) {
        let mut random = 0x9E37_79B9_7F4A_7C15 ^ seed;
        let mut one_in = |n: u64| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            random.is_multiple_of(n)
        };
        for _ in 0..20 {
            let copies = [(); 3].map(|()| {
                let seen = events.iter().fold(base.clone(), |s, x| {
                    let rare = matches!(x, DeltaPayload::Ban(_) | DeltaPayload::CloseThread(_));
                    match one_in(if rare { 6 } else { 2 }) {
                        true => slip_in(&s, x.clone()),
                        false => s,
                    }
                });
                self.merge(base, &seen)
            });
            let [a, b, c] = &copies;
            self.save(&[a, b, c]);
            let left = self.merge(&self.merge(a, b), c);
            let right = self.merge(a, &self.merge(b, c));
            self.settled(self.exchange(&left, &right), &copies);
        }
    }

    pub fn save<C: Contents<Settings = S>>(&self, copies: &[&C]) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let Ok(dir) = std::env::var("FREECHAN_COPIES") else {
            return;
        };
        if copies.iter().all(|s| *s == copies[0]) {
            return;
        }
        let test = std::thread::current().name().unwrap().to_string();
        let dir = format!("{dir}/{test}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/params"), pack(&self.0)).unwrap();
        for (i, s) in copies.iter().enumerate() {
            std::fs::write(format!("{dir}/{i}.bin"), pack(s)).unwrap();
        }
    }
}

/// Files a record in a copy without any check, as a cheat would.
pub fn slip_in<C: Contents>(held: &C, payload: DeltaPayload) -> C {
    let mut held = held.clone();
    held.add(C::from_change(payload).expect("a record for this box"));
    held
}
