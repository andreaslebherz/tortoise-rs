/*!
 * @brief The world loop: a fixed 50 ms tick. Each tick takes in what the sockets delivered, runs every
 * session's packets in account order, then sends what the handlers queued, again in account order
 * (kernel phase 1 "input", see docs/kernel-design.md). Arrival order between accounts never matters.
 */

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use tw_db::mysql::{Pool, params};
use tw_kernel::fields::Fields;
use tw_proto::opcodes as op;
use tw_proto::update::{MovementInfo, UpdateData};
use tw_proto::{Packet, Reader, Writer};
use tw_world::char_enum::{self, WorldEnumData};
use tw_world::chat::{self, BuiltinChannel, Channel, ChatIn};
use tw_world::login;
use tw_world::player::{self, PlayerData};
use tw_world::queries;

use crate::creatures::{Creatures, Fight};
use crate::gameobjects::GameObjects;
use crate::net::{AUTH_OK, Event, Outlet};

/** @brief `ListenRange.Say`, `ListenRange.Yell`, `ListenRange.TextEmote` of this server (yards). */
const LISTEN_RANGE_SAY: f32 = 40.0;
const LISTEN_RANGE_YELL: f32 = 300.0;
const LISTEN_RANGE_TEXTEMOTE: f32 = 40.0;

#[path = "world_combat.rs"]
mod combat;
#[path = "world_loot.rs"]
mod loot;
#[path = "world_death.rs"]
mod death;
#[path = "world_cast.rs"]
mod cast;
#[path = "world_auras.rs"]
mod auras;
#[path = "world_spell.rs"]
mod spell;
#[path = "world_items.rs"]
mod items;
#[path = "world_proc.rs"]
mod proc;
#[path = "world_periodic.rs"]
mod periodic;
#[path = "world_channel.rs"]
mod channel;
#[path = "world_flee.rs"]
mod flee;
#[path = "world_assist.rs"]
mod assist;
#[path = "world_creature_cast.rs"]
pub(crate) mod creature_cast;
pub use assist::AssistConfig;
pub use loot::CorpseDecay;

/** @brief Length of one world tick. */
pub const TICK: Duration = Duration::from_millis(50);

/** @brief A spawn that came into view: index into its kind's spawn list. */
enum Spawned {
    Creature(usize),
    GameObject(usize),
}

/** @brief The character a session plays. */
struct InWorld {
    guid: u64,
    name: String,
    race: u8,
    gender: u8,
    class: u8,
    fields: Fields,
    movement: MovementInfo,
    /** @brief Zone the client last reported (CMSG_ZONEUPDATE); saved with the position. */
    zone: u32,
    map: u32,
    /** @brief Objects the client has been sent create blocks for. */
    visible: BTreeSet<u64>,
    /** @brief Where visibility was last computed; None forces the next update. */
    seen_from: Option<[f32; 3]>,
    /** @brief Quests turned in: some creatures only show after one (`phase_quest_id`). */
    rewarded: BTreeSet<u32>,
    /** @brief Entered the world this tick: others get it as a new object (CREATE_OBJECT2). */
    new_object: bool,
    /** @brief Stat state (weapons, skills, aura totals) for combat formulas. */
    stats: tw_game::stats::PlayerStats,
    combat: combat::PlayerCombat,
    /** @brief Corpse whose loot window is open (`GetLootGuid`). */
    loot_guid: Option<u64>,
    /** @brief Aura state (holders, slots) for runtime casts. */
    auras: tw_game::aura::UnitAuras,
    /** @brief Death, corpse and forced-movement state. */
    death: death::Death,
    /** @brief The spell book (active spells, skills) from the login. */
    book: tw_game::spellbook::SpellBook,
    /** @brief Current cast, cooldowns, global cooldowns. */
    casting: cast::Casting,
    /** @brief Regen tick, health carry, five-second rule. */
    regen: auras::Regen,
    /** @brief Items by slot, as loaded and changed since. */
    inventory: tw_game::inventory::Inventory,
    /** @brief The client's item objects (fields per item). */
    items: items::ItemObjects,
}

/** @brief One authenticated client. */
struct Session {
    connection: u64,
    outlet: Outlet,
    inbox: Vec<Packet>,
    outbox: Vec<Packet>,
    player: Option<InWorld>,
    /** @brief Account tutorial flags, loaded at login, written when one changes. */
    tutorials: [u32; 8],
}

/** @brief The highest item low GUID in the character database. */
fn max_item_guid(chars: &Pool) -> u32 {
    use tw_db::mysql::prelude::Queryable;
    chars
        .get_conn()
        .ok()
        .and_then(|mut c| c.query_first::<Option<u32>, _>("SELECT MAX(guid) FROM item_instance").ok().flatten().flatten())
        .unwrap_or(0)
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
    unhandled: BTreeSet<u16>,
    creatures: Creatures,
    gameobjects: GameObjects,
    items: tw_world::item::ItemData,
    factions: tw_world::reputation::Factions,
    builtin_channels: Vec<BuiltinChannel>,
    game: tw_game::data::GameData,
    quests: std::collections::HashMap<u32, tw_game::quest_log::QuestInfo>,
    /** @brief The world's random numbers (combat rolls). */
    rng: tw_common::rng::MtRand,
    /** @brief Last spline id handed out (SMSG_MONSTER_MOVE). */
    spline_id: u32,
    /** @brief Data directory holding maps, vmaps and mmaps. */
    data_dir: std::path::PathBuf,
    /** @brief Terrain by map id, opened on first use (`None`: the map has no terrain data). */
    terrain: std::collections::HashMap<u32, Option<tw_data::terrain_info::TerrainInfo>>,
    /** @brief Loot tables and drop rates. */
    loot_tables: tw_world::loot::LootTables,
    /** @brief Corpse decay settings. */
    corpse_decay: CorpseDecay,
    world_boss_level_diff: u32,
    combat_rates: CombatRates,
    /** @brief Faction templates for hostility (aggro). */
    faction_templates: std::collections::HashMap<u32, combat::FactionTemplate>,
    /** @brief `Death.Ghost.RunSpeed.World`. */
    ghost_run_speed: f32,
    /** @brief Creature assistance settings. */
    assist: assist::AssistConfig,
    /** @brief Pending `AssistDelayEvent`s. */
    assist_events: Vec<assist::AssistEvent>,
    /** @brief Last corpse low GUID handed out. */
    corpse_counter: u32,
    /** @brief Graveyards by zone. */
    graveyards: tw_world::graveyard::Graveyards,
    /** @brief World database (gossip menus are read on demand). */
    world_db: Pool,
    /** @brief Creatures whose fields changed outside the combat pass (flushed with it). */
    pending_values: BTreeSet<usize>,
    /** @brief Spells on their way to their targets. */
    pending_hits: Vec<spell::PendingHit>,
    /** @brief Proc cooldowns of creatures: (creature index, spell) -> end in unix seconds. */
    creature_proc_cooldowns: std::collections::HashMap<(usize, u32), i64>,
    /** @brief Last `Cast::serial` handed out. */
    cast_serial: u64,
    /** @brief Spell scripts' per-owner memory (`ProcAction::OwnerState`), by owner GUID and script. */
    proc_script_state: std::collections::HashMap<(u64, &'static str), [i64; 4]>,
    /** @brief Proc spells reported once as not runnable yet. */
    proc_reported: BTreeSet<u32>,
    /** @brief Counter behind `Fight::hate_seq`. */
    hate_seq: u64,
    /** @brief Creature spells whose gaps were logged. */
    creature_spell_reported: BTreeSet<u32>,
    /** @brief Creature stats before other units' auras changed them, by spawn index. */
    creature_base: std::collections::HashMap<usize, spell::CreatureBase>,
    /** @brief Last item low GUID handed out (`GenerateItemLowGuid`). */
    next_item_guid: u32,
    /** @brief Chat channels by name. */
    channels: BTreeMap<String, Channel>,
}

/** @brief Everything the world loads at startup. */
pub struct Setup {
    pub chars: Pool,
    pub enum_data: WorldEnumData,
    pub player_data: PlayerData,
    pub motd: String,
    pub creatures: Creatures,
    pub gameobjects: GameObjects,
    pub items: tw_world::item::ItemData,
    pub factions: tw_world::reputation::Factions,
    pub builtin_channels: Vec<BuiltinChannel>,
    pub game: tw_game::data::GameData,
    pub quests: std::collections::HashMap<u32, tw_game::quest_log::QuestInfo>,
    /** @brief Data directory (`DataDir`). */
    pub data_dir: std::path::PathBuf,
    pub loot_tables: tw_world::loot::LootTables,
    pub corpse_decay: CorpseDecay,
    pub graveyards: tw_world::graveyard::Graveyards,
    pub world_db: Pool,
    pub ghost_run_speed: f32,
    pub assist: AssistConfig,
    /** @brief `WorldBossLevelDiff`: world bosses fight as this many levels above their target. */
    pub world_boss_level_diff: u32,
    pub combat_rates: CombatRates,
}

/** @brief Config rates the swing aftermath reads. */
#[derive(Clone, Copy, Debug)]
pub struct CombatRates {
    /** @brief `Rate.Rage.Income`. */
    pub rage_income: f32,
    /** @brief `DurabilityLossChance.Damage` (percent per hit). */
    pub durability_loss_damage: f32,
    /** @brief `SkillGain.Weapon` / `SkillGain.Defense` points per gain. */
    pub skill_gain_weapon: u32,
    pub skill_gain_defense: u32,
    /** @brief `Rate.Health`, `Rate.Mana`, `Rate.Rage.Loss`, `Rate.Energy`. */
    pub health: f32,
    pub mana: f32,
    pub rage_loss: f32,
    pub energy: f32,
}

impl World {
    /** @brief A world with no sessions yet. */
    pub fn new(setup: Setup) -> Self {
        let next_item_guid = max_item_guid(&setup.chars);
        Self {
            chars: setup.chars,
            enum_data: setup.enum_data,
            player_data: setup.player_data,
            motd: setup.motd,
            started: Instant::now(),
            sessions: BTreeMap::new(),
            unhandled: Default::default(),
            creatures: setup.creatures,
            gameobjects: setup.gameobjects,
            items: setup.items,
            factions: setup.factions,
            game: setup.game,
            quests: setup.quests,
            rng: tw_common::rng::MtRand::from_seed(unix_now() as u32),
            spline_id: 0,
            data_dir: setup.data_dir,
            terrain: Default::default(),
            loot_tables: setup.loot_tables,
            corpse_decay: setup.corpse_decay,
            assist: setup.assist,
            assist_events: Vec::new(),
            world_boss_level_diff: setup.world_boss_level_diff,
            combat_rates: setup.combat_rates,
            pending_values: BTreeSet::new(),
            pending_hits: Vec::new(),
            creature_proc_cooldowns: std::collections::HashMap::new(),
            cast_serial: 0,
            proc_script_state: std::collections::HashMap::new(),
            proc_reported: BTreeSet::new(),
            creature_spell_reported: BTreeSet::new(),
            hate_seq: 0,
            next_item_guid,
            creature_base: std::collections::HashMap::new(),
            corpse_counter: 0,
            faction_templates: combat::load_faction_templates(&setup.world_db),
            ghost_run_speed: setup.ghost_run_speed,
            graveyards: setup.graveyards,
            world_db: setup.world_db,
            builtin_channels: setup.builtin_channels,
            channels: BTreeMap::new(),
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
                        self.leave(account, &old);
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
                            tutorials: [0; 8],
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
                        let old = self.sessions.remove(&account).expect("session");
                        self.leave(account, &old);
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
        self.update_casts();
        self.update_charges();
        self.update_spell_hits();
        self.update_auras();
        self.update_creature_auras();
        self.update_aggro();
        self.update_assist_events();
        self.update_call_for_help(TICK.as_millis() as i32);
        self.update_creature_spells(TICK.as_millis() as i32);
        self.update_creature_regen(TICK.as_millis() as i32);
        self.update_combat();
        self.update_death();
        self.run_aura_scripts();
        self.update_visibility();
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
            let old = self.sessions.remove(&account).expect("session");
            self.leave(account, &old);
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
            op::CMSG_QUERY_TIME => vec![queries::query_time(unix_now())],
            op::CMSG_ATTACKSWING if in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.attack_swing(account, guid)
            }
            op::CMSG_ATTACKSTOP if in_world => self.attack_stop_handler(account),
            op::CMSG_REPOP_REQUEST if in_world => self.repop(account),
            op::CMSG_FORCE_RUN_SPEED_CHANGE_ACK
            | op::CMSG_FORCE_SWIM_SPEED_CHANGE_ACK
            | op::CMSG_MOVE_WATER_WALK_ACK
                if in_world =>
            {
                self.movement_ack(account)
            }
            op::MSG_MOVE_TELEPORT_ACK if in_world => self.teleport_ack(account),
            op::MSG_CORPSE_QUERY if in_world => self.corpse_query(account),
            op::CMSG_RECLAIM_CORPSE if in_world => self.reclaim_corpse(account),
            op::CMSG_GOSSIP_HELLO if in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.gossip_hello(account, guid)
            }
            op::CMSG_GOSSIP_SELECT_OPTION if in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.gossip_select(account, guid)
            }
            op::CMSG_SPIRIT_HEALER_ACTIVATE if in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.spirit_healer_activate(account, guid)
            }
            op::CMSG_LOOT if in_world => {
                let guid = Reader::new(&packet.body).u64().unwrap_or(0);
                self.loot_open(account, guid)
            }
            op::CMSG_LOOT_MONEY if in_world => self.loot_money(account),
            op::CMSG_AUTOSTORE_LOOT_ITEM if in_world => self.autostore_loot_item(account, &packet.body),
            op::CMSG_CAST_SPELL if in_world => self.cast_spell_handler(account, &packet.body),
            op::CMSG_CANCEL_CAST if in_world => self.cancel_cast_handler(account, &packet.body),
            op::CMSG_CANCEL_AURA if in_world => self.cancel_aura_handler(account, &packet.body),
            op::CMSG_LOOT_RELEASE if in_world => self.loot_release(account),
            op::CMSG_CANCEL_CHANNELLING if in_world => self.cancel_channelling_handler(account),
            op::CMSG_LOGOUT_REQUEST if in_world => {
                // Solo server: always the instant logout C++ grants in inns and cities.
                if let Some(s) = self.sessions.get_mut(&account)
                    && let Some(p) = s.player.take()
                {
                    self.save_player(&p);
                    self.leave_channels(account, p.guid);
                }
                login::instant_logout().into()
            }
            op::CMSG_ZONEUPDATE if in_world => {
                // C++ ignores the value and looks the zone up from the map; until maps exist, trust the client.
                if let Ok(zone) = Reader::new(&packet.body).u32()
                    && let Some(p) = self.player_mut(account)
                {
                    p.zone = zone;
                }
                Vec::new()
            }
            op::CMSG_TUTORIAL_FLAG => {
                if let Ok(flag) = Reader::new(&packet.body).u32()
                    && let Some(s) = self.sessions.get_mut(&account)
                    && queries::set_tutorial_flag(&mut s.tutorials, flag)
                    && let Err(e) = queries::save_tutorials(&self.chars, account, &s.tutorials)
                {
                    eprintln!("mangosd-rs: tutorials of account {account}: {e}");
                }
                Vec::new()
            }
            op::CMSG_TUTORIAL_CLEAR | op::CMSG_TUTORIAL_RESET => {
                let word = if packet.opcode == op::CMSG_TUTORIAL_CLEAR { u32::MAX } else { 0 };
                if let Some(s) = self.sessions.get_mut(&account) {
                    s.tutorials = [word; 8];
                    if let Err(e) = queries::save_tutorials(&self.chars, account, &s.tutorials) {
                        eprintln!("mangosd-rs: tutorials of account {account}: {e}");
                    }
                }
                Vec::new()
            }
            op::CMSG_MESSAGECHAT if in_world => {
                if let Some(c) = chat::parse(&packet.body) {
                    self.chat(account, c);
                }
                Vec::new()
            }
            op::CMSG_JOIN_CHANNEL if in_world => {
                let name = Reader::new(&packet.body).cstring().unwrap_or_default();
                if !chat::valid_channel_name(&name) {
                    return vec![chat::invalid_name(&name)];
                }
                let guid = self.player_mut(account).map_or(0, |p| p.guid);
                let channel = Channel::new(&name, &self.builtin_channels);
                let deliveries = self
                    .channels
                    .entry(channel.name.clone())
                    .or_insert(channel)
                    .join(guid, account);
                self.deliver(deliveries);
                Vec::new()
            }
            op::CMSG_LEAVE_CHANNEL if in_world => {
                let name = Reader::new(&packet.body).cstring().unwrap_or_default();
                if name.is_empty() {
                    return Vec::new();
                }
                let guid = self.player_mut(account).map_or(0, |p| p.guid);
                let key = chat::channel_identity(&name, &self.builtin_channels).0;
                match self.channels.get_mut(&key) {
                    Some(c) => {
                        let deliveries = c.leave(guid, account);
                        self.channels.retain(|_, c| !c.is_empty());
                        self.deliver(deliveries);
                        Vec::new()
                    }
                    None => vec![chat::not_member(&key)],
                }
            }
            op::CMSG_ITEM_QUERY_SINGLE => match Reader::new(&packet.body).u32() {
                Ok(entry) => vec![self.items.query_response(entry)],
                Err(_) => Vec::new(),
            },
            op::CMSG_GAMEOBJECT_QUERY => match Reader::new(&packet.body).u32() {
                Ok(entry) => vec![self.gameobjects.query_response(entry)],
                Err(_) => Vec::new(),
            },
            op::CMSG_CREATURE_QUERY => match Reader::new(&packet.body).u32() {
                Ok(entry) => vec![self.creatures.query_response(entry)],
                Err(_) => Vec::new(),
            },
            op::CMSG_REQUEST_RAID_INFO if in_world => vec![queries::raid_instance_info()],
            op::CMSG_GMTICKET_GETTICKET if in_world => queries::gm_ticket_none(unix_now()).into(),
            op::MSG_QUERY_NEXT_MAIL_TIME if in_world => {
                let guid = self.player_mut(account).map_or(0, |p| p.guid as u32);
                let unread = queries::has_unread_mail(&self.chars, guid, unix_now())
                    .unwrap_or_else(|e| {
                        eprintln!("mangosd-rs: mail of {guid}: {e}");
                        false
                    });
                vec![queries::next_mail_time(unread)]
            }
            op::CMSG_MEETINGSTONE_INFO if in_world => vec![queries::meetingstone_none()],
            // No battleground and no queue: C++ sends nothing.
            op::CMSG_BATTLEFIELD_STATUS
            // One mover per client until vehicles of any kind (mind control) exist; time skips matter to anticheat only.
            | op::CMSG_SET_ACTIVE_MOVER
            | op::CMSG_MOVE_TIME_SKIPPED => Vec::new(),
            opcode if in_world && is_movement(opcode) => {
                let ms = self.started.elapsed().as_millis() as u32;
                if let Ok(mut info) = MovementInfo::read(&mut Reader::new(&packet.body))
                    && let Some(p) = self.player_mut(account)
                {
                    // C++ stamps a movement with the server time it arrived (`UpdateTime`) and relays that.
                    info.time = ms;
                    p.movement = info;
                    let guid = p.guid;
                    let mut w = Writer::new();
                    w.packed_guid(guid);
                    info.write(&mut w);
                    let relay = Packet::new(opcode, w.into_bytes());
                    let watchers: Vec<u32> = self
                        .sessions
                        .iter()
                        .filter(|(a, s)| {
                            **a != account
                                && s.player.as_ref().is_some_and(|q| q.visible.contains(&guid))
                        })
                        .map(|(a, _)| *a)
                        .collect();
                    self.deliver(watchers.into_iter().map(|a| (a, relay.clone())).collect());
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
        // Player::LoadFromDB: spell book, skills, auras, items, stats; the aura code's packets
        // (proficiencies, spell modifiers, aura durations) go out first, as C++ sends them while loading.
        let mut loaded = {
            let ld = tw_world::login_state::LoginData {
                game: &self.game,
                player: &self.player_data,
                items: &self.items,
                quests: &self.quests,
            };
            let mut conn = self.chars.get_conn().map_err(err)?;
            tw_world::login_state::LoadedPlayer::load(&ld, &self.chars, &mut conn, low, unix_now())?
        };
        let mut fields = loaded.fields.clone();
        let death_expire: i64 = {
            use tw_db::mysql::prelude::Queryable;
            let mut conn = self.chars.get_conn().map_err(err)?;
            conn.exec_first("SELECT death_expire_time FROM characters WHERE guid = ?", (low,))
                .map_err(err)?
                .unwrap_or(0)
        };
        // Corpse item words: display id | inventory type << 24 of each equipped item.
        let mut equipment = [0u32; 19];
        for (i, w) in equipment.iter_mut().enumerate() {
            if let Some(t) = loaded.inventory.at(i as u8).and_then(|it| self.items.templates.get(&it.entry)) {
                *w = t.display_id | (t.inventory_type << 24);
            }
        }
        // The create block carries everything; later changes go out as values updates.
        fields.sync_mirror();
        let tutorials = login::load_tutorials(&self.chars, account).map_err(err)?;
        let rewarded = queries::rewarded_quests(&self.chars, low).map_err(err)?;
        let mut out: Vec<Packet> =
            loaded.auras.packets.drain(..).map(|(opcode, body)| Packet::new(opcode, body)).collect();
        out.extend([login::verify_world(&row), login::account_data_times()]);
        out.extend(login::motd(&self.motd));
        out.extend([
            login::rest_start(),
            login::bind_point(&row),
            login::tutorial_flags(&tutorials),
            login::initial_spells(&loaded.book.initial_spells()),
            login::action_buttons(&login::load_actions(&self.chars, low).map_err(err)?),
            tw_world::reputation::initialize_factions(&self.factions.initial_list(
                owned.race,
                owned.class,
                &tw_world::reputation::load_stored(&self.chars, low).map_err(err)?,
            )),
            login::time_speed(unix_now()),
        ]);
        let pos = [row.pos[0], row.pos[1], row.pos[2], row.orientation];
        let ms = self.started.elapsed().as_millis() as u32;
        // The owner's items come in the same update, ahead of the player.
        let (item_objects, item_blocks) = items::login_items(&loaded.inventory, guid, &self.items);
        let mut data = UpdateData::default();
        for b in item_blocks {
            data.add_block(b);
        }
        let movement = MovementInfo { time: ms, pos, ..MovementInfo::default() };
        data.add_block(player::create_block(guid, &fields, &movement, true, false));
        out.push(data.packet(false));
        // SendInitialPacketsAfterAddToMap: the triggered LOGINEFFECT cast (836) on self.
        let self_target = tw_game::cast::CastTargets {
            mask: tw_game::defines::target_flag::TARGET_FLAG_UNIT,
            unit: guid,
            ..Default::default()
        };
        out.push(Packet::new(op::SMSG_SPELL_GO, tw_game::cast::spell_go(guid, 836, 0, &[guid], &[], &self_target)));
        let zone = owned.zone;
        let session = self.sessions.get_mut(&account).ok_or("session gone")?;
        session.tutorials = tutorials;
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
            zone,
            map: row.map,
            visible: BTreeSet::new(),
            seen_from: None,
            rewarded,
            new_object: true,
            stats: loaded.stats,
            combat: combat::PlayerCombat::default(),
            loot_guid: None,
            auras: loaded.auras,
            death: death::Death { equipment, expire: death_expire, ..Default::default() },
            book: loaded.book,
            casting: cast::Casting::default(),
            regen: auras::Regen::default(),
            inventory: loaded.inventory,
            items: item_objects,
        });
        Ok(out)
    }

    /**
     * @brief Sends each player who moved far enough the creatures that came into range and drops those
     * that left it, in GUID order (`Map::UpdateObjectVisibility` for standing creatures).
     */
    fn update_visibility(&mut self) {
        self.update_player_visibility();
        /** @brief Distance a player moves before its view is recomputed (C++ uses a similar threshold). */
        const REFRESH: f32 = 10.0;
        let now = unix_now();
        let ms = self.started.elapsed().as_millis() as u32;
        for session in self.sessions.values_mut() {
            let Some(p) = session.player.as_mut() else {
                continue;
            };
            let pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
            if let Some(from) = p.seen_from {
                let d: f32 = (0..3).map(|i| (pos[i] - from[i]).powi(2)).sum();
                if d < REFRESH * REFRESH {
                    continue;
                }
            }
            p.seen_from = Some(pos);
            let bounding = f32::from_bits(
                p.fields
                    .get(tw_proto::update_fields::unit::UNIT_FIELD_BOUNDINGRADIUS),
            );
            // Creatures and game objects in one GUID-ordered set (game objects, 0xF110, come first).
            let mut near: BTreeMap<u64, Spawned> = self
                .creatures
                .view(p.map, pos, bounding, &p.visible, &p.rewarded, now, &self.game, p.death.phase != death::Phase::Alive)
                .into_iter()
                .map(|(g, i)| (g, Spawned::Creature(i)))
                .collect();
            near.extend(
                self.gameobjects
                    .view(p.map, pos, bounding, &p.visible, &p.rewarded, now)
                    .into_iter()
                    .map(|(g, i)| (g, Spawned::GameObject(i))),
            );
            let mut data = UpdateData::default();
            // Players (high GUID 0) are handled by the player pass.
            let is_spawned = |g: &u64| *g >> 48 != 0;
            for guid in p
                .visible
                .iter()
                .filter(|g| is_spawned(g) && !near.contains_key(g))
            {
                data.add_out_of_range(*guid);
            }
            p.visible.retain(|g| !is_spawned(g) || near.contains_key(g));
            for (guid, what) in near {
                if p.visible.contains(&guid) {
                    continue;
                }
                let block = match what {
                    Spawned::Creature(i) => self.creatures.create_block(i, ms),
                    Spawned::GameObject(i) => self.gameobjects.create_block(i),
                };
                if let Some(block) = block {
                    data.add_block(block);
                    p.visible.insert(guid);
                }
            }
            if !data.is_empty() {
                session.outbox.push(data.packet(false));
            }
        }
    }

    /** @brief Delivers a chat message; replies and deliveries go straight to the outboxes. */
    fn chat(&mut self, account: u32, c: ChatIn) {
        // Addon traffic (Turtle's own addons included) is not relayed yet.
        if c.msg.is_empty() || c.lang == chat::LANG_ADDON {
            return;
        }
        let Some(me) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else {
            return;
        };
        let (guid, map, pos) = (me.guid, me.map, me.movement.pos);
        let lang = chat::effective_language(c.lang);
        let mut deliveries: Vec<(u32, Packet)> = Vec::new();
        match c.kind {
            chat::kind::SAY | chat::kind::YELL | chat::kind::EMOTE => {
                let (range, lang) = match c.kind {
                    chat::kind::SAY => (LISTEN_RANGE_SAY, lang),
                    chat::kind::YELL => (LISTEN_RANGE_YELL, lang),
                    _ => (LISTEN_RANGE_TEXTEMOTE, chat::LANG_UNIVERSAL),
                };
                let packet = chat::message(c.kind, lang, guid, &c.msg, 0);
                for (&a, s) in &self.sessions {
                    if let Some(p) = &s.player {
                        let d2: f32 = (0..3).map(|i| (p.movement.pos[i] - pos[i]).powi(2)).sum();
                        if p.map == map && d2 <= range * range {
                            deliveries.push((a, packet.clone()));
                        }
                    }
                }
            }
            chat::kind::WHISPER => {
                let target = self.sessions.iter().find_map(|(&a, s)| {
                    s.player
                        .as_ref()
                        .filter(|p| p.name.eq_ignore_ascii_case(&c.to))
                        .map(|p| (a, p.guid))
                });
                match target {
                    // Whispers are always readable: universal language.
                    Some((a, target_guid)) => {
                        deliveries.push((
                            a,
                            chat::message(
                                chat::kind::WHISPER,
                                chat::LANG_UNIVERSAL,
                                guid,
                                &c.msg,
                                0,
                            ),
                        ));
                        deliveries.push((
                            account,
                            chat::message(
                                chat::kind::WHISPER_INFORM,
                                chat::LANG_UNIVERSAL,
                                target_guid,
                                &c.msg,
                                0,
                            ),
                        ));
                    }
                    None => deliveries.push((account, chat::player_not_found(&c.to))),
                }
            }
            chat::kind::CHANNEL => {
                let (name, _) = chat::channel_identity(&c.to, &self.builtin_channels);
                match self.channels.get(&name) {
                    // Honor ranks come with the honor system.
                    Some(channel) => deliveries.extend(channel.say(guid, account, lang, &c.msg, 0)),
                    None => deliveries.push((account, chat::not_member(&name))),
                }
            }
            _ => {}
        }
        self.deliver(deliveries);
    }

    /** @brief Queues packets for accounts, in the given order. */
    fn deliver(&mut self, deliveries: chat::Deliveries) {
        for (a, packet) in deliveries {
            if let Some(s) = self.sessions.get_mut(&a) {
                s.outbox.push(packet);
            }
        }
    }

    /**
     * @brief Players seeing players: every pair, every tick, with the same distance rule as creatures. Few
     * players are online, so the pairs are cheap; logins and logouts need no extra bookkeeping this way.
     */
    fn update_player_visibility(&mut self) {
        /** @brief `Visibility.Distance.Grey.Unit`. */
        const GREY: f32 = 1.0;
        use tw_proto::update_fields::unit::UNIT_FIELD_BOUNDINGRADIUS;
        let range = self.creatures.range();
        let players: Vec<(u32, u64, u32, [f32; 3], f32)> = self
            .sessions
            .iter()
            .filter_map(|(&a, s)| {
                let p = s.player.as_ref()?;
                let pos = [p.movement.pos[0], p.movement.pos[1], p.movement.pos[2]];
                Some((
                    a,
                    p.guid,
                    p.map,
                    pos,
                    f32::from_bits(p.fields.get(UNIT_FIELD_BOUNDINGRADIUS)),
                ))
            })
            .collect();
        let online: BTreeSet<u64> = players.iter().map(|p| p.1).collect();
        for &(account, guid, map, pos, bounding) in &players {
            let Some(me) = self.sessions.get(&account).and_then(|s| s.player.as_ref()) else {
                continue;
            };
            let mut data = UpdateData::default();
            let mut gone = Vec::new();
            let mut new = Vec::new();
            for &other in me.visible.iter().filter(|g| *g >> 48 == 0) {
                if !online.contains(&other) {
                    gone.push(other);
                }
            }
            for &(_, other, omap, opos, obound) in &players {
                if other == guid {
                    continue;
                }
                let seen = me.visible.contains(&other);
                let max = range + if seen { GREY } else { 0.0 } + bounding + obound;
                let d2 = (opos[0] - pos[0]).powi(2) + (opos[1] - pos[1]).powi(2);
                let near = omap == map && d2 < max * max;
                if near && !seen {
                    new.push(other);
                } else if !near && seen {
                    gone.push(other);
                }
            }
            for g in &gone {
                data.add_out_of_range(*g);
            }
            for &other in &new {
                if let Some(q) = self
                    .sessions
                    .values()
                    .filter_map(|s| s.player.as_ref())
                    .find(|q| q.guid == other)
                {
                    data.add_block(player::create_block(
                        other,
                        &q.fields,
                        &q.movement,
                        false,
                        q.new_object,
                    ));
                }
            }
            if let Some(s) = self.sessions.get_mut(&account) {
                if let Some(me) = s.player.as_mut() {
                    for g in &gone {
                        me.visible.remove(g);
                    }
                    me.visible.extend(new.iter().copied());
                }
                if !data.is_empty() {
                    s.outbox.push(data.packet(false));
                }
            }
        }
        for p in self.sessions.values_mut().filter_map(|s| s.player.as_mut()) {
            p.new_object = false;
        }
    }

    /** @brief The account whose character in the world has this guid. */
    pub(super) fn account_of(&self, guid: u64) -> Option<u32> {
        self.sessions.iter().find_map(|(&k, s)| s.player.as_ref().filter(|p| p.guid == guid).map(|_| k))
    }

    /** @brief The character an account plays, if any. */
    fn player(&self, account: u32) -> Option<&InWorld> {
        self.sessions.get(&account).and_then(|s| s.player.as_ref())
    }

    fn player_mut(&mut self, account: u32) -> Option<&mut InWorld> {
        self.sessions
            .get_mut(&account)
            .and_then(|s| s.player.as_mut())
    }

    /** @brief Saves what a closing session leaves behind and drops it from the channels. */
    fn leave(&mut self, account: u32, session: &Session) {
        if let Some(p) = &session.player {
            self.save_player(p);
            self.leave_channels(account, p.guid);
        }
    }

    /** @brief Takes a character out of every chat channel (logout, disconnect), without "you left" notices. */
    fn leave_channels(&mut self, account: u32, guid: u64) {
        let mut deliveries = Vec::new();
        for channel in self.channels.values_mut() {
            if channel.is_on(guid) {
                // The leaver's own notice is dropped: its client is gone or logging out.
                deliveries.extend(
                    channel
                        .leave(guid, account)
                        .into_iter()
                        .filter(|(a, _)| *a != account),
                );
            }
        }
        self.channels.retain(|_, c| !c.is_empty());
        self.deliver(deliveries);
    }

    /** @brief Saves a character leaving the world: position and skills gained in combat. */
    fn save_player(&self, p: &InWorld) {
        if let Err(e) = queries::save_position(&self.chars, p.guid as u32, p.movement.pos, p.zone) {
            eprintln!("mangosd-rs: saving {}: {e}", p.name);
        }
        if let Err(e) = self.save_skill_ups(p) {
            eprintln!("mangosd-rs: saving skills of {}: {e}", p.name);
        }
        if let Err(e) = self.save_auras(p) {
            eprintln!("mangosd-rs: saving auras of {}: {e}", p.name);
        }
    }

    /** @brief `_SaveAuras` (with `SaveAura`'s filter) and the logout time the next login counts aura time from. */
    fn save_auras(&self, p: &InWorld) -> Result<(), tw_db::mysql::Error> {
        use tw_db::mysql::prelude::Queryable;
        use tw_game::defines::aura::*;
        const NOT_SAVED: u32 = 0x0008_0000 | 0x0040_0000; // CHANGE_MAP | TELEPORTED
        let low = p.guid as u32;
        let mut c = self.chars.get_conn()?;
        c.exec_drop("DELETE FROM character_aura WHERE guid = ?", (low,))?;
        c.exec_drop("UPDATE characters SET logout_time = ? WHERE guid = ?", (unix_now(), low))?;
        for h in &p.auras.holders {
            let Some(s) = self.game.spells.get(h.spell) else { continue };
            let channeled = s.attributes_ex & (tw_game::defines::attr_ex::SPELL_ATTR_EX_CHANNELED_1 | tw_game::defines::attr_ex::SPELL_ATTR_EX_CHANNELED_2) != 0;
            if s.aura_interrupt_flags & NOT_SAVED != 0 || h.passive || channeled {
                continue;
            }
            let mut mask = 0u32;
            let (mut dmg, mut per) = ([0i32; 3], [0u32; 3]);
            let mut skip = false;
            for a in h.auras.iter().flatten() {
                if matches!(a.aura_type, SPELL_AURA_BIND_SIGHT | SPELL_AURA_MOD_POSSESS | SPELL_AURA_MOD_CHARM | SPELL_AURA_FAR_SIGHT | SPELL_AURA_AOE_CHARM)
                    || (tw_game::spell::is_area_aura_effect(s.effect[a.eff]) && h.caster != p.guid)
                {
                    skip = true;
                }
                dmg[a.eff] = a.amount;
                per[a.eff] = a.periodic.max(0) as u32;
                mask |= 1 << a.eff;
            }
            if skip || mask == 0 {
                continue;
            }
            c.exec_drop(
                "INSERT INTO character_aura (guid, caster_guid, item_guid, spell, stackcount, remaincharges, basepoints0, \
                 basepoints1, basepoints2, periodictime0, periodictime1, periodictime2, maxduration, remaintime, effIndexMask) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                tw_db::mysql::Params::Positional(vec![
                    low.into(),
                    h.caster.into(),
                    (h.cast_item as u32).into(),
                    h.spell.into(),
                    h.stack.into(),
                    h.charges.into(),
                    dmg[0].into(),
                    dmg[1].into(),
                    dmg[2].into(),
                    per[0].into(),
                    per[1].into(),
                    per[2].into(),
                    h.max_duration.into(),
                    h.duration.into(),
                    mask.into(),
                ]),
            )?;
        }
        Ok(())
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
