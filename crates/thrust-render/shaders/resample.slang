#ifndef THRUST_RESAMPLE
#define THRUST_RESAMPLE
#include "scene.slang"

static const float SKY_REACH = 60000.0;
static const float HISTORY_LIMIT = 14.0;
static const float LAMP_LIMIT = 20.0;
static const int NEIGHBOURS = 3;
static const float SPREAD = 26.0;

uint packHalves(float2 values) {
    return spirv_asm { result:$$uint = OpExtInst glsl450 PackHalf2x16 $values };
}

float2 unpackHalves(uint bits) {
    return spirv_asm { result:$$float2 = OpExtInst glsl450 UnpackHalf2x16 $bits };
}

struct Bounce {
    float3 position;
    float3 normal;
    float3 radiance;
    bool sky;
};

struct Chosen {
    Bounce bounce;
    float weight;
    float count;
    float target;
    uint lamp;
    float lampWeight;
    float lampCount;
    float lampTarget;
    bool lampKnown;
    bool bounceKnown;
};

uint packLight(float3 light) {
    float peak = max(max(light.r, light.g), max(light.b, 1e-7));
    int scale = clamp(int(floor(log2(peak))) + 1, -15, 16);
    uint3 parts = uint3(min(light * exp2(float(9 - scale)), 511.0));
    return parts.r | (parts.g << 9) | (parts.b << 18) | (uint(scale + 15) << 27);
}

float3 unpackLight(uint packed) {
    float scale = exp2(float(int(packed >> 27) - 24));
    return float3(float(packed & 511), float((packed >> 9) & 511), float((packed >> 18) & 511)) * scale;
}

uint packDirection(float3 direction) {
    int2 bits = int2(round(clamp(encodeOct(direction), -1.0, 1.0) * 32767.0));
    return (uint(bits.x) & 0xffff) | (uint(bits.y) << 16);
}

uint packNormal(float3 normal) {
    uint2 bits = uint2(round(saturate(encodeOct(normal) * 0.5 + 0.5) * 255.0));
    return bits.x | (bits.y << 8);
}

float3 unpackNormal(uint packed) {
    return decodeOct(float2(float(packed & 255), float((packed >> 8) & 255)) / 127.5 - 1.0);
}

float bounceTarget(float3 position, float3 shading, Bounce bounce) {
    float3 away = bounce.sky ? bounce.position : normalize(bounce.position - position);
    return luminance(bounce.radiance) * saturate(dot(shading, away)) / PI;
}

Reservoir pack(Chosen chosen, float3 position) {
    Reservoir stored;
    float3 away = chosen.bounce.sky ? chosen.bounce.position : chosen.bounce.position - position;
    float reach = chosen.bounce.sky ? SKY_REACH : length(away);
    stored.direction = packDirection(away / (chosen.bounce.sky ? 1.0 : max(reach, 1e-4)));
    stored.reach = packHalves(float2(min(reach, SKY_REACH), min(chosen.weight, 1000.0)));
    stored.radiance = packLight(chosen.bounce.radiance);
    stored.state = packNormal(chosen.bounce.normal) | (uint(chosen.count) << 16) | (uint(chosen.lampCount) << 24);
    stored.lamp = chosen.lamp;
    stored.lampWeight = chosen.lampWeight;
    return stored;
}

float reshape(Bounce bounce, float3 from, float3 to) {
    if (bounce.sky) return 1.0;
    float3 old = from - bounce.position;
    float3 fresh = to - bounce.position;
    float oldSquared = max(dot(old, old), 1e-4);
    float freshSquared = max(dot(fresh, fresh), 1e-4);
    float oldFacing = saturate(dot(bounce.normal, old / sqrt(oldSquared)));
    float freshFacing = saturate(dot(bounce.normal, fresh / sqrt(freshSquared)));
    float change = freshFacing / max(oldFacing, 0.02) * oldSquared / freshSquared;
    return change > 8.0 || change < 0.125 ? 0.0 : change;
}

void reuse(Frame* frame, uint2 pixel, float distance, float3 position, float3 normal, float3 shading, bool foliage, inout Random random, inout Chosen chosen, inout float total, inout float lampTotal) {
    if (frame->previousReservoirs == 0 || frame->reset != 0) return;
    float turn = random.next() * 2.0 * PI;
    for (int i = 0; i <= NEIGHBOURS; i++) {
        int2 near = int2(pixel);
        if (i > 0) {
            float angle = turn + float(i) * 2.39996;
            near += int2(float2(cos(angle), sin(angle)) * SPREAD * sqrt((float(i) - random.next() * 0.9) / float(NEIGHBOURS)));
            if (any(near < 0) || any(near >= int2(frame->size))) continue;
        }
        float3 source = position;
        float reach = distance;
        if (i > 0) {
            reach = images[frame->depth][near].r;
            if (reach >= FAR) continue;
            source = worldPosition(frame, uint2(near), reach);
            if (abs(dot(source - position, normal)) > distance * 0.006 + 0.02) continue;
            if (dot(decodeOct(images[frame->normals][near].zw), normal) < 0.85) continue;
        }
        float2 uv = pixelUv(frame, uint2(near)) + images[frame->motion][near].rg;
        if (any(uv <= 0.0) || any(uv >= 1.0)) continue;
        uint2 old = min(uint2(uv * float2(frame->previousSize) + (random.next2() - 0.5) * 0.7), frame->previousSize - 1);
        float expected = length(source - frame->previousEye);
        if (abs(images[frame->previousDepth][old].r - expected) > expected * 0.02 + 0.03) continue;
        if (dot(decodeOct(images[frame->previousNormals][old].zw), normal) < 0.75) continue;

        Reservoir stored = frame->previousReservoirs[old.y * frame->previousSize.x + old.x];
        Bounce bounce;
        float3 direction = decodeVertexNormal(stored.direction);
        float length = unpackHalves(stored.reach).x;
        bounce.sky = length >= SKY_REACH * 0.99;
        bounce.position = bounce.sky ? direction : source + direction * length;
        bounce.normal = unpackNormal(stored.state & 0xffff);
        bounce.radiance = unpackLight(stored.radiance);
        float count = min(float((stored.state >> 16) & 255), HISTORY_LIMIT);
        float change = reshape(bounce, source, position);
        if (change > 0.0) {
            float target = bounceTarget(position, shading, bounce);
            float weight = target * change * unpackHalves(stored.reach).y * count;
            total += weight;
            chosen.count += count;
            if (weight > 0.0 && random.next() * total < weight) {
                chosen.bounce = bounce;
                chosen.target = target;
                chosen.bounceKnown = false;
            }
        }
        if (frame->night > 0.0 && stored.lamp < frame->lightCount) {
            float3 toward;
            float span;
            float lampCount = min(float(stored.state >> 24), LAMP_LIMIT);
            float target = luminance(lampIrradiance(frame, stored.lamp, position, shading, foliage, toward, span));
            float weight = target * stored.lampWeight * lampCount;
            lampTotal += weight;
            chosen.lampCount += lampCount;
            if (weight > 0.0 && random.next() * lampTotal < weight) {
                chosen.lamp = stored.lamp;
                chosen.lampTarget = target;
                chosen.lampKnown = false;
            }
        }
    }
}

#endif
