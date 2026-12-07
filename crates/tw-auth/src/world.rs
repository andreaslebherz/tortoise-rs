/*!
 * @brief World-socket authentication: the proof a client sends in CMSG_AUTH_SESSION.
 */

use sha1::{Digest, Sha1};

/**
 * @brief SHA1(account, 0u32, client seed, server seed, session key) as `WorldSocket::HandleAuthSession`
 * computes it; `key` is the session key in its minimal little-endian bytes.
 */
pub fn session_digest(account: &str, client_seed: u32, server_seed: u32, key: &[u8]) -> [u8; 20] {
    Sha1::new()
        .chain_update(account.as_bytes())
        .chain_update(0u32.to_le_bytes())
        .chain_update(client_seed.to_le_bytes())
        .chain_update(server_seed.to_le_bytes())
        .chain_update(key)
        .finalize()
        .into()
}
