/*!
 * @brief L1 melee parity: `melee::calculate` and the chance functions give the same hit info, outcome, damage,
 * victim state, blocked amount, clean damage and chances (bit for bit) as the reference `CalculateMeleeDamage` for 3000
 * generated swings (cases from tools/oracle/melee_cases.py, answers in tests/melee_cpp.txt from
 * tools/oracle/melee_kat.sh). The unit inputs map onto a `Combatant` the way mangosd-rs builds one.
 */

use std::collections::HashMap;

use tw_common::rng::MtRand;
use tw_game::melee::{self, AuraMod, Combatant, Outcome};

/** @brief World boss level difference of the harness (`WorldBossLevelDiff`). */
const BOSS_LEVEL_DIFF: u32 = 3;

/** @brief Wand users: priest, mage, warlock. */
const CLASSMASK_WAND_USERS: u32 = (1 << 4) | (1 << 7) | (1 << 8);

/** @brief One parsed side of a case. */
struct Side {
    keys: HashMap<String, String>,
    auras: Vec<AuraMod>,
}

impl Side {
    fn parse(tokens: &[&str]) -> Self {
        let mut keys = HashMap::new();
        let mut auras = Vec::new();
        for t in tokens {
            let (k, v) = t.split_once('=').expect("key=value");
            if k == "aura" {
                let p: Vec<i64> = v.split(':').map(|x| x.parse().expect("aura")).collect();
                auras.push(AuraMod { aura_type: p[0] as u32, misc: p[1] as i32, amount: p[2] as i32, spell: p[3] as u32, ..Default::default() });
            } else {
                keys.insert(k.to_owned(), v.to_owned());
            }
        }
        Self { keys, auras }
    }
    fn u(&self, k: &str, default: u32) -> u32 {
        self.keys.get(k).map_or(default, |v| v.parse().expect("u32"))
    }
    fn i(&self, k: &str) -> i32 {
        self.keys.get(k).map_or(0, |v| v.parse().expect("i32"))
    }
    fn f(&self, k: &str, default: f32) -> f32 {
        self.keys.get(k).map_or(default, |v| v.parse().expect("f32"))
    }
    fn b(&self, k: &str) -> bool {
        self.keys.get(k).is_some_and(|v| v == "1")
    }
}

/** @brief The combatant of one side, facing an opponent of `other_level`. */
fn combatant(s: &Side, other_level: u32) -> Combatant {
    let level = s.u("level", 1);
    let player = s.b("player");
    let has_weapon = [s.b("w0"), s.b("w1"), s.b("w2")];
    let level_for_target =
        if !player && !s.b("pet") && s.b("boss") { (other_level + BOSS_LEVEL_DIFF).clamp(1, 255) } else { level };
    let weapon_skill: [u32; 3] = std::array::from_fn(|att| {
        if !player {
            level_for_target * 5
        } else if att != 0 && !has_weapon[att] {
            0
        } else if s.b("feral") {
            level * 5
        } else {
            s.u(&format!("ws{att}"), 5)
        }
    });
    let xflags = s.u("xflags", 0);
    Combatant {
        guid: 0,
        is_player: player,
        is_pet: s.b("pet"),
        is_totem: s.b("totem"),
        level,
        level_for_target,
        weapon_skill,
        defense_skill: if player { s.u("def", 5) } else { level_for_target * 5 },
        standing: s.keys.get("standing").is_none_or(|v| v == "1"),
        evading: s.b("evading"),
        cannot_defend: s.b("casting") || s.b("stunned"),
        crit_pct: [s.f("crit", 0.0), s.f("crit", 0.0), s.f("critr", 0.0)],
        dodge_pct: s.f("dodge", 0.0),
        parry_pct: s.f("parry", 0.0),
        block_pct: s.f("block", 0.0),
        can_parry: s.b("canparry") && (has_weapon[0] || has_weapon[1]),
        can_block: s.b("canblock") && s.b("shield"),
        shield_block_value: s.u("sbv", 0),
        has_offhand_weapon: s.b("dw"),
        wand_user: s.u("cmask", 1) & CLASSMASK_WAND_USERS != 0,
        damage: std::array::from_fn(|i| (s.f(&format!("min{i}"), 0.0), s.f(&format!("max{i}"), 0.0))),
        armor: s.i("armor"),
        no_parry: xflags & 0x4 != 0,
        no_block: xflags & 0x10 != 0,
        no_crush: xflags & 0x20 != 0,
        always_crush: xflags & 0x2000 != 0,
        melee_school_mask: s.u("school", 1),
        creature_type: s.u("ctype", 7),
        attack_time: std::array::from_fn(|i| s.u(&format!("at{i}"), 2000)),
        damage_total_pct: std::array::from_fn(|i| s.f(&format!("pct{i}"), 1.0)),
        immune_school_mask: s.u("immune", 0),
        resistances: std::array::from_fn(|i| if i == 0 { s.i("armor") } else { s.i(&format!("res{i}")) }),
        aura_mods: s.auras.clone(),
        ..Default::default()
    }
}

/** @brief C++ `MeleeHitOutcome` value. */
fn outcome_index(o: Outcome) -> u32 {
    match o {
        Outcome::Immune | Outcome::Evade => 0,
        Outcome::Miss => 1,
        Outcome::Dodge => 2,
        Outcome::Block => 3,
        Outcome::Parry => 4,
        Outcome::Glancing => 5,
        Outcome::Crit => 6,
        Outcome::Crushing => 7,
        Outcome::Normal => 8,
    }
}

#[test]
/** @brief Every swing comes out as in C++. */
fn matches_cpp_melee() {
    let mut bad = Vec::new();
    let mut total = 0;
    for (case, want) in include_str!("melee_cases.txt").lines().zip(include_str!("melee_cpp.txt").lines()) {
        total += 1;
        let tokens: Vec<&str> = case.split(' ').collect();
        let seed: u32 = tokens[0].parse().expect("seed");
        let att: usize = tokens[1].parse().expect("att");
        let bar = tokens.iter().position(|t| *t == "|").expect("bar");
        let sa = Side::parse(&tokens[2..bar]);
        let sv = Side::parse(&tokens[bar + 1..]);
        let a = combatant(&sa, sv.u("level", 1));
        let v = combatant(&sv, sa.u("level", 1));
        let from_behind = sv.b("behind");
        let hex = |f: f32| format!("{:08x}", f.to_bits());
        let mut rng = MtRand::from_seed(seed);
        let r = melee::calculate(&a, &v, att, from_behind, &mut rng);
        let got = format!(
            "{} {} {} {} {} {} {} {} {} {} {} {}",
            r.hit_info,
            outcome_index(r.outcome),
            r.damage,
            r.target_state,
            r.blocked,
            r.clean_damage,
            r.resist,
            hex(melee::miss_chance(&a, &v, att)),
            hex(melee::crit_chance(&a, &v, att)),
            hex(melee::dodge_chance(&v)),
            hex(melee::parry_chance(&v)),
            hex(melee::block_chance(&v)),
        );
        if got != want {
            bad.push(format!("case {total}: got {got}\n          want {want}\n  {case}"));
        }
    }
    assert!(bad.is_empty(), "{} of {total} swings differ:\n{}", bad.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}
