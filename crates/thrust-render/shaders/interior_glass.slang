#ifndef THRUST_INTERIOR_GLASS
#define THRUST_INTERIOR_GLASS
#include "interior_pixel.slang"
#include "lights.slang"
#include "reflectance.slang"

static const uint MASK_PANES = 2 | MASK_HELD;
static const int MOST_LAYERS = 4;

struct LampLight {
    float3 diffuse;
    float3 gloss;
};

LampLight lampsAt(Frame* frame, float3 position, float3 normal, float3 shading, float3 view, float3 f0, float roughness) {
    LampLight sum = {};
    float3 origin = offsetOrigin(position, normal, 1.0);
    uint node = 0;
    for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, i, position, shading, false, direction, distance);
        if (luminance(value) <= 1e-4) continue;
        value *= traceVisibility(frame, origin, direction, max(distance - frame->lights[i].clearance, 0.0));
        sum.diffuse += value;
        if (roughness < 1.0) sum.gloss += keySpecular(shading, view, direction, f0, roughness) * value / max(dot(shading, direction), 0.05);
    }
    return sum;
}

float3 mirroredRoom(Frame* frame, uint2 pixel, float3 origin, float3 mirror, float spread, inout float reached) {
    Hit hit = traceClosest(frame, origin, mirror, 500.0, visibleMask(frame), spread);
    Drifting drifting = particlesAlong(frame, origin, mirror, hit.valid ? hit.distance : 500.0, true);
    if (!hit.valid) return celestial(frame, mirror, false) * drifting.open + drifting.light;
    reached = hit.distance;
    Surface surface = resolveSurface(frame, hit, origin, mirror, spread, true);
    bool known;
    float3 found = cachedIndirect(frame, surface, known);
    if (!known) found = frame->studioAmbient + lampsAt(frame, surface.position, surface.normal, surface.shading, -mirror, float3(0.0), 1.0).diffuse;
    return (surface.albedo * found + surface.emission) * drifting.open + drifting.light;
}

float3 mirroredRoom(Frame* frame, uint2 pixel, float3 origin, float3 mirror, float spread) {
    float reached;
    return mirroredRoom(frame, pixel, origin, mirror, spread, reached);
}

float4 rainOnPane(Frame* frame, float2 p) {
    float2 slope = float2(0.0);
    float cover = 0.0;
    float2 lane = float2(p.x / 0.055, 0.0);
    float column = floor(lane.x);
    float seed = hash21(float2(column, 9.0));
    if (seed < 0.6) {
        float clock = frame->time * (0.035 + seed * 0.05) + seed * 13.0;
        float turn = floor(clock);
        float age = clock - turn;
        float fall = age + 0.05 * sin(age * 40.0 + seed * 20.0);
        float top = 2.6 - fall * 2.6;
        float path = (hash21(float2(column, turn)) - 0.5) * 0.5 + 0.12 * sin(p.y * 17.0 + seed * 30.0) + 0.06 * sin(p.y * 41.0);
        float2 away = float2((lane.x - column - 0.5 - path) * 0.055, p.y - top);
        float width = away.y < 0.0 ? 0.0036 : 0.0036 * exp(-away.y * 1.5);
        float drop = 1.0 - length(float2(away.x / 0.0042, away.y / 0.0062));
        float trail = away.y > 0.0 && away.y < 0.9 ? (1.0 - abs(away.x) / width) * smoothstep(0.9, 0.2, away.y) : 0.0;
        if (drop > 0.0) {
            slope = float2(away.x / 0.0042, away.y / 0.0062);
            cover = smoothstep(0.0, 0.3, drop);
        } else if (trail > 0.0) {
            slope = float2(away.x / width * 0.55, 0.0);
            cover = smoothstep(0.0, 0.5, trail) * 0.7;
        }
    }
    for (int layer = 0; layer < 2 && cover <= 0.0; layer++) {
        float size = layer == 0 ? 0.017 : 0.0075;
        float2 cell = floor(p / size);
        float grain = hash21(cell + float(layer) * 31.0);
        if (grain > (layer == 0 ? 0.42 : 0.55)) continue;
        float2 center = (cell + 0.5 + (float2(hash21(cell + 2.3), hash21(cell + 6.9)) - 0.5) * 0.5) * size;
        float radius = size * lerp(0.1, 0.27, hash21(cell + 14.2));
        float2 away = (p - center) / radius;
        away.y *= away.y > 0.0 ? 0.8 : 1.1;
        float inside = 1.0 - length(away);
        if (inside <= 0.0) continue;
        slope = away;
        cover = smoothstep(0.0, 0.35, inside);
    }
    return float4(slope, cover, 0.0);
}

float3 throughGlass(Frame* frame, uint2 pixel, float3 direction, float distance, float3 around, float3 behind) {
    float spread = pixelCone(frame, FAR, frame->size.y);
    float3 passed = float3(1.0);
    float3 added = float3(0.0);
    float start = 0.0;
    for (int pane = 0; pane < MOST_LAYERS; pane++) {
        float3 origin = frame->eye + direction * start;
        seekingPane = true;
        Hit hit = traceClosest(frame, origin, direction, distance * 0.9995 - start, MASK_PANES, spread);
        seekingPane = false;
        if (!hit.valid) break;
        Surface surface = resolveSurface(frame, hit, origin, direction, spread, true);
        Material material = frame->materials[frame->geometries[hit.geometry].material];
        if (finished(material.finish, FINISH_WEB)) {
            float cover = webCover(surface.body.xy, surface.body.z);
            if (cover > 0.004) {
                float3 side = dot(surface.normal, direction) > 0.0 ? -surface.normal : surface.normal;
                float3 lit = lampsAt(frame, surface.position, side, side, -direction, float3(0.04), 1.0).diffuse;
                added += passed * surface.albedo * (lit + max(around, frame->studioAmbient) * 2.4) * cover;
                passed *= 1.0 - cover;
            }
            start += hit.distance + 0.0004;
            continue;
        }
        float vessel = material.coat;
        if (vessel < 0.5) {
            float2 p = float2(dot(surface.place.xz, float2(1.0)), surface.place.y) * 5.0;
            float3 wave = float3(valueNoise(p) - 0.5, valueNoise(p + 17.0) - 0.5, valueNoise(p + 41.0) - 0.5);
            surface.shading = normalize(surface.shading + wave * 0.02);
            if (material.sheen > 0.0 && hit.distance + start < 6.0) {
                bool facingX = abs(surface.smooth.x) > abs(surface.smooth.z);
                float along = facingX ? surface.place.z : surface.place.x;
                float4 rain = rainOnPane(frame, float2(along, surface.place.y));
                float cover = rain.z * smoothstep(6.0, 3.0, hit.distance + start) * material.sheen;
                if (cover > 0.0) {
                    float3 side = facingX ? float3(0.0, 0.0, 1.0) : float3(1.0, 0.0, 0.0);
                    float3 lean = side * rain.x + float3(0.0, 1.0, 0.0) * rain.y;
                    float3 bent = normalize(direction - lean * 0.75);
                    float3 past = surface.position + direction * 0.01;
                    float3 shown = mirroredRoom(frame, pixel, past, bent, 0.01);
                    behind = lerp(behind, shown * lerp(1.25, 0.35, smoothstep(0.5, 1.0, length(rain.xy))), cover);
                    surface.shading = normalize(surface.shading + lean * (0.8 * cover));
                }
            }
        }
        float opacity = material.verge;
        float roughness = clamp(surface.roughness, 0.08, 0.3);
        float facing = saturate(dot(surface.shading, -direction));
        float edge = 1.0 - facing;
        float still = lerp(0.14, 0.08, vessel);
        float fresnel = still + (1.0 - still) * pow(edge, 5.0);
        float film = opacity * opacity * lerp(0.3, 0.06, vessel);
        if (vessel > 0.5 && pane == 0) {
            float3 bent = normalize(direction - surface.shading * (edge * edge * 0.55));
            float3 past = surface.position + direction * 0.004;
            behind = lerp(behind, mirroredRoom(frame, pixel, past, bent, spread), smoothstep(0.1, 0.45, edge));
        }
        LampLight light = lampsAt(frame, surface.position, surface.normal, surface.shading, -direction, float3(0.04), roughness);
        float3 seen = surface.albedo * (light.diffuse + frame->studioAmbient) * film + light.gloss;
        if (pane == 0 && (frame->features & USE_REFLECTIONS) != 0) {
            float3 mirror = reflect(direction, surface.shading);
            seen += mirroredRoom(frame, pixel, offsetOrigin(surface.position, surface.normal, hit.distance), mirror, 0.004) * fresnel;
        }
        float3 tint = surface.albedo / max(max(surface.albedo.r, max(surface.albedo.g, surface.albedo.b)), 1e-3);
        added += passed * seen;
        passed *= lerp(float3(1.0), float3(0.35, 0.42, 0.4), vessel * edge * edge * edge);
        passed *= lerp(float3(1.0), tint, opacity) * ((1.0 - fresnel) * (1.0 - film));
        start += hit.distance + 0.0004;
    }
    return behind * passed + added;
}

#endif
