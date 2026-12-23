#include "lens_common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    float2 inner = uv * float2(frame->size);
    float3 center = images[frame->resolved][id.xy].rgb;
    float noise = frac(52.9829189 * frac(dot(float2(id.xy), float2(0.06711056, 0.00583715))));

    int2 tile = int2(inner) / int(LENS_TILE);
    int2 last = (int2(frame->size) - 1) / int(LENS_TILE);
    float2 fastest = float2(0.0);
    float widest = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float4 found = images[frame->lensTiles][clamp(tile + int2(x, y), int2(0), last)];
            if (dot(found.xy, found.xy) > dot(fastest, fastest)) fastest = found.xy;
            widest = max(widest, found.z);
        }
    }
    float2 aspect = float2(float(frame->outputSize.y) / float(frame->outputSize.x), 1.0);
    float2 sweep = fastest * frame->shutter;
    float swept = length(sweep / aspect);
    sweep *= min(1.0, 0.05 / max(swept, 1e-6));
    swept = min(swept, 0.05);
    float pixel = 1.0 / float(frame->outputSize.y);
    if (widest < pixel * 0.7 && swept < pixel) {
        images[frame->picture][id.xy] = float4(center, 1.0);
        return;
    }
    float depth = images[frame->depth][uint2(inner)].r;
    float own = blurRadius(frame, depth);
    float moved = length(images[frame->motion][uint2(inner)].xy * frame->shutter / aspect);
    bool focusing = widest >= pixel * 0.7;
    int taps = focusing ? 56 : 14;
    float3 sum = center;
    float total = 1.0;
    for (int i = 0; i < taps; i++) {
        float radius = focusing ? sqrt((float(i) + noise) / float(taps)) * widest : 0.0;
        float angle = float(i) * 2.39996323 + noise * 6.2831853;
        float along = frac(float(i) * 0.61803399 + noise) - 0.5;
        float2 place = uv + float2(cos(angle), sin(angle)) * radius * aspect + sweep * along;
        if (any(place <= 0.0) || any(place >= 1.0)) continue;
        uint2 there = uint2(place * float2(frame->size));
        float reached = images[frame->depth][there].r;
        float size = blurRadius(frame, reached);
        if (reached > depth) size = min(size, own * 2.0);
        float weight = smoothstep(radius - pixel, radius + pixel, size + pixel * 0.5);
        if (swept >= pixel) {
            float gap = abs(along) * swept * 2.0;
            float speed = length(images[frame->motion][there].xy * frame->shutter / aspect);
            float front = saturate((depth - reached) / max(depth * 0.02, 0.02) + 0.5);
            float covers = smoothstep(gap - pixel * 2.0, gap + pixel, speed);
            float reveals = smoothstep(gap - pixel * 2.0, gap + pixel, moved);
            weight *= lerp(reveals, covers, front);
        }
        float3 color = textures[frame->resolved].SampleLevel(samplers[1], place, 0.0).rgb;
        sum += lerp(sum / total, color, weight);
        total += 1.0;
    }
    images[frame->picture][id.xy] = float4(sum / total, 1.0);
}
