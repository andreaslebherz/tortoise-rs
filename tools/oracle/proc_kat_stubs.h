/**
 * @brief Stand-ins for the server classes `Unit::IsTriggeredAtSpellProcEvent` and
 * `SpellMgr::IsSpellProcEventCanTriggeredBy` touch, so both compile verbatim in proc_kat. Enums come from the
 * real SpellDefines.h, SpellAuraDefines.h, SpellClassMask.h, DBCEnums.h and UnitDefines-like values below.
 */
#pragma once

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <optional>
#include <unordered_map>

#include "Common.h"
#include "Spells/SpellDefines.h"
#include "Spells/SpellAuraDefines.h"
#include "Spells/SpellClassMask.h"
#include "Database/DBCEnums.h"
#include "mersennetwister/MersenneTwister.h"

#define DEBUG_UNIT(...) ((void)0)

/** @brief The draw stream of the harness. */
extern MTRand* katRand;
/** @brief Util.cpp `rand_chance`. */
inline double rand_chance() { return katRand->randExc(100.0); }
/** @brief Util.h `roll_chance_f`. */
inline bool roll_chance_f(float chance) { return chance > rand_chance(); }
/** @brief Util.h `roll_chance_u`. */
inline bool roll_chance_u(uint32 chance) { return chance > rand_chance(); }
inline SpellSchoolMask GetSchoolMaskKat(uint32 school) { return SpellSchoolMask(1u << school); }

enum WeaponAttackType { BASE_ATTACK = 0, OFF_ATTACK = 1, RANGED_ATTACK = 2, MAX_ATTACK };
enum SpellProcEventTriggerCheck { SPELL_PROC_TRIGGER_FAILED = 0, SPELL_PROC_TRIGGER_ROLL_FAILED = 1, SPELL_PROC_TRIGGER_OK = 2 };
enum { ITEM_CLASS_WEAPON = 2, ITEM_CLASS_ARMOR = 4 };
enum { INVENTORY_SLOT_BAG_0 = 255, EQUIPMENT_SLOT_MAINHAND = 15, EQUIPMENT_SLOT_OFFHAND = 16, EQUIPMENT_SLOT_RANGED = 17 };
enum { PLAYER_CHEAT_ALWAYS_PROC };

/** @brief `SpellEntry` columns the proc checks read. */
struct SpellEntry
{
    uint32 Id = 0, School = 0, SpellIconID = 0, SpellVisual = 0, SpellFamilyName = 0, Mechanic = 0;
    uint64 SpellFamilyFlags = 0;
    uint32 procFlags = 0, procChance = 0, AttributesEx3 = 0, Internal = 0;
    int32 EquippedItemClass = -1, EquippedItemSubClassMask = 0;
    uint32 EffectApplyAuraName[MAX_EFFECT_INDEX] = {};
    bool HasAttribute(SpellAttributesEx3 a) const { return AttributesEx3 & a; }
    bool IsSpellAppliesPeriodicAura() const { return Internal & SPELL_INTERNAL_APPLIES_PERIODIC_AURA; }
    bool IsDirectDamageSpell() const { return false; }
    bool HasDamagingAura() const { return false; }
    SpellSchoolMask GetSpellSchoolMask() const { return GetSchoolMaskKat(School); }
};
#define GetSchoolMask GetSchoolMaskKat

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

/** @brief `sSpellMgr`: the one proc event row of the case. */
struct SpellMgr
{
    std::unordered_map<uint32, SpellProcEventEntry> events;
    SpellProcEventEntry const* GetSpellProcEvent(uint32 id) const
    {
        auto it = events.find(id);
        return it == events.end() ? nullptr : &it->second;
    }
    static bool IsSpellProcEventCanTriggeredBy(SpellProcEventEntry const* spellProcEvent, uint32 EventProcFlag, SpellEntry const* procSpell, uint32 procFlags, uint32 procExtra);
};
extern SpellMgr sSpellMgr;

struct ObjectGuid
{
    uint64 raw = 0;
    bool operator!=(ObjectGuid const& o) const { return raw != o.raw; }
};

class Unit;
class Player;
class SpellAuraHolder;

struct AuraScript
{
    std::optional<SpellProcEventTriggerCheck> OnCheckProc(...) { return std::nullopt; }
};

struct ItemPrototype
{
    uint32 Class = 0, SubClass = 0;
};
struct Item
{
    ItemPrototype proto;
    bool broken = false;
    ItemPrototype const* GetProto() const { return &proto; }
    bool IsBroken() const { return broken; }
};

struct KatTerrain
{
    bool outdoors = true;
    bool IsOutdoors(float, float, float) const { return outdoors; }
};

/** @brief The aura owner. */
class Unit
{
public:
    bool player = false, extra = false, canUseWeapon = true, honorTarget = true;
    uint32 attackTime[MAX_ATTACK] = {2000, 2000, 2000};
    Item* items[3] = {nullptr, nullptr, nullptr}; // main hand, off hand, ranged
    KatTerrain terrain;
    int32 chanceFlat = 0, chancePct = 0;
    bool hasChanceMod = false;
    uint32 m_extraAttacks = 0;
    ObjectGuid guid;

    bool IsPlayer() const { return player; }
    uint32 GetAttackTime(WeaponAttackType att) const { return attackTime[att]; }
    bool CanUseEquippedWeapon(WeaponAttackType) const { return canUseWeapon; }
    Item* GetItemByPos(uint8, uint8 slot) const { return items[slot - EQUIPMENT_SLOT_MAINHAND]; }
    KatTerrain const* GetTerrain() const { return &terrain; }
    float GetPositionX() const { return 0; }
    float GetPositionY() const { return 0; }
    float GetPositionZ() const { return 0; }
    bool IsHonorOrXPTarget(Unit const*) const { return honorTarget; }
    Player* GetSpellModOwner() const { return player ? reinterpret_cast<Player*>(const_cast<Unit*>(this)) : nullptr; }
    bool HasOption(int) const { return false; }
    ObjectGuid GetObjectGuid() const { return guid; }
    /** @brief The value part of `Player::ApplySpellMod` (SPELLMOD_CHANCE_OF_SUCCESS totals of the case). */
    void ApplySpellMod(uint32, SpellModOp, float& basevalue)
    {
        if (!hasChanceMod)
            return;
        int32 pct = basevalue == 0.0f ? 0 : chancePct;
        float diff = basevalue * float(pct) / 100.0f + float(chanceFlat);
        basevalue = basevalue + diff;
    }
    bool SpellCanTrigger(SpellEntry const*, SpellEntry const*) const { return false; }
    float GetPPMProcChance(uint32 WeaponSpeed, float PPM) const;
    SpellProcEventTriggerCheck IsTriggeredAtSpellProcEvent(Unit* pVictim, SpellAuraHolder* holder, SpellEntry const* procSpell, uint32 procFlag, uint32 procExtra, WeaponAttackType attType, bool isVictim, SpellProcEventEntry const*& spellProcEvent, bool isSpellTriggeredByAuraOrItem) const;
};
class Player : public Unit {};

class SpellAuraHolder
{
public:
    SpellEntry proto;
    Unit* target = nullptr;
    ObjectGuid caster;
    SpellEntry const* GetSpellProto() const { return &proto; }
    AuraScript* GetAuraScript() const { return nullptr; }
    Unit* GetTarget() const { return target; }
    ObjectGuid GetCasterGuid() const { return caster; }
};
