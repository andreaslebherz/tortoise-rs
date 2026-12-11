/*!
 * @brief L1 proc handler parity: `proc_handler::handle_holder` gives the same actions and charge drop as the
 * reference `Unit::HandleTriggers` with the `AuraProcHandler` table for 4000 generated holders
 * (tools/oracle/trigger_cases.py, answers in tests/trigger_cpp.txt from tools/oracle/trigger_kat.sh).
 */

use std::collections::{HashMap, HashSet};

use tw_common::rng::MtRand;
use tw_game::defines::attr::SPELL_ATTR_NEGATIVE;
use tw_game::proc_event::ProcEvent;
use tw_game::proc_handler::{self as ph, ProcAction, ProcAura, ProcContext, ProcHolder, ProcUnit};
use tw_game::spell::{SpellEntry, SpellStore};
use tw_game::spell_rules::SpellRules;

/** @brief One parsed case. */
struct Case {
    keys: HashMap<String, String>,
    auras: [Option<ProcAura>; 3],
    affects: Vec<(usize, u64)>,
    spells: Vec<(u32, bool)>,
    cooldowns: HashSet<u32>,
}

impl Case {
    fn parse(line: &str) -> Self {
        let mut c = Case { keys: HashMap::new(), auras: [None; 3], affects: Vec::new(), spells: Vec::new(), cooldowns: HashSet::new() };
        for t in line.split(' ') {
            let (k, v) = t.split_once('=').expect("key=value");
            let idx = || (k.as_bytes()[k.len() - 1] - b'0') as usize;
            if k.starts_with("aura") {
                let p: Vec<i64> = v.split(':').map(|x| x.parse().expect("aura")).collect();
                c.auras[idx()] = Some(ProcAura { aura_type: p[0] as u32, amount: p[1] as i32, misc: p[2] as i32 });
            } else if k.starts_with("affect") {
                c.affects.push((idx(), u64::from_str_radix(v, 16).expect("affect")));
            } else if k == "spell" {
                let (id, neg) = v.split_once(':').expect("spell");
                c.spells.push((id.parse().expect("id"), neg == "1"));
            } else if k == "cd" {
                c.cooldowns.insert(v.parse().expect("cd"));
            } else {
                c.keys.insert(k.to_owned(), v.to_owned());
            }
        }
        c
    }
    fn has(&self, k: &str) -> bool {
        self.keys.contains_key(k)
    }
    fn s(&self, k: &str) -> &str {
        self.keys.get(k).map_or("", String::as_str)
    }
    fn u(&self, k: &str) -> u32 {
        self.keys.get(k).map_or(0, |v| v.parse().expect("u32"))
    }
    fn i(&self, k: &str) -> i32 {
        self.keys.get(k).map_or(0, |v| v.parse().expect("i32"))
    }
    fn hex(&self, k: &str) -> u64 {
        self.keys.get(k).map_or(0, |v| u64::from_str_radix(v, 16).expect("hex"))
    }
    fn b(&self, k: &str) -> bool {
        self.s(k) == "1"
    }
}

/** @brief The text trigger_kat writes for one action; `victim` is the other unit's name. */
fn action(a: &ProcAction, victim: char) -> String {
    let name = |u: ProcUnit| match u {
        ProcUnit::Owner => 'O',
        ProcUnit::Victim => victim,
        ProcUnit::Unit(_) => '?',
    };
    match a {
        ProcAction::Cast { caster, target, spell, by_spell, cast_item } => format!("cast:{}:{}:{spell}:{by_spell}:{cast_item}", name(*caster), name(*target)),
        ProcAction::CastCustom { target, spell, bp, by_spell, cast_item, .. } => {
            format!("custom:{}:{spell}:{}:{}:{}:{by_spell}:{cast_item}", name(*target), bp_text(bp[0]), bp_text(bp[1]), bp_text(bp[2]))
        }
        ProcAction::RemoveFromStack { spell } => format!("unstack:{spell}"),
        ProcAction::AddToCurrentSpell { spell } => format!("addcur:{spell}"),
        ProcAction::TriggerDamage { spell, eff } => format!("damage:{spell}:{eff}"),
        ProcAction::RemoveByCasterSpell { spell, caster } => format!("removecaster:{spell}:{caster}"),
        ProcAction::RemoveSpell { spell } => format!("remove:O:{spell}"),
        ProcAction::RewardRage { amount } => format!("rage:{amount}"),
        ProcAction::Cooldown { spell, .. } => format!("cd:{spell}"),
        ProcAction::Despawn => "despawn".to_owned(),
        other => format!("{other:?}"),
    }
}

#[test]
/** @brief Every case comes out as in C++. */
fn matches_cpp_proc_handlers() {
    let mut bad = Vec::new();
    let mut total = 0;
    for (line, want) in include_str!("trigger_cases.txt").lines().zip(include_str!("trigger_cpp.txt").lines()) {
        total += 1;
        let c = Case::parse(line);
        let mut aura = SpellEntry {
            id: c.u("a_id"),
            spell_family_name: c.u("a_fam"),
            spell_family_flags: c.hex("a_ff"),
            spell_icon_id: c.u("a_icon"),
            spell_visual: c.u("a_vis"),
            attributes: c.u("a_attr"),
            target_aura_state: c.u("a_tas"),
            ..Default::default()
        };
        aura.effect_base_points[0] = c.i("a_bp0");
        for e in 0..3 {
            aura.effect_trigger_spell[e] = c.u(&format!("a_trig{e}"));
            aura.effect_item_type[e] = c.u(&format!("a_ii{e}"));
        }
        let mut store_spells: Vec<SpellEntry> =
            c.spells.iter().map(|&(id, neg)| SpellEntry { id, attributes: if neg { SPELL_ATTR_NEGATIVE } else { 0 }, ..Default::default() }).collect();
        store_spells.retain(|s| s.id != aura.id);
        store_spells.push(aura.clone());
        let store = SpellStore::from_spells(store_spells);
        let mut rules = SpellRules::default();
        for &(e, m) in &c.affects {
            rules.affects.insert((aura.id << 8) + e as u32, m);
        }
        let event = c.has("ev").then(|| {
            let p: Vec<&str> = c.s("ev").split(':').collect();
            let h = |i: usize| u64::from_str_radix(p[i], 16).expect("ev");
            ProcEvent {
                school_mask: p[0].parse().expect("school"),
                proc_ex: h(1) as u32,
                family_mask: [h(2), h(3), h(4)],
                cooldown: p[5].parse().expect("cooldown"),
                ..Default::default()
            }
        });
        let proc_spell = c.has("p_id").then(|| {
            let mut p = SpellEntry {
                id: c.u("p_id"),
                school: c.u("p_school"),
                spell_family_name: c.u("p_fam"),
                spell_family_flags: c.hex("p_ff"),
                mechanic: c.u("p_mech"),
                dmg_class: c.u("p_dc"),
                mana_cost: c.u("p_mana"),
                mana_cost_percentage: c.u("p_manapct"),
                internal: c.u("p_int"),
                effect_bonus_coefficient: [-1.0; 3],
                ..Default::default()
            };
            p.effect[0] = c.u("p_e0");
            p.effect_bonus_coefficient[0] = c.s("p_co0").parse().expect("co");
            p
        });
        let victim = c.s("victim");
        let hl20 = c.b("hl20") && victim != "none";
        let cooldowns = &c.cooldowns;
        let has_cooldown = |id: u32| cooldowns.contains(&id);
        let ctx = ProcContext {
            spells: &store,
            rules: &rules,
            proc_spell: proc_spell.as_ref(),
            proc_cast_time: c.u("p_ct"),
            proc_flag: c.u("flag"),
            proc_extra: c.u("ex"),
            amount: c.u("amount"),
            original_amount: c.i("orig"),
            owner_is_player: c.b("o_player"),
            owner_is_creature: c.b("o_creature"),
            owner_alive: c.b("o_alive"),
            owner_level: c.u("o_level"),
            owner_uses_rage: c.b("o_rage"),
            owner_max_health: c.u("o_maxhp"),
            owner_has_mage_armor: c.b("o_armor"),
            owner_casting: c.b("o_casting"),
            victim_exists: victim != "none",
            victim_alive: if victim == "self" { c.b("o_alive") } else { c.b("v_alive") },
            victim_is_owner: victim == "self",
            target_healthless_20: hl20,
            has_cooldown: &has_cooldown,
            world: &tw_game::scripts::spells::NoWorld,
        };
        let charges = c.u("charges");
        let holder = ProcHolder {
            spell: &aura,
            caster: u64::from(c.u("caster")),
            cast_item: u64::from(c.u("item")),
            charges,
            auras: c.auras,
            event: event.as_ref(),
            script_state: 0,
        };
        let mut rng = MtRand::from_seed(c.u("seed"));
        let out = ph::handle_holder(&ctx, &holder, event.map_or(0, |e| e.cooldown), &mut rng);
        let vname = match victim {
            "self" => 'O',
            "none" => '-',
            _ => 'V',
        };
        let mut texts: Vec<String> = out.actions.iter().map(|a| action(a, vname)).collect();
        if out.drop_charge && charges == 1 {
            texts.push(format!("remove:O:{}", aura.id));
        }
        let got = format!("{} | {}", if texts.is_empty() { " -".to_owned() } else { format!(" {}", texts.join(" ")) }, i32::from(out.drop_charge));
        if got != want {
            bad.push(format!("case {total}: got {got}\n          want {want}\n  {line}"));
        }
    }
    assert!(bad.is_empty(), "{} of {total} cases differ:\n{}", bad.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}

/** @brief A custom base point as the harness prints it; `-` for the spell default (C++ nullptr). */
fn bp_text(bp: Option<i32>) -> String {
    bp.map_or_else(|| "-".to_owned(), |v| v.to_string())
}
