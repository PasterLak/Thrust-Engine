#include "air.slang"
#include "dust.slang"
#include "glare.slang"
#include "glow.slang"
#include "grade.slang"
#include "rain.slang"
#include "sharpen.slang"

float3 agx(float3 color) {
    color = float3(dot(color, float3(0.842479, 0.0784336, 0.0792237)), dot(color, float3(0.0423283, 0.878468, 0.0791661)),
                   dot(color, float3(0.0423757, 0.0784336, 0.879142)));
    color = saturate((log2(max(color, 1e-10)) + 12.47393) / 16.5);
    float3 x2 = color * color;
    float3 x4 = x2 * x2;
    color = 15.5 * x4 * x2 - 40.14 * x4 * color + 31.96 * x4 - 6.868 * x2 * color + 0.4298 * x2 + 0.1191 * color - 0.00232;
    float grey = luminance(color);
    color = pow(max(color, 0.0), 1.42) * 1.13;
    color = grey + 1.36 * (color - grey);
    color = float3(dot(color, float3(1.19688, -0.0980209, -0.0990297)), dot(color, float3(-0.0528969, 1.1519, -0.0989612)),
                   dot(color, float3(-0.0529716, -0.0980434, 1.15107)));
    return saturate(color);
}

float3 loadColor(Frame* frame, int2 pixel) {
    pixel = clamp(pixel, int2(0), int2(frame->outputSize) - 1);
    return images[frame->picture][pixel].rgb;
}

float edgeLuma(Frame* frame, int2 pixel) {
    float value = luminance(loadColor(frame, pixel)) * frame->exposure[0];
    return sqrt(value / (1.0 + value));
}

float3 smoothEdges(Frame* frame, int2 pixel, float2 uv, float3 color) {
    float nw = edgeLuma(frame, pixel + int2(-1, -1));
    float ne = edgeLuma(frame, pixel + int2(1, -1));
    float sw = edgeLuma(frame, pixel + int2(-1, 1));
    float se = edgeLuma(frame, pixel + int2(1, 1));
    float middle = edgeLuma(frame, pixel);
    float low = min(middle, min(min(nw, ne), min(sw, se)));
    float high = max(middle, max(max(nw, ne), max(sw, se)));
    if (high - low < max(0.04, high * 0.12)) return color;
    float2 along = float2(sw + se - nw - ne, nw + sw - ne - se);
    along = clamp(along / (min(abs(along.x), abs(along.y)) + 0.01), -6.0, 6.0) / float2(frame->outputSize);
    float3 near = textures[frame->picture].SampleLevel(samplers[1], uv - along / 6.0, 0.0).rgb;
    near = (near + textures[frame->picture].SampleLevel(samplers[1], uv + along / 6.0, 0.0).rgb) * 0.5;
    float3 far = textures[frame->picture].SampleLevel(samplers[1], uv - along * 0.5, 0.0).rgb;
    far = near * 0.5 + (far + textures[frame->picture].SampleLevel(samplers[1], uv + along * 0.5, 0.0).rgb) * 0.25;
    float check = luminance(far) * frame->exposure[0];
    check = sqrt(check / (1.0 + check));
    return check < low || check > high ? near : far;
}

float shroudValue(Shroud* shroud, float2 p) {
    float2 uv = (p - shroud->origin) * shroud->inverse;
    float2 inside = saturate(uv);
    int2 last = int2(shroud->cells) - 1;
    float2 at = inside * float2(shroud->cells) - 0.5;
    int2 cell = int2(floor(at));
    float2 part = at - float2(cell);
    float corners[4];
    for (int i = 0; i < 4; i++) {
        int2 there = clamp(cell + int2(i & 1, i >> 1), int2(0), last);
        uint index = uint(there.y) * shroud->cells.x + uint(there.x);
        corners[i] = float((shroud->values[index >> 2] >> ((index & 3) * 8)) & 255) / 255.0;
    }
    float value = lerp(lerp(corners[0], corners[1], part.x), lerp(corners[2], corners[3], part.x), part.y);
    float outside = length((uv - inside) / shroud->inverse);
    return lerp(value, shroud->outsideValue, saturate(outside / max(shroud->outsideFade, 1e-3)));
}

float3 applyShroud(Frame* frame, float2 uv, float3 color) {
    Shroud* shroud = frame->shroud;
    float3 direction = primaryDirection(frame, uv);
    int2 corner = int2(floor(uv * float2(frame->size) - 0.5));
    float value = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 pixel = clamp(corner + int2(i & 1, i >> 1), int2(0), int2(frame->size) - 1);
        float distance = images[frame->depth][pixel].r;
        value += distance >= FAR ? 1.0 : shroudValue(shroud, (frame->eye + direction * distance).xz);
    }
    value *= 0.25;
    float known = smoothstep(0.05, 0.42, value);
    float seen = smoothstep(0.58, 0.95, value);
    float grey = dot(color, float3(0.299, 0.587, 0.114));
    float lifted = grey > 1e-4 ? pow(grey, shroud->dimGamma) / grey : 1.0;
    float3 dim = lerp(float3(grey), color, shroud->dimSaturation) * (shroud->dimBrightness * lifted);
    return lerp(lerp(color * shroud->darkBrightness, dim, known), color, seen);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID, uint3 group: SV_GroupID, uint thread: SV_GroupIndex) {
    Frame* frame = push.frame;
    if (!STUDIO && !QUIET && frame->parallel == 0 && (frame->rain > 0.0 || frame->snowfall > 0.0)) {
        findPrecipitation(frame, group.xy, thread);
        GroupMemoryBarrierWithGroupSync();
    }
    if (any(id.xy >= frame->outputSize)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    if (isHidden(frame, uv)) {
        images[frame->screen][id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    int2 pixel = int2(id.xy);
    float3 color = loadColor(frame, pixel);
    bool aside = isAside(frame, uv);
    if (!aside && (frame->features & USE_EDGES) != 0) color = smoothEdges(frame, pixel, uv, color);
    if (!aside && frame->sharpness > 0.0) {
        float3 ring[4] = { loadColor(frame, pixel + int2(1, 0)), loadColor(frame, pixel - int2(1, 0)),
                           loadColor(frame, pixel + int2(0, 1)), loadColor(frame, pixel - int2(0, 1)) };
        color = sharpenContrast(frame, color, ring);
    }

    if (INTERIOR) {
        float distance = images[frame->depth][uint2(uv * float2(frame->size))].r;
        float2 shift = heatShimmer(frame, uv, distance);
        if (any(shift != 0.0)) color = textures[frame->picture].SampleLevel(samplers[1], uv + shift, 0.0).rgb;
        color += fireSparks(frame, uv, distance);
        if (frame->interior.specks > 0.0) color += airSpecks(frame, uv, primaryDirection(frame, uv), distance);
    }

    float3 bloom = smoothTexture(frame->bloom, uv, glowSize(frame), 0.0);
    float aspect = float(frame->outputSize.x) / float(frame->outputSize.y);
    color = STUDIO ? color + bloom * (INTERIOR ? frame->interior.bloomStrength : 0.12) : lerp(color, bloom / 5.0, 0.055);
    if ((frame->features & USE_FLARE) != 0) color += lensFlare(frame, uv, aspect);
    if (!STUDIO && !QUIET && frame->parallel == 0 && (frame->rain > 0.0 || frame->snowfall > 0.0 || frame->tracks != nullptr)) {
        float3 direction = primaryDirection(frame, uv);
        uint2 inner = uint2(uv * float2(frame->size));
        float distance = images[frame->depth][inner].r;
        if (frame->rain > 0.0) color += rainLight(frame, inner, id.xy, uv, direction, distance);
        if (frame->snowfall > 0.0) color += fallingSnow(frame, id.xy, uv, direction, distance);
        color += splashLight(frame, uv, direction, distance);
    }
    float2 centered = uv - 0.5;
    if (!STUDIO && frame->view == 0) color *= 1.0 - dot(centered, centered) * (frame->pictureFilter == FILTER_PHOTO ? 0.12 : 0.45);
    if (INTERIOR) {
        if (any(frame->interior.dust > 0.0)) color += floatingDust(frame, uv, aspect);
        color *= pow(saturate(1.0 - dot(centered, centered) * 2.0 * frame->interior.vignette), 2.0);
    }
    float level = frame->exposure[0] * frame->brightness;
    if (frame->pictureFilter == FILTER_PHOTO) level *= lerp(lerp(1.0, 0.92, frame->snow), 0.87, frame->night) * (frame->neuralSize.x > 0 ? 1.0 : 0.82);
    float shown = luminance(color) * level;
    bool night = isRich(frame) && dot(frame->moonDirection, frame->moonDirection) > 0.5;
    if (night) {
        float3 bright = color * level;
        color = lerp(bright, 0.7 + 0.3 * (1.0 - exp((0.7 - bright) / 0.3)), step(0.7, bright)) / max(level, 1e-6);
    }
    if (frame->shroud != nullptr) color = applyShroud(frame, uv, color * level) / max(level, 1e-6);
    float scene = INTERIOR ? shown : luminance(color) * level;
    color = STUDIO ? pow(saturate(color * level), 1.0 / 2.2) : agx(color * level);
    if (night) color = deepenShadows(contrast(color, 0.15));
    if (frame->pictureFilter != 0) color = applyFilter(frame, color, agx(bloom / 5.0 * level), uv, id.xy);
    if (INTERIOR) {
        color = lerp(float3(luminance(color)), color, frame->interior.saturation);
        color = saturate(color + (hash21(float2(id.xy) * 0.71 + float(frame->index % 61) * 3.7) - 0.5) * frame->interior.grain);
    }
    float noise = hash21(float2(id.xy) + float(frame->index % 64) * 5.3) - 0.5;
    uint debug = QUIET ? 0 : frame->debug;
    if (debug == 1) {
        uint2 inner = uint2(uv * float2(frame->size));
        color = decodeOct(images[frame->normals][inner].xy) * 0.5 + 0.5;
    } else if (debug == 2) {
        uint2 inner = uint2(uv * float2(frame->size));
        color = saturate(images[push.source][inner].rgb * frame->exposure[0]);
    } else if (debug == 4) {
        color = images[frame->light][uint2(uv * float2(frame->size))].rgb * frame->exposure[0];
        color = color / (1.0 + color);
    } else if (debug == 3) {
        uint2 inner = uint2(uv * float2(frame->size));
        color = images[push.source][inner].aaa;
    }
    float room = 1.0;
    if (frame->paperWhite > 0.0) room = highlightRoom(frame, color, scene);
    if (frame->neuralSize.x == 0) color = applyOverlay(frame, id.xy, color);
    bool wide = frame->paperWhite > 0.0 && frame->neuralSize.x == 0;
    images[push.target][id.xy] = float4(wide ? encodeWide(frame, color, covered(frame, id.xy) ? 1.0 : room) : color + noise / 255.0, room);
}
