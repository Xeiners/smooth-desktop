//! What was opened from the search, how often and when. What is used comes up first. It stays on this computer.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Habit {
    /// How often.
    pub n: u32,
    /// When last, in seconds since 1970.
    pub last: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(transparent)]
pub struct Habits(BTreeMap<String, Habit>);

/// More than anyone uses. What was not touched for longest goes first.
const MOST: usize = 500;
const DAY: i64 = 86_400;

impl Habits {
    /// It was chosen just now.
    pub fn note(&mut self, key: &str, now: i64) {
        let h = self.0.entry(key.into()).or_insert(Habit { n: 0, last: now });
        (h.n, h.last) = (h.n.saturating_add(1), now);
        while self.0.len() > MOST {
            let Some(oldest) = self.0.iter().min_by_key(|h| (h.1.last, h.1.n)).map(|h| h.0.clone()) else { return };
            self.0.remove(&oldest);
        }
    }
    pub fn forget(&mut self, key: &str) -> bool {
        self.0.remove(key).is_some()
    }
    /// What that is worth next to `search::score`. Often is better than seldom, but the tenth time counts for less than the
    /// second, and what is used every day never hides an exact answer.
    pub fn boost(&self, key: &str, now: i64) -> i32 {
        let Some(h) = self.0.get(key) else { return 0 };
        let often = ((1.0 + h.n as f32).log2() * 45.0).min(180.0) as i32;
        let lately = match (now - h.last) / DAY {
            ..1 => 60,
            1..7 => 30,
            7..30 => 12,
            _ => 0,
        };
        often + lately
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000;
    #[test]
    fn what_is_used_comes_up() {
        let mut h = Habits::default();
        assert_eq!(h.boost("app:a", NOW), 0);
        h.note("app:a", NOW - 40 * DAY);
        let once = h.boost("app:a", NOW);
        h.note("app:a", NOW - 40 * DAY);
        assert!(h.boost("app:a", NOW) > once);
        // Lately counts too.
        h.note("app:b", NOW - 60);
        assert!(h.boost("app:b", NOW) > once && h.boost("app:b", NOW + 3 * DAY) < h.boost("app:b", NOW));
        for _ in 0..100_000 {
            h.note("app:b", NOW);
        }
        // An exact name is worth 200 more than a beginning.
        assert_eq!(h.boost("app:b", NOW), 240);
        assert!(h.forget("app:b") && !h.forget("app:b") && h.boost("app:b", NOW) == 0);
    }
    #[test]
    fn the_list_does_not_grow_without_end() {
        let mut h = Habits::default();
        for i in 0..MOST as i64 + 50 {
            h.note(&format!("file:{i}"), NOW + i);
        }
        assert_eq!(h.0.len(), MOST);
        assert!(!h.0.contains_key("file:49") && h.0.contains_key("file:50"));
    }
    #[test]
    fn it_is_a_plain_list_in_the_file() {
        let mut h = Habits::default();
        h.note("app:a", 5);
        let s = serde_json::to_string(&h).unwrap();
        assert_eq!(s, r#"{"app:a":{"n":1,"last":5}}"#);
        assert_eq!(serde_json::from_str::<Habits>(&s).unwrap(), h);
    }
}
