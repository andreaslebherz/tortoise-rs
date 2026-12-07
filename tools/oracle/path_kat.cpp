/**
 * @brief Paths of the reference PathFinder.cpp (compiled verbatim against path_kat_stubs.h) for queries read
 * from stdin, the L1 oracle of tw-data::pathfind.
 *
 * Input lines: "map sx sy sz ex ey ez straight" with each float as its 32-bit pattern in hex.
 * Output lines: "<type> <n> <x y z>*n <actual end x y z>" with floats as hex bit patterns.
 * Usage: path_kat <mmaps dir> < queries
 */

#include "PathFinder.h"
#include "Creature.h"

#include "DetourNavMesh.h"
#include "DetourNavMeshQuery.h"

#include <map>
#include <string>

namespace MMAP
{
    dtNavMeshQuery const* g_katQuery = nullptr;
}

/** @brief Hex bit pattern to float. */
static float F(unsigned bits)
{
    float f;
    std::memcpy(&f, &bits, 4);
    return f;
}

/** @brief Float to hex bit pattern. */
static unsigned B(float f)
{
    unsigned u;
    std::memcpy(&u, &f, 4);
    return u;
}

/** @brief Loads every tile of a map as MMapManager::loadMap does (header checks skipped: same files). */
static dtNavMesh* loadMesh(std::string const& dir, unsigned map)
{
    char name[512];
    std::snprintf(name, sizeof(name), "%s/%03u.mmap", dir.c_str(), map);
    FILE* f = std::fopen(name, "rb");
    if (!f)
        return nullptr;
    dtNavMeshParams params;
    if (std::fread(&params, sizeof(params), 1, f) != 1)
        return nullptr;
    std::fclose(f);
    dtNavMesh* mesh = dtAllocNavMesh();
    if (dtStatusFailed(mesh->init(&params)))
        return nullptr;
    for (int x = 0; x < 64; ++x)
        for (int y = 0; y < 64; ++y)
        {
            std::snprintf(name, sizeof(name), "%s/%03u%02i%02i.mmtile", dir.c_str(), map, y, x);
            FILE* t = std::fopen(name, "rb");
            if (!t)
                continue;
            unsigned header[5];
            if (std::fread(header, sizeof(header), 1, t) == 1)
            {
                unsigned char* data = (unsigned char*)dtAlloc(header[3], DT_ALLOC_PERM);
                if (std::fread(data, header[3], 1, t) == 1)
                {
                    dtTileRef ref = 0;
                    if (dtStatusFailed(mesh->addTile(data, header[3], DT_TILE_FREE_DATA, 0, &ref)))
                        dtFree(data);
                }
                else
                    dtFree(data);
            }
            std::fclose(t);
        }
    return mesh;
}

int main(int argc, char** argv)
{
    std::map<unsigned, std::pair<dtNavMesh*, dtNavMeshQuery*>> meshes;
    unsigned map, b[6], straight;
    while (std::scanf("%u %x %x %x %x %x %x %u", &map, &b[0], &b[1], &b[2], &b[3], &b[4], &b[5], &straight) == 8)
    {
        auto it = meshes.find(map);
        if (it == meshes.end())
        {
            dtNavMesh* mesh = loadMesh(argv[1], map);
            dtNavMeshQuery* q = dtAllocNavMeshQuery();
            q->init(mesh, 2048);
            it = meshes.emplace(map, std::make_pair(mesh, q)).first;
        }
        MMAP::g_katQuery = it->second.second;
        Creature unit;
        unit.mapId = map;
        unit.x = F(b[0]);
        unit.y = F(b[1]);
        unit.z = F(b[2]);
        PathInfo path(&unit);
        path.setUseStrightPath(straight != 0);
        path.calculate(F(b[3]), F(b[4]), F(b[5]), false);
        Movement::PointsArray const& pts = path.getPath();
        std::printf("%u %zu", unsigned(path.getPathType()), pts.size());
        for (auto const& p : pts)
            std::printf(" %08x %08x %08x", B(p.x), B(p.y), B(p.z));
        G3D::Vector3 e = path.getActualEndPosition();
        std::printf(" %08x %08x %08x\n", B(e.x), B(e.y), B(e.z));
    }
    return 0;
}
