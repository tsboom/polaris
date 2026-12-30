//! Serves AIFF files as WAV.
//!
//! Most web browsers can't play AIFF files, but can play WAV files. Both usually contain the same
//! uncompressed samples, with different headers and byte order. This makes it possible to convert
//! any portion of a file as it is being read, without re-encoding audio or losing any quality.

use std::io::{self, SeekFrom};
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use tokio::fs::File;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt, ReadBuf};

// Must be a multiple of every supported sample size (1, 2, 3 and 4 bytes).
const BUFFER_SIZE: u64 = 192 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SampleFormat {
	BigEndianInteger,
	LittleEndianInteger,
	BigEndianFloat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Layout {
	channels: u16,
	sample_rate: u32,
	sample_size: u16, // In bytes
	format: SampleFormat,
	data_start: u64,
	data_size: u64,
}

pub(super) struct CommonChunk {
	pub channels: u16,
	pub num_frames: u32,
	pub sample_rate: u32,
	pub sample_size: u16, // In bytes
	format: SampleFormat,
}

/// Presents an AIFF file as a WAV file.
pub struct WavReader {
	file: File,
	layout: Layout,
	header: Vec<u8>,
	position: u64,
	buffer: Vec<u8>,
	// Where `buffer` belongs within the audio samples
	buffer_start: u64,
	buffer_state: BufferState,
}

enum BufferState {
	Empty,
	Seeking,
	Reading { filled: usize },
	Ready,
}

impl WavReader {
	/// Returns None when the file isn't an AIFF file which can be presented as WAV.
	pub async fn new(file: &mut File) -> io::Result<Option<Self>> {
		let Some(layout) = read_layout(file).await? else {
			return Ok(None);
		};
		let Some(header) = make_wav_header(&layout) else {
			return Ok(None);
		};
		Ok(Some(Self {
			file: file.try_clone().await?,
			layout,
			header,
			position: 0,
			buffer: Vec::new(),
			buffer_start: 0,
			buffer_state: BufferState::Empty,
		}))
	}

	#[allow(clippy::len_without_is_empty)]
	pub fn len(&self) -> u64 {
		// Chunks with an odd size are followed by a padding byte
		self.header.len() as u64 + self.layout.data_size + self.layout.data_size % 2
	}

	/// Fills `buffer` with converted samples, including the one at the specified offset.
	fn poll_fill_buffer(&mut self, cx: &mut Context<'_>, offset: u64) -> Poll<io::Result<()>> {
		loop {
			match self.buffer_state {
				BufferState::Ready
					if offset >= self.buffer_start
						&& offset < self.buffer_start + self.buffer.len() as u64 =>
				{
					return Poll::Ready(Ok(()));
				}
				BufferState::Empty | BufferState::Ready => {
					self.buffer_start = offset - offset % self.layout.sample_size as u64;
					let size = BUFFER_SIZE.min(self.layout.data_size - self.buffer_start);
					self.buffer.resize(size as usize, 0);
					let file_offset = self.layout.data_start + self.buffer_start;
					Pin::new(&mut self.file).start_seek(SeekFrom::Start(file_offset))?;
					self.buffer_state = BufferState::Seeking;
				}
				BufferState::Seeking => {
					ready!(Pin::new(&mut self.file).poll_complete(cx))?;
					self.buffer_state = BufferState::Reading { filled: 0 };
				}
				BufferState::Reading { filled } if filled == self.buffer.len() => {
					convert_samples(&mut self.buffer, &self.layout);
					self.buffer_state = BufferState::Ready;
				}
				BufferState::Reading { filled } => {
					let mut buf = ReadBuf::new(&mut self.buffer[filled..]);
					ready!(Pin::new(&mut self.file).poll_read(cx, &mut buf))?;
					let num_read = buf.filled().len();
					if num_read == 0 {
						return Poll::Ready(Err(io::ErrorKind::UnexpectedEof.into()));
					}
					self.buffer_state = BufferState::Reading {
						filled: filled + num_read,
					};
				}
			}
		}
	}
}

impl AsyncRead for WavReader {
	fn poll_read(
		self: Pin<&mut Self>,
		cx: &mut Context<'_>,
		buf: &mut ReadBuf<'_>,
	) -> Poll<io::Result<()>> {
		let this = self.get_mut();
		let header_size = this.header.len() as u64;

		if buf.remaining() == 0 || this.position >= this.len() {
			return Poll::Ready(Ok(()));
		}

		let num_copied = if this.position < header_size {
			let available = &this.header[this.position as usize..];
			let size = available.len().min(buf.remaining());
			buf.put_slice(&available[..size]);
			size
		} else if this.position - header_size >= this.layout.data_size {
			buf.put_slice(&[0]);
			1
		} else {
			let offset = this.position - header_size;
			ready!(this.poll_fill_buffer(cx, offset))?;
			let available = &this.buffer[(offset - this.buffer_start) as usize..];
			let size = available.len().min(buf.remaining());
			buf.put_slice(&available[..size]);
			size
		};

		this.position += num_copied as u64;
		Poll::Ready(Ok(()))
	}
}

impl AsyncSeek for WavReader {
	fn start_seek(self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
		let this = self.get_mut();
		let position = match position {
			SeekFrom::Start(p) => Some(p),
			SeekFrom::End(d) => this.len().checked_add_signed(d),
			SeekFrom::Current(d) => this.position.checked_add_signed(d),
		};
		this.position = position.ok_or(io::ErrorKind::InvalidInput)?;
		Ok(())
	}

	fn poll_complete(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<u64>> {
		Poll::Ready(Ok(self.position))
	}
}

fn convert_samples(samples: &mut [u8], layout: &Layout) {
	match (layout.format, layout.sample_size) {
		// 8-bit samples are signed in AIFF files, but not in WAV files
		(_, 1) => samples.iter_mut().for_each(|s| *s ^= 0x80),
		(SampleFormat::LittleEndianInteger, _) => (),
		(_, size) => samples
			.chunks_exact_mut(size as usize)
			.for_each(|s| s.reverse()),
	}
}

async fn read_layout(file: &mut File) -> io::Result<Option<Layout>> {
	let file_size = file.metadata().await?.len();
	if file_size < 12 {
		return Ok(None);
	}

	let mut form = [0; 12];
	file.seek(SeekFrom::Start(0)).await?;
	file.read_exact(&mut form).await?;
	let is_compressed = match (&form[0..4], &form[8..12]) {
		(b"FORM", b"AIFF") => false,
		(b"FORM", b"AIFC") => true,
		_ => return Ok(None),
	};

	let mut common = None;
	let mut data = None;
	let mut position = 12;
	while (common.is_none() || data.is_none()) && position + 8 <= file_size {
		let mut chunk = [0; 8];
		file.seek(SeekFrom::Start(position)).await?;
		file.read_exact(&mut chunk).await?;
		let chunk_size = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as u64;
		position += 8;

		// Tolerate chunks which claim to be larger than the file
		let available = chunk_size.min(file_size - position);
		match &chunk[0..4] {
			b"COMM" => {
				let mut bytes = vec![0; available.min(22) as usize];
				file.read_exact(&mut bytes).await?;
				match parse_common_chunk(&bytes, is_compressed) {
					Some(c) => common = Some(c),
					None => return Ok(None),
				}
			}
			b"SSND" if available >= 8 => {
				let padding = file.read_u32().await? as u64;
				let _block_size = file.read_u32().await?;
				data = Some((
					position + 8 + padding,
					(available - 8).saturating_sub(padding),
				));
			}
			_ => (),
		}

		position += chunk_size + chunk_size % 2;
	}

	let (Some(common), Some((data_start, data_size))) = (common, data) else {
		return Ok(None);
	};

	let frame_size = common.channels as u64 * common.sample_size as u64;
	let num_frames = (data_size / frame_size).min(common.num_frames as u64);
	Ok(Some(Layout {
		channels: common.channels,
		sample_rate: common.sample_rate,
		sample_size: common.sample_size,
		format: common.format,
		data_start,
		data_size: num_frames * frame_size,
	}))
}

pub(super) fn parse_common_chunk(bytes: &[u8], is_compressed: bool) -> Option<CommonChunk> {
	if bytes.len() < 18 {
		return None;
	}

	let channels = u16::from_be_bytes([bytes[0], bytes[1]]);
	let num_frames = u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
	let bits_per_sample = u16::from_be_bytes([bytes[6], bytes[7]]);

	// The sample rate is an 80-bit floating point number
	let exponent = u16::from_be_bytes([bytes[8], bytes[9]]) as i32 - 16383;
	let mantissa = u64::from_be_bytes(bytes[10..18].try_into().ok()?);
	if !(0..32).contains(&exponent) {
		return None;
	}
	let sample_rate = (mantissa >> (63 - exponent)) as u32;

	let format = if is_compressed {
		match bytes.get(18..22)? {
			b"NONE" | b"twos" | b"in24" | b"in32" => SampleFormat::BigEndianInteger,
			b"sowt" => SampleFormat::LittleEndianInteger,
			b"fl32" | b"FL32" if bits_per_sample == 32 => SampleFormat::BigEndianFloat,
			_ => return None,
		}
	} else {
		SampleFormat::BigEndianInteger
	};

	if channels == 0 || sample_rate == 0 || !(1..=32).contains(&bits_per_sample) {
		return None;
	}

	Some(CommonChunk {
		channels,
		num_frames,
		sample_rate,
		sample_size: bits_per_sample.div_ceil(8),
		format,
	})
}

/// Returns None when the audio doesn't fit in a WAV file.
fn make_wav_header(layout: &Layout) -> Option<Vec<u8>> {
	const PCM: u16 = 1;
	const FLOAT: u16 = 3;
	const EXTENSIBLE: u16 = 0xFFFE;
	const GUID_SUFFIX: [u8; 14] = [
		0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
	];

	let bits_per_sample = layout.sample_size * 8;
	let frame_size = layout.channels.checked_mul(layout.sample_size)?;
	let byte_rate = layout.sample_rate.checked_mul(frame_size as u32)?;
	let data_size = u32::try_from(layout.data_size).ok()?;
	let encoding = match layout.format {
		SampleFormat::BigEndianFloat => FLOAT,
		_ => PCM,
	};

	let is_extensible = layout.channels > 2 || bits_per_sample > 16;
	let format_size: u32 = if is_extensible { 40 } else { 16 };
	let riff_size = (4 + 8 + format_size + 8)
		.checked_add(data_size)?
		.checked_add(data_size % 2)?;

	let mut header = Vec::new();
	header.extend(b"RIFF");
	header.extend(riff_size.to_le_bytes());
	header.extend(b"WAVEfmt ");
	header.extend(format_size.to_le_bytes());
	header.extend(if is_extensible { EXTENSIBLE } else { encoding }.to_le_bytes());
	header.extend(layout.channels.to_le_bytes());
	header.extend(layout.sample_rate.to_le_bytes());
	header.extend(byte_rate.to_le_bytes());
	header.extend(frame_size.to_le_bytes());
	header.extend(bits_per_sample.to_le_bytes());
	if is_extensible {
		let channel_mask: u32 = match layout.channels {
			1 => 0x4,
			2 => 0x3,
			_ => 0,
		};
		header.extend(22u16.to_le_bytes());
		header.extend(bits_per_sample.to_le_bytes());
		header.extend(channel_mask.to_le_bytes());
		header.extend(encoding.to_le_bytes());
		header.extend(GUID_SUFFIX);
	}
	header.extend(b"data");
	header.extend(data_size.to_le_bytes());
	Some(header)
}

#[cfg(test)]
mod test {
	use super::*;
	use crate::test::prepare_test_directory;
	use crate::test_name;

	fn chunk(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
		let mut bytes = id.to_vec();
		bytes.extend((content.len() as u32).to_be_bytes());
		bytes.extend(content);
		if content.len() % 2 == 1 {
			bytes.push(0);
		}
		bytes
	}

	/// 44.1kHz file with metadata before the samples
	fn make_aiff(channels: u16, bits: u16, compression: Option<&[u8; 4]>, data: &[u8]) -> Vec<u8> {
		let num_frames = data.len() as u32 / (channels * bits.div_ceil(8)) as u32;
		let mut common = Vec::new();
		common.extend(channels.to_be_bytes());
		common.extend(num_frames.to_be_bytes());
		common.extend(bits.to_be_bytes());
		common.extend([0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
		common.extend(compression.map(|c| c.to_vec()).unwrap_or_default());

		let mut content = match compression {
			Some(_) => b"AIFC".to_vec(),
			None => b"AIFF".to_vec(),
		};
		content.extend(chunk(b"ID3 ", &[1, 2, 3]));
		content.extend(chunk(b"COMM", &common));
		content.extend(chunk(b"SSND", &[&[0; 8], data].concat()));
		content.extend(chunk(b"NAME", b"after"));
		chunk(b"FORM", &content)
	}

	async fn open(name: &str, content: &[u8]) -> Option<WavReader> {
		let path = prepare_test_directory(name).join("test.aiff");
		tokio::fs::write(&path, content).await.unwrap();
		let mut file = File::open(&path).await.unwrap();
		WavReader::new(&mut file).await.unwrap()
	}

	async fn convert(name: &str, content: &[u8]) -> Vec<u8> {
		let mut reader = open(name, content).await.unwrap();
		let mut bytes = Vec::new();
		reader.read_to_end(&mut bytes).await.unwrap();
		assert_eq!(bytes.len() as u64, reader.len());
		let riff_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
		assert_eq!(bytes.len() as u32, riff_size + 8);
		bytes
	}

	#[tokio::test]
	async fn converts_16_bit() {
		let wav = convert(&test_name!(), &make_aiff(2, 16, None, &[1, 2, 3, 4])).await;
		assert_eq!(wav.len(), 48);
		assert_eq!(&wav[24..28], &44100u32.to_le_bytes());
		assert_eq!(&wav[36..], b"data\x04\0\0\0\x02\x01\x04\x03");
	}

	#[tokio::test]
	async fn converts_24_bit_with_padding() {
		let wav = convert(&test_name!(), &make_aiff(1, 24, None, &[1, 2, 3])).await;
		assert_eq!(&wav[60..], b"data\x03\0\0\0\x03\x02\x01\0");
	}

	#[tokio::test]
	async fn converts_8_bit() {
		let wav = convert(
			&test_name!(),
			&make_aiff(1, 8, None, &[0, 0x7F, 0x80, 0xFF]),
		)
		.await;
		assert_eq!(&wav[44..], &[0x80, 0xFF, 0, 0x7F]);
	}

	#[tokio::test]
	async fn converts_little_endian() {
		let wav = convert(
			&test_name!(),
			&make_aiff(1, 16, Some(b"sowt"), &[1, 2, 3, 4]),
		)
		.await;
		assert_eq!(&wav[44..], &[1, 2, 3, 4]);
	}

	#[tokio::test]
	async fn ignores_unsupported_files() {
		let compressed = make_aiff(1, 16, Some(b"ima4"), &[1, 2, 3, 4]);
		assert!(open(&test_name!(), &compressed).await.is_none());
		assert!(open(&test_name!(), b"not an AIFF file").await.is_none());
		assert!(open(&test_name!(), b"").await.is_none());
	}

	#[tokio::test]
	async fn handles_truncated_file() {
		let mut aiff = make_aiff(2, 16, None, &[1; 400]);
		aiff.truncate(200);
		let wav = convert(&test_name!(), &aiff).await;
		assert!(wav.len() > 44 && wav.len() < 200);
	}

	#[tokio::test]
	async fn can_start_from_any_position() {
		// Several times larger than the internal buffer
		let samples: Vec<u8> = (0..600_000u32).map(|i| (i * 7 % 251) as u8).collect();
		let aiff = make_aiff(2, 24, None, &samples);
		let wav = convert(&test_name!(), &aiff).await;
		let mut reader = open(&test_name!(), &aiff).await.unwrap();
		for start in [0, 1, 43, 67, 68, 69, 70, 71, 196_676, 300_001, 600_067] {
			reader.seek(SeekFrom::Start(start)).await.unwrap();
			let mut bytes = Vec::new();
			reader.read_to_end(&mut bytes).await.unwrap();
			assert!(bytes == wav[start as usize..], "mismatch from {start}");
		}
	}
}
