//! Tags which are displayed next to songs, but aren't part of the collection index. These are read
//! from the files themselves when needed.

use std::collections::HashSet;
use std::fs::File;
use std::path::Path;

use crate::utils::{get_audio_format, AudioFormat};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongTags {
	pub comment: Option<String>,
	pub bpm: Option<u32>,
	pub label: Option<String>,
}

// In order of preference
const LABEL_NAMES: [&str; 4] = ["ORGANIZATION", "ORGANISATION", "LABEL", "PUBLISHER"];

/// Returns None when the tags of this file can't be read, or when this kind of file isn't supported
pub fn read_song_tags<P: AsRef<Path>>(path: P) -> Option<SongTags> {
	match get_audio_format(&path)? {
		AudioFormat::AIFF | AudioFormat::MP3 => read_id3(path.as_ref()),
		AudioFormat::FLAC => read_flac(path.as_ref()),
		AudioFormat::MP4 | AudioFormat::M4B => read_mp4(path.as_ref()),
		_ => None,
	}
}

fn read_id3(path: &Path) -> Option<SongTags> {
	let tag = match id3::Tag::read_from2(File::open(path).ok()?) {
		Ok(tag) => tag,
		Err(error) => error.partial_tag?,
	};
	// Some software stores its own data in comments with a description (eg. iTunNORM)
	let comments = tag
		.comments()
		.filter(|c| c.description.is_empty())
		.map(|c| c.text.as_str());
	let frame = |name: &str| {
		id3::TagLike::get(&tag, name).and_then(|f| f.content().text().map(str::to_owned))
	};
	let label = find_label(|name| {
		tag.extended_texts()
			.filter(|t| t.description.eq_ignore_ascii_case(name))
			.flat_map(|t| split(&t.value))
			.collect()
	})
	.or_else(|| join(split(&frame("TPUB").unwrap_or_default()), ", "));
	Some(SongTags {
		comment: join(comments, "\n\n"),
		bpm: frame("TBPM").and_then(|b| parse_bpm(&b)),
		label,
	})
}

fn read_flac(path: &Path) -> Option<SongTags> {
	let tag = metaflac::Tag::read_from_path(path).ok()?;
	let vorbis = tag.vorbis_comments()?;
	let values = |name: &str| vorbis.get(name).cloned().unwrap_or_default();
	Some(SongTags {
		comment: join(values("COMMENT").iter().map(String::as_str), "\n\n"),
		bpm: values("BPM").first().and_then(|b| parse_bpm(b)),
		label: find_label(values),
	})
}

fn read_mp4(path: &Path) -> Option<SongTags> {
	let config = mp4ameta::ReadConfig {
		read_meta_items: true,
		read_image_data: false,
		..mp4ameta::ReadConfig::NONE
	};
	let tag = mp4ameta::Tag::read_with_path(path, &config).ok()?;
	Some(SongTags {
		comment: join(tag.comments(), "\n\n"),
		bpm: tag.bpm().and_then(|b| parse_bpm(&b.to_string())),
		label: find_label(|name| {
			let ident = mp4ameta::FreeformIdent::new_borrowed("com.apple.iTunes", name);
			tag.strings_of(&ident).map(str::to_owned).collect()
		}),
	})
}

fn split(value: &str) -> Vec<&str> {
	value.split('\0').collect()
}

fn find_label<S: AsRef<str>>(get_values: impl Fn(&str) -> Vec<S>) -> Option<String> {
	LABEL_NAMES
		.iter()
		.find_map(|name| join(get_values(name).iter().map(|v| v.as_ref()), ", "))
}

fn join<'a>(values: impl IntoIterator<Item = &'a str>, separator: &str) -> Option<String> {
	let mut known = HashSet::new();
	let values = values
		.into_iter()
		.map(|v| v.trim_matches(|c: char| c.is_whitespace() || c == '\0'))
		.filter(|v| !v.is_empty() && known.insert(*v))
		.collect::<Vec<_>>();
	(!values.is_empty()).then(|| values.join(separator))
}

fn parse_bpm(value: &str) -> Option<u32> {
	let value = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
	let bpm = value.replace(',', ".").parse::<f32>().ok()?.round();
	// Leave out mistakes such as 0 or 13798
	(20.0..1000.0).contains(&bpm).then_some(bpm as u32)
}

#[cfg(test)]
mod test {
	use super::*;

	use id3::{frame, TagLike, Version};

	#[test]
	fn parses_bpm() {
		assert_eq!(parse_bpm("128"), Some(128));
		assert_eq!(parse_bpm("121,96"), Some(122));
		assert_eq!(parse_bpm("0"), None);
		assert_eq!(parse_bpm("13798"), None);
		assert_eq!(parse_bpm("fast"), None);
	}

	#[test]
	fn joins_different_values() {
		assert_eq!(join(["a ", "", "b", "a"], ", "), Some("a, b".to_owned()));
		assert_eq!(join([" ", "\0"], ", "), None);
	}

	#[test]
	fn reads_tags() {
		let make_comment = |description: &str, text: &str| frame::Comment {
			lang: "eng".to_owned(),
			description: description.to_owned(),
			text: text.to_owned(),
		};
		let directory = std::env::temp_dir().join(format!("polaris-tags-{}", std::process::id()));
		std::fs::create_dir_all(&directory).unwrap();
		for name in ["sample.mp3", "sample.aif"] {
			let path = directory.join(name);
			std::fs::copy(Path::new("test-data/formats").join(name), &path).unwrap();
			let mut tag = id3::Tag::new();
			tag.add_frame(make_comment("", "Nice"));
			tag.add_frame(make_comment("iTunNORM", "0000"));
			tag.set_text("TBPM", "174");
			tag.set_text("TPUB", "Publisher");
			tag.write_to_path(&path, Version::Id3v24).unwrap();
			let mut expected = SongTags {
				comment: Some("Nice".to_owned()),
				bpm: Some(174),
				label: Some("Publisher".to_owned()),
			};
			assert_eq!(read_song_tags(&path), Some(expected.clone()));

			tag.add_frame(frame::ExtendedText {
				description: "Organization".to_owned(),
				value: "Label".to_owned(),
			});
			tag.write_to_path(&path, Version::Id3v24).unwrap();
			expected.label = Some("Label".to_owned());
			assert_eq!(read_song_tags(&path), Some(expected));
		}
		std::fs::remove_dir_all(&directory).unwrap();

		let flac = read_song_tags("test-data/multivalue/multivalue.flac").unwrap();
		assert_eq!(flac.label.as_deref(), Some("TEST LABEL, OTHER LABEL"));
		// The page reads these itself
		assert_eq!(read_song_tags("test-data/formats/sample.ogg"), None);
	}
}
