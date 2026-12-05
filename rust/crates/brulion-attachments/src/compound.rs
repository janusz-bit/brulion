//! A Compound File Binary (OLE2, [MS-CFB]) read through a random-access reader
//! (`compoundfile_p.h`): the streams of the root storage by name, for the old Office formats.
//! Bounded and safe: the FAT, the directory and every stream read are capped, a chain of sectors
//! that loops or leaves the file ends the stream.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const MAX_REGULAR_SECTOR: u32 = 0xFFFF_FFFA;
const HEADER_SIZE: u64 = 512;
const MINI_SECTOR_SIZE: u64 = 64;
const MAX_DIRECTORY_ENTRIES: u64 = 100_000;
const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn append_numbers(out: &mut Vec<u32>, b: &[u8], count: usize) {
    for i in 0..count {
        out.push(u32_at(b, i * 4));
    }
}

/// At most `n` bytes from the reader's position.
pub(crate) fn read_up_to<D: Read>(device: &mut D, n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = device.take(n).read_to_end(&mut out);
    out
}

#[derive(Debug, Clone, Copy, Default)]
struct Entry {
    start: u32,
    size: u64,
}

pub(crate) struct CompoundFile<'a, D: Read + Seek> {
    device: &'a mut D,
    max_stream: u64,
    sector_size: u64,
    sectors: u64,
    mini_cutoff: u32,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    root: Entry,
    mini_stream: Option<Option<Vec<u8>>>,
    streams: HashMap<String, Entry>,
}

impl<'a, D: Read + Seek> CompoundFile<'a, D> {
    pub(crate) fn new(device: &'a mut D, max_stream: u64) -> Self {
        CompoundFile {
            device,
            max_stream,
            sector_size: 512,
            sectors: 0,
            mini_cutoff: 4096,
            fat: Vec::new(),
            mini_fat: Vec::new(),
            root: Entry::default(),
            mini_stream: None,
            streams: HashMap::new(),
        }
    }

    /// False for a file that is no compound file, or one whose FAT or directory is unreadable.
    pub(crate) fn open(&mut self) -> bool {
        let Ok(size) = self.device.seek(SeekFrom::End(0)) else {
            return false;
        };
        if self.device.seek(SeekFrom::Start(0)).is_err() {
            return false;
        }
        let header = read_up_to(self.device, HEADER_SIZE);
        if header.len() as u64 != HEADER_SIZE || !header.starts_with(&SIGNATURE) {
            return false;
        }
        let shift = u16_at(&header, 30);
        if shift != 9 && shift != 12 {
            return false;
        }
        self.sector_size = 1 << shift;
        // (QIODevice::size() - 512 may be negative only for a file shorter than its header.)
        self.sectors = (size - HEADER_SIZE).div_ceil(self.sector_size);
        self.mini_cutoff = u32_at(&header, 56);
        self.read_fat(&header)
            && self.read_directory(u32_at(&header, 48))
            && self.read_mini_fat(u32_at(&header, 60), u32_at(&header, 64))
    }

    fn read_sector(&mut self, sector: u32) -> Option<Vec<u8>> {
        if u64::from(sector) >= self.sectors {
            return None;
        }
        self.device
            .seek(SeekFrom::Start(
                HEADER_SIZE + u64::from(sector) * self.sector_size,
            ))
            .ok()?;
        let mut out = read_up_to(self.device, self.sector_size);
        out.resize(self.sector_size as usize, 0);
        Some(out)
    }

    fn difat_of(&mut self, header: &[u8], fat_sectors: u32) -> Option<Vec<u32>> {
        let mut difat = Vec::new();
        append_numbers(&mut difat, &header[76..], 109);
        let per_sector = (self.sector_size / 4) as usize;
        let mut next = u32_at(header, 68);
        let mut n: u64 = 0;
        while next < MAX_REGULAR_SECTOR && difat.len() < fat_sectors as usize {
            if n > self.sectors {
                return None;
            }
            let bytes = self.read_sector(next)?;
            append_numbers(&mut difat, &bytes, per_sector - 1);
            next = u32_at(&bytes, (per_sector - 1) * 4);
            n += 1;
        }
        (difat.len() >= fat_sectors as usize).then_some(difat)
    }

    fn read_fat(&mut self, header: &[u8]) -> bool {
        let fat_sectors = u32_at(header, 44);
        if u64::from(fat_sectors) > self.sectors {
            return false;
        }
        let Some(difat) = self.difat_of(header, fat_sectors) else {
            return false;
        };
        let per = (self.sector_size / 4) as usize;
        for &sector in &difat[..fat_sectors as usize] {
            let Some(bytes) = self.read_sector(sector) else {
                return false;
            };
            append_numbers(&mut self.fat, &bytes, per);
        }
        true
    }

    fn chain(table: &[u32], start: u32, max_sectors: usize) -> Option<Vec<u32>> {
        let mut out = Vec::new();
        let mut seen = vec![false; table.len()];
        let mut at = start;
        while at != END_OF_CHAIN && out.len() < max_sectors {
            if at as usize >= table.len() || seen[at as usize] {
                return None;
            }
            seen[at as usize] = true;
            out.push(at);
            at = table[at as usize];
        }
        Some(out)
    }

    fn add_entry(&mut self, b: &[u8], at: usize, first: bool) {
        let kind = b[at + 66];
        let name_bytes = usize::from(u16_at(b, at + 64)).clamp(2, 64) - 2;
        let units: Vec<u16> = (0..name_bytes / 2).map(|i| u16_at(b, at + i * 2)).collect();
        let name = brulion_util::unicode::to_lower(&String::from_utf16_lossy(&units));
        let size = u64::from_le_bytes(b[at + 120..at + 128].try_into().unwrap_or([0; 8]));
        let entry = Entry {
            start: u32_at(b, at + 116),
            size: if self.sector_size == 512 {
                size & 0xFFFF_FFFF
            } else {
                size
            },
        };
        if first && kind == 5 {
            self.root = entry;
        } else if kind == 2 && !self.streams.contains_key(&name) {
            self.streams.insert(name, entry);
        }
    }

    fn read_directory(&mut self, start: u32) -> bool {
        let max = (MAX_DIRECTORY_ENTRIES * 128 / self.sector_size) as usize;
        let Some(sectors) = Self::chain(&self.fat, start, max) else {
            return false;
        };
        if sectors.is_empty() {
            return false;
        }
        for (i, &sector) in sectors.iter().enumerate() {
            let Some(bytes) = self.read_sector(sector) else {
                return false;
            };
            let mut at = 0;
            while at + 128 <= bytes.len() {
                self.add_entry(&bytes, at, i == 0 && at == 0);
                at += 128;
            }
        }
        true
    }

    fn read_mini_fat(&mut self, start: u32, sectors: u32) -> bool {
        if sectors == 0 || start == END_OF_CHAIN {
            return true;
        }
        let Some(bytes) = self.read_chain(start, u64::from(sectors) * self.sector_size) else {
            return false;
        };
        append_numbers(&mut self.mini_fat, &bytes, bytes.len() / 4);
        true
    }

    fn read_chain(&mut self, start: u32, size: u64) -> Option<Vec<u8>> {
        if size > self.max_stream {
            return None;
        }
        let count = size.div_ceil(self.sector_size) as usize;
        let sectors = Self::chain(&self.fat, start, count)?;
        if sectors.len() < count {
            return None;
        }
        let mut out = Vec::with_capacity(size as usize);
        for sector in sectors {
            out.extend(self.read_sector(sector)?);
        }
        out.truncate(size as usize);
        Some(out)
    }

    fn read_mini_chain(&mut self, start: u32, size: u64) -> Option<Vec<u8>> {
        if self.mini_stream.is_none() {
            let root = self.root;
            let mini = self.read_chain(root.start, root.size);
            self.mini_stream = Some(mini);
        }
        let mini = self.mini_stream.as_ref()?.as_ref()?;
        let count = size.div_ceil(MINI_SECTOR_SIZE) as usize;
        let sectors = Self::chain(&self.mini_fat, start, count)?;
        if sectors.len() < count {
            return None;
        }
        let mut out = Vec::with_capacity(size as usize);
        for sector in sectors {
            let at = u64::from(sector) * MINI_SECTOR_SIZE;
            if at + MINI_SECTOR_SIZE > mini.len() as u64 {
                return None;
            }
            out.extend_from_slice(&mini[at as usize..(at + MINI_SECTOR_SIZE) as usize]);
        }
        out.truncate(size as usize);
        Some(out)
    }

    /// The bytes of the root storage's stream `name` (any case); `None` when there is none or it
    /// cannot be read whole.
    pub(crate) fn stream(&mut self, name: &str) -> Option<Vec<u8>> {
        let e = *self.streams.get(&brulion_util::unicode::to_lower(name))?;
        if e.size > self.max_stream {
            return None;
        }
        if e.size == 0 {
            return Some(Vec::new());
        }
        if e.size < u64::from(self.mini_cutoff) {
            self.read_mini_chain(e.start, e.size)
        } else {
            self.read_chain(e.start, e.size)
        }
    }
}
