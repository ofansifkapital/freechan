//! The name of a member, worked out from their key.

use crate::{hex, Id};
use argon2::{Algorithm, Argon2, Params, Version};
use std::{cell::RefCell, collections::HashMap};

/// How the slow hash works. It is slow so that nobody can try enough keys to find one with
/// the name of someone else. Changing anything in this file renames everyone.
const MEMORY_KIB: u32 = 1024;
const PASSES: u32 = 2;

/// `zhengalnahr.7f3a90`: steppe and abyss, then six characters that tell apart two members
/// whose names are the same. It remembers the names it has worked out.
pub fn name(member: &Id) -> String {
    thread_local!(static KNOWN: RefCell<HashMap<Id, String>> = Default::default());
    let known = KNOWN.with_borrow(|known| known.get(member).cloned());
    known.unwrap_or_else(|| {
        let name = work_out(member);
        KNOWN.with_borrow_mut(|known| known.insert(*member, name.clone()));
        name
    })
}

fn work_out(member: &Id) -> String {
    let params = Params::new(MEMORY_KIB, PASSES, 1, None).expect("allowed settings");
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut input = member.to_vec();
    loop {
        let mut hash = [0; 27];
        argon2
            .hash_password_into(&input, b"freechan:name:v1", &mut hash)
            .expect("allowed lengths");
        let word = word(&hash);
        if !UNWANTED.iter().any(|unwanted| word.contains(unwanted)) {
            return format!("{word}.{}", hex(&hash[24..]));
        }
        input = hash.to_vec();
    }
}

fn word(hash: &[u8]) -> String {
    let mut numbers = hash
        .chunks_exact(4)
        .map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]));
    let mut pick =
        |from: &[&'static str]| from[numbers.next().expect("enough of them") as usize % from.len()];
    let mut start = [pick(&STARTS), pick(&VOWELS), pick(&CLOSES)].concat();
    let mut middle = pick(&MIDDLES).to_string() + pick(&MIDDLE_CLOSES);
    let mut end = pick(&ENDS).to_string();
    // No vowels in a row, and no three consonants.
    if ends_in_vowel(&start) {
        start.push('r');
    }
    if !ends_in_vowel(&middle) && (middle.ends_with(&end[..1]) || !end[1..].starts_with(is_vowel)) {
        middle.truncate(middle.trim_end_matches(|c| !is_vowel(c)).len());
    }
    if ends_in_vowel(&middle) && end.starts_with(is_vowel) {
        end.insert(0, 'n');
    }
    start + &middle + &end
}

fn is_vowel(c: char) -> bool {
    "aeiou".contains(c)
}

fn ends_in_vowel(text: &str) -> bool {
    text.ends_with(is_vowel)
}

const STARTS: [&str; 32] = [
    "b", "ch", "d", "g", "gh", "j", "k", "kh", "m", "n", "s", "sh", "t", "th", "tr", "y", "z",
    "zh", "kr", "dr", "gr", "cth", "ny", "h", "r", "v", "br", "sk", "ts", "dh", "l", "q",
];
const VOWELS: [&str; 10] = ["a", "o", "u", "e", "i", "aa", "oo", "uu", "ai", "au"];
const CLOSES: [&str; 18] = [
    "", "n", "r", "m", "l", "g", "gh", "s", "sh", "z", "th", "b", "d", "ng", "rg", "lk", "rk", "nd",
];
const MIDDLES: [&str; 6] = ["a", "o", "u", "e", "i", "uu"];
const MIDDLE_CLOSES: [&str; 10] = ["", "n", "r", "l", "g", "gh", "m", "th", "s", "k"];
const ENDS: [&str; 80] = [
    // The steppe: titles, and parts of names.
    "temur", "khan", "bek", "tai", "dai", "kul", "tegin", "tarkhan", "noyan", "baatar", "bugha",
    "chin", "jin", "tugh", "alp", "arslan", "gur", "mish", "tash", "qan", "khatun", "sun", "burt",
    "tolui", "bolad", "altan", "chagan", "dorj", "gan", "jargal", "mergen", "munkh", "naran", "od",
    "ordu", "sechen", "suren", "tomor", "yar", "yul", // The abyss.
    "oth", "ath", "ul", "agh", "guul", "goth", "loth", "nyth", "roth", "sath", "thoth", "yig",
    "zoth", "zhar", "ggoth", "uhn", "gnaa", "fhtagn", "nath", "hastur", "leth", "moth", "nahr",
    "nug", "olkoth", "phog", "raan", "rlim", "shaggai", "thla", "tulzscha", "ubb", "vash", "vhoor",
    "voth", "xoth", "ygg", "yeb", "zann", "zuul",
];
/// Rude in some language.
const UNWANTED: [&str; 23] = [
    "anal", "anus", "boob", "dago", "gay", "homo", "jude", "kunt", "kurva", "mudak", "nazi",
    "neger", "negro", "nig", "sambo", "shit", "sik", "suka", "tasak", "tashak", "yarak", "yid",
    "zhid",
];
