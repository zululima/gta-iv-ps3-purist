// SPDX-License-Identifier: AGPL-3.0-or-later
// Writes paintings into slots of a loading screen texture file: cargo run --release --manifest-path
// src/loading-screens/Cargo.toml --bin add-paintings -- <in.wtd> <out.wtd> <slot>=<image>... Each
// image is stretched to its slot's size, as the slots hold 16:9 paintings squeezed into a square,
// and stored as DXT1 with no mipmaps, as the other paintings are.
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use image::{ImageReader, imageops, imageops::FilterType};
use std::{collections::HashMap, env, fs, io::Read, io::Write, process::ExitCode};
use texpresso::{Format, Params};

type Error = Box<dyn std::error::Error>;

struct Slot {
    width: u32,
    height: u32,
    format: [u8; 4],
    levels: u8,
    at: usize,
}

fn bytes<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N], Error> {
    Ok(b.get(at..at + N)
        .ok_or("texture file ends early")?
        .try_into()?)
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(bytes(b, at)?))
}

// Pointers carry their segment in the top 4 bits.
fn pointer(b: &[u8], at: usize) -> Result<usize, Error> {
    Ok((u32::from_le_bytes(bytes(b, at)?) & 0xFFFFFFF) as usize)
}

fn textures(virt: &[u8]) -> Result<HashMap<String, Slot>, Error> {
    // Texture dictionary: 0x18 pointer to the table of texture pointers, 0x1C their count.
    let table = pointer(virt, 0x18)?;
    let mut slots = HashMap::new();
    for i in 0..u16_at(virt, 0x1C)? as usize {
        let t = pointer(virt, table + 4 * i)?;
        // Texture: 0x14 name pointer, 0x1C width, 0x1E height, 0x20 format, 0x27 mipmap levels,
        // 0x48 pointer to the pixels in the physical segment.
        let name_at = pointer(virt, t + 0x14)?;
        let name_len = virt
            .get(name_at..)
            .and_then(|s| s.iter().position(|&c| c == 0));
        let name = &virt[name_at..name_at + name_len.ok_or("texture name has no end")?];
        let name = std::str::from_utf8(name)?
            .replace("pack:/", "")
            .replace(".dds", "");
        let slot = Slot {
            width: u16_at(virt, t + 0x1C)?.into(),
            height: u16_at(virt, t + 0x1E)?.into(),
            format: bytes(virt, t + 0x20)?,
            levels: bytes::<1>(virt, t + 0x27)?[0],
            at: pointer(virt, t + 0x48)?,
        };
        slots.insert(name, slot);
    }
    Ok(slots)
}

fn run(args: &[String]) -> Result<(), Error> {
    let [_, input, output, paintings @ ..] = args else {
        return Err("usage: add-paintings <in.wtd> <out.wtd> <slot>=<image>...".into());
    };
    let raw = fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    // RSC header: 0x8 flags, whose low 15 bits give the virtual segment's size, then zlib from 0xC.
    let flags = u32::from_le_bytes(bytes(&raw, 8)?);
    let vsize = ((flags & 0x7FF) as usize) << (((flags >> 11) & 0xF) + 8);
    let mut data = Vec::new();
    ZlibDecoder::new(&raw[12..]).read_to_end(&mut data)?;
    let slots = textures(&data[..vsize.min(data.len())])?;
    for arg in paintings {
        let (slot, path) = arg
            .split_once('=')
            .ok_or(format!("{arg} is not <slot>=<image>"))?;
        let s = slots
            .get(slot)
            .ok_or(format!("no slot {slot} in {input}"))?;
        if &s.format != b"DXT1" || s.levels != 1 {
            let format = String::from_utf8_lossy(&s.format);
            return Err(format!(
                "{slot} is {format} with {} levels, not DXT1 with one",
                s.levels
            )
            .into());
        }
        let image = ImageReader::open(path).map_err(|e| format!("{path}: {e}"))?;
        let image = image
            .with_guessed_format()?
            .decode()
            .map_err(|e| format!("{path}: {e}"))?;
        let image = imageops::resize(&image.to_rgb8(), s.width, s.height, FilterType::Lanczos3);
        let rgba: Vec<u8> = image
            .pixels()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let (w, h) = (s.width as usize, s.height as usize);
        let mut dxt1 = vec![0; Format::Bc1.compressed_size(w, h)];
        Format::Bc1.compress(&rgba, w, h, Params::default(), &mut dxt1);
        let at = vsize + s.at;
        let pixels = &dxt1[..w * h / 2];
        data.get_mut(at..at + pixels.len())
            .ok_or(format!("{slot} lies past the end"))?
            .copy_from_slice(pixels);
        println!("{slot}: {path}");
    }
    let mut zlib = ZlibEncoder::new(raw[..12].to_vec(), Compression::best());
    zlib.write_all(&data)?;
    fs::write(output, zlib.finish()?).map_err(|e| format!("{output}: {e}"))?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
