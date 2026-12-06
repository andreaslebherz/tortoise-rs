/**
 * @brief C interface to the vendored Detour (vMaNGOS copy, 64-bit poly refs) for the Rust wrapper.
 */

#include "DetourAlloc.h"
#include "DetourNavMesh.h"
#include "DetourNavMeshQuery.h"

#include <cstring>

extern "C"
{
    /** @brief New navigation mesh from a `.mmap` header (dtNavMeshParams bytes); null on failure. */
    dtNavMesh* tw_dt_navmesh_new(const unsigned char* params, int size)
    {
        if (size != int(sizeof(dtNavMeshParams)))
            return nullptr;
        dtNavMeshParams p;
        std::memcpy(&p, params, sizeof(p));
        dtNavMesh* mesh = dtAllocNavMesh();
        if (!mesh || dtStatusFailed(mesh->init(&p)))
        {
            dtFreeNavMesh(mesh);
            return nullptr;
        }
        return mesh;
    }

    /** @brief Frees a mesh and the tiles it owns. */
    void tw_dt_navmesh_free(dtNavMesh* mesh)
    {
        dtFreeNavMesh(mesh);
    }

    /** @brief Adds a tile (copied, owned by the mesh); 0 on failure. */
    unsigned long long tw_dt_navmesh_add_tile(dtNavMesh* mesh, const unsigned char* data, int size)
    {
        unsigned char* copy = static_cast<unsigned char*>(dtAlloc(size, DT_ALLOC_PERM));
        if (!copy)
            return 0;
        std::memcpy(copy, data, size);
        dtTileRef ref = 0;
        if (dtStatusFailed(mesh->addTile(copy, size, DT_TILE_FREE_DATA, 0, &ref)))
        {
            dtFree(copy);
            return 0;
        }
        return ref;
    }

    /** @brief New query object over a mesh; null on failure. */
    dtNavMeshQuery* tw_dt_query_new(const dtNavMesh* mesh, int maxNodes)
    {
        dtNavMeshQuery* q = dtAllocNavMeshQuery();
        if (!q || dtStatusFailed(q->init(mesh, maxNodes)))
        {
            dtFreeNavMeshQuery(q);
            return nullptr;
        }
        return q;
    }

    /** @brief Frees a query object. */
    void tw_dt_query_free(dtNavMeshQuery* q)
    {
        dtFreeNavMeshQuery(q);
    }

    /** @brief Nearest polygon to a point (Detour coordinates); returns its ref, 0 when none. */
    unsigned long long tw_dt_nearest_poly(const dtNavMeshQuery* q, const float* center, const float* extents,
                                          unsigned short include, unsigned short exclude, float* nearest)
    {
        dtQueryFilter filter;
        filter.setIncludeFlags(include);
        filter.setExcludeFlags(exclude);
        dtPolyRef ref = 0;
        if (dtStatusFailed(q->findNearestPoly(center, extents, &filter, &ref, nearest)))
            return 0;
        return ref;
    }

    /** @brief Polygon corridor and straight path between two polygons; returns the number of points, -1 on failure. */
    int tw_dt_path(const dtNavMeshQuery* q, unsigned long long startRef, unsigned long long endRef, const float* start,
                   const float* end, unsigned short include, unsigned short exclude, float* points, int maxPoints)
    {
        dtQueryFilter filter;
        filter.setIncludeFlags(include);
        filter.setExcludeFlags(exclude);
        dtPolyRef corridor[256];
        int corridorCount = 0;
        if (dtStatusFailed(q->findPath(startRef, endRef, start, end, &filter, corridor, &corridorCount, 256)))
            return -1;
        int count = 0;
        if (dtStatusFailed(q->findStraightPath(start, end, corridor, corridorCount, points, nullptr, nullptr, &count, maxPoints)))
            return -1;
        return count;
    }
}
