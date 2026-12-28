//! A `multipart/form-data` body with one file in it, streamed from the
//! disk rather than read into memory: a 16-bit TIFF can be a few
//! hundred megabytes.

use std::io::{Cursor, Read};
use std::path::Path;

/// A form: text fields, then the file.
pub struct Form {
    boundary: String,
    head: Vec<u8>,
}

impl Form {
    /// A form whose parts are split by `boundary`, which must appear in
    /// no field and is best random.
    pub fn new(boundary: impl Into<String>) -> Self {
        Self {
            boundary: boundary.into(),
            head: Vec::new(),
        }
    }

    /// A text field.
    pub fn text(mut self, name: &str, value: &str) -> Self {
        self.head.extend_from_slice(
            format!(
                "--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                self.boundary,
                quoted(name)
            )
            .as_bytes(),
        );
        self
    }

    /// A small file held in memory, as the field `name`, sent as
    /// `file_name`.
    pub fn small_file(mut self, name: &str, file_name: &str, mime: &str, data: &[u8]) -> Self {
        self.head
            .extend_from_slice(file_head(&self.boundary, name, file_name, mime).as_bytes());
        self.head.extend_from_slice(data);
        self.head.extend_from_slice(b"\r\n");
        self
    }

    /// The `Content-Type` header's value.
    pub fn content_type(&self) -> String {
        format!("multipart/form-data; boundary={}", self.boundary)
    }

    /// The body with `len` bytes of `file` as the field `name`, sent as
    /// `file_name`, and the body's whole length.
    pub fn with_file<R: Read>(
        self,
        name: &str,
        file_name: &str,
        mime: &str,
        file: R,
        len: u64,
    ) -> (impl Read + use<R>, u64) {
        let mut head = self.head;
        head.extend_from_slice(file_head(&self.boundary, name, file_name, mime).as_bytes());
        let tail = format!("\r\n--{}--\r\n", self.boundary).into_bytes();
        let total = head.len() as u64 + len + tail.len() as u64;
        (
            Cursor::new(head)
                .chain(file.take(len))
                .chain(Cursor::new(tail)),
            total,
        )
    }
}

/// What comes before a file's bytes in the form.
fn file_head(boundary: &str, name: &str, file_name: &str, mime: &str) -> String {
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\n\
         Content-Type: {mime}\r\n\r\n",
        quoted(name),
        quoted(file_name)
    )
}

/// A name inside the header's quotes: a quote or a line break in it
/// would end the header, so they go as `%22`, `%0D` and `%0A`, as
/// browsers send them.
fn quoted(s: &str) -> String {
    s.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// The MIME type of an export by its extension.
pub fn mime_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("tif" | "tiff") => "image/tiff",
        Some("webp") => "image/webp",
        Some("jxl") => "image/jxl",
        Some("avif") => "image/avif",
        Some("dng") => "image/x-adobe-dng",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_is_the_fields_then_the_file() {
        let form = Form::new("XyZ").text("deviceId", "greycard");
        assert_eq!(form.content_type(), "multipart/form-data; boundary=XyZ");
        let (mut body, len) = form.with_file(
            "assetData",
            "a\"b.jpg",
            "image/jpeg",
            &b"JPEGDATA and more"[..],
            8,
        );
        let mut out = String::new();
        body.read_to_string(&mut out).unwrap();
        assert_eq!(
            out,
            "--XyZ\r\nContent-Disposition: form-data; name=\"deviceId\"\r\n\r\ngreycard\r\n\
             --XyZ\r\nContent-Disposition: form-data; name=\"assetData\"; filename=\"a%22b.jpg\"\r\n\
             Content-Type: image/jpeg\r\n\r\nJPEGDATA\r\n--XyZ--\r\n"
        );
        assert_eq!(len, out.len() as u64);
    }

    #[test]
    fn a_small_file_goes_before_the_large_one() {
        let (mut body, len) = Form::new("B")
            .small_file("sidecarData", "a.xmp", "application/xml", b"<x/>")
            .with_file("assetData", "a.jpg", "image/jpeg", &b"J"[..], 1);
        let mut out = String::new();
        body.read_to_string(&mut out).unwrap();
        assert_eq!(
            out,
            "--B\r\nContent-Disposition: form-data; name=\"sidecarData\"; filename=\"a.xmp\"\r\n\
             Content-Type: application/xml\r\n\r\n<x/>\r\n\
             --B\r\nContent-Disposition: form-data; name=\"assetData\"; filename=\"a.jpg\"\r\n\
             Content-Type: image/jpeg\r\n\r\nJ\r\n--B--\r\n"
        );
        assert_eq!(len, out.len() as u64);
    }

    #[test]
    fn types_by_extension() {
        assert_eq!(mime_of(Path::new("x.JPG")), "image/jpeg");
        assert_eq!(mime_of(Path::new("x.tif")), "image/tiff");
        assert_eq!(mime_of(Path::new("x.webp")), "image/webp");
        assert_eq!(mime_of(Path::new("x")), "application/octet-stream");
    }
}
