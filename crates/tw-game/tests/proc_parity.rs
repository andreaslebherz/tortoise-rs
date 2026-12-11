/*!
 * @brief L1 proc parity: `proc_event::is_triggered` and `can_trigger_by` give the same answers as the reference
 * `IsTriggeredAtSpellProcEvent` and `IsSpellProcEventCanTriggeredBy` for 4000 generated cases
 * (tools/oracle/proc_cases.py, answers in tests/proc_cpp.txt from tools/oracle/proc_kat.sh).
 */

use std::collections::HashMap;

use tw_common::rng::MtRand;
use tw_game::proc_event::{self, ProcEvent, ProcEvents, ProcOwner, ProcQuery, TriggerCheck};
use tw_game::spell::SpellEntry;

#[test]
/** @brief Every case comes out as in C++. */
fn matches_cpp_proc_checks() {
    let mut bad = Vec::new();
    let mut total = 0;
    for (case, want) in include_str!("proc_cases.txt").lines().zip(include_str!("proc_cpp.txt").lines()) {
        total += 1;
        let k: HashMap<&str, &str> = case.split(' ').map(|t| t.split_once('=').expect("key=value")).collect();
        let u = |key: &str| k.get(key).map_or(0u32, |v| v.parse().expect("u32"));
        let f = |key: &str| k.get(key).map_or(0f32, |v| v.parse().expect("f32"));
        let aura = SpellEntry {
            id: u("a_id"),
            spell_icon_id: u("a_icon"),
            spell_visual: u("a_vis"),
            proc_flags: u("a_flags"),
            proc_chance: u("a_chance"),
            equipped_item_class: k.get("a_eqc").map_or(-1, |v| v.parse().expect("eqc")),
            equipped_item_sub_class_mask: k.get("a_eqsub").map_or(0, |v| v.parse().expect("eqsub")),
            attributes_ex3: u("a_ex3"),
            effect_apply_aura_name: [u("a_aura0"), 0, 0],
            ..Default::default()
        };
        let mut events = ProcEvents::default();
        if k.contains_key("ev") {
            events.map.insert(
                aura.id,
                ProcEvent {
                    school_mask: u("e_school"),
                    family: u("e_fam"),
                    proc_flags: u("e_flags"),
                    proc_ex: u("e_ex"),
                    ppm_rate: f("e_ppm"),
                    custom_chance: f("e_chance"),
                    ..Default::default()
                },
            );
        }
        let proc = k.contains_key("ps").then(|| SpellEntry {
            id: u("p_id"),
            school: u("p_school"),
            spell_family_name: u("p_fam"),
            mechanic: u("p_mech"),
            attributes_ex3: u("p_ex3"),
            internal: u("p_int"),
            ..Default::default()
        });
        let att = u("att") as usize;
        let item = |slot: usize| -> Option<(i32, u32, bool)> {
            k.get(format!("w{slot}").as_str()).map(|v| {
                let p: Vec<u32> = v.split(':').map(|x| x.parse().expect("item")).collect();
                (p[0] as i32, p[1], p[2] != 0)
            })
        };
        let cm: Option<(i32, i32)> = k.get("cm").map(|v| {
            let p: Vec<i32> = v.split(':').map(|x| x.parse().expect("cm")).collect();
            (p[0], p[1])
        });
        let chance_mod = |c: &mut f32| {
            if let Some((flat, pct)) = cm {
                let pct = if *c == 0.0 { 0 } else { pct };
                let diff = *c * pct as f32 / 100.0 + flat as f32;
                *c += diff;
            }
        };
        let player = u("player") != 0;
        let owner = ProcOwner {
            is_player: player,
            extra_attacks: u("extra") != 0,
            attack_time: k.get(format!("at{att}").as_str()).map_or(2000, |v| v.parse().expect("at")),
            weapon: item(att),
            can_use_weapon: !k.contains_key("nouse"),
            shield: item(1),
            outdoors: !k.contains_key("indoors"),
            honor_or_xp_target: !k.contains_key("nohonor"),
            chance_mod: (player && cm.is_some()).then_some(&chance_mod as &dyn Fn(&mut f32)),
        };
        let q = ProcQuery {
            aura_spell: &aura,
            aura_on_caster: !k.contains_key("othercaster"),
            proc_spell: proc.as_ref(),
            proc_flag: u("pflag"),
            proc_extra: u("pex"),
            is_victim: u("victim") != 0,
            triggered_by_aura_or_item: u("trig") != 0,
            att: 0,
        };
        let mut rng = MtRand::from_seed(u("seed"));
        let r = match proc_event::is_triggered(&events, &owner, &q, &mut rng) {
            TriggerCheck::Failed => 0,
            TriggerCheck::RollFailed => 1,
            TriggerCheck::Ok => 2,
        };
        let row = events.get(aura.id);
        let flags = row.filter(|e| e.proc_flags != 0).map_or(aura.proc_flags, |e| e.proc_flags);
        let t = i32::from(proc_event::can_trigger_by(row, flags, proc.as_ref(), q.proc_flag, q.proc_extra));
        let got = format!("{r} {t}");
        if got != want {
            bad.push(format!("case {total}: got {got} want {want}\n  {case}"));
        }
    }
    assert!(bad.is_empty(), "{} of {total} cases differ:\n{}", bad.len(), bad.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}
