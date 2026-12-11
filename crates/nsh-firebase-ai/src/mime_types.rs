pub const IMAGE: &[&str] = &["image/png", "image/jpeg", "image/webp"];

pub const VIDEO: &[&str] = &[
    "video/x-flv",
    "video/quicktime",
    "video/mpeg",
    "video/mpegps",
    "video/mpg",
    "video/mp4",
    "video/webm",
    "video/wmv",
    "video/3gpp",
];

pub const AUDIO: &[&str] = &[
    "audio/aac",
    "audio/flac",
    "audio/mp3",
    "audio/m4a",
    "audio/mpeg",
    "audio/mpga",
    "audio/mp4",
    "audio/opus",
    "audio/pcm",
    "audio/wav",
    "audio/webm",
];

pub const DOCUMENT: &[&str] = &["application/pdf", "text/plain"];

pub fn all() -> impl Iterator<Item = &'static str> {
    [IMAGE, VIDEO, AUDIO, DOCUMENT]
        .into_iter()
        .flatten()
        .copied()
}
