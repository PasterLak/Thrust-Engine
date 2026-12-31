#define THRUST_NO_RAYS
#define THRUST_DIRECT
#include "bounce_common.slang"

static const int STEPS = 6;
static const float SECTORS = 32.0;
static const float REACH = 8.0;
static const float WIDEST = 0.6;
static const float MEMORY = 20.0;
static const float BRIGHTEST = 8.0;

struct Slice {
    float lean;
    float low;
    float whole;
};

float swept(float angle, float lean) {
    return 0.25 * (cos(lean) - cos(2.0 * angle - lean) + 2.0 * angle * sin(lean));
}

float share(Slice slice, float angle) {
    float inside = clamp(angle, slice.lean - PI * 0.5, slice.lean + PI * 0.5);
    float side = inside < 0.0 ? -swept(inside, slice.lean) : swept(inside, slice.lean);
    return saturate((slice.low + side) / slice.whole);
}

uint sectors(float from, float to, float noise) {
    uint first = min(uint(from * SECTORS + noise), 32u);
    uint last = min(uint(to * SECTORS + noise), 32u);
    if (last <= first) return 0;
    uint count = last - first;
    return (count >= 32 ? ~0u : (1u << count) - 1) << first;
}

float3 flatNormal(Frame* frame, int2 pixel, float3 middle, float3 view) {
    float3 sides[2];
    for (int axis = 0; axis < 2; axis++) {
        int2 step = axis == 0 ? int2(1, 0) : int2(0, 1);
        float3 after, before;
        float depth;
        bool onward = drawnPlace(frame, pixel + step, after, depth);
        bool back = drawnPlace(frame, pixel - step, before, depth);
        after -= middle;
        before = middle - before;
        sides[axis] = onward && (!back || dot(after, after) < dot(before, before)) ? after : before;
        if (!onward && !back) return view;
    }
    float3 normal = cross(sides[0], sides[1]);
    float size = length(normal);
    if (size <= 0.0) return view;
    normal /= size;
    return dot(normal, view) < 0.0 ? -normal : normal;
}

float3 lightBefore(Frame* frame, float2 uv, float reach) {
    float level = clamp(log2(max(reach, 1.0) * 0.12), 0.0, 4.0);
    float3 light = max(textures[frame->previousResolved].SampleLevel(samplers[1], uv, level).rgb, 0.0);
    float limit = BRIGHTEST / max(frame->exposure[0], 1e-6);
    return light * min(1.0, limit / max(max(light.r, max(light.g, light.b)), 1e-6));
}

float4 gather(Frame* frame, int2 pixel, float3 middle, float depth, float3 normal, float3 view, inout Random random) {
    float turn = random.next() * PI;
    float2 heading = float2(cos(turn), sin(turn));
    float3 along = frame->right * heading.x + frame->up * heading.y;
    along -= view * dot(along, view);
    float3 across = normalize(cross(along, view));
    float3 flat = normal - across * dot(normal, across);
    float size = length(flat);
    if (size < 1e-3) return float4(0.0, 0.0, 0.0, 1.0);
    Slice slice;
    slice.lean = acos(clamp(dot(flat, view) / size, -1.0, 1.0)) * (dot(along, flat) < 0.0 ? -1.0 : 1.0);
    slice.low = swept(slice.lean - PI * 0.5, slice.lean);
    slice.whole = slice.low + swept(slice.lean + PI * 0.5, slice.lean);
    float rows = float(frame->size.y);
    float reach = clamp(REACH * rows * 0.5 / (frame->tanY * depth), 8.0, rows * WIDEST);
    float thick = clamp(depth * 0.05, 0.3, 2.0);
    float start = random.next();
    float noise = random.next();
    uint covered = 0;
    float3 light = float3(0.0);
    for (int side = -1; side <= 1; side += 2) {
        for (int i = 0; i < STEPS; i++) {
            float part = (float(i) + start) / float(STEPS);
            float far = 1.0 + reach * part * part;
            int2 tap = pixel + int2(round(float2(heading.x, -heading.y) * far * float(side)));
            float3 place;
            float there;
            if (!drawnPlace(frame, tap, place, there)) continue;
            float2 uv = projectPrevious(frame, frame->eye + place);
            if (any(uv <= 0.0) || any(uv >= 1.0)) continue;
            float3 away = place - middle;
            float front = acos(clamp(dot(normalize(away), view), -1.0, 1.0)) * float(side);
            float back = acos(clamp(dot(normalize(away - view * (thick + 0.6 * length(away))), view), -1.0, 1.0)) * float(side);
            float2 span = float2(share(slice, front), share(slice, back));
            uint fresh = sectors(min(span.x, span.y), max(span.x, span.y), noise) & ~covered;
            if (fresh == 0) continue;
            covered |= fresh;
            if (frame->reset == 0) light += lightBefore(frame, uv, far) * float(countbits(fresh));
        }
    }
    float weight = size * slice.whole;
    return float4(light / SECTORS * weight, lerp(1.0, 1.0 - float(countbits(covered)) / SECTORS, min(weight, 1.0)));
}

float4 remembered(Frame* frame, float3 fromEye, out float count) {
    count = 0.0;
    float4 clip = transform(frame->previousViewProjection, frame->eye + fromEye);
    float2 uv = screenPlace(clip);
    if (frame->reset != 0 || any(uv <= 0.0) || any(uv >= 1.0)) return float4(0.0);
    float2 place = uv * float2(frame->previousSize) / float(BOUNCE_STEP) - 0.25;
    int2 first = int2(floor(place));
    float2 part = place - float2(first);
    int2 last = int2((frame->previousSize + 1) / BOUNCE_STEP) - 1;
    float4 sum = float4(0.0);
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        int2 cell = first + offset;
        if (any(cell < 0) || any(cell > last)) continue;
        float2 kept = images[frame->previousMoments][cell].xy;
        if (abs(kept.y - clip.w) > 0.03 * clip.w + 0.02) continue;
        float2 near = lerp(1.0 - part, part, float2(offset));
        float weight = near.x * near.y + 1e-3;
        sum += images[frame->lightHistory][cell] * weight;
        count += kept.x * weight;
        total += weight;
    }
    if (total < 0.01) {
        count = 0.0;
        return float4(0.0);
    }
    count /= total;
    return sum / total;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    int2 pixel = int2(id.xy) * BOUNCE_STEP;
    if (any(pixel >= int2(frame->size))) return;
    float3 fromEye;
    float depth;
    if (!drawnPlace(frame, pixel, fromEye, depth)) {
        images[frame->nextLightHistory][id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        images[frame->moments][id.xy] = float4(0.0);
        return;
    }
    float3 view = -normalize(fromEye);
    float3 normal = flatNormal(frame, pixel, fromEye, view);
    Random random = Random(id.xy, frame->index, 3);
    float4 now = gather(frame, pixel, fromEye, depth, normal, view, random);
    float count;
    float4 before = remembered(frame, fromEye, count);
    images[frame->nextLightHistory][id.xy] = lerp(before, now, 1.0 / (count + 1.0));
    images[frame->moments][id.xy] = float4(min(count + 1.0, MEMORY), depth, 0.0, 0.0);
}
