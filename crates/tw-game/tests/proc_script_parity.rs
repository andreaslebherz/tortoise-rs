/*!
 * @brief L1 proc script parity: `scripts::spells::{on_proc, on_check_proc}` give the same result, script state,
 * target search radius and casts as the reference scripts/spells hooks for 3000 generated cases
 * (tools/oracle/script_cases.py, answers in tests/script_cpp.txt from tools/oracle/script_kat.sh).
 */

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use tw_common::rng::MtRand;
use tw_game::proc_event::{ProcQuery, TriggerCheck};
use tw_game::proc_handler::{ProcAction, ProcAura, ProcContext, ProcHolder, ProcResult, ProcUnit};
use tw_game::scripts::spells::{self, ProcWorld};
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
}

impl Case {
    fn parse(line: &str) -> Self {
        let mut c = Case::default();
        for t in line.split(' ') {
            let (k, v) = t.split_once('=').expect("key=value");
            match k {
                "o_aura" => drop(c.owner_auras.insert(v.parse().expect("aura"))),
                "v_aura" => drop(c.victim_auras.insert(v.parse().expect("aura"))),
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
        match unit {
            ProcUnit::Owner => self.owner_auras.contains(&spell),
            ProcUnit::Victim => self.victim_auras.contains(&spell),
            ProcUnit::Unit(_) => false,
        }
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
}

/** @brief The text script_kat writes for one cast. */
fn action(a: &ProcAction) -> String {
    let name = |u: ProcUnit| match u {
        ProcUnit::Owner => 'O',
        ProcUnit::Victim => 'V',
        ProcUnit::Unit(_) => 'E',
    };
    match a {
        ProcAction::Cast {
            caster,
            target,
            spell,
            by_spell,
            ..
        } => format!(
            "cast:{}:{}:{spell}:{by_spell}",
            name(*caster),
            name(*target)
        ),
        ProcAction::CastCustom {
            caster,
            target,
            spell,
            bp,
            by_spell,
            ..
        } => {
            format!(
                "custom:{}:{}:{spell}:{}:{by_spell}",
                name(*caster),
                name(*target),
                bp[0]
            )
        }
        other => format!("{other:?}"),
    }
}

/** @brief The case's Rust answer in script_kat's format. */
fn answer(c: &Case) -> String {
    let script = c.s("script");
    let eff = c.u("eff") as usize;
    let mut aura_spell = SpellEntry {
        id: c.u("a_id"),
        script_name: script.to_owned(),
        ..Default::default()
    };
    aura_spell.effect_trigger_spell[eff] = c.u("a_trig");
    let proc_spell = c.keys.contains_key("p_id").then(|| SpellEntry {
        id: c.u("p_id"),
        spell_family_name: c.u("p_fam"),
        spell_family_flags: u64::from_str_radix(c.s("p_ff"), 16).expect("p_ff"),
        internal: c.u("p_int"),
        ..Default::default()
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
    let state = c.u("state");
    let mut texts = Vec::new();
    let mut st = state;
    let res = if c.s("hook") == "check" {
        let q = ProcQuery {
            aura_spell: &aura_spell,
            aura_on_caster: false,
            proc_spell: proc_spell.as_ref(),
            proc_flag: c.u("flag"),
            proc_extra: c.u("ex"),
            is_victim: false,
            triggered_by_aura_or_item: false,
        };
        match spells::on_check_proc(&aura_spell, &q, state, &maps) {
            None => "none",
            Some((check, new)) => {
                st = new.unwrap_or(state);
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
            owner_is_player: true,
            owner_is_creature: false,
            owner_alive: true,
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
            misc: 0,
        };
        let mut auras = [None; 3];
        auras[eff] = Some(aura);
        let h = ProcHolder {
            spell: &aura_spell,
            caster: u64::from(c.u("caster")),
            cast_item: 0,
            charges: 0,
            auras,
            event: None,
        };
        let mut out = Vec::new();
        let r = spells::on_proc(&ctx, &h, eff, &aura, &mut MtRand::from_seed(1), &mut out);
        texts = out.iter().map(action).collect();
        match r {
            None => "none",
            Some(ProcResult::Ok) => "ok",
            Some(ProcResult::Failed) => "failed",
            Some(ProcResult::CantTrigger) => "cant",
        }
    };
    let mut head = res.to_owned();
    if script == "spell_priest_book_of_prayer" {
        head += &format!(" st={st}");
    }
    if c.radius.get() != 0.0 {
        head += &format!(" r={}", c.radius.get());
    }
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
