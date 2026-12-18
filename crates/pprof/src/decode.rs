use std::io::Read;

use anyhow::{bail, ensure, Context, Result};
use prost::bytes::Buf;
use prost::encoding::{decode_key, decode_varint, WireType};
use prost::Message;

use crate::proto;

pub const MAX_COMPRESSED: usize = 64 << 20;
pub const MAX_DECOMPRESSED: usize = 256 << 20;
pub const MAX_SAMPLES: usize = 1_000_000;
pub const MAX_LOCATIONS: usize = 1_000_000;
pub const MAX_FUNCTIONS: usize = 1_000_000;
pub const MAX_STRINGS: usize = 2_000_000;

pub fn decode(bytes: &[u8]) -> Result<proto::Profile> {
    ensure!(
        bytes.len() <= MAX_COMPRESSED,
        "profile is {} bytes, over the {} byte limit",
        bytes.len(),
        MAX_COMPRESSED
    );
    let raw = decompress(bytes, MAX_DECOMPRESSED)?;
    precheck(&raw)?;
    proto::Profile::decode(raw.as_slice()).context("decoding pprof protobuf")
}

pub fn decompress(bytes: &[u8], limit: usize) -> Result<Vec<u8>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        ensure!(bytes.len() <= limit, "profile is over the {limit} byte limit");
        return Ok(bytes.to_vec());
    }
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes)
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .context("decompressing gzip")?;
    ensure!(
        out.len() <= limit,
        "decompressed profile is over the {limit} byte limit"
    );
    Ok(out)
}

fn precheck(mut buf: &[u8]) -> Result<()> {
    let (mut samples, mut locations, mut functions, mut strings) = (0usize, 0usize, 0usize, 0usize);
    while buf.has_remaining() {
        let (tag, wire) = decode_key(&mut buf).context("bad protobuf key")?;
        match wire {
            WireType::Varint => {
                decode_varint(&mut buf).context("bad varint")?;
            }
            WireType::SixtyFourBit => skip(&mut buf, 8)?,
            WireType::ThirtyTwoBit => skip(&mut buf, 4)?,
            WireType::LengthDelimited => {
                let len = decode_varint(&mut buf).context("bad length")?;
                let len = usize::try_from(len).ok().filter(|&l| l <= buf.remaining());
                skip(&mut buf, len.context("field length runs past end of input")?)?;
                let counter = match tag {
                    2 => &mut samples,
                    4 => &mut locations,
                    5 => &mut functions,
                    6 => &mut strings,
                    _ => continue,
                };
                *counter += 1;
            }
            WireType::StartGroup | WireType::EndGroup => bail!("unexpected protobuf group"),
        }
    }
    ensure!(samples <= MAX_SAMPLES, "too many samples ({samples})");
    ensure!(locations <= MAX_LOCATIONS, "too many locations ({locations})");
    ensure!(functions <= MAX_FUNCTIONS, "too many functions ({functions})");
    ensure!(strings <= MAX_STRINGS, "too many strings ({strings})");
    Ok(())
}

fn skip(buf: &mut &[u8], n: usize) -> Result<()> {
    ensure!(buf.remaining() >= n, "truncated protobuf field");
    buf.advance(n);
    Ok(())
}
