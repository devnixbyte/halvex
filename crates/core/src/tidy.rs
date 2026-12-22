//! Keeping the library tidy: tags and favourites kept beside the recordings, and the plan for what an
//! automatic clean-up may remove. Nothing here deletes anything; it only says what *would* go, and the
//! caller moves those files to the trash.

use crate::storage::Entry;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub tags: Vec<String>,
    pub favorite: bool,
}

impl Meta {
    fn is_empty(&self) -> bool {
        self.tags.is_empty() && !self.favorite
    }
}

/// Tags and favourites, by file name. Kept in the settings folder, so a recording folder stays clean.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    files: BTreeMap<String, Meta>,
}

pub fn index_path() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("halvex/library.json")
}

fn key(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// A tag as it is stored: trimmed, no commas, lower case, at most 24 characters.
pub fn clean_tag(raw: &str) -> Option<String> {
    let tag: String = raw.trim().chars().filter(|c| *c != ',' && !c.is_control()).take(24).collect();
    let tag = tag.trim().to_lowercase();
    (!tag.is_empty()).then_some(tag)
}

impl Index {
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from(&index_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written beside and renamed, so a crash never leaves half a file.
        let temp = path.with_extension("json.writing");
        std::fs::write(&temp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(temp, path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&index_path())
    }

    pub fn meta(&self, path: &Path) -> Meta {
        self.files.get(&key(path)).cloned().unwrap_or_default()
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.files.get(&key(path)).is_some_and(|m| m.favorite)
    }

    fn edit(&mut self, path: &Path, change: impl FnOnce(&mut Meta)) {
        let name = key(path);
        let mut meta = self.files.remove(&name).unwrap_or_default();
        change(&mut meta);
        if !meta.is_empty() {
            self.files.insert(name, meta);
        }
    }

    pub fn set_favorite(&mut self, path: &Path, favorite: bool) {
        self.edit(path, |m| m.favorite = favorite);
    }

    pub fn add_tag(&mut self, path: &Path, raw: &str) -> bool {
        let Some(tag) = clean_tag(raw) else { return false };
        let mut added = false;
        self.edit(path, |m| {
            if !m.tags.contains(&tag) {
                m.tags.push(tag);
                m.tags.sort();
                added = true;
            }
        });
        added
    }

    pub fn remove_tag(&mut self, path: &Path, tag: &str) {
        self.edit(path, |m| m.tags.retain(|t| t != tag));
    }

    /// A file was renamed: its tags go with it.
    pub fn renamed(&mut self, from: &Path, to: &Path) {
        if let Some(meta) = self.files.remove(&key(from)) {
            self.files.insert(key(to), meta);
        }
    }

    /// A file is gone.
    pub fn forget(&mut self, path: &Path) {
        self.files.remove(&key(path));
    }

    /// Every tag in use and how many recordings carry it, most used first.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for meta in self.files.values() {
            for tag in &meta.tags {
                *counts.entry(tag).or_default() += 1;
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().map(|(t, n)| (t.to_string(), n)).collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }
}

/// What an automatic clean-up may remove. A value of 0 switches that rule off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub max_age_days: u32,
    pub max_total_gb: u32,
    pub keep_favorites: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    TooOld,
    OverLimit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub reason: Reason,
}

const GB: u64 = 1_000_000_000;

/// The recordings the policy would remove, oldest first.
///
/// Safety: favourites are kept when asked, the newest recording is never proposed, and nothing from the
/// last 24 hours is proposed by the age rule. Unfinished recordings are not in `entries` at all.
pub fn plan_cleanup(entries: &[Entry], index: &Index, policy: &Policy, now: SystemTime) -> Vec<Candidate> {
    if policy.max_age_days == 0 && policy.max_total_gb == 0 {
        return Vec::new();
    }
    let mut oldest_first: Vec<&Entry> = entries.iter().collect();
    oldest_first.sort_by_key(|e| e.modified);
    let newest = oldest_first.last().map(|e| e.path.clone());
    let protected = |e: &Entry| Some(&e.path) == newest.as_ref() || (policy.keep_favorites && index.is_favorite(&e.path));

    let mut chosen: Vec<Candidate> = Vec::new();
    let taken = |e: &Entry, reason: Reason, chosen: &mut Vec<Candidate>| {
        chosen.push(Candidate { path: e.path.clone(), size: e.size, modified: e.modified, reason });
    };
    if policy.max_age_days > 0 {
        let day = Duration::from_secs(24 * 3600);
        let limit = day * policy.max_age_days.max(1);
        for e in &oldest_first {
            let age = now.duration_since(e.modified).unwrap_or_default();
            if age > limit && age > day && !protected(e) {
                taken(e, Reason::TooOld, &mut chosen);
            }
        }
    }
    if policy.max_total_gb > 0 {
        let mut total: u64 = entries.iter().map(|e| e.size).sum::<u64>() - chosen.iter().map(|c| c.size).sum::<u64>();
        let allowed = u64::from(policy.max_total_gb) * GB;
        for e in &oldest_first {
            if total <= allowed {
                break;
            }
            if chosen.iter().any(|c| c.path == e.path) || protected(e) {
                continue;
            }
            total -= e.size;
            taken(e, Reason::OverLimit, &mut chosen);
        }
    }
    chosen.sort_by_key(|c| c.modified);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600;

    fn at(days_ago: u64, now: SystemTime) -> SystemTime {
        now - Duration::from_secs(days_ago * DAY)
    }

    fn entry(name: &str, gb: f64, days_ago: u64, now: SystemTime) -> Entry {
        Entry { path: PathBuf::from(format!("/v/{name}.mp4")), size: (gb * GB as f64) as u64, modified: at(days_ago, now) }
    }

    fn names(plan: &[Candidate]) -> Vec<String> {
        plan.iter().map(|c| c.path.file_stem().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn with_both_rules_off_nothing_is_ever_proposed() {
        let now = SystemTime::now();
        let list = [entry("a", 5.0, 900, now)];
        let policy = Policy { max_age_days: 0, max_total_gb: 0, keep_favorites: true };
        assert!(plan_cleanup(&list, &Index::default(), &policy, now).is_empty());
    }

    #[test]
    fn old_recordings_go_but_favourites_and_the_newest_stay() {
        let now = SystemTime::now();
        let list = [entry("old", 1.0, 90, now), entry("fav", 1.0, 80, now), entry("mid", 1.0, 20, now), entry("new", 1.0, 40, now)];
        let mut index = Index::default();
        index.set_favorite(&list[1].path, true);
        let policy = Policy { max_age_days: 30, max_total_gb: 0, keep_favorites: true };
        // "new" is 40 days old, yet it is the newest-but-one; only "mid" (20 days) is the newest of all.
        assert_eq!(names(&plan_cleanup(&list, &index, &policy, now)), ["old", "new"]);
        let policy = Policy { keep_favorites: false, ..policy };
        assert_eq!(names(&plan_cleanup(&list, &index, &policy, now)), ["old", "fav", "new"]);
    }

    #[test]
    fn the_newest_recording_is_never_proposed_even_when_it_is_old() {
        let now = SystemTime::now();
        let list = [entry("a", 1.0, 400, now), entry("b", 1.0, 300, now)];
        let policy = Policy { max_age_days: 7, max_total_gb: 0, keep_favorites: true };
        assert_eq!(names(&plan_cleanup(&list, &Index::default(), &policy, now)), ["a"]);
    }

    #[test]
    fn nothing_from_the_last_day_is_removed_by_age() {
        let now = SystemTime::now();
        let list = [entry("a", 1.0, 0, now), entry("b", 1.0, 0, now)];
        let policy = Policy { max_age_days: 1, max_total_gb: 0, keep_favorites: true };
        assert!(plan_cleanup(&list, &Index::default(), &policy, now).is_empty());
    }

    #[test]
    fn the_size_limit_removes_the_oldest_until_it_fits() {
        let now = SystemTime::now();
        let list = [entry("a", 4.0, 50, now), entry("b", 4.0, 40, now), entry("c", 4.0, 30, now), entry("d", 4.0, 20, now)];
        let policy = Policy { max_age_days: 0, max_total_gb: 9, keep_favorites: true };
        let plan = plan_cleanup(&list, &Index::default(), &policy, now);
        assert_eq!(names(&plan), ["a", "b"]);
        assert!(plan.iter().all(|c| c.reason == Reason::OverLimit));
    }

    #[test]
    fn the_size_limit_skips_favourites_even_if_it_cannot_be_met() {
        let now = SystemTime::now();
        let list = [entry("a", 4.0, 50, now), entry("b", 4.0, 40, now), entry("c", 4.0, 30, now)];
        let mut index = Index::default();
        for e in &list {
            index.set_favorite(&e.path, true);
        }
        let policy = Policy { max_age_days: 0, max_total_gb: 1, keep_favorites: true };
        assert!(plan_cleanup(&list, &index, &policy, now).is_empty());
    }

    #[test]
    fn the_two_rules_do_not_count_a_file_twice() {
        let now = SystemTime::now();
        let list = [entry("a", 5.0, 100, now), entry("b", 5.0, 50, now), entry("c", 5.0, 2, now)];
        let policy = Policy { max_age_days: 30, max_total_gb: 6, keep_favorites: true };
        let plan = plan_cleanup(&list, &Index::default(), &policy, now);
        // Age removes a and b (10 GB); only c (5 GB) is left, under the 6 GB limit, so the limit adds nothing.
        assert_eq!(names(&plan), ["a", "b"]);
        assert!(plan.iter().all(|c| c.reason == Reason::TooOld));
    }

    #[test]
    fn tags_are_cleaned_counted_and_follow_a_rename() {
        let mut index = Index::default();
        let a = PathBuf::from("/v/a.mp4");
        let b = PathBuf::from("/v/b.mp4");
        assert!(index.add_tag(&a, "  Work, Demo "));
        assert!(!index.add_tag(&a, "WORK DEMO"), "the comma is dropped and case is ignored, so this is the same tag");
        assert!(index.add_tag(&b, "work demo"));
        assert!(!index.add_tag(&b, "   "));
        assert_eq!(index.tags(), [("work demo".to_string(), 2)]);
        index.renamed(&a, Path::new("/v/renamed.mp4"));
        assert_eq!(index.meta(Path::new("/v/renamed.mp4")).tags, ["work demo"]);
        assert!(index.meta(&a).tags.is_empty());
        index.forget(&b);
        assert_eq!(index.tags(), [("work demo".to_string(), 1)]);
    }

    #[test]
    fn the_index_survives_saving_and_loading_and_forgets_empty_entries() {
        let path = std::env::temp_dir().join(format!("halvex-index-{}.json", std::process::id()));
        let mut index = Index::default();
        let a = PathBuf::from("/v/a.mp4");
        index.set_favorite(&a, true);
        index.add_tag(&a, "keep");
        index.save_to(&path).unwrap();
        let loaded = Index::load_from(&path);
        assert_eq!(loaded, index);
        let mut loaded = loaded;
        loaded.set_favorite(&a, false);
        loaded.remove_tag(&a, "keep");
        assert_eq!(loaded, Index::default());
        assert_eq!(Index::load_from(Path::new("/nonexistent/x.json")), Index::default());
        let _ = std::fs::remove_file(path);
    }
}
