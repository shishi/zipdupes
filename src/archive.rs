use crate::language::{tr, trf};
use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use zip::read::{Config, ZipFileEntry};
use zip::unstable::read::ZipIterable;
use zip::{SUPPORTED_COMPRESSION_METHODS, ZipReadOptions};

static HASH_COUNT: AtomicU64 = AtomicU64::new(0);
static HASH_BYTES: AtomicU64 = AtomicU64::new(0);
static ZIP_BYTES: AtomicU64 = AtomicU64::new(0);
static EXPANDED_COUNT: AtomicU64 = AtomicU64::new(0);

const MAX_ENTRIES: usize = 1_000_000;
const MAX_NAME_BYTES: usize = 65_535;
const MAX_TOTAL_NAME_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXPANDED_ENTRY: u64 = 4 * 1024 * 1024 * 1024;
const MAX_EXPANDED_TOTAL: u64 = 8 * 1024 * 1024 * 1024;
const BUFFER_SIZE: usize = 64 * 1024;

pub fn counters() -> (u64, u64, u64, u64) {
    (
        HASH_COUNT.load(Ordering::Relaxed),
        HASH_BYTES.load(Ordering::Relaxed),
        ZIP_BYTES.load(Ordering::Relaxed),
        EXPANDED_COUNT.load(Ordering::Relaxed),
    )
}

pub fn hash(path: &Path) -> Result<String> {
    let file = File::open(path)
        .with_context(|| trf!("Cannot open {}", "開けません: {}", path.display()))?;
    HASH_COUNT.fetch_add(1, Ordering::Relaxed);
    let mut reader = CountingReader {
        inner: file,
        counter: &HASH_BYTES,
    };
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; BUFFER_SIZE];
    loop {
        crate::check()?;
        let read = reader
            .read(&mut buffer)
            .with_context(|| trf!("Cannot read {}", "読み取れません: {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

pub fn matches_previous(a: &Archive) -> Result<bool> {
    if let Some(expected) = &a.hash {
        return Ok(hash(&a.path)? == *expected);
    }
    let strong = matches!(a.content.as_ref(), Content::Files(entries) if entries.iter().any(|e| e.strong.is_some()));
    Ok(parse(&a.path, strong)? == *a.content)
}

pub fn parse(path: &Path, strong: bool) -> Result<Content> {
    let metas = {
        let file = File::open(path)
            .with_context(|| trf!("Cannot open {}", "開けません: {}", path.display()))?;
        let reader = CountingReader {
            inner: file,
            counter: &ZIP_BYTES,
        };
        let iterable = ZipIterable::try_new(reader, Config::default()).with_context(|| {
            trf!(
                "Invalid ZIP format: {}",
                "ZIP の形式が不正です: {}",
                path.display()
            )
        })?;
        if iterable.len() > MAX_ENTRIES {
            bail!(trf!(
                "Too many entries in ZIP archive: {}",
                "ZIP のファイル数が上限を超えています: {}",
                path.display()
            ));
        }
        let mut iterable = iterable;
        let mut state = CollectState::new(strong);
        let mut metas = Vec::new();
        let files = iterable.files().with_context(|| {
            trf!(
                "Invalid ZIP format: {}",
                "ZIP の形式が不正です: {}",
                path.display()
            )
        })?;

        let start = files.reader_mut().stream_position()?;
        let count = files.len();
        let mut encrypted = false;
        for (index, entry) in files.by_ref().enumerate() {
            crate::check()?;
            let entry = entry.with_context(|| {
                trf!(
                    "Invalid ZIP format: {}",
                    "ZIP の形式が不正です: {}",
                    path.display()
                )
            })?;
            match meta_from_entry(&entry, index, &mut state)? {
                EntryStatus::Encrypted => encrypted = true,
                EntryStatus::Skip => {}
                EntryStatus::Meta(meta) => metas.push(meta),
            }
        }
        validate_end(files.reader_mut(), start, count as u64)?;
        if encrypted {
            return Ok(Content::Encrypted);
        }
        metas
    };

    if !strong {
        return Ok(Content::Files(metas.into_iter().map(Meta::weak).collect()));
    }

    let file = File::open(path)
        .with_context(|| trf!("Cannot open {}", "開けません: {}", path.display()))?;
    let reader = CountingReader {
        inner: file,
        counter: &ZIP_BYTES,
    };
    let iterable = ZipIterable::try_new(reader, Config::default()).with_context(|| {
        trf!(
            "Invalid ZIP format: {}",
            "ZIP の形式が不正です: {}",
            path.display()
        )
    })?;
    let body_file = File::open(path)
        .with_context(|| trf!("Cannot open {}", "開けません: {}", path.display()))?;
    let mut body = CountingReader {
        inner: body_file,
        counter: &ZIP_BYTES,
    };
    let mut iterable = iterable.enforce_header_consistency(true);
    let files = iterable.files().with_context(|| {
        trf!(
            "Invalid ZIP format: {}",
            "ZIP の形式が不正です: {}",
            path.display()
        )
    })?;
    let mut remaining = metas.into_iter().peekable();
    let mut entries = Vec::new();

    for (index, entry) in files.enumerate() {
        crate::check()?;
        let entry = entry.with_context(|| {
            trf!(
                "Invalid ZIP format: {}",
                "ZIP の形式が不正です: {}",
                path.display()
            )
        })?;
        if remaining.peek().is_some_and(|meta| meta.index == index) {
            let meta = remaining.next().expect("peeked meta");
            let mut file = entry
                .with_reader(&mut body, ZipReadOptions::new())
                .with_context(|| {
                    trf!(
                        "Cannot read ZIP entry {} in {}",
                        "ZIP の項目 {} を読み取れません: {}",
                        index,
                        path.display()
                    )
                })?;
            let strong_hash = expand_and_hash(&mut file, &meta)?;
            entries.push(Entry {
                name: meta.name,
                crc: meta.crc,
                size: meta.size,
                strong: Some(strong_hash),
            });
        }
    }
    if remaining.next().is_some() {
        bail!(trf!(
            "ZIP entries do not match: {}",
            "ZIP の項目が一致しません: {}",
            path.display()
        ));
    }
    Ok(Content::Files(entries))
}

fn validate_end(r: &mut (impl Read + Seek), start: u64, count: u64) -> Result<()> {
    let end = r.stream_position()?;
    let size = end.checked_sub(start).context(tr(
        "Invalid central directory offset",
        "中央ディレクトリの位置が不正です",
    ))?;
    let mut header = [0u8; 22];
    r.read_exact(&mut header)?;
    let zip64 = header.starts_with(b"PK\x06\x06");
    if zip64 {
        let mut ext = [0; 56];
        ext[..22].copy_from_slice(&header);
        r.read_exact(&mut ext[22..])?;
        let n = |at| u64::from_le_bytes(ext[at..at + 8].try_into().unwrap());
        ensure!(
            ext[16..24] == [0; 8]
                && n(24) == count
                && n(32) == count
                && n(40) == size
                && n(4) >= 44,
            tr(
                "ZIP64 central directory does not match",
                "ZIP64 の中央ディレクトリが一致しません"
            )
        );
        r.seek(SeekFrom::Start(
            end.checked_add(12)
                .and_then(|v| v.checked_add(n(4)))
                .context(tr("Invalid ZIP64 length", "ZIP64 の長さが不正です"))?,
        ))?;
        let mut locator = [0; 20];
        r.read_exact(&mut locator)?;
        ensure!(
            locator.starts_with(b"PK\x06\x07")
                && locator[4..8] == [0; 4]
                && locator[16..] == 1u32.to_le_bytes(),
            tr(
                "Invalid ZIP64 end record offset",
                "ZIP64 の終端位置が不正です"
            )
        );
        r.read_exact(&mut header)?;
    }
    let field = |i| u16::from_le_bytes([header[i], header[i + 1]]) as u64;
    let length = u32::from_le_bytes(header[12..16].try_into().unwrap()) as u64;
    ensure!(
        header.starts_with(b"PK\x05\x06")
            && field(4) == 0
            && field(6) == 0
            && [field(8), field(10)]
                .iter()
                .all(|&n| n == count || (zip64 && n == 65535))
            && (length == size || (zip64 && length == u32::MAX as u64))
            && r.stream_position()?.checked_add(field(20)) == Some(r.seek(SeekFrom::End(0))?),
        tr(
            "The central directory entry count or length does not match",
            "中央ディレクトリの件数または長さが一致しません"
        )
    );
    Ok(())
}

struct Meta {
    index: usize,
    name: String,
    crc: u32,
    size: u64,
}

enum EntryStatus {
    Encrypted,
    Skip,
    Meta(Meta),
}

struct CollectState {
    strong: bool,
    total_size: u64,
    total_name_bytes: u64,
}

impl CollectState {
    fn new(strong: bool) -> Self {
        Self {
            strong,
            total_size: 0,
            total_name_bytes: 0,
        }
    }
}

impl Meta {
    fn weak(self) -> Entry {
        Entry {
            name: self.name,
            crc: self.crc,
            size: self.size,
            strong: None,
        }
    }
}

fn meta_from_entry(
    entry: &ZipFileEntry<'_>,
    index: usize,
    state: &mut CollectState,
) -> Result<EntryStatus> {
    if entry.encrypted() {
        return Ok(EntryStatus::Encrypted);
    }
    let unix_type = entry.unix_mode().map(|mode| mode & 0o170000);
    if entry.is_dir() || unix_type == Some(0o040000) {
        ensure!(
            entry.size() == 0
                && entry.crc32() == 0
                && matches!(unix_type, None | Some(0 | 0o040000))
                && entry.name_raw().ends_with(b"/"),
            tr(
                "A directory entry contains data",
                "データを含むディレクトリです"
            )
        );
        return Ok(EntryStatus::Skip);
    }
    if entry.is_symlink() {
        bail!(trf!(
            "Entry {} is not a regular file",
            "通常ファイル以外の項目です: {}",
            index
        ));
    }
    if let Some(file_type) = unix_type
        && file_type != 0
        && file_type != 0o100000
    {
        bail!(trf!(
            "Entry {} is not a regular file",
            "通常ファイル以外の項目です: {}",
            index
        ));
    }
    if !SUPPORTED_COMPRESSION_METHODS.contains(&entry.compression()) {
        bail!(trf!(
            "Unsupported compression method for entry {}",
            "未対応の圧縮方式です: {}",
            index
        ));
    }
    if entry.name_raw().len() > MAX_NAME_BYTES {
        bail!(trf!(
            "The name of entry {} is too long",
            "内部名が長すぎます: {}",
            index
        ));
    }
    let name = entry
        .name()
        .map_err(|error| {
            anyhow::anyhow!(trf!(
                "Invalid name for entry {index}: {error}",
                "項目 {index} の内部名が不正です: {error}"
            ))
        })?
        .into_owned();
    if name.is_empty() || name.contains('\0') {
        bail!(trf!(
            "Invalid name for entry {index}",
            "項目 {index} の内部名が不正です"
        ));
    }
    state.total_name_bytes = state
        .total_name_bytes
        .checked_add(name.len() as u64)
        .context(tr(
            "The total length of entry names exceeds the limit",
            "内部名の合計が上限を超えています",
        ))?;
    if state.total_name_bytes > MAX_TOTAL_NAME_BYTES {
        bail!(tr(
            "The total length of entry names exceeds the limit",
            "内部名の合計が上限を超えています"
        ));
    }
    let size = entry.size();
    if state.strong && size > MAX_EXPANDED_ENTRY {
        bail!(trf!(
            "The expanded size of entry {index} exceeds the limit",
            "項目 {index} の展開後サイズが上限を超えています"
        ));
    }
    state.total_size = state.total_size.checked_add(size).context(tr(
        "The total expanded size is too large to represent",
        "展開後サイズの合計を表せません",
    ))?;
    if state.strong && state.total_size > MAX_EXPANDED_TOTAL {
        bail!(tr(
            "The total expanded size exceeds the limit",
            "展開後サイズの合計が上限を超えています"
        ));
    }
    Ok(EntryStatus::Meta(Meta {
        index,
        name,
        crc: entry.crc32(),
        size,
    }))
}

fn expand_and_hash<R: Read>(reader: &mut R, meta: &Meta) -> Result<String> {
    EXPANDED_COUNT.fetch_add(1, Ordering::Relaxed);
    HASH_COUNT.fetch_add(1, Ordering::Relaxed);
    let mut hasher = blake3::Hasher::new();
    let mut crc = crc32fast::Hasher::new();
    let mut total = 0u64;
    let mut buffer = [0u8; BUFFER_SIZE];
    loop {
        crate::check()?;
        let read = match reader.read(&mut buffer) {
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                bail!(trf!(
                    "Invalid compressed data for entry {}: {e}",
                    "項目 {} の圧縮データが不正です: {e}",
                    meta.index
                ))
            }
            result => result.with_context(|| {
                trf!(
                    "Cannot extract entry {}",
                    "項目 {} を展開できません",
                    meta.index
                )
            })?,
        };
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        total = total.checked_add(chunk.len() as u64).context(tr(
            "The expanded size is too large to represent",
            "展開後のサイズを表せません",
        ))?;
        if total > meta.size {
            bail!(trf!(
                "Entry {} exceeds its declared size",
                "項目 {} が申告サイズを超えています",
                meta.index
            ));
        }
        hasher.update(chunk);
        crc.update(chunk);
    }
    if total != meta.size {
        bail!(trf!(
            "The size of entry {} does not match",
            "項目 {} のサイズが一致しません",
            meta.index
        ));
    }
    if crc.finalize() != meta.crc {
        bail!(trf!(
            "The CRC of entry {} does not match",
            "項目 {} の CRC が一致しません",
            meta.index
        ));
    }
    Ok(hasher.finalize().to_hex().to_string())
}

struct CountingReader<R> {
    inner: R,
    counter: &'static AtomicU64,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.counter.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

impl<R: Seek> Seek for CountingReader<R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Mutex, MutexGuard};
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn locked() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn expected_hash(data: &[u8]) -> String {
        blake3::hash(data).to_hex().to_string()
    }

    fn expected_crc(data: &[u8]) -> u32 {
        crc32fast::hash(data)
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (index, (name, data)) in entries.iter().enumerate() {
            let options = if index % 2 == 0 { stored } else { deflated };
            if name.ends_with('/') {
                writer.add_directory(*name, options).unwrap();
                continue;
            }
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[derive(Clone)]
    struct RawEntry {
        name: String,
        data: Vec<u8>,
        method: u16,
        flags: u16,
        crc: Option<u32>,
        declared_size: Option<u64>,
        version_made_by: u16,
        external_attributes: u32,
        zip64: bool,
    }

    impl RawEntry {
        fn new(name: &str, data: &[u8]) -> Self {
            Self {
                name: name.to_owned(),
                data: data.to_vec(),
                method: 0,
                flags: 0,
                crc: None,
                declared_size: None,
                version_made_by: 20,
                external_attributes: 0,
                zip64: false,
            }
        }
    }

    fn write_raw_zip(path: &Path, entries: &[RawEntry], zip64_end: bool) {
        let mut out: Vec<u8> = Vec::new();
        let mut central: Vec<u8> = Vec::new();
        for entry in entries {
            let offset = out.len() as u64;
            let crc = entry.crc.unwrap_or_else(|| expected_crc(&entry.data));
            let declared_size = entry.declared_size.unwrap_or(entry.data.len() as u64);
            let compressed_size =
                entry.data.len() as u64 + if entry.flags & 1 != 0 { 12 } else { 0 };
            let version_needed: u16 = if entry.zip64 { 45 } else { 20 };
            let local_size_field: u32 = if entry.zip64 {
                0xffff_ffff
            } else {
                declared_size as u32
            };
            let local_comp_field: u32 = if entry.zip64 {
                0xffff_ffff
            } else {
                compressed_size as u32
            };
            let mut local_extra: Vec<u8> = Vec::new();
            if entry.zip64 {
                local_extra.extend_from_slice(&1u16.to_le_bytes());
                local_extra.extend_from_slice(&16u16.to_le_bytes());
                local_extra.extend_from_slice(&declared_size.to_le_bytes());
                local_extra.extend_from_slice(&compressed_size.to_le_bytes());
            }
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&version_needed.to_le_bytes());
            out.extend_from_slice(&entry.flags.to_le_bytes());
            out.extend_from_slice(&entry.method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&local_comp_field.to_le_bytes());
            out.extend_from_slice(&local_size_field.to_le_bytes());
            out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            out.extend_from_slice(&(local_extra.len() as u16).to_le_bytes());
            out.extend_from_slice(entry.name.as_bytes());
            out.extend_from_slice(&local_extra);
            if entry.flags & 1 != 0 {
                out.extend_from_slice(&[0u8; 12]);
            }
            out.extend_from_slice(&entry.data);

            let mut central_extra: Vec<u8> = Vec::new();
            if entry.zip64 {
                central_extra.extend_from_slice(&1u16.to_le_bytes());
                central_extra.extend_from_slice(&16u16.to_le_bytes());
                central_extra.extend_from_slice(&declared_size.to_le_bytes());
                central_extra.extend_from_slice(&compressed_size.to_le_bytes());
            }
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&entry.version_made_by.to_le_bytes());
            central.extend_from_slice(&version_needed.to_le_bytes());
            central.extend_from_slice(&entry.flags.to_le_bytes());
            central.extend_from_slice(&entry.method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&local_comp_field.to_le_bytes());
            central.extend_from_slice(&local_size_field.to_le_bytes());
            central.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            central.extend_from_slice(&(central_extra.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&entry.external_attributes.to_le_bytes());
            central.extend_from_slice(&(offset as u32).to_le_bytes());
            central.extend_from_slice(entry.name.as_bytes());
            central.extend_from_slice(&central_extra);
        }
        let central_offset = out.len() as u64;
        let central_size = central.len() as u64;
        out.extend_from_slice(&central);
        let count = entries.len() as u16;
        if zip64_end {
            let eocd64_offset = out.len() as u64;
            out.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
            out.extend_from_slice(&44u64.to_le_bytes());
            out.extend_from_slice(&45u16.to_le_bytes());
            out.extend_from_slice(&45u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(entries.len() as u64).to_le_bytes());
            out.extend_from_slice(&(entries.len() as u64).to_le_bytes());
            out.extend_from_slice(&central_size.to_le_bytes());
            out.extend_from_slice(&central_offset.to_le_bytes());
            out.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&eocd64_offset.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0xffffu16.to_le_bytes());
            out.extend_from_slice(&0xffffu16.to_le_bytes());
            out.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
            out.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        } else {
            out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&(central_size as u32).to_le_bytes());
            out.extend_from_slice(&(central_offset as u32).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    fn files(content: Content) -> Vec<Entry> {
        match content {
            Content::Files(entries) => entries,
            other => panic!("expected Files, got {other:?}"),
        }
    }

    #[test]
    fn hash_streams_and_counts() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        std::fs::write(&path, b"abc").unwrap();
        let before = counters();
        assert_eq!(hash(&path).unwrap(), expected_hash(b"abc"));
        let after = counters();
        assert_eq!(after.0 - before.0, 1);
        assert_eq!(after.1 - before.1, 3);
        assert!(hash(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn recheck_after_inode_drift_uses_the_previous_hash_or_entries() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.zip");
        write_zip(&path, &[("item", b"first")]);
        let mut a = Archive {
            path: path.clone(),
            roots: vec![0],
            stamp: crate::os::stamp(&path).unwrap(),
            hash: None,
            content: parse(&path, false).unwrap().into(),
        };
        assert!(matches_previous(&a).unwrap());
        a.content = parse(&path, true).unwrap().into();
        assert!(matches_previous(&a).unwrap());
        let original_hash = hash(&path).unwrap();
        write_zip(&path, &[("item", b"other")]);
        assert!(!matches_previous(&a).unwrap());
        a.content = parse(&path, false).unwrap().into();
        a.hash = Some(original_hash);
        assert!(!matches_previous(&a).unwrap());
    }

    #[test]
    fn weak_parse_skips_directories_and_keeps_empty() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        write_zip(
            &path,
            &[
                ("dir/", b""),
                ("a.txt", b"hello"),
                ("empty.txt", b""),
                ("sub/b.bin", &[0, 1, 2, 3]),
            ],
        );
        let before = counters();
        let entries = files(parse(&path, false).unwrap());
        let after = counters();
        assert_eq!(after.3 - before.3, 0);
        assert_eq!(
            entries,
            vec![
                Entry {
                    name: "a.txt".to_owned(),
                    crc: expected_crc(b"hello"),
                    size: 5,
                    strong: None,
                },
                Entry {
                    name: "empty.txt".to_owned(),
                    crc: 0,
                    size: 0,
                    strong: None,
                },
                Entry {
                    name: "sub/b.bin".to_owned(),
                    crc: expected_crc(&[0, 1, 2, 3]),
                    size: 4,
                    strong: None,
                },
            ]
        );
    }

    #[test]
    fn strong_parse_hashes_entries() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        write_zip(
            &path,
            &[
                ("a.txt", b"hello"),
                ("empty.txt", b""),
                ("b.txt", b"world world"),
            ],
        );
        let before = counters();
        let entries = files(parse(&path, true).unwrap());
        let after = counters();
        assert_eq!(after.3 - before.3, 3);
        assert_eq!(
            entries[0].strong.as_deref(),
            Some(expected_hash(b"hello").as_str())
        );
        assert_eq!(
            entries[1].strong.as_deref(),
            Some(expected_hash(b"").as_str())
        );
        assert_eq!(
            entries[2].strong.as_deref(),
            Some(expected_hash(b"world world").as_str())
        );
    }

    #[test]
    fn duplicate_names_are_preserved() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dup.zip");
        write_raw_zip(
            &path,
            &[
                RawEntry::new("same.txt", b"first"),
                RawEntry::new("same.txt", b"second!"),
            ],
            false,
        );
        let weak = files(parse(&path, false).unwrap());
        assert_eq!(weak.len(), 2);
        assert_eq!(weak[0].size, 5);
        assert_eq!(weak[1].size, 7);
        let strong = files(parse(&path, true).unwrap());
        assert_eq!(strong.len(), 2);
        assert_eq!(strong[0].strong, Some(expected_hash(b"first")));
        assert_eq!(strong[1].strong, Some(expected_hash(b"second!")));
    }

    #[test]
    fn zip64_entries_and_end_are_parsed() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("z64.zip");
        let mut entry = RawEntry::new("big-name.txt", b"zip64 data");
        entry.zip64 = true;
        write_raw_zip(&path, &[entry], true);
        let weak = files(parse(&path, false).unwrap());
        assert_eq!(weak.len(), 1);
        assert_eq!(weak[0].size, 10);
        let strong = files(parse(&path, true).unwrap());
        assert_eq!(strong[0].strong, Some(expected_hash(b"zip64 data")));
    }

    #[test]
    fn encrypted_archive_returns_encrypted() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enc.zip");
        let mut entry = RawEntry::new("secret.txt", b"secret");
        entry.flags = 1;
        write_raw_zip(&path, &[entry], false);
        assert_eq!(parse(&path, false).unwrap(), Content::Encrypted);
        assert_eq!(parse(&path, true).unwrap(), Content::Encrypted);
    }

    #[test]
    fn invalid_multi_disk_unsupported_and_special_are_errors() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();

        let invalid = dir.path().join("invalid.zip");
        std::fs::write(&invalid, b"not a zip").unwrap();
        assert!(parse(&invalid, false).is_err());

        let multi = dir.path().join("multi.zip");
        write_raw_zip(&multi, &[RawEntry::new("a.txt", b"a")], false);
        let mut bytes = std::fs::read(&multi).unwrap();
        let eocd = bytes.len() - 22;
        bytes[eocd + 4] = 1;
        std::fs::write(&multi, bytes).unwrap();
        assert!(parse(&multi, false).is_err());

        let unsupported = dir.path().join("unsupported.zip");
        let mut unsupported_entry = RawEntry::new("a.txt", b"a");
        unsupported_entry.method = 12;
        write_raw_zip(&unsupported, &[unsupported_entry], false);
        assert!(parse(&unsupported, false).is_err());

        let special = dir.path().join("special.zip");
        let mut symlink = RawEntry::new("link", b"target");
        symlink.version_made_by = (3 << 8) | 20;
        symlink.external_attributes = 0o120777 << 16;
        write_raw_zip(&special, &[symlink], false);
        assert!(parse(&special, false).is_err());
    }

    #[test]
    fn strong_checks_crc_and_declared_size() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();

        let crc_path = dir.path().join("crc.zip");
        let mut bad_crc = RawEntry::new("a.txt", b"hello");
        bad_crc.crc = Some(0);
        write_raw_zip(&crc_path, &[bad_crc], false);
        assert_eq!(files(parse(&crc_path, false).unwrap())[0].crc, 0);
        assert!(parse(&crc_path, true).is_err());

        let size_path = dir.path().join("size.zip");
        let mut bad_size = RawEntry::new("a.txt", b"hello");
        bad_size.declared_size = Some(100);
        write_raw_zip(&size_path, &[bad_size], false);
        assert!(parse(&size_path, true).is_err());
    }

    #[test]
    fn empty_archive_has_no_entries() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.zip");
        write_zip(&path, &[]);
        assert_eq!(files(parse(&path, false).unwrap()), Vec::<Entry>::new());
        assert_eq!(files(parse(&path, true).unwrap()), Vec::<Entry>::new());
    }

    #[test]
    fn strong_rejects_declared_bomb_before_expanding() {
        let _guard = locked();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.zip");
        let mut entry = RawEntry::new("zeros.bin", b"small");
        entry.declared_size = Some(5_000_000_000);
        entry.zip64 = true;
        write_raw_zip(&path, &[entry], false);
        let weak = files(parse(&path, false).unwrap());
        assert_eq!(weak[0].size, 5_000_000_000);
        let before = counters();
        assert!(parse(&path, true).is_err());
        assert_eq!(counters().3 - before.3, 0);
    }
}
