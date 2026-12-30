//! Turns the genre tags of songs into a tidy list of genres. Tags often have several genres in one
//! text, such as "House, Techno" or "Disco/Funk", and different spellings of the same genre.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

// Spelled like the genres and styles on Discogs, where these exist. Names with several words have to
// be listed here to be recognized in a text without separators, such as "Deep House Techno".
#[rustfmt::skip]
const GENRES: &[&str] = &[
	"A Cappella", "Abstract", "Acid", "Acid House", "Acid Jazz", "Acid Techno", "Acid Trance",
	"African", "Afro House", "Afro-Cuban", "Afro-Cuban Jazz", "Afrobeat", "Alternative",
	"Alternative Rock", "Ambient", "Ambient House", "Ambient Techno", "Arabic", "Art Pop",
	"Art Rock", "Audiobook", "Avantgarde", "Balearic", "Bass", "Bass Music", "Bassline", "Beat",
	"Berlin-School", "Big Band", "Big Beat", "Black Metal", "Bleep", "Blues", "Blues Rock",
	"Boogie", "Boom Bap", "Booty Bass", "Bop", "Bossa Nova", "Brass & Military", "Breakbeat",
	"Breakcore", "Breaks", "Britpop", "Broken Beat", "Chamber Pop", "Chanson", "Children's",
	"Chillout", "Chiptune", "Classic House", "Classic Rock", "Classical", "Club", "Coldwave",
	"Comedy", "Conscious", "Contemporary Jazz", "Contemporary R&B", "Cool Jazz", "Country",
	"Country Rock", "Dance", "Dancehall", "Dark Ambient", "Dark Jazz", "Darkwave", "Death Metal",
	"Deep House", "Deep Techno", "Detroit Techno", "Disco", "Disco House", "Donk", "Doom Metal",
	"Doomcore", "Downtempo", "Dream Pop", "Drone", "Drum n Bass", "Dub", "Dub House", "Dub Techno",
	"Dubstep", "Dungeon Synth", "Eastern European", "Easy Listening", "EBM", "EDM", "Electro",
	"Electro House", "Electro-Industrial", "Electroclash", "Electronic", "Electronic Rock",
	"Electronica", "Ethereal", "Ethnic", "Euro House", "Euro-Disco", "Eurodance", "Experimental",
	"Experimental Rock", "Field Recording", "Folk", "Folk Rock", "Folktronica", "Footwork",
	"Free Improvisation", "Free Jazz", "Freestyle", "Funk", "Funk Metal", "Funk Rock",
	"Funky House", "Fusion", "Future Jazz", "Gabber", "Gangsta", "Garage", "Garage House",
	"Garage Rock", "German", "Ghetto House", "Ghettotech", "Glam", "Glitch", "Goa Trance",
	"Gospel", "Gothic Rock", "Grime", "Grunge", "Halftime", "Hands Up", "Happy Hardcore",
	"Hard Bop", "Hard House", "Hard Rock", "Hard Techno", "Hard Trance", "Hardcore",
	"Hardcore Techno", "Hardstyle", "Heavy Metal", "Hi NRG", "Hip Hop", "Hip-House", "House",
	"IDM", "Illbient", "Indie", "Indie Dance", "Indie Pop", "Indie Rock", "Industrial",
	"Industrial Techno", "Instrumental", "Italo House", "Italo-Disco", "Italodance", "J-pop",
	"Jazz", "Jazz-Funk", "Jazz-Rock", "Jazzdance", "Jazzy Hip-Hop", "Juke", "Jumpstyle", "Jungle",
	"K-pop", "Krautrock", "Latin", "Latin House", "Latin Jazz", "Latin Pop", "Leftfield",
	"Leftfield House", "Lo-Fi", "Lounge", "Makina", "Melodic House", "Melodic Techno", "Metal",
	"Middle Eastern", "Minimal", "Minimal House", "Minimal Synth", "Minimal Techno",
	"Modern Classical", "Musique Concrète", "Neo Soul", "Neo-Classical", "Neo-Prog", "New Age",
	"New Beat", "New Jack Swing", "New Romantic", "New Wave", "No Wave", "Noise", "Noise Rock",
	"Non-Music", "Nu Metal", "Nu-Disco", "Organic House", "P.Funk", "Pop", "Pop Rap", "Pop Rock",
	"Post Rock", "Post-Hardcore", "Post-Punk", "Power Electronics", "Power Metal", "Prog Rock",
	"Progressive Breaks", "Progressive House", "Progressive Metal", "Progressive Rock",
	"Progressive Trance", "Psy-Trance", "Psychedelic", "Psychedelic Rock", "Psychedelic Soul",
	"Punk", "Punk Rock", "R&B", "Rap", "Rave", "Re-Edits", "Reggae", "Reggae-Pop", "Reggaeton",
	"Religious", "Rhythm & Blues", "Rhythmic Noise", "Rhythmic Soul", "Rock", "Rock & Roll",
	"Rockabilly", "Rocksteady", "Roots Reggae", "Salsa", "Samba", "Schranz", "Score", "Shoegaze",
	"Ska", "Smooth Jazz", "Soft Rock", "Soul", "Soul House", "Soul-Jazz", "Soulful House",
	"Soundtrack", "Space-Age", "Speed Garage", "Speedcore", "Spoken Word", "Stage & Screen",
	"Surf", "Swing", "Symphonic Rock", "Synth-pop", "Synthwave", "Tango", "Tech House",
	"Tech Trance", "Techno", "Theme", "Thrash", "Traditional", "Trance", "Trap", "Tribal",
	"Tribal House", "Trip Hop", "Tropical House", "Turkish", "Turntablism", "UK Bass", "UK Funky",
	"UK Garage", "Vaporwave", "Vocal", "Vocal House", "Vocal Trance", "World",
];

// Other spellings, and what they stand for
#[rustfmt::skip]
const ALIASES: &[(&str, &[&str])] = &[
	("Africa", &["African"]),
	("Break", &["Breaks"]),
	("Breakbeats", &["Breakbeat"]),
	("Breakz", &["Breaks"]),
	("Broken", &["Broken Beat"]),
	("Broken Beats", &["Broken Beat"]),
	("Chill", &["Chillout"]),
	("D&B", &["Drum n Bass"]),
	("Dance Pop", &["Dance", "Pop"]),
	("DnB", &["Drum n Bass"]),
	("Downbeat", &["Downtempo"]),
	("Drum and Bass", &["Drum n Bass"]),
	("Elec", &["Electronic"]),
	("Electronic Dance Music", &["EDM"]),
	("Electronics", &["Electronic"]),
	("Elektronik", &["Electronic"]),
	("Elektronika", &["Electronica"]),
	("Elektronisch", &["Electronic"]),
	("Hardcore Rave", &["Hardcore", "Rave"]),
	("House Deep", &["Deep House"]),
	("House Progressive", &["Progressive House"]),
	("Indie Rock and Roll", &["Indie Rock"]),
	("Italo", &["Italo-Disco"]),
	("Leftfield House and Techno", &["Leftfield House", "Techno"]),
	("Nu Jazz", &["Future Jazz"]),
	("Psychadelic", &["Psychedelic"]),
	("Psychadelic Rock", &["Psychedelic Rock"]),
	("Psychedlic", &["Psychedelic"]),
	("Psychedlic Rock", &["Psychedelic Rock"]),
	("RnB", &["R&B"]),
	("RnB Swing", &["R&B"]),
	("Rock n Roll", &["Rock & Roll"]),
	("Taneční hudba", &["Dance"]),
	("Techno Detroit", &["Detroit Techno"]),
	("Trance Progressive", &["Progressive Trance"]),
	("Tuskish", &["Turkish"]),
	("UKG", &["UK Garage"]),
	("World Music", &["World"]),
	("Танцевальная музыка", &["Dance"]),
	("Электронная музыка", &["Electronic"]),
	("댄스", &["Dance"]),
	("팝", &["Pop"]),
];

// Texts that don't say anything about the music
#[rustfmt::skip]
const PLACEHOLDERS: &[&str] = &[
	"Other", "Misc", "Miscellaneous", "Unknown", "Unknown Genre", "Unclassifiable",
	"General Unclassifiable", "Unsorted", "Onbekend", "Nieuweindeling", "Various",
	"Various Artists", "None", "Genre", "Undefined", "Default", "Compilation", "Music", "N/A",
];

// Words that are only ignored next to several genres, as in "Early House UK Rave"
const QUALIFIERS: &[&str] = &["classic", "classics", "early", "music", "musik", "new", "old", "uk"];

// Words that are always ignored at the end
const ENDINGS: &[&str] = &["classics", "music", "musik"];

static LOOKUP: LazyLock<HashMap<String, Vec<&'static str>>> = LazyLock::new(|| {
	let genres = GENRES.iter().map(|g| (make_key(g), vec![*g]));
	let aliases = ALIASES.iter().map(|(a, g)| (make_key(a), g.to_vec()));
	genres.chain(aliases).collect()
});

static PLACEHOLDER_KEYS: LazyLock<HashSet<String>> =
	LazyLock::new(|| PLACEHOLDERS.iter().map(|p| make_key(p)).collect());

fn make_regex(pattern: &str) -> Regex {
	Regex::new(pattern).unwrap()
}

static WEBSITE: LazyLock<Regex> =
	LazyLock::new(|| make_regex(r"(?i)https?://|www\.|\.(com|net|org)\b"));
static DETAILS: LazyLock<Regex> =
	LazyLock::new(|| make_regex(r"^\s*([^(\[]*[^(\[\s])\s*[(\[]([^)\]]*)[)\]]\s*$"));
static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| make_regex(r"[,;/\\|\n\r\x00•·]+"));
static WEAK_SEPARATORS: LazyLock<Regex> =
	LazyLock::new(|| make_regex(r"(?i)\s+[-–—]\s+|\s*[&+]\s*|\s+and\s+"));
static WORD_SEPARATORS: LazyLock<Regex> = LazyLock::new(|| make_regex(r"[\s_.\-–—]+"));
// Such as "10s", "'70s" and "1995"
static NUMBER: LazyLock<Regex> = LazyLock::new(|| make_regex(r"(?i)^['’]?\d+(s|er)?$"));

/// The same for all spellings that only differ in case, spaces and punctuation
fn make_key(text: &str) -> String {
	text.to_lowercase()
		.replace('&', "and")
		.chars()
		.filter(|c| c.is_alphanumeric())
		.collect()
}

fn find(text: &str) -> Option<&'static Vec<&'static str>> {
	LOOKUP.get(&make_key(text))
}

/// Splits tags into single genres, and gives different spellings of a genre the same name.
/// Genres which aren't known are kept.
pub fn clean<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
	let mut genres = Vec::new();
	for tag in tags {
		read_tag(tag.as_ref(), &mut genres);
	}
	let mut keys = HashSet::new();
	genres.retain(|g| keys.insert(make_key(g)));
	genres
}

fn read_tag(tag: &str, genres: &mut Vec<String>) {
	if WEBSITE.is_match(tag) || PLACEHOLDER_KEYS.contains(&make_key(tag)) {
		return;
	}
	// Text in parentheses describes the genre before it, as in "Techno (Peak Time / Driving)"
	if let Some(captures) = DETAILS.captures(tag) {
		read_tag(&captures[1], genres);
		for detail in SEPARATORS.split(&captures[2]) {
			for word in WEAK_SEPARATORS.split(detail) {
				genres.extend(find(word).into_iter().flatten().map(|g| g.to_string()));
			}
		}
		return;
	}
	for part in SEPARATORS.split(tag) {
		read_part(part, genres);
	}
}

fn read_part(part: &str, genres: &mut Vec<String>) {
	let is_decoration = |c: char| !c.is_alphanumeric();
	let part = part.trim_matches(is_decoration);
	let key = make_key(part);
	if key.is_empty() || PLACEHOLDER_KEYS.contains(&key) {
		return;
	}
	if let Some(known) = find(part) {
		genres.extend(known.iter().map(|g| g.to_string()));
		return;
	}

	let parts = WEAK_SEPARATORS.split(part).collect::<Vec<_>>();
	if parts.len() > 1 {
		for part in parts {
			read_part(part, genres);
		}
		return;
	}

	let all_words = WORD_SEPARATORS
		.split(part)
		.filter(|w| !w.is_empty())
		.collect::<Vec<_>>();
	let mut words = all_words.clone();
	words.retain(|w| !NUMBER.is_match(w));
	while words.len() > 1 && ENDINGS.contains(&words[words.len() - 1].to_lowercase().as_str()) {
		words.pop();
	}
	if words.is_empty() {
		return;
	}
	if let Some(known) = find(&words.join(" ")) {
		genres.extend(known.iter().map(|g| g.to_string()));
		return;
	}
	if let Some(several) = read_words(&words).filter(|g| g.len() > 1) {
		genres.extend(several.iter().map(|g| g.to_string()));
		return;
	}

	let name = if words.len() == all_words.len() {
		part.split_whitespace().collect::<Vec<_>>().join(" ")
	} else {
		words.join(" ")
	};
	genres.push(fix_case(name));
}

/// Finds the fewest genres that use up all words
fn read_words(words: &[&str]) -> Option<Vec<&'static str>> {
	let mut best: Vec<Option<Vec<&'static str>>> = vec![None; words.len() + 1];
	best[words.len()] = Some(Vec::new());
	for start in (0..words.len()).rev() {
		for end in (start + 1..=words.len()).rev() {
			let Some(rest) = best[end].clone() else {
				continue;
			};
			let is_qualifier =
				end == start + 1 && QUALIFIERS.contains(&words[start].to_lowercase().as_str());
			let mut genres = match find(&words[start..end].join(" ")) {
				Some(genres) => genres.clone(),
				None if is_qualifier => Vec::new(),
				None => continue,
			};
			genres.extend(rest);
			if best[start].as_ref().is_none_or(|b| genres.len() < b.len()) {
				best[start] = Some(genres);
			}
		}
	}
	best.swap_remove(0)
}

fn fix_case(name: String) -> String {
	let is_lower = name == name.to_lowercase();
	// Short names are often abbreviations
	let is_upper = name == name.to_uppercase() && name.chars().count() > 4;
	if !is_lower && !is_upper {
		return name;
	}
	name.split(' ')
		.map(|word| {
			let mut characters = word.chars();
			match characters.next() {
				Some(first) => first
					.to_uppercase()
					.chain(characters.flat_map(char::to_lowercase))
					.collect::<String>(),
				None => String::new(),
			}
		})
		.collect::<Vec<_>>()
		.join(" ")
}

#[cfg(test)]
mod test {
	use super::*;

	fn check(cases: &[(&str, &[&str])]) {
		for (tag, expected) in cases {
			assert_eq!(clean(&[tag]), *expected, "{tag}");
		}
	}

	#[test]
	fn lists_have_no_duplicates() {
		let keys = GENRES.iter().map(|g| make_key(g));
		let aliases = ALIASES.iter().map(|(a, _)| make_key(a));
		let all = keys.chain(aliases).collect::<Vec<_>>();
		let unique = all.iter().collect::<HashSet<_>>();
		assert_eq!(all.len(), unique.len());
		for (_, genres) in ALIASES {
			assert!(genres.iter().all(|g| GENRES.contains(g)), "{genres:?}");
		}
	}

	#[test]
	fn splits_lists() {
		check(&[
			("House, New Beat, Techno", &["House", "New Beat", "Techno"]),
			("Deep House;Techno;House", &["Deep House", "Techno", "House"]),
			("Ska / Reggae", &["Ska", "Reggae"]),
			("Hardcore\\Techno", &["Hardcore", "Techno"]),
			("Drone - Electronic - Classical", &["Drone", "Electronic", "Classical"]),
			("Dance & House", &["Dance", "House"]),
			("deep.house,hip.hop", &["Deep House", "Hip Hop"]),
			("House, , House", &["House"]),
		]);
	}

	#[test]
	fn splits_words_when_all_are_genres() {
		check(&[
			("Electro Techno House", &["Electro", "Techno", "House"]),
			("Early House UK Rave", &["House", "Rave"]),
			("Arabic Folk Music", &["Arabic", "Folk"]),
			("Soulful Tech House", &["Soulful Tech House"]),
		]);
	}

	#[test]
	fn keeps_names_with_several_words() {
		check(&[
			("Deep House", &["Deep House"]),
			("Drum & Bass", &["Drum n Bass"]),
			("Rock & Roll", &["Rock & Roll"]),
			("R&B/Soul", &["R&B", "Soul"]),
			("Bass Music", &["Bass Music"]),
			("Ambient Techno", &["Ambient Techno"]),
		]);
	}

	#[test]
	fn merges_spellings() {
		for tag in ["Trip-Hop", "trip hop", "TRIP HOP", " Trip  Hop "] {
			assert_eq!(clean(&[tag]), ["Trip Hop"]);
		}
		for tag in ["Drum n Bass", "Drum'n'Bass", "drum and bass", "DnB", "D&B"] {
			assert_eq!(clean(&[tag]), ["Drum n Bass"]);
		}
		check(&[
			("TechHouse", &["Tech House"]),
			("House Deep", &["Deep House"]),
			("'70s Disco", &["Disco"]),
			("House 90 - 95", &["House"]),
			("World Music", &["World"]),
			("Танцевальная музыка", &["Dance"]),
		]);
	}

	#[test]
	fn reads_parentheses() {
		check(&[
			("Techno (Peak Time / Driving)", &["Techno"]),
			("World Music (Arabic & Turkish)", &["World", "Arabic", "Turkish"]),
			("[House]", &["House"]),
			("Various (Mixed CD)", &[]),
		]);
	}

	#[test]
	fn ignores_texts_without_genres() {
		check(&[
			("", &[]),
			(" - ", &[]),
			("misc", &[]),
			("N/A", &[]),
			("<Unknown>", &[]),
			("https://example.com", &[]),
		]);
	}

	#[test]
	fn keeps_unknown_genres() {
		check(&[
			("moombahton", &["Moombahton"]),
			("Zouk/Kizomba", &["Zouk", "Kizomba"]),
			("Slow Jam", &["Slow Jam"]),
		]);
	}

	#[test]
	fn combines_tags() {
		assert_eq!(
			clean(&["House, Techno", "techno", "Drum & Bass"]),
			["House", "Techno", "Drum n Bass"]
		);
	}

	#[test]
	fn cleaning_twice_changes_nothing() {
		for genre in GENRES {
			assert_eq!(clean(&[genre]), [*genre]);
		}
	}
}
