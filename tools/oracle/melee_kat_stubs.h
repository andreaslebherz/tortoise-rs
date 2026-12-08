/**
 * @brief Stand-ins for the server classes the melee formulas touch, so the reference functions (copied verbatim
 * by extract_functions.py) compile in melee_kat. Every unit keeps its harness inputs in `KatData`; the stub
 * methods answer from it. Casts like `(Creature*)this` work because the subclasses add no data.
 */
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <list>
#include <map>
#include <utility>
#include <vector>

typedef uint64_t uint64;
typedef int64_t int64;
typedef uint32_t uint32;
typedef uint16_t uint16;
typedef uint8_t uint8;
typedef int32_t int32;

#include "mersennetwister/MersenneTwister.h"

#define DEBUG_FILTER_LOG(...) ((void)0)
#define DEBUG_LOG(...) ((void)0)
#define DEBUG_UNIT(...) ((void)0)
#define ASSERT(x) ((void)0)

/** @brief The draw stream of the harness (the server's per-thread MTRand). */
extern MTRand* katRand;

/** @brief Util.cpp `urand`. */
inline uint32 urand(uint32 min, uint32 max) { return katRand->randInt(max - min) + min; }
/** @brief Util.cpp `irand`. */
inline int32 irand(int32 min, int32 max) { return int32(katRand->randInt(max - min)) + min; }
/** @brief Util.cpp `frand`. */
inline float frand(float min, float max) { return katRand->randExc(max - min) + min; }
/** @brief Util.h `roll_chance_i`. */
inline bool roll_chance_i(int chance) { return chance > irand(0, 99); }

enum WeaponAttackType { BASE_ATTACK = 0, OFF_ATTACK = 1, RANGED_ATTACK = 2, MAX_ATTACK };
enum MeleeHitOutcome
{
    MELEE_HIT_EVADE, MELEE_HIT_MISS, MELEE_HIT_DODGE, MELEE_HIT_BLOCK, MELEE_HIT_PARRY,
    MELEE_HIT_GLANCING, MELEE_HIT_CRIT, MELEE_HIT_CRUSHING, MELEE_HIT_NORMAL, MELEE_HIT_BLOCK_CRIT
};
enum DamageEffectType { DIRECT_DAMAGE = 0, SPELL_DIRECT_DAMAGE = 1, DOT = 2 };
enum SpellEffectIndex { EFFECT_INDEX_0 = 0 };
enum SpellSchoolMask : uint32 { SPELL_SCHOOL_MASK_NORMAL = 1 };
inline SpellSchoolMask GetSchoolMask(uint32 school) { return SpellSchoolMask(1u << school); }
typedef uint32 AuraType;
#define MAX_ITEM_PROTO_DAMAGES 5

enum
{
    HITINFO_NORMALSWING = 0x0, HITINFO_AFFECTS_VICTIM = 0x2, HITINFO_LEFTSWING = 0x4, HITINFO_UNK3 = 0x8,
    HITINFO_MISS = 0x10, HITINFO_ABSORB = 0x20, HITINFO_RESIST = 0x40, HITINFO_CRITICALHIT = 0x80,
    HITINFO_GLANCING = 0x4000, HITINFO_CRUSHING = 0x8000, HITINFO_SWINGNOHITSOUND = 0x80000,
};
enum
{
    VICTIMSTATE_UNAFFECTED = 0, VICTIMSTATE_NORMAL = 1, VICTIMSTATE_DODGE = 2, VICTIMSTATE_PARRY = 3,
    VICTIMSTATE_BLOCKS = 5, VICTIMSTATE_EVADES = 6, VICTIMSTATE_IS_IMMUNE = 7,
};
enum
{
    PROC_FLAG_DEAL_MELEE_SWING = 1, PROC_FLAG_TAKE_MELEE_SWING = 2, PROC_FLAG_MAIN_HAND_WEAPON_SWING = 4,
    PROC_FLAG_OFF_HAND_WEAPON_SWING = 8, PROC_FLAG_DEAL_RANGED_ATTACK = 16, PROC_FLAG_TAKE_RANGED_ATTACK = 32,
    PROC_FLAG_TAKEN_ANY_DAMAGE = 64,
    PROC_EX_NORMAL_HIT = 1, PROC_EX_CRITICAL_HIT = 2, PROC_EX_MISS = 4, PROC_EX_DODGE = 8, PROC_EX_PARRY = 16,
    PROC_EX_BLOCK = 32, PROC_EX_EVADE = 64, PROC_EX_IMMUNE = 128, PROC_EX_ABSORB = 256,
};
enum
{
    SPELL_AURA_MOD_DAMAGE_DONE = 13, SPELL_AURA_MOD_DAMAGE_TAKEN = 14, SPELL_AURA_MOD_PARRY_PERCENT = 47,
    SPELL_AURA_MOD_DODGE_PERCENT = 49, SPELL_AURA_MOD_BLOCK_PERCENT = 51, SPELL_AURA_MOD_CRIT_PERCENT = 52,
    SPELL_AURA_MOD_HIT_CHANCE = 54, SPELL_AURA_MOD_DAMAGE_DONE_CREATURE = 59,
    SPELL_AURA_MOD_DAMAGE_PERCENT_DONE = 79, SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN = 87,
    SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS = 102, SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN = 113,
    SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT = 114, SPELL_AURA_MOD_TARGET_RESISTANCE = 123,
    SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN = 125, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT = 126,
    SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS = 127, SPELL_AURA_MOD_RANGED_ATTACK_POWER_VERSUS = 131,
    SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS = 165, SPELL_AURA_MOD_DAMAGE_DONE_VERSUS = 168,
    SPELL_AURA_MOD_CRIT_PERCENT_VERSUS = 169, SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE = 184,
    SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE = 185, SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE = 187,
    SPELL_AURA_MOD_ATTACKER_RANGED_CRIT_CHANCE = 188, SPELL_AURA_MOD_AOE_DAMAGE_PERCENT_TAKEN = 194,
    SPELL_AURA_MOD_PERIODIC_DAMAGE_PERCENT_TAKEN = 197, SPELL_AURA_MOD_CRIT_DAMAGE_BONUS_TAKEN = 198,
    SPELL_AURA_MOD_IGNORE_TARGET_ARMOR = 212, SPELL_AURA_MOD_DAMAGE_TAKEN_FROM_CASTER_PET = 220,
    SPELL_AURA_MOD_BLOCK_DAMAGE_PERCENT = 224, SPELL_AURA_MOD_PET_MELEE_HIT_PERCENT_OF_OWNER = 230,
};
enum
{
    SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS, SPELL_ATTR_EX4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
    SPELL_EFFECT_SCHOOL_DAMAGE, SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
    SPELL_DAMAGE_CLASS_MELEE = 2, SPELL_DAMAGE_CLASS_RANGED = 3, SPELLFAMILY_PALADIN = 10,
    SPELLMOD_DAMAGE = 0, SPELLMOD_DOT = 22,
};
enum
{
    CREATURE_FLAG_EXTRA_NO_PARRY = 0x4, CREATURE_FLAG_EXTRA_NO_BLOCK = 0x10, CREATURE_FLAG_EXTRA_NO_CRUSH = 0x20,
    CREATURE_FLAG_EXTRA_ALWAYS_CRUSH = 0x2000,
};
enum { CREATURE_TYPE_TOTEM = 11 };
enum TypeID { TYPEID_UNIT = 3, TYPEID_PLAYER = 4 };
enum SpellSchools { SPELL_SCHOOL_NORMAL = 0, MAX_SPELL_SCHOOL = 7 };
enum { SPELL_SCHOOL_MASK_HOLY = 2 };
inline SpellSchools GetFirstSchoolInMask(SpellSchoolMask mask)
{
    for (int i = 0; i < MAX_SPELL_SCHOOL; ++i)
        if (mask & (1 << i))
            return SpellSchools(i);
    return SPELL_SCHOOL_NORMAL;
}
enum { UNIT_STAT_STUNNED = 0x8, UNIT_STAT_PENDING_STUNNED = 0x10000 };
enum { CURRENT_MELEE_SPELL = 0, CURRENT_GENERIC_SPELL = 1, CURRENT_FIRST_NON_MELEE_SPELL = 1, CURRENT_MAX_SPELL = 4 };
enum { SKILL_DEFENSE = 95, SKILL_UNARMED = 162, SKILL_FERAL_COMBAT = 134 };
enum { INVENTORY_SLOT_BAG_0 = 255, EQUIPMENT_SLOT_OFFHAND = 16 };
enum
{
    INVTYPE_WEAPON = 13, INVTYPE_RANGED = 15, INVTYPE_2HWEAPON = 17, INVTYPE_WEAPONMAINHAND = 21,
    INVTYPE_WEAPONOFFHAND = 22, INVTYPE_THROWN = 25, INVTYPE_RANGEDRIGHT = 26,
};
enum { ITEM_SUBCLASS_WEAPON_DAGGER = 15 };
enum { PLAYER_CHEAT_ALWAYS_CRIT, PLAYER_CHEAT_NO_DAMAGE_RNG, PLAYER_CHEAT_UNRANDOMIZE };
enum HappinessState { UNHAPPY = 1, CONTENT = 2, HAPPY = 3 };
enum PetType { SUMMON_PET = 0, HUNTER_PET = 1 };
enum UnitMods { UNIT_MOD_DAMAGE_MAINHAND = 0, UNIT_MOD_DAMAGE_OFFHAND = 1, UNIT_MOD_DAMAGE_RANGED = 2 };
enum UnitModifierType { TOTAL_PCT = 3 };
enum
{
    UNIT_FIELD_MINDAMAGE, UNIT_FIELD_MAXDAMAGE, UNIT_FIELD_MINOFFHANDDAMAGE, UNIT_FIELD_MAXOFFHANDDAMAGE,
    UNIT_FIELD_MINRANGEDDAMAGE, UNIT_FIELD_MAXRANGEDDAMAGE, PLAYER_CRIT_PERCENTAGE, PLAYER_RANGED_CRIT_PERCENTAGE,
    PLAYER_DODGE_PERCENTAGE, PLAYER_PARRY_PERCENTAGE, PLAYER_BLOCK_PERCENTAGE, KAT_FLOAT_FIELDS,
};
enum { GAMEOBJECT_LEVEL, GAMEOBJECT_TYPE_CHEST = 3, GAMEOBJECT_TYPE_TRAP = 6 };
enum { CONFIG_UINT32_WORLD_BOSS_LEVEL_DIFF };
enum { UNITHOOK_MODIFY_MELEE_DAMAGE };
#define CLASSMASK_WAND_USERS ((1 << (5 - 1)) | (1 << (8 - 1)) | (1 << (9 - 1)))
#define PLAYER_MAX_LEVEL 60

/** @brief World config: only the boss level difference is read. */
struct KatWorld
{
    uint32 getConfig(int) const { return 3; }
};
static KatWorld sWorld;

/** @brief Log sink. */
struct KatLog
{
    void outString(const char*, ...) {}
};
static KatLog sLog;

/** @brief Script hooks: none enabled. */
struct UnitScript
{
    virtual void ModifyMeleeDamage(class Unit*, class Unit*, uint32&) {}
};
template <class T>
struct ScriptRegistry
{
    template <class F>
    static void ForEachEnabledHook(int, F&&) {}
};

struct ObjectGuid
{
    uint64 raw = 0;
    bool operator==(ObjectGuid const& o) const { return raw == o.raw; }
};

struct Modifier
{
    int32 m_amount = 0;
    int32 m_miscvalue = 0;
};

/** @brief A spell; the white-swing paths read none of its attributes. */
struct SpellEntry
{
    uint32 Id = 0;
    int32 EquippedItemClass = -1;
    uint32 DmgClass = 0;
    uint32 SpellFamilyName = 0;
    bool HasAttribute(int) const { return false; }
    bool HasEffect(int) const { return false; }
    uint32 GetSpellSchoolMask() const { return 1; }
    bool IsAreaOfEffectSpell() const { return false; }
    bool IsPositiveSpell() const { return true; }
};

struct Aura
{
    Modifier mod;
    SpellEntry proto;
    ObjectGuid caster;
    Modifier* GetModifier() { return &mod; }
    Modifier const* GetModifier() const { return &mod; }
    SpellEntry const* GetSpellProto() const { return &proto; }
    ObjectGuid GetCasterGuid() const { return caster; }
    uint32 GetId() const { return proto.Id; }
};

struct ItemPrototype
{
    uint32 InventoryType = INVTYPE_WEAPON;
    uint32 SubClass = 0;
    uint32 Block = 0;
    uint32 skill = 0;
    uint32 GetProficiencySkill() const { return skill; }
};

struct Item
{
    ItemPrototype proto;
    bool broken = false;
    ItemPrototype const* GetProto() const { return &proto; }
    bool IsBroken() const { return broken; }
    bool IsFitToSpellRequirements(SpellEntry const*) const { return true; }
};

struct Spell
{
    SpellEntry const* m_spellInfo = nullptr;
};

struct GameObjectInfo
{
    uint32 type = 0;
    struct { uint32 level = 0; } chest, trap;
};

/** @brief Harness inputs of one unit. */
struct KatData
{
    bool player = false, pet = false, totem = false, worldboss = false, feral = false, standing = true;
    bool evading = false, stunned = false, casting = false, behind = false;
    bool can_parry = false, can_block = false, shield = false, dual_wield = false;
    bool has_weapon[3] = {false, false, false};
    uint32 level = 1, defense = 5, weapon_skill[3] = {5, 5, 5};
    float floats[KAT_FLOAT_FIELDS] = {};
    int32 armor = 0;
    uint32 extra_flags = 0, school_mask = 1, creature_type = 7, class_mask = 1;
    uint32 attack_time[3] = {2000, 2000, 2000};
    float total_pct[3] = {1.0f, 1.0f, 1.0f};
    uint32 shield_block_value = 0, immune_mask = 0;
    int32 resist[7] = {};
    std::vector<std::pair<uint32, Aura>> auras;
};

class Unit;
class Player;
class Creature;
class Pet;
class GameObject;
class WorldObject;

/** @brief Every member the reference functions call; data lives here so any cast reads the same object. */
class WorldObject
{
public:
    typedef std::list<Aura*> AuraList;

    KatData kat;
    std::map<uint32, AuraList> m_auraLists;
    Item m_items[3];
    Item m_offhandItem;
    Spell* m_currentSpells[CURRENT_MAX_SPELL] = {};
    uint8 m_weaponDamageCount[MAX_ATTACK] = {1, 1, 1};
    float m_modMeleeHitChance = 0.0f;
    float m_modRangedHitChance = 0.0f;
    float m_modSpellHitChance = 0.0f;

    /** @brief Builds the aura lists and hit chance totals from `kat.auras` (as the aura handlers would). */
    void KatFinish()
    {
        m_auraLists.clear();
        for (auto& a : kat.auras)
        {
            m_auraLists[a.first].push_back(&a.second);
            if (a.first == SPELL_AURA_MOD_HIT_CHANCE)
            {
                if (a.second.proto.Id != 22780)
                    m_modMeleeHitChance += a.second.mod.m_amount;
                m_modRangedHitChance += a.second.mod.m_amount;
            }
        }
        for (int i = 0; i < 3; ++i)
            m_items[i].proto.skill = 1000 + i;
        m_offhandItem.proto.Block = kat.shield ? 1 : 0;
    }

    TypeID GetTypeId() const { return kat.player ? TYPEID_PLAYER : TYPEID_UNIT; }
    bool IsPlayer() const { return kat.player; }
    bool IsCreature() const { return !kat.player; }
    bool IsUnit() const { return true; }
    bool IsPet() const { return kat.pet; }
    Unit* ToUnit() { return reinterpret_cast<Unit*>(this); }
    Unit const* ToUnit() const { return reinterpret_cast<Unit const*>(this); }
    Player* ToPlayer() { return kat.player ? reinterpret_cast<Player*>(this) : nullptr; }
    Player const* ToPlayer() const { return kat.player ? reinterpret_cast<Player const*>(this) : nullptr; }
    Creature const* ToCreature() const { return kat.player ? nullptr : reinterpret_cast<Creature const*>(this); }
    Pet const* ToPet() const { return kat.pet ? reinterpret_cast<Pet const*>(this) : nullptr; }
    GameObject const* ToGameObject() const { return nullptr; }

    uint32 GetLevel() const { return kat.level; }
    uint32 GetLevelForTarget(WorldObject const* target = nullptr) const;
    uint16 GetSkillMaxForLevel(WorldObject const* target = nullptr) const { return GetLevelForTarget(target) * 5; }
    uint32 GetUnitMeleeSkill(WorldObject const* target = nullptr) const { return GetLevelForTarget(target) * 5; }
    uint32 GetWeaponSkillValue(WeaponAttackType attType, WorldObject const* target = nullptr) const;
    uint32 GetDefenseSkillValue(WorldObject const* target = nullptr) const;
    SpellSchoolMask GetMeleeDamageSchoolMask() const { return SpellSchoolMask(kat.school_mask); }
    float GetAPMultiplier(WeaponAttackType attType, bool normalized) const;
    uint32 CalcArmorReducedDamage(Unit* pVictim, uint32 damage) const;
    uint32 MeleeDamageBonusDone(Unit* pVictim, uint32 pdamage, WeaponAttackType attType, SpellEntry const* spellProto = nullptr, SpellEffectIndex effectIndex = EFFECT_INDEX_0, DamageEffectType damagetype = DIRECT_DAMAGE, uint32 stack = 1, Spell* spell = nullptr, bool flat = true);
    float SpellBonusWithCoeffs(SpellEntry const*, SpellEffectIndex, float total, int32, int32, DamageEffectType, bool, WorldObject*, Spell*) { return total; }
    ObjectGuid GetObjectGuid() const { return ObjectGuid(); }
    uint32 GetUInt32Value(int) const { return 0; }
    GameObjectInfo const* GetGOInfo() const { static GameObjectInfo info; return &info; }

    // Unit
    bool IsAlive() const { return true; }
    bool IsStandingUp() const { return kat.standing; }
    bool HasInArc(Unit const*) const { return !kat.behind; }
    bool IsNonMeleeSpellCasted(bool) const { return kat.casting; }
    bool HasUnitState(uint32 mask) const { return kat.stunned && (mask & UNIT_STAT_STUNNED); }
    bool HasAura(uint32) const { return false; }
    Unit* GetVictim() const { return nullptr; }
    Unit* GetOwner() const { return nullptr; }
    Player* GetSpellModOwner() const { return nullptr; }
    float GetFloatValue(int field) const { return kat.floats[field]; }
    uint32 GetCreatureType() const { return kat.creature_type; }
    uint32 GetCreatureTypeMask() const
    {
        uint32 creatureType = GetCreatureType();
        return creatureType ? (1 << (creatureType - 1)) : 0;
    }
    int32 GetArmor() const { return kat.armor; }
    int32 GetResistance(uint32 school) const { return school == 0 ? kat.armor : kat.resist[school]; }
    float GetSpellResistChance(Unit const* victim, uint32 schoolMask, bool innateResists) const;
    float RollMagicResistanceMultiplierOutcomeAgainst(float resistanceChance, SpellSchoolMask schoolMask, DamageEffectType damagetype, SpellEntry const* spellProto) const;
    uint32 GetAttackTime(WeaponAttackType att) const { return kat.attack_time[att]; }
    float GetModifierValue(UnitMods mod, UnitModifierType) const { return kat.total_pct[mod]; }
    uint32 GetShieldBlockValue() const { return kat.shield_block_value; }
    uint32 GetClassMask() const { return kat.class_mask; }
    bool IsInFeralForm() const { return kat.feral; }
    bool HaveOffhandWeapon() const { return kat.dual_wield; }
    uint32 GetWeaponDamageSchool(WeaponAttackType, uint32) const { return 0; }
    bool IsImmuneToDamage(SpellSchoolMask mask) const { return kat.immune_mask & mask; }
    /** @brief The resist part of `CalculateDamageAbsorbAndResist` (no absorb, split or immunity auras). */
    void CalculateDamageAbsorbAndResist(WorldObject* pCaster, SpellSchoolMask schoolMask, DamageEffectType damagetype, uint32 damage, uint32* absorb, int32* resist, SpellEntry const* spellProto)
    {
        *absorb = 0;
        *resist = 0;
        if (!pCaster || !damage)
            return;
        bool canResist = (schoolMask & SPELL_SCHOOL_MASK_NORMAL) == 0;
        float const resistanceChance = pCaster->GetSpellResistChance(ToUnit(), schoolMask, true);
        if (canResist || resistanceChance < 0)
        {
            const float multiplier = RollMagicResistanceMultiplierOutcomeAgainst(resistanceChance, schoolMask, damagetype, spellProto);
            *resist = int32(int64(damage) * multiplier);
        }
    }
    AuraList const& GetAurasByType(AuraType type) const
    {
        static AuraList const empty;
        auto it = m_auraLists.find(type);
        return it == m_auraLists.end() ? empty : it->second;
    }
    int32 GetTotalAuraModifier(AuraType auratype) const;
    float GetTotalAuraMultiplier(AuraType auratype) const;
    int32 GetTotalAuraModifierByMiscMask(AuraType auratype, uint32 misc_mask) const;
    float GetTotalAuraMultiplierByMiscMask(AuraType auratype, uint32 misc_mask) const;

    // Creature / Pet
    bool IsInEvadeMode() const { return kat.evading; }
    bool IsTotem() const { return kat.totem; }
    bool IsWorldBoss() const { return !kat.pet && kat.worldboss; }
    bool HasExtraFlag(uint32 flag) const { return kat.extra_flags & flag; }
    PetType getPetType() const { return SUMMON_PET; }
    HappinessState GetHappinessState() const { return CONTENT; }
    int32 GetBonusDamage() const { return 0; }

    // Player
    bool HasOption(int) const { return false; }
    Item* GetWeaponForAttack(WeaponAttackType att, bool, bool) const
    {
        return kat.has_weapon[att] ? const_cast<Item*>(&m_items[att]) : nullptr;
    }
    Item* GetItemByPos(uint8, uint8) const { return const_cast<Item*>(&m_offhandItem); }
    uint32 GetSkillValue(uint32 skill) const
    {
        if (skill == SKILL_DEFENSE)
            return kat.defense;
        if (skill == SKILL_UNARMED)
            return kat.weapon_skill[0];
        return kat.weapon_skill[skill - 1000];
    }
    uint32 GetSkillMax(uint32 skill) const { return GetSkillValue(skill); }
    bool CanParry() const { return kat.can_parry; }
    bool CanBlock() const { return kat.can_block; }
    bool CanUseEquippedWeapon(WeaponAttackType) const { return true; }
    void CalculateMinMaxDamage(WeaponAttackType, bool, float& lo, float& hi, uint8) const { lo = hi = 0.0f; }
    template <class T>
    void ApplySpellMod(uint32, int, T&, Spell*) {}
};

/** @brief The reference `Unit` methods are defined on this class. */
class Unit : public WorldObject
{
public:
    void CalculateMeleeDamage(Unit* pVictim, uint32 damage, struct CalcDamageInfo* damageInfo, WeaponAttackType attackType);
    MeleeHitOutcome RollMeleeOutcomeAgainst(Unit const* pVictim, WeaponAttackType attType) const;
    MeleeHitOutcome RollMeleeOutcomeAgainst(Unit const* pVictim, WeaponAttackType attType, int32 crit_chance, int32 miss_chance, int32 dodge_chance, int32 parry_chance, int32 block_chance, bool SpellCasted) const;
    uint32 CalculateDamage(WeaponAttackType attType, bool normalized, uint8 index) const;
    float MeleeMissChanceCalc(Unit const* pVictim, WeaponAttackType attType) const;
    float GetUnitDodgeChance() const;
    float GetUnitParryChance() const;
    float GetUnitBlockChance() const;
    float GetUnitCriticalChance(WeaponAttackType attackType, Unit const* pVictim) const;
    uint32 MeleeDamageBonusTaken(WorldObject* pCaster, uint32 pdamage, WeaponAttackType attType, SpellEntry const* spellProto = nullptr, SpellEffectIndex effectIndex = EFFECT_INDEX_0, DamageEffectType damagetype = DIRECT_DAMAGE, uint32 stack = 1, Spell* spell = nullptr, bool flat = true);
};

class Player : public Unit {};
class Creature : public Unit {};
class Pet : public Creature {};
class GameObject : public WorldObject {};

struct SubDamageInfo
{
    SpellSchoolMask damageSchoolMask = SPELL_SCHOOL_MASK_NORMAL;
    uint32 damage = 0;
    uint32 absorb = 0;
    int32 resist = 0;
};

struct CalcDamageInfo
{
    Unit* attacker = nullptr;
    Unit* target = nullptr;
    uint32 totalDamage = 0;
    uint32 totalAbsorb = 0;
    int32 totalResist = 0;
    SubDamageInfo subDamage[MAX_ITEM_PROTO_DAMAGES] = {};
    uint32 blocked_amount = 0;
    uint32 HitInfo = HITINFO_NORMALSWING;
    uint32 TargetState = VICTIMSTATE_UNAFFECTED;
    WeaponAttackType attackType = BASE_ATTACK;
    uint32 procAttacker = 0;
    uint32 procVictim = 0;
    uint32 procEx = 0;
    uint32 cleanDamage = 0;
    MeleeHitOutcome hitOutCome = MELEE_HIT_EVADE;
};

/** @brief The free `ToUnit` of Object.h. */
inline Unit const* ToUnit(WorldObject const* o) { return o ? o->ToUnit() : nullptr; }
