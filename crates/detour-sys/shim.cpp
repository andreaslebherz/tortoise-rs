/**
 * @brief C interface to the vendored Detour (vMaNGOS copy, 64-bit poly refs) for the Rust wrapper.
 */

#include "DetourAlloc.h"
#include "DetourNavMesh.h"
#include "DetourNavMeshQuery.h"

#include <cstring>

static_assert(sizeof(dtPolyRef) == sizeof(unsigned long long), "64-bit poly refs expected");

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

    /** @brief Filter with the given flags; area costs stay at Detour's default 1.0, as `PathInfo::m_filter`. */
    static dtQueryFilter makeFilter(unsigned short include, unsigned short exclude)
    {
        dtQueryFilter filter;
        filter.setIncludeFlags(include);
        filter.setExcludeFlags(exclude);
        return filter;
    }

    /** @brief dtNavMeshQuery::findNearestPoly; returns the status, ref and nearest point through out pointers. */
    unsigned int tw_dt_find_nearest_poly(const dtNavMeshQuery* q, const float* center, const float* extents,
                                         unsigned short include, unsigned short exclude,
                                         unsigned long long* ref, float* nearest)
    {
        dtQueryFilter filter = makeFilter(include, exclude);
        dtPolyRef r = 0;
        dtStatus s = q->findNearestPoly(center, extents, &filter, &r, nearest);
        *ref = r;
        return s;
    }

    /** @brief dtNavMeshQuery::findPath. */
    unsigned int tw_dt_find_path(const dtNavMeshQuery* q, unsigned long long startRef, unsigned long long endRef,
                                 const float* start, const float* end, unsigned short include, unsigned short exclude,
                                 unsigned long long* path, int* count, int maxPath)
    {
        dtQueryFilter filter = makeFilter(include, exclude);
        return q->findPath(startRef, endRef, start, end, &filter, reinterpret_cast<dtPolyRef*>(path), count, maxPath);
    }

    /** @brief dtNavMeshQuery::findStraightPath; flags and refs may be null. */
    unsigned int tw_dt_find_straight_path(const dtNavMeshQuery* q, const float* start, const float* end,
                                          const unsigned long long* path, int pathSize, float* points,
                                          unsigned char* flags, unsigned long long* refs, int* count, int maxPoints,
                                          int options)
    {
        return q->findStraightPath(start, end, reinterpret_cast<const dtPolyRef*>(path), pathSize, points, flags,
                                   reinterpret_cast<dtPolyRef*>(refs), count, maxPoints, options);
    }

    /** @brief dtNavMeshQuery::closestPointOnPoly. */
    unsigned int tw_dt_closest_point_on_poly(const dtNavMeshQuery* q, unsigned long long ref, const float* pos,
                                             float* closest, int* overPoly)
    {
        bool over = false;
        dtStatus s = q->closestPointOnPoly(ref, pos, closest, &over);
        if (overPoly)
            *overPoly = over ? 1 : 0;
        return s;
    }

    /** @brief dtNavMeshQuery::closestPointOnPolyBoundary. */
    unsigned int tw_dt_closest_point_on_poly_boundary(const dtNavMeshQuery* q, unsigned long long ref,
                                                      const float* pos, float* closest)
    {
        return q->closestPointOnPolyBoundary(ref, pos, closest);
    }

    /** @brief dtNavMeshQuery::moveAlongSurface. */
    unsigned int tw_dt_move_along_surface(const dtNavMeshQuery* q, unsigned long long startRef, const float* start,
                                          const float* end, unsigned short include, unsigned short exclude,
                                          float* result, unsigned long long* visited, int* visitedCount,
                                          int maxVisited)
    {
        dtQueryFilter filter = makeFilter(include, exclude);
        return q->moveAlongSurface(startRef, start, end, &filter, result, reinterpret_cast<dtPolyRef*>(visited),
                                   visitedCount, maxVisited);
    }

    /** @brief dtNavMeshQuery::getPolyHeight. */
    unsigned int tw_dt_poly_height(const dtNavMeshQuery* q, unsigned long long ref, const float* pos, float* height)
    {
        return q->getPolyHeight(ref, pos, height);
    }

    /** @brief dtNavMeshQuery::raycast (the overload with hit normal and visited path). */
    unsigned int tw_dt_raycast(const dtNavMeshQuery* q, unsigned long long startRef, const float* start,
                               const float* end, unsigned short include, unsigned short exclude, float* t,
                               float* hitNormal, unsigned long long* path, int* pathCount, int maxPath)
    {
        dtQueryFilter filter = makeFilter(include, exclude);
        return q->raycast(startRef, start, end, &filter, t, hitNormal, reinterpret_cast<dtPolyRef*>(path), pathCount,
                          maxPath);
    }

    /** @brief findRandomPointAroundCircle; `frand` draws the caller's random numbers in [0, 1). */
    unsigned int tw_dt_random_point_around_circle(const dtNavMeshQuery* q, unsigned long long startRef,
                                                  const float* center, float radius, unsigned short include,
                                                  unsigned short exclude, float (*frand)(), unsigned long long* outRef,
                                                  float* outPt)
    {
        dtQueryFilter filter = makeFilter(include, exclude);
        dtPolyRef r = 0;
        dtStatus s = q->findRandomPointAroundCircle(startRef, center, radius, &filter, frand, &r, outPt);
        *outRef = r;
        return s;
    }

    /** @brief Neighbour polygon refs over the links of a polygon, in link order; -1 when the ref is bad. */
    int tw_dt_poly_neighbours(const dtNavMesh* mesh, unsigned long long ref, unsigned long long* out, int maxOut)
    {
        const dtMeshTile* tile = nullptr;
        const dtPoly* poly = nullptr;
        if (dtStatusFailed(mesh->getTileAndPolyByRef(ref, &tile, &poly)))
            return -1;
        int n = 0;
        for (unsigned int k = poly->firstLink; k != DT_NULL_LINK; k = tile->links[k].next)
        {
            const dtLink* link = &tile->links[k];
            if (link->ref != 0 && n < maxOut)
                out[n++] = link->ref;
        }
        return n;
    }

    /** @brief dtNavMesh::getOffMeshConnectionPolyEndPoints. */
    unsigned int tw_dt_offmesh_endpoints(const dtNavMesh* mesh, unsigned long long prevRef,
                                         unsigned long long polyRef, float* start, float* end)
    {
        return mesh->getOffMeshConnectionPolyEndPoints(prevRef, polyRef, start, end);
    }

    /** @brief Whether the tile holding a point (Detour coordinates) is loaded. */
    int tw_dt_have_tile(const dtNavMesh* mesh, const float* pos)
    {
        int tx = 0, ty = 0;
        mesh->calcTileLoc(pos, &tx, &ty);
        return mesh->getTileAt(tx, ty, 0) != nullptr ? 1 : 0;
    }
}
