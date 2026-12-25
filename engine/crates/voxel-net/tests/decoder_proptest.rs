//! Property / fuzz-style checks: arbitrary bytes must not panic and must not
//! force an allocation larger than MAX_FRAME_LEN.

use voxel_net::{
    MAX_FRAME_LEN, MalformedReply, PREFIX_LEN, PROTO_MAJOR, decode_frame, decode_hello_ack,
    decode_hello_reject, decode_prefix,
};

/// Tiny deterministic LCG so we need no extra crate on the CI path.
struct Lcg(u64);

impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 32) as u32
    }

    fn fill(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(4) {
            let n = self.next_u32().to_le_bytes();
            for (dst, src) in chunk.iter_mut().zip(n.iter()) {
                *dst = *src;
            }
        }
    }
}

#[test]
fn decode_prefix_never_panics_on_arbitrary_12_bytes() {
    let mut rng = Lcg(0xC0FFEE);
    let mut buf = [0u8; PREFIX_LEN];
    for _ in 0..50_000 {
        rng.fill(&mut buf);
        let result = decode_prefix(&buf);
        if let Ok(prefix) = result {
            assert!(prefix.frame_len >= 16);
            assert!(prefix.frame_len <= MAX_FRAME_LEN);
        }
    }
}

#[test]
fn decode_frame_never_panics_on_arbitrary_bodies() {
    let mut rng = Lcg(0xDEAD_BEEF);
    let mut body = vec![0u8; 64];
    for _ in 0..20_000 {
        let len = 16 + (rng.next_u32() as usize % 48);
        body.resize(len, 0);
        rng.fill(&mut body);
        // Claim a matching prefix so decode_frame is exercised.
        let prefix = voxel_net::FramePrefix {
            proto_major: PROTO_MAJOR,
            proto_minor: 0,
            frame_len: len as u32,
        };
        let _ = decode_frame(prefix, &body);
    }
}

#[test]
fn hostile_frame_len_is_rejected_before_body_read() {
    // Simulate what a TCP reader must do: inspect 12 bytes, refuse without
    // allocating 4 GiB when frame_len is u32::MAX.
    let mut prefix = Vec::from(*b"VXMP");
    prefix.extend_from_slice(&PROTO_MAJOR.to_le_bytes());
    prefix.extend_from_slice(&0u16.to_le_bytes());
    prefix.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_prefix(&prefix),
        Err(MalformedReply::FrameLenTooLarge(u32::MAX))
    );
}

#[test]
fn ack_and_reject_decoders_reject_garbage_payloads() {
    let mut rng = Lcg(1);
    for _ in 0..5_000 {
        let mut payload = vec![0u8; (rng.next_u32() % 32) as usize];
        rng.fill(&mut payload);
        let ack_frame = voxel_net::Frame {
            proto_major: PROTO_MAJOR,
            proto_minor: 0,
            opcode: 0x0002,
            flags: 0,
            session_id: 1,
            seq: 1,
            payload: payload.clone(),
        };
        let _ = decode_hello_ack(&ack_frame);

        let reject_frame = voxel_net::Frame {
            opcode: 0x0003,
            session_id: 0,
            seq: 0,
            payload,
            ..ack_frame
        };
        let _ = decode_hello_reject(&reject_frame);
    }
}
