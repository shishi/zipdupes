use crate::language::{tr, trf};
use crate::model::*;
use anyhow::{Context, Result, bail};
use std::path::Path;

pub fn is_unc(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    cfg!(windows)
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
        )
}

pub fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    if meta.file_attributes() & REPARSE_POINT != 0 {
        return true;
    }
    meta.file_type().is_symlink()
}

#[cfg(target_os = "linux")]
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

#[cfg(target_os = "linux")]
fn checked_meta(path: &Path) -> Result<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path).with_context(|| {
        trf!(
            "Cannot read attributes for {}",
            "属性を取得できません: {}",
            path.display()
        )
    })?;
    if is_link(&meta) {
        bail!(trf!(
            "Symbolic links are unsupported: {}",
            "シンボリックリンクは指定できません: {}",
            path.display()
        ));
    }
    Ok(meta)
}

#[cfg(target_os = "linux")]
pub fn volume_prefix(dir: &Path) -> Result<String> {
    Ok(format!("{}:", checked_meta(dir)?.dev()))
}

#[cfg(target_os = "linux")]
fn xattrs(path: &Path) -> Result<std::collections::BTreeMap<std::ffi::OsString, Vec<u8>>> {
    xattr::list(path)?
        .map(|name| {
            let value = xattr::get(path, &name)?
                .context(tr("File attributes changed", "属性が変更されました"))?;
            Ok((name, value))
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub fn stamp(path: &Path) -> Result<Stamp> {
    let meta = checked_meta(path)?;
    let modified = meta
        .mtime()
        .checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(meta.mtime_nsec()))
        .ok_or_else(|| {
            anyhow::anyhow!(tr(
                "The modification time is out of range",
                "更新時刻を表現できません"
            ))
        })?;
    let changed = meta
        .ctime()
        .checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(meta.ctime_nsec()))
        .ok_or_else(|| {
            anyhow::anyhow!(tr(
                "The change time is out of range",
                "変更時刻を表現できません"
            ))
        })?;
    Ok(Stamp {
        id: format!("{}:{}", meta.dev(), meta.ino()),
        size: meta.len(),
        modified,
        changed,
        links: meta.nlink(),
        allocated: meta.blocks().saturating_mul(512),
    })
}

#[cfg(target_os = "linux")]
pub fn compatible(a: &Path, b: &Path) -> Result<()> {
    let ma = checked_meta(a)?;
    let mb = checked_meta(b)?;
    if !ma.is_file() || !mb.is_file() {
        bail!(tr(
            "Specify a regular file",
            "通常ファイルを指定してください"
        ));
    }
    if ma.dev() != mb.dev() {
        bail!(tr(
            "Cannot link across volumes",
            "異なるボリュームにはリンクできません"
        ));
    }
    if ma.uid() != mb.uid() || ma.gid() != mb.gid() {
        bail!(tr(
            "The owner or group differs",
            "所有者またはグループが異なります"
        ));
    }
    if ma.mode() & 0o7777 != mb.mode() & 0o7777 {
        bail!(tr("File permissions differ", "アクセス権が異なります"));
    }
    let parent = a
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = std::ffi::CString::new(parent.as_os_str().as_bytes())?;
    if unsafe {
        libc::faccessat(
            libc::AT_FDCWD,
            dir.as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    if xattrs(a)? != xattrs(b)? {
        bail!(tr(
            "Extended attributes or access control lists differ",
            "拡張属性またはアクセス制御リストが異なります"
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn filesystem_type(path: &Path) -> Result<u32> {
    let cpath = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| anyhow::anyhow!(tr("Invalid path", "パスが不正です")))?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(cpath.as_ptr(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(st.f_type as u32)
}

#[cfg(target_os = "linux")]
pub fn local_db(dir: &Path) -> Result<()> {
    let meta = checked_meta(dir)?;
    if !meta.is_dir() {
        bail!(trf!(
            "Not a directory: {}",
            "ディレクトリではありません: {}",
            dir.display()
        ));
    }
    const LOCAL: &[u32] = &[
        0xef53, 0x9123683e, 0x58465342, 0x01021994, 0x794c7630, 0xf2f52010, 0x2fc12fc1, 0x52654973,
        0x3434, 0x4d44, 0x2011bab0, 0x7366746e, 0x24051905,
    ];
    if !LOCAL.contains(&filesystem_type(dir)?) {
        bail!(trf!(
            "Place the database on a local disk: {}",
            "ローカルディスクに DB を置いてください: {}",
            dir.display()
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn parse_dev_ino(id: &str) -> Option<(u64, u64)> {
    let (dev, ino) = id.split_once(':')?;
    let pair = (dev.parse().ok()?, ino.parse().ok()?);
    (format!("{}:{}", pair.0, pair.1) == id).then_some(pair)
}

#[cfg(target_os = "linux")]
fn inode_drift_candidate(old: &Stamp, new: &Stamp) -> bool {
    old.links == 1
        && new.links == 1
        && old.size == new.size
        && old.modified == new.modified
        && old.changed == new.changed
        && old.allocated == new.allocated
        && matches!((parse_dev_ino(&old.id), parse_dev_ino(&new.id)),
            (Some((dev, ino)), Some((other_dev, other_ino))) if dev == other_dev && ino != other_ino)
}

#[cfg(target_os = "linux")]
pub fn inode_drift(path: &Path, old: &Stamp, new: &Stamp) -> bool {
    const CIFS_MAGIC_NUMBER: u32 = 0xff53_4d42;
    const SMB2_MAGIC_NUMBER: u32 = 0xfe53_4d42;
    inode_drift_candidate(old, new)
        && matches!(
            filesystem_type(path),
            Ok(CIFS_MAGIC_NUMBER | SMB2_MAGIC_NUMBER)
        )
}

#[cfg(not(target_os = "linux"))]
pub fn inode_drift(_: &Path, _: &Stamp, _: &Stamp) -> bool {
    false
}

#[cfg(windows)]
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt as WindowsMetadataExt, io::AsRawHandle};

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree},
    Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
    Security::{
        ACL, DACL_SECURITY_INFORMATION, GetLengthSid, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID,
    },
    Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_STANDARD_INFO,
        FileBasicInfo, FileIdInfo, FileStandardInfo, FindClose, FindFirstStreamW, FindNextStreamW,
        FindStreamInfoStandard, GetDriveTypeW, GetFileInformationByHandleEx,
        WIN32_FIND_STREAM_DATA,
    },
};

#[cfg(windows)]
const REPARSE_POINT: u32 = 0x0400;

#[cfg(windows)]
fn checked_meta(path: &Path) -> Result<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path).with_context(|| {
        trf!(
            "Cannot read attributes for {}",
            "属性を取得できません: {}",
            path.display()
        )
    })?;
    if is_link(&meta) || meta.file_attributes() & REPARSE_POINT != 0 {
        bail!(trf!(
            "Links are unsupported: {}",
            "リンクは指定できません: {}",
            path.display()
        ));
    }
    Ok(meta)
}

#[cfg(windows)]
fn open_checked(path: &Path) -> Result<std::fs::File> {
    checked_meta(path)?;
    std::fs::File::open(path)
        .with_context(|| trf!("Cannot open {}", "開けません: {}", path.display()))
}

#[cfg(windows)]
fn by_handle<T>(handle: HANDLE, class: FILE_INFO_BY_HANDLE_CLASS, out: &mut T) -> Result<()> {
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            class,
            out as *mut T as *mut _,
            std::mem::size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error().into())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn file_id(handle: HANDLE) -> Result<FILE_ID_INFO> {
    let mut info: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    by_handle(handle, FileIdInfo, &mut info)?;
    Ok(info)
}

#[cfg(not(windows))]
pub fn open_directory(dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(dir)
}

#[cfg(target_os = "linux")]
pub fn same_directory(original: &std::fs::File, dir: &Path) -> Result<bool> {
    let before = original.metadata()?;
    let now = checked_meta(dir)?;
    Ok(before.dev() == now.dev() && before.ino() == now.ino())
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn same_directory(_: &std::fs::File, _: &Path) -> Result<bool> {
    Ok(false)
}

#[cfg(windows)]
pub fn open_directory(dir: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
}

#[cfg(windows)]
pub fn same_directory(original: &std::fs::File, dir: &Path) -> Result<bool> {
    let before = file_id(original.as_raw_handle())?;
    let current = open_directory(dir)?;
    let now = file_id(current.as_raw_handle())?;
    Ok(before.VolumeSerialNumber == now.VolumeSerialNumber
        && before.FileId.Identifier == now.FileId.Identifier)
}

#[cfg(windows)]
pub fn volume_prefix(dir: &Path) -> Result<String> {
    let file = open_directory(dir)?;
    let id = file_id(file.as_raw_handle())?;
    Ok(format!("{:x}:", id.VolumeSerialNumber))
}

#[cfg(windows)]
fn to_nanos(v: i64) -> i64 {
    const EPOCH_100NS: i64 = 116_444_736_000_000_000;
    v.saturating_sub(EPOCH_100NS).saturating_mul(100)
}

#[cfg(windows)]
pub fn stamp(path: &Path) -> Result<Stamp> {
    let file = open_checked(path)?;
    let handle = file.as_raw_handle();
    let id = file_id(handle)?;
    let mut basic: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
    by_handle(handle, FileBasicInfo, &mut basic)?;
    let mut standard: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
    by_handle(handle, FileStandardInfo, &mut standard)?;
    let hex: String = id
        .FileId
        .Identifier
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(Stamp {
        id: format!("{:x}:{}", id.VolumeSerialNumber, hex),
        size: standard.EndOfFile.max(0) as u64,
        modified: to_nanos(basic.LastWriteTime),
        changed: to_nanos(basic.ChangeTime),
        links: standard.NumberOfLinks as u64,
        allocated: standard.AllocationSize.max(0) as u64,
    })
}

#[cfg(windows)]
fn security(handle: HANDLE) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut owner: PSID = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let ret = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::from_raw_os_error(ret as i32).into());
    }
    let owner_bytes = if owner.is_null() {
        Vec::new()
    } else {
        let len = unsafe { GetLengthSid(owner) } as usize;
        unsafe { std::slice::from_raw_parts(owner.cast::<u8>(), len) }.to_vec()
    };
    let dacl_bytes = if dacl.is_null() {
        Vec::new()
    } else {
        let len = unsafe { (*dacl).AclSize } as usize;
        unsafe { std::slice::from_raw_parts(dacl.cast::<u8>(), len) }.to_vec()
    };
    if !sd.is_null() {
        unsafe { LocalFree(sd as HLOCAL) };
    }
    Ok((owner_bytes, dacl_bytes))
}

#[cfg(windows)]
fn streams(path: &Path) -> Result<Vec<(String, i64)>> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut data: WIN32_FIND_STREAM_DATA = unsafe { std::mem::zeroed() };
    let find = unsafe {
        FindFirstStreamW(
            wide.as_ptr(),
            FindStreamInfoStandard,
            std::ptr::addr_of_mut!(data) as *mut _,
            0,
        )
    };
    if find == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut out = Vec::new();
    loop {
        let end = data
            .cStreamName
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(data.cStreamName.len());
        out.push((
            String::from_utf16_lossy(&data.cStreamName[..end]),
            data.StreamSize,
        ));
        if unsafe { FindNextStreamW(find, std::ptr::addr_of_mut!(data) as *mut _) } == 0 {
            break;
        }
    }
    let error = std::io::Error::last_os_error();
    unsafe { FindClose(find) };
    if error.raw_os_error() != Some(windows_sys::Win32::Foundation::ERROR_HANDLE_EOF as i32) {
        return Err(error.into());
    }
    Ok(out)
}

#[cfg(windows)]
pub fn compatible(a: &Path, b: &Path) -> Result<()> {
    let fa = open_checked(a)?;
    let fb = open_checked(b)?;
    let ha = fa.as_raw_handle();
    let hb = fb.as_raw_handle();
    if file_id(ha)?.VolumeSerialNumber != file_id(hb)?.VolumeSerialNumber {
        bail!(tr(
            "Cannot link across volumes",
            "異なるボリュームにはリンクできません"
        ));
    }
    if security(ha)? != security(hb)? {
        bail!(tr(
            "The owner or access control list differs",
            "所有者またはアクセス制御リストが異なります"
        ));
    }
    if fa.metadata()?.permissions().readonly() {
        bail!(tr("The target is read-only", "置換対象が読み取り専用です"));
    }
    use windows_sys::Win32::{
        Storage::FileSystem::GetVolumeInformationByHandleW,
        System::SystemServices::{
            FILE_NAMED_STREAMS, FILE_READ_ONLY_VOLUME, FILE_SUPPORTS_HARD_LINKS,
        },
    };
    let mut flags = 0;
    let null = std::ptr::null_mut();
    let known = unsafe {
        GetVolumeInformationByHandleW(
            ha,
            null,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut flags,
            null,
            0,
        )
    } != 0;
    if known {
        if flags & FILE_READ_ONLY_VOLUME != 0 {
            bail!(tr(
                "The volume is read-only",
                "ボリュームが読み取り専用です"
            ));
        }
        if flags & FILE_SUPPORTS_HARD_LINKS == 0 && !is_unc(a) {
            bail!(tr(
                "The volume does not report hard link support",
                "ボリュームがハードリンク対応を報告していません"
            ));
        }
        if flags & FILE_NAMED_STREAMS == 0 {
            return Ok(());
        }
    }
    for path in [a, b] {
        let entries = streams(path).with_context(|| {
            trf!(
                "Cannot check data streams for {}",
                "データストリームを確認できません: {}",
                path.display()
            )
        })?;
        if !matches!(entries.as_slice(), [(name, _)] if name == "::$DATA") {
            bail!(trf!(
                "Expected only the default data stream: {}",
                "通常のデータストリームだけのファイルを指定してください: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn local_db(dir: &Path) -> Result<()> {
    let meta = checked_meta(dir)?;
    if !meta.is_dir() {
        bail!(trf!(
            "Not a directory: {}",
            "ディレクトリではありません: {}",
            dir.display()
        ));
    }
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()?.join(dir)
    };
    let root = abs.ancestors().last().unwrap_or(dir);
    if root.as_os_str().is_empty() {
        bail!(trf!(
            "Place the database on a local disk: {}",
            "ローカルディスクに DB を置いてください: {}",
            dir.display()
        ));
    }
    let wide: Vec<u16> = root
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    match unsafe { GetDriveTypeW(wide.as_ptr()) } {
        2 | 3 | 6 => Ok(()),
        _ => bail!(trf!(
            "Place the database on a local disk: {}",
            "ローカルディスクに DB を置いてください: {}",
            dir.display()
        )),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn volume_prefix(_: &Path) -> Result<String> {
    bail!(tr("Unsupported operating system", "未対応の OS です"))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn stamp(path: &Path) -> Result<Stamp> {
    let _ = path;
    bail!(tr("Unsupported operating system", "未対応の OS です"))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn compatible(a: &Path, b: &Path) -> Result<()> {
    let _ = (a, b);
    bail!(tr("Unsupported operating system", "未対応の OS です"))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn local_db(dir: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if is_link(&meta) || !meta.is_dir() {
        bail!(tr(
            "Specify a local directory",
            "ローカルディレクトリを指定してください"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        fs::write(&a, b"abc").unwrap();
        fs::write(&b, b"abc").unwrap();
        (dir, a, b)
    }

    #[test]
    fn stamp_uses_file_identity_and_size() {
        let (_d, a, b) = setup();
        let sa = stamp(&a).unwrap();
        let sb = stamp(&b).unwrap();
        assert_eq!(sa.size, 3);
        assert_eq!(sb.size, 3);
        assert_ne!(sa.id, sb.id);
        assert!(!sa.id.is_empty());
        assert!(sa.modified > 0);
        assert_eq!(sa.links, 1);
        assert_eq!(stamp(&a).unwrap(), sa);
    }

    #[test]
    fn compatible_accepts_same_owner_files() {
        let (_d, a, b) = setup();
        compatible(&a, &a).unwrap();
        compatible(&a, &b).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn file_is_not_link_symlink_is_link_and_rejected() {
        let (_d, a, _b) = setup();
        let meta = fs::symlink_metadata(&a).unwrap();
        assert!(!is_link(&meta));
        let link = _d.path().join("link.bin");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        assert!(is_link(&fs::symlink_metadata(&link).unwrap()));
        assert!(stamp(&link).is_err());
        assert!(compatible(&a, &link).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn compatible_rejects_mode_difference() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, a, b) = setup();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(compatible(&a, &b).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn compatible_rejects_xattr_difference() {
        let (_d, a, b) = setup();
        let key = std::ffi::CString::new("user.zipdupes_test").unwrap();
        let val = b"x";
        let pa = std::ffi::CString::new(a.as_os_str().as_bytes()).unwrap();
        let ok = unsafe {
            libc::setxattr(
                pa.as_ptr(),
                key.as_ptr(),
                val.as_ptr().cast::<libc::c_void>(),
                val.len(),
                0,
            )
        };
        if ok == 0 {
            assert!(compatible(&a, &b).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stamp_reports_linux_blocks() {
        let (_d, a, _b) = setup();
        let s = stamp(&a).unwrap();
        assert!(s.allocated > 0);
        assert!(s.changed >= s.modified || s.changed > 0);
    }

    #[test]
    fn local_db_accepts_tempdir_and_rejects_file() {
        let (d, a, _b) = setup();
        local_db(d.path()).unwrap();
        assert!(local_db(&a).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_single_link_inode_changes_can_be_rechecked() {
        let (dir, path, _) = setup();
        let old = stamp(&path).unwrap();
        let mut new = old.clone();
        new.id = format!("{}:0", old.id.split_once(':').unwrap().0);
        assert!(inode_drift_candidate(&old, &new));
        assert!(!inode_drift_candidate(&old, &old));
        assert!(!inode_drift(&dir.path().join("missing"), &old, &new));
        for other in [
            Stamp {
                id: "invalid".into(),
                ..new.clone()
            },
            Stamp {
                id: "0:1".into(),
                ..new.clone()
            },
            Stamp {
                size: new.size + 1,
                ..new.clone()
            },
            Stamp {
                modified: new.modified + 1,
                ..new.clone()
            },
            Stamp {
                changed: new.changed + 1,
                ..new.clone()
            },
            Stamp {
                allocated: new.allocated + 1,
                ..new.clone()
            },
            Stamp {
                links: 2,
                ..new.clone()
            },
        ] {
            assert!(!inode_drift_candidate(&old, &other));
        }
        new.links = 2;
        assert!(!inode_drift_candidate(&Stamp { links: 2, ..old }, &new));
    }
}
