#include "scene.slang"
#include "rooms.slang"

float3 tintRoom(Surface seen, float seed) {
    if ((seen.flags & FLAG_CLOTH) != 0) {
        return seen.albedo * choose(pick(seed, 83.1), float3(1.0, 0.94, 0.84), float3(0.8, 0.42, 0.34), float3(0.5, 0.64, 0.72), float3(0.86, 0.74, 0.46));
    }
    if ((seen.flags & FLAG_TINTED) != 0) {
        return seen.albedo * choose(pick(seed, 7.31), float3(1.0, 0.9, 0.7), float3(0.66, 0.8, 0.74), float3(0.95, 0.72, 0.6), float3(0.82, 0.88, 0.95));
    }
    return seen.albedo;
}

float roomContact(Frame* frame, float3 origin, float3 normal, inout Random random) {
    static const float REACH = 0.3;
    Hit near = traceClosest(frame, origin, cosineDirection(normal, random), REACH, MASK_ROOMS, 0.01);
    return near.valid ? lerp(0.35, 1.0, near.distance / REACH) : 1.0;
}

float lampGloss(float3 normal, float3 view, float3 toward, float roughness, float f0) {
    float3 middle = normalize(view + toward);
    float a = max(roughness * roughness, 0.03);
    float across = saturate(dot(normal, middle));
    float d = across * across * (a * a - 1.0) + 1.0;
    float fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, middle)), 5.0);
    return min(a * a / (d * d) * 0.25 / max(max(dot(normal, view), dot(normal, toward)), 0.2), 20.0) * fresnel;
}

float3 sunThroughWindow(Frame* frame, RoomRecord room, float3 origin, float3 key, float3 normal, bool cloth, float3x3 basis, float3 entry) {
    float facing = cloth ? 0.5 : saturate(dot(normal, key));
    if (key.z > -0.02 || facing <= 0.0) return float3(0.0);
    float3 from = origin - room.origin;
    float3 leaving = from - key * (from.z / key.z);
    if (any(windowInset(room, leaving.xy) <= 0.0)) return float3(0.0);
    float inside = cloth ? 1.0 : traceVisibility(frame, origin, key, max(from.z / -key.z - 0.05, 0.02), MASK_ROOMS);
    if (inside <= 0.0) return float3(0.0);
    float3 beyond = entry + mul(leaving, basis) - basis[2] * 0.2;
    return frame->lightColor * (facing * 0.8 * traceVisibility(frame, beyond, frame->lightDirection, 300.0));
}

float2 dropAt(float2 offset, float radius, float pixel) {
    float across = length(offset) / radius;
    return offset / radius * across * smoothstep(1.0, 0.82, across) * saturate(2.0 - pixel / radius * 1.5);
}

float2 dropsOnGlass(Frame* frame, float2 p, float seed, float pixel) {
    float2 bend = float2(0.0);
    static const float SIZES[3] = { 0.034, 0.015, 0.0075 };
    for (int layer = 0; layer < 3; layer++) {
        float size = SIZES[layer];
        if (pixel > size * 0.5) continue;
        float angle = 0.7 + float(layer) * 1.3;
        float2 grid = float2(p.x * cos(angle) - p.y * sin(angle), p.x * sin(angle) + p.y * cos(angle)) / size + seed * 57.0;
        float2 cell = floor(grid);
        float chance = hash21(cell + 9.0);
        if (chance > 0.42 * frame->rain) continue;
        float radius = lerp(0.1, 0.3, frac(chance * 71.0));
        float2 middle = radius + (1.0 - 2.0 * radius) * float2(hash21(cell), hash21(cell + 4.0));
        float2 local = (grid - cell - middle) * size;
        float2 offset = float2(local.x * cos(angle) + local.y * sin(angle), local.y * cos(angle) - local.x * sin(angle));
        bend += dropAt(offset, radius * size, pixel);
    }
    float column = floor(p.x / 0.055);
    float lane = hash21(float2(column, seed * 91.0));
    if (lane < 0.5 * frame->rain) {
        float fall = frame->time * lerp(0.05, 0.16, frac(lane * 13.0)) + lane * 40.0;
        float cycle = (p.y - fall) / 0.7;
        float ahead = (1.0 - frac(cycle)) * 0.7;
        float path = (column + 0.5) * 0.055 + (valueNoise(float2(p.y * 14.0, column)) - 0.5) * 0.022;
        float2 offset = float2(p.x - path, 0.006 - ahead);
        bend += dropAt(offset, 0.0042, pixel);
        float tail = smoothstep(0.35, 0.01, ahead) * step(0.008, ahead);
        float thin = 0.0016 * tail;
        if (thin > 0.0003) bend.x += clamp(offset.x / thin, -1.0, 1.0) * smoothstep(thin * 1.6, thin, abs(offset.x)) * 0.5 * saturate(2.0 - pixel / thin);
    }
    return bend;
}

void shadeWindow(Frame* frame, inout Surface surface, Pane pane, float3 direction, float distance, float spread) {
    float seed = pane.seed;
    float width = pane.width;
    float tall = pane.tall;
    float on = pane.on;
    float3 warm = pane.warm;
    float3 power = pane.power;
    float2 place = float2(frac(pane.uv.x), pane.uv.y);
    float3 sky = skyAmbient(frame, surface.normal);
    uint which = pane.first + min(uint(pick(seed, 43.7) * float(pane.count)), pane.count - 1);
    RoomRecord room = frame->rooms[which];
    float3 inward = -surface.normal;
    float3 side = normalize(cross(float3(0.0, 1.0, 0.0), inward)) * (pane.count > 1 && pick(seed, 31.7) < 0.5 ? -1.0 : 1.0);
    float3x3 basis = float3x3(side, float3(0.0, 1.0, 0.0), inward);
    float3 ray = mul(basis, direction);
    float2 glass = float2((place.x - 0.5) * dot(pane.alongU, side), (1.0 - place.y) * tall);
    float2 lens = frame->rain > 0.0 ? dropsOnGlass(frame, float2(pane.uv.x * width, pane.uv.y * tall), seed, distance * spread) : float2(0.0);
    ray = normalize(ray - float3(lens.x * dot(pane.alongU, side) / width, -lens.y, 0.0));
    float3 start = room.origin + float3(glass.x, room.sill + glass.y, 0.0);
    float3 key = mul(basis, frame->lightDirection);
    float3 entry = surface.position - mul(float3(glass.x, room.sill + glass.y, 0.0), basis);
    float3 beam = float3(0.0);
    if (key.z < -0.02) beam = frame->lightColor * (-key.z * 0.8 * cloudShadow(frame, surface.position) * traceVisibility(frame, offsetOrigin(surface.position, surface.normal, 20.0), frame->lightDirection, 300.0));
    float3 total = float3(0.0);
    float3 kept = float3(1.0);
    float travelled = distance;
    bool near = distance < 40.0;
    Random random = Random(uint2(frac(abs(start.xy + ray.xy) * 97.3 + start.z * 41.7) * 4096.0), frame->index, 9);
    for (int bounce = 0; bounce < 2; bounce++) {
        Hit hit = traceClosest(frame, start, ray, 14.0, MASK_ROOMS, spread * (1.0 + travelled));
        if (!hit.valid) {
            if (bounce > 0) total += kept * sky * 0.6 * (ray.z < 0.0 && all(windowInset(room, (start - room.origin - ray * ((start.z - room.origin.z) / ray.z)).xy) > 0.0) ? 1.0 : 0.1);
            break;
        }
        float reach = max(hit.distance, 0.01);
        travelled += reach;
        Surface seen = resolveMaterial(frame, hit, start, ray, spread * travelled / reach, true);
        if ((seen.flags & FLAG_LAMP) != 0) {
            total += kept * (max(power, warm * 0.004) * 2.6 + sky * 0.2);
            break;
        }
        if ((seen.flags & FLAG_WINDOW) != 0) {
            total += kept * sky * 0.8;
            break;
        }
        float3 color = tintRoom(seen, seed);
        float3 normal = seen.shading;
        float3 view = -ray;
        bool cloth = (seen.flags & FLAG_CLOTH) != 0;
        float3 origin = offsetOrigin(seen.position, seen.normal, 1.0);
        float3 fromLamp;
        float3 fromSky;
        roomIndirect(frame, room, origin - room.origin, normal, fromLamp, fromSky);
        float contact = (near && bounce == 0 ? roomContact(frame, origin, seen.normal, random) : 1.0) * seen.occlusion;
        float3 light = (fromLamp * power * room.glow + fromSky * (sky * 2.2 + beam * 0.3)) * contact;
        float f0 = seen.metal > 0.5 ? 0.7 : 0.04;
        if (on * frame->night > 0.05) {
            float3 toward;
            float3 jitter = float3(random.next2(), random.next()) * 2.0 - 1.0;
            float3 lamp = lampLight(frame, room, origin, normal, cloth, near, jitter, toward) * power * room.glow;
            light += lamp;
            if (!cloth) total += kept * lamp * lampGloss(normal, view, toward, seen.roughness, f0) * (seen.metal > 0.5 ? color : float3(1.0));
        }
        light += sunThroughWindow(frame, room, origin, key, normal, cloth, basis, entry) * cloudShadow(frame, surface.position);
        float smooth = saturate(1.0 - seen.roughness * 1.7);
        float mirrored = seen.metal > 0.5 ? smooth : (0.04 + 0.96 * pow(1.0 - saturate(dot(normal, view)), 5.0)) * smooth;
        total += kept * color * light * (seen.metal > 0.5 ? 0.4 * (1.0 - 0.7 * smooth) : 1.0);
        if (cloth || !near || mirrored < 0.03) break;
        kept *= seen.metal > 0.5 ? color * mirrored : float3(mirrored);
        ray = reflect(ray, normal);
        if (dot(ray, seen.normal) < 0.01) break;
        start = origin;
    }
    surface.emission = total;
    surface.shading = normalize(surface.normal + (pane.alongU / width * lens.x + pane.alongV / tall * lens.y) * 0.35);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    if (abs(images[frame->material][id.xy].z - WINDOW_KIND) > 0.02) return;
    float3 direction = primaryDirection(frame, pixelUv(frame, id.xy));
    float spread = 2.0 * frame->tanY / float(frame->size.y);
    float distance = images[frame->depth][id.xy].r;
    Hit hit = traceClosest(frame, frame->eye + direction * max(distance - 0.02, 0.0), direction, 0.06, visibleMask(frame), spread);
    if (!hit.valid) return;
    Surface surface = {};
    surface.position = frame->eye + direction * distance;
    surface.normal = decodeOct(images[frame->normals][id.xy].zw);
    surface.shading = surface.normal;
    Pane pane = paneAt(frame, hit);
    if (pane.count == 0) return;
    noting = ((id.x + frame->index * 5u) & 3) == 0 && ((id.y + (frame->index >> 2) * 3u) & 3) == 0;
    shadeWindow(frame, surface, pane, direction, distance, spread);
    float glow = max(max(surface.emission.r, max(surface.emission.g, surface.emission.b)), 1e-4);
    images[frame->normals][id.xy] = float4(encodeOct(surface.shading), encodeOct(surface.normal));
    images[frame->albedo][id.xy] = float4(sqrt(saturate(surface.emission / glow)), 0.04);
    images[frame->material][id.xy] = float4(0.0, sqrt(saturate(glow / 16.0)), WINDOW_KIND, 1.0);
}
