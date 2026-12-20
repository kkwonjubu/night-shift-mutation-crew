use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Read};
use std::rc::Rc;
use std::str::FromStr;

use brotli::Decompressor as BrotliDecoder;
use flate2::read::{GzDecoder, ZlibDecoder};
use reqwest::header::{CONTENT_ENCODING, CONTENT_LENGTH, HeaderMap, TRANSFER_ENCODING};
use ruzstd::frame::ReadFrameHeaderError;
use ruzstd::frame_decoder::FrameDecoderError;
use ruzstd::{BlockDecodingStrategy, FrameDecoder};

#[derive(Debug, Clone, Copy)]
pub enum CompressionType {
    Gzip,
    Deflate,
    Brotli,
    Zstd,
}

impl FromStr for CompressionType {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> anyhow::Result<CompressionType> {
        match value {
            // RFC 2616 section 3.5:
            //   For compatibility with previous implementations of HTTP,
            //   applications SHOULD consider "x-gzip" and "x-compress" to be
            //   equivalent to "gzip" and "compress" respectively.
            "gzip" | "x-gzip" => Ok(CompressionType::Gzip),
            "deflate" => Ok(CompressionType::Deflate),
            "br" => Ok(CompressionType::Brotli),
            "zstd" => Ok(CompressionType::Zstd),
            _ => Err(anyhow::anyhow!("unknown compression type")),
        }
    }
}

// See https://github.com/seanmonstar/reqwest/blob/9bd4e90ec3401c2c5bc435c58954f3d52ab53e99/src/async_impl/decoder.rs#L150
pub fn get_compression_type(headers: &HeaderMap) -> Option<CompressionType> {
    let mut compression_type = headers
        .get_all(CONTENT_ENCODING)
        .iter()
        .find_map(|value| value.to_str().ok().and_then(|value| value.parse().ok()));

    if compression_type.is_none() {
        compression_type = headers
            .get_all(TRANSFER_ENCODING)
            .iter()
            .find_map(|value| value.to_str().ok().and_then(|value| value.parse().ok()));
    }

    if compression_type.is_some() {
        if let Some(content_length) = headers.get(CONTENT_LENGTH) {
            if content_length == "0" {
                return None;
            }
        }
    }

    compression_type
}

/// A wrapper that checks whether an error is an I/O error or a decoding error.
///
/// The main purpose of this is to suppress decoding errors that happen because
/// of an empty input. This is behavior we inherited from HTTPie.
///
/// It's load-bearing in the case of HEAD requests, where responses don't have a
/// body but may declare a Content-Encoding.
///
/// We also treat other empty response bodies like this, regardless of the request
/// method. This matches all the user agents I tried (reqwest, requests/HTTPie, curl,
/// wget, Firefox, Chromium) but I don't know if it's prescribed by any RFC.
///
/// As a side benefit we make I/O errors more focused by stripping decoding errors.
///
/// The reader is structured like this:
///
///      OuterReader ───────┐
///   compression codec     ├── [Status]
///     [InnerReader] ──────┘
///    underlying I/O
///
/// The shared Status object is used to communicate.
struct OuterReader<'a> {
    decoder: Box<dyn Read + 'a>,
    status: Option<Rc<Status>>,
}

struct Status {
    has_read_data: Cell<bool>,
    read_error: Cell<Option<io::Error>>,
    error_msg: &'static str,
}

impl Read for OuterReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.decoder.read(buf) {
            Ok(n) => Ok(n),
            Err(err) => {
                let Some(ref status) = self.status else {
                    // No decoder, pass on as is
                    return Err(err);
                };
                match status.read_error.take() {
                    // If an I/O error happened, return that.
                    Some(read_error) => Err(read_error),
                    // If the input was empty, ignore the decoder error.
                    None if !status.has_read_data.get() => Ok(0),
                    // Otherwise, decorate the decoder error with a message.
                    None => Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        DecodeError {
                            msg: status.error_msg,
                            err,
                        },
                    )),
                }
            }
        }
    }
}

struct InnerReader<R: Read> {
    reader: R,
    status: Rc<Status>,
}

impl<R: Read> Read for InnerReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.status.read_error.set(None);
        match self.reader.read(buf) {
            Ok(0) => Ok(0),
            Ok(len) => {
                self.status.has_read_data.set(true);
                Ok(len)
            }
            Err(err) => {
                // Store the real error and return a placeholder.
                // The placeholder is intercepted and replaced by the real error
                // before leaving this module.
                // We store the whole error instead of setting a flag because ruzstd
                // wraps I/O errors in custom errors during frame initialization and
                // decoding, making the original io::Error hard to recover.
                let msg = err.to_string();
                let kind = err.kind();
                self.status.read_error.set(Some(err));
                Err(io::Error::new(kind, msg))
            }
        }
    }
}

#[derive(Debug)]
struct DecodeError {
    msg: &'static str,
    err: io::Error,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.msg)
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.err)
    }
}

pub fn decompress(
    reader: &mut impl Read,
    compression_type: Option<CompressionType>,
) -> impl Read + '_ {
    let Some(compression_type) = compression_type else {
        return OuterReader {
            decoder: Box::new(reader),
            status: None,
        };
    };

    let status = Rc::new(Status {
        has_read_data: Cell::new(false),
        read_error: Cell::new(None),
        error_msg: match compression_type {
            CompressionType::Gzip => "error decoding gzip response body",
            CompressionType::Deflate => "error decoding deflate response body",
            CompressionType::Brotli => "error decoding brotli response body",
            CompressionType::Zstd => "error decoding zstd response body",
        },
    });
    let reader = InnerReader {
        reader,
        status: Rc::clone(&status),
    };
    OuterReader {
        decoder: match compression_type {
            CompressionType::Gzip => Box::new(GzDecoder::new(reader)),
            CompressionType::Deflate => Box::new(ZlibDecoder::new(reader)),
            // 32K is the default buffer size for gzip and deflate
            CompressionType::Brotli => Box::new(BrotliDecoder::new(reader, 32 * 1024)),
            CompressionType::Zstd => Box::new(LazyZstdDecoder::new(reader)),
        },
        status: Some(status),
    }
}

/// A lazy decoder for a stream containing any number of zstd frames.
///
/// ruzstd's high-level streaming decoder reads during construction and stops
/// after one frame. Using [FrameDecoder] directly lets us defer all reads until
/// [Read] and continue through concatenated and skippable frames.
struct LazyZstdDecoder<R: Read> {
    reader: BufReader<R>,
    decoder: FrameDecoder,
    state: ZstdDecoderState,
}

#[derive(Clone, Copy)]
enum ZstdDecoderState {
    NeedFrame,
    Decoding,
    Finished,
}

impl<R: Read> LazyZstdDecoder<R> {
    fn new(reader: R) -> Self {
        Self {
            reader: BufReader::new(reader),
            decoder: FrameDecoder::new(),
            state: ZstdDecoderState::NeedFrame,
        }
    }
}

impl<R: Read> Read for LazyZstdDecoder<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        loop {
            match self.state {
                ZstdDecoderState::NeedFrame => {
                    if self.reader.fill_buf()?.is_empty() {
                        self.state = ZstdDecoderState::Finished;
                        return Ok(0);
                    }

                    match self.decoder.reset(&mut self.reader) {
                        Ok(()) => self.state = ZstdDecoderState::Decoding,
                        Err(FrameDecoderError::ReadFrameHeaderError(
                            ReadFrameHeaderError::SkipFrame { length, .. },
                        )) => {
                            let length = u64::from(length);
                            let copied = {
                                let mut payload = self.reader.by_ref().take(length);
                                io::copy(&mut payload, &mut io::sink())?
                            };
                            if copied != length {
                                return Err(io::Error::new(
                                    io::ErrorKind::UnexpectedEof,
                                    "truncated zstd skippable frame",
                                ));
                            }
                        }
                        Err(err) => return Err(io::Error::other(err)),
                    }
                }
                ZstdDecoderState::Decoding => {
                    while self.decoder.can_collect() < buf.len() && !self.decoder.is_finished() {
                        let additional_bytes = buf.len() - self.decoder.can_collect();
                        self.decoder
                            .decode_blocks(
                                &mut self.reader,
                                BlockDecodingStrategy::UptoBytes(additional_bytes),
                            )
                            .map_err(io::Error::other)?;
                    }

                    let read = self.decoder.read(buf)?;
                    if read != 0 {
                        return Ok(read);
                    }
                    self.state = ZstdDecoderState::NeedFrame;
                }
                ZstdDecoderState::Finished => return Ok(0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn decode_errors_are_prepended_with_custom_message() {
        let uncompressed_data = String::from("Hello world");
        let mut uncompressed_data = uncompressed_data.as_bytes();
        let mut reader = decompress(&mut uncompressed_data, Some(CompressionType::Gzip));
        let mut buffer = Vec::new();
        match reader.read_to_end(&mut buffer) {
            Ok(_) => unreachable!("gzip should fail to decompress an uncompressed data"),
            Err(e) => {
                assert!(
                    e.to_string()
                        .starts_with("error decoding gzip response body")
                )
            }
        }
    }

    #[test]
    fn underlying_read_errors_are_not_modified() {
        struct SadReader;
        impl Read for SadReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("oh no!"))
            }
        }

        let mut sad_reader = SadReader;
        let mut reader = decompress(&mut sad_reader, Some(CompressionType::Gzip));
        let mut buffer = Vec::new();
        match reader.read_to_end(&mut buffer) {
            Ok(_) => unreachable!("SadReader should never be read"),
            Err(e) => {
                assert!(e.to_string().starts_with("oh no!"))
            }
        }
    }

    #[test]
    fn interrupts_are_handled_gracefully() {
        struct InterruptedReader {
            step: u8,
        }
        impl Read for InterruptedReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.step += 1;
                match self.step {
                    1 => Read::read(&mut b"abc".as_slice(), buf),
                    2 => Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted")),
                    3 => Read::read(&mut b"def".as_slice(), buf),
                    _ => Ok(0),
                }
            }
        }

        for compression_type in [
            None,
            Some(CompressionType::Brotli),
            Some(CompressionType::Deflate),
            Some(CompressionType::Gzip),
            Some(CompressionType::Zstd),
        ] {
            let mut base_reader = InterruptedReader { step: 0 };
            let mut reader = decompress(&mut base_reader, compression_type);
            let mut buffer = Vec::with_capacity(16);
            let res = reader.read_to_end(&mut buffer);
            if compression_type.is_none() {
                res.unwrap();
                assert_eq!(buffer, b"abcdef");
            } else {
                res.unwrap_err();
            }
        }
    }

    #[test]
    fn empty_inputs_do_not_cause_errors() {
        for compression_type in [
            None,
            Some(CompressionType::Brotli),
            Some(CompressionType::Deflate),
            Some(CompressionType::Gzip),
            Some(CompressionType::Zstd),
        ] {
            let mut input: &[u8] = b"";
            let mut reader = decompress(&mut input, compression_type);
            let mut buf = Vec::new();
            reader.read_to_end(&mut buf).unwrap();
            assert_eq!(buf, b"");

            // Must accept repeated read attempts after EOF (this happens with --stream)
            for _ in 0..10 {
                reader.read_to_end(&mut buf).unwrap();
                assert_eq!(buf, b"");
            }
        }
    }

    #[test]
    fn zstd_decodes_concatenated_and_skippable_frames() {
        let frame = include_bytes!("../tests/fixtures/responses/hello_world.zst");
        let skipped = b"not compressed";
        let mut input = Vec::new();
        input.extend_from_slice(frame);
        input.extend_from_slice(&0x184d_2a50_u32.to_le_bytes());
        input.extend_from_slice(&(skipped.len() as u32).to_le_bytes());
        input.extend_from_slice(skipped);
        input.extend_from_slice(frame);

        let mut input = input.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        assert_eq!(output, b"Hello world\nHello world\n");

        // Must accept repeated read attempts after the last frame.
        for _ in 0..10 {
            assert_eq!(reader.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn zstd_rejects_truncated_following_frames() {
        let frame = include_bytes!("../tests/fixtures/responses/hello_world.zst");
        let truncated_magic_number = [0x28, 0xb5, 0x2f];

        // The second case includes a complete frame and block header, but only
        // the first byte of the block payload.
        for truncated_frame in [truncated_magic_number.as_slice(), &frame[..10]] {
            let mut input = Vec::from(frame.as_slice());
            input.extend_from_slice(truncated_frame);

            let mut input = input.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
            let mut output = Vec::new();
            let err = reader.read_to_end(&mut output).unwrap_err();

            assert_eq!(output, b"Hello world\n");
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert_eq!(err.to_string(), "error decoding zstd response body");
        }
    }

    #[test]
    fn zstd_rejects_a_truncated_skippable_frame() {
        let frame = include_bytes!("../tests/fixtures/responses/hello_world.zst");
        let mut input = Vec::from(frame.as_slice());
        input.extend_from_slice(&0x184d_2a50_u32.to_le_bytes());
        input.extend_from_slice(&10_u32.to_le_bytes());
        input.extend_from_slice(b"short");

        let mut input = input.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
        let mut output = Vec::new();
        let err = reader.read_to_end(&mut output).unwrap_err();

        assert_eq!(output, b"Hello world\n");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(err.to_string(), "error decoding zstd response body");
    }

    #[test]
    fn read_errors_keep_their_context() {
        #[derive(Debug)]
        struct SpecialErr;
        impl std::fmt::Display for SpecialErr {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{self:?}")
            }
        }
        impl std::error::Error for SpecialErr {}

        struct SadReader;
        impl Read for SadReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::WouldBlock, SpecialErr))
            }
        }

        for compression_type in [
            None,
            Some(CompressionType::Brotli),
            Some(CompressionType::Deflate),
            Some(CompressionType::Gzip),
            Some(CompressionType::Zstd),
        ] {
            let mut input = SadReader;
            let mut reader = decompress(&mut input, compression_type);
            let mut buf = Vec::new();
            let err = reader.read_to_end(&mut buf).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
            err.get_ref().unwrap().downcast_ref::<SpecialErr>().unwrap();
        }
    }

    #[test]
    fn true_decode_errors_are_preserved() {
        for compression_type in [
            CompressionType::Brotli,
            CompressionType::Deflate,
            CompressionType::Gzip,
            CompressionType::Zstd,
        ] {
            let mut input: &[u8] = b"bad";
            let mut reader = decompress(&mut input, Some(compression_type));
            let mut buf = Vec::new();
            let err = reader.read_to_end(&mut buf).unwrap_err();

            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            let decode_err = err
                .get_ref()
                .unwrap()
                .downcast_ref::<DecodeError>()
                .unwrap();
            let real_err = decode_err.source().unwrap();
            let real_err = real_err.downcast_ref::<io::Error>().unwrap();

            // All four decoders make a different choice here...
            // Still the easiest way to check that we're preserving the error
            let expected_kind = match compression_type {
                CompressionType::Gzip => io::ErrorKind::UnexpectedEof,
                CompressionType::Deflate => io::ErrorKind::InvalidInput,
                CompressionType::Brotli => io::ErrorKind::InvalidData,
                CompressionType::Zstd => io::ErrorKind::Other,
            };
            assert_eq!(real_err.kind(), expected_kind);
        }
    }
}

#[cfg(test)]
mod brotli_buffering_ba9541a6 {
    use std::io::Write;

    use super::*;

    fn compress_brotli(data: &[u8]) -> Vec<u8> {
        let mut compressed = Vec::new();
        {
            let mut writer = brotli::CompressorWriter::new(&mut compressed, 4096, 5, 22);
            writer.write_all(data).unwrap();
            writer.flush().unwrap();
        }
        compressed
    }

    fn pseudo_random_bytes(len: usize) -> Vec<u8> {
        let mut state = 0x1234_5678_u32;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn brotli_round_trip_preserves_payloads_ba9541a6() {
        let payloads = vec![
            Vec::new(),
            b"a".to_vec(),
            b"ab".to_vec(),
            b"abc".to_vec(),
            b"Hello, brotli world!\n".to_vec(),
            vec![b'a'; 70_000],
            pseudo_random_bytes(5_000),
        ];

        for payload in payloads {
            let compressed = compress_brotli(&payload);
            let mut input = compressed.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Brotli));
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            assert_eq!(output.len(), payload.len());
            assert_eq!(output, payload);
        }
    }

    #[test]
    fn brotli_reads_large_compressed_bodies_in_32_kib_chunks_ba9541a6() {
        struct RecordingReader {
            data: Vec<u8>,
            pos: usize,
            max_request: usize,
            reads: usize,
        }

        impl Read for RecordingReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.max_request = self.max_request.max(buf.len());
                self.reads += 1;
                let remaining = &self.data[self.pos..];
                let n = remaining.len().min(buf.len());
                buf[..n].copy_from_slice(&remaining[..n]);
                self.pos += n;
                Ok(n)
            }
        }

        let payload = pseudo_random_bytes(48 * 1024);
        let compressed = compress_brotli(&payload);
        assert!(compressed.len() > 32 * 1024);

        let mut source = RecordingReader {
            data: compressed.clone(),
            pos: 0,
            max_request: 0,
            reads: 0,
        };
        {
            let mut reader = decompress(&mut source, Some(CompressionType::Brotli));
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            assert_eq!(output, payload);
        }

        assert!(
            source.max_request >= 32 * 1024,
            "expected the decoder to buffer 32 KiB input reads, but the largest read was {}",
            source.max_request
        );
        let expected_chunks = compressed.len().div_ceil(32 * 1024);
        assert!(
            source.reads <= expected_chunks + 2,
            "expected buffered reads (at most {}), but the source was read {} times",
            expected_chunks + 2,
            source.reads
        );
    }
}

#[cfg(test)]
mod lazy_zstd_read_70bd3349 {
    use super::*;

    fn raw_block_header(len: usize, last: bool) -> [u8; 3] {
        let value = ((len as u32) << 3) | last as u32;
        let bytes = value.to_le_bytes();
        [bytes[0], bytes[1], bytes[2]]
    }

    /// Build a zstd frame of uncompressed (raw) blocks with a 1 KiB window.
    fn zstd_raw_frame(window_log: u8, blocks: &[&[u8]]) -> Vec<u8> {
        let mut frame = Vec::new();
        frame.extend_from_slice(&0xFD2F_B528_u32.to_le_bytes());
        // No single-segment flag, no content size, no checksum, no dictionary.
        frame.push(0);
        // Window descriptor: exponent = window_log - 10, mantissa = 0.
        frame.push((window_log - 10) << 3);
        for (i, block) in blocks.iter().enumerate() {
            frame.extend_from_slice(&raw_block_header(block.len(), i + 1 == blocks.len()));
            frame.extend_from_slice(block);
        }
        frame
    }

    #[test]
    fn small_reads_of_truncated_multiblock_frame_return_available_bytes_70bd3349() {
        let first = vec![0xA5; 1200];
        let second = vec![0x5A; 50];
        let third = vec![0x3C; 10];
        let blocks: [&[u8]; 3] = [&first, &second, &third];
        let mut frame = zstd_raw_frame(10, &blocks);
        // Keep the header and the first two complete blocks, dropping the rest.
        let truncated_len = 6 + (3 + first.len()) + (3 + second.len());
        frame.truncate(truncated_len);

        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));

        // The first block's bytes are already complete in the stream, so small
        // reads must return them instead of failing on the missing later block.
        let mut first_read = [0u8; 100];
        assert_eq!(reader.read(&mut first_read).unwrap(), 100);
        assert_eq!(&first_read[..], &first[..100]);

        let mut second_read = [0u8; 100];
        assert_eq!(reader.read(&mut second_read).unwrap(), 100);
        assert_eq!(&second_read[..], &first[100..200]);

        let mut rest = Vec::new();
        assert!(reader.read_to_end(&mut rest).is_err());
    }

    #[test]
    fn tiny_and_boundary_payloads_decode_70bd3349() {
        for len in [1usize, 1023, 1024, 1025] {
            let payload: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let blocks: Vec<&[u8]> = payload.chunks(1024).collect();
            let frame = zstd_raw_frame(10, &blocks);

            let mut input = frame.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
            let mut output = Vec::new();
            let mut buf = [0u8; 100];
            loop {
                let n = reader.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                output.extend_from_slice(&buf[..n]);
            }

            assert_eq!(output, payload);
            assert_eq!(output.len(), len);
            for _ in 0..3 {
                assert_eq!(reader.read(&mut buf).unwrap(), 0);
            }
        }
    }
}
