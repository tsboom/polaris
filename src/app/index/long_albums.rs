use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

const MIN_SONGS: usize = 5;
const MIN_DURATION: i64 = 30 * 60; // Exclusive

// Words that tell versions of the same song apart
static VERSION: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"\b(remix(es|ed)?|rmx|re-?edit|edit|mix|dub|version|instrumental|a ?cap+ell?a|live|remaster(ed)?|rework|bootleg|vip|demo|extended|reprise|flip|refix|remake)\b").unwrap()
});
static BRACKETS: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"\([^()]*\)|\[[^\[\]]*\]").unwrap());
static FEATURING: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"\s(feat|ft|featuring)\b.*$").unwrap());
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—]\s+(.*)$").unwrap());

// "Song (Someone Remix)", "Song [Live]", "Song - Radio Edit" and "Song feat. Someone" are all "song".
// Expects lowercase.
fn song_name(title: &str) -> String {
	let name = BRACKETS.replace_all(title, " ");
	let name = FEATURING.replace(&name, "");
	let name = match SUFFIX.captures(&name) {
		Some(c) if VERSION.is_match(&c[1]) => &name[..c.get(0).unwrap().start()],
		_ => name.as_ref(),
	};
	let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
	if name.is_empty() {
		title.to_owned()
	} else {
		name
	}
}

fn count_different_songs<'a>(titles: impl Iterator<Item = &'a str>) -> usize {
	let mut names = titles.map(song_name).collect::<Vec<_>>();
	names.sort();
	names.dedup();
	// "Song Someone Remix", next to "Song"
	let is_version = |name: &str| {
		VERSION.is_match(name)
			&& names.iter().any(|other| {
				name.strip_prefix(other.as_str())
					.is_some_and(|rest| rest.starts_with(' ') && VERSION.is_match(rest))
			})
	};
	names.iter().filter(|n| !is_version(n)).count()
}

/// Whether an album has more than four different songs, and lasts over half an hour.
/// Expects the title and duration in seconds of each song.
pub fn is_long_album(songs: impl Iterator<Item = (String, i64)>) -> bool {
	// The same recording may be there several times, such as in different file types, and counts once
	let mut durations = HashMap::<String, i64>::new();
	for (title, duration) in songs {
		let longest = durations.entry(title.trim().to_lowercase()).or_default();
		*longest = duration.max(*longest);
	}
	durations.len() >= MIN_SONGS
		&& durations.values().sum::<i64>() > MIN_DURATION
		&& count_different_songs(durations.keys().map(|t| t.as_str())) >= MIN_SONGS
}

#[cfg(test)]
mod test {
	use super::*;

	fn count(titles: &[&str]) -> usize {
		count_different_songs(titles.iter().copied())
	}

	fn is_long(titles: &[&str], minutes: i64) -> bool {
		is_long_album(titles.iter().map(|t| (t.to_string(), minutes * 60)))
	}

	#[test]
	fn versions_of_a_song_count_once() {
		assert_eq!(
			count(&[
				"song",
				"song (someone remix)",
				"song [live]",
				"song - radio edit",
				"song feat. someone",
				"song someone remix",
			]),
			1
		);
	}

	#[test]
	fn similar_names_are_different_songs() {
		assert_eq!(count(&["song", "song two", "song - part two", "alive"]), 4);
		assert_eq!(count(&["(intro)", "[outro]"]), 2);
	}

	#[test]
	fn needs_five_songs_and_more_than_half_an_hour() {
		assert!(is_long(&["a", "b", "c", "d", "e"], 7));
		assert!(!is_long(&["a", "b", "c", "d", "e"], 6));
		assert!(!is_long(&["a", "b", "c", "d"], 20));
		assert!(!is_long(&["a", "b", "c", "d", "a (remix)"], 20));
	}

	#[test]
	fn copies_of_a_song_count_once() {
		let titles = ["a", "b", "c", "d", "e", "A", "B ", "C", "D", "E"];
		assert!(!is_long(&titles, 6));
		assert!(is_long(&titles, 7));
	}
}
