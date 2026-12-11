/**
 * @brief Stand-ins for the server classes the scripts/spells proc hooks (OnProc, OnCheckProc) touch, so their
 * bodies compile verbatim. Units log their casts into katOut; world lookups answer from the case.
 */
#pragma once

#include "Common.h"
#include "Spells/SpellClassMask.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <ctime>
#include <deque>
#include <list>
#include <vector>
#include <map>
#include <mutex>
#include <optional>
#include <set>
#include <string>

#include "mersennetwister/MersenneTwister.h"

extern std::string katOut;
extern float katRadius;
extern uint32 katPowerCost;
extern MTRand* katRand;
extern uint32 katMs;
extern time_t katGameTime;

inline int32 irand(int32 min, int32 max) { return int32(katRand->randInt(max - min)) + min; }
inline bool roll_chance_i(int chance) { return chance > irand(0, 99); }
inline uint32 urand(uint32 min, uint32 max) { return katRand->randInt(max - min) + min; }
inline bool roll_chance_u(uint32 chance) { return chance > urand(0, 99); }
inline double rand_chance() { return katRand->randExc(100.0); }
inline bool roll_chance_f(float chance) { return chance > rand_chance(); }
extern float katChanceMod;

struct WorldTimer
{
    static uint32 getMSTime() { return katMs; }
    static uint32 getMSTimeDiff(const uint32& oldMSTime, const uint32& newMSTime)
    {
        if (oldMSTime > newMSTime)
        {
            const uint32 diff_1 = (uint32(0xFFFFFFFF) - oldMSTime) + newMSTime;
            const uint32 diff_2 = oldMSTime - newMSTime;
            return std::min(diff_1, diff_2);
        }
        return newMSTime - oldMSTime;
    }
};
struct World
{
    time_t GetGameTime() const { return katGameTime; }
};
extern World sWorld;
#define IN_MILLISECONDS 1000

enum SpellAuraProcResult { SPELL_AURA_PROC_OK = 0, SPELL_AURA_PROC_FAILED = 1, SPELL_AURA_PROC_CANT_TRIGGER = 2 };
enum SpellProcEventTriggerCheck { SPELL_PROC_TRIGGER_FAILED = 0, SPELL_PROC_TRIGGER_ROLL_FAILED = 1, SPELL_PROC_TRIGGER_OK = 2 };
enum SpellFamily { SPELLFAMILY_GENERIC = 0, SPELLFAMILY_MAGE = 3, SPELLFAMILY_WARRIOR = 4, SPELLFAMILY_WARLOCK = 5,
                   SPELLFAMILY_PRIEST = 6, SPELLFAMILY_DRUID = 7, SPELLFAMILY_ROGUE = 8, SPELLFAMILY_HUNTER = 9,
                   SPELLFAMILY_PALADIN = 10, SPELLFAMILY_SHAMAN = 11 };
enum SpellEffectIndex { EFFECT_INDEX_0 = 0, EFFECT_INDEX_1 = 1, EFFECT_INDEX_2 = 2 };
enum WeaponAttackType { BASE_ATTACK = 0, OFF_ATTACK = 1, RANGED_ATTACK = 2 };
enum Stats { STAT_STRENGTH = 0, STAT_AGILITY = 1, STAT_STAMINA = 2, STAT_INTELLECT = 3, STAT_SPIRIT = 4 };
class WorldObject;
enum Powers { POWER_MANA = 0, POWER_RAGE = 1, POWER_FOCUS = 2, POWER_ENERGY = 3 };
enum CurrentSpellTypes { CURRENT_MELEE_SPELL = 0, CURRENT_GENERIC_SPELL = 1 };
enum Mechanics { MECHANIC_ROOT = 7, MECHANIC_FREEZE = 13 };
enum SpellSchoolMask { SPELL_SCHOOL_MASK_NONE = 0, SPELL_SCHOOL_MASK_NORMAL = 1, SPELL_SCHOOL_MASK_FIRE = 4, SPELL_SCHOOL_MASK_SHADOW = 32, SPELL_SCHOOL_MASK_ARCANE = 64 };
enum DamageEffectType { SPELL_DIRECT_DAMAGE = 2 };
enum MeleeHitOutcome { MELEE_HIT_NORMAL = 5 };
#define MELEE_BASED_TRIGGER_MASK 0x3FC
extern uint32 katAbsorb;
extern int32 katResist;
extern std::string katDamageLog;
struct CleanDamage
{
    CleanDamage(uint32, WeaponAttackType, MeleeHitOutcome, uint32, int32) {}
};
enum ShapeshiftForm { FORM_NONE = 0, FORM_CAT = 1 };
enum SpellSchools { SPELL_SCHOOL_NORMAL = 0 };
enum SpellEffects { SPELL_EFFECT_SCHOOL_DAMAGE = 2, SPELL_EFFECT_HEAL = 10, SPELL_EFFECT_ADD_COMBO_POINTS = 80 };
enum Classes { CLASS_WARRIOR = 1, CLASS_PALADIN = 2, CLASS_HUNTER = 3, CLASS_ROGUE = 4, CLASS_PRIEST = 5, CLASS_SHAMAN = 7,
               CLASS_MAGE = 8, CLASS_WARLOCK = 9, CLASS_DRUID = 11 };
#define SPELL_INTERNAL_AOE 0x080
#define SPELL_AURA_PERIODIC_DAMAGE 3
#define SPELL_AURA_MOD_THREAT 10
#define SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS 102
#define UNIT_MOD_CAST_SPEED 0x0090
#define SPELL_AURA_PERIODIC_HEAL 8
#define SPELL_AURA_DAMAGE_SHIELD 15
#define MAX_SPELL_SCHOOL 7
#define PROC_EX_IMMUNE 0x100
#define PROC_EX_RESIST 0x8
#define PROC_EX_DODGE 0x10
#define PROC_FLAG_TAKE_MELEE_SWING 0x8
#define PROC_FLAG_TAKE_MELEE_ABILITY 0x20
#define PROC_FLAG_TAKE_HARMFUL_SPELL 0x20000
#define SPELL_EFFECT_NONE 0
#define SPELLMOD_CHANCE_OF_SUCCESS 18
#define SPELLMOD_SPELL_BONUS_DAMAGE 24
#define SPELL_AURA_PROC_TRIGGER_SPELL 42
#define SPELL_AURA_MOD_MANA_REGEN_INTERRUPT 134
#define SPELL_AURA_SCHOOL_ABSORB 69
#define BASE_ATTACK_TIME 2000
#define INVENTORY_SLOT_BAG_0 255
#define EQUIPMENT_SLOT_MAINHAND 15
extern int32 katSpellPower;
/** @brief Shadow spell power when a case sets it apart from the rest (Unleashed Potential). */
extern int32 katSpellPowerShadow;
extern bool katShadowSet;
extern int32 katChargesMod;
extern bool katAttackable;
#define SPELLMOD_CHARGES 4
#define PROC_EX_PERIODIC_POSITIVE 0x40000
#define PROC_EX_CAST_END 0x80000
#define PROC_FLAG_DEAL_RANGED_ABILITY 0x100
#define PROC_FLAG_DEAL_HARMFUL_ABILITY 0x1000
#define PROC_FLAG_DEAL_HARMFUL_SPELL 0x10000
#define PROC_FLAG_DEAL_HARMFUL_PERIODIC 0x40000
#define PROC_FLAG_OFF_HAND_WEAPON_SWING 0x800000
#define SPELL_SCHOOL_MASK_NATURE 8
#define TEMP_ENCHANTMENT_SLOT 1
#define EQUIPMENT_SLOT_OFFHAND 16
#define ITEM_CLASS_ARMOR 4
#define ITEM_SUBCLASS_ARMOR_SHIELD 6
extern uint32 katBaseCost;
extern bool katNear;
#define VISIBILITY_DISTANCE_NORMAL 100.0f
#define PLAYER_CHEAT_ALWAYS_PROC 1
#define MAX_EFFECT_INDEX 3
#define SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK 65
#define SPELL_INTERNAL_DIRECT_DAMAGE 32
#define PROC_EX_CRITICAL_HIT 0x2
#define PROC_FLAG_DEAL_HELPFUL_SPELL 0x4000
#define PROC_FLAG_DEAL_MELEE_SWING 0x4
#define PROC_FLAG_DEAL_MELEE_ABILITY 0x10
#define PROC_FLAG_DEAL_RANGED_ATTACK 0x40
#define PROC_EX_NORMAL_HIT 0x1
#define SPELL_AURA_DUMMY 4
extern int32 katDuration;
extern uint32 katSlamCast;
extern int32 katGhostWolf;
enum UnitMoveType { MOVE_WALK, MOVE_RUN };
#define UNIT_STAT_CAN_NOT_REACT 0x8
#define ATTACK_DISTANCE 5.0f

struct SpellEntry
{
    uint32 Id = 0;
    uint32 SpellFamilyName = 0;
    uint64 SpellFamilyFlags = 0;
    uint32 Internal = 0;
    uint32 School = 0;
    uint32 procChance = 0;
    uint32 SpellIconID = 0;
    uint32 Category = 0;
    uint32 procCharges = 0;
    bool positive = false;
    bool IsPositiveSpell() const { return positive; }
    uint32 DmgClass = 0;
    uint32 EffectBaseDice[3] = {};
    uint32 EffectApplyAuraName[3] = {};
    uint32 EffectAmplitude[3] = {};
    template <typename A, typename B>
    int32 CalculateDuration(A const*, B const*) const { return katDuration; }
    uint32 GetCastTime(std::nullptr_t) const { return katSlamCast; }
    uint32 Effect[3] = {};
    uint32 manaCost = 0;
    uint32 ManaCostPercentage = 0;
    uint32 SpellVisual = 0;
    uint32 Mechanic = 0;
    uint32 EffectMechanic[3] = {};
    uint32 EffectTriggerSpell[3] = {};
    int32 EffectBasePoints[3] = {};
    int32 EffectDieSides[3] = {};
    int32 EffectMiscValue[3] = {};
    bool IsDirectDamageSpell() const { return Internal & SPELL_INTERNAL_DIRECT_DAMAGE; }
    bool IsAreaOfEffectSpell() const { return Internal & SPELL_INTERNAL_AOE; }
    SpellSchoolMask GetSpellSchoolMask() const { return SpellSchoolMask(1u << School); }
    int32 CalculateSimpleValue(SpellEffectIndex eff) const { return EffectBasePoints[eff] + int32(EffectBaseDice[eff]); }
    bool HasEffect(SpellEffects effect) const
    {
        for (uint32 i : Effect)
            if (SpellEffects(i) == effect)
                return true;
        return false;
    }
    bool IsFitToFamily(SpellFamily family, uint64 familyFlags) const { return SpellFamily(SpellFamilyName) == family && !!(SpellFamilyFlags & familyFlags); }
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
};

struct SpellMgr
{
    std::map<uint32, SpellEntry> spells;
    std::map<uint32, uint32> first;
    SpellEntry const* GetSpellEntry(uint32 id) const
    {
        auto i = spells.find(id);
        return i == spells.end() ? nullptr : &i->second;
    }
    uint32 GetFirstSpellInChain(uint32 id) const
    {
        auto i = first.find(id);
        return i == first.end() ? id : i->second;
    }
};
extern SpellMgr sSpellMgr;

struct ObjectGuid
{
    uint64 raw = 0;
    bool operator==(ObjectGuid const& o) const { return raw == o.raw; }
    bool operator!=(ObjectGuid const& o) const { return raw != o.raw; }
    bool operator<(ObjectGuid const& o) const { return raw < o.raw; }
};

class Unit;
struct ItemPrototype
{
    uint32 Delay = 0;
    uint32 Class = 2;
    uint32 SubClass = 0;
};
/** @brief The main hand weapon: delay and whether `isOneHandedWeapon()` (the subclass test is the world's). */
struct Item
{
    ItemPrototype proto;
    bool oneHanded = true;
    ItemPrototype const* GetProto() const { return &proto; }
    bool isOneHandedWeapon() const { return oneHanded; }
    uint32 tempEnchant = 0;
    uint32 GetEnchantmentId(int) const { return tempEnchant; }
};

typedef uint32 SpellModOp;
typedef uint32 SpellModType;
#define SPELLMOD_DAMAGE 0
#define SPELLMOD_CASTING_TIME 10
#define SPELLMOD_FLAT 107
#define SPELLMOD_PCT 108
/** @brief `SpellModifier` with the C++ bit-field widths (op and type 8 bits, charges 16). */
struct SpellModifier
{
    SpellModifier(SpellModOp _op, SpellModType _type, int32 _value, uint32 _spellId, uint64 _mask, int16 _charges = 0)
        : op(_op), type(_type), charges(_charges), value(_value), mask(_mask), spellId(_spellId) {}
    SpellModOp op : 8;
    SpellModType type : 8;
    int16 charges : 16;
    int32 value;
    uint64 mask;
    uint32 spellId;
};
/** @brief A spell mod as the harness prints it: op:type:value:spell:mask:charges. */
inline std::string katModText(SpellModifier const* m)
{
    char mask[24];
    snprintf(mask, sizeof(mask), "%llx", (unsigned long long)m->mask);
    return std::to_string(m->op) + ":" + std::to_string(m->type) + ":" + std::to_string(m->value) + ":" +
        std::to_string(m->spellId) + ":" + mask + ":" + std::to_string(m->charges);
}

inline SpellSchools GetFirstSchoolInMask(SpellSchoolMask mask)
{
    for (int i = 0; i < MAX_SPELL_SCHOOL; ++i)
        if (mask & (1 << i))
            return SpellSchools(i);
    return SPELL_SCHOOL_NORMAL;
}

/** @brief The case's name of a GUID: O (owner), V, C (third unit), X (gone). */
char katName(ObjectGuid g);

struct Modifier
{
    uint32 m_auraname = 0;
    int32 m_amount = 0;
    int32 m_miscvalue = 0;
    uint32 periodictime = 0;
};
enum AuraRemoveMode
{
    AURA_REMOVE_BY_DEFAULT,
    AURA_REMOVE_BY_STACK,
    AURA_REMOVE_BY_CANCEL,
    AURA_REMOVE_BY_DISPEL,
    AURA_REMOVE_BY_DEATH,
    AURA_REMOVE_BY_DELETE,
    AURA_REMOVE_BY_SHIELD_BREAK,
    AURA_REMOVE_BY_EXPIRE,
};
enum TypeID { TYPEID_UNIT = 3, TYPEID_PLAYER = 4 };
#define SPELL_AURA_PERIODIC_HEAL 8
#define SPELL_AURA_MOUNTED 78
/** @brief `m_Events`: the harness runs delayed lambdas at once. */
struct KatEvents
{
    template <typename F>
    void AddLambdaEventAtOffset(F f, uint32) { f(); }
};
extern std::string katSpells;
extern uint64 katOwnerGuid;

class Aura;
class SpellAuraHolder
{
public:
    SpellEntry proto;
    ObjectGuid caster;
    char targetName = '?';
    uint32 charges = 0;
    uint32 stack = 1;
    AuraRemoveMode removeMode = AURA_REMOVE_BY_DEFAULT;
    int32 duration = 0;
    AuraRemoveMode GetRemoveMode() const { return removeMode; }
    uint32 GetAuraCharges() const { return charges; }
    void SetAuraCharges(uint32 n)
    {
        charges = n;
        katOut += " setcharges:" + std::to_string(proto.Id) + ":" + std::to_string(n);
    }
    bool DropAuraCharge()
    {
        if (charges == 0)
            return false;
        --charges;
        katOut += " dropcharge:" + std::to_string(proto.Id);
        return charges == 0;
    }
    SpellEntry const* GetSpellProto() const { return &proto; }
    uint32 GetId() const { return proto.Id; }
    ObjectGuid GetCasterGuid() const { return caster; }
    bool ModStackAmount(int32 num)
    {
        int32 s = std::min<int32>(int32(stack) + num, 5);
        stack = uint32(s);
        return false;
    }
    void SetStackAmount(uint32 s) { stack = s; }
    void Refresh(Unit* caster, Unit* target, SpellAuraHolder* with);
    uint32 GetStackAmount() const { return stack; }
    bool addedBySpell = false;
    bool IsAddedBySpell() const { return addedBySpell; }
    Aura* GetAuraByEffectIndex(SpellEffectIndex eff) const;
    void RefreshHolder() { katOut += " refresh:" + std::string(1, targetName) + ":" + std::to_string(proto.Id) + ":" + std::string(1, katName(caster)); }
};

class Aura
{
public:
    SpellAuraHolder* holder = nullptr;
    Modifier mod;
    SpellEffectIndex eff = EFFECT_INDEX_0;
    uint32 GetId() const { return holder->proto.Id; }
    SpellEffectIndex GetEffIndex() const { return eff; }
    Modifier* GetModifier() { return &mod; }
    Modifier const* GetModifier() const { return &mod; }
    ObjectGuid GetCasterGuid() const { return holder->caster; }
    SpellEntry const* GetSpellProto() const { return &holder->proto; }
    SpellAuraHolder* GetHolder() const { return holder; }
    uint32 GetStackAmount() const { return holder->stack; }
    AuraRemoveMode GetRemoveMode() const { return holder->removeMode; }
    int32 GetAuraDuration() const { return holder->duration; }
    Unit* GetCaster() const;
    Unit* GetTarget() const;
    void ApplyModifier(bool, bool = false, bool = false) {}
    void SetInUse(bool) {}
    SpellModifier* spellMod = nullptr;
    SpellModifier* GetSpellModifier() const { return spellMod; }
    std::vector<SpellModifier*> extraMods;
    void AddExtraSpellModifier(SpellModifier* m) { extraMods.push_back(m); }
    int32 initialAbsorb = 0;
    int32 GetInitialAbsorbAmount() const { return initialAbsorb; }
    bool isPeriodic = false;
    int32 periodicTimer = 0;
    int positive = -1;
    void SetPeriodicTimer(uint32 ms)
    {
        isPeriodic = true;
        periodicTimer = ms;
        mod.periodictime = ms;
    }
    void SetPositive(bool p) { positive = p; }
};

struct Spell
{
    SpellEntry const* m_spellInfo = nullptr;
    int32 m_absorbed = 0;
    int32 GetAbsorbedDamage() const { return m_absorbed; }
    void AddTriggeredSpell(uint32 id) { katOut += " addcur:" + std::to_string(id); }
    static uint32 CalculatePowerCost(SpellEntry const*, Unit const*) { return katPowerCost; }
};

#define CREATURE_TYPE_DEMON 3
struct CreatureInfo
{
    uint32 mechanic_immune_mask = 0;
    uint32 type = 0;
};
class Player;
class Creature;

class Unit
{
public:
    char name = '?';
    ObjectGuid guid;
    bool alive = true;
    uint32 maxHealth = 0;
    float healthPct = 100.0f;
    float agility = 0.0f;
    float spirit = 0.0f;
    float attackPower = 0.0f;
    int32 apVersus = 0;
    uint32 creatureTypeMask = 0;
    float castSpeed = 1.0f;
    bool facing = true;
    bool cantReact = false;
    uint32 armorSeen = 100;
    std::set<uint32> auras;
    Unit* enemy = nullptr;
    bool isPlayer = false;
    bool isCreature = false;
    CreatureInfo info;
    uint32 powerType = POWER_MANA;
    uint32 power = 0;
    uint32 maxPower = 0;
    uint32 createMana = 0;
    uint32 createHealth = 0;
    Spell* current = nullptr;
    Aura* ignite = nullptr;
    std::set<uint32> cooldowns;
    typedef std::list<Aura*> AuraList;
    AuraList auraList;
    mutable std::map<uint32, AuraList> byType;
    uint32 form = 0;
    uint32 combo = 0;
    float crit = 0.0f;
    Unit* lowestFriend = nullptr;

    AuraList const& GetAurasByType(uint32 type) const
    {
        AuraList& l = byType[type];
        l.clear();
        for (Aura* a : auraList)
            if (a->GetModifier()->m_auraname == type)
                l.push_back(a);
        return l;
    }
    bool HasAuraType(uint32 type) const { return !GetAurasByType(type).empty(); }
    ShapeshiftForm GetShapeshiftForm() const { return ShapeshiftForm(form); }
    uint8 GetComboPoints() const { return uint8(combo); }
    float GetSpellCritPercent(SpellSchools) const { return crit; }
    Unit* FindLowestHpFriendlyUnit(float) const { return lowestFriend; }

    bool IsPlayer() const { return isPlayer; }
    Player* GetSpellModOwner() const { return isPlayer ? reinterpret_cast<Player*>(const_cast<Unit*>(this)) : nullptr; }
    bool HasSpellCooldown(uint32 id) const { return cooldowns.count(id) != 0; }
    void AddSpellCooldown(uint32 id, uint32, time_t end)
    {
        katOut += " ucd:" + std::string(1, name) + ":" + std::to_string(id) + ":" + std::to_string(end - time(nullptr));
    }

    Player* ToPlayer() { return isPlayer ? reinterpret_cast<Player*>(this) : nullptr; }
    int32 CalculateSpellDamage(Unit const*, SpellEntry const*, SpellEffectIndex) const { return katGhostWolf; }
    float GetSpeedRatePersistance(UnitMoveType) const { return 1.0f; }
    void UpdateSpeed(UnitMoveType, bool, float) { katOut += " speed"; }
    void ApplyCastTimePercentMod(float val, bool apply) { katOut += " casttime:" + std::to_string(int32(val)) + ":" + std::to_string(apply); }
    Player const* ToPlayer() const { return isPlayer ? reinterpret_cast<Player const*>(this) : nullptr; }
    Creature const* ToCreature() const { return isCreature ? reinterpret_cast<Creature const*>(this) : nullptr; }
    Powers GetPowerType() const { return Powers(powerType); }
    uint32 GetPower(Powers) const { return power; }
    uint32 GetMaxPower(Powers) const { return maxPower; }
    uint32 GetCreateMana() const { return createMana; }
    uint32 GetCreateHealth() const { return createHealth; }
    Spell* GetCurrentSpell(CurrentSpellTypes) const { return current; }
    Aura* GetAura(uint32 id, SpellEffectIndex eff) const
    {
        if (id == 12654 && eff == EFFECT_INDEX_0)
            return ignite;
        for (Aura* a : auraList)
            if (a->GetId() == id && a->GetEffIndex() == eff)
                return a;
        return nullptr;
    }
    void RemoveAurasDueToSpell(uint32 id) { katOut += " remove:" + katOn() + std::to_string(id); }
    void CalculateDamageAbsorbAndResist(Unit*, SpellSchoolMask, DamageEffectType, uint32, uint32* absorb, int32* resist, SpellEntry const*)
    {
        *absorb = katAbsorb;
        *resist = katResist;
    }
    void DealDamageMods(Unit*, uint32&, uint32*) {}
    void ModifyHealth(int32 v) { katOut += " modhp:" + std::to_string(v); }
    void SendSpellNonMeleeDamageLog(Unit* target, uint32 id, uint32 damage, SpellSchoolMask school, uint32 absorb, int32 resist, bool, uint32, bool)
    {
        katDamageLog = std::string(1, name) + ":" + std::string(1, target->name) + ":" + std::to_string(id) + ":" + std::to_string(school) + ":" + std::to_string(damage) + ":" + std::to_string(absorb) + ":" + std::to_string(resist);
    }
    void DealDamage(Unit*, uint32 damage, CleanDamage const*, DamageEffectType, SpellSchoolMask, SpellEntry const*, bool, void*, bool)
    {
        katOut += " spelldmg:" + katDamageLog + ":" + std::to_string(damage);
    }
    /** @brief Unit prefix of a removal on a unit other than the owner. */
    std::string katOn() const { return name == 'O' ? "" : std::string(1, name) + ":"; }
    void RemoveAurasDueToSpellByCancel(uint32 id) { katOut += " cancel:" + katOn() + std::to_string(id); }
    void RemoveSpellsCausingAura(uint32 type) { katOut += " removetype:" + katOn() + std::to_string(type); }
    void DealHeal(Unit* target, uint32 amount, SpellEntry const* spell, bool = false)
    {
        if (name == 'O' && target->name == 'O')
        {
            katOut += " heal:" + std::to_string(amount) + ":" + std::to_string(spell->Id);
            return;
        }
        katOut += " dealheal:" + std::string(1, name) + ":" + std::string(1, target->name) + ":" + std::to_string(spell->Id) + ":" + std::to_string(amount);
    }
    bool HasSpell(uint32 id) const { return katSpells.find("," + std::string(1, name) + std::to_string(id) + ",") != std::string::npos; }
    TypeID GetTypeId() const { return isPlayer ? TYPEID_PLAYER : TYPEID_UNIT; }
    KatEvents m_Events;
    bool IsWithinDistInMap(Unit const*, float) const { return katNear; }
    SpellAuraHolder* GetSpellAuraHolder(uint32 id) const
    {
        for (Aura* a : auraList)
            if (a->GetId() == id)
                return a->holder;
        static SpellAuraHolder any;
        return auras.count(id) ? &any : nullptr;
    }
    typedef std::multimap<uint32, SpellAuraHolder*> SpellAuraHolderMap;
    SpellAuraHolderMap GetSpellAuraHolderMap() const
    {
        SpellAuraHolderMap m;
        for (Aura* a : auraList)
            m.emplace(a->GetId(), a->holder);
        return m;
    }
    void RemoveSpellAuraHolder(SpellAuraHolder* h) { katOut += " removeholder:" + std::to_string(h->GetId()); }
    bool IsValidAttackTarget(Unit const*) const { return katAttackable; }
    uint32 health = 0;
    uint32 GetHealth() const { return health; }
    bool HealthBelowPct(int32 pct) const { return GetHealth() * 100 < GetMaxHealth() * pct; }
    bool HealthBelowPctDamaged(int32 pct, uint32 damage) const { return (int32(GetHealth()) - damage) * 100 < GetMaxHealth() * pct; }
    uint8 cls = 0;
    uint8 GetClass() const { return cls; }
    bool extraMute = false;
    bool IsExtraAttacksLocked() const { return extraMute; }
    Unit* pet = nullptr;
    Unit* charm = nullptr;
    Unit* GetPet() const { return pet; }
    Unit* GetCharm() const { return charm; }
    Item* offhand = nullptr;
    void RemoveSpellCooldown(uint32 id, bool) { katOut += " clearcd:" + std::to_string(id); }
    // The owner's GUID changes per case; the Rust fake calls it 1.
    void RemoveAurasByCasterSpell(uint32 id, ObjectGuid caster) { katOut += " removecaster:" + katOn() + std::to_string(id) + ":" + std::to_string(caster.raw == katOwnerGuid ? 1 : caster.raw); }
    void ModifyPower(Powers p, int32 d) { katOut += " power:" + std::to_string(int(p)) + ":" + std::to_string(d); }
    void CastCustomSpell(Unit* target, SpellEntry const* spell, int32 const* bp0, int32 const* bp1, int32 const* bp2, bool t, Item* item = nullptr, Aura* by = nullptr)
    {
        CastCustomSpell(target, spell->Id, bp0, bp1, bp2, t, item, by);
    }

    bool IsAlive() const { return alive; }
    bool moving = false;
    bool IsMoving() const { return moving; }
    void Kill(Unit* victim, SpellEntry const* spell, bool) { katOut += std::string(" kill:") + victim->name + ":" + std::to_string(spell->Id); }
    uint32 GetMaxHealth() const { return maxHealth; }
    float GetHealthPercent() const { return healthPct; }
    bool HasAura(uint32 id) const
    {
        if (auras.count(id))
            return true;
        for (Aura* a : auraList)
            if (a->GetId() == id)
                return true;
        return false;
    }
    bool HasInArc(Unit const*) const { return facing; }
    bool HasUnitState(uint32 f) const { return (f & UNIT_STAT_CAN_NOT_REACT) && cantReact; }
    ObjectGuid GetObjectGuid() const { return guid; }
    float GetStat(Stats s) const { return s == STAT_SPIRIT ? spirit : agility; }
    float GetTotalAttackPowerValue(WeaponAttackType) const { return attackPower; }
    int32 GetTotalAuraModifierByMiscMask(uint32, uint32) const { return apVersus; }
    uint32 GetCreatureTypeMask() const { return creatureTypeMask; }
    float GetFloatValue(uint32) const { return castSpeed; }
    Player* GetCharmerOrOwnerPlayer() const { return nullptr; }
    uint32 CalcArmorReducedDamage(Unit* v, uint32) const { return v->armorSeen; }
    Unit* SelectRandomUnfriendlyTarget(Unit*, float radius, bool, bool, bool) const
    {
        katRadius = radius;
        return enemy;
    }
    void CastSpell(Unit* target, uint32 id, bool, Item* = nullptr, Aura* by = nullptr, ObjectGuid original = ObjectGuid(),
                   SpellEntry const* = nullptr, SpellEntry const* = nullptr)
    {
        katOut += std::string(original.raw ? " castas:" : " cast:") + std::string(1, name) + ":" + std::string(1, target->name) + ":" +
            std::to_string(id) + ":" + std::to_string(by ? by->GetId() : 0);
        if (original.raw)
            katOut += ":" + std::string(1, katName(original));
    }
    void EnergizeBySpell(Unit*, uint32 id, uint32 amount, Powers p)
    {
        katOut += " energize:" + std::to_string(id) + ":" + std::to_string(amount) + ":" + std::to_string(int(p));
    }
    mutable std::map<uint32, int> cdMap;
    std::map<uint32, int> const& GetSpellCooldownMap() const
    {
        cdMap.clear();
        for (uint32 id : cooldowns)
            cdMap[id] = 0;
        return cdMap;
    }
    Item* mainhand = nullptr;
    int32 SpellBaseDamageBonusDone(SpellSchoolMask m) const { return katShadowSet && m == SPELL_SCHOOL_MASK_SHADOW ? katSpellPowerShadow : katSpellPower; }
    /** @brief A base point pointer as text; `-` for null (spell default). */
    static std::string Bp(int32 const* bp) { return bp ? std::to_string(*bp) : "-"; }
    void CastCustomSpell(Unit* target, uint32 id, int32 const* bp0, int32 const* bp1, int32 const* bp2, bool, Item* = nullptr, Aura* by = nullptr)
    {
        katOut += " custom:" + std::string(1, name) + ":" + std::string(1, target->name) + ":" + std::to_string(id) + ":" + Bp(bp0) + ":" + std::to_string(by ? by->GetId() : 0);
        if (bp1 || bp2)
            katOut += ":" + Bp(bp1) + ":" + Bp(bp2);
    }
};


class Player : public Unit
{
public:
    void ApplySpellMod(uint32, int, float& v, void* = nullptr) { v += katChanceMod; }
    /** @brief The Rust server reads regen from the auras every tick; nothing to recompute. */
    void UpdateManaRegen() {}
    void AddSpellMod(SpellModifier* m, bool apply) { katOut += " spellmod:" + katModText(m) + ":" + std::to_string(apply); }
    Item* GetItemByPos(uint8, uint8 slot) const { return slot == EQUIPMENT_SLOT_OFFHAND ? offhand : mainhand; }
    void ApplySpellMod(uint32, int, uint32& v) { v += katChargesMod; }
    void CastItemCombatSpell(Unit*, WeaponAttackType att) { katOut += " itemcombat:" + std::to_string(int(att)); }
    bool HasOption(int) const { return false; }
};
extern Unit* katAuraCaster;
inline Unit* Aura::GetCaster() const { return katAuraCaster; }
extern Unit* katAuraTarget;
inline Unit* Aura::GetTarget() const { return katAuraTarget; }
class Creature : public Unit
{
public:
    CreatureInfo const* GetCreatureInfo() const { return &info; }
};

inline void SpellAuraHolder::Refresh(Unit*, Unit* target, SpellAuraHolder*)
{
    katOut += " stack:" + std::string(1, target->name) + ":" + std::to_string(proto.Id) + ":" + std::to_string(stack) + ":" + std::to_string(target->ignite ? target->ignite->GetModifier()->m_amount : 0);
}

struct AuraScript
{
    virtual ~AuraScript() {}
    virtual std::optional<SpellAuraProcResult> OnProc(Unit*, Unit*, uint32, int32, Aura*, SpellEntry const*, uint32, uint32, uint32) { return std::nullopt; }
    virtual void OnBeforeApply(Aura*, bool) {}
    virtual void OnAfterApply(Aura*, bool) {}
    virtual void OnManaRegenCalculate(Aura*, float&, float&) {}
    virtual void OnAuraInit(Aura*) {}
    virtual void OnPeriodicCalculateAmount(Aura*, float&) {}
    virtual void OnPeriodicDamageCalculateAmount(Aura*, float&) {}
    virtual void OnPeriodicTrigger(Aura*, Unit*, Unit*, WorldObject*, SpellEntry const*&) {}
    virtual void OnPeriodicDamageAfterDeal(Aura*, uint32, CleanDamage const*) {}
    virtual void OnPeriodicTick(Aura*) {}
    virtual void OnPeriodicDummy(Aura*) {}
    virtual void OnPeriodicTickEnd(Aura*) {}
    virtual void OnAbsorb(Aura*, int32&, int32&, bool&, DamageEffectType) {}
    virtual int32 OnAuraValueCalculate(Aura*, Unit*, Unit*, SpellEntry const*, SpellEffectIndex, Item*, int32 value) { return value; }
    virtual std::optional<SpellProcEventTriggerCheck> OnCheckProc(Unit const*, Unit*, SpellAuraHolder*, SpellEntry const*, uint32, uint32, WeaponAttackType, bool) { return std::nullopt; }
};

/** @brief spell_shaman.cpp `CalculateBasePowerCost`: the world's answer (rank and level parts live there). */
inline uint32 CalculateBasePowerCost(SpellEntry const*, Unit*) { return katBaseCost; }
