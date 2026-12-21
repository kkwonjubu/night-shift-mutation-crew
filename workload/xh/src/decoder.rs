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

    #[test]
    fn brotli_large_body_arrives_in_large_chunks_ba9541a6() {
        // 64 KiB of deterministic, poorly compressible bytes so the encoded body
        // spans several of the decompressor's internal buffer refills.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let payload: Vec<u8> = (0..64 * 1024)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();

        let mut compressed = Vec::new();
        {
            use std::io::Write;
            let mut writer = brotli::CompressorWriter::new(&mut compressed, 4096, 5, 22);
            writer.write_all(&payload).unwrap();
        }

        let mut decoded = Vec::new();
        let mut chunk_sizes = Vec::new();
        {
            let mut source = compressed.as_slice();
            let mut decoder = decompress(&mut source, Some(CompressionType::Brotli));
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = decoder.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                chunk_sizes.push(n);
                decoded.extend_from_slice(&buf[..n]);
            }
        }

        assert_eq!(decoded, payload);

        // A 64 KiB body is decoded into a 32 KiB buffer, so a caller that hands us
        // a large buffer gets large slices back instead of 4 KiB dribbles.
        assert!(
            chunk_sizes[0] >= 16 * 1024,
            "first read returned only {} bytes: {:?}",
            chunk_sizes[0],
            chunk_sizes
        );
    }

    fn zstd_raw_block_header(size: usize, last: bool) -> [u8; 3] {
        let header = ((size as u32) << 3) | u32::from(last);
        let bytes = header.to_le_bytes();
        [bytes[0], bytes[1], bytes[2]]
    }

    /// Build a zstd frame from raw (uncompressed) blocks using a non-single-segment
    /// header with a 1024-byte window, so the decoder must retain a sliding window
    /// while streaming output.
    fn zstd_raw_frame(window_descriptor: u8, blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut frame = Vec::new();
        frame.extend_from_slice(&0xFD2F_B528_u32.to_le_bytes());
        frame.push(0x00);
        frame.push(window_descriptor);
        for (index, block) in blocks.iter().enumerate() {
            let last = index + 1 == blocks.len();
            frame.extend_from_slice(&zstd_raw_block_header(block.len(), last));
            frame.extend_from_slice(block);
        }
        frame
    }

    fn deterministic_payload(len: usize) -> Vec<u8> {
        (0..len)
            .map(|index| ((index * 37 + 11) % 251) as u8)
            .collect()
    }

    #[test]
    fn zstd_read_full_buffer_returns_exact_payload_70bd3349() {
        let payload = deterministic_payload(257);
        let blocks = vec![
            payload[..1].to_vec(),
            payload[1..8].to_vec(),
            payload[8..72].to_vec(),
            payload[72..].to_vec(),
        ];
        let frame = zstd_raw_frame(0x00, &blocks);
        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
        let mut buf = vec![0xAA; payload.len() + 8];

        let n = reader.read(&mut buf).unwrap();
        assert_eq!(n, payload.len());
        assert_eq!(&buf[..n], payload.as_slice());
        assert_eq!(&buf[n..], &[0xAA; 8]);
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn zstd_chunked_reads_preserve_order_and_counts_70bd3349() {
        let payload = deterministic_payload(193);
        let blocks = vec![
            payload[..31].to_vec(),
            payload[31..96].to_vec(),
            payload[96..150].to_vec(),
            payload[150..].to_vec(),
        ];
        let frame = zstd_raw_frame(0x00, &blocks);

        for chunk_size in [1usize, 7, 64] {
            let mut input = frame.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
            let mut output = Vec::new();
            let mut buf = [0u8; 64];

            loop {
                let n = reader.read(&mut buf[..chunk_size]).unwrap();
                assert!(n <= chunk_size);
                if n == 0 {
                    break;
                }
                assert!(output.len() < payload.len());
                let start = output.len();
                assert_eq!(&buf[..n], &payload[start..start + n]);
                output.extend_from_slice(&buf[..n]);
            }

            assert_eq!(output, payload);
            assert_eq!(reader.read(&mut buf).unwrap(), 0);
        }
    }

    #[test]
    fn zstd_empty_destination_buffer_reads_nothing_70bd3349() {
        let payload = deterministic_payload(80);
        let frame = zstd_raw_frame(0x00, &[payload.clone()]);
        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));

        assert_eq!(reader.read(&mut []).unwrap(), 0);
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        assert_eq!(output, payload);
    }

    #[test]
    fn zstd_empty_and_single_byte_inputs_round_trip_70bd3349() {
        // Empty compressed input is EOF immediately.
        let mut empty_input: &[u8] = b"";
        let mut empty_reader = decompress(&mut empty_input, Some(CompressionType::Zstd));
        assert_eq!(empty_reader.read(&mut [0u8; 8]).unwrap(), 0);

        // One-byte plaintext: both a full-buffer read and single-byte reads.
        let frame = zstd_raw_frame(0x00, &[vec![b'Z']]);

        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
        let mut buf = [0u8; 4];
        assert_eq!(reader.read(&mut buf).unwrap(), 1);
        assert_eq!(buf[0], b'Z');
        assert_eq!(reader.read(&mut buf).unwrap(), 0);

        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));
        let mut byte = [0u8; 1];
        assert_eq!(reader.read(&mut byte).unwrap(), 1);
        assert_eq!(byte[0], b'Z');
        assert_eq!(reader.read(&mut byte).unwrap(), 0);
    }

    #[test]
    fn zstd_valid_prefix_is_returned_before_truncated_later_block_70bd3349() {
        const BLOCK_SIZE: usize = 50;

        // 25 complete raw blocks followed by a truncated 26th block.
        let mut plaintext = Vec::new();
        let mut input = Vec::new();
        input.extend_from_slice(&0xFD2F_B528_u32.to_le_bytes());
        input.push(0x00); // no single-segment flag, no content size or checksum
        input.push(0x00); // 1024-byte window

        for block_index in 0..25 {
            let block: Vec<u8> = (0..BLOCK_SIZE)
                .map(|offset| ((block_index * BLOCK_SIZE + offset) % 251) as u8)
                .collect();
            input.extend_from_slice(&zstd_raw_block_header(BLOCK_SIZE, false));
            input.extend_from_slice(&block);
            plaintext.extend_from_slice(&block);
        }
        // A final raw block header claiming 50 bytes, but only 10 bytes follow.
        input.extend_from_slice(&zstd_raw_block_header(BLOCK_SIZE, true));
        input.extend_from_slice(&[0u8; 10]);

        let mut input = input.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));

        // The requested buffer size is below the 1024-byte window, so the first
        // read must decode enough blocks to cover window + request.
        let mut first = [0u8; 100];
        let n1 = reader.read(&mut first).unwrap();
        assert_eq!(n1, 100);
        assert_eq!(&first[..n1], &plaintext[..100]);

        // The next read must continue at the correct offset and must not pull in
        // the corrupt block yet; valid output precedes the corruption.
        let mut second = [0u8; 100];
        let n2 = reader.read(&mut second).unwrap();
        assert_eq!(n2, 100);
        assert_eq!(&second[..n2], &plaintext[100..200]);
    }
}

#[cfg(test)]
mod brotli_stream_lengths_256baa68 {
    use std::io::{self, Read};

    use brotli::enc::InputPair;
    use brotli::enc::StandardAlloc;

    use super::{CompressionType, decompress};
    use brotli::enc::encode::{
        BrotliEncoderOperation, BrotliEncoderParameter, BrotliEncoderStateStruct,
    };
    use brotli::enc::interface;

    const PLAINTEXT: &[u8] = b"Hello world\n";

    fn nop_cb(
        _data: &mut interface::PredictionModeContextMap<interface::InputReferenceMut>,
        _cmds: &mut [interface::StaticCommand],
        _mb: InputPair,
        _mfv: &mut StandardAlloc,
    ) {
    }

    /// Encode `data` as a valid Brotli stream with a metadata block of
    /// `meta_len` bytes. Metadata is ignored by decoders, but lets a test
    /// produce valid compressed streams across a continuous range of sizes.
    fn encode_with_metadata(meta_len: usize, data: &[u8]) -> Vec<u8> {
        let mut state = BrotliEncoderStateStruct::new(StandardAlloc::default());
        state.set_parameter(BrotliEncoderParameter::BROTLI_PARAM_QUALITY, 5);
        let mut out = vec![0u8; meta_len + 4096];
        let mut out_off = 0usize;
        let mut total_out = Some(0usize);
        let meta = vec![0x5au8; meta_len];
        if !meta.is_empty() {
            let mut avail_in = meta.len();
            let mut in_off = 0usize;
            let mut avail_out = out.len() - out_off;
            assert!(state.compress_stream(
                BrotliEncoderOperation::BROTLI_OPERATION_EMIT_METADATA,
                &mut avail_in,
                &meta,
                &mut in_off,
                &mut avail_out,
                &mut out,
                &mut out_off,
                &mut total_out,
                &mut nop_cb,
            ));
            assert_eq!(avail_in, 0);
        }
        let mut avail_in = data.len();
        let mut in_off = 0usize;
        while !state.is_finished() {
            let mut avail_out = out.len() - out_off;
            if avail_out == 0 {
                out.resize(out.len() * 2, 0);
                avail_out = out.len() - out_off;
            }
            assert!(state.compress_stream(
                BrotliEncoderOperation::BROTLI_OPERATION_FINISH,
                &mut avail_in,
                data,
                &mut in_off,
                &mut avail_out,
                &mut out,
                &mut out_off,
                &mut total_out,
                &mut nop_cb,
            ));
        }
        out.truncate(out_off);
        out
    }

    fn metadata_lengths() -> impl Iterator<Item = usize> {
        // Brotli's encoder emits an invalid stream for a 1-byte metadata block.
        (0..=2048).filter(|&len| len != 1)
    }

    #[test]
    fn decodes_valid_streams_to_exact_plaintext_256baa68() {
        for meta_len in metadata_lengths() {
            let compressed = encode_with_metadata(meta_len, PLAINTEXT);
            let mut input = compressed.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Brotli));
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            assert_eq!(output, PLAINTEXT, "metadata length {meta_len}");
            assert_eq!(reader.read(&mut [0u8; 1]).unwrap(), 0);
        }
    }

    #[test]
    fn rejects_trailing_data_for_streams_of_any_length_256baa68() {
        for meta_len in metadata_lengths() {
            let compressed = encode_with_metadata(meta_len, PLAINTEXT);
            let mut input = compressed.clone();
            input.extend_from_slice(b"trailing bytes");

            let mut input = input.as_slice();
            let mut reader = decompress(&mut input, Some(CompressionType::Brotli));
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            assert_eq!(output, PLAINTEXT, "metadata length {meta_len}");

            let err = reader
                .read(&mut [0u8; 1])
                .expect_err("trailing bytes after a Brotli stream must be rejected");
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert_eq!(err.to_string(), "error decoding brotli response body");
        }
    }
}

#[cfg(test)]
mod zstd_exact_fill_boundary_b92cb122 {
    use std::io::{self, Read};

    use super::{CompressionType, decompress};

    fn raw_block_header(size: usize, last: bool) -> [u8; 3] {
        let header = ((size as u32) << 3) | u32::from(last);
        let bytes = header.to_le_bytes();
        [bytes[0], bytes[1], bytes[2]]
    }

    fn payload(len: usize) -> Vec<u8> {
        (0..len)
            .map(|index| ((index * 37 + 11) % 251) as u8)
            .collect()
    }

    /// Build a zstd frame with a 1024-byte window whose blocks are all marked as
    /// non-final and whose stream simply stops afterwards, i.e. a response body
    /// that was truncated in the middle of a frame.
    fn truncated_frame(blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut frame = Vec::new();
        frame.extend_from_slice(&0xFD2F_B528_u32.to_le_bytes());
        frame.push(0x00); // no single-segment flag, no content size or checksum
        frame.push(0x00); // 1024-byte window
        for block in blocks {
            frame.extend_from_slice(&raw_block_header(block.len(), false));
            frame.extend_from_slice(block);
        }
        frame
    }

    #[test]
    fn read_of_exactly_drainable_bytes_returns_them_before_truncation_b92cb122() {
        // The 1024-byte window keeps the first block as decoding history, so
        // after a 1024-byte block plus a 100-byte block exactly 100 plaintext
        // bytes are drainable: precisely one full requested buffer.
        let plaintext = payload(1124);
        let frame = truncated_frame(&[plaintext[..1024].to_vec(), plaintext[1024..].to_vec()]);

        let mut input = frame.as_slice();
        let mut reader = decompress(&mut input, Some(CompressionType::Zstd));

        // These bytes are already decoded, so the read must hand them to the
        // caller. A decoder that keeps decoding because the drainable count
        // merely equals the buffer length instead reaches for the missing next
        // block first and discards the plaintext it could have delivered.
        let mut buf = [0u8; 100];
        let n = reader
            .read(&mut buf)
            .expect("a read fully covered by decoded bytes must not fail");
        assert_eq!(n, buf.len());
        assert_eq!(buf.as_slice(), &plaintext[..100]);

        // Only the following read runs into the truncated stream.
        let err = reader
            .read(&mut buf)
            .expect_err("the truncated next block must be reported");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(
            err.to_string()
                .starts_with("error decoding zstd response body")
        );
    }
}
