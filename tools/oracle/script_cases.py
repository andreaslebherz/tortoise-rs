"""
@brief Generates proc script cases for script_kat (L1 proc script parity): every ported scripts/spells hook with
random proc spells (family, flags, direct damage), flags, crits, damage up to overflow range, owner and victim
auras, health around the 20 % Execute line, armor reductions, facing, crowd control, a second enemy or none,
Vampiric Touch ranks and Book of Prayer chains. Deterministic. Usage: script_cases.py [count] > cases
"""
import random
import sys

PROC = {
    "spell_warrior_flurry": [12966, 12967, 12968, 12969, 12970],
    "spell_warrior_blood_drinker": [51623, 51624, 51625],
    "spell_warrior_sweeping_strikes": [12292, 18765],
    "spell_adrift_strikes": [r for r in range(50000, 50003)],
    "spell_warrior_retaliation": [20230],
    "spell_priest_book_of_prayer": [52943, 52944],
    "spell_priest_vampiric_embrace": [15286],
    "spell_priest_shadowguard": [18137, 19308, 19309, 19310, 19311, 19312, 4444],
    "spell_priest_blessed_recovery": [27811, 27815, 27816, 4445],
    "spell_priest_elunes_grace": [2651, 19289, 19291],
    "spell_mage_magic_absorption": [29441, 29444],
    "spell_mage_master_of_elements": [29074, 29075, 29076],
    "spell_mage_ignite": [11119, 11120, 12846, 12847, 12848, 12654],
    "spell_mage_combustion": [11129],
    "spell_mage_resonance_cascade": [51262, 51987, 51990],
    "spell_mage_arcane_instability": [15058, 15059, 15060],
    "spell_mage_improved_blizzard": [11185, 12487, 12488],
    "spell_mage_icicles_root": [51993, 51993, 51991],
    "spell_rogue_blade_flurry": [13877],
    "spell_rogue_clean_escape": [23582],
    "spell_rogue_honor_among_thieves": [52512, 52514],
    "spell_rogue_improved_ambush": [14079, 14080],
    "spell_rogue_setup": [13983, 14070, 14071],
    "spell_druid_aessinas_bloom": [51446, 51447, 46788, 46789, 4446],
    "spell_druid_balance_of_all_things": [51433, 51434, 51435],
    "spell_druid_carnage": [52733, 52734],
    "spell_druid_cenarion_blessing": [52323],
    "spell_druid_eclipse": [51444, 51445],
    "spell_druid_primal_fury": [16958, 16961],
    "spell_druid_thorns_explosion": [46431, 46432],
    "spell_hunter_experimental_ammunition": [58108],
    "spell_hunter_improved_mend_pet": [19572, 19573],
    "spell_hunter_improved_primal_aspects": [51494],
    "spell_hunter_lock_and_load": [52920],
    "spell_hunter_piercing_shots": [51511],
    "spell_hunter_swift_aspects": [19552, 19553, 19554, 19555, 19556, 4446],
    "spell_paladin_blessed_strikes": [51825],
    "spell_paladin_daybreak_proc": [52395],
    "spell_paladin_illumination": [20210, 20212, 20215],
    "spell_paladin_judgement_of_light_wisdom": [20185, 20346, 20186, 51752, 4446],
    "spell_paladin_repent": [51363],
    "spell_paladin_repentance_passive": [51556],
    "spell_paladin_righteous_defense": [51345, 51340],
    "spell_paladin_sanctified_command": [45955],
    "spell_paladin_seal_of_righteousness": [20154, 21084, 20293],
    "spell_paladin_shield_specialization": [20148, 20149],
    "spell_shaman_call_of_earth": [58238, 58239, 1],
    "spell_shaman_elemental_weapons": [16266, 29079, 29080, 1],
    "spell_item_corrupted_healing": [23401],
    "spell_item_dreamwalker_healing_touch": [28719],
    "spell_item_dreamwalker_regrowth": [28744],
    "spell_item_dreamwalker_rejuvenation": [28716],
    "spell_item_greater_heal_t3": [28809],
    "spell_item_healing_touch_refund": [28847],
    "spell_item_holy_power": [28789, 51821],
    "spell_item_lesser_healing_wave_relic": [28849],
    "spell_item_mana_surge": [23572],
    "spell_item_oracle_healing_bonus": [26169],
    "spell_item_persistent_shield": [26467],
    "spell_item_ten_storms_lightning_shield": [23551, 23552],
    "spell_item_totemic_power": [28823],
    "spell_item_trifang_shredders": [58185],
    "spell_item_wild_regeneration": [44070],
    "spell_item_impending_doom": [44080],
    "spell_vampirism": [45420, 45424, 51001],
    "spell_item_whispers_of_aln": [58231],
    "spell_loop_of_infused_renewal": [51022],
    "spell_warlock_cheat_death": [28845],
    "spell_warlock_felstone": [51697],
    "spell_warlock_pyroclasm": [18096, 18073],
    "spell_shaman_undertow": [51372, 51373, 1],
    "spell_shaman_earth_shield": [45525, 51525, 1],
    "spell_shaman_elemental_focus": [16164],
    "spell_shaman_lightning_shield": [324, 325, 905, 945, 8134, 10431, 10432, 1],
    "spell_shaman_tidal_surge": [51491, 51492, 51490],
    "spell_shaman_water_shield": [45527, 51533, 1],
}
CHECK = {
    "spell_mage_flash_freeze": [51999, 52501],
    "spell_druid_aessinas_bloom": [51446, 51447, 46788, 46789, 4446],
    "spell_rogue_setup": [13983, 14070, 14071],
    "spell_priest_inspiration": [14892, 15362, 15363],
    "spell_priest_book_of_prayer": [52943, 52944],
    "spell_hunter_coordinated_assault": [51539],
    "spell_hunter_experimental_ammunition": [58108],
    "spell_hunter_improved_primal_aspects": [51494],
    "spell_hunter_lock_and_load": [52920],
    "spell_hunter_piercing_shots": [51511],
    "spell_hunter_swift_aspects": [19552, 19556],
    "spell_paladin_conviction_seals": [20375, 20165, 21084, 51000],
    "spell_paladin_eye_for_an_eye": [9799, 25988],
    "spell_paladin_improved_lay_on_hands": [20234, 20235],
    "spell_paladin_repentance_passive": [51556],
    "spell_paladin_sanctified_command": [45955],
    "spell_paladin_seal_of_righteousness": [20154, 21084, 20293],
    "spell_shaman_call_of_earth": [58238, 58239, 1],
    "spell_shaman_elemental_weapons": [16266, 29080, 1],
    "spell_freezing_cold_passive": [51276],
    "spell_item_bonus_healing": [45842],
    "spell_item_unrelenting_strikes": [49368],
    "spell_item_vial_of_potent_venoms": [45417],
    "spell_loop_of_infused_renewal": [51022],
    "spell_warlock_consequences": [18119, 52633],
    "spell_warlock_pyroclasm": [18096, 18073],
    "spell_warlock_shadow_vulnerability": [17793, 17796, 17801, 17802, 17803, 1],
    "spell_warlock_unleashed_potential": [51721, 51723],
    "spell_shaman_lightning_speed": [51500],
    "spell_shaman_stormstrike": [52412, 17364],
    "spell_shaman_tidal_surge": [51491, 51492, 51490],
}
ENRAGED = [12328, 1719, 12880, 14201, 14202, 14203, 14204, 28682]
SPECIAL_PROC = [26654, 12723, 1680, 20647, 52942, 2054, 2050, 1449, 10, 22482]


DRUID_FLAGS = [1 << 0, 1 << 2, 1 << 4, 1 << 5, 1 << 6, 1 << 11, 1 << 12, 1 << 21, 1 << 23, 1 << 37]


def druid_auras(r, t):
    """@brief Aura list entries on owner and victim: druid DoTs and HoTs by several casters, damage shields."""
    for _ in range(r.randint(0, 4)):
        unit = r.choice("OVV")
        fam = r.choice([7, 7, 7, 0, 4])
        flags = r.choice(DRUID_FLAGS + [r.getrandbits(64)])
        icon = r.choice([494, 108, 0, r.randint(1, 3000)])
        caster = r.choice("OOVCX")
        atype = r.choice([3, 3, 8, 8, 15, r.randint(0, 226)])
        aid = r.choice([51442, 51443, 52337, r.randint(100, 30000)])
        t.append(f"aura={unit}:{aid}:{fam}:{flags:x}:{icon}:{caster}:{atype}:{r.randint(-5, 500)}:{r.randint(0, 100)}:{r.randint(1, 5)}")


def put(t, key, value):
    """@brief Sets key=value in the token list, in place if present."""
    for i, x in enumerate(t):
        if x.startswith(key + "="):
            t[i] = f"{key}={value}"
            return
    t.append(f"{key}={value}")


ROCKBITER = [1, 6, 29, 503, 683, 1663, 1664]


def shaman_holders(r, script, t):
    """@brief Shields with charges, weapons with enchantments and the flags the charge-editing shaman hooks read."""
    for _ in range(r.randint(0, 2)):
        sid = r.choice([45525, 51525, 51526, 45527, 51533, 51536, 324])
        flags = 1 << 40 if sid in (45525, 51525, 51526) else 1 << 43
        charges, proc = r.randint(0, 10), r.choice([0, 1, 1, 3, 6, 9, 10])
        t.append(f"aura=O:{sid}:{r.choice([11, 11, 0])}:{flags:x}:0:{r.choice('OOC')}:4:0:0:1:{charges}:{proc}")
    put(t, "charges_mod", r.choice([0, 0, 2, -3]))
    put(t, "attackable", r.choice([1, 1, 0]))
    put(t, "p_pos", r.choice([0, 0, 1]))
    put(t, "p_school", r.choice([3, 3, 2]))
    put(t, "flag", r.choice([0x10000, 0x1000, 0x10000 | 0x40000, 4, 4 | 0x800000, 0x40000, 16, 0]))
    put(t, "ex", r.choice([1, 2, 0x40000, 0x80000 | 1, 0]))
    put(t, "damage", r.choice([0, r.randint(1, 3000), 4000000000]))
    put(t, "o_maxhp", r.choice([0, r.randint(1, 8000)]))
    put(t, "a_trig", r.choice([58131, 58131, 0]))
    if r.random() < 0.4:
        t.append(f"aura=O:58131:0:0:0:O:69:{r.randint(-10, 3000)}:0:1")
    if r.random() < 0.7:
        put(t, "mh_ench", r.choice(ROCKBITER + [0, 2, 7]))
    if r.random() < 0.5:
        put(t, "oh", f"{r.choice([4, 2])}:{r.choice([6, 0])}:{r.choice(ROCKBITER + [0])}")
    for a in r.sample([58128, 58130, 1], r.randint(0, 1)):
        t.append(f"o_aura={a}")
    if script == "spell_shaman_elemental_weapons" and r.random() < 0.5:
        t[:] = [x for x in t if not x.startswith("p_")]
    if r.random() < 0.6:
        put(t, "eff", 2)
        put(t, "a_id", {"spell_shaman_call_of_earth": 58238, "spell_shaman_undertow": 51372}.get(script, 16266))
        put(t, "victim", "alive")
        put(t, "is_victim", 0)
        put(t, "attackable", 1)
        put(t, "p_pos", r.choice([0, 0, 0, 1]))
        put(t, "p_school", r.choice([3, 3, 3, 2, 6]))
        put(t, "damage", r.randint(1, 3000))
        put(t, "o_maxhp", r.randint(100, 8000))
        put(t, "mh_ench", r.choice(ROCKBITER))
        if script == "spell_shaman_elemental_weapons":
            put(t, "flag", r.choice([4, 4 | 0x800000]))
            put(t, "ex", r.choice([1, 2]))
            put(t, "amount", r.randint(1, 50))
            if r.random() < 0.6:
                t[:] = [x for x in t if not x.startswith("p_")]
        else:
            put(t, "flag", 0x10000)
            put(t, "ex", r.choice([1, 2]))
            t.append(f"aura=O:{r.choice([45525, 51525, 51526])}:11:{1 << 40:x}:0:O:4:0:0:1:{r.randint(0, 9)}:{r.choice([3, 6, 9])}")


def paladin_focus(r, script, t):
    """@brief Lines up the several conditions the paladin hooks need at once."""
    if script == "spell_paladin_blessed_strikes":
        put(t, "p_fam", 10)
        put(t, "p_ff", f"{1 << 35:x}")
        put(t, "a_bp2", r.choice([99, 99, 49]))
        for i in (20473, 20929, 20930, 51786):
            if r.random() < 0.6:
                t.append(f"cdspell={i}:10:{1 << 21:x}")
    elif script in ("spell_paladin_conviction_seals", "spell_paladin_seal_of_righteousness"):
        put(t, "p_id", r.choice([45619, 45620]))
        put(t, "a_fam", r.choice([10, 10, 0]))
        put(t, "a_ff", f"{r.choice([1 << 9, 1 << 18, 1 << 25, 1 << 27, 1 << 3]):x}")
    elif script == "spell_paladin_repentance_passive":
        put(t, "p_id", r.choice([20066, 51557, 51558]))
        put(t, "ex", r.choice([8, 0x100, 0x108, 2]))
        put(t, "v_player", 0)
        put(t, "victim", "alive")
    elif script == "spell_paladin_sanctified_command":
        put(t, "p_id", r.choice([20467, 20963, 20964, 20965, 20966, 1]))
        put(t, "p_icon", 561)
        put(t, "p_dc", r.choice([2, 2, 1]))
        put(t, "p_vis", r.choice([0, 0, 1]))
    elif script == "spell_paladin_improved_lay_on_hands":
        put(t, "p_fam", 10)
        put(t, "p_icon", r.choice([79, 79, 78]))
        put(t, "p_cat", r.choice([56, 56, 55]))
    elif script == "spell_paladin_seal_of_righteousness":
        put(t, "eff", 0)


def shape(r, script, t):
    """@brief Steers a share of the cases of hooks whose success needs several things at once into success."""
    if r.random() < 0.4:
        return
    if script in ("spell_warrior_sweeping_strikes", "spell_adrift_strikes"):
        put(t, "p_id", r.choice([20647, 20647, 1680, 12294]))
        put(t, "p_int", 32)
        put(t, "damage", r.choice([r.randint(1, 3000), 1]))
        put(t, "victim", "alive")
        put(t, "v_pct", f"{r.choice([20.0, 19.99, 20.01, 5.0, 80.0]):.2f}")
        put(t, "v_armor", r.randint(1, 100))
        put(t, "enemy", 1)
        put(t, "e_pct", f"{r.choice([20.0, 19.99, 20.01, 5.0, 80.0]):.2f}")
        put(t, "e_armor", r.choice([1, r.randint(1, 100)]))
    elif script.startswith("spell_hunter_"):
        put(t, "victim", r.choice(["alive", "alive", "dead"]))
        put(t, "is_victim", r.choice([0, 0, 1]))
        put(t, "damage", r.choice([r.randint(1, 3000), 0, 4000000000]))
        put(t, "p_fam", 9)
        put(t, "p_id", r.choice([2973, 14266, 3044, 14287, 3035, 45974, 19434, 1510, 75]))
        put(t, "p_ff", f"{r.choice([1 << 17, 1 << 17, 1 << 3, 0]):x}")
        put(t, "flag", r.choice([4, 16, 64, 4 | 16, 0x4000, 0]))
        put(t, "ex", r.choice([1, 2, 3, 0, 0x10]))
        put(t, "state", r.choice([0, 58109, 58110, 58111, 7]))
        for a in r.sample([13165, 25296, 45650, 51501, 58109, 58110, 58111, 1, 2], r.randint(0, 3)):
            t.append(f"o_aura={a}")
    elif script.startswith("spell_paladin_"):
        put(t, "victim", r.choice(["alive", "alive", "dead", "none"]))
        put(t, "v_player", r.choice([0, 0, 1]))
        put(t, "is_victim", r.choice([0, 0, 1]))
        put(t, "o_player", r.choice([1, 1, 1, 0]))
        put(t, "o_alive", r.choice([1, 1, 0]))
        put(t, "caster", r.choice([1, 1, 9, 5, 3]))
        put(t, "c_exists", r.choice([1, 0]))
        put(t, "p_id", r.choice([45619, 45620, 25914, 51787, 20473, 20467, 20966, 20066, 51558, 35395, 633, r.randint(1, 60000)]))
        put(t, "p_fam", r.choice([10, 10, 0]))
        put(t, "p_ff", f"{r.choice([1 << 21, 1 << 35, 0, 1 << 9]):x}")
        put(t, "p_icon", r.choice([79, 561, 0]))
        put(t, "p_cat", r.choice([56, 0]))
        put(t, "p_dc", r.choice([2, 1, 0]))
        put(t, "p_vis", r.choice([0, 0, 1]))
        put(t, "p_mana", r.randint(0, 1000))
        put(t, "flag", r.choice([0x20000, 0x20000 | 4, 4, 0]))
        put(t, "ex", r.choice([2, 8, 0x100, 1, 0x108]))
        put(t, "a_bp2", r.choice([-1, 0, 9, 19, 99]))
        put(t, "a_school", r.randint(0, 6))
        put(t, "atype", r.choice([42, 42, 4]))
        put(t, "amount", r.choice([r.randint(0, 200), r.randint(-50, 3000)]))
        put(t, "state", r.choice([0, 0, r.randint(0, 2**32 - 1)]))
        put(t, "spower", r.choice([0, r.randint(-100, 1500)]))
        put(t, "a_trig", r.choice([0, 20132, 20132, r.randint(1, 30000)]))
        put(t, "chance_mod", f"{r.choice([0.0, r.uniform(-20, 30)]):.3f}")
        put(t, "o_maxpower", r.choice([0, 49, 50, r.randint(1, 20000)]))
        if r.random() < 0.7:
            t.append(f"mh={r.choice([1500, 2000, 2600, 3800, 4000, r.randint(1000, 5000)])}:{r.choice([0, 1])}")
        for i in r.sample([20473, 20929, 20930, 51786, 25912, 133, 6603], r.randint(0, 3)):
            t.append(f"cdspell={i}:{r.choice([10, 10, 0])}:{r.choice([1 << 21, 1 << 21, 0, 1 << 9]):x}")
        for i in (20473, 20929, 20930, 51786, 20375, 20915, 20918, 20919, 20920):
            if r.random() < 0.8:
                t.append(f"tspell={i}:0:0:0:{r.randint(0, 900)}")
        for a in r.sample([25780, 25780, 20132, 51345, 1], r.randint(0, 2)):
            t.append(f"o_aura={a}")
        if r.random() < 0.5:
            paladin_focus(r, script, t)
    elif script.startswith("spell_shaman_"):
        put(t, "a_fam", r.choice([11, 11, 0]))
        put(t, "a_ff", f"{r.choice([1 << 40, 1 << 43, 1 << 40 | 1 << 43, 1]):x}")
        put(t, "p_fam", r.choice([11, 11, 0]))
        put(t, "p_ff", f"{r.choice([1, 1, 1 << 3, 0]):x}")
        put(t, "p_icon", r.choice([2210, 0, 0]))
        put(t, "p_id", r.choice([51386, 52419, 52421, 403, 331, r.randint(1, 60000)]))
        put(t, "victim", r.choice(["alive", "alive", "none"]))
        put(t, "caster", r.choice([1, 9, 5, 3]))
        put(t, "c_exists", r.choice([1, 0]))
        put(t, "near", r.choice([1, 1, 0]))
        put(t, "a_trig", r.choice([16246, 16246, 0, r.randint(1, 30000)]))
        put(t, "o_basecost", r.choice([0, r.randint(1, 2000), 4000000000]))
        put(t, "amount", r.choice([r.randint(-20, 100), r.randint(0, 3000)]))
        put(t, "flag", r.choice([0x4000, 0x4000, 4, 0]))
        put(t, "ex", r.choice([1, 2, 0, 0x10]))
        put(t, "is_victim", r.choice([0, 0, 1]))
        put(t, "cooldown", r.choice([0, 0, 3]))
        for a in r.sample([51848, 51848, 16246, 46761, 46762, 29203, 26364, 1], r.randint(0, 3)):
            t.append(f"o_aura={a}")
        if r.random() < 0.5:
            t.append("v_aura=29203")
        if r.random() < 0.3:
            t.append(f"cd=O:{r.choice([26364, 26363, 26370])}")
        if script in ("spell_shaman_call_of_earth", "spell_shaman_undertow", "spell_shaman_elemental_weapons"):
            shaman_holders(r, script, t)
    elif script in ("spell_freezing_cold_passive", "spell_vampirism"):
        put(t, "flag", r.choice([0x10000, 0x10000, 4, 0x10000 | 4, 0]))
        put(t, "ex", r.choice([1, 2, 0x80000 | 1, 0]))
        put(t, "o_alive", r.choice([1, 1, 1, 0]))
        put(t, "damage", r.choice([0, 1, 2, 99, r.randint(3, 3000), 3000000000]))
        put(t, "amount", r.choice([0, 1, r.randint(1, 100), -5]))
        if r.random() < 0.2:
            t[:] = [x for x in t if not x.startswith("p_")]
    elif script.startswith(("spell_item_", "spell_loop_")):
        put(t, "victim", r.choice(["alive", "alive", "dead", "none"]))
        put(t, "is_victim", r.choice([0, 0, 1]))
        put(t, "v_pct", r.choice([10.0, 50.0, 50.5, 100.0]))
        put(t, "v_ptype", r.choice([0, 1, 2, 3]))
        put(t, "v_class", r.choice([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11]))
        put(t, "o_xmute", r.choice([0, 1]))
        put(t, "p_int", r.choice([0, 0x80, 0x81]))
        put(t, "p_e0", r.choice([10, 10, 2, 6]))
        put(t, "p_e1", r.choice([0, 0, 10]))
        put(t, "p_mana", r.choice([0, r.randint(1, 1000), 4000000000]))
        fam, ff = r.choice([(7, 1 << 4), (7, 1 << 5), (7, 1 << 6), (6, 1 << 12), (11, 1 << 6), (10, 1 << 14), (10, 1 << 31), (10, 1 << 6), (6, 1 << 5), (0, 0)])
        put(t, "p_fam", fam)
        put(t, "p_ff", f"{ff:x}")
        put(t, "damage", r.choice([0, r.randint(1, 3000), r.randint(1, 9), 3000000000]))
        mx = r.choice([0, 100, r.randint(1, 10000)])
        put(t, "o_maxhp", mx)
        put(t, "o_hp", r.choice([0, mx * 35 // 100, mx * 35 // 100 + 1, r.randint(0, mx + 1)]))
        if script == "spell_item_impending_doom":
            put(t, "p_id", r.choice([44080, 133, 133, 133]))
            put(t, "p_school", r.choice([5, 5, 0, 2]))
            put(t, "amount", r.choice([-50, 0, r.randint(1, 3000), 1]))
            put(t, "caster", r.choice([9, 5, 5, 3]))
            put(t, "c_exists", r.choice([1, 1, 0]))
            put(t, "absorb_resist", f"{r.choice([0, 0, r.randint(1, 4000)])}:{r.choice([0, 0, r.randint(-500, 500)])}")
            if r.random() < 0.6:
                put(t, "p_id", r.choice([133, 133, 44080]))
                put(t, "p_school", 5)
                put(t, "damage", r.randint(1, 3000))
                put(t, "amount", r.randint(1, 3000))
                put(t, "caster", 5)
                put(t, "c_exists", 1)
        if script == "spell_item_whispers_of_aln":
            put(t, "o_alive", r.choice([1, 1, 1, 0]))
            put(t, "p_school", r.choice([0, 0, 2]))
            put(t, "amount", r.choice([-5, 0, r.randint(1, 100), r.randint(1, 100)]))
            put(t, "a_misc", r.choice([0, -1, r.randint(1, 500), r.randint(500, 5000)]))
            put(t, "flag", r.choice([4, 8, 0x10000, 0]))
            put(t, "damage", r.choice([0, r.randint(1, 3000), r.randint(1, 3000), 3000000000]))
            if r.random() < 0.4:
                t[:] = [x for x in t if not x.startswith("p_")]
            put(t, "state", r.choice([0, 0, r.randint(1, 400), (1 << 32) | r.randint(0, 400), 0xFFFFFF00]))
            if r.random() < 0.6:
                put(t, "o_alive", 1)
                put(t, "p_school", 0)
                put(t, "amount", r.randint(10, 100))
                put(t, "a_misc", r.randint(1, 300))
                put(t, "damage", r.randint(100, 3000))
        want = {"spell_item_dreamwalker_regrowth": [(7, 1 << 6)], "spell_item_dreamwalker_rejuvenation": [(7, 1 << 4)],
                "spell_loop_of_infused_renewal": [(7, 1 << 5), (6, 1 << 12), (11, 1 << 6), (10, 1 << 14), (10, 1 << 31)]}.get(script)
        if want and r.random() < 0.6:
            fam, ff = r.choice(want)
            put(t, "p_fam", fam)
            put(t, "p_ff", f"{ff:x}")
            put(t, "victim", "alive")
    elif script.startswith("spell_warlock_"):
        put(t, "victim", r.choice(["alive", "alive", "dead", "none"]))
        put(t, "is_victim", r.choice([0, 0, 1]))
        put(t, "o_player", r.choice([1, 1, 0]))
        put(t, "o_alive", r.choice([1, 1, 0]))
        put(t, "p_fam", r.choice([5, 5, 0]))
        put(t, "p_ff", f"{r.choice([1, 1 << 5, 1 << 6, 1 << 9, 1 << 14, 0]):x}")
        put(t, "p_icon", r.choice([184, 184, 0]))
        put(t, "p_vis", r.choice([2253, 0]))
        put(t, "flag", r.choice([0x10000, 0x40000, 4, 0x4000, 0x10000 | 0x40000, 0]))
        put(t, "ex", r.choice([1, 2, 3, 0x80000 | 2, 0]))
        put(t, "a_chance", r.choice([0, 4, 10, 100]))
        put(t, "damage", r.choice([0, r.randint(1, 3000), r.randint(1, 100), 3000000000]))
        put(t, "amount", r.choice([-5, 0, r.randint(1, 50)]))
        mx = r.choice([0, 4, 100, r.randint(1, 10000)])
        put(t, "o_maxhp", mx)
        put(t, "o_hp", r.choice([0, mx // 5, mx // 5 + 1, max(0, mx // 5 - 1), r.randint(0, mx + 1)]))
        for k in ("pet", "charm"):
            if r.random() < 0.5:
                put(t, k, f"{r.choice([3, 3, 1])}:{r.choice([1, 1, 0])}")
        if script == "spell_warlock_shadow_vulnerability" and r.random() < 0.6:
            put(t, "victim", "alive")
            put(t, "is_victim", 0)
            put(t, "p_fam", 5)
            put(t, "p_ff", f"{r.choice([1, 1 << 14]):x}")
            put(t, "flag", r.choice([0x10000, 0x40000]))
            put(t, "ex", r.choice([1, 2, 2]))
            put(t, "a_chance", r.choice([10, 20, 50]))
        if script == "spell_warlock_felstone" and r.random() < 0.5:
            put(t, "o_alive", 1)
            put(t, "flag", 0x10000)
            put(t, "damage", r.randint(1, 3000))
            put(t, "amount", r.randint(1, 50))
    elif script == "spell_druid_eclipse":
        put(t, "eff", 0)
        put(t, "a_trig", r.choice([51442, 51443, 51443, 7]))
        put(t, "p_id", r.choice([5176, 2912]))
        put(t, "p_fam", 7)
        put(t, "p_ff", f"{r.choice([1 << 0, 1 << 2]):x}")
        put(t, "damage", r.randint(1, 3000))
    elif script == "spell_druid_carnage":
        put(t, "eff", r.choice([0, 1, 1]))
        put(t, "p_id", 22568)
        put(t, "p_fam", 7)
        put(t, "p_ff", f"{r.choice([1 << 11, 1 << 37, 1 << 23, 1 << 23]):x}")
        put(t, "p_e0", r.choice([2, 2, 80]))
        put(t, "damage", r.randint(1, 3000))
        put(t, "o_player", 1)
        put(t, "combo", r.randint(0, 5))
        put(t, "a_bp0", r.randint(5, 20))
        for mask, icon in ((1 << 12, 494), (1 << 23, 108)):
            for _ in range(r.randint(0, 2)):
                t.append(f"aura=V:{r.randint(1000, 1100)}:7:{mask:x}:{r.choice([icon, icon, 1])}:{r.choice('OOVC')}:3:10:0:1")
    elif script == "spell_druid_balance_of_all_things":
        put(t, "eff", 0)
        put(t, "p_id", 5176)
        put(t, "p_fam", 7)
        put(t, "p_ff", "1")
        put(t, "damage", r.randint(1, 3000))
        put(t, "amount", r.randint(1, 100))
        put(t, "o_cost", r.randint(1, 500))
        t.append(f"aura=V:5570:7:{1 << 21:x}:0:{r.choice('OVC')}:{r.choice([3, 3, 8])}:10:0:1")


def proc_spell(r, t):
    """@brief An optional proc spell."""
    if r.random() < 0.15:
        return None
    pid = r.choice(SPECIAL_PROC + [r.randint(100, 30000)] * 4)
    t.append(f"p_id={pid}")
    t.append(f"p_fam={r.choice([0, 4, 6, 6, r.randint(0, 11)])}")
    t.append(f"p_ff={r.choice([0, 1 << r.randint(0, 63), 1 << r.randint(8, 13), r.getrandbits(64)]):x}")
    t.append(f"p_int={r.choice([0, 32, 32, r.getrandbits(8)])}")
    t.append(f"p_school={r.choice([6, 6, 2, 4, r.randint(0, 6)])}")
    if r.random() < 0.4:
        t[[i for i, x in enumerate(t) if x.startswith("p_fam=")][0]] = "p_fam=7"
        t[[i for i, x in enumerate(t) if x.startswith("p_ff=")][0]] = f"p_ff={r.choice(DRUID_FLAGS):x}"
    t.append(f"p_e0={r.choice([0, 2, 6, 80, r.randint(0, 50)])}")
    t.append(f"p_mana={r.choice([0, r.randint(1, 800)])}")
    t.append(f"p_manapct={r.choice([0, 0, r.randint(1, 40)])}")
    t.append(f"p_vis={r.choice([259, 259, 0, r.randint(1, 5000)])}")
    t.append(f"p_mech={r.choice([0, 0, 7, 13, r.randint(0, 31)])}")
    t.append("p_emech=" + ":".join(str(r.choice([0, 0, 7, 13, r.randint(0, 31)])) for _ in range(3)))
    return pid


def steps(r, pid, script):
    """@brief World time steps: game seconds, ms, the owner's cast serial and spell (0 = not casting)."""
    n = r.randint(2, 9) if script in ("spell_mage_resonance_cascade", "spell_hunter_experimental_ammunition", "spell_paladin_repent", "spell_item_whispers_of_aln") else 1
    gt, ms, serial, out = r.randint(1000, 10**6), r.randint(0, 2**32 - 1), 0, []
    for _ in range(n):
        gt += r.choice([0, 0, 1, 2, 3, 4, r.randint(5, 20)])
        ms = (ms + r.choice([0, 300, 499, 500, 501, 999, 1000, 1001, r.randint(0, 5000)])) % 2**32
        if r.random() < 0.6:
            serial += r.choice([0, 1, 1])
            cast = serial and r.choice([pid or 0, pid or 0, 133])
        else:
            cast = 0
        out.append(f"{gt}:{ms}:{serial if cast else 0}:{cast or 0}")
    return "steps=" + ",".join(out)


APPLY = {
    "spell_druid_efflorescence": [774, 8936, 9840],
    "spell_druid_moonclaw": [24931],
    "spell_hunter_eyes_of_the_beast": [1002],
    "spell_item_endless_bond_target": [58126],
    "spell_item_whispers_of_aln": [58231],
    "spell_discombobulate": [4060],
    "spell_mage_icicles": [52501],
    "spell_paladin_improved_devotion_aura": [45071],
    "spell_mage_arcane_meditation": [18462, 18463, 18464, 18465],
    "spell_priest_power_word_shield": [17, 10901, 10899],
    "spell_shaman_elemental_weapons": [16266, 29079, 29080, 1],
    "spell_shadowmeld": [20580],
    "spell_dust_of_disappearance": [52503],
    "spell_wisdom_of_the_makaru": [45412],
    "spell_frostfire": [51277],
    "spell_turtle_taming_quest_credit": [44000, 44010, 46094, 46700, 1],
    "spell_mage_arcane_rupture_buff": [52502],
    "spell_mage_magic_attunement": [11247],
    "spell_warrior_flurry": [12966, 12967, 12968, 12969, 12970],
    "spell_shaman_ghost_wolf_speed": [22801],
}

MOD_SCRIPTS = ("spell_mage_arcane_rupture_buff", "spell_mage_magic_attunement", "spell_warrior_flurry", "spell_shaman_ghost_wolf_speed")
WATER_SHIELD = [45527, 51533, 51534, 51535, 51536]


def mod_keys(r, script, t):
    """@brief Spell-mod hook inputs: the aura's own mod (or none), holder charges, Slam's cast time, Flurry's state."""
    if r.random() < 0.8:
        t.append(f"smask={r.choice([0, 1 << 21, r.getrandbits(64)]):x}")
        t.append(f"misc={r.choice([0, 8, 14, r.randint(0, 30)])}")
    t.append(f"charges={r.choice([0, 0, 1, 3, r.randint(0, 70000)])}")
    t.append(f"slam={r.choice(['none', 0, 1, 1500, 1500, r.randint(0, 5000)])}")
    if script == "spell_shaman_ghost_wolf_speed":
        t.append(f"gw={r.choice([40, 55, 0, r.randint(-100, 300)])}")
        for _ in range(r.randint(0, 2)):
            t.append(f"aura=O:2645:0:0:0:O:31:{r.choice([40, 55])}:0:1:0:0:{r.choice([0, 1, 1, 2])}")
        return
    if script == "spell_warrior_flurry":
        put(t, "atype", r.choice([65, 65, 65, 108, r.randint(0, 226)]))
        put(t, "eff", r.choice([1, 1, 0, 2]))
        # 100 + amount must not be 0 (C++ divides by it).
        put(t, "amount", r.choice([0, 10, 15, 20, 25, 30, r.randint(-99, 3000)]))
        t.append(f"state={r.choice([0, 0, r.randint(1, 500)])}")
        if r.random() < 0.7:
            put(t, "eff", 1)
            put(t, "atype", 65)
            put(t, "o_player", 1)
            put(t, "slam", r.choice([1500, 1500, 0, r.randint(1, 5000)]))
    else:
        put(t, "atype", r.choice([107, 108, 108, r.randint(0, 226)]))
        put(t, "amount", r.choice([19, 99, -50, r.randint(-3000, 3000)]))


def regen_case(r):
    """@brief One OnManaRegenCalculate call of Improved Water Shield with the owner's Water Shield charges."""
    t = ["hook=regen", "script=spell_shaman_improved_water_shield"]
    t.append(f"a_id={r.choice([51369, 51370, 51371, 51371, 45527, r.randint(1, 60000)])}")
    t.append(f"eff={r.choice([1, 1, 1, 0, 2])}")
    t.append(f"atype=4")
    t.append(f"amount={r.choice([10, 15, 20, 0, -5, r.randint(-100, 1000)])}")
    t.append(f"a_bp0={r.choice([2, 5, 8, -1, r.randint(-50, 500)])}")
    t.append(f"a_dice0={r.choice([1, 1, 0, r.randint(0, 5)])}")
    t.append(f"base={r.choice([0, r.uniform(0, 40), r.uniform(0, 400)]):.4f}")
    t.append(f"mp5={r.choice([0, r.uniform(0, 30), r.uniform(-10, 200)]):.4f}")
    t.append("victim=none")
    t.append("o_player=1")
    for _ in range(r.randint(0, 3)):
        sid = r.choice(WATER_SHIELD + [324, 999])
        t.append(f"aura=O:{sid}:11:0:0:O:42:0:0:1:{r.choice([0, 1, 3, 3, r.randint(0, 100), r.randint(0, 2**31)])}:0:0")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


PERIODIC = {
    "spell_mage_arcane_meditation": [18462, 18463, 18464],
    "spell_paladin_improved_devotion_aura": [27850],
    "spell_shaman_calming_river": [47357],
    "spell_mage_arcane_power": [12042],
    "spell_spell_momentum_passive": [51003],
}
INIT = {
    "spell_mage_arcane_meditation": [18462, 18463, 18464, 18465],
    "spell_paladin_improved_devotion_aura": [27850],
    "spell_shaman_calming_river": [47357],
    "spell_mage_amplify_dampen_magic_aura": [8450, 8451, 8455, 10169, 604],
    "spell_spell_momentum_passive": [51003],
}
DEVOTION = [465, 10290, 643, 10291, 1032, 10292, 10293]


def init_case(r):
    """@brief One OnAuraInit call: the periodic timer and the positive flag a script sets on a new aura."""
    script = r.choice(list(INIT))
    t = ["hook=init", f"script={script}", f"a_id={r.choice(INIT[script])}", f"eff={r.choice([0, 1, 1, 2])}"]
    t.append(f"atype={r.choice([4, 107, 134, 87])}")
    t.append(f"period={r.choice([0, 0, 1000, r.randint(1, 10000)])}")
    t.append(f"pinit={r.choice([0, 1])}")
    t.append("victim=none")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


def pamount_case(r):
    """@brief One OnPeriodicCalculateAmount call (Arcane Power's percent-of-max-mana drain)."""
    t = ["hook=pamount", "script=spell_mage_arcane_power", f"a_id={r.choice([12042, 12042, 1])}", f"eff={r.choice([1, 1, 0, 2])}"]
    t.append(f"famount={r.choice([1.0, 0.0, r.uniform(0, 5), r.uniform(-5, 1000)]):.4f}")
    t.append(f"o_maxpower={r.choice([0, r.randint(1, 20000), 2**32 - 1])}")
    t.append("victim=none")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


DRAIN_SOUL = [1120, 8288, 8289, 11675]
# (spell, family flags) of warlock afflictions and non-afflictions, and the curse ranks counted by chain.
AFFLICTIONS = [(172, 1 << 1), (980, 1 << 10), (702, 1 << 15), (18223, 1 << 22), (18265, 1 << 32), (603, 1 << 33),
               (52550, 1 << 38), (689, 1 << 3), (5138, 1 << 4), (1120, 1 << 14), (348, 1 << 2)]
CURSE_RANKS = [(7658, 704), (1010, 1010), (11721, 1490), (1714, 1714), (17937, 17862), (6789, 6789)]


def trigger_case(r):
    """@brief One OnPeriodicTrigger call (Frenzied Regeneration, Mana Tide, Earthshatterer T3)."""
    script, ids = r.choice([("spell_druid_frenzied_regeneration", [22842, 22895, 22896]), ("spell_shaman_mana_tide", [16191, 1]),
                            ("spell_item_earthshatterer_t3_aura", [28820])])
    t = ["hook=trigger", f"script={script}", f"a_id={r.choice(ids)}", f"eff={r.choice([0, 0, 1])}"]
    t.append(f"amount={r.choice([5, 6, 7, 169, 0, -3, r.randint(-100, 10**6)])}")
    t.append(f"o_power={r.choice([0, 50, 100, 101, r.randint(0, 1000), r.randint(0, 2**31)])}")
    t.append(f"o_agi={r.choice([0, r.uniform(0, 500), r.uniform(0, 5000), 1e9]):.3f}")
    t.append(f"a_trig={r.choice([0, 0, 16190, r.randint(1, 60000)])}")
    for _ in range(r.randint(0, 2)):
        fam, ff = r.choice([(11, 1 << 10), (11, 1 << 10), (0, 1 << 10), (11, 1 << 3)])
        t.append(f"aura=O:{r.choice([324, 325, 905, 999])}:{fam}:{ff:x}:0:O:4:0:0:1:0:0:0")
    t.append("victim=none")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


def pdamage_case(r):
    """@brief One OnPeriodicDamageCalculateAmount call (Drain Soul's Soul Siphon) or OnPeriodicDamageAfterDeal
    (Curse of Doom's Doomguard)."""
    doom = r.random() < 0.5
    script = "spell_warlock_curse_of_doom" if doom else "spell_warlock_drain_soul"
    t = [f"hook={'afterdeal' if doom else 'pdamage'}", f"script={script}"]
    sid = r.choice([603, 603, 1]) if doom else r.choice(DRAIN_SOUL + [6789, 52551, 172, r.randint(1, 60000)])
    t.append(f"a_id={sid}")
    t.append(f"eff={r.choice([0, 0, 1])}")
    t.append(f"famount={r.choice([0.0, -3.0, r.uniform(0, 500), r.uniform(0, 500)]):.4f}")
    t.append(f"caster={r.choice([5, 5, 5, 1])}")
    t.append(f"c_exists={r.choice([1, 1, 1, 0])}")
    t.append(f"o_alive={r.choice([0, 0, 1]) if doom else 1}")
    chain = [f"{x}:1120" for x in DRAIN_SOUL[1:]] + ["52551:52550"]
    used = set()
    for _ in range(r.randint(0, 6)):
        if r.random() < 0.7:
            spell, ff = r.choice(AFFLICTIONS)
            fam = r.choice([5, 5, 5, 0])
        else:
            spell, first = r.choice(CURSE_RANKS)
            chain.append(f"{spell}:{first}")
            ff, fam = 0, 5
        who = r.choice("CCCO")
        if (spell, who) in used:
            continue
        used.add((spell, who))
        t.append(f"aura=O:{spell}:{fam}:{ff:x}:0:{who}:3:0:0:1:0:0:0")
    t.append(f"chain={','.join(chain)}")
    tal = r.choice([[], ["C52558"], ["C52559"], ["C52560"], ["C52558", "C52560"]])
    t.append(f"spells={','.join(tal) or 'none'}")
    if r.random() < 0.3:
        t.append(f"aura=C:{r.choice([52558, 52559, 52560])}:5:0:0:C:4:0:0:1:0:0:0")
    if doom:
        put(t, "o_alive", r.choice([0, 1]))
        put(t, "c_exists", r.choice([1, 1, 0]))
        put(t, "caster", r.choice([5, 5, 5, 1]))
    if not doom and r.random() < 0.6:
        put(t, "a_id", r.choice(DRAIN_SOUL))
        put(t, "caster", 5)
        put(t, "c_exists", 1)
        put(t, "famount", f"{r.uniform(1, 500):.4f}")
        put(t, "spells", r.choice(["C52558", "C52559", "C52560"]))
        # 99001: drain flags next to an affliction flag (the exclusion must win).
        mixed = [(99001, (1 << 14) | (1 << 1)), (99002, (1 << 3) | (1 << 10))]
        for spell, ff in r.sample(AFFLICTIONS[:7] + mixed, r.randint(1, 6)):
            if (spell, "C") not in used:
                used.add((spell, "C"))
                t.append(f"aura=O:{spell}:5:{ff:x}:0:C:3:0:0:1:0:0:0")
    t.append("victim=none")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


def periodic_case(r):
    """@brief One periodic hook call (OnPeriodicTick / OnPeriodicDummy / OnPeriodicTickEnd) of a ported script."""
    script = r.choice(list(PERIODIC))
    t = ["hook=periodic", f"script={script}", f"pkind={r.choice(['dummy', 'dummy', 'tick', 'tickend'])}"]
    t.append(f"a_id={r.choice(PERIODIC[script] + [r.randint(1, 60000)])}")
    t.append(f"eff={r.choice([1, 1, 0, 2])}")
    t.append(f"atype=4")
    t.append(f"amount={r.randint(-5, 100)}")
    t.append(f"a_bp0={r.choice([6, 13, 19, -1, r.randint(-50, 500)])}")
    t.append(f"a_dice0={r.choice([1, 1, 0])}")
    t.append(f"a_bp1={r.choice([34, 34, 0, -1, r.randint(-50, 500)])}")
    t.append(f"a_dice1={r.choice([1, 1, 0])}")
    t.append("victim=none")
    t.append(f"o_player={r.choice([1, 1, 1, 0])}")
    mx = r.choice([0, r.randint(1, 20000), r.randint(1, 20000), 2**32 - 1])
    t.append(f"o_maxpower={mx}")
    t.append(f"o_power={r.choice([mx, r.randint(0, mx), r.randint(0, mx), 0, min(mx + r.randint(1, 100), 2**32 - 1)])}")
    for _ in range(r.randint(0, 3)):
        t.append(f"o_aura={r.choice(DEVOTION + [45073, 45073, 45527, 45527, 999])}")
    if script == "spell_mage_arcane_meditation" and r.random() < 0.7:
        put(t, "pkind", "dummy")
        put(t, "eff", 1)
        put(t, "o_player", 1)
        put(t, "a_id", r.choice(PERIODIC[script]))
        mx = r.randint(1, 20000)
        put(t, "o_maxpower", mx)
        put(t, "o_power", r.randint(0, mx // 3))
        t.append(f"sib=134:{r.choice([6, 13, 19, 18, 39, 57])}")
    if script == "spell_mage_arcane_meditation" and r.random() < 0.3:
        mx = 100 * r.randint(1, 200)
        put(t, "o_maxpower", mx)
        put(t, "o_power", mx * 34 // 100)
        put(t, "a_bp1", 34)
        put(t, "a_dice1", 0)
    if script == "spell_mage_arcane_power":
        put(t, "pkind", r.choice(["tickend", "tickend", "dummy"]))
        t.append(f"o_alive={r.choice([1, 1, 1, 0])}")
        if r.random() < 0.4:
            mx = 10 * r.randint(1, 2000)
            put(t, "o_maxpower", mx)
            put(t, "o_power", r.choice([mx // 10, mx // 10 - 1, mx // 10 + 1]))
    if script == "spell_spell_momentum_passive":
        put(t, "pkind", r.choice(["dummy", "dummy", "dummy", "tick"]))
        t.append(f"o_moving={r.choice([0, 1])}")
        t.append(f"a_trig={r.choice([51002, 51002, 0, r.randint(1, 60000)])}")
    if script == "spell_shaman_calming_river" and r.random() < 0.7:
        put(t, "pkind", "dummy")
        t.append("o_aura=45527")
    if r.random() < 0.8:
        t.append(f"sib={r.choice([134, 134, 134, 4])}:{r.choice([6, 13, 19, 18, 39, 57, r.randint(-5, 100)])}")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


def steer_apply(r, script, t):
    """@brief Lines the case up with the hook's success path."""
    if script == "spell_druid_efflorescence":
        put(t, "apply", 0)
        put(t, "rmode", r.choice([1, 1, 1, 7, 0]))
        put(t, "atype", 8)
        put(t, "a_fam", 7)
        put(t, "a_ff", f"{r.choice([1 << 4, 1 << 6]):x}")
        put(t, "caster", 5)
        put(t, "c_exists", 1)
        put(t, "o_alive", 1)
        put(t, "a_dur", r.choice([r.randint(1, 15000), r.randint(1, 15000), -r.randint(1, 15000)]))
        put(t, "period", r.choice([3000, r.randint(1, 5000)]))
        put(t, "amount", r.randint(1, 3000))
        t.append(f"aura=C:51397:0:0:0:C:4:{r.choice([r.randint(1, 100), r.randint(1, 100), -r.randint(1, 100)])}:0:1:0:0:0")
    elif script == "spell_druid_moonclaw":
        put(t, "apply", 0)
        for sid in (24932, 24907):
            t.append(f"aura=O:{sid}:0:0:0:O:4:{r.choice([3, 4, 5, 10])}:0:1:0:0:0")
    elif script in ("spell_item_whispers_of_aln", "spell_turtle_taming_quest_credit"):
        put(t, "apply", 0)
        put(t, "rmode", 7)
        put(t, "o_alive", 1)
        put(t, "c_exists", 1)
        put(t, "c_alive", 1)
        put(t, "caster", 5)
        if script == "spell_item_whispers_of_aln":
            put(t, "state", r.choice([r.randint(1, 400), (1 << 32) | r.randint(0, 400)]))
        else:
            put(t, "a_id", r.choice(APPLY[script]))
    elif script == "spell_item_endless_bond_target":
        put(t, "apply", 0)
        put(t, "eff", 1)
        put(t, "c_exists", 1)
        put(t, "caster", r.choice([5, 9]))


def apply_case(r, script):
    """@brief One OnBeforeApply / OnAfterApply call: apply or removal (with its remove mode) of one effect."""
    apply = r.choice([0, 1])
    t = [f"hook=apply", f"script={script}", f"a_id={r.choice(APPLY[script])}", f"eff={r.choice([0, 0, 1, 2])}", f"apply={apply}"]
    t.append(f"rmode={0 if apply else r.choice([0, 1, 1, 2, 3, 4, 6, 7, 7])}")
    t.append(f"atype={r.choice([8, 8, 4, 78, r.randint(0, 226)])}")
    t.append(f"amount={r.choice([0, -5, r.randint(1, 3000), r.randint(1, 3000)])}")
    t.append(f"period={r.choice([0, 3000, 3000, r.randint(1, 5000)])}")
    t.append(f"a_dur={r.choice([0, -1, r.randint(1, 15000), r.randint(1, 15000)])}")
    t.append(f"a_stack={r.choice([1, 9, 10, 10, 11, r.randint(1, 20)])}")
    t.append(f"caster={r.choice([1, 5, 5, 3, 9])}")
    t.append(f"c_exists={r.choice([1, 1, 1, 0])}")
    t.append(f"c_alive={r.choice([1, 1, 1, 0])}")
    t.append(f"o_alive={r.choice([1, 1, 1, 0])}")
    t.append(f"o_player={r.choice([1, 1, 0])}")
    t.append(f"victim=none")
    fam, ff = r.choice([(7, 1 << 4), (7, 1 << 6), (7, 1 << 5), (0, 0)])
    t.append(f"a_fam={fam}")
    t.append(f"a_ff={ff:x}")
    t.append(f"a_trig={r.choice([0, 45413, r.randint(1, 60000)])}")
    t.append(f"spells={','.join(r.sample(['C19557', 'C19558', 'O19557', 'C1'], r.randint(0, 2)))}")
    for _ in range(r.randint(0, 3)):
        sid = r.choice([24932, 24907, 58248, 58249, 58250, 21009, 999])
        t.append(f"aura=O:{sid}:0:0:0:{r.choice('OOC')}:4:{r.choice([1, 2, 3, 4, 5, 10])}:0:1:0:0:{r.choice([0, 0, 1])}")
    if r.random() < 0.6:
        t.append(f"aura=C:51397:0:0:0:C:4:{r.choice([0, -10, r.randint(1, 100)])}:0:1:0:0:{r.choice([0, 0, 1])}")
    if script == "spell_item_whispers_of_aln":
        t.append(f"state={r.choice([0, r.randint(1, 400), (1 << 32) | r.randint(0, 400), 0xFFFFFF00])}")
    if script in MOD_SCRIPTS:
        mod_keys(r, script, t)
    if script == "spell_priest_power_word_shield":
        t.append(f"iabs={r.choice([0, -5, r.randint(1, 1000), r.randint(1, 1000), 2**31 - 1])}")
        t.append(f"a_mana={r.choice([0, r.randint(1, 600), 2**32 - 1])}")
        t.append(f"tal_bp={r.choice([0, 10, 20, -5, r.randint(-100, 2**31 - 1)])}:{r.choice([0, 25, 50, -1, r.randint(-100, 200)])}")
        if r.random() < 0.6:
            put(t, "apply", 0)
            put(t, "rmode", r.choice([6, 6, 6, 7, 2, 3]))
            put(t, "atype", r.choice([69, 69, 69, 97]))
            put(t, "caster", 5)
            put(t, "c_exists", 1)
            t.append(f"aura=C:45560:6:0:0:C:4:0:0:1:0:0:{r.choice([0, 0, 0, 1])}")
        elif r.random() < 0.5:
            t.append(f"aura=C:45560:6:0:0:C:4:0:0:1:0:0:{r.choice([0, 1])}")
    if script == "spell_mage_arcane_meditation":
        t.append(f"a_bp0={r.choice([6, 13, 19, r.randint(-50, 500)])}")
        t.append(f"a_dice0=1")
        t.append(f"a_bp1={r.choice([34, 34, r.randint(-50, 500)])}")
        t.append(f"a_dice1=1")
        mx = r.choice([0, r.randint(1, 20000)])
        t.append(f"o_maxpower={mx}")
        if r.random() < 0.3:
            mx = 100 * r.randint(1, 200)
            put(t, "o_maxpower", mx)
            put(t, "a_bp1", 34)
            put(t, "a_dice1", 0)
            t.append(f"o_power={mx * 34 // 100}")
        else:
            t.append(f"o_power={r.choice([mx, r.randint(0, mx // 4)])}")
        if r.random() < 0.5:
            put(t, "apply", 0)
            put(t, "eff", 1)
        t.append(f"sib={r.choice([134, 134, 4])}:{r.choice([6, 18, 39, r.randint(-5, 100)])}")
    if r.random() < 0.6:
        steer_apply(r, script, t)
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 10000
    r = random.Random(20261211)
    for _ in range(count):
        if r.random() < 0.15:
            print(" ".join(apply_case(r, r.choice(list(APPLY)))))
            continue
        if r.random() < 0.04:
            print(" ".join(regen_case(r)))
            continue
        if r.random() < 0.1:
            x = r.random()
            print(" ".join(init_case(r) if x < 0.2 else pamount_case(r) if x < 0.3 else pdamage_case(r) if x < 0.5 else trigger_case(r) if x < 0.65 else periodic_case(r)))
            continue
        check = r.random() < 0.2
        script = r.choice(list(CHECK if check else PROC))
        t = [f"hook={'check' if check else 'proc'}", f"script={script}"]
        aid = r.choice((CHECK if check else PROC)[script])
        eff = r.randint(0, 2)
        t += [f"a_id={aid}", f"eff={eff}", f"a_trig={r.randint(1, 30000)}"]
        t.append(f"atype={r.choice([65, 65, 42, 4, r.randint(0, 226)])}")
        t.append(f"amount={r.choice([r.randint(-5, 120), r.randint(-5, 120), r.randint(0, 10**6), -1])}")
        t.append(f"misc={r.choice([836, 988, 989, 0, r.randint(0, 1000)])}")
        t.append(f"charges={r.choice([0, 1, 1, 2, r.randint(3, 10)])}")
        t.append(f"cooldown={r.choice([0, 0, 1, r.randint(2, 60)])}")
        t.append(f"is_victim={r.choice([1, 1, 0])}")
        t.append(f"a_chance={r.choice([0, 15, 100, r.randint(0, 100)])}")
        t.append(f"chance_mod={r.choice([0, 0, r.uniform(-20, 50)]):.2f}")
        t.append(f"c_exists={r.choice([1, 1, 0])}")
        t.append(f"combo={r.choice([0, r.randint(1, 5)])}")
        t.append(f"att={r.choice([0, 1, 2, 2])}")
        t.append(f"dur={r.choice([-1, 0, 8000, 9000, r.randint(1, 30000)])}")
        if r.random() < 0.85:
            t.append(f"tspell=51514:0:0:{r.choice([0, 1000, 2000, 3000, r.randint(1, 9000)])}")
        t.append(f"form={r.choice([0, 1, 1, 5])}")
        t.append(f"crit={r.uniform(0, 40):.3f}")
        t.append(f"friend={r.choice([1, 0])}")
        t.append(f"a_bp0={r.randint(-1, 30)}")
        t.append(f"a_dice0={r.choice([0, 1])}")
        for tid in (51442, 51443):
            if r.random() < 0.85:
                t.append(f"tspell={tid}:{r.randint(-1, 60)}:{r.choice([0, 1])}")
        druid_auras(r, t)
        t.append(f"c_alive={r.choice([1, 1, 0])}")
        for _ in range(r.randint(0, 2)):
            t.append(f"cd={r.choice('OVC')}:{r.choice([52513, 52513, 999])}")
        t.append(f"seed={r.randint(1, 2**31)}")
        t.append(f"absorbed={r.choice([0, 0, r.randint(1, 500)])}")
        victim = r.choice(["alive", "alive", "alive", "dead", "none"])
        t.append(f"caster={r.choice([9, 9, 1, 5, 3])}")
        pid = proc_spell(r, t)
        t.append(f"flag={r.choice([0, 0x4000, 0x14, 0x8, 0x20, 0x20000, r.getrandbits(20)])}")
        t.append(f"ex={r.choice([0, 2, 1, 0x8, 0x10, r.getrandbits(16)])}")
        t.append(f"damage={r.choice([0, r.randint(1, 3000), r.randint(1, 3000), r.randint(10**6, 5 * 10**7)])}")
        if script == "spell_priest_book_of_prayer" and pid is not None:
            first = r.choice([pid, pid, r.randint(100, 30000)])
            t.append(f"first={first}")
            t.append(f"state={r.choice([0, first, r.randint(100, 30000)])}")
        t.append(f"o_maxhp={r.choice([r.randint(1, 9000), r.randint(10**6, 3 * 10**6)])}")
        t.append(f"o_player={r.choice([1, 1, 1, 0])}")
        t.append(f"o_alive={r.choice([1, 1, 1, 0])}")
        t.append(f"o_ptype={r.choice([0, 0, 0, 1, 3])}")
        t.append(f"o_power={r.choice([0, r.randint(0, 9000)])}")
        t.append(f"o_maxpower={r.choice([0, r.randint(0, 9000), r.randint(10**6, 10**8)])}")
        t.append(f"o_cmana={r.choice([0, r.randint(1, 2000)])}")
        t.append(f"o_chp={r.choice([0, r.randint(1, 5000)])}")
        t.append(f"o_agi={r.uniform(0, 400):.3f}")
        t.append(f"o_cost={r.choice([0, r.randint(1, 900)])}")
        t.append(f"o_face={r.choice([1, 1, 0])}")
        t.append(f"o_cc={r.choice([0, 0, 1])}")
        for a in r.sample(ENRAGED + [45557, 45558, 999], r.randint(0, 2)):
            t.append(f"o_aura={a}")
        t.append(f"victim={victim}")
        if victim != "none":
            t.append(f"v_pct={r.choice([20.0, 19.99, 20.01, r.uniform(0, 100)]):.2f}")
            t.append(f"v_armor={r.randint(1, 100)}")
            t.append(f"v_creature={r.choice([1, 1, 0])}")
            t.append(f"v_immune={r.choice([0, 1 << 6, 1 << 12, (1 << 6) | (1 << 12), r.getrandbits(32)])}")
            if r.random() < 0.5:
                t.append(f"v_ign={r.randint(1, 5)}:{r.choice([0, r.randint(1, 3000)])}")
            for a in r.sample([45557, 45558, 12880, 999], r.randint(0, 2)):
                t.append(f"v_aura={a}")
        if r.random() < 0.7:
            t.append("enemy=1")
            t.append(f"e_pct={r.choice([20.0, 19.99, 20.01, r.uniform(0, 100)]):.2f}")
            t.append(f"e_armor={r.randint(1, 100)}")
        t.append(steps(r, pid, script))
        if not check or script.startswith(("spell_hunter_", "spell_paladin_", "spell_shaman_", "spell_warlock_", "spell_item_", "spell_loop_", "spell_freezing", "spell_vampirism")):
            shape(r, script, t)
        for k in ("r1", "r2"):
            if r.random() < 0.8:
                t.append(f"{k}={r.randint(-1, 20)}:{r.choice([0, 1, r.randint(0, 5)])}")
        print(" ".join(t))


VALUE = {
    "spell_item_gnomish_death_ray_periodic": [13493],
    "spell_rogue_exploit_vulnerability": [52539],
    "spell_rogue_rupture": [1943, 8639, 11275],
    "spell_rogue_cloaked_in_shadows": [52708],
    "spell_warlock_rapid_deterioration": [52555, 52556],
    "spell_warlock_unleashed_potential_effect": [51718, 51719, 51720],
    "spell_druid_tree_of_life_aura": [45707],
    "spell_paladin_vengeance": [20050, 20052, 20053, 20054, 20055],
    "spell_shaman_stoneskin": [8072, 10405],
}


def absorb_case(r):
    """@brief One OnAbsorb call: the shield's current absorb (already capped at the damage) and the damage left."""
    t = ["hook=absorb", "script=spell_shaman_earthen_bulwark"]
    t.append(f"a_id={r.choice([58128, 58129, 58130, 58130, r.randint(1, 60000)])}")
    eff = r.choice([0, 0, 1, 2])
    t.append(f"eff={eff}")
    for k in ("a_bp0", "a_bp1", "a_bp2"):
        t.append(f"{k}={r.choice([4, 9, 14, -1, -20, r.randint(-100, 300), r.randint(-2**31, 2**31 - 1000)])}")
    for k in ("a_dice0", "a_dice1", "a_dice2"):
        t.append(f"{k}={r.choice([0, 1, 1, r.randint(0, 20)])}")
    rem = r.choice([0, 1, r.randint(1, 500), r.randint(1, 20000), r.randint(10**7, 2**31 - 1), r.randint(-100, 0)])
    t.append(f"remaining={rem}")
    t.append(f"absorb={r.choice([rem, r.randint(1, 3000), r.randint(1, 2**31 - 1)])}")
    t.append("steps=1000:1000:0:0")
    return t


def value_case(r):
    """@brief One OnAuraValueCalculate call: the caster (owner, victim or none) and the target's state around it."""
    script = r.choice(list(VALUE))
    t = ["hook=value", f"script={script}"]
    t.append(f"a_id={r.choice(VALUE[script] + [r.randint(1, 60000)])}")
    eff = r.choice([0, 0, 1, 2])
    t.append(f"eff={eff}")
    t.append(f"a_an={eff}:{r.choice([3, 10, 3, 10, r.randint(0, 200)])}")
    t.append(f"value={r.choice([0, r.randint(-50, 50), r.randint(1, 3000), r.randint(-2**31, 2**31 - 1)])}")
    t.append(f"a_stack={r.choice([1, 1, 2, 5, r.randint(0, 255)])}")
    t.append(f"added={r.choice([1, 1, 0])}")
    for k in ("a_bp0", "a_bp1"):
        t.append(f"{k}={r.choice([5, 10, 25, -1, r.randint(-100, 300), r.randint(-2**31, 2**31 - 1000)])}")
    for k in ("a_dice0", "a_dice1"):
        t.append(f"{k}={r.choice([0, 1, 1, r.randint(0, 20)])}")
    victim = r.choice(["alive", "alive", "none"])
    t.append(f"victim={victim}")
    t.append(f"caster={r.choice([1, 1, 9, 3]) if victim != 'none' else r.choice([1, 1, 3])}")
    for p in ("o_", "v_"):
        t.append(f"{p}player={r.choice([1, 1, 0])}")
        t.append(f"{p}ap={r.choice([0.0, r.uniform(0, 3000), r.uniform(0, 3000), r.uniform(1e8, 1e10), -r.uniform(0, 500)]):.3f}")
        t.append(f"{p}apvs={r.choice([0, 0, r.randint(1, 200), r.randint(-100, 0)])}")
        t.append(f"{p}spirit={r.choice([0.0, r.uniform(0, 600), r.uniform(1e7, 1e9)]):.3f}")
        t.append(f"{p}cs={r.choice([1.0, 0.8, 0.5, 1.25, 0.0, -0.2, r.uniform(0.01, 3)]):.4f}")
        t.append(f"{p}maxhp={r.choice([r.randint(1, 9000), r.randint(10**6, 3 * 10**9)])}")
        unit = p[0].upper()
        for a in r.sample([25780, 16295, 16259, 999], r.randint(0, 2)):
            t.append(f"{p}aura={a}")
        for _ in range(r.randint(0, 2)):
            sid = r.choice([52707, 52709, 52709, 999])
            amount = r.choice([10, 20, 30, r.randint(-50, 200), r.randint(-2**31, 2**31 - 1)])
            t.append(f"aura={unit}:{sid}:8:0:0:{unit}:4:{amount}:0:1:0:0:{r.choice([0, 0, 1])}")
    t.append(f"combo={r.choice([0, 1, 3, 5, r.randint(0, 255)])}")
    t.append(f"v_combo={r.choice([0, 2, 5])}")
    t.append(f"o_ctmask={r.choice([0, 1, 32, r.getrandbits(12)])}")
    t.append(f"spower={r.choice([0, r.randint(1, 800), r.randint(-200, 0), r.randint(10**6, 2**31 - 1)])}")
    if r.random() < 0.6:
        t.append(f"spshadow={r.choice([0, r.randint(1, 800), r.randint(-200, 0), r.randint(10**6, 2**31 - 1)])}")
    for tid in (16295, 16259):
        if r.random() < 0.85:
            t.append(f"t1spell={tid}:{r.choice([9, 19, -1, -150, r.randint(-200, 400)])}:{r.choice([0, 1])}")
    t.append(f"seed={r.randint(1, 2**31)}")
    t.append("steps=1000:1000:0:0")
    return t


main()
r2 = random.Random(20261212)
for _ in range(2000):
    print(" ".join(value_case(r2)))
r3 = random.Random(20261213)
for _ in range(1000):
    print(" ".join(absorb_case(r3)))
