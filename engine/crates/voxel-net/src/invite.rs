//! Game invite codes: an IPv4 address + port packed into 10 characters
//! of `A-Z0-9`, shown as `XXXXX-XXXXX`.
//!
//! OWNER: agent A. Contract: `AI/MENUS_MP_PLAN.md`.
#![allow(dead_code)]

use std::net::{Ipv4Addr, SocketAddrV4};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InviteError {
    #[error("an invite code has 10 letters and digits")]
    Length,
    #[error("invite codes only use the letters A-Z and digits 0-9")]
    Character,
    #[error("this invite code is not valid")]
    Checksum,
}

const KEY: [u32; 4] = [0x9E37_79B1, 0x85EB_CA6B, 0xC2B2_AE35, 0x27D4_EB2F];
const MASK24: u32 = 0x00FF_FFFF;
const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const CODE_LEN: usize = 10;

/// SplitMix64-style finaliser.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Keyed round function on a 24-bit half.
fn round(half: u32, key: u32) -> u32 {
    (mix(u64::from(half) << 32 | u64::from(key)) as u32) & MASK24
}

fn feistel(payload: u64, decrypt: bool) -> u64 {
    let mut l = ((payload >> 24) as u32) & MASK24;
    let mut r = (payload as u32) & MASK24;
    for i in 0..4 {
        let key = KEY[if decrypt { 3 - i } else { i }];
        if decrypt {
            // Inverse of (l, r) -> (r, l ^ F(r)).
            let prev_r = l;
            let prev_l = r ^ round(l, key);
            l = prev_l;
            r = prev_r;
        } else {
            let next_r = l ^ round(r, key);
            l = r;
            r = next_r;
        }
    }
    u64::from(l) << 24 | u64::from(r)
}

fn check_of(payload: u64) -> u64 {
    mix(payload ^ 0xA5A5_5A5A_1234_4321) % 12
}

/// `addr` → `"XXXXX-XXXXX"`.
pub fn encode_invite(addr: SocketAddrV4) -> String {
    let payload = u64::from(u32::from(*addr.ip())) << 16 | u64::from(addr.port());
    let mut n = feistel(payload, false) * 12 + check_of(payload);
    let mut digits = [b'0'; CODE_LEN];
    for d in digits.iter_mut().rev() {
        *d = DIGITS[(n % 36) as usize];
        n /= 36;
    }
    let text = std::str::from_utf8(&digits).unwrap_or("0000000000");
    format!("{}-{}", &text[..5], &text[5..])
}

/// Accepts any case, spaces and dashes.
pub fn decode_invite(code: &str) -> Result<SocketAddrV4, InviteError> {
    let clean: Vec<char> = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if clean.len() != CODE_LEN {
        return Err(InviteError::Length);
    }
    let mut n: u64 = 0;
    for c in clean {
        let v = DIGITS
            .iter()
            .position(|&d| char::from(d) == c)
            .ok_or(InviteError::Character)?;
        n = n * 36 + v as u64;
    }
    let (obf, check) = (n / 12, n % 12);
    if obf >= 1 << 48 {
        return Err(InviteError::Checksum);
    }
    let payload = feistel(obf, true);
    if check_of(payload) != check {
        return Err(InviteError::Checksum);
    }
    let ip = Ipv4Addr::from((payload >> 16) as u32);
    Ok(SocketAddrV4::new(ip, (payload & 0xFFFF) as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(a: [u8; 4], p: u16) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::from(a), p)
    }

    #[test]
    fn extremes_round_trip() {
        for a in [addr([0, 0, 0, 0], 0), addr([255, 255, 255, 255], 65535)] {
            let code = encode_invite(a);
            assert_eq!(code.len(), 11);
            assert_eq!(decode_invite(&code), Ok(a));
        }
    }

    #[test]
    fn random_round_trip_and_alphabet() {
        let mut x = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..100_000 {
            x = mix(x);
            let a = addr(((x >> 32) as u32).to_be_bytes(), x as u16);
            let code = encode_invite(a);
            assert!(
                code.chars()
                    .all(|c| c == '-' || c.is_ascii_digit() || c.is_ascii_uppercase())
            );
            assert_eq!(&code[5..6], "-");
            assert_eq!(decode_invite(&code), Ok(a));
        }
    }

    #[test]
    fn lenient_input() {
        let a = addr([203, 0, 113, 7], 43933);
        let code = encode_invite(a);
        let messy = format!(
            "  {} {} ",
            code[..5].to_lowercase(),
            code[6..].to_lowercase()
        );
        assert_eq!(decode_invite(&messy), Ok(a));
        assert_eq!(decode_invite(&code.replace('-', "")), Ok(a));
    }

    #[test]
    fn corruption_mostly_rejected() {
        let a = addr([81, 2, 69, 142], 43933);
        let code: Vec<char> = encode_invite(a).chars().collect();
        let (mut total, mut rejected) = (0, 0);
        for i in (0..code.len()).filter(|&i| code[i] != '-') {
            for &d in DIGITS {
                let c = char::from(d);
                if c == code[i] {
                    continue;
                }
                let mut bad = code.clone();
                bad[i] = c;
                total += 1;
                let bad: String = bad.into_iter().collect();
                if decode_invite(&bad) != Ok(a) && decode_invite(&bad).is_err() {
                    rejected += 1;
                }
            }
        }
        assert!(rejected * 100 >= total * 85, "{rejected}/{total}");
    }

    #[test]
    fn bad_input_errors() {
        assert_eq!(decode_invite("ABC"), Err(InviteError::Length));
        assert_eq!(decode_invite("ABCDE-FGHIJK"), Err(InviteError::Length));
        assert_eq!(decode_invite("ABCD!-FGHIJ"), Err(InviteError::Character));
        assert_eq!(decode_invite("ZZZZZ-ZZZZZ"), Err(InviteError::Checksum));
    }
}
