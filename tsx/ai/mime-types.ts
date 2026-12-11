const image = ["image/png", "image/jpeg", "image/webp"];

const video = [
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

const audio = [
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

const document = ["application/pdf", "text/plain"];

export const FirebaseAIMimeTypes = { image, video, audio, document, all: [...image, ...video, ...audio, ...document] };
