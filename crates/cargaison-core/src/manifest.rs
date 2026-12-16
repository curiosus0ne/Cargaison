use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::{CargaisonError, Result};

pub const CHUNK_SIZE_SMALL: u32 = 1_048_576; // 1 MiB
pub const CHUNK_SIZE_MEDIUM: u32 = 2_097_152; // 2 MiB
pub const CHUNK_SIZE_LARGE: u32 = 4_194_304; // 4 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub index: u32,
    pub rel_path: String,
    pub size_bytes: u64,
    pub chunk_size: u32,
    pub total_chunks: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferManifest {
    pub files: Vec<FileEntry>,
    pub directories: Vec<String>,
    pub total_bytes: u64,
    pub total_files: usize,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalPathSummary {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub file_count: usize,
}

/// Chooses an adaptive virtual slice size to maximize parallel QUIC throughput
/// and encryption/decryption pipelining without extra disk copies.
pub fn choose_chunk_size(size_bytes: u64) -> u32 {
    if size_bytes >= 4 * 1024 * 1024 * 1024 {
        CHUNK_SIZE_LARGE
    } else if size_bytes >= 256 * 1024 * 1024 {
        CHUNK_SIZE_MEDIUM
    } else {
        CHUNK_SIZE_SMALL
    }
}

pub fn compute_total_chunks(size_bytes: u64, chunk_size: u32) -> u64 {
    if size_bytes == 0 {
        0
    } else {
        size_bytes.div_ceil(chunk_size as u64)
    }
}

pub fn inspect_local_paths(paths: &[PathBuf]) -> Result<Vec<LocalPathSummary>> {
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let meta = std::fs::metadata(p).map_err(|e| {
            CargaisonError::InvalidPath(format!("Impossible d'accéder à {}: {e}", p.display()))
        })?;
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string());
        if meta.is_dir() {
            let mut size_bytes = 0u64;
            let mut file_count = 0usize;
            for entry in WalkDir::new(p).follow_links(false) {
                let entry = entry.map_err(|e| CargaisonError::Io(e.into()))?;
                if entry.file_type().is_file() {
                    file_count += 1;
                    size_bytes = size_bytes.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
                }
            }
            out.push(LocalPathSummary {
                path: p.to_string_lossy().into_owned(),
                name,
                is_dir: true,
                size_bytes,
                file_count,
            });
        } else {
            out.push(LocalPathSummary {
                path: p.to_string_lossy().into_owned(),
                name,
                is_dir: false,
                size_bytes: meta.len(),
                file_count: 1,
            });
        }
    }
    Ok(out)
}

pub fn build_manifest(paths: &[PathBuf]) -> Result<(TransferManifest, Vec<PathBuf>)> {
    if paths.is_empty() {
        return Err(CargaisonError::InvalidPath(
            "Aucun fichier ou dossier sélectionné".into(),
        ));
    }

    let mut files = Vec::new();
    let mut source_paths = Vec::new();
    let mut directories = Vec::new();
    let mut used_roots: HashSet<String> = HashSet::new();
    let mut total_bytes = 0u64;
    let mut root_labels = Vec::new();

    for raw_path in paths {
        let meta = std::fs::metadata(raw_path).map_err(|e| {
            CargaisonError::InvalidPath(format!(
                "Impossible de lire {}: {e}",
                raw_path.display()
            ))
        })?;

        let base_name = raw_path
            .file_name()
            .ok_or_else(|| CargaisonError::InvalidPath("Nom de fichier invalide".into()))?
            .to_string_lossy()
            .into_owned();

        let unique_root = uniquify_name(&base_name, &mut used_roots);
        root_labels.push(unique_root.clone());

        if meta.is_file() {
            let idx = u32::try_from(files.len())
                .map_err(|_| CargaisonError::Protocol("Trop de fichiers dans le transfert".into()))?;
            let size_bytes = meta.len();
            let chunk_size = choose_chunk_size(size_bytes);
            let total_chunks = compute_total_chunks(size_bytes, chunk_size);
            total_bytes = total_bytes.saturating_add(size_bytes);

            let rel = normalize_slashes(&unique_root);
            sanitize_relative_path(&rel)?;

            files.push(FileEntry {
                index: idx,
                rel_path: rel,
                size_bytes,
                chunk_size,
                total_chunks,
            });
            source_paths.push(raw_path.clone());
        } else if meta.is_dir() {
            directories.push(unique_root.clone());
            for entry in WalkDir::new(raw_path).follow_links(false).sort_by_file_name() {
                let entry = entry.map_err(|e| CargaisonError::Io(e.into()))?;
                let rel_inside = entry
                    .path()
                    .strip_prefix(raw_path)
                    .map_err(|e| CargaisonError::InvalidPath(e.to_string()))?;

                if rel_inside.as_os_str().is_empty() {
                    continue;
                }

                let rel_joined = Path::new(&unique_root).join(rel_inside);
                let rel_str = normalize_slashes(&rel_joined.to_string_lossy());
                sanitize_relative_path(&rel_str)?;

                if entry.file_type().is_dir() {
                    directories.push(rel_str);
                } else if entry.file_type().is_file() {
                    let idx = u32::try_from(files.len()).map_err(|_| {
                        CargaisonError::Protocol("Trop de fichiers dans le transfert".into())
                    })?;
                    let size_bytes = entry.metadata().map_err(|e| CargaisonError::Io(e.into()))?.len();
                    let chunk_size = choose_chunk_size(size_bytes);
                    let total_chunks = compute_total_chunks(size_bytes, chunk_size);
                    total_bytes = total_bytes.saturating_add(size_bytes);

                    files.push(FileEntry {
                        index: idx,
                        rel_path: rel_str,
                        size_bytes,
                        chunk_size,
                        total_chunks,
                    });
                    source_paths.push(entry.path().to_path_buf());
                }
            }
        } else {
            return Err(CargaisonError::InvalidPath(format!(
                "Type non supporté : {}",
                raw_path.display()
            )));
        }
    }

    let total_files = files.len();
    if total_files == 0 && directories.is_empty() {
        return Err(CargaisonError::InvalidPath(
            "Aucun fichier ou dossier valide trouvé".into(),
        ));
    }

    let display_name = if root_labels.len() == 1 {
        root_labels[0].clone()
    } else {
        format!("{} et {} autre(s)", root_labels[0], root_labels.len() - 1)
    };

    Ok((
        TransferManifest {
            files,
            directories,
            total_bytes,
            total_files,
            display_name,
        },
        source_paths,
    ))
}

fn uniquify_name(name: &str, used: &mut HashSet<String>) -> String {
    let lower = name.to_ascii_lowercase();
    if used.insert(lower) {
        return name.to_string();
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|e| e.to_str());
    for i in 2..10_000 {
        let candidate = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        if used.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    name.to_string()
}

fn normalize_slashes(raw: &str) -> String {
    raw.replace('\\', "/")
}

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn sanitize_relative_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('\\') {
        return Err(CargaisonError::InvalidPath(raw.to_string()));
    }
    if raw.contains('\0') {
        return Err(CargaisonError::InvalidPath(raw.to_string()));
    }

    let mut clean = PathBuf::new();
    for segment in raw.split(['/', '\\']) {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(CargaisonError::InvalidPath(raw.to_string()));
        }
        if segment.ends_with('.') || segment.ends_with(' ') {
            return Err(CargaisonError::InvalidPath(raw.to_string()));
        }
        if segment
            .chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        {
            return Err(CargaisonError::InvalidPath(raw.to_string()));
        }
        let stem = segment.split('.').next().unwrap_or(segment);
        if RESERVED_WINDOWS_NAMES
            .iter()
            .any(|r| stem.eq_ignore_ascii_case(r))
        {
            return Err(CargaisonError::InvalidPath(raw.to_string()));
        }
        clean.push(segment);
    }

    for comp in clean.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(CargaisonError::InvalidPath(raw.to_string()));
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(CargaisonError::InvalidPath(raw.to_string()));
    }

    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn sanitize_rejects_traversal_and_windows_reserved() {
        assert!(sanitize_relative_path("../secret.txt").is_err());
        assert!(sanitize_relative_path("a/../../b").is_err());
        assert!(sanitize_relative_path("C:/Windows/System32").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert!(sanitize_relative_path("folder/CON.txt").is_err());
        assert!(sanitize_relative_path("folder/nul").is_err());
        assert!(sanitize_relative_path("bad:name.txt").is_err());

        let ok = sanitize_relative_path("MonDossier/sous_dossier/video.mkv").unwrap();
        assert_eq!(ok, PathBuf::from("MonDossier").join("sous_dossier").join("video.mkv"));
    }

    #[test]
    fn adaptive_chunk_size_scales_with_file_size() {
        assert_eq!(choose_chunk_size(1024), CHUNK_SIZE_SMALL);
        assert_eq!(choose_chunk_size(512 * 1024 * 1024), CHUNK_SIZE_MEDIUM);
        assert_eq!(choose_chunk_size(8 * 1024 * 1024 * 1024), CHUNK_SIZE_LARGE);
    }

    #[test]
    fn build_manifest_handles_folders_empty_dirs_and_files() {
        let tmp = tempdir().unwrap();
        let root_dir = tmp.path().join("ProjetJeu");
        std::fs::create_dir_all(root_dir.join("assets").join("empty_sub")).unwrap();
        std::fs::write(root_dir.join("readme.txt"), b"hello").unwrap();
        std::fs::write(root_dir.join("assets").join("empty.bin"), b"").unwrap();

        let extra_file = tmp.path().join("notes.md");
        std::fs::write(&extra_file, b"# Notes").unwrap();

        let (manifest, sources) = build_manifest(&[root_dir, extra_file]).unwrap();
        assert_eq!(manifest.total_files, 3);
        assert_eq!(sources.len(), 3);
        assert!(manifest.directories.iter().any(|d| d == "ProjetJeu/assets/empty_sub"));
        assert!(manifest.files.iter().any(|f| f.rel_path == "ProjetJeu/readme.txt"));
        assert!(manifest.files.iter().any(|f| f.rel_path == "ProjetJeu/assets/empty.bin" && f.total_chunks == 0));
        assert!(manifest.files.iter().any(|f| f.rel_path == "notes.md"));
    }
}
