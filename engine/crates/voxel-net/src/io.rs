//! Blocking frame reader for any `Read` (host and guest session threads).

use std::io::{ErrorKind, Read};

use crate::error::MalformedReply;
use crate::frame::{Frame, PREFIX_LEN, decode_frame, decode_prefix};

/// Why reading one frame failed.
#[derive(Debug)]
pub enum ReadFrameError {
    /// Clean EOF before the first byte of a frame.
    Closed,
    /// Read timeout (`TimedOut` / `WouldBlock`).
    TimedOut,
    Malformed(MalformedReply),
    Io(std::io::Error),
}

fn fill<R: Read>(r: &mut R, buf: &mut [u8], at_start: bool) -> Result<(), ReadFrameError> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(if filled == 0 && at_start {
                    ReadFrameError::Closed
                } else {
                    ReadFrameError::Malformed(MalformedReply::Truncated)
                });
            }
            Ok(n) => filled += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                return Err(ReadFrameError::TimedOut);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                ) =>
            {
                return Err(ReadFrameError::Closed);
            }
            Err(e) => return Err(ReadFrameError::Io(e)),
        }
    }
    Ok(())
}

/// Read one complete frame. Never allocates more than `MAX_FRAME_LEN`.
pub fn read_frame<R: Read>(r: &mut R) -> Result<Frame, ReadFrameError> {
    let mut prefix_buf = [0u8; PREFIX_LEN];
    fill(r, &mut prefix_buf, true)?;
    let prefix = decode_prefix(&prefix_buf).map_err(ReadFrameError::Malformed)?;
    let mut body = vec![0u8; prefix.frame_len as usize];
    fill(r, &mut body, false)?;
    decode_frame(prefix, &body).map_err(ReadFrameError::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{PROTO_MAJOR, PROTO_MINOR, encode_frame};

    #[test]
    fn reads_back_to_back_frames_then_closed() {
        let mut data = encode_frame(0x83, &[1, 2], 0, 5, 1, PROTO_MAJOR, PROTO_MINOR).unwrap();
        data.extend(encode_frame(0x81, &[7], 0, 5, 2, PROTO_MAJOR, PROTO_MINOR).unwrap());
        let mut r = &data[..];
        assert_eq!(read_frame(&mut r).unwrap().payload, vec![1, 2]);
        assert_eq!(read_frame(&mut r).unwrap().seq, 2);
        assert!(matches!(read_frame(&mut r), Err(ReadFrameError::Closed)));
    }

    #[test]
    fn truncated_and_garbage_are_errors() {
        let data = encode_frame(0x83, &[1, 2], 0, 5, 1, PROTO_MAJOR, PROTO_MINOR).unwrap();
        let mut r = &data[..data.len() - 1];
        assert!(matches!(
            read_frame(&mut r),
            Err(ReadFrameError::Malformed(_))
        ));
        let mut g: &[u8] = b"GARBAGEGARBAGEGARBAGE";
        assert!(matches!(
            read_frame(&mut g),
            Err(ReadFrameError::Malformed(_))
        ));
    }
}
