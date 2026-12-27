#define FINE_PATHS
#include "brushed.slang"
#include "hair_lamps.slang"
#include "lens_common.slang"
#include "panes.slang"
#include "lights.slang"
#include "glass_common.slang"
#include "volumes.slang"
#include "fogging.slang"
#include "skin_light.slang"
#include "skin_detail.slang"
#include "sweat.slang"
#include "eye.slang"

float3 lobeScale(float3 f0, float roughness, float facing) {
    float4 r = roughness * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

float3 roughNormal(float3 normal, float roughness, float2 u) {
    float a = roughness * roughness;
    float cosine = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
    float3 t, b;
    basis(normal, t, b);
    return normalize(t * (sine * cos(2.0 * PI * u.y)) + b * (sine * sin(2.0 * PI * u.y)) + normal * cosine);
}

float3 sunLight(Frame* frame, Surface surface, float3 direction, float away, bool foliage, float3 f0, inout Random random, float gloss = 1.0, Grooves grooves = {}) {
    float3 key = frame->lightDirection;
    bool below = dot(surface.normal, key) <= 0.0;
    if (below && !foliage) return float3(0.0);
    float3 origin = foliage ? leafOrigin(surface.position, surface.normal, surface.shading, key, away) : offsetOrigin(surface.position, surface.normal, away);
    float3 aim = coneDirection(key, frame->lightAngle, random.next2());
    float visible = sunVisibility(frame, origin, aim, 900.0, random);
    if (visible <= 0.0) return float3(0.0);
    visible *= particleShade(frame, origin, aim, 900.0);
    visible *= cloudShadow(frame, surface.position) * volumeShadow(frame, surface.position, key, random.next());
    float facing = dot(surface.shading, key);
    float3 base = surface.albedo * (1.0 - surface.metal);
    if (grooves.strength > HAIR_LAYER) return frame->lightColor * visible * hairLight(grooves.along, surface.shading, -direction, key, surface.albedo, surface.roughness);
    if (foliage) {
        float toward = pow(saturate(dot(direction, key)), 5.0);
        float3 tint = saturate(surface.albedo * float3(1.55, 1.7, 0.7) + surface.albedo.g * float3(0.12, 0.1, 0.0));
        float3 through = tint * (saturate(0.35 - facing * 0.65) * (0.35 + 1.5 * toward));
        return frame->lightColor * visible * (base * saturate(facing * 0.8 + 0.2) + through);
    }
    float3 view = -direction;
    float3 h = normalize(view + key);
    float a = max(surface.roughness * surface.roughness, 0.003);
    float nh = saturate(dot(surface.shading, h));
    float d = nh * nh * (a * a - 1.0) + 1.0;
    float nl = saturate(facing);
    float nv = max(dot(surface.shading, view), 1e-3);
    float shape = min(a * a / max(d * d, 1e-9) * 0.25 / max(lerp(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3) * nl, 60.0);
    if (grooves.strength > 0.0) shape = groovedShine(grooves, surface.shading, view, key, surface.roughness);
    float3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, h)), 5.0);
    float3 sparks = surface.snow > 0.5 ? snowGlitter(frame, surface.position, surface.shading, view, seenFrom(frame, frame->eye, surface.position) * pixelCone(frame, seenFrom(frame, frame->eye, surface.position), frame->outputSize.y)) : float3(0.0);
    return frame->lightColor * visible * (base * nl + shape * fresnel * gloss + sparks);
}

float3 layerSun(Frame* frame, Surface surface, float3 direction, float away, float coat, float3 fuzz, inout Random random) {
    float3 key = frame->lightDirection;
    if (dot(surface.normal, key) <= 0.0) return float3(0.0);
    float3 origin = offsetOrigin(surface.position, surface.normal, away);
    float visible = sunVisibility(frame, origin, coneDirection(key, frame->lightAngle, random.next2()), 900.0, random) * cloudShadow(frame, surface.position);
    if (visible > 0.0) visible *= volumeShadow(frame, surface.position, key, random.next());
    float3 soft = fuzz * (saturate(dot(surface.shading, key)) * sheenShape(surface.shading, -direction, key));
    return frame->lightColor * visible * (coat * coatShine(surface.shading, -direction, key) + soft);
}

void gatherAlike(Frame* frame, Hit hit) {
#ifdef SORTED
    static const uint BITS = 8;
    uint kind = hit.valid ? 1 + frame->geometries[hit.geometry].material % 255 : 0;
    ReorderThread(kind, BITS);
#endif
}

float2 evenPoint(uint index, float2 seed) {
    return frac(seed + float2(uint2(index * 3242174889u, index * 2447445414u)) / 4294967296.0);
}

float3 follow(Frame* frame, float3 eye, float3 direction, float2 uv, float spread, float2 seed, inout Random random) {
    float3 origin = eye;
    float3 sum = float3(0.0);
    float3 kept = float3(1.0);
    float limit = frame->paths.brightest / max(frame->exposure[0], 1e-3);
    bool mirrored = true;
    float distance = FOG_FAR;
    float nearest = -1.0;
    float3 first = direction;
    int crossings = 0;
    float away = 1.0;
    for (int bounce = 0; bounce < int(frame->paths.bounces); bounce++) {
        Hit hit = traceClosest(frame, origin, direction, FAR, bounce == 0 ? visibleMask(frame) : MASK_ALL & ~4u, spread);
        gatherAlike(frame, hit);
        if (crossings < int(frame->paths.panes) && isGlass(frame, hit)) {
            Drifting before = particlesAlong(frame, origin, direction, hit.distance, mirrored);
            sum += kept * before.light;
            kept *= before.open;
            if (bounce == 0 && crossings == 0) nearest = hit.distance;
            crossings++;
            Crossing crossing = crossingAt(frame, hit, origin, direction);
            float3 facet = glassFacet(crossing, direction, random.next2());
            if (random.next() < glassMirror(crossing, direction, facet)) {
                direction = mirrorAt(crossing, direction, facet, origin);
            } else {
                direction = passAt(crossing, direction, facet, origin);
                kept *= crossing.tint;
            }
            bounce--;
            continue;
        }
        Drifting drifting = particlesAlong(frame, origin, direction, hit.valid ? hit.distance : 500.0, mirrored);
        float3 drifted = kept * drifting.light;
        if (bounce > 0) drifted *= min(1.0, limit / max(luminance(drifted), 1e-6));
        sum += drifted;
        kept *= drifting.open;
        if (hit.valid) away = max(away, hit.distance);
        float3 found = float3(0.0);
        Surface surface = {};
        if (!hit.valid) {
            found = mirrored ? celestial(frame, direction, bounce == 0) : skyRadiance(frame, direction, 3.0);
        } else {
            bool bed;
            bool detailed = bounce < int(frame->paths.detailedBounces);
            surface = resolveLayers(frame, hit, origin, direction, spread, detailed, bed);
            if (!bed && frame->decalNodeCount > 0) applyDecals(frame, hit.instance, surface, hit.distance * spread, detailed);
            if (has(surface.flags, FLAG_WINDOW)) {
                Pane pane = paneAt(frame, hit);
                if (pane.count > 0 && bounce < int(frame->paths.roomBounces)) {
                    shadeWindow(frame, surface, pane, direction, hit.distance, spread);
                } else {
                    glimpseRoom(frame, surface, pane);
                }
                surface.albedo = float3(0.02);
                surface.roughness = 0.04;
            }
            if (mirrored || (surface.flags & (FLAG_LAMP | FLAG_LIGHT)) == 0) found = surface.emission;
        }
        if (bounce == 0) distance = nearest >= 0.0 ? nearest : hit.valid ? hit.distance : FAR;
        bool foliage = has(surface.flags, FLAG_LEAFY);
        float3 f0 = lerp(float3(surface.water ? 0.022 : has(surface.flags, FLAG_SKIN) ? SKIN_MIRROR : 0.04), surface.albedo, surface.metal);
        bool skin = hit.valid && has(surface.flags, FLAG_SKIN) && surface.snow < 0.5 && bounce < 3;
        Material seen = frame->materials[frame->geometries[hit.geometry].material];
        bool eyeball = hit.valid && bounce < 3 && isEye(seen);
        if (skin) f0 *= surface.mirror;
        if (eyeball) {
            applyEye(surface, seen, hit, direction, hit.distance * spread);
            float share = EYE_MIRROR + (1.0 - EYE_MIRROR) * pow(1.0 - saturate(-dot(surface.normal, direction)), 5.0);
            float pick = clamp(share, 0.25, 0.75);
            if (random.next() < pick) {
                kept *= share / pick;
                surface.shading = surface.normal;
                surface.albedo = float3(1.0);
                surface.metal = 1.0;
                f0 = float3(1.0);
                float3 glance = reflect(direction, surface.normal);
                float3 start = offsetOrigin(surface.position, surface.normal, 1.0);
                float3 panels = panelsSeen(frame, surface.position, start, glance, FAR);
                if (any(panels > 0.0)) found += panels * traceVisibility(frame, start, glance, 100.0);
            } else {
                kept *= (1.0 - share) / (1.0 - pick);
                surface.roughness = 1.0;
                f0 = float3(0.0);
            }
        }
        Grooves grooves = {};
        float over = 0.0;
        float fuzzShare = 0.0;
        float3 fuzz = float3(0.0);
        Surface leaving = surface;
        float3 scattered = float3(1.0);
        if (skin) {
            if (bounce == 0) {
                applySkin(frame, surface, hit, hit.distance * spread, true);
                applySweat(frame, surface, hit, hit.distance * spread);
            }
            leaving = surface;
            Material flesh = frame->materials[frame->geometries[hit.geometry].material];
            if (!skinWalk(frame, leaving, flesh.scatter * length(hit.toWorld[0].xyz), random, scattered)) scattered = float3(0.0);
            Surface shell = surface;
            shell.albedo = float3(0.0);
            found += sunLight(frame, shell, direction, away, false, f0, random);
            found += seenGloss(frame, surface, -direction, random) * surface.mirror;
            found += scattered * sunLight(frame, leaving, direction, 1.0, false, float3(0.0), random, 0.0);
            float3 start = offsetOrigin(leaving.position, leaving.normal, 1.0);
            found += scattered * sampleLamps(frame, leaving.position, leaving.shading, false, start, random);
        } else if (hit.valid) {
            Layers layers = {};
            if (has(surface.flags, FLAG_LAYERED) && !isEye(seen)) layers = layersOf(seen);
            if (layers.brushed != 0.0 && layers.coat + layers.sheen <= 0.0) {
                float3 along = isHair(layers) ? strandAt(frame, hit, surface.shading) : groovesAt(frame, hit, surface.shading);
                if (layers.brushed < 0.0) along = cross(surface.shading, along);
                grooves = { along, cross(surface.shading, along), round(abs(layers.brushed) * 7.0) / 7.0 * 0.95 };
                if (isHair(layers)) {
                    grooves.strength = layers.brushed;
                    surface.albedo *= strandTone(frame, hit);
                    foliage = true;
                }
            }
            float facing = saturate(-dot(surface.shading, direction));
            over = coatShare(layers.coat, facing);
            fuzz = sheenTint(layers.sheen, surface.albedo);
            fuzzShare = sheenShare(facing) * max(fuzz.r, max(fuzz.g, fuzz.b));
            found += sunLight(frame, surface, direction, away, foliage, f0, random, 1.0, grooves) * ((1.0 - over) * (1.0 - fuzzShare));
            if (layers.coat + layers.sheen > 0.0) found += layerSun(frame, surface, direction, away, layers.coat, fuzz, random);
            float3 start = offsetOrigin(surface.position, surface.normal, away);
            found += surface.albedo * ((1.0 - surface.metal) * (1.0 - over) * (1.0 - fuzzShare)) * sampleLamps(frame, surface.position, surface.shading, foliage, start, random);
            if (grooves.strength > HAIR_LAYER && lampsLit(frame)) found += seenHairGloss(frame, surface, grooves.along, -direction, start, random);
        }
        found *= kept;
        if (bounce > 0) found *= min(1.0, limit / max(luminance(found), 1e-6));
        sum += found;
        if (!hit.valid) break;

        float3 scale = lobeScale(f0, surface.roughness, saturate(-dot(surface.shading, direction)));
        float3 base = surface.albedo * (1.0 - surface.metal);
        float chance = foliage ? 0.0 : clamp(luminance(scale) / max(luminance(scale) + luminance(base), 1e-4), 0.08, 0.95);
        float side = 1.0;
        float upper = over > 0.0 ? clamp(over / (over + luminance(scale) + luminance(base)), 0.1, 0.9) : 0.0;
        bool onCoat = upper > 0.0 && random.next() < upper;
        if (upper > 0.0) kept *= onCoat ? over / upper : (1.0 - over) / (1.0 - upper);
        mirrored = onCoat || random.next() < chance;
        if (onCoat) {
            direction = reflect(direction, roughNormal(surface.shading, COAT_ROUGHNESS, random.next2()));
            if (dot(direction, surface.normal) < 0.01) direction = normalize(direction + surface.normal * (0.01 - dot(direction, surface.normal)));
        } else if (mirrored) {
            float3 facet = surface.roughness > 0.03 ? roughNormal(surface.shading, surface.roughness, random.next2()) : surface.shading;
            if (grooves.strength > 0.0) facet = groovedNormal(grooves, surface.shading, surface.roughness, random.next2());
            direction = reflect(direction, facet);
            kept *= scale / chance;
            if (dot(direction, surface.normal) < 0.01) direction = normalize(direction + surface.normal * (0.01 - dot(direction, surface.normal)));
            mirrored = surface.roughness < 0.35;
        } else {
            if (foliage && random.next() < 0.35) side = -1.0;
            float2 u = random.next2();
            if (bounce == 0) u = evenPoint(frame->paths.firstSample + push.source, seed);
            if (skin) surface = leaving;
            float3 view = -direction;
            direction = cosineDirection(surface.shading * side, u);
            if (dot(direction, surface.normal) * side <= 0.0) direction = reflect(direction, surface.normal);
            if (fuzzShare > 0.0) base = base * (1.0 - fuzzShare) + fuzz * sheenShape(surface.shading, view, direction);
            kept *= (skin ? scattered : base) / (1.0 - chance);
            spread = frame->paths.spread;
        }
        origin = offsetOrigin(surface.position, surface.normal * side, away);
        if (bounce >= int(frame->paths.sureBounces)) {
            float alive = clamp(max(kept.r, max(kept.g, kept.b)), 0.05, 0.95);
            if (random.next() > alive) break;
            kept /= alive;
        }
    }
    sum = applyFog(frame, sum, first, distance);
    sum = addVolumes(frame, sum, eye, first, distance, random.next(), frame->volumeCount);
    if ((frame->features & USE_VOLUME) != 0) {
        float4 fog = sampleFog(frame->fogSum, uv, fogSlice(min(distance, FOG_FAR)) - 1.0);
        sum = sum * fog.a + fog.rgb;
    }
    return sum;
}

void tracePixel(uint2 id) {
    Frame* frame = push.frame;
    if (any(id >= frame->outputSize)) return;
    closeUp = frame->paths.fine != 0;
    Random random = Random(id, frame->paths.firstSample + push.source, 23);
    float2 offset = random.next2() + random.next2() - 0.5;
    float2 uv = (float2(id) + offset) / float2(frame->outputSize);
    float3 direction = primaryDirection(frame, uv);
    float3 eye = primaryOrigin(frame, uv);
    if (frame->aperture > 0.0 && frame->parallel == 0) {
        float focused = frame->focus > 0.0 ? 1.0 / frame->focus : frame->exposure[1];
        float3 target = eye + direction / (max(focused, 1e-4) * dot(direction, frame->forward));
        float2 u = random.next2();
        float radius = sqrt(u.x) * frame->aperture * WIDEST_BLUR * LENS_POWER * 2.0 * frame->tanY;
        eye += (frame->right * cos(2.0 * PI * u.y) + frame->up * sin(2.0 * PI * u.y)) * radius;
        direction = normalize(target - eye);
    }
    float spread = pixelCone(frame, 1.0, frame->outputSize.y);
    if (frame->parallel != 0) spread = 0.0;
    Random fixedNoise = Random(id, 0, 71);
    float3 color = follow(frame, eye, direction, uv, spread, fixedNoise.next2(), random);
    if (any(isnan(color)) || any(isinf(color))) color = float3(0.0);
    uint index = id.y * frame->outputSize.x + id.x;
    float bright = luminance(color);
    float4 found = float4(color, bright * bright);
    frame->accumulated[index] = push.source > 1 ? frame->accumulated[index] + found : found;
}

#ifdef LAUNCHED
[shader("raygeneration")]
void main() {
    tracePixel(DispatchRaysIndex().xy);
}
#else
[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    tracePixel(id.xy);
}
#endif
