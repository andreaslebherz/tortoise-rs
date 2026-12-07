/*!
 * @brief The world loop: a fixed 50 ms tick. Each tick takes in what the sockets delivered, runs every
 * session's packets in account order, then sends what the handlers queued, again in account order
 * (kernel phase 1 "input", see docs/kernel-design.md). Arrival order between accounts never matters.
 */

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use tw_db::mysql::Pool;
use tw_proto::opcodes as op;
use tw_proto::{Packet, Writer};
use tw_world::char_enum::{self, WorldEnumData};

use crate::net::{AUTH_OK, Event, Outlet};

/** @brief Length of one world tick. */
pub const TICK: Duration = Duration::from_millis(50);

/** @brief One authenticated client. */
struct Session {
    connection: u64,
    outlet: Outlet,
    inbox: Vec<Packet>,
    outbox: Vec<Packet>,
}

/** @brief World state and the data the handlers need. */
pub struct World {
    chars: Pool,
    enum_data: WorldEnumData,
    sessions: BTreeMap<u32, Session>,
    /** @brief Opcodes without a handler yet, reported once each. */
    unhandled: std::collections::BTreeSet<u16>,
}

impl World {
    /** @brief World with the character database and the static data for the character list. */
    pub fn new(chars: Pool, enum_data: WorldEnumData) -> Self {
        Self {
            chars,
            enum_data,
            sessions: BTreeMap::new(),
            unhandled: Default::default(),
        }
    }

    /** @brief Runs ticks until the socket side goes away. */
    pub fn run(&mut self, events: &Receiver<Event>) {
        let mut next = Instant::now();
        loop {
            if !self.take_events(events) {
                return;
            }
            self.tick();
            next += TICK;
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                // An overlong tick is not caught up with a burst of short ones.
                None => next = now,
            }
        }
    }

    /** @brief Applies everything the sockets reported since the last tick; false when they are gone. */
    fn take_events(&mut self, events: &Receiver<Event>) -> bool {
        loop {
            match events.try_recv() {
                Ok(Event::Connected {
                    account,
                    connection,
                    outlet,
                }) => {
                    // A second login replaces the first, as in C++ (the old socket is closed).
                    if let Some(old) = self.sessions.remove(&account) {
                        close(&old.outlet);
                    }
                    let mut ok = Writer::new();
                    // AUTH_OK, billing time remaining, billing plan flags, billing time rested
                    ok.u8(AUTH_OK).u32(0).u8(0).u32(0);
                    self.sessions.insert(
                        account,
                        Session {
                            connection,
                            outlet,
                            inbox: Vec::new(),
                            outbox: vec![Packet::new(op::SMSG_AUTH_RESPONSE, ok.into_bytes())],
                        },
                    );
                }
                Ok(Event::Packet {
                    account,
                    connection,
                    packet,
                }) => {
                    if let Some(s) = self
                        .sessions
                        .get_mut(&account)
                        .filter(|s| s.connection == connection)
                    {
                        s.inbox.push(packet);
                    }
                }
                Ok(Event::Disconnected {
                    account,
                    connection,
                }) => {
                    if self
                        .sessions
                        .get(&account)
                        .is_some_and(|s| s.connection == connection)
                    {
                        self.sessions.remove(&account);
                    }
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /** @brief One tick: handle every session's packets, then flush, both in account order. */
    fn tick(&mut self) {
        let accounts: Vec<u32> = self.sessions.keys().copied().collect();
        for account in accounts {
            let inbox =
                std::mem::take(&mut self.sessions.get_mut(&account).expect("session").inbox);
            for packet in inbox {
                if let Some(reply) = self.handle(account, &packet) {
                    self.sessions
                        .get_mut(&account)
                        .expect("session")
                        .outbox
                        .push(reply);
                }
            }
        }
        let mut dead = Vec::new();
        for (account, session) in &mut self.sessions {
            if session.outbox.is_empty() {
                continue;
            }
            let mut outlet = session.outlet.lock().expect("outlet");
            if session.outbox.drain(..).any(|p| outlet.send(&p).is_err()) {
                dead.push(*account);
            }
        }
        for account in dead {
            self.sessions.remove(&account);
        }
    }

    /** @brief Runs one packet's handler; returns the reply, if any. */
    fn handle(&mut self, account: u32, packet: &Packet) -> Option<Packet> {
        match packet.opcode {
            op::CMSG_CHAR_ENUM => match char_enum::load_rows(&self.chars, account) {
                Ok(rows) => Some(char_enum::build(&rows, &self.enum_data)),
                Err(e) => {
                    eprintln!("mangosd-rs: character list of account {account}: {e}");
                    None
                }
            },
            opcode => {
                if self.unhandled.insert(opcode) {
                    eprintln!("mangosd-rs: no handler for {} yet", op::name(opcode));
                }
                None
            }
        }
    }
}

/** @brief Closes a connection; its socket thread then reports the disconnect. */
fn close(outlet: &Outlet) {
    if let Ok(framer) = outlet.lock() {
        let _ = framer.get_ref().shutdown(std::net::Shutdown::Both);
    }
}
