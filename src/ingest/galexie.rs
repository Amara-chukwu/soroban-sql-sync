//! Reader for SEP-54/Galexie ledger metadata stores.

use anyhow::{anyhow, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};
use stellar_xdr::curr::{LedgerCloseMeta, LedgerCloseMetaBatch, Limits, ReadXdr};

#[derive(Clone, Debug)]
pub struct GalexieStore {
    root: PathBuf,
}

impl GalexieStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn from_config(config: &crate::config::Config) -> Option<Self> {
        config.galexie_dir.clone().map(Self::new)
    }

    /// Reads all ledgers in the inclusive range, ordered by ledger sequence.
    pub fn read_range(&self, from: u32, to: u32) -> Result<Vec<(u32, LedgerCloseMeta)>> {
        if from > to {
            return Err(anyhow!("from ledger must not exceed to ledger"));
        }
        let mut files = Vec::new();
        collect_files(&self.root, &mut files)?;
        files.sort();

        let mut ledgers = Vec::new();
        for path in files {
            let Some((file_from, file_to)) = file_range(&path) else {
                continue;
            };
            if file_to < from || file_from > to {
                continue;
            }
            let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
            let decoded = zstd::decode_all(bytes.as_slice())
                .with_context(|| format!("decompress {}", path.display()))?;
            let batch = LedgerCloseMetaBatch::from_xdr(&decoded, Limits::none())
                .with_context(|| format!("decode {}", path.display()))?;
            for meta in batch.ledger_close_metas {
                let ledger = ledger_sequence(&meta);
                if (from..=to).contains(&ledger) {
                    ledgers.push((ledger, meta));
                }
            }
        }
        ledgers.sort_by_key(|(sequence, _)| *sequence);
        Ok(ledgers)
    }
}

fn collect_files(root: &Path, output: &mut Vec<PathBuf>) -> Result<()> {
    for entry in
        fs::read_dir(root).with_context(|| format!("read Galexie store {}", root.display()))?
    {
        let path = entry?.path();
        if path.is_dir() {
            collect_files(&path, output)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("zst") {
            output.push(path);
        }
    }
    Ok(())
}

fn file_range(path: &Path) -> Option<(u32, u32)> {
    let name = path.file_name()?.to_str()?.strip_suffix(".xdr.zst")?;
    let mut parts = name.rsplit('-');
    let to = parts.next()?.parse().ok()?;
    let from = parts.next()?.parse().ok()?;
    Some((from, to))
}

fn ledger_sequence(meta: &LedgerCloseMeta) -> u32 {
    match meta {
        LedgerCloseMeta::V0(meta) => meta.ledger_header.header.ledger_seq,
        LedgerCloseMeta::V1(meta) => meta.ledger_header.header.ledger_seq,
        LedgerCloseMeta::V2(meta) => meta.ledger_header.header.ledger_seq,
    }
}

#[cfg(test)]
mod tests {
    use super::file_range;
    use std::path::Path;

    #[test]
    fn parses_sep54_file_ranges() {
        assert_eq!(
            file_range(Path::new(
                "FFFF05FE-64001-128000/0xFFFF05BE-64065-64128.xdr.zst"
            )),
            Some((64065, 64128))
        );
        assert_eq!(file_range(Path::new("not-a-ledger.txt")), None);
    }
}
