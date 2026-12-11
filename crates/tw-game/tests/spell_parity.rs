/*!
 * @brief L1 spell parity: `spell_damage` gives the same magic hit chance, hit roll, crit roll, damage done and
 * taken (direct and DoT), crit damage, healing done and taken, cast time for bonus, max ticks and default
 * coefficients (bit for bit) as the reference functions for 3000 generated cases (tools/oracle/spell_cases.py,
 * answers in tests/spell_cpp.txt from tools/oracle/spell_kat.sh).
 */

use std::collections::HashMap;

use tw_common::rng::MtRand;
use tw_game::melee::{AuraMod, Combatant};
use tw_game::spell::{SpellEntry, SpellStore};
use tw_game::spell_damage::{self as sd, CasterExtra, SpellTiming};

/** @brief World boss level difference of the harness (`WorldBossLevelDiff`). */
const BOSS_LEVEL_DIFF: u32 = 3;

/** @brief Spell mod totals per operation: (flat, pct). */
type Mods = HashMap<u32, (i32, i32)>;

/** @brief One parsed unit of a case. */
struct Side {
    keys: HashMap<String, String>,
    auras: Vec<AuraMod>,
    /** @brief Aura spell id -> (equipped item class, inventory type mask). */
    aura_spells: Vec<(u32, i32, i32)>,
    mods: Mods,
}

impl Side {
    fn parse(tokens: &[&str]) -> Self {
        let mut keys = HashMap::new();
        let mut auras = Vec::new();
        let mut aura_spells = Vec::new();
        let mut mods = HashMap::new();
        for t in tokens {
            let (k, v) = t.split_once('=').expect("key=value");
            match k {
                "aura" => {
                    let p: Vec<&str> = v.split(':').collect();
                    let n = |i: usize| -> i64 { p[i].parse().expect("aura") };
                    let hex = |i: usize| p.get(i).map_or(0, |x| u64::from_str_radix(x, 16).expect("hex"));
                    auras.push(AuraMod {
                        aura_type: n(0) as u32,
                        misc: n(1) as i32,
                        amount: n(2) as i32,
                        spell: n(3) as u32,
                        family: n(6) as u32,
                        family_flags: hex(7),
                        affect: hex(10),
                    });
                    aura_spells.push((n(3) as u32, n(4) as i32, n(5) as i32));
                }
                "mod" => {
                    let p: Vec<i32> = v.split(':').map(|x| x.parse().expect("mod")).collect();
                    mods.insert(p[0] as u32, (p[1], p[2]));
                }
                _ => {
                    keys.insert(k.to_owned(), v.to_owned());
                }
            }
        }
        Self { keys, auras, aura_spells, mods }
    }
    fn u(&self, k: &str, default: u32) -> u32 {
        self.keys.get(k).map_or(default, |v| v.parse().expect("u32"))
    }
    fn i(&self, k: &str) -> i32 {
        self.keys.get(k).map_or(0, |v| v.parse().expect("i32"))
    }
    fn f(&self, k: &str) -> f32 {
        self.keys.get(k).map_or(0.0, |v| v.parse().expect("f32"))
    }
    fn b(&self, k: &str) -> bool {
        self.keys.get(k).is_some_and(|v| v == "1")
    }
}

/** @brief The combatant of one side, facing an opponent of `other_level`. */
fn combatant(s: &Side, other_level: u32) -> Combatant {
    let level = s.u("level", 1);
    let player = s.b("player");
    let level_for_target = if !player && s.b("boss") { (other_level + BOSS_LEVEL_DIFF).clamp(1, 255) } else { level };
    Combatant {
        is_player: player,
        level,
        level_for_target,
        weapon_skill: [level_for_target * 5; 3],
        defense_skill: level_for_target * 5,
        standing: true,
        evading: s.b("evading"),
        dead: s.keys.get("alive").is_some_and(|v| v == "0"),
        intellect: s.f("st3"),
        spirit: s.f("st4"),
        armor: s.i("armor"),
        melee_school_mask: s.u("mschool", 1),
        creature_type: s.u("ctype", 7),
        resistances: std::array::from_fn(|i| if i == 0 { s.i("armor") } else { s.i(&format!("res{i}")) }),
        aura_mods: s.auras.clone(),
        ..Default::default()
    }
}

/** @brief The spell of a case. */
fn spell(tokens: &[&str]) -> (SpellEntry, SpellTiming, bool, bool) {
    let mut s = SpellEntry { equipped_item_class: -1, effect_bonus_coefficient: [-1.0; 3], dmg_multiplier: [1.0; 3], ..Default::default() };
    let (mut timing, mut positive, mut aoe) = (SpellTiming::default(), false, false);
    for t in tokens {
        let (k, v) = t.split_once('=').expect("key=value");
        let u = || -> u32 { v.parse().expect("u32") };
        let idx = || -> usize { (k.as_bytes()[k.len() - 1] - b'0') as usize };
        match k {
            "id" => s.id = u(),
            "school" => s.school = u(),
            "dispel" => s.dispel = u(),
            "mech" => s.mechanic = u(),
            "a0" => s.attributes = u(),
            "a1" => s.attributes_ex = u(),
            "a2" => s.attributes_ex2 = u(),
            "a3" => s.attributes_ex3 = u(),
            "a4" => s.attributes_ex4 = u(),
            "slvl" => s.spell_level = u(),
            "range" => s.range_index = u(),
            "eqc" => s.equipped_item_class = v.parse().expect("eqc"),
            "eqsub" => s.equipped_item_sub_class_mask = v.parse().expect("eqsub"),
            "eqinv" => s.equipped_item_inventory_type_mask = v.parse().expect("eqinv"),
            "fam" => s.spell_family_name = u(),
            "ff" => s.spell_family_flags = u64::from_str_radix(v, 16).expect("ff"),
            "dc" => s.dmg_class = u(),
            "custom" => s.custom = u(),
            "ct" => timing.cast = u(),
            "dur" => timing.duration = v.parse().expect("dur"),
            "pos" => positive = v == "1",
            "aoe" => aoe = v == "1",
            "bin" => s.is_binary = v == "1",
            _ if k.starts_with("ta") => s.effect_implicit_target_a[idx()] = u(),
            _ if k.starts_with("tb") => s.effect_implicit_target_b[idx()] = u(),
            _ if k.starts_with("au") => s.effect_apply_aura_name[idx()] = u(),
            _ if k.starts_with("amp") => s.effect_amplitude[idx()] = u(),
            _ if k.starts_with("co") => s.effect_bonus_coefficient[idx()] = v.parse().expect("co"),
            _ if k.starts_with('e') => s.effect[idx()] = u(),
            _ => panic!("unknown spell key {k}"),
        }
    }
    (s, timing, positive, aoe)
}

/** @brief `Player::ApplySpellMod` value part over the harness totals. */
fn apply_mod(mods: &Mods, s: &SpellEntry, op: u32, v: &mut f32) {
    use tw_game::defines::attr_ex3::SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS;
    if s.attributes_ex3 & SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS != 0 {
        return;
    }
    let Some(&(flat, pct)) = mods.get(&op) else { return };
    let pct = if *v == 0.0 { 0 } else { pct };
    let diff = *v * pct as f32 / 100.0 + flat as f32;
    *v += diff;
}

#[test]
/** @brief Every case comes out as in C++. */
fn matches_cpp_spell_formulas() {
    let mut bad = Vec::new();
    let mut total = 0;
    for (case, want) in include_str!("spell_cases.txt").lines().zip(include_str!("spell_cpp.txt").lines()) {
        total += 1;
        let tokens: Vec<&str> = case.split(' ').collect();
        let seed: u32 = tokens[0].parse().expect("seed");
        let amount: i32 = tokens[1].parse().expect("amount");
        let eff: usize = tokens[2].parse().expect("eff");
        let bars: Vec<usize> = tokens.iter().enumerate().filter(|(_, t)| **t == "|").map(|(i, _)| i).collect();
        let sa = Side::parse(&tokens[bars[0] + 1..bars[1]]);
        let sv = Side::parse(&tokens[bars[1] + 1..bars[2]]);
        let (s, timing, positive, aoe) = spell(&tokens[bars[2] + 1..]);
        let a = combatant(&sa, sv.u("level", 1));
        let v = combatant(&sv, sa.u("level", 1));
        let store = SpellStore::from_spells(
            sa.aura_spells
                .iter()
                .chain(&sv.aura_spells)
                .map(|&(id, eqc, inv)| SpellEntry { id, equipped_item_class: eqc, equipped_item_inventory_type_mask: inv, ..Default::default() })
                .collect(),
        );
        let a_mod = |op: u32, x: &mut f32| apply_mod(&sa.mods, &s, op, x);
        let v_mod = |op: u32, x: &mut f32| apply_mod(&sv.mods, &s, op, x);
        let xa = CasterExtra { class: sa.u("cls", 1) as u8, spell_mod: &a_mod };
        let xv = CasterExtra { class: sv.u("cls", 1) as u8, spell_mod: &v_mod };
        let x = a.is_player.then_some(&xa);
        let xv = v.is_player.then_some(&xv);
        let rank_mod = if a.is_player { 1.0 } else { 1.0 + 0.25 * sa.u("rank", 0) as f32 };

        let hit_chance = sd::magic_hit_chance(&a, x, &v, &s, aoe);
        let mut rng = MtRand::from_seed(seed);
        let hit = sd::magic_spell_hit_result(&a, x, &v, &s, aoe, &mut rng);
        let crit = if s.dmg_class <= sd::SPELL_DAMAGE_CLASS_MAGIC {
            let mut rng = MtRand::from_seed(seed.wrapping_add(1));
            i32::from(sd::is_spell_crit(&a, x, &v, &s, positive, &mut rng))
        } else {
            -1
        };
        let base = amount as u32;
        let done = sd::bonus_done(&a, x, &v, &s, &store, timing, eff, base, rank_mod, false);
        let taken = sd::bonus_taken(xv, &v, &s, timing, eff, done, aoe, false);
        let crit_damage = sd::crit_bonus(&a, x, &v, &s, taken);
        let dot_done = sd::bonus_done(&a, x, &v, &s, &store, timing, eff, base, rank_mod, true);
        let dot_taken = sd::bonus_taken(xv, &v, &s, timing, eff, dot_done, aoe, true);
        let heal_done = sd::heal_done(&a, x, &v, &s, timing, eff, amount);
        let heal_taken = sd::heal_taken(xv, &v, &s, timing, eff, heal_done);
        let hex = |f: f32| format!("{:08x}", f.to_bits());
        let got = format!(
            "{hit_chance} {hit} {crit} {done} {taken} {crit_damage} {dot_done} {dot_taken} {heal_done} {heal_taken} {} {} {} {} {}",
            sd::cast_time_for_bonus(&s, timing, false),
            sd::cast_time_for_bonus(&s, timing, true),
            sd::aura_max_ticks(&s, timing.duration),
            hex(sd::default_coefficient(&s, timing, false)),
            hex(sd::default_coefficient(&s, timing, true)),
        );
        if got != want {
            bad.push(format!("case {total}: got {got}\n          want {want}\n  {case}"));
        }
    }
    assert!(bad.is_empty(), "{} of {total} cases differ:\n{}", bad.len(), bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}
