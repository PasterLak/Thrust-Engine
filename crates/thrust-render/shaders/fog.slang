#include "lights.slang"
#include "air.slang"

float fogDensity(Frame* frame, float3 position) {
    float3 p = anchored(position);
    if (INTERIOR) return roomDensity(frame, p);
    if (hasOwnAir(frame)) return frame->studioGlow;
    float2 drift = frame->windHeading * frame->time * (0.3 + frame->wind);
    float patches = valueNoise3(float3((p.x - drift.x) * 0.045, p.y * 0.12, (p.z - drift.y) * 0.045));
    patches = 0.35 + 1.3 * patches * patches;
    float low = exp(-max(p.y, 0.0) / 7.0) * frame->mist * 0.011 * patches;
    float wide = 0.00035 * exp(-max(p.y, 0.0) / 60.0);
    return (low + wide + frame->rain * 0.0035 + frame->snowfall * 0.003) * frame->air;
}

struct GlowChoice {
    float3 value;
    float3 toward;
    float total;
    float weight;
    float clearance;

    [mutating]
    void offer(Frame* frame, float3 position, float3 direction, uint lamp, float share, inout Random random) {
        if (isBeam(frame, lamp)) return;
        Light light = frame->lights[lamp];
        float3 away = light.position - position;
        float squared = dot(away, away);
        float reach = light.radius;
        if (squared > reach * reach) return;
        float window = 1.0 - squared / (reach * reach);
        float mu = dot(direction, away) / sqrt(max(squared, 1e-4));
        float phase = 0.07 + 0.09 * pow(saturate(0.5 + 0.5 * mu), 4.0);
        float3 shown = (light.flags & (LAMP_PANEL | LAMP_SHINING)) == 0 ? lampShine(frame, light, -away / sqrt(max(squared, 1e-4))) : float3(0.0);
        float3 found = shown * (window * window * phase / (squared + 0.5));
        if (INTERIOR) found *= moonShaft(frame, light, away);
        float strength = luminance(found);
        total += strength * share;
        if (random.next() * total < strength * share) {
            value = found;
            toward = away;
            weight = strength;
            clearance = light.clearance;
        }
    }
};

GlowChoice chooseGlow(Frame* frame, float3 position, float3 direction, inout Random random) {
    GlowChoice choice = {};
    uint node = 0;
    uint count = 0;
    uint lamp = nextLamp(frame, position, node);
    while (lamp != NO_LAMP && count < LAMPS_WALKED) {
        choice.offer(frame, position, direction, lamp, 1.0, random);
        lamp = nextLamp(frame, position, node);
        count++;
    }
    if (lamp == NO_LAMP) return choice;
    choice = {};
    LampAsk ask = LampAsk(position, direction, true);
    for (uint i = 0; i < LAMP_DRAWS; i++) {
        float chance;
        uint lamp = drawLamp(frame, ask, (float(i) + random.next()) / float(LAMP_DRAWS), chance);
        if (lamp != NO_LAMP) choice.offer(frame, position, direction, lamp, 1.0 / (chance * float(LAMP_DRAWS)), random);
    }
    return choice;
}

float3 lampGlow(Frame* frame, float3 position, float3 direction, inout Random random) {
    GlowChoice choice = chooseGlow(frame, position, direction, random);
    if (choice.weight <= 1e-6) return float3(0.0);
    float distance = length(choice.toward);
    float clearance = choice.clearance;
    float open = distance > clearance + 0.15 ? traceVisibility(frame, position, choice.toward / distance, distance - clearance - 0.05) : 1.0;
    return choice.value * (open * choice.total / choice.weight);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (STUDIO && (!INTERIOR || frame->interior.haze <= 0.0)) {
        images[frame->fog][id.xy] = float4(0.0);
        return;
    }
    uint2 tile = id.xy / FOG_TILE;
    uint2 cell = id.xy % FOG_TILE;
    uint slice = tile.x + tile.y * FOG_GRID.x;
    Random random = Random(id.xy, frame->index, 5);
    float depth = fogDistance(float(slice) + random.next());
    float2 uv = (float2(cell) + random.next2()) / float2(FOG_TILE);
    float3 direction = primaryDirection(frame, uv);
    float3 position = primaryOrigin(frame, uv) + direction * depth;
    float density = fogDensity(frame, position);
    float3 key = frame->lightDirection;
    float mu = dot(direction, key);
    float g = 0.72;
    float forward = (1.0 - g * g) / pow(1.0 + g * g - 2.0 * g * mu, 1.5);
    float phase = (forward * 0.75 + 0.35) / (4.0 * PI);
    float3 light = float3(0.0);
    if (density > 0.0002 && !INTERIOR) {
#ifdef THRUST_NO_RAYS
        float visible = sunMap(frame, position, key, SUN_AIR_COARSER);
#else
        float visible = traceVisibility(frame, position, key, 300.0);
#endif
        visible *= cloudShadow(frame, position);
        light += frame->lightColor * PI * phase * visible;
    }
    light += hasOwnAir(frame) ? frame->studioSky : skyRadiance(frame, float3(0.0, 1.0, 0.0), 8.0) * 0.55;
    if (lampsLit(frame)) light += lampGlow(frame, position, direction, random);
    float4 result = float4(light * density, density);
    if (frame->reset == 0) {
        float2 centered = (float2(cell) + 0.5) / float2(FOG_TILE);
        float3 middle = primaryOrigin(frame, centered) + primaryDirection(frame, centered) * fogDistance(float(slice) + 0.5);
        float2 old = projectPrevious(frame, middle);
        if (all(old > 0.0) && all(old < 1.0)) {
            float4 history = sampleFog(frame->previousFog, old, fogSlice(seenFrom(frame, frame->previousEye, middle)) - 0.5);
            result = lerp(history, result, 0.07);
        }
    }
    images[frame->fog][id.xy] = result;
}
