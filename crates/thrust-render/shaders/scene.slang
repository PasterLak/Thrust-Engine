#ifndef THRUST_SCENE
#define THRUST_SCENE
#include "terrain.slang"
#include "decals.slang"
#include "studio.slang"
#include "interior.slang"
#include "coating.slang"
#include "ground_layers.slang"

static const uint MASK_ALL = 7;
static const uint MASK_ROOMS = 8;
static const uint MASK_VEILS = 16;
static const uint MASK_HELD = 64;
static const uint MASK_CASTERS = 1;
static const float DIRECT_AMBIENT = 0.8;

struct Hit {
    bool valid;
    float distance;
    uint geometry;
    uint primitive;
    float2 barycentrics;
    float3x4 toWorld;
    uint instance;
    float3 local;
};

struct Triangle {
    Vertex a;
    Vertex b;
    Vertex c;

    __init(GeometryRecord record, uint primitive) {
        a = record.vertices[record.indices[primitive * 3]];
        b = record.vertices[record.indices[primitive * 3 + 1]];
        c = record.vertices[record.indices[primitive * 3 + 2]];
    }
}

static bool holding = false;
static Triangle held;

bool passesCutout(Frame* frame, uint geometry, uint primitive, float2 bary, float footprint, bool front, float3 direction, bool shadow) {
    GeometryRecord record = frame->geometries[geometry];
    Material material = frame->materials[record.material];
    uint3 index = uint3(record.indices[primitive * 3], record.indices[primitive * 3 + 1], record.indices[primitive * 3 + 2]);
    float2 uv = record.vertices[index.x].uv * (1.0 - bary.x - bary.y) + record.vertices[index.y].uv * bary.x +
                record.vertices[index.z].uv * bary.y;
    bool passes;
    if (INTERIOR && passesRoom(frame, material, uv, direction, passes)) return passes;
    if (STUDIO && has(material.flags, FLAG_SIEVE)) return passesSieve(frame, material, uv, front, direction);
    if (has(material.flags, FLAG_DRIP)) return dripVisible(frame, uv);
    if (STUDIO && !INTERIOR && !shadow) {
        Vertex a = record.vertices[index.x];
        Vertex b = record.vertices[index.y];
        Vertex c = record.vertices[index.z];
        float2 uv1 = b.uv - a.uv;
        float2 uv2 = c.uv - a.uv;
        float dense = abs(uv1.x * uv2.y - uv1.y * uv2.x) / max(length(cross(b.position - a.position, c.position - a.position)), 1e-12);
        float level = 9.5 + 0.5 * log2(max(dense, 1e-12)) + log2(max(footprint, 1e-7));
        return sampleMap(material.albedo, uv, clamp(level, 0.0, 5.0)).a > 0.5 - clamp(level, 0.0, 5.0) * 0.04;
    }
    float lod = clamp(log2(footprint * 1600.0), 0.0, 5.0);
    float alpha = sampleMap(material.albedo, uv, lod).a;
    return alpha > 0.4 - lod * 0.04;
}

uint visibleMask(Frame* frame) {
    return frame->rain > 0.05 ? MASK_ALL : MASK_ALL & ~4u;
}

#include "shadows.slang"

#ifdef THRUST_NO_RAYS
Hit traceClosest(Frame* frame, float3 origin, float3 direction, float limit, uint mask, float spread) {
    return {};
}

float3 finishStudio(Frame* frame, float3 color, float3 direction, float distance) {
    return color;
}

float traceVisibility(Frame* frame, float3 origin, float3 direction, float limit, uint mask = MASK_CASTERS) {
    return 1.0;
}

float sunVisibility(Frame* frame, float3 origin, float3 direction, float limit, inout Random random) {
    return sunMap(frame, origin, direction);
}
#else
Hit traceClosest(Frame* frame, float3 origin, float3 direction, float limit, uint mask, float spread) {
    RayDesc ray = { origin, 0.0, direction, limit };
    RayQuery<RAY_FLAG_NONE> query;
    query.TraceRayInline(scene, RAY_FLAG_NONE, mask, ray);
    while (query.Proceed()) {
        uint geometry = query.CandidateInstanceID() + query.CandidateGeometryIndex();
        float footprint = query.CandidateTriangleRayT() * spread;
        if (passesCutout(frame, geometry, query.CandidatePrimitiveIndex(), query.CandidateTriangleBarycentrics(), footprint, query.CandidateTriangleFrontFace(), direction, false)) {
            query.CommitNonOpaqueTriangleHit();
        }
    }
    Hit hit = {};
    hit.valid = query.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
    if (hit.valid) {
        hit.distance = query.CommittedRayT();
        hit.geometry = query.CommittedInstanceID() + query.CommittedGeometryIndex();
        hit.primitive = query.CommittedPrimitiveIndex();
        hit.barycentrics = query.CommittedTriangleBarycentrics();
        hit.toWorld = query.CommittedObjectToWorld3x4();
        hit.instance = query.CommittedInstanceIndex();
        hit.local = query.CommittedObjectRayOrigin() + query.CommittedObjectRayDirection() * hit.distance;
    }
    return hit;
}

float3 addVeils(Frame* frame, float3 color, float3 direction, float distance) {
    RayDesc ray = { frame->eye, 0.0, direction, min(distance, 500.0) };
    RayQuery<RAY_FLAG_CULL_BACK_FACING_TRIANGLES> query;
    query.TraceRayInline(scene, RAY_FLAG_NONE, MASK_VEILS, ray);
    float3 shown = pow(max(color, 0.0), 1.0 / 2.2);
    while (query.Proceed()) {
        uint geometry = query.CandidateInstanceID() + query.CandidateGeometryIndex();
        Material material = frame->materials[frame->geometries[geometry].material];
        float3 from = query.CandidateObjectRayOrigin();
        float3 along = query.CandidateObjectRayDirection();
        float3 nearest = from - along * (dot(from, along) / dot(along, along));
        float cover = 1.0 - min(length(nearest) * 1.7321, 1.0);
        cover *= cover;
        bool hidden = has(material.flags, FLAG_INK) && frame->studioGlow <= 0.0;
        float3 paint = hidden ? float3(0.0) : material.color;
        if (!has(material.flags, FLAG_GLOW)) shown *= 1.0 - cover * material.emissive;
        shown += paint * (cover * material.emissive);
    }
    return pow(shown, 2.2);
}

float3 finishStudio(Frame* frame, float3 color, float3 direction, float distance) {
    return addBeam(frame, addVeils(frame, color, direction, distance), direction, distance);
}

float traceVisibility(Frame* frame, float3 origin, float3 direction, float limit, uint mask = MASK_CASTERS) {
    RayDesc ray = { origin, 0.0, direction, limit };
    RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH> query;
    query.TraceRayInline(scene, INTERIOR ? RAY_FLAG_CULL_BACK_FACING_TRIANGLES : RAY_FLAG_NONE, mask, ray);
    while (query.Proceed()) {
        uint geometry = query.CandidateInstanceID() + query.CandidateGeometryIndex();
        if (passesCutout(frame, geometry, query.CandidatePrimitiveIndex(), query.CandidateTriangleBarycentrics(), 0.002, query.CandidateTriangleFrontFace(), direction, true)) {
            query.CommitNonOpaqueTriangleHit();
        }
    }
    return query.CommittedStatus() == COMMITTED_NOTHING ? 1.0 : 0.0;
}

float sunVisibility(Frame* frame, float3 origin, float3 direction, float limit, inout Random random) {
    static const float LEAF_LETS_THROUGH = 0.32;
    RayDesc ray = { origin, 0.0, direction, limit };
    RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH> query;
    query.TraceRayInline(scene, RAY_FLAG_NONE, MASK_CASTERS, ray);
    while (query.Proceed()) {
        uint geometry = query.CandidateInstanceID() + query.CandidateGeometryIndex();
        if (!passesCutout(frame, geometry, query.CandidatePrimitiveIndex(), query.CandidateTriangleBarycentrics(), 0.002, query.CandidateTriangleFrontFace(), direction, true)) continue;
        bool leaf = has(frame->materials[frame->geometries[geometry].material].flags, FLAG_FOLIAGE);
        if (STUDIO || !leaf || random.next() > LEAF_LETS_THROUGH) query.CommitNonOpaqueTriangleHit();
    }
    return query.CommittedStatus() == COMMITTED_NOTHING ? 1.0 : 0.0;
}

#endif

#include "particle_rays.slang"

float3 offsetOrigin(float3 position, float3 normal, float distance) {
    return position + normal * (0.002 + distance * 0.0002);
}

float3 leafOrigin(float3 position, float3 normal, float3 smooth, float3 key, float distance) {
    static const float CLEARANCE = 0.012;
    float3 facet = dot(normal, key) < 0.0 ? -normal : normal;
    float3 rounded = dot(smooth, key) < 0.0 ? -smooth : smooth;
    return offsetOrigin(position, facet, distance) + (rounded + key) * CLEARANCE;
}

float3 groundNormal(Frame* frame, uint terrain, Surface surface) {
    Hit hit = traceClosest(frame, surface.position - float3(0.0, 0.002, 0.0), float3(0.0, -1.0, 0.0), 0.5, MASK_CASTERS, 0.0);
    if (!hit.valid) return surface.smooth;
    GeometryRecord record = frame->geometries[hit.geometry];
    if (record.material != terrain) return surface.smooth;
    Triangle triangle = Triangle(record, hit.primitive);
    float3 weights = float3(1.0 - hit.barycentrics.x - hit.barycentrics.y, hit.barycentrics);
    float3 normal = decodeVertexNormal(triangle.a.normal) * weights.x + decodeVertexNormal(triangle.b.normal) * weights.y +
                    decodeVertexNormal(triangle.c.normal) * weights.z;
    return normalize(mul(float3x3(hit.toWorld), normal));
}

#include "paint.slang"
#include "ground_look.slang"
#include "own.slang"

Surface resolveMaterial(Frame* frame, Hit hit, float3 origin, float3 direction, float spread, bool detailed) {
    GeometryRecord record = frame->geometries[hit.geometry];
    Material material = frame->materials[record.material];
    Triangle triangle = holding ? held : Triangle(record, hit.primitive);
    holding = false;
    float3 weights = float3(1.0 - hit.barycentrics.x - hit.barycentrics.y, hit.barycentrics);
    float2 rawUv = triangle.a.uv * weights.x + triangle.b.uv * weights.y + triangle.c.uv * weights.z;
    float2 uv = rawUv * material.uvScale;
    float3x3 rotation = float3x3(hit.toWorld);
    float3 edge1 = mul(rotation, triangle.b.position - triangle.a.position);
    float3 edge2 = mul(rotation, triangle.c.position - triangle.a.position);
    float3 crossed = cross(edge1, edge2);
    float area = max(length(crossed), 1e-12);
    uint flags = material.flags;

    Surface surface = {};
    surface.flags = flags;
    surface.finish = material.finish;
    surface.position = origin + direction * hit.distance;
    surface.place = anchored(surface.position);
    surface.normal = crossed / area;
    if (dot(surface.normal, direction) > 0.0) surface.normal = -surface.normal;
    float3 smooth = decodeVertexNormal(triangle.a.normal) * weights.x + decodeVertexNormal(triangle.b.normal) * weights.y +
                    decodeVertexNormal(triangle.c.normal) * weights.z;
    smooth = mul(rotation, smooth);
    smooth = dot(smooth, smooth) > 1e-12 ? normalize(smooth) : surface.normal;
    float3 seen = has(flags, FLAG_FOLIAGE) ? -direction : surface.normal;
    if (dot(smooth, seen) < 0.0) smooth = -smooth;
    surface.shading = smooth;
    surface.smooth = smooth;
    surface.albedo = material.color;
    surface.roughness = material.roughness;
    surface.metal = material.metal;
    surface.mirror = 1.0;
    surface.occlusion = 1.0;

    if (finished(material.finish, FINISH_SOIL)) {
        shadeSoil(frame, triangle, weights, hit.distance, surface);
        dustSnow(frame, material.verge, 0.0, surface);
        return surface;
    }
    if (finished(material.finish, FINISH_PAINTED)) {
        float coated = applyPaint(frame, hit, triangle, weights, material, detailed, surface);
        dustSnow(frame, material.verge, has(flags, FLAG_FOLIAGE) ? 0.0 : coated, surface);
        if (finished(material.finish, FINISH_GILDED)) {
            surface.emission = surface.albedo * (material.emissive / max(frame->exposure[0] * frame->brightness, 1e-6));
        }
        return surface;
    }
    if (finished(material.finish, FINISH_LAYERED)) {
        LayerWeights shares = {};
        shares.add(triangle.a.uv, weights.x);
        shares.add(triangle.b.uv, weights.y);
        shares.add(triangle.c.uv, weights.z);
        float width = hit.distance * spread;
        setFootprint(frame, direction, surface.normal, width, detailed);
        float3 rest = surface.smooth;
        if (has(flags, FLAG_RELIEF)) {
            rest = normalize(mul(rest, rotation));
            surface.place = triangle.a.position * weights.x + triangle.b.position * weights.y + triangle.c.position * weights.z;
        }
        shadeLayers(frame, material, shares, rest, surface, width / max(abs(dot(surface.normal, direction)), 0.15), hit.distance, detailed);
        return surface;
    }
    if (has(flags, FLAG_WINDOW)) return surface;
    if (STUDIO && has(flags, FLAG_PIT)) {
        surface.albedo = float3(pitShade(frame, surface.position));
        surface.emission = surface.albedo * frame->studioGlow;
        return surface;
    }
    float cone = hit.distance * spread;
    float facing = max(abs(dot(surface.normal, direction)), 0.15);
    setFootprint(frame, direction, surface.normal, cone, detailed);
    if (has(flags, FLAG_SEA) && has(flags, FLAG_WET)) {
        float2 first = triangle.b.uv - triangle.a.uv;
        float2 second = triangle.c.uv - triangle.a.uv;
        float turn = first.x * second.y - first.y * second.x;
        float3 side = (edge1 * second.y - edge2 * first.y) / turn;
        float3 along = (edge2 * first.x - edge1 * second.x) / turn;
        shadeStream(frame, surface, rawUv, side, along, cone / facing, direction);
        return surface;
    }
    if (has(flags, FLAG_SEA)) {
        shadeSea(frame, record.material, surface, rawUv.x, cone / facing, direction);
        if (!detailed) surface.albedo = lerp(surface.albedo, float3(0.7), surface.foam);
        return surface;
    }

    bool terrain = has(flags, FLAG_TERRAIN);
    if (!terrain && !finished(FINISH_TEXTURED, FINISH_TEXTURED)) return surface;
    float3 alongU = float3(0.0);
    float3 alongV = float3(0.0);
    float lod = 0.0;
    bool mapped = true;
    float hidden = terrain ? 1.0 : 0.0;
    if (!terrain) {
        float determinant;
        if (has(flags, FLAG_BLENDED)) {
            uv = surface.place.zx * material.uvScale;
            alongU = float3(0.0, 0.0, 1.0 / material.uvScale);
            alongV = float3(1.0 / material.uvScale, 0.0, 0.0);
            determinant = area * material.uvScale * material.uvScale;
        } else {
            float2 uv1 = (triangle.b.uv - triangle.a.uv) * material.uvScale;
            float2 uv2 = (triangle.c.uv - triangle.a.uv) * material.uvScale;
            determinant = uv1.x * uv2.y - uv1.y * uv2.x;
            mapped = abs(determinant) > 1e-14;
            float inverse = mapped ? 1.0 / determinant : 0.0;
            alongU = (edge1 * uv2.y - edge2 * uv1.y) * inverse;
            alongV = (edge2 * uv1.x - edge1 * uv2.x) * inverse;
        }
        lod = 10.0 + 0.5 * log2(max(abs(determinant), 1e-14) / area) + log2(max(cone / facing, 1e-7));
        lod = clamp(lod + (detailed ? (closeUp ? -1.25 : -0.5) : (closeUp ? 0.5 : 1.5)), closeUp ? -4.0 : FINEST, 9.0);
        if (INTERIOR && finished(material.finish, FINISH_FILM)) {
            float2 grid = float2(material.base & 0xffff, material.base >> 16);
            uv = filmUv(frame, material, uv);
            lod = max(lod - 0.5 * log2(grid.x * grid.y), FINEST);
            alongU *= grid.x;
            alongV *= grid.y;
        }
        if (detailed && (frame->features & USE_RELIEF) != 0 && mapped && has(flags, FLAG_RELIEF) && material.height != NO_TEXTURE && hit.distance < (closeUp ? 60.0 : 16.0)) {
            float fade = closeUp ? smoothstep(60.0, 40.0, hit.distance) : smoothstep(16.0, 9.0, hit.distance);
            uv += reliefOffset(frame, material, uv, direction, alongU, alongV, surface.smooth, lod) * fade;
        }

        float2 along = float2(0.0);
        float2 across = float2(0.0);
        bool wide = stretched && mapped;
        if (wide) {
            float3 dualU = cross(alongV, surface.normal);
            float3 dualV = cross(alongU, surface.normal);
            dualU /= dot(dualU, alongU);
            dualV /= dot(dualV, alongV);
            along = float2(dot(dualU, footLong), dot(dualV, footLong)) * 0.7071;
            across = float2(dot(dualU, footWide), dot(dualV, footWide)) * 0.7071;
        }
        if (material.albedo != NO_TEXTURE) {
            float3 texel = (wide ? sampleStretched(material.albedo, uv, along, across) : sampleMap(material.albedo, uv, lod)).rgb;
            surface.albedo *= has(flags, FLAG_SCREEN) ? pow(max(texel, 0.0), 2.2) : texel;
        }
        if (material.arm != NO_TEXTURE) {
            float3 arm = (wide ? sampleStretched(material.arm, uv, along, across) : sampleMap(material.arm, uv, lod)).rgb;
            surface.occlusion = arm.x;
            surface.roughness = clamp(arm.y * material.roughness, 0.04, 1.0);
            surface.metal = arm.z * material.metal;
            if ((flags & FLAG_SKIN) != 0) {
                surface.mirror = arm.z;
                surface.metal = 0.0;
            }
        }
        if (detailed && material.normal != NO_TEXTURE && mapped) {
            float2 xy = (wide ? sampleStretched(material.normal, uv, along, across) : sampleMap(material.normal, uv, lod)).rg * 2.0 - 1.0;
            float3 tangent = alongU - smooth * dot(smooth, alongU);
            if (dot(tangent, tangent) > 1e-20) {
                tangent = normalize(tangent);
                float3 bitangent = cross(smooth, tangent);
                if (dot(bitangent, alongV) < 0.0) bitangent = -bitangent;
                float z = sqrt(saturate(1.0 - dot(xy, xy)));
                float3 bent = normalize(tangent * xy.x - bitangent * xy.y + smooth * z);
                surface.shading = dot(bent, surface.normal) > 0.05 ? bent : smooth;
            }
        }
        if (has(flags, FLAG_GRASS)) {
            float3 tint = material.verge > 0.0 ? aerialColor(frame, material.base, surface.place.xz, 1.0) : meadowTint(frame, surface.place.xz);
            tint = lerp(tint, luminance(tint) * float3(1.12, 1.03, 0.62), 0.3);
            float dry = smoothstep(0.78, 1.0, rawUv.x);
            float3 blade = lerp(tint * float3(0.85, 1.0, 0.75), float3(0.2, 0.155, 0.07), dry * 0.8);
            blade = lerp(blade, blade * float3(1.15, 1.15, 0.9), rawUv.y * rawUv.y * 0.7);
            surface.albedo = blade * lerp(0.35, 1.2, rawUv.y) * lerp(0.65, 1.3, frac(rawUv.x * 7.0));
            surface.shading = normalize(lerp(smooth, float3(0.0, 1.0, 0.0), 0.6));
            surface.roughness = 0.62;
            surface.occlusion = lerp(0.12, 1.0, rawUv.y);
        }
        if (has(flags, FLAG_NEEDLES)) {
            float seed = hash21(rooted(hit.toWorld._m03_m23));
            surface.albedo *= lerp(0.7, 1.3, seed) * lerp(0.55, 1.35, rawUv.y);
            surface.occlusion = lerp(0.35, 1.0, rawUv.x);
        }
        if (has(flags, FLAG_TINTED)) {
            float2 root = rooted(hit.toWorld._m03_m23);
            uint seed = uint(int(root.x * 13.0)) ^ (uint(int(root.y * 29.0)) << 3);
            surface.albedo *= lerp(0.8, 1.2, float(seed & 15) / 15.0);
        }
        if (has(flags, FLAG_TURNS) && frame->autumn > 0.0) {
            float tree = hash21(floor(rooted(hit.toWorld._m03_m23) * 7.0));
            float leaf = material.albedo == NO_TEXTURE ? rawUv.x : valueNoise(surface.place.xz * 23.0 + surface.place.y * 17.0);
            float3 dry = fallenGold(saturate(tree * 0.45 + leaf * 0.4)) * (material.albedo == NO_TEXTURE ? lerp(0.75, 1.25, leaf) : clamp(luminance(surface.albedo) * 9.0, 0.2, 1.4));
            float turn = hash21(float2(tree * 91.7, 3.0));
            float late = saturate(frame->autumn * 2.2 - 1.5 * turn - 0.4 * leaf);
            surface.albedo = lerp(surface.albedo, dry, late);
        }
        if (has(flags, FLAG_WEATHERED | FLAG_PAINT)) applyWear(frame, surface, material.color, hit.toWorld[1][3] - frame->home.y);
        if (has(flags, FLAG_MOSS)) applyMoss(frame, surface);
        if (has(flags, FLAG_TARMAC)) wearTarmac(frame, record.material, surface, cone / facing, detailed);
        if (has(flags, FLAG_BLENDED)) hidden = blendVerge(frame, material, surface, rawUv.x, cone / facing, detailed, direction);
        if (has(flags, FLAG_BIRCH)) birchBark(surface, hit.local);
    }
    if (!terrain) dressMaterial(frame, record.material, rawUv, -direction, hit.distance, surface);
    if (hidden > 0.0) {
        Surface ground = surface;
        if (!terrain) {
            ground.shading = detailed && rawUv.x > material.verge - 0.9 ? groundNormal(frame, material.base, surface) : smooth;
            ground.smooth = ground.shading;
        }
        shadeTerrain(frame, terrain ? record.material : material.base, ground, cone / facing, detailed, direction);
        if (terrain) surface = ground;
        else coverWithGround(surface, ground, hidden);
    }
    bool wintry = !INTERIOR && frame->snow > 0.0;
    float puddled = has(flags, FLAG_WET) ? (material.height != NO_TEXTURE ? sampleMap(material.height, uv, lod).r : 0.5) : 0.0;
    if (has(flags, FLAG_BLENDED) && frame->materials[material.base].verge > 0.0) puddled += (1.0 - frame->wetness) * 1.6;
    if (wintry && has(flags, FLAG_WET)) applyWater(frame, surface, puddled, rawUv);
    if (has(flags, FLAG_BLENDED) && material.verge > 0.0) surface.ruts = wheelRuts(surface.place.xz, rawUv.x);
    if (wintry && has(flags, FLAG_PACKED)) {
        surface.ruts = pressedSnow(surface.place.xz, rawUv);
        surface.albedo = lerp(surface.albedo, float3(0.07, 0.072, 0.078), surface.ruts);
        surface.roughness = lerp(surface.roughness, 0.6, surface.ruts);
    }
    applySnow(frame, surface, cone / facing, detailed);
    if (wintry && detailed && has(flags, FLAG_PACKED)) {
        if (surface.ruts > 0.0 && mapped) pressTread(surface, rawUv, normalize(alongU + 1e-9), normalize(alongV + 1e-9), cone / facing);
    } else if (wintry && detailed && surface.ruts > 0.0 && surface.snow > 0.0) {
        float wall = (wheelRuts(surface.place.xz, rawUv.x + 0.02) - surface.ruts) * (0.045 / 0.02);
        float3 outward = alongU / max(dot(alongU, alongU), 1e-12);
        outward -= smooth * dot(smooth, outward);
        surface.shading = normalize(surface.shading + normalize(outward + 1e-6) * (wall * surface.snow));
    }
    if (detailed && !INTERIOR) applyTracks(frame, surface, cone);
    if (!INTERIOR && frame->wetness > 0.0 && !has(flags, FLAG_LAMP | FLAG_DRIP)) applyRain(frame, surface);
    if (terrain) return surface;
    if (!STUDIO && frame->sea[0] != 0 && surface.place.y < 0.7 && surface.place.y > -0.5 && !has(flags, FLAG_LAMP)) {
        float soaked = smoothstep(0.4, 0.1, surface.place.y + (valueNoise(surface.place.xz * 3.0 + surface.place.y) - 0.5) * 0.18) * smoothstep(-0.5, -0.1, surface.place.y);
        surface.albedo *= lerp(1.0, 0.45, soaked);
        surface.roughness = lerp(surface.roughness, 0.3, soaked);
        float film = swashFilm(frame, surface.place.xz, surface.place.y, 0.42);
        surface.albedo *= lerp(1.0, 0.72, film);
        surface.roughness = lerp(surface.roughness, 0.09, film);
    }
    if (!wintry && has(flags, FLAG_WET)) applyWater(frame, surface, puddled, rawUv);
    if (detailed && isRich(frame)) applyFinish(frame, surface, material, cone / facing);
    if (INTERIOR && finished(material.finish, FINISH_WEB)) surface.body = float3(rawUv, cone / facing);
    if (INTERIOR && finished(material.finish, FINISH_FLAME)) {
        surface.emission = flameColor(flameHeat(frame, rawUv)) * material.emissive;
        surface.albedo = float3(0.0);
    } else if (STUDIO && has(flags, FLAG_PORTAL)) {
        float2 slant = -float2(dot(direction, normalize(alongU)), dot(direction, normalize(alongV)));
        surface.emission = portalColor(frame, material, uv, slant);
        surface.albedo = float3(0.0);
    } else if (STUDIO && has(flags, FLAG_GLOW)) {
        bool hidden = has(flags, FLAG_INK) && frame->studioGlow <= 0.0;
        surface.emission = hidden ? float3(0.0) : surface.albedo * material.emissive;
        surface.albedo = float3(0.0);
    }
    if (has(flags, FLAG_WAX)) {
        float below = max(material.verge - hit.local.y, 0.0);
        float rim = 1.0 - 0.45 * abs(dot(surface.shading, direction));
        surface.emission = lerp(float3(1.0, 0.24, 0.05), float3(1.0, 0.55, 0.22), exp(-below * 45.0)) * (material.emissive * exp(-below * 22.0) * rim * frame->night);
    }
    if (has(flags, FLAG_LAMP)) {
        surface.emission = float3(1.0, 0.68, 0.36) * material.emissive * frame->night;
    }
    if (has(flags, FLAG_LIGHT) || finished(material.finish, FINISH_LIT)) {
        surface.emission = surface.albedo * material.emissive;
        surface.albedo = float3(0.02);
    }
    return surface;
}

#include "window.slang"

void finishSurface(Frame* frame, Hit hit, inout Surface surface, float spread, bool detailed) {
    if (has(surface.flags, FLAG_WINDOW)) glimpseRoom(frame, surface, paneAt(frame, hit));
    if (frame->decalNodeCount > 0 && (detailed || !INTERIOR)) applyDecals(frame, hit.instance, surface, hit.distance * spread, detailed);
}

Surface resolveSurface(Frame* frame, Hit hit, float3 origin, float3 direction, float spread, bool detailed) {
    Surface surface = resolveMaterial(frame, hit, origin, direction, spread, detailed);
    finishSurface(frame, hit, surface, spread, detailed);
    return surface;
}

static const float BELOW_BACK = 0.06;
static const float LEAN_BED = 0.15;
static const float3 SHALLOW_FLOOR = float3(0.4, 0.26, 0.18);
static const float3 WATER_LOSS = float3(0.5, 0.15, 0.18);

void seeBed(Frame* frame, inout Surface surface, Surface below, uint instance, float reach, float spread) {
    float path = max(reach - BELOW_BACK, 0.0);
    bool stream = has(surface.flags, FLAG_SEA) && has(surface.flags, FLAG_WET);
    float depth = max((stream ? surface.place.y : 0.0) - below.place.y, 0.0);
    if (stream && frame->snow > 0.0) {
        float3 stones = float3(0.052, 0.046, 0.038) * (0.45 + 1.1 * valueNoise(below.place.xz * 7.0) * valueNoise(below.place.xz * 19.0 + 5.0) * 2.0);
        below.albedo = lerp(below.albedo, stones, below.snow * smoothstep(0.0, 0.05, depth));
    }
    float3 bed = below.albedo * (0.4 + 0.75 * saturate(below.shading.y)) * lerp(0.5, 1.0, below.occlusion);
    if (!stream && has(below.flags, FLAG_TERRAIN)) {
        float algae = smoothstep(0.45, 0.68, fbm(below.place.xz * 0.55 + 12.0, 4)) * smoothstep(0.15, 0.9, depth);
        bed = lerp(bed * 1.9, float3(0.035, 0.05, 0.012), algae * 0.75);
    }
    if (!stream && finished(below.finish, FINISH_SHEER)) {
        float further = max(surface.depth - depth, 0.0) * 2.0;
        float3 floor = SHALLOW_FLOOR * exp(-WATER_LOSS * further) + surface.body * seaBody(surface.depth, exp(-further * 0.3));
        bed = lerp(floor, bed, float(frame->instances[instance].tint >> 24) / 255.0);
    }
    surface.albedo = stream ? throughStream(frame, bed, below.place.xz, depth, path) : throughWater(frame, bed, surface.body, below.place.xz, depth, path);
    if (!stream) surface.foam = max(surface.foam, seaFoam(frame, surface.place.xz, depth, spread * length(surface.position - frame->eye)));
    surface.albedo = lerp(surface.albedo, float3(0.7, 0.73, 0.74), surface.foam);
    float merge = 1.0 - smoothstep(0.015, stream ? 0.09 : 0.3, path + (valueNoise(surface.place.xz * 5.0) - 0.5) * 0.08);
    if (merge <= 0.0) return;
    surface.albedo = lerp(surface.albedo, below.albedo, merge);
    surface.roughness = lerp(surface.roughness, below.roughness, merge);
    surface.shading = normalize(lerp(surface.shading, below.shading, merge));
    surface.occlusion = lerp(1.0, below.occlusion, merge);
    surface.water = merge < 0.5;
}

Surface resolveLayers(Frame* frame, Hit hit, float3 origin, float3 direction, float spread, bool detailed, out bool bed) {
    bed = false;
    Surface surface = {};
    Hit struck = hit;
    float3 start = origin;
    float3 toward = direction;
    bool near = true;
    [loop]
    for (int layer = 0; layer < 2; layer++) {
        Surface found = resolveMaterial(frame, struck, start, toward, layer == 0 ? spread : spread * 2.0, layer == 0 ? detailed : near);
        if (layer == 1) {
            bed = true;
            seeBed(frame, surface, found, struck.instance, struck.distance, spread);
            return surface;
        }
        surface = found;
        if (!surface.water || !has(surface.flags, FLAG_SEA)) break;
        if (surface.depth < 7.0 && mirrorsScene(frame)) {
            near = (frame->features & USE_LEAN) == 0 || spread * length(surface.position - frame->eye) < LEAN_BED;
            toward = refract(direction, surface.shading, 0.75);
            start = surface.position - toward * BELOW_BACK;
            struck = traceClosest(frame, start, toward, 16.0, MASK_CASTERS, spread);
            if (struck.valid && toward.y < 0.0) continue;
        }
        surface.albedo = lerp(surface.albedo, float3(0.7, 0.73, 0.74), surface.foam);
        break;
    }
    return surface;
}

Surface resolveSeen(Frame* frame, Hit hit, float3 origin, float3 direction, float spread) {
    bool bed;
    Surface surface = resolveLayers(frame, hit, origin, direction, spread, true, bed);
    if (!bed) finishSurface(frame, hit, surface, spread, true);
    return surface;
}

float3 cachedIndirect(Frame* frame, Surface surface, out bool known) {
    known = false;
    if ((frame->features & USE_DIRECT) != 0) return skyAmbient(frame, surface.normal) * (DIRECT_AMBIENT + frame->fill);
    float3 fallback = skyAmbient(frame, surface.normal) * 0.4;
    if (frame->reset != 0) return fallback;
    float2 uv = projectPrevious(frame, surface.position);
    if (any(uv <= 0.0) || any(uv >= 1.0)) return fallback;
    uint2 pixel = uint2(uv * float2(frame->previousSize));
    float expected = seenFrom(frame, frame->previousEye, surface.position);
    float stored = textures[frame->previousDepth][pixel].r;
    if (abs(stored - expected) > expected * 0.03 + 0.05) return fallback;
    known = true;
    return textures[frame->lightHistory][pixel].rgb;
}

float3 secondaryColor(Surface surface) {
    return surface.metal > 0.5 ? float3(0.6) * surface.albedo : surface.albedo;
}

float3 shadeSecondary(Frame* frame, Surface surface, float3 indirect) {
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    float facing = dot(surface.shading, frame->lightDirection);
    bool foliage = has(surface.flags, FLAG_LEAFY);
    if (foliage) facing = 0.3 + 0.5 * abs(facing);
    float3 light = float3(0.0);
    if (facing > 0.0) light += frame->lightColor * facing * traceVisibility(frame, origin, frame->lightDirection, 300.0) * cloudShadow(frame, surface.position);
    light += indirect;
    return secondaryColor(surface) * light + surface.emission;
}

#endif
