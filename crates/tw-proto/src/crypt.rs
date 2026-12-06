/*!
 * @brief Header encryption of the 1.12 world protocol (`AuthCrypt`): a running XOR with the session key.
 *
 * Only headers are encrypted: 6 bytes client to server, 4 bytes server to client. Each direction keeps
 * its own key index and previous byte.
 */

/** @brief Bytes of a client header that are encrypted. */
pub const CLIENT_HEADER: usize = 6;
/** @brief Bytes of a server header that are encrypted. */
pub const SERVER_HEADER: usize = 4;

/** @brief One direction of the header cipher. */
#[derive(Clone)]
struct Stream {
    i: usize,
    j: u8,
}

/** @brief Header cipher keyed with the session key, as the C++ server sets it (`K.AsByteArray()`). */
#[derive(Clone)]
pub struct HeaderCrypt {
    key: Vec<u8>,
    send: Stream,
    recv: Stream,
}

impl HeaderCrypt {
    /** @brief New cipher; an empty key becomes one zero byte, as in C++. */
    pub fn new(key: &[u8]) -> Self {
        let key = if key.is_empty() {
            vec![0]
        } else {
            key.to_vec()
        };
        Self {
            key,
            send: Stream { i: 0, j: 0 },
            recv: Stream { i: 0, j: 0 },
        }
    }

    /** @brief Encrypts a header in place (`EncryptSend`). */
    pub fn encrypt(&mut self, header: &mut [u8]) {
        for byte in header.iter_mut() {
            self.send.i %= self.key.len();
            let x = (*byte ^ self.key[self.send.i]).wrapping_add(self.send.j);
            self.send.i += 1;
            *byte = x;
            self.send.j = x;
        }
    }

    /** @brief Decrypts a header in place (`DecryptRecv`). */
    pub fn decrypt(&mut self, header: &mut [u8]) {
        for byte in header.iter_mut() {
            self.recv.i %= self.key.len();
            let x = byte.wrapping_sub(self.recv.j) ^ self.key[self.recv.i];
            self.recv.i += 1;
            self.recv.j = *byte;
            *byte = x;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief What one side encrypts, the other decrypts, across many headers (the state carries over). */
    fn roundtrip() {
        let key: Vec<u8> = (0..40).map(|i| (i * 37 + 11) as u8).collect();
        let (mut sender, mut receiver) = (HeaderCrypt::new(&key), HeaderCrypt::new(&key));
        for n in 0..500u32 {
            let plain = [(n >> 8) as u8, n as u8, 0xED, 0x01, 0, 0];
            let mut wire = plain;
            sender.encrypt(&mut wire);
            receiver.decrypt(&mut wire);
            assert_eq!(wire, plain);
        }
    }
}
