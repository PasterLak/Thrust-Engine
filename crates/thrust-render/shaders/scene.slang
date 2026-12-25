#ifndef THRUST_SCENE
#define THRUST_SCENE
#include "terrain.slang"
#include "studio.slang"
#include "layers.slang"

static const uint MASK_ALL = 7;
static const uint MASK_ROOMS = 8;
static const uint MASK_VEILS = 16;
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
    if (STUDIO && has(material.flags, FLAG_SIEVE)) return passesSieve(frame, material, uv, front, direction);
    if (has(material.flags, FLAG_DRIP)) return dripVisible(frame, uv);
    if (STUDIO && !shadow) {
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
    query.TraceRayInline(scene, RAY_FLAG_NONE, mask, ray);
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
    surface.position = origin + direction * hit.distance;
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
    surface.occlusion = 1.0;

    if (has(flags, FLAG_PAINTED)) {
        float coated = applyPaint(frame, hit, triangle, weights, material, detailed, surface);
        dustSnow(frame, material.verge, has(flags, FLAG_FOLIAGE) ? 0.0 : coated, surface);
        if (has(flags, FLAG_GILDED)) {
            surface.emission = surface.albedo * (material.emissive / max(frame->exposure[0] * frame->brightness, 1e-6));
        }
        return surface;
    }
    if (has(flags, FLAG_LAYERED)) {
        LayerWeights shares = {};
        shares.add(triangle.a.uv, weights.x);
        shares.add(triangle.b.uv, weights.y);
        shares.add(triangle.c.uv, weights.z);
        float width = hit.distance * spread;
        setFootprint(frame, direction, surface.normal, width, detailed);
        shadeLayers(frame, material, shares, surface, width / max(abs(dot(surface.normal, direction)), 0.15), hit.distance, detailed);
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
    if (has(flags, FLAG_TERRAIN)) {
        shadeTerrain(frame, record.material, surface, cone / facing, detailed, direction);
        applySnow(frame, surface, cone / facing, detailed);
        if (detailed) applyTracks(frame, surface, cone);
        if (frame->wetness > 0.0) applyRain(frame, surface);
        return surface;
    }
    if (has(flags, FLAG_SEA)) {
        shadeSea(frame, record.material, surface, rawUv.x, cone / facing, direction);
        if (!detailed) surface.albedo = lerp(surface.albedo, float3(0.7), surface.foam);
        return surface;
    }

    if ((FEATURES & FEATURE_TEXTURED) == 0) return surface;

    float3 alongU;
    float3 alongV;
    float determinant;
    bool mapped = true;
    if (has(flags, FLAG_BLENDED)) {
        uv = surface.position.zx * material.uvScale;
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
    float lod = 10.0 + 0.5 * log2(max(abs(determinant), 1e-14) / area) + log2(max(cone / facing, 1e-7));
    lod = clamp(lod + (detailed ? -0.5 : 1.5), 0.0, 9.0);
    if (detailed && (frame->features & USE_RELIEF) != 0 && mapped && has(flags, FLAG_RELIEF) && material.height != NO_TEXTURE && hit.distance < 16.0) {
        float fade = smoothstep(16.0, 9.0, hit.distance);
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
        surface.albedo *= (wide ? sampleStretched(material.albedo, uv, along, across) : sampleMap(material.albedo, uv, lod)).rgb;
    }
    if (material.arm != NO_TEXTURE) {
        float3 arm = (wide ? sampleStretched(material.arm, uv, along, across) : sampleMap(material.arm, uv, lod)).rgb;
        surface.occlusion = arm.x;
        surface.roughness = clamp(arm.y * material.roughness, 0.04, 1.0);
        surface.metal = arm.z * material.metal;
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
        float3 tint = meadowTint(surface.position.xz);
        float dry = smoothstep(0.78, 1.0, rawUv.x);
        float3 blade = lerp(tint * float3(0.85, 1.0, 0.75), float3(0.2, 0.155, 0.07), dry * 0.8);
        blade = lerp(blade, blade * float3(1.35, 1.2, 0.8), rawUv.y * rawUv.y * 0.7);
        surface.albedo = blade * lerp(0.35, 1.2, rawUv.y) * lerp(0.65, 1.3, frac(rawUv.x * 7.0));
        surface.shading = normalize(lerp(smooth, float3(0.0, 1.0, 0.0), 0.6));
        surface.roughness = 0.62;
        surface.occlusion = lerp(0.12, 1.0, rawUv.y);
    }
    if (has(flags, FLAG_NEEDLES)) {
        float seed = hash21(hit.toWorld._m03_m23);
        surface.albedo *= lerp(0.7, 1.3, seed) * lerp(0.55, 1.35, rawUv.y);
        surface.occlusion = lerp(0.35, 1.0, rawUv.x);
    }
    if (has(flags, FLAG_TINTED)) {
        uint seed = uint(hit.toWorld[0][3] * 13.0) ^ (uint(hit.toWorld[2][3] * 29.0) << 3);
        surface.albedo *= lerp(0.8, 1.2, float(seed & 15) / 15.0);
    }
    if (has(flags, FLAG_WEATHERED | FLAG_PAINT)) applyWear(frame, surface, material.color, hit.toWorld[1][3]);
    if (has(flags, FLAG_MOSS)) applyMoss(frame, surface);
    if (has(flags, FLAG_TARMAC)) wearTarmac(frame, record.material, surface, cone / facing, detailed);
    if (has(flags, FLAG_BLENDED)) blendVerge(frame, material, surface, detailed && rawUv.x > material.verge - 0.9 ? groundNormal(frame, material.base, surface) : smooth, rawUv.x, cone / facing, detailed, direction);
    if (has(flags, FLAG_BIRCH)) birchBark(surface, hit.local);
    bool wintry = frame->snow > 0.0;
    float puddled = has(flags, FLAG_WET) ? (material.height != NO_TEXTURE ? sampleMap(material.height, uv, lod).r : 0.5) : 0.0;
    if (wintry && has(flags, FLAG_WET)) applyWater(frame, surface, puddled, rawUv);
    if (has(flags, FLAG_BLENDED) && material.verge > 0.0) surface.ruts = smoothstep(0.45, 0.15, abs(rawUv.x + 1.15));
    applySnow(frame, surface, cone / facing, detailed);
    if (detailed) applyTracks(frame, surface, cone);
    if (frame->wetness > 0.0 && !has(flags, FLAG_LAMP | FLAG_DRIP)) applyRain(frame, surface);
    if (!STUDIO && surface.position.y < 0.45 && !has(flags, FLAG_LAMP)) {
        float soaked = smoothstep(0.4, 0.1, surface.position.y + (valueNoise(surface.position.xz * 3.0 + surface.position.y) - 0.5) * 0.18) * smoothstep(-0.5, -0.1, surface.position.y);
        surface.albedo *= lerp(1.0, 0.45, soaked);
        surface.roughness = lerp(surface.roughness, 0.3, soaked);
    }
    if (!wintry && has(flags, FLAG_WET)) applyWater(frame, surface, puddled, rawUv);
    if (STUDIO && has(flags, FLAG_PORTAL)) {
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
    return surface;
}

#include "window.slang"

Surface resolveSurface(Frame* frame, Hit hit, float3 origin, float3 direction, float spread, bool detailed) {
    Surface surface = resolveMaterial(frame, hit, origin, direction, spread, detailed);
    if (has(surface.flags, FLAG_WINDOW)) glimpseRoom(frame, surface, paneAt(frame, hit));
    return surface;
}

static const float3 SHALLOW_FLOOR = float3(0.4, 0.26, 0.18);
static const float3 WATER_LOSS = float3(0.5, 0.15, 0.18);

static const float LEAN_BED = 0.15;

void lookBelow(Frame* frame, inout Surface surface, float3 direction, float spread) {
    if (surface.depth < 7.0 && mirrorsScene(frame)) {
        float3 bent = refract(direction, surface.shading, 0.75);
        const float BACK = 0.06;
        float3 origin = surface.position - bent * BACK;
        Hit hit = traceClosest(frame, origin, bent, 16.0, MASK_CASTERS, spread);
        if (hit.valid && bent.y < 0.0) {
            float path = max(hit.distance - BACK, 0.0);
            bool detailed = (frame->features & USE_LEAN) == 0 || spread * length(surface.position - frame->eye) < LEAN_BED;
    Surface below = resolveMaterial(frame, hit, origin, bent, spread * 2.0, detailed);
            float depth = max(-below.position.y, 0.0);
            float3 bed = below.albedo * (0.4 + 0.75 * saturate(below.shading.y)) * lerp(0.5, 1.0, below.occlusion);
            if (has(below.flags, FLAG_TERRAIN)) {
                float algae = smoothstep(0.45, 0.68, fbm(below.position.xz * 0.55 + 12.0, 4)) * smoothstep(0.15, 0.9, depth);
                bed = lerp(bed * 1.9, float3(0.035, 0.05, 0.012), algae * 0.75);
            }
            if (has(below.flags, FLAG_SHEER)) {
                float further = max(surface.depth - depth, 0.0) * 2.0;
                float3 floor = SHALLOW_FLOOR * exp(-WATER_LOSS * further) + surface.body * seaBody(surface.depth, exp(-further * 0.3));
                bed = lerp(floor, bed, float(frame->instances[hit.instance].tint >> 24) / 255.0);
            }
            surface.albedo = throughWater(frame, bed, surface.body, below.position.xz, depth, path);
            surface.foam = max(surface.foam, seaFoam(frame, surface.position.xz, depth, spread * length(surface.position - frame->eye)));
            surface.albedo = lerp(surface.albedo, float3(0.7, 0.73, 0.74), surface.foam);
            float merge = 1.0 - smoothstep(0.015, 0.3, path + (valueNoise(surface.position.xz * 5.0) - 0.5) * 0.08);
            if (merge > 0.0) {
                surface.albedo = lerp(surface.albedo, below.albedo, merge);
                surface.roughness = lerp(surface.roughness, below.roughness, merge);
                surface.shading = normalize(lerp(surface.shading, below.shading, merge));
                surface.occlusion = lerp(1.0, below.occlusion, merge);
                surface.water = merge < 0.5;
            }
            return;
        }
    }
    surface.albedo = lerp(surface.albedo, float3(0.7, 0.73, 0.74), surface.foam);
}

float3 lampIrradiance(Frame* frame, uint index, float3 position, float3 normal, bool foliage, out float3 direction, out float distance) {
    Light light = frame->lights[index];
    float3 toLight = light.position - position;
    float squared = max(dot(toLight, toLight), 0.05);
    distance = sqrt(squared);
    direction = toLight / distance;
    float ratio = squared / (light.radius * light.radius);
    float window = saturate(1.0 - ratio * ratio);
    float facing = dot(normal, direction);
    facing = foliage ? 0.35 + 0.65 * abs(facing) : saturate(facing);
    return light.color * (frame->night * facing * window * window / (squared + 0.3));
}

float3 allLamps(Frame* frame, float3 position, float3 normal) {
    float3 sum = float3(0.0);
    if (frame->night <= 0.0) return sum;
    for (uint i = 0; i < frame->lightCount; i++) {
        float3 direction;
        float distance;
        sum += lampIrradiance(frame, i, position, normal, false, direction, distance);
    }
    return sum;
}

float3 cachedIndirect(Frame* frame, Surface surface, out bool known) {
    known = false;
    if ((frame->features & USE_DIRECT) != 0) return skyAmbient(frame, surface.normal) * (DIRECT_AMBIENT + frame->fill);
    float3 fallback = skyAmbient(frame, surface.normal) * 0.4;
    if (frame->reset != 0) return fallback;
    float2 uv = projectPrevious(frame, surface.position);
    if (any(uv <= 0.0) || any(uv >= 1.0)) return fallback;
    uint2 pixel = uint2(uv * float2(frame->previousSize));
    float expected = length(surface.position - frame->previousEye);
    float stored = textures[frame->previousDepth][pixel].r;
    if (abs(stored - expected) > expected * 0.03 + 0.05) return fallback;
    known = true;
    return textures[frame->lightHistory][pixel].rgb;
}

float3 shadeSecondary(Frame* frame, Surface surface, float3 indirect) {
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    float facing = dot(surface.shading, frame->lightDirection);
    bool foliage = has(surface.flags, FLAG_LEAFY);
    if (foliage) facing = 0.3 + 0.5 * abs(facing);
    float3 light = float3(0.0);
    if (facing > 0.0) light += frame->lightColor * facing * traceVisibility(frame, origin, frame->lightDirection, 300.0) * cloudShadow(frame, surface.position);
    light += indirect;
    float3 reflected = surface.metal > 0.5 ? float3(0.6) * surface.albedo : surface.albedo;
    return reflected * light + surface.emission;
}

#endif
