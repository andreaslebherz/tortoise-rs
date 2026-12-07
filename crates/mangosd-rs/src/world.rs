/*!
 * @brief The world loop: a fixed 50 ms tick. Each tick takes in what the sockets delivered, runs every
 * session's packets in account order, then sends what the handlers queued, again in account order
 * (kernel phase 1 "input", see docs/kernel-design.md). Arrival order between accounts never matters.
 */

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use tw_db::mysql::{Pool, params};
use tw_kernel::fields::Fields;
use tw_proto::opcodes as op;
use tw_proto::update::MovementInfo;
use tw_proto::{Packet, Reader, Writer};
use tw_world::char_enum::{self, WorldEnumData};
use tw_world::login;
use tw_world::player::{self, PlayerData};

use crate::net::{AUTH_OK, Event, Outlet};

/** @brief Length of one world tick. */
pub const TICK: Duration = Duration::from_millis(50);

/** @brief The character a session plays. */
struct InWorld {
    guid: u64,
    name: String,
    race: u8,
    gender: u8,
    class: u8,
    #[allow(dead_code)] // read by visibility and saving, which come next
    fields: Fields,
    movement: MovementInfo,
}

/** @brief One authenticated client. */
struct Session {
    connection: u64,
    outlet: Outlet,
    inbox: Vec<Packet>,
    outbox: Vec<Packet>,
    player: Option<InWorld>,
}

/** @brief World state and the data the handlers need. */
pub struct World {
    chars: Pool,
    enum_data: WorldEnumData,
    player_data: PlayerData,
    motd: String,
    started: Instant,
    sessions: BTreeMap<u32, Session>,
    /** @brief Opcodes without a handler yet, reported once each. */
    unhandled: std::collections::BTreeSet<u16>,
}

impl World {
    /** @brief World with the character database and the static data for the character list. */
    pub fn new(
        chars: Pool,
        enum_data: WorldEnumData,
        player_data: PlayerData,
        motd: String,
    ) -> Self {
        Self {
            chars,
            enum_data,
            player_data,
            motd,
            started: Instant::now(),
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
                            player: None,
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
                let replies = self.handle(account, &packet);
                // The session can be gone if the handler replaced it; replies then have nowhere to go.
                if let Some(session) = self.sessions.get_mut(&account) {
                    session.outbox.extend(replies);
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

    /** @brief Runs one packet's handler; returns the replies. */
    fn handle(&mut self, account: u32, packet: &Packet) -> Vec<Packet> {
        let in_world = self
            .sessions
            .get(&account)
            .is_some_and(|s| s.player.is_some());
        match packet.opcode {
            op::CMSG_CHAR_ENUM if !in_world => match char_enum::load_rows(&self.chars, account) {
                Ok(rows) => vec![char_enum::build(&rows, &self.enum_data)],
                Err(e) => {
                    eprintln!("mangosd-rs: character list of account {account}: {e}");
                    Vec::new()
                }
            },
            op::CMSG_PLAYER_LOGIN if !in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.enter_world(account, guid).unwrap_or_else(|e| {
                    eprintln!("mangosd-rs: account {account} cannot enter with {guid:#x}: {e}");
                    Vec::new()
                })
            }
            op::CMSG_NAME_QUERY => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.name_query(guid).into_iter().collect()
            }
            op::CMSG_QUERY_TIME => {
                let mut w = Writer::new();
                w.u32(unix_now() as u32);
                vec![Packet::new(op::SMSG_QUERY_TIME_RESPONSE, w.into_bytes())]
            }
            op::CMSG_LOGOUT_REQUEST if in_world => {
                // Solo server: always the instant logout C++ grants in inns and cities.
                if let Some(s) = self.sessions.get_mut(&account) {
                    s.player = None;
                }
                login::instant_logout().into()
            }
            opcode if in_world && is_movement(opcode) => {
                if let Ok(info) = MovementInfo::read(&mut Reader::new(&packet.body))
                    && let Some(p) = self
                        .sessions
                        .get_mut(&account)
                        .and_then(|s| s.player.as_mut())
                {
                    p.movement = info;
                }
                Vec::new()
            }
            opcode => {
                if self.unhandled.insert(opcode) {
                    eprintln!("mangosd-rs: no handler for {} yet", op::name(opcode));
                }
                Vec::new()
            }
        }
    }

    /** @brief `HandlePlayerLogin` as far as M4 goes: the login packets, then the player's own create block. */
    fn enter_world(&mut self, account: u32, guid: u64) -> Result<Vec<Packet>, String> {
        let err = |e: tw_db::mysql::Error| e.to_string();
        let low = guid as u32;
        let owned = char_enum::load_rows(&self.chars, account)
            .map_err(err)?
            .into_iter()
            .find(|r| r.guid == low)
            .ok_or("not a character of this account")?;
        let row = login::load_login_row(&self.chars, low)
            .map_err(err)?
            .ok_or("no position")?;
        let player_row = player::load_row(&self.chars, low)
            .map_err(err)?
            .ok_or("no character row")?;
        let fields = player::build_fields(&player_row, &self.player_data);
        let mut out = vec![login::verify_world(&row), login::account_data_times()];
        out.extend(login::motd(&self.motd));
        out.extend([
            login::rest_start(),
            login::bind_point(&row),
            login::tutorial_flags(&login::load_tutorials(&self.chars, account).map_err(err)?),
            login::initial_spells(&login::load_spells(&self.chars, low).map_err(err)?),
            login::action_buttons(&login::load_actions(&self.chars, low).map_err(err)?),
            login::time_speed(unix_now()),
        ]);
        let pos = [row.pos[0], row.pos[1], row.pos[2], row.orientation];
        let ms = self.started.elapsed().as_millis() as u32;
        out.push(player::self_create_packet(guid, &fields, pos, ms));
        let session = self.sessions.get_mut(&account).ok_or("session gone")?;
        session.player = Some(InWorld {
            guid,
            name: owned.name,
            race: owned.race,
            gender: owned.gender,
            class: owned.class,
            fields,
            movement: MovementInfo {
                time: ms,
                pos,
                ..MovementInfo::default()
            },
        });
        Ok(out)
    }

    /** @brief Name of a player: from the world if online, else from the character database. */
    fn name_query(&self, guid: u64) -> Option<Packet> {
        if let Some(p) = self
            .sessions
            .values()
            .filter_map(|s| s.player.as_ref())
            .find(|p| p.guid == guid)
        {
            return Some(login::name_query_response(
                guid, &p.name, p.race, p.gender, p.class,
            ));
        }
        use tw_db::mysql::prelude::Queryable;
        let row: Option<(String, u8, u8, u8)> = self
            .chars
            .get_conn()
            .ok()?
            .exec_first(
                "SELECT name, race, gender, class FROM characters WHERE guid = :guid",
                params! { "guid" => guid as u32 },
            )
            .ok()?;
        row.map(|(name, race, gender, class)| {
            login::name_query_response(guid, &name, race, gender, class)
        })
    }
}

/** @brief Seconds since the Unix epoch. */
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/** @brief Client movement opcodes that carry a plain `MovementInfo` (MSG_MOVE_START_FORWARD .. HEARTBEAT). */
fn is_movement(opcode: u16) -> bool {
    (op::MSG_MOVE_START_FORWARD..=op::MSG_MOVE_SET_PITCH).contains(&opcode)
        || opcode == op::MSG_MOVE_HEARTBEAT
        || opcode == op::MSG_MOVE_FALL_LAND
        || opcode == op::MSG_MOVE_START_SWIM
        || opcode == op::MSG_MOVE_STOP_SWIM
        || opcode == op::MSG_MOVE_SET_FACING
}

/** @brief Closes a connection; its socket thread then reports the disconnect. */
fn close(outlet: &Outlet) {
    if let Ok(framer) = outlet.lock() {
        let _ = framer.get_ref().shutdown(std::net::Shutdown::Both);
    }
}
