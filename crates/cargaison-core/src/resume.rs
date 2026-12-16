use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CargaisonError, Result};

const RESUME_MAGIC: [u8; 8] = *b"CRGRSM01";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeState {
    pub magic: [u8; 8],
    pub transfer_id: [u8; 16],
    pub file_index: u32,
    pub file_size: u64,
    pub chunk_size: u32,
    pub total_chunks: u64,
    pub bitmap: Vec<u8>,
}

impl ResumeState {
    pub fn new(
        transfer_id: [u8; 16],
        file_index: u32,
        file_size: u64,
        chunk_size: u32,
        total_chunks: u64,
    ) -> Self {
        let byte_len = (total_chunks as usize).div_ceil(8);
        Self {
            magic: RESUME_MAGIC,
            transfer_id,
            file_index,
            file_size,
            chunk_size,
            total_chunks,
            bitmap: vec![0u8; byte_len],
        }
    }

    pub fn part_path(final_path: &Path) -> PathBuf {
        let mut s = final_path.as_os_str().to_os_string();
        s.push(".cargaison.part");
        PathBuf::from(s)
    }

    pub fn resume_path(final_path: &Path) -> PathBuf {
        let mut s = final_path.as_os_str().to_os_string();
        s.push(".cargaison.resume");
        PathBuf::from(s)
    }

    pub fn load_or_new(
        final_path: &Path,
        transfer_id: [u8; 16],
        file_index: u32,
        file_size: u64,
        chunk_size: u32,
        total_chunks: u64,
    ) -> Result<Self> {
        let rpath = Self::resume_path(final_path);
        let ppath = Self::part_path(final_path);
        if rpath.exists() && ppath.exists() {
            if let Ok(bytes) = std::fs::read(&rpath) {
                if let Ok(state) = postcard::from_bytes::<ResumeState>(&bytes) {
                    if state.magic == RESUME_MAGIC
                        && state.transfer_id == transfer_id
                        && state.file_index == file_index
                        && state.file_size == file_size
                        && state.chunk_size == chunk_size
                        && state.total_chunks == total_chunks
                        && state.bitmap.len() == (total_chunks as usize).div_ceil(8)
                    {
                        return Ok(state);
                    }
                }
            }
        }
        Ok(Self::new(
            transfer_id,
            file_index,
            file_size,
            chunk_size,
            total_chunks,
        ))
    }

    pub fn is_done(&self, chunk_index: u64) -> bool {
        if chunk_index >= self.total_chunks {
            return false;
        }
        let byte_idx = (chunk_index / 8) as usize;
        let bit_idx = (chunk_index % 8) as u8;
        (self.bitmap[byte_idx] & (1u8 << bit_idx)) != 0
    }

    pub fn mark_done(&mut self, chunk_index: u64) {
        if chunk_index >= self.total_chunks {
            return;
        }
        let byte_idx = (chunk_index / 8) as usize;
        let bit_idx = (chunk_index % 8) as u8;
        self.bitmap[byte_idx] |= 1u8 << bit_idx;
    }

    pub fn completed_bytes(&self) -> u64 {
        if self.total_chunks == 0 {
            return 0;
        }
        let mut total = 0u64;
        for idx in 0..self.total_chunks {
            if self.is_done(idx) {
                total = total.saturating_add(self.chunk_plain_len(idx) as u64);
            }
        }
        total
    }

    pub fn chunk_plain_len(&self, chunk_index: u64) -> u32 {
        let offset = chunk_index * (self.chunk_size as u64);
        let remaining = self.file_size.saturating_sub(offset);
        remaining.min(self.chunk_size as u64) as u32
    }

    pub fn missing_ranges(&self) -> Vec<(u64, u64)> {
        let mut ranges = Vec::new();
        let mut start: Option<u64> = None;
        for idx in 0..self.total_chunks {
            if !self.is_done(idx) {
                if start.is_none() {
                    start = Some(idx);
                }
            } else if let Some(s) = start.take() {
                ranges.push((s, idx));
            }
        }
        if let Some(s) = start {
            ranges.push((s, self.total_chunks));
        }
        ranges
    }

    pub fn save_atomic(&self, final_path: &Path) -> Result<()> {
        let rpath = Self::resume_path(final_path);
        let mut tmp = rpath.as_os_str().to_os_string();
        tmp.push(".tmp");
        let tmp_path = PathBuf::from(tmp);

        let bytes = postcard::to_stdvec(self)
            .map_err(|e| CargaisonError::Serialization(e.to_string()))?;
        let mut f = File::create(&tmp_path)?;
        f.write_all(&bytes)?;
        f.sync_data()?;
        drop(f);
        std::fs::rename(&tmp_path, &rpath)?;
        Ok(())
    }
}

pub fn preallocate_part_file(part_path: &Path, size_bytes: u64) -> Result<File> {
    if let Some(parent) = part_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(part_path)?;
    if file.metadata()?.len() != size_bytes {
        file.set_len(size_bytes)?;
    }
    Ok(file)
}

#[cfg(windows)]
pub fn write_chunk_at(file: &File, offset: u64, mut data: &[u8]) -> Result<()> {
    use std::os::windows::fs::FileExt;
    let mut pos = offset;
    while !data.is_empty() {
        let written = file.seek_write(data, pos)?;
        if written == 0 {
            return Err(CargaisonError::Io(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "Écriture disque nulle",
            )));
        }
        pos += written as u64;
        data = &data[written..];
    }
    Ok(())
}

#[cfg(unix)]
pub fn write_chunk_at(file: &File, offset: u64, mut data: &[u8]) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let mut pos = offset;
    while !data.is_empty() {
        let written = file.write_at(data, pos)?;
        if written == 0 {
            return Err(CargaisonError::Io(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "Écriture disque nulle",
            )));
        }
        pos += written as u64;
        data = &data[written..];
    }
    Ok(())
}

#[cfg(windows)]
pub fn read_chunk_at(file: &File, offset: u64, buf: &mut [u8]) -> Result<()> {
    use std::os::windows::fs::FileExt;
    let mut pos = offset;
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = file.seek_read(&mut buf[filled..], pos)?;
        if n == 0 {
            return Err(CargaisonError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "Fin de fichier inattendue lors de la lecture",
            )));
        }
        pos += n as u64;
        filled += n;
    }
    Ok(())
}

#[cfg(unix)]
pub fn read_chunk_at(file: &File, offset: u64, buf: &mut [u8]) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let mut pos = offset;
    let mut filled = 0usize;
    while filled < buf.len() {
        let n = file.read_at(&mut buf[filled..], pos)?;
        if n == 0 {
            return Err(CargaisonError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "Fin de fichier inattendue lors de la lecture",
            )));
        }
        pos += n as u64;
        filled += n;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resume_bitmap_and_ranges_work() {
        let tmp = tempdir().unwrap();
        let target = tmp.path().join("video.mp4");
        let part = ResumeState::part_path(&target);
        let f = preallocate_part_file(&part, 10 * 1024).unwrap();
        write_chunk_at(&f, 2048, b"chunk2").unwrap();
        drop(f);

        let mut rs = ResumeState::new([1u8; 16], 0, 10 * 1024, 1024, 10);
        rs.mark_done(0);
        rs.mark_done(1);
        rs.mark_done(5);
        rs.mark_done(9);
        rs.save_atomic(&target).unwrap();

        let loaded = ResumeState::load_or_new(&target, [1u8; 16], 0, 10 * 1024, 1024, 10).unwrap();
        assert_eq!(loaded.missing_ranges(), vec![(2, 5), (6, 9)]);
        assert_eq!(loaded.completed_bytes(), 4 * 1024);
    }
}
