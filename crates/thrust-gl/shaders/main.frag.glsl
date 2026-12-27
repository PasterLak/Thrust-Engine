#if defined(SKY) || defined(COPY) || defined(CONTACTS) || defined(CONTACTS_SMOOTH) || defined(OVERLAY) || defined(BOARD)
in vec2 corner;
uniform vec3 texel;
#elif defined(BARE)
#elif defined(SPLAT)
in vec2 corner;
in vec4 tone;
#elif defined(SPECK)
in vec2 corner;
in vec3 glowing;
in vec3 lighted;
in float opacity;
flat in int form;
#elif defined(GROUND)
in vec3 worldPosition;
in vec3 worldNormal;
in vec4 soil;
#else
in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;
flat in float still;
#endif
#ifndef DEPTH_ONLY
out vec4 picture;
#endif
#ifdef PAINT
uniform vec4 paint[4];
#endif

void main() {
#if defined(BARE)
#elif defined(SKY)
    picture = shadeSky(corner);
#elif defined(COPY) && !defined(FINISH)
    picture = copyPicture(corner * 0.5 + 0.5, texel.xy, texel.z);
#elif defined(FINISH)
    picture = finishPicture(corner * 0.5 + 0.5, texel.xy, texel.z);
#elif defined(CONTACTS)
    picture = findContacts();
#elif defined(CONTACTS_SMOOTH)
    picture = smoothContacts();
#elif defined(OVERLAY)
    picture = overlayTexel(corner * 0.5 + 0.5);
#elif defined(BOARD)
    vec2 right = dFdx(corner) * 0.25;
    vec2 up = dFdy(corner) * 0.25;
    vec4 sum = vec4(0.0);
    for (int i = 0; i < 4; i++) {
        vec2 turn = vec2(i < 2 ? 1.0 : -1.0, (i & 1) == 0 ? 0.5 : -0.5);
        vec2 spot = i < 2 ? turn : turn.yx * vec2(1.0, -1.0);
        vec4 part = overlayTexel(corner + right * spot.x + up * spot.y);
        sum += vec4(part.rgb * part.a, part.a);
    }
    picture = vec4(sum.rgb / max(sum.a, 1e-4), sum.a * 0.25 * texel.x);
    if (frame.passing.x > 0.0) {
        vec3 light = pow(picture.rgb, vec3(2.2)) * 0.9;
        picture.rgb = sqrt(light / (1.0 + light));
    }
#elif defined(SPLAT)
    float away = dot(corner, corner);
    if (away > 8.0) discard;
    float cover = tone.a * exp(-0.5 * away);
    picture = vec4(tone.rgb * cover, cover);
#elif defined(SPECK) && defined(DEPTH_ONLY)
    castSpeck(corner, opacity, form);
#elif defined(SPECK)
    picture = shadeSpeck(corner, glowing, lighted, opacity, form);
#elif defined(PAINT)
    vec4 place = vec4(worldPosition, 1.0);
    vec3 local = vec3(dot(paint[0], place), dot(paint[1], place), dot(paint[2], place));
    vec2 uv = vec2(local.x + 0.5, 0.5 - local.y);
    float cover = albedoTexel(uv).a * paint[3].x;
    cover *= ramp(0.15, 0.4, abs(dot(normalize(worldNormal), normalize(paint[2].xyz))));
    picture = shadeSurface(uv / surface.uvScale, worldPosition, worldNormal, origin);
    picture.a = cover;
    if (max(max(abs(local.x), abs(local.y)), abs(local.z)) > 0.5) discard;
#elif defined(GROUND)
    picture = shadeGround(worldPosition, worldNormal, soil);
#elif defined(TINT)
    picture = shadeTint(worldPosition, worldNormal);
#elif defined(CLEAR)
    picture = shadeGlass(worldPosition, worldNormal);
#elif defined(VEILS)
    picture = shadeVeil(surfaceUv, worldPosition, worldNormal);
#elif defined(WATER)
    picture = shadeWater(surfaceUv, worldPosition);
#elif defined(DEPTH_ONLY)
    if (CUTOUT) cutHoles(surfaceUv);
#else
    picture = shadeSurface(surfaceUv, worldPosition, worldNormal, origin);
#ifdef MOTION_BLUR
    if (frame.passing.x <= 0.0) picture.a = still;
#endif
#endif
}
