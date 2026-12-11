/**
 * @brief Stand-ins for the server classes the scripts/spells proc hooks (OnProc, OnCheckProc) touch, so their
 * bodies compile verbatim. Units log their casts into katOut; world lookups answer from the case.
 */
#pragma once

#include "Common.h"
#include "Spells/SpellClassMask.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <optional>
#include <set>
#include <string>

extern std::string katOut;
extern float katRadius;
extern uint32 katPowerCost;

enum SpellAuraProcResult { SPELL_AURA_PROC_OK = 0, SPELL_AURA_PROC_FAILED = 1, SPELL_AURA_PROC_CANT_TRIGGER = 2 };
enum SpellProcEventTriggerCheck { SPELL_PROC_TRIGGER_FAILED = 0, SPELL_PROC_TRIGGER_ROLL_FAILED = 1, SPELL_PROC_TRIGGER_OK = 2 };
enum SpellFamily { SPELLFAMILY_GENERIC = 0, SPELLFAMILY_MAGE = 3, SPELLFAMILY_WARRIOR = 4, SPELLFAMILY_WARLOCK = 5,
                   SPELLFAMILY_PRIEST = 6, SPELLFAMILY_DRUID = 7, SPELLFAMILY_ROGUE = 8, SPELLFAMILY_HUNTER = 9,
                   SPELLFAMILY_PALADIN = 10, SPELLFAMILY_SHAMAN = 11 };
enum SpellEffectIndex { EFFECT_INDEX_0 = 0, EFFECT_INDEX_1 = 1, EFFECT_INDEX_2 = 2 };
enum WeaponAttackType { BASE_ATTACK = 0, OFF_ATTACK = 1, RANGED_ATTACK = 2 };
enum Stats { STAT_STRENGTH = 0, STAT_AGILITY = 1 };
#define MAX_EFFECT_INDEX 3
#define SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK 65
#define SPELL_INTERNAL_DIRECT_DAMAGE 32
#define PROC_EX_CRITICAL_HIT 0x2
#define PROC_FLAG_DEAL_HELPFUL_SPELL 0x4000
#define UNIT_STAT_CAN_NOT_REACT 0x8
#define ATTACK_DISTANCE 5.0f

struct SpellEntry
{
    uint32 Id = 0;
    uint32 SpellFamilyName = 0;
    uint64 SpellFamilyFlags = 0;
    uint32 Internal = 0;
    uint32 EffectTriggerSpell[3] = {};
    int32 EffectBasePoints[3] = {};
    int32 EffectDieSides[3] = {};
    bool IsDirectDamageSpell() const { return Internal & SPELL_INTERNAL_DIRECT_DAMAGE; }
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
};

class Unit;
struct Item;

struct SpellModifier;

struct Modifier
{
    uint32 m_auraname = 0;
    int32 m_amount = 0;
};

class SpellAuraHolder
{
public:
    SpellEntry proto;
    ObjectGuid caster;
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
};

class Unit
{
public:
    char name = '?';
    ObjectGuid guid;
    bool alive = true;
    uint32 maxHealth = 0;
    float healthPct = 100.0f;
    float agility = 0.0f;
    bool facing = true;
    bool cantReact = false;
    uint32 armorSeen = 100;
    std::set<uint32> auras;
    Unit* enemy = nullptr;

    bool IsAlive() const { return alive; }
    uint32 GetMaxHealth() const { return maxHealth; }
    float GetHealthPercent() const { return healthPct; }
    bool HasAura(uint32 id) const { return auras.count(id) != 0; }
    bool HasInArc(Unit const*) const { return facing; }
    bool HasUnitState(uint32 f) const { return (f & UNIT_STAT_CAN_NOT_REACT) && cantReact; }
    ObjectGuid GetObjectGuid() const { return guid; }
    float GetStat(Stats) const { return agility; }
    uint32 CalcArmorReducedDamage(Unit* v, uint32) const { return v->armorSeen; }
    Unit* SelectRandomUnfriendlyTarget(Unit*, float radius, bool, bool, bool) const
    {
        katRadius = radius;
        return enemy;
    }
    void CastSpell(Unit* target, uint32 id, bool, Item* = nullptr, Aura* by = nullptr)
    {
        katOut += " cast:" + std::string(1, name) + ":" + std::string(1, target->name) + ":" + std::to_string(id) + ":" + std::to_string(by ? by->GetId() : 0);
    }
    void CastCustomSpell(Unit* target, uint32 id, int32 const* bp0, int32 const*, int32 const*, bool, Item* = nullptr, Aura* by = nullptr)
    {
        katOut += " custom:" + std::string(1, name) + ":" + std::string(1, target->name) + ":" + std::to_string(id) + ":" + std::to_string(bp0 ? *bp0 : 0) + ":" + std::to_string(by ? by->GetId() : 0);
    }
};

struct Spell
{
    static uint32 CalculatePowerCost(SpellEntry const*, Unit const*) { return katPowerCost; }
};

struct AuraScript
{
    virtual ~AuraScript() {}
    virtual std::optional<SpellAuraProcResult> OnProc(Unit*, Unit*, uint32, int32, Aura*, SpellEntry const*, uint32, uint32, uint32) { return std::nullopt; }
    virtual std::optional<SpellProcEventTriggerCheck> OnCheckProc(Unit const*, Unit*, SpellAuraHolder*, SpellEntry const*, uint32, uint32, WeaponAttackType, bool) { return std::nullopt; }
};
