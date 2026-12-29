//! O que o cabeçalho de um save de história diz de si: o nome do menu de carregar, a porcentagem e a
//! data. Só leitura; o formato está em `docs/progresso-do-save.md`. O que não confere não aparece.

use serde::Serialize;
use std::io::Read as _;
use std::path::{Path, PathBuf};

const HEADER: usize = 0x170;
const CHECKSUM_AT: usize = 0x160;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub name: Option<String>,
    pub percent: Option<f32>,
    pub saved: u64,
}

/// Hash "um de cada vez" sobre bytes com sinal, como o cabeçalho usa.
fn checksum(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x4bf6_72ed;
    for &b in bytes {
        h = h.wrapping_add(b as i8 as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

fn parse(head: &[u8; HEADER]) -> Option<Progress> {
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let mut zeroed = *head;
    zeroed[CHECKSUM_AT..CHECKSUM_AT + 4].fill(0);
    // Assinatura, versão 2 (a única com o hash documentado), save de história, tamanho e hash.
    if &head[..4] != b"ASAV" || word(0x04) != 2 || word(0x08) != 1 || word(0x14) != HEADER as u32 || word(CHECKSUM_AT) != checksum(&zeroed) {
        return None;
    }
    let units: Vec<u16> = head[0x28..0x128].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&u| u != 0).collect();
    let name = String::from_utf16(&units).ok().map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && !n.chars().any(char::is_control));
    let percent = f32::from_bits(word(0x158));
    let saved = u64::from(word(0x20)) | u64::from(word(0x24)) << 32;
    (saved > 0 && saved < 1 << 33).then_some(Progress { name, percent: (percent > 0.0 && percent <= 100.0).then_some(percent), saved })
}

fn read(file: &Path) -> Option<Progress> {
    let mut head = [0u8; HEADER];
    std::fs::File::open(file).ok()?.read_exact(&mut head).ok()?;
    parse(&head)
}

/// `v<n>` de uma versão gravada por inteiro.
fn version(dir: &Path) -> Option<u64> {
    dir.file_name()?.to_str()?.strip_prefix('v')?.parse().ok()
}

/// O save de história mais recente dentro da pasta de saves: o bloco `0` da versão mais alta de cada
/// vaga. Links não são seguidos.
pub fn latest(dir: &Path) -> Option<Progress> {
    let mut newest = std::collections::BTreeMap::<PathBuf, (u64, PathBuf)>::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    let mut left = 4000;
    while let Some((folder, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            left -= 1;
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else { continue };
            if left == 0 || crate::install::is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                if depth < 6 {
                    stack.push((entry.path(), depth + 1));
                }
            } else if let (true, Some(n), Some(slot)) = (entry.file_name() == "0", version(&folder), folder.parent()) {
                let best = newest.entry(slot.to_path_buf()).or_insert((n, entry.path()));
                if n > best.0 {
                    *best = (n, entry.path());
                }
            }
        }
        if left <= 0 {
            return None;
        }
    }
    newest.values().filter_map(|(_, file)| read(file)).max_by_key(|p| p.saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Montado pela descrição do formato, campo a campo.
    fn head(name: &str, percent: f32, saved: u64) -> [u8; HEADER] {
        let mut h = [0u8; HEADER];
        h[..4].copy_from_slice(b"ASAV");
        for (at, v) in [(0x04, 2u32), (0x08, 1), (0x0C, 3), (0x14, HEADER as u32), (0x158, percent.to_bits())] {
            h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        h[0x20..0x28].copy_from_slice(&saved.to_le_bytes());
        for (i, u) in name.encode_utf16().enumerate() {
            h[0x28 + i * 2..0x2A + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        let sum = checksum(&h);
        h[CHECKSUM_AT..CHECKSUM_AT + 4].copy_from_slice(&sum.to_le_bytes());
        h
    }

    #[test]
    fn reads_a_documented_header_and_shows_nothing_for_anything_else() {
        let good = head("Missão de teste", 37.5, 1_800_000_000);
        assert_eq!(parse(&good), Some(Progress { name: Some("Missão de teste".into()), percent: Some(37.5), saved: 1_800_000_000 }));
        assert_eq!(parse(&head("", f32::NAN, 5)), Some(Progress { name: None, percent: None, saved: 5 }));
        for at in [0, 0x04, 0x08, 0x14, 0x28, CHECKSUM_AT] {
            let mut bad = good;
            bad[at] ^= 1;
            assert_eq!(parse(&bad), None, "{at:#x}");
        }
        assert_eq!(parse(&head("x", 1.0, 0)), None);
    }

    #[test]
    fn takes_the_newest_save_from_the_highest_version_of_each_slot() {
        let dir = tempfile::tempdir().unwrap();
        let write = |rel: &str, bytes: &[u8]| {
            let path = dir.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        assert_eq!(latest(dir.path()), None);
        write("saves/u/c/slot-a/v1/0", &head("velho", 1.0, 900));
        write("saves/u/c/slot-a/v2/0", &head("atual", 2.0, 100));
        write("saves/u/c/slot-b/v1/0", &head("outro", 3.0, 50));
        write("saves/u/c/slot-b/v1/1", &head("cabeçalho", 3.0, 999));
        write("saves/u/c/slot-c/v1/0", b"lixo");
        assert_eq!(latest(dir.path()).unwrap().name.as_deref(), Some("atual"));
    }
}
