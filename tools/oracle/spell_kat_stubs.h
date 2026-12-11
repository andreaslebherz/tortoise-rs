/**
 * @brief Stand-ins for the server classes the spell formulas touch, so the reference functions (copied verbatim by
 * extract_functions.py) compile in spell_kat. Enums come from the real SpellDefines.h, SpellAuraDefines.h and
 * SpellClassMask.h. Every unit keeps its harness inputs in `KatData`; casts like `(Creature*)this` work because
 * the subclasses add no data.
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

#include "Common.h"
#include "Spells/SpellDefines.h"
#include "Spells/SpellAuraDefines.h"
#include "Spells/SpellClassMask.h"
#include "Database/DBCEnums.h"
#include "mersennetwister/MersenneTwister.h"

#define DEBUG_FILTER_LOG(...) ((void)0)
#define DEBUG_LOG(...) ((void)0)
#define DEBUG_UNIT(...) ((void)0)
#define ASSERT(x) ((void)0)

/** @brief The draw stream of the harness (the server's per-thread MTRand). */
extern MTRand* katRand;

/** @brief Util.cpp `irand`. */
inline int32 irand(int32 min, int32 max) { return int32(katRand->randInt(max - min)) + min; }
/** @brief Util.cpp `rand_chance`. */
inline double rand_chance() { return katRand->randExc(100.0); }
/** @brief Util.h `roll_chance_f`. */
inline bool roll_chance_f(float chance) { return chance > rand_chance(); }
/** @brief Util.h `roll_chance_i`. */
inline bool roll_chance_i(int chance) { return chance > irand(0, 99); }


enum WeaponAttackType { BASE_ATTACK = 0, OFF_ATTACK = 1, RANGED_ATTACK = 2, MAX_ATTACK };
enum DamageEffectType { DIRECT_DAMAGE = 0, SPELL_DIRECT_DAMAGE = 1, DOT = 2, HEAL = 3 };
enum TypeID { TYPEID_UNIT = 3, TYPEID_PLAYER = 4 };
enum Stats { STAT_STRENGTH, STAT_AGILITY, STAT_STAMINA, STAT_INTELLECT, STAT_SPIRIT, MAX_STATS };
enum Classes { CLASS_SHAMAN = 7, MAX_CLASSES = 12 };
enum { TOTEM_SLOT_FIRE = 0, TOTEM_STATUE = 2 };
enum { ITEM_CLASS_WEAPON = 2, ITEM_SUBCLASS_WEAPON_WAND = 19 };
enum { PLAYER_CHEAT_ALWAYS_CRIT, PLAYER_CHEAT_ALWAYS_SPELL_CRIT, PLAYER_CHEAT_UNRANDOMIZE };
enum HappinessState { UNHAPPY = 1, CONTENT = 2, HAPPY = 3 };
enum PetType { SUMMON_PET = 0, HUNTER_PET = 1 };
enum { GAMEOBJECT_TYPE_CHEST = 3, GAMEOBJECT_TYPE_TRAP = 6, GAMEOBJECT_LEVEL };
enum { CONFIG_UINT32_WORLD_BOSS_LEVEL_DIFF };
enum { UNITHOOK_MODIFY_SPELL_DAMAGE_TAKEN, UNITHOOK_MODIFY_HEAL_RECEIVED };
enum { IN_MILLISECONDS = 1000 };

/** @brief World config: only the boss level difference is read. */
struct KatWorld
{
    uint32 getConfig(int) const { return 3; }
};
static KatWorld sWorld;

class Unit;
class Player;
class Creature;
class Pet;
class Totem;
class GameObject;
class WorldObject;
struct SpellEntry;

/** @brief Script hooks: none enabled. */
struct UnitScript
{
    virtual void ModifySpellDamageTaken(Unit*, Unit*, int32&, SpellEntry const*) {}
    virtual void ModifyHealReceived(Unit*, Unit*, uint32&, SpellEntry const*) {}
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
    bool IsPlayer() const { return false; }
    bool operator==(ObjectGuid const& o) const { return raw == o.raw; }
};

struct Modifier
{
    int32 m_amount = 0;
    int32 m_miscvalue = 0;
};

/** @brief The `SpellEntry` columns and helpers the formulas read. Methods that depend on the spell store or on
 * other spells (positivity, area flag, cast time, duration, binary) answer from harness inputs. */
struct SpellEntry
{
    uint32 Id = 0;
    uint32 School = 0;
    uint32 Dispel = 0;
    uint32 Mechanic = 0;
    uint32 Attributes = 0, AttributesEx = 0, AttributesEx2 = 0, AttributesEx3 = 0, AttributesEx4 = 0;
    uint32 spellLevel = 0;
    uint32 rangeIndex = 0;
    int32 EquippedItemClass = -1;
    int32 EquippedItemSubClassMask = 0;
    int32 EquippedItemInventoryTypeMask = 0;
    uint32 Effect[MAX_EFFECT_INDEX] = {};
    uint32 EffectImplicitTargetA[MAX_EFFECT_INDEX] = {};
    uint32 EffectImplicitTargetB[MAX_EFFECT_INDEX] = {};
    uint32 EffectApplyAuraName[MAX_EFFECT_INDEX] = {};
    uint32 EffectAmplitude[MAX_EFFECT_INDEX] = {};
    float EffectBonusCoefficient[MAX_EFFECT_INDEX] = {-1.0f, -1.0f, -1.0f};
    float DmgMultiplier[MAX_EFFECT_INDEX] = {1.0f, 1.0f, 1.0f};
    uint32 SpellVisual = 0;
    uint32 SpellFamilyName = 0;
    uint64 SpellFamilyFlags = 0;
    uint32 DmgClass = 0;
    uint32 Custom = 0;
    // Harness answers.
    uint32 katCastTime = 0;
    int32 katDuration = 0;
    bool katPositive = false, katAoe = false, katBinary = false;

    bool IsFitToFamilyMask(uint64 familyFlags) const { return !!(SpellFamilyFlags & familyFlags); }
    template <typename T, int Val>
    struct Shift
    {
        static T const value = T(1) << Val;
    };
    template <typename T, int N1, int N2 = -1, int N3 = -1, int N4 = -1, int N5 = -1, int N6 = -1, int N7 = -1, int N8 = -1, int N9 = -1, int N10 = -1>
    struct BitMask
    {
        static T const value = Shift<T, N1>::value | BitMask<T, N2, N3, N4, N5, N6, N7, N8, N9, N10, -1>::value;
    };
    template <typename T>
    struct BitMask<T, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1>
    {
        static T const value = 0;
    };
    template <SpellFamily family, ClassFlag... Args>
    bool IsFitToFamily() const
    {
        return SpellFamily(SpellFamilyName) == family && !!(SpellFamilyFlags & BitMask<uint64, Args...>::value);
    }
    template <ClassFlag... Args>
    bool IsFitToFamilyMask() const
    {
        return !!(SpellFamilyFlags & BitMask<uint64, Args...>::value);
    }
    bool HasAttribute(SpellAttributes a) const { return Attributes & a; }
    bool HasAttribute(SpellAttributesEx a) const { return AttributesEx & a; }
    bool HasAttribute(SpellAttributesEx2 a) const { return AttributesEx2 & a; }
    bool HasAttribute(SpellAttributesEx3 a) const { return AttributesEx3 & a; }
    bool HasAttribute(SpellAttributesEx4 a) const { return AttributesEx4 & a; }
    bool HasEffect(SpellEffects effect) const
    {
        for (uint32 i : Effect)
            if (SpellEffects(i) == effect)
                return true;
        return false;
    }
    bool IsChanneledSpell() const { return AttributesEx & (SPELL_ATTR_EX_CHANNELED_1 | SPELL_ATTR_EX_CHANNELED_2); }
    bool IsSpellRequiresRangedAP() const { return SpellFamilyName == SPELLFAMILY_HUNTER && DmgClass != SPELL_DAMAGE_CLASS_MELEE; }
    SpellSchoolMask GetSpellSchoolMask() const { return GetSchoolMask(School); }
    bool IsBinary() const { return katBinary; }
    bool IsAreaOfEffectSpell() const { return katAoe; }
    bool IsPositiveSpell(WorldObject const* = nullptr, WorldObject const* = nullptr) const { return katPositive; }
    bool IsPositiveEffect(uint32, WorldObject const* = nullptr, WorldObject const* = nullptr) const { return katPositive; }
    uint32 GetCastTime(void*) const { return katCastTime; }
    int32 GetDuration() const { return katDuration; }
    uint32 GetCastTimeForBonus(DamageEffectType damagetype) const;
    float CalculateDefaultCoefficient(DamageEffectType const damagetype) const;
    float CalculateCustomCoefficient(WorldObject const* caster, DamageEffectType const damageType, float coeff, struct Spell* spell, bool donePart) const;
    uint16 GetAuraMaxTicks() const;
};

/** @brief SpellEntry.h `IsAreaEffectTarget`. */
inline bool IsAreaEffectTarget(SpellTarget target)
{
    switch (target)
    {
        case TARGET_ENUM_UNITS_SCRIPT_AOE_AT_SRC_LOC:
        case TARGET_ENUM_UNITS_SCRIPT_AOE_AT_DEST_LOC:
        case TARGET_ENUM_UNITS_ENEMY_AOE_AT_SRC_LOC:
        case TARGET_ENUM_UNITS_ENEMY_AOE_AT_DEST_LOC:
        case TARGET_ENUM_UNITS_PARTY_WITHIN_CASTER_RANGE:
        case TARGET_ENUM_UNITS_ENEMY_IN_CONE_24:
        case TARGET_ENUM_UNITS_ENEMY_AOE_AT_DYNOBJ_LOC:
        case TARGET_ENUM_UNITS_FRIEND_AOE_AT_SRC_LOC:
        case TARGET_ENUM_UNITS_FRIEND_AOE_AT_DEST_LOC:
        case TARGET_ENUM_UNITS_PARTY_AOE_AT_SRC_LOC:
        case TARGET_ENUM_UNITS_PARTY_AOE_AT_DEST_LOC:
        case TARGET_UNIT_FRIEND_AND_PARTY:
        case TARGET_ENUM_GAMEOBJECTS_SCRIPT_AOE_AT_DEST_LOC:
        case TARGET_ENUM_UNITS_RAID_WITHIN_CASTER_RANGE:
        case TARGET_UNIT_RAID_AND_CLASS:
            return true;
        default:
            break;
    }
    return false;
}

struct Spell
{
    SpellEntry const* m_spellInfo = nullptr;
    SpellSchoolMask m_spellSchoolMask = SPELL_SCHOOL_MASK_NORMAL;
    uint32 GetTargetNum() const { return 1; }
    void OnSpellCritChanceCalculate(Unit const*, float&) {}
};

struct AuraScript
{
    void OnSpellHealingBonusTaken(...) {}
};

struct Aura
{
    Modifier mod;
    SpellEntry proto;
    ObjectGuid caster;
    uint32 effIndex = 0;
    uint64 affect = 0;
    Modifier* GetModifier() { return &mod; }
    Modifier const* GetModifier() const { return &mod; }
    SpellEntry const* GetSpellProto() const { return &proto; }
    ObjectGuid GetCasterGuid() const { return caster; }
    uint32 GetId() const { return proto.Id; }
    SpellEffectIndex GetEffIndex() const { return SpellEffectIndex(effIndex); }
    AuraScript* GetAuraScript() const { return nullptr; }
    /** @brief `Aura::isAffectedOnSpell` without a spell mod; `affect` stands for `GetSpellAffectMask`. */
    bool isAffectedOnSpell(SpellEntry const* spell) const
    {
        return spell->SpellFamilyName == proto.SpellFamilyName && spell->IsFitToFamilyMask(affect);
    }
};

struct ItemPrototype
{
    uint32 InventoryType = 0;
};

struct Item
{
    ItemPrototype proto;
    ItemPrototype const* GetProto() const { return &proto; }
    bool IsFitToSpellRequirements(SpellEntry const*) const { return true; }
};

struct GameObjectInfo
{
    uint32 type = 0;
    struct { uint32 level = 0; } chest, trap;
};

/** @brief Spell mod totals of the caster for one operation (`m_spellMods[op]` summed). */
struct KatSpellMod
{
    int32 flat = 0, pct = 0;
};

/** @brief Harness inputs of one unit. */
struct KatData
{
    bool player = false, worldboss = false, alive = true, evading = false;
    uint32 level = 1, cls = 1, creature_type = 7, rank = 0, melee_school_mask = 1;
    int32 armor = 0;
    int32 resist[MAX_SPELL_SCHOOL] = {};
    float stat[MAX_STATS] = {};
    std::vector<std::pair<uint32, Aura>> auras;
    std::map<int, KatSpellMod> spell_mods;
};

/** @brief Every member the reference functions call; data lives here so any cast reads the same object. */
class WorldObject
{
public:
    typedef std::list<Aura*> AuraList;

    KatData kat;
    std::map<uint32, AuraList> m_auraLists;
    float m_modSpellHitChance = 0.0f;
    float m_baseSpellCritChance = 5.0f;
    float m_SpellCritPercentage[MAX_SPELL_SCHOOL] = {};
    SpellEntry const* katSpell = nullptr;

    /** @brief Builds the aura lists and hit chance totals from `kat.auras` (as the aura handlers would). */
    void KatFinish()
    {
        m_auraLists.clear();
        m_modSpellHitChance = 0.0f;
        for (auto& a : kat.auras)
        {
            m_auraLists[a.first].push_back(&a.second);
            if (a.first == SPELL_AURA_MOD_SPELL_HIT_CHANCE)
                m_modSpellHitChance += a.second.mod.m_amount;
        }
    }

    TypeID GetTypeId() const { return kat.player ? TYPEID_PLAYER : TYPEID_UNIT; }
    bool IsPlayer() const { return kat.player; }
    bool IsCreature() const { return !kat.player; }
    bool IsUnit() const { return true; }
    bool IsPet() const { return false; }
    Unit* ToUnit() { return reinterpret_cast<Unit*>(this); }
    Unit const* ToUnit() const { return reinterpret_cast<Unit const*>(this); }
    Player* ToPlayer() { return kat.player ? reinterpret_cast<Player*>(this) : nullptr; }
    Player const* ToPlayer() const { return kat.player ? reinterpret_cast<Player const*>(this) : nullptr; }
    Creature const* ToCreature() const { return kat.player ? nullptr : reinterpret_cast<Creature const*>(this); }
    Totem const* ToTotem() const { return nullptr; }
    GameObject const* ToGameObject() const { return nullptr; }
    GameObjectInfo const* GetGOInfo() const { static GameObjectInfo info; return &info; }
    uint32 GetUInt32Value(int) const { return 0; }
    ObjectGuid GetObjectGuid() const { return ObjectGuid(); }
    ObjectGuid GetOwnerGuid() const { return ObjectGuid(); }

    uint32 GetLevel() const { return kat.level; }
    uint32 GetLevelForTarget(WorldObject const* target = nullptr) const;
    uint16 GetSkillMaxForLevel(WorldObject const* target = nullptr) const { return GetLevelForTarget(target) * 5; }
    uint8 GetClass() const { return kat.cls; }
    float GetStat(Stats s) const { return kat.stat[s]; }
    int32 GetArmor() const { return kat.armor; }
    int32 GetResistance(uint32 school) const { return school == 0 ? kat.armor : kat.resist[school]; }
    uint32 GetCreatureType() const { return kat.creature_type; }
    uint32 GetCreatureTypeMask() const
    {
        uint32 creatureType = GetCreatureType();
        return creatureType ? (1 << (creatureType - 1)) : 0;
    }
    SpellSchoolMask GetMeleeDamageSchoolMask() const { return SpellSchoolMask(kat.melee_school_mask); }
    float GetTotalAttackPowerValue(WeaponAttackType) const { return 0.0f; }

    bool IsAlive() const { return kat.alive; }
    bool IsStandingUp() const { return true; }
    bool IsInEvadeMode() const { return kat.evading; }
    bool IsTotem() const { return false; }
    bool IsWorldBoss() const { return kat.worldboss; }
    bool IsFrozen() const { return false; }
    bool HasAura(uint32 id) const
    {
        for (auto const& a : kat.auras)
            if (a.second.proto.Id == id)
                return true;
        return false;
    }
    Unit* GetOwner() const { return nullptr; }
    Player* GetSpellModOwner() const { return kat.player ? reinterpret_cast<Player*>(const_cast<WorldObject*>(this)) : nullptr; }
    Totem const* GetTotem(int) const { return nullptr; }
    uint32 GetTotemType() const { return 0; }
    struct CreatureInfoKat { uint32 rank; };
    CreatureInfoKat const* GetCreatureInfo() const { static CreatureInfoKat ci; ci.rank = kat.rank; return &ci; }
    Item* GetWeaponForAttack(WeaponAttackType, bool, bool) const { return nullptr; }
    PetType getPetType() const { return SUMMON_PET; }
    HappinessState GetHappinessState() const { return CONTENT; }
    int32 GetBonusDamage() const { return 0; }
    bool HasOption(int) const { return false; }

    float GetSpellCritPercent(SpellSchools school) const { return m_SpellCritPercentage[school]; }
    float GetSpellCritFromIntellect() const;
    void UpdateSpellCritChance(uint32 school);
    float GetUnitCriticalChance(WeaponAttackType, Unit const*) const
    {
        std::fprintf(stderr, "spell_kat: melee-class crit is not in the cases\n");
        std::exit(1);
    }

    /** @brief The value part of `Player::ApplySpellMod` over the harness mod totals (charges are not modelled). */
    template <class T>
    T ApplySpellMod(uint32, SpellModOp op, T& basevalue, Spell* = nullptr)
    {
        if (!katSpell || katSpell->HasAttribute(SPELL_ATTR_EX3_IGNORE_CASTER_MODIFIERS))
            return 0;
        auto it = kat.spell_mods.find(op);
        if (it == kat.spell_mods.end())
            return 0;
        int32 totalflat = it->second.flat;
        int32 totalpct = basevalue == T(0) ? 0 : it->second.pct;
        float diff = (float)basevalue * (float)totalpct / 100.0f + (float)totalflat;
        basevalue = T((float)basevalue + diff);
        return T(diff);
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
    int32 GetTotalAuraModifierByMiscValue(AuraType auratype, int32 misc_value) const;
    int32 GetMaxPositiveAuraModifier(AuraType auratype) const;
    int32 GetMaxNegativeAuraModifier(AuraType auratype) const;

    float GetSpellResistChance(Unit const* victim, uint32 schoolMask, bool innateResists) const;
    static float CalculateLevelPenalty(SpellEntry const* spellProto);
    int32 SpellBonusWithCoeffs(SpellEntry const* spellProto, SpellEffectIndex effectIndex, int32 total, int32 benefit, int32 ap_benefit, DamageEffectType damagetype, bool donePart, WorldObject* pCaster, Spell* spell) const;
    int32 SpellBaseDamageBonusDone(SpellSchoolMask schoolMask);
    int32 SpellBaseHealingBonusDone(SpellSchoolMask schoolMask);
    uint32 SpellDamageBonusDone(Unit* pVictim, SpellEntry const* spellProto, SpellEffectIndex effectIndex, uint32 pdamage, DamageEffectType damagetype, uint32 stack = 1, Spell* spell = nullptr);
    uint32 SpellHealingBonusDone(Unit* pVictim, SpellEntry const* spellProto, SpellEffectIndex effectIndex, int32 healamount, DamageEffectType damagetype, uint32 stack = 1, Spell* spell = nullptr);
    uint32 SpellCriticalDamageBonus(SpellEntry const* spellProto, uint32 damage, Unit* pVictim, Spell* spell = nullptr);
    SpellMissInfo MagicSpellHitResult(Unit* pVictim, SpellEntry const* spell, Spell* spellPtr = nullptr);
    int32 MagicSpellHitChance(Unit* pVictim, SpellEntry const* spell, Spell* spellPtr = nullptr);
};

/** @brief The reference `Unit` methods are defined on this class. */
class Unit : public WorldObject
{
public:
    bool IsSpellCrit(Unit const* pVictim, SpellEntry const* spellProto, SpellSchoolMask schoolMask, WeaponAttackType attackType = BASE_ATTACK, Spell* spell = nullptr) const;
    uint32 SpellDamageBonusTaken(WorldObject* pCaster, SpellEntry const* spellProto, SpellEffectIndex effectIndex, uint32 pdamage, DamageEffectType damagetype, uint32 stack = 1, Spell* spell = nullptr) const;
    int32 SpellBaseDamageBonusTaken(SpellSchoolMask schoolMask) const;
    uint32 SpellHealingBonusTaken(WorldObject* pCaster, SpellEntry const* spellProto, SpellEffectIndex effectIndex, int32 healamount, DamageEffectType damagetype, uint32 stack = 1, Spell* spell = nullptr) const;
    int32 SpellBaseHealingBonusTaken(SpellSchoolMask schoolMask) const;
};

class Player : public Unit {};
class Creature : public Unit
{
public:
    static float _GetSpellDamageMod(int32 Rank);
};
class Pet : public Creature {};
class Totem : public Creature {};
class GameObject : public WorldObject {};

/** @brief The free `ToUnit` of Object.h. */
inline Unit const* ToUnit(WorldObject const* o) { return o ? o->ToUnit() : nullptr; }

/** @brief Rank damage rates: synthetic (the server reads them from config); the Rust test uses the same table. */
inline float Creature::_GetSpellDamageMod(int32 rank) { return 1.0f + 0.25f * float(rank); }
