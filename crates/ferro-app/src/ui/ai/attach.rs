//! Attachments of an AI Console message: images (PNG, JPEG: attached,
//! pasted, dropped or captured from the viewport) and small text files.
//! Images are scaled to at most [`MAX_EDGE`] pixels and
//! [`MAX_IMAGE_BYTES`] so every vision provider takes them.

use crate::ai::{ImagePart, UserTurn};
use base64::Engine as _;
use eframe::egui::ColorImage;
use image::{DynamicImage, ImageFormat};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Largest file read for attaching, in bytes (20 MB).
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
/// Largest encoded image sent to a provider, in bytes (5 MB, the Anthropic limit).
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// Longest image edge sent to a provider, in pixels.
pub const MAX_EDGE: u32 = 1568;
/// Most characters of a text file sent to the model.
pub const MAX_TEXT_CHARS: usize = 8000;
/// Most attachments on one message.
pub const MAX_ATTACHMENTS: usize = 6;
/// Edge of a thumbnail, in pixels.
pub const THUMB_EDGE: u32 = 160;

/// File extensions attached as text.
pub const TEXT_EXTENSIONS: [&str; 16] = [
    "txt", "md", "csv", "tsv", "json", "xml", "yaml", "yml", "py", "rs", "js", "ts", "html", "css",
    "sql", "log",
];

/// What an attachment holds.
#[derive(Debug, Clone, PartialEq)]
pub enum AttachmentBody {
    /// An encoded image.
    Image {
        /// `image/png` or `image/jpeg`.
        media_type: &'static str,
        /// The encoded file sent to the provider.
        bytes: Vec<u8>,
        /// Width and height of the sent image, in pixels.
        size: [u32; 2],
        /// A small copy for the panel.
        thumb: Arc<ColorImage>,
    },
    /// Text folded into the message (cut at [`MAX_TEXT_CHARS`]).
    Text(String),
}

/// One attachment of a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    /// Unique in this session (texture cache key).
    pub id: u64,
    /// File name shown on the chip.
    pub name: String,
    /// Its content.
    pub body: AttachmentBody,
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The kind of file `bytes` holds, from its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sniffed {
    Png,
    Jpeg,
    /// A known format that cannot be attached (its name).
    Unsupported(&'static str),
    Unknown,
}

/// Recognise an image or document by its magic bytes.
pub fn sniff(bytes: &[u8]) -> Sniffed {
    let starts = |m: &[u8]| bytes.starts_with(m);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Sniffed::Png
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        Sniffed::Jpeg
    } else if starts(b"GIF8") {
        Sniffed::Unsupported("GIF")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Sniffed::Unsupported("WebP")
    } else if starts(b"BM") {
        Sniffed::Unsupported("BMP")
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Sniffed::Unsupported("TIFF")
    } else if starts(b"%PDF") {
        Sniffed::Unsupported("PDF")
    } else if starts(b"PK\x03\x04") {
        Sniffed::Unsupported("Office or zip")
    } else {
        Sniffed::Unknown
    }
}

fn refused(name: &str, what: &str) -> String {
    format!("{name}: {what} files can't be attached. Attach PNG or JPEG images, or text files (txt, md, csv, json, …).")
}

impl Attachment {
    /// Read and prepare the file at `path` (blocking: call off the UI thread).
    pub fn from_path(path: &Path) -> Result<Attachment, String> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        let len = std::fs::metadata(path)
            .map_err(|e| format!("{name}: {e}"))?
            .len();
        if len as usize > MAX_FILE_BYTES {
            return Err(too_big(&name, len as usize));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        Attachment::from_bytes(&name, &bytes)
    }

    /// Prepare `bytes` of the file called `name`: an image is decoded,
    /// scaled and re-encoded when needed; a text file is cut to
    /// [`MAX_TEXT_CHARS`]; anything else is refused with a message.
    pub fn from_bytes(name: &str, bytes: &[u8]) -> Result<Attachment, String> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(too_big(name, bytes.len()));
        }
        let format = match sniff(bytes) {
            Sniffed::Png => ImageFormat::Png,
            Sniffed::Jpeg => ImageFormat::Jpeg,
            Sniffed::Unsupported(what) => return Err(refused(name, what)),
            Sniffed::Unknown => return Attachment::text(name, bytes),
        };
        let img = image::load_from_memory_with_format(bytes, format)
            .map_err(|e| format!("{name}: not a readable image ({e})"))?;
        let keep = (img.width().max(img.height()) <= MAX_EDGE && bytes.len() <= MAX_IMAGE_BYTES)
            .then(|| bytes.to_vec());
        Attachment::image(name, img, format, keep)
    }

    /// An image from the clipboard or a viewport capture, sent as PNG.
    pub fn from_color_image(name: &str, img: &ColorImage) -> Result<Attachment, String> {
        let [w, h] = img.size;
        if w == 0 || h == 0 {
            return Err(format!("{name}: the image is empty"));
        }
        let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        let buf = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
            .ok_or_else(|| format!("{name}: the image has the wrong size"))?;
        Attachment::image(name, DynamicImage::ImageRgba8(buf), ImageFormat::Png, None)
    }

    fn image(
        name: &str,
        img: DynamicImage,
        format: ImageFormat,
        keep: Option<Vec<u8>>,
    ) -> Result<Attachment, String> {
        let img = if img.width().max(img.height()) > MAX_EDGE {
            img.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let (media_type, bytes) = match keep {
            Some(b) => (media(format), b),
            None => {
                let b = encode(&img, format)?;
                if b.len() <= MAX_IMAGE_BYTES || format == ImageFormat::Jpeg {
                    (media(format), b)
                } else {
                    (media(ImageFormat::Jpeg), encode(&img, ImageFormat::Jpeg)?)
                }
            }
        };
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "{name}: still larger than {} MB after scaling",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ));
        }
        let t = if img.width().max(img.height()) > THUMB_EDGE {
            img.thumbnail(THUMB_EDGE, THUMB_EDGE).to_rgba8()
        } else {
            img.to_rgba8()
        };
        let thumb = ColorImage::from_rgba_unmultiplied(
            [t.width() as usize, t.height() as usize],
            t.as_raw(),
        );
        Ok(Attachment {
            id: next_id(),
            name: name.to_string(),
            body: AttachmentBody::Image {
                media_type,
                bytes,
                size: [img.width(), img.height()],
                thumb: Arc::new(thumb),
            },
        })
    }

    fn text(name: &str, bytes: &[u8]) -> Result<Attachment, String> {
        let ext = Path::new(name)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !TEXT_EXTENSIONS.contains(&ext.as_str()) {
            let what = if ext.is_empty() {
                "these".to_string()
            } else {
                format!(".{ext}")
            };
            return Err(refused(name, &what));
        }
        let Ok(s) = std::str::from_utf8(bytes) else {
            return Err(format!("{name}: not UTF-8 text"));
        };
        let total = s.chars().count();
        let mut t: String = s.chars().take(MAX_TEXT_CHARS).collect();
        if total > MAX_TEXT_CHARS {
            t.push_str(&format!(
                "\n…[truncated: the file has {total} characters, sent the first {MAX_TEXT_CHARS}]"
            ));
        }
        Ok(Attachment {
            id: next_id(),
            name: name.to_string(),
            body: AttachmentBody::Text(t),
        })
    }

    /// Whether this is an image.
    pub fn is_image(&self) -> bool {
        matches!(self.body, AttachmentBody::Image { .. })
    }

    /// Size shown on the chip, e.g. `1568 × 980` or `12 KB`.
    pub fn caption(&self) -> String {
        match &self.body {
            AttachmentBody::Image { size, .. } => format!("{} × {}", size[0], size[1]),
            AttachmentBody::Text(t) => format!("{} KB", t.len().div_ceil(1024)),
        }
    }
}

fn too_big(name: &str, len: usize) -> String {
    format!(
        "{name}: {:.1} MB is over the {} MB limit",
        len as f64 / (1024.0 * 1024.0),
        MAX_FILE_BYTES / (1024 * 1024)
    )
}

fn media(f: ImageFormat) -> &'static str {
    if f == ImageFormat::Jpeg {
        "image/jpeg"
    } else {
        "image/png"
    }
}

fn encode(img: &DynamicImage, f: ImageFormat) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    let r = if f == ImageFormat::Jpeg {
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
        DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(enc)
    } else {
        img.write_to(&mut out, ImageFormat::Png)
    };
    r.map_err(|e| format!("could not encode the image: {e}"))?;
    Ok(out.into_inner())
}

/// Add `a` to `list` unless it is full ([`MAX_ATTACHMENTS`]).
pub fn add(list: &mut Vec<Attachment>, a: Attachment) -> Result<(), String> {
    if list.len() >= MAX_ATTACHMENTS {
        return Err(format!(
            "{}: at most {MAX_ATTACHMENTS} attachments per message",
            a.name
        ));
    }
    list.push(a);
    Ok(())
}

/// The message the model reads: `text` with text files appended, images as
/// image parts, and `context` (mentions) last.
pub fn user_turn(text: &str, attachments: &[Attachment], context: Option<&str>) -> UserTurn {
    let mut t = text.to_string();
    let mut images = Vec::new();
    for a in attachments {
        match &a.body {
            AttachmentBody::Image {
                media_type, bytes, ..
            } => images.push(ImagePart {
                media_type: media_type.to_string(),
                data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            }),
            AttachmentBody::Text(s) => t.push_str(&format!(
                "\n\n--- file {} ---\n{s}\n--- end of file ---",
                a.name
            )),
        }
    }
    if let Some(c) = context {
        t.push_str("\n\n");
        t.push_str(c);
    }
    UserTurn { text: t, images }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            w,
            h,
            image::Rgba([10, 200, 30, 255]),
        ));
        encode(&img, ImageFormat::Png).unwrap()
    }

    #[test]
    fn small_png_is_kept_as_is() {
        let bytes = png(40, 20);
        let a = Attachment::from_bytes("a.png", &bytes).unwrap();
        let AttachmentBody::Image {
            media_type,
            bytes: sent,
            size,
            thumb,
        } = &a.body
        else {
            panic!("not an image");
        };
        assert_eq!(*media_type, "image/png");
        assert_eq!(sent, &bytes);
        assert_eq!(*size, [40, 20]);
        assert_eq!(thumb.size, [40, 20]);
        assert_eq!(a.caption(), "40 × 20");
    }

    #[test]
    fn large_images_are_scaled_to_the_edge_limit() {
        let a = Attachment::from_bytes("big.png", &png(MAX_EDGE * 2, 100)).unwrap();
        let AttachmentBody::Image { size, thumb, .. } = &a.body else {
            panic!("not an image");
        };
        assert_eq!(size[0], MAX_EDGE);
        assert!(thumb.size[0] as u32 <= THUMB_EDGE);
        // Exactly at the limit: unchanged.
        let a = Attachment::from_bytes("edge.png", &png(MAX_EDGE, 10)).unwrap();
        let AttachmentBody::Image { size, .. } = &a.body else {
            panic!("not an image");
        };
        assert_eq!(size[0], MAX_EDGE);
    }

    #[test]
    fn unsupported_types_are_refused_with_a_message() {
        let e = Attachment::from_bytes("anim.gif", b"GIF89a....").unwrap_err();
        assert!(e.contains("GIF files can't be attached"), "{e}");
        let e = Attachment::from_bytes("plan.pdf", b"%PDF-1.7").unwrap_err();
        assert!(e.contains("PDF"), "{e}");
        let e = Attachment::from_bytes("model.bin", &[0, 1, 2, 3]).unwrap_err();
        assert!(e.contains(".bin"), "{e}");
        let e = Attachment::from_bytes("broken.png", b"\x89PNG\r\n\x1a\nxx").unwrap_err();
        assert!(e.contains("not a readable image"), "{e}");
        let e = Attachment::from_bytes("x.txt", &[0xff, 0xfe, 0x00]).unwrap_err();
        assert!(e.contains("UTF-8"), "{e}");
        let huge = vec![b'a'; MAX_FILE_BYTES + 1];
        let e = Attachment::from_bytes("huge.txt", &huge).unwrap_err();
        assert!(e.contains("limit"), "{e}");
    }

    #[test]
    fn text_files_are_cut() {
        let a = Attachment::from_bytes("notes.md", "# Hi\nwall".as_bytes()).unwrap();
        assert_eq!(a.body, AttachmentBody::Text("# Hi\nwall".into()));
        assert!(!a.is_image());
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        let a = Attachment::from_bytes("long.csv", long.as_bytes()).unwrap();
        let AttachmentBody::Text(t) = &a.body else {
            panic!("not text");
        };
        assert!(t.contains("truncated"));
        assert!(t.starts_with(&"x".repeat(MAX_TEXT_CHARS)));
    }

    #[test]
    fn captures_become_png() {
        let img = ColorImage::new([3, 2], vec![Color32::from_rgb(1, 2, 3); 6]);
        let a = Attachment::from_color_image("capture.png", &img).unwrap();
        assert!(matches!(
            a.body,
            AttachmentBody::Image {
                media_type: "image/png",
                ..
            }
        ));
        let empty = ColorImage::new([0, 0], vec![]);
        assert!(Attachment::from_color_image("e.png", &empty).is_err());
    }

    #[test]
    fn the_list_is_capped_and_turns_are_built() {
        let mut list = Vec::new();
        for i in 0..MAX_ATTACHMENTS {
            add(
                &mut list,
                Attachment::from_bytes(&format!("{i}.txt"), b"t").unwrap(),
            )
            .unwrap();
        }
        let extra = Attachment::from_bytes("x.txt", b"t").unwrap();
        assert!(add(&mut list, extra).unwrap_err().contains("at most"));
        let img = Attachment::from_bytes("a.png", &png(2, 2)).unwrap();
        let turn = user_turn("hi", &[list[0].clone(), img], Some("Mentioned: x"));
        assert_eq!(turn.images.len(), 1);
        assert_eq!(turn.images[0].media_type, "image/png");
        assert!(turn.text.starts_with("hi\n\n--- file 0.txt ---\nt"));
        assert!(turn.text.ends_with("Mentioned: x"));
    }

    #[test]
    fn sniffing() {
        assert_eq!(sniff(b"RIFF....WEBPVP8 "), Sniffed::Unsupported("WebP"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Sniffed::Jpeg);
        assert_eq!(sniff(b""), Sniffed::Unknown);
    }
}
