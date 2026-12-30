//! Reads the duration of WAV and AIFF files from their headers.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::app::aiff;

/// Returns the duration in seconds, or None when the file doesn't describe it.
pub fn read_duration<P: AsRef<Path>>(path: P) -> io::Result<Option<u32>> {
	let file = File::open(path)?;
	let file_size = file.metadata()?.len();
	if file_size < 12 {
		return Ok(None);
	}

	let mut reader = BufReader::new(file);
	let mut form = [0; 12];
	reader.read_exact(&mut form)?;
	let is_wav = match (&form[0..4], &form[8..12]) {
		(b"RIFF", b"WAVE") => true,
		(b"FORM", b"AIFF") | (b"FORM", b"AIFC") => false,
		_ => return Ok(None),
	};
	let is_compressed = &form[8..12] == b"AIFC";

	let mut format = None;
	let mut data_size = None;
	let mut position = 12;
	while (format.is_none() || data_size.is_none()) && position + 8 <= file_size {
		let mut chunk = [0; 8];
		reader.seek(SeekFrom::Start(position))?;
		reader.read_exact(&mut chunk)?;
		let size_bytes = [chunk[4], chunk[5], chunk[6], chunk[7]];
		let chunk_size = match is_wav {
			true => u32::from_le_bytes(size_bytes),
			false => u32::from_be_bytes(size_bytes),
		} as u64;
		position += 8;

		// Tolerate chunks which claim to be larger than the file
		let available = chunk_size.min(file_size - position);
		match &chunk[0..4] {
			b"fmt " if is_wav => format = Some(read_start(&mut reader, available)?),
			b"COMM" if !is_wav => format = Some(read_start(&mut reader, available)?),
			b"data" if is_wav => data_size = Some(available),
			// Samples are preceded by an offset and a block size
			b"SSND" if !is_wav => data_size = Some(available.saturating_sub(8)),
			_ => (),
		}

		position += chunk_size + chunk_size % 2;
	}

	let (Some(format), Some(data_size)) = (format, data_size) else {
		return Ok(None);
	};

	let seconds = if is_wav {
		wav_seconds(&format, data_size)
	} else {
		aiff_seconds(&format, is_compressed, data_size)
	};
	Ok(seconds.map(|s| s as u32))
}

/// Reads the part of a chunk which describes the audio format.
fn read_start<R: Read>(reader: &mut R, chunk_size: u64) -> io::Result<Vec<u8>> {
	let mut bytes = vec![0; chunk_size.min(22) as usize];
	reader.read_exact(&mut bytes)?;
	Ok(bytes)
}

fn wav_seconds(format: &[u8], data_size: u64) -> Option<u64> {
	let bytes_per_second = u32::from_le_bytes(format.get(8..12)?.try_into().ok()?);
	data_size.checked_div(bytes_per_second as u64)
}

fn aiff_seconds(format: &[u8], is_compressed: bool, data_size: u64) -> Option<u64> {
	let common = aiff::parse_common_chunk(format, is_compressed)?;
	let frame_size = common.channels as u64 * common.sample_size as u64;
	let num_frames = (data_size / frame_size).min(common.num_frames as u64);
	num_frames.checked_div(common.sample_rate as u64)
}

#[cfg(test)]
mod test {
	use super::*;
	use crate::test::prepare_test_directory;
	use crate::test_name;

	const WAV_FORMAT: [u8; 16] = [
		1, 0, 1, 0, 0x40, 0x1F, 0, 0, 0x80, 0x3E, 0, 0, 2, 0, 16, 0, // 8kHz, 16-bit, mono
	];

	fn wav_chunk(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
		let mut bytes = id.to_vec();
		bytes.extend((content.len() as u32).to_le_bytes());
		bytes.extend(content);
		bytes.resize(bytes.len() + content.len() % 2, 0);
		bytes
	}

	fn aiff_chunk(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
		let mut bytes = id.to_vec();
		bytes.extend((content.len() as u32).to_be_bytes());
		bytes.extend(content);
		bytes.resize(bytes.len() + content.len() % 2, 0);
		bytes
	}

	fn make_wav(seconds: usize) -> Vec<u8> {
		let mut content = b"WAVE".to_vec();
		content.extend(wav_chunk(b"LIST", b"odd"));
		content.extend(wav_chunk(b"fmt ", &WAV_FORMAT));
		content.extend(wav_chunk(b"data", &vec![0; seconds * 16_000]));
		wav_chunk(b"RIFF", &content)
	}

	fn make_aiff(seconds: usize) -> Vec<u8> {
		let mut common = 1u16.to_be_bytes().to_vec();
		common.extend((seconds as u32 * 8_000).to_be_bytes());
		common.extend(16u16.to_be_bytes());
		common.extend([0x40, 0x0B, 0xFA, 0, 0, 0, 0, 0, 0, 0]);

		let mut content = b"AIFF".to_vec();
		content.extend(aiff_chunk(b"NAME", b"odd"));
		content.extend(aiff_chunk(b"SSND", &vec![0; 8 + seconds * 16_000]));
		content.extend(aiff_chunk(b"COMM", &common));
		aiff_chunk(b"FORM", &content)
	}

	fn duration(name: &str, content: &[u8]) -> Option<u32> {
		let path = prepare_test_directory(name).join("test");
		std::fs::write(&path, content).unwrap();
		read_duration(&path).unwrap()
	}

	#[test]
	fn reads_wav() {
		assert_eq!(duration(&test_name!(), &make_wav(3)), Some(3));
	}

	#[test]
	fn reads_aiff() {
		assert_eq!(duration(&test_name!(), &make_aiff(3)), Some(3));
	}

	#[test]
	fn tolerates_truncated_file() {
		let mut wav = make_wav(5);
		wav.truncate(wav.len() - 2 * 16_000);
		assert_eq!(duration(&test_name!(), &wav), Some(3));
	}

	#[test]
	fn ignores_other_files() {
		assert_eq!(duration(&test_name!(), b""), None);
		assert_eq!(duration(&test_name!(), b"not an audio file"), None);
		assert_eq!(duration(&test_name!(), &make_wav(3)[..30]), None);
	}
}
