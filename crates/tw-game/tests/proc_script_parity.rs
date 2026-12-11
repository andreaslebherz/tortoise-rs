/*!
 * @brief L1 proc script parity: `scripts::spells::{on_proc, on_check_proc}` give the same result, script state,
 * target search radius, casts and world changes as the reference scripts/spells hooks for 6000 generated cases,
 * some of several procs in a row (tools/oracle/script_cases.py, answers in tests/script_cpp.txt from
 * tools/oracle/script_kat.sh).
 */

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use tw_common::rng::MtRand;
use tw_game::proc_event::{ProcQuery, TriggerCheck};
use tw_game::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use tw_game::scripts::spells::{self, AuraView, CurrentSpell, HolderView, ProcWorld};
use tw_game::spell::{SpellEntry, SpellStore};
use tw_game::spell_maps::{ChainNode, SpellMaps};
use tw_game::spell_rules::SpellRules;

/** @brief The case's units as the scripts see them. */
#[derive(Default)]
struct Case {
    keys: HashMap<String, String>,
    owner_auras: HashSet<u32>,
    victim_auras: HashSet<u32>,
    radius: Cell<f32>,
    /** @brief The step's game time, ms time and cast. */
    now: Cell<(i64, u32, Option<CurrentSpell>)>,
    owner_state: Cell<[i64; 4]>,
    /** @brief `cd=` tokens: unit name (O, V, C) and spell. */
    cooldowns: HashSet<(char, u32)>,
    /** @brief `aura=` tokens: the unit (O, V), the aura and its holder's charges and spell charges. */
    aura_list: Vec<(char, AuraView, u32, u32)>,
    /** @brief Spells of `tspell=` (id, base points 0, dice 0, amplitude 0, mana cost) and `cdspell=` (an owner
     * cooldown: id, family, flags) tokens, in token order: a later token with the same id wins. */
    extra_spells: Vec<SpellEntry>,
}

/** @brief The GUID behind a case's caster name. */
fn guid_of(name: char) -> u64 {
    match name {
        'O' => 1,
        'V' => 9,
        'C' => 5,
        _ => 3,
    }
}

impl Case {
    fn parse(line: &str) -> Self {
        let mut c = Case::default();
        for t in line.split(' ') {
            let (k, v) = t.split_once('=').expect("key=value");
            match k {
                "o_aura" => drop(c.owner_auras.insert(v.parse().expect("aura"))),
                "v_aura" => drop(c.victim_auras.insert(v.parse().expect("aura"))),
                "tspell" => {
                    let x: Vec<&str> = v.split(':').collect();
                    let mut t = SpellEntry { id: x[0].parse().expect("id"), ..Default::default() };
                    t.effect_base_points[0] = x[1].parse().expect("bp");
                    t.effect_base_dice[0] = x[2].parse().expect("dice");
                    t.effect_amplitude[0] = x.get(3).map_or(0, |a| a.parse().expect("amplitude"));
                    t.mana_cost = x.get(4).map_or(0, |a| a.parse().expect("mana"));
                    c.extra_spells.push(t);
                }
                "t1spell" => {
                    let x: Vec<&str> = v.split(':').collect();
                    let mut t = SpellEntry { id: x[0].parse().expect("id"), ..Default::default() };
                    t.effect_base_points[1] = x[1].parse().expect("bp");
                    t.effect_base_dice[1] = x[2].parse().expect("dice");
                    c.extra_spells.push(t);
                }
                "cdspell" => {
                    let x: Vec<&str> = v.split(':').collect();
                    let id = x[0].parse().expect("id");
                    let flags = u64::from_str_radix(x[2], 16).expect("flags");
                    c.extra_spells.push(SpellEntry { id, spell_family_name: x[1].parse().expect("family"), spell_family_flags: flags, ..Default::default() });
                    c.cooldowns.insert(('O', id));
                }
                "aura" => {
                    let x: Vec<&str> = v.split(':').collect();
                    let a = AuraView {
                        eff: x.get(12).map_or(0, |v| v.parse().expect("eff")),
                        spell: x[1].parse().expect("id"),
                        family: x[2].parse().expect("family"),
                        family_flags: u64::from_str_radix(x[3], 16).expect("flags"),
                        icon: x[4].parse().expect("icon"),
                        caster: guid_of(x[5].chars().next().expect("caster")),
                        aura_type: x[6].parse().expect("type"),
                        amount: x[7].parse().expect("amount"),
                        misc: x[8].parse().expect("misc"),
                        stack: x[9].parse().expect("stack"),
                    };
                    let charges = x.get(10).map_or(0, |v| v.parse().expect("charges"));
                    let proc_charges = x.get(11).map_or(0, |v| v.parse().expect("proc charges"));
                    c.aura_list.push((x[0].chars().next().expect("unit"), a, charges, proc_charges));
                }
                // Effect 0 of the hook's own holder, in token order with the other owner auras.
                "sib" => {
                    let (t, am) = v.split_once(':').expect("sib");
                    let a = AuraView {
                        eff: 0,
                        spell: c.u("a_id"),
                        family: 0,
                        family_flags: 0,
                        icon: 0,
                        caster: 0,
                        aura_type: t.parse().expect("type"),
                        amount: am.parse().expect("amount"),
                        misc: 0,
                        stack: 1,
                    };
                    c.aura_list.push(('O', a, 0, 0));
                }
                "cd" => {
                    let (who, id) = v.split_once(':').expect("cd");
                    c.cooldowns.insert((who.chars().next().expect("unit"), id.parse().expect("spell")));
                }
                _ => drop(c.keys.insert(k.to_owned(), v.to_owned())),
            }
        }
        c
    }
    fn s(&self, k: &str) -> &str {
        self.keys.get(k).map_or("", String::as_str)
    }
    fn u(&self, k: &str) -> u32 {
        self.keys.get(k).map_or(0, |v| v.parse().expect("u32"))
    }
    fn f(&self, k: &str, default: f32) -> f32 {
        self.keys
            .get(k)
            .map_or(default, |v| v.parse().expect("f32"))
    }
}

impl ProcWorld for Case {
    fn has_aura(&self, unit: ProcUnit, spell: u32) -> bool {
        let set = match unit {
            ProcUnit::Owner => self.owner_auras.contains(&spell),
            ProcUnit::Victim => self.victim_auras.contains(&spell),
            ProcUnit::Unit(_) => false,
        };
        set || self.unit_auras(unit).iter().any(|a| a.spell == spell)
    }
    fn victim_guid(&self) -> u64 {
        if self.s("victim") == "none" { 0 } else { 9 }
    }
    fn power_cost(&self, _: &SpellEntry) -> u32 {
        self.u("o_cost")
    }
    fn owner_agility(&self) -> f32 {
        self.f("o_agi", 0.0)
    }
    fn owner_faces_victim(&self) -> bool {
        self.s("o_face") == "1"
    }
    fn owner_can_react(&self) -> bool {
        self.s("o_cc") != "1"
    }
    fn victim_health_pct(&self) -> f32 {
        self.f("v_pct", 100.0)
    }
    fn random_enemy_near_owner(&self, radius: f32, _: &mut MtRand) -> Option<u64> {
        self.radius.set(radius);
        (self.s("enemy") == "1").then_some(77)
    }
    fn health_pct(&self, _: u64) -> f32 {
        self.f("e_pct", 100.0)
    }
    fn armor_reduced_100(&self, guid: Option<u64>) -> u32 {
        let k = if guid.is_some() { "e_armor" } else { "v_armor" };
        self.keys.get(k).map_or(100, |v| v.parse().expect("armor"))
    }
    fn owner_power_type(&self) -> u32 {
        self.u("o_ptype")
    }
    fn owner_power(&self, _: u32) -> u32 {
        self.u("o_power")
    }
    fn spell_simple_value(&self, _: u32, eff: usize) -> i32 {
        self.s("tal_bp").split(':').nth(eff).map_or(0, |v| v.parse().expect("tal_bp"))
    }
    fn owner_moving(&self) -> bool {
        self.s("o_moving") == "1"
    }
    fn owner_stat(&self, _: u32) -> f32 {
        self.f("o_agi", 0.0)
    }
    fn owner_max_power(&self, _: u32) -> u32 {
        self.u("o_maxpower")
    }
    fn owner_create_mana(&self) -> u32 {
        self.u("o_cmana")
    }
    fn owner_create_health(&self) -> u32 {
        self.u("o_chp")
    }
    fn current_spell(&self) -> Option<CurrentSpell> {
        self.now.get().2
    }
    fn aura_stack(&self, unit: ProcUnit, spell: u32, eff: usize) -> Option<(u32, i32)> {
        if unit == ProcUnit::Owner {
            return self.aura_list.iter().find(|x| x.0 == 'O' && x.1.spell == spell && eff == 0).map(|x| (x.1.stack, x.1.amount));
        }
        if unit != ProcUnit::Victim || spell != 12654 || eff != 0 || self.s("victim") == "none" {
            return None;
        }
        self.ignite()
    }
    fn game_time(&self) -> i64 {
        self.now.get().0
    }
    fn ms_time(&self) -> u32 {
        self.now.get().1
    }
    fn owner_state(&self, _: &'static str) -> [i64; 4] {
        self.owner_state.get()
    }
    fn victim_creature_immune_mask(&self) -> Option<u32> {
        (self.s("victim") != "none" && self.s("v_creature") == "1").then(|| self.u("v_immune"))
    }
    fn unit_alive(&self, unit: ProcUnit) -> bool {
        match self.unit_name(unit) {
            Some('O') => self.s("o_alive") == "1",
            Some('V') => self.victim_alive(),
            Some('C') => self.s("c_alive") == "1",
            _ => false,
        }
    }
    fn unit_has_cooldown(&self, unit: ProcUnit, spell: u32) -> bool {
        self.unit_name(unit).is_some_and(|n| self.cooldowns.contains(&(n, spell)))
    }
    fn owner_is_player(&self) -> bool {
        self.s("o_player") == "1"
    }
    fn victim_alive(&self) -> bool {
        self.s("victim") == "alive"
    }
    fn owner_chance_mod(&self, _: &SpellEntry, chance: f32) -> f32 {
        if self.owner_is_player() { chance + self.f("chance_mod", 0.0) } else { chance }
    }
    fn owner_guid(&self) -> u64 {
        1
    }
    fn unit_auras(&self, unit: ProcUnit) -> Vec<AuraView> {
        let Some(n) = self.unit_name(unit) else { return Vec::new() };
        self.aura_list.iter().filter(|x| x.0 == n).map(|x| x.1).collect()
    }
    fn owner_combo_points(&self) -> u32 {
        self.u("combo")
    }
    fn owner_form(&self) -> u32 {
        self.u("form")
    }
    fn owner_spell_crit(&self, _: u32) -> f32 {
        self.f("crit", 0.0)
    }
    fn lowest_hp_friend(&self, _: f32) -> Option<u64> {
        (self.s("friend") == "1").then_some(6)
    }
    fn spell_duration(&self, _: &SpellEntry) -> i32 {
        self.s("dur").parse().unwrap_or(0)
    }
    fn unit_exists(&self, unit: ProcUnit) -> bool {
        self.unit_name(unit).is_some()
    }
    fn victim_is_player(&self) -> bool {
        self.s("v_player") == "1"
    }
    fn owner_cooldown_spells(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.cooldowns.iter().filter(|c| c.0 == 'O').map(|c| c.1).collect();
        v.sort_unstable();
        v
    }
    fn owner_mainhand(&self) -> Option<(u32, bool)> {
        let (delay, one) = self.s("mh").split_once(':')?;
        Some((delay.parse().expect("delay"), one == "1"))
    }
    fn owner_spell_mod(&self, _: &SpellEntry, _: u32, value: f32) -> f32 {
        if self.owner_is_player() { value + self.f("chance_mod", 0.0) } else { value }
    }
    fn owner_spell_power(&self, _: u32) -> i32 {
        self.s("spower").parse().unwrap_or(0)
    }
    fn owner_holder(&self, spell: u32) -> Option<HolderView> {
        let x = self.aura_list.iter().find(|x| x.0 == 'O' && x.1.spell == spell)?;
        Some(HolderView { charges: x.2, caster: x.1.caster, proc_charges: x.3 })
    }
    fn owner_spell_mod_int(&self, _: u32, _: u32, value: i32) -> i32 {
        if self.owner_is_player() { value.wrapping_add(self.s("charges_mod").parse().unwrap_or(0)) } else { value }
    }
    fn victim_attackable(&self) -> bool {
        self.s("attackable") == "1"
    }
    fn is_positive(&self, _: &SpellEntry) -> bool {
        self.s("p_pos") == "1"
    }
    fn owner_weapon_enchant(&self, offhand: bool) -> u32 {
        if !self.owner_is_player() {
            return 0;
        }
        if offhand { self.s("oh").split(':').nth(2).map_or(0, |v| v.parse().expect("enchant")) } else { self.u("mh_ench") }
    }
    fn owner_offhand_shield(&self) -> bool {
        let mut x = self.s("oh").split(':');
        self.owner_is_player() && x.next() == Some("4") && x.next() == Some("6")
    }
    fn unit_within(&self, _: ProcUnit, _: f32) -> bool {
        self.s("near") == "1"
    }
    fn owner_health(&self) -> u32 {
        self.u("o_hp")
    }
    fn owner_absorb_resist(&self, _: ProcUnit, _: &SpellEntry, _: u32) -> (u32, i32) {
        self.s("absorb_resist").split_once(':').map_or((0, 0), |(a, r)| (a.parse().expect("absorb"), r.parse().expect("resist")))
    }
    fn unit_has_spell(&self, unit: ProcUnit, spell: u32) -> bool {
        self.unit_name(unit).is_some_and(|n| self.s("spells").split(',').any(|x| x == format!("{n}{spell}")))
    }
    fn victim_power_type(&self) -> u32 {
        if self.s("victim") == "none" { 0 } else { self.u("v_ptype") }
    }
    fn victim_class(&self) -> u32 {
        if self.s("victim") == "none" { 0 } else { self.u("v_class") }
    }
    fn owner_extra_attacks_locked(&self) -> bool {
        self.s("o_xmute") == "1"
    }
    fn owner_demon(&self) -> Option<u64> {
        let demon = |k: &str| self.s(k).split_once(':').is_some_and(|(t, alive)| t == "3" && alive == "1");
        if demon("pet") {
            Some(11)
        } else if demon("charm") {
            Some(12)
        } else {
            None
        }
    }
    fn owner_base_power_cost(&self, _: &SpellEntry) -> u32 {
        self.u("o_basecost")
    }
}

impl Case {
    /** @brief script_kat's name of a unit: O, V, E (the enemy, 77), C (the third unit, 5); None if absent. */
    fn unit_name(&self, unit: ProcUnit) -> Option<char> {
        match unit {
            ProcUnit::Owner | ProcUnit::Unit(1) => Some('O'),
            ProcUnit::Victim | ProcUnit::Unit(9) => (self.s("victim") != "none").then_some('V'),
            ProcUnit::Unit(77) => Some('E'),
            ProcUnit::Unit(5) => (self.s("c_exists") == "1").then_some('C'),
            ProcUnit::Unit(6) => Some('F'),
            ProcUnit::Unit(11) => Some('P'),
            ProcUnit::Unit(12) => Some('M'),
            ProcUnit::Unit(_) => None,
        }
    }
}

impl Case {
    /** @brief The victim's Ignite: stack and amount. */
    fn ignite(&self) -> Option<(u32, i32)> {
        let (st, am) = self.keys.get("v_ign")?.split_once(':')?;
        Some((st.parse().expect("stack"), am.parse().expect("amount")))
    }
}

/** @brief The text script_kat writes for one cast or world change (None: not logged). */
fn action(a: &ProcAction, c: &Case) -> Option<String> {
    let name = |u: ProcUnit| match u {
        ProcUnit::Owner => 'O',
        ProcUnit::Victim => 'V',
        u => c.unit_name(u).unwrap_or('?'),
    };
    Some(match a {
        ProcAction::Cast { caster, target, spell, by_spell, .. } => format!("cast:{}:{}:{spell}:{by_spell}", name(*caster), name(*target)),
        ProcAction::CastCustom { caster, target, spell, bp, by_spell, .. } => {
            let more = if bp[1].is_some() || bp[2].is_some() { format!(":{}:{}", bp_text(bp[1]), bp_text(bp[2])) } else { String::new() };
            format!("custom:{}:{}:{spell}:{}:{by_spell}{more}", name(*caster), name(*target), bp_text(bp[0]))
        }
        ProcAction::RemoveSpell { spell } => format!("remove:{spell}"),
        ProcAction::ModifyAuraAmount { spell, eff, amount } => format!("amount:{spell}:{eff}:{amount}"),
        ProcAction::Kill { unit, spell } => format!("kill:{}:{spell}", name(*unit)),
        ProcAction::RemoveAuras { unit, spell, caster, mode } => {
            let on = if name(*unit) == 'O' { String::new() } else { format!("{}:", name(*unit)) };
            match caster {
                Some(g) => format!("removecaster:{on}{spell}:{g}"),
                None if *mode == tw_game::aura::remove_mode::AURA_REMOVE_BY_CANCEL => format!("cancel:{on}{spell}"),
                None => format!("remove:{on}{spell}"),
            }
        }
        ProcAction::RemoveAuraType { unit, aura_type } => {
            let on = if name(*unit) == 'O' { String::new() } else { format!("{}:", name(*unit)) };
            format!("removetype:{on}{aura_type}")
        }
        ProcAction::DealHeal { caster, target, spell, amount } => {
            if name(*caster) == 'O' && name(*target) == 'O' {
                format!("heal:{amount}:{spell}")
            } else {
                format!("dealheal:{}:{}:{spell}:{amount}", name(*caster), name(*target))
            }
        }
        ProcAction::ModifyHealth { amount } => format!("modhp:{amount}"),
        ProcAction::SpellDamage { caster, target, spell, school_mask, damage, absorb, resist, dealt } => {
            format!("spelldmg:{}:{}:{spell}:{school_mask}:{damage}:{absorb}:{resist}:{dealt}", name(*caster), name(*target))
        }
        ProcAction::RemoveByCasterSpell { spell, caster } => format!("removecaster:{spell}:{caster}"),
        ProcAction::ModifyPower { power, delta } => format!("power:{power}:{delta}"),
        ProcAction::StackAura { target, spell, stack, amount, .. } => {
            let amount = amount.unwrap_or_else(|| c.ignite().map_or(0, |i| i.1));
            format!("stack:{}:{spell}:{stack}:{amount}", name(*target))
        }
        ProcAction::Cooldown { spell, seconds } => format!("ucd:O:{spell}:{seconds}"),
        ProcAction::AddToCurrentSpell { spell } => format!("addcur:{spell}"),
        ProcAction::ClearCooldown { spell } => format!("clearcd:{spell}"),
        ProcAction::SetCharges { spell, charges } => format!("setcharges:{spell}:{charges}"),
        ProcAction::DropCharge { spell } => format!("dropcharge:{spell}"),
        ProcAction::RemoveHolder { spell } => format!("removeholder:{spell}"),
        ProcAction::SetAuraAmount { spell, eff, amount } => format!("amount:{spell}:{eff}:{amount}"),
        ProcAction::CastAs { caster, target, spell, by_spell, original } => {
            format!("castas:{}:{}:{spell}:{by_spell}:{}", name(*caster), name(*target), name(*original))
        }
        ProcAction::Energize { spell, amount, power } => format!("energize:{spell}:{amount}:{power}"),
        ProcAction::ItemCombatSpell { att } => format!("itemcombat:{att}"),
        ProcAction::Heal { amount, spell } => format!("heal:{amount}:{spell}"),
        ProcAction::HolderState { .. } => return None,
        ProcAction::RefreshAura { target, spell, caster } => {
            let who = [('O', 1), ('V', 9), ('C', 5)].iter().find(|x| x.1 == *caster).map_or('X', |x| x.0);
            format!("refresh:{}:{spell}:{who}", name(*target))
        }
        ProcAction::UnitCooldown { unit, spell, seconds } => format!("ucd:{}:{spell}:{seconds}", name(*unit)),
        ProcAction::OwnerState { state, .. } => {
            c.owner_state.set(*state);
            return None;
        }
        other => format!("{other:?}"),
    })
}

/** @brief The case's Rust answer in script_kat's format. */
fn answer(c: &Case) -> String {
    let mut parts = Vec::new();
    let mut state: u64 = c.s("state").parse().unwrap_or(0);
    let mut rng = MtRand::from_seed(c.u("seed").max(1));
    let mut serials: Vec<u64> = Vec::new();
    for step in c.s("steps").split(',').filter(|x| !x.is_empty()) {
        let f: Vec<&str> = step.split(':').collect();
        let serial: u64 = f[2].parse().expect("serial");
        let current = (serial != 0).then(|| CurrentSpell { spell: f[3].parse().expect("spell"), cast: serial, absorbed: c.u("absorbed") });
        serials.push(serial);
        c.now.set((f[0].parse().expect("gt"), f[1].parse().expect("ms"), current));
        c.radius.set(0.0);
        parts.push(answer_step(c, &mut state, &mut rng));
    }
    parts.join(" ;; ")
}

/** @brief One step of the case. */
fn answer_step(c: &Case, state: &mut u64, rng: &mut MtRand) -> String {
    let script = c.s("script");
    let eff = c.u("eff") as usize;
    let mut aura_spell = SpellEntry {
        id: c.u("a_id"),
        script_name: script.to_owned(),
        spell_family_name: c.u("a_fam"),
        spell_family_flags: u64::from_str_radix(c.s("a_ff"), 16).unwrap_or(0),
        ..Default::default()
    };
    aura_spell.effect_trigger_spell[eff] = c.u("a_trig");
    aura_spell.proc_chance = c.u("a_chance");
    aura_spell.effect_base_points[0] = c.s("a_bp0").parse().unwrap_or(0);
    aura_spell.effect_base_dice[0] = c.u("a_dice0");
    aura_spell.mana_cost = c.u("a_mana");
    aura_spell.effect_base_points[1] = c.s("a_bp1").parse().unwrap_or(0);
    aura_spell.effect_base_dice[1] = c.u("a_dice1");
    aura_spell.effect_base_points[2] = c.s("a_bp2").parse().unwrap_or(0);
    aura_spell.effect_base_dice[2] = c.u("a_dice2");
    aura_spell.school = c.u("a_school");
    aura_spell.effect_misc_value = [c.s("a_misc").parse().unwrap_or(0); 3];
    let proc_spell = c.keys.contains_key("p_id").then(|| {
        let mut emech = [0; 3];
        for (i, m) in c.s("p_emech").split(':').filter(|x| !x.is_empty()).enumerate() {
            emech[i] = m.parse().expect("emech");
        }
        SpellEntry {
            id: c.u("p_id"),
            spell_family_name: c.u("p_fam"),
            spell_family_flags: u64::from_str_radix(c.s("p_ff"), 16).unwrap_or(0),
            internal: c.u("p_int"),
            school: c.u("p_school"),
            mana_cost: c.u("p_mana"),
            mana_cost_percentage: c.u("p_manapct"),
            spell_visual: c.u("p_vis"),
            spell_icon_id: c.u("p_icon"),
            category: c.u("p_cat"),
            dmg_class: c.u("p_dc"),
            mechanic: c.u("p_mech"),
            effect_mechanic: emech,
            effect: [c.u("p_e0"), c.u("p_e1"), 0],
            ..Default::default()
        }
    });
    let mut spells_vec = Vec::new();
    for (k, id) in [("r1", 45557), ("r2", 45558)] {
        if let Some((bp, die)) = c.keys.get(k).and_then(|v| v.split_once(':')) {
            let mut s = SpellEntry {
                id,
                ..Default::default()
            };
            s.effect_base_points[1] = bp.parse().expect("bp");
            s.effect_die_sides[1] = die.parse().expect("die");
            spells_vec.push(s);
        }
    }
    for t in &c.extra_spells {
        spells_vec.retain(|s: &SpellEntry| s.id != t.id);
        spells_vec.push(t.clone());
    }
    let store = SpellStore::from_spells(spells_vec);
    let mut maps = SpellMaps::default();
    if let (Some(p), true) = (&proc_spell, c.keys.contains_key("first")) {
        maps.chains.insert(
            p.id,
            ChainNode {
                first: c.u("first"),
                ..Default::default()
            },
        );
    }
    for pair in c.s("chain").split(',').filter(|x| !x.is_empty()) {
        let (id, first) = pair.split_once(':').expect("chain");
        maps.chains.insert(id.parse().expect("id"), ChainNode { first: first.parse().expect("first"), ..Default::default() });
    }
    let mut texts = Vec::new();
    let mut st = *state;
    let regen_text: String;
    let init_text: String;
    let res = if c.s("hook") == "apply" && spells::is_mod_script(script) {
        let smask = c.keys.get("smask").map(|m| u64::from_str_radix(m, 16).expect("smask"));
        let h = spells::ModHook {
            spell: &aura_spell,
            eff,
            apply: c.s("apply") == "1",
            aura_type: c.u("atype"),
            amount: c.s("amount").parse().expect("amount"),
            has_spell_mod: smask.is_some(),
            owner_is_player: c.s("o_player") == "1",
            charges: c.u("charges"),
            slam_cast_time: match c.s("slam") {
                "none" => None,
                v => Some(v.parse::<u32>().expect("slam") as i32),
            },
            ghost_wolf_speed: c
                .aura_list
                .iter()
                .find(|x| x.0 == 'O' && x.1.spell == 2645)
                .filter(|x| x.1.eff == 1)
                .map(|_| c.s("gw").parse().expect("gw")),
            script_state: *state,
        };
        let mut out = Vec::new();
        spells::on_after_apply_mods(&h, &mut out);
        let mod_text = |m: &tw_game::aura::SpellMod| {
            format!("{}:{}:{}:{}:{:x}:{}", m.op & 0xff, m.kind & 0xff, m.value, m.spell, m.mask, m.charges)
        };
        let mut mask = None;
        let mut amounts = Vec::new();
        for e in &out {
            match e {
                spells::ModEdit::SetMask(m) => mask = Some(*m),
                spells::ModEdit::AddExtra(m) => texts.push(format!("spellmod:{}:1", mod_text(m))),
                spells::ModEdit::ScriptMod(m, on) => texts.push(format!("spellmod:{}:{}", mod_text(m), u8::from(*on))),
                spells::ModEdit::CastTimePercent(a, on) => texts.push(format!("casttime:{a}:{}", u8::from(*on))),
                spells::ModEdit::State(v) => st = *v,
                spells::ModEdit::SetAuraAmount { spell, eff, amount } => {
                    // The harness lists changed amounts after the hook.
                    let old = c.aura_list.iter().find(|x| x.0 == 'O' && x.1.spell == *spell).map(|x| x.1.amount);
                    if old != Some(*amount) {
                        amounts.push(format!("amount:{spell}:{eff}:{amount}"));
                    }
                }
                spells::ModEdit::UpdateRunSpeed => texts.push("speed".to_owned()),
            }
        }
        texts.append(&mut amounts);
        if let (Some(m), Some(orig)) = (mask, smask)
            && m != orig
        {
            texts.push(format!("mask:{m:x}"));
        }
        "applied"
    } else if c.s("hook") == "value" {
        if let Some((e, name)) = c.s("a_an").split_once(':') {
            aura_spell.effect_apply_aura_name[e.parse::<usize>().expect("eff")] = name.parse().expect("aura name");
        }
        let spower: i32 = c.s("spower").parse().unwrap_or(0);
        let shadow = c.keys.get("spshadow").map_or(spower, |v| v.parse().expect("spshadow"));
        let unit = |p: &str, name: char| {
            let auras: Vec<u32> = c
                .aura_list
                .iter()
                .filter(|x| x.0 == name)
                .map(|x| x.1.spell)
                .chain(if name == 'O' { c.owner_auras.iter().copied().collect::<Vec<_>>() } else { c.victim_auras.iter().copied().collect() })
                .collect();
            let is_player = c.s(&format!("{p}player")) == "1";
            spells::ValueCaster {
                is_player,
                attack_power: c.f(&format!("{p}ap"), 0.0),
                ap_versus_target: c.s(&format!("{p}apvs")).parse().unwrap_or(0),
                combo_points: if name == 'O' { c.u("combo") } else { c.u("v_combo") },
                auras: c.aura_list.iter().filter(|x| x.0 == name).map(|x| (x.1.spell, x.1.eff, x.1.amount)).collect(),
                max_health: c.u(&format!("{p}maxhp")),
                spirit: c.f(&format!("{p}spirit"), 0.0),
                cast_speed_mod: c.f(&format!("{p}cs"), 1.0),
                mod_owner_auras: is_player.then_some(auras),
                spell_power: [spower, shadow],
            }
        };
        let caster = match c.u("caster") {
            1 => Some(unit("o_", 'O')),
            9 if c.s("victim") != "none" => Some(unit("v_", 'V')),
            _ => None,
        };
        let ctx = spells::AuraValueCtx {
            owner_spell_power: caster.as_ref().filter(|x| x.is_player).map(|_| [spower, shadow]),
            caster,
            target_auras: c.aura_list.iter().filter(|x| x.0 == 'O').map(|x| x.1.spell).chain(c.owner_auras.iter().copied()).collect(),
            target_cast_speed_mod: c.f("o_cs", 1.0),
            death_ray_roll: if script == "spell_item_gnomish_death_ray_periodic" { rng.urand(100, 500) } else { 0 },
        };
        let stack = c.keys.get("a_stack").map_or(1, |v| v.parse().expect("stack"));
        let v = spells::on_aura_value_calculate(&aura_spell, eff, stack, c.s("added") == "1", &ctx, &store, c.s("value").parse().unwrap_or(0));
        regen_text = format!("value {v}");
        &regen_text
    } else if c.s("hook") == "absorb" {
        let (mut cur, mut rem, mut drop) = (c.s("absorb").parse().expect("absorb"), c.s("remaining").parse().expect("remaining"), true);
        spells::on_absorb(&aura_spell, eff, &mut cur, &mut rem, &mut drop);
        regen_text = format!("absorb {cur} {rem} {}", u8::from(drop));
        &regen_text
    } else if c.s("hook") == "regen" {
        let (mut base, mut mp5): (f32, f32) = (c.s("base").parse().expect("base"), c.s("mp5").parse().expect("mp5"));
        let charges =
            spells::water_shield_charges(|s| c.aura_list.iter().find(|x| x.0 == 'O' && x.1.spell == s).map(|x| x.2));
        spells::on_mana_regen_calculate(&aura_spell, eff, c.s("amount").parse().expect("amount"), charges, &mut base, &mut mp5);
        regen_text = format!("regen {:08x} {:08x}", base.to_bits(), mp5.to_bits());
        &regen_text
    } else if c.s("hook") == "apply" {
        let hk = spells::AuraHook {
            spell: &aura_spell,
            eff,
            apply: c.s("apply") == "1",
            remove_mode: c.u("rmode"),
            caster: u64::from(c.u("caster")),
            stack: c.u("a_stack"),
            duration: c.s("a_dur").parse().expect("a_dur"),
            aura_type: c.u("atype"),
            amount: c.s("amount").parse().expect("amount"),
            misc: 0,
            period: c.s("period").parse().expect("period"),
            script_state: *state,
            tick: 0,
            initial_absorb: c.s("iabs").parse().unwrap_or(0),
        };
        let mut out = Vec::new();
        spells::on_after_apply(&hk, c, &mut out);
        texts = out.iter().filter_map(|a| action(a, c)).collect();
        // The harness lists changed amounts after the hook, in the owner's aura order.
        // `GetAura(spell, eff)` edits the first aura with that spell and effect.
        let aura_pos = |t: &String| {
            let mut f = t.split(':').skip(1).map(|x| x.parse::<usize>().unwrap_or(0));
            let (spell, eff) = (f.next().unwrap_or(0) as u32, f.next().unwrap_or(0));
            c.aura_list.iter().position(|x| x.0 == 'O' && x.1.spell == spell && x.1.eff == eff).unwrap_or(0)
        };
        texts.sort_by_key(|t| if t.starts_with("amount:") { (1, aura_pos(t)) } else { (0, 0) });
        "applied"
    } else if c.s("hook") == "init" {
        let mut a = tw_game::aura::Aura {
            eff,
            aura_type: c.u("atype"),
            amount: 0,
            misc: 0,
            periodic: c.s("period").parse().expect("period"),
            positive: c.s("pinit") == "1",
            spell_mod: None,
            extra_mods: Vec::new(),
            tick_timer: 0,
            is_periodic: false,
            periodic_tick: 0,
            initial_absorb: 0,
        };
        spells::on_aura_init(&aura_spell, &mut a);
        init_text = format!("init p={}:{}:{} pos={}", u8::from(a.is_periodic), a.tick_timer, a.periodic, u8::from(a.positive));
        &init_text
    } else if c.s("hook") == "pamount" {
        let hk = spells::AuraHook {
            spell: &aura_spell,
            eff,
            apply: true,
            remove_mode: 0,
            caster: 0,
            stack: 1,
            duration: 0,
            aura_type: 0,
            amount: 0,
            misc: 0,
            period: 0,
            script_state: *state,
            tick: 0,
            initial_absorb: c.s("iabs").parse().unwrap_or(0),
        };
        let mut amount: f32 = c.s("famount").parse().expect("famount");
        spells::on_periodic_calculate_amount(&hk, c, &mut amount);
        init_text = format!("pamount {:08x}", amount.to_bits());
        &init_text
    } else if c.s("hook") == "trigger" {
        let hk = spells::AuraHook {
            spell: &aura_spell,
            eff,
            apply: true,
            remove_mode: 0,
            caster: 1,
            stack: 1,
            duration: 0,
            aura_type: 23,
            amount: c.s("amount").parse().expect("amount"),
            misc: 0,
            period: 0,
            script_state: *state,
            tick: 0,
            initial_absorb: c.s("iabs").parse().unwrap_or(0),
        };
        let mut out = Vec::new();
        let keep = spells::on_periodic_trigger(&hk, c, &mut out);
        texts = out.iter().filter_map(|a| action(a, c)).collect();
        if keep { "trig keep" } else { "trig cleared" }
    } else if c.s("hook") == "pdamage" || c.s("hook") == "afterdeal" {
        let hk = spells::AuraHook {
            spell: &aura_spell,
            eff,
            apply: true,
            remove_mode: 0,
            caster: u64::from(c.u("caster")),
            stack: 1,
            duration: 0,
            aura_type: 3,
            amount: 0,
            misc: 0,
            period: 0,
            script_state: *state,
            tick: 0,
            initial_absorb: c.s("iabs").parse().unwrap_or(0),
        };
        if c.s("hook") == "pdamage" {
            let mut amount: f32 = c.s("famount").parse().expect("famount");
            spells::on_periodic_damage_calculate_amount(&hk, c, &maps, &mut amount);
            init_text = format!("pdamage {:08x}", amount.to_bits());
            &init_text
        } else {
            let mut out = Vec::new();
            spells::on_periodic_damage_after_deal(&hk, c, rng, &mut out);
            texts = out.iter().filter_map(|a| action(a, c)).collect();
            "dealt"
        }
    } else if c.s("hook") == "periodic" {
        let hk = spells::AuraHook {
            spell: &aura_spell,
            eff,
            apply: true,
            remove_mode: 0,
            caster: 0,
            stack: 1,
            duration: 0,
            aura_type: c.u("atype"),
            amount: c.s("amount").parse().expect("amount"),
            misc: 0,
            period: 0,
            script_state: *state,
            tick: 0,
            initial_absorb: c.s("iabs").parse().unwrap_or(0),
        };
        let kind = match c.s("pkind") {
            "tick" => spells::PeriodicHook::Tick,
            "dummy" => spells::PeriodicHook::Dummy,
            _ => spells::PeriodicHook::TickEnd,
        };
        let mut out = Vec::new();
        spells::on_periodic(kind, &hk, c, &mut out);
        texts = out.iter().filter_map(|a| action(a, c)).collect();
        "ticked"
    } else if c.s("hook") == "check" {
        let q = ProcQuery {
            aura_spell: &aura_spell,
            aura_on_caster: false,
            proc_spell: proc_spell.as_ref(),
            proc_flag: c.u("flag"),
            proc_extra: c.u("ex"),
            is_victim: c.s("is_victim") == "1",
            triggered_by_aura_or_item: false,
            att: c.u("att") as usize,
        };
        match spells::on_check_proc(&aura_spell, &q, *state, &maps, c, rng) {
            None => "none",
            Some((check, new)) => {
                st = new.unwrap_or(*state);
                match check {
                    TriggerCheck::Ok => "c_ok",
                    TriggerCheck::Failed => "c_failed",
                    TriggerCheck::RollFailed => "c_roll",
                }
            }
        }
    } else {
        let rules = SpellRules::default();
        let no_cd = |_: u32| false;
        let victim = c.s("victim");
        let ctx = ProcContext {
            spells: &store,
            rules: &rules,
            proc_spell: proc_spell.as_ref(),
            proc_cast_time: 0,
            proc_flag: c.u("flag"),
            proc_extra: c.u("ex"),
            amount: c.u("damage"),
            original_amount: c.u("damage") as i32,
            owner_is_player: c.s("o_player") == "1",
            owner_is_creature: c.s("o_player") != "1",
            owner_alive: c.s("o_alive") == "1",
            owner_level: 60,
            owner_uses_rage: false,
            owner_max_health: c.u("o_maxhp"),
            owner_has_mage_armor: false,
            owner_casting: false,
            victim_exists: victim != "none",
            victim_alive: victim == "alive",
            victim_is_owner: false,
            target_healthless_20: false,
            has_cooldown: &no_cd,
            world: c,
        };
        let aura = ProcAura {
            aura_type: c.u("atype"),
            amount: c.s("amount").parse().expect("amount"),
            misc: c.s("misc").parse().unwrap_or(0),
        };
        let mut auras = [None; 3];
        auras[eff] = Some(aura);
        let h = ProcHolder {
            spell: &aura_spell,
            caster: u64::from(c.u("caster")),
            cast_item: 0,
            charges: c.u("charges"),
            auras,
            event: None,
            script_state: *state,
        };
        let mut out = Vec::new();
        let r = spells::on_proc(&ctx, &h, eff, &aura, c.u("cooldown"), rng, &mut out);
        for a in &out {
            if let ProcAction::HolderState { state } = a {
                st = *state;
            }
        }
        texts = out.iter().filter_map(|a| action(a, c)).collect();
        // The harness sees changed aura amounts only after the hook returns.
        texts.sort_by_key(|t| t.starts_with("amount:"));
        match r {
            None => "none",
            Some(ProcResult::Ok) => "ok",
            Some(ProcResult::Failed) => "failed",
            Some(ProcResult::CantTrigger) => "cant",
        }
    };
    let mut head = res.to_owned();
    if script == "spell_hunter_experimental_ammunition" && st == 0 {
        st = 58109;
    }
    if ["spell_priest_book_of_prayer", "spell_hunter_experimental_ammunition", "spell_paladin_repent", "spell_item_whispers_of_aln"].contains(&script) && c.s("hook") != "apply"
        || script == "spell_warrior_flurry" && c.s("hook") == "apply"
    {
        head += &format!(" st={st}");
    }
    if c.radius.get() != 0.0 {
        head += &format!(" r={}", c.radius.get());
    }
    *state = st;
    let body = if texts.is_empty() {
        " -".to_owned()
    } else {
        format!(" {}", texts.join(" "))
    };
    format!("{head} |{body}")
}

#[test]
/** @brief Every case comes out as in C++. */
fn matches_cpp_proc_scripts() {
    let mut bad = Vec::new();
    let mut total = 0;
    for (line, want) in include_str!("script_cases.txt")
        .lines()
        .zip(include_str!("script_cpp.txt").lines())
    {
        total += 1;
        let got = answer(&Case::parse(line));
        if got != want {
            bad.push(format!(
                "case {total}: got  {got}\n          want {want}\n  {line}"
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {total} cases differ:\n{}",
        bad.len(),
        bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
}

/** @brief A custom base point as the harness prints it; `-` for the spell default (C++ nullptr). */
fn bp_text(bp: Option<i32>) -> String {
    bp.map_or_else(|| "-".to_owned(), |v| v.to_string())
}
