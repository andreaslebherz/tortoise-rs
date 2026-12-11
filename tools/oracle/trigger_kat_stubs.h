/**
 * @brief Stand-ins for the server classes `Unit::HandleTriggers`, `Aura::CanProcFrom` and the `AuraProcHandler`
 * table touch, so they compile verbatim in trigger_kat. World changes are written to `katOut` as the actions of
 * the case; enums come from the real SpellDefines.h, SpellAuraDefines.h, SpellClassMask.h and DBCEnums.h.
 */
#pragma once

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <list>
#include <optional>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>

#include "Common.h"
#include "Spells/SpellDefines.h"
#include "Spells/SpellAuraDefines.h"
#include "Spells/SpellClassMask.h"
#include "Database/DBCEnums.h"
#include "mersennetwister/MersenneTwister.h"

#define DEBUG_FILTER_LOG(...) ((void)0)

/** @brief The draw stream of the harness. */
extern MTRand* katRand;
/** @brief The actions of the current case, in call order. */
extern std::string katOut;
inline double rand_chance() { return katRand->randExc(100.0); }
inline bool roll_chance_f(float chance) { return chance > rand_chance(); }

enum SpellAuraProcResult { SPELL_AURA_PROC_OK = 0, SPELL_AURA_PROC_FAILED = 1, SPELL_AURA_PROC_CANT_TRIGGER = 2 };
enum { TYPEID_UNIT = 3, TYPEID_PLAYER = 4 };
enum { POWER_MANA = 0, POWER_RAGE = 1 };
enum CurrentSpellTypes { CURRENT_GENERIC_SPELL = 1 };
enum SpellDamageType { SPELL_DIRECT_DAMAGE = 0 };

struct Log
{
    void outError(...) {}
};
extern Log sLog;

/** @brief `SpellEntry` columns the handlers read. */
struct SpellEntry
{
    uint32 Id = 0, School = 0, SpellFamilyName = 0, SpellIconID = 0, SpellVisual = 0, Attributes = 0, Mechanic = 0;
    uint32 DmgClass = 0, manaCost = 0, ManaCostPercentage = 0, TargetAuraState = 0, Internal = 0, katCastTime = 0;
    uint64 SpellFamilyFlags = 0;
    uint32 Effect[MAX_EFFECT_INDEX] = {};
    uint32 EffectTriggerSpell[MAX_EFFECT_INDEX] = {};
    int32 EffectBasePoints[MAX_EFFECT_INDEX] = {};
    float EffectBonusCoefficient[MAX_EFFECT_INDEX] = {-1.0f, -1.0f, -1.0f};
    uint32 EffectItemType[MAX_EFFECT_INDEX] = {};

    bool HasAttribute(SpellAttributes a) const { return Attributes & a; }
    bool IsFitToFamilyMask(uint64 familyFlags) const { return !!(SpellFamilyFlags & familyFlags); }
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
    bool IsAreaOfEffectSpell() const { return Internal & SPELL_INTERNAL_AOE; }
    bool UsesSpellPower() const
    {
        for (float coeff : EffectBonusCoefficient)
            if (coeff > 0)
                return true;
        return false;
    }
    bool IsPositiveSpell() const { return !(Attributes & SPELL_ATTR_NEGATIVE); }
    SpellSchoolMask GetSpellSchoolMask() const { return SpellSchoolMask(1u << School); }
    uint32 GetCastTime(class Unit const*) const { return katCastTime; }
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
};

struct SpellProcEventEntry
{
    uint32 schoolMask;
    uint32 spellFamilyName;
    uint64 spellFamilyMask[MAX_EFFECT_INDEX];
    uint32 procFlags;
    uint32 procEx;
    float ppmRate;
    float customChance;
    uint32 cooldown;
};

/** @brief `sSpellMgr`: the spells, affect masks and proc event row of the case. */
struct SpellMgr
{
    std::unordered_map<uint32, SpellEntry> spells;
    std::unordered_map<uint32, uint64> affect;
    std::unordered_map<uint32, SpellProcEventEntry> events;
    SpellEntry const* GetSpellEntry(uint32 id) const
    {
        auto it = spells.find(id);
        return it == spells.end() ? nullptr : &it->second;
    }
    SpellProcEventEntry const* GetSpellProcEvent(uint32 id) const
    {
        auto it = events.find(id);
        return it == events.end() ? nullptr : &it->second;
    }
    uint64 GetSpellAffectMask(uint32 id, SpellEffectIndex eff) const
    {
        auto it = affect.find((id << 8) + eff);
        if (it != affect.end())
            return it->second;
        SpellEntry const* s = GetSpellEntry(id);
        return s ? s->EffectItemType[eff] : 0;
    }
};
extern SpellMgr sSpellMgr;

namespace Spells
{
inline bool IsPositiveSpell(uint32 id)
{
    SpellEntry const* s = sSpellMgr.GetSpellEntry(id);
    return s && s->IsPositiveSpell();
}
}

struct ObjectGuid
{
    uint64 raw = 0;
    explicit operator bool() const { return raw != 0; }
    bool operator==(ObjectGuid const& o) const { return raw == o.raw; }
};

class Unit;
class Player;
class Creature;
class Aura;
class SpellAuraHolder;

struct Item
{
    uint64 guid = 0;
};

struct Modifier
{
    uint32 m_auraname = 0;
    int32 m_amount = 0;
    int32 m_miscvalue = 0;
};

struct AuraScript
{
    std::optional<SpellAuraProcResult> OnProc(...) { return std::nullopt; }
    void OnAuraChargesChanged(SpellAuraHolder*) {}
};

class Aura
{
public:
    Modifier mod;
    SpellEffectIndex effIndex = EFFECT_INDEX_0;
    SpellAuraHolder* holder = nullptr;
    Modifier* GetModifier() { return &mod; }
    Modifier const* GetModifier() const { return &mod; }
    SpellEffectIndex GetEffIndex() const { return effIndex; }
    SpellEntry const* GetSpellProto() const;
    uint32 GetId() const;
    ObjectGuid GetCastItemGuid() const;
    ObjectGuid GetCasterGuid() const;
    SpellAuraHolder* GetHolder() const { return holder; }
    void SetInUse(bool) {}
    bool CanProcFrom(SpellEntry const* spell, uint32 EventProcEx, uint32 procEx, bool active, bool useClassMask) const;
};

class SpellAuraHolder
{
public:
    SpellEntry proto;
    Unit* target = nullptr;
    ObjectGuid caster, castItem;
    uint32 charges = 0;
    Aura* auras[MAX_EFFECT_INDEX] = {};
    SpellEntry const* GetSpellProto() const { return &proto; }
    uint32 GetId() const { return proto.Id; }
    AuraScript* GetAuraScript() const { return nullptr; }
    Unit* GetTarget() const { return target; }
    bool IsDeleted() const { return false; }
    void SetInUse(bool) {}
    uint32 GetAuraCharges() const { return charges; }
    Aura* GetAuraByEffectIndex(SpellEffectIndex i) const { return auras[i]; }
    bool DropAuraCharge()
    {
        if (charges == 0)
            return false;
        --charges;
        return charges == 0;
    }
};

inline SpellEntry const* Aura::GetSpellProto() const { return &holder->proto; }
inline uint32 Aura::GetId() const { return holder->proto.Id; }
inline ObjectGuid Aura::GetCastItemGuid() const { return holder->castItem; }
inline ObjectGuid Aura::GetCasterGuid() const { return holder->caster; }

struct ProcTriggeredData
{
    ProcTriggeredData(SpellProcEventEntry const* _spellProcEvent, SpellAuraHolder* _triggeredByHolder, Unit* _target, uint32 _procFlag)
        : spellProcEvent(_spellProcEvent), triggeredByHolder(_triggeredByHolder), target(_target), procFlag(_procFlag)
    {}
    SpellProcEventEntry const* spellProcEvent;
    SpellAuraHolder* triggeredByHolder;
    Unit* target;
    uint32 procFlag;
};
typedef std::list<ProcTriggeredData> ProcTriggeredList;

struct Spell
{
    void AddTriggeredSpell(uint32 id) { katOut += " addcur:" + std::to_string(id); }
};

struct SpellNonMeleeDamage
{
    SpellNonMeleeDamage(Unit*, Unit* _target, uint32 _spell, SpellSchools) : target(_target), spell(_spell) {}
    Unit* target;
    uint32 spell;
    uint32 damage = 0, absorb = 0;
};

typedef std::list<Aura*> AuraList;

/** @brief The aura owner, or the other unit of the event. */
class Unit
{
public:
    char name = 'O';
    bool player = false, creature = false, alive = true, rage = false, casting = false, mageArmor = false;
    uint32 level = 60, maxHealth = 1000, auraState = 0;
    std::set<uint32> cooldowns;
    Spell currentSpell;
    Item item;
    AuraList empty;

    char Name(Unit const* u) const { return u ? u->name : '-'; }
    bool IsPlayer() const { return player; }
    uint32 GetTypeId() const { return player ? TYPEID_PLAYER : TYPEID_UNIT; }
    Player* ToPlayer() { return player ? reinterpret_cast<Player*>(this) : nullptr; }
    Creature* ToCreature() { return creature ? reinterpret_cast<Creature*>(this) : nullptr; }
    bool IsAlive() const { return alive; }
    bool IsInWorld() const { return true; }
    uint32 GetLevel() const { return level; }
    uint32 GetMaxHealth() const { return maxHealth; }
    uint32 GetPowerType() const { return rage ? POWER_RAGE : POWER_MANA; }
    bool HasAuraState(AuraState flag) const { return auraState & (1 << (flag - 1)); }
    uint64 GetGUID() const { return uint64(name); }
    ObjectGuid GetObjectGuid() const { return ObjectGuid{uint64(name)}; }
    Player* GetSpellModOwner() const { return nullptr; }
    Spell* GetCurrentSpell(CurrentSpellTypes) { return casting ? &currentSpell : nullptr; }
    bool HasSpellCooldown(uint32 id) const { return cooldowns.count(id); }
    void AddSpellCooldown(uint32 id, uint32, time_t)
    {
        katOut += " cd:" + std::to_string(id);
    }
    AuraList const& GetAurasByType(AuraType) const;
    void CastSpell(Unit* target, uint32 id, bool, Item* castItem = nullptr, Aura* by = nullptr, ObjectGuid = ObjectGuid(), SpellEntry const* = nullptr, SpellEntry const* = nullptr)
    {
        katOut += std::string(" cast:") + name + ":" + Name(target) + ":" + std::to_string(id) + ":" + std::to_string(by ? by->GetId() : 0) + ":" +
                  std::to_string(castItem ? castItem->guid : 0);
    }
    /** @brief A base point pointer as text; `-` for null (spell default). */
    static std::string Bp(int32 const* bp) { return bp ? std::to_string(*bp) : "-"; }
    void CastCustomSpell(Unit* target, uint32 id, int32 const* bp0, int32 const* bp1, int32 const* bp2, bool, Item* castItem, Aura* by)
    {
        katOut += std::string(" custom:") + Name(target) + ":" + std::to_string(id) + ":" + Bp(bp0) + ":" + Bp(bp1) + ":" + Bp(bp2) + ":" + std::to_string(by ? by->GetId() : 0) + ":" +
                  std::to_string(castItem ? castItem->guid : 0);
    }
    void RemoveAurasDueToSpell(uint32 id) { katOut += std::string(" remove:") + name + ":" + std::to_string(id); }
    void RemoveAurasByCasterSpell(uint32 id, ObjectGuid caster) { katOut += " removecaster:" + std::to_string(id) + ":" + std::to_string(caster.raw); }
    void RemoveAuraHolderFromStack(uint32 id) { katOut += " unstack:" + std::to_string(id); }
    void DespawnOrUnsummon(uint32) { katOut += " despawn"; }
    void MonsterTextEmote(...) {}
    void SendSpellDamageResist(Unit*, uint32) {}
    SpellMissInfo SpellHitResult(Unit*, SpellEntry const*, SpellEffectIndex, bool) { return SPELL_MISS_NONE; }
    int32 CalculateSpellDamage(Unit*, SpellEntry const* s, SpellEffectIndex eff)
    {
        katOut += " damage:" + std::to_string(s->Id) + ":" + std::to_string(int(eff));
        return 0;
    }
    uint32 SpellDamageBonusDone(Unit*, SpellEntry const*, SpellEffectIndex, uint32 d, SpellDamageType) { return d; }
    uint32 SpellDamageBonusTaken(Unit*, SpellEntry const*, SpellEffectIndex, uint32 d, SpellDamageType) { return d; }
    void CalculateAbsorbResistBlock(Unit*, SpellNonMeleeDamage*, SpellEntry const*) {}
    void DealDamageMods(Unit*, uint32&, uint32*) {}
    void SendSpellNonMeleeDamageLog(SpellNonMeleeDamage*) {}
    void DealSpellDamage(SpellNonMeleeDamage*, bool) {}

#define KAT_HANDLER(n) SpellAuraProcResult n(Unit* pVictim, uint32 damage, int32 originalAmount, Aura* triggeredByAura, SpellEntry const* procSpell, uint32 procFlag, uint32 procEx, uint32 cooldown)
    KAT_HANDLER(HandleNULLProc);
    KAT_HANDLER(HandleDummyAuraProc);
    KAT_HANDLER(HandleModDamageAuraProc);
    KAT_HANDLER(HandleInvisibilityAuraProc);
    KAT_HANDLER(HandleModResistanceAuraProc);
    KAT_HANDLER(HandleRemoveByDamageChanceProc);
    KAT_HANDLER(HandleProcTriggerSpellAuraProc);
    KAT_HANDLER(HandleProcTriggerDamageAuraProc);
    KAT_HANDLER(HandleModCastingSpeedNotStackAuraProc);
    KAT_HANDLER(HandleModPowerCostSchoolAuraProc);
    KAT_HANDLER(HandleReflectSpellsSchoolAuraProc);
    KAT_HANDLER(HandleMechanicImmuneResistanceAuraProc);
    KAT_HANDLER(HandleAddTargetTriggerAuraProc);
    KAT_HANDLER(HandleOverrideClassScriptAuraProc);
    KAT_HANDLER(HandleHasteAuraProc);
    KAT_HANDLER(HandleModBlockDamagePercentAuraProc);
    KAT_HANDLER(HandleModRageFromDamageDealtAuraProc);
    SpellAuraProcResult HandleCantTrigger(Unit*, uint32, int32, Aura*, SpellEntry const*, uint32, uint32, uint32) { return SPELL_AURA_PROC_CANT_TRIGGER; }
    void HandleTriggers(Unit* pVictim, uint32 procExtra, uint32 amount, int32 originalAmount, SpellEntry const* procSpell, ProcTriggeredList const& procTriggered);
};

class Player : public Unit
{
public:
    Item* GetItemByGuid(ObjectGuid g) { return item.guid == g.raw ? &item : nullptr; }
    void ApplySpellMod(uint32, SpellModOp, uint32&) {}
    void RewardRage(uint32 amount, bool) { katOut += " rage:" + std::to_string(amount); }
};

class Creature : public Unit {};

/** @brief Mage Armor stand-in for Adaptive Warding. */
extern Aura katMageArmor;
inline AuraList const& Unit::GetAurasByType(AuraType) const
{
    static AuraList with{&katMageArmor};
    return mageArmor ? with : empty;
}

typedef SpellAuraProcResult (Unit::*pAuraProcHandler)(Unit* pVictim, uint32 damage, int32 originalAmount, Aura* triggeredByAura, SpellEntry const* procSpell, uint32 procFlag, uint32 procEx, uint32 cooldown);
extern pAuraProcHandler AuraProcHandler[TOTAL_AURAS];
