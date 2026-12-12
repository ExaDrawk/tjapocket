//! Minimal, dependency-free reader for an AVC video track in an ISO base media
//! (MP4) file.
//!
//! Scope:
//! - the ISO/IEC 14496-12 boxes needed for one non-fragmented AVC video track;
//! - the ISO/IEC 14496-15 `avc1` / `avc3` sample entries and their `avcC`
//!   decoder configuration record;
//! - the sample tables `stsz` / `stz2`, `stsc`, `stco` / `co64`, `stts`,
//!   `ctts` and `stss`;
//! - borrowing access to SPS / PPS and to the NAL units of each sample.
//!
//! Not handled (returned as an error or simply not applied):
//! - fragmented files (`moof` / `mvex`), encryption, multiple sample
//!   descriptions, edit lists
//!   (`elst` is not applied to PTS), and `stsd` entries other than AVC.
//!
//! Every length and count that comes from the file is checked against the
//! bytes that remain, and sample counts are capped by [`MAX_SAMPLES`], so a
//! malformed file cannot make the parser allocate or loop without bound.
//!
//! References:
//! - ISO/IEC 14496-12 (ISO base media file format):
//!   <https://www.iso.org/standard/83102.html>
//! - ISO/IEC 14496-15 (carriage of NAL unit structured video):
//!   <https://www.iso.org/standard/74429.html>
//! - MP4 Registration Authority (registered box and codec types):
//!   <https://mp4ra.org/>

/// Why an MP4 file could not be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Truncated,
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Allocation,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated input"),
            Self::Invalid(what) => write!(f, "invalid {what}"),
            Self::Unsupported(what) => write!(f, "unsupported {what}"),
            Self::Limit(what) => write!(f, "{what} exceeds the parser limit"),
            Self::Allocation => f.write_str("parser allocation failed"),
        }
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// Upper bound on the number of boxes visited inside a single container.
const MAX_BOXES: usize = 1 << 20;

/// Upper bound on the number of tracks inspected in a `moov`.
const MAX_TRACKS: usize = 256;

/// Upper bound on the number of samples of the selected track.
///
/// This caps the memory used by the sample index (about 40 bytes per sample).
pub const MAX_SAMPLES: usize = 1_000_000;

/// Sample entry codec of the selected video track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    /// `avc1`: parameter sets are expected in `avcC`.
    Avc1,
    /// `avc3`: parameter sets may also appear in-band in the samples.
    Avc3,
}

/// `avcC` decoder configuration record (ISO/IEC 14496-15).
///
/// The parameter sets are borrowed from the input buffer.
#[derive(Clone, Debug)]
pub struct AvcDecoderConfig<'a> {
    pub profile_indication: u8,
    pub profile_compatibility: u8,
    pub level_indication: u8,
    /// Length in bytes of the NAL unit length prefix in samples (1, 2 or 4).
    pub nal_length_size: u8,
    sps: Vec<&'a [u8]>,
    pps: Vec<&'a [u8]>,
    sps_extension: Vec<&'a [u8]>,
}

impl<'a> AvcDecoderConfig<'a> {
    /// Sequence parameter sets, in file order.
    pub fn sps(&self) -> &[&'a [u8]] {
        &self.sps
    }

    /// Picture parameter sets, in file order.
    pub fn pps(&self) -> &[&'a [u8]] {
        &self.pps
    }

    /// Sequence parameter set extensions, in file order.
    pub fn sps_extension(&self) -> &[&'a [u8]] {
        &self.sps_extension
    }

    fn parse(data: &'a [u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let configuration_version = r.u8()?;
        if configuration_version != 1 {
            return Err(Error::Unsupported("avcC configurationVersion"));
        }
        let profile_indication = r.u8()?;
        let profile_compatibility = r.u8()?;
        let level_indication = r.u8()?;
        let length_bits = r.u8()?;
        let nal_length_size = (length_bits & 0x03) + 1;
        if !matches!(nal_length_size, 1 | 2 | 4) {
            return Err(Error::Invalid("avcC NAL length size"));
        }
        let sps_bits = r.u8()?;
        let sps_count = (sps_bits & 0x1f) as usize;
        let mut sps = Vec::new();
        sps.try_reserve_exact(sps_count)
            .map_err(|_| Error::Allocation)?;
        for _ in 0..sps_count {
            let len = r.u16()? as usize;
            if len == 0 {
                return Err(Error::Invalid("empty SPS"));
            }
            sps.push(r.take(len)?);
        }
        let pps_count = r.u8()? as usize;
        let mut pps = Vec::new();
        pps.try_reserve_exact(pps_count)
            .map_err(|_| Error::Allocation)?;
        for _ in 0..pps_count {
            let len = r.u16()? as usize;
            if len == 0 {
                return Err(Error::Invalid("empty PPS"));
            }
            pps.push(r.take(len)?);
        }
        // The extension is only defined for these profiles (ISO/IEC 14496-15,
        // 5.3.3.1.2) and only when the record has more bytes.
        let mut sps_extension = Vec::new();
        if matches!(profile_indication, 100 | 110 | 122 | 144) && !r.is_empty() {
            r.skip(3)?; // chroma_format, bit depths
            let ext_count = r.u8()? as usize;
            sps_extension
                .try_reserve_exact(ext_count)
                .map_err(|_| Error::Allocation)?;
            for _ in 0..ext_count {
                let len = r.u16()? as usize;
                if len == 0 {
                    return Err(Error::Invalid("empty SPS extension"));
                }
                sps_extension.push(r.take(len)?);
            }
        }
        Ok(Self {
            profile_indication,
            profile_compatibility,
            level_indication,
            nal_length_size,
            sps,
            pps,
            sps_extension,
        })
    }
}

/// One sample of the video track, in decode order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Byte offset of the sample in the file.
    pub offset: u64,
    /// Byte length of the sample.
    pub size: u32,
    /// Decode timestamp, in track timescale units.
    pub dts: u64,
    /// Composition offset (`ctts`), in track timescale units.
    ///
    /// Version 0 offsets are unsigned, version 1 offsets signed; both are kept
    /// here as `i64`.
    pub cts: i64,
    /// Sample duration, in track timescale units.
    pub duration: u32,
    /// Whether the sample is a sync (random access) sample.
    pub sync: bool,
}

impl Sample {
    /// Presentation timestamp, `dts + cts`, in track timescale units.
    ///
    /// Edit lists are not applied. With the sample cap of [`MAX_SAMPLES`] this
    /// sum cannot overflow `i64`.
    pub fn pts(&self) -> i64 {
        self.dts as i64 + self.cts
    }

    /// Offset one past the last byte of the sample.
    pub fn end(&self) -> u64 {
        self.offset + self.size as u64
    }
}

/// Iterator over the length-prefixed NAL units of one sample.
#[derive(Clone, Debug)]
pub struct Nals<'a> {
    data: &'a [u8],
    pos: usize,
    length_size: u8,
    failed: bool,
}

impl<'a> Nals<'a> {
    /// Bytes of the sample not consumed yet.
    pub fn remaining_bytes(&self) -> usize {
        self.data.len() - self.pos
    }
}

impl<'a> Iterator for Nals<'a> {
    type Item = Result<&'a [u8]>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.pos >= self.data.len() {
            return None;
        }
        let width = self.length_size as usize;
        if self.data.len() - self.pos < width {
            self.failed = true;
            return Some(Err(Error::Truncated));
        }
        let mut len = 0usize;
        for &b in &self.data[self.pos..self.pos + width] {
            len = (len << 8) | b as usize;
        }
        self.pos += width;
        if len == 0 {
            self.failed = true;
            return Some(Err(Error::Invalid("zero-length NAL")));
        }
        if self.data.len() - self.pos < len {
            self.failed = true;
            return Some(Err(Error::Truncated));
        }
        let nal = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Some(Ok(nal))
    }
}

/// A parsed AVC video track.
pub struct Mp4Video<'a> {
    data: &'a [u8],
    codec: Codec,
    width: u16,
    height: u16,
    timescale: u32,
    duration: u64,
    config: AvcDecoderConfig<'a>,
    samples: Vec<Sample>,
}

impl core::fmt::Debug for Mp4Video<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Mp4Video")
            .field("codec", &self.codec)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("timescale", &self.timescale)
            .field("duration", &self.duration)
            .field("sample_count", &self.samples.len())
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<'a> Mp4Video<'a> {
    /// Parses `data` and returns its first AVC video track.
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let mut moov = None;
        for b in Boxes::new(data) {
            let b = b?;
            if b.typ == *b"moov" {
                moov = Some(b.payload);
                break;
            }
        }
        let moov = moov.ok_or(Error::Invalid("moov not found"))?;
        if find_box(moov, b"mvex")?.is_some() {
            return Err(Error::Unsupported("fragmented MP4"));
        }
        let mut tracks = 0usize;
        for b in Boxes::new(moov) {
            let b = b?;
            if b.typ != *b"trak" {
                continue;
            }
            tracks += 1;
            if tracks > MAX_TRACKS {
                return Err(Error::Limit("track count"));
            }
            if let Some(video) = Self::parse_trak(b.payload, data)? {
                return Ok(video);
            }
        }
        Err(Error::Unsupported("no AVC video track"))
    }

    /// Sample entry codec.
    pub fn codec(&self) -> Codec {
        self.codec
    }

    /// Coded width from the sample entry.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Coded height from the sample entry.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// Media timescale (`mdhd`), in ticks per second.
    pub fn timescale(&self) -> u32 {
        self.timescale
    }

    /// Media duration (`mdhd`), in timescale units.
    pub fn duration(&self) -> u64 {
        self.duration
    }

    /// AVC decoder configuration (`avcC`).
    pub fn config(&self) -> &AvcDecoderConfig<'a> {
        &self.config
    }

    /// Number of samples in decode order.
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Sample metadata by decode index.
    pub fn sample(&self, index: usize) -> Result<&Sample> {
        self.samples
            .get(index)
            .ok_or(Error::Invalid("sample index out of range"))
    }

    /// All sample metadata, in decode order.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    /// Bytes of one sample, borrowed from the input buffer.
    pub fn sample_data(&self, index: usize) -> Result<&'a [u8]> {
        let sample = self.sample(index)?;
        let start = usize::try_from(sample.offset).map_err(|_| Error::Limit("sample offset"))?;
        let len = sample.size as usize;
        let end = start
            .checked_add(len)
            .ok_or(Error::Invalid("sample range overflow"))?;
        self.data
            .get(start..end)
            .ok_or(Error::Invalid("sample out of bounds"))
    }

    /// Length-prefixed NAL units of one sample.
    pub fn nals(&self, index: usize) -> Result<Nals<'a>> {
        Ok(Nals {
            data: self.sample_data(index)?,
            pos: 0,
            length_size: self.config.nal_length_size,
            failed: false,
        })
    }

    fn parse_trak(trak: &'a [u8], data: &'a [u8]) -> Result<Option<Self>> {
        let Some(mdia) = find_box(trak, b"mdia")? else {
            return Ok(None);
        };
        let hdlr = need_box(mdia, b"hdlr", "missing hdlr")?;
        let (_, hdlr_body) = full_box(hdlr)?;
        if hdlr_body.len() < 8 {
            return Err(Error::Truncated);
        }
        if &hdlr_body[4..8] != b"vide" {
            return Ok(None);
        }

        let mdhd = need_box(mdia, b"mdhd", "missing mdhd")?;
        let (version, mdhd_body) = full_box(mdhd)?;
        let mut r = Reader::new(mdhd_body);
        let (timescale, duration) = match version {
            0 => {
                r.skip(8)?; // creation, modification
                let ts = r.u32()?;
                let d = r.u32()? as u64;
                (ts, d)
            }
            1 => {
                r.skip(16)?;
                let ts = r.u32()?;
                let d = r.u64()?;
                (ts, d)
            }
            _ => return Err(Error::Unsupported("mdhd version")),
        };
        if timescale == 0 {
            return Err(Error::Invalid("mdhd timescale"));
        }

        let minf = need_box(mdia, b"minf", "missing minf")?;
        let stbl = need_box(minf, b"stbl", "missing stbl")?;

        let stsd = need_box(stbl, b"stsd", "missing stsd")?;
        let entry = parse_stsd(stsd)?;

        let sizes_box =
            find_any(stbl, &[*b"stsz", *b"stz2"])?.ok_or(Error::Invalid("missing stsz"))?;
        let sizes = SampleSizes::parse(sizes_box)?;
        let sample_count = sizes.count;
        if sample_count == 0 {
            return Err(Error::Invalid("no samples"));
        }
        if sample_count > MAX_SAMPLES {
            return Err(Error::Limit("sample count"));
        }

        let offsets_box =
            find_any(stbl, &[*b"stco", *b"co64"])?.ok_or(Error::Invalid("missing stco"))?;
        let chunk_offsets = ChunkOffsets::parse(offsets_box)?;
        let stsc = Stsc::parse(need_box(stbl, b"stsc", "missing stsc")?)?;
        let stts = TimeTable::parse(need_box(stbl, b"stts", "missing stts")?, false)?;
        let ctts = match find_box(stbl, b"ctts")? {
            Some(payload) => Some(TimeTable::parse(payload, true)?),
            None => None,
        };
        let stss = match find_box(stbl, b"stss")? {
            Some(payload) => Some(SyncTable::parse(payload, sample_count)?),
            None => None,
        };
        let mut samples = build_samples(data, &sizes, &chunk_offsets, &stsc, stss.is_some())?;
        assign_decode_times(&mut samples, &stts)?;
        if let Some(ctts) = &ctts {
            assign_composition_offsets(&mut samples, ctts)?;
        }
        if let Some(stss) = &stss {
            assign_sync_samples(&mut samples, stss)?;
        }

        Ok(Some(Self {
            data,
            codec: entry.codec,
            width: entry.width,
            height: entry.height,
            timescale,
            duration,
            config: entry.config,
            samples,
        }))
    }
}

/// Builds the sample index from `stsc`, `stco`/`co64` and the sample sizes.
fn build_samples<'a>(
    data: &'a [u8],
    sizes: &SampleSizes<'a>,
    chunk_offsets: &ChunkOffsets<'a>,
    stsc: &Stsc<'a>,
    has_sync_table: bool,
) -> Result<Vec<Sample>> {
    let sample_count = sizes.count;
    let chunk_count = chunk_offsets.count;
    if chunk_count == 0 {
        return Err(Error::Invalid("no chunks"));
    }
    if stsc.count == 0 {
        return Err(Error::Invalid("empty stsc"));
    }

    let (mut prev_first_chunk, mut samples_per_chunk) = stsc.entry(0)?;
    if prev_first_chunk != 1 {
        return Err(Error::Invalid("stsc first chunk"));
    }
    let mut stsc_index = 1usize;

    let mut samples = Vec::new();
    samples
        .try_reserve_exact(sample_count)
        .map_err(|_| Error::Allocation)?;
    let mut sample_index = 0usize;

    for chunk in 1..=chunk_count {
        while stsc_index < stsc.count {
            let (next_first_chunk, next_samples_per_chunk) = stsc.entry(stsc_index)?;
            if next_first_chunk as u64 > chunk as u64 {
                break;
            }
            if next_first_chunk <= prev_first_chunk {
                return Err(Error::Invalid("stsc order"));
            }
            prev_first_chunk = next_first_chunk;
            samples_per_chunk = next_samples_per_chunk;
            stsc_index += 1;
        }
        let mut offset = chunk_offsets.get(chunk - 1);
        for _ in 0..samples_per_chunk {
            if sample_index >= sample_count {
                return Err(Error::Invalid("stsc exceeds samples"));
            }
            let size = sizes.get(sample_index);
            let end = offset
                .checked_add(size as u64)
                .ok_or(Error::Invalid("sample range overflow"))?;
            if end > data.len() as u64 {
                return Err(Error::Invalid("sample out of bounds"));
            }
            samples.push(Sample {
                offset,
                size,
                dts: 0,
                cts: 0,
                duration: 0,
                sync: !has_sync_table,
            });
            offset = end;
            sample_index += 1;
        }
    }
    if sample_index != sample_count {
        return Err(Error::Invalid("sample count mismatch"));
    }
    Ok(samples)
}

fn assign_decode_times(samples: &mut [Sample], stts: &TimeTable<'_>) -> Result<()> {
    let mut index = 0usize;
    let mut dts = 0u64;
    for e in 0..stts.count {
        let (count, delta) = stts.entry(e);
        let delta = u32::try_from(delta).map_err(|_| Error::Invalid("stts delta"))?;
        for _ in 0..count {
            let Some(sample) = samples.get_mut(index) else {
                return Err(Error::Invalid("stts exceeds samples"));
            };
            sample.dts = dts;
            sample.duration = delta;
            dts = dts
                .checked_add(delta as u64)
                .ok_or(Error::Invalid("dts overflow"))?;
            index += 1;
        }
    }
    if index != samples.len() {
        return Err(Error::Invalid("stts sample count mismatch"));
    }
    Ok(())
}

fn assign_composition_offsets(samples: &mut [Sample], ctts: &TimeTable<'_>) -> Result<()> {
    let mut index = 0usize;
    for e in 0..ctts.count {
        let (count, offset) = ctts.entry(e);
        for _ in 0..count {
            let Some(sample) = samples.get_mut(index) else {
                return Err(Error::Invalid("ctts exceeds samples"));
            };
            sample.cts = offset;
            index += 1;
        }
    }
    if index != samples.len() {
        return Err(Error::Invalid("ctts sample count mismatch"));
    }
    Ok(())
}

fn assign_sync_samples(samples: &mut [Sample], stss: &SyncTable<'_>) -> Result<()> {
    let mut previous = 0u32;
    for e in 0..stss.count {
        let number = stss.entry(e);
        if number == 0 || number as usize > samples.len() {
            return Err(Error::Invalid("stss index"));
        }
        if number <= previous {
            return Err(Error::Invalid("stss order"));
        }
        samples[number as usize - 1].sync = true;
        previous = number;
    }
    Ok(())
}

struct AvcSampleEntry<'a> {
    codec: Codec,
    config: AvcDecoderConfig<'a>,
    width: u16,
    height: u16,
}

fn parse_stsd(stsd: &[u8]) -> Result<AvcSampleEntry<'_>> {
    let (_, body) = full_box(stsd)?;
    let mut r = Reader::new(body);
    let entry_count = r.u32()?;
    if entry_count == 0 {
        return Err(Error::Invalid("stsd entry count"));
    }
    if entry_count != 1 {
        return Err(Error::Unsupported("multiple sample descriptions"));
    }
    let remaining = r.remaining();
    let entries = r.take(remaining)?;
    for b in Boxes::new(entries) {
        let b = b?;
        let codec = match &b.typ {
            b"avc1" => Codec::Avc1,
            b"avc3" => Codec::Avc3,
            _ => continue,
        };
        return parse_avc_sample_entry(b.payload, codec);
    }
    Err(Error::Unsupported("unsupported video sample entry"))
}

fn parse_avc_sample_entry(entry: &[u8], codec: Codec) -> Result<AvcSampleEntry<'_>> {
    // VisualSampleEntry: 8 bytes SampleEntry + 70 bytes visual fields.
    const CHILDREN_START: usize = 78;
    if entry.len() < CHILDREN_START {
        return Err(Error::Truncated);
    }
    let width = u16::from_be_bytes([entry[24], entry[25]]);
    let height = u16::from_be_bytes([entry[26], entry[27]]);
    let avcc = need_box(&entry[CHILDREN_START..], b"avcC", "missing avcC")?;
    Ok(AvcSampleEntry {
        codec,
        config: AvcDecoderConfig::parse(avcc)?,
        width,
        height,
    })
}

/// Sample sizes from `stsz` or `stz2`.
struct SampleSizes<'a> {
    entries: &'a [u8],
    count: usize,
    mode: SizeMode,
}

#[derive(Clone, Copy)]
enum SizeMode {
    Uniform(u32),
    U32,
    U16,
    U8,
    U4,
}

impl<'a> SampleSizes<'a> {
    fn parse(header: BoxHeader<'a>) -> Result<Self> {
        let (_, body) = full_box(header.payload)?;
        if &header.typ == b"stsz" {
            let mut r = Reader::new(body);
            let uniform = r.u32()?;
            let count = r.u32()? as usize;
            if count > MAX_SAMPLES {
                return Err(Error::Limit("sample count"));
            }
            if uniform != 0 {
                return Ok(Self {
                    entries: &[],
                    count,
                    mode: SizeMode::Uniform(uniform),
                });
            }
            let bytes = count.checked_mul(4).ok_or(Error::Limit("sample sizes"))?;
            if r.remaining() < bytes {
                return Err(Error::Truncated);
            }
            Ok(Self {
                entries: r.take(bytes)?,
                count,
                mode: SizeMode::U32,
            })
        } else {
            // stz2: reserved(24), field_size(8), sample_count(32), entries
            if body.len() < 8 {
                return Err(Error::Truncated);
            }
            let field_size = body[3];
            let count = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;
            if count > MAX_SAMPLES {
                return Err(Error::Limit("sample count"));
            }
            let (mode, width) = match field_size {
                4 => (SizeMode::U4, 0usize),
                8 => (SizeMode::U8, 1usize),
                16 => (SizeMode::U16, 2usize),
                _ => return Err(Error::Invalid("stz2 field size")),
            };
            let bytes = if width == 0 {
                count.div_ceil(2)
            } else {
                count
                    .checked_mul(width)
                    .ok_or(Error::Limit("sample sizes"))?
            };
            let entries = body.get(8..).ok_or(Error::Truncated)?;
            if entries.len() < bytes {
                return Err(Error::Truncated);
            }
            Ok(Self {
                entries: &entries[..bytes],
                count,
                mode,
            })
        }
    }

    /// Size of sample `index`; the caller keeps `index < count`.
    fn get(&self, index: usize) -> u32 {
        match self.mode {
            SizeMode::Uniform(size) => size,
            SizeMode::U32 => {
                let o = index * 4;
                u32::from_be_bytes([
                    self.entries[o],
                    self.entries[o + 1],
                    self.entries[o + 2],
                    self.entries[o + 3],
                ])
            }
            SizeMode::U16 => {
                let o = index * 2;
                u16::from_be_bytes([self.entries[o], self.entries[o + 1]]) as u32
            }
            SizeMode::U8 => self.entries[index] as u32,
            SizeMode::U4 => {
                let b = self.entries[index / 2];
                if index.is_multiple_of(2) {
                    (b >> 4) as u32
                } else {
                    (b & 0x0f) as u32
                }
            }
        }
    }
}

/// Chunk byte offsets from `stco` or `co64`.
struct ChunkOffsets<'a> {
    entries: &'a [u8],
    count: usize,
    wide: bool,
}

impl<'a> ChunkOffsets<'a> {
    fn parse(header: BoxHeader<'a>) -> Result<Self> {
        let wide = &header.typ == b"co64";
        let (_, body) = full_box(header.payload)?;
        let mut r = Reader::new(body);
        let count = r.u32()? as usize;
        let width = if wide { 8 } else { 4 };
        let bytes = count
            .checked_mul(width)
            .ok_or(Error::Limit("chunk offsets"))?;
        if r.remaining() < bytes {
            return Err(Error::Truncated);
        }
        Ok(Self {
            entries: r.take(bytes)?,
            count,
            wide,
        })
    }

    fn get(&self, index: usize) -> u64 {
        if self.wide {
            let o = index * 8;
            u64::from_be_bytes([
                self.entries[o],
                self.entries[o + 1],
                self.entries[o + 2],
                self.entries[o + 3],
                self.entries[o + 4],
                self.entries[o + 5],
                self.entries[o + 6],
                self.entries[o + 7],
            ])
        } else {
            let o = index * 4;
            u32::from_be_bytes([
                self.entries[o],
                self.entries[o + 1],
                self.entries[o + 2],
                self.entries[o + 3],
            ]) as u64
        }
    }
}

/// Sample-to-chunk mapping from `stsc`.
struct Stsc<'a> {
    entries: &'a [u8],
    count: usize,
}

impl<'a> Stsc<'a> {
    fn parse(payload: &'a [u8]) -> Result<Self> {
        let (_, body) = full_box(payload)?;
        let mut r = Reader::new(body);
        let count = r.u32()? as usize;
        let bytes = count.checked_mul(12).ok_or(Error::Limit("stsc entries"))?;
        if r.remaining() < bytes {
            return Err(Error::Truncated);
        }
        Ok(Self {
            entries: r.take(bytes)?,
            count,
        })
    }

    /// `(first_chunk, samples_per_chunk)` of entry `index`.
    fn entry(&self, index: usize) -> Result<(u32, u32)> {
        let o = index * 12;
        let first_chunk = u32::from_be_bytes([
            self.entries[o],
            self.entries[o + 1],
            self.entries[o + 2],
            self.entries[o + 3],
        ]);
        let samples_per_chunk = u32::from_be_bytes([
            self.entries[o + 4],
            self.entries[o + 5],
            self.entries[o + 6],
            self.entries[o + 7],
        ]);
        if self.entries[o + 8..o + 12] != [0, 0, 0, 1] {
            return Err(Error::Invalid("stsc sample description index"));
        }
        Ok((first_chunk, samples_per_chunk))
    }
}

/// `stts` or `ctts` entries.
struct TimeTable<'a> {
    entries: &'a [u8],
    count: usize,
    signed: bool,
}

impl<'a> TimeTable<'a> {
    fn parse(payload: &'a [u8], signed: bool) -> Result<Self> {
        let (_, body) = full_box(payload)?;
        let mut r = Reader::new(body);
        let count = r.u32()? as usize;
        let bytes = count.checked_mul(8).ok_or(Error::Limit("time entries"))?;
        if r.remaining() < bytes {
            return Err(Error::Truncated);
        }
        Ok(Self {
            entries: r.take(bytes)?,
            count,
            signed,
        })
    }

    /// `(sample_count, value)` of entry `index`.
    fn entry(&self, index: usize) -> (u32, i64) {
        let o = index * 8;
        let count = u32::from_be_bytes([
            self.entries[o],
            self.entries[o + 1],
            self.entries[o + 2],
            self.entries[o + 3],
        ]);
        let raw = u32::from_be_bytes([
            self.entries[o + 4],
            self.entries[o + 5],
            self.entries[o + 6],
            self.entries[o + 7],
        ]);
        let value = if self.signed {
            raw as i32 as i64
        } else {
            raw as i64
        };
        (count, value)
    }
}

/// Sync sample numbers (1-based) from `stss`.
struct SyncTable<'a> {
    entries: &'a [u8],
    count: usize,
}

impl<'a> SyncTable<'a> {
    fn parse(payload: &'a [u8], sample_count: usize) -> Result<Self> {
        let (_, body) = full_box(payload)?;
        let mut r = Reader::new(body);
        let count = r.u32()? as usize;
        let bytes = count.checked_mul(4).ok_or(Error::Limit("sync entries"))?;
        if r.remaining() < bytes {
            return Err(Error::Truncated);
        }
        if count > sample_count {
            return Err(Error::Invalid("stss exceeds samples"));
        }
        Ok(Self {
            entries: r.take(bytes)?,
            count,
        })
    }

    fn entry(&self, index: usize) -> u32 {
        let o = index * 4;
        u32::from_be_bytes([
            self.entries[o],
            self.entries[o + 1],
            self.entries[o + 2],
            self.entries[o + 3],
        ])
    }
}

/// One box: its type and its payload (the bytes after the header).
#[derive(Clone, Copy)]
struct BoxHeader<'a> {
    typ: [u8; 4],
    payload: &'a [u8],
}

/// Iterator over the boxes of one container.
struct Boxes<'a> {
    r: Reader<'a>,
    count: usize,
    failed: bool,
}

impl<'a> Boxes<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            r: Reader::new(data),
            count: 0,
            failed: false,
        }
    }
}

impl<'a> Iterator for Boxes<'a> {
    type Item = Result<BoxHeader<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.r.is_empty() {
            return None;
        }
        self.count += 1;
        if self.count > MAX_BOXES {
            self.failed = true;
            return Some(Err(Error::Limit("box count")));
        }
        match next_box(&mut self.r) {
            Ok(b) => Some(Ok(b)),
            Err(e) => {
                self.failed = true;
                Some(Err(e))
            }
        }
    }
}

fn next_box<'a>(r: &mut Reader<'a>) -> Result<BoxHeader<'a>> {
    let head = r.take(8)?;
    let size32 = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    let typ = [head[4], head[5], head[6], head[7]];
    let (size, header_len) = match size32 {
        0 => (
            (r.remaining() as u64)
                .checked_add(8)
                .ok_or(Error::Limit("box size"))?,
            8usize,
        ),
        1 => (r.u64()?, 16usize),
        n => (n as u64, 8usize),
    };
    let payload_len = size
        .checked_sub(header_len as u64)
        .ok_or(Error::Invalid("box size"))?;
    let payload_len = usize::try_from(payload_len).map_err(|_| Error::Limit("box size"))?;
    if payload_len > r.remaining() {
        return Err(Error::Truncated);
    }
    let payload = r.take(payload_len)?;
    Ok(BoxHeader { typ, payload })
}

fn find_box<'a>(data: &'a [u8], typ: &[u8; 4]) -> Result<Option<&'a [u8]>> {
    for b in Boxes::new(data) {
        let b = b?;
        if &b.typ == typ {
            return Ok(Some(b.payload));
        }
    }
    Ok(None)
}

fn find_any<'a>(data: &'a [u8], types: &[[u8; 4]]) -> Result<Option<BoxHeader<'a>>> {
    for b in Boxes::new(data) {
        let b = b?;
        if types.iter().any(|t| t == &b.typ) {
            return Ok(Some(b));
        }
    }
    Ok(None)
}

fn need_box<'a>(data: &'a [u8], typ: &[u8; 4], missing: &'static str) -> Result<&'a [u8]> {
    find_box(data, typ)?.ok_or(Error::Invalid(missing))
}

/// Splits a full box payload into its version and the bytes after
/// version/flags.
fn full_box(payload: &[u8]) -> Result<(u8, &[u8])> {
    if payload.len() < 4 {
        return Err(Error::Truncated);
    }
    Ok((payload[0], &payload[4..]))
}

/// Bounds-checked cursor over a byte slice.
#[derive(Clone, Copy)]
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::Truncated)?;
        if end > self.data.len() {
            return Err(Error::Truncated);
        }
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- builders -------------------------------------------------------

    fn boxed(typ: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(8 + payload.len());
        v.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
        v.extend_from_slice(typ);
        v.extend_from_slice(payload);
        v
    }

    fn full(typ: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
        let mut p = vec![version, 0, 0, 0];
        p.extend_from_slice(body);
        boxed(typ, &p)
    }

    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut v = Vec::new();
        for p in parts {
            v.extend_from_slice(p);
        }
        v
    }

    fn u32s(values: &[u32]) -> Vec<u8> {
        let mut v = Vec::new();
        for &n in values {
            v.extend_from_slice(&n.to_be_bytes());
        }
        v
    }

    fn avcc(sps: &[&[u8]], pps: &[&[u8]], length_size: u8) -> Vec<u8> {
        let mut p = vec![1, 0x4d, 0x40, 0x32, 0xfc | (length_size - 1)];
        p.push(0xe0 | sps.len() as u8);
        for s in sps {
            p.extend_from_slice(&(s.len() as u16).to_be_bytes());
            p.extend_from_slice(s);
        }
        p.push(pps.len() as u8);
        for s in pps {
            p.extend_from_slice(&(s.len() as u16).to_be_bytes());
            p.extend_from_slice(s);
        }
        boxed(b"avcC", &p)
    }

    fn default_avcc(length_size: u8) -> Vec<u8> {
        let sps = [0x67u8, 1];
        let pps = [0x68u8, 2];
        avcc(&[&sps], &[&pps], length_size)
    }

    fn sample_entry(typ: &[u8; 4], config: &[u8], width: u16, height: u16) -> Vec<u8> {
        let mut p = vec![0u8; 78];
        p[24..26].copy_from_slice(&width.to_be_bytes());
        p[26..28].copy_from_slice(&height.to_be_bytes());
        p.extend_from_slice(config);
        boxed(typ, &p)
    }

    fn stsd(entry: &[u8]) -> Vec<u8> {
        let mut body = u32s(&[1]);
        body.extend_from_slice(entry);
        full(b"stsd", 0, &body)
    }

    fn stts(entries: &[(u32, u32)]) -> Vec<u8> {
        let mut body = u32s(&[entries.len() as u32]);
        for &(count, delta) in entries {
            body.extend_from_slice(&count.to_be_bytes());
            body.extend_from_slice(&delta.to_be_bytes());
        }
        full(b"stts", 0, &body)
    }

    fn ctts(version: u8, entries: &[(u32, i32)]) -> Vec<u8> {
        let mut body = u32s(&[entries.len() as u32]);
        for &(count, offset) in entries {
            body.extend_from_slice(&count.to_be_bytes());
            body.extend_from_slice(&offset.to_be_bytes());
        }
        full(b"ctts", version, &body)
    }

    fn stsc(entries: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut body = u32s(&[entries.len() as u32]);
        for &(first, per_chunk, sdi) in entries {
            body.extend_from_slice(&first.to_be_bytes());
            body.extend_from_slice(&per_chunk.to_be_bytes());
            body.extend_from_slice(&sdi.to_be_bytes());
        }
        full(b"stsc", 0, &body)
    }

    fn stsz(sizes: &[u32]) -> Vec<u8> {
        let mut body = u32s(&[0, sizes.len() as u32]);
        body.extend_from_slice(&u32s(sizes));
        full(b"stsz", 0, &body)
    }

    fn stco(offsets: &[u32]) -> Vec<u8> {
        let mut body = u32s(&[offsets.len() as u32]);
        body.extend_from_slice(&u32s(offsets));
        full(b"stco", 0, &body)
    }

    fn co64(offsets: &[u64]) -> Vec<u8> {
        let mut body = u32s(&[offsets.len() as u32]);
        for &o in offsets {
            body.extend_from_slice(&o.to_be_bytes());
        }
        full(b"co64", 0, &body)
    }

    fn stss(numbers: &[u32]) -> Vec<u8> {
        let mut body = u32s(&[numbers.len() as u32]);
        body.extend_from_slice(&u32s(numbers));
        full(b"stss", 0, &body)
    }

    fn mdhd(timescale: u32, duration: u32) -> Vec<u8> {
        let body = u32s(&[0, 0, timescale, duration, 0]);
        full(b"mdhd", 0, &body)
    }

    fn hdlr(handler: &[u8; 4]) -> Vec<u8> {
        let mut body = u32s(&[0]);
        body.extend_from_slice(handler);
        body.extend_from_slice(&[0u8; 12]);
        body.push(0);
        full(b"hdlr", 0, &body)
    }

    fn trak(entry: &[u8], tables: &[Vec<u8>]) -> Vec<u8> {
        let stbl = boxed(
            b"stbl",
            &cat(&{
                let mut parts = vec![stsd(entry)];
                parts.extend_from_slice(tables);
                parts
            }),
        );
        let minf = boxed(b"minf", &stbl);
        let mdia = boxed(b"mdia", &cat(&[mdhd(30_000, 100), hdlr(b"vide"), minf]));
        boxed(b"trak", &mdia)
    }

    fn ftyp() -> Vec<u8> {
        boxed(b"ftyp", b"isom\0\0\0\0isom")
    }

    /// Builds `ftyp + mdat + moov`; `mdat` comes first so sample offsets are
    /// known before the sample tables are built. `tables` receives those
    /// offsets.
    fn mp4(
        sample_entry: &[u8],
        samples: &[Vec<u8>],
        tables: impl FnOnce(&[u32]) -> Vec<Vec<u8>>,
    ) -> Vec<u8> {
        let ftyp = ftyp();
        let mut mdat_payload = Vec::new();
        let mut offsets = Vec::new();
        for s in samples {
            offsets.push((ftyp.len() + 8 + mdat_payload.len()) as u32);
            mdat_payload.extend_from_slice(s);
        }
        let mdat = boxed(b"mdat", &mdat_payload);
        let moov = boxed(b"moov", &trak(sample_entry, &tables(&offsets)));
        cat(&[ftyp, mdat, moov])
    }

    fn nal(length_size: u8, payload: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        for i in (0..length_size).rev() {
            v.push((payload.len() >> (8 * i)) as u8);
        }
        v.extend_from_slice(payload);
        v
    }

    // ---- tests ----------------------------------------------------------

    #[test]
    fn parses_avc1_track_and_samples() {
        let sps = [0x67, 1, 2, 3];
        let pps = [0x68, 9];
        let entry = sample_entry(b"avc1", &avcc(&[&sps], &[&pps], 4), 1920, 1080);
        let s0 = cat(&[nal(4, &[0x65, 0xaa]), nal(4, &[0x06, 0xbb])]);
        let s1 = nal(4, &[0x41, 0xcc]);
        let s2 = nal(4, &[0x41, 0xdd]);
        let file = mp4(&entry, &[s0.clone(), s1.clone(), s2.clone()], |offsets| {
            vec![
                stts(&[(2, 10), (1, 20)]),
                ctts(0, &[(1, 5), (2, 0)]),
                stss(&[1]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s0.len() as u32, s1.len() as u32, s2.len() as u32]),
                stco(offsets),
            ]
        });

        let video = Mp4Video::parse(&file).unwrap();
        assert_eq!(video.codec(), Codec::Avc1);
        assert_eq!((video.width(), video.height()), (1920, 1080));
        assert_eq!(video.timescale(), 30_000);
        assert_eq!(video.duration(), 100);
        assert_eq!(video.sample_count(), 3);
        assert_eq!(video.config().sps(), &[&sps[..]]);
        assert_eq!(video.config().pps(), &[&pps[..]]);
        assert_eq!(video.config().nal_length_size, 4);

        assert_eq!(video.sample_data(0).unwrap(), &s0[..]);
        let dts: Vec<u64> = video.samples().iter().map(|s| s.dts).collect();
        assert_eq!(dts, [0, 10, 20]);
        let pts: Vec<i64> = video.samples().iter().map(Sample::pts).collect();
        assert_eq!(pts, [5, 10, 20]);
        let durations: Vec<u32> = video.samples().iter().map(|s| s.duration).collect();
        assert_eq!(durations, [10, 10, 20]);
        let sync: Vec<bool> = video.samples().iter().map(|s| s.sync).collect();
        assert_eq!(sync, [true, false, false]);

        let nals: Vec<&[u8]> = video.nals(0).unwrap().collect::<Result<Vec<_>>>().unwrap();
        assert_eq!(nals, [&[0x65, 0xaa][..], &[0x06, 0xbb][..]]);
    }

    #[test]
    fn parses_avc3_co64_and_signed_ctts() {
        let entry = sample_entry(b"avc3", &avcc(&[], &[], 2), 640, 360);
        let s0 = nal(2, &[0x67, 1]);
        let s1 = nal(2, &[0x68, 2]);
        let ftyp = ftyp();
        let mut mdat_payload = Vec::new();
        let mut offsets = Vec::new();
        for s in [&s0, &s1] {
            offsets.push((ftyp.len() + 8 + mdat_payload.len()) as u64);
            mdat_payload.extend_from_slice(s);
        }
        let mdat = boxed(b"mdat", &mdat_payload);
        let moov = boxed(
            b"moov",
            &trak(
                &entry,
                &[
                    stts(&[(2, 100)]),
                    ctts(1, &[(1, -5), (1, 7)]),
                    stsc(&[(1, 1, 1)]),
                    stsz(&[s0.len() as u32, s1.len() as u32]),
                    co64(&offsets),
                ],
            ),
        );
        let file = cat(&[ftyp, mdat, moov]);

        let video = Mp4Video::parse(&file).unwrap();
        assert_eq!(video.codec(), Codec::Avc3);
        assert_eq!(video.config().sps().len(), 0);
        assert_eq!(video.sample(0).unwrap().pts(), -5);
        assert_eq!(video.sample(1).unwrap().pts(), 107);
        assert!(video.samples().iter().all(|s| s.sync));
        assert_eq!(video.sample_data(1).unwrap(), &s1[..]);
    }

    #[test]
    fn parses_stz2_and_multiple_parameter_sets() {
        let sps1 = [0x67, 1];
        let sps2 = [0x67, 2];
        let pps1 = [0x68, 3];
        let pps2 = [0x68, 4];
        let entry = sample_entry(
            b"avc1",
            &avcc(&[&sps1, &sps2], &[&pps1, &pps2], 4),
            320,
            240,
        );
        let s0 = nal(4, &[0x65, 0x11]);
        let s1 = nal(4, &[0x41, 0x22]);
        let s2 = nal(4, &[0x41, 0x33]);
        let file = mp4(&entry, &[s0.clone(), s1.clone(), s2.clone()], |offsets| {
            vec![
                stts(&[(3, 1)]),
                stsc(&[(1, 1, 1)]),
                {
                    // stz2, field_size 16
                    let mut body = vec![0, 0, 0, 16];
                    body.extend_from_slice(&3u32.to_be_bytes());
                    for n in [s0.len() as u16, s1.len() as u16, s2.len() as u16] {
                        body.extend_from_slice(&n.to_be_bytes());
                    }
                    full(b"stz2", 0, &body)
                },
                stco(offsets),
            ]
        });

        let video = Mp4Video::parse(&file).unwrap();
        assert_eq!(video.config().sps(), &[&sps1[..], &sps2[..]]);
        assert_eq!(video.config().pps(), &[&pps1[..], &pps2[..]]);
        assert_eq!(video.sample_count(), 3);
        assert_eq!(video.sample(2).unwrap().size, s2.len() as u32);
    }

    #[test]
    fn parses_multiple_samples_per_chunk_and_stsc_changes() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let samples: Vec<Vec<u8>> = (0..5).map(|i| nal(4, &[0x41, i])).collect();
        let ftyp = ftyp();
        let mut mdat_payload = Vec::new();
        let mut chunk_offsets = Vec::new();
        // chunk 0: samples 0,1; chunk 1: samples 2,3; chunk 2: sample 4
        for (i, s) in samples.iter().enumerate() {
            if i == 0 || i == 2 || i == 4 {
                chunk_offsets.push((ftyp.len() + 8 + mdat_payload.len()) as u32);
            }
            mdat_payload.extend_from_slice(s);
        }
        let mdat = boxed(b"mdat", &mdat_payload);
        let sizes: Vec<u32> = samples.iter().map(|s| s.len() as u32).collect();
        let moov = boxed(
            b"moov",
            &trak(
                &entry,
                &[
                    stts(&[(5, 1)]),
                    stsc(&[(1, 2, 1), (2, 2, 1), (3, 1, 1)]),
                    stsz(&sizes),
                    stco(&chunk_offsets),
                ],
            ),
        );
        let file = cat(&[ftyp, mdat, moov]);

        let video = Mp4Video::parse(&file).unwrap();
        assert_eq!(video.sample_count(), 5);
        for (i, s) in samples.iter().enumerate() {
            assert_eq!(video.sample_data(i).unwrap(), &s[..]);
        }
    }

    #[test]
    fn rejects_truncated_box() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let mut file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        file.truncate(file.len() - 5);
        assert!(matches!(Mp4Video::parse(&file), Err(Error::Truncated)));
    }

    #[test]
    fn rejects_unsupported_nal_length_size() {
        let entry = sample_entry(b"avc1", &default_avcc(3), 16, 16);
        let file = mp4(&entry, &[], |_| vec![]);
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Invalid("avcC NAL length size"))
        ));
    }

    #[test]
    fn rejects_sample_out_of_bounds() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let file = mp4(&entry, std::slice::from_ref(&s), |_| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(&[u32::MAX - 1]),
            ]
        });
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Invalid("sample out of bounds"))
        ));
    }

    #[test]
    fn rejects_stsc_sample_count_mismatch() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 2, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Invalid("stsc exceeds samples"))
        ));
    }

    #[test]
    fn rejects_zero_length_nal() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = vec![0, 0, 0, 0];
        let file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        let video = Mp4Video::parse(&file).unwrap();
        let mut nals = video.nals(0).unwrap();
        assert!(matches!(
            nals.next(),
            Some(Err(Error::Invalid("zero-length NAL")))
        ));
        assert!(nals.next().is_none());
    }

    #[test]
    fn rejects_nal_length_beyond_sample() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = vec![0, 0, 0, 9, 1, 2];
        let file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        let video = Mp4Video::parse(&file).unwrap();
        assert!(matches!(
            video.nals(0).unwrap().next(),
            Some(Err(Error::Truncated))
        ));
    }

    #[test]
    fn rejects_ctts_sample_count_mismatch() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                ctts(0, &[(2, 0)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Invalid("ctts exceeds samples"))
        ));
    }

    #[test]
    fn rejects_missing_moov() {
        let file = ftyp();
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Invalid("moov not found"))
        ));
    }

    #[test]
    fn rejects_fragmented_file() {
        let mvex = boxed(b"mvex", &[]);
        let moov = boxed(b"moov", &mvex);
        let file = cat(&[ftyp(), moov]);
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Unsupported("fragmented MP4"))
        ));
    }

    #[test]
    fn handles_large_size_box() {
        // ftyp written with the 64-bit size form.
        let payload = b"isom\0\0\0\0isom";
        let mut ftyp = Vec::new();
        ftyp.extend_from_slice(&1u32.to_be_bytes());
        ftyp.extend_from_slice(b"ftyp");
        ftyp.extend_from_slice(&((16 + payload.len()) as u64).to_be_bytes());
        ftyp.extend_from_slice(payload);

        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let mdat = boxed(b"mdat", &s);
        let offset = (ftyp.len() + 8) as u32;
        let moov = boxed(
            b"moov",
            &trak(
                &entry,
                &[
                    stts(&[(1, 1)]),
                    stsc(&[(1, 1, 1)]),
                    stsz(&[s.len() as u32]),
                    stco(&[offset]),
                ],
            ),
        );
        let file = cat(&[ftyp, mdat, moov]);
        let video = Mp4Video::parse(&file).unwrap();
        assert_eq!(video.sample_data(0).unwrap(), &s[..]);
    }

    #[test]
    fn rejects_zero_sized_box() {
        let mut file = Vec::new();
        file.extend_from_slice(&0u32.to_be_bytes()); // size 0: to end of file
        file.extend_from_slice(b"moov");
        // moov claims everything, but has no trak.
        assert!(matches!(
            Mp4Video::parse(&file),
            Err(Error::Unsupported("no AVC video track"))
        ));
    }

    #[test]
    fn sample_index_is_bounded() {
        let entry = sample_entry(b"avc1", &default_avcc(4), 16, 16);
        let s = nal(4, &[0x41, 1]);
        let file = mp4(&entry, std::slice::from_ref(&s), |offsets| {
            vec![
                stts(&[(1, 1)]),
                stsc(&[(1, 1, 1)]),
                stsz(&[s.len() as u32]),
                stco(offsets),
            ]
        });
        let video = Mp4Video::parse(&file).unwrap();
        assert!(matches!(
            video.sample_data(1),
            Err(Error::Invalid("sample index out of range"))
        ));
    }

    /// Parses an external AVC MP4 when `TJA_MP4_FIXTURE` names one. Ignored by default because
    /// it needs a local sample.
    #[test]
    #[ignore = "requires TJA_MP4_FIXTURE to name a local AVC MP4"]
    fn external_mp4() {
        let Ok(path) = std::env::var("TJA_MP4_FIXTURE") else {
            return;
        };
        let data = std::fs::read(path).expect("fixture is readable");
        let video = Mp4Video::parse(&data).unwrap();
        assert!(matches!(video.codec(), Codec::Avc1 | Codec::Avc3));
        assert!(video.sample_count() > 0);
        assert!(!video.config().sps().is_empty());
        assert!(!video.config().pps().is_empty());
        let mut previous = 0u64;
        for sample in video.samples() {
            assert!(sample.dts >= previous);
            previous = sample.dts;
        }
        for i in 0..video.sample_count() {
            video
                .sample_data(i)
                .unwrap_or_else(|e| panic!("sample {i}: {e:?}"));
        }
        for nal in video.nals(0).unwrap() {
            nal.unwrap();
        }
    }
}
