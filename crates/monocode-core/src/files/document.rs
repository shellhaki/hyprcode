//! Bounded file reads and atomic editor saves, extracted from Tauri's fs service.
use super::*;
use std::io::Read;

pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_PREVIEW_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct TextDocument {
    pub text: String,
    pub crlf: bool,
    pub cr: bool,
    pub bom: bool,
    /// Original bytes are retained to detect an external edit before saving.
    pub disk: Vec<u8>,
}
#[derive(Debug)]
pub enum Document {
    Text(TextDocument),
    #[cfg(target_os = "macos")]
    Pdf {
        bytes: Vec<u8>,
        version: PdfVersion,
    },
    Image {
        bytes: Vec<u8>,
        format: &'static str,
        width: u32,
        height: u32,
        original_size: usize,
    },
    Video {
        size: u64,
        modified: Option<std::time::SystemTime>,
        /// Remote videos are downloaded within the host preview limit and
        /// kept alive only while the native player needs their local bytes.
        source: Option<std::sync::Arc<TemporaryMedia>>,
    },
    Unsupported(String),
}

#[derive(Debug)]
pub struct TemporaryMedia {
    path: PathBuf,
}
impl TemporaryMedia {
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for TemporaryMedia {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Resolve an editor link against its workspace without touching disk.
pub fn resolve_path(path: &Path, cwd: &Path) -> PathBuf {
    if super::remote::is_remote(path) {
        return path.to_path_buf();
    }
    if super::remote::is_remote(cwd) {
        if let Some(remote) = crate::remote::parse_remote_path(&cwd.to_string_lossy()) {
            let path = path.to_string_lossy();
            let host = if path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') {
                path.into_owned()
            } else {
                super::join_path(&remote.host_path, &path)
            };
            return PathBuf::from(crate::remote::remote_path(&remote.environment_id, &host));
        }
    }
    let path = expand_home(path);
    let path = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    let mut clean = PathBuf::new();
    for component in path.components() {
        if component == std::path::Component::ParentDir {
            clean.pop();
        } else if component != std::path::Component::CurDir {
            clean.push(component);
        }
    }
    clean
}

/// Check before opening, and again on the descriptor. A FIFO swapped in
/// between those checks must never leave a preview worker waiting for a writer.
pub fn open_regular(path: &Path) -> Result<std::fs::File, String> {
    if !path.is_file() {
        return Err("Not a regular file".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Not a regular file".into());
    }
    Ok(file)
}

pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfVersion(u64, u64, u64, i64, i64);

#[cfg(target_os = "macos")]
impl PdfVersion {
    fn checked(meta: &std::fs::Metadata) -> Result<Self, String> {
        use std::os::{macos::fs::MetadataExt as _, unix::fs::MetadataExt};
        if !meta.is_file() {
            return Err("Not a regular file".into());
        }
        const SF_DATALESS: u32 = 0x40000000;
        if meta.st_flags() & SF_DATALESS != 0 {
            return Err("Download this PDF to your Mac before previewing it.".into());
        }
        Ok(Self(
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.ctime(),
            meta.ctime_nsec(),
        ))
    }
}

#[cfg(target_os = "macos")]
fn pdf_metadata(path: &Path) -> Result<(PathBuf, PdfVersion), String> {
    let path = expand_home(path);
    crate::app_data::refuse_monocode(&path)?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    crate::app_data::refuse_monocode(&path)?;
    let meta = path.metadata().map_err(|e| e.to_string())?;
    Ok((path, PdfVersion::checked(&meta)?))
}

#[cfg(target_os = "macos")]
pub fn pdf_version(path: &Path) -> Result<PdfVersion, String> {
    pdf_metadata(path).map(|(_, version)| version)
}

// Flate can expand a tiny file enormously. Bound it before native parsing.
#[cfg(target_os = "macos")]
fn check_pdf_streams(bytes: &[u8], mut budget: u64) -> Result<(), String> {
    for (i, token) in bytes.windows(6).enumerate() {
        if token != b"stream" {
            continue;
        }
        let data = &bytes[i + 6..];
        let Some(data) = data
            .strip_prefix(b"\r\n")
            .or_else(|| data.strip_prefix(b"\n"))
            .or_else(|| data.strip_prefix(b"\r"))
        else {
            continue;
        };
        let [a, b, ..] = *data else { continue };
        if a & 15 != 8 || !u16::from_be_bytes([a, b]).is_multiple_of(31) {
            continue;
        }
        let mut decoder = flate2::read::ZlibDecoder::new(data).take(budget + 1);
        let size =
            std::io::copy(&mut decoder, &mut std::io::sink()).map_err(|_| "Damaged PDF stream.")?;
        budget = budget
            .checked_sub(size)
            .ok_or("PDF expands beyond the 256 MB preview limit.")?;
    }
    Ok(())
}

pub fn read_document(path: &Path) -> Result<Document, String> {
    let pdf = is_pdf_path(path);
    if pdf && (!cfg!(target_os = "macos") || super::remote::is_remote(path)) {
        return Ok(Document::Unsupported(
            "PDF preview needs a local file on a Mac.".into(),
        ));
    }
    if super::remote::is_remote(path) {
        let bytes = read_remote_bytes(path)?;
        if is_video_path(path) {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Modified {
                mtime_ms: Option<u64>,
            }
            let stats: Vec<Modified> =
                super::remote::command("stat_files", serde_json::json!({"paths":[path]}))?;
            let modified = stats
                .first()
                .and_then(|info| info.mtime_ms)
                .and_then(|millis| {
                    UNIX_EPOCH.checked_add(std::time::Duration::from_millis(millis))
                });
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("video");
            let temporary = std::env::temp_dir().join(format!(
                "monocode-video-{}-{stamp}.{extension}",
                std::process::id()
            ));
            let mut options = std::fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options
                .open(&temporary)
                .map_err(|error| error.to_string())?;
            let source = std::sync::Arc::new(TemporaryMedia { path: temporary });
            file.write_all(&bytes).map_err(|error| error.to_string())?;
            return Ok(Document::Video {
                size: bytes.len() as u64,
                modified,
                source: Some(source),
            });
        }
        return document_from_bytes(path, bytes, 1024 * 1024);
    }
    let path = expand_home(path);
    #[cfg(target_os = "macos")]
    let (file, version) = if pdf {
        use std::os::unix::fs::OpenOptionsExt;
        let (real, version) = pdf_metadata(&path)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
            .open(real)
            .map_err(|e| e.to_string())?;
        (file, Some(version))
    } else {
        (open_regular(&path)?, None)
    };
    #[cfg(not(target_os = "macos"))]
    let file = open_regular(&path)?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if let Some(version) = version {
        if PdfVersion::checked(&meta)? != version {
            return Err("PDF changed while opening. Retry the preview.".into());
        }
    }
    if is_video_path(&path) {
        return Ok(Document::Video {
            size: meta.len(),
            modified: meta.modified().ok(),
            source: None,
        });
    }
    if meta.len() > MAX_PREVIEW_BYTES {
        return Ok(Document::Unsupported(
            "File is too large to preview (maximum 32 MB).".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PREVIEW_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PREVIEW_BYTES {
        return Ok(Document::Unsupported(
            "File is too large to preview (maximum 32 MB).".into(),
        ));
    }
    #[cfg(target_os = "macos")]
    if let Some(version) = version {
        if pdf_version(&path)? != version {
            return Err("PDF changed while opening. Retry the preview.".into());
        }
        if !bytes.starts_with(b"%PDF-") {
            return Ok(Document::Unsupported("This file is not a PDF.".into()));
        }
        if !bytes.trim_ascii_end().ends_with(b"%%EOF") {
            return Ok(Document::Unsupported(
                "This PDF is incomplete or damaged.".into(),
            ));
        }
        check_pdf_streams(&bytes, 256 * 1024 * 1024)?;
        return Ok(Document::Pdf { bytes, version });
    }
    document_from_bytes(&path, bytes, MAX_TEXT_BYTES)
}

fn read_remote_bytes(path: &Path) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let encoded: String =
        super::remote::command("read_binary_file", serde_json::json!({"path":path}))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("Invalid remote file content: {error}"))?;
    if bytes.len() > 10 * 1024 * 1024 {
        return Err("File is too large to preview (maximum 10 MB).".into());
    }
    Ok(bytes)
}

fn document_from_bytes(
    path: &Path,
    bytes: Vec<u8>,
    max_text_bytes: usize,
) -> Result<Document, String> {
    let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if bytes.starts_with(b"\x00\x00\x01\x00") {
        Some("ico")
    } else if bytes.get(4..8) == Some(b"ftyp")
        && matches!(bytes.get(8..12), Some(b"avif" | b"avis"))
    {
        Some("avif")
    } else if bytes.starts_with(b"BM") {
        Some("bmp")
    } else {
        None
    };
    if let Some(format) = format {
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
            .unwrap_or((0, 0));
        if (width == 0 || height == 0) && format != "avif" {
            return Ok(Document::Unsupported("Not a readable image.".into()));
        }
        return Ok(Document::Image {
            original_size: bytes.len(),
            bytes,
            format,
            width,
            height,
        });
    }
    if path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico"
            )
        })
    {
        return Ok(Document::Unsupported("Not a readable image.".into()));
    }
    if bytes.len() > max_text_bytes {
        return Ok(Document::Unsupported(format!(
            "File is too large to edit (maximum {} MB).",
            max_text_bytes / 1024 / 1024
        )));
    }
    if bytes.contains(&0) {
        return Ok(Document::Unsupported(
            "Binary files cannot be edited.".into(),
        ));
    }
    let bom = bytes.starts_with(b"\xef\xbb\xbf");
    let Ok(raw) = std::str::from_utf8(if bom { &bytes[3..] } else { &bytes }) else {
        return Ok(Document::Unsupported("This file is not UTF-8 text.".into()));
    };
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    if text.lines().any(|line| line.len() > MAX_LINE_BYTES) {
        return Ok(Document::Unsupported(
            "This file contains lines too long to edit (maximum 16 KB per line).".into(),
        ));
    }
    let crlf = raw.contains("\r\n");
    Ok(Document::Text(TextDocument {
        text,
        crlf,
        cr: !crlf && raw.contains('\r'),
        bom,
        disk: bytes,
    }))
}

pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4"
                    | "m4v"
                    | "mov"
                    | "webm"
                    | "ogv"
                    | "avi"
                    | "mkv"
                    | "mpg"
                    | "mpeg"
                    | "3gp"
                    | "3g2"
            )
        })
}

impl TextDocument {
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = if self.bom {
            vec![0xef, 0xbb, 0xbf]
        } else {
            Vec::new()
        };
        if self.crlf {
            out.extend_from_slice(text.replace('\n', "\r\n").as_bytes());
        } else if self.cr {
            out.extend_from_slice(text.replace('\n', "\r").as_bytes());
        } else {
            out.extend_from_slice(text.as_bytes());
        }
        out
    }
}

/// Preserve permissions and symlinks, and refuse to overwrite a changed file.
pub fn save_document(path: &Path, document: &TextDocument, text: &str) -> Result<Vec<u8>, String> {
    if is_pdf_path(path) {
        return Err("PDFs are view only.".into());
    }
    if text.len() > MAX_TEXT_BYTES || text.split('\n').any(|line| line.len() > MAX_LINE_BYTES) {
        return Err("Text exceeds the editor size limit.".into());
    }
    if super::remote::is_remote(path) {
        if read_remote_bytes(path)? != document.disk {
            return Err("The file changed on disk. Reload it before saving your edits.".into());
        }
        let bytes = document.encode(text);
        let content = std::str::from_utf8(&bytes).map_err(|_| "File is not valid UTF-8.")?;
        super::remote::command::<()>(
            "write_text_file",
            serde_json::json!({"path":path,"content":content}),
        )?;
        return Ok(bytes);
    }
    let destination = std::fs::canonicalize(expand_home(path)).map_err(|e| e.to_string())?;
    if !matches_disk(&destination, &document.disk)? {
        return Err("The file changed on disk. Reload it before saving your edits.".into());
    }
    let parent = destination.parent().ok_or("File has no parent directory")?;
    let name = destination
        .file_name()
        .ok_or("Invalid file name")?
        .to_string_lossy();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(
        ".{name}.monocode-{}-{stamp}.tmp",
        std::process::id()
    ));
    let bytes = document.encode(text);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        let permissions = std::fs::metadata(&destination)
            .map_err(|e| e.to_string())?
            .permissions();
        std::fs::set_permissions(&temporary, permissions).map_err(|e| e.to_string())?;
        // Check again after writing, so an edit during the save is also caught.
        if !matches_disk(&destination, &document.disk)? {
            return Err("The file changed on disk. Reload it before saving your edits.".into());
        }
        drop(file);
        std::fs::rename(&temporary, &destination).map_err(|e| e.to_string())?;
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn matches_disk(path: &Path, expected: &[u8]) -> Result<bool, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut bytes = Vec::with_capacity(expected.len());
    file.take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes == expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pdf_never_falls_through_to_text_or_remote_reads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.PdF");
        std::fs::write(&path, "plain text").unwrap();
        assert!(matches!(
            read_document(&path).unwrap(),
            Document::Unsupported(_)
        ));
        assert!(
            matches!(read_document(Path::new("remote://host/file.pdf")).unwrap(), Document::Unsupported(message) if message.contains("local"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pdf_checks_links_size_and_save() {
        let mut stream = b"stream\r\n".to_vec();
        flate2::read::ZlibEncoder::new(&[0; 4096][..], flate2::Compression::fast())
            .read_to_end(&mut stream)
            .unwrap();
        assert!(check_pdf_streams(&stream, 4096).is_ok());
        assert!(check_pdf_streams(&stream, 4095).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.pdf");
        let protected = dir.path().join("com.monocode.fixture");
        std::os::unix::fs::symlink(&protected, &path).unwrap();
        assert!(read_document(&path).unwrap_err().contains("belongs"));
        std::fs::remove_file(&path).unwrap();
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_PREVIEW_BYTES + 1)
            .unwrap();
        assert!(
            matches!(read_document(&path).unwrap(), Document::Unsupported(s) if s.contains("32 MB"))
        );
        std::fs::write(&path, "plain").unwrap();
        let Document::Text(doc) =
            document_from_bytes(Path::new("test.txt"), b"plain".to_vec(), MAX_TEXT_BYTES).unwrap()
        else {
            panic!()
        };
        assert!(save_document(&path, &doc, "changed").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"plain");
    }

    #[test]
    fn remote_links_resolve_inside_the_host_and_text_keeps_host_limits() {
        let cwd = Path::new("remote://linux/home/code");
        assert_eq!(
            resolve_path(Path::new("../file.rs"), cwd),
            Path::new("remote://linux/home/file.rs")
        );
        assert_eq!(
            resolve_path(Path::new("/etc/file.rs"), cwd),
            Path::new("remote://linux/etc/file.rs")
        );
        assert_eq!(
            resolve_path(Path::new("remote://other/code/file.rs"), cwd),
            Path::new("remote://other/code/file.rs")
        );
        assert!(matches!(
            document_from_bytes(cwd, vec![b'a'; 1024 * 1024 + 1], 1024 * 1024).unwrap(),
            Document::Unsupported(_)
        ));
        let Document::Text(document) = document_from_bytes(
            Path::new("remote://linux/home/code/a.txt"),
            b"\xef\xbb\xbfa\r\n".to_vec(),
            1024 * 1024,
        )
        .unwrap() else {
            panic!("expected text")
        };
        assert_eq!(document.encode("changed\n"), b"\xef\xbb\xbfchanged\r\n");
    }
    #[test]
    fn atomic_saves_preserve_crlf_bom_permissions_and_reject_external_changes() {
        let root = std::env::temp_dir().join(format!("monocode-document-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.rs");
        std::fs::write(&path, b"\xef\xbb\xbffn main() {}\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let Document::Text(mut doc) = read_document(&path).unwrap() else {
            panic!()
        };
        assert_eq!(doc.text, "fn main() {}\n");
        doc.disk = save_document(&path, &doc, "// 🙂\n").unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            "\u{feff}// 🙂\r\n".as_bytes()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o755
            );
        }
        std::fs::write(&path, "external").unwrap();
        assert!(save_document(&path, &doc, "draft")
            .unwrap_err()
            .contains("changed on disk"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "external");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn editor_saves_keep_each_line_ending_convention() {
        let path =
            std::env::temp_dir().join(format!("monocode-line-endings-{}.txt", std::process::id()));
        for eol in ["\n", "\r\n", "\r"] {
            std::fs::write(&path, format!("first{eol}second{eol}")).unwrap();
            let Document::Text(doc) = read_document(&path).unwrap() else {
                panic!("text document")
            };
            assert_eq!(doc.text, "first\nsecond\n");
            save_document(&path, &doc, "🙂\nchanged\n").unwrap();
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                format!("🙂{eol}changed{eol}")
            );
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn binary_invalid_utf8_and_long_lines_are_explicit() {
        let path =
            std::env::temp_dir().join(format!("monocode-document-types-{}", std::process::id()));
        for bytes in [
            vec![0],
            vec![0xff],
            vec![b'x'; MAX_LINE_BYTES + 1],
            vec![b'x'; MAX_TEXT_BYTES + 1],
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(matches!(
                read_document(&path).unwrap(),
                Document::Unsupported(_)
            ));
        }
        std::fs::write(&path, b"").unwrap();
        assert!(matches!(read_document(&path).unwrap(), Document::Text(_)));
        std::fs::remove_file(path).unwrap();
    }
}
