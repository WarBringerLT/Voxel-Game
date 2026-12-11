//! Username rules match the Python server (`is_valid_username`): 4–16 ASCII `[A-Za-z0-9]`.

use std::fmt;
use std::ops::Deref;

use crate::error::UsernameError;

pub const USERNAME_MIN: usize = 4;
pub const USERNAME_MAX: usize = 16;

/// A username that already passed the wire charset and length rules.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Username(String);

impl Username {
    /// Validate and wrap. Prefer this over sending raw strings onto the wire.
    pub fn new(raw: &str) -> Result<Self, UsernameError> {
        validate_username(raw)?;
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Deref for Username {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Username {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Same rule as `server/vxmp_server/protocol.py::is_valid_username`.
pub fn is_valid_username(raw: &str) -> bool {
    validate_username(raw).is_ok()
}

/// Per-byte ASCII check: deliberately not `str::isalnum` (that accepts non-ASCII).
pub fn validate_username(raw: &str) -> Result<(), UsernameError> {
    let len = raw.len();
    if !(USERNAME_MIN..=USERNAME_MAX).contains(&len) {
        return Err(UsernameError::Length {
            len,
            min: USERNAME_MIN,
            max: USERNAME_MAX,
        });
    }
    if !raw.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(UsernameError::Charset);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_bounds_and_charset() {
        assert!(is_valid_username("Abcd"));
        assert!(is_valid_username("ABCDEFGHIJKLMNOP"));
        assert!(is_valid_username("0042"));
        assert!(Username::new("Farmer01").is_ok());
    }

    #[test]
    fn rejects_length_and_charset() {
        assert!(matches!(
            validate_username("abc"),
            Err(UsernameError::Length { len: 3, .. })
        ));
        assert!(matches!(
            validate_username("ABCDEFGHIJKLMNOPQ"),
            Err(UsernameError::Length { len: 17, .. })
        ));
        assert_eq!(validate_username("ab_cd"), Err(UsernameError::Charset));
        assert_eq!(validate_username("ab cd"), Err(UsernameError::Charset));
        assert_eq!(validate_username("abcd\n"), Err(UsernameError::Charset));
        // Non-ASCII letter must fail (str::is_alphanumeric would accept 'é').
        assert_eq!(validate_username("Zoë12"), Err(UsernameError::Charset));
    }
}
