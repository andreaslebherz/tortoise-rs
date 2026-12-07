/**
 * @brief Minimal stand-ins for the server classes PathFinder.cpp touches, so the reference file compiles
 * verbatim in path_kat. The unit is a walking creature on a map without liquid or models; the harness sets
 * its position and abilities per query.
 */
#pragma once

#include <algorithm>
#include <array>
#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <type_traits>
#include <utility>
#include <vector>

#include <G3D/Vector3.h>

typedef uint64_t uint64;
typedef uint32_t uint32;
typedef uint16_t uint16;
typedef uint8_t uint8;
typedef int32_t int32;

#define MANGOS_ASSERT(x) assert(x)
#define ASSERT(x) assert(x)
#define DEBUG_LOG(...) ((void)0)
#define DETAIL_LOG(...) ((void)0)

/** @brief Log sink. */
struct PathKatLog
{
    /** @brief Drops the message. */
    void outError(const char*, ...) {}
};
static PathKatLog sLog;

/** @brief Same as Common.h. */
template <typename... T>
constexpr auto make_array(T&&... values) ->
std::array<typename std::decay<typename std::common_type<T...>::type>::type, sizeof...(T)>
{
    return std::array<typename std::decay<typename std::common_type<T...>::type>::type, sizeof...(T)>{std::forward<T>(values)...};
}

namespace Movement
{
    using G3D::Vector3;
    typedef std::vector<Vector3> PointsArray;
}

enum TypeID
{
    TYPEID_UNIT = 3,
    TYPEID_PLAYER = 4,
};

#define UNIT_STAT_IGNORE_PATHFINDING 0x00040000
#define MAP_ALL_LIQUIDS 0x0F
#define LIQUID_MAP_NO_WATER 0

/** @brief GridMapDefines.h layout. */
struct GridMapLiquidData
{
    uint32 type_flags;
    uint32 entry;
    float level;
    float depth_level;
};

/** @brief Dry terrain. */
struct TerrainInfo
{
    /** @brief No water anywhere. */
    bool IsSwimmable(float, float, float, float = 1.5f, GridMapLiquidData* = nullptr) const { return false; }
    /** @brief No water anywhere. */
    uint32 getLiquidStatus(float, float, float, uint8, GridMapLiquidData*) const { return LIQUID_MAP_NO_WATER; }
};

/** @brief Map without models. */
struct Map
{
    /** @brief Nothing collides. */
    bool FindCollisionModel(float, float, float, float, float, float) const { return false; }
    /** @brief No dynamic objects. */
    bool GetDynamicObjectHitPos(G3D::Vector3, G3D::Vector3, G3D::Vector3&, float) const { return false; }
};

/** @brief Never used: no unit is on a transport here. */
class Transport
{
public:
    void CalculatePassengerOffset(float&, float&, float&) const {}
    uint32 GetDisplayId() const { return 0; }
};

/** @brief The moving unit. */
class Unit
{
public:
    float x = 0, y = 0, z = 0, radius = 0.5f;
    bool walk = true, swim = false, fly = false, player = false;
    uint32 mapId = 0;
    TerrainInfo terrain;
    Map map;

    void GetSafePosition(float& ox, float& oy, float& oz, Transport* = nullptr) const { ox = x; oy = y; oz = z; }
    void GetPosition(float& ox, float& oy, float& oz) const { ox = x; oy = y; oz = z; }
    bool CanSwim() const { return swim; }
    bool CanFly() const { return fly; }
    bool CanWalk() const { return walk; }
    bool IsPlayer() const { return player; }
    uint64 GetGUID() const { return 1; }
    uint32 GetGUIDLow() const { return 1; }
    Map const* GetMap() const { return &map; }
    uint32 GetMapId() const { return mapId; }
    char const* GetName() const { return "kat"; }
    float GetObjectBoundingRadius() const { return radius; }
    float GetPositionX() const { return x; }
    float GetPositionY() const { return y; }
    float GetPositionZ() const { return z; }
    TerrainInfo const* GetTerrain() const { return &terrain; }
    TypeID GetTypeId() const { return player ? TYPEID_PLAYER : TYPEID_UNIT; }
    bool HasUnitState(uint32) const { return false; }
    void UpdateGroundPositionZ(float, float, float&) const {}
    void GetZoneAndAreaId(uint32& zone, uint32& area) const { zone = 0; area = 0; }
    bool IsWithinDist3d(float px, float py, float pz, float d) const { return (px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z) <= d * d; }
    bool IsWithinLOS(float, float, float) const { return true; }
    float GetDistance(float px, float py, float pz) const { return std::sqrt((px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z)); }
};

/** @brief Creature view of the same unit. */
class Creature : public Unit
{
};

class dtNavMeshQuery;

namespace MMAP
{
    /** @brief The one query of the harness. */
    extern dtNavMeshQuery const* g_katQuery;

    /** @brief Hands out the harness query. */
    struct MMapManager
    {
        dtNavMeshQuery const* GetNavMeshQuery(uint32) const { return g_katQuery; }
        dtNavMeshQuery const* GetModelNavMeshQuery(uint32) const { return nullptr; }
    };

    /** @brief Singleton access. */
    struct MMapFactory
    {
        static MMapManager* createOrGetMMapManager()
        {
            static MMapManager m;
            return &m;
        }
    };
}
