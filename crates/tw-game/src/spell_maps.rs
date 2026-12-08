/*!
 * @brief Spell relations the C++ `SpellMgr`/`ObjectMgr` derive at load: rank chains (`LoadSpellChains`), spells
 * that teach skills or other spells (`LoadSpellLearnSkills`, `LoadSpellLearnSpells`), skill line abilities
 * (`skill_line_ability`), skill race/class rules (SkillRaceClassInfo.dbc + `skill_race_class_info_mod`) and
 * talent positions (Talent.dbc).
 *
 * C++ multimaps keep insertion order inside a key; the `Vec`s here do the same.
 */

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use crate::data::open_dbc;
use tw_db::CRow;
use tw_db::mysql::Pool;
use tw_db::mysql::prelude::Queryable;

use crate::defines::effect::*;
use crate::defines::target::*;
use crate::spell::{MAX_EFFECT_INDEX, SpellEntry, SpellStore};

/** @brief `SKILL_RIDING`: its learn node starts at the full step value. */
pub const SKILL_RIDING: u32 = 762;

/** @brief `SpellChainNode`. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChainNode {
    pub prev: u32,
    pub first: u32,
    pub rank: u8,
    pub req: u32,
}

/** @brief `SpellLearnSkillNode`. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LearnSkill {
    pub skill: u16,
    pub step: u16,
    pub value: u16,
    pub max_value: u16,
}

/** @brief `SpellLearnSpellNode`. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LearnSpell {
    pub spell: u32,
    pub active: bool,
    pub auto_learned: bool,
}

/** @brief `SkillLineAbilityEntry` (row of `skill_line_ability`). */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillLineAbility {
    pub id: u32,
    pub skill_id: u32,
    pub spell_id: u32,
    pub race_mask: u32,
    pub class_mask: u32,
    pub req_skill_value: u32,
    pub forward_spell_id: u32,
    pub learn_on_get_skill: u32,
    pub max_value: u32,
    pub min_value: u32,
    pub req_train_points: u32,
}

/** @brief `SkillRaceClassInfoEntry`. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillRaceClassInfo {
    pub skill_id: u32,
    pub race_mask: u32,
    pub class_mask: u32,
    pub flags: u32,
    pub req_level: u32,
    pub skill_tier_id: u32,
}

/** @brief `TalentEntry` fields the spell book needs. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Talent {
    pub id: u32,
    pub tab: u32,
    pub rank_id: [u32; 5],
    pub depends_on_spell: u32,
}

/** @brief `SkillLineEntry` fields the spell book needs. */
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillLine {
    pub id: u32,
    pub category: i32,
}

/** @brief Everything above, keyed by spell or skill id. */
#[derive(Default)]
pub struct SpellMaps {
    pub chains: HashMap<u32, ChainNode>,
    /** @brief `mSpellChainsNext`: prev or req spell -> following spells. */
    pub chains_next: BTreeMap<u32, Vec<u32>>,
    pub learn_skills: BTreeMap<u32, LearnSkill>,
    pub learn_spells: BTreeMap<u32, Vec<LearnSpell>>,
    pub abilities: Vec<SkillLineAbility>,
    /** @brief Indexes into `abilities`, by spell id and by skill id, in row id order. */
    pub abilities_by_spell: HashMap<u32, Vec<usize>>,
    pub abilities_by_skill: HashMap<u32, Vec<usize>>,
    pub race_class_info: BTreeMap<u32, Vec<SkillRaceClassInfo>>,
    pub talents: BTreeMap<u32, Talent>,
    /** @brief spell -> (talent id, rank index 0..4). */
    pub talent_pos: HashMap<u32, (u32, u8)>,
    pub skill_lines: HashMap<u32, SkillLine>,
    /** @brief Item template ids (for `IsSpellValid`). */
    pub items: HashSet<u32>,
}

impl SpellMaps {
    /** @brief Loads in C++ order: abilities, race/class info, talents, chains, learn skills, learn spells. */
    pub fn load(dbc_dir: &Path, world: &Pool, spells: &SpellStore) -> Result<Self, String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let mut c = world.get_conn().map_err(e)?;
        let mut m = SpellMaps::default();

        let skill_dbc = open_dbc(dbc_dir, "SkillLine.dbc")?;
        for r in 0..skill_dbc.len() {
            let id = skill_dbc.u32(r, 0);
            m.skill_lines.insert(id, SkillLine { id, category: skill_dbc.u32(r, 1) as i32 });
        }

        // ObjectMgr::LoadSkillLineAbility + SpellMgr::LoadSkillLineAbilityMaps (row id order).
        let mut rows: Vec<SkillLineAbility> = Vec::new();
        for row in c.query_iter("SELECT * FROM skill_line_ability").map_err(e)? {
            let r = CRow::new(row.map_err(e)?);
            rows.push(SkillLineAbility {
                id: r.u32(0),
                skill_id: r.u32(1),
                spell_id: r.u32(2),
                race_mask: r.u32(3),
                class_mask: r.u32(4),
                req_skill_value: r.u32(5),
                forward_spell_id: r.u32(6),
                learn_on_get_skill: r.u32(7),
                max_value: r.u32(8),
                min_value: r.u32(9),
                req_train_points: r.u32(10),
            });
        }
        rows.sort_by_key(|a| a.id);
        rows.dedup_by_key(|a| a.id);
        for (i, a) in rows.iter().enumerate() {
            m.abilities_by_spell.entry(a.spell_id).or_default().push(i);
            m.abilities_by_skill.entry(a.skill_id).or_default().push(i);
        }
        m.abilities = rows;

        m.load_race_class_info(dbc_dir, &mut c)?;

        let talent_dbc = open_dbc(dbc_dir, "Talent.dbc")?;
        for r in 0..talent_dbc.len() {
            let t = Talent {
                id: talent_dbc.u32(r, 0),
                tab: talent_dbc.u32(r, 1),
                rank_id: std::array::from_fn(|j| talent_dbc.u32(r, 4 + j)),
                depends_on_spell: talent_dbc.u32(r, 20),
            };
            m.talents.insert(t.id, t);
        }
        for t in m.talents.values() {
            for (j, &spell) in t.rank_id.iter().enumerate() {
                if spell != 0 {
                    m.talent_pos.insert(spell, (t.id, j as u8));
                }
            }
        }

        m.items = c.query("SELECT entry FROM item_template").map_err(e)?.into_iter().collect();

        m.load_chains(&mut c, spells)?;
        m.load_learn_skills(spells);
        m.load_learn_spells(&mut c, spells)?;
        Ok(m)
    }

    /** @brief `LoadSkillRaceClassInfoMap`: DBC rows by id, a mod row replaces its id (or adds one at the end). */
    fn load_race_class_info(&mut self, dbc_dir: &Path, c: &mut tw_db::mysql::PooledConn) -> Result<(), String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let dbc = open_dbc(dbc_dir, "SkillRaceClassInfo.dbc")?;
        let mut by_id: BTreeMap<u32, SkillRaceClassInfo> = BTreeMap::new();
        for r in 0..dbc.len() {
            by_id.insert(
                dbc.u32(r, 0),
                SkillRaceClassInfo {
                    skill_id: dbc.u32(r, 1),
                    race_mask: dbc.u32(r, 2),
                    class_mask: dbc.u32(r, 3),
                    flags: dbc.u32(r, 4),
                    req_level: dbc.u32(r, 5),
                    skill_tier_id: dbc.u32(r, 6),
                },
            );
        }
        let mut overrides: BTreeMap<u32, SkillRaceClassInfo> = BTreeMap::new();
        let rows: Vec<CRow> = c
            .query_iter(
                "SELECT Id, SkillLineDbcRecord, RaceMask, ClassMask, Flags, MinLevel, SkillTierId, SkillCostIndex \
                 FROM skill_race_class_info_mod ORDER BY Id",
            )
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for r in rows {
            let id = r.u32(0);
            let base = by_id.get(&id).copied();
            let mut info = base.unwrap_or_default();
            let (mut missing, mut invalid) = (false, false);
            {
                let mut apply = |field: &mut u32, i: usize| {
                    let v = r.i32(i);
                    if v == -1 {
                        missing |= base.is_none();
                    } else if v < 0 {
                        invalid = true;
                    } else {
                        *field = v as u32;
                    }
                };
                apply(&mut info.skill_id, 1);
                apply(&mut info.race_mask, 2);
                apply(&mut info.class_mask, 3);
                apply(&mut info.flags, 4);
                apply(&mut info.req_level, 5);
                apply(&mut info.skill_tier_id, 6);
            }
            if r.i32(7) != -1 || missing || invalid || !self.skill_lines.contains_key(&info.skill_id) {
                continue;
            }
            overrides.insert(id, info);
        }
        let max = by_id.keys().next_back().map_or(0, |m| m + 1);
        for i in 0..max {
            if let Some(o) = overrides.remove(&i) {
                self.race_class_info.entry(o.skill_id).or_default().push(o);
                continue;
            }
            let Some(info) = by_id.get(&i) else { continue };
            if !self.skill_lines.contains_key(&info.skill_id) {
                continue;
            }
            self.race_class_info.entry(info.skill_id).or_default().push(*info);
        }
        for o in overrides.into_values() {
            self.race_class_info.entry(o.skill_id).or_default().push(o);
        }
        Ok(())
    }

    /** @brief `LoadSpellChains`: multi-rank talents, skill ability forwards, then `spell_chain` rows. */
    fn load_chains(&mut self, c: &mut tw_db::mysql::PooledConn, spells: &SpellStore) -> Result<(), String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let exists = |id: u32| spells.get(id).is_some();
        for t in self.talents.values() {
            if t.rank_id[1] == 0 {
                continue;
            }
            for (j, &spell) in t.rank_id.iter().enumerate() {
                if spell == 0 || !exists(spell) {
                    continue;
                }
                let prev = if j > 0 { t.rank_id[j - 1] } else { 0 };
                self.chains.insert(spell, ChainNode { prev, first: t.rank_id[0], rank: j as u8 + 1, req: 0 });
            }
        }
        // Skill ability forwards. The C++ walks a multimap by spell id; the result does not depend on the
        // order (conflicts assert), so a sorted walk gives the same chains.
        let mut prev_ranks: BTreeMap<u32, u32> = BTreeMap::new();
        let mut spell_ids: Vec<u32> = self.abilities_by_spell.keys().copied().collect();
        spell_ids.sort_unstable();
        for spell_id in spell_ids {
            for &ai in &self.abilities_by_spell[&spell_id] {
                if !exists(spell_id) {
                    continue;
                }
                let mut forward = self.abilities[ai].forward_spell_id;
                // Herb Gathering (Apprentice) has no forward in pre-3.x data.
                if spell_id == 2366 {
                    forward = 2368;
                }
                // Seal of Righteousness 20154 would show twice in the spell book.
                if spell_id == 20154 || forward == 0 || !exists(forward) {
                    continue;
                }
                if !self.abilities_by_spell.contains_key(&forward)
                    || self.chains.contains_key(&forward)
                    || prev_ranks.contains_key(&forward)
                {
                    continue;
                }
                if let Some(p) = self.chains.get(&spell_id).copied() {
                    self.chains.insert(forward, ChainNode { prev: spell_id, first: p.first, rank: p.rank + 1, req: 0 });
                    continue;
                }
                prev_ranks.insert(forward, spell_id);
            }
        }
        while let Some((&spell, &prev)) = prev_ranks.iter().next() {
            prev_ranks.remove(&spell);
            Self::chain_helper(&mut self.chains, &prev_ranks, spell, prev, 30);
        }
        let rows: Vec<CRow> = c
            .query_iter("SELECT spell_id, prev_spell, first_spell, `rank`, req_spell FROM spell_chain")
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for r in rows {
            let id = r.u32(0);
            let node = ChainNode { prev: r.u32(1), first: r.u32(2), rank: r.u32(3) as u8, req: r.u32(4) };
            if !exists(id) {
                continue;
            }
            if let Some(cur) = self.chains.get_mut(&id) {
                if cur.rank == node.rank && cur.prev == node.prev && cur.first == node.first && node.req != 0 {
                    cur.req = node.req;
                }
                continue;
            }
            if (node.prev != 0 && !exists(node.prev)) || !exists(node.first) {
                continue;
            }
            if (id == node.first) != (node.rank <= 1)
                || (id == node.first) != (node.prev == 0)
                || (node.rank <= 1) != (node.prev == 0)
            {
                continue;
            }
            if node.req != 0 && !exists(node.req) {
                continue;
            }
            if let Some(&(talent, rank)) = self.talent_pos.get(&id) {
                if node.rank != rank + 1 {
                    continue;
                }
                if let Some(t) = self.talents.get(&talent)
                    && (node.first != t.rank_id[0]
                        || (node.rank > 1 && node.prev != t.rank_id[node.rank as usize - 2])
                        || node.req != t.depends_on_spell)
                {
                    continue;
                }
            }
            self.chains.insert(id, node);
        }
        let mut ids: Vec<u32> = self.chains.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let n = self.chains[&id];
            if n.prev != 0 {
                self.chains_next.entry(n.prev).or_default().push(id);
            }
            if n.req != 0 {
                self.chains_next.entry(n.req).or_default().push(id);
            }
        }
        Ok(())
    }

    /** @brief `LoadSpellChains_AbilityHelper`: places a rank after its previous rank, recursively. */
    fn chain_helper(chains: &mut HashMap<u32, ChainNode>, prev_ranks: &BTreeMap<u32, u32>, spell: u32, prev: u32, deep: u32) {
        if chains.contains_key(&spell) {
            return;
        }
        if let Some(p) = chains.get(&prev).copied() {
            chains.insert(spell, ChainNode { prev, first: p.first, rank: p.rank + 1, req: 0 });
            return;
        }
        let Some(&prev_prev) = prev_ranks.get(&prev) else {
            chains.insert(prev, ChainNode { prev: 0, first: prev, rank: 1, req: 0 });
            chains.insert(spell, ChainNode { prev, first: prev, rank: 2, req: 0 });
            return;
        };
        if deep == 0 {
            return;
        }
        Self::chain_helper(chains, prev_ranks, prev, prev_prev, deep - 1);
        if let Some(p) = chains.get(&prev).copied() {
            chains.insert(spell, ChainNode { prev, first: p.first, rank: p.rank + 1, req: 0 });
        }
    }

    /** @brief `LoadSpellLearnSkills`: the first SPELL_EFFECT_SKILL of each spell. */
    fn load_learn_skills(&mut self, spells: &SpellStore) {
        for s in spells.iter() {
            if let Some(i) = (0..MAX_EFFECT_INDEX).find(|&i| s.effect[i] == SPELL_EFFECT_SKILL) {
                let skill = s.effect_misc_value[i] as u16;
                let step = s.simple_value(i) as u16;
                let max = step.wrapping_mul(75);
                let value = if u32::from(skill) == SKILL_RIDING { max } else { 1 };
                self.learn_skills.insert(s.id, LearnSkill { skill, step, value, max_value: max });
            }
        }
    }

    /** @brief `LoadSpellLearnSpells`: `spell_learn_spell` rows, then SPELL_EFFECT_LEARN_SPELL effects. */
    fn load_learn_spells(&mut self, c: &mut tw_db::mysql::PooledConn, spells: &SpellStore) -> Result<(), String> {
        let e = |e: tw_db::mysql::Error| e.to_string();
        let rows: Vec<CRow> = c
            .query_iter("SELECT entry, SpellID, Active FROM spell_learn_spell")
            .map_err(e)?
            .map(|r| r.map(CRow::new))
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for r in rows {
            let (id, spell) = (r.u32(0), r.u32(1));
            if spells.get(id).is_none() || spells.get(spell).is_none() || self.talent_cost(spell) != 0 {
                continue;
            }
            self.learn_spells.entry(id).or_default().push(LearnSpell { spell, active: r.u32(2) != 0, auto_learned: false });
        }
        for s in spells.iter() {
            for i in 0..MAX_EFFECT_INDEX {
                if s.effect[i] != SPELL_EFFECT_LEARN_SPELL {
                    continue;
                }
                let spell = s.effect_trigger_spell[i];
                if spells.get(spell).is_none() {
                    continue;
                }
                let auto_learned = s.effect_implicit_target_a[i] == TARGET_UNIT_CASTER_PET
                    || self.talent_cost(s.id) > 0
                    || s.is_passive()
                    || s.has_effect(SPELL_EFFECT_SKILL_STEP);
                let list = self.learn_spells.entry(s.id).or_default();
                if !list.iter().any(|n| n.spell == spell) {
                    list.push(LearnSpell { spell, active: true, auto_learned });
                }
            }
        }
        Ok(())
    }

    /** @brief `GetTalentSpellCost`: rank + 1 for talent spells, else 0. */
    pub fn talent_cost(&self, spell: u32) -> u32 {
        self.talent_pos.get(&spell).map_or(0, |&(_, r)| u32::from(r) + 1)
    }

    /** @brief `GetPrevSpellInChain`. */
    pub fn prev_in_chain(&self, spell: u32) -> u32 {
        self.chains.get(&spell).map_or(0, |n| n.prev)
    }

    /** @brief `GetFirstSpellInChain`. */
    pub fn first_in_chain(&self, spell: u32) -> u32 {
        self.chains.get(&spell).map_or(spell, |n| n.first)
    }

    /** @brief `GetSpellRank`. */
    pub fn rank(&self, spell: u32) -> u8 {
        self.chains.get(&spell).map_or(0, |n| n.rank)
    }

    /** @brief `IsHighRankOfSpell`: `a` is a later rank in the same chain as `b`. */
    pub fn is_high_rank_of(&self, a: u32, b: u32) -> bool {
        let rank_b = self.rank(b);
        let Some(mut node) = self.chains.get(&a).copied() else { return false };
        if rank_b == 0 || node.rank <= rank_b {
            return false;
        }
        loop {
            if node.prev == b {
                return true;
            }
            match self.chains.get(&node.prev) {
                Some(n) => node = *n,
                None => return false,
            }
        }
    }

    /** @brief Skill line abilities of a spell, in C++ multimap order. */
    pub fn abilities_of_spell(&self, spell: u32) -> impl Iterator<Item = &SkillLineAbility> {
        self.abilities_by_spell.get(&spell).into_iter().flatten().map(|&i| &self.abilities[i])
    }

    /** @brief The skill of a spell's first skill line ability (`Player::GetSpellRank` uses its value). */
    pub fn skill_line_of_spell(&self, spell: u32) -> Option<u32> {
        self.abilities_of_spell(spell).next().map(|a| a.skill_id)
    }

    /** @brief Skill line abilities of a skill, in C++ multimap order. */
    pub fn abilities_of_skill(&self, skill: u32) -> impl Iterator<Item = &SkillLineAbility> {
        self.abilities_by_skill.get(&skill).into_iter().flatten().map(|&i| &self.abilities[i])
    }

    /** @brief `GetSpellBookSuccessorSpellId`: the first ability of the spell with a forward spell. */
    pub fn spell_book_successor(&self, spell: u32) -> u32 {
        self.abilities_of_spell(spell).map(|a| a.forward_spell_id).find(|&f| f != 0).unwrap_or(0)
    }

    /** @brief `GetSkillRaceClassInfo`: the first entry of the skill matching race and class. */
    pub fn race_class_info(&self, skill: u32, race: u8, class: u8) -> Option<&SkillRaceClassInfo> {
        self.race_class_info.get(&skill)?.iter().find(|i| {
            (i.race_mask == 0 || i.race_mask & (1 << (race - 1)) != 0)
                && (i.class_mask == 0 || i.class_mask & (1 << (class - 1)) != 0)
        })
    }

    /** @brief `SpellMgr::IsSpellValid`: crafted items and reagents exist, learned spells are valid. */
    pub fn is_spell_valid(&self, spells: &SpellStore, s: &SpellEntry) -> bool {
        let mut check_reagents = false;
        for i in 0..MAX_EFFECT_INDEX {
            match s.effect[i] {
                SPELL_EFFECT_CREATE_ITEM => {
                    if !self.items.contains(&s.effect_item_type[i]) {
                        return false;
                    }
                    check_reagents = true;
                }
                SPELL_EFFECT_LEARN_SPELL => match spells.get(s.effect_trigger_spell[i]) {
                    Some(t) if self.is_spell_valid(spells, t) => {}
                    _ => return false,
                },
                _ => {}
            }
        }
        !check_reagents || s.reagent.iter().all(|&r| r <= 0 || self.items.contains(&(r as u32)))
    }

    /** @brief The maps in the format of the C++ `OracleDump` spellmaps dump. */
    pub fn dump(&self, max_spell: u32) -> String {
        let mut out = String::new();
        for id in 0..max_spell {
            if let Some(n) = self.chains.get(&id) {
                let _ = writeln!(out, "chain {id} {} {} {} {}", n.prev, n.first, n.rank, n.req);
            }
            if let Some(n) = self.learn_skills.get(&id) {
                let _ = writeln!(out, "lskill {id} {} {} {} {}", n.skill, n.step, n.value, n.max_value);
            }
            for n in self.learn_spells.get(&id).into_iter().flatten() {
                let _ = writeln!(out, "lspell {id} {} {} {}", n.spell, u8::from(n.active), u8::from(n.auto_learned));
            }
            for a in self.abilities_of_spell(id) {
                let _ = writeln!(
                    out,
                    "ability {id} {} {} {} {} {} {} {} {} {} {}",
                    a.id,
                    a.skill_id,
                    a.race_mask,
                    a.class_mask,
                    a.req_skill_value,
                    a.forward_spell_id,
                    a.learn_on_get_skill,
                    a.max_value,
                    a.min_value,
                    a.req_train_points
                );
            }
            if let Some(&(t, r)) = self.talent_pos.get(&id) {
                let _ = writeln!(out, "talent {id} {t} {r}");
            }
        }
        for skill in 0..1024u32 {
            for i in self.race_class_info.get(&skill).into_iter().flatten() {
                let _ = writeln!(
                    out,
                    "rcinfo {skill} {} {} {} {} {}",
                    i.race_mask, i.class_mask, i.flags, i.req_level, i.skill_tier_id
                );
            }
        }
        out
    }
}
