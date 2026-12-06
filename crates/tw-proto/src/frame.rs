/*!
 * @brief Packet framing on the world socket.
 *
 * Client to server: size (u16 big-endian, counts the 4-byte opcode) then opcode (u32 little-endian).
 * Server to client: size (u16 big-endian, counts the 2-byte opcode) then opcode (u16 little-endian).
 * After authentication the headers are encrypted with `HeaderCrypt`; bodies never are.
 */

use std::io::{self, Read, Write};

use crate::crypt::{CLIENT_HEADER, HeaderCrypt, SERVER_HEADER};

/** @brief One world packet: opcode and body. */
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub opcode: u16,
    pub body: Vec<u8>,
}

impl Packet {
    /** @brief Packet with the given opcode and body. */
    pub fn new(opcode: u16, body: Vec<u8>) -> Self {
        Self { opcode, body }
    }
}

/** @brief Which end of the connection this side is. */
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Server,
    Client,
}

/** @brief Framed packet stream with optional header encryption. */
pub struct Framer<S> {
    stream: S,
    role: Role,
    crypt: Option<HeaderCrypt>,
}

impl<S: Read + Write> Framer<S> {
    /** @brief Unencrypted framer; call `start_encryption` after the auth handshake. */
    pub fn new(stream: S, role: Role) -> Self {
        Self {
            stream,
            role,
            crypt: None,
        }
    }

    /** @brief Turns header encryption on with the session key bytes. */
    pub fn start_encryption(&mut self, key: &[u8]) {
        self.crypt = Some(HeaderCrypt::new(key));
    }

    /** @brief The underlying stream. */
    pub fn get_ref(&self) -> &S {
        &self.stream
    }

    /** @brief Writes one packet in this side's header format. */
    pub fn send(&mut self, packet: &Packet) -> io::Result<()> {
        let mut out = Vec::with_capacity(packet.body.len() + 6);
        let header_len = match self.role {
            Role::Client => {
                out.extend_from_slice(&((packet.body.len() + 4) as u16).to_be_bytes());
                out.extend_from_slice(&u32::from(packet.opcode).to_le_bytes());
                CLIENT_HEADER
            }
            Role::Server => {
                out.extend_from_slice(&((packet.body.len() + 2) as u16).to_be_bytes());
                out.extend_from_slice(&packet.opcode.to_le_bytes());
                SERVER_HEADER
            }
        };
        if let Some(crypt) = &mut self.crypt {
            crypt.encrypt(&mut out[..header_len]);
        }
        out.extend_from_slice(&packet.body);
        self.stream.write_all(&out)
    }

    /** @brief Reads one packet in the other side's header format. */
    pub fn recv(&mut self) -> io::Result<Packet> {
        let header_len = match self.role {
            Role::Server => CLIENT_HEADER,
            Role::Client => SERVER_HEADER,
        };
        let mut header = [0u8; CLIENT_HEADER];
        self.stream.read_exact(&mut header[..header_len])?;
        if let Some(crypt) = &mut self.crypt {
            crypt.decrypt(&mut header[..header_len]);
        }
        let size = u16::from_be_bytes([header[0], header[1]]) as usize;
        let opcode = u16::from_le_bytes([header[2], header[3]]);
        let opcode_len = header_len - 2;
        if size < opcode_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("packet size {size} below header"),
            ));
        }
        let mut body = vec![0u8; size - opcode_len];
        self.stream.read_exact(&mut body)?;
        Ok(Packet { opcode, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /** @brief In-memory duplex: writes go to `out`, reads come from `input`. */
    struct Pipe {
        input: Cursor<Vec<u8>>,
        out: Vec<u8>,
    }

    impl Read for Pipe {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.out.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    /** @brief Encrypted packets from a client are read back by a server and the other way round. */
    fn client_server_roundtrip() {
        let key = [3u8; 40];
        let packets = vec![
            Packet::new(0x1ED, vec![1, 2, 3]),
            Packet::new(0x095, vec![]),
            Packet::new(0x0B5, vec![9; 300]),
        ];

        let mut client = Framer::new(
            Pipe {
                input: Cursor::new(vec![]),
                out: vec![],
            },
            Role::Client,
        );
        client.start_encryption(&key);
        for p in &packets {
            client.send(p).expect("send");
        }
        let mut server = Framer::new(
            Pipe {
                input: Cursor::new(client.stream.out.clone()),
                out: vec![],
            },
            Role::Server,
        );
        server.start_encryption(&key);
        for p in &packets {
            assert_eq!(&server.recv().expect("recv"), p);
            server.send(p).expect("send back");
        }
        let mut client = Framer::new(
            Pipe {
                input: Cursor::new(server.stream.out.clone()),
                out: vec![],
            },
            Role::Client,
        );
        client.start_encryption(&key);
        for p in &packets {
            assert_eq!(&client.recv().expect("recv"), p);
        }
    }
}
